//! What a document says, as XML: its structure with the texts in reading order, its bookmarks and its properties.
//!
//! The structure is that of the tags. A file without tags gets them on a copy, found by the look of the pages, and the XML
//! says so. Text that no tag holds stands at the end, page by page.
use crate::export::esc;
use crate::tags::{elements, Inside, PagePlan};
use crate::{bookmarks::Bookmark, fields, file::*, Doc, Engine, Rect};
use anyhow::{bail, Result};
use lopdf::{Dictionary, Document, ObjectId};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt::Write as _;

/// The work goes page by page, so that it can be shown and stopped.
pub struct XmlJob {
    /// The pages that are wanted, by their numbers in the document.
    pages: Vec<usize>,
    /// Only these pages, for tags that the document does not have.
    copy: Option<Doc>,
    plans: Vec<PagePlan>,
    texts: HashMap<(usize, i64), (Rect, String)>,
    loose: BTreeMap<usize, String>,
    at: usize,
}
impl XmlJob {
    /// Reads the next page. Says how much is done, of how much.
    pub fn step(&mut self, d: &mut Doc) -> Result<(usize, usize)> {
        let n = self.pages.len();
        let all = if self.copy.is_some() { 2 * n } else { n };
        if self.at < all {
            match &mut self.copy {
                Some(c) if self.at < n => {
                    self.plans.push(c.tag_plan(self.at)?);
                    if self.at + 1 == n {
                        c.tag_document(&std::mem::take(&mut self.plans), "")?;
                    }
                }
                Some(c) => read(&mut self.texts, &mut self.loose, c, self.at - n)?,
                None => read(&mut self.texts, &mut self.loose, d, self.pages[self.at])?,
            }
            self.at += 1;
        }
        Ok((self.at, all))
    }
    /// The whole file.
    pub fn finish(mut self, d: &mut Doc) -> Result<String> {
        let mut copy = self.copy.take();
        let facts = d.facts()?.props;
        let marks = d.bookmarks()?;
        let name = d.info().name;
        let guessed = copy.is_some();
        // The number that a page has in the document, counted from 1.
        let numbers: Vec<usize> = if guessed { self.pages.iter().map(|p| p + 1).collect() } else { (1..=d.page_count()).collect() };
        let wanted: HashSet<usize> = if guessed { (0..numbers.len()).collect() } else { self.pages.iter().copied().collect() };
        let whole = guessed || wanted.len() == d.page_count();
        let f = copy.as_mut().unwrap_or(d).parsed()?;
        let mut o = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
        let _ = write!(o, "<document name=\"{}\" pages=\"{}\" structure=\"{}\"", line(&name), numbers.len(), if guessed { "guessed" } else { "tags" });
        if !facts.language.is_empty() {
            let _ = write!(o, " xml:lang=\"{}\"", line(&facts.language));
        }
        o += ">\n";
        let said = [("title", &facts.title), ("author", &facts.author), ("subject", &facts.subject), ("keywords", &facts.keywords)];
        o += "  <properties>\n";
        for (k, v) in said.iter().filter(|x| !x.1.is_empty()) {
            let _ = writeln!(o, "    <{k}>{}</{k}>", esc(v));
        }
        for (k, v) in &facts.custom {
            let _ = writeln!(o, "    <property name=\"{}\">{}</property>", line(k), esc(v));
        }
        o += "  </properties>\n";
        if !marks.is_empty() {
            o += "  <bookmarks>\n";
            marks.iter().for_each(|b| bookmark(&mut o, b, 2));
            o += "  </bookmarks>\n";
        }
        let w = Writer::new(&f, &facts.language, &self.texts, &numbers, wanted, whole);
        let mut body = String::new();
        for i in (0..w.nodes.len()).filter(|&i| w.nodes[i].up.is_none()) {
            w.block(&mut body, i, 2);
        }
        // A picture without a mark can still have a description.
        if self.loose.is_empty() && !w.here.contains(&true) && w.nodes.iter().all(|n| n.more.is_empty()) {
            bail!("There is nothing on these pages that can be written. If they are scans, recognise their text first.");
        }
        let _ = write!(o, "  <content>\n{body}  </content>\n");
        if !self.loose.is_empty() {
            o += "  <!-- Text that stands on the pages, but in no part of the structure. -->\n  <untagged>\n";
            for (p, t) in &self.loose {
                let _ = writeln!(o, "    <text page=\"{}\">{}</text>", numbers[*p], esc(t.trim()));
            }
            o += "  </untagged>\n";
        }
        o += "</document>\n";
        Ok(o)
    }
}
fn read(texts: &mut HashMap<(usize, i64), (Rect, String)>, loose: &mut BTreeMap<usize, String>, d: &mut Doc, page: usize) -> Result<()> {
    let s = d.shown(page)?;
    texts.extend(s.marks.into_iter().map(|(k, v)| ((page, k), v)));
    if !s.rest.trim().is_empty() {
        loose.insert(page, s.rest);
    }
    Ok(())
}
/// For an attribute, where the breaks of lines would become blanks.
fn line(s: &str) -> String {
    esc(s).replace('\n', "&#10;").replace('\t', "&#9;")
}
fn bookmark(o: &mut String, b: &Bookmark, deep: usize) {
    let _ = write!(o, "{}<bookmark title=\"{}\"", "  ".repeat(deep), line(&b.title));
    if let Some(p) = b.page {
        let _ = write!(o, " page=\"{}\"", p + 1);
    }
    if let Some(u) = &b.url {
        let _ = write!(o, " address=\"{}\"", line(u));
    }
    if b.kids.is_empty() {
        o.push_str("/>\n");
        return;
    }
    o.push_str(">\n");
    b.kids.iter().for_each(|k| bookmark(o, k, deep + 1));
    let _ = writeln!(o, "{}</bookmark>", "  ".repeat(deep));
}

enum Item<'a> {
    Text(Rect, &'a str),
    Node(usize),
    /// A field of a form, as it is written.
    Field(String),
}
struct Node<'a> {
    up: Option<usize>,
    kind: String,
    items: Vec<Item<'a>>,
    /// The first and the last page that it is on.
    page: Option<(usize, usize)>,
    more: String,
    lang: String,
}
/// Kinds that stand inside of a line.
const INSIDE: [&str; 12] = ["NonStruct", "Span", "Link", "Quote", "Reference", "Code", "Em", "Strong", "Sub", "Annot", "BibEntry", "Lbl"];
/// Kinds that hold others which stand below each other.
const AROUND: [&str; 20] = ["Document", "DocumentFragment", "Part", "Art", "Sect", "Div", "Aside", "NonStruct", "Table", "THead", "TBody", "TFoot", "TR", "L", "LI", "TOC", "Index", "BlockQuote", "Form", "Private"];
struct Writer<'a> {
    nodes: Vec<Node<'a>>,
    numbers: &'a [usize],
    whole: bool,
    /// The way in which text runs through these: no blanks may be added.
    flowing: Vec<bool>,
    /// Whether something of it is on the pages that are wanted.
    here: Vec<bool>,
}
impl Node<'_> {
    fn on(&mut self, page: usize) {
        let (a, b) = self.page.unwrap_or((page, page));
        self.page = Some((a.min(page), b.max(page)));
    }
}
impl<'a> Writer<'a> {
    fn new(f: &'a Document, language: &str, texts: &'a HashMap<(usize, i64), (Rect, String)>, numbers: &'a [usize], wanted: HashSet<usize>, whole: bool) -> Writer<'a> {
        let pages: HashMap<ObjectId, usize> = f.page_iter().enumerate().map(|(i, p)| (p, i)).collect();
        let all = elements(f);
        let (mut nodes, mut here): (Vec<Node<'a>>, _) = (vec![], vec![]);
        for e in &all {
            let x = f.get_dictionary(e.id).ok();
            let mut n = Node { up: e.up, kind: e.kind.clone(), items: vec![], page: None, more: String::new(), lang: e.up.map_or(language, |u| &nodes[u].lang).to_owned() };
            let mut some = false;
            for p in &e.parts {
                match *p {
                    Inside::Inner(i) => n.items.push(Item::Node(i)),
                    Inside::Mark(m) => {
                        let (page, k) = e.marks[m];
                        if !wanted.contains(&page) {
                            continue;
                        }
                        some = true;
                        n.on(page);
                        if let Some((r, t)) = texts.get(&(page, k)).filter(|t| !t.1.is_empty()) {
                            n.items.push(Item::Text(*r, t));
                        }
                    }
                }
            }
            if let Some(x) = x {
                // What stands for the whole, such as the word for a drawn first letter.
                if let Some(t) = said(f, x, "ActualText") {
                    let _ = write!(n.more, " text=\"{}\"", line(&t));
                }
                for (k, as_) in [("T", "title"), ("Alt", "alt"), ("E", "long")] {
                    if let Some(t) = said(f, x, k) {
                        let _ = write!(n.more, " {as_}=\"{}\"", line(&t));
                    }
                }
                for (k, as_) in [("ColSpan", "columns"), ("RowSpan", "rows")] {
                    let v = crate::tagtables::span(f, e.id, k);
                    if v > 1 {
                        let _ = write!(n.more, " {as_}=\"{v}\"");
                    }
                }
                if let Some(t) = said(f, x, "Lang").filter(|t| *t != n.lang) {
                    let _ = write!(n.more, " xml:lang=\"{}\"", line(&t));
                    n.lang = t;
                }
                let own = name(f, x, "S");
                if own != e.kind {
                    let _ = write!(n.more, " own-kind=\"{}\"", line(&own));
                }
            }
            let mut opens = false;
            for &a in &e.annots {
                let Ok(x) = f.get_dictionary(a) else { continue };
                let page = x.get(b"P").ok().and_then(|p| p.as_reference().ok()).and_then(|p| pages.get(&p).copied()).or(e.marks.first().map(|m| m.0));
                if page.is_some_and(|p| !wanted.contains(&p)) {
                    continue;
                }
                some = true;
                page.into_iter().for_each(|p| n.on(p));
                if name(f, x, "Subtype") == "Widget" {
                    n.items.push(Item::Field(format!("<field name=\"{}\" value=\"{}\"/>", line(&crate::actions::full_name(f, a)), line(&crate::formdata::values(f, a).join("\n")))));
                } else if let Some(u) = dict(f, x, "A").and_then(|a| get(f, a, "URI")).and_then(|u| u.as_str().ok()).filter(|_| !opens) {
                    // A link over several lines has a part for each of them, with the same address.
                    opens = true;
                    let _ = write!(n.more, " address=\"{}\"", line(&String::from_utf8_lossy(u)));
                }
            }
            nodes.push(n);
            here.push(some);
        }
        // What holds something is there too, and begins where that begins.
        for i in (0..nodes.len()).rev() {
            if let Some(u) = nodes[i].up {
                here[u] |= here[i];
                if let Some((a, b)) = nodes[i].page {
                    nodes[u].on(a);
                    nodes[u].on(b);
                }
            }
        }
        // A line of text: something with text of its own, or a paragraph that is made of pieces.
        let mut flowing: Vec<bool> = nodes
            .iter()
            .map(|n| n.items.iter().any(|x| matches!(x, Item::Text(..))) || !AROUND.contains(&&*n.kind) && n.items.iter().all(|x| matches!(x, Item::Node(k) if INSIDE.contains(&&*nodes[*k].kind))))
            .collect();
        for i in 0..nodes.len() {
            flowing[i] |= nodes[i].up.is_some_and(|u| flowing[u]);
        }
        Writer { nodes, numbers, whole, flowing, here }
    }
    /// `<P page="1"`, and what it has to be closed with.
    fn open(&self, o: &mut String, i: usize) -> String {
        let n = &self.nodes[i];
        let fine = n.kind.starts_with(|c: char| c.is_ascii_alphabetic()) && n.kind.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.')) && !n.kind.to_ascii_lowercase().starts_with("xml");
        let tag = if fine { n.kind.clone() } else { "Element".into() };
        let _ = write!(o, "<{tag}");
        if !fine {
            let _ = write!(o, " kind=\"{}\"", line(&n.kind));
        }
        // What is on one page as a whole says so for all that it holds.
        let around = n.up.and_then(|u| self.nodes[u].page).is_some_and(|p| p.0 == p.1);
        if let Some((a, b)) = n.page.filter(|_| !around) {
            let _ = write!(o, " page=\"{}\"", self.numbers[a]);
            if a != b {
                let _ = write!(o, " to=\"{}\"", self.numbers[b]);
            }
        }
        o.push_str(&n.more);
        tag
    }
    fn kids(&self, i: usize) -> impl Iterator<Item = &Item<'a>> {
        self.nodes[i].items.iter().filter(|x| match x { Item::Node(k) => self.whole || self.here[*k], _ => true })
    }
    fn block(&self, o: &mut String, i: usize, deep: usize) {
        if !(self.whole || self.here[i]) {
            return;
        }
        let pad = "  ".repeat(deep.min(40));
        o.push_str(&pad);
        if self.flowing[i] {
            self.inline(o, i);
        } else {
            let tag = self.open(o, i);
            if self.kids(i).next().is_none() {
                o.push_str("/>");
            } else {
                o.push_str(">\n");
                for k in self.kids(i) {
                    match k {
                        Item::Node(k) => self.block(o, *k, deep + 1),
                        Item::Field(t) => { let _ = writeln!(o, "{pad}  {t}"); }
                        Item::Text(..) => {}
                    }
                }
                let _ = write!(o, "{pad}</{tag}>");
            }
        }
        o.push('\n');
    }
    fn inline(&self, o: &mut String, i: usize) {
        let n = &self.nodes[i];
        // Browsers cut each paragraph into pieces that mean nothing.
        let bare = n.more.is_empty() && matches!(&*n.kind, "NonStruct" | "Span") && n.up.is_some_and(|u| self.flowing[u]);
        let tag = if bare { String::new() } else { self.open(o, i) };
        if self.kids(i).next().is_none() {
            o.push_str(if bare { "" } else { "/>" });
            return;
        }
        if !bare {
            o.push('>');
        }
        let mut before: Option<(Rect, bool)> = None;
        for k in self.kids(i) {
            let (first, last) = match k {
                Item::Text(r, t) => (Some((*r, t.starts_with(char::is_whitespace))), Some((*r, t.ends_with(char::is_whitespace)))),
                Item::Node(k) => (self.end(*k, false), self.end(*k, true)),
                Item::Field(_) => (None, None),
            };
            if let (Some((a, blank)), Some((b, open))) = (before, first) {
                // Parts of one line that touch belong to one word, or to a word and the sign after it.
                let level = (a.y + a.h).min(b.y + b.h) - a.y.max(b.y) > 0.5 * a.h.min(b.h);
                if !(blank || open || level && (b.x - a.x - a.w).max(a.x - b.x - b.w).abs() < 0.17 * a.h.min(b.h)) {
                    o.push(' ');
                }
            }
            before = last.or(before);
            match k {
                Item::Text(_, t) => o.push_str(&esc(t)),
                Item::Node(k) => self.inline(o, *k),
                Item::Field(t) => o.push_str(t),
            }
        }
        if !bare {
            let _ = write!(o, "</{tag}>");
        }
    }
    /// The first or last text in an element, and whether a blank stands there.
    fn end(&self, i: usize, last: bool) -> Option<(Rect, bool)> {
        let look = |x: &Item| match x {
            Item::Text(r, t) => Some((*r, if last { t.ends_with(char::is_whitespace) } else { t.starts_with(char::is_whitespace) })),
            Item::Node(k) => self.end(*k, last),
            Item::Field(_) => None,
        };
        let all: Vec<&Item> = self.kids(i).collect();
        if last { all.iter().rev().find_map(|x| look(x)) } else { all.iter().find_map(|x| look(x)) }
    }
}
fn said(f: &Document, x: &Dictionary, key: &str) -> Option<String> {
    Some(fields::text_of(f, x, key)).filter(|t| !t.is_empty())
}

impl Doc {
    /// Starts writing these pages as XML.
    pub fn xml(&mut self, pages: &[usize]) -> Result<XmlJob> {
        self.check(pages)?;
        self.may_copy()?;
        if pages.is_empty() {
            bail!("Choose at least one page.");
        }
        let mut pages = pages.to_vec();
        pages.sort_unstable();
        pages.dedup();
        let copy = if self.is_tagged()? { None } else { Some(Engine { p: self.p, fonts: self.fonts.clone() }.open_bytes(self.extract(&pages)?, None)?) };
        Ok(XmlJob { pages, copy, plans: vec![], texts: HashMap::new(), loose: BTreeMap::new(), at: 0 })
    }
}

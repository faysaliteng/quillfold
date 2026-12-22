//! Lists what a document could do besides being read: scripts, actions, attached files and ways to the outside.
//! Nothing of it is ever run here.
use crate::append::{reach, words};
use crate::file::{dict, get, list, name, Ids};
use crate::Doc;
use anyhow::{bail, Result};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum RiskKind {
    /// Starts a program or opens a file on the computer.
    Launch,
    Script,
    /// Sends what was filled in to an address.
    Send,
    File,
    /// Takes content from outside of the document.
    Outside,
    Media,
    Link,
}

#[derive(Serialize, Clone, Debug)]
pub struct Risk {
    /// Finds the same thing again, as long as the document does not change.
    pub id: String,
    pub kind: RiskKind,
    /// It starts without anybody clicking.
    pub alone: bool,
    /// A sentence without a full stop.
    pub what: String,
    /// Where it is, such as "Page 3, link".
    pub place: String,
    /// The text of a script, or an address. Only ever to be shown.
    pub detail: String,
}

/// What is said of the scripts that nearly every form with numbers or dates has.
pub const COMMON: &str = "Runs a common script that checks, formats or calculates an entry";

/// A way from an object to something inside of it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Step {
    Key(Vec<u8>),
    At(usize),
}
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Path(ObjectId, Vec<Step>);
impl Path {
    fn key(&self, k: &str) -> Path {
        self.then(Step::Key(k.into()))
    }
    fn at(&self, i: usize) -> Path {
        self.then(Step::At(i))
    }
    fn then(&self, s: Step) -> Path {
        let mut p = self.clone();
        p.1.push(s);
        p
    }
}
/// What to do to be rid of something.
#[derive(Clone, Debug)]
enum Cut {
    Key(Path),
    /// A name and its value in the list of a name tree.
    Pair(Path, usize),
    /// An object or an entry in a list.
    Entry(Path, usize),
    Annot(ObjectId, usize),
}

const MOST: usize = 200_000;

struct Finder<'a> {
    d: &'a Document,
    out: Vec<(Risk, Vec<Cut>)>,
    /// What the objects are that hold something.
    names: HashMap<ObjectId, String>,
}

fn short(s: &str) -> String {
    let mut t: String = s.chars().take(MOST).filter(|c| !c.is_control() || matches!(c, '\n' | '\t' | '\r')).collect();
    if t.len() < s.len() && s.chars().count() > MOST {
        t.push_str("\n…");
    }
    t.replace("\r\n", "\n").replace('\r', "\n")
}

impl Finder<'_> {
    fn add(&mut self, kind: RiskKind, alone: bool, what: impl Into<String>, place: &str, detail: &str, cuts: Vec<Cut>) {
        let id = format!("{cuts:?}");
        self.out.push((Risk { id, kind, alone, what: what.into(), place: place.into(), detail: short(detail) }, cuts));
    }
    /// The text of a script, which is a string or a stream.
    fn script(&self, x: &Dictionary) -> String {
        match get(self.d, x, "JS") {
            Some(Object::Stream(s)) => {
                let data = if s.dict.has(b"Filter") { s.decompressed_content().unwrap_or_default() } else { s.content.clone() };
                words(&Object::String(data, lopdf::StringFormat::Literal))
            }
            Some(o) => words(o),
            None => String::new(),
        }
    }
    /// A file or an address that something names.
    fn target(&self, x: &Dictionary, key: &str) -> String {
        match get(self.d, x, key) {
            Some(Object::Dictionary(f)) => ["UF", "F", "Unix", "Mac", "DOS"].iter().find_map(|k| get(self.d, f, k)).map(words).unwrap_or_default(),
            Some(o) => words(o),
            None => String::new(),
        }
    }
    /// Lists what an action does, with all the actions that follow it.
    fn action(&mut self, x: &Dictionary, place: &str, alone: bool, cut: Cut) {
        let (mut todo, mut seen, mut found) = (vec![x.clone()], 0, vec![]);
        while let Some(x) = todo.pop() {
            seen += 1;
            if seen > 500 {
                break;
            }
            match get(self.d, &x, "Next") {
                Some(Object::Array(a)) => todo.extend(a.iter().rev().filter_map(|n| self.d.dereference(n).ok()?.1.as_dict().ok().cloned())),
                Some(Object::Dictionary(n)) => todo.push(n.clone()),
                _ => {}
            }
            let v: Option<(RiskKind, String, String)> = match &name(self.d, &x, "S")[..] {
                "JavaScript" => {
                    let s = self.script(&x);
                    let usual = s.trim().trim_end_matches(';').lines().count() <= 1 && ["AFNumber_", "AFPercent_", "AFDate_", "AFTime_", "AFSpecial_", "AFSimple_", "AFRange_"].iter().any(|k| s.trim_start().starts_with(k)) && !s.trim().trim_end_matches(';').contains(';') || crate::formula::scripted(&s).is_some();
                    Some((RiskKind::Script, if usual { COMMON } else { "Runs a script" }.into(), s))
                }
                "Launch" => {
                    let win = dict(self.d, &x, "Win").map(|w| [self.target(w, "F"), self.target(w, "P")].join(" ")).unwrap_or_default();
                    Some((RiskKind::Launch, "Starts a program or opens a file on the computer".into(), [self.target(&x, "F"), win].join(" ").trim().into()))
                }
                "SubmitForm" => Some((RiskKind::Send, "Sends what was filled in to an address".into(), self.target(&x, "F"))),
                "ImportData" => Some((RiskKind::Outside, "Reads form entries from a file on the computer".into(), self.target(&x, "F"))),
                "GoToR" => Some((RiskKind::Outside, "Opens another document".into(), self.target(&x, "F"))),
                "GoToE" => Some((RiskKind::File, "Opens a document that is attached to this one or to another one".into(), self.target(&x, "F"))),
                "URI" => Some((RiskKind::Link, "Opens a web address".into(), get(self.d, &x, "URI").map(words).unwrap_or_default())),
                "Rendition" => Some((RiskKind::Media, "Plays sound or video".into(), self.script(&x))),
                "Sound" | "Movie" | "RichMediaExecute" | "GoTo3DView" => Some((RiskKind::Media, "Plays sound, video or a 3D model".into(), String::new())),
                _ => None,
            };
            found.extend(v);
        }
        // One entry for the whole chain, as it can only go as a whole.
        found.sort_by_key(|f| f.0);
        let Some((kind, what, _)) = found.first().cloned() else { return };
        let more = found.len() - 1;
        let detail = found.iter().map(|f| f.2.trim()).filter(|t| !t.is_empty()).collect::<Vec<_>>().join("\n\n");
        self.add(kind, alone, if more > 0 { format!("{what}, and {more} more actions after that") } else { what }, place, &detail, vec![cut]);
    }
    /// The actions that start by themselves when something happens.
    fn triggers(&mut self, x: &Dictionary, at: &Path, place: &str, field: bool) {
        let Some(aa) = dict(self.d, x, "AA").cloned() else { return };
        let at = match x.get(b"AA") {
            Ok(Object::Reference(r)) => Path(*r, vec![]),
            _ => at.key("AA"),
        };
        for (k, v) in aa.iter() {
            let Some(a) = self.d.dereference(v).ok().and_then(|v| v.1.as_dict().ok()).cloned() else { continue };
            let when = match &k[..] {
                b"O" => "when it is opened",
                b"C" if field => "when others are calculated",
                b"C" => "when it is closed",
                b"K" => "at each key",
                b"F" => "when it is shown",
                b"V" => "when it was changed",
                b"E" => "when the pointer comes near",
                b"X" => "when the pointer leaves",
                b"D" => "when the mouse is pressed",
                b"U" => "when it is clicked",
                b"Fo" => "when it is entered",
                b"Bl" => "when it is left",
                b"PO" | b"PV" => "when its page is shown",
                b"PC" | b"PI" => "when its page is left",
                b"WC" => "when the document is closed",
                b"WS" => "before saving",
                b"DS" => "after saving",
                b"WP" => "before printing",
                b"DP" => "after printing",
                _ => "by itself",
            };
            self.action(&a, &format!("{place}, {when}"), !matches!(&k[..], b"D" | b"U"), Cut::Key(at.key(&String::from_utf8_lossy(k))));
        }
    }
    /// The leaves of a name tree, with the way to each.
    fn tree(&self, root: &Object, at: Path) -> Vec<(String, Object, Path, usize)> {
        let (mut out, mut todo, mut seen) = (vec![], vec![(root.clone(), at)], Ids::new());
        while let Some((o, at)) = todo.pop() {
            let (o, at) = match &o {
                Object::Reference(r) if !seen.insert(*r) => continue,
                Object::Reference(r) => (self.d.get_object(*r).cloned().unwrap_or(Object::Null), Path(*r, vec![])),
                _ => (o, at),
            };
            let Ok(x) = o.as_dict() else { continue };
            let inside = |k: &str| match x.get(k.as_bytes()) {
                Ok(Object::Reference(r)) => Path(*r, vec![]),
                _ => at.key(k),
            };
            for (i, p) in list(self.d, x, "Names").chunks_exact(2).enumerate() {
                out.push((words(&p[0]), p[1].clone(), inside("Names"), i * 2));
            }
            for (i, k) in list(self.d, x, "Kids").into_iter().enumerate().rev() {
                todo.push((k, inside("Kids").at(i)));
            }
        }
        out
    }
    fn size(&self, spec: &Dictionary) -> String {
        let n = dict(self.d, spec, "EF").and_then(|e| ["UF", "F"].iter().find_map(|k| get(self.d, e, k)?.as_stream().ok()));
        let Some(s) = n else { return String::new() };
        let n = dict(self.d, &s.dict, "Params").and_then(|p| get(self.d, p, "Size")?.as_i64().ok()).unwrap_or(s.content.len() as i64);
        if n < 10_000 { format!(" ({n} bytes)") } else if n < 10_000_000 { format!(" ({} KB)", n / 1000) } else { format!(" ({} MB)", n / 1_000_000) }
    }

    fn all(&mut self) -> Result<()> {
        let d = self.d;
        let root = d.trailer.get(b"Root")?.as_reference()?;
        let c = d.get_dictionary(root)?;
        let top = Path(root, vec![]);
        let named = dict(d, c, "Names");
        let inside = |k: &str| match c.get(b"Names") {
            Ok(Object::Reference(r)) => Path(*r, vec![]),
            _ => top.key("Names"),
        }.key(k);

        // The document itself.
        if let Some(a) = dict(d, c, "OpenAction").cloned() {
            self.action(&a, "The document, when it is opened", true, Cut::Key(top.key("OpenAction")));
        }
        self.triggers(c, &top, "The document", false);
        if let Some(t) = named.and_then(|n| n.get(b"JavaScript").ok()) {
            for (n, v, at, i) in self.tree(t, inside("JavaScript")) {
                if let Some(x) = d.dereference(&v).ok().and_then(|v| v.1.as_dict().ok()).cloned() {
                    self.action(&x, &format!("The document, when it is opened: script “{n}”"), true, Cut::Pair(at, i));
                }
            }
        }

        // Files, each with every place that names it.
        let mut files: Vec<(String, Object, Vec<Cut>, Option<usize>)> = vec![];
        let mut file = |n: String, v: &Object, cut: Cut, page: Option<usize>| match files.iter_mut().find(|f| f.1.as_reference().is_ok() && f.1 == *v) {
            Some(f) => {
                f.2.push(cut);
                f.3 = f.3.or(page);
            }
            None => files.push((n, v.clone(), vec![cut], page)),
        };
        if let Some(t) = named.and_then(|n| n.get(b"EmbeddedFiles").ok()) {
            for (n, v, at, i) in self.tree(t, inside("EmbeddedFiles")) {
                file(n, &v, Cut::Pair(at, i), None);
            }
        }
        // Outlines, pages, comments and fields.
        let pages: Vec<ObjectId> = d.page_iter().collect();
        for (i, &p) in pages.iter().enumerate() {
            self.names.insert(p, format!("Page {}", i + 1));
            let Ok(x) = d.get_dictionary(p) else { continue };
            self.triggers(x, &Path(p, vec![]), &format!("Page {}", i + 1), false);
            let holder = match x.get(b"Annots") {
                Ok(Object::Reference(r)) => Path(*r, vec![]),
                _ => Path(p, vec![]).key("Annots"),
            };
            for (k, a) in list(d, x, "Annots").iter().enumerate() {
                let (at, y) = match a {
                    Object::Reference(r) => (Path(*r, vec![]), d.get_dictionary(*r).ok()),
                    o => (holder.at(k), o.as_dict().ok()),
                };
                let Some(y) = y else { continue };
                let kind = name(d, y, "Subtype");
                let title = title(d, y);
                let place = format!("Page {}, {}", i + 1, match &kind[..] {
                    "Link" => "link".into(),
                    "Widget" if title.is_empty() => "form field".into(),
                    "Widget" => format!("form field “{title}”"),
                    _ => "comment".into(),
                });
                self.names.insert(at.0, place.clone());
                if let Some(a) = dict(d, y, "A").cloned() {
                    self.action(&a, &place, false, Cut::Key(at.key("A")));
                }
                self.triggers(y, &at, &place, kind == "Widget");
                match &kind[..] {
                    "FileAttachment" => {
                        if let Ok(v) = y.get(b"FS") {
                            file(String::new(), v, Cut::Annot(p, k), Some(i + 1));
                        }
                    }
                    "Screen" | "Movie" | "Sound" | "RichMedia" | "3D" => self.add(RiskKind::Media, false, "Sound, video or a 3D model, which another program plays", &format!("Page {}", i + 1), "", vec![Cut::Annot(p, k)]),
                    _ => {}
                }
            }
        }
        let live = reach(d, &Object::Dictionary(d.trailer.clone()));
        let ids: BTreeMap<&ObjectId, &Object> = d.objects.iter().filter(|(id, _)| live.contains(id)).collect();
        for (&&id, o) in &ids {
            if let Ok(x) = o.as_dict() {
                // Files that belong to the document, a page or a drawing.
                let af = match x.get(b"AF") {
                    Ok(Object::Reference(r)) => Path(*r, vec![]),
                    _ => Path(id, vec![]).key("AF"),
                };
                for (i, v) in list(d, x, "AF").iter().enumerate() {
                    file(String::new(), v, Cut::Entry(af.clone(), i), None);
                }
                // Bookmarks, and fields that show in several places.
                if !self.names.contains_key(&id) {
                    let field = x.has(b"T") && (x.has(b"FT") || x.has(b"Kids"));
                    let mark = x.has(b"Title") && x.has(b"Parent");
                    if field || mark {
                        let place = if field { format!("Form field “{}”", title(d, x)) } else { format!("Bookmark “{}”", get(d, x, "Title").map(words).unwrap_or_default()) };
                        if let Some(a) = dict(d, x, "A").cloned() {
                            self.action(&a, &place, false, Cut::Key(Path(id, vec![]).key("A")));
                        }
                        self.triggers(x, &Path(id, vec![]), &place, field);
                    }
                }
            }
            if let Object::Stream(Stream { dict: x, .. }) = o {
                if x.has(b"F") && !x.has_type(b"EmbeddedFile") {
                    self.add(RiskKind::Outside, true, "Takes content from a file outside of the document", "Page content or a picture", &self.target(x, "F"), vec![Cut::Key(Path(id, vec![]).key("F"))]);
                }
                if dict(d, x, "Ref").is_some() {
                    let f = dict(d, x, "Ref").map(|r| self.target(r, "F")).unwrap_or_default();
                    self.add(RiskKind::Outside, true, "Can show a page of another document in place of what is here", "Page content", &f, vec![Cut::Key(Path(id, vec![]).key("Ref"))]);
                }
            }
        }
        for (n, v, cuts, page) in files {
            let Some(x) = d.dereference(&v).ok().and_then(|v| v.1.as_dict().ok()) else { continue };
            let real = self.target(&[(b"F".to_vec(), Object::from(x.clone()))].into_iter().collect(), "F");
            let n = if real.is_empty() { n } else { real };
            let risky = n.rsplit('.').next().is_some_and(|e| ["exe", "com", "bat", "cmd", "scr", "msi", "js", "jse", "vbs", "vbe", "wsf", "ps1", "jar", "app", "dmg", "pkg", "sh", "command", "lnk", "hta", "iso", "docm", "xlsm", "pptm"].contains(&&e.to_lowercase()[..]));
            let place = page.map_or("The document".into(), |p| format!("Page {p}"));
            let what = if !x.has(b"EF") { "Names a file outside of the document" } else if risky { "Attached file that can run as a program" } else { "Attached file" };
            let kind = if x.has(b"EF") { RiskKind::File } else { RiskKind::Outside };
            let detail = format!("{n}{}", self.size(x));
            self.add(kind, false, what, &place, &detail, cuts);
        }
        // The form.
        if let Some(form) = dict(d, c, "AcroForm") {
            if form.has(b"XFA") {
                let at = match c.get(b"AcroForm") {
                    Ok(Object::Reference(r)) => Path(*r, vec![]),
                    _ => top.key("AcroForm"),
                };
                self.add(RiskKind::Script, true, "A second form in the XFA format, which can hold scripts and addresses of its own", "The form", "", vec![Cut::Key(at.key("XFA"))]);
            }
        }
        self.out.sort_by_key(|r| (r.0.kind, !r.0.alone));
        Ok(())
    }
}
/// The full name of a form field.
fn title(d: &Document, x: &Dictionary) -> String {
    let (mut parts, mut at) = (vec![], Some(x));
    for _ in 0..32 {
        let Some(x) = at else { break };
        parts.extend(get(d, x, "T").map(words));
        at = dict(d, x, "Parent");
    }
    parts.reverse();
    if x.has(b"FT") || x.has(b"Kids") || x.has(b"Parent") { parts.join(".") } else { String::new() }
}

fn find(d: &Document) -> Result<Vec<(Risk, Vec<Cut>)>> {
    let mut f = Finder { d, out: vec![], names: HashMap::new() };
    f.all()?;
    Ok(f.out)
}
fn walk<'a>(d: &'a mut Document, p: &Path) -> Option<&'a mut Object> {
    let mut o = d.objects.get_mut(&p.0)?;
    for s in &p.1 {
        o = match (s, o) {
            (Step::Key(k), Object::Dictionary(x)) => x.get_mut(k).ok()?,
            (Step::Key(k), Object::Stream(x)) => x.dict.get_mut(k).ok()?,
            (Step::At(i), Object::Array(a)) => a.get_mut(*i)?,
            _ => return None,
        };
    }
    Some(o)
}

impl Doc {
    /// Everything in the document that can do something, the most serious first.
    pub fn risks(&self) -> Result<Vec<Risk>> {
        Ok(find(&self.parsed()?)?.into_iter().map(|r| r.0).collect())
    }
    /// Takes the chosen ones out of the document. What shows on the pages stays.
    pub fn remove_risks(&mut self, ids: &[String]) -> Result<()> {
        if ids.is_empty() {
            bail!("Choose what to remove.");
        }
        self.change("Remove active content", crate::lock::MODIFY, |doc| {
            doc.surgery(|d| {
                let all = find(d)?;
                if !ids.iter().all(|i| all.iter().any(|r| r.0.id == *i)) {
                    bail!("The document has changed since it was checked. Check it again.");
                }
                let mut cuts: Vec<Cut> = all.into_iter().filter(|r| ids.contains(&r.0.id)).flat_map(|r| r.1).collect();
                // From the end of each list to its start, so that the numbers stay right.
                cuts.sort_by_key(|c| std::cmp::Reverse(match c { Cut::Key(_) => usize::MAX, Cut::Pair(_, i) | Cut::Entry(_, i) | Cut::Annot(_, i) => *i }));
                let mut gone = Ids::new();
                let mut notes: BTreeMap<ObjectId, Vec<usize>> = BTreeMap::new();
                for c in &cuts {
                    match c {
                        Cut::Key(p) => {
                            let (Some(Step::Key(k)), up) = (p.1.last().cloned(), Path(p.0, p.1[..p.1.len() - 1].to_vec())) else { continue };
                            match walk(d, &up) {
                                Some(Object::Dictionary(x)) => drop(x.remove(&k)),
                                // Without the name of the file outside, only what is stored here counts.
                                Some(Object::Stream(s)) => [&k[..], b"FFilter", b"FDecodeParms"].iter().for_each(|k| drop(s.dict.remove(k))),
                                _ => {}
                            }
                        }
                        Cut::Pair(p, i) => {
                            if let Some(Object::Array(a)) = walk(d, p) {
                                a.drain(*i..(*i + 2).min(a.len()));
                            }
                        }
                        Cut::Entry(p, i) => {
                            if let Some(Object::Array(a)) = walk(d, p).filter(|a| a.as_array().is_ok_and(|a| *i < a.len())) {
                                a.remove(*i);
                            }
                        }
                        Cut::Annot(p, i) => notes.entry(*p).or_default().push(*i),
                    }
                }
                for (page, which) in notes {
                    crate::file::drop_annots(d, page, &|i| which.contains(&i), &mut gone)?;
                }
                crate::file::purge(d, &gone);
                tidy(d)
            })?;
            doc.scrub = true;
            Ok(())
        })
    }
}
/// Takes lists out that are empty now. Some programs announce attachments or scripts because of them.
fn tidy(d: &mut Document) -> Result<()> {
    let empty: Vec<&str> = {
        let f = Finder { d, out: vec![], names: HashMap::new() };
        let Some(n) = dict(d, d.catalog()?, "Names") else { return Ok(()) };
        ["JavaScript", "EmbeddedFiles"].into_iter().filter(|k| n.get(k.as_bytes()).is_ok_and(|t| f.tree(t, Path((0, 0), vec![])).is_empty())).collect()
    };
    if empty.is_empty() {
        return Ok(());
    }
    let mut n = dict(d, d.catalog()?, "Names").cloned().unwrap_or_default();
    empty.iter().for_each(|k| drop(n.remove(k.as_bytes())));
    let c = d.catalog_mut()?;
    c.set("Names", n);
    if empty.contains(&"EmbeddedFiles") {
        // The cover sheet of a collection of files has nothing left to show.
        c.remove(b"Collection");
    }
    Ok(())
}

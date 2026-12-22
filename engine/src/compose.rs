//! Sets text, Markdown, simple HTML and tables of values on new pages.
use crate::fonts::{Glyph, Look, Subset};
use crate::objects::Picture;
use crate::{ffi::*, wide, Doc, Engine, Rect};
use anyhow::{bail, Result};
use fontdb::ID;
use lopdf::{dictionary, Object};
use scraper::{ElementRef, Html, Node};
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use unicode_bidi::{BidiInfo, Level};

/// How the pages should look.
#[derive(Clone, serde::Deserialize)]
#[serde(default)]
pub struct Paper {
    /// In points.
    pub w: f32,
    pub h: f32,
    pub margin: f32,
    pub family: String,
    /// Size of normal text.
    pub size: f32,
    pub numbers: bool,
    /// The margin around pictures that fill a page.
    pub edge: f32,
}
impl Default for Paper {
    fn default() -> Self {
        Paper { w: 595.28, h: 841.89, margin: 62.0, family: "Arial".into(), size: 11.0, numbers: true, edge: 0.0 }
    }
}
#[derive(Clone, Copy, PartialEq)]
pub enum Source {
    Text,
    Markdown,
    Html,
    Values,
}
impl Source {
    pub fn from_ending(s: &str) -> Option<Source> {
        Some(match s.to_ascii_lowercase().as_str() {
            "txt" | "text" | "log" => Source::Text,
            "md" | "markdown" => Source::Markdown,
            "html" | "htm" | "xhtml" => Source::Html,
            "csv" | "tsv" => Source::Values,
            _ => return None,
        })
    }
}

type Rgb = [u8; 3];
const INK: Rgb = [28, 28, 30];
const GREY: Rgb = [110, 110, 118];
const LINK: Rgb = [20, 90, 170];
const LINE: Rgb = [200, 200, 206];
const SHADE: Rgb = [244, 244, 246];

#[derive(Clone, PartialEq, Debug)]
struct Style {
    size: f32,
    bold: bool,
    italic: bool,
    mono: bool,
    color: Rgb,
    under: bool,
    strike: bool,
    shade: bool,
    /// Raised or lowered, in parts of the size.
    shift: f32,
    link: Option<Rc<str>>,
}
#[derive(Clone, Debug)]
struct Span {
    text: String,
    style: Style,
}
#[derive(Clone, Copy, PartialEq, Debug)]
enum Side {
    Start,
    Center,
    End,
}
/// A paragraph.
#[derive(Clone, Debug)]
struct Par {
    spans: Vec<Span>,
    /// 1 to 6 for headings.
    level: usize,
    before: f32,
    after: f32,
    indent: f32,
    /// What stands in front of a list item.
    sign: Option<String>,
    side: Side,
    /// How many quotes it is in.
    quote: usize,
    /// Its line breaks and blanks count, and it has a shaded box.
    code: bool,
    /// Names by which links can find it.
    ids: Vec<String>,
}
struct Grid {
    rows: Vec<Vec<Cell>>,
    /// How many rows at the top are said again on each page.
    head: usize,
    indent: f32,
    size: f32,
    /// It fills the width of the page.
    full: bool,
}
#[derive(Default)]
struct Cell {
    pars: Vec<Par>,
    span: usize,
    head: bool,
}
enum Block {
    Par(Par),
    Grid(Grid),
    Rule(f32),
    Picture { data: Vec<u8>, width: Option<f32>, indent: f32, side: Side },
    Break,
}

/// Glyphs of one font at one place of a line.
struct Piece {
    x: f32,
    w: f32,
    face: ID,
    glyphs: Rc<Vec<Glyph>>,
    style: usize,
    level: Level,
    blank: bool,
}
struct Line {
    pieces: Vec<Piece>,
    /// Without the blanks at the end.
    w: f32,
    size: f32,
    rtl: bool,
}
enum Op {
    Text { x: f32, base: f32, face: ID, size: f32, color: Rgb, items: Vec<(u32, f32)> },
    Fill(Rect, Rgb),
    Picture(Rect, usize),
}
struct Press<'a> {
    fonts: &'a crate::FontStore,
    paper: Paper,
    pages: Vec<Vec<Op>>,
    y: f32,
    subsets: HashMap<ID, Subset>,
    shaped: HashMap<(ID, String), Rc<Vec<Glyph>>>,
    known: HashMap<(char, bool, bool, bool), ID>,
    pictures: Vec<Vec<u8>>,
    links: Vec<(usize, Rect, Rc<str>)>,
    /// Headings: level, text, page and height.
    marks: Vec<(usize, String, usize, f32)>,
    ids: HashMap<String, (usize, f32)>,
}

/// Turns the bytes of a text file into text, whatever its encoding is likely to be.
pub fn read_text(b: &[u8]) -> String {
    let units = |b: &[u8], f: fn([u8; 2]) -> u16| String::from_utf16_lossy(&b.chunks_exact(2).map(|c| f([c[0], c[1]])).collect::<Vec<_>>());
    if let Some(r) = b.strip_prefix(&[0xFF, 0xFE]) {
        return units(r, u16::from_le_bytes);
    }
    if let Some(r) = b.strip_prefix(&[0xFE, 0xFF]) {
        return units(r, u16::from_be_bytes);
    }
    let b = b.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(b);
    match std::str::from_utf8(b) {
        Ok(s) => s.into(),
        // The usual encoding of older Windows programs.
        Err(_) => {
            const HIGH: &str = "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8d}Ž\u{8f}\u{90}‘’“”•–—˜™š›œ\u{9d}žŸ";
            b.iter().map(|&c| if (0x80..0xA0).contains(&c) { HIGH.chars().nth(c as usize - 0x80).unwrap() } else { c as char }).collect()
        }
    }
}

impl Engine {
    /// Makes a document of a text. `folder` is where a page looks for its pictures.
    pub fn typeset(&self, kind: Source, text: &str, folder: Option<&Path>, paper: &Paper) -> Result<Doc> {
        if text.len() > 10 << 20 {
            bail!("This file is too long to be turned into pages.");
        }
        let mut paper = Paper { size: paper.size.clamp(6.0, 36.0), w: paper.w.clamp(144.0, 14400.0), h: paper.h.clamp(144.0, 14400.0), ..paper.clone() };
        paper.margin = paper.margin.clamp(10.0, paper.w.min(paper.h) / 3.0);
        let mut title = String::new();
        let blocks = match kind {
            Source::Text => plain(text, &mut paper),
            Source::Values => values(text, &mut paper)?,
            Source::Html => {
                let mut r = Reader::new(&paper, folder);
                r.html(text, &mut title);
                r.blocks
            }
            Source::Markdown => {
                use pulldown_cmark::{html, Options, Parser};
                let o = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_FOOTNOTES | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS | Options::ENABLE_HEADING_ATTRIBUTES;
                let mut s = String::new();
                html::push_html(&mut s, Parser::new_ext(text, o));
                let mut r = Reader::new(&paper, folder);
                r.html(&s, &mut title);
                r.blocks
            }
        };
        let mut press = Press { fonts: self.fonts(), paper, pages: vec![vec![]], y: 0.0, subsets: HashMap::new(), shaped: HashMap::new(), known: HashMap::new(), pictures: vec![], links: vec![], marks: vec![], ids: HashMap::new() };
        press.y = press.paper.margin;
        for i in 0..blocks.len() {
            press.block(&blocks[i], blocks.get(i + 1))?;
        }
        press.number()?;
        if title.is_empty() {
            title = press.marks.first().map(|m| m.1.clone()).unwrap_or_default();
        }
        press.print(self, &title)
    }
}

/// Text without any marks. Its lines stay as they are.
fn plain(text: &str, paper: &mut Paper) -> Vec<Block> {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let lines: Vec<String> = text.trim_end().split('\n').map(|l| tabs(l.trim_end(), 8)).collect();
    // Columns that are made with blanks need letters of equal width.
    let columns = lines.iter().filter(|l| l.trim_start().contains("   ") || l.contains(|c| matches!(c, '\u{2500}'..='\u{257f}' | '|'))).count();
    let mono = columns * 8 > lines.len().max(8);
    let mut size = paper.size;
    if mono {
        let mut long: Vec<usize> = lines.iter().map(|l| l.chars().count()).collect();
        long.sort();
        let most = long[long.len() * 98 / 100].min(160);
        let fits = (paper.w - 2.0 * paper.margin) / (0.602 * most.max(1) as f32);
        size = fits.min(size * 0.9).max(6.5);
    }
    let style = Style { mono, ..Style::new(size) };
    let mut out = vec![];
    for page in lines.join("\n").split('\u{c}') {
        if !out.is_empty() {
            out.push(Block::Break);
        }
        for l in page.split('\n') {
            // A blank keeps the height of an empty line.
            let text = if l.is_empty() { "\u{a0}".to_owned() } else { l.to_owned() };
            out.push(Block::Par(Par { spans: vec![Span { text, style: style.clone() }], ..Par::new() }));
        }
    }
    out
}
fn tabs(l: &str, n: usize) -> String {
    let mut o = String::new();
    let mut at = 0;
    for c in l.chars() {
        if c == '\t' {
            let k = n - at % n;
            o.extend(std::iter::repeat_n(' ', k));
            at += k;
        } else if c >= ' ' || c == '\u{c}' {
            o.push(c);
            at += 1;
        }
    }
    o
}

/// A file with values that are parted by commas, semicolons or tabs.
fn values(text: &str, paper: &mut Paper) -> Result<Vec<Block>> {
    let sample: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).take(30).collect();
    // The sign that parts most lines into the same number of values.
    let score = |c: char| {
        let n: Vec<usize> = sample.iter().map(|l| {
            let mut open = false;
            l.chars().filter(|&x| { open ^= x == '"'; x == c && !open }).count()
        }).collect();
        let first = n.first().copied().unwrap_or(0);
        if first == 0 { 0 } else { n.iter().filter(|x| **x == first).count() * 100 + first.min(50) }
    };
    let sign = [',', ';', '\t', '|'].into_iter().max_by_key(|c| score(*c)).unwrap();
    let mut rows: Vec<Vec<String>> = vec![];
    for r in csv::ReaderBuilder::new().has_headers(false).flexible(true).delimiter(sign as u8).from_reader(text.as_bytes()).records() {
        let Ok(r) = r else { bail!("The values in this file could not be read.") };
        rows.push(r.iter().map(|s| s.trim().to_owned()).collect());
    }
    rows.retain(|r| r.iter().any(|c| !c.is_empty()));
    let n = rows.iter().map(Vec::len).max().unwrap_or(0);
    if n == 0 {
        bail!("There are no values in this file.");
    }
    let number = |s: &str| crate::office::number(s, false).or(crate::office::number(s, true)).is_some();
    let head = rows.len() > 1 && rows[0].iter().all(|c| !number(c));
    let body = &rows[head as usize..];
    let right: Vec<bool> = (0..n).map(|i| {
        let all: Vec<&String> = body.iter().filter_map(|r| r.get(i)).filter(|c| !c.is_empty()).collect();
        !all.is_empty() && all.iter().filter(|c| number(c)).count() * 10 >= all.len() * 9
    }).collect();
    // Many columns need more width and smaller letters.
    let width: usize = (0..n).map(|i| { let mut w: Vec<usize> = rows.iter().filter_map(|r| r.get(i)).map(|c| c.chars().count()).collect(); w.sort(); w.get(w.len() * 9 / 10).copied().unwrap_or(0).min(40) + 3 }).sum();
    let need = |size: f32| width as f32 * size * 0.52;
    if paper.w < paper.h && need(paper.size * 0.8) > paper.w - 2.0 * paper.margin {
        (paper.w, paper.h) = (paper.h, paper.w);
        paper.margin = paper.margin.min(42.0);
    }
    let room = paper.w - 2.0 * paper.margin;
    let size = (paper.size * 0.9 * (room / need(paper.size * 0.9)).min(1.0)).max(6.0);
    let rows = rows.iter().enumerate().map(|(k, r)| (0..n).map(|i| {
        let first = head && k == 0;
        let text = r.get(i).cloned().unwrap_or_default();
        let pars = text.split('\n').filter(|t| !t.is_empty()).map(|t| Par { spans: vec![Span { text: t.into(), style: Style { bold: first, ..Style::new(size) } }], side: if right[i] { Side::End } else { Side::Start }, ..Par::new() }).collect();
        Cell { pars, span: 1, head: first }
    }).collect()).collect();
    Ok(vec![Block::Grid(Grid { rows, head: head as usize, indent: 0.0, size, full: false })])
}

impl Style {
    fn new(size: f32) -> Style {
        Style { size, bold: false, italic: false, mono: false, color: INK, under: false, strike: false, shade: false, shift: 0.0, link: None }
    }
}
impl Par {
    fn new() -> Par {
        Par { spans: vec![], level: 0, before: 0.0, after: 0.0, indent: 0.0, sign: None, side: Side::Start, quote: 0, code: false, ids: vec![] }
    }
}

/// Reads HTML into blocks.
struct Reader<'a> {
    size: f32,
    folder: Option<&'a Path>,
    blocks: Vec<Block>,
    /// The paragraph that is being filled.
    now: Vec<Span>,
    ids: Vec<String>,
    names: HashMap<String, usize>,
}
/// What a paragraph takes over from the elements around it.
#[derive(Clone)]
struct Around {
    style: Style,
    indent: f32,
    side: Side,
    quote: usize,
    level: usize,
    pre: bool,
    sign: Option<String>,
    /// How deep in lists.
    lists: usize,
}
impl<'a> Reader<'a> {
    fn new(paper: &Paper, folder: Option<&'a Path>) -> Reader<'a> {
        Reader { size: paper.size, folder, blocks: vec![], now: vec![], ids: vec![], names: HashMap::new() }
    }
    fn html(&mut self, s: &str, title: &mut String) {
        let doc = Html::parse_document(s);
        let mut at = Around { style: Style::new(self.size), indent: 0.0, side: Side::Start, quote: 0, level: 0, pre: false, sign: None, lists: 0 };
        for e in doc.root_element().descendent_elements() {
            if e.value().name() == "title" && title.is_empty() {
                *title = e.text().collect::<String>().split_whitespace().collect::<Vec<_>>().join(" ");
            }
        }
        let body = doc.root_element().child_elements().find(|e| e.value().name() == "body");
        if let Some(b) = body {
            self.children(b, &mut at);
            self.close(&mut at);
        }
    }
    fn children(&mut self, e: ElementRef, at: &mut Around) {
        for c in e.children() {
            match c.value() {
                Node::Text(t) => self.text(t, at),
                Node::Element(_) => {
                    if let Some(c) = ElementRef::wrap(c) {
                        self.element(c, at);
                    }
                }
                _ => {}
            }
        }
    }
    fn text(&mut self, t: &str, at: &Around) {
        let text = if at.pre {
            t.replace("\r\n", "\n")
        } else {
            // Several blanks and line ends count as one blank.
            let mut o = String::new();
            let mut blank = self.now.last().is_none_or(|s| s.text.ends_with([' ', '\n']));
            for c in t.chars() {
                if matches!(c, ' ' | '\t' | '\n' | '\r' | '\u{c}') {
                    if !blank {
                        o.push(' ');
                    }
                    blank = true;
                } else {
                    o.push(c);
                    blank = false;
                }
            }
            o
        };
        if !text.is_empty() {
            self.now.push(Span { text, style: at.style.clone() });
        }
    }
    /// Ends the paragraph that is being filled.
    fn close(&mut self, at: &mut Around) {
        let mut spans = std::mem::take(&mut self.now);
        if at.pre {
            if let Some(s) = spans.last_mut().filter(|s| s.text.ends_with('\n')) {
                s.text.pop();
            }
        } else if let Some(s) = spans.last_mut() {
            s.text.truncate(s.text.trim_end_matches([' ', '\n']).len());
        }
        spans.retain(|s| !s.text.is_empty());
        if spans.is_empty() && at.sign.is_none() {
            return;
        }
        let s = self.size;
        let (before, after) = match at.level {
            0 if at.lists > 0 => (0.0, 0.3 * s),
            0 => (0.0, 0.75 * s),
            1 => (1.5 * s, 0.7 * s),
            2 => (1.4 * s, 0.5 * s),
            _ => (1.1 * s, 0.4 * s),
        };
        if spans.is_empty() {
            spans.push(Span { text: "\u{a0}".into(), style: at.style.clone() });
        }
        self.blocks.push(Block::Par(Par { spans, level: at.level, before, after, indent: at.indent, sign: at.sign.take(), side: at.side, quote: at.quote, code: at.pre, ids: std::mem::take(&mut self.ids) }));
    }
    /// More space below the last paragraph, after a list.
    fn loosen(&mut self) {
        if let Some(Block::Par(p)) = self.blocks.last_mut() {
            p.after = p.after.max(0.75 * self.size);
        }
    }
    fn element(&mut self, e: ElementRef, at: &mut Around) {
        let v = e.value();
        let mut inner = at.clone();
        inner.sign = None;
        if let Some(id) = v.id().or(if v.name() == "a" { v.attr("name") } else { None }) {
            self.ids.push(id.to_owned());
        }
        css(v.attr("style").unwrap_or_default(), &mut inner, self.size);
        if v.attr("hidden").is_some() || v.attr("style").is_some_and(|s| s.replace(' ', "").contains("display:none")) {
            return;
        }
        match v.attr("align") {
            Some("center") => inner.side = Side::Center,
            Some("right") => inner.side = Side::End,
            _ => {}
        }
        let s = &mut inner.style;
        match v.name() {
            "script" | "style" | "noscript" | "template" | "head" | "title" | "svg" | "math" | "iframe" | "object" | "video" | "audio" | "canvas" | "select" | "textarea" | "button" => {}
            "br" => {
                let style = at.style.clone();
                self.now.push(Span { text: "\n".into(), style });
            }
            "hr" => {
                self.close(at);
                self.blocks.push(Block::Rule(at.indent));
            }
            "b" | "strong" => {
                s.bold = true;
                self.children(e, &mut inner);
            }
            "i" | "em" | "cite" | "var" | "dfn" => {
                s.italic = true;
                self.children(e, &mut inner);
            }
            "u" | "ins" => {
                s.under = true;
                self.children(e, &mut inner);
            }
            "s" | "del" | "strike" => {
                s.strike = true;
                self.children(e, &mut inner);
            }
            "mark" => {
                s.shade = true;
                self.children(e, &mut inner);
            }
            "small" => {
                s.size *= 0.85;
                self.children(e, &mut inner);
            }
            "sup" if v.has_class("footnote-definition-label", scraper::CaseSensitivity::CaseSensitive) => {}
            "sup" | "sub" => {
                s.shift = if v.name() == "sup" { 0.35 } else { -0.15 } * s.size;
                s.size *= 0.7;
                self.children(e, &mut inner);
            }
            "code" | "kbd" | "samp" | "tt" => {
                if !at.pre {
                    s.mono = true;
                    s.size *= 0.92;
                    s.shade = true;
                }
                self.children(e, &mut inner);
            }
            "a" => {
                if let Some(h) = v.attr("href").map(str::trim).filter(|h| h.starts_with('#') && h.len() > 1 || crate::export::safe_link(h)) {
                    s.link = Some(h.into());
                    s.color = LINK;
                }
                self.children(e, &mut inner);
            }
            "img" => self.picture(e, at),
            "input" => {
                if v.attr("type") == Some("checkbox") {
                    // The box takes the place of the sign of the list item.
                    let t = if v.attr("checked").is_some() { "\u{2611}" } else { "\u{2610}" };
                    if at.sign.is_some() { at.sign = Some(t.into()) } else { self.text(&format!("{t} "), at) }
                }
            }
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                self.close(at);
                let n = v.name().as_bytes()[1] as usize - 48;
                inner.level = n;
                inner.style = Style { bold: true, size: self.size * [2.0, 1.55, 1.28, 1.1, 1.0, 0.92][n - 1], color: inner.style.color, ..Style::new(0.0) };
                // The names that Markdown pages use in links to headings.
                let words: String = e.text().collect::<String>().to_lowercase().chars().filter_map(|c| if c.is_alphanumeric() || c == '-' || c == '_' { Some(c) } else if c == ' ' { Some('-') } else { None }).collect();
                let k = self.names.entry(words.clone()).or_default();
                self.ids.push(if *k > 0 { format!("{words}-{k}") } else { words });
                *k += 1;
                self.children(e, &mut inner);
                self.close(&mut inner);
            }
            "pre" => {
                self.close(at);
                inner.pre = true;
                inner.style = Style { mono: true, size: self.size * 0.86, ..Style::new(0.0) };
                self.children(e, &mut inner);
                self.close(&mut inner);
            }
            "blockquote" => {
                self.close(at);
                inner.quote += 1;
                inner.indent += 1.5 * self.size;
                inner.style.color = [75, 75, 82];
                self.children(e, &mut inner);
                self.close(&mut inner);
                self.loosen();
            }
            "ul" | "ol" | "menu" => {
                self.close(at);
                let mut n: i64 = v.attr("start").and_then(|s| s.parse().ok()).unwrap_or(1);
                let step = if v.name() == "ol" { 2.1 } else { 1.6 } * self.size;
                for c in e.child_elements() {
                    if c.value().name() != "li" {
                        // Lists that are written directly inside of a list belong to the item before.
                        inner.indent = at.indent + step;
                        self.element(c, &mut inner);
                        continue;
                    }
                    n = c.value().attr("value").and_then(|s| s.parse().ok()).unwrap_or(n);
                    let mut item = Around { indent: at.indent + step, lists: at.lists + 1, ..inner.clone() };
                    item.sign = Some(if v.name() == "ol" { format!("{}.", count(n, v.attr("type").unwrap_or("1"))) } else { ["•", "–", "▪"][at.lists.min(2)].into() });
                    css(c.value().attr("style").unwrap_or_default(), &mut item, self.size);
                    self.ids.extend(c.value().id().map(str::to_owned));
                    self.children(c, &mut item);
                    self.close(&mut item);
                    n += 1;
                }
                if at.lists == 0 {
                    self.loosen();
                }
            }
            "dt" => {
                self.close(at);
                inner.style.bold = true;
                inner.lists += 1;
                self.children(e, &mut inner);
                self.close(&mut inner);
            }
            "dd" => {
                self.close(at);
                inner.indent += 2.0 * self.size;
                self.children(e, &mut inner);
                self.close(&mut inner);
            }
            "table" => {
                self.close(at);
                self.table(e, at);
            }
            "p" | "div" | "section" | "article" | "main" | "header" | "footer" | "nav" | "aside" | "figure" | "figcaption" | "address" | "form" | "fieldset" | "details" | "summary" | "center" | "dl" | "li" | "tr" | "legend" | "body" => {
                // The first paragraph of a list item stands next to the sign.
                let first = self.now.iter().all(|s| s.text.trim().is_empty());
                let sign = if first { at.sign.take() } else { None };
                if first { self.now.clear() } else { self.close(at) }
                inner.sign = sign;
                if v.has_class("footnote-definition", scraper::CaseSensitivity::CaseSensitive) {
                    // The number stands in front of the note.
                    let number = e.child_elements().next().map(|c| c.text().collect::<String>()).unwrap_or_default();
                    inner.sign = Some(format!("{number}."));
                    inner.indent += 1.8 * self.size;
                    inner.style.size = 0.9 * self.size;
                }
                match v.name() {
                    "center" => inner.side = Side::Center,
                    "figcaption" => (inner.style.size, inner.style.color) = (self.size * 0.9, GREY),
                    _ => {}
                }
                self.children(e, &mut inner);
                self.close(&mut inner);
                at.sign = inner.sign;
            }
            _ => self.children(e, &mut inner),
        }
    }
    fn picture(&mut self, e: ElementRef, at: &mut Around) {
        let v = e.value();
        let src = v.attr("src").unwrap_or_default().trim();
        let data = if let Some((_, b)) = src.strip_prefix("data:").and_then(|s| s.split_once(";base64,")) {
            unbase64(b)
        } else if src.contains("://") || src.starts_with("//") {
            // Nothing is fetched from the web.
            None
        } else {
            // Only files in the folder of the page and below it.
            let name = percent(src.split(['?', '#']).next().unwrap_or_default());
            let inside = |f: &Path| {
                let (f, p) = (f.canonicalize().ok()?, f.join(&name).canonicalize().ok()?);
                (p.starts_with(&f) && p.metadata().is_ok_and(|m| m.is_file() && m.len() < 200 << 20)).then(|| std::fs::read(p).ok())?
            };
            self.folder.and_then(inside)
        };
        match data.filter(|d| Picture::read(d).is_ok()) {
            Some(data) => {
                let sign = at.sign.take();
                self.close(at);
                at.sign = sign;
                let width = v.attr("width").and_then(|w| w.trim_end_matches("px").parse::<f32>().ok()).map(|w| w * 0.75);
                self.blocks.push(Block::Picture { data, width, indent: at.indent, side: at.side });
            }
            None => {
                if let Some(t) = v.attr("alt").filter(|t| !t.trim().is_empty()) {
                    let style = Style { italic: true, color: GREY, ..at.style.clone() };
                    self.now.push(Span { text: format!("[{}]", t.trim()), style });
                }
            }
        }
    }
    fn table(&mut self, e: ElementRef, at: &Around) {
        let mut rows = vec![];
        let mut head = 0;
        let mut todo: Vec<(ElementRef, bool)> = e.child_elements().map(|c| (c, false)).collect();
        todo.reverse();
        let size = self.size * 0.92;
        while let Some((c, top)) = todo.pop() {
            match c.value().name() {
                "thead" | "tbody" | "tfoot" => {
                    let top = c.value().name() == "thead";
                    let mut more: Vec<_> = c.child_elements().map(|c| (c, top)).collect();
                    more.reverse();
                    todo.extend(more);
                }
                "caption" => {
                    let mut a = Around { style: Style { size, color: GREY, ..at.style.clone() }, sign: None, ..at.clone() };
                    self.children(c, &mut a);
                    self.close(&mut a);
                }
                "tr" => {
                    let mut row = vec![];
                    for c in c.child_elements().filter(|c| matches!(c.value().name(), "td" | "th")) {
                        let th = c.value().name() == "th";
                        let mut a = Around { style: Style { size, bold: th, ..Style::new(size) }, indent: 0.0, side: Side::Start, quote: 0, level: 0, pre: false, sign: None, lists: 0 };
                        match c.value().attr("align") {
                            Some("center") => a.side = Side::Center,
                            Some("right") => a.side = Side::End,
                            _ => {}
                        }
                        css(c.value().attr("style").unwrap_or_default(), &mut a, self.size);
                        // Reads the cell as if it were a page of its own.
                        let (blocks, now) = (std::mem::take(&mut self.blocks), std::mem::take(&mut self.now));
                        self.children(c, &mut a);
                        self.close(&mut a);
                        self.now = now;
                        let mut pars: Vec<Par> = vec![];
                        for b in std::mem::replace(&mut self.blocks, blocks) {
                            match b {
                                Block::Par(p) => pars.push(p),
                                Block::Grid(g) => pars.extend(g.rows.into_iter().flatten().flat_map(|c| c.pars)),
                                _ => {}
                            }
                        }
                        if let Some(p) = pars.last_mut() {
                            p.after = 0.0;
                        }
                        if let Some(p) = pars.first_mut() {
                            p.before = 0.0;
                        }
                        row.push(Cell { pars, span: c.value().attr("colspan").and_then(|s| s.parse().ok()).unwrap_or(1).clamp(1, 100), head: th });
                    }
                    if !row.is_empty() {
                        if (top || row.iter().all(|c| c.head)) && head == rows.len() {
                            head += 1;
                        }
                        rows.push(row);
                    }
                }
                _ => {}
            }
        }
        if !rows.is_empty() {
            let head = if head == rows.len() { 0 } else { head };
            self.blocks.push(Block::Grid(Grid { rows, head, indent: at.indent, size, full: e.value().attr("width") == Some("100%") }));
        }
    }
}
/// The few settings that are understood inside of a tag.
fn css(s: &str, at: &mut Around, base: f32) {
    for (k, v) in s.split(';').filter_map(|p| p.split_once(':')) {
        let v = v.trim().to_ascii_lowercase();
        match k.trim().to_ascii_lowercase().as_str() {
            "text-align" => at.side = match &v[..] { "center" => Side::Center, "right" | "end" => Side::End, _ => Side::Start },
            "font-weight" => at.style.bold = v == "bold" || v == "bolder" || v.parse::<f32>().is_ok_and(|n| n >= 600.0),
            "font-style" => at.style.italic = v == "italic" || v == "oblique",
            "text-decoration" => (at.style.under, at.style.strike) = (v.contains("underline"), v.contains("line-through")),
            "color" => {
                let hex = |a: usize, b: usize| v.get(a..b).and_then(|h| u8::from_str_radix(h, 16).ok());
                let c = if v.len() == 7 { [hex(1, 3), hex(3, 5), hex(5, 7)] } else if v.len() == 4 { [hex(1, 2), hex(2, 3), hex(3, 4)].map(|c| c.map(|c| c * 17)) } else { [None; 3] };
                if let (true, [Some(r), Some(g), Some(b)]) = (v.starts_with('#'), c) {
                    at.style.color = [r, g, b];
                }
            }
            "font-size" => {
                let n = |unit: &str| v.strip_suffix(unit).and_then(|n| n.trim().parse::<f32>().ok());
                let size = n("pt").or(n("px").map(|n| n * 0.75)).or(n("rem").or(n("em")).map(|n| n * base)).or(n("%").map(|n| n * base / 100.0));
                at.style.size = size.unwrap_or(at.style.size).clamp(4.0, 144.0);
            }
            _ => {}
        }
    }
}
/// The number of a list item in the way that the list counts.
fn count(n: i64, kind: &str) -> String {
    let letters = || {
        let (mut n, mut s) = (n, String::new());
        while n > 0 {
            s.insert(0, (b'a' + ((n - 1) % 26) as u8) as char);
            n = (n - 1) / 26;
        }
        s
    };
    let roman = || {
        let (mut n, mut s) = (n, String::new());
        for (v, t) in [(1000, "m"), (900, "cm"), (500, "d"), (400, "cd"), (100, "c"), (90, "xc"), (50, "l"), (40, "xl"), (10, "x"), (9, "ix"), (5, "v"), (4, "iv"), (1, "i")] {
            while n >= v {
                s.push_str(t);
                n -= v;
            }
        }
        s
    };
    match kind {
        _ if !(1..4000).contains(&n) => n.to_string(),
        "a" => letters(),
        "A" => letters().to_uppercase(),
        "i" => roman(),
        "I" => roman().to_uppercase(),
        _ => n.to_string(),
    }
}
fn unbase64(s: &str) -> Option<Vec<u8>> {
    let (mut n, mut bits, mut out) = (0u32, 0, vec![]);
    for c in s.bytes().filter(|c| !c.is_ascii_whitespace() && *c != b'=') {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            _ => return None,
        };
        n = n << 6 | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((n >> bits) as u8);
        }
    }
    Some(out)
}
fn percent(s: &str) -> String {
    let b = s.as_bytes();
    let (mut o, mut i) = (vec![], 0);
    while i < b.len() {
        let code = if b[i] == b'%' { s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok()) } else { None };
        o.push(code.unwrap_or(b[i]));
        i += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&o).into_owned()
}

impl Press<'_> {
    fn bottom(&self) -> f32 {
        self.paper.h - self.paper.margin
    }
    fn turn(&mut self) {
        self.pages.push(vec![]);
        self.y = self.paper.margin;
    }
    fn face(&mut self, c: char, s: &Style) -> Result<ID> {
        let key = (c, s.bold, s.italic, s.mono);
        if let Some(&f) = self.known.get(&key) {
            return Ok(f);
        }
        let mono = if cfg!(target_os = "macos") { "Menlo" } else { "Consolas" };
        let l = Look { family: if s.mono { mono.into() } else { self.paper.family.clone() }, bold: s.bold, italic: s.italic, mono: s.mono, serif: false };
        let first = self.fonts.pick(&l)?;
        // A sign that no font has is drawn as an empty box.
        let f = self.fonts.for_char(first, c, &l).unwrap_or(first);
        self.known.insert(key, f);
        Ok(f)
    }
    fn shape(&mut self, face: ID, text: &str) -> Result<Rc<Vec<Glyph>>> {
        let key = (face, text.to_owned());
        if let Some(g) = self.shaped.get(&key) {
            return Ok(g.clone());
        }
        let g = Rc::new(self.fonts.shape(face, text, None)?);
        if text.len() < 64 {
            self.shaped.insert(key, g.clone());
        }
        Ok(g)
    }

    /// Breaks text into lines of this width.
    fn lines(&mut self, spans: &[Span], width: f32) -> Result<Vec<Line>> {
        let mut out = vec![];
        let mut text = String::new();
        // The style of each byte.
        let mut looks: Vec<usize> = vec![];
        for (i, s) in spans.iter().enumerate() {
            for c in s.text.chars().filter(|c| *c >= ' ' || matches!(c, '\n' | '\t')) {
                let c = if c == '\t' { ' ' } else { c };
                text.push(c);
                looks.extend(std::iter::repeat_n(i, c.len_utf8()));
            }
        }
        let bidi = BidiInfo::new(&text, None);
        let mut breaks: Vec<(usize, bool)> = unicode_linebreak::linebreaks(&text).map(|(i, o)| (i, o == unicode_linebreak::BreakOpportunity::Mandatory)).collect();
        if breaks.last().is_none_or(|b| b.0 < text.len()) {
            breaks.push((text.len(), true));
        }
        let rtl_at = |i: usize| bidi.paragraphs.iter().find(|p| p.range.contains(&i)).is_some_and(|p| p.level.is_rtl());
        let mut line: Vec<Piece> = vec![];
        let mut used = 0.0;
        let mut from = 0;
        let mut start = 0;
        let mut end_line = |line: &mut Vec<Piece>, used: &mut f32, start: usize| {
            let mut pieces = std::mem::take(line);
            let size = pieces.iter().map(|p| spans[p.style].style.size).fold(0.0, f32::max);
            let size = if size > 0.0 { size } else { spans.first().map_or(10.0, |s| s.style.size) };
            while pieces.last().is_some_and(|p| p.blank) {
                pieces.pop();
            }
            let levels: Vec<Level> = pieces.iter().map(|p| p.level).collect();
            let order = BidiInfo::reorder_visual(&levels);
            let mut x = 0.0;
            for i in order {
                pieces[i].x = x;
                x += pieces[i].w;
            }
            *used = 0.0;
            out.push(Line { pieces, w: x, size, rtl: rtl_at(start) });
        };
        for (to, hard) in breaks {
            let part = &text[from..to];
            let word = part.trim_end_matches([' ', '\n', '\u{2028}']);
            let mut pieces = self.pieces(word, from, &looks, &bidi.levels, spans, false)?;
            let w: f32 = pieces.iter().map(|p| p.w).sum();
            if used + w > width + 0.01 && !line.is_empty() {
                end_line(&mut line, &mut used, start);
                start = from;
            }
            if w > width {
                // A word that is longer than a line is broken between letters.
                let mut a = 0;
                while a < word.len() {
                    // Single letters give a first guess, which is then made shorter until it fits.
                    let (mut b, mut sum) = (a, used);
                    for (i, c) in word[a..].char_indices() {
                        sum += self.pieces(&word[a + i..a + i + c.len_utf8()], from + a + i, &looks, &bidi.levels, spans, false)?.iter().map(|p| p.w).sum::<f32>();
                        if sum > width && b > a {
                            break;
                        }
                        b = a + i + c.len_utf8();
                    }
                    let mut best;
                    loop {
                        best = self.pieces(&word[a..b], from + a, &looks, &bidi.levels, spans, false)?;
                        let last = word[a..b].char_indices().next_back().map_or(0, |c| c.0);
                        if last == 0 || used + best.iter().map(|p| p.w).sum::<f32>() <= width {
                            break;
                        }
                        b = a + last;
                    }
                    used += best.iter().map(|p| p.w).sum::<f32>();
                    line.append(&mut best);
                    a = b;
                    if a < word.len() {
                        end_line(&mut line, &mut used, start);
                        start = from + a;
                    }
                }
            } else {
                used += w;
                line.append(&mut pieces);
            }
            let blanks = &part[word.len()..].trim_end_matches(['\n', '\u{2028}']);
            if !blanks.is_empty() {
                let mut p = self.pieces(blanks, from + word.len(), &looks, &bidi.levels, spans, true)?;
                used += p.iter().map(|p| p.w).sum::<f32>();
                line.append(&mut p);
            }
            if hard {
                end_line(&mut line, &mut used, start);
                start = to;
            }
            from = to;
        }
        Ok(out)
    }
    /// Shapes a part of the text, which may use several fonts.
    fn pieces(&mut self, s: &str, at: usize, looks: &[usize], levels: &[Level], spans: &[Span], blank: bool) -> Result<Vec<Piece>> {
        let mut out: Vec<Piece> = vec![];
        let mut run: Option<(usize, ID, usize, Level)> = None;
        let mut done = |me: &mut Self, r: (usize, ID, usize, Level), end: usize| -> Result<()> {
            let glyphs = me.shape(r.1, &s[r.0..end])?;
            let w = glyphs.iter().map(|g| g.adv).sum::<f32>() * spans[r.2].style.size;
            out.push(Piece { x: 0.0, w, face: r.1, glyphs, style: r.2, level: r.3, blank });
            Ok(())
        };
        for (i, c) in s.char_indices() {
            let (look, level) = (looks[at + i], levels[at + i]);
            // Marks stay with the letter before them.
            let mark = matches!(c as u32, 0x300..=0x36F | 0x200C | 0x200D | 0xFE00..=0xFE0F);
            let face = match run {
                Some(r) if mark && r.2 == look => r.1,
                _ => self.face(c, &spans[look].style)?,
            };
            match run {
                Some(r) if (r.1, r.2, r.3) == (face, look, level) => {}
                _ => {
                    if let Some(r) = run {
                        done(self, r, i)?;
                    }
                    run = Some((i, face, look, level));
                }
            }
        }
        if let Some(r) = run {
            done(self, r, s.len())?;
        }
        Ok(out)
    }
    /// Draws a line whose left edge is at x.
    fn draw(&mut self, l: &Line, spans: &[Span], x: f32, base: f32) {
        let page = self.pages.len() - 1;
        let mut order: Vec<&Piece> = l.pieces.iter().collect();
        order.sort_by(|a, b| a.x.total_cmp(&b.x));
        for p in order {
            let s = &spans[p.style].style;
            let (left, b) = (x + p.x, base - s.shift);
            if s.shade {
                self.pages[page].push(Op::Fill(Rect { x: left - 0.5, y: b - 0.88 * s.size, w: p.w + 1.0, h: 1.18 * s.size }, if s.mono { [238, 238, 242] } else { [255, 240, 160] }));
            }
            if s.under || s.strike {
                let y = if s.under { b + 0.12 * s.size } else { b - 0.28 * s.size };
                self.pages[page].push(Op::Fill(Rect { x: left, y, w: p.w, h: (0.055 * s.size).max(0.4) }, s.color));
            }
            if let Some(link) = &s.link {
                let r = Rect { x: left, y: b - 0.85 * s.size, w: p.w, h: 1.1 * s.size };
                match self.links.last_mut().filter(|k| k.0 == page && k.2 == *link && (k.1.y - r.y).abs() < 0.5 && (k.1.x + k.1.w - r.x).abs() < 1.0) {
                    Some(k) => k.1 = k.1.union(r),
                    None => self.links.push((page, r, link.clone())),
                }
            }
            let sub = self.subsets.entry(p.face).or_default();
            let mut at = left;
            let mut items = vec![];
            for g in p.glyphs.iter() {
                items.push((sub.cid(g), at + g.dx * s.size, g.dy * s.size));
                at += g.adv * s.size;
            }
            // Text of one look stays in one piece, so that it is easy to edit later.
            for (k, gx, dy) in items {
                match self.pages[page].last_mut() {
                    Some(Op::Text { base: o, face, size, color, items, .. }) if *face == p.face && *size == s.size && *color == s.color && (*o - (b - dy)).abs() < 0.01 => items.push((k, gx)),
                    _ => self.pages[page].push(Op::Text { x: gx, base: b - dy, face: p.face, size: s.size, color: s.color, items: vec![(k, gx)] }),
                }
            }
        }
    }
    fn start(side: Side, l: &Line, width: f32) -> f32 {
        match (side, l.rtl) {
            (Side::Center, _) => (width - l.w) / 2.0,
            (Side::End, false) | (Side::Start, true) => width - l.w,
            _ => 0.0,
        }
    }
    /// How far apart lines are.
    fn step(&self, l: &Line, p: &Par) -> f32 {
        l.size * if p.level > 0 { 1.22 } else if p.code { 1.32 } else { 1.42 }
    }

    fn block(&mut self, b: &Block, next: Option<&Block>) -> Result<()> {
        let (left, top) = (self.paper.margin, self.paper.margin);
        let full = self.paper.w - 2.0 * left;
        match b {
            Block::Break => self.turn(),
            Block::Rule(indent) => {
                if self.y + 20.0 > self.bottom() {
                    self.turn();
                }
                let (y, page) = (self.y + 6.0, self.pages.len() - 1);
                self.pages[page].push(Op::Fill(Rect { x: left + indent, y, w: full - indent, h: 0.7 }, LINE));
                self.y += 20.0;
            }
            Block::Picture { data, width, indent, side } => {
                let (w, h) = {
                    let p = Picture::read(data)?;
                    (p.w, p.h)
                };
                let room = full - indent;
                let shown = width.unwrap_or(w * 0.75).min(room).max(1.0);
                let k = (shown / w).min((self.bottom() - top) / h);
                if self.y + h * k > self.bottom() {
                    self.turn();
                }
                let x = left + indent + match side { Side::Start => 0.0, Side::Center => (room - w * k) / 2.0, Side::End => room - w * k };
                let page = self.pages.len() - 1;
                self.pages[page].push(Op::Picture(Rect { x, y: self.y, w: w * k, h: h * k }, self.pictures.len()));
                self.pictures.push(data.clone());
                self.y += h * k + 0.9 * self.paper.size;
            }
            Block::Par(p) => {
                let pad = if p.code { 0.7 * self.paper.size } else { 0.0 };
                let width = full - p.indent - 2.0 * pad;
                let lines = self.lines(&p.spans, width.max(20.0))?;
                let steps: Vec<f32> = lines.iter().map(|l| self.step(l, p)).collect();
                let all: f32 = steps.iter().sum();
                if self.y > top + 0.1 {
                    self.y += p.before;
                }
                // A heading stays with the lines that follow it.
                let more = if p.level > 0 && next.is_some() { 3.2 * self.paper.size } else { 0.0 };
                let two: f32 = steps.iter().take(2).sum();
                let least = if lines.len() < 4 || p.level > 0 { if p.code || p.sign.is_none() && p.level == 0 && lines.len() < 2 { steps[0] } else { all } } else { two };
                if self.y + pad + least + more > self.bottom() && self.y > top + 0.1 {
                    self.turn();
                }
                let page = self.pages.len() - 1;
                for i in &p.ids {
                    self.ids.entry(i.clone()).or_insert((page, self.y));
                }
                if p.level > 0 {
                    let t: String = p.spans.iter().map(|s| s.text.as_str()).collect();
                    self.marks.push((p.level, t.split_whitespace().collect::<Vec<_>>().join(" "), page, self.y));
                }
                self.y += pad;
                let mut first = true;
                for (i, l) in lines.iter().enumerate() {
                    // One line never goes to the next page alone.
                    let alone = i + 2 == lines.len() && i > 1 && self.y + steps[i] + steps[i + 1] > self.bottom();
                    if self.y + steps[i] > self.bottom() + 0.1 || alone {
                        self.turn();
                        self.y += pad;
                        first = true;
                    }
                    let page = self.pages.len() - 1;
                    let last = i + 1 == lines.len() || self.y + steps[i] + steps.get(i + 1).unwrap_or(&0.0) > self.bottom() + 0.1;
                    if p.code {
                        let (a, b) = (if first { pad } else { 0.0 }, if last { pad } else { 0.0 });
                        self.pages[page].push(Op::Fill(Rect { x: left + p.indent, y: self.y - a, w: full - p.indent, h: steps[i] + a + b + 0.2 }, SHADE));
                    }
                    for q in 0..p.quote {
                        let x = left + p.indent - 1.5 * self.paper.size * (p.quote - q) as f32 + 1.0;
                        self.pages[page].push(Op::Fill(Rect { x, y: self.y, w: 2.2, h: steps[i] + if i + 1 == lines.len() { 0.0 } else { 0.2 } }, LINE));
                    }
                    let base = self.y + 0.5 * steps[i] + 0.34 * l.size;
                    let x = left + p.indent + pad;
                    if let (0, Some(s)) = (i, &p.sign) {
                        let style = Style { bold: false, link: None, color: INK, ..Style::new(p.spans[0].style.size) };
                        let spans = [Span { text: s.clone(), style }];
                        let m = self.lines(&spans, 400.0)?;
                        let gap = 0.55 * self.paper.size;
                        let at = if l.rtl { x + width + gap } else { x - gap - m[0].w };
                        self.draw(&m[0], &spans, at, base);
                    }
                    let at = x + Self::start(p.side, l, width) - if l.rtl && p.sign.is_some() { 2.0 * self.paper.size } else { 0.0 };
                    self.draw(l, &p.spans, at, base);
                    self.y += steps[i];
                    first = false;
                }
                self.y += pad + p.after + if p.code { 0.2 * self.paper.size } else { 0.0 };
            }
            Block::Grid(g) => self.grid(g)?,
        }
        Ok(())
    }

    fn grid(&mut self, g: &Grid) -> Result<()> {
        const PAD: f32 = 5.0;
        let n = g.rows.iter().map(|r| r.iter().map(|c| c.span).sum()).max().unwrap_or(1).max(1);
        let full = self.paper.w - 2.0 * self.paper.margin - g.indent;
        // The widest word of each column, and its whole text on one line.
        let (mut least, mut most) = (vec![0.0f32; n], vec![0.0f32; n]);
        let mut wide = vec![];
        for r in g.rows.iter().take(400) {
            let mut at = 0;
            for c in r {
                if c.span > 1 {
                    let w = c.pars.iter().map(|p| Ok(self.lines(&p.spans, f32::MAX)?.iter().map(|l| l.w).fold(0.0, f32::max) + p.indent)).collect::<Result<Vec<f32>>>()?;
                    wide.push((at, c.span, w.into_iter().fold(0.0, f32::max)));
                } else {
                    for p in &c.pars {
                        let w = self.lines(&p.spans, f32::MAX)?.iter().map(|l| l.w).fold(0.0, f32::max);
                        most[at] = most[at].max(w + p.indent);
                        for s in &p.spans {
                            for word in s.text.split_whitespace() {
                                let w = self.lines(&[Span { text: word.into(), style: s.style.clone() }], f32::MAX)?.iter().map(|l| l.w).fold(0.0, f32::max);
                                least[at] = least[at].max(w + p.indent);
                            }
                        }
                    }
                }
                at += c.span;
            }
        }
        // A cell across several columns may need more than they have.
        for (at, span, w) in wide {
            let of = &mut most[at..at + span];
            let lack = w - of.iter().sum::<f32>() - (span - 1) as f32 * 2.0 * PAD;
            of.iter_mut().for_each(|m| *m += lack.max(0.0) / span as f32);
        }
        let room = full - n as f32 * 2.0 * PAD;
        let sum = |v: &[f32]| v.iter().sum::<f32>();
        let widths: Vec<f32> = if sum(&most) <= room {
            let more = if g.full { (room - sum(&most)) / sum(&most).max(0.1) } else { 0.0 };
            most.iter().map(|w| w * (1.0 + more) + 2.0 * PAD + if g.full { 0.0 } else { 0.5 }).collect()
        } else if sum(&least) < room {
            // Columns with little text get all they need, as long as the longest words of the others still fit.
            let mut out = least.clone();
            let mut order: Vec<usize> = (0..n).collect();
            order.sort_by(|a, b| most[*a].total_cmp(&most[*b]));
            let mut spare = room - sum(&least);
            for (k, &i) in order.iter().enumerate() {
                let more = (most[i] - least[i]).min(spare / (n - k) as f32);
                out[i] += more;
                spare -= more;
            }
            out.iter().map(|w| w + 2.0 * PAD).collect()
        } else {
            let part = room / n as f32;
            let small: f32 = least.iter().filter(|w| **w <= part).sum();
            let large: f32 = least.iter().filter(|w| **w > part).sum();
            least.iter().map(|w| if *w <= part { *w } else { w * (room - small) / large.max(0.1) }.max(8.0) + 2.0 * PAD).collect()
        };
        let widths: Vec<f32> = if sum(&widths) > full { widths.iter().map(|w| w * full / sum(&widths)).collect() } else { widths };
        self.y += 0.2 * g.size;
        for k in 0..g.rows.len() {
            self.row(g, k, &widths, PAD)?;
        }
        self.y += 0.9 * self.paper.size;
        Ok(())
    }
    fn row(&mut self, g: &Grid, k: usize, widths: &[f32], pad: f32) -> Result<()> {
        let left = self.paper.margin + g.indent;
        // All lines of each cell with their paragraph and place.
        let mut cells = vec![];
        let mut at = 0;
        for c in &g.rows[k] {
            let to = (at + c.span).min(widths.len());
            let x: f32 = widths[..at.min(to)].iter().sum();
            let w: f32 = widths[at.min(to)..to].iter().sum();
            let mut lines = vec![];
            for (i, p) in c.pars.iter().enumerate() {
                for l in self.lines(&p.spans, (w - 2.0 * pad - p.indent).max(4.0))? {
                    let step = l.size * 1.3;
                    lines.push((i, l, step));
                }
                if let Some(l) = lines.last_mut() {
                    l.2 += p.after;
                }
            }
            cells.push((c, x, w, lines, 0));
            at = to;
        }
        let high = |cells: &[(&Cell, f32, f32, Vec<(usize, Line, f32)>, usize)]| cells.iter().map(|c| c.3[c.4..].iter().map(|l| l.2).sum::<f32>()).fold(1.3 * g.size, f32::max) + 2.0 * pad * 0.8;
        let page_room = self.bottom() - self.paper.margin;
        let mut first = true;
        loop {
            let need = high(&cells);
            let fits = self.y + need <= self.bottom() + 0.1;
            // Only a row that is taller than a page is taken apart.
            if !fits && (need <= 0.8 * page_room || self.y + 0.3 * page_room > self.bottom()) && self.y > self.paper.margin + 0.1 {
                self.turn();
                if first && k >= g.head {
                    for h in 0..g.head {
                        self.row(g, h, widths, pad)?;
                    }
                }
                first = false;
                continue;
            }
            let h = need.min(self.bottom() - self.y);
            let page = self.pages.len() - 1;
            let mut rest = false;
            for c in &mut cells {
                if c.0.head {
                    self.pages[page].push(Op::Fill(Rect { x: left + c.1, y: self.y, w: c.2, h }, SHADE));
                }
                let mut y = self.y + 0.8 * pad;
                let mut seen = None;
                while c.4 < c.3.len() && (y + c.3[c.4].2 <= self.y + h + 0.5 || seen.is_none() && h > 0.7 * page_room) {
                    let (i, l, step) = &c.3[c.4];
                    let p = &c.0.pars[*i];
                    let x = left + c.1 + pad + p.indent;
                    let base = y + 0.65 * l.size + 0.34 * l.size;
                    if let (true, Some(s)) = (c.4 == 0 || c.3[c.4 - 1].0 != *i, &p.sign) {
                        let spans = [Span { text: s.clone(), style: Style::new(g.size) }];
                        let m = self.lines(&spans, 400.0)?;
                        self.draw(&m[0], &spans, x - 4.0 - m[0].w, base);
                    }
                    self.draw(l, &p.spans, x + Self::start(p.side, l, c.2 - 2.0 * pad - p.indent), base);
                    y += step;
                    seen = Some(());
                    c.4 += 1;
                }
                rest |= c.4 < c.3.len();
            }
            // Lines around the cells.
            let line = |x: f32, y: f32, w: f32, h: f32| Op::Fill(Rect { x: x - 0.25, y: y - 0.25, w: w + 0.5, h: h + 0.5 }, LINE);
            let end = cells.last().map_or(0.0, |c| c.1 + c.2);
            let y = self.y;
            let ops = &mut self.pages[page];
            ops.push(line(left, y, end, 0.0));
            ops.push(line(left, y + h, end, 0.0));
            ops.push(line(left, y, 0.0, h));
            cells.iter().for_each(|c| ops.push(line(left + c.1 + c.2, y, 0.0, h)));
            self.y += h;
            if !rest {
                return Ok(());
            }
            self.turn();
        }
    }
    /// Puts the page numbers below the pages.
    fn number(&mut self) -> Result<()> {
        let n = self.pages.len();
        if !self.paper.numbers || n < 2 {
            return Ok(());
        }
        let done = std::mem::take(&mut self.pages);
        for (i, ops) in done.into_iter().enumerate() {
            self.pages.push(ops);
            let spans = [Span { text: (i + 1).to_string(), style: Style { color: GREY, ..Style::new(9.0) } }];
            let l = self.lines(&spans, 200.0)?;
            self.draw(&l[0], &spans, (self.paper.w - l[0].w) / 2.0, self.paper.h - self.paper.margin * 0.5 + 3.0);
        }
        Ok(())
    }

    /// Writes everything into a new document.
    fn print(self, e: &Engine, title: &str) -> Result<Doc> {
        let (w, h) = (self.paper.w, self.paper.h);
        let mut d = e.blank(w, h)?;
        let p = d.p;
        let mut fonts = HashMap::new();
        for (id, s) in &self.subsets {
            fonts.insert(*id, s.embed(self.fonts, p, d.raw.doc, *id)?);
        }
        d.raw.drop_pages();
        for (i, ops) in self.pages.iter().enumerate() {
            unsafe {
                let page = if i == 0 { p.FPDF_LoadPage(d.raw.doc, 0) } else { p.FPDFPage_New(d.raw.doc, i as i32, w as f64, h as f64) };
                if page.is_null() {
                    bail!("The page could not be added.");
                }
                // Everything that is filled lies below the text.
                for o in ops.iter().filter(|o| matches!(o, Op::Fill(..))).chain(ops.iter().filter(|o| matches!(o, Op::Text { .. }))) {
                    match o {
                        Op::Fill(r, c) => {
                            let o = p.FPDFPageObj_CreateNewRect(r.x, h - r.y - r.h, r.w, r.h);
                            p.FPDFPageObj_SetFillColor(o, c[0] as u32, c[1] as u32, c[2] as u32, 255);
                            p.FPDFPath_SetDrawMode(o, FPDF_FILLMODE_WINDING as i32, 0);
                            p.FPDFPage_InsertObject(page, o);
                        }
                        Op::Text { x, base, face, size, color, items } => {
                            let o = p.FPDFPageObj_CreateTextObj(d.raw.doc, fonts[face], *size);
                            let codes: Vec<u32> = items.iter().map(|i| i.0).collect();
                            let pos: Vec<f32> = items[1..].iter().map(|i| i.1 - x).collect();
                            let ok = !o.is_null() && p.FPDFText_SetCharcodes(o, codes.as_ptr(), codes.len() as _) != 0 && (pos.is_empty() || p.FPDFText_SetPositions(o, pos.as_ptr(), pos.len() as _) != 0);
                            if !ok {
                                bail!("The text could not be written.");
                            }
                            p.FPDFPageObj_SetFillColor(o, color[0] as u32, color[1] as u32, color[2] as u32, 255);
                            p.FPDFPageObj_SetMatrix(o, &FS_MATRIX { a: 1.0, b: 0.0, c: 0.0, d: 1.0, e: *x, f: h - base });
                            p.FPDFPage_InsertObject(page, o);
                        }
                        Op::Picture(..) => {}
                    }
                }
                let ok = p.FPDFPage_GenerateContent(page);
                p.FPDF_ClosePage(page);
                if ok == 0 {
                    bail!("The page could not be written.");
                }
            }
        }
        fonts.into_values().for_each(|f| unsafe { p.FPDFFont_Close(f) });
        for (i, ops) in self.pages.iter().enumerate() {
            for o in ops {
                if let Op::Picture(r, k) = o {
                    d.place(i, &Picture::read(&self.pictures[*k])?, *r)?;
                }
            }
        }
        d.raw.drop_pages();
        d.raw.clean = false;
        d.surgery(|f| {
            let pages: Vec<_> = f.page_iter().collect();
            let goal = |(page, y): (usize, f32)| Object::Array(vec![pages[page].into(), "XYZ".into(), Object::Null, (h - y + 6.0).into(), Object::Null]);
            let mut notes: HashMap<usize, Vec<Object>> = HashMap::new();
            for (page, r, to) in &self.links {
                let mut a = dictionary! { "Type" => "Annot", "Subtype" => "Link", "Border" => vec![0.into(), 0.into(), 0.into()], "Rect" => vec![r.x.into(), (h - r.y - r.h).into(), (r.x + r.w).into(), (h - r.y).into()] };
                match to.strip_prefix('#') {
                    Some(id) => match self.ids.get(id).or(self.ids.get(&percent(id))) {
                        Some(g) => a.set("Dest", goal(*g)),
                        None => continue,
                    },
                    None => a.set("A", dictionary! { "S" => "URI", "URI" => Object::string_literal(to.as_bytes()) }),
                }
                let id = f.add_object(a);
                notes.entry(*page).or_default().push(id.into());
            }
            for (page, list) in notes {
                f.get_dictionary_mut(pages[page])?.set("Annots", list);
            }
            // Headings become bookmarks, nested by their level.
            if self.marks.len() > 1 {
                let top = f.new_object_id();
                let ids: Vec<_> = self.marks.iter().map(|_| f.new_object_id()).collect();
                let mut up: Vec<usize> = vec![];
                let mut kids: Vec<Vec<usize>> = vec![vec![]; ids.len()];
                let mut roots = vec![];
                let mut parent = vec![None; ids.len()];
                for (i, m) in self.marks.iter().enumerate() {
                    while up.last().is_some_and(|&u| self.marks[u].0 >= m.0) {
                        up.pop();
                    }
                    parent[i] = up.last().copied();
                    match up.last() {
                        Some(&u) => kids[u].push(i),
                        None => roots.push(i),
                    }
                    up.push(i);
                }
                for (i, m) in self.marks.iter().enumerate() {
                    let line = parent[i].map_or(&roots, |u| &kids[u]);
                    let k = line.iter().position(|x| *x == i).unwrap();
                    let mut o = dictionary! { "Title" => text_object(&m.1), "Parent" => parent[i].map_or(top, |u: usize| ids[u]), "Dest" => goal((m.2, m.3)) };
                    if k > 0 {
                        o.set("Prev", ids[line[k - 1]]);
                    }
                    if let Some(n) = line.get(k + 1) {
                        o.set("Next", ids[*n]);
                    }
                    if let (Some(a), Some(b)) = (kids[i].first(), kids[i].last()) {
                        o.set("First", ids[*a]);
                        o.set("Last", ids[*b]);
                        o.set("Count", kids[i].len() as i64);
                    }
                    f.objects.insert(ids[i], o.into());
                }
                // Everything is open, so all of them count.
                f.objects.insert(top, dictionary! { "Type" => "Outlines", "First" => ids[roots[0]], "Last" => ids[*roots.last().unwrap()], "Count" => ids.len() as i64 }.into());
                f.catalog_mut()?.set("Outlines", top);
            }
            if !title.is_empty() {
                let i = f.add_object(dictionary! { "Title" => text_object(title) });
                f.trailer.set("Info", i);
            }
            Ok(())
        })?;
        Ok(d)
    }
}
fn text_object(s: &str) -> Object {
    if s.is_ascii() {
        return Object::string_literal(s);
    }
    let units = wide(s);
    let b = [0xFE, 0xFF].into_iter().chain(units[..units.len() - 1].iter().flat_map(|u| u.to_be_bytes())).collect();
    Object::String(b, lopdf::StringFormat::Hexadecimal)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_helpers() {
        assert_eq!(read_text(b"\xFF\xFEa\0\xE9\0"), "aé");
        assert_eq!(read_text("\u{feff}é".as_bytes()), "é");
        assert_eq!(read_text(b"caf\xE9 \x80 5"), "café € 5");
        assert_eq!((count(28, "a"), count(14, "i"), count(3, "1"), count(2, "A")), ("ab".into(), "xiv".into(), "3".into(), "B".into()));
        assert_eq!(unbase64("aGk="), Some(b"hi".to_vec()));
        assert_eq!((percent("a%20b%C3%A9"), percent("100%")), ("a bé".into(), "100%".into()));
        assert_eq!(tabs("a\tb", 4), "a   b");
    }
}

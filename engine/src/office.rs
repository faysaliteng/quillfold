//! Writes Word, Excel and PowerPoint files. Each is a ZIP file of XML parts.
use crate::export::*;
use crate::layout::*;
use anyhow::Result;
use std::collections::HashMap;
use std::fmt::Write as _;
use std::io::{Cursor, Write as _};

/// The parts of the file and what kind each is.
#[derive(Default)]
struct Package {
    parts: Vec<(String, Vec<u8>)>,
    kinds: Vec<(String, &'static str)>,
}
const XML: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";

impl Package {
    fn add(&mut self, name: &str, kind: &'static str, xml: &str) {
        self.parts.push((name.into(), format!("{XML}{xml}").into_bytes()));
        self.kinds.push((name.into(), kind));
    }
    /// Links from one part to others: the kind and the target of each. They are called rId1, rId2 and so on.
    fn links(&mut self, name: &str, links: &[(&str, String)]) {
        let mut x = format!("{XML}<Relationships xmlns=\"http://schemas.openxmlformats.org/package/2006/relationships\">");
        for (i, (kind, to)) in links.iter().enumerate() {
            let kind = if kind.contains("://") { kind.to_string() } else { format!("{REL}/{kind}") };
            let _ = write!(x, "<Relationship Id=\"rId{}\" Type=\"{kind}\" SaveAs=\"{}\"{}/>", i + 1, esc(to), if kind.ends_with("/hyperlink") { " TargetMode=\"External\"" } else { "" });
        }
        x.push_str("</Relationships>");
        self.parts.push((name.into(), x.into_bytes()));
    }
    fn finish(mut self, main: &str, title: &str) -> Result<Vec<u8>> {
        self.add("docProps/core.xml", "application/vnd.openxmlformats-package.core-properties+xml", &format!("<cp:coreProperties xmlns:cp=\"http://schemas.openxmlformats.org/package/2006/metadata/core-properties\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\"><dc:title>{}</dc:title></cp:coreProperties>", esc(title)));
        self.links("_rels/.rels", &[("officeDocument", main.into()), ("http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties", "docProps/core.xml".into())]);
        let mut types = format!("{XML}<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"><Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/><Default Extension=\"xml\" ContentType=\"application/xml\"/><Default Extension=\"png\" ContentType=\"image/png\"/><Default Extension=\"jpg\" ContentType=\"image/jpeg\"/>");
        for (name, kind) in &self.kinds {
            let _ = write!(types, "<Override PartName=\"/{name}\" ContentType=\"{kind}\"/>");
        }
        types.push_str("</Types>");
        self.parts.insert(0, ("[Content_Types].xml".into(), types.into_bytes()));
        let mut z = zip::ZipWriter::new(Cursor::new(vec![]));
        let zipped = zip::write::SimpleFileOptions::default();
        for (name, data) in self.parts {
            // Pictures are packed already.
            let how = if name.ends_with(".png") || name.ends_with(".jpg") { zip::CompressionMethod::Stored } else { zip::CompressionMethod::Deflated };
            z.start_file(name, zipped.compression_method(how))?;
            z.write_all(&data)?;
        }
        Ok(z.finish()?.into_inner())
    }
}
/// Points as twentieths of a point, which Word counts in.
fn tw(v: f32) -> i32 {
    (v * 20.0).round() as i32
}
/// Points as the units of drawings.
fn emu(v: f32) -> i64 {
    (v as f64 * 12700.0).round() as i64
}

// Word

struct Word<'a> {
    plan: &'a Plan,
    body: String,
    /// Where the settings of the last paragraph end, if that is what the body ends with.
    tail: Option<usize>,
    links: Vec<(&'static str, String)>,
    pictures: Vec<(String, Vec<u8>)>,
    lists: Vec<List>,
    /// Look of each level of heading.
    heads: Vec<Option<Base>>,
    /// Where the last picture ends in the text, its lower edge and its right edge.
    beside: Option<(usize, f32, f32)>,
    /// Space that the next paragraph leaves below it.
    after: f32,
    /// This is the edge of a page, where numbers count the pages.
    edge: bool,
}
/// The look that a paragraph has by its style: font, size, colour, bold and italic.
type Base = (String, f32, [u8; 3], bool, bool);
/// One list with its own count.
struct List {
    levels: Vec<Option<(Item, f32, f32)>>,
    next: Vec<u32>,
}

pub(crate) fn word(sheets: &[Laid], plan: &Plan, furniture: &Furniture, title: &str) -> Result<Vec<u8>> {
    let mut w = Word { plan, body: String::new(), tail: None, links: ["styles", "numbering", "settings", "fontTable"].iter().map(|k| (*k, format!("{k}.xml"))).collect(), pictures: vec![], lists: vec![], heads: vec![None; 6], beside: None, after: 0.0, edge: false };
    let mut pack = Package::default();
    // The lines that were on every page.
    let mut refs = String::new();
    for (list, kind, tag) in [(&furniture.head, "header", "hdr"), (&furniture.foot, "footer", "ftr")] {
        if list.is_empty() {
            continue;
        }
        let mut x = format!("<w:{tag} {W_NS}>");
        for p in list {
            let mut one = Word { plan, body: String::new(), tail: None, links: vec![], pictures: vec![], lists: vec![], heads: vec![], beside: None, after: 0.0, edge: true };
            one.para(&LaidPara { before: 0.0, left: 0.0, first: 0.0, item: None, ..p.clone() }, 0.0, "", true);
            x.push_str(&one.body);
        }
        let _ = write!(x, "</w:{tag}>");
        pack.add(&format!("word/{kind}1.xml"), if kind == "header" { "application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml" } else { "application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml" }, &x);
        w.links.push((kind, format!("{kind}1.xml")));
        let _ = write!(refs, "<w:{kind}Reference w:type=\"default\" r:id=\"rId{}\"/>", w.links.len());
    }
    let top = furniture.head.iter().map(|p| p.rect.y).fold(36.0, f32::min).max(10.0);
    let bottom = furniture.foot.iter().map(|p| p.rect.y + p.rect.h).fold(0.0, f32::max);

    // A section holds everything that has the same page size and columns.
    type Shape = (f32, f32, Vec<(f32, f32)>);
    let mut now: Option<(Shape, bool)> = None;
    let settings = |s: &Shape, new_page: bool| {
        let (pw, ph) = (s.0, s.1);
        let m = margins(sheets, pw, ph);
        let mut o = format!("<w:sectPr>{refs}<w:type w:val=\"{}\"/><w:pgSz w:w=\"{}\" w:h=\"{}\"{}/>", if new_page { "nextPage" } else { "continuous" }, tw(pw), tw(ph), if pw > ph { " w:orient=\"landscape\"" } else { "" });
        let foot = if bottom > 0.0 { (ph - bottom).clamp(8.0, 72.0) } else { 36.0 };
        let _ = write!(o, "<w:pgMar w:top=\"{}\" w:right=\"{}\" w:bottom=\"{}\" w:left=\"{}\" w:header=\"{}\" w:footer=\"{}\" w:gutter=\"0\"/>", tw(m.2), tw(m.1), tw(m.3), tw(m.0), tw(top), tw(foot));
        if s.2.len() > 1 {
            let _ = write!(o, "<w:cols w:num=\"{}\" w:equalWidth=\"0\">", s.2.len());
            for (i, c) in s.2.iter().enumerate() {
                let space = s.2.get(i + 1).map_or(0.0, |n| (n.0 - c.1).max(0.0));
                let _ = write!(o, "<w:col w:w=\"{}\" w:space=\"{}\"/>", tw(c.1 - c.0), tw(space));
            }
            o.push_str("</w:cols>");
        } else {
            o.push_str("<w:cols w:space=\"720\"/>");
        }
        o + "</w:sectPr>"
    };
    for (n, s) in sheets.iter().enumerate() {
        let m = margins(sheets, s.w, s.h);
        let mut fresh = n > 0 && !s.flows;
        for b in &s.bands {
            let cols: Vec<(f32, f32)> = if b.columns.len() > 1 { b.columns.iter().map(|c| (c.x0, c.x1)).collect() } else { vec![] };
            let shape: Shape = (s.w, s.h, cols);
            let same = now.as_ref().is_some_and(|(o, _)| (o.0 - s.w).abs() < 1.0 && (o.1 - s.h).abs() < 1.0 && o.2.len() == shape.2.len() && o.2.iter().zip(&shape.2).all(|(a, b)| (a.0 - b.0).abs() < 8.0 && (a.1 - b.1).abs() < 16.0));
            if !same {
                if let Some((o, new_page)) = now.take() {
                    let x = settings(&o, new_page);
                    w.close_section(&x);
                }
                // The start of a section can bring the new page by itself.
                let new_page = fresh || n > 0 && std::ptr::eq(b, &s.bands[0]);
                now = Some((shape, new_page));
                fresh = false;
            }
            for (k, c) in b.columns.iter().enumerate() {
                let edge = if b.columns.len() > 1 { c.x0 } else { m.0 };
                let mut start = if k > 0 && !c.flows { "<w:br w:type=\"column\"/>" } else if fresh { "<w:br w:type=\"page\"/>" } else { "" };
                fresh = false;
                for (i, part) in c.parts.iter().enumerate() {
                    // Tables have no space of their own above and below.
                    let gap = match (part, c.parts.get(i + 1)) {
                        (LaidPart::LaidPara(p), Some(LaidPart::Table(t))) => (t.rect.y - p.rect.y - p.rect.h).clamp(0.0, 100.0),
                        _ => 0.0,
                    };
                    w.part(part, edge, c, start, gap);
                    start = "";
                }
            }
        }
        for p in &s.leaning {
            w.para(&LaidPara { left: 0.0, first: 0.0, ..p.clone() }, 0.0, "", false);
        }
    }
    if w.tail.is_none() {
        w.empty("");
    }
    let last = now.map_or(settings(&(612.0, 792.0, vec![]), false), |(s, new_page)| settings(&s, new_page));
    let doc = format!("<w:document {W_NS}><w:body>{}{last}</w:body></w:document>", w.body);
    pack.add("word/document.xml", "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml", &doc);
    pack.add("word/styles.xml", "application/vnd.openxmlformats-officedocument.wordprocessingml.styles+xml", &w.styles());
    pack.add("word/numbering.xml", "application/vnd.openxmlformats-officedocument.wordprocessingml.numbering+xml", &w.numbering());
    pack.add("word/settings.xml", "application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml", &format!("<w:settings {W_NS}><w:defaultTabStop w:val=\"720\"/><w:compat><w:compatSetting w:name=\"compatibilityMode\" w:uri=\"http://schemas.microsoft.com/office/word\" w:val=\"15\"/></w:compat></w:settings>"));
    // Tells Word what to use for fonts that are missing.
    let mut fonts: Vec<(String, &str, bool)> = vec![];
    for l in sheets.iter().flat_map(Laid::paras).flat_map(|p| &p.runs).map(|r| &r.look) {
        let n = family(l);
        if !fonts.iter().any(|f| f.0 == n) {
            fonts.push((n, if l.mono { "modern" } else if l.serif { "roman" } else { "swiss" }, l.mono));
        }
    }
    let fonts: String = fonts.iter().map(|(n, kind, mono)| format!("<w:font w:name=\"{}\"><w:family w:val=\"{kind}\"/><w:pitch w:val=\"{}\"/></w:font>", esc(n), if *mono { "fixed" } else { "variable" })).collect();
    pack.add("word/fontTable.xml", "application/vnd.openxmlformats-officedocument.wordprocessingml.fontTable+xml", &format!("<w:fonts {W_NS}>{fonts}</w:fonts>"));
    pack.links("word/_rels/document.xml.rels", &w.links);
    for (name, data) in w.pictures {
        pack.parts.push((format!("word/{name}"), data));
    }
    pack.finish("word/document.xml", title)
}
const W_NS: &str = "xmlns:w=\"http://schemas.openxmlformats.org/wordprocessingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:wp=\"http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing\" xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:pic=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"";

impl Word<'_> {
    fn part(&mut self, part: &LaidPart, edge: f32, c: &Column, start: &str, after: f32) {
        if !matches!(part, LaidPart::Picture(_)) {
            self.beside = None;
        }
        match part {
            LaidPart::LaidPara(p) => {
                self.after = after;
                self.para(p, (c.x0 - edge).max(0.0), start, false);
                self.after = 0.0;
            }
            LaidPart::Rule(..) => {
                if !start.is_empty() {
                    self.empty(start);
                }
                self.body.push_str("<w:p><w:pPr><w:pBdr><w:bottom w:val=\"single\" w:sz=\"4\" w:space=\"1\" w:color=\"auto\"/></w:pBdr><w:spacing w:before=\"60\" w:after=\"60\" w:line=\"120\" w:lineRule=\"exact\"/>");
                self.tail = Some(self.body.len());
                self.body.push_str("</w:pPr></w:p>");
            }
            LaidPart::Picture(i) => {
                // Pictures side by side stay on one line.
                if let Some(at) = self.beside.filter(|b| start.is_empty() && i.rect.y < b.1 && i.rect.x > b.2).map(|b| b.0) {
                    let rest = self.body.split_off(at);
                    self.body.push_str("<w:r><w:t xml:space=\"preserve\">  </w:t></w:r><w:r>");
                    self.picture(i);
                    self.body.push_str("</w:r>");
                    self.beside = Some((self.body.len(), i.rect.y + 0.8 * i.rect.h, i.rect.x + i.rect.w - 2.0));
                    self.body.push_str(&rest);
                    return;
                }
                let middle = ((i.rect.x - c.x0) - (c.x1 - i.rect.x - i.rect.w)).abs() < 8.0 && i.rect.x - c.x0 > 12.0;
                let place = if middle { "<w:jc w:val=\"center\"/>".to_owned() } else { String::new() };
                let ind = if middle { String::new() } else { format!("<w:ind w:left=\"{}\"/>", tw((i.rect.x - edge).max(0.0))) };
                let _ = write!(self.body, "<w:p><w:pPr><w:spacing w:before=\"120\" w:after=\"60\"/>{ind}{place}");
                self.tail = Some(self.body.len());
                let start = if start.is_empty() { String::new() } else { format!("<w:r>{start}</w:r>") };
                let _ = write!(self.body, "</w:pPr>{start}<w:r>");
                self.picture(i);
                self.body.push_str("</w:r>");
                self.beside = Some((self.body.len(), i.rect.y + 0.8 * i.rect.h, i.rect.x + i.rect.w - 2.0));
                self.body.push_str("</w:p>");
            }
            LaidPart::Table(t) => {
                // Two tables in a row would grow together.
                if !start.is_empty() || self.body.ends_with("</w:tbl>") {
                    self.empty(start);
                }
                self.table(t, edge);
            }
        }
    }
    /// A paragraph without text, as small as possible.
    fn empty(&mut self, start: &str) {
        self.body.push_str("<w:p><w:pPr><w:spacing w:before=\"0\" w:after=\"0\" w:line=\"20\" w:lineRule=\"exact\"/>");
        self.tail = Some(self.body.len());
        self.body.push_str("</w:pPr>");
        if !start.is_empty() {
            let _ = write!(self.body, "<w:r>{start}</w:r>");
        }
        self.body.push_str("</w:p>");
    }
    fn close_section(&mut self, settings: &str) {
        if self.tail.is_none() {
            self.empty("");
        }
        self.body.insert_str(self.tail.take().unwrap(), settings);
    }
    fn picture(&mut self, i: &Image) {
        let n = self.pictures.len() + 1;
        let name = format!("media/picture{n}.{}", if i.jpeg { "jpg" } else { "png" });
        self.links.push(("image", name.clone()));
        self.pictures.push((name, i.data.clone()));
        let (w, h) = (emu(i.rect.w), emu(i.rect.h));
        let _ = write!(
            self.body,
            "<w:drawing><wp:inline distT=\"0\" distB=\"0\" distL=\"0\" distR=\"0\"><wp:extent cx=\"{w}\" cy=\"{h}\"/><wp:docPr id=\"{n}\" name=\"Picture {n}\"/><a:graphic><a:graphicData uri=\"http://schemas.openxmlformats.org/drawingml/2006/picture\"><pic:pic><pic:nvPicPr><pic:cNvPr id=\"{n}\" name=\"Picture {n}\"/><pic:cNvPicPr/></pic:nvPicPr><pic:blipFill><a:blip r:embed=\"rId{}\"/><a:stretch><a:fillRect/></a:stretch></pic:blipFill><pic:spPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{w}\" cy=\"{h}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></pic:spPr></pic:pic></a:graphicData></a:graphic></wp:inline></w:drawing>",
            self.links.len()
        );
    }
    /// Finds the list that an item goes on with, or starts a new one.
    fn list(&mut self, i: &Item, left: f32, first: f32) -> usize {
        let level = i.level.min(8);
        let fits = self.lists.last().is_some_and(|l| match &l.levels[level] {
            Some((o, x, _)) => (x - left).abs() < 4.0 && match (o.number, i.number) {
                (None, None) => o.sign == i.sign,
                (Some(_), Some(n)) => l.next[level] == n && numbers(&o.sign, o.number) == numbers(&i.sign, i.number),
                _ => false,
            },
            None => level > 0 && l.levels[level - 1].is_some() || level == 0 && i.number.is_none(),
        });
        if !fits {
            self.lists.push(List { levels: vec![None; 9], next: vec![0; 9] });
        }
        let l = self.lists.last_mut().unwrap();
        l.levels[level].get_or_insert((i.clone(), left, first));
        l.next[level] = i.number.unwrap_or(0) + 1;
        l.next[level + 1..].fill(0);
        self.lists.len()
    }
    /// `flat` is text that never is a heading: in tables, and at the edge of pages.
    fn para(&mut self, p: &LaidPara, x: f32, start: &str, flat: bool) {
        self.body.push_str("<w:p><w:pPr>");
        let level = if flat { 0 } else { self.plan.level(p) };
        let mut base = (self.plan.family.clone(), self.plan.size, [0u8; 3], false, false);
        if level > 0 {
            let r = p.runs.iter().max_by_key(|r| r.text.len());
            let own = r.map_or(base.clone(), |r| (family(&r.look), p.size, r.color, r.look.bold, r.look.italic));
            base = self.heads[level - 1].get_or_insert(own).clone();
            let _ = write!(self.body, "<w:pStyle w:val=\"Heading{level}\"/>");
        }
        let (left, first) = (x + p.left, x + p.first);
        if let (0, Some(i)) = (level, &p.item) {
            let n = self.list(i, left, first);
            let _ = write!(self.body, "<w:numPr><w:ilvl w:val=\"{}\"/><w:numId w:val=\"{n}\"/></w:numPr>", i.level.min(8));
        }
        if p.rtl {
            self.body.push_str("<w:bidi/>");
        }
        // How far apart the lines are, against what is usual for a font.
        let line = if p.lead > 0.0 { (p.lead / (1.19 * p.size) * 240.0).round().clamp(200.0, 720.0) } else { 240.0 };
        let _ = write!(self.body, "<w:spacing w:before=\"{}\" w:after=\"{}\" w:line=\"{line}\" w:lineRule=\"auto\"/>", tw(p.before.clamp(0.0, 300.0)), tw(self.after));
        if matches!(p.align, Align::Left | Align::Both) && !p.rtl {
            let start = if (first - left).abs() < 0.5 { String::new() } else if first < left { format!(" w:hanging=\"{}\"", tw(left - first)) } else { format!(" w:firstLine=\"{}\"", tw(first - left)) };
            let _ = write!(self.body, "<w:ind w:left=\"{}\" w:right=\"{}\"{start}/>", tw(left), tw(p.right));
        }
        self.body.push_str(match p.align {
            Align::Left => "",
            Align::Center => "<w:jc w:val=\"center\"/>",
            Align::Right => "<w:jc w:val=\"right\"/>",
            Align::Both => "<w:jc w:val=\"both\"/>",
        });
        self.tail = Some(self.body.len());
        self.body.push_str("</w:pPr>");
        if !start.is_empty() {
            let _ = write!(self.body, "<w:r>{start}</w:r>");
        }
        if let (true, Some(i)) = (level > 0, &p.item) {
            let look = p.runs.first().cloned();
            if let Some(r) = look {
                self.run(&Run { text: format!("{} ", i.sign), link: None, ..r }, &base);
            }
        }
        for r in &p.runs {
            match r.link.as_ref().filter(|l| safe_link(l) && !self.edge) {
                Some(l) => {
                    self.links.push(("hyperlink", l.clone()));
                    let _ = write!(self.body, "<w:hyperlink r:id=\"rId{}\">", self.links.len());
                    self.run(r, &base);
                    self.body.push_str("</w:hyperlink>");
                }
                None => self.run(r, &base),
            }
        }
        self.body.push_str("</w:p>");
    }
    fn run(&mut self, r: &Run, base: &Base) {
        let mut x = String::new();
        let f = family(&r.look);
        if f != base.0 {
            let f = esc(&f);
            let _ = write!(x, "<w:rFonts w:ascii=\"{f}\" w:hAnsi=\"{f}\" w:cs=\"{f}\"/>");
        }
        if r.look.bold != base.3 {
            x.push_str(if r.look.bold { "<w:b/><w:bCs/>" } else { "<w:b w:val=\"0\"/><w:bCs w:val=\"0\"/>" });
        }
        if r.look.italic != base.4 {
            x.push_str(if r.look.italic { "<w:i/><w:iCs/>" } else { "<w:i w:val=\"0\"/><w:iCs w:val=\"0\"/>" });
        }
        if r.color != base.2 {
            let _ = write!(x, "<w:color w:val=\"{}\"/>", hex(r.color));
        }
        let half = |v: f32| (v * 2.0).round() as i32;
        if half(r.size) != half(base.1) {
            let _ = write!(x, "<w:sz w:val=\"{0}\"/><w:szCs w:val=\"{0}\"/>", half(r.size));
        }
        if r.underline {
            x.push_str("<w:u w:val=\"single\"/>");
        }
        if r.shift != 0 {
            let _ = write!(x, "<w:vertAlign w:val=\"{}\"/>", if r.shift > 0 { "superscript" } else { "subscript" });
        }
        if r.text.chars().any(|c| matches!(c as u32, 0x590..=0x8FF)) {
            x.push_str("<w:rtl/>");
        }
        let look = if x.is_empty() { x } else { format!("<w:rPr>{x}</w:rPr>") };
        // In the lines at the edge of a page, the last number is the one that counts the pages.
        if self.edge {
            let end = r.text.rfind(|c: char| c.is_ascii_digit()).map(|i| i + 1);
            if let Some(end) = end {
                let from = r.text[..end].rfind(|c: char| !c.is_ascii_digit()).map_or(0, |i| i + r.text[i..].chars().next().unwrap().len_utf8());
                self.text(&r.text[..from], &look);
                let _ = write!(self.body, "<w:r>{look}<w:fldChar w:fldCharType=\"begin\"/></w:r><w:r>{look}<w:instrText xml:space=\"preserve\"> PAGE </w:instrText></w:r><w:r>{look}<w:fldChar w:fldCharType=\"separate\"/></w:r><w:r>{look}<w:t>{}</w:t></w:r><w:r>{look}<w:fldChar w:fldCharType=\"end\"/></w:r>", &r.text[from..end]);
                self.text(&r.text[end..], &look);
                return;
            }
        }
        self.text(&r.text, &look);
    }
    fn text(&mut self, s: &str, look: &str) {
        if s.is_empty() {
            return;
        }
        let _ = write!(self.body, "<w:r>{look}");
        for (i, t) in s.split('\t').enumerate() {
            if i > 0 {
                self.body.push_str("<w:tab/>");
            }
            if !t.is_empty() {
                let _ = write!(self.body, "<w:t xml:space=\"preserve\">{}</w:t>", esc(t));
            }
        }
        self.body.push_str("</w:r>");
    }
    fn table(&mut self, t: &Table, edge: f32) {
        let width: f32 = t.widths.iter().sum();
        let _ = write!(self.body, "<w:tbl><w:tblPr><w:tblW w:w=\"{}\" w:type=\"dxa\"/><w:tblInd w:w=\"{}\" w:type=\"dxa\"/>", tw(width), tw((t.rect.x - edge).max(-20.0)));
        if t.ruled {
            self.body.push_str("<w:tblBorders>");
            for e in ["top", "left", "bottom", "right", "insideH", "insideV"] {
                let _ = write!(self.body, "<w:{e} w:val=\"single\" w:sz=\"4\" w:space=\"0\" w:color=\"auto\"/>");
            }
            self.body.push_str("</w:tblBorders>");
        }
        self.body.push_str("<w:tblLayout w:type=\"fixed\"/><w:tblCellMar><w:left w:w=\"40\" w:type=\"dxa\"/><w:right w:w=\"40\" w:type=\"dxa\"/></w:tblCellMar></w:tblPr><w:tblGrid>");
        for c in &t.widths {
            let _ = write!(self.body, "<w:gridCol w:w=\"{}\"/>", tw(*c));
        }
        self.body.push_str("</w:tblGrid>");
        // Cells that reach down: their column, how many rows are left, and how wide they are.
        let mut above: HashMap<usize, (usize, usize)> = HashMap::new();
        for r in &t.rows {
            let _ = write!(self.body, "<w:tr><w:trPr><w:cantSplit/><w:trHeight w:val=\"{}\" w:hRule=\"atLeast\"/></w:trPr>", tw(r.height).clamp(0, 30000));
            let mut c = 0;
            while c < t.widths.len() {
                let own = r.cells.iter().find(|x| x.column == c);
                let down = above.get(&c).copied();
                let wide = own.map(|x| x.columns).or(down.map(|d| d.1)).unwrap_or(1).min(t.widths.len() - c);
                let _ = write!(self.body, "<w:tc><w:tcPr><w:tcW w:w=\"{}\" w:type=\"dxa\"/>", tw(t.widths[c..c + wide].iter().sum()));
                if wide > 1 {
                    let _ = write!(self.body, "<w:gridSpan w:val=\"{wide}\"/>");
                }
                match own {
                    Some(x) if x.rows > 1 => {
                        above.insert(c, (x.rows, wide));
                        self.body.push_str("<w:vMerge w:val=\"restart\"/>");
                    }
                    None if down.is_some() => self.body.push_str("<w:vMerge/>"),
                    _ => {}
                }
                if let Some(f) = own.and_then(|x| x.fill) {
                    let _ = write!(self.body, "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{}\"/>", hex(f));
                }
                self.body.push_str("</w:tcPr>");
                let paras = own.map(|x| &x.paras[..]).unwrap_or_default();
                for p in paras {
                    let p = LaidPara { before: if std::ptr::eq(p, &paras[0]) { 0.0 } else { p.before }, left: (p.left - 2.0).max(0.0), first: (p.first - 2.0).max(0.0), ..p.clone() };
                    self.para(&p, 0.0, "", true);
                }
                if paras.is_empty() {
                    self.body.push_str("<w:p><w:pPr><w:spacing w:before=\"0\" w:after=\"0\"/></w:pPr></w:p>");
                }
                self.body.push_str("</w:tc>");
                c += wide;
            }
            above.retain(|_, d| {
                d.0 -= 1;
                d.0 > 0
            });
            self.body.push_str("</w:tr>");
        }
        self.body.push_str("</w:tbl>");
        self.tail = None;
    }
    fn styles(&self) -> String {
        let f = esc(&self.plan.family);
        let half = |v: f32| (v * 2.0).round() as i32;
        let mut x = format!("<w:styles {W_NS}><w:docDefaults><w:rPrDefault><w:rPr><w:rFonts w:ascii=\"{f}\" w:hAnsi=\"{f}\" w:eastAsia=\"{f}\" w:cs=\"{f}\"/><w:sz w:val=\"{0}\"/><w:szCs w:val=\"{0}\"/></w:rPr></w:rPrDefault><w:pPrDefault/></w:docDefaults><w:style w:type=\"paragraph\" w:default=\"1\" w:styleId=\"Normal\"><w:name w:val=\"Normal\"/><w:qFormat/></w:style>", half(self.plan.size));
        for (i, h) in self.heads.iter().enumerate() {
            let Some((family, size, color, bold, italic)) = h else { continue };
            let (f, n) = (esc(family), i + 1);
            let _ = write!(x, "<w:style w:type=\"paragraph\" w:styleId=\"Heading{n}\"><w:name w:val=\"heading {n}\"/><w:basedOn w:val=\"Normal\"/><w:next w:val=\"Normal\"/><w:qFormat/><w:pPr><w:keepNext/><w:outlineLvl w:val=\"{i}\"/></w:pPr><w:rPr><w:rFonts w:ascii=\"{f}\" w:hAnsi=\"{f}\" w:cs=\"{f}\"/>{}{}<w:color w:val=\"{}\"/><w:sz w:val=\"{3}\"/><w:szCs w:val=\"{3}\"/></w:rPr></w:style>", if *bold { "<w:b/><w:bCs/>" } else { "" }, if *italic { "<w:i/><w:iCs/>" } else { "" }, hex(*color), half(*size));
        }
        x + "</w:styles>"
    }
    fn numbering(&self) -> String {
        let mut x = format!("<w:numbering {W_NS}>");
        for (n, l) in self.lists.iter().enumerate() {
            let _ = write!(x, "<w:abstractNum w:abstractNumId=\"{n}\"><w:multiLevelType w:val=\"hybridMultilevel\"/>");
            for (k, v) in l.levels.iter().enumerate() {
                let Some((i, left, first)) = v else { continue };
                let (kind, text) = numbers(&i.sign, i.number);
                let text = text.replace('#', &format!("%{}", k + 1));
                let _ = write!(x, "<w:lvl w:ilvl=\"{k}\"><w:start w:val=\"{}\"/><w:numFmt w:val=\"{kind}\"/><w:lvlText w:val=\"{}\"/><w:lvlJc w:val=\"left\"/><w:pPr><w:ind w:left=\"{}\" w:hanging=\"{}\"/></w:pPr></w:lvl>", i.number.unwrap_or(1), esc(&text), tw(*left), tw((left - first).max(0.0)));
            }
            x.push_str("</w:abstractNum>");
        }
        for n in 0..self.lists.len() {
            let _ = write!(x, "<w:num w:numId=\"{}\"><w:abstractNumId w:val=\"{n}\"/></w:num>", n + 1);
        }
        x + "</w:numbering>"
    }
}
/// How Word calls a kind of numbers, and the sign with # in place of the number.
fn numbers(sign: &str, number: Option<u32>) -> (&'static str, String) {
    if number.is_none() {
        return ("bullet", sign.into());
    }
    let word = sign.trim_matches(['(', ')', '.']);
    let kind = if word.starts_with(|c: char| c.is_ascii_digit()) {
        "decimal"
    } else if word.len() > 1 || word == "i" && number == Some(1) {
        "lowerRoman"
    } else if word.starts_with(|c: char| c.is_ascii_uppercase()) {
        "upperLetter"
    } else {
        "lowerLetter"
    };
    (kind, sign.replacen(word, "#", 1))
}

// Excel

/// A cell that holds a number, and how it is shown.
#[derive(Debug, PartialEq, Clone)]
pub(crate) struct Number {
    pub value: f64,
    pub format: String,
}
/// Reads a number as people write it. `comma` tells that the comma parts whole and broken numbers.
pub(crate) fn number(s: &str, comma: bool) -> Option<Number> {
    let mut t: String = s.trim().chars().map(|c| if matches!(c, '\u{a0}' | '\u{202f}' | '\u{2009}') { ' ' } else if c == '\u{2212}' || c == '–' { '-' } else { c }).collect();
    let round = t.starts_with('(') && t.ends_with(')');
    if round {
        t = t[1..t.len() - 1].trim().into();
    }
    let mut minus = false;
    let mut sign = |t: &mut String| {
        if let Some(r) = t.strip_prefix('-').or(t.strip_suffix('-')) {
            minus = true;
            *t = r.trim().into();
        }
    };
    sign(&mut t);
    let percent = t.ends_with('%');
    if percent {
        t = t[..t.len() - 1].trim_end().into();
    }
    // Signs of money, before or after.
    const MONEY: [&str; 20] = ["US$", "$", "€", "£", "¥", "₹", "৳", "₩", "₽", "₺", "USD", "EUR", "GBP", "CHF", "JPY", "INR", "BDT", "CAD", "AUD", "kr"];
    let (mut before, mut after) = (String::new(), String::new());
    if !percent {
        for m in MONEY {
            if let Some(r) = t.strip_prefix(m) {
                before = format!("{m}{}", if r.starts_with(' ') { " " } else { "" });
                t = r.trim_start().into();
                break;
            }
            if let Some(r) = t.strip_suffix(m) {
                after = format!("{}{m}", if r.ends_with(' ') { " " } else { "" });
                t = r.trim_end().into();
                break;
            }
        }
        sign(&mut t);
    }
    let (group, point) = if comma { ('.', ',') } else { (',', '.') };
    let (whole, broken) = match t.split_once(point) {
        Some((w, b)) => (w, Some(b)),
        None => (&t[..], None),
    };
    if broken.is_some_and(|b| b.is_empty() || !b.bytes().all(|c| c.is_ascii_digit())) {
        return None;
    }
    let mut grouped = false;
    let digits: String = if whole.bytes().all(|c| c.is_ascii_digit()) && !whole.is_empty() {
        whole.into()
    } else {
        // Groups of three, or the Indian way of two and then three.
        let sep = [group, ' ', '\''].into_iter().find(|c| whole.contains(*c))?;
        let g: Vec<&str> = whole.split(sep).collect();
        let n = g.len();
        let sizes = |mid: usize| (1..=mid.max(1)).contains(&g[0].len()) && g[1..n - 1].iter().all(|x| x.len() == mid) && g[n - 1].len() == 3;
        if !(sizes(3) || sizes(2) && sep == ',') || !g.concat().bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        grouped = true;
        g.concat()
    };
    // Codes start with zeros, and long numbers would lose their end.
    let len = digits.len() + broken.map_or(0, str::len);
    if digits.len() > 1 && digits.starts_with('0') || len > 15 {
        return None;
    }
    let v: f64 = format!("{digits}.{}", broken.unwrap_or("0")).parse().ok()?;
    let v = if percent { v / 100.0 } else { v };
    let quote = |s: &str| if s.is_empty() { String::new() } else { format!("\"{s}\"") };
    let mut format = if grouped { "#,##0".to_owned() } else { "0".into() };
    if let Some(b) = broken {
        let _ = write!(format, ".{}", "0".repeat(b.len()));
    }
    let mut format = format!("{}{format}{}{}", quote(&before), if percent { "%" } else { "" }, quote(&after));
    if round {
        format = format!("{format};({format})");
    }
    if format == "0" {
        format = "General".into();
    }
    Some(Number { value: if round || minus { -v } else { v }, format })
}
/// Finds out if a table writes 1,5 or 1.5.
fn comma_table(t: &Table) -> bool {
    let (mut comma, mut point) = (0, 0);
    for c in t.rows.iter().flat_map(|r| &r.cells) {
        let s: String = c.text().chars().filter(|c| c.is_ascii_digit() || ",.".contains(*c)).collect();
        let tail = |sep: char| s.rsplit_once(sep).map(|x| (x.0.contains([',', '.']), x.1.len()));
        match (s.rfind(','), s.rfind('.')) {
            (Some(a), Some(b)) => *(if a > b { &mut comma } else { &mut point }) += 3,
            (Some(_), None) if tail(',').is_some_and(|x| !x.0 && x.1 != 3) => comma += 1,
            (None, Some(_)) if tail('.').is_some_and(|x| !x.0 && x.1 != 3) => point += 1,
            (Some(_), None) if tail(',').is_some_and(|x| x.0 && x.1 == 3) => point += 1,
            (None, Some(_)) if tail('.').is_some_and(|x| x.0 && x.1 == 3) => comma += 1,
            _ => {}
        }
    }
    comma > point
}
fn cell_name(r: usize, mut c: usize) -> String {
    let mut s = String::new();
    loop {
        s.insert(0, (b'A' + (c % 26) as u8) as char);
        if c < 26 {
            break;
        }
        c = c / 26 - 1;
    }
    format!("{s}{}", r + 1)
}

pub(crate) fn excel(sheets: &[Laid], title: &str) -> Result<Vec<u8>> {
    let mut pack = Package::default();
    // Each different look of cells is one entry: number format, bold, fill, border and alignment.
    type Style = (String, bool, Option<[u8; 3]>, bool, Align, bool);
    let mut styles: Vec<Style> = vec![("General".into(), false, None, false, Align::Left, false)];
    let mut names: Vec<String> = vec![];
    let mut parts: Vec<String> = vec![];
    for (page, s) in sheets.iter().enumerate() {
        let many = s.tables().count() > 1;
        for (k, t) in s.tables().enumerate() {
            names.push(if many { format!("Page {} table {}", page + 1, k + 1) } else { format!("Page {}", page + 1) });
            let comma = comma_table(t);
            let mut x = String::from("<worksheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\"><sheetFormatPr defaultRowHeight=\"15\"/><cols>");
            for (c, w) in t.widths.iter().enumerate() {
                let _ = write!(x, "<col min=\"{0}\" max=\"{0}\" width=\"{1:.1}\" customWidth=\"1\"/>", c + 1, (w / 5.2).clamp(4.0, 90.0));
            }
            x.push_str("</cols><sheetData>");
            let mut merged: Vec<String> = vec![];
            for (r, row) in t.rows.iter().enumerate() {
                let _ = write!(x, "<row r=\"{}\">", r + 1);
                // Cells below or beside a merged one need its border too.
                let mut line: std::collections::BTreeMap<usize, String> = Default::default();
                for c in &row.cells {
                    let text = c.text();
                    let value = if c.paras.len() == 1 { number(&text, comma) } else { None };
                    let bold = !c.paras.is_empty() && c.paras.iter().all(LaidPara::bold);
                    let align = c.paras.first().map_or(Align::Left, |p| p.align);
                    let style: Style = (value.as_ref().map_or("General".into(), |v| v.format.clone()), bold, c.fill, t.ruled, align, text.contains('\n') || c.paras.iter().any(|p| p.lines > 1));
                    let id = styles.iter().position(|s| *s == style).unwrap_or_else(|| {
                        styles.push(style);
                        styles.len() - 1
                    });
                    let at = cell_name(r, c.column);
                    line.insert(c.column, match value {
                        Some(v) => format!("<c r=\"{at}\" s=\"{id}\"><v>{}</v></c>", v.value),
                        None if text.is_empty() => format!("<c r=\"{at}\" s=\"{id}\"/>"),
                        None => format!("<c r=\"{at}\" s=\"{id}\" t=\"inlineStr\"><is><t xml:space=\"preserve\">{}</t></is></c>", esc(&text)),
                    });
                    for e in 1..c.columns {
                        line.insert(c.column + e, format!("<c r=\"{}\" s=\"{id}\"/>", cell_name(r, c.column + e)));
                    }
                    if c.columns > 1 || c.rows > 1 {
                        merged.push(format!("{at}:{}", cell_name(r + c.rows - 1, c.column + c.columns - 1)));
                    }
                }
                x.extend(line.into_values());
                x.push_str("</row>");
            }
            x.push_str("</sheetData>");
            if !merged.is_empty() {
                let _ = write!(x, "<mergeCells count=\"{}\">", merged.len());
                merged.iter().for_each(|m| {
                    let _ = write!(x, "<mergeCell ref=\"{m}\"/>");
                });
                x.push_str("</mergeCells>");
            }
            parts.push(x + "</worksheet>");
        }
    }
    let mut book = format!("<workbook xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\" xmlns:r=\"{REL}\"><sheets>");
    let mut links = vec![];
    for (i, n) in names.iter().enumerate() {
        let _ = write!(book, "<sheet name=\"{n}\" sheetId=\"{0}\" r:id=\"rId{0}\"/>", i + 1);
        links.push(("worksheet", format!("worksheets/sheet{}.xml", i + 1)));
    }
    links.push(("styles", "styles.xml".into()));
    pack.add("xl/workbook.xml", "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml", &(book + "</sheets></workbook>"));
    pack.links("xl/_rels/workbook.xml.rels", &links);
    for (i, x) in parts.iter().enumerate() {
        pack.add(&format!("xl/worksheets/sheet{}.xml", i + 1), "application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml", x);
    }
    let mut formats: Vec<&str> = vec![];
    let mut fills: Vec<[u8; 3]> = vec![];
    for s in &styles {
        if s.0 != "General" && !formats.contains(&&s.0[..]) {
            formats.push(&s.0);
        }
        if let Some(f) = s.2.filter(|f| !fills.contains(f)) {
            fills.push(f);
        }
    }
    let mut x = String::from("<styleSheet xmlns=\"http://schemas.openxmlformats.org/spreadsheetml/2006/main\">");
    if !formats.is_empty() {
        let _ = write!(x, "<numFmts count=\"{}\">", formats.len());
        for (i, f) in formats.iter().enumerate() {
            let _ = write!(x, "<numFmt numFmtId=\"{}\" formatCode=\"{}\"/>", 164 + i, esc(f));
        }
        x.push_str("</numFmts>");
    }
    x.push_str("<fonts count=\"2\"><font><sz val=\"11\"/><name val=\"Calibri\"/><family val=\"2\"/></font><font><b/><sz val=\"11\"/><name val=\"Calibri\"/><family val=\"2\"/></font></fonts>");
    let _ = write!(x, "<fills count=\"{}\"><fill><patternFill patternType=\"none\"/></fill><fill><patternFill patternType=\"gray125\"/></fill>", fills.len() + 2);
    for f in &fills {
        let _ = write!(x, "<fill><patternFill patternType=\"solid\"><fgColor rgb=\"FF{}\"/></patternFill></fill>", hex(*f));
    }
    x.push_str("</fills><borders count=\"2\"><border><left/><right/><top/><bottom/><diagonal/></border><border><left style=\"thin\"/><right style=\"thin\"/><top style=\"thin\"/><bottom style=\"thin\"/><diagonal/></border></borders><cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>");
    let _ = write!(x, "<cellXfs count=\"{}\">", styles.len());
    for (format, bold, fill, border, align, wrap) in &styles {
        let n = formats.iter().position(|f| f == format).map_or(0, |i| 164 + i);
        let f = fill.and_then(|f| fills.iter().position(|x| *x == f)).map_or(0, |i| i + 2);
        let side = match align {
            Align::Center => " horizontal=\"center\"",
            Align::Right => " horizontal=\"right\"",
            _ => "",
        };
        let _ = write!(x, "<xf numFmtId=\"{n}\" fontId=\"{}\" fillId=\"{f}\" borderId=\"{}\" xfId=\"0\" applyNumberFormat=\"1\" applyFont=\"1\" applyFill=\"1\" applyBorder=\"1\" applyAlignment=\"1\"><alignment vertical=\"top\"{side}{}/></xf>", *bold as u8, *border as u8, if *wrap { " wrapText=\"1\"" } else { "" });
    }
    pack.add("xl/styles.xml", "application/vnd.openxmlformats-officedocument.spreadsheetml.styles+xml", &(x + "</cellXfs><cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles></styleSheet>"));
    pack.finish("xl/workbook.xml", title)
}

// PowerPoint

const P_NS: &str = "xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" xmlns:r=\"http://schemas.openxmlformats.org/officeDocument/2006/relationships\" xmlns:p=\"http://schemas.openxmlformats.org/presentationml/2006/main\"";
const TREE: &str = "<p:nvGrpSpPr><p:cNvPr id=\"1\" name=\"\"/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/><a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"0\" cy=\"0\"/></a:xfrm></p:grpSpPr>";

pub(crate) fn slides(leaves: &[Leaf], title: &str) -> Result<Vec<u8>> {
    let mut pack = Package::default();
    // PowerPoint has one size for all slides, between 1 and 56 inches.
    let (w, h) = leaves.first().map_or((720.0, 540.0), |l| (l.sheet.w, l.sheet.h));
    let (w, h) = (w.clamp(72.0, 4032.0), h.clamp(72.0, 4032.0));
    let mut main = vec![("slideMaster", "slideMasters/slideMaster1.xml".to_owned())];
    let mut ids = String::new();
    let mut media = 0;
    for (n, l) in leaves.iter().enumerate() {
        let mut links = vec![("slideLayout", "../slideLayouts/slideLayout1.xml".to_owned())];
        // Pages of another size are fitted into the middle.
        let k = (w / l.sheet.w).min(h / l.sheet.h);
        let (dx, dy) = ((w - l.sheet.w * k) / 2.0, (h - l.sheet.h * k) / 2.0);
        let mut id = 1;
        let mut x = String::new();
        let mut files = vec![];
        for i in l.back.iter().chain(&l.pictures) {
            media += 1;
            id += 1;
            let name = format!("picture{media}.{}", if i.jpeg { "jpg" } else { "png" });
            links.push(("image", format!("../media/{name}")));
            files.push((format!("ppt/media/{name}"), i.data.clone()));
            let back = l.back.as_ref().is_some_and(|b| std::ptr::eq(b, i));
            let _ = write!(
                x,
                "<p:pic><p:nvPicPr><p:cNvPr id=\"{id}\" name=\"{}\"/><p:cNvPicPr/><p:nvPr/></p:nvPicPr><p:blipFill><a:blip r:embed=\"rId{}\"/><a:stretch><a:fillRect/></a:stretch></p:blipFill><p:spPr><a:xfrm><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></p:spPr></p:pic>",
                if back { "Background".into() } else { format!("Picture {id}") },
                links.len(),
                emu(i.rect.x * k + dx),
                emu(i.rect.y * k + dy),
                emu(i.rect.w * k),
                emu(i.rect.h * k)
            );
        }
        let paper = l.back.as_ref().filter(|_| l.sheet.scanned).and_then(|b| image::load_from_memory(&b.data).ok()).map(|i| i.into_rgb8());
        for p in l.sheet.paras() {
            id += 1;
            let fill = paper.as_ref().map(|i| around(i, p.rect, l.sheet.w));
            text_box(&mut x, &mut links, p, id, (k, dx, dy), fill);
        }
        pack.add(&format!("ppt/slides/slide{}.xml", n + 1), "application/vnd.openxmlformats-officedocument.presentationml.slide+xml", &format!("<p:sld {P_NS}><p:cSld><p:spTree>{TREE}{x}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sld>"));
        pack.links(&format!("ppt/slides/_rels/slide{}.xml.rels", n + 1), &links);
        pack.parts.extend(files);
        main.push(("slide", format!("slides/slide{}.xml", n + 1)));
        let _ = write!(ids, "<p:sldId id=\"{}\" r:id=\"rId{}\"/>", 256 + n, main.len());
    }
    pack.add("ppt/presentation.xml", "application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml", &format!("<p:presentation {P_NS}><p:sldMasterIdLst><p:sldMasterId id=\"2147483648\" r:id=\"rId1\"/></p:sldMasterIdLst><p:sldIdLst>{ids}</p:sldIdLst><p:sldSz cx=\"{}\" cy=\"{}\"/><p:notesSz cx=\"6858000\" cy=\"9144000\"/></p:presentation>", emu(w), emu(h)));
    pack.links("ppt/_rels/presentation.xml.rels", &main);
    pack.add("ppt/slideMasters/slideMaster1.xml", "application/vnd.openxmlformats-officedocument.presentationml.slideMaster+xml", &format!("<p:sldMaster {P_NS}><p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val=\"FFFFFF\"/></a:solidFill><a:effectLst/></p:bgPr></p:bg><p:spTree>{TREE}</p:spTree></p:cSld><p:clrMap bg1=\"lt1\" tx1=\"dk1\" bg2=\"lt2\" tx2=\"dk2\" accent1=\"accent1\" accent2=\"accent2\" accent3=\"accent3\" accent4=\"accent4\" accent5=\"accent5\" accent6=\"accent6\" hlink=\"hlink\" folHlink=\"folHlink\"/><p:sldLayoutIdLst><p:sldLayoutId id=\"2147483649\" r:id=\"rId1\"/></p:sldLayoutIdLst></p:sldMaster>"));
    pack.links("ppt/slideMasters/_rels/slideMaster1.xml.rels", &[("slideLayout", "../slideLayouts/slideLayout1.xml".into()), ("theme", "../theme/theme1.xml".into())]);
    pack.add("ppt/slideLayouts/slideLayout1.xml", "application/vnd.openxmlformats-officedocument.presentationml.slideLayout+xml", &format!("<p:sldLayout {P_NS} type=\"blank\"><p:cSld name=\"Blank\"><p:spTree>{TREE}</p:spTree></p:cSld><p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr></p:sldLayout>"));
    pack.links("ppt/slideLayouts/_rels/slideLayout1.xml.rels", &[("slideMaster", "../slideMasters/slideMaster1.xml".into())]);
    let colors: String = [("dk1", "000000"), ("lt1", "FFFFFF"), ("dk2", "333333"), ("lt2", "EEEEEE"), ("accent1", "3366AA"), ("accent2", "AA6633"), ("accent3", "669944"), ("accent4", "886699"), ("accent5", "449999"), ("accent6", "BB9933"), ("hlink", "0563C1"), ("folHlink", "775599")].iter().map(|(n, c)| format!("<a:{n}><a:srgbClr val=\"{c}\"/></a:{n}>")).collect();
    let face = "<a:latin typeface=\"Arial\"/><a:ea typeface=\"\"/><a:cs typeface=\"\"/>";
    let fill = "<a:solidFill><a:schemeClr val=\"phClr\"/></a:solidFill>";
    let line = format!("<a:ln w=\"9525\">{fill}</a:ln>");
    let effect = "<a:effectStyle><a:effectLst/></a:effectStyle>";
    pack.add("ppt/theme/theme1.xml", "application/vnd.openxmlformats-officedocument.theme+xml", &format!("<a:theme xmlns:a=\"http://schemas.openxmlformats.org/drawingml/2006/main\" name=\"Plain\"><a:themeElements><a:clrScheme name=\"Plain\">{colors}</a:clrScheme><a:fontScheme name=\"Plain\"><a:majorFont>{face}</a:majorFont><a:minorFont>{face}</a:minorFont></a:fontScheme><a:fmtScheme name=\"Plain\"><a:fillStyleLst>{fill}{fill}{fill}</a:fillStyleLst><a:lnStyleLst>{line}{line}{line}</a:lnStyleLst><a:effectStyleLst>{effect}{effect}{effect}</a:effectStyleLst><a:bgFillStyleLst>{fill}{fill}{fill}</a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>"));
    pack.finish("ppt/presentation.xml", title)
}
/// The colour of the paper around a paragraph on a scan: the most common one along its edge.
fn around(i: &image::RgbImage, r: crate::Rect, w: f32) -> [u8; 3] {
    let k = i.width() as f32 / w;
    let r = r.grow(2.0);
    let mut all: Vec<[u8; 3]> = vec![];
    for s in 0..60 {
        let f = s as f32 / 59.0;
        for (x, y) in [(r.x + f * r.w, r.y), (r.x + f * r.w, r.y + r.h), (r.x, r.y + f * r.h), (r.x + r.w, r.y + f * r.h)] {
            let (x, y) = ((x * k).max(0.0) as u32, (y * k).max(0.0) as u32);
            if x < i.width() && y < i.height() {
                all.push(i.get_pixel(x, y).0);
            }
        }
    }
    all.sort_by_key(|c| c.iter().map(|v| *v as u32).sum::<u32>());
    all.get(all.len() / 2).copied().unwrap_or([255; 3])
}
fn text_box(x: &mut String, links: &mut Vec<(&'static str, String)>, p: &LaidPara, id: usize, (k, dx, dy): (f32, f32, f32), fill: Option<[u8; 3]>) {
    // Turned text has its box around its middle, level.
    let turned = (p.angle / 90.0).round() as i32 % 2 != 0;
    let (long, high) = if p.angle == 0.0 { (p.rect.w, p.rect.h) } else {
        let size = p.runs.iter().map(|r| r.size).fold(4.0, f32::max) * 1.2;
        (if turned { p.rect.h.max(p.rect.w) } else { p.rect.w.max(p.rect.h) }, size)
    };
    let (cx, cy) = (p.rect.x + p.rect.w / 2.0, p.rect.y + p.rect.h / 2.0);
    // Another font can be a little wider. One line may never break.
    let wide = if p.lines > 1 { 1.015 * long + 0.35 * p.size } else { long + 1.0 };
    let hang = p.item.as_ref().map_or(0.0, |_| (p.left - p.first).max(0.0));
    let left = match p.align {
        Align::Center => cx - wide / 2.0,
        Align::Right => cx + long / 2.0 - wide,
        _ => cx - long / 2.0,
    };
    let _ = write!(x, "<p:sp><p:nvSpPr><p:cNvPr id=\"{id}\" name=\"Text {id}\"/><p:cNvSpPr txBox=\"1\"/><p:nvPr/></p:nvSpPr><p:spPr><a:xfrm{}><a:off x=\"{}\" y=\"{}\"/><a:ext cx=\"{}\" cy=\"{}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom>", if p.angle == 0.0 { String::new() } else { format!(" rot=\"{}\"", (p.angle.rem_euclid(360.0) * 60000.0).round() as i64) }, emu(left * k + dx), emu((cy - high / 2.0) * k + dy), emu(wide * k), emu(high * k));
    match fill {
        Some(c) => {
            let _ = write!(x, "<a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill>", hex(c));
        }
        None => x.push_str("<a:noFill/>"),
    }
    let _ = write!(x, "</p:spPr><p:txBody><a:bodyPr wrap=\"{}\" lIns=\"0\" tIns=\"0\" rIns=\"0\" bIns=\"0\"><a:noAutofit/></a:bodyPr><a:p><a:pPr", if p.lines > 1 { "square" } else { "none" });
    if hang > 0.0 {
        let _ = write!(x, " marL=\"{0}\" indent=\"-{0}\"", emu(hang * k));
    } else if p.lines > 1 && p.align != Align::Center && (p.first - p.left).abs() > 1.0 {
        let _ = write!(x, " marL=\"{}\" indent=\"{}\"", emu((p.left - p.first).max(0.0) * k), emu((p.first - p.left) * k));
    }
    let _ = write!(x, " algn=\"{}\"{}>", match p.align { Align::Left => if p.rtl { "r" } else { "l" }, Align::Center => "ctr", Align::Right => "r", Align::Both => "just" }, if p.rtl { " rtl=\"1\"" } else { "" });
    if p.lead > 0.0 {
        let _ = write!(x, "<a:lnSpc><a:spcPts val=\"{}\"/></a:lnSpc>", (p.lead * k * 100.0).round() as i32);
    }
    match &p.item {
        Some(i) if i.number.is_none() => {
            let _ = write!(x, "<a:buFont typeface=\"Arial\"/><a:buChar char=\"{}\"/>", esc(&i.sign));
        }
        _ => x.push_str("<a:buNone/>"),
    }
    x.push_str("</a:pPr>");
    let run = |x: &mut String, r: &Run, link: usize| {
        let _ = write!(x, "<a:r><a:rPr lang=\"en-US\" sz=\"{}\" b=\"{}\" i=\"{}\"{}{} dirty=\"0\"><a:solidFill><a:srgbClr val=\"{}\"/></a:solidFill>", ((r.size * k * 100.0).round() as i32).clamp(100, 400000), r.look.bold as u8, r.look.italic as u8, if r.underline { " u=\"sng\"" } else { "" }, match r.shift { 1 => " baseline=\"30000\"", -1 => " baseline=\"-25000\"", _ => "" }, hex(r.color));
        let f = esc(&family(&r.look));
        let _ = write!(x, "<a:latin typeface=\"{f}\"/><a:cs typeface=\"{f}\"/>");
        if link > 0 {
            let _ = write!(x, "<a:hlinkClick r:id=\"rId{link}\"/>");
        }
        let _ = write!(x, "</a:rPr><a:t>{}</a:t></a:r>", esc(&r.text));
    };
    if let (Some(i), Some(r)) = (p.item.as_ref().filter(|i| i.number.is_some()), p.runs.first()) {
        run(x, &Run { text: format!("{}\t", i.sign), link: None, underline: false, ..r.clone() }, 0);
    }
    for r in &p.runs {
        let mut link = 0;
        if let Some(l) = r.link.as_ref().filter(|l| safe_link(l)) {
            links.push(("hyperlink", l.clone()));
            link = links.len();
        }
        run(x, r, link);
    }
    x.push_str("</a:p></p:txBody></p:sp>");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_read_as_people_write_them() {
        let n = |s: &str| number(s, false).map(|n| (n.value, n.format));
        let f = |v: f64, s: &str| Some((v, s.to_owned()));
        assert_eq!(n("12"), f(12.0, "General"));
        assert_eq!(n("1,234.50"), f(1234.5, "#,##0.00"));
        assert_eq!(n("$2,409.00"), f(2409.0, "\"$\"#,##0.00"));
        assert_eq!(n("-3.5"), f(-3.5, "0.0"));
        assert_eq!(n("\u{2212}3"), f(-3.0, "General"));
        assert_eq!(n("(120)"), f(-120.0, "0;(0)"));
        assert_eq!(n("12.5 %"), f(0.125, "0.0%"));
        assert_eq!(n("1 250 000"), f(1250000.0, "#,##0"));
        assert_eq!(n("12,34,567"), f(1234567.0, "#,##0"));
        assert_eq!(n("40 EUR"), f(40.0, "0\" EUR\""));
        for s in ["", "007", "12-05-2026", "1.2.3", "12,3", "+44 20", "1234567890123456", "3 4", "12a", "-", "$"] {
            assert_eq!(n(s), None, "{s}");
        }
        let c = |s: &str| number(s, true).map(|n| n.value);
        assert_eq!((c("1.234,56"), c("12,5"), c("1.234")), (Some(1234.56), Some(12.5), Some(1234.0)));
        assert_eq!((cell_name(0, 0), cell_name(9, 27)), ("A1".into(), "AB10".into()));
    }
}

//! Turns pages into other kinds of files: Word, Excel, PowerPoint, HTML, Markdown, RTF and plain text.
use crate::layout::*;
use crate::{ffi::*, lock, office, Doc, Rect};
use anyhow::{bail, Result};
use std::collections::HashMap;
use std::fmt::Write;
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SaveAs {
    Word,
    Excel,
    Slides,
    Html,
    Markdown,
    Rtf,
    /// Plain text that keeps the places of words.
    Text,
}
impl SaveAs {
    pub fn from_ending(s: &str) -> Option<SaveAs> {
        Some(match s.to_ascii_lowercase().as_str() {
            "docx" => SaveAs::Word,
            "xlsx" => SaveAs::Excel,
            "pptx" => SaveAs::Slides,
            "html" | "htm" => SaveAs::Html,
            "md" => SaveAs::Markdown,
            "rtf" => SaveAs::Rtf,
            "txt" => SaveAs::Text,
            _ => return None,
        })
    }
}

/// One page, ready to be written.
pub struct Leaf {
    pub(crate) sheet: Laid,
    /// The page without its text and pictures.
    pub(crate) back: Option<Image>,
    pub(crate) pictures: Vec<Image>,
    lines: Vec<String>,
}

impl Doc {
    /// Whether the author lets the text be taken out of the document.
    pub fn may_take_text(&self) -> bool {
        self.rights & lock::COPY != 0
    }

    /// Reads a page for a kind of file.
    pub fn export_page(&mut self, page: usize, to: SaveAs) -> Result<Leaf> {
        if !self.may_take_text() {
            bail!("The author does not allow copying text out of this file. Open it with the owner's password to convert it.");
        }
        let sheet = self.structure(page, to != SaveAs::Slides && to != SaveAs::Excel && to != SaveAs::Text)?;
        let mut leaf = Leaf { sheet, back: None, pictures: vec![], lines: vec![] };
        if to == SaveAs::Text {
            leaf.lines = self.grid(page)?;
        }
        if to == SaveAs::Slides {
            let geo = self.geo(page)?;
            leaf.back = self.back(page, leaf.sheet.scanned)?;
            if !leaf.sheet.scanned {
                leaf.pictures = self.images(page, &geo)?;
            }
        }
        Ok(leaf)
    }

    /// Draws a page without its text and pictures. Nothing if it is empty then.
    fn back(&mut self, page: usize, scanned: bool) -> Result<Option<Image>> {
        let h = self.raw.page(page)?;
        let p = self.p;
        unsafe {
            let mut todo: Vec<FPDF_PAGEOBJECT> = (0..p.FPDFPage_CountObjects(h)).map(|k| p.FPDFPage_GetObject(h, k)).collect();
            while let Some(o) = todo.pop() {
                match p.FPDFPageObj_GetType(o) as u32 {
                    FPDF_PAGEOBJ_FORM => todo.extend((0..p.FPDFFormObj_CountObjects(o)).map(|j| p.FPDFFormObj_GetObject(o, j as _))),
                    FPDF_PAGEOBJ_TEXT => {
                        p.FPDFPageObj_SetIsActive(o, 0);
                    }
                    FPDF_PAGEOBJ_IMAGE if !scanned => {
                        p.FPDFPageObj_SetIsActive(o, 0);
                    }
                    _ => {}
                }
            }
        }
        let (w, high) = self.geo(page)?.size();
        // Large pages do not need more detail than a screen can show.
        let k = (2200.0 / w.max(high)).min(200.0 / 72.0);
        let drawn = self.render(page, k, None);
        self.raw.drop_pages();
        let (pw, ph, px) = drawn?;
        if px.chunks_exact(4).all(|c| c[..3] == [255; 3]) {
            return Ok(None);
        }
        let (data, jpeg) = pack(pw, ph, px, scanned)?;
        Ok(Some(Image { rect: Rect { x: 0.0, y: 0.0, w, h: high }, data, jpeg }))
    }

    /// The text of a page on a grid of letters that are all equally wide.
    fn grid(&mut self, page: usize) -> Result<Vec<String>> {
        let geo = self.geo(page)?;
        let t = self.page_text(page)?;
        let mut segs = t.segs(&geo, false).0;
        segs.extend(t.segs(&geo, true).0);
        let (level, leaning): (Vec<_>, Vec<_>) = segs.into_iter().partition(|s| s.angle == 0.0);
        let mut segs = level;
        segs.sort_by(|a, b| a.base.total_cmp(&b.base));
        let mut widths: Vec<f32> = segs.iter().filter(|s| s.chars.len() > 3).flat_map(|s| vec![(s.x1 - s.x0) / s.chars.len() as f32; s.chars.len()]).collect();
        widths.sort_by(f32::total_cmp);
        let cell = widths.get(widths.len() / 3).copied().unwrap_or(5.0).max(1.5);
        let left = segs.iter().map(|s| s.x0).fold(f32::MAX, f32::min);
        let mut out: Vec<String> = vec![];
        let mut last: Option<(f32, f32)> = None;
        let mut i = 0;
        while i < segs.len() {
            let first = &segs[i];
            let n = segs[i..].iter().take_while(|s| s.base - first.base < 0.35 * first.size.max(s.size)).count();
            let mut row: Vec<_> = segs[i..i + n].iter().collect();
            row.sort_by(|a, b| a.x0.total_cmp(&b.x0));
            if let Some((base, size)) = last {
                let empty = ((first.base - base) / (1.25 * size.max(first.size)) - 0.6).floor().clamp(0.0, 3.0);
                out.extend(vec![String::new(); empty as usize]);
            }
            let mut line = String::new();
            for s in row {
                let at = ((s.x0 - left) / cell).round().min(400.0) as usize;
                let have = line.chars().count();
                line.extend(std::iter::repeat_n(' ', at.saturating_sub(have).max((have > 0) as usize)));
                line.extend(s.chars.iter().map(|c| c.u));
            }
            last = Some((first.base, first.size));
            out.push(line.trim_end().to_owned());
            i += n;
        }
        out.extend(leaning.into_iter().map(|s| s.chars.iter().map(|c| c.u).collect()));
        Ok(out)
    }
}

/// What was written, for the message to the user.
#[derive(serde::Serialize, Default, Debug)]
pub struct Written {
    pub tables: usize,
    /// Pictures of a Markdown file are put in a folder next to it.
    pub folder: Option<String>,
}

/// Writes pages that were read to a file.
pub fn export_write(mut leaves: Vec<Leaf>, to: SaveAs, path: &Path, title: &str) -> Result<Written> {
    let mut told = Written::default();
    if to == SaveAs::Text {
        let pages: Vec<String> = leaves.iter().map(|l| l.lines.join("\n")).collect();
        let s = pages.join("\n\u{c}\n") + "\n";
        no_text(s.trim().is_empty())?;
        // Editors on Windows want both signs at the end of a line, and a mark that tells the encoding.
        std::fs::write(path, if cfg!(windows) { format!("\u{feff}{}", s.replace('\n', "\r\n")) } else { s })?;
        return Ok(told);
    }
    if to != SaveAs::Excel && to != SaveAs::Slides {
        let empty = leaves.iter().all(|l| l.sheet.parts().next().is_none() && l.sheet.leaning.is_empty());
        no_text(empty)?;
    }
    if to == SaveAs::Slides {
        return Ok(std::fs::write(path, office::slides(&leaves, title)?).map(|_| told)?);
    }
    let mut sheets: Vec<Laid> = leaves.drain(..).map(|l| l.sheet).collect();
    let furniture = furniture(&mut sheets);
    mend(&mut sheets);
    let plan = Plan::of(&sheets);
    let data = match to {
        SaveAs::Word => office::word(&sheets, &plan, &furniture, title)?,
        SaveAs::Excel => {
            told.tables = sheets.iter().flat_map(Laid::tables).count();
            if told.tables == 0 {
                bail!("No table was found on these pages. Tables are found by their lines, or by columns with clear space between them.");
            }
            office::excel(&sheets, title)?
        }
        SaveAs::Html => html(&sheets, &plan, title).into_bytes(),
        SaveAs::Rtf => rtf(&sheets, &plan).into_bytes(),
        _ => {
            let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned()).unwrap_or_default();
            let folder = format!("{stem}-pictures");
            let (s, pictures) = markdown(&sheets, &plan, &folder);
            if !pictures.is_empty() {
                let dir = path.with_file_name(&folder);
                std::fs::create_dir_all(&dir)?;
                for (name, i) in pictures {
                    std::fs::write(dir.join(name), &i.data)?;
                }
                told.folder = Some(folder);
            }
            s.into_bytes()
        }
    };
    std::fs::write(path, data)?;
    Ok(told)
}
fn no_text(empty: bool) -> Result<()> {
    if empty {
        bail!("There is nothing on these pages that can be written. If they are scans, recognise their text first.");
    }
    Ok(())
}

/// Lines that stand on most pages at the same place: headings of the page, and page numbers.
#[derive(Default)]
pub(crate) struct Furniture {
    pub head: Vec<LaidPara>,
    pub foot: Vec<LaidPara>,
}
/// Takes repeated lines at the top and bottom out of the pages.
pub(crate) fn furniture(sheets: &mut [Laid]) -> Furniture {
    let mut out = Furniture::default();
    if sheets.len() < 2 {
        return out;
    }
    let edge = |p: &LaidPara, h: f32| if p.rect.y + p.rect.h < 0.12 * h { Some(true) } else if p.rect.y > 0.88 * h { Some(false) } else { None };
    let key = |p: &LaidPara, top: bool| {
        let t: String = p.text().split(|c: char| c.is_ascii_digit()).filter(|s| !s.is_empty()).collect::<Vec<_>>().join("#");
        let t = if p.text().trim().chars().all(|c| c.is_ascii_digit()) { "#".into() } else { t.trim().to_owned() };
        (top, (p.rect.y / 6.0).round() as i32, t)
    };
    let mut count: HashMap<(bool, i32, String), usize> = HashMap::new();
    for s in sheets.iter() {
        let mut seen: Vec<_> = s.parts().filter_map(|x| if let LaidPart::LaidPara(p) = x { Some(p) } else { None }).filter(|p| p.lines < 3).filter_map(|p| Some(key(p, edge(p, s.h)?))).collect();
        seen.sort();
        seen.dedup();
        seen.into_iter().for_each(|k| *count.entry(k).or_default() += 1);
    }
    let least = (sheets.len() * 2).div_ceil(5).max(2);
    for (i, s) in sheets.iter_mut().enumerate() {
        let h = s.h;
        for c in s.bands.iter_mut().flat_map(|b| &mut b.columns) {
            c.parts.retain(|x| {
                let LaidPart::LaidPara(p) = x else { return true };
                let Some(top) = edge(p, h).filter(|_| p.lines < 3) else { return true };
                if count.get(&key(p, top)).copied().unwrap_or(0) < least {
                    return true;
                }
                let list = if top { &mut out.head } else { &mut out.foot };
                if i < 2 && !list.iter().any(|q| key(q, top) == key(p, top)) {
                    list.push(p.clone());
                }
                false
            });
        }
        s.bands.iter_mut().for_each(|b| b.columns.retain(|c| !c.parts.is_empty()));
        s.bands.retain(|b| !b.columns.is_empty());
    }
    out
}

/// Joins paragraphs and tables that go on in the next column or on the next page.
pub(crate) fn mend(sheets: &mut [Laid]) {
    // The place of the last column that was seen: page, band and column.
    let mut last: Option<(usize, usize, usize)> = None;
    for i in 0..sheets.len() {
        for j in 0..sheets[i].bands.len() {
            for k in 0..sheets[i].bands[j].columns.len() {
                // Bands of one page that follow each other were parted for a reason.
                let near = last.filter(|l| l.0 != i || l.1 == j);
                if let Some(l) = near {
                    let next = &mut sheets[i].bands[j].columns[k];
                    if !next.parts.is_empty() {
                        let first = next.parts.remove(0);
                        let end = sheets[l.0].bands[l.1].columns[l.2].parts.last_mut();
                        let left = match end {
                            Some(e) => joined(e, first),
                            None => Some(first),
                        };
                        if let Some(first) = left {
                            sheets[i].bands[j].columns[k].parts.insert(0, first);
                        } else if l.0 != i {
                            sheets[i].flows = true;
                        } else {
                            sheets[i].bands[j].columns[k].flows = true;
                        }
                    }
                }
                if !sheets[i].bands[j].columns[k].parts.is_empty() {
                    last = Some((i, j, k));
                }
            }
        }
    }
}
/// Adds a part to the one before, or gives it back.
fn joined(a: &mut LaidPart, b: LaidPart) -> Option<LaidPart> {
    match (a, b) {
        (LaidPart::LaidPara(p), LaidPart::LaidPara(q)) => {
            let (x, y) = (p.text(), q.text());
            let open = x.trim_end().ends_with(|c: char| c.is_alphanumeric() || ",;-\u{2010}".contains(c));
            let same = (p.size / q.size - 1.0).abs() < 0.05 && p.bold() == q.bold() && p.lines > 1;
            if !(open && same && q.item.is_none() && y.trim_start().starts_with(char::is_lowercase)) {
                return Some(LaidPart::LaidPara(q));
            }
            if let Some(r) = p.runs.last_mut() {
                r.text.truncate(r.text.trim_end().len());
                let whole = r.text.strip_suffix(['-', '\u{2010}']).filter(|t| t.ends_with(char::is_lowercase)).map(str::to_owned);
                match whole {
                    Some(t) => r.text = t,
                    None => r.text.push(' '),
                }
            }
            p.lines += q.lines;
            p.runs.extend(q.runs);
            None
        }
        (LaidPart::Table(p), LaidPart::Table(q)) => {
            let same = p.widths.len() == q.widths.len() && p.ruled == q.ruled && p.widths.len() > 1 && p.widths.iter().zip(&q.widths).all(|(a, b)| (a - b).abs() < if p.ruled { 3.0 } else { 0.15 * a.max(*b) });
            if !same {
                return Some(LaidPart::Table(q));
            }
            // The first row is often said again on every page.
            let text = |r: &LaidRow| r.cells.iter().map(Cell::text).collect::<Vec<_>>();
            let skip = !p.rows.is_empty() && !q.rows.is_empty() && text(&p.rows[0]) == text(&q.rows[0]);
            p.rows.extend(q.rows.into_iter().skip(skip as usize));
            None
        }
        (_, b) => Some(b),
    }
}

/// Which paragraphs are headings, and how normal text looks.
pub(crate) struct Plan {
    pub size: f32,
    pub family: String,
    /// Sizes of the headings, from large to small.
    sizes: Vec<f32>,
}
impl Plan {
    pub fn of(sheets: &[Laid]) -> Plan {
        let mut sizes: HashMap<i32, usize> = HashMap::new();
        let mut families: HashMap<String, usize> = HashMap::new();
        for r in sheets.iter().flat_map(Laid::paras).flat_map(|p| &p.runs) {
            *sizes.entry((r.size * 2.0).round() as i32).or_default() += r.text.len();
            *families.entry(family(&r.look)).or_default() += r.text.len();
        }
        let size = sizes.into_iter().max_by_key(|s| (s.1, s.0)).map_or(11.0, |s| s.0 as f32 / 2.0);
        let family = families.into_iter().max_by(|a, b| a.1.cmp(&b.1).then(b.0.cmp(&a.0))).map_or("Arial".into(), |f| f.0);
        let mut plan = Plan { size, family, sizes: vec![] };
        let mut found: Vec<f32> = sheets.iter().flat_map(Laid::parts).filter_map(|p| if let LaidPart::LaidPara(p) = p { Some(p) } else { None }).filter(|p| plan.large(p)).map(|p| p.size).collect();
        found.sort_by(|a, b| b.total_cmp(a));
        found.dedup_by(|a, b| *b / *a < 1.07);
        found.truncate(4);
        plan.sizes = found;
        plan
    }
    fn short(&self, p: &LaidPara) -> bool {
        let t = p.text();
        let n = t.trim().chars().count();
        p.lines <= 3 && n > 1 && n < 180 && t.chars().any(char::is_alphabetic) && p.item.as_ref().is_none_or(|i| i.number.is_some())
    }
    fn large(&self, p: &LaidPara) -> bool {
        self.short(p) && p.size > 1.12 * self.size
    }
    /// The level of a heading, from 1. 0 for other text.
    pub fn level(&self, p: &LaidPara) -> usize {
        if self.large(p) {
            return self.sizes.iter().position(|s| p.size > s / 1.07).unwrap_or(3) + 1;
        }
        let t = p.text();
        let bold = self.short(p) && p.lines == 1 && p.bold() && p.size > 0.95 * self.size && p.before > 0.4 * p.size && !t.trim_end().ends_with(['.', ',', ':', ';']);
        if bold { (self.sizes.len() + 1).min(5) } else { 0 }
    }
}

/// The name of a font as other programs know it.
pub(crate) fn family(l: &crate::fonts::Look) -> String {
    let n: String = l.family.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let starts = |list: &[&str]| list.iter().any(|s| n.starts_with(s));
    if starts(&["liberationsans", "helvetica", "nimbussan", "texgyreheros", "arialmt", "arimo", "freesans"]) || n == "arial" {
        "Arial"
    } else if starts(&["liberationserif", "times", "nimbusrom", "texgyretermes", "tinos", "freeserif", "cmr", "cmb", "cmti", "cmsl", "sfrm", "lmroman", "computermodern"]) {
        "Times New Roman"
    } else if starts(&["liberationmono", "courier", "nimbusmon", "texgyrecursor", "cousine", "freemono", "cmtt", "lmmono"]) {
        "Courier New"
    } else if starts(&["cmmi", "cmsy", "cmex", "msbm"]) {
        "Cambria Math"
    } else if n.is_empty() {
        if l.mono { "Courier New" } else if l.serif { "Times New Roman" } else { "Arial" }
    } else {
        return l.family.clone();
    }
    .into()
}

/// Makes text safe for XML and HTML. Signs that XML does not allow are left out.
pub(crate) fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\t' | '\n' => o.push(c),
            c if c < ' ' || matches!(c, '\u{7f}'..='\u{9f}' | '\u{fffe}' | '\u{ffff}') => {}
            c => o.push(c),
        }
    }
    o
}
pub(crate) fn hex(c: [u8; 3]) -> String {
    format!("{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}
/// Only links that open a page or a letter are kept.
pub(crate) fn safe_link(s: &str) -> bool {
    let l = s.trim().to_ascii_lowercase();
    ["http://", "https://", "mailto:", "tel:"].iter().any(|p| l.starts_with(p))
}

fn html_runs(p: &LaidPara, plan: &Plan, heading: bool) -> String {
    let mut o = String::new();
    for r in &p.runs {
        let mut t = esc(&r.text).replace('\t', "&emsp;");
        if t.trim().is_empty() {
            o.push_str(&t);
            continue;
        }
        let mut style = String::new();
        if r.color != [0; 3] && r.link.is_none() {
            let _ = write!(style, "color:#{}", hex(r.color));
        }
        if !heading && (r.size / p.size - 1.0).abs() > 0.12 {
            let _ = write!(style, "{}font-size:{}pt", if style.is_empty() { "" } else { ";" }, (r.size * 10.0).round() / 10.0);
        }
        if !style.is_empty() {
            t = format!("<span style=\"{style}\">{t}</span>");
        }
        for (on, tag) in [(r.look.mono && !plan.family.contains("Courier"), "code"), (r.look.bold && !heading, "strong"), (r.look.italic, "em"), (r.underline && r.link.is_none(), "u"), (r.shift > 0, "sup"), (r.shift < 0, "sub")] {
            if on {
                t = format!("<{tag}>{t}</{tag}>");
            }
        }
        if let Some(l) = r.link.as_ref().filter(|l| safe_link(l)) {
            t = format!("<a href=\"{}\">{t}</a>", esc(l));
        }
        o.push_str(&t);
    }
    o.trim_end().to_owned()
}
fn html_style(p: &LaidPara, plan: &Plan, heading: bool) -> String {
    let mut s = vec![];
    match p.align {
        Align::Left => {}
        Align::Center => s.push("text-align:center".to_owned()),
        Align::Right => s.push("text-align:right".to_owned()),
        Align::Both => s.push("text-align:justify".to_owned()),
    }
    if !heading && (p.size / plan.size - 1.0).abs() > 0.12 {
        s.push(format!("font-size:{}pt", (p.size * 10.0).round() / 10.0));
    }
    let dir = if p.rtl { " dir=\"rtl\"" } else { "" };
    if s.is_empty() { dir.into() } else { format!("{dir} style=\"{}\"", s.join(";")) }
}

/// Writes paragraphs, with list items inside of lists.
fn html_paras<'a>(o: &mut String, open: &mut Vec<&'static str>, p: &'a LaidPara, plan: &Plan, inline: bool) {
    let level = if inline { 0 } else { plan.level(p) };
    if let (0, Some(i)) = (level, &p.item) {
        let kind = if i.number.is_some() { "ol" } else { "ul" };
        while open.len() > i.level + 1 {
            let _ = write!(o, "</li></{}>", open.pop().unwrap());
        }
        if open.len() == i.level + 1 {
            o.push_str("</li>\n");
            if open[i.level] != kind {
                let _ = write!(o, "</{}>\n", open.pop().unwrap());
            }
        }
        while open.len() < i.level + 1 {
            let start = i.number.filter(|n| *n > 1).map_or(String::new(), |n| format!(" start=\"{n}\""));
            let style = match i.sign.trim_matches(['(', ')', '.']).chars().next() {
                Some('a'..='z') if kind == "ol" => " type=\"a\"",
                Some('A'..='Z') if kind == "ol" => " type=\"A\"",
                _ => "",
            };
            let style = if ["i", "ii", "iii", "iv", "vi", "vii", "viii", "ix"].contains(&i.sign.trim_matches(['(', ')', '.'])) { " type=\"i\"" } else { style };
            let _ = write!(o, "<{kind}{start}{style}>\n");
            open.push(kind);
            if open.len() < i.level + 1 {
                o.push_str("<li>");
            }
        }
        let _ = write!(o, "<li>{}", html_runs(p, plan, false));
        return;
    }
    html_close(o, open);
    let sign = p.item.as_ref().map_or(String::new(), |i| esc(&i.sign) + " ");
    let tag = if level > 0 { format!("h{level}") } else { "p".into() };
    let _ = writeln!(o, "<{tag}{}>{sign}{}</{tag}>", html_style(p, plan, level > 0), html_runs(p, plan, level > 0));
}
fn html_close(o: &mut String, open: &mut Vec<&'static str>) {
    while let Some(k) = open.pop() {
        let _ = writeln!(o, "</li></{k}>");
    }
}

fn html(sheets: &[Laid], plan: &Plan, title: &str) -> String {
    let serif = sheets.iter().flat_map(Laid::paras).flat_map(|p| &p.runs).find(|r| family(&r.look) == plan.family).is_some_and(|r| r.look.serif);
    let mut o = format!(
        "<!DOCTYPE html>\n<html>\n<head>\n<meta charset=\"utf-8\">\n<meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{}</title>\n<style>\nbody {{ font: {}pt/1.45 \"{}\", {}; max-width: 46em; margin: 2em auto; padding: 0 1em; color: #000; background: #fff; }}\nimg {{ max-width: 100%; height: auto; }}\ntable {{ border-collapse: collapse; margin: 1em 0; }}\ntd, th {{ padding: .25em .6em; vertical-align: top; text-align: left; }}\n.ruled td, .ruled th {{ border: 1px solid #888; }}\ntd p, th p {{ margin: 0; }}\nhr {{ border: 0; border-top: 1px solid #888; }}\n</style>\n</head>\n<body>\n",
        esc(title),
        plan.size,
        esc(&plan.family),
        if serif { "serif" } else { "sans-serif" }
    );
    let mut open = vec![];
    for s in sheets {
        for part in s.parts() {
            if !matches!(part, LaidPart::LaidPara(_)) {
                html_close(&mut o, &mut open);
            }
            match part {
                LaidPart::LaidPara(p) => html_paras(&mut o, &mut open, p, plan, false),
                LaidPart::Rule(..) => o.push_str("<hr>\n"),
                LaidPart::Picture(i) => {
                    let _ = writeln!(o, "<p><img alt=\"\" width=\"{}\" src=\"data:image/{};base64,{}\"></p>", (i.rect.w * 96.0 / 72.0).round(), if i.jpeg { "jpeg" } else { "png" }, base64(&i.data));
                }
                LaidPart::Table(t) => {
                    let _ = writeln!(o, "<table{}>", if t.ruled { " class=\"ruled\"" } else { "" });
                    for (k, r) in t.rows.iter().enumerate() {
                        o.push_str("<tr>");
                        let head = k == 0 && t.rows.len() > 1 && heading_row(r);
                        for c in &r.cells {
                            let tag = if head { "th" } else { "td" };
                            let _ = write!(o, "<{tag}");
                            if c.columns > 1 {
                                let _ = write!(o, " colspan=\"{}\"", c.columns);
                            }
                            if c.rows > 1 {
                                let _ = write!(o, " rowspan=\"{}\"", c.rows);
                            }
                            if let Some(f) = c.fill {
                                let _ = write!(o, " style=\"background:#{}\"", hex(f));
                            }
                            o.push('>');
                            let mut inner = vec![];
                            c.paras.iter().for_each(|p| html_paras(&mut o, &mut inner, p, plan, true));
                            html_close(&mut o, &mut inner);
                            let _ = write!(o, "</{tag}>");
                        }
                        o.push_str("</tr>\n");
                    }
                    o.push_str("</table>\n");
                }
            }
        }
        if !s.leaning.is_empty() {
            html_close(&mut o, &mut open);
            s.leaning.iter().for_each(|p| html_paras(&mut o, &mut open, p, plan, true));
        }
    }
    html_close(&mut o, &mut open);
    o.push_str("</body>\n</html>\n");
    o
}
/// Whether the cells of a row are all bold or coloured.
pub(crate) fn heading_row(r: &LaidRow) -> bool {
    r.cells.iter().filter(|c| !c.paras.is_empty()).all(|c| c.fill.is_some() || c.paras.iter().all(LaidPara::bold))
}
fn base64(b: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut o = String::with_capacity(b.len() * 4 / 3 + 4);
    for c in b.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            o.push(if i > c.len() { '=' } else { A[(n >> (18 - 6 * i) & 63) as usize] as char });
        }
    }
    o
}

fn md_text(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        if "\\`*_[]<>|#".contains(c) {
            o.push('\\');
        }
        o.push(if c == '\t' { ' ' } else { c });
    }
    o
}
fn md_runs(p: &LaidPara, heading: bool) -> String {
    let mut o = String::new();
    for r in &p.runs {
        let body = r.text.trim();
        if body.is_empty() {
            o.push_str(&r.text);
            continue;
        }
        // The signs must touch the word, so blanks go outside.
        let (a, b) = (&r.text[..r.text.len() - r.text.trim_start().len()], &r.text[r.text.trim_end().len()..]);
        let sign = match (r.look.bold && !heading, r.look.italic) {
            (true, true) => "***",
            (true, false) => "**",
            (false, true) => "*",
            _ => "",
        };
        // Next to a letter, signs would not be understood.
        let glued = a.is_empty() && o.ends_with(char::is_alphanumeric);
        let mut t = if r.look.mono && !body.contains('`') { format!("`{body}`") } else { md_text(body) };
        if !glued {
            t = format!("{sign}{t}{sign}");
        }
        if r.shift != 0 {
            let tag = if r.shift > 0 { "sup" } else { "sub" };
            t = format!("<{tag}>{t}</{tag}>");
        }
        if let Some(l) = r.link.as_ref().filter(|l| safe_link(l)) {
            let l = l.replace(['<', '>', '\n'], "");
            t = if l.contains([' ', '(', ')']) { format!("[{t}](<{l}>)") } else { format!("[{t}]({l})") };
        }
        let _ = write!(o, "{a}{t}{b}");
    }
    o.trim().to_owned()
}
fn markdown<'a>(sheets: &'a [Laid], plan: &Plan, folder: &str) -> (String, Vec<(String, &'a Image)>) {
    let mut o = String::new();
    let mut pictures = vec![];
    let mut list = false;
    for s in sheets {
        for part in s.parts() {
            let item = matches!(part, LaidPart::LaidPara(p) if p.item.is_some() && plan.level(p) == 0);
            if list && !item {
                o.push('\n');
            }
            list = item;
            match part {
                LaidPart::LaidPara(p) => {
                    let level = plan.level(p);
                    let t = md_runs(p, level > 0);
                    match &p.item {
                        Some(i) if level == 0 => {
                            let sign = i.number.map_or("-".to_owned(), |n| format!("{n}."));
                            let _ = writeln!(o, "{}{sign} {t}", "    ".repeat(i.level));
                        }
                        i => {
                            let sign = i.as_ref().map_or(String::new(), |i| i.sign.clone() + " ");
                            // A number and a dot at the start would make a list.
                            let _ = write!(o, "{}{}{sign}{t}\n\n", "#".repeat(level), if level > 0 { " " } else { "" });
                        }
                    }
                }
                LaidPart::Rule(..) => o.push_str("---\n\n"),
                LaidPart::Picture(i) => {
                    let name = format!("picture-{}.{}", pictures.len() + 1, if i.jpeg { "jpg" } else { "png" });
                    let _ = write!(o, "![](<{folder}/{name}>)\n\n");
                    pictures.push((name, i));
                }
                LaidPart::Table(t) => {
                    for (k, r) in t.rows.iter().enumerate() {
                        let mut cells = vec![String::new(); t.widths.len()];
                        for c in &r.cells {
                            cells[c.column] = c.paras.iter().map(|p| p.item.as_ref().map_or(String::new(), |i| md_text(&i.sign) + " ") + &md_runs(p, k == 0)).collect::<Vec<_>>().join("<br>");
                        }
                        let _ = writeln!(o, "| {} |", cells.join(" | "));
                        if k == 0 {
                            let line: String = (0..t.widths.len()).map(|c| {
                                let all = || t.rows.iter().skip(1).flat_map(|r| &r.cells).filter(|x| x.column == c && !x.paras.is_empty());
                                let every = |a| all().next().is_some() && all().all(|x| x.paras.iter().all(|p| p.align == a));
                                if every(Align::Right) { " ---: |" } else if every(Align::Center) { " :---: |" } else { " --- |" }
                            }).collect();
                            let _ = writeln!(o, "|{line}");
                        }
                    }
                    o.push('\n');
                }
            }
        }
        for p in &s.leaning {
            let _ = write!(o, "{}\n\n", md_runs(p, false));
        }
    }
    (o.trim_end().to_owned() + "\n", pictures)
}

/// Text for an RTF file, which itself only has plain letters.
fn rtf_text(s: &str) -> String {
    let mut o = String::new();
    for c in s.chars() {
        match c {
            '\\' | '{' | '}' => {
                o.push('\\');
                o.push(c);
            }
            '\t' => o.push_str("\\tab "),
            ' '..='~' => o.push(c),
            c if c < ' ' => {}
            c => c.encode_utf16(&mut [0; 2]).iter().for_each(|u| {
                let _ = write!(o, "\\u{}?", *u as i16);
            }),
        }
    }
    o
}
fn rtf(sheets: &[Laid], plan: &Plan) -> String {
    let mut fonts: Vec<String> = vec![plan.family.clone()];
    let mut colors: Vec<[u8; 3]> = vec![];
    for r in sheets.iter().flat_map(Laid::paras).flat_map(|p| &p.runs) {
        let f = family(&r.look);
        if !fonts.contains(&f) {
            fonts.push(f);
        }
        if !colors.contains(&r.color) {
            colors.push(r.color);
        }
    }
    let fills = sheets.iter().flat_map(Laid::tables).flat_map(|t| &t.rows).flat_map(|r| &r.cells).filter_map(|c| c.fill);
    for f in fills {
        if !colors.contains(&f) {
            colors.push(f);
        }
    }
    let tw = |v: f32| (v * 20.0).round() as i32;
    let color = |c: [u8; 3]| colors.iter().position(|x| *x == c).map_or(0, |i| i + 1);
    let runs = |p: &LaidPara| {
        let mut o = String::new();
        for r in &p.runs {
            let mut s = format!("\\f{}\\fs{}\\cf{}", fonts.iter().position(|f| *f == family(&r.look)).unwrap_or(0), (r.size * 2.0).round() as i32, color(r.color));
            for (on, w) in [(r.look.bold, "\\b"), (r.look.italic, "\\i"), (r.underline, "\\ul"), (r.shift > 0, "\\super"), (r.shift < 0, "\\sub")] {
                if on {
                    s.push_str(w);
                }
            }
            let t = format!("{{{s} {}}}", rtf_text(&r.text));
            match r.link.as_ref().filter(|l| safe_link(l)) {
                Some(l) => {
                    let _ = write!(o, "{{\\field{{\\*\\fldinst{{HYPERLINK \"{}\"}}}}{{\\fldrslt{t}}}}}", rtf_text(&l.replace('"', "%22")));
                }
                None => o.push_str(&t),
            }
        }
        o
    };
    let para = |p: &LaidPara, x: f32, cell: bool| {
        let mut o = String::from("\\pard\\plain");
        if cell {
            o.push_str("\\intbl");
        }
        if p.rtl {
            o.push_str("\\rtlpar");
        }
        o.push_str(match p.align {
            Align::Left => "\\ql",
            Align::Center => "\\qc",
            Align::Right => "\\qr",
            Align::Both => "\\qj",
        });
        let level = if cell { 0 } else { plan.level(p) };
        if level > 0 {
            let _ = write!(o, "\\outlinelevel{}\\keepn", level - 1);
        }
        if matches!(p.align, Align::Left | Align::Both) {
            let (left, first) = (x + p.left, p.first - p.left);
            let _ = write!(o, "\\li{}\\ri{}\\fi{}", tw(left), tw(p.right), tw(first));
            if p.item.is_some() {
                let _ = write!(o, "\\tx{}", tw(left));
            }
        }
        let _ = write!(o, "\\sb{} ", tw(p.before.min(72.0)));
        if let Some(i) = &p.item {
            let _ = write!(o, "{{\\f0\\fs{} {}\\tab}}", (p.size * 2.0).round() as i32, rtf_text(&i.sign));
        }
        o + &runs(p)
    };
    let mut o = String::from("{\\rtf1\\ansi\\ansicpg1252\\deff0\\uc1\n{\\fonttbl");
    for (i, f) in fonts.iter().enumerate() {
        let _ = write!(o, "{{\\f{i}\\fnil {};}}", rtf_text(&f.replace(';', "")));
    }
    o.push_str("}\n{\\colortbl;");
    for c in &colors {
        let _ = write!(o, "\\red{}\\green{}\\blue{};", c[0], c[1], c[2]);
    }
    o.push_str("}\n");
    let (w, h) = sheets.first().map_or((612.0, 792.0), |s| (s.w, s.h));
    let m = margins(sheets, w, h);
    let _ = writeln!(o, "\\paperw{}\\paperh{}\\margl{}\\margr{}\\margt{}\\margb{}{}", tw(w), tw(h), tw(m.0), tw(m.1), tw(m.2), tw(m.3), if w > h { "\\landscape" } else { "" });
    for (n, s) in sheets.iter().enumerate() {
        if n > 0 && !s.flows {
            o.push_str("\\page\n");
        }
        for c in s.bands.iter().flat_map(|b| &b.columns) {
            let x = (c.x0 - m.0).max(0.0);
            let x = if s.bands.iter().any(|b| b.columns.len() > 1) { 0.0 } else { x };
            for part in &c.parts {
                match part {
                    LaidPart::LaidPara(p) => {
                        let _ = writeln!(o, "{}\\par", para(p, x, false));
                    }
                    LaidPart::Rule(..) => o.push_str("\\pard\\brdrb\\brdrs\\brdrw10\\fs4\\par\n"),
                    LaidPart::Picture(i) => {
                        let _ = write!(o, "\\pard\\sb120 {{\\pict\\{}\\picwgoal{}\\pichgoal{}\n", if i.jpeg { "jpegblip" } else { "pngblip" }, tw(i.rect.w), tw(i.rect.h));
                        for l in i.data.chunks(64) {
                            l.iter().for_each(|b| {
                                let _ = write!(o, "{b:02x}");
                            });
                            o.push('\n');
                        }
                        o.push_str("}\\par\n");
                    }
                    LaidPart::Table(t) => {
                        let ends: Vec<f32> = t.widths.iter().scan(0.0, |a, w| { *a += w; Some(*a) }).collect();
                        // Cells that a cell from above covers are written as well.
                        let mut above: HashMap<usize, usize> = HashMap::new();
                        for r in &t.rows {
                            let mut line = format!("\\trowd\\trgaph60\\trleft{}", tw((t.rect.x - m.0).max(0.0)));
                            let mut text = String::new();
                            let mut c = 0;
                            while c < t.widths.len() {
                                let own = r.cells.iter().find(|x| x.column == c);
                                let wide = own.map_or(1, |x| x.columns);
                                if let Some(x) = own.filter(|x| x.rows > 1) {
                                    above.insert(c, x.rows);
                                    line.push_str("\\clvmgf");
                                } else if own.is_none() && above.contains_key(&c) {
                                    line.push_str("\\clvmrg");
                                }
                                if t.ruled {
                                    ["t", "l", "b", "r"].iter().for_each(|e| {
                                        let _ = write!(line, "\\clbrdr{e}\\brdrs\\brdrw10");
                                    });
                                }
                                if let Some(f) = own.and_then(|x| x.fill) {
                                    let _ = write!(line, "\\clcbpat{}", color(f));
                                }
                                let _ = write!(line, "\\cellx{}", tw((t.rect.x - m.0).max(0.0) + ends[(c + wide - 1).min(ends.len() - 1)]));
                                let paras: Vec<String> = own.map(|x| x.paras.iter().map(|p| para(p, 0.0, true)).collect()).unwrap_or_default();
                                let _ = write!(text, "{}\\cell\n", if paras.is_empty() { "\\pard\\intbl ".into() } else { paras.join("\\par\n") });
                                c += wide;
                            }
                            above.retain(|_, n| {
                                *n -= 1;
                                *n > 0
                            });
                            let _ = write!(o, "{line}\n{text}\\row\n");
                        }
                        o.push_str("\\pard\n");
                    }
                }
            }
        }
        for p in &s.leaning {
            let _ = writeln!(o, "{}\\par", para(p, 0.0, false));
        }
    }
    o.push('}');
    o
}

/// Left, right, top and bottom margins of the pages with this size.
pub(crate) fn margins(sheets: &[Laid], w: f32, h: f32) -> (f32, f32, f32, f32) {
    let mut m = (w, w, h, h);
    for s in sheets.iter().filter(|s| (s.w - w).abs() < 1.0 && (s.h - h).abs() < 1.0) {
        for c in s.bands.iter().flat_map(|b| &b.columns) {
            for r in c.parts.iter().map(LaidPart::rect) {
                m = (m.0.min(r.x), m.1.min(w - r.x - r.w), m.2.min(r.y), m.3.min(h - r.y - r.h));
            }
        }
    }
    let side = |v: f32, all: f32| if v > 0.35 * all { 0.1 * all } else { v.max(14.0) };
    // Fonts of another computer can need a little more space.
    (side(m.0, w), side(m.1, w).max(14.0), side(m.2, h), side(m.3 * 0.5, h))
}

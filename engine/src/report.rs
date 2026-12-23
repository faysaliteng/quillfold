//! Lists that can be saved: the comments of a document, and what two documents differ in.
use crate::text::Para;
use crate::{read_wide, AnnotView, Comparison, Doc, Engine, Kind, Rect, Restyle};
use anyhow::Result;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Answer {
    pub author: String,
    /// As it is in the file. The window writes it the way of the place and its time before a report is made.
    pub date: String,
    pub text: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, Default)]
pub struct Remark {
    pub page: usize,
    pub kind: String,
    pub author: String,
    pub date: String,
    pub text: String,
    /// The words of the page that it marks.
    pub marked: String,
    pub status: String,
    pub answers: Vec<Answer>,
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Text,
    Markdown,
    Csv,
    Pdf,
}

fn title(a: &AnnotView) -> &'static str {
    match (a.kind.as_str(), a.variant.as_str()) {
        (_, "distance") => "Distance",
        (_, "path") => "Path length",
        (_, "area") => "Area",
        (_, "callout") => "Callout",
        (_, "cloud") => "Cloud",
        (_, "polyline") => "Open shape",
        (_, "replace") => "Replace",
        ("caret", _) => "Insert",
        ("highlight", _) => "Highlight",
        ("underline", _) => "Underline",
        ("strikeout", _) => "Strike out",
        ("squiggly", _) => "Squiggly line",
        ("note", _) => "Note",
        ("freetext", _) => "Text box",
        ("line", _) => "Line",
        ("square", _) => "Rectangle",
        ("circle", _) => "Ellipse",
        ("polygon", _) => "Polygon",
        ("stamp", "tape") => "Calculator tape",
        ("stamp", _) => "Stamp",
        ("file", _) => "Attached file",
        _ => "Drawing",
    }
}

impl Doc {
    /// The comments of a page from top to bottom, with their answers.
    pub fn remarks(&mut self, page: usize) -> Result<Vec<Remark>> {
        let all = self.annots(page)?;
        let mut main: Vec<&AnnotView> = all.iter().filter(|a| a.reply_to.is_none() && a.variant != "part").collect();
        main.sort_by(|a, b| a.rect.y.total_cmp(&b.rect.y).then(a.rect.x.total_cmp(&b.rect.x)));
        main.into_iter()
            .map(|a| {
                // Answers can have answers of their own.
                let mut thread = vec![a.id];
                let mut i = 0;
                while i < thread.len() {
                    let more: Vec<usize> = all.iter().filter(|b| b.reply_to == Some(thread[i]) && b.variant != "part" && !thread.contains(&b.id)).map(|b| b.id).collect();
                    thread.extend(more);
                    i += 1;
                }
                let mut under: Vec<&AnnotView> = all.iter().filter(|b| b.id != a.id && thread.contains(&b.id)).collect();
                under.sort_by(|a, b| a.date.cmp(&b.date));
                let status = under.iter().rfind(|b| !b.state.is_empty() && b.state != "None").map(|b| b.state.clone()).unwrap_or_default();
                let answers = under.iter().filter(|b| b.state.is_empty()).map(|b| Answer { author: b.author.clone(), date: b.date.clone(), text: b.contents.clone() }).collect();
                let part = all.iter().find(|b| b.variant == "part" && b.reply_to == Some(a.id) && b.kind == "strikeout");
                Ok(Remark { page, kind: title(a).into(), author: a.author.clone(), date: a.date.clone(), text: a.contents.replace('\r', "\n"), marked: self.marked(page, part.unwrap_or(a))?, status, answers })
            })
            .collect()
    }
    /// The words under a highlight or a line.
    fn marked(&mut self, page: usize, a: &AnnotView) -> Result<String> {
        if !matches!(a.kind.as_str(), "highlight" | "underline" | "strikeout" | "squiggly") {
            return Ok(String::new());
        }
        let h = self.raw.page(page)?;
        let annot = self.annot(page, a.id)?;
        let mut out = vec![];
        let p = self.p;
        unsafe {
            let tp = p.FPDFText_LoadPage(h);
            for k in 0..annot.quads() {
                let Some((l, b, r, t)) = annot.quad(k) else { continue };
                let (dx, dy) = ((r - l) * 0.01, (t - b) * 0.2);
                let said = read_wide(|s, n| p.FPDFText_GetBoundedText(tp, (l + dx) as f64, (t - dy) as f64, (r - dx) as f64, (b + dy) as f64, s, (n / 2) as _) as u64 * 2);
                out.push(said.split_whitespace().collect::<Vec<_>>().join(" "));
            }
            p.FPDFText_ClosePage(tp);
        }
        Ok(out.join(" ").trim().into())
    }
}

/// A cell of a table. What a spreadsheet would take for a formula gets an apostrophe in front.
fn cell(t: &str) -> String {
    let t = if t.starts_with(['=', '+', '-', '@', '\t', '\r']) { format!("'{t}") } else { t.into() };
    format!("\"{}\"", t.replace('"', "\"\""))
}
/// Takes the meaning out of signs that Markdown reads as formatting.
fn md(t: &str) -> String {
    let mut s = String::new();
    for c in t.chars() {
        match c {
            '\\' | '`' | '*' | '_' | '[' | ']' | '<' | '>' | '#' | '|' => s.extend(['\\', c]),
            '\n' => s += "  \n  ",
            _ => s.push(c),
        }
    }
    s
}
fn join(parts: &[&str], with: &str) -> String {
    parts.iter().filter(|p| !p.is_empty()).copied().collect::<Vec<_>>().join(with)
}

/// The list of comments of a document called `name`.
pub fn remarks_report(e: &Engine, name: &str, all: &[Remark], format: Format) -> Result<Vec<u8>> {
    let count = if all.len() == 1 { "1 comment".to_owned() } else { format!("{} comments", all.len()) };
    let mut s = String::new();
    match format {
        Format::Csv => {
            // The mark at the start makes spreadsheets read it as Unicode.
            s += "\u{feff}Page,Kind,Author,Date,Comment,Marked text,Status,Answers\r\n";
            for r in all {
                let answers = r.answers.iter().map(|a| join(&[&a.author, &a.date, &a.text], ", ")).collect::<Vec<_>>().join("\n");
                s += &[(r.page + 1).to_string(), cell(&r.kind), cell(&r.author), cell(&r.date), cell(&r.text), cell(&r.marked), cell(&r.status), cell(&answers)].join(",");
                s += "\r\n";
            }
        }
        Format::Markdown => {
            s += &format!("# Comments in {}\n\n{count}\n", md(name));
            let mut page = usize::MAX;
            for r in all {
                if r.page != page {
                    page = r.page;
                    s += &format!("\n## Page {}\n\n", page + 1);
                }
                let by = join(&[&r.author, &r.date, &r.status], ", ");
                s += &format!("- **{}**{}  \n", r.kind, if by.is_empty() { by } else { format!(" ({})", md(&by)) });
                if !r.marked.is_empty() {
                    s += &format!("  \u{201c}{}\u{201d}  \n", md(&r.marked));
                }
                if !r.text.is_empty() {
                    s += &format!("  {}\n", md(&r.text));
                }
                for a in &r.answers {
                    s += &format!("  - {}: {}\n", md(&join(&[&a.author, &a.date], ", ")), md(&a.text).replace("\n  ", "\n    "));
                }
            }
        }
        Format::Text => {
            s += &format!("Comments in {name}\n{count}\n");
            for r in all {
                s += &format!("\nPage {}, {}\n", r.page + 1, join(&[&r.kind, &r.author, &r.date, &r.status], ", "));
                for t in marks_of(r) {
                    s += &format!("  {}\n", t.replace('\n', "\n  "));
                }
            }
        }
        Format::Pdf => {
            let items: Vec<(String, String)> = all.iter().map(|r| (format!("Page {}, {}", r.page + 1, join(&[&r.kind, &r.author, &r.date, &r.status], ", ")), marks_of(r).join("\n"))).collect();
            return paper(e, &format!("Comments in {name}"), &count, &items);
        }
    }
    Ok(s.into_bytes())
}
fn marks_of(r: &Remark) -> Vec<String> {
    let mut v = vec![];
    if !r.marked.is_empty() {
        v.push(format!("\u{201c}{}\u{201d}", r.marked));
    }
    if !r.text.is_empty() {
        v.push(r.text.clone());
    }
    v.extend(r.answers.iter().map(|a| format!("Answer, {}: {}", join(&[&a.author, &a.date], ", "), a.text)));
    v
}

/// What the accessibility check found: the groups in order, each with its title and text for every finding.
pub fn access_report(e: &Engine, name: &str, sum: &str, groups: &[(String, Vec<(String, String)>)], format: Format) -> Result<Vec<u8>> {
    let mut s = String::new();
    match format {
        Format::Csv => {
            s += "\u{feff}Result,Rule,Details\r\n";
            for (g, all) in groups {
                all.iter().for_each(|(t, x)| s += &format!("{},{},{}\r\n", cell(g), cell(t), cell(x)));
            }
        }
        Format::Markdown => {
            s += &format!("# Accessibility of {}\n\n{}\n", md(name), md(sum));
            for (g, all) in groups.iter().filter(|g| !g.1.is_empty()) {
                s += &format!("\n## {}\n\n", md(g));
                all.iter().for_each(|(t, x)| s += &format!("- **{}**{}\n", md(t), if x.is_empty() { String::new() } else { format!("  \n  {}", md(x)) }));
            }
        }
        Format::Text => {
            s += &format!("Accessibility of {name}\n{sum}\n");
            for (g, all) in groups.iter().filter(|g| !g.1.is_empty()) {
                s += &format!("\n{}\n", g.to_uppercase());
                all.iter().for_each(|(t, x)| s += &format!("\n{t}\n{}", if x.is_empty() { String::new() } else { format!("  {}\n", x.replace('\n', "\n  ")) }));
            }
        }
        Format::Pdf => {
            let items: Vec<(String, String)> = groups.iter().flat_map(|(g, all)| all.iter().map(move |(t, x)| (format!("{g}: {t}"), x.clone()))).collect();
            return paper(e, &format!("Accessibility of {name}"), sum, &items);
        }
    }
    Ok(s.into_bytes())
}

/// What two documents differ in. `looks` are the pages of the second one, with how many areas look different.
pub fn comparison_report(e: &Engine, names: (&str, &str), c: &Comparison, looks: &[(usize, usize)], format: Format) -> Result<Vec<u8>> {
    let n = |k: Kind| c.differences.iter().filter(|d| d.kind == k).count();
    let mut sum = format!("Paragraphs: {} changed, {} added, {} removed.", n(Kind::Changed), n(Kind::Added), n(Kind::Removed));
    let alone = |f: &dyn Fn(&(Option<usize>, Option<usize>)) -> Option<usize>| c.pages.iter().filter_map(f).map(|p| (p + 1).to_string()).collect::<Vec<_>>().join(", ");
    let (gone, new) = (alone(&|p| if p.1.is_none() { p.0 } else { None }), alone(&|p| if p.0.is_none() { p.1 } else { None }));
    if !gone.is_empty() {
        sum += &format!("\nPages only in the first document: {gone}.");
    }
    if !new.is_empty() {
        sum += &format!("\nPages only in the second document: {new}.");
    }
    if !looks.is_empty() {
        sum += &format!("\nPages of the second document that look different: {}.", looks.iter().map(|l| (l.0 + 1).to_string()).collect::<Vec<_>>().join(", "));
    }
    let md_out = format == Format::Markdown;
    let say = |t: &str| if md_out { md(t) } else { t.to_owned() };
    let items: Vec<(String, String)> = c
        .differences
        .iter()
        .map(|d| {
            let page = |p: &Option<crate::Paragraph>| p.as_ref().map_or(0, |p| p.page + 1);
            match d.kind {
                Kind::Added => (format!("Added, page {} of the second document", page(&d.new)), say(&d.new.as_ref().unwrap_or(&NONE).text)),
                Kind::Removed => (format!("Removed, page {} of the first document", page(&d.old)), say(&d.old.as_ref().unwrap_or(&NONE).text)),
                Kind::Changed => {
                    let words = d.words.iter().enumerate().map(|(i, (t, w))| {
                        let gap = if *t == 1 && i > 0 && d.words[i - 1].0 == -1 && !d.words[i - 1].1.ends_with(' ') { " " } else { "" };
                        // Blanks stay outside of the brackets.
                        let (body, end) = (w.trim_end(), &w[w.trim_end().len()..]);
                        match t {
                            _ if body.is_empty() => w.clone(),
                            -1 if md_out => format!("~~{}~~{end}", say(body)),
                            1 if md_out => format!("{gap}**{}**{end}", say(body)),
                            -1 => format!("[removed: {body}]{end}"),
                            1 => format!("{gap}[added: {body}]{end}"),
                            _ => say(w),
                        }
                    });
                    (format!("Changed, page {} of the first document, page {} of the second", page(&d.old), page(&d.new)), words.collect::<Vec<_>>().join(""))
                }
            }
        })
        .collect();
    let head = format!("{} and {}", names.0, names.1);
    if format == Format::Pdf {
        return paper(e, &format!("Differences between {head}"), &sum, &items);
    }
    let mut s = if md_out { format!("# Differences between {}\n\n{}\n", md(&head), sum.replace('\n', "  \n")) } else { format!("Differences between {head}\n{sum}\n") };
    for (h, t) in items {
        s += &if md_out { format!("\n## {h}\n\n{t}\n") } else { format!("\n{h}\n  {t}\n") };
    }
    Ok(s.into_bytes())
}
const NONE: crate::Paragraph = crate::Paragraph { page: 0, rect: Rect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 }, text: String::new() };

/// A list as a PDF of A4 pages.
fn paper(e: &Engine, title: &str, sub: &str, items: &[(String, String)]) -> Result<Vec<u8>> {
    let mut d = e.blank(595.0, 842.0)?;
    let para = |text: &str, size: f32, bold: bool, gap: f32, color: [u8; 3]| Para { text: text.into(), x: 56.0, width: 483.0, gap, style: Restyle { size: Some(size), bold: Some(bold), color: Some(color), ..Restyle::default() }, ..Para::default() };
    let mut all = vec![para(title, 16.0, true, 0.0, [0; 3]), para(sub, 10.0, false, 6.0, [90; 3])];
    for (h, t) in items {
        all.push(para(h, 10.0, true, 14.0, [20, 85, 90]));
        if !t.is_empty() {
            all.push(para(t, 10.0, false, 2.0, [0; 3]));
        }
    }
    d.typeset(&all, 56.0, 786.0, true)?;
    d.to_bytes()
}

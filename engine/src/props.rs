//! Facts about a document: title, author, how it opens, fonts, sizes. And counting its words.
use crate::surgery::{dict as inner, sub};
use crate::walk::each_resources;
use crate::wishes::{self, PrintWish};
use crate::{file::*, lock, Doc};
use anyhow::{bail, Result};
use lopdf::{decode_text_string, text_string, Dictionary, Document, Object, ObjectId, Stream};
use serde::{Deserialize, Serialize};
use std::ops::AddAssign;

/// What can be changed.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(default)]
pub struct Props {
    pub title: String,
    pub author: String,
    pub subject: String,
    pub keywords: String,
    /// Such as en-GB or bn.
    pub language: String,
    /// What is open beside the page: none, bookmarks, thumbnails, layers or files.
    pub panel: String,
    /// How pages are laid out: empty for the viewer's own way, single, column, facing or book.
    pub layout: String,
    /// The first page to show, counted from 0.
    pub page: usize,
    /// Empty for the viewer's own way, page, width, or a percentage.
    pub zoom: String,
    /// The window shows the title instead of the name of the file.
    pub show_title: bool,
    /// It opens in full screen. `panel` counts afterwards.
    pub full_screen: bool,
    /// What the window of the viewer leaves out, and how it fits the page.
    pub hide_tools: bool,
    pub hide_menu: bool,
    pub hide_window: bool,
    pub fit_window: bool,
    pub center_window: bool,
    /// The pages follow each other from right to left, as in Arabic, Hebrew and older Japanese books.
    pub right_to_left: bool,
    pub print: PrintWish,
    /// Facts under names that somebody chose.
    pub custom: Vec<(String, String)>,
}
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct FontUse {
    pub name: String,
    pub kind: String,
    pub embedded: bool,
}
#[derive(Serialize, Debug, Clone)]
pub struct Facts {
    #[serde(flatten)]
    pub props: Props,
    pub creator: String,
    pub producer: String,
    pub created: String,
    pub modified: String,
    pub version: String,
    /// Bytes on the disk, if it was saved.
    pub bytes: Option<u64>,
    /// Width, height, and how many pages have this size.
    pub sizes: Vec<(f32, f32, usize)>,
    pub fonts: Vec<FontUse>,
    pub tagged: bool,
    /// Microsoft's sensitivity labels, which are only shown.
    pub sensitivity: Vec<crate::sensitivity::Label>,
}

const PANELS: [(&str, &str); 5] = [("none", "UseNone"), ("bookmarks", "UseOutlines"), ("thumbnails", "UseThumbs"), ("layers", "UseOC"), ("files", "UseAttachments")];
const WINDOW: [&str; 5] = ["HideToolbar", "HideMenubar", "HideWindowUI", "FitWindow", "CenterWindow"];
/// Facts that every file has. The others are somebody's own.
const USUAL: [&str; 9] = ["Title", "Author", "Subject", "Keywords", "Creator", "Producer", "CreationDate", "ModDate", "Trapped"];
const LAYOUTS: [(&str, &str); 4] = [("single", "SinglePage"), ("column", "OneColumn"), ("facing", "TwoColumnLeft"), ("book", "TwoColumnRight")];

/// `D:20261222140359+06'00'` as `2026-12-22 14:03`.
fn date(s: &str) -> String {
    let n: String = s.trim_start_matches("D:").chars().take_while(char::is_ascii_digit).collect();
    if n.len() < 8 {
        return s.to_owned();
    }
    let day = format!("{}-{}-{}", &n[..4], &n[4..6], &n[6..8]);
    if n.len() >= 12 { format!("{day} {}:{}", &n[8..10], &n[10..12]) } else { day }
}
fn font_use(f: &Document, x: &Dictionary) -> FontUse {
    let raw = name(f, x, "BaseFont");
    let plain = match raw.split_once('+') {
        Some((t, rest)) if t.len() == 6 => rest.to_owned(),
        _ => raw,
    };
    let kid = list(f, x, "DescendantFonts").first().and_then(|k| inner(f, k)).cloned();
    let holder = kid.as_ref().unwrap_or(x);
    let about = dict(f, holder, "FontDescriptor");
    let kind = match &*name(f, holder, "Subtype") {
        "Type3" => "Type 3",
        "TrueType" | "CIDFontType2" => "TrueType",
        "MMType1" | "Type1" | "Type1C" => "Type 1",
        "CIDFontType0" => "OpenType",
        _ => "Unknown",
    };
    // The letters of a Type 3 font are drawings in the file itself.
    let embedded = kind == "Type 3" || about.is_some_and(|a| ["FontFile", "FontFile2", "FontFile3"].iter().any(|k| a.has(k.as_bytes())));
    FontUse { name: if plain.is_empty() { "No name".into() } else { plain }, kind: kind.into(), embedded }
}

impl Doc {
    pub fn facts(&mut self) -> Result<Facts> {
        let mut f = self.parsed()?;
        let pages = flat_pages(&mut f, self.page_count())?;
        let info = dict(&f, &f.trailer, "Info").cloned().unwrap_or_default();
        let text = |x: &Dictionary, k: &str| get(&f, x, k).and_then(|v| decode_text_string(v).ok()).unwrap_or_default();
        let cat = f.catalog()?;
        let look = dict(&f, cat, "ViewerPreferences").cloned().unwrap_or_default();
        let props = Props {
            title: text(&info, "Title"),
            author: text(&info, "Author"),
            subject: text(&info, "Subject"),
            keywords: text(&info, "Keywords"),
            language: text(cat, "Lang"),
            custom: own_facts(&f, &info),
            print: wishes::read(&f, &look, pages.len()),
            right_to_left: name(&f, &look, "Direction") == "R2L",
            ..opens(&f, &pages)?
        };
        let mut fonts: Vec<FontUse> = vec![];
        let mut seen = Ids::new();
        for &p in &pages {
            each_resources(&f, p, &mut seen, &mut |r| {
                for (_, o) in sub(&f, r, b"Font").iter() {
                    if let Some(u) = inner(&f, o).map(|x| font_use(&f, x)).filter(|u| !fonts.contains(u)) {
                        fonts.push(u);
                    }
                }
            });
        }
        fonts.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
        let mut sizes: Vec<(f32, f32, usize)> = vec![];
        for (w, h) in self.info().pages {
            match sizes.iter_mut().find(|s| (s.0 - w).abs() < 0.5 && (s.1 - h).abs() < 0.5) {
                Some(s) => s.2 += 1,
                None => sizes.push((w, h, 1)),
            }
        }
        sizes.sort_by_key(|s| std::cmp::Reverse(s.2));
        let newer = name(&f, cat, "Version");
        Ok(Facts {
            creator: text(&info, "Creator"),
            producer: text(&info, "Producer"),
            created: date(&text(&info, "CreationDate")),
            modified: date(&text(&info, "ModDate")),
            version: if newer > f.version { newer } else { f.version.clone() },
            bytes: self.path.as_ref().and_then(|p| std::fs::metadata(p).ok()).map(|m| m.len()),
            tagged: dict(&f, cat, "MarkInfo").and_then(|m| get(&f, m, "Marked")?.as_bool().ok()) == Some(true),
            sensitivity: crate::sensitivity::labels(&f, &info),
            props,
            sizes,
            fonts,
        })
    }

    pub fn set_props(&mut self, p: &Props) -> Result<()> {
        self.check(&[p.page])?;
        wishes::check(&p.print, self.page_count())?;
        let mut names = std::collections::HashSet::new();
        for (k, _) in &p.custom {
            if k.trim().is_empty() || USUAL.contains(&k.trim()) || !names.insert(k.trim()) {
                bail!("“{k}” cannot be the name of a fact of your own. Each needs a name that is not used yet.");
            }
        }
        let old = self.facts()?.props;
        let n = self.page_count();
        self.change("Change properties", lock::MODIFY, |d| {
            d.surgery(|f| {
                let pages = flat_pages(f, n)?;
                let mut info = dict(f, &f.trailer, "Info").cloned().unwrap_or_default();
                for (k, v) in [("Title", &p.title), ("Author", &p.author), ("Subject", &p.subject), ("Keywords", &p.keywords)] {
                    if v.trim().is_empty() { drop(info.remove(k.as_bytes())) } else { info.set(k, text_string(v.trim())) }
                }
                for (k, _) in own_facts(f, &info) {
                    info.remove(k.as_bytes());
                }
                for (k, v) in &p.custom {
                    info.set(k.trim(), text_string(v.trim()));
                }
                let id = f.add_object(info);
                f.trailer.set("Info", id);
                if (&p.title, &p.author, &p.subject, &p.keywords) != (&old.title, &old.author, &old.subject, &old.keywords) {
                    describe(f, p)?;
                }
                let mut look = dict(f, f.catalog()?, "ViewerPreferences").cloned().unwrap_or_default();
                let cat = f.catalog_mut()?;
                if p.language.trim().is_empty() { drop(cat.remove(b"Lang")) } else { cat.set("Lang", text_string(p.language.trim())) }
                let flags = [p.hide_tools, p.hide_menu, p.hide_window, p.fit_window, p.center_window];
                for (k, yes) in WINDOW.into_iter().zip(flags).chain([("DisplayDocTitle", p.show_title)]) {
                    if yes || look.has(k.as_bytes()) {
                        look.set(k, yes);
                    }
                }
                wishes::write(&mut look, &old.print, &p.print);
                if p.right_to_left != old.right_to_left {
                    if p.right_to_left { look.set("Direction", "R2L") } else { drop(look.remove(b"Direction")) }
                }
                let panel = PANELS.iter().find(|t| t.0 == p.panel).map(|t| t.1);
                match (p.full_screen, panel) {
                    (true, panel) => {
                        cat.set("PageMode", "FullScreen");
                        look.set("NonFullScreenPageMode", panel.unwrap_or("UseNone"));
                    }
                    (_, Some(panel)) => {
                        cat.set("PageMode", panel);
                        look.remove(b"NonFullScreenPageMode");
                    }
                    _ => drop(cat.remove(b"PageMode")),
                }
                match LAYOUTS.iter().find(|t| t.0 == p.layout) {
                    Some(t) => cat.set("PageLayout", t.1),
                    None => drop(cat.remove(b"PageLayout")),
                }
                if look.is_empty() { drop(cat.remove(b"ViewerPreferences")) } else { cat.set("ViewerPreferences", look) }
                // Another way to open, such as a script or an exact place, stays unless the choice has changed.
                if (p.page, &p.zoom) != (old.page, &old.zoom) {
                    let page: Object = pages[p.page].into();
                    let to = match &*p.zoom {
                        "page" => vec![page, "Fit".into()],
                        "width" => vec![page, "FitH".into(), Object::Null],
                        z => vec![page, "XYZ".into(), Object::Null, Object::Null, z.parse::<f32>().map_or(Object::Null, |z| Object::Real((z.clamp(5.0, 6400.0) / 100.0) as f64))],
                    };
                    if p.page == 0 && p.zoom.is_empty() { drop(cat.remove(b"OpenAction")) } else { cat.set("OpenAction", to) }
                }
                Ok(())
            })
        })
    }

    /// Counts the words of a page.
    pub fn count(&mut self, page: usize) -> Result<Count> {
        Ok(count_text(&self.text(page)?))
    }
}
fn own_facts(f: &Document, info: &Dictionary) -> Vec<(String, String)> {
    let all = info.iter().filter(|(k, _)| !USUAL.iter().any(|u| u.as_bytes() == *k));
    all.filter_map(|(k, _)| { let k = String::from_utf8_lossy(k).into_owned(); let v = decode_text_string(get(f, info, &k)?).ok()?; Some((k, v)) }).collect()
}
/// How the file wants to be shown: page, zoom, panel, layout and window.
pub(crate) fn opens(f: &Document, pages: &[ObjectId]) -> Result<Props> {
    let cat = f.catalog()?;
    let look = dict(f, cat, "ViewerPreferences").cloned().unwrap_or_default();
    let yes = |k: &str| get(f, &look, k).and_then(|v| v.as_bool().ok()) == Some(true);
    let full_screen = name(f, cat, "PageMode") == "FullScreen";
    let mode = if full_screen { name(f, &look, "NonFullScreenPageMode") } else { name(f, cat, "PageMode") };
    let short = |v: &str, table: &[(&str, &str)]| table.iter().find(|t| t.1 == v).map(|t| t.0.to_owned());
    let mut p = Props {
        panel: short(&mode, &PANELS).unwrap_or("none".into()),
        layout: short(&name(f, cat, "PageLayout"), &LAYOUTS).unwrap_or_default(),
        show_title: yes("DisplayDocTitle"),
        full_screen,
        hide_tools: yes(WINDOW[0]),
        hide_menu: yes(WINDOW[1]),
        hide_window: yes(WINDOW[2]),
        fit_window: yes(WINDOW[3]),
        center_window: yes(WINDOW[4]),
        ..Props::default()
    };
    if let Some(to) = start(f, cat) {
        let page = match to.first() {
            Some(Object::Reference(r)) => pages.iter().position(|p| p == r),
            Some(o) => o.as_i64().ok().and_then(|n| usize::try_from(n).ok()).filter(|n| *n < pages.len()),
            None => None,
        };
        p.page = page.unwrap_or(0);
        p.zoom = match to.get(1).and_then(|n| n.as_name().ok()) {
            Some(b"Fit" | b"FitB") => "page".into(),
            Some(b"FitH" | b"FitBH") => "width".into(),
            Some(b"XYZ") => to.get(4).and_then(|z| z.as_float().ok()).filter(|z| *z > 0.0).map(|z| format!("{:.0}", z * 100.0)).unwrap_or_default(),
            _ => String::new(),
        };
    }
    Ok(p)
}
/// Where the file opens.
fn start(f: &Document, cat: &Dictionary) -> Option<Vec<Object>> {
    let o = get(f, cat, "OpenAction")?;
    let to = match o {
        Object::Dictionary(x) if name(f, x, "S") == "GoTo" => get(f, x, "D")?,
        o => o,
    };
    let to = match to {
        Object::Name(n) | Object::String(n, _) => f.dereference(named_places(f).get(n)?).ok()?.1.clone(),
        o => o.clone(),
    };
    match &to {
        Object::Dictionary(x) => get(f, x, "D")?.as_array().ok().cloned(),
        o => o.as_array().ok().cloned(),
    }
}

/// Brings the second description of a file, which other programs read first, in line with the first.
fn describe(f: &mut Document, p: &Props) -> Result<()> {
    let Some(id) = f.catalog()?.get(b"Metadata").and_then(Object::as_reference).ok() else { return Ok(()) };
    let old = f.get_object(id).and_then(Object::as_stream).ok().and_then(|s| s.get_plain_content().ok()).and_then(|b| String::from_utf8(b).ok());
    match old.and_then(|x| retitle(&x, p)) {
        Some(new) => {
            let dict = lopdf::dictionary! { "Type" => "Metadata", "Subtype" => "XML" };
            f.set_object(id, Stream::new(dict, new.into_bytes()));
        }
        // It cannot be read, so it would only say something else.
        None => drop(f.catalog_mut()?.remove(b"Metadata")),
    }
    Ok(())
}
fn retitle(xml: &str, p: &Props) -> Option<String> {
    let mut x = xml.to_owned();
    for tag in ["dc:title", "dc:creator", "dc:description", "dc:subject", "pdf:Keywords"] {
        let (open, end) = (format!("<{tag}"), format!("</{tag}>"));
        while let Some(a) = x.match_indices(&open).map(|m| m.0).find(|a| x[a + open.len()..].starts_with(|c: char| c == '>' || c == '/' || c.is_whitespace())) {
            let head = a + x[a..].find('>')? + 1;
            let b = if x[..head].ends_with("/>") { head } else { head + x[head..].find(&end)? + end.len() };
            x.replace_range(a..b, "");
        }
        // The short way of writing it, as part of a tag.
        while let Some(a) = x.find(&format!(" {tag}=")) {
            let quote = x[a + tag.len() + 2..].chars().next()?;
            let from = a + tag.len() + 3;
            let b = from + x[from..].find(quote)? + 1;
            x.replace_range(a..b, "");
        }
    }
    let safe = |s: &str| s.trim().replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let mut new = String::from("<rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:pdf=\"http://ns.adobe.com/pdf/1.3/\">");
    for (tag, v) in [("title", &p.title), ("description", &p.subject)] {
        if !v.trim().is_empty() {
            new += &format!("<dc:{tag}><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:{tag}>", safe(v));
        }
    }
    if !p.author.trim().is_empty() {
        new += &format!("<dc:creator><rdf:Seq><rdf:li>{}</rdf:li></rdf:Seq></dc:creator>", safe(&p.author));
    }
    if !p.keywords.trim().is_empty() {
        new += &format!("<pdf:Keywords>{}</pdf:Keywords>", safe(&p.keywords));
    }
    new += "</rdf:Description>";
    let at = x.rfind("</rdf:RDF>")?;
    x.insert_str(at, &new);
    Some(x)
}

#[derive(Serialize, Debug, Clone, Copy, Default, PartialEq)]
pub struct Count {
    pub words: usize,
    /// With and without blanks.
    pub characters: usize,
    pub letters: usize,
}
impl AddAssign for Count {
    fn add_assign(&mut self, o: Count) {
        self.words += o.words;
        self.characters += o.characters;
        self.letters += o.letters;
    }
}
/// Counts words as people would: groups of letters or digits between blanks, and every sign of Chinese and Japanese.
pub fn count_text(text: &str) -> Count {
    let sign = |c: char| matches!(c as u32, 0x3040..=0x30FF | 0x3400..=0x4DBF | 0x4E00..=0x9FFF | 0xF900..=0xFAFF | 0x20000..=0x3FFFF);
    let mut n = Count::default();
    for part in text.split_whitespace() {
        n.words += part.split(sign).filter(|w| w.chars().any(char::is_alphanumeric)).count() + part.chars().filter(|c| sign(*c)).count();
    }
    // The end of a line is not something that was typed.
    let shown = text.chars().filter(|c| !c.is_control() && !matches!(c, '\u{200b}'..='\u{200f}' | '\u{feff}'));
    (n.characters, n.letters) = shown.fold((0, 0), |(a, b), c| (a + 1, b + !c.is_whitespace() as usize));
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words() {
        let n = |t| count_text(t);
        assert_eq!(n("One two-three, four – 5.\nsix"), Count { words: 5, characters: 27, letters: 23 });
        assert_eq!(n("আমার সোনার বাংলা").words, 3);
        assert_eq!(n("中文 text 日本").words, 5);
        assert_eq!(n("  ").words, 0);
    }

    #[test]
    fn dates() {
        assert_eq!(date("D:20261222140359+06'00'"), "2026-12-22 14:03");
        assert_eq!((date("D:20261222"), date("yesterday")), ("2026-12-22".into(), "yesterday".into()));
    }

    #[test]
    fn the_second_description_follows_the_first() {
        let x = r#"<x:xmpmeta><rdf:RDF><rdf:Description rdf:about="" pdf:Keywords="a &gt; b" pdf:Producer="P"><dc:title><rdf:Alt><rdf:li>Old</rdf:li></rdf:Alt></dc:title><dc:titleX/><dc:subject/></rdf:Description></rdf:RDF></x:xmpmeta>"#;
        let p = Props { title: "New & <more>".into(), ..Props::default() };
        let y = retitle(x, &p).unwrap();
        assert!(!y.contains("Old") && !y.contains("Keywords=") && y.contains(r#"pdf:Producer="P""#) && y.contains("New &amp; &lt;more&gt;") && y.contains("<dc:titleX/>") && !y.contains("<dc:subject"), "{y}");
        assert!(retitle("nothing", &p).is_none());
    }
}

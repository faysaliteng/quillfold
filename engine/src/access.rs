//! Checks how well a document works with screen readers, and mends what can be mended safely.
use crate::file::{self, dict, get, name, own};
use crate::lock::MODIFY;
use crate::tagtables::Faults;
use crate::{actions, design, fields, tags, tagtables, Doc, Geo, Rect};
use anyhow::{bail, Result};
use lopdf::{text_string, Document, Object};
use serde::Serialize;
use std::collections::{BTreeSet, HashMap};

/// Facts about the whole document.
#[derive(Serialize, Clone, Debug, Default)]
pub struct Access {
    pub title: String,
    /// Programs show the title instead of the file name.
    pub shows_title: bool,
    pub lang: String,
    pub tagged: bool,
    pub pages: usize,
    pub bookmarks: usize,
    /// Levels of the headings in reading order.
    pub headings: Vec<u8>,
    /// Tables in the structure, and those without a cell that is a heading.
    pub tables: usize,
    pub tables_without_head: usize,
    pub fields: usize,
    pub fields_without_tip: usize,
    /// Fields that the structure of a tagged document leaves out.
    pub fields_untagged: usize,
    /// Pages on which the Tab key does not follow the order on the page.
    pub tab_pages: Vec<usize>,
    /// The author allows programs to read the text out.
    pub readable: bool,
    pub faults: Faults,
    /// Scripts that could change something behind the back of the reader. None of them runs here.
    pub scripts: usize,
}
/// Text that is hard to see.
#[derive(Serialize, Clone, Debug)]
pub struct Pale {
    pub text: String,
    pub rect: Rect,
    /// Between 1 and 21.
    pub ratio: f32,
    pub need: f32,
}
/// Facts about one page.
#[derive(Serialize, Clone, Debug, Default)]
pub struct PageAccess {
    pub letters: usize,
    /// Letters without a meaning, which cannot be read out or searched.
    pub unreadable: usize,
    /// A picture of a page, without text.
    pub scanned: bool,
    /// Pictures without a description.
    pub pictures: usize,
    /// Letters that the structure of a tagged document leaves out.
    pub loose: usize,
    pub pale: Vec<Pale>,
    /// Lines on pictures or patterns, where the contrast cannot be measured.
    pub unmeasured: usize,
}
/// A field and what its tooltip could be.
#[derive(Serialize, Clone, Debug)]
pub struct Tip {
    pub page: usize,
    pub id: usize,
    pub name: String,
    pub kind: String,
    pub tip: String,
    /// The words next to the field, if it has no tooltip.
    pub idea: String,
}

fn light(c: [u8; 3]) -> f32 {
    let l = c.map(|v| { let v = v as f32 / 255.0; if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) } });
    0.2126 * l[0] + 0.7152 * l[1] + 0.0722 * l[2]
}
/// The contrast of two colours, as the usual rules for web pages measure it.
pub fn contrast(a: [u8; 3], b: [u8; 3]) -> f32 {
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

fn title(d: &Document) -> String {
    d.trailer.get(b"Info").ok().and_then(|i| d.dereference(i).ok()?.1.as_dict().ok()).map(|i| fields::text_of(d, i, "Title")).unwrap_or_default().trim().to_owned()
}
/// The pages whose fields do not follow the page, or the structure of a tagged document.
fn untidy(d: &Document, tagged: bool, geos: &std::collections::BTreeMap<usize, Geo>) -> Vec<usize> {
    let pages: Vec<_> = d.page_iter().collect();
    geos.iter().filter(|(&i, geo)| {
        let Some(x) = pages.get(i).and_then(|p| fields::node(d, *p)) else { return false };
        let tabs = name(d, x, "Tabs");
        if tagged {
            return tabs != "S";
        }
        let spots = design::spots(d, pages[i], geo);
        let now: Vec<usize> = spots.iter().map(|s| s.0).collect();
        // Rows or columns are both fine.
        let turned: Vec<_> = spots.iter().map(|(i, r)| (*i, Rect { x: r.y, y: r.x, w: r.h, h: r.w })).collect();
        tabs.is_empty() && now != design::by_rows(&spots) && now != design::by_rows(&turned)
    }).map(|(i, _)| *i).collect()
}

impl Doc {
    pub fn access(&mut self) -> Result<Access> {
        let mut d = self.parsed()?;
        fields::tidy(&mut d)?;
        let all = tags::elements(&d);
        let mut a = Access { title: title(&d), lang: tags::language(&d), tagged: !all.is_empty(), pages: self.page_count(), readable: self.rights & (1 << 9 | 1 << 4) != 0, ..Access::default() };
        let cat = d.catalog()?.clone();
        a.shows_title = dict(&d, &cat, "ViewerPreferences").and_then(|v| get(&d, v, "DisplayDocTitle")).is_some_and(|v| matches!(v, Object::Boolean(true)));
        a.bookmarks = dict(&d, &cat, "Outlines").map_or(0, |o| file::marks_under(&d, o).len());
        for (i, e) in all.iter().enumerate() {
            match e.kind.as_str() {
                "H1" | "H2" | "H3" | "H4" | "H5" | "H6" => a.headings.push(e.kind.as_bytes()[1] - b'0'),
                "H" | "Title" => a.headings.push(1),
                "Table" => {
                    a.tables += 1;
                    let mut inside = vec![i];
                    let head = all.iter().enumerate().skip(i + 1).any(|(j, x)| {
                        let mine = x.up.is_some_and(|u| inside.contains(&u));
                        if mine {
                            inside.push(j);
                        }
                        mine && x.kind == "TH"
                    });
                    a.tables_without_head += !head as usize;
                }
                _ => {}
            }
        }
        let mut pages = BTreeSet::new();
        for n in fields::nodes(&d).iter().filter(|n| !n.places.is_empty() && !fields::helper(&d, n.id) && !fields::kind(&d, n.id).is_empty()) {
            a.fields += 1;
            a.fields_without_tip += fields::inherited(&d, n.id, "TU").is_none_or(|t| fields::text(&t).trim().is_empty()) as usize;
            pages.extend(n.places.iter().map(|p| p.page));
        }
        if a.tagged {
            a.fields_untagged = tags::untagged_fields(&d);
        }
        let geos = self.geos(pages)?;
        a.tab_pages = untidy(&d, a.tagged, &geos);
        a.faults = tagtables::faults(&d);
        a.scripts = actions::unrun(&d).len();
        Ok(a)
    }

    pub fn access_page(&mut self, page: usize) -> Result<PageAccess> {
        let geo = self.geo(page)?;
        let (w, h) = geo.size();
        let pieces = self.page_text(page)?.pieces();
        let shown = self.shown(page)?;
        let tagged = self.is_tagged()?;
        let mut a = PageAccess::default();
        for c in pieces.iter().flat_map(|p| p.text.chars()).filter(|c| !c.is_whitespace()) {
            a.letters += 1;
            a.unreadable += matches!(c, '\u{fffd}' | '\u{e000}'..='\u{efff}' | '\u{f100}'..='\u{f8ff}') as usize;
        }
        // PDFium leaves letters out that have no meaning at all, so their number is taken from the page itself.
        a.unreadable += self.nameless(page)?;
        let covered = shown.pictures.iter().map(|p| p.1.w * p.1.h).fold(0.0, f32::max);
        a.scanned = a.letters + a.unreadable < 20 && covered > 0.5 * w * h;
        a.pictures = self.figures(page)?.iter().filter(|f| f.alt.trim().is_empty()).count();
        if tagged {
            a.loose = shown.loose;
        }
        // ---- Contrast
        let scale = 2.0f32.min(4000.0 / w.max(h));
        let (pw, ph, px) = self.render(page, scale, None)?;
        let mut done: Vec<Pale> = vec![];
        for p in pieces.iter().filter(|p| !p.hidden && !p.text.trim().is_empty()) {
            let r = geo.view_rect(p.rect.0, p.rect.1, p.rect.2, p.rect.3);
            let (x0, y0) = ((r.x * scale).max(0.0) as usize, (r.y * scale).max(0.0) as usize);
            let (x1, y1) = (((r.x + r.w) * scale).min(pw as f32) as usize, ((r.y + r.h) * scale).min(ph as f32) as usize);
            let mut count: HashMap<[u8; 3], usize> = HashMap::new();
            let mut total = 0;
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = (y * pw as usize + x) * 4;
                    *count.entry([px[i], px[i + 1], px[i + 2]]).or_default() += 1;
                    total += 1;
                }
            }
            let ink = [p.color[0] as u8, p.color[1] as u8, p.color[2] as u8];
            let near = |a: [u8; 3], b: [u8; 3]| (0..3).all(|i| a[i].abs_diff(b[i]) < 6);
            let Some((&back, _)) = count.iter().filter(|c| !near(*c.0, ink)).max_by_key(|c| c.1) else {
                // All in one colour: the text cannot be seen at all, or lies under something.
                if total > 0 {
                    done.push(Pale { text: p.text.trim().chars().take(80).collect(), rect: r, ratio: 1.0, need: 4.5 });
                }
                continue;
            };
            let same: usize = count.iter().filter(|c| near(*c.0, back)).map(|c| c.1).sum();
            if total == 0 || same * 10 < total * 4 || p.color[3] < 255 {
                a.unmeasured += (total > 0) as usize;
                continue;
            }
            let ratio = contrast(ink, back);
            let need = if p.size >= 18.0 || p.bold && p.size >= 14.0 { 3.0 } else { 4.5 };
            if ratio < need - 0.01 {
                done.push(Pale { text: p.text.trim().chars().take(80).collect(), rect: r, ratio: (ratio * 10.0).floor() / 10.0, need });
            }
        }
        a.pale = done;
        Ok(a)
    }
    /// Letters for which the font does not say what they mean.
    fn nameless(&mut self, page: usize) -> Result<usize> {
        let h = self.raw.page(page)?;
        let p = self.p;
        unsafe {
            let t = p.FPDFText_LoadPage(h);
            if t.is_null() {
                return Ok(0);
            }
            let n = (0..p.FPDFText_CountChars(t)).filter(|&k| p.FPDFText_IsGenerated(t, k) != 1 && (p.FPDFText_HasUnicodeMapError(t, k) == 1 || p.FPDFText_GetUnicode(t, k) == 0)).count();
            p.FPDFText_ClosePage(t);
            Ok(n)
        }
    }

    /// Sets the title and the language. What is left out stays as it is.
    pub fn set_access(&mut self, new_title: Option<&str>, lang: Option<&str>, show_title: bool) -> Result<()> {
        if let Some(l) = lang {
            let part = |p: &str| (1..=8).contains(&p.len()) && p.chars().all(|c| c.is_ascii_alphanumeric());
            if !l.split('-').all(part) || !(2..=3).contains(&l.split('-').next().unwrap_or("").len()) {
                bail!("Give the language as a short code, for example en, de or bn-BD.");
            }
        }
        if new_title.is_some_and(|t| t.trim().is_empty()) {
            bail!("The title is empty.");
        }
        self.change("Accessibility settings", MODIFY, |doc| {
            doc.surgery(|d| {
                if let Some(t) = new_title {
                    let t = t.trim();
                    let info = match d.trailer.get(b"Info").and_then(Object::as_reference) {
                        Ok(i) if d.get_dictionary(i).is_ok() => i,
                        _ => {
                            let old = d.trailer.get(b"Info").and_then(|i| i.as_dict().cloned()).unwrap_or_default();
                            let i = d.add_object(old);
                            d.trailer.set("Info", i);
                            i
                        }
                    };
                    d.get_dictionary_mut(info)?.set("Title", text_string(t));
                    set_xmp_title(d, t);
                }
                if let Some(l) = lang {
                    d.catalog_mut()?.set("Lang", Object::string_literal(l));
                }
                if show_title {
                    let mut c = d.catalog()?.clone();
                    own(d, &mut c, "ViewerPreferences").set("DisplayDocTitle", true);
                    *d.catalog_mut()? = c;
                }
                Ok(())
            })
        })
    }

    /// The tooltips of all fields, with the words next to those that have none.
    pub fn tips(&mut self) -> Result<Vec<Tip>> {
        let mut out: Vec<Tip> = vec![];
        let mut names = BTreeSet::new();
        let mut look = None;
        for f in self.design()? {
            // A field that shows in several places has one tooltip.
            if !names.insert(f.spec.name.clone()) {
                continue;
            }
            let mut idea = String::new();
            if f.spec.tip.trim().is_empty() {
                if look.as_ref().is_none_or(|(p, _)| *p != f.page) {
                    look = Some((f.page, self.page_look(f.page)?));
                }
                idea = if f.spec.kind == "button" { f.spec.caption.clone() } else { look.as_ref().unwrap().1.words_for(&f.rect, matches!(f.spec.kind.as_str(), "check" | "radio")) };
            }
            out.push(Tip { page: f.page, id: f.id, name: f.spec.name, kind: f.spec.kind, tip: f.spec.tip, idea });
        }
        Ok(out)
    }
    /// Sets the tooltips of several fields in one step.
    pub fn set_tips(&mut self, tips: &[(usize, usize, String)]) -> Result<()> {
        self.reform("Change tooltips", MODIFY, |d, _| {
            let all = fields::nodes(d);
            for (page, id, tip) in tips {
                let n = all.iter().find(|n| n.places.iter().any(|p| (p.page, p.at) == (*page, *id)));
                let Some(n) = n else { bail!("That form field is no longer there.") };
                let x = d.get_dictionary_mut(n.id)?;
                if tip.trim().is_empty() { drop(x.remove(b"TU")) } else { x.set("TU", text_string(tip.trim())) }
            }
            Ok(())
        })
    }
    /// Lets the Tab key follow the page, or the structure if the document has one.
    pub fn mend_tabs(&mut self) -> Result<()> {
        let count = self.page_count();
        let geos = self.geos(0..count)?;
        self.reform("Change tab order", MODIFY, |d, _| {
            let tagged = !tags::elements(d).is_empty();
            let pages: Vec<_> = d.page_iter().collect();
            let with: std::collections::BTreeMap<usize, Geo> = geos.into_iter().filter(|(i, g)| !design::spots(d, pages[*i], g).is_empty()).collect();
            for i in untidy(d, tagged, &with) {
                if tagged {
                    d.get_dictionary_mut(pages[i])?.set("Tabs", "S");
                } else {
                    design::arrange(d, i, &with[&i], "rows", &[])?;
                }
            }
            Ok(())
        })
    }
}

/// Puts the title into the second place where files keep it, if the file has that.
fn set_xmp_title(d: &mut Document, title: &str) {
    let Some(id) = d.catalog().ok().and_then(|c| c.get(b"Metadata").ok()?.as_reference().ok()) else { return };
    let Some(old) = d.get_object(id).ok().and_then(|o| o.as_stream().ok()).and_then(|s| s.get_plain_content().ok()).and_then(|b| String::from_utf8(b).ok()) else { return };
    let safe = title.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    let new = format!("<dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{safe}</rdf:li></rdf:Alt></dc:title>");
    let text = if let (Some(a), Some(b)) = (old.find("<dc:title"), old.find("</dc:title>")) {
        format!("{}{new}{}", &old[..a], &old[b + 11..])
    } else if let Some(at) = old.find("</rdf:RDF>") {
        format!("{}<rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\">{new}</rdf:Description>{}", &old[..at], &old[at..])
    } else {
        return;
    };
    if roxmltree::Document::parse(text.trim_matches(|c: char| c == '\0' || c == '\u{feff}')).is_err() {
        return;
    }
    if let Ok(s) = d.get_object_mut(id).and_then(Object::as_stream_mut) {
        s.dict.remove(b"Filter");
        s.dict.remove(b"DecodeParms");
        s.set_content(text.into_bytes());
    }
}

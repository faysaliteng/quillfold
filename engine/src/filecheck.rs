//! Looks for things that cause trouble when a file is printed, sent or kept.
use crate::file::{flat_pages, get, name};
use crate::surgery::{dict, resources, sub};
use crate::{Doc, PageKind};
use anyhow::Result;
use lopdf::{Dictionary, Document, Object, ObjectId};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashSet};

#[derive(Serialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Grade {
    /// Likely to cause trouble.
    Problem,
    /// Good to know.
    Note,
    Good,
}
#[derive(Serialize, Debug)]
pub struct FileFinding {
    pub grade: Grade,
    pub text: String,
    /// Where it was found, if it belongs to pages.
    pub pages: Vec<usize>,
}
/// What only a look at the page itself can tell.
#[derive(Serialize, Debug)]
pub struct PageFacts {
    /// Dots per inch of its coarsest larger picture.
    pub dots: Option<f32>,
    /// A picture of text that nobody can search.
    pub scan: bool,
    pub blank: bool,
}

impl Doc {
    pub fn check_page(&mut self, page: usize) -> Result<PageFacts> {
        let kind = self.page_kind(page)?;
        let mut dots: Option<f32> = None;
        for (m, o) in self.pictures(page)? {
            let (mut w, mut h) = (0, 0);
            if unsafe { self.p.FPDFImageObj_GetImagePixelSize(o, &mut w, &mut h) } == 0 {
                continue;
            }
            let (a, b) = (m[0].hypot(m[1]) / 72.0, m[2].hypot(m[3]) / 72.0);
            // Small signs and lines do not matter.
            if a > 0.75 && b > 0.75 && w > 1 && h > 1 {
                let d = (w as f32 / a).min(h as f32 / b);
                dots = Some(dots.map_or(d, |x| x.min(d)));
            }
        }
        Ok(PageFacts { dots, scan: kind == PageKind::Scan && dots.is_some(), blank: kind == PageKind::Blank })
    }
    /// Everything that can be told without looking at the pages.
    pub fn check_file(&mut self) -> Result<Vec<FileFinding>> {
        let count = self.page_count();
        let info = self.info();
        let mut f = self.parsed()?;
        let pages = flat_pages(&mut f, count)?;
        let mut out = vec![];
        let mut say = |grade, text: String, pages: Vec<usize>| out.push(FileFinding { grade, text, pages });

        let mut missing: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
        for (i, p) in pages.iter().enumerate() {
            let mut seen = HashSet::new();
            fonts(&f, &resources(&f, *p), &mut seen, 0, &mut |n| { missing.entry(n).or_default().insert(i); });
        }
        if missing.is_empty() {
            say(Grade::Good, "All fonts are inside the file, so the text looks the same everywhere.".into(), vec![]);
        }
        for (n, p) in missing {
            say(Grade::Problem, format!("The font “{n}” is not inside the file. Other computers and printers may show its text with another font."), p.into_iter().collect());
        }
        if self.lock.is_some() {
            say(Grade::Note, if info.password { "A password is needed to open the file." } else { "The file is encrypted, and its author has limited what others may do with it." }.into(), vec![]);
        }
        let Ok(root) = f.catalog() else { return Ok(out) };
        let names = get(&f, root, "Names").and_then(|n| n.as_dict().ok());
        let script = names.is_some_and(|n| n.has(b"JavaScript")) || f.objects.values().any(|o| dict(&f, o).is_some_and(|x| name(&f, x, "S") == "JavaScript"));
        if script {
            say(Grade::Problem, "The file contains scripts. Some programs warn about them or refuse to open the file.".into(), vec![]);
        } else {
            say(Grade::Good, "There are no scripts in the file.".into(), vec![]);
        }
        if names.is_some_and(|n| n.has(b"EmbeddedFiles")) {
            say(Grade::Note, "Other files are attached to it.".into(), vec![]);
        }
        let mut starts = vec![];
        let mut comments = vec![];
        for (i, p) in pages.iter().enumerate() {
            let Ok(page) = f.get_dictionary(*p) else { continue };
            for a in crate::file::list(&f, page, "Annots") {
                let Some(a) = dict(&f, &a) else { continue };
                let kind = name(&f, a, "Subtype");
                if get(&f, a, "A").and_then(|x| x.as_dict().ok()).is_some_and(|x| name(&f, x, "S") == "Launch") {
                    starts.push(i);
                }
                if !matches!(kind.as_str(), "Link" | "Widget" | "Popup" | "") {
                    comments.push(i);
                }
            }
        }
        starts.dedup();
        comments.dedup();
        if !starts.is_empty() {
            say(Grade::Problem, "A link starts another program or opens another file on the computer.".into(), starts);
        }
        if !comments.is_empty() {
            say(Grade::Note, "There are comments or drawings on top of the pages. Others can see, move and remove them.".into(), comments);
        }
        if info.has_form {
            say(Grade::Note, "It has a form that can still be filled in.".into(), vec![]);
        }
        if info.signed {
            say(Grade::Note, "It is signed. Every change breaks the signature.".into(), vec![]);
        }
        let mut sizes: BTreeMap<(i32, i32), Vec<usize>> = BTreeMap::new();
        for (i, s) in info.pages.iter().enumerate() {
            let (a, b) = (s.0.min(s.1), s.0.max(s.1));
            // Differences of a few points come from rounding.
            sizes.entry(((a / 8.0).round() as i32, (b / 8.0).round() as i32)).or_default().push(i);
        }
        if sizes.len() > 1 {
            let most = sizes.values().map(Vec::len).max().unwrap_or(0);
            let first = sizes.iter().find(|s| s.1.len() == most).map(|s| *s.0);
            let mut rest: Vec<usize> = sizes.into_iter().filter(|s| Some(s.0) != first).flat_map(|s| s.1).collect();
            rest.sort();
            say(Grade::Note, "Not all pages have the same size. These differ from the others.".into(), rest);
        } else {
            say(Grade::Good, "All pages have the same size.".into(), vec![]);
        }
        let has = |x: &Dictionary, key: &str| get(&f, x, key).and_then(|o| o.as_str().ok()).is_some_and(|s| s.iter().any(|b| b.is_ascii_graphic()));
        let titled = f.trailer.get(b"Info").ok().and_then(|o| dict(&f, o)).is_some_and(|i| has(i, "Title"));
        if !titled {
            say(Grade::Note, "It has no title. Programs show the name of the file instead.".into(), vec![]);
        }
        let tagged = get(&f, root, "MarkInfo").and_then(|m| m.as_dict().ok()).is_some_and(|m| get(&f, m, "Marked").is_some_and(|b| matches!(b, Object::Boolean(true)))) && root.has(b"StructTreeRoot");
        if !tagged {
            say(Grade::Note, "It has no marks for screen readers, which blind people use. The reading order has to be guessed.".into(), vec![]);
        } else if !has(root, "Lang") {
            say(Grade::Note, "It does not say in which language it is written. Screen readers may pronounce it wrongly.".into(), vec![]);
        }
        Ok(out)
    }
}

/// Calls `miss` with the name of each font that is not in the file.
fn fonts(f: &Document, res: &Dictionary, seen: &mut HashSet<ObjectId>, deep: usize, miss: &mut dyn FnMut(String)) {
    if deep > 12 {
        return;
    }
    for (_, o) in sub(f, res, b"Font").iter() {
        let Some(font) = dict(f, o) else { continue };
        let kind = name(f, font, "Subtype");
        if kind == "Type3" {
            continue;
        }
        let kids = crate::file::list(f, font, "DescendantFonts");
        let below = if kind == "Type0" { kids.first().and_then(|o| dict(f, o)) } else { Some(font) };
        let inside = below.and_then(|b| get(f, b, "FontDescriptor")).and_then(|d| d.as_dict().ok()).is_some_and(|d| [&b"FontFile"[..], b"FontFile2", b"FontFile3"].iter().any(|k| d.has(k)));
        if !inside {
            let n = name(f, font, "BaseFont");
            miss(match n.split_once('+') {
                Some((tag, rest)) if tag.len() == 6 => rest.into(),
                _ => n,
            });
        }
    }
    for key in [&b"XObject"[..], b"Pattern"] {
        for (_, o) in sub(f, res, key).iter() {
            let Object::Reference(id) = o else { continue };
            if !seen.insert(*id) {
                continue;
            }
            if let Some(r) = dict(f, o).and_then(|x| get(f, x, "Resources")).and_then(|r| r.as_dict().ok()) {
                fonts(f, r, seen, deep + 1, miss);
            }
        }
    }
}

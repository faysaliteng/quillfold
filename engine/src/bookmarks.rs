//! Bookmarks: the outline of a document. PDFium reads it, and changes are made in the file itself.
use crate::{drawn::reals, ffi::*, file::*, lock, read_wide, Doc};
use anyhow::{bail, Context, Result};
use lopdf::{dictionary, text_string, Dictionary, Document, Object, ObjectId};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// Bookmarks are told apart by their path: the place in the first level, below that one, and so on.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Bookmark {
    pub title: String,
    pub page: Option<usize>,
    /// The web address it opens, if it is not a place in the document.
    pub url: Option<String>,
    pub open: bool,
    pub kids: Vec<Bookmark>,
}

/// A place in the document. Without `y`, the top of the page.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub page: usize,
    pub y: Option<f32>,
}

/// A paragraph with what tells a heading from other text.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Passage {
    pub page: usize,
    pub y: f32,
    pub text: String,
    pub size: f32,
    pub bold: bool,
    pub lines: usize,
    #[serde(default)]
    pub family: String,
    #[serde(default)]
    pub color: [u8; 3],
}

/// Text that shows how the headings of one level look.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct TextSample {
    pub size: f32,
    pub bold: bool,
    pub family: String,
    pub color: [u8; 3],
    /// 0 for the highest.
    pub level: usize,
}

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Heading {
    pub title: String,
    /// 0 for the highest.
    pub level: usize,
    pub page: usize,
    pub y: f32,
}

// Names that PDFium's headers give to numbers.
const PDFDEST_VIEW_XYZ: u32 = 1;
const PDFDEST_VIEW_FITH: u32 = 3;
const PDFDEST_VIEW_FITR: u32 = 5;
const PDFDEST_VIEW_FITBH: u32 = 7;
const PDFACTION_URI: u32 = 3;

const DEPTH: usize = 40;
const GONE: &str = "That bookmark is no longer there.";

impl Doc {
    pub fn bookmarks(&mut self) -> Result<Vec<Bookmark>> {
        fn level(d: &Doc, up: FPDF_BOOKMARK, depth: usize, left: &mut usize) -> Vec<Bookmark> {
            let p = d.p;
            let mut out = vec![];
            if depth > DEPTH {
                return out;
            }
            for b in d.marks_below(up) {
                if *left == 0 {
                    break;
                }
                *left -= 1;
                unsafe {
                    let act = p.FPDFBookmark_GetAction(b);
                    out.push(Bookmark {
                        title: read_wide(|s, n| p.FPDFBookmark_GetTitle(b, s as _, n as _) as u64),
                        page: d.place_page(p.FPDFBookmark_GetDest(d.raw.doc, b)),
                        url: d.address(act),
                        open: p.FPDFBookmark_GetCount(b) > 0,
                        kids: level(d, b, depth + 1, left),
                    });
                }
            }
            out
        }
        Ok(level(self, std::ptr::null_mut(), 0, &mut 50_000))
    }
    fn marks_below(&self, up: FPDF_BOOKMARK) -> Vec<FPDF_BOOKMARK> {
        let mut seen = HashSet::new();
        let mut out = vec![];
        unsafe {
            let mut b = self.p.FPDFBookmark_GetFirstChild(self.raw.doc, up);
            // A damaged list can lead back into itself.
            while !b.is_null() && seen.insert(b as usize) {
                out.push(b);
                b = self.p.FPDFBookmark_GetNextSibling(self.raw.doc, b);
            }
        }
        out
    }
    /// Where a bookmark goes.
    pub fn bookmark_place(&mut self, path: &[usize]) -> Result<Option<Place>> {
        let mut at = std::ptr::null_mut();
        for &i in path {
            at = *self.marks_below(at).get(i).context(GONE)?;
        }
        let dest = unsafe { self.p.FPDFBookmark_GetDest(self.raw.doc, at) };
        self.place_of(dest)
    }

    pub(crate) fn place_page(&self, dest: FPDF_DEST) -> Option<usize> {
        if dest.is_null() {
            return None;
        }
        usize::try_from(unsafe { self.p.FPDFDest_GetDestPageIndex(self.raw.doc, dest) }).ok().filter(|&p| p < self.page_count())
    }
    pub(crate) fn place_of(&mut self, dest: FPDF_DEST) -> Result<Option<Place>> {
        let Some(page) = self.place_page(dest) else { return Ok(None) };
        let (mut n, mut v) = (0, [0f32; 4]);
        let kind = unsafe { self.p.FPDFDest_GetView(dest, &mut n, v.as_mut_ptr()) } as u32;
        let (x, y) = unsafe {
            let (mut hx, mut hy, mut hz, mut x, mut y, mut z) = (0, 0, 0, 0.0, 0.0, 0.0);
            match kind {
                PDFDEST_VIEW_XYZ if self.p.FPDFDest_GetLocationInPage(dest, &mut hx, &mut hy, &mut hz, &mut x, &mut y, &mut z) != 0 => ((hx != 0).then_some(x), (hy != 0).then_some(y)),
                PDFDEST_VIEW_FITH | PDFDEST_VIEW_FITBH if n > 0 => (None, Some(v[0])),
                PDFDEST_VIEW_FITR if n > 3 => (Some(v[0]), Some(v[3])),
                _ => (None, None),
            }
        };
        let geo = self.geo(page)?;
        let side = geo.page(0.0, 1.0).0 != geo.page(0.0, 0.0).0;
        // On a page that lies on its side, how far down something is depends on x.
        let known = if side { x.is_some() } else { y.is_some() };
        let y = known.then(|| geo.view(x.unwrap_or(0.0), y.unwrap_or(0.0)).1.clamp(0.0, geo.size().1));
        Ok(Some(Place { page, y }))
    }
    pub(crate) fn address(&self, act: FPDF_ACTION) -> Option<String> {
        unsafe {
            if act.is_null() || self.p.FPDFAction_GetType(act) as u32 != PDFACTION_URI {
                return None;
            }
            let n = self.p.FPDFAction_GetURIPath(self.raw.doc, act, std::ptr::null_mut(), 0) as usize;
            let mut b = vec![0u8; n];
            self.p.FPDFAction_GetURIPath(self.raw.doc, act, b.as_mut_ptr() as _, n as _);
            Some(String::from_utf8_lossy(&b).trim_end_matches('\0').to_owned())
        }
    }
    /// The description of a place for the file, without its page.
    pub(crate) fn spot(&mut self, to: Place) -> Result<(f32, f32)> {
        if to.page >= self.page_count() {
            bail!("There is no page {}.", to.page + 1);
        }
        Ok(self.geo(to.page)?.page(0.0, to.y.unwrap_or(0.0)))
    }

    /// Adds a bookmark below the one at `up`, or on the first level, as number `at`.
    pub fn add_bookmark(&mut self, up: &[usize], at: usize, title: &str, to: Place) -> Result<()> {
        let title = clean(title)?;
        self.change("Add bookmark", lock::ASSEMBLE, |d| {
            let spot = d.spot(to)?;
            d.surgery(|f| {
                let root = outline(f)?;
                let up = follow(f, root, up)?;
                let dest = goal(f, to.page, spot)?;
                let new = f.add_object(dictionary! { "Title" => text_string(&title), "Dest" => dest });
                insert(f, up, at, new)?;
                recount(f, root)
            })
        })
    }
    pub fn rename_bookmark(&mut self, path: &[usize], title: &str) -> Result<()> {
        let title = clean(title)?;
        self.edit_bookmark("Rename bookmark", path, |x| x.set("Title", text_string(&title)))
    }
    /// Makes a bookmark go somewhere else.
    pub fn aim_bookmark(&mut self, path: &[usize], to: Place) -> Result<()> {
        self.change("Change bookmark", lock::ASSEMBLE, |d| {
            let spot = d.spot(to)?;
            d.surgery(|f| {
                let root = outline(f)?;
                let id = follow(f, root, path)?;
                let dest = goal(f, to.page, spot)?;
                let x = f.get_dictionary_mut(id)?;
                x.remove(b"A");
                x.remove(b"SE");
                x.set("Dest", dest);
                Ok(())
            })
        })
    }
    fn edit_bookmark(&mut self, label: &str, path: &[usize], with: impl FnOnce(&mut Dictionary)) -> Result<()> {
        if path.is_empty() {
            bail!(GONE);
        }
        self.change(label, lock::ASSEMBLE, |d| {
            d.surgery(|f| {
                let root = outline(f)?;
                let id = follow(f, root, path)?;
                with(f.get_dictionary_mut(id)?);
                Ok(())
            })
        })
    }
    /// Deletes a bookmark. Those below it take its place, or go along if `all`.
    pub fn delete_bookmark(&mut self, path: &[usize], all: bool) -> Result<()> {
        let Some((&at, up)) = path.split_last() else { bail!(GONE) };
        self.change("Delete bookmark", lock::ASSEMBLE, |d| {
            d.surgery(|f| {
                let root = outline(f)?;
                let up = follow(f, root, up)?;
                let mut kids = marks_under(f, f.get_dictionary(up)?);
                let gone = *kids.get(at).context(GONE)?;
                let below = if all { vec![] } else { marks_under(f, f.get_dictionary(gone)?) };
                kids.splice(at..=at, below);
                join_marks(f, up, &kids)?;
                if up == root && kids.is_empty() {
                    f.catalog_mut()?.remove(b"Outlines");
                    return Ok(());
                }
                recount(f, root)
            })
        })
    }
    /// Moves a bookmark, with those below it, below another one. `at` counts without the moved one.
    pub fn move_bookmark(&mut self, from: &[usize], up: &[usize], at: usize) -> Result<()> {
        let Some((&i, old)) = from.split_last() else { bail!(GONE) };
        if up.starts_with(from) {
            bail!("A bookmark cannot be moved into itself.");
        }
        self.change("Move bookmark", lock::ASSEMBLE, |d| {
            d.surgery(|f| {
                let root = outline(f)?;
                let (old, new) = (follow(f, root, old)?, follow(f, root, up)?);
                let mut kids = marks_under(f, f.get_dictionary(old)?);
                if i >= kids.len() {
                    bail!(GONE);
                }
                let id = kids.remove(i);
                join_marks(f, old, &kids)?;
                insert(f, new, at, id)?;
                recount(f, root)
            })
        })
    }

    /// The paragraphs of a page, for finding headings.
    pub fn passages(&mut self, page: usize) -> Result<Vec<Passage>> {
        let level = self.blocks(page)?.into_iter().filter(|b| b.angle.abs() < 1.0);
        Ok(level.map(|b| Passage { page, y: b.rect.y, text: b.lines.iter().map(|l| l.text.trim()).collect::<Vec<_>>().join(" "), size: b.size, bold: b.bold, lines: b.lines.len(), family: b.family, color: b.color }).collect())
    }
    /// Makes bookmarks for headings, after the ones that are there or instead of them.
    pub fn make_bookmarks(&mut self, items: &[Heading], replace: bool) -> Result<()> {
        if items.is_empty() {
            bail!("There is nothing to make bookmarks from.");
        }
        self.change("Make bookmarks", lock::ASSEMBLE, |d| {
            let spots = items.iter().map(|i| d.spot(Place { page: i.page, y: Some(i.y) })).collect::<Result<Vec<_>>>()?;
            d.surgery(|f| {
                if replace {
                    f.catalog_mut()?.remove(b"Outlines");
                }
                let root = outline(f)?;
                let pages: Vec<ObjectId> = f.page_iter().collect();
                // What each level is collecting, from the root to the last bookmark.
                let mut open: Vec<(ObjectId, Vec<ObjectId>)> = vec![(root, marks_under(f, f.get_dictionary(root)?))];
                for (i, s) in items.iter().zip(spots) {
                    while open.len() > i.level.min(DEPTH - 1) + 1 {
                        let (up, kids) = open.pop().unwrap();
                        join_marks(f, up, &kids)?;
                    }
                    let page = *pages.get(i.page).context("That page is not there.")?;
                    let id = f.add_object(dictionary! { "Title" => text_string(&clean(&i.title)?), "Dest" => xyz(page, s) });
                    open.last_mut().unwrap().1.push(id);
                    open.push((id, vec![]));
                }
                while let Some((up, kids)) = open.pop() {
                    join_marks(f, up, &kids)?;
                }
                recount(f, root)
            })
        })
    }
}

/// Finds headings by the size and weight of their letters, compared to most of the text.
pub fn headings(all: &[Passage]) -> Vec<Heading> {
    let step = |s: f32| (s * 2.0).round() as i32;
    let mut sizes: HashMap<(i32, bool), usize> = HashMap::new();
    for p in all {
        *sizes.entry((step(p.size), p.bold)).or_default() += p.text.chars().count();
    }
    let Some((&(body, bold), _)) = sizes.iter().max_by_key(|(k, n)| (**n, **k)) else { return vec![] };
    let body = body as f32 / 2.0;
    // Lines at the top or bottom that come back on page after page are not headings.
    let mut again: HashMap<(String, i32), usize> = HashMap::new();
    let digits = |t: &str| t.chars().filter(|c| !c.is_numeric()).collect::<String>();
    for p in all {
        *again.entry((digits(&p.text), (p.y / 4.0).round() as i32)).or_default() += 1;
    }
    let larger = |p: &Passage| p.size >= body * 1.12;
    let found: Vec<&Passage> = all
        .iter()
        .filter(|p| {
            let t = p.text.trim();
            let short = p.lines <= 3 && t.chars().count() <= 160 && t.chars().filter(|c| c.is_alphabetic()).count() >= 2;
            let heavy = p.bold && !bold && p.size >= body * 0.95 && p.lines <= 2 && t.chars().count() <= 100 && !t.ends_with(['.', ',', ';', ':']);
            short && (larger(p) && !t.ends_with([',', ';']) || heavy) && again[&(digits(&p.text), (p.y / 4.0).round() as i32)] < 3
        })
        .collect();
    let mut steps: Vec<f32> = found.iter().filter(|p| larger(p)).map(|p| p.size).collect();
    steps.sort_by(|a, b| b.total_cmp(a));
    steps.dedup_by(|b, a| *b > *a * 0.95);
    let rank = |p: &Passage| if larger(p) { steps.iter().position(|s| p.size > s * 0.95).unwrap_or(steps.len()) } else { steps.len() };
    let mut out: Vec<Heading> = vec![];
    // Ranks of the headings around the present one. A step that is left out in between does not count.
    let mut around: Vec<usize> = vec![];
    for p in found {
        let r = rank(p);
        while around.last().is_some_and(|&a| a >= r) {
            around.pop();
        }
        out.push(Heading { title: p.text.split_whitespace().collect::<Vec<_>>().join(" "), level: around.len(), page: p.page, y: p.y });
        around.push(r);
    }
    out
}

/// Finds the paragraphs that look like one of the samples. Those with one of the words in `without` are passed over.
pub fn like_samples(all: &[Passage], samples: &[TextSample], without: &[String]) -> Vec<Heading> {
    let split = |t: &str| t.to_lowercase().split(|c: char| !c.is_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned).collect::<Vec<_>>();
    let without: Vec<Vec<String>> = without.iter().map(|w| split(w)).filter(|w| !w.is_empty()).collect();
    let mut out: Vec<Heading> = vec![];
    // The levels of the samples around the present one. One that is left out in between does not count.
    let mut around: Vec<usize> = vec![];
    for p in all {
        let title = p.text.split_whitespace().collect::<Vec<_>>().join(" ");
        let near = |s: &&TextSample| (s.size - p.size).abs() <= (s.size * 0.03).max(0.2) && s.bold == p.bold && s.family == p.family && (0..3).all(|i| s.color[i].abs_diff(p.color[i]) <= 6);
        let Some(s) = samples.iter().find(near) else { continue };
        let words = split(&title);
        if words.is_empty() || without.iter().any(|w| words.windows(w.len()).any(|x| x == &w[..])) {
            continue;
        }
        while around.last().is_some_and(|&a| a >= s.level) {
            around.pop();
        }
        out.push(Heading { title, level: around.len(), page: p.page, y: p.y });
        around.push(s.level);
    }
    out
}

fn clean(title: &str) -> Result<String> {
    let t: String = title.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    if t.is_empty() {
        bail!("A bookmark needs a name.");
    }
    Ok(t.chars().take(300).collect())
}
pub(crate) fn xyz(page: ObjectId, (x, y): (f32, f32)) -> Object {
    let mut a = vec![page.into(), "XYZ".into()];
    a.extend(reals([x, y]).as_array().unwrap().iter().cloned());
    a.push(Object::Null);
    a.into()
}
pub(crate) fn goal(f: &Document, page: usize, spot: (f32, f32)) -> Result<Object> {
    Ok(xyz(f.page_iter().nth(page).context("That page is not there.")?, spot))
}
/// The root of the bookmarks, which is made if there is none.
fn outline(f: &mut Document) -> Result<ObjectId> {
    let old = f.catalog()?.get(b"Outlines").ok().cloned();
    match old {
        Some(Object::Reference(r)) if f.get_dictionary(r).is_ok() => Ok(r),
        Some(Object::Dictionary(x)) => {
            let id = f.add_object(x);
            marks_under(f, f.get_dictionary(id)?).into_iter().for_each(|k| drop(f.get_dictionary_mut(k).map(|k| k.set("Parent", id))));
            f.catalog_mut()?.set("Outlines", id);
            Ok(id)
        }
        _ => {
            let id = f.add_object(dictionary! { "Type" => "Outlines" });
            f.catalog_mut()?.set("Outlines", id);
            Ok(id)
        }
    }
}
fn follow(f: &Document, root: ObjectId, path: &[usize]) -> Result<ObjectId> {
    path.iter().try_fold(root, |at, &i| marks_under(f, f.get_dictionary(at)?).get(i).copied().context(GONE))
}
fn insert(f: &mut Document, up: ObjectId, at: usize, id: ObjectId) -> Result<()> {
    let mut kids = marks_under(f, f.get_dictionary(up)?);
    if kids.is_empty() {
        // Opens it, so that the first one below it can be seen.
        f.get_dictionary_mut(up)?.set("Count", 1);
    }
    kids.insert(at.min(kids.len()), id);
    join_marks(f, up, &kids)
}
/// Counts again how many bookmarks show below each one.
fn recount(f: &mut Document, root: ObjectId) -> Result<()> {
    fn below(f: &mut Document, id: ObjectId, top: bool, depth: usize) -> Result<i64> {
        let kids = marks_under(f, f.get_dictionary(id)?);
        let mut n = 0;
        if depth <= DEPTH {
            for k in kids {
                n += 1 + below(f, k, false, depth + 1)?.max(0);
            }
        }
        let x = f.get_dictionary_mut(id)?;
        let open = top || x.get(b"Count").and_then(Object::as_i64).unwrap_or(-1) > 0;
        if n == 0 {
            x.remove(b"Count");
            return Ok(0);
        }
        let n = if open { n } else { -n };
        x.set("Count", n);
        Ok(n)
    }
    below(f, root, true, 0).map(|_| ())
}

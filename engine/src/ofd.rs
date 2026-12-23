//! Writes pages as OFD, the Chinese standard for fixed pages (GB/T 33190-2016): a ZIP of XML files, fonts and pictures.
//! Lengths are millimetres from the top left corner of the page. Written from public descriptions of the format.
use crate::drawing::{at, empty, hull, read, Cut, Glyph, Ink, Letters, Line, Paint, Pen, Shot, Step, Thing, What, Why, DOTS, ONE};
use crate::drawn::{now, reals, string};
use crate::export::esc;
use crate::file::*;
use crate::fonts::Look;
use crate::graphics::{meet, overlap, Area};
use crate::layers::Layers;
use crate::stamps::page_geo;
use crate::surgery::{invert, mul, Mat};
use crate::usage::lift_fonts;
use crate::webfont::{self, Outline};
use crate::{archive::Note, ffi::*, replace_file, typefaces, Bookmark, Doc, Engine, Rect};
use anyhow::{bail, Context, Result};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fmt::Write as _;
use std::io::{Cursor, Write as _};
use std::path::Path;
use std::rc::Rc;

const MM: f32 = 25.4 / 72.0;
/// No picture gets more dots than this.
const MOST: f32 = 40_000_000.0;
/// With more parts than this drawn as pictures, the page becomes one picture.
const MANY: usize = 80;
const CHANGED: &str = "The document has changed in the meantime. Start again.";
const SPACE: &str = "http://www.ofdspec.org/2016";

/// The copy, while it is being made.
pub(crate) struct Work {
    rev: u64,
    /// The file as it is drawn: comments and answers are part of the pages, and fonts are inside.
    copy: Doc,
    f: Document,
    pages: Vec<ObjectId>,
    letters: Letters,
    marks: Vec<Bookmark>,
    /// Pages with comments or fields have to become pictures.
    whole: bool,
    done: BTreeMap<usize, Sheet>,
    media: Vec<Media>,
    known: HashMap<(ObjectId, String), usize>,
    notes: Vec<Note>,
}
struct Sheet {
    size: (f32, f32),
    out: Mat,
    parts: Vec<Shown>,
}
struct Media {
    data: Vec<u8>,
    jpeg: bool,
}
enum Shown {
    /// Something from the page, with its colours looked up, and the picture that it shows.
    Drawn(Thing, Vec<[u8; 3]>, Option<usize>),
    /// A picture of a part of the finished page.
    Look(usize, Rect),
    /// Words that are only there to be found.
    Words(String, Rect),
}

impl Doc {
    /// Begins a copy as OFD. After it come all pages, one by one, and then the file is written.
    pub fn ofd_start(&mut self) -> Result<()> {
        self.may_copy()?;
        let n = self.page_count();
        let engine = Engine { p: self.p, fonts: self.fonts.clone() };
        let mut copy = engine.open_bytes(self.bytes()?.to_vec(), None)?;
        let mut notes = left_out(&copy.parsed()?, n, self.info().password)?;
        let marks = self.bookmarks()?;
        let bare = copy.parsed()?;
        let marked = flat_pages(&mut bare.clone(), n)?.iter().any(|p| bare.get_dictionary(*p).is_ok_and(|p| list(&bare, p, "Annots").iter().any(|a| {
            let kind = bare.dereference(a).ok().and_then(|a| a.1.as_dict().ok()).map_or(String::new(), |a| name(&bare, a, "Subtype"));
            kind == "Widget" || crate::flatten::COMMENTS.contains(&&*kind)
        })));
        // Pages where that would change how they look are shown as pictures instead.
        let whole = marked && copy.flatten(true, true).is_err();
        let missing = copy.surgery(|f| {
            let pages = flat_pages(f, n)?;
            let hidden = Layers::of(f);
            if !hidden.off.is_empty() && !hidden.remove(f, &pages)?.is_empty() {
                notes.push(Note { text: "Layers that are switched off are left out.".into(), pages: vec![] });
            }
            lift_fonts(f);
            let (_, left) = typefaces::embed_missing(&engine, f, &pages)?;
            Ok(left)
        })?;
        if !missing.is_empty() {
            notes.push(Note { text: format!("This computer does not have the same fonts, so text in them is shown as pictures: {}.", missing.join(", ")), pages: vec![] });
        }
        let mut f = copy.parsed()?;
        let pages = flat_pages(&mut f, n)?;
        self.ofd = Some(Box::new(Work { rev: self.rev, copy, f, pages, letters: Letters::default(), marks, whole, done: BTreeMap::new(), media: vec![], known: HashMap::new(), notes }));
        Ok(())
    }
    pub fn ofd_stop(&mut self) {
        self.ofd = None;
    }
    pub fn ofd_page(&mut self, page: usize) -> Result<()> {
        self.check(&[page])?;
        let rev = self.rev;
        self.ofd.as_mut().filter(|w| w.rev == rev).context(CHANGED)?.page(page)
    }
    /// What is different in the copy, once every page is done.
    pub fn ofd_notes(&self) -> Result<Vec<Note>> {
        let w = self.ofd.as_ref().filter(|w| w.rev == self.rev && w.done.len() == self.page_count()).context(CHANGED)?;
        Ok(w.notes.clone())
    }
    pub fn ofd_write(&mut self, path: &Path) -> Result<()> {
        if self.path.as_deref() == Some(path) {
            bail!("Choose another name, so that the document itself stays as it is.");
        }
        let (rev, n) = (self.rev, self.page_count());
        let title = self.info().name;
        let w = self.ofd.as_mut().filter(|w| w.rev == rev && w.done.len() == n).context(CHANGED)?;
        let bytes = w.write(title.strip_suffix(".pdf").unwrap_or(&title))?;
        replace_file(path, &bytes)?;
        self.ofd = None;
        Ok(())
    }
}

/// What a file has that a copy as OFD does not get.
fn left_out(f: &Document, n: usize, locked: bool) -> Result<Vec<Note>> {
    let mut all = vec![];
    let mut f = f.clone();
    let pages = flat_pages(&mut f, n)?;
    let mut kinds: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    for (i, p) in pages.iter().enumerate() {
        for a in list(&f, f.get_dictionary(*p)?, "Annots") {
            let Ok((_, Object::Dictionary(a))) = f.dereference(&a) else { continue };
            let text = match &*name(&f, a, "Subtype") {
                "Link" => "Links do not work in the copy.",
                "Widget" => "Form fields are part of the pages now. Nothing can be filled in.",
                "Movie" | "Sound" | "Screen" | "3D" | "RichMedia" => "Films, sounds and three-dimensional models are left out.",
                "FileAttachment" => "Attached files are left out.",
                k if crate::flatten::COMMENTS.contains(&k) => "Comments and drawings are part of the pages now. They cannot be changed or answered.",
                _ => continue,
            };
            let v = kinds.entry(text).or_default();
            if v.last() != Some(&i) {
                v.push(i);
            }
        }
    }
    all.extend(kinds.into_iter().map(|(t, pages)| Note { text: t.into(), pages }));
    let c = f.catalog()?;
    let mut say = |t: &str| {
        if !all.iter().any(|n: &Note| n.text == t) {
            all.push(Note { text: t.into(), pages: vec![] });
        }
    };
    if dict(&f, c, "Names").is_some_and(|x| x.has(b"EmbeddedFiles")) || dict(&f, c, "Collection").is_some() {
        say("Attached files are left out.");
    }
    if crate::append::sig_fields(&f).iter().any(|s| s.value.is_some()) {
        say("The file is signed. The copy only shows how the signature looked, and is not signed itself. Keep the signed file too.");
    }
    if c.has(b"StructTreeRoot") {
        say("The structure for screen readers is left out.");
    }
    if locked {
        say("The copy has no password. Everybody can open it.");
    }
    Ok(all)
}

/// Makes a file in which every page draws one thing.
fn booth(d: &Document, sheets: Vec<(Area, Vec<u8>, Dictionary)>) -> Result<Vec<u8>> {
    let mut f = Document::with_version("1.7");
    let mut ids = HashSet::new();
    fn refs_in(o: &Object, out: &mut Vec<ObjectId>) {
        match o {
            Object::Reference(r) => out.push(*r),
            Object::Array(a) => a.iter().for_each(|o| refs_in(o, out)),
            Object::Dictionary(x) => x.iter().for_each(|(_, o)| refs_in(o, out)),
            Object::Stream(s) => s.dict.iter().for_each(|(_, o)| refs_in(o, out)),
            _ => {}
        }
    }
    let mut next = vec![];
    sheets.iter().for_each(|s| s.2.iter().for_each(|(_, o)| refs_in(o, &mut next)));
    while let Some(id) = next.pop() {
        let Ok(o) = d.get_object(id) else { continue };
        if ids.insert(id) && !o.as_dict().is_ok_and(|x| x.has_type(b"Page") || x.has_type(b"Pages")) {
            refs_in(o, &mut next);
            f.objects.insert(id, o.clone());
        }
    }
    f.max_id = d.max_id;
    let root = f.new_object_id();
    let mut kids: Vec<Object> = vec![];
    for (area, content, res) in sheets {
        let c = f.add_object(Stream::new(Dictionary::new(), content));
        kids.push(f.add_object(dictionary! { "Type" => "Page", "Parent" => root, "MediaBox" => reals([area.0, area.1, area.2, area.3]), "Contents" => c, "Resources" => res }).into());
    }
    let count = kids.len() as i64;
    f.objects.insert(root, dictionary! { "Type" => "Pages", "Kids" => kids, "Count" => count }.into());
    let c = f.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
    f.trailer.set("Root", c);
    save(&mut f)
}
/// Draws a page of such a file without any paper behind it.
fn develop(d: &mut Doc, page: usize, w: u32, h: u32) -> Result<Vec<u8>> {
    let mut buf = vec![0u8; w as usize * h as usize * 4];
    let p = d.raw.page(page)?;
    unsafe {
        let bmp = d.p.FPDFBitmap_CreateEx(w as i32, h as i32, FPDFBitmap_BGRA as i32, buf.as_mut_ptr() as _, w as i32 * 4);
        d.p.FPDF_RenderPageBitmap(bmp, p, 0, 0, w as i32, h as i32, 0, FPDF_REVERSE_BYTE_ORDER as i32);
        d.p.FPDFBitmap_Destroy(bmp);
    }
    Ok(buf)
}
fn png(w: u32, h: u32, rgba: &[u8]) -> Result<Media> {
    use image::ExtendedColorType::{Rgb8, Rgba8, L8};
    let (mut clear, mut grey) = (false, true);
    for c in rgba.chunks_exact(4) {
        clear |= c[3] != 255;
        grey &= c[0] == c[1] && c[1] == c[2];
    }
    let (data, kind) = match (clear, grey) {
        (true, _) => (rgba.to_vec(), Rgba8),
        (_, true) => (rgba.chunks_exact(4).map(|c| c[0]).collect(), L8),
        _ => (rgba.chunks_exact(4).flat_map(|c| [c[0], c[1], c[2]]).collect(), Rgb8),
    };
    let mut out = vec![];
    image::ImageEncoder::write_image(image::codecs::png::PngEncoder::new(&mut out), &data, w, h, kind)?;
    // Photos would become many times larger without JPEG.
    if !clear && out.len() > 1_500_000 {
        let mut j = vec![];
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut j, 92).encode(&data, w, h, kind)?;
        if j.len() < out.len() / 2 {
            return Ok(Media { data: j, jpeg: true });
        }
    }
    Ok(Media { data: out, jpeg: false })
}

impl Work {
    fn note(&mut self, text: &str, page: usize) {
        match self.notes.iter_mut().find(|n| n.text == text) {
            Some(n) => n.pages.push(page),
            None => self.notes.push(Note { text: text.into(), pages: vec![page] }),
        }
    }
    fn page(&mut self, i: usize) -> Result<()> {
        let id = self.pages[i];
        let geo = page_geo(&self.f, id);
        let (o, x, y) = (geo.view(0.0, 0.0), geo.view(1.0, 0.0), geo.view(0.0, 1.0));
        let out = [x.0 - o.0, x.1 - o.1, y.0 - o.0, y.1 - o.1, o.0, o.1].map(|v| v * MM);
        let (w, h) = geo.size();
        let back = invert(out).context("This page has no size.")?;
        let full = hull(back, (0.0, 0.0, w * MM, h * MM));
        let mut p = read(&self.f, &mut self.letters, id, full);
        let mut covers = joined(p.covers.iter().map(|a| hull(out, *a)).collect());
        let all: f32 = covers.iter().map(|a| (a.2 - a.0) * (a.3 - a.1)).sum();
        let marked = self.whole && self.f.get_dictionary(id).is_ok_and(|p| p.has(b"Annots"));
        let single = marked || all > 0.6 * w * h * MM * MM || p.shots.iter().filter(|s| s.dots.is_none()).count() > MANY;
        if single {
            covers = vec![(0.0, 0.0, w * MM, h * MM)];
            p.things.retain(|t| matches!(t.what, What::Text(_)));
        }
        let (mut things, shots, asks, lost, why) = (p.things, p.shots, p.asks, p.lost, p.why);

        // Whatever only PDFium can draw goes onto pages of a file that is made for it.
        let mut sheets = vec![];
        for a in &asks {
            let mut res = Dictionary::new();
            res.set("ColorSpace", dictionary! { "C" => a.space.clone() });
            let parts: String = a.parts.iter().flatten().fold(String::new(), |s, v| s + &format!("{v} "));
            let set = if a.parts.is_some() { format!("/C cs {parts}scn") } else { "/C cs".into() };
            sheets.push(((0.0, 0.0, 4.0, 4.0), format!("{set} 0 0 4 4 re f").into_bytes(), res));
        }
        let mut wanted: Vec<(usize, u32, u32)> = vec![];
        let mut found: HashMap<usize, usize> = HashMap::new();
        let mut keys: Vec<(usize, Option<(ObjectId, String)>)> = vec![];
        let used: BTreeSet<usize> = things.iter().filter_map(|t| if let What::Picture { shot, .. } = t.what { Some(shot) } else { None }).collect();
        for (k, s) in shots.into_iter().enumerate().filter(|s| used.contains(&s.0)) {
            let known = s.key.as_ref().and_then(|k| self.known.get(k)).copied();
            if let Some(m) = known.or_else(|| wanted_before(&keys, &s.key).map(|n| usize::MAX - n)) {
                found.insert(k, m);
                continue;
            }
            if let Some(j) = s.jpeg {
                self.media.push(Media { data: j, jpeg: true });
                found.insert(k, self.media.len() - 1);
                if let Some(key) = s.key {
                    self.known.insert(key, self.media.len() - 1);
                }
                continue;
            }
            let (aw, ah) = (s.area.2 - s.area.0, s.area.3 - s.area.1);
            let scale = if s.dots.is_some() { 1.0 } else { DOTS / 72.0 };
            let scale = scale.min((MOST / (aw * ah)).sqrt());
            wanted.push((sheets.len(), ((aw * scale).round() as u32).max(1), ((ah * scale).round() as u32).max(1)));
            keys.push((k, s.key.clone()));
            sheets.push(sheet(s));
        }
        let mut inks = vec![];
        if !sheets.is_empty() {
            let engine = Engine { p: self.copy.p, fonts: self.copy.fonts.clone() };
            let mut b = engine.open_bytes(booth(&self.f, sheets)?, None)?;
            for i in 0..asks.len() {
                let c = develop(&mut b, i, 4, 4)?;
                let m = 4 * (4 + 1);
                inks.push([c[m], c[m + 1], c[m + 2]]);
            }
            for ((page, w, h), (k, key)) in wanted.into_iter().zip(keys) {
                self.media.push(png(w, h, &develop(&mut b, page, w, h)?)?);
                let m = self.media.len() - 1;
                found.insert(k, m);
                if let Some(key) = key {
                    self.known.insert(key, m);
                }
            }
        }
        // The same picture twice on this page.
        let first: Vec<(usize, usize)> = found.iter().filter(|f| *f.1 > usize::MAX / 2).map(|f| (*f.0, usize::MAX - *f.1)).collect();
        for (k, n) in first {
            let m = found[&n];
            found.insert(k, m);
        }
        let mut parts: Vec<Shown> = things
            .drain(..)
            .map(|t| {
                let m = if let What::Picture { shot, .. } = t.what { Some(found[&shot]) } else { None };
                Shown::Drawn(t, inks.clone(), m)
            })
            .collect();
        if !covers.is_empty() {
            let scale = (DOTS / 72.0).min((MOST / (w * h)).sqrt());
            let (pw, ph, data) = self.copy.render_untinted(i, scale)?;
            for a in covers {
                let k = scale / MM;
                let edge = |v: f32, most: u32| (v.max(0.0) as u32).min(most);
                let (l, t) = (edge((a.0 * k).floor(), pw), edge((a.1 * k).floor(), ph));
                let (r, b) = (edge((a.2 * k).ceil(), pw), edge((a.3 * k).ceil(), ph));
                if r <= l || b <= t {
                    continue;
                }
                let piece: Vec<u8> = (t..b).flat_map(|y| &data[4 * (y * pw + l) as usize..4 * (y * pw + r) as usize]).copied().collect();
                self.media.push(png(r - l, b - t, &piece)?);
                let v = |n: u32| n as f32 / k;
                parts.push(Shown::Look(self.media.len() - 1, Rect { x: v(l), y: v(t), w: v(r - l), h: v(b - t) }));
            }
        }
        if !lost.is_empty() {
            let lost: Vec<Area> = lost.iter().map(|a| hull(out, *a)).collect();
            let g = self.copy.geo(i)?;
            for t in self.copy.page_text(i)?.pieces() {
                let r = g.view_rect(t.rect.0, t.rect.1, t.rect.2, t.rect.3);
                let r = Rect { x: r.x * MM, y: r.y * MM, w: r.w * MM, h: r.h * MM };
                let c = (r.x + r.w / 2.0, r.y + r.h / 2.0);
                let text = t.text.trim();
                if !text.is_empty() && r.w > 0.0 && r.h > 0.0 && lost.iter().any(|a| a.0 <= c.0 && c.0 <= a.2 && a.1 <= c.1 && c.1 <= a.3) {
                    parts.push(Shown::Words(text.into(), r));
                }
            }
        }
        if single {
            self.note("These pages become pictures. Their text can still be searched and copied.", i);
        } else {
            for w in why {
                self.note(
                    match w {
                        Why::Gradient => "Colour gradients and patterns are shown as pictures.",
                        Why::Glass => "See-through parts that are mixed with what lies below are shown as pictures.",
                        Why::Letters => "Some text is shown as a picture, because its letters could not be read. It can still be searched and copied.",
                        Why::Shape => "Some parts with an unusual outline are shown as pictures.",
                    },
                    i,
                );
            }
        }
        self.done.insert(i, Sheet { size: (w * MM, h * MM), out, parts });
        Ok(())
    }
}
/// The shot on this page that shows the same picture.
fn wanted_before(keys: &[(usize, Option<(ObjectId, String)>)], key: &Option<(ObjectId, String)>) -> Option<usize> {
    key.as_ref()?;
    keys.iter().find(|k| k.1 == *key).map(|k| k.0)
}
/// A page that shows one thing. What is measured from somewhere else goes into a form of its own.
fn sheet(s: Shot) -> (Area, Vec<u8>, Dictionary) {
    if s.base == ONE {
        return (s.area, [s.cut, s.content].concat(), s.res);
    }
    let around = invert(s.base).map_or(s.area, |b| hull(b, s.area));
    let form = Stream::new(
        dictionary! { "Type" => "XObject", "Subtype" => "Form", "Matrix" => reals(s.base), "BBox" => reals([around.0 - 1.0, around.1 - 1.0, around.2 + 1.0, around.3 + 1.0]), "Resources" => s.res },
        s.content,
    );
    (s.area, [s.cut, b"/Inside Do".to_vec()].concat(), dictionary! { "XObject" => dictionary! { "Inside" => form } })
}
/// Areas that touch become one.
fn joined(mut all: Vec<Area>) -> Vec<Area> {
    let mut i = 0;
    while i < all.len() {
        match (i + 1..all.len()).find(|&k| overlap(all[i], all[k])) {
            Some(k) => {
                let (a, b) = (all[i], all.swap_remove(k));
                all[i] = (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3));
                i = 0;
            }
            None => i += 1,
        }
    }
    all
}

// ---- Fonts

/// A font of the copy. It holds the letters that are used and nothing else.
#[derive(Default)]
struct Face {
    glyphs: Vec<(Option<u16>, f32, Option<char>)>,
    index: HashMap<Option<u16>, usize>,
    /// The sign under which each shape can be found, and its number in the font.
    signs: Vec<char>,
    numbers: Vec<u16>,
}
impl Face {
    fn add(&mut self, g: &Glyph) {
        let n = *self.index.entry(g.shape).or_insert_with(|| {
            self.glyphs.push((g.shape, g.wide, None));
            self.glyphs.len() - 1
        });
        if self.glyphs[n].2.is_none() {
            self.glyphs[n].2 = single(&g.text);
        }
    }
    /// Gives every shape a sign of its own. Those whose sign is taken get one that means nothing.
    fn settle(&mut self) {
        let mut taken = HashSet::new();
        self.signs = self.glyphs.iter().map(|g| g.2.filter(|c| taken.insert(*c)).unwrap_or('\0')).collect();
        let mut free = (0xE000..0xF900u32).chain(0xF0000..0xFFFFE).filter_map(char::from_u32);
        for s in self.signs.iter_mut().filter(|s| **s == '\0') {
            *s = free.next().unwrap_or('\u{FFFD}');
        }
        let mut order: Vec<usize> = (0..self.signs.len()).collect();
        order.sort_by_key(|i| self.signs[*i]);
        self.numbers = vec![0; order.len()];
        order.iter().enumerate().for_each(|(n, i)| self.numbers[*i] = n as u16 + 1);
    }
    fn number(&self, shape: Option<u16>) -> u16 {
        self.index.get(&shape).map_or(0, |i| self.numbers[*i])
    }
    /// What a reader finds that only looks for the sign.
    fn plain(&self, c: char, shape: Option<u16>) -> bool {
        self.index.get(&shape).is_some_and(|i| self.signs[*i] == c)
    }
    fn build(&self, name: &str, mut outline: impl FnMut(u16) -> Vec<webfont::Seg>) -> Vec<u8> {
        let mut all: Vec<(char, Outline)> = self.glyphs.iter().zip(&self.signs).map(|(g, c)| (*c, Outline { adv: g.1, segs: g.0.map_or(vec![], &mut outline) })).collect();
        all.sort_by_key(|g| g.0);
        webfont::build(name, &all, 1.0)
    }
}
/// The only character of a text, if it is one that a font can be asked for.
fn single(t: &str) -> Option<char> {
    let mut c = t.chars();
    let one = c.next().filter(|_| c.next().is_none())?;
    (!one.is_control() && !('\u{E000}'..='\u{F8FF}').contains(&one) && one != '\u{FFFD}' && (one as u32) < 0xF0000).then_some(one)
}

// ---- The file

/// A length, or a place, short but exact.
fn n(v: f32) -> String {
    let s = format!("{v:.4}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() { "0".into() } else { s.into() }
}
fn area(a: Area) -> String {
    format!("{} {} {} {}", n(a.0), n(a.1), n(a.2 - a.0), n(a.3 - a.1))
}
/// Text that XML can hold.
fn xml(t: &str) -> String {
    esc(&t.chars().map(|c| if c.is_control() || matches!(c, '\u{FFFE}' | '\u{FFFF}') { ' ' } else { c }).collect::<String>())
}
fn colour(tag: &str, p: Paint, inks: &[[u8; 3]]) -> String {
    let c = match p.ink {
        Ink::Rgb(c) => c,
        Ink::Ask(i) => inks[i],
        Ink::Pattern => [0; 3],
    };
    let alpha = (p.alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    let through = if alpha < 255 { format!(" Alpha=\"{alpha}\"") } else { String::new() };
    format!("<ofd:{tag} Value=\"{} {} {}\"{through}/>", c[0], c[1], c[2])
}
fn steps(all: &[Step], m: Mat) -> String {
    let p = |p: (f32, f32)| format!("{} {} ", n(p.0), n(p.1));
    let (mut out, mut from, mut last) = (String::new(), (0.0, 0.0), (0.0, 0.0));
    for s in all {
        let s = s.by(m);
        match s {
            Step::Move(a) => out += &format!("M {}", p(a)),
            Step::Line(a) => out += &format!("L {}", p(a)),
            Step::Curve(a, b, c) => out += &format!("B {}{}{}", p(a), p(b), p(c)),
            // Some readers do not draw the last line of a closed shape by themselves.
            Step::Close if last != from => out += &format!("L {}C ", p(from)),
            Step::Close => out += "C ",
        }
        last = match s {
            Step::Move(a) => {
                from = a;
                a
            }
            Step::Line(a) | Step::Curve(_, _, a) => a,
            Step::Close => from,
        };
    }
    out.trim_end().into()
}
fn moved(m: Mat, x: f32, y: f32) -> Mat {
    [m[0], m[1], m[2], m[3], m[4] - x, m[5] - y]
}
/// The width of lines. Those without any are as thin as one dot of a sharp screen.
fn width(w: f32) -> f32 {
    if w > 0.0 { w * MM } else { 25.4 / 192.0 }
}
/// How lines are drawn, as attributes.
fn pen(p: &Pen) -> String {
    let mut s = format!(" LineWidth=\"{}\"", n(width(p.width)));
    s += match p.cap {
        1 => " Cap=\"Round\"",
        2 => " Cap=\"Square\"",
        _ => "",
    };
    s += match p.join {
        1 => " Join=\"Round\"",
        2 => " Join=\"Bevel\"",
        _ => "",
    };
    if p.join == 0 {
        s += &format!(" MiterLimit=\"{}\"", n(p.miter));
    }
    if p.dash.iter().sum::<f32>() > 0.0 {
        // A list with an odd length is meant to be read twice.
        let twice = if p.dash.len() % 2 == 1 { 2 } else { 1 };
        let list: Vec<String> = p.dash.iter().cycle().take(p.dash.len() * twice).map(|v| n(v * MM)).collect();
        s += &format!(" DashPattern=\"{}\" DashOffset=\"{}\"", list.join(" "), n(p.from * MM));
    }
    s
}
fn clips(cut: &Option<Rc<Cut>>, out: Mat, b: Area) -> String {
    let Some(c) = cut else { return String::new() };
    let rule = if c.odd { " Rule=\"Even-Odd\"" } else { "" };
    let here = format!("0 0 {} {}", n(b.2 - b.0), n(b.3 - b.1));
    format!("<ofd:Clips><ofd:Clip><ofd:Area><ofd:Path Boundary=\"{here}\" Stroke=\"false\" Fill=\"true\"{rule}><ofd:AbbreviatedData>{}</ofd:AbbreviatedData></ofd:Path></ofd:Area></ofd:Clip></ofd:Clips>", steps(&c.steps, moved(out, b.0, b.1)))
}

struct Ids(u32);
impl Ids {
    fn next(&mut self) -> u32 {
        self.0 += 1;
        self.0
    }
}
struct Numbers {
    faces: Rc<BTreeMap<ObjectId, (Face, u32)>>,
    /// The font for words that nobody sees.
    blank: u32,
    media: Vec<u32>,
    /// Ways to draw lines. The attributes of an object say the same, but some readers only look here.
    pens: BTreeMap<String, u32>,
}
impl Numbers {
    fn pen(&mut self, look: String, ids: &mut Ids) -> String {
        let id = *self.pens.entry(look).or_insert_with_key(|_| ids.next());
        format!(" DrawParam=\"{id}\"")
    }
}

fn text(l: &Line, clip: Area, inks: &[[u8; 3]], out: Mat, nums: &mut Numbers, ids: &mut Ids, o: &mut String) {
    let b = meet(hull(out, l.area), hull(out, clip));
    let faces = nums.faces.clone();
    let (face, font) = &faces[&l.font];
    let t = mul(l.m, out);
    let size = t[2].hypot(t[3]);
    if empty(b) || size < 1e-4 {
        return;
    }
    let turn = [t[0] / size, t[1] / size, -t[2] / size, -t[3] / size];
    let straight = (turn[0] - 1.0).abs() < 5e-4 && turn[1].abs() < 5e-4 && turn[2].abs() < 5e-4 && (turn[3] - 1.0).abs() < 5e-4;
    // One sign for one shape: the first sign of several gets the shape, the others stand next to it as blanks.
    let mut signs: Vec<(char, Option<u16>, f32)> = vec![];
    for g in &l.glyphs {
        let many = g.text.chars().count().max(1) as f32;
        for (i, c) in g.text.chars().enumerate() {
            let c = if c.is_control() || matches!(c, '\u{FFFE}' | '\u{FFFF}') { '\u{FFFD}' } else { c };
            // Nothing to see and nothing to find.
            if c == '\u{FFFD}' && g.shape.is_none() {
                continue;
            }
            signs.push((c, g.shape.filter(|_| i == 0), g.at + g.wide * i as f32 / many));
        }
    }
    // Readers disagree about blanks at the ends, and on how signs outside the first plane are counted.
    for run in signs.chunk_by(|a, b| (a.0 as u32) < 0x10000 && (b.0 as u32) < 0x10000) {
        let from = run.iter().position(|s| !s.0.is_whitespace());
        let Some(from) = from else { continue };
        let run = &run[from..=run.iter().rposition(|s| !s.0.is_whitespace()).unwrap()];
        let start = at(t, (run[0].2, 0.0));
        let (x, y) = (start.0 - b.0, start.1 - b.1);
        let mut s = format!("<ofd:TextObject ID=\"{}\" Boundary=\"{}\" Font=\"{font}\" Size=\"{}\"", ids.next(), area(b), n(size));
        let along = if straight {
            t[0]
        } else {
            s += &format!(" CTM=\"{} {} {} {} {} {}\"", turn[0], turn[1], turn[2], turn[3], n(x), n(y));
            size
        };
        s += ">";
        s += &colour("FillColor", l.fill, inks);
        // Blanks that stand for letters are named by number, or some readers look for the letter in another font.
        if !run.iter().all(|g| face.plain(g.0, g.1) && (g.1.is_some() || g.0.is_whitespace())) {
            let list: Vec<String> = run.iter().map(|g| face.number(g.1).to_string()).collect();
            s += &format!("<ofd:CGTransform CodePosition=\"0\" CodeCount=\"{0}\" GlyphCount=\"{0}\"><ofd:Glyphs>{1}</ofd:Glyphs></ofd:CGTransform>", run.len(), list.join(" "));
        }
        let (x, y) = if straight { (x, y) } else { (0.0, 0.0) };
        s += &format!("<ofd:TextCode X=\"{}\" Y=\"{}\"", n(x), n(y));
        if run.len() > 1 {
            // Rounded places, not rounded distances, or a long line would drift away.
            let places: Vec<f64> = run.iter().map(|g| (((g.2 - run[0].2) * along) as f64 * 1e4).round()).collect();
            let gaps: Vec<i64> = places.windows(2).map(|p| (p[1] - p[0]) as i64).collect();
            let mut list = vec![];
            for same in gaps.chunk_by(|a, b| a == b) {
                let v = n(same[0] as f32 / 1e4);
                if same.len() > 2 { list.push(format!("g {} {v}", same.len())) } else { same.iter().for_each(|_| list.push(v.clone())) }
            }
            s += &format!(" DeltaX=\"{}\"", list.join(" "));
        }
        s += &format!(">{}</ofd:TextCode></ofd:TextObject>\n", esc(&run.iter().map(|g| g.0).collect::<String>()));
        *o += &s;
    }
}
fn image(m: Mat, clip: Area, alpha: f32, media: u32, ids: &mut Ids, o: &mut String) {
    let b = meet(hull(m, (0.0, 0.0, 1.0, 1.0)), clip);
    if empty(b) {
        return;
    }
    // Pictures hang from their top here.
    let c = [m[0], m[1], -m[2], -m[3], m[4] + m[2] - b.0, m[5] + m[3] - b.1].map(n).join(" ");
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    let through = if a < 255 { format!(" Alpha=\"{a}\"") } else { String::new() };
    let _ = writeln!(o, "<ofd:ImageObject ID=\"{}\" Boundary=\"{}\" CTM=\"{c}\" ResourceID=\"{media}\"{through}/>", ids.next(), area(b));
}
fn thing(t: &Thing, inks: &[[u8; 3]], media: Option<usize>, out: Mat, nums: &mut Numbers, ids: &mut Ids, o: &mut String) {
    let clip = hull(out, t.clip);
    match &t.what {
        What::Text(l) => text(l, t.clip, inks, out, nums, ids, o),
        What::Picture { m, alpha, .. } => image(mul(*m, out), clip, *alpha, nums.media[media.unwrap()], ids, o),
        What::Path { steps: all, fill, odd, stroke, area: a } => {
            let b = meet(hull(out, *a), clip);
            if empty(b) {
                return;
            }
            let mut s = format!("<ofd:PathObject ID=\"{}\" Boundary=\"{}\"", ids.next(), area(b));
            match stroke {
                Some((_, p)) => {
                    let look = pen(p);
                    if look.contains("Dash") {
                        s += &nums.pen(look.clone(), ids);
                    }
                    s += &look;
                }
                None => s += " Stroke=\"false\"",
            }
            if fill.is_some() {
                s += " Fill=\"true\"";
            }
            if *odd {
                s += " Rule=\"Even-Odd\"";
            }
            s += ">";
            s += &clips(&t.cut, out, b);
            stroke.iter().for_each(|p| s += &colour("StrokeColor", p.0, inks));
            fill.iter().for_each(|p| s += &colour("FillColor", *p, inks));
            let _ = writeln!(o, "{s}<ofd:AbbreviatedData>{}</ofd:AbbreviatedData></ofd:PathObject>", steps(all, moved(out, b.0, b.1)));
        }
    }
}
/// Words in a box, for finding and copying only.
fn words(t: &str, r: Rect, font: u32, ids: &mut Ids, o: &mut String) {
    let c: Vec<char> = t.chars().filter(|c| !c.is_control() && (*c as u32) < 0x10000).collect();
    if c.is_empty() {
        return;
    }
    let step = n(r.w / c.len() as f32);
    let gaps = if c.len() > 1 { format!(" DeltaX=\"g {} {step}\"", c.len() - 1) } else { String::new() };
    let b = area((r.x, r.y, r.x + r.w, r.y + r.h));
    let t = xml(&c.iter().collect::<String>());
    let _ = writeln!(o, "<ofd:TextObject ID=\"{}\" Boundary=\"{b}\" Font=\"{font}\" Size=\"{}\"><ofd:FillColor Value=\"0 0 0\" Alpha=\"0\"/><ofd:TextCode X=\"0\" Y=\"{}\"{gaps}>{t}</ofd:TextCode></ofd:TextObject>", ids.next(), n(r.h), n(r.h * 0.8));
}

impl Work {
    fn write(&mut self, title: &str) -> Result<Vec<u8>> {
        let head = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n";
        let mut faces: BTreeMap<ObjectId, Face> = BTreeMap::new();
        let mut hidden = false;
        for p in self.done.values().flat_map(|s| &s.parts) {
            match p {
                Shown::Drawn(Thing { what: What::Text(l), .. }, ..) => {
                    let f = faces.entry(l.font).or_default();
                    l.glyphs.iter().for_each(|g| f.add(g));
                    // What stands behind a letter with several signs.
                    if l.glyphs.iter().any(|g| g.text.chars().count() > 1) {
                        f.add(&Glyph { shape: None, text: " ".into(), at: 0.0, wide: 0.25 });
                    }
                }
                Shown::Words(..) => hidden = true,
                _ => {}
            }
        }
        let mut ids = Ids(0);
        let mut nums = Numbers { faces: Rc::default(), blank: 0, media: vec![], pens: BTreeMap::new() };
        let mut all = BTreeMap::new();
        let mut zip = zip::ZipWriter::new(Cursor::new(vec![]));
        let mut put = |name: &str, data: &[u8]| -> Result<()> {
            let how = if name.ends_with(".png") || name.ends_with(".jpg") { zip::CompressionMethod::Stored } else { zip::CompressionMethod::Deflated };
            zip.start_file(name, zip::write::SimpleFileOptions::default().compression_method(how))?;
            Ok(zip.write_all(data)?)
        };

        let mut fonts = String::new();
        for (k, (id, mut face)) in faces.into_iter().enumerate() {
            face.settle();
            let x = self.f.get_dictionary(id).cloned().unwrap_or_default();
            let kid = list(&self.f, &x, "DescendantFonts").first().and_then(|k| self.f.dereference(k).ok()?.1.as_dict().ok()).cloned();
            let about = dict(&self.f, kid.as_ref().unwrap_or(&x), "FontDescriptor").cloned().unwrap_or_default();
            let flags = get(&self.f, &about, "Flags").and_then(|v| v.as_i64().ok()).unwrap_or(0);
            let called = self.letters.fonts.get(&id).map(|f| f.name.clone()).filter(|n| !n.is_empty()).unwrap_or_else(|| format!("Font {}", k + 1));
            let look = Look::parse(&called, flags as i32);
            let data = face.build(&called, |g| self.letters.outline(id, g).map_or(vec![], |o| o.to_vec()));
            let file = format!("font_{}.ttf", k + 1);
            put(&format!("Doc_0/Res/{file}"), &data)?;
            let n = ids.next();
            let mut s = format!("<ofd:Font ID=\"{n}\" FontName=\"{}\" FamilyName=\"{}\"", xml(&called), xml(&look.family));
            for (on, k) in [(look.italic, "Italic"), (look.bold, "Bold"), (look.serif, "Serif"), (look.mono, "FixedWidth")] {
                if on {
                    s += &format!(" {k}=\"true\"");
                }
            }
            let _ = writeln!(fonts, "{s}><ofd:FontFile>{file}</ofd:FontFile></ofd:Font>");
            all.insert(id, (face, n));
        }
        nums.faces = Rc::new(all);
        if hidden {
            nums.blank = ids.next();
            let _ = writeln!(fonts, "<ofd:Font ID=\"{}\" FontName=\"Arial\" FamilyName=\"Arial\"/>", nums.blank);
        }
        let mut pictures = String::new();
        for (k, m) in self.media.iter().enumerate() {
            let (end, kind) = if m.jpeg { ("jpg", "JPEG") } else { ("png", "PNG") };
            let file = format!("image_{}.{end}", k + 1);
            put(&format!("Doc_0/Res/{file}"), &m.data)?;
            let n = ids.next();
            nums.media.push(n);
            let _ = writeln!(pictures, "<ofd:MultiMedia ID=\"{n}\" Type=\"Image\" Format=\"{kind}\"><ofd:MediaFile>{file}</ofd:MediaFile></ofd:MultiMedia>");
        }

        let mut pages = String::new();
        let mut numbers = vec![];
        for (i, s) in &self.done {
            let (id, layer) = (ids.next(), ids.next());
            let mut o = String::new();
            for p in &s.parts {
                match p {
                    Shown::Drawn(t, inks, m) => thing(t, inks, *m, s.out, &mut nums, &mut ids, &mut o),
                    Shown::Look(m, r) => image([r.w, 0.0, 0.0, -r.h, r.x, r.y + r.h], (r.x, r.y, r.x + r.w, r.y + r.h), 1.0, nums.media[*m], &mut ids, &mut o),
                    Shown::Words(t, r) => words(t, *r, nums.blank, &mut ids, &mut o),
                }
            }
            let content = if o.is_empty() { String::new() } else { format!("<ofd:Content><ofd:Layer ID=\"{layer}\" Type=\"Body\">\n{o}</ofd:Layer></ofd:Content>") };
            let page = format!("{head}<ofd:Page xmlns:ofd=\"{SPACE}\"><ofd:Area><ofd:PhysicalBox>0 0 {} {}</ofd:PhysicalBox></ofd:Area>{content}</ofd:Page>", n(s.size.0), n(s.size.1));
            put(&format!("Doc_0/Pages/Page_{i}/Content.xml"), page.as_bytes())?;
            let _ = writeln!(pages, "<ofd:Page ID=\"{id}\" BaseLoc=\"Pages/Page_{i}/Content.xml\"/>");
            numbers.push(id);
        }

        let mut res = String::new();
        let part = |tag: &str, list: String| if list.is_empty() { list } else { format!("<ofd:{tag}>\n{list}</ofd:{tag}>") };
        let pens = nums.pens.iter().map(|(look, id)| format!("<ofd:DrawParam ID=\"{id}\"{look}/>\n")).collect();
        for (file, list) in [("PublicRes", part("DrawParams", pens) + &part("Fonts", fonts)), ("DocumentRes", part("MultiMedias", pictures))] {
            if !list.is_empty() {
                put(&format!("Doc_0/{file}.xml"), format!("{head}<ofd:Res xmlns:ofd=\"{SPACE}\" BaseLoc=\"Res\">{list}</ofd:Res>").as_bytes())?;
                res += &format!("<ofd:{file}>{file}.xml</ofd:{file}>");
            }
        }
        let size = self.done.values().next().context("There are no pages.")?.size;
        let marks: String = self.marks.iter().map(|b| mark(b, &numbers)).collect();
        let marks = if marks.is_empty() { marks } else { format!("<ofd:Outlines>{marks}</ofd:Outlines>") };
        let doc = format!(
            "{head}<ofd:Document xmlns:ofd=\"{SPACE}\"><ofd:CommonData><ofd:MaxUnitID>{}</ofd:MaxUnitID><ofd:PageArea><ofd:PhysicalBox>0 0 {} {}</ofd:PhysicalBox></ofd:PageArea>{res}</ofd:CommonData><ofd:Pages>\n{pages}</ofd:Pages>{marks}</ofd:Document>",
            ids.0,
            n(size.0),
            n(size.1)
        );
        put("Doc_0/Document.xml", doc.as_bytes())?;

        let about = self.f.trailer.get(b"Info").ok().and_then(|i| self.f.dereference(i).ok()?.1.as_dict().ok()).cloned().unwrap_or_default();
        let told = |k: &str| Some(string(&self.f, &about, k)).filter(|t| !t.trim().is_empty());
        let mut id = [0u8; 16];
        getrandom::fill(&mut id).map_err(|e| anyhow::anyhow!("{e}"))?;
        let mut info = format!("<ofd:DocID>{}</ofd:DocID><ofd:Title>{}</ofd:Title>", id.iter().map(|b| format!("{b:02x}")).collect::<String>(), xml(&told("Title").unwrap_or_else(|| title.into())));
        for (k, tag) in [("Author", "Author"), ("Subject", "Subject")] {
            told(k).iter().for_each(|t| info += &format!("<ofd:{tag}>{}</ofd:{tag}>", xml(t)));
        }
        let day = |t: &str| {
            let d: String = t.trim_start_matches("D:").chars().take(8).collect();
            (d.len() == 8 && d.bytes().all(|b| b.is_ascii_digit())).then(|| format!("{}-{}-{}", &d[..4], &d[4..6], &d[6..]))
        };
        let today = day(&now()).unwrap_or_default();
        info += &format!("<ofd:CreationDate>{}</ofd:CreationDate><ofd:ModDate>{today}</ofd:ModDate>", told("CreationDate").and_then(|t| day(&t)).unwrap_or(today.clone()));
        if let Some(k) = told("Keywords") {
            let list: String = k.split([',', ';']).map(str::trim).filter(|k| !k.is_empty()).map(|k| format!("<ofd:Keyword>{}</ofd:Keyword>", xml(k))).collect();
            info += &format!("<ofd:Keywords>{list}</ofd:Keywords>");
        }
        info += "<ofd:Creator>Quillfold</ofd:Creator>";
        put("OFD.xml", format!("{head}<ofd:OFD xmlns:ofd=\"{SPACE}\" Version=\"1.0\" DocType=\"OFD\"><ofd:DocBody><ofd:DocInfo>{info}</ofd:DocInfo><ofd:DocRoot>Doc_0/Document.xml</ofd:DocRoot></ofd:DocBody></ofd:OFD>").as_bytes())?;
        Ok(zip.finish()?.into_inner())
    }
}
/// A bookmark with those below it.
fn mark(b: &Bookmark, pages: &[u32]) -> String {
    let kids: String = b.kids.iter().map(|k| mark(k, pages)).collect();
    let to = match (&b.url, b.page.and_then(|p| pages.get(p))) {
        (Some(u), _) => format!("<ofd:URI URI=\"{}\"/>", xml(u)),
        (_, Some(p)) => format!("<ofd:Goto><ofd:Dest Type=\"Fit\" PageID=\"{p}\"/></ofd:Goto>"),
        _ => String::new(),
    };
    let act = if to.is_empty() { to } else { format!("<ofd:Actions><ofd:Action Event=\"CLICK\">{to}</ofd:Action></ofd:Actions>") };
    let open = if b.open { "" } else { " Expanded=\"false\"" };
    format!("<ofd:OutlineElem Title=\"{}\" Count=\"{}\"{open}>{act}{kids}</ofd:OutlineElem>", xml(&b.title), b.kids.len())
}

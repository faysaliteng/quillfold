//! Makes files smaller: large pictures are stored coarser, equal objects once, and everything is packed tightly.
use crate::surgery::sub;
use crate::thin::{thin, untouch, Thinned};
use crate::walk::{images, is_image, shown_sizes};
use crate::{file::*, lock, Doc, Raw, RESTRICTED};
use anyhow::{anyhow, bail, Context, Result};
use image::{imageops, DynamicImage, ExtendedColorType, GrayImage, ImageFormat, RgbImage};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use serde::{Deserialize, Serialize};
use std::collections::hash_map::DefaultHasher;
use std::collections::{HashMap, HashSet};
use std::hash::{Hash, Hasher};
use std::io::{Read, Write};
use std::rc::Rc;
use std::time::{Duration, Instant};

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    /// Pictures stay exactly as they are.
    Lossless,
    /// Sharp on paper: 220 dots per inch.
    Print,
    /// 150 dots per inch.
    Screen,
    /// 100 dots per inch, and visibly simpler.
    Email,
}
/// How finely pictures are kept: dots per inch, and the quality of JPEGs.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq)]
pub struct Fine {
    pub dpi: f32,
    pub quality: u8,
}
/// The limits for each kind of picture. A kind without limits stays exactly as it is.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
pub struct Limits {
    pub color: Option<Fine>,
    pub gray: Option<Fine>,
}
impl From<Level> for Limits {
    fn from(l: Level) -> Limits {
        let (dpi, quality) = match l {
            Level::Lossless => return Limits::default(),
            Level::Print => (220.0, 85),
            Level::Screen => (150.0, 74),
            Level::Email => (100.0, 58),
        };
        Limits { color: Some(Fine { dpi, quality }), gray: Some(Fine { dpi, quality }) }
    }
}

#[derive(Serialize, Debug, Clone)]
pub struct Shrunk {
    /// Bytes of the file before and after. If it did not get smaller, nothing was changed.
    pub before: usize,
    pub after: usize,
    /// How many pictures are stored in another way now.
    pub pictures: usize,
    /// How many fonts have only the letters now that the document shows.
    pub fonts: usize,
}

/// Work in progress. It happens on a copy, so stopping halfway leaves the document alone.
pub(crate) struct Job {
    rev: u64,
    limits: Limits,
    f: Document,
    todo: Vec<ObjectId>,
    at: usize,
    pictures: HashSet<ObjectId>,
    shown: HashMap<ObjectId, (f32, f32)>,
    changed: usize,
    fonts: Vec<Thinned>,
    look: Option<Look>,
}
/// The pages are drawn as they were and with thinned fonts. Only what looks the same stays.
struct Look {
    pages: Vec<ObjectId>,
    at: usize,
    raw: Raw,
}

impl Doc {
    /// Prepares the work. Returns how many steps it has.
    pub fn shrink_start(&mut self, how: impl Into<Limits>) -> Result<usize> {
        self.shrink_with(how, false)
    }
    /// The same, and `fonts` leaves out the letters of fonts that the document does not show.
    pub fn shrink_with(&mut self, how: impl Into<Limits>, fonts: bool) -> Result<usize> {
        let limits = how.into();
        if [limits.color, limits.gray].iter().flatten().any(|f| !(20.0..=2400.0).contains(&f.dpi) || !(10..=100).contains(&f.quality)) {
            bail!("Choose from 20 to 2400 dots per inch, and a quality from 10 to 100.");
        }
        if self.rights & lock::MODIFY == 0 {
            bail!(RESTRICTED);
        }
        let mut f = self.parsed()?;
        // First, so that a picture that is stored twice is made coarser once, for the larger of its places.
        merge_doubles(&mut f);
        let pages = flat_pages(&mut f, self.page_count())?;
        let mut shown = HashMap::new();
        if limits != Limits::default() {
            pages.iter().for_each(|&p| shown_sizes(&f, p, &mut shown));
        }
        let pictures: HashSet<ObjectId> = images(&f, &pages).into_iter().map(|i| i.0).collect();
        for &p in &pages {
            // Viewers draw the small pictures of the pages themselves.
            f.get_dictionary_mut(p)?.remove(b"Thumb");
        }
        f.prune_objects();
        let fonts = if fonts { thin(&mut f, &pages) } else { vec![] };
        let look = if fonts.is_empty() { None } else { Some(Look { raw: self.raw_of(&f)?, pages, at: 0 }) };
        let todo: Vec<ObjectId> = f.objects.iter().filter(|(_, o)| matches!(o, Object::Stream(_))).map(|(&id, _)| id).collect();
        let n = todo.len() + look.as_ref().map_or(0, |l| l.pages.len());
        self.job = Some(Job { rev: self.rev, limits, f, todo, at: 0, pictures, shown, changed: 0, fonts, look });
        Ok(n)
    }
    /// Works for a moment. Returns how many steps are done.
    pub fn shrink_step(&mut self) -> Result<usize> {
        let mut j = self.job.take().context("This has been stopped.")?;
        let r = self.shrink_more(&mut j);
        self.job = Some(j);
        r
    }
    fn raw_of(&self, f: &Document) -> Result<Raw> {
        Raw::load(self.p, Rc::new(save(&mut f.clone())?), None)
    }
    fn shrink_more(&mut self, j: &mut Job) -> Result<usize> {
        let start = Instant::now();
        if j.rev != self.rev {
            bail!("The document has changed in the meantime. Start again.");
        }
        let mut before = 0;
        if let Some(l) = &mut j.look {
            while l.at < l.pages.len() && start.elapsed() < Duration::from_millis(200) {
                let (w, h) = self.geo(l.at)?.size();
                let scale = (1600.0 / w.max(h)).min(3.0);
                let old = self.render(l.at, scale, None)?;
                std::mem::swap(&mut self.raw, &mut l.raw);
                let new = self.render(l.at, scale, None);
                std::mem::swap(&mut self.raw, &mut l.raw);
                if new.is_ok_and(|n| n == old) {
                    l.at += 1;
                    continue;
                }
                // The fonts of this page go back, or all of them, and the page is looked at again.
                if !untouch(&mut j.f, l.pages[l.at], &mut j.fonts) {
                    if j.fonts.is_empty() {
                        l.at += 1;
                        continue;
                    }
                    std::mem::take(&mut j.fonts).into_iter().for_each(|t| t.put_back(&mut j.f));
                }
                l.raw = self.raw_of(&j.f)?;
            }
            before = l.at;
            if l.at < l.pages.len() {
                return Ok(before);
            }
        }
        while j.at < j.todo.len() && start.elapsed() < Duration::from_millis(200) {
            let id = j.todo[j.at];
            j.at += 1;
            if j.limits != Limits::default() && j.pictures.contains(&id) {
                j.changed += coarser(&mut j.f, id, j.shown.get(&id).copied(), j.limits) as usize;
            }
            if let Ok(Object::Stream(s)) = j.f.get_object_mut(id) {
                tighter(s);
            }
        }
        Ok(before + j.at)
    }
    /// Forgets the work.
    pub fn shrink_stop(&mut self) {
        self.job = None;
    }
    pub fn shrink_end(&mut self) -> Result<Shrunk> {
        let mut j = self.job.take().filter(|j| j.at == j.todo.len() && j.look.as_ref().is_none_or(|l| l.at == l.pages.len()) && j.rev == self.rev).context("The document has changed in the meantime. Start again.")?;
        let on_disk = self.path.as_ref().filter(|_| !self.dirty()).and_then(|p| std::fs::metadata(p).ok()).map(|m| m.len() as usize);
        let before = match on_disk {
            Some(n) => n,
            None => self.to_bytes()?.len(),
        };
        merge_doubles(&mut j.f);
        j.f.prune_objects();
        let was = self.packed;
        let mut after = before;
        let r = self.change("Make file smaller", lock::MODIFY, |d| {
            let n = d.page_count();
            let bytes = save(&mut j.f)?;
            d.reload(bytes)?;
            d.raw.clean = true;
            if d.page_count() != n {
                bail!("This file is built in a way that could not be made smaller safely, so nothing was changed.");
            }
            d.packed = true;
            after = d.to_bytes()?.len();
            // Not worth a change to the file.
            if after as f64 > before as f64 * 0.995 { Err(anyhow!(LARGER)) } else { Ok(()) }
        });
        match r {
            Ok(()) => Ok(Shrunk { before, after, pictures: j.changed, fonts: j.fonts.len() }),
            Err(e) => {
                self.packed = was;
                if e.to_string() == LARGER { Ok(Shrunk { before, after: before, pictures: 0, fonts: 0 }) } else { Err(e) }
            }
        }
    }
}
const LARGER: &str = "not smaller";

/// Samples of a picture: width, height, 1 or 3 values of a byte for each point.
struct Raster {
    w: u32,
    h: u32,
    n: usize,
    data: Vec<u8>,
}

fn number(f: &Document, x: &Dictionary, key: &str) -> Option<i64> {
    get(f, x, key)?.as_i64().ok()
}
fn filters(f: &Document, x: &Dictionary) -> Vec<Vec<u8>> {
    match get(f, x, "Filter") {
        Some(Object::Name(n)) => vec![n.clone()],
        Some(Object::Array(a)) => a.iter().filter_map(|o| Some(f.dereference(o).ok()?.1.as_name().ok()?.to_vec())).collect(),
        _ => vec![],
    }
}
/// How many values each point has, for colours that can be averaged. None for palettes, inks and print colours.
fn channels(f: &Document, x: &Dictionary) -> Option<usize> {
    let of = |n: &[u8]| match n {
        b"DeviceRGB" | b"CalRGB" | b"RGB" => Some(3),
        b"DeviceGray" | b"CalGray" | b"G" => Some(1),
        _ => None,
    };
    match get(f, x, "ColorSpace")? {
        Object::Name(n) => of(n),
        Object::Array(a) => {
            let kind = f.dereference(a.first()?).ok()?.1.as_name().ok()?;
            if kind == b"ICCBased" {
                let s = f.dereference(a.get(1)?).ok()?.1.as_stream().ok()?;
                return number(f, &s.dict, "N").filter(|n| [1, 3].contains(n)).map(|n| n as usize);
            }
            of(kind)
        }
        _ => None,
    }
}
fn raster(f: &Document, s: &Stream) -> Option<Raster> {
    let x = &s.dict;
    let (w, h) = (u32::try_from(number(f, x, "Width")?).ok()?, u32::try_from(number(f, x, "Height")?).ok()?);
    if w == 0 || h == 0 || w as u64 * h as u64 > 200_000_000 || number(f, x, "BitsPerComponent") != Some(8) {
        return None;
    }
    let n = channels(f, x)?;
    let data = match filters(f, x).as_slice() {
        [k] if k == b"DCTDecode" || k == b"DCT" => {
            if x.has(b"DecodeParms") {
                return None;
            }
            match image::load_from_memory_with_format(&s.content, ImageFormat::Jpeg).ok()? {
                DynamicImage::ImageLuma8(i) if n == 1 && i.dimensions() == (w, h) => i.into_raw(),
                DynamicImage::ImageRgb8(i) if n == 3 && i.dimensions() == (w, h) => i.into_raw(),
                _ => return None,
            }
        }
        v if v.iter().all(|k| matches!(k.as_slice(), b"FlateDecode" | b"Fl" | b"LZWDecode" | b"LZW" | b"ASCII85Decode" | b"A85" | b"RunLengthDecode" | b"RL")) => {
            let mut d = s.get_plain_content().ok()?;
            let want = w as usize * h as usize * n;
            // Some programs write a line break after the data.
            if d.len() < want || d.len() > want + 2 {
                return None;
            }
            d.truncate(want);
            d
        }
        _ => return None,
    };
    Some(Raster { w, h, n, data })
}
fn scaled(r: &Raster, w: u32, h: u32) -> Option<Raster> {
    let kind = imageops::FilterType::CatmullRom;
    let data = match r.n {
        1 => imageops::resize(&GrayImage::from_raw(r.w, r.h, r.data.clone())?, w, h, kind).into_raw(),
        _ => imageops::resize(&RgbImage::from_raw(r.w, r.h, r.data.clone())?, w, h, kind).into_raw(),
    };
    Some(Raster { w, h, n: r.n, data })
}
fn jpeg(r: &Raster, quality: u8) -> Option<Vec<u8>> {
    let mut out = vec![];
    let kind = if r.n == 1 { ExtendedColorType::L8 } else { ExtendedColorType::Rgb8 };
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode(&r.data, r.w, r.h, kind).ok()?;
    // Makes sure that it shows the same picture.
    let back = match (image::load_from_memory_with_format(&out, ImageFormat::Jpeg).ok()?, r.n) {
        (DynamicImage::ImageLuma8(i), 1) => i.into_raw(),
        (DynamicImage::ImageRgb8(i), 3) => i.into_raw(),
        _ => return None,
    };
    let off: u64 = back.iter().zip(&r.data).map(|(a, b)| a.abs_diff(*b) as u64).sum();
    (back.len() == r.data.len() && off < 14 * back.len() as u64).then_some(out)
}
fn deflate(raw: &[u8]) -> Vec<u8> {
    let mut e = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::best());
    // Writing into memory cannot fail.
    let _ = e.write_all(raw);
    e.finish().unwrap_or_default()
}
fn put(x: &mut Dictionary, r: &Raster, jpeg: bool) {
    x.set("Width", r.w as i64);
    x.set("Height", r.h as i64);
    x.set("Filter", if jpeg { "DCTDecode" } else { "FlateDecode" });
    x.remove(b"DecodeParms");
}

/// Stores a picture with fewer points if it has more than `dpi` where it is shown largest, and as a JPEG if that
/// takes much less room. Returns whether it was changed.
fn coarser(f: &mut Document, id: ObjectId, shown: Option<(f32, f32)>, limits: Limits) -> bool {
    let Ok(s) = f.get_object(id).and_then(Object::as_stream).cloned() else { return false };
    // Colours that stand for "nothing", and edges that are mixed with a colour, only work point by point.
    let mask = s.dict.get(b"SMask").and_then(Object::as_reference).ok();
    let matte = mask.is_some_and(|m| f.get_object(m).and_then(Object::as_stream).is_ok_and(|m| m.dict.has(b"Matte")));
    if matte || matches!(get(f, &s.dict, "Mask"), Some(Object::Array(_))) || s.dict.has(b"SMaskInData") {
        return false;
    }
    let Some(Fine { dpi, quality }) = channels(f, &s.dict).and_then(|n| if n == 1 { limits.gray } else { limits.color }) else { return false };
    let Some(r) = raster(f, &s) else { return false };
    if r.w.min(r.h) < 32 {
        return false;
    }
    // Without a known size, for example in patterns, the points stay.
    let k = shown.filter(|(w, h)| *w > 0.5 && *h > 0.5).map_or(1.0, |(w, h)| (w * dpi / 72.0 / r.w as f32).max(h * dpi / 72.0 / r.h as f32));
    // A little too many are not worth the loss.
    let small = if k < 0.8 { scaled(&r, ((r.w as f32 * k).ceil() as u32).max(16), ((r.h as f32 * k).ceil() as u32).max(16)) } else { None };
    let now = small.as_ref().unwrap_or(&r);
    let plain = deflate(&now.data);
    let photo = jpeg(now, quality).filter(|j| (j.len() as f32) < plain.len() as f32 * 0.7);
    let (data, is_jpeg) = match photo {
        Some(j) => (j, true),
        None => (plain, false),
    };
    // Storing a JPEG once more costs quality, so it has to pay.
    let limit = if small.is_some() { 0.95 } else { 0.8 };
    if data.len() as f32 > s.content.len() as f32 * limit {
        return false;
    }
    let mut dict = s.dict;
    put(&mut dict, now, is_jpeg);
    f.set_object(id, Stream::new(dict, data));
    if let (Some(m), true) = (mask, small.is_some()) {
        if let Some(r) = f.get_object(m).and_then(Object::as_stream).ok().and_then(|s| raster(f, s)).filter(|r| r.n == 1 && r.w.min(r.h) >= 32) {
            let small = scaled(&r, ((r.w as f32 * k).ceil() as u32).max(16), ((r.h as f32 * k).ceil() as u32).max(16));
            if let (Some(small), Ok(Object::Stream(s))) = (small, f.get_object_mut(m)) {
                let data = deflate(&small.data);
                if data.len() < s.content.len() {
                    put(&mut s.dict, &small, false);
                    *s = Stream::new(s.dict.clone(), data);
                }
            }
        }
    }
    true
}

/// Packs a stream as tightly as possible, without changing what is in it.
fn tighter(s: &mut Stream) {
    if s.dict.has_type(b"XRef") || s.dict.has_type(b"ObjStm") {
        return;
    }
    match s.dict.get(b"Filter").ok() {
        None if !s.dict.has(b"F") => {
            let new = deflate(&s.content);
            if new.len() + 25 < s.content.len() {
                s.dict.remove(b"DecodeParms");
                s.dict.set("Filter", "FlateDecode");
                s.set_content(new);
            }
        }
        Some(Object::Name(n)) if n == b"FlateDecode" => {
            let mut raw = vec![];
            // Only if all of it can be read, or a damaged stream would lose its end.
            if flate2::read::ZlibDecoder::new(&s.content[..]).take(1 << 30).read_to_end(&mut raw).is_ok_and(|n| n < 1 << 30) {
                let new = deflate(&raw);
                if new.len() < s.content.len() {
                    s.set_content(new);
                }
            }
        }
        _ => {}
    }
}

/// What tells one object from another, in a fixed order.
fn feed(o: &Object, to: &mut Vec<u8>) {
    match o {
        Object::Array(a) => {
            to.push(b'[');
            a.iter().for_each(|o| feed(o, to));
            to.push(b']');
        }
        Object::Dictionary(x) => {
            let mut keys: Vec<_> = x.iter().collect();
            keys.sort_by(|a, b| a.0.cmp(b.0));
            to.push(b'<');
            for (k, v) in keys {
                to.push(b'/');
                to.extend(k);
                feed(v, to);
            }
            to.push(b'>');
        }
        Object::Stream(s) => {
            feed(&Object::Dictionary(s.dict.clone()), to);
            to.extend(&s.content);
        }
        o => to.extend(format!("{o:?} ").bytes()),
    }
}

/// Keeps only one of objects that are equal: pictures, fonts, colours and so on, but nothing that stands for itself.
pub(crate) fn merge_doubles(f: &mut Document) {
    const KEYS: [&str; 15] = ["FontFile", "FontFile2", "FontFile3", "ToUnicode", "CIDToGIDMap", "CIDSet", "FontDescriptor", "DescendantFonts", "Encoding", "W", "Widths", "ColorSpace", "SMask", "Mask", "Contents"];
    const LISTS: [&str; 6] = ["XObject", "Font", "ExtGState", "ColorSpace", "Pattern", "Shading"];
    const SPACES: [&[u8]; 4] = [b"ICCBased", b"Indexed", b"Separation", b"DeviceN"];
    fn visit(f: &Document, o: &Object, fine: &mut Ids, never: &mut Ids) {
        let refs = |o: &Object, to: &mut Ids| match o {
            Object::Reference(r) => drop(to.insert(*r)),
            Object::Array(a) => to.extend(a.iter().filter_map(|o| o.as_reference().ok())),
            _ => {}
        };
        let x = match o {
            Object::Dictionary(x) => x,
            Object::Stream(s) => &s.dict,
            Object::Array(a) => {
                if a.first().and_then(|n| n.as_name().ok()).is_some_and(|n| SPACES.contains(&n)) {
                    refs(o, fine);
                }
                return a.iter().for_each(|o| visit(f, o, fine, never));
            }
            _ => return,
        };
        for k in KEYS {
            if let Ok(v) = x.get(k.as_bytes()) {
                refs(v, fine);
            }
        }
        for k in LISTS {
            sub(f, x, k.as_bytes()).iter().for_each(|(_, v)| refs(v, fine));
        }
        if let Some(ap) = dict(f, x, "AP") {
            // The pictures of form fields are written over when the field is filled in.
            for (_, v) in ap.iter() {
                refs(v, never);
                if let Ok((_, Object::Dictionary(states))) = f.dereference(v) {
                    states.iter().for_each(|(_, v)| refs(v, never));
                }
            }
        }
        x.iter().for_each(|(_, o)| visit(f, o, fine, never));
    }
    let (mut fine, mut never) = (Ids::new(), Ids::new());
    f.objects.values().for_each(|o| visit(f, o, &mut fine, &mut never));
    // Objects that differ only in what they refer to become equal once that is merged.
    for _ in 0..8 {
        let mut first: HashMap<(u64, usize), Vec<ObjectId>> = HashMap::new();
        let mut same: HashMap<ObjectId, ObjectId> = HashMap::new();
        for (&id, o) in &f.objects {
            let tagged = |x: &Dictionary| x.has(b"StructParent") || x.has(b"StructParents") || x.has_type(b"Page");
            let own = match o {
                Object::Dictionary(x) => tagged(x),
                Object::Stream(s) => tagged(&s.dict),
                Object::Array(_) => false,
                _ => true,
            };
            if own || !fine.contains(&id) || never.contains(&id) {
                continue;
            }
            let mut b = vec![];
            feed(o, &mut b);
            let mut h = DefaultHasher::new();
            b.hash(&mut h);
            let like = first.entry((h.finish(), b.len())).or_default();
            let twin = like.iter().find(|t| {
                let mut c = vec![];
                feed(&f.objects[*t], &mut c);
                c == b
            });
            match twin {
                Some(&t) => drop(same.insert(id, t)),
                None => like.push(id),
            }
        }
        if same.is_empty() {
            break;
        }
        fn turn(o: &mut Object, same: &HashMap<ObjectId, ObjectId>) {
            match o {
                Object::Reference(r) => *r = *same.get(r).unwrap_or(r),
                Object::Array(a) => a.iter_mut().for_each(|o| turn(o, same)),
                Object::Dictionary(x) => x.iter_mut().for_each(|(_, o)| turn(o, same)),
                Object::Stream(s) => s.dict.iter_mut().for_each(|(_, o)| turn(o, same)),
                _ => {}
            }
        }
        f.objects.values_mut().for_each(|o| turn(o, &same));
        for id in same.keys() {
            f.objects.remove(id);
        }
    }
}

/// Used by the list of pictures.
pub(crate) fn plain_jpeg(f: &Document, s: &Stream) -> bool {
    is_image(s) && matches!(filters(f, &s.dict).as_slice(), [k] if k == b"DCTDecode") && channels(f, &s.dict).is_some() && !["SMask", "Mask", "Decode", "DecodeParms"].iter().any(|k| s.dict.has(k.as_bytes()))
}

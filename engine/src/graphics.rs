//! Finds pictures and drawings in a page's own data, and changes them there.
//! Everything else on the page keeps its bytes, as in `surgery`.
use crate::cut::{self, Font, Pen, Style};
use crate::file::Marks;
use crate::surgery::{self, dict, floats, invert, mul, num, page_bytes, resources, scan, sub, Mat};
use anyhow::{anyhow, bail, Context, Result};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::ops::Range;

/// Left, bottom, right, top on the page.
pub(crate) type Area = (f32, f32, f32, f32);

#[derive(Clone, Copy)]
pub(crate) struct Item {
    pub image: bool,
    /// From the picture's unit square, or the drawing's own coordinates, to the page.
    pub ctm: Mat,
    /// The part that can be seen. Empty if left > right.
    pub seen: Area,
    pub full: Area,
}

/// Areas that everything has to be taken out of, and what that led to.
pub(crate) struct Cut<'a> {
    pub boxes: &'a [Area],
    /// The width of a letter in a font that every reader has.
    pub standard: &'a dyn Fn(&str, u8) -> Option<f32>,
    /// Where the page may look different afterwards.
    pub touched: Vec<Area>,
    /// The marked pieces of content that lost something, and the copies that a page now uses of some forms.
    pub marks: Marks,
    pub moved: HashMap<(ObjectId, ObjectId), ObjectId>,
}

pub(crate) enum Change {
    Keep,
    Drop,
    /// Transform on the page.
    Move(Mat),
    /// Another picture in the same place: width, height, RGBA.
    Picture(u32, u32, Vec<u8>),
}

pub(crate) fn meet(a: Area, b: Area) -> Area {
    (a.0.max(b.0), a.1.max(b.1), a.2.min(b.2), a.3.min(b.3))
}
pub(crate) fn overlap(a: Area, b: Area) -> bool {
    a.0 < b.2 && a.2 > b.0 && a.1 < b.3 && a.3 > b.1
}
pub(crate) fn within(a: Area, b: Area) -> bool {
    a.0 >= b.0 && a.1 >= b.1 && a.2 <= b.2 && a.3 <= b.3
}
const NOWHERE: Area = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
fn join(a: Area, b: Area) -> Area {
    (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
}
fn hull(m: Mat, points: &[(f32, f32)]) -> Area {
    points.iter().fold(NOWHERE, |r, &(x, y)| {
        let (u, v) = (x * m[0] + y * m[2] + m[4], x * m[1] + y * m[3] + m[5]);
        join(r, (u, v, u, v))
    })
}
fn corners(l: f32, b: f32, r: f32, t: f32) -> [(f32, f32); 4] {
    [(l, b), (r, b), (r, t), (l, t)]
}

#[derive(Clone)]
struct Level {
    ctm: Mat,
    clip: Area,
    width: f32,
    /// What was set on this level, so that it can be set again.
    log: Vec<u8>,
    text: Style,
}

struct Walk<'a, 'c> {
    d: &'a mut Document,
    decide: &'a mut dyn FnMut(&Item) -> Result<Change>,
    names: usize,
    /// Treats a group with a single object as that object, so that it can move with its group.
    whole: bool,
    cut: Option<Cut<'c>>,
    page: ObjectId,
}

impl Walk<'_, '_> {
    /// The only thing that a form draws, if there is only one.
    fn single(&mut self, s: &[u8], res: &Dictionary, base: Mat, clip: Area, depth: usize) -> Option<Item> {
        if scan(s).iter().any(|o| o.name == b"BT" || o.name == b"sh") {
            return None;
        }
        let mut all = vec![];
        let mut decide = |i: &Item| {
            all.push(*i);
            Ok(Change::Keep)
        };
        Walk { d: &mut *self.d, decide: &mut decide, names: 0, whole: true, cut: None, page: self.page }.stream(s, &mut res.clone(), base, clip, depth, self.page).ok()?;
        if all.len() == 1 { all.pop() } else { None }
    }
    fn add(&mut self, x: &mut Dictionary, id: ObjectId) -> String {
        loop {
            self.names += 1;
            let n = format!("PkPic{}", self.names);
            if !x.has(n.as_bytes()) {
                x.set(n.clone(), id);
                return n;
            }
        }
    }

    /// Returns the new content, or nothing if it stays as it was.
    fn stream(&mut self, s: &[u8], res: &mut Dictionary, base: Mat, clip: Area, depth: usize, owner: ObjectId) -> Result<Option<Vec<u8>>> {
        let ops = scan(s);
        let mut x = sub(self.d, res, b"XObject");
        let props = sub(self.d, res, b"Properties");
        let mut out: Vec<u8> = Vec::with_capacity(s.len() + 64);
        let (mut copied, mut changed) = (0, false);
        let mut levels = vec![Level { ctm: base, clip, width: 1.0, log: vec![], text: Style::default() }];
        let mut pen = Pen::default();
        let fonts = sub(self.d, res, b"Font");
        let mut known: HashMap<Vec<u8>, Option<Font>> = HashMap::new();
        // The numbers of the marked pieces that are open.
        let mut numbers: Vec<Option<i64>> = vec![];
        let mut labels: Vec<Option<Range<usize>>> = vec![];
        let mut inline = None;
        // The path that is being built: where it starts, its shapes with their bytes and points, and whether it will clip.
        let mut start = 0;
        let mut shapes: Vec<(Range<usize>, Vec<(f32, f32)>)> = vec![];
        let mut clips: Option<&[u8]> = None;

        for op in &ops {
            let name = op.name.as_slice();
            let top = levels.last_mut().unwrap();
            let v = floats(s, op);
            let mut found: Option<(Item, Range<usize>)> = None;
            // Bytes that take the place of this operator, because something was taken out.
            let mut less: Option<(Range<usize>, Vec<u8>)> = None;
            pen.follow(&mut top.text, s, op);
            match name {
                b"q" => {
                    let l = Level { log: vec![], ..top.clone() };
                    levels.push(l);
                }
                b"Q" => {
                    if levels.len() > 1 {
                        levels.pop();
                    }
                }
                b"cm" | b"w" | b"J" | b"j" | b"M" | b"d" | b"ri" | b"i" | b"gs" | b"CS" | b"cs" | b"SC" | b"SCN" | b"sc" | b"scn" | b"G" | b"g" | b"RG" | b"rg" | b"K" | b"k" | b"Tc" | b"Tw" | b"Tz" | b"TL" | b"Tf" | b"Tr" | b"Ts" => {
                    top.log.extend(&s[op.all.clone()]);
                    top.log.push(b'\n');
                    if let (b"cm", Ok(m)) = (name, Mat::try_from(v.as_slice())) {
                        top.ctm = mul(m, top.ctm);
                    }
                    if let (b"w", Some(w)) = (name, v.first()) {
                        top.width = *w;
                    }
                }
                b"BMC" => {
                    labels.push(None);
                    numbers.push(None);
                }
                b"BDC" => {
                    let hidden = surgery::hides_text(self.d, &props, s, op);
                    numbers.push(surgery::mark_number(self.d, &props, s, op));
                    out.extend(&s[copied..op.all.end]);
                    copied = op.all.end;
                    labels.push(hidden.then(|| out.len() - op.all.len()..out.len()));
                }
                b"EMC" => {
                    labels.pop();
                    numbers.pop();
                }
                b"m" | b"re" | b"l" | b"c" | b"v" | b"y" | b"h" => {
                    if shapes.is_empty() {
                        start = op.all.start;
                    }
                    if matches!(name, b"m" | b"re") || shapes.is_empty() {
                        shapes.push((op.all.clone(), vec![]));
                    }
                    let last = shapes.last_mut().unwrap();
                    last.0.end = op.all.end;
                    match (name, v.as_slice()) {
                        (b"re", &[l, b, w, h]) => last.1.extend(corners(l, b, l + w, b + h)),
                        _ => last.1.extend(v.chunks_exact(2).map(|c| (c[0], c[1]))),
                    }
                }
                b"W" | b"W*" => clips = Some(if name == b"W" { b"W" } else { b"W*" }),
                b"f" | b"F" | b"f*" | b"S" | b"s" | b"B" | b"B*" | b"b" | b"b*" if !shapes.is_empty() => {
                    let stroke = !matches!(name, b"f" | b"F" | b"f*");
                    let m = top.ctm;
                    let e = if stroke { top.width * (m[0] * m[3] - m[1] * m[2]).abs().sqrt() / 2.0 } else { 0.0 };
                    let list: Vec<(Range<usize>, Area)> = shapes.iter().map(|q| (q.0.clone(), hull(m, &q.1))).map(|(r, a)| (r, (a.0 - e, a.1 - e, a.2 + e, a.3 + e))).collect();
                    let at = start..op.all.end;
                    if let Some(c) = &mut self.cut {
                        less = cut::path(s, &list, name, m, c.boxes, &mut c.touched).map(|new| (at, new));
                    } else {
                        let full = list.iter().map(|q| q.1).fold(NOWHERE, join);
                        found = Some((Item { image: false, ctm: m, seen: meet(full, top.clip), full }, at));
                    }
                }
                b"Tj" | b"TJ" | b"'" | b"\"" => {
                    if let Some(c) = &mut self.cut {
                        let f = known.entry(top.text.font.clone()).or_insert_with_key(|k| dict(self.d, fonts.get(k).ok()?).and_then(|f| Font::new(self.d, f, c.standard)));
                        less = pen.show(&mut top.text, f.as_ref(), s, op, top.ctm, c.boxes, &mut c.touched).map(|new| (op.all.clone(), new));
                    }
                }
                b"BI" => inline = Some(op.all.start),
                b"ID" => {
                    if let Some(from) = inline.take() {
                        let full = hull(top.ctm, &corners(0.0, 0.0, 1.0, 1.0));
                        found = Some((Item { image: true, ctm: top.ctm, seen: meet(full, top.clip), full }, from..op.all.end));
                    }
                }
                b"Do" => {
                    let Some(a) = op.args.last() else { continue };
                    let target = x.get(&s[a.start + 1..a.end]).ok().cloned();
                    let was = target.as_ref().and_then(|t| t.as_reference().ok()).unwrap_or(owner);
                    let Some(Object::Stream(o)) = target.and_then(|t| self.d.dereference(&t).ok().map(|t| t.1.clone())) else { continue };
                    match o.dict.get(b"Subtype").ok().and_then(|n| n.as_name().ok()) {
                        Some(b"Image") => {
                            let full = hull(top.ctm, &corners(0.0, 0.0, 1.0, 1.0));
                            found = Some((Item { image: true, ctm: top.ctm, seen: meet(full, top.clip), full }, op.all.clone()));
                        }
                        Some(b"Form") if depth < 12 => {
                            let list = |k: &[u8]| -> Vec<f32> { o.dict.get(k).ok().and_then(|m| self.d.dereference(m).ok()).and_then(|m| m.1.as_array().ok()).map(|a| a.iter().filter_map(|n| n.as_float().ok()).collect()).unwrap_or_default() };
                            let m = Mat::try_from(list(b"Matrix").as_slice()).map_or(top.ctm, |m| mul(m, top.ctm));
                            let edge = match list(b"BBox").as_slice() {
                                &[l, b, r, t] => meet(top.clip, hull(m, &corners(l, b, r, t))),
                                _ => top.clip,
                            };
                            let mut r = o.dict.get(b"Resources").ok().and_then(|r| dict(self.d, r)).cloned().unwrap_or_else(|| res.clone());
                            let inside = o.get_plain_content().unwrap_or_default();
                            if let Some(i) = if self.whole { self.single(&inside, &r, m, edge, depth + 1) } else { None } {
                                found = Some((i, op.all.clone()));
                            } else if let Some(data) = self.stream(&inside, &mut r, m, edge, depth + 1, was)? {
                                let id = surgery::copy_form(self.d, &o, data, r);
                                let n = self.add(&mut x, id);
                                if let Some(c) = &mut self.cut {
                                    c.moved.insert((self.page, was), id);
                                }
                                less = Some((op.all.clone(), format!("/{n} Do").into_bytes()));
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }

            // The path still has to clip what follows.
            let clip_on = |out: &mut Vec<u8>| {
                if let (false, Some(w)) = (matches!(name, b"Do" | b"ID"), clips) {
                    out.push(b' ');
                    out.extend(&s[start..shapes.last().map_or(start, |q| q.0.end)]);
                    out.push(b' ');
                    out.extend(w);
                    out.extend(b" n ");
                }
            };
            if let Some((at, new)) = less {
                out.extend(&s[copied..at.start]);
                copied = at.end;
                changed = true;
                if let Some(c) = &mut self.cut {
                    silence(&mut out, &mut labels);
                    c.marks.extend(numbers.iter().flatten().map(|n| (owner, *n)));
                }
                out.extend(new);
                clip_on(&mut out);
            }
            if let Some((item, at)) = found {
                let change = (self.decide)(&item)?;
                let acted = !matches!(change, Change::Keep);
                if acted {
                    // A label that starts inside the replaced bytes cannot exist, so everything up to here can be copied.
                    out.extend(&s[copied..at.start]);
                    copied = at.end;
                    changed = true;
                    if !matches!(change, Change::Move(_)) {
                        silence(&mut out, &mut labels);
                    }
                    if let Some(c) = &mut self.cut {
                        c.marks.extend(numbers.iter().flatten().map(|n| (owner, *n)));
                    }
                }
                match change {
                    Change::Keep | Change::Drop => {}
                    Change::Picture(w, h, rgba) => {
                        let id = picture(self.d, w, h, &rgba)?;
                        let n = self.add(&mut x, id);
                        out.extend(format!("/{n} Do").bytes());
                    }
                    Change::Move(t) => {
                        if clips.is_some() {
                            bail!("This drawing also limits what is shown around it, so it cannot be moved.");
                        }
                        // Leave every level, draw the object there with its old settings but in the new place,
                        // and then enter the levels again. So a clip made for the old place cannot hide it.
                        let floor = levels[0].ctm;
                        let inv = invert(floor).ok_or_else(|| anyhow!("This page uses a scale that cannot be edited."))?;
                        let m = mul(mul(floor, t), inv);
                        out.extend(b"\nQ".repeat(levels.len() - 1));
                        out.extend(format!("\nq {} cm\n", m.map(num).join(" ")).bytes());
                        levels[1..].iter().for_each(|l| out.extend(&l.log));
                        out.extend(&s[at]);
                        out.extend(b"\nQ\n");
                        for l in &levels[1..] {
                            out.extend(b"q\n");
                            out.extend(&l.log);
                        }
                        end_path(&mut shapes, &mut clips);
                        continue;
                    }
                }
                if acted {
                    clip_on(&mut out);
                }
            }
            if matches!(name, b"f" | b"F" | b"f*" | b"S" | b"s" | b"B" | b"B*" | b"b" | b"b*" | b"n") {
                if let Some(w) = clips {
                    let top = levels.last_mut().unwrap();
                    let area = shapes.iter().map(|q| hull(top.ctm, &q.1)).fold(NOWHERE, join);
                    top.clip = meet(top.clip, area);
                    if let Some(q) = shapes.last() {
                        top.log.extend(&s[start..q.0.end]);
                        top.log.push(b' ');
                        top.log.extend(w);
                        top.log.extend(b" n\n");
                    }
                }
                end_path(&mut shapes, &mut clips);
            }
        }
        if !changed {
            return Ok(None);
        }
        out.extend(&s[copied..]);
        if !x.is_empty() {
            res.set("XObject", x);
        }
        Ok(Some(out))
    }
}

/// Takes the hidden text out of the open labels. Written with the same length, so that other places stay valid.
fn silence(out: &mut [u8], labels: &mut [Option<Range<usize>>]) {
    for r in labels.iter_mut().filter_map(Option::take) {
        let n = r.len();
        out[r].copy_from_slice(format!("{:<n$}", "/Span BMC").as_bytes());
    }
}
fn end_path(shapes: &mut Vec<(Range<usize>, Vec<(f32, f32)>)>, clips: &mut Option<&[u8]>) {
    shapes.clear();
    *clips = None;
}

fn deflate(raw: &[u8]) -> Result<Vec<u8>> {
    let mut e = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::default());
    e.write_all(raw)?;
    Ok(e.finish()?)
}
/// Writes a picture into the file, with its transparency if it has any.
pub(crate) fn picture(d: &mut Document, w: u32, h: u32, rgba: &[u8]) -> Result<ObjectId> {
    let make = |d: &mut Document, space: &str, raw: Vec<u8>, mask: Option<ObjectId>| -> Result<ObjectId> {
        let mut k = dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => w as i64, "Height" => h as i64, "ColorSpace" => space, "BitsPerComponent" => 8, "Filter" => "FlateDecode" };
        if let Some(m) = mask {
            k.set("SMask", m);
        }
        Ok(d.add_object(Stream::new(k, deflate(&raw)?)))
    };
    let mask = if rgba.chunks_exact(4).all(|c| c[3] == 255) { None } else { Some(make(d, "DeviceGray", rgba.chunks_exact(4).map(|c| c[3]).collect(), None)?) };
    let rgb: Vec<u8> = rgba.chunks_exact(4).flat_map(|c| [c[0], c[1], c[2]]).collect();
    // Photos and scans would become many times larger without JPEG.
    if mask.is_none() && rgb.len() > 1_500_000 {
        let mut jpg = vec![];
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 92).encode(&rgb, w, h, image::ExtendedColorType::Rgb8)?;
        if jpg.len() < deflate(&rgb)?.len() {
            let k = dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => w as i64, "Height" => h as i64, "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8, "Filter" => "DCTDecode" };
            return Ok(d.add_object(Stream::new(k, jpg)));
        }
    }
    make(d, "DeviceRGB", rgb, mask)
}

fn page_id(d: &Document, page: usize) -> Result<ObjectId> {
    d.get_pages().get(&(page as u32 + 1)).copied().ok_or_else(|| anyhow!("Page {} was not found.", page + 1))
}
const ANYWHERE: Area = (-1e9, -1e9, 1e9, 1e9);
const SAME: Mat = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// Lists the pictures and drawings of a page in the order they are drawn.
pub(crate) fn items(pdf: &[u8], page: usize) -> Result<Vec<Item>> {
    let mut d = Document::load_mem(pdf).context("This document has a structure that cannot be read.")?;
    let id = page_id(&d, page)?;
    let (mut res, data) = (resources(&d, id), page_bytes(&d, id));
    let mut out = vec![];
    let mut decide = |i: &Item| {
        out.push(*i);
        Ok(Change::Keep)
    };
    Walk { d: &mut d, decide: &mut decide, names: 0, whole: true, cut: None, page: id }.stream(&data, &mut res, SAME, ANYWHERE, 0, id)?;
    Ok(out)
}

/// Asks what to do with each picture and drawing of a page, does it, and calls `finish` with the document and
/// the page's new content.
pub(crate) fn edit(pdf: &[u8], page: usize, cut: Option<Cut>, decide: &mut dyn FnMut(&Item) -> Result<Change>, finish: impl FnOnce(&mut Document, ObjectId, Vec<u8>, Option<Cut>) -> Result<Vec<u8>>) -> Result<Vec<u8>> {
    let mut d = Document::load_mem(pdf).context("This document has a structure that cannot be edited.")?;
    let id = page_id(&d, page)?;
    let (mut res, data) = (resources(&d, id), page_bytes(&d, id));
    let mut w = Walk { d: &mut d, decide, names: 0, whole: cut.is_none(), cut, page: id };
    let new = w.stream(&data, &mut res, SAME, ANYWHERE, 0, id)?.unwrap_or(data);
    let cut = w.cut.take();
    let new = finish(&mut d, id, new, cut)?;
    let mut s = Stream::new(Dictionary::new(), new);
    let _ = s.compress();
    let c = d.add_object(s);
    let pg = d.get_object_mut(id)?.as_dict_mut()?;
    pg.set("Contents", c);
    pg.set("Resources", res);
    let mut out = Vec::with_capacity(pdf.len() + 4096);
    d.save_to(&mut out).context("The edited page could not be written.")?;
    Ok(out)
}

/// Encloses content, so that what is added after it starts with fresh settings.
pub(crate) fn enclose(s: Vec<u8>) -> Vec<u8> {
    let (mut depth, mut low) = (0i32, 0i32);
    for op in scan(&s) {
        depth += match op.name.as_slice() {
            b"q" => 1,
            b"Q" => -1,
            _ => 0,
        };
        low = low.min(depth);
    }
    let open = (1 - low) as usize;
    let mut out = b"q\n".repeat(open);
    out.extend(s);
    out.extend(b"\nQ".repeat((open as i32 + depth) as usize));
    out.push(b'\n');
    out
}

/// Takes pictures and forms that no page draws any more out of the resource lists.
pub(crate) fn forget_unused(d: &mut Document) {
    /// The names that content uses for pictures and forms, and for labels.
    fn used(d: &Document, s: &[u8], x: &Dictionary, out: &mut [HashSet<Vec<u8>>; 2]) {
        for o in scan(s) {
            let Some(a) = o.args.last().filter(|a| s[a.start] == b'/') else { continue };
            let n = s[a.start + 1..a.end].to_vec();
            match o.name.as_slice() {
                b"BDC" | b"DP" => drop(out[1].insert(n)),
                b"Do" if !out[0].contains(&n) => {
                    // Forms without a list of their own use this one.
                    let form = x.get(&n).ok().and_then(|o| d.dereference(o).ok()).and_then(|o| o.1.as_stream().ok()).filter(|f| !f.dict.has(b"Resources"));
                    out[0].insert(n);
                    if let Some(f) = form {
                        used(d, &f.get_plain_content().unwrap_or_default(), x, out);
                    }
                }
                _ => {}
            }
        }
    }
    let keep = |d: &Document, mut r: Dictionary, s: &[u8]| {
        let mut u = [HashSet::new(), HashSet::new()];
        used(d, s, &sub(d, &r, b"XObject"), &mut u);
        for (key, u) in ["XObject", "Properties"].iter().zip(u) {
            if r.has(key.as_bytes()) {
                r.set(*key, sub(d, &r, key.as_bytes()).into_iter().filter(|(k, _)| u.contains(k)).collect::<Dictionary>());
            }
        }
        r
    };
    let mut new = vec![];
    for id in d.get_pages().into_values() {
        new.push((id, keep(d, resources(d, id), &page_bytes(d, id))));
    }
    for (id, o) in &d.objects {
        if let Object::Stream(s) = o {
            if s.dict.get(b"Subtype").is_ok_and(|n| n.as_name().is_ok_and(|n| n == b"Form")) {
                if let Some(r) = s.dict.get(b"Resources").ok().and_then(|r| dict(d, r)) {
                    new.push((*id, keep(d, r.clone(), &s.get_plain_content().unwrap_or_default())));
                }
            }
        }
    }
    for (id, r) in new {
        match d.objects.get_mut(&id) {
            Some(Object::Dictionary(p)) => p.set("Resources", r),
            Some(Object::Stream(s)) => s.dict.set("Resources", r),
            _ => {}
        }
    }
    for o in d.objects.values_mut() {
        if let Object::Dictionary(p) = o {
            if p.has_type(b"Pages") {
                p.remove(b"Resources");
            }
        }
    }
}

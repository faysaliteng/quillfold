//! Looks for things that go wrong at a print shop, and puts right those that can be put right.
use crate::drawn::{floats as numbers, reals};
use crate::file::*;
use crate::filecheck::Grade;
use crate::lock::MODIFY;
use crate::stamps::{content_parts, page_geo};
use crate::standard::inline_dict;
use crate::surgery::{floats, mul, num, page_bytes, resources, scan, sub, Mat};
use crate::usage::{lift_fonts, word, Kind};
use crate::walk::is_image;
use crate::{archive::uses, Doc, Geo, Rect};
use anyhow::{bail, Result};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashSet};

/// Where something was found.
#[derive(Serialize, Clone, Debug)]
pub struct Place {
    pub page: usize,
    pub rect: Option<Rect>,
    /// What is special here, for example how sharp this picture is.
    pub note: String,
}
#[derive(Serialize, Clone, Debug)]
pub struct PressRemark {
    pub grade: Grade,
    /// A short name of the rule: font, sharpness, rgb, hairline, transparency, ink, trim or bleed.
    pub rule: &'static str,
    pub text: String,
    pub places: Vec<Place>,
}
/// Lines that are thinner than this, in points, may break up or vanish in print.
pub const HAIR: f32 = 0.25;
/// Three millimetres, which most print shops want beyond the edge.
const BLEED: f32 = 8.5;
const ONE: Mat = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];

/// What a colour is made of.
#[derive(Clone, PartialEq)]
enum Ink {
    Screen,
    Spot(BTreeSet<String>),
    Other,
}
fn ink(d: &Document, o: &Object, res: &Dictionary, depth: usize) -> Ink {
    let Ok((_, o)) = d.dereference(o) else { return Ink::Other };
    let next = |a: &[Object]| a.get(1).map_or(Ink::Other, |o| ink(d, o, res, depth + 1));
    match o {
        _ if depth > 8 => Ink::Other,
        Object::Name(n) => match n.as_slice() {
            b"DeviceRGB" | b"RGB" | b"CalRGB" => Ink::Screen,
            b"DeviceGray" | b"G" | b"DeviceCMYK" | b"CMYK" | b"Pattern" => Ink::Other,
            n => sub(d, res, b"ColorSpace").get(n).map_or(Ink::Other, |o| ink(d, o, &Dictionary::new(), depth + 1)),
        },
        Object::Array(a) => match a.first().and_then(|k| d.dereference(k).ok()?.1.as_name().ok()) {
            Some(b"DeviceRGB" | b"CalRGB") => Ink::Screen,
            Some(b"ICCBased") => {
                let n = a.get(1).and_then(|s| get(d, &d.dereference(s).ok()?.1.as_stream().ok()?.dict, "N")?.as_i64().ok());
                if n == Some(3) { Ink::Screen } else { Ink::Other }
            }
            Some(b"Indexed" | b"I" | b"Pattern") => next(a),
            Some(b"Separation" | b"DeviceN") => {
                let names = match a.get(1).and_then(|n| d.dereference(n).ok()).map(|n| n.1) {
                    Some(Object::Name(n)) => vec![n.clone()],
                    Some(Object::Array(a)) => a.iter().filter_map(|n| n.as_name().ok()).map(<[u8]>::to_vec).collect(),
                    _ => vec![],
                };
                let own = |n: &Vec<u8>| !matches!(n.as_slice(), b"All" | b"None" | b"Cyan" | b"Magenta" | b"Yellow" | b"Black");
                let names: BTreeSet<String> = names.iter().filter(|n| own(n)).map(|n| String::from_utf8_lossy(n).into_owned()).collect();
                if names.is_empty() { Ink::Other } else { Ink::Spot(names) }
            }
            _ => Ink::Other,
        },
        _ => Ink::Other,
    }
}

type Area = (f32, f32, f32, f32);
fn grow(a: &mut Option<Area>, p: (f32, f32)) {
    *a = Some(a.map_or((p.0, p.1, p.0, p.1), |a| (a.0.min(p.0), a.1.min(p.1), a.2.max(p.0), a.3.max(p.1))));
}
fn at(m: Mat, x: f32, y: f32) -> (f32, f32) {
    (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
}
/// The area that a unit square covers, which is where a picture stands.
fn square(m: Mat) -> Area {
    let mut a = None;
    [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].iter().for_each(|p| grow(&mut a, at(m, p.0, p.1)));
    a.unwrap()
}

#[derive(Clone)]
struct State {
    m: Mat,
    width: f32,
    line: Ink,
    fill: Ink,
    text: i64,
}
/// A thin line: where its path begins and its drawing ends in the content, and how wide it has to be there.
struct Thin {
    /// The form that it is drawn in, or nothing for the page itself.
    form: Option<ObjectId>,
    from: usize,
    to: usize,
    was: f32,
    want: f32,
}
struct Walk<'a> {
    d: &'a Document,
    seen: HashSet<(ObjectId, [i32; 4])>,
    /// Pictures with their dots per inch.
    pictures: Vec<(f32, Area)>,
    rgb: Vec<Option<Area>>,
    spots: BTreeSet<String>,
    through: Vec<Option<Area>>,
    thin: Vec<(Thin, Option<Area>)>,
    hair: f32,
}
impl Walk<'_> {
    fn paint(&mut self, i: &Ink, area: Option<Area>) {
        match i {
            Ink::Screen => self.rgb.push(area),
            Ink::Spot(n) => self.spots.extend(n.iter().cloned()),
            Ink::Other => {}
        }
    }
    fn picture(&mut self, x: &Dictionary, st: &State, res: &Dictionary) {
        let of = |k: &str| get(self.d, x, k).and_then(|v| v.as_float().ok()).unwrap_or(0.0);
        let (w, h) = (st.m[0].hypot(st.m[1]) / 72.0, st.m[2].hypot(st.m[3]) / 72.0);
        let area = square(st.m);
        // Small signs do not matter, nor do pictures of a single colour.
        if w > 0.5 && h > 0.5 && of("Width") > 1.0 && of("Height") > 1.0 {
            self.pictures.push(((of("Width") / w).min(of("Height") / h), area));
        }
        let i = if get(self.d, x, "ImageMask").is_some_and(|m| matches!(m, Object::Boolean(true))) { st.fill.clone() } else { x.get(b"ColorSpace").map_or(Ink::Other, |c| ink(self.d, c, res, 0)) };
        self.paint(&i, Some(area));
        if x.has(b"SMask") {
            self.through.push(Some(area));
        }
    }
    fn stream(&mut self, o: &Object, m: Mat, st: &State, up: &Dictionary, depth: usize) {
        let Ok((Some(id), Object::Stream(s))) = self.d.dereference(o) else { return };
        let inner = Mat::try_from(numbers(self.d, &s.dict, "Matrix").as_slice()).unwrap_or(ONE);
        let m = mul(inner, m);
        // The same drawing in the same size has nothing new to tell.
        if depth > 12 || !self.seen.insert((id, [m[0], m[1], m[2], m[3]].map(|v| (v * 1000.0) as i32))) {
            return;
        }
        let res = dict(self.d, &s.dict, "Resources").unwrap_or(up).clone();
        self.content(&s.get_plain_content().unwrap_or_default(), &res, State { m, ..st.clone() }, Some(id), depth);
    }
    fn content(&mut self, s: &[u8], res: &Dictionary, mut st: State, form: Option<ObjectId>, depth: usize) {
        let d = self.d;
        let base = st.m;
        let [objects, looks, patterns, shadings] = [&b"XObject"[..], b"ExtGState", b"Pattern", b"Shading"].map(|k| sub(d, res, k));
        let mut stack = vec![];
        let (mut path, mut from): (Option<Area>, Option<usize>) = (None, None);
        for op in scan(s) {
            let v = || floats(s, &op);
            let last = || op.args.last().filter(|a| s[a.start] == b'/').map(|a| word(s, a));
            match op.name.as_slice() {
                b"q" => stack.push(st.clone()),
                b"Q" => st = stack.pop().unwrap_or(st),
                b"cm" => {
                    if let Ok(c) = Mat::try_from(v().as_slice()) {
                        st.m = mul(c, st.m);
                    }
                }
                b"w" => st.width = v().first().copied().unwrap_or(st.width),
                b"Tr" => st.text = v().first().map_or(0, |v| *v as i64),
                b"rg" => st.fill = Ink::Screen,
                b"RG" => st.line = Ink::Screen,
                b"g" | b"k" => st.fill = Ink::Other,
                b"G" | b"K" => st.line = Ink::Other,
                b"cs" | b"CS" => {
                    let i = last().map_or(Ink::Other, |n| ink(d, &Object::Name(n), res, 0));
                    if op.name == b"cs" { st.fill = i } else { st.line = i }
                }
                b"scn" | b"SCN" => {
                    let Some(p) = last().and_then(|n| patterns.get(&n).ok()) else { continue };
                    match d.dereference(p) {
                        Ok((_, Object::Dictionary(x))) => {
                            let c = get(d, x, "Shading").and_then(|s| s.as_dict().ok().or(s.as_stream().ok().map(|s| &s.dict))).and_then(|s| s.get(b"ColorSpace").ok());
                            let i = c.map_or(Ink::Other, |c| ink(d, c, res, 0));
                            if op.name == b"scn" { st.fill = i } else { st.line = i }
                        }
                        // Patterns stand on the page, whatever the drawing around them is moved by.
                        _ => self.stream(p, if depth == 0 { ONE } else { base }, &st, res, depth + 1),
                    }
                }
                b"gs" => {
                    let Some(g) = last().and_then(|n| d.dereference(looks.get(&n).ok()?).ok()?.1.as_dict().ok()) else { continue };
                    if let Some(w) = get(d, g, "LW").and_then(|v| v.as_float().ok()) {
                        st.width = w;
                    }
                    let weak = ["CA", "ca"].iter().any(|k| get(d, g, k).and_then(|v| v.as_float().ok()).is_some_and(|v| v < 1.0));
                    let blend = match get(d, g, "BM") {
                        Some(Object::Array(a)) => a.first().and_then(|n| n.as_name().ok()),
                        o => o.and_then(|n| n.as_name().ok()),
                    };
                    if weak || blend.is_some_and(|b| b != b"Normal" && b != b"Compatible") || dict(d, g, "SMask").is_some() {
                        self.through.push(None);
                    }
                }
                b"m" | b"l" | b"c" | b"v" | b"y" => {
                    from.get_or_insert(op.all.start);
                    v().chunks_exact(2).for_each(|p| grow(&mut path, at(st.m, p[0], p[1])));
                }
                b"re" => {
                    from.get_or_insert(op.all.start);
                    if let [x, y, w, h] = v()[..] {
                        [(x, y), (x + w, y + h), (x + w, y), (x, y + h)].iter().for_each(|p| grow(&mut path, at(st.m, p.0, p.1)));
                    }
                }
                n @ (b"S" | b"s" | b"f" | b"F" | b"f*" | b"B" | b"B*" | b"b" | b"b*" | b"n") => {
                    if matches!(n, b"f" | b"F" | b"f*" | b"B" | b"B*" | b"b" | b"b*") {
                        self.paint(&st.fill.clone(), path);
                    }
                    if matches!(n, b"S" | b"s" | b"B" | b"B*" | b"b" | b"b*") {
                        self.paint(&st.line.clone(), path);
                        let scale = st.m[0].hypot(st.m[1]).min(st.m[2].hypot(st.m[3]));
                        if let Some(from) = from.filter(|_| scale > 1e-6 && st.width * scale < self.hair - 0.001) {
                            self.thin.push((Thin { form, from, to: op.all.end, was: st.width, want: self.hair / scale }, path));
                        }
                    }
                    (path, from) = (None, None);
                }
                b"Tj" | b"TJ" | b"'" | b"\"" if st.text != 3 && st.text != 7 => {
                    if st.text % 4 != 1 {
                        self.paint(&st.fill.clone(), None);
                    }
                    if matches!(st.text % 4, 1 | 2) {
                        self.paint(&st.line.clone(), None);
                    }
                }
                b"sh" => {
                    let x = last().and_then(|n| d.dereference(shadings.get(&n).ok()?).ok()).and_then(|o| o.1.as_dict().ok().or(o.1.as_stream().ok().map(|s| &s.dict)));
                    if let Some(c) = x.and_then(|x| x.get(b"ColorSpace").ok()) {
                        self.paint(&ink(d, c, res, 0), None);
                    }
                }
                b"ID" => self.picture(&inline_dict(s, &op), &st, res),
                b"Do" => {
                    let Some(o) = last().and_then(|n| objects.get(&n).ok()) else { continue };
                    match d.dereference(o) {
                        Ok((_, Object::Stream(x))) if is_image(x) => self.picture(&x.dict, &st, res),
                        _ => self.stream(o, st.m, &st, res, depth + 1),
                    }
                }
                _ => {}
            }
        }
    }
}
fn walk(d: &Document, page: ObjectId, hair: f32) -> Walk<'_> {
    let mut w = Walk { d, seen: HashSet::new(), pictures: vec![], rgb: vec![], spots: BTreeSet::new(), through: vec![], thin: vec![], hair };
    let st = State { m: ONE, width: 1.0, line: Ink::Other, fill: Ink::Other, text: 0 };
    w.content(&page_bytes(d, page), &resources(d, page), st, None, 0);
    w
}
fn area(d: &Document, page: ObjectId, key: &str) -> Option<Area> {
    let v = numbers(d, d.get_dictionary(page).ok()?, key);
    let [a, b, c, e] = v[..] else { return None };
    Some((a.min(c), b.min(e), a.max(c), b.max(e)))
}
fn shown(g: &Geo) -> Area {
    (g.l, g.t - g.h, g.l + g.w, g.t)
}

impl Doc {
    /// What a print shop would stumble over on these pages. Pictures should have at least `least` dots per inch.
    pub fn check_print(&mut self, which: &[usize], least: f32) -> Result<Vec<PressRemark>> {
        self.check(which)?;
        let n = self.page_count();
        let mut f = self.parsed()?;
        let pages = flat_pages(&mut f, n)?;
        lift_fonts(&mut f);
        let mut out: BTreeMap<(&'static str, String), PressRemark> = BTreeMap::new();
        let mut say = |grade, rule: &'static str, text: String, page: usize, area: Option<Rect>, note: String| {
            out.entry((rule, text.clone())).or_insert(PressRemark { grade, rule, text, places: vec![] }).places.push(Place { page, rect: area, note });
        };
        for &i in which {
            let id = pages[i];
            let g = page_geo(&f, id);
            let on = |a: Area| Some(g.view_rect(a.0, a.1, a.2, a.3));
            let (uses, fonts) = uses(&f, &[id]);
            let missing: BTreeSet<&str> = uses.iter().filter(|u| u.1.values().any(|s| s.drawn)).map(|u| &fonts[u.0]).filter(|t| !t.inside && t.kind != Kind::Type3).map(|t| &*t.name).collect();
            for n in missing {
                say(Grade::Problem, "font", format!("The font “{n}” is not inside the file, so the print shop may print its text with another one."), i, None, String::new());
            }
            let w = walk(&f, id, HAIR);
            for (dots, a) in w.pictures.iter().filter(|p| p.0 < least - 0.5) {
                say(Grade::Problem, "sharpness", format!("Pictures have fewer than {least} dots per inch and may look coarse."), i, on(*a), format!("{dots:.0} dots per inch"));
            }
            if let Some(a) = w.rgb.first() {
                say(Grade::Note, "rgb", "Colours are made for screens (RGB). The print shop has to turn them into inks, and bright ones become duller.".into(), i, w.rgb.iter().flatten().next().copied().or(*a).and_then(on), String::new());
            }
            for s in &w.spots {
                say(Grade::Note, "ink", format!("The special ink “{s}” is used. It needs a printing plate of its own, or is mixed from the usual inks."), i, None, String::new());
            }
            if let Some((_, a)) = w.thin.first() {
                let n = w.thin.len();
                say(Grade::Problem, "hairline", format!("Lines are thinner than {HAIR} points. They may break up or vanish in print."), i, a.and_then(on), if n == 1 { "1 line".into() } else { format!("{n} lines") });
            }
            if !w.through.is_empty() {
                say(Grade::Note, "transparency", "Something is partly see-through. Old printing machines cannot print that well.".into(), i, w.through.iter().flatten().next().copied().and_then(on), String::new());
            }
            let inside = |a: Area, b: Area| a.0 >= b.0 - 0.01 && a.1 >= b.1 - 0.01 && a.2 <= b.2 + 0.01 && a.3 <= b.3 + 0.01;
            let media = area(&f, id, "MediaBox").unwrap_or(shown(&g));
            match area(&f, id, "TrimBox") {
                None => say(Grade::Note, "trim", "The file does not say where the paper is cut (no trim box).".into(), i, None, String::new()),
                Some(t) => {
                    let b = area(&f, id, "BleedBox").unwrap_or(area(&f, id, "CropBox").unwrap_or(media));
                    if !inside(t, media) || !inside(b, media) || !inside(t, b) {
                        say(Grade::Problem, "trim", "The areas for cutting the paper contradict each other.".into(), i, None, String::new());
                    } else if [t.0 - b.0, t.1 - b.1, b.2 - t.2, b.3 - t.3].iter().any(|m| *m < BLEED - 0.1) {
                        say(Grade::Note, "bleed", "There are less than 3 mm beyond the edge where the paper is cut. That only matters if colours or pictures reach the edge.".into(), i, on(t), String::new());
                    }
                }
            }
        }
        Ok(out.into_values().collect())
    }

    /// Says where the paper is cut: this far inside the edge of the page as it is seen. What is beyond is cut off.
    pub fn set_trim(&mut self, which: &[usize], bleed: f32) -> Result<()> {
        self.check(which)?;
        let n = self.page_count();
        for &p in which {
            let (w, h) = self.geo(p)?.size();
            if !(0.0..=w.min(h) / 2.0 - 1.0).contains(&bleed) {
                bail!("Nothing would be left of page {}. Choose a smaller edge.", p + 1);
            }
        }
        self.change("Set where the paper is cut", MODIFY, |d| {
            d.surgery(|f| {
                let pages = flat_pages(f, n)?;
                for &p in which {
                    let a = shown(&page_geo(f, pages[p]));
                    let x = f.get_dictionary_mut(pages[p])?;
                    x.set("BleedBox", reals([a.0, a.1, a.2, a.3]));
                    x.set("TrimBox", reals([a.0 + bleed, a.1 + bleed, a.2 - bleed, a.3 - bleed]));
                    x.remove(b"ArtBox");
                }
                Ok(())
            })
        })
    }

    /// Makes lines that are thinner than `least` points as wide as that. Returns how many.
    pub fn thicken(&mut self, which: &[usize], least: f32) -> Result<usize> {
        self.check(which)?;
        if !(0.05..=5.0).contains(&least) {
            bail!("Choose a width between 0.05 and 5 points.");
        }
        let n = self.page_count();
        self.change("Thicken thin lines", MODIFY, |d| {
            d.surgery(|f| {
                let pages = flat_pages(f, n)?;
                let mut count = 0;
                // A drawing may be shown in several sizes. Its lines have to be wide enough in the smallest.
                let mut forms: BTreeMap<ObjectId, BTreeMap<usize, Thin>> = BTreeMap::new();
                for &p in which {
                    let mut own = BTreeMap::new();
                    for (t, _) in walk(f, pages[p], least).thin {
                        let list = t.form.map_or(&mut own, |o| forms.entry(o).or_default());
                        if list.get(&t.from).is_none_or(|o| o.want < t.want) {
                            list.insert(t.from, t);
                        }
                    }
                    count += own.len();
                    if !own.is_empty() {
                        thicken_page(f, pages[p], &own)?;
                    }
                }
                for (id, list) in forms {
                    count += list.len();
                    if let Object::Stream(s) = f.get_object_mut(id)? {
                        let data = s.get_plain_content()?;
                        refill(s, widened(&data, 0, &list));
                    }
                }
                if count == 0 {
                    bail!("There are no lines thinner than {least} points.");
                }
                Ok(count)
            })
        })
    }
}
fn refill(s: &mut Stream, data: Vec<u8>) {
    s.dict.remove(b"Filter");
    s.dict.remove(b"DecodeParms");
    s.set_content(data);
    let _ = s.compress();
}
/// A part of the content that begins at `start`, with other widths around the thin lines.
fn widened(s: &[u8], start: usize, list: &BTreeMap<usize, Thin>) -> Vec<u8> {
    let mut put: Vec<(usize, String)> = list.values().flat_map(|t| [(t.from, format!("{} w ", num(t.want))), (t.to, format!(" {} w\n", num(t.was)))]).collect();
    put.sort_by_key(|p| p.0);
    let (mut out, mut at) = (vec![], 0);
    for (i, t) in put.into_iter().filter(|p| (start..=start + s.len()).contains(&p.0)) {
        out.extend(&s[at..i - start]);
        out.extend(t.bytes());
        at = i - start;
    }
    out.extend(&s[at..]);
    out
}
/// Headers and watermarks are parts of their own, and stay that way.
fn thicken_page(f: &mut Document, page: ObjectId, list: &BTreeMap<usize, Thin>) -> Result<()> {
    let mut start = 0;
    let mut parts = content_parts(f, page);
    for p in &mut parts {
        let Ok((_, Object::Stream(s))) = f.dereference(p) else { continue };
        let mut s = s.clone();
        let data = s.get_plain_content().unwrap_or_default();
        let next = start + data.len() + 1;
        if list.values().any(|t| (start..next).contains(&t.from) || (start..next).contains(&t.to)) {
            refill(&mut s, widened(&data, start, list));
            *p = f.add_object(s).into();
        }
        start = next;
    }
    f.get_dictionary_mut(page)?.set("Contents", parts);
    Ok(())
}

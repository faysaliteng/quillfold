//! Things put on many pages at once: watermarks, headers and footers, Bates numbers and page colours.
//!
//! Each is a form with a private entry that says what it is, so that it can be found again after saving, changed and
//! taken out. The page's own content is not written again. It is only enclosed, so that its settings do not leak.
use crate::surgery::{num, page_bytes, resources, scan, sub, Mat, Op};
use crate::fonts::Look;
use crate::typeset::{Line, Typeset};
use crate::{file::*, lock, objects::Picture, Doc, Engine, Geo, Rect};
use anyhow::{bail, Context, Result};
use lopdf::{decode_text_string, dictionary, text_string, Dictionary, Document, Object, ObjectId, Stream};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Stamp {
    Watermark {
        /// Empty for a picture.
        #[serde(default)]
        text: String,
        #[serde(default)]
        family: String,
        #[serde(default)]
        bold: bool,
        #[serde(default)]
        italic: bool,
        /// Points for text, percent of the page width for a picture. None: as large as fits.
        size: Option<f32>,
        #[serde(default)]
        color: [u8; 3],
        /// 0 to 1.
        opacity: f32,
        /// Degrees, counterclockwise.
        angle: f32,
        /// Two letters: t, m or b, then l, c or r.
        place: String,
        /// Behind the content of the page.
        below: bool,
    },
    Header {
        /// Left, centre and right. `{page}`, `{pages}`, `{date}` and `{file}` are replaced.
        top: [String; 3],
        bottom: [String; 3],
        #[serde(default)]
        date: String,
        #[serde(default)]
        file: String,
        #[serde(default)]
        family: String,
        size: f32,
        color: [u8; 3],
        /// Distance from the left and right, and from the top and bottom, in points.
        side: f32,
        edge: f32,
        /// The number of the first page that gets one.
        first: i64,
    },
    Bates {
        prefix: String,
        digits: usize,
        start: u64,
        suffix: String,
        place: String,
        #[serde(default)]
        family: String,
        size: f32,
        color: [u8; 3],
        side: f32,
        edge: f32,
    },
    /// A colour, and maybe a picture on it.
    Background {
        color: [u8; 3],
        /// The picture covers the page (cover), is seen as a whole (whole), or is stretched to its shape (stretch).
        #[serde(default)]
        fit: String,
        /// Of the picture, 0 to 1.
        #[serde(default = "full")]
        opacity: f32,
    },
}
fn full() -> f32 {
    1.0
}

/// Names of the kinds, as in the files.
pub const STAMP_KINDS: [&str; 4] = ["watermark", "header", "bates", "background"];

impl Stamp {
    fn kind(&self) -> &'static str {
        match self {
            Stamp::Watermark { .. } => STAMP_KINDS[0],
            Stamp::Header { .. } => STAMP_KINDS[1],
            Stamp::Bates { .. } => STAMP_KINDS[2],
            Stamp::Background { .. } => STAMP_KINDS[3],
        }
    }
    fn label(&self) -> &'static str {
        match self {
            Stamp::Watermark { .. } => "Add watermark",
            Stamp::Header { .. } => "Add header and footer",
            Stamp::Bates { .. } => "Add Bates numbers",
            Stamp::Background { .. } => "Change page background",
        }
    }
    /// How screen readers and other programs are told that this is not part of the text.
    fn artifact(&self) -> &'static str {
        match self {
            Stamp::Watermark { .. } => "/Type /Pagination /Subtype /Watermark",
            Stamp::Header { .. } => "/Type /Pagination /Subtype /Header",
            Stamp::Bates { .. } => "/Type /Pagination /Subtype /BatesN",
            Stamp::Background { .. } => "/Type /Background",
        }
    }
    fn below(&self) -> bool {
        matches!(self, Stamp::Background { .. } | Stamp::Watermark { below: true, .. })
    }
}

#[derive(Serialize, Debug, Clone, Default)]
pub struct Stamped {
    /// The number that follows the last one used, for Bates numbers.
    pub next: u64,
    /// Pages on which texts run into each other or over the edge.
    pub tight: Vec<usize>,
}
#[derive(Serialize, Debug, Clone)]
pub struct StampFound {
    pub kind: String,
    pub pages: Vec<usize>,
    /// How it was made, if that is still known.
    pub settings: Option<serde_json::Value>,
}

/// The private entry of the forms, and of the streams that belong to them.
const OWNER: &str = "Quillfold";
const PART: &str = "QuillfoldPart";

/// A number, without the digits that only come from storing it in binary.
pub(crate) fn real(v: f32) -> Object {
    Object::Real((v as f64 * 1e4).round() / 1e4)
}
/// The size of a page as it is seen, from the file's own data. The page must have nothing left to inherit.
pub(crate) fn page_geo(d: &Document, page: ObjectId) -> Geo {
    let p = d.get_dictionary(page).cloned().unwrap_or_default();
    let area = |k: &str| {
        let v: Vec<f32> = list(d, &p, k).iter().filter_map(|o| d.dereference(o).ok()?.1.as_float().ok()).collect();
        let v: [f32; 4] = v.try_into().ok()?;
        let r = (v[0].min(v[2]), v[1].min(v[3]), v[0].max(v[2]), v[1].max(v[3]));
        (r.2 - r.0 > 0.0 && r.3 - r.1 > 0.0).then_some(r)
    };
    let media = area("MediaBox").unwrap_or((0.0, 0.0, 612.0, 792.0));
    let a = area("CropBox").map(|c| (c.0.max(media.0), c.1.max(media.1), c.2.min(media.2), c.3.min(media.3))).filter(|c| c.2 > c.0 && c.3 > c.1).unwrap_or(media);
    let turn = get(d, &p, "Rotate").and_then(|o| o.as_float().ok()).unwrap_or(0.0) as i32;
    Geo { l: a.0, t: a.3, w: a.2 - a.0, h: a.3 - a.1, rot: (turn / 90).rem_euclid(4) }
}
/// From the page as it is seen, with the origin at the bottom left, to the file's coordinates.
pub(crate) fn upright(g: &Geo) -> Mat {
    let h = g.size().1;
    let (o, x, y) = (g.page(0.0, h), g.page(1.0, h), g.page(0.0, h - 1.0));
    [x.0 - o.0, x.1 - o.1, y.0 - o.0, y.1 - o.1, o.0, o.1]
}
fn cm(m: Mat) -> String {
    m.map(num).join(" ")
}

/// The streams that a page's content consists of.
pub(crate) fn content_parts(d: &Document, page: ObjectId) -> Vec<Object> {
    let Ok(c) = d.get_dictionary(page).and_then(|p| p.get(b"Contents")) else { return vec![] };
    match d.dereference(c) {
        Ok((_, Object::Array(a))) => a.clone(),
        Ok((_, Object::Stream(_))) => vec![c.clone()],
        _ => vec![],
    }
}
fn part_kind(d: &Document, o: &Object) -> String {
    d.dereference(o).ok().and_then(|o| Some(name(d, &o.1.as_stream().ok()?.dict, PART))).unwrap_or_default()
}
fn add_part(d: &mut Document, kind: &str, data: String) -> Object {
    let s = Stream::new(dictionary! { PART => kind }, data.into_bytes());
    d.add_object(s).into()
}
/// Where the page's own content begins and ends, if it is enclosed and nothing else is around it.
fn enclosed(d: &Document, parts: &[Object]) -> Option<(usize, usize)> {
    let kinds: Vec<String> = parts.iter().map(|p| part_kind(d, p)).collect();
    let (a, b) = (kinds.iter().position(|k| k == "Open")?, kinds.iter().rposition(|k| k == "Close")?);
    (a < b && kinds[..a].iter().chain(&kinds[b + 1..]).all(|k| k == "Stamp")).then_some((a, b))
}
/// Encloses the page's own content, unless it is already.
pub(crate) fn enclose_page(d: &mut Document, page: ObjectId) -> (Vec<Object>, usize) {
    let mut parts = content_parts(d, page);
    if let Some((a, _)) = enclosed(d, &parts) {
        return (parts, a);
    }
    let (mut depth, mut low) = (0i32, 0i32);
    for op in scan(&page_bytes(d, page)) {
        depth += (op.name == b"q") as i32 - (op.name == b"Q") as i32;
        low = low.min(depth);
    }
    let open = 1 - low;
    let a = add_part(d, "Open", "q\n".repeat(open as usize));
    let b = add_part(d, "Close", "\nQ".repeat((open + depth) as usize) + "\n");
    parts.insert(0, a);
    parts.push(b);
    (parts, 0)
}

/// Is this one of the forms made here? Returns its kind and how it was made.
fn mark_of(d: &Document, form: &Dictionary) -> Option<(String, Option<String>)> {
    let p = dict(d, dict(d, dict(d, form, "PieceInfo")?, OWNER)?, "Private")?;
    let kind = name(d, p, "Kind");
    (!kind.is_empty()).then(|| (kind, get(d, p, "Settings").and_then(|s| decode_text_string(s).ok())))
}
/// The names under which a page draws such forms.
fn marks_on(d: &Document, res: &Dictionary) -> Vec<(Vec<u8>, String, Option<String>)> {
    let x = sub(d, res, b"XObject");
    x.iter().filter_map(|(n, o)| mark_of(d, &d.dereference(o).ok()?.1.as_stream().ok()?.dict).map(|(k, s)| (n.clone(), k, s))).collect()
}

/// Takes the forms of these kinds off a page. Returns whether there were any.
fn unstamp_page(d: &mut Document, page: ObjectId, kinds: &[&str]) -> bool {
    let mut res = resources(d, page);
    let gone: HashSet<Vec<u8>> = marks_on(d, &res).into_iter().filter(|m| kinds.contains(&&*m.1)).map(|m| m.0).collect();
    if gone.is_empty() {
        return false;
    }
    let mut parts = vec![];
    for p in content_parts(d, page) {
        let data = d.dereference(&p).ok().and_then(|o| o.1.as_stream().ok()?.get_plain_content().ok());
        let Some(data) = data else {
            parts.push(p);
            continue;
        };
        let cuts = calls(&data, &gone);
        if cuts.is_empty() {
            parts.push(p);
            continue;
        }
        let (mut left, mut at): (Vec<u8>, _) = (vec![], 0);
        for c in cuts {
            left.extend(&data[at..c.start]);
            at = c.end;
        }
        left.extend(&data[at..]);
        if left.iter().any(|c| !c.is_ascii_whitespace()) {
            let mut s = Stream::new(Dictionary::new(), left);
            let _ = s.compress();
            parts.push(d.add_object(s).into());
        }
    }
    // Nothing left around the page's own content: the page is as it was before.
    if enclosed(d, &parts).is_some_and(|(a, b)| a == 0 && b + 1 == parts.len()) {
        parts.pop();
        parts.remove(0);
    }
    let x: Dictionary = sub(d, &res, b"XObject").into_iter().filter(|(n, _)| !gone.contains(n)).collect();
    if x.is_empty() {
        res.remove(b"XObject");
    } else {
        res.set("XObject", x);
    }
    if let Ok(p) = d.get_dictionary_mut(page) {
        p.set("Contents", parts);
        p.set("Resources", res);
    }
    true
}
/// The places in the content that draw one of these forms, with the label and the matrix that belong to them.
fn calls(s: &[u8], names: &HashSet<Vec<u8>>) -> Vec<std::ops::Range<usize>> {
    let ops = scan(s);
    let mut out = vec![];
    for (i, o) in ops.iter().enumerate() {
        if o.name != b"Do" || !o.args.last().is_some_and(|a| names.contains(&s[a.start + 1..a.end])) {
            continue;
        }
        let around: Option<&[Op]> = i.checked_sub(3).and_then(|a| ops.get(a..i + 3));
        out.push(match around {
            Some(a) if a.iter().map(|o| &*o.name).eq([&b"BDC"[..], b"q", b"cm", b"Do", b"Q", b"EMC"]) => a[0].all.start..a[5].all.end,
            _ => o.all.clone(),
        });
    }
    out
}

/// Draws something on a page: under everything, right behind the page's own content, or over everything.
struct Call<'a> {
    form: ObjectId,
    m: Mat,
    artifact: &'a str,
    below: bool,
    lowest: bool,
}
fn put(d: &mut Document, page: ObjectId, c: Call) -> Result<()> {
    let mut res = resources(d, page);
    let x = own(d, &mut res, "XObject");
    let name = (1..).map(|n| format!("Stamp{n}")).find(|n| !x.has(n.as_bytes())).unwrap();
    x.set(name.clone(), c.form);
    let (mut parts, open) = enclose_page(d, page);
    let part = add_part(d, "Stamp", format!("/Artifact <<{}>> BDC q {} cm /{name} Do Q EMC\n", c.artifact, cm(c.m)));
    let at = if c.lowest { 0 } else if c.below { open } else { parts.len() };
    parts.insert(at, part);
    let p = d.get_dictionary_mut(page)?;
    p.set("Contents", parts);
    p.set("Resources", res);
    Ok(())
}

fn rgb(c: [u8; 3]) -> String {
    c.map(|v| num(v as f32 / 255.0)).join(" ")
}
fn look(family: &str, bold: bool, italic: bool) -> Look {
    Look { family: if family.is_empty() { "Helvetica".into() } else { family.into() }, bold, italic, ..Look::default() }
}
/// The time in the way of PDF files, in UTC.
fn now() -> Object {
    let s = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |t| t.as_secs()) as i64;
    let (days, s) = (s / 86400, s % 86400);
    // Days since 1 March 0000, in eras of 400 years.
    let z = days + 719468;
    let era = z / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let year = yoe + era * 400 + (month <= 2) as i64;
    Object::string_literal(format!("D:{year:04}{month:02}{day:02}{:02}{:02}{:02}Z", s / 3600, s / 60 % 60, s % 60))
}

/// Makes the forms for one stamp.
struct Press<'a> {
    set: Typeset<'a>,
    /// The entry that all forms of this stamp share.
    piece: ObjectId,
    date: Object,
}
impl Press<'_> {
    fn form(&self, f: &mut Document, (w, h): (f32, f32), fonts: Dictionary, x: Dictionary, opacity: f32, ops: String) -> ObjectId {
        let shape = |res: Dictionary| dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), real(w), real(h)], "Resources" => res };
        let mut res = Dictionary::new();
        if !fonts.is_empty() {
            res.set("Font", fonts);
        }
        if !x.is_empty() {
            res.set("XObject", x);
        }
        let mut dict = shape(res);
        let mut ops = ops;
        if opacity < 1.0 {
            // As one group, so that letters that touch do not get darker where they do.
            dict.set("Group", dictionary! { "Type" => "Group", "S" => "Transparency" });
            let mut s = Stream::new(dict, ops.into_bytes());
            let _ = s.compress();
            let inner = f.add_object(s);
            let state = dictionary! { "Type" => "ExtGState", "ca" => opacity, "CA" => opacity };
            dict = shape(dictionary! { "ExtGState" => dictionary! { "G" => state }, "XObject" => dictionary! { "Inner" => inner } });
            ops = "/G gs /Inner Do".into();
        }
        dict.set("PieceInfo", self.piece);
        dict.set("LastModified", self.date.clone());
        let mut s = Stream::new(dict, ops.into_bytes());
        let _ = s.compress();
        f.add_object(s)
    }
}

/// Where a block of this size goes: its centre.
fn centre(place: &str, (w, h): (f32, f32), (bw, bh): (f32, f32), (mx, my): (f32, f32)) -> (f32, f32) {
    let mut c = place.chars();
    let y = match c.next() {
        Some('t') => h - my - bh / 2.0,
        Some('b') => my + bh / 2.0,
        _ => h / 2.0,
    };
    let x = match c.next() {
        Some('l') => mx + bw / 2.0,
        Some('r') => w - mx - bw / 2.0,
        _ => w / 2.0,
    };
    (x, y)
}
/// Height of capitals and depth of descenders, about the same in all common fonts.
const CAPS: f32 = 0.72;
const DEEP: f32 = 0.21;

/// Puts a stamp on pages. `picture` is the one of a watermark or background, as the only page of a file, with its size.
/// `at` and `total` say which place `pages` have among all pages that get numbers.
fn press(f: &mut Document, fonts: &crate::FontStore, all: &[ObjectId], pages: &[usize], (at, total): (usize, usize), s: &Stamp, picture: Option<(Document, f32, f32)>) -> Result<Stamped> {
    let mut done = Stamped::default();
    let settings = serde_json::to_string(s)?;
    let date = now();
    let piece = f.add_object(dictionary! { OWNER => dictionary! { "LastModified" => date.clone(), "Private" => dictionary! { "Kind" => s.kind(), "Settings" => text_string(&settings) } } });
    let font = match s {
        Stamp::Watermark { family, bold, italic, .. } => look(family, *bold, *italic),
        Stamp::Header { family, .. } | Stamp::Bates { family, .. } => look(family, false, false),
        Stamp::Background { .. } => Look::default(),
    };
    let mut p = Press { set: Typeset::new(fonts, font), piece, date };
    let (artifact, below, lowest) = (s.artifact(), s.below(), matches!(s, Stamp::Background { .. }));
    let put_all = |f: &mut Document, page: ObjectId, g: &Geo, form: ObjectId| put(f, page, Call { form, m: upright(g), artifact, below, lowest });
    // Pages of the same size share a form, if it does not change from page to page.
    let mut made: HashMap<(i32, i32), (ObjectId, bool)> = HashMap::new();
    let key = |(w, h): (f32, f32)| ((w * 100.0) as i32, (h * 100.0) as i32);
    match s {
        Stamp::Background { color, fit, opacity } => {
            let pic = picture.map(|p| picture_form(f, p)).transpose()?;
            for &i in pages {
                let g = page_geo(f, all[i]);
                let (w, h) = g.size();
                let form = match made.get(&key((w, h))) {
                    Some(m) => m.0,
                    None => {
                        let mut ops = format!("{} rg 0 0 {} {} re f", rgb(*color), num(w), num(h));
                        let mut forms = Dictionary::new();
                        if let Some((id, pw, ph)) = pic {
                            let (kx, ky) = (w / pw, h / ph);
                            let (kx, ky) = match &**fit {
                                "stretch" => (kx, ky),
                                "whole" => (kx.min(ky), kx.min(ky)),
                                _ => (kx.max(ky), kx.max(ky)),
                            };
                            let mut inner = Dictionary::new();
                            inner.set("Picture", id);
                            let place = cm([kx, 0.0, 0.0, ky, (w - pw * kx) / 2.0, (h - ph * ky) / 2.0]);
                            forms.set("Shown", p.form(f, (w, h), Dictionary::new(), inner, opacity.clamp(0.01, 1.0), format!("{place} cm /Picture Do")));
                            ops += " /Shown Do";
                        }
                        let id = p.form(f, (w, h), Dictionary::new(), forms, 1.0, ops);
                        made.insert(key((w, h)), (id, false));
                        id
                    }
                };
                put_all(f, all[i], &g, form)?;
            }
        }
        Stamp::Watermark { text, size, color, opacity, angle, place, .. } => {
            let lines = if picture.is_some() { vec![] } else { text.trim_end().split('\n').map(|t| p.set.line(f, t.trim_end())).collect::<Result<Vec<Line>>>()? };
            // The picture as a form, and its shape.
            let pic = picture.map(|p| picture_form(f, p)).transpose()?;
            let a = angle.to_radians();
            let (sin, cos) = (a.sin(), a.cos());
            let turned = |w: f32, h: f32| ((w * cos).abs() + (h * sin).abs(), (w * sin).abs() + (h * cos).abs());
            // The shape of the block at size 1, and whether it goes over the edge.
            let (bw, bh) = match &pic {
                Some((_, w, h)) => (1.0, h / w),
                None => (lines.iter().map(|l| l.width).fold(0.01, f32::max), (lines.len() - 1) as f32 * 1.2 + CAPS),
            };
            for &i in pages {
                let g = page_geo(f, all[i]);
                let (w, h) = g.size();
                let (form, tight) = match made.get(&key((w, h))) {
                    Some(m) => *m,
                    None => {
                        let (tw, th) = turned(bw, bh);
                        let k = match (size, &pic) {
                            (None, _) => (w * 0.86 / tw).min(h * 0.86 / th),
                            (Some(s), Some(_)) => w * s.clamp(1.0, 400.0) / 100.0,
                            (Some(s), None) => s.clamp(2.0, 2000.0),
                        };
                        let gap = 0.04 * w.min(h);
                        let (x, y) = centre(place, (w, h), (tw * k, th * k), (gap, gap));
                        let mut ops = format!("q {} cm ", cm([cos, sin, -sin, cos, x, y]));
                        let (mut used, mut forms) = (Dictionary::new(), Dictionary::new());
                        match &pic {
                            Some((id, pw, _)) => {
                                forms.set("Picture", *id);
                                let z = k / pw;
                                ops += &format!("{} cm /Picture Do ", cm([z, 0.0, 0.0, z, -bw * k / 2.0, -bh * k / 2.0]));
                            }
                            None => {
                                ops += &format!("BT {} rg ", rgb(*color));
                                for (n, l) in lines.iter().enumerate() {
                                    let base = (bh / 2.0 - CAPS - n as f32 * 1.2) * k;
                                    ops += &p.set.draw(l, -l.width * k / 2.0, base, k, &mut used);
                                }
                                ops += "ET ";
                            }
                        }
                        let id = p.form(f, (w, h), used, forms, opacity.clamp(0.01, 1.0), ops + "Q");
                        let m = (id, tw * k > w + 1.0 || th * k > h + 1.0);
                        made.insert(key((w, h)), m);
                        m
                    }
                };
                if tight {
                    done.tight.push(i);
                }
                put_all(f, all[i], &g, form)?;
            }
        }
        Stamp::Header { top, bottom, date, file, size, color, side, edge, first, .. } => {
            let last = first + total as i64 - 1;
            for (n, &i) in pages.iter().enumerate() {
                let g = page_geo(f, all[i]);
                let fill = |t: &String| fill(t, &[("page", &(first + (at + n) as i64).to_string()), ("pages", &last.to_string()), ("date", date), ("file", file)]);
                let rows = [(top.each_ref().map(fill), true), (bottom.each_ref().map(fill), false)];
                if edge_text(f, &mut p, &rows, &g, *size, *color, (*side, *edge), |f, form| put_all(f, all[i], &g, form))? {
                    done.tight.push(i);
                }
            }
        }
        Stamp::Bates { prefix, digits, start, suffix, place, size, color, side, edge, .. } => {
            for (n, &i) in pages.iter().enumerate() {
                let g = page_geo(f, all[i]);
                let text = format!("{prefix}{:0width$}{suffix}", start + (at + n) as u64, width = (*digits).clamp(1, 15));
                let mut row = [String::new(), String::new(), String::new()];
                row[match place.chars().nth(1) { Some('l') => 0, Some('c') => 1, _ => 2 }] = text;
                if edge_text(f, &mut p, &[(row, place.starts_with('t'))], &g, *size, *color, (*side, *edge), |f, form| put_all(f, all[i], &g, form))? {
                    done.tight.push(i);
                }
            }
            done.next = start + total as u64;
        }
    }
    p.set.finish(f)?;
    Ok(done)
}

/// The only page of a file as a form, with its size.
fn picture_form(f: &mut Document, (mut t, w, h): (Document, f32, f32)) -> Result<(ObjectId, f32, f32)> {
    t.renumber_objects_with(f.max_id + 1);
    let from = t.page_iter().next().context("The picture could not be added.")?;
    let dict = dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), real(w), real(h)], "Resources" => resources(&t, from) };
    let data = page_bytes(&t, from);
    f.max_id = f.max_id.max(t.max_id);
    f.objects.append(&mut t.objects);
    Ok((f.add_object(Stream::new(dict, data)), w, h))
}

/// Replaces `{name}` by its value. What a value contains is left as it is.
fn fill(text: &str, values: &[(&str, &str)]) -> String {
    let (mut out, mut rest) = (String::new(), text);
    while let Some(i) = rest.find('{') {
        out += &rest[..i];
        rest = &rest[i..];
        let hit = values.iter().find(|(k, _)| rest[1..].strip_prefix(k).is_some_and(|r| r.starts_with('}')));
        let n = match hit {
            Some((k, v)) => {
                out += v;
                k.len() + 2
            }
            None => {
                out.push('{');
                1
            }
        };
        rest = &rest[n..];
    }
    out + rest
}

/// Rows of texts at the left, in the middle and at the right, each at the top (true) or the bottom of the page.
type Rows<'a> = &'a [([String; 3], bool)];
/// Writes texts along the edges of one page. Returns whether they run into each other or over the edge.
fn edge_text(f: &mut Document, p: &mut Press, rows: Rows, g: &Geo, size: f32, color: [u8; 3], (side, edge): (f32, f32), put: impl Fn(&mut Document, ObjectId) -> Result<()>) -> Result<bool> {
    let (w, h) = g.size();
    let size = size.clamp(2.0, 200.0);
    let (mut fonts, mut tight) = (Dictionary::new(), false);
    let mut ops = format!("BT {} rg ", rgb(color));
    for (row, top) in rows {
        let base = if *top { h - edge - CAPS * size } else { edge + DEEP * size };
        tight |= base < 0.0 || base + CAPS * size > h;
        let mut end = 0.0;
        for (k, t) in row.iter().enumerate().filter(|(_, t)| !t.trim().is_empty()) {
            let l = p.set.line(f, t.trim())?;
            let wide = l.width * size;
            let x = [side, (w - wide) / 2.0, w - side - wide][k];
            tight |= x < end || x + wide > w;
            end = x + wide + size * 0.3;
            ops += &p.set.draw(&l, x, base, size, &mut fonts);
        }
    }
    if !fonts.is_empty() {
        let form = p.form(f, (w, h), fonts, Dictionary::new(), 1.0, ops + "ET");
        put(f, form)?;
    }
    Ok(tight)
}

fn sure(s: &Stamp, picture: bool) -> Result<()> {
    match s {
        Stamp::Watermark { text, .. } if text.trim().is_empty() && !picture => bail!("Type a text or choose a picture for the watermark."),
        Stamp::Header { top, bottom, .. } if top.iter().chain(bottom).all(|t| t.trim().is_empty()) => bail!("Type a text for the header or footer."),
        _ => Ok(()),
    }
}

impl Doc {
    /// A picture as the only page of a file, with the size of that page.
    fn as_page(&self, data: &[u8]) -> Result<(Document, f32, f32)> {
        let pic = Picture::read(data)?;
        let k = 1000.0 / pic.w.max(pic.h);
        let (w, h) = ((pic.w * k).max(1.0), (pic.h * k).max(1.0));
        let mut t = Engine { p: self.p, fonts: self.fonts.clone() }.blank(w, h)?;
        t.place(0, &pic, Rect { x: 0.0, y: 0.0, w, h })?;
        Ok((t.parsed()?, w, h))
    }
    /// Puts a watermark, header, number or colour on pages. `replace` takes those of the same kind off all pages first.
    pub fn stamp(&mut self, pages: &[usize], s: &Stamp, picture: Option<&[u8]>, replace: bool) -> Result<Stamped> {
        self.check(pages)?;
        sure(s, picture.is_some())?;
        let picture = picture.map(|p| self.as_page(p)).transpose()?;
        let (n, fonts) = (self.page_count(), self.fonts.clone());
        self.change(s.label(), lock::MODIFY, |d| {
            d.surgery(|f| {
                let all = flat_pages(f, n)?;
                if replace {
                    for &p in &all {
                        unstamp_page(f, p, &[s.kind()]);
                    }
                }
                press(f, &fonts, &all, pages, (0, pages.len()), s, picture)
            })
        })
    }
    /// Takes watermarks and so on of these kinds off all pages. Returns how many pages had some.
    pub fn unstamp(&mut self, kinds: &[&str]) -> Result<usize> {
        let n = self.page_count();
        self.change("Remove page marks", lock::MODIFY, |d| {
            let done = d.surgery(|f| Ok(flat_pages(f, n)?.into_iter().filter(|&p| unstamp_page(f, p, kinds)).count()))?;
            if done == 0 {
                bail!("There is nothing of this kind that Quillfold has added.");
            }
            Ok(done)
        })
    }
    /// The watermarks and so on that were added here, now or earlier.
    pub fn stamps(&mut self) -> Result<Vec<StampFound>> {
        let mut f = self.parsed()?;
        let all = flat_pages(&mut f, self.page_count())?;
        let mut out: Vec<StampFound> = vec![];
        for (i, &p) in all.iter().enumerate() {
            for (_, kind, settings) in marks_on(&f, &resources(&f, p)) {
                match out.iter_mut().find(|s| s.kind == kind) {
                    Some(s) if s.pages.last() == Some(&i) => {}
                    Some(s) => s.pages.push(i),
                    None => out.push(StampFound { kind, pages: vec![i], settings: settings.and_then(|s| serde_json::from_str(&s).ok()) }),
                }
            }
        }
        Ok(out)
    }
    /// How a page would look with a stamp, `width` pixels wide. The document stays as it is.
    /// `at` and `total` say which place the page has among the pages that get the stamp.
    pub fn preview_stamp(&mut self, page: usize, width: f32, s: &Stamp, picture: Option<&[u8]>, replace: bool, (at, total): (usize, usize)) -> Result<(u32, u32, Vec<u8>)> {
        self.check(&[page])?;
        let engine = Engine { p: self.p, fonts: self.fonts.clone() };
        // One page is quick to work with, and is kept while the settings are changed.
        if !self.sample.as_ref().is_some_and(|c| (c.0, c.1) == (self.rev, page)) {
            let one = self.extract(&[page])?;
            self.sample = Some((self.rev, page, Box::new(engine.open_bytes(one, None)?)));
        }
        let picture = picture.map(|p| self.as_page(p)).transpose()?;
        let fonts = self.fonts.clone();
        let d = &mut self.sample.as_mut().unwrap().2;
        let clean = d.bytes()?;
        if sure(s, picture.is_some()).is_ok() {
            d.surgery(|f| {
                let all = flat_pages(f, 1)?;
                if replace {
                    unstamp_page(f, all[0], &[s.kind()]);
                }
                press(f, &fonts, &all, &[0], (at, total), s, picture)
            })?;
        }
        let k = width.clamp(20.0, 2000.0) / d.geo(0)?.size().0;
        let shown = d.render(0, k, None);
        d.reload(clean)?;
        shown
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_are_filled_once() {
        let v = [("page", "3"), ("pages", "9"), ("file", "{page}.pdf")];
        assert_eq!(fill("{page} of {pages} {x} {file} {", &v), "3 of 9 {x} {page}.pdf {");
    }

    #[test]
    fn dates_are_written_in_full() {
        let Object::String(s, _) = now() else { panic!() };
        let s = String::from_utf8(s).unwrap();
        assert!(s.starts_with("D:20") && s.len() == 17 && s.ends_with('Z'), "{s}");
    }
}

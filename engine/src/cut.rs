//! Takes what is inside some areas out of text and drawings, and leaves the bytes of the rest as they are.
use crate::file::{dict, get, list, name};
use crate::graphics::{meet, overlap, within, Area};
use crate::surgery::{floats, invert, mul, num, scan, Mat, Op};
use lopdf::{Dictionary, Document};
use std::collections::HashMap;
use std::ops::Range;

pub(crate) struct Font {
    /// Bytes per code.
    size: usize,
    /// In parts of the font size.
    widths: HashMap<u32, f32>,
    other: f32,
}

impl Font {
    /// `standard` knows the letter widths of fonts that every reader has. Not every kind of font is understood.
    pub fn new(d: &Document, f: &Dictionary, standard: &dyn Fn(&str, u8) -> Option<f32>) -> Option<Font> {
        let number = |x: &Dictionary, k: &str| get(d, x, k).and_then(|n| n.as_float().ok());
        let value = |o: &lopdf::Object| d.dereference(o).ok()?.1.as_float().ok();
        if name(d, f, "Subtype") == "Type0" {
            if name(d, f, "Encoding") != "Identity-H" {
                return None;
            }
            let kids = list(d, f, "DescendantFonts");
            let c = d.dereference(kids.first()?).ok()?.1.as_dict().ok()?;
            let mut widths = HashMap::new();
            let w = list(d, c, "W");
            let mut i = 0;
            while i + 1 < w.len() {
                let first = value(&w[i])? as u32;
                if let Ok(a) = d.dereference(&w[i + 1]).ok()?.1.as_array() {
                    widths.extend(a.iter().enumerate().filter_map(|(k, v)| Some((first + k as u32, value(v)? / 1000.0))));
                    i += 2;
                } else {
                    let (last, v) = (value(&w[i + 1])? as u32, value(w.get(i + 2)?)? / 1000.0);
                    widths.extend((first..=last.min(first + 65535)).map(|c| (c, v)));
                    i += 3;
                }
            }
            return Some(Font { size: 2, widths, other: number(c, "DW").unwrap_or(1000.0) / 1000.0 });
        }
        let k = if name(d, f, "Subtype") == "Type3" { list(d, f, "FontMatrix").first().and_then(value).unwrap_or(0.001) } else { 0.001 };
        let first = number(f, "FirstChar").unwrap_or(0.0) as u32;
        let mut widths: HashMap<u32, f32> = list(d, f, "Widths").iter().enumerate().filter_map(|(i, v)| Some((first + i as u32, value(v)? * k))).collect();
        if widths.is_empty() {
            let base = name(d, f, "BaseFont");
            widths = (0..=255).filter_map(|c| Some((c as u32, standard(&base, c)?))).collect();
            if widths.is_empty() {
                return None;
            }
        }
        let other = dict(d, f, "FontDescriptor").and_then(|x| number(x, "MissingWidth")).unwrap_or(0.0) * k;
        Some(Font { size: 1, widths, other })
    }
}

/// The text settings that `q` keeps.
#[derive(Clone)]
pub(crate) struct Style {
    pub font: Vec<u8>,
    size: f32,
    chars: f32,
    words: f32,
    wide: f32,
    lead: f32,
    rise: f32,
}
impl Default for Style {
    fn default() -> Self {
        Style { font: vec![], size: 0.0, chars: 0.0, words: 0.0, wide: 1.0, lead: 0.0, rise: 0.0 }
    }
}
/// The places of the current text and of the start of its line.
#[derive(Clone, Copy)]
pub(crate) struct Pen(Mat, Mat);
const SAME: Mat = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
impl Default for Pen {
    fn default() -> Self {
        Pen(SAME, SAME)
    }
}

impl Pen {
    fn line(&mut self, x: f32, y: f32) {
        self.1 = mul([1.0, 0.0, 0.0, 1.0, x, y], self.1);
        self.0 = self.1;
    }
    /// Follows operators that only change settings or places.
    pub fn follow(&mut self, st: &mut Style, s: &[u8], op: &Op) {
        let v = floats(s, op);
        match (op.name.as_slice(), v.as_slice()) {
            (b"BT", _) => *self = Pen::default(),
            (b"Td", &[x, y]) => self.line(x, y),
            (b"TD", &[x, y]) => {
                st.lead = -y;
                self.line(x, y);
            }
            (b"T*", _) => self.line(0.0, -st.lead),
            (b"Tm", v) => {
                if let Ok(m) = Mat::try_from(v) {
                    *self = Pen(m, m);
                }
            }
            (b"Tf", v) => {
                if let Some(a) = op.args.first() {
                    st.font = s[(a.start + 1).min(a.end)..a.end].to_vec();
                }
                st.size = v.last().copied().unwrap_or(0.0);
            }
            (b"Tc", &[v]) => st.chars = v,
            (b"Tw", &[v]) => st.words = v,
            (b"Tz", &[v]) => st.wide = v / 100.0,
            (b"TL", &[v]) => st.lead = v,
            (b"Ts", &[v]) => st.rise = v,
            _ => {}
        }
    }
    /// Follows an operator that shows text. If letters are in the areas, returns what to write instead.
    pub fn show(&mut self, st: &mut Style, font: Option<&Font>, s: &[u8], op: &Op, ctm: Mat, boxes: &[Area], touched: &mut Vec<Area>) -> Option<Vec<u8>> {
        let mut out: Vec<u8> = vec![];
        if op.name == b"\"" && op.args.len() == 3 {
            let v = |k: usize| String::from_utf8_lossy(&s[op.args[k].clone()]).into_owned();
            out.extend(format!("{} Tw {} Tc ", v(0), v(1)).bytes());
            (st.words, st.chars) = (v(0).parse().unwrap_or(0.0), v(1).parse().unwrap_or(0.0));
        }
        if matches!(op.name.as_slice(), b"'" | b"\"") {
            out.extend(b"T* ");
            self.line(0.0, -st.lead);
        }
        let (font, arg) = (font?, op.args.last()?);
        let mut hit = false;
        // Distance that replaces removed letters, in 1/1000 of the font size.
        let mut gap = 0.0f32;
        out.push(b'[');
        for part in parts(&s[arg.clone()]) {
            match part {
                Part::Number(n) => {
                    self.0 = mul([1.0, 0.0, 0.0, 1.0, -n / 1000.0 * st.size * st.wide, 0.0], self.0);
                    gap += n;
                }
                Part::Text(t) => {
                    let mut keep: Vec<u8> = vec![];
                    for c in t.chunks(font.size) {
                        let code = c.iter().fold(0u32, |a, b| a << 8 | *b as u32);
                        let w = font.widths.get(&code).copied().unwrap_or(font.other);
                        let extra = st.chars + if font.size == 1 && code == 32 { st.words } else { 0.0 };
                        let m = mul(mul([st.size * st.wide, 0.0, 0.0, st.size, 0.0, st.rise], self.0), ctm);
                        let place = |a: f32, b: f32, c: f32, d: f32| {
                            let q = [(a, b), (c, b), (c, d), (a, d)].map(|(x, y)| (x * m[0] + y * m[2] + m[4], x * m[1] + y * m[3] + m[5]));
                            q.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |r, p| (r.0.min(p.0), r.1.min(p.1), r.2.max(p.0), r.3.max(p.1)))
                        };
                        // Between the baseline and the height of a small letter, and a little narrower than its space.
                        let e = 0.02f32.min(w.abs() * 0.1);
                        let gone = boxes.iter().any(|b| overlap(place(e, 0.0, w - e, 0.5), *b));
                        if gone {
                            if !keep.is_empty() {
                                put(&mut out, &mut gap, &std::mem::take(&mut keep));
                            }
                            // The distance gets an operator of its own. PDFium takes one behind a letter for a part of
                            // the letter, which then seems to reach into the area.
                            if !out.ends_with(b"[") {
                                out.extend(b"] TJ [");
                            }
                            hit = true;
                            gap -= w * 1000.0 + if st.size.abs() > 1e-6 { extra * 1000.0 / st.size } else { 0.0 };
                            touched.push(place(-0.2, -0.4, w + 0.2, 1.1));
                        } else {
                            if keep.is_empty() && gap != 0.0 {
                                out.extend(format!("{} ", num(gap)).bytes());
                                gap = 0.0;
                            }
                            keep.extend(c);
                        }
                        self.0 = mul([1.0, 0.0, 0.0, 1.0, (w * st.size + extra) * st.wide, 0.0], self.0);
                    }
                    if !keep.is_empty() {
                        put(&mut out, &mut gap, &keep);
                    }
                }
            }
        }
        if gap != 0.0 {
            out.extend(num(gap).bytes());
        }
        out.extend(b"] TJ");
        hit.then_some(out)
    }
}
fn put(out: &mut Vec<u8>, gap: &mut f32, text: &[u8]) {
    if *gap != 0.0 {
        out.extend(format!("{} ", num(*gap)).bytes());
        *gap = 0.0;
    }
    out.push(b'<');
    text.iter().for_each(|b| out.extend(format!("{b:02X}").bytes()));
    out.push(b'>');
}

pub(crate) enum Part {
    Number(f32),
    Text(Vec<u8>),
}
/// The strings and distances in the argument of Tj or TJ.
pub(crate) fn parts(s: &[u8]) -> Vec<Part> {
    let mut out = vec![];
    let mut i = 0;
    while i < s.len() {
        match s[i] {
            b'(' => {
                let mut t = vec![];
                let mut depth = 1;
                i += 1;
                while i < s.len() {
                    match s[i] {
                        b'\\' => {
                            i += 1;
                            match s.get(i) {
                                Some(b'n') => t.push(b'\n'),
                                Some(b'r') => t.push(b'\r'),
                                Some(b't') => t.push(b'\t'),
                                Some(b'b') => t.push(8),
                                Some(b'f') => t.push(12),
                                Some(b'\n') => {}
                                Some(b'\r') => i += (s.get(i + 1) == Some(&b'\n')) as usize,
                                Some(b'0'..=b'7') => {
                                    let n = (i..(i + 3).min(s.len())).take_while(|&k| matches!(s[k], b'0'..=b'7')).count();
                                    t.push(s[i..i + n].iter().fold(0u32, |a, c| a * 8 + (c - b'0') as u32) as u8);
                                    i += n - 1;
                                }
                                Some(&c) => t.push(c),
                                None => {}
                            }
                        }
                        b'(' => {
                            depth += 1;
                            t.push(b'(');
                        }
                        b')' => {
                            depth -= 1;
                            if depth == 0 {
                                break;
                            }
                            t.push(b')');
                        }
                        // Every kind of line end counts as one line feed.
                        b'\r' => {
                            i += (s.get(i + 1) == Some(&b'\n')) as usize;
                            t.push(b'\n');
                        }
                        c => t.push(c),
                    }
                    i += 1;
                }
                out.push(Part::Text(t));
                i += 1;
            }
            b'<' => {
                let end = s[i..].iter().position(|c| *c == b'>').map_or(s.len(), |n| i + n);
                let mut h: Vec<u8> = s[i + 1..end].iter().filter_map(|c| (*c as char).to_digit(16).map(|d| d as u8)).collect();
                if h.len() % 2 == 1 {
                    h.push(0);
                }
                out.push(Part::Text(h.chunks(2).map(|c| c[0] << 4 | c[1]).collect()));
                i = end + 1;
            }
            b'+' | b'-' | b'.' | b'0'..=b'9' => {
                let end = (i + 1..s.len()).find(|&k| !matches!(s[k], b'-' | b'.' | b'0'..=b'9')).unwrap_or(s.len());
                out.extend(std::str::from_utf8(&s[i..end]).ok().and_then(|t| t.parse().ok()).map(Part::Number));
                i = end;
            }
            _ => i += 1,
        }
    }
    out
}

type Point = (f32, f32);
fn on(m: Mat, p: Point) -> Point {
    (p.0 * m[0] + p.1 * m[2] + m[4], p.0 * m[1] + p.1 * m[3] + m[5])
}

/// One shape of a drawing as straight lines on the page, and whether it is closed.
fn lines(s: &[u8], ctm: Mat) -> (Vec<Point>, bool) {
    let mut out: Vec<Point> = vec![];
    let (mut at, mut closed) = ((0.0, 0.0), false);
    for op in scan(s) {
        let v = floats(s, &op);
        let curve = |out: &mut Vec<Point>, at: Point, a: Point, b: Point, c: Point| {
            for i in 1..=16 {
                let (t, u) = (i as f32 / 16.0, 1.0 - i as f32 / 16.0);
                let k = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
                out.push(on(ctm, (at.0 * k[0] + a.0 * k[1] + b.0 * k[2] + c.0 * k[3], at.1 * k[0] + a.1 * k[1] + b.1 * k[2] + c.1 * k[3])));
            }
        };
        match (op.name.as_slice(), v.as_slice()) {
            (b"m" | b"l", &[x, y]) => {
                out.push(on(ctm, (x, y)));
                at = (x, y);
            }
            (b"re", &[x, y, w, h]) => {
                out.extend([(x, y), (x + w, y), (x + w, y + h), (x, y + h)].map(|p| on(ctm, p)));
                closed = true;
            }
            (b"c", &[a, b, c, d, e, f]) => {
                curve(&mut out, at, (a, b), (c, d), (e, f));
                at = (e, f);
            }
            (b"v", &[c, d, e, f]) => {
                curve(&mut out, at, at, (c, d), (e, f));
                at = (e, f);
            }
            (b"y", &[a, b, e, f]) => {
                curve(&mut out, at, (a, b), (e, f), (e, f));
                at = (e, f);
            }
            (b"h", _) => closed = true,
            _ => {}
        }
    }
    (out, closed)
}

/// Frames, table lines and backgrounds. Nobody can read anything from them, so they may go on below an area.
fn plain(p: &[Point]) -> bool {
    p.len() <= 5 && p.windows(2).all(|w| (w[0].0 - w[1].0).abs() < 0.05 || (w[0].1 - w[1].1).abs() < 0.05)
}

/// Does the area hold a part of this shape that has to go?
fn reaches(p: &[Point], closed: bool, b: Area) -> bool {
    let n = p.len();
    (0..if closed { n } else { n.saturating_sub(1).max(1).min(n) }).any(|i| clip_line(p[i], p[(i + 1) % n], b).is_some())
}
/// The part of a line that is inside the area, as two positions between 0 and 1.
fn clip_line(a: Point, b: Point, r: Area) -> Option<(f32, f32)> {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let (mut lo, mut hi) = (0.0f32, 1.0f32);
    for (p, q) in [(-dx, a.0 - r.0), (dx, r.2 - a.0), (-dy, a.1 - r.1), (dy, r.3 - a.1)] {
        if p == 0.0 {
            if q <= 0.0 {
                return None;
            }
        } else if p < 0.0 {
            lo = lo.max(q / p);
        } else {
            hi = hi.min(q / p);
        }
    }
    (lo < hi || lo == hi && dx == 0.0 && dy == 0.0).then_some((lo, hi))
}
/// The part of a closed shape on one side of a line: x or y, below or above a value.
fn half(p: &[Point], y: bool, above: bool, v: f32) -> Vec<Point> {
    let d = |q: Point| (if y { q.1 } else { q.0 } - v) * if above { 1.0 } else { -1.0 };
    let mut out = vec![];
    for i in 0..p.len() {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        let (da, db) = (d(a), d(b));
        if da >= 0.0 {
            out.push(a);
        }
        if da * db < 0.0 {
            let t = da / (da - db);
            out.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
        }
    }
    out
}

/// Writes a drawing again without what is inside the areas, or nothing if it has no part in there.
/// `shapes` are the bytes of its separate shapes with the space they take on the page.
pub(crate) fn path(s: &[u8], shapes: &[(Range<usize>, Area)], paint: &[u8], ctm: Mat, boxes: &[Area], touched: &mut Vec<Area>) -> Option<Vec<u8>> {
    let inv = invert(ctm)?;
    let (mut fill, mut stroke): (Vec<u8>, Vec<u8>) = (vec![], vec![]);
    let mut hit = false;
    for (at, area) in shapes {
        if boxes.iter().any(|b| within(*area, (b.0 - 0.5, b.1 - 0.5, b.2 + 0.5, b.3 + 0.5))) {
            hit = true;
            touched.push(*area);
            continue;
        }
        let (p, closed) = lines(&s[at.clone()], ctm);
        if p.is_empty() || plain(&p) || !boxes.iter().any(|b| overlap(*area, *b) && reaches(&p, closed, *b)) {
            for out in [&mut fill, &mut stroke] {
                out.extend(&s[at.clone()]);
                out.push(b' ');
            }
            continue;
        }
        hit = true;
        touched.extend(boxes.iter().map(|b| meet(*area, *b)).map(|a| (a.0 - 2.0, a.1 - 2.0, a.2 + 2.0, a.3 + 2.0)));
        let write = |out: &mut Vec<u8>, p: &[Point], close: bool| {
            for (i, q) in p.iter().enumerate() {
                let (x, y) = on(inv, *q);
                out.extend(format!("{} {} {} ", num(x), num(y), if i == 0 { "m" } else { "l" }).bytes());
            }
            out.extend(if close { &b"h "[..] } else { b"" });
        };
        // Four parts around each area.
        let mut parts = vec![p.clone()];
        for b in boxes.iter().filter(|b| overlap(*area, **b)) {
            parts = parts
                .iter()
                .flat_map(|p| {
                    let middle = half(&half(p, false, true, b.0), false, false, b.2);
                    [half(p, false, false, b.0), half(p, false, true, b.2), half(&middle, true, false, b.1), half(&middle, true, true, b.3)]
                })
                .filter(|p| p.len() > 2)
                .collect();
        }
        parts.iter().for_each(|p| write(&mut fill, p, true));
        let ends = if closed || matches!(paint, b"s" | b"b" | b"b*") { p.len() } else { p.len() - 1 };
        for i in 0..ends {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            let mut left = vec![(0.0, 1.0)];
            for r in boxes {
                if let Some((lo, hi)) = clip_line(a, b, *r) {
                    left = left.into_iter().flat_map(|(x, y): (f32, f32)| [(x, y.min(lo)), (x.max(hi), y)]).filter(|(x, y)| y - x > 1e-5).collect();
                }
            }
            let mid = |t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
            left.iter().for_each(|&(x, y)| write(&mut stroke, &[mid(x), mid(y)], false));
        }
    }
    if !hit {
        return None;
    }
    let mut out = vec![];
    let (f, line): (&[u8], bool) = match paint {
        b"f" | b"F" => (b"f", false),
        b"f*" => (b"f*", false),
        b"B" | b"b" => (b"f", true),
        b"B*" | b"b*" => (b"f*", true),
        _ => (b"", true),
    };
    if !f.is_empty() && !fill.is_empty() {
        out.extend(&fill);
        out.extend(f);
        out.push(b' ');
    }
    if line && !stroke.is_empty() {
        out.extend(&stroke);
        out.extend(if matches!(paint, b"s" | b"b" | b"b*") { &b"s"[..] } else { b"S" });
        out.push(b' ');
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_strings() {
        let t: Vec<u8> = parts(b"[(a\\(b\\)\\101\\\nc(d)) -20.5 <4a4> .5]").iter().flat_map(|p| match p {
            Part::Text(t) => t.clone(),
            Part::Number(n) => format!("|{n}|").into_bytes(),
        }).collect();
        assert_eq!(t, b"a(b)Ac(d)|-20.5|J@|0.5|");
    }

    #[test]
    fn takes_a_corner_out_of_a_triangle() {
        let s = b"0 0 m 100 0 l 50 80 l h ";
        let a = (0.0, 0.0, 100.0, 80.0);
        let mut touched = vec![];
        let out = path(s, &[(0..s.len(), a)], b"f", SAME, &[(40.0, 60.0, 60.0, 90.0)], &mut touched).unwrap();
        let out = String::from_utf8(out).unwrap();
        assert!(!out.contains("80") && out.ends_with("f ") && out.matches('m').count() == 3, "{out}");
        assert!(path(s, &[(0..s.len(), a)], b"f", SAME, &[(45.0, 20.0, 55.0, 30.0)], &mut touched).is_none(), "nothing but plain colour is there");
    }
}

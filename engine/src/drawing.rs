//! Follows what a page draws and takes it down as text, paths and pictures, so that it can go into a file of another kind.
//! What such files cannot say, such as gradients and patterns, is put on a list of things that PDFium draws as pictures.
use crate::cut::{parts, Part};
use crate::drawn::floats as numbers;
use crate::file::*;
use crate::graphics::{meet, Area};
use crate::standard::inline_dict;
use crate::surgery::{floats, invert, mul, num, page_bytes, resources, scan, sub, Mat, Op};
use crate::usage::{word, Font, Kind};
use crate::walk::is_image;
use crate::webfont::Seg;
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;

pub(crate) const ONE: Mat = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
type P = (f32, f32);
/// Dots per inch of what is drawn as a picture.
pub(crate) const DOTS: f32 = 300.0;

pub(crate) fn at(m: Mat, p: P) -> P {
    (m[0] * p.0 + m[2] * p.1 + m[4], m[1] * p.0 + m[3] * p.1 + m[5])
}
/// The area around some points.
fn around(points: impl IntoIterator<Item = P>) -> Option<Area> {
    points.into_iter().fold(None, |a: Option<Area>, p| Some(a.map_or((p.0, p.1, p.0, p.1), |a| (a.0.min(p.0), a.1.min(p.1), a.2.max(p.0), a.3.max(p.1)))))
}
/// The area that another one covers after a matrix.
pub(crate) fn hull(m: Mat, a: Area) -> Area {
    around([(a.0, a.1), (a.2, a.1), (a.0, a.3), (a.2, a.3)].map(|p| at(m, p))).unwrap()
}
fn wider(a: Area, by: f32) -> Area {
    (a.0 - by, a.1 - by, a.2 + by, a.3 + by)
}
fn both(a: Area, b: Area) -> Area {
    (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
}
pub(crate) fn empty(a: Area) -> bool {
    a.2 <= a.0 || a.3 <= a.1
}
/// The matrix turns and scales, but does not squeeze.
fn even(m: Mat) -> bool {
    let (a, b) = (m[0].hypot(m[1]), m[2].hypot(m[3]));
    (a - b).abs() <= 0.002 * a.max(b) && (m[0] * m[2] + m[1] * m[3]).abs() <= 0.002 * a * b
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Step {
    Move(P),
    Line(P),
    Curve(P, P, P),
    Close,
}
impl Step {
    pub fn by(self, m: Mat) -> Step {
        match self {
            Step::Move(p) => Step::Move(at(m, p)),
            Step::Line(p) => Step::Line(at(m, p)),
            Step::Curve(a, b, c) => Step::Curve(at(m, a), at(m, b), at(m, c)),
            Step::Close => Step::Close,
        }
    }
}
fn extent(steps: &[Step]) -> Option<Area> {
    around(steps.iter().flat_map(|s| match *s {
        Step::Move(p) | Step::Line(p) => vec![p],
        Step::Curve(a, b, c) => vec![a, b, c],
        Step::Close => vec![],
    }))
}
/// Steps as PDF content.
fn written(steps: &[Step]) -> Vec<u8> {
    let p = |p: P| format!("{} {} ", num(p.0), num(p.1));
    let one = |s: &Step| match *s {
        Step::Move(a) => p(a) + "m\n",
        Step::Line(a) => p(a) + "l\n",
        Step::Curve(a, b, c) => p(a) + &p(b) + &p(c) + "c\n",
        Step::Close => "h\n".into(),
    };
    steps.iter().map(one).collect::<String>().into_bytes()
}

/// A path that everything drawn is cut by. Plain rectangles are kept apart from these.
#[derive(Debug, PartialEq)]
pub(crate) struct Cut {
    pub steps: Vec<Step>,
    pub odd: bool,
}
/// The corners of closed curves, which are followed closely.
fn corners(steps: &[Step]) -> Vec<Vec<P>> {
    let mut out: Vec<Vec<P>> = vec![];
    for s in steps {
        let last = out.last().and_then(|c| c.last()).copied().unwrap_or((0.0, 0.0));
        match *s {
            Step::Move(p) => out.push(vec![p]),
            Step::Line(p) => out.last_mut().into_iter().for_each(|c| c.push(p)),
            Step::Curve(b, c, d) => {
                let on = (1..=16).map(|i| {
                    let t = i as f32 / 16.0;
                    let u = 1.0 - t;
                    let k = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
                    (k[0] * last.0 + k[1] * b.0 + k[2] * c.0 + k[3] * d.0, k[0] * last.1 + k[1] * b.1 + k[2] * c.1 + k[3] * d.1)
                });
                out.last_mut().into_iter().for_each(|c| c.extend(on.clone()));
            }
            // Whatever follows without a move begins at the same place.
            Step::Close => {
                let start = out.last().map(|c| c[0]);
                out.extend(start.map(|p| vec![p]));
            }
        }
    }
    for c in &mut out {
        c.dedup();
        if c.len() > 1 && c.first() == c.last() {
            c.pop();
        }
    }
    out.retain(|c| c.len() > 2);
    out
}
fn edges(c: &[P]) -> impl Iterator<Item = (P, P)> + '_ {
    (0..c.len()).map(|i| (c[i], c[(i + 1) % c.len()]))
}
/// On which side of a line a point lies.
fn side(a: P, b: P, p: P) -> f32 {
    (b.0 - a.0) * (p.1 - a.1) - (b.1 - a.1) * (p.0 - a.0)
}
/// Whether a shape has no dents, and which way round it goes.
fn round(c: &[P]) -> Option<f32> {
    let n = c.len();
    let turns: Vec<f32> = (0..n).map(|i| side(c[i], c[(i + 1) % n], c[(i + 2) % n])).collect();
    let way = turns.iter().sum::<f32>().signum();
    // A star turns the same way all the time too, but several times.
    let around: f32 = (0..n).map(|i| {
        let (a, b, d) = (c[i], c[(i + 1) % n], c[(i + 2) % n]);
        side(a, b, d).atan2((b.0 - a.0) * (d.0 - b.0) + (b.1 - a.1) * (d.1 - b.1))
    }).sum();
    let size = around_area(c).max(1e-6);
    (turns.iter().all(|t| t * way > -1e-4 * size) && (around.abs() - std::f32::consts::TAU).abs() < 0.1).then_some(way)
}
fn around_area(c: &[P]) -> f32 {
    around(c.iter().copied()).map_or(0.0, |a| (a.2 - a.0) * (a.3 - a.1))
}
/// What is left of closed curves inside a shape without dents.
fn inside(mut all: Vec<Vec<P>>, shape: &[P], way: f32) -> Vec<Vec<P>> {
    for (a, b) in edges(shape) {
        for c in &mut all {
            let mut out = vec![];
            for (p, q) in edges(c) {
                let (s, t) = (side(a, b, p) * way, side(a, b, q) * way);
                if s >= 0.0 {
                    out.push(p);
                }
                if (s >= 0.0) != (t >= 0.0) {
                    let k = s / (s - t);
                    out.push((p.0 + k * (q.0 - p.0), p.1 + k * (q.1 - p.1)));
                }
            }
            *c = out;
        }
        all.retain(|c| c.len() > 2);
    }
    all
}
impl Cut {
    /// Whether an area lies inside. None if the edge runs through it.
    fn holds(&self, a: Area) -> Option<bool> {
        let all = corners(&self.steps);
        if all.iter().flat_map(|c| edges(c)).any(|(p, q)| crosses(p, q, a)) {
            return None;
        }
        let c = ((a.0 + a.2) / 2.0, (a.1 + a.3) / 2.0);
        let mut turns = 0;
        for (p, q) in all.iter().flat_map(|c| edges(c)) {
            if (p.1 <= c.1) != (q.1 <= c.1) && p.0 + (c.1 - p.1) / (q.1 - p.1) * (q.0 - p.0) > c.0 {
                turns += if q.1 > p.1 { 1 } else { -1 };
            }
        }
        Some(if self.odd { turns % 2 != 0 } else { turns != 0 })
    }
}
/// How something is cut.
enum Edge {
    /// Nothing is left of it.
    Gone,
    Free,
    Cut(Rc<Cut>),
    /// Too much for one path.
    Hard,
}
/// Does a line touch an area?
fn crosses(p: P, q: P, a: Area) -> bool {
    let (mut from, mut to) = (0.0f32, 1.0f32);
    for (o, d, lo, hi) in [(p.0, q.0 - p.0, a.0, a.2), (p.1, q.1 - p.1, a.1, a.3)] {
        if d == 0.0 {
            if o < lo || o > hi {
                return false;
            }
            continue;
        }
        let (x, y) = ((lo - o) / d, (hi - o) / d);
        from = from.max(x.min(y));
        to = to.min(x.max(y));
    }
    from <= to && p != q
}
/// A path that is one upright rectangle.
fn rectangle(steps: &[Step]) -> bool {
    let Some(a) = extent(steps) else { return false };
    let mut p: Vec<P> = vec![];
    for (i, s) in steps.iter().enumerate() {
        match *s {
            Step::Move(q) if i == 0 => p.push(q),
            Step::Line(q) => p.push(q),
            Step::Close if i + 1 == steps.len() => {}
            _ => return false,
        }
    }
    let same = |a: f32, b: f32| (a - b).abs() < 0.01;
    if p.len() == 5 && same(p[0].0, p[4].0) && same(p[0].1, p[4].1) {
        p.pop();
    }
    // Four corners, each at another corner of the area, and no edge across.
    p.len() == 4
        && p.iter().all(|q| (same(q.0, a.0) || same(q.0, a.2)) && (same(q.1, a.1) || same(q.1, a.3)))
        && (0..4).all(|i| same(p[i].0, p[(i + 1) % 4].0) || same(p[i].1, p[(i + 1) % 4].1))
        && same((p[0].0 - p[2].0).abs(), a.2 - a.0)
        && same((p[0].1 - p[2].1).abs(), a.3 - a.1)
}

/// A colour. Those that are not made of red, green and blue are looked up later, by drawing them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Ink {
    Rgb([u8; 3]),
    Ask(usize),
    Pattern,
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Paint {
    pub ink: Ink,
    pub alpha: f32,
}
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Pen {
    pub width: f32,
    pub cap: i32,
    pub join: i32,
    pub miter: f32,
    pub dash: Vec<f32>,
    pub from: f32,
}
#[derive(Clone, Debug)]
pub(crate) struct Glyph {
    /// None for blanks.
    pub shape: Option<u16>,
    pub text: String,
    /// The place along the line, and how wide it is, in parts of the font size.
    pub at: f32,
    pub wide: f32,
}
#[derive(Clone, Debug)]
pub(crate) struct Line {
    pub font: ObjectId,
    /// From parts of the font size, with the first letter at 0, to the page.
    pub m: Mat,
    pub fill: Paint,
    pub glyphs: Vec<Glyph>,
    pub area: Area,
}
#[derive(Debug)]
pub(crate) enum What {
    Path { steps: Vec<Step>, fill: Option<Paint>, odd: bool, stroke: Option<(Paint, Pen)>, area: Area },
    Text(Line),
    /// One of the shots, from a square of 1 by 1 to the page.
    Picture { shot: usize, m: Mat, alpha: f32 },
}
#[derive(Debug)]
pub(crate) struct Thing {
    pub what: What,
    pub clip: Area,
    /// Readers do not agree about several of them, so there is one at most.
    pub cut: Option<Rc<Cut>>,
}
/// Something that PDFium has to draw.
pub(crate) struct Shot {
    /// What cuts it, measured on the page, and what draws it, measured from `base`. Patterns begin there too.
    pub cut: Vec<u8>,
    pub base: Mat,
    pub content: Vec<u8>,
    pub res: Dictionary,
    pub area: Area,
    /// For pictures: how many dots they have, and what makes them the same as others.
    pub dots: Option<(u32, u32)>,
    pub key: Option<(ObjectId, String)>,
    /// A photo that can be taken over as it is.
    pub jpeg: Option<Vec<u8>>,
}
/// Why something becomes a picture.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub(crate) enum Why {
    Gradient,
    Glass,
    Letters,
    Shape,
}
/// A colour in a space that has to be looked up.
pub(crate) struct Ask {
    pub space: Object,
    pub parts: Option<Vec<f32>>,
}

#[derive(Clone)]
enum Space {
    Gray,
    Rgb,
    Pattern,
    Other(Object),
}
/// A setting as the content makes it, to be made again elsewhere.
#[derive(Clone)]
struct Setting {
    slot: &'static str,
    args: Vec<u8>,
    named: Option<(&'static [u8], Object)>,
    op: Vec<u8>,
    m: Mat,
}
#[derive(Clone)]
struct State {
    m: Mat,
    fill: Ink,
    line: Ink,
    spaces: [Space; 2],
    alphas: [f32; 2],
    pen: Pen,
    clip: Area,
    cuts: Vec<Rc<Cut>>,
    soft: bool,
    blend: bool,
    /// Letters cut what is drawn, which no other file can say.
    lettered: bool,
    font: Option<ObjectId>,
    size: f32,
    chars: f32,
    words: f32,
    wide: f32,
    lead: f32,
    rise: f32,
    mode: i64,
    set: Vec<Setting>,
}

/// The letters of the whole document, read once.
#[derive(Default)]
pub(crate) struct Letters {
    pub fonts: HashMap<ObjectId, Rc<Font>>,
    outlines: HashMap<(ObjectId, u16), Option<Rc<Vec<Seg>>>>,
}
impl Letters {
    fn font(&mut self, d: &Document, id: ObjectId) -> Option<Rc<Font>> {
        if !self.fonts.contains_key(&id) {
            self.fonts.insert(id, Rc::new(Font::read(d, d.get_dictionary(id).ok()?)));
        }
        self.fonts.get(&id).cloned()
    }
    pub fn outline(&mut self, id: ObjectId, g: u16) -> Option<Rc<Vec<Seg>>> {
        let f = self.fonts.get(&id)?;
        self.outlines.entry((id, g)).or_insert_with(|| f.program.as_ref()?.outline(g).map(Rc::new)).clone()
    }
}
/// The outline of a letter as steps.
fn written_out(o: &[Seg], m: Mat) -> Vec<Step> {
    let mut out: Vec<Step> = vec![];
    for s in o {
        if matches!(s, Seg::Move(..)) && !out.is_empty() {
            out.push(Step::Close);
        }
        out.push(match *s {
            Seg::Move(x, y) => Step::Move((x, y)),
            Seg::Line(x, y) => Step::Line((x, y)),
            Seg::Cubic(a, b, c, d, x, y) => Step::Curve((a, b), (c, d), (x, y)),
        }.by(m));
    }
    if !out.is_empty() {
        out.push(Step::Close);
    }
    out
}
fn reach(o: &[Seg]) -> Option<Area> {
    around(o.iter().flat_map(|s| match *s {
        Seg::Move(x, y) | Seg::Line(x, y) => vec![(x, y)],
        Seg::Cubic(a, b, c, d, x, y) => vec![(a, b), (c, d), (x, y)],
    }))
}

pub(crate) struct Page<'a> {
    d: &'a Document,
    letters: &'a mut Letters,
    /// The area of the page that can be seen.
    full: Area,
    /// How many corners all the cuts have so far.
    load: usize,
    pub things: Vec<Thing>,
    pub shots: Vec<Shot>,
    pub asks: Vec<Ask>,
    asked: HashMap<String, usize>,
    /// Areas that have to be shown as a picture of the finished page, and those whose words were not read.
    pub covers: Vec<Area>,
    pub lost: Vec<Area>,
    pub why: BTreeSet<Why>,
}

/// Reads a page. `full` is the area of it that can be seen.
pub(crate) fn read<'a>(d: &'a Document, letters: &'a mut Letters, page: ObjectId, full: Area) -> Page<'a> {
    let mut p = Page { d, letters, full, load: 0, things: vec![], shots: vec![], asks: vec![], asked: HashMap::new(), covers: vec![], lost: vec![], why: BTreeSet::new() };
    let st = State {
        m: ONE,
        fill: Ink::Rgb([0; 3]),
        line: Ink::Rgb([0; 3]),
        spaces: [Space::Gray, Space::Gray],
        alphas: [1.0; 2],
        pen: Pen { width: 1.0, cap: 0, join: 0, miter: 10.0, dash: vec![], from: 0.0 },
        clip: full,
        cuts: vec![],
        soft: false,
        blend: false,
        lettered: false,
        font: None,
        size: 0.0,
        chars: 0.0,
        words: 0.0,
        wide: 1.0,
        lead: 0.0,
        rise: 0.0,
        mode: 0,
        set: vec![],
    };
    p.content(&page_bytes(d, page), &resources(d, page), st, 0);
    p
}

fn grey(v: f32) -> u8 {
    (v.clamp(0.0, 1.0) * 255.0).round() as u8
}
impl Page<'_> {
    fn ask(&mut self, space: Object, parts: Option<Vec<f32>>) -> Ink {
        let key = format!("{space:?}{parts:?}");
        let n = *self.asked.entry(key).or_insert_with(|| {
            self.asks.push(Ask { space, parts });
            self.asks.len() - 1
        });
        Ink::Ask(n)
    }
    fn space(&self, name: Vec<u8>, res: &Dictionary) -> Space {
        let o = match name.as_slice() {
            b"DeviceGray" | b"DeviceRGB" | b"DeviceCMYK" | b"Pattern" => Object::Name(name),
            n => match sub(self.d, res, b"ColorSpace").get(n) {
                Ok(o) => o.clone(),
                Err(_) => return Space::Gray,
            },
        };
        let plain = self.d.dereference(&o).map_or(Object::Null, |o| o.1.clone());
        let first = match &plain {
            Object::Array(a) => a.first().and_then(|n| self.d.dereference(n).ok()?.1.as_name().ok()),
            o => o.as_name().ok(),
        };
        match first {
            Some(b"DeviceGray") => Space::Gray,
            Some(b"DeviceRGB") => Space::Rgb,
            Some(b"Pattern") => Space::Pattern,
            _ => Space::Other(o),
        }
    }
    /// Colours. Returns false if the instruction is another one.
    fn colour(&mut self, s: &[u8], op: &Op, st: &mut State, res: &Dictionary) -> bool {
        let line = op.name[0].is_ascii_uppercase();
        let v = floats(s, op);
        let (space, ink) = match (op.name.to_ascii_lowercase().as_slice(), v.as_slice()) {
            (b"g", &[g]) => (Space::Gray, Ink::Rgb([grey(g); 3])),
            (b"rg", &[r, g, b]) => (Space::Rgb, Ink::Rgb([r, g, b].map(grey))),
            (b"k", v) if v.len() == 4 => {
                let o = Object::Name(b"DeviceCMYK".to_vec());
                (Space::Other(o.clone()), self.ask(o, Some(v.to_vec())))
            }
            (b"cs", _) => {
                let Some(a) = op.args.last() else { return true };
                let sp = self.space(word(s, a), res);
                let ink = match &sp {
                    Space::Gray | Space::Rgb => Ink::Rgb([0; 3]),
                    Space::Pattern => Ink::Pattern,
                    Space::Other(o) => self.ask(o.clone(), None),
                };
                (sp, ink)
            }
            (b"sc" | b"scn", v) => {
                let sp = st.spaces[line as usize].clone();
                let ink = match (&sp, v) {
                    _ if op.args.last().is_some_and(|a| s[a.start] == b'/') => Ink::Pattern,
                    (Space::Gray, &[g]) => Ink::Rgb([grey(g); 3]),
                    (Space::Rgb, &[r, g, b]) => Ink::Rgb([r, g, b].map(grey)),
                    (Space::Other(o), v) => self.ask(o.clone(), Some(v.to_vec())),
                    _ => return true,
                };
                (sp, ink)
            }
            _ => return false,
        };
        st.spaces[line as usize] = space;
        if line { st.line = ink } else { st.fill = ink }
        true
    }

    /// Keeps a setting, so that it can be made again where something is drawn on its own.
    fn keep(&self, s: &[u8], op: &Op, st: &mut State, res: &Dictionary) {
        let (slot, category): (&'static str, &'static [u8]) = match op.name.as_slice() {
            b"w" => ("w", b""),
            b"J" => ("J", b""),
            b"j" => ("j", b""),
            b"M" => ("M", b""),
            b"d" => ("d", b""),
            b"g" | b"rg" | b"k" => ("fill", b""),
            b"G" | b"RG" | b"K" => ("line", b""),
            b"cs" => ("fill", b"ColorSpace"),
            b"CS" => ("line", b"ColorSpace"),
            b"sc" | b"scn" => ("fills", b"Pattern"),
            b"SC" | b"SCN" => ("lines", b"Pattern"),
            b"gs" => ("gs", b"ExtGState"),
            b"Tf" => ("Tf", b"Font"),
            b"Tc" => ("Tc", b""),
            b"Tw" => ("Tw", b""),
            b"Tz" => ("Tz", b""),
            b"Tr" => ("Tr", b""),
            b"Ts" => ("Ts", b""),
            _ => return,
        };
        let name = op.args.iter().find(|a| s[a.start] == b'/').map(|a| word(s, a));
        let named = name.and_then(|n| match sub(self.d, res, category).get(&n) {
            Ok(o) => Some((category, o.clone())),
            // The names of the usual colour spaces mean the same everywhere.
            Err(_) => (category == b"ColorSpace").then_some((&b""[..], Object::Name(n))),
        });
        st.set.retain(|o| match slot {
            "gs" => o.slot != "gs" || o.named.as_ref().map(|n| &n.1) != named.as_ref().map(|n| &n.1),
            "fill" => !o.slot.starts_with("fill"),
            "line" => !o.slot.starts_with("line"),
            _ => o.slot != slot,
        });
        let args = op.args.iter().filter(|a| s[a.start] != b'/').flat_map(|a| [&s[a.clone()], b" "].concat()).collect();
        st.set.push(Setting { slot, args, named, op: op.name.clone(), m: st.m });
    }
    /// The settings and an instruction as content of its own, whose measure begins at `base`.
    fn again(&self, st: &State, res: &Dictionary, base: Mat, draw: &[u8], only: &dyn Fn(&str) -> bool) -> (Vec<u8>, Dictionary) {
        let (mut out, mut res, mut now): (Vec<u8>, _, _) = (vec![], res.clone(), base);
        let mut to = |out: &mut Vec<u8>, m: Mat| {
            if let Some(back) = invert(now).filter(|_| m != now) {
                out.extend(format!("{} cm\n", mul(m, back).map(num).join(" ")).bytes());
                now = m;
            }
        };
        for (i, k) in st.set.iter().filter(|k| only(k.slot)).enumerate() {
            // A mask stands where the page was measured from when it was set.
            if k.slot == "gs" {
                to(&mut out, k.m);
            }
            let mut name = vec![];
            match &k.named {
                Some((b"", Object::Name(n))) => name = [b"/", n.as_slice(), b" "].concat(),
                Some((category, o)) => {
                    let mut list = sub(self.d, &res, category);
                    name = format!("/Kept{i} ").into_bytes();
                    list.set(format!("Kept{i}"), o.clone());
                    res.set(*category, list);
                }
                None => {}
            }
            // Fonts are named before their size, patterns after the colour.
            let (a, b) = if k.slot == "Tf" { (&name, &k.args) } else { (&k.args, &name) };
            out.extend([a.as_slice(), b, &k.op, b"\n"].concat());
        }
        to(&mut out, st.m);
        out.extend(draw);
        (out, res)
    }
    /// Lets PDFium draw something, in an area of the page.
    fn shoot(&mut self, st: &State, res: &Dictionary, base: Mat, draw: &[u8], area: Area, why: Why) {
        let area = meet(area, st.clip);
        if empty(area) {
            return;
        }
        self.why.insert(why);
        // Whole dots, so that nothing is stretched.
        let k = DOTS / 72.0;
        let area = (area.0, area.1, area.0 + ((area.2 - area.0) * k).ceil() / k, area.1 + ((area.3 - area.1) * k).ceil() / k);
        let (content, res) = self.again(st, res, base, draw, &|_| true);
        let mut cut = format!("{} {} {} {} re W n\n", num(area.0), num(area.1), num(area.2 - area.0), num(area.3 - area.1)).into_bytes();
        for c in &st.cuts {
            cut.extend(written(&c.steps));
            cut.extend(if c.odd { &b"W* n\n"[..] } else { b"W n\n" });
        }
        self.shots.push(Shot { cut, base, content, res, area, dots: None, key: None, jpeg: None });
        let m = [area.2 - area.0, 0.0, 0.0, area.3 - area.1, area.0, area.1];
        self.things.push(Thing { what: What::Picture { shot: self.shots.len() - 1, m, alpha: 1.0 }, clip: st.clip, cut: None });
    }
    /// An area that is shown as it looks when everything is drawn.
    fn cover(&mut self, area: Area, st: &State) {
        let area = meet(area, st.clip);
        if !empty(area) {
            self.why.insert(if st.blend { Why::Glass } else { Why::Shape });
            self.covers.push(area);
        }
    }
    /// How this area is cut. Only what is really drawn counts, or every line of text would get a cut.
    fn edge(&mut self, st: &State, ink: Area) -> Edge {
        let (c, f) = (st.clip, self.full);
        if empty(meet(ink, c)) {
            return Edge::Gone;
        }
        let mut all: Vec<Rc<Cut>> = vec![];
        for k in &st.cuts {
            match k.holds(meet(ink, c)) {
                Some(true) => {}
                Some(false) => return Edge::Gone,
                None => all.push(k.clone()),
            }
        }
        // What a curve leaves of it can lie within the rectangle already, and the page ends at its own edge anyway.
        let ink = all.iter().filter_map(|k| extent(&k.steps)).fold(ink, meet);
        let over = |ink: f32, clip: f32, full: f32| ink > clip + 0.05 && clip < full - 0.05;
        if over(ink.2, c.2, f.2) || over(ink.3, c.3, f.3) || over(-ink.0, -c.0, -f.0) || over(-ink.1, -c.1, -f.1) {
            all.push(Rc::new(Cut { steps: vec![Step::Move((c.0, c.1)), Step::Line((c.2, c.1)), Step::Line((c.2, c.3)), Step::Line((c.0, c.3)), Step::Close], odd: false }));
        }
        let one = match all.len() {
            0 => return Edge::Free,
            1 => all.remove(0),
            _ => {
                // All but one of them must be without dents. The others cut that one.
                let shapes: Vec<Vec<Vec<P>>> = all.iter().map(|c| corners(&c.steps)).collect();
                let ways: Vec<Option<f32>> = shapes.iter().map(|s| if let [c] = &s[..] { round(c) } else { None }).collect();
                if ways.iter().filter(|w| w.is_none()).count() > 1 {
                    return Edge::Hard;
                }
                let main = ways.iter().position(Option::is_none).unwrap_or(0);
                let left = (0..all.len()).filter(|i| *i != main).fold(shapes[main].clone(), |a, i| inside(a, &shapes[i][0], ways[i].unwrap()));
                if left.is_empty() {
                    return Edge::Gone;
                }
                let steps = left.iter().flat_map(|c| [Step::Move(c[0])].into_iter().chain(c[1..].iter().map(|p| Step::Line(*p))).chain([Step::Close])).collect();
                Rc::new(Cut { steps, odd: all[main].odd })
            }
        };
        self.load += one.steps.len();
        if self.load > 200_000 { Edge::Hard } else { Edge::Cut(one) }
    }

    fn content(&mut self, s: &[u8], res: &Dictionary, mut st: State, depth: usize) {
        let d = self.d;
        let base = st.m;
        let [objects, looks, fonts] = [&b"XObject"[..], b"ExtGState", b"Font"].map(|k| sub(d, res, k));
        let mut stack = vec![];
        let (mut steps, mut cut): (Vec<Step>, Option<bool>) = (vec![], None);
        // The places of the text and of the start of its line.
        let (mut tm, mut tl) = (ONE, ONE);
        for op in scan(s) {
            let v = || floats(s, &op);
            let one = |usual: f32| v().first().copied().unwrap_or(usual);
            let last = || op.args.last().filter(|a| s[a.start] == b'/').map(|a| word(s, a));
            self.keep(s, &op, &mut st, res);
            if self.colour(s, &op, &mut st, res) {
                continue;
            }
            match op.name.as_slice() {
                b"q" => stack.push(st.clone()),
                b"Q" => st = stack.pop().unwrap_or(st),
                b"cm" => {
                    if let Ok(c) = Mat::try_from(v().as_slice()) {
                        st.m = mul(c, st.m);
                    }
                }
                b"w" => st.pen.width = one(1.0),
                b"J" => st.pen.cap = one(0.0) as i32,
                b"j" => st.pen.join = one(0.0) as i32,
                b"M" => st.pen.miter = one(10.0),
                b"d" => {
                    st.pen.dash = op.args.first().map_or(vec![], |a| parts(&s[a.clone()]).into_iter().filter_map(|p| if let Part::Number(n) = p { Some(n) } else { None }).collect());
                    st.pen.from = v().last().copied().unwrap_or(0.0);
                }
                b"gs" => {
                    if let Some(g) = last().and_then(|n| d.dereference(looks.get(&n).ok()?).ok()?.1.as_dict().ok()) {
                        self.look(g, &mut st);
                    }
                }
                b"m" => {
                    if let [x, y] = v()[..] {
                        steps.push(Step::Move((x, y)));
                    }
                }
                b"l" => {
                    if let [x, y] = v()[..] {
                        steps.push(if steps.is_empty() { Step::Move((x, y)) } else { Step::Line((x, y)) });
                    }
                }
                b"c" => {
                    if let [a, b, c, d, e, f] = v()[..] {
                        steps.push(Step::Curve((a, b), (c, d), (e, f)));
                    }
                }
                b"v" => {
                    if let [c, d, e, f] = v()[..] {
                        let from = match steps.last() {
                            Some(Step::Move(p) | Step::Line(p) | Step::Curve(_, _, p)) => *p,
                            _ => (c, d),
                        };
                        steps.push(Step::Curve(from, (c, d), (e, f)));
                    }
                }
                b"y" => {
                    if let [a, b, e, f] = v()[..] {
                        steps.push(Step::Curve((a, b), (e, f), (e, f)));
                    }
                }
                b"h" => steps.push(Step::Close),
                b"re" => {
                    if let [x, y, w, h] = v()[..] {
                        steps.extend([Step::Move((x, y)), Step::Line((x + w, y)), Step::Line((x + w, y + h)), Step::Line((x, y + h)), Step::Close]);
                    }
                }
                b"W" => cut = Some(false),
                b"W*" => cut = Some(true),
                n @ (b"S" | b"s" | b"f" | b"F" | b"f*" | b"B" | b"B*" | b"b" | b"b*" | b"n") => {
                    if matches!(n, b"s" | b"b" | b"b*") {
                        steps.push(Step::Close);
                    }
                    let path = std::mem::take(&mut steps);
                    if n != b"n" {
                        self.path(&path, n, &st, res, base);
                    }
                    if let Some(odd) = cut.take().filter(|_| !path.is_empty()) {
                        let path = path.iter().map(|p| p.by(st.m)).collect();
                        Self::clip(&mut st, path, odd);
                    }
                }
                b"sh" => {
                    if st.blend || st.lettered {
                        self.cover(st.clip, &st);
                    } else {
                        self.shoot(&st, res, base, &s[op.all.clone()], st.clip, Why::Gradient);
                    }
                }
                b"BT" => (tm, tl) = (ONE, ONE),
                b"Td" | b"TD" => {
                    if let [x, y] = v()[..] {
                        if op.name == b"TD" {
                            st.lead = -y;
                        }
                        tl = mul([1.0, 0.0, 0.0, 1.0, x, y], tl);
                        tm = tl;
                    }
                }
                b"T*" => {
                    tl = mul([1.0, 0.0, 0.0, 1.0, 0.0, -st.lead], tl);
                    tm = tl;
                }
                b"Tm" => {
                    if let Ok(m) = Mat::try_from(v().as_slice()) {
                        (tm, tl) = (m, m);
                    }
                }
                b"Tf" => {
                    st.font = op.args.first().and_then(|a| fonts.get(&word(s, a)).ok()?.as_reference().ok());
                    st.size = v().last().copied().unwrap_or(0.0);
                }
                b"Tc" => st.chars = one(0.0),
                b"Tw" => st.words = one(0.0),
                b"Tz" => st.wide = one(100.0) / 100.0,
                b"TL" => st.lead = one(0.0),
                b"Ts" => st.rise = one(0.0),
                b"Tr" => st.mode = one(0.0) as i64,
                b"Tj" | b"TJ" | b"'" | b"\"" => {
                    if let (b"\"", [w, c, ..]) = (op.name.as_slice(), &v()[..]) {
                        (st.words, st.chars) = (*w, *c);
                    }
                    if matches!(op.name.as_slice(), b"'" | b"\"") {
                        tl = mul([1.0, 0.0, 0.0, 1.0, 0.0, -st.lead], tl);
                        tm = tl;
                    }
                    if let Some(a) = op.args.last() {
                        self.text(&s[a.clone()], &mut tm, &st, res, base);
                    }
                    st.lettered |= st.mode >= 4;
                }
                b"ID" => {
                    let draw = [b"BI ", &s[op.all.clone()]].concat();
                    self.picture(&inline_dict(s, &op), None, &draw, &st, res, base);
                }
                b"Do" => {
                    let Some((id, Object::Stream(x))) = last().and_then(|n| d.dereference(objects.get(&n).ok()?).ok()) else { continue };
                    let draw = &s[op.all.clone()];
                    if is_image(x) {
                        self.picture(&x.dict, id, draw, &st, res, base);
                        continue;
                    }
                    let inner = Mat::try_from(numbers(d, &x.dict, "Matrix").as_slice()).unwrap_or(ONE);
                    let mut under = st.clone();
                    under.m = mul(inner, st.m);
                    if let [a, b, c, e] = numbers(d, &x.dict, "BBox")[..] {
                        let steps = [Step::Move((a, b)), Step::Line((c, b)), Step::Line((c, e)), Step::Line((a, e)), Step::Close].map(|s| s.by(under.m)).to_vec();
                        Self::clip(&mut under, steps, false);
                    }
                    if empty(under.clip) || depth > 20 {
                        continue;
                    }
                    if st.blend || st.lettered {
                        self.cover(under.clip, &st);
                        self.lost.push(under.clip);
                    } else if st.soft || dict(d, &x.dict, "Group").is_some() && st.alphas[0] < 1.0 {
                        self.shoot(&st, res, base, draw, under.clip, Why::Glass);
                        self.lost.push(under.clip);
                    } else {
                        let own = dict(d, &x.dict, "Resources").unwrap_or(res).clone();
                        self.content(&x.get_plain_content().unwrap_or_default(), &own, under, depth + 1);
                    }
                }
                _ => {}
            }
        }
    }
    fn clip(st: &mut State, steps: Vec<Step>, odd: bool) {
        st.clip = meet(st.clip, extent(&steps).unwrap_or(st.clip));
        if !rectangle(&steps) {
            st.cuts.push(Rc::new(Cut { steps, odd }));
        }
    }
    fn look(&self, g: &Dictionary, st: &mut State) {
        let d = self.d;
        let f = |k: &str| get(d, g, k).and_then(|v| v.as_float().ok());
        st.pen.width = f("LW").unwrap_or(st.pen.width);
        st.pen.cap = f("LC").map_or(st.pen.cap, |v| v as i32);
        st.pen.join = f("LJ").map_or(st.pen.join, |v| v as i32);
        st.pen.miter = f("ML").unwrap_or(st.pen.miter);
        st.alphas = [f("ca").unwrap_or(st.alphas[0]), f("CA").unwrap_or(st.alphas[1])];
        if let [dash, from] = &list(d, g, "D")[..] {
            st.pen.dash = d.dereference(dash).ok().and_then(|a| a.1.as_array().ok()).map_or(vec![], |a| a.iter().filter_map(|v| v.as_float().ok()).collect());
            st.pen.from = from.as_float().unwrap_or(0.0);
        }
        if let [font, size] = &list(d, g, "Font")[..] {
            st.font = font.as_reference().ok();
            st.size = size.as_float().unwrap_or(0.0);
        }
        match get(d, g, "SMask") {
            Some(Object::Dictionary(_)) => st.soft = true,
            Some(_) => st.soft = false,
            None => {}
        }
        let blend = match get(d, g, "BM") {
            Some(Object::Array(a)) => a.first().and_then(|n| n.as_name().ok()),
            o => o.and_then(|n| n.as_name().ok()),
        };
        st.blend = blend.map_or(st.blend, |b| b != b"Normal" && b != b"Compatible");
    }

    fn path(&mut self, path: &[Step], op: &[u8], st: &State, res: &Dictionary, base: Mat) {
        let filled = !matches!(op, b"S" | b"s");
        let lined = !matches!(op, b"f" | b"F" | b"f*");
        let steps: Vec<Step> = path.iter().map(|p| p.by(st.m)).collect();
        let Some(area) = extent(&steps) else { return };
        if !lined && (area.2 - area.0 < 0.001 || area.3 - area.1 < 0.001) {
            // An area without any height is drawn as a line as thin as can be.
            let mut st = st.clone();
            st.pen = Pen { width: 0.0, dash: vec![], ..st.pen };
            (st.line, st.alphas[1]) = (st.fill, st.alphas[0]);
            return self.path(path, b"S", &st, res, base);
        }
        // Lines reach over their path, and further at sharp corners.
        let half = if lined { (st.pen.width * st.m[0].hypot(st.m[1]).max(st.m[2].hypot(st.m[3])) / 2.0).max(0.1) } else { 0.0 };
        let ink = wider(area, half);
        let area = wider(area, half * if st.pen.join == 0 { st.pen.miter.clamp(1.0, 4.0) } else { 1.0 } + 0.2);
        let edge = self.edge(st, ink);
        if matches!(edge, Edge::Gone) {
            return;
        }
        if st.blend || st.lettered {
            return self.cover(area, st);
        }
        // Not every reader draws lines well that are squeezed with their drawing.
        let squeezed = lined && !even(st.m);
        let pattern = filled && st.fill == Ink::Pattern || lined && st.line == Ink::Pattern;
        let cut = match edge {
            Edge::Free if !pattern && !st.soft && !squeezed => None,
            Edge::Cut(c) if !pattern && !st.soft && !squeezed => Some(c),
            _ => {
                let why = if pattern { Why::Gradient } else if st.soft { Why::Glass } else { Why::Shape };
                return self.shoot(st, res, base, &[&written(path), op].concat(), area, why);
            }
        };
        self.shape(steps, filled, lined, op.ends_with(b"*"), area, cut, st);
    }
    #[allow(clippy::too_many_arguments)]
    fn shape(&mut self, steps: Vec<Step>, filled: bool, lined: bool, odd: bool, area: Area, cut: Option<Rc<Cut>>, st: &State) {
        let scale = (st.m[0] * st.m[3] - st.m[1] * st.m[2]).abs().sqrt();
        let mut pen = st.pen.clone();
        pen.width *= scale;
        pen.dash.iter_mut().for_each(|v| *v *= scale);
        pen.from *= scale;
        let what = What::Path {
            steps,
            fill: filled.then_some(Paint { ink: st.fill, alpha: st.alphas[0] }),
            odd,
            stroke: lined.then_some((Paint { ink: st.line, alpha: st.alphas[1] }, pen)),
            area,
        };
        self.things.push(Thing { what, clip: st.clip, cut });
    }

    fn picture(&mut self, x: &Dictionary, id: Option<ObjectId>, draw: &[u8], st: &State, res: &Dictionary, base: Mat) {
        let area = hull(st.m, (0.0, 0.0, 1.0, 1.0));
        let edge = self.edge(st, area);
        if matches!(edge, Edge::Gone) {
            return;
        }
        if st.blend || st.lettered {
            return self.cover(area, st);
        }
        let d = self.d;
        let size = |x: &Dictionary| {
            let of = |k: &str| get(d, x, k).and_then(|v| v.as_i64().ok()).and_then(|v| u32::try_from(v).ok()).unwrap_or(0);
            (of("Width"), of("Height"))
        };
        let (mut w, mut h) = size(x);
        if w == 0 || h == 0 {
            return;
        }
        let stencil = get(d, x, "ImageMask").is_some_and(|m| matches!(m, Object::Boolean(true)));
        let pattern = stencil && st.fill == Ink::Pattern;
        // A rectangle cuts whole dots off. Anything else needs a picture of what is left.
        let hard = match &edge {
            Edge::Cut(c) => !rectangle(&c.steps),
            e => matches!(e, Edge::Hard),
        };
        if st.soft || pattern || hard {
            let why = if st.soft { Why::Glass } else if pattern { Why::Gradient } else { Why::Shape };
            return self.shoot(st, res, base, draw, area, why);
        }
        for k in ["SMask", "Mask"] {
            if let Some(Object::Stream(m)) = get(d, x, k) {
                let m = size(&m.dict);
                (w, h) = (w.max(m.0), h.max(m.1));
            }
        }
        // The picture alone, with a dot for each of its own.
        let (fw, fh) = (w as f32, h as f32);
        let part = match (&edge, invert(st.m)) {
            (Edge::Cut(_), Some(back)) => {
                let a = meet(hull(back, st.clip), (0.0, 0.0, 1.0, 1.0));
                ((a.0 * fw).floor(), (a.1 * fh).floor(), (a.2 * fw).ceil(), (a.3 * fh).ceil())
            }
            _ => (0.0, 0.0, fw, fh),
        };
        let whole = part == (0.0, 0.0, fw, fh);
        let ink = match st.fill {
            _ if !stencil => String::new(),
            Ink::Ask(n) => format!("{:?}{:?}", self.asks[n].space, self.asks[n].parts),
            i => format!("{i:?}"),
        };
        let ink = if whole { ink } else { format!("{ink}{part:?}") };
        let alone = State { m: [fw, 0.0, 0.0, fh, 0.0, 0.0], ..st.clone() };
        let (content, res) = self.again(&alone, res, ONE, draw, &|slot| slot.starts_with("fill"));
        let jpeg = id.filter(|_| whole).and_then(|id| photo(d, id));
        self.shots.push(Shot { cut: vec![], base: ONE, content, res, area: part, dots: Some(((part.2 - part.0) as u32, (part.3 - part.1) as u32)), key: id.map(|id| (id, ink)), jpeg });
        let m = mul([(part.2 - part.0) / fw, 0.0, 0.0, (part.3 - part.1) / fh, part.0 / fw, part.1 / fh], st.m);
        self.things.push(Thing { what: What::Picture { shot: self.shots.len() - 1, m, alpha: st.alphas[0] }, clip: st.clip, cut: None });
    }

    fn text(&mut self, arg: &[u8], tm: &mut Mat, st: &State, res: &Dictionary, base: Mat) {
        let Some((id, f)) = st.font.and_then(|id| Some((id, self.letters.font(self.d, id)?))) else { return };
        if st.size == 0.0 || st.wide == 0.0 {
            return;
        }
        let x = self.d.get_dictionary(id).cloned().unwrap_or_default();
        // Fonts of this kind draw their letters with instructions of their own.
        let drawn = f.kind == Kind::Type3;
        let unit = if drawn { numbers(self.d, &x, "FontMatrix").first().copied().unwrap_or(0.001) } else { 0.001 };
        let down = name(self.d, &x, "Encoding").ends_with("-V") || f.cmap.as_ref().is_some_and(|m| m.upright);
        if f.sealed() || f.wide() && down {
            // Nobody knows where these letters go without tables that the file leaves out.
            self.why.insert(Why::Letters);
            self.covers.push(st.clip);
            self.lost.push(st.clip);
            return;
        }
        let start = *tm;
        let m = mul(mul([st.size * st.wide, 0.0, 0.0, st.size, 0.0, st.rise], start), st.m);
        let (mut glyphs, mut pen, mut whole): (Vec<Glyph>, f32, bool) = (vec![], 0.0, true);
        let (mut area, mut ink): (Option<Area>, Option<Area>) = (None, None);
        for p in parts(arg) {
            let t = match p {
                Part::Number(n) => {
                    pen -= n / 1000.0;
                    continue;
                }
                Part::Text(t) => t,
            };
            for c in f.codes(&t) {
                let wide = f.width(c) * unit;
                let shape = if drawn { None } else { f.shape(c) };
                let outline = shape.and_then(|g| self.letters.outline(id, g));
                let text = f.text(c).unwrap_or_else(|| "\u{FFFD}".into());
                // Something that the font has no letter for still shows, often as a small box.
                whole &= outline.is_some() || text.chars().all(char::is_whitespace);
                let reach = outline.as_ref().and_then(|o| reach(o));
                let add = |to: &mut Option<Area>, a: Area| {
                    let a = (a.0 + pen, a.1, a.2 + pen, a.3);
                    *to = Some(to.map_or(a, |b| both(a, b)));
                };
                add(&mut area, (0.0, -0.05, wide, 0.7));
                reach.into_iter().for_each(|a| {
                    add(&mut area, a);
                    add(&mut ink, a);
                });
                glyphs.push(Glyph { shape: shape.filter(|_| reach.is_some()), text, at: pen, wide });
                pen += wide + (st.chars + if c == 32 && !f.wide() { st.words } else { 0.0 }) / st.size;
            }
        }
        *tm = mul([1.0, 0.0, 0.0, 1.0, pen * st.size * st.wide, 0.0], start);
        let Some(area) = area.map(|a| wider(hull(m, a), 0.3)) else { return };
        let edge = self.edge(st, ink.map_or(area, |a| hull(m, a)));
        if matches!(edge, Edge::Gone) {
            return;
        }
        let (filled, lined) = (st.mode % 4 != 1, matches!(st.mode % 4, 1 | 2));
        // Text for searching only stays unseen. What is drawn in another way gets its words like this too.
        let mut seen = st.mode % 4 != 3;
        let scale = (st.m[0] * st.m[3] - st.m[1] * st.m[2]).abs().sqrt();
        let width = st.pen.width * scale;
        let area = if lined { wider(area, width) } else { area };
        if seen && (st.blend || st.lettered) {
            self.cover(area, st);
        } else if seen {
            let pattern = filled && st.fill == Ink::Pattern || lined && st.line == Ink::Pattern;
            if drawn || !whole || pattern || st.soft || matches!(edge, Edge::Hard) || lined && !even(st.m) {
                let draw = [format!("BT {} Tm ", start.map(num).join(" ")).as_bytes(), arg, if arg.starts_with(b"[") { b" TJ ET" } else { b" Tj ET" }].concat();
                let why = if drawn || !whole { Why::Letters } else if pattern { Why::Gradient } else if st.soft { Why::Glass } else { Why::Shape };
                // Letters that are drawn by the file itself may be larger than their font says.
                self.shoot(st, res, base, &draw, if drawn { wider(area, 0.4 * (area.3 - area.1)) } else { area }, why);
                seen = false;
            } else if lined || matches!(edge, Edge::Cut(_)) {
                // Not every reader cuts letters or draws their outlines. A drawing of them looks the same everywhere.
                let steps = glyphs.iter().filter_map(|g| Some((self.letters.outline(id, g.shape?)?, mul([1.0, 0.0, 0.0, 1.0, g.at, 0.0], m)))).flat_map(|(o, m)| written_out(&o, m)).collect();
                let cut = if let Edge::Cut(c) = edge { Some(c) } else { None };
                self.shape(steps, filled, lined, false, area, cut, st);
                seen = false;
            }
        }
        let unseen = Paint { ink: Ink::Rgb([0; 3]), alpha: 0.0 };
        let line = Line {
            font: id,
            m,
            fill: if seen { Paint { ink: st.fill, alpha: st.alphas[0] } } else { unseen },
            glyphs,
            area,
        };
        if !self.join(&line, st) {
            self.things.push(Thing { what: What::Text(line), clip: st.clip, cut: None });
        }
    }
    /// Adds text to the one before, if it goes on in the same line and looks the same.
    fn join(&mut self, l: &Line, st: &State) -> bool {
        let Some(Thing { what: What::Text(o), clip, .. }) = self.things.last_mut() else { return false };
        let same = o.font == l.font && o.fill == l.fill && *clip == st.clip;
        let size = o.m[0].hypot(o.m[1]);
        if !same || o.glyphs.len() > 400 || (0..4).any(|i| (o.m[i] - l.m[i]).abs() > 1e-4 * size) {
            return false;
        }
        let (dx, dy) = (l.m[4] - o.m[4], l.m[5] - o.m[5]);
        let along = (dx * o.m[0] + dy * o.m[1]) / (size * size);
        let off = (dx * o.m[1] - dy * o.m[0]).abs() / size;
        let end = o.glyphs.last().map_or(0.0, |g| g.at + g.wide);
        if off > 0.005 * size || along < end - 0.3 || along > end + 3.0 {
            return false;
        }
        o.glyphs.extend(l.glyphs.iter().map(|g| Glyph { at: g.at + along, ..g.clone() }));
        o.area = both(o.area, l.area);
        true
    }
}
/// The data of a photo that any program shows with the right colours.
fn photo(d: &Document, id: ObjectId) -> Option<Vec<u8>> {
    let s = d.get_object(id).ok()?.as_stream().ok()?;
    let x = &s.dict;
    let one = match get(d, x, "Filter")? {
        Object::Name(n) => n == b"DCTDecode",
        Object::Array(a) => a.len() == 1 && a[0].as_name().is_ok_and(|n| n == b"DCTDecode"),
        _ => false,
    };
    if !one || ["SMask", "Mask", "Decode", "ImageMask"].iter().any(|k| x.has(k.as_bytes())) {
        return None;
    }
    let grey = match get(d, x, "ColorSpace")? {
        Object::Name(n) if n == b"DeviceRGB" => false,
        Object::Name(n) if n == b"DeviceGray" => true,
        Object::Array(a) if a.first()?.as_name().ok()? == b"ICCBased" => {
            // Other profiles have to be reckoned with, which PDFium does.
            let p = d.dereference(a.get(1)?).ok()?.1.as_stream().ok()?.get_plain_content().ok()?;
            let named = |t: &[u8]| p.windows(t.len()).any(|w| w == t);
            if !named(b"sRGB") && !named(b"s\0R\0G\0B") {
                return None;
            }
            false
        }
        _ => return None,
    };
    let j = image::codecs::jpeg::JpegDecoder::new(std::io::Cursor::new(&s.content)).ok()?;
    let kind = image::ImageDecoder::color_type(&j);
    (kind == if grey { image::ColorType::L8 } else { image::ColorType::Rgb8 }).then(|| s.content.clone())
}

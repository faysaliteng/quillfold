//! Finds pictures and drawings in a page's own data, and changes them there.
//! Everything else on the page keeps its bytes, as in `surgery`.
use crate::cut::{self, Font, Pen, Style};
use crate::file::Marks;
use crate::gradient::{self, Known, Paint};
use crate::surgery::{self, dict, floats, invert, mul, num, page_bytes, resources, scan, sub, Mat};
use anyhow::{anyhow, bail, Context, Result};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::ops::Range;
use std::rc::Rc;

/// Left, bottom, right, top on the page.
pub(crate) type Area = (f32, f32, f32, f32);

#[derive(Clone)]
pub(crate) struct Item {
    pub image: bool,
    /// Colours that run into each other. They fill the clipping around them, which is their shape.
    pub shading: bool,
    /// From the picture's unit square, or the drawing's own coordinates, to the page.
    pub ctm: Mat,
    /// The part that can be seen. Empty if left > right.
    pub seen: Area,
    pub full: Area,
    /// How solid it is: 1 hides what is behind it.
    pub alpha: f32,
    pub clip: Clipping,
    /// How many pieces of text are drawn after it.
    pub texts: usize,
    /// How this program described the shape when it drew it.
    pub shape: Option<Rc<str>>,
    /// Whether it has an area with a colour, and the colours of a shading if they can be told.
    pub filled: bool,
    pub paint: Option<Rc<Known>>,
    /// The box around the clipping that can be changed.
    pub hole: Option<Area>,
    /// The group that it is drawn in, 0 for the page itself, and the operator of the page that draws it.
    pub home: usize,
    pub top: usize,
}

/// Whether a clipping hides a part of an object, and whether that can be taken away without touching anything else.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Clipping {
    No,
    Loose,
    Fixed,
}
/// The box around a clipping on the page, and whether it is just that box.
type Edge = (Area, bool);
fn cuts(e: &Edge, a: Area) -> bool {
    const ROOM: f32 = 0.5;
    !e.1 || !within(a, (e.0 .0 - ROOM, e.0 .1 - ROOM, e.0 .2 + ROOM, e.0 .3 + ROOM))
}

/// An object taken out of a page: a form in page coordinates, and what it needs from the file that it came from.
/// Without `parts`, it can only go back into the same file.
#[derive(Clone)]
pub(crate) struct Loose {
    pub form: Stream,
    pub parts: HashMap<ObjectId, Object>,
    pub full: Area,
}
impl Loose {
    /// Collects everything that the form refers to.
    pub fn pack(&mut self, d: &Document) {
        let mut todo = vec![Object::Dictionary(self.form.dict.clone())];
        while let Some(o) = todo.pop() {
            match o {
                Object::Reference(id) if !self.parts.contains_key(&id) => {
                    if let Ok(x) = d.get_object(id) {
                        self.parts.insert(id, x.clone());
                        todo.push(x.clone());
                    }
                }
                Object::Array(a) => todo.extend(a),
                Object::Dictionary(k) => todo.extend(k.into_iter().filter(|(k, _)| k != b"Parent" && k != b"StructParent" && k != b"StructParents").map(|(_, v)| v)),
                Object::Stream(s) => todo.push(Object::Dictionary(s.dict)),
                _ => {}
            }
        }
    }
    /// Puts it into a file, and returns the number of the form.
    pub fn unpack(&self, d: &mut Document) -> ObjectId {
        fn point(o: &mut Object, new: &HashMap<ObjectId, ObjectId>) {
            match o {
                Object::Reference(id) => *id = *new.get(id).unwrap_or(id),
                Object::Array(a) => a.iter_mut().for_each(|o| point(o, new)),
                Object::Dictionary(k) => k.iter_mut().for_each(|(_, o)| point(o, new)),
                Object::Stream(s) => s.dict.iter_mut().for_each(|(_, o)| point(o, new)),
                _ => {}
            }
        }
        let new: HashMap<ObjectId, ObjectId> = self.parts.keys().map(|id| (*id, d.new_object_id())).collect();
        for (id, o) in &self.parts {
            let mut o = o.clone();
            point(&mut o, &new);
            d.objects.insert(new[id], o);
        }
        let mut form = Object::Stream(self.form.clone());
        point(&mut form, &new);
        d.add_object(form)
    }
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
    /// The same, in this part of the place.
    Fit(u32, u32, Vec<u8>, Mat),
    Alpha(f32),
    /// Fills it like this, on a page that is displayed like that.
    Paint(Paint, crate::Geo),
    /// Shows only what lies in this area of the page.
    Clip(Area),
    /// Shows only what lies in an outline. It is asked for with the matrix from the page to the place where it is written.
    Within(Rc<dyn Fn(Mat) -> String>),
    /// Shows all of it again.
    Unclip,
    /// Moves and sizes its clipping on the page, and leaves the object where it is.
    Reclip(Mat),
    /// Leaves it there, and hands out a copy.
    Lift,
    /// Draws another object instead, this solid.
    Put(Loose, f32),
    /// Leaves it there, and draws others right behind it (`true`) or in front of it.
    Beside(Vec<Loose>, bool),
    /// The same, but behind or in front of the whole group of the page that it is in.
    Around(Vec<Loose>, bool),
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
    /// What was set on this level, so that it can be set again. The same without its clippings, and only those with their places.
    log: Vec<u8>,
    bare: Vec<u8>,
    only: Vec<u8>,
    clips: Vec<Edge>,
    text: Style,
    alpha: f32,
    /// The colour of areas and the space that it is told in, as far as they are known.
    fill: Option<[u8; 3]>,
    space: Option<&'static str>,
}
impl Level {
    /// Enters all levels but the first, with their settings.
    fn enter(levels: &[Level], out: &mut Vec<u8>) {
        for l in &levels[1..] {
            out.extend(b"q\n");
            out.extend(&l.log);
        }
    }
    fn clipped(&self) -> bool {
        self.bare.len() < self.log.len()
    }
}

/// The innermost level with a clipping that hides something of an object, and the box around that clipping.
fn hole(levels: &[Level], full: Area) -> Option<(usize, Area)> {
    (0..levels.len()).rev().find_map(|k| {
        let own = &levels[k].clips[if k == 0 { 0 } else { levels[k - 1].clips.len() }..];
        own.iter().any(|e| cuts(e, full)).then(|| (k, own.iter().fold(ANYWHERE, |a, e| meet(a, e.0))))
    })
}

struct Walk<'a, 'c> {
    d: &'a mut Document,
    decide: &'a mut dyn FnMut(&Item) -> Result<Change>,
    names: usize,
    /// Treats a group with a single object as that object, so that it can move with its group.
    whole: bool,
    cut: Option<Cut<'c>>,
    page: ObjectId,
    /// How solid the stream as a whole is drawn.
    alpha: f32,
    lifted: Vec<Loose>,
    /// The clippings around the stream as a whole.
    outer: Vec<Edge>,
    /// The pieces of text so far.
    texts: usize,
    /// How many streams were read, which of them this is, and the operator of the page that it belongs to.
    homes: usize,
    home: usize,
    top: usize,
    /// Whether the stream belongs to a group that is see-through as a whole.
    faint: bool,
    /// What has to be drawn behind or in front of that operator.
    wait: Option<(Vec<Loose>, bool)>,
}

impl<'a, 'c> Walk<'a, 'c> {
    fn new(d: &'a mut Document, decide: &'a mut dyn FnMut(&Item) -> Result<Change>, page: ObjectId, cut: Option<Cut<'c>>) -> Self {
        Walk { d, decide, names: 0, whole: cut.is_none(), cut, page, alpha: 1.0, lifted: vec![], outer: vec![], texts: 0, homes: 0, home: 0, top: 0, faint: false, wait: None }
    }
}
impl Walk<'_, '_> {
    /// The only thing that a form draws, if there is only one.
    fn single(&mut self, s: &[u8], res: &Dictionary, base: Mat, clip: Area, depth: usize, edge: Option<Edge>) -> Option<Item> {
        if scan(s).iter().any(|o| o.name == b"BT") {
            return None;
        }
        let mut all = vec![];
        let mut decide = |i: &Item| {
            all.push(i.clone());
            Ok(Change::Keep)
        };
        Walk { alpha: self.alpha, texts: self.texts, outer: edge.into_iter().collect(), ..Walk::new(&mut *self.d, &mut decide, self.page, None) }.stream(s, &mut res.clone(), base, clip, depth, self.page).ok()?;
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

    /// A form with a single object after a change to that object, with room for all of it.
    fn wider(&mut self, (mut o, inside, mut r, m): (Stream, Vec<u8>, Dictionary, Mat), f: Area, depth: usize, owner: ObjectId, change: &dyn Fn() -> Change) -> Result<ObjectId> {
        let mut all = |_: &Item| Ok(change());
        let new = Walk { alpha: self.alpha, ..Walk::new(&mut *self.d, &mut all, self.page, None) }.stream(&inside, &mut r, m, ANYWHERE, depth + 1, owner)?;
        let old: Vec<f32> = o.dict.get(b"BBox").ok().and_then(|m| self.d.dereference(m).ok()).and_then(|m| m.1.as_array().ok()).map(|a| a.iter().filter_map(|n| n.as_float().ok()).collect()).unwrap_or_default();
        if let (&[l, b, r, t], Some(back)) = (old.as_slice(), invert(m)) {
            let a = join((l.min(r), b.min(t), l.max(r), b.max(t)), hull(back, &corners(f.0, f.1, f.2, f.3)));
            o.dict.set("BBox", [a.0 - 1.0, a.1 - 1.0, a.2 + 1.0, a.3 + 1.0].map(Object::from).to_vec());
        }
        Ok(surgery::copy_form(self.d, &o, new.unwrap_or(inside), r))
    }

    /// Draws others between two operators, outside of all levels. Returns whether the stream has to become a level of its own.
    fn between(&mut self, list: Vec<Loose>, levels: &[Level], base: Mat, stray: bool, x: &mut Dictionary, out: &mut Vec<u8>) -> Result<bool> {
        // A clipping on the lowest level is only left behind if that level is one that can be closed.
        let wrap = list.iter().any(|l| levels[0].clips.iter().any(|e| cuts(e, l.full)));
        if wrap && stray {
            bail!("A clipping belongs to the page as a whole, so the order cannot be changed here.");
        }
        let low = !wrap as usize;
        let inv = invert(if wrap { base } else { levels[0].ctm }).ok_or_else(|| anyhow!("This page uses a scale that cannot be edited."))?;
        out.extend(b"\nQ".repeat(levels.len() - low));
        for l in list {
            let id = l.unpack(self.d);
            out.extend(format!("\nq {} cm /{} Do Q\n", inv.map(num).join(" "), self.add(x, id)).bytes());
        }
        for l in &levels[low..] {
            out.extend(b"q\n");
            out.extend(&l.log);
        }
        Ok(wrap)
    }

    /// A name for a setting of how solid things are.
    fn solid(&mut self, res: &mut Dictionary, alpha: f32) -> String {
        let mut g = sub(self.d, res, b"ExtGState");
        loop {
            self.names += 1;
            let n = format!("PkSolid{}", self.names);
            if !g.has(n.as_bytes()) {
                g.set(n.clone(), dictionary! { "Type" => "ExtGState", "ca" => alpha, "CA" => alpha });
                res.set("ExtGState", g);
                return n;
            }
        }
    }
    /// A copy of an object with its settings, as a form in page coordinates.
    fn lift(&mut self, (base, clip): (Mat, Area), levels: &[Level], bytes: &[u8], res: &Dictionary, x: &Dictionary, full: Area) -> Loose {
        let mut res = res.clone();
        res.set("XObject", x.clone());
        // It may land where other settings are in force.
        let mut s = b"q 0 g 0 G 1 w 0 J 0 j [] 0 d\n".to_vec();
        if clip != ANYWHERE {
            let c = clip;
            s.extend(format!("{} re W n\n", [c.0, c.1, c.2 - c.0, c.3 - c.1].map(num).join(" ")).bytes());
        }
        if self.alpha < 1.0 {
            let n = self.solid(&mut res, self.alpha);
            s.extend(format!("/{n} gs\n").bytes());
        }
        s.extend(format!("{} cm\n", base.map(num).join(" ")).bytes());
        s.extend(&levels[0].log);
        Level::enter(levels, &mut s);
        s.extend(bytes);
        s.extend(b"\nQ".repeat(levels.len()));
        // Only what it uses goes along.
        let used: HashSet<Vec<u8>> = scan(&s).iter().flat_map(|o| &o.args).filter(|a| s[a.start] == b'/').map(|a| s[a.start + 1..a.end].to_vec()).collect();
        let mut kept = Dictionary::new();
        for key in ["XObject", "ExtGState", "ColorSpace", "Pattern", "Shading", "Font", "Properties"] {
            let all: Dictionary = sub(self.d, &res, key.as_bytes()).into_iter().filter(|(k, _)| used.contains(k)).collect();
            if !all.is_empty() {
                kept.set(key, all);
            }
        }
        let b = [full.0 - 1.0, full.1 - 1.0, full.2 + 1.0, full.3 + 1.0].map(Object::from).to_vec();
        let mut form = Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => b, "Resources" => kept }, s);
        let _ = form.compress();
        Loose { form, parts: HashMap::new(), full }
    }

    fn item(&self, l: &Level, image: bool, full: Area) -> Item {
        let has = |list: &[Edge]| list.iter().any(|e| cuts(e, full));
        let clip = if has(&l.clips) { Clipping::Loose } else if has(&self.outer) { Clipping::Fixed } else { Clipping::No };
        Item { image, shading: false, ctm: l.ctm, seen: meet(full, l.clip), full, alpha: l.alpha, clip, texts: self.texts, shape: None, filled: false, paint: None, hole: None, home: 0, top: 0 }
    }
    /// Returns the new content, or nothing if it stays as it was.
    fn stream(&mut self, s: &[u8], res: &mut Dictionary, base: Mat, clip: Area, depth: usize, owner: ObjectId) -> Result<Option<Vec<u8>>> {
        let ops = scan(s);
        let mut x = sub(self.d, res, b"XObject");
        let props = sub(self.d, res, b"Properties");
        let mut out: Vec<u8> = Vec::with_capacity(s.len() + 64);
        let (mut copied, mut changed) = (0, false);
        let mut levels = vec![Level { ctm: base, clip, width: 1.0, log: vec![], bare: vec![], only: vec![], clips: vec![], text: Style::default(), alpha: self.alpha, fill: (depth == 0).then_some([0; 3]), space: Some("gray") }];
        // Whether the content closes a level that it never opened, and whether all of it has to become a level of its own.
        let (mut stray, mut wrap) = (false, false);
        let mut pen = Pen::default();
        let fonts = sub(self.d, res, b"Font");
        let solids = sub(self.d, res, b"ExtGState");
        let mut known: HashMap<Vec<u8>, Option<Font>> = HashMap::new();
        let mut paints: HashMap<Vec<u8>, Option<Rc<Known>>> = HashMap::new();
        // The numbers of the marked pieces that are open.
        let mut numbers: Vec<Option<i64>> = vec![];
        let mut labels: Vec<Option<Range<usize>>> = vec![];
        let mut inline = None;
        // The path that is being built: where it starts, its shapes with their bytes and points, and whether it will clip.
        let mut start = 0;
        let mut shapes: Vec<(Range<usize>, Vec<(f32, f32)>)> = vec![];
        let mut clips: Option<&[u8]> = None;

        for (k, op) in ops.iter().enumerate() {
            if depth == 0 {
                self.top = k;
            }
            let name = op.name.as_slice();
            let top = levels.last_mut().unwrap();
            let v = floats(s, op);
            let mut found: Option<(Item, Range<usize>)> = None;
            // Bytes that take the place of this operator, because something was taken out.
            let mut less: Option<(Range<usize>, Vec<u8>)> = None;
            // A form with a single object: the form, its content and resources, and its matrix.
            let mut inner: Option<(Stream, Vec<u8>, Dictionary, Mat)> = None;
            let mut clipped_in = false;
            pen.follow(&mut top.text, s, op);
            match name {
                b"BT" => self.texts += 1,
                b"q" => {
                    let l = Level { log: vec![], bare: vec![], only: vec![], ..top.clone() };
                    levels.push(l);
                }
                b"Q" => {
                    if levels.len() > 1 {
                        levels.pop();
                    } else {
                        stray = true;
                    }
                }
                b"cm" | b"w" | b"J" | b"j" | b"M" | b"d" | b"ri" | b"i" | b"gs" | b"CS" | b"cs" | b"SC" | b"SCN" | b"sc" | b"scn" | b"G" | b"g" | b"RG" | b"rg" | b"K" | b"k" | b"Tc" | b"Tw" | b"Tz" | b"TL" | b"Tf" | b"Tr" | b"Ts" => {
                    let set = &s[op.all.clone()];
                    for l in [&mut top.log, &mut top.bare].into_iter().chain((name == b"cm").then_some(&mut top.only)) {
                        l.extend(set);
                        l.push(b'\n');
                    }
                    if let (b"cm", Ok(m)) = (name, Mat::try_from(v.as_slice())) {
                        top.ctm = mul(m, top.ctm);
                    }
                    if let Some(space) = match name { b"g" => Some("gray"), b"rg" => Some("rgb"), b"k" => Some("cmyk"), _ => None } {
                        (top.space, top.fill) = (Some(space), gradient::to_rgb(space, &v));
                    }
                    if name == b"cs" {
                        let n = op.args.last().map_or(&s[..0], |a| &s[a.start + 1..a.end]);
                        top.space = gradient::space(self.d, &Object::Name(n.to_vec())).or_else(|| gradient::space(self.d, sub(self.d, res, b"ColorSpace").get(n).ok()?));
                        top.fill = top.space.map(|_| [0; 3]);
                    }
                    if matches!(name, b"sc" | b"scn") {
                        top.fill = top.space.and_then(|n| gradient::to_rgb(n, &v));
                    }
                    if let (b"w", Some(w)) = (name, v.first()) {
                        top.width = *w;
                    }
                    if name == b"gs" {
                        let g = |key: &[u8]| op.args.last().and_then(|a| dict(self.d, solids.get(&s[a.start + 1..a.end]).ok()?)?.get(key).ok()?.as_float().ok());
                        top.alpha = g(b"ca").unwrap_or(top.alpha);
                        top.width = g(b"LW").unwrap_or(top.width);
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
                    // A line that is stretched is wider in one direction than in the other.
                    let (e, g) = if stroke { (top.width * m[0].hypot(m[2]) / 2.0, top.width * m[1].hypot(m[3]) / 2.0) } else { (0.0, 0.0) };
                    let list: Vec<(Range<usize>, Area)> = shapes.iter().map(|q| (q.0.clone(), hull(m, &q.1))).map(|(r, a)| (r, (a.0 - e, a.1 - g, a.2 + e, a.3 + g))).collect();
                    let at = start..op.all.end;
                    if let Some(c) = &mut self.cut {
                        less = cut::path(s, &list, name, m, c.boxes, &mut c.touched).map(|new| (at, new));
                    } else {
                        let full = list.iter().map(|q| q.1).fold(NOWHERE, join);
                        let filled = !matches!(name, b"S" | b"s");
                        let paint = top.fill.filter(|_| filled).map(|c| Rc::new(Known::plain(c)));
                        found = Some((Item { filled, paint, ..self.item(top, false, full) }, at));
                    }
                }
                b"Tj" | b"TJ" | b"'" | b"\"" => {
                    if let Some(c) = &mut self.cut {
                        let f = known.entry(top.text.font.clone()).or_insert_with_key(|k| dict(self.d, fonts.get(k).ok()?).and_then(|f| Font::new(self.d, f, c.standard)));
                        less = pen.show(&mut top.text, f.as_ref(), s, op, top.ctm, c.boxes, &mut c.touched).map(|new| (op.all.clone(), new));
                    }
                }
                b"sh" if self.cut.is_none() => {
                    let full = meet(top.clip, (-2e4, -2e4, 2e4, 2e4));
                    let key = op.args.last().map(|a| s[a.start + 1..a.end].to_vec()).unwrap_or_default();
                    let paint = paints.entry(key).or_insert_with_key(|k| gradient::read(self.d, dict(self.d, sub(self.d, res, b"Shading").get(k).ok()?)?).map(Rc::new)).clone();
                    found = Some((Item { shading: true, clip: Clipping::Fixed, filled: paint.is_some(), paint, ..self.item(top, false, full) }, op.all.clone()));
                }
                b"BI" => inline = Some(op.all.start),
                b"ID" => {
                    if let Some(from) = inline.take() {
                        let full = hull(top.ctm, &corners(0.0, 0.0, 1.0, 1.0));
                        found = Some((self.item(top, true, full), from..op.all.end));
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
                            found = Some((self.item(top, true, full), op.all.clone()));
                        }
                        Some(b"Form") if depth < 12 => {
                            let list = |k: &[u8]| -> Vec<f32> { o.dict.get(k).ok().and_then(|m| self.d.dereference(m).ok()).and_then(|m| m.1.as_array().ok()).map(|a| a.iter().filter_map(|n| n.as_float().ok()).collect()).unwrap_or_default() };
                            let m = Mat::try_from(list(b"Matrix").as_slice()).map_or(top.ctm, |m| mul(m, top.ctm));
                            let frame = match list(b"BBox").as_slice() {
                                &[l, b, r, t] => Some((hull(m, &corners(l, b, r, t)), true)),
                                _ => None,
                            };
                            let edge = frame.map_or(top.clip, |f| meet(top.clip, f.0));
                            let mut r = o.dict.get(b"Resources").ok().and_then(|r| dict(self.d, r)).cloned().unwrap_or_else(|| res.clone());
                            let inside = o.get_plain_content().unwrap_or_default();
                            let was_alpha = std::mem::replace(&mut self.alpha, top.alpha);
                            let shape = if self.whole { note(self.d, &o) } else { None };
                            if shape.is_some() {
                                // The room around it in the box of the form is not part of the shape.
                                let full = hull(m, &corners_of(&list(b"BBox")));
                                found = Some((Item { ctm: m, shape, ..self.item(top, false, full) }, op.all.clone()));
                            } else if let Some(mut i) = if self.whole { self.single(&inside, &r, m, edge, depth + 1, frame) } else { None } {
                                if !i.shading {
                                    let here = self.item(top, false, i.full).clip;
                                    clipped_in = i.clip != Clipping::No;
                                    i.clip = if clipped_in { Clipping::Loose } else { here };
                                }
                                inner = Some((o.clone(), inside, r, m));
                                found = Some((i, op.all.clone()));
                            } else if let Some(data) = {
                                let n = self.outer.len();
                                self.outer.extend(top.clips.iter().copied().chain(frame));
                                self.homes += 1;
                                let home = std::mem::replace(&mut self.home, self.homes);
                                let faint = self.faint;
                                self.faint |= o.dict.has(b"Group") && top.alpha < 1.0;
                                let data = self.stream(&inside, &mut r, m, edge, depth + 1, was);
                                (self.home, self.faint) = (home, faint);
                                self.outer.truncate(n);
                                data?
                            } {
                                let id = surgery::copy_form(self.d, &o, data, r);
                                let n = self.add(&mut x, id);
                                if let Some(c) = &mut self.cut {
                                    c.moved.insert((self.page, was), id);
                                }
                                less = Some((op.all.clone(), format!("/{n} Do").into_bytes()));
                            }
                            self.alpha = was_alpha;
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
            if let Some((l, _)) = self.wait.take_if(|w| depth == 0 && w.1) {
                out.extend(&s[copied..op.all.start]);
                (copied, changed) = (op.all.start, true);
                wrap |= self.between(l, &levels, base, stray, &mut x, &mut out)?;
            }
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
            if let Some((mut item, at)) = found {
                // It may be in the form that this draws.
                let deep = item.hole.is_some();
                if !deep && item.clip == Clipping::Loose && !item.shading {
                    item.hole = hole(&levels, item.full).map(|h| h.1);
                }
                (item.home, item.top) = (self.home, self.top);
                let change = match (self.decide)(&item)? {
                    // The operator of the page does it when it is its turn.
                    Change::Around(l, behind) if depth > 0 => {
                        self.wait = Some((l, behind));
                        Change::Keep
                    }
                    Change::Around(l, behind) => Change::Beside(l, behind),
                    c => c,
                };
                if let Change::Lift = change {
                    let l = self.lift((base, clip), &levels, &s[at.clone()], res, &x, item.full);
                    self.lifted.push(l);
                }
                if self.faint && matches!(change, Change::Beside(..)) {
                    bail!("This belongs to a see-through group in the file, so its order has to stay.");
                }
                let acted = !matches!(change, Change::Keep | Change::Lift);
                if acted {
                    // A label that starts inside the replaced bytes cannot exist, so everything up to here can be copied.
                    out.extend(&s[copied..at.start]);
                    copied = at.end;
                    changed = true;
                    if matches!(change, Change::Drop | Change::Picture(..) | Change::Fit(..)) {
                        silence(&mut out, &mut labels);
                    }
                    if let Some(c) = &mut self.cut {
                        c.marks.extend(numbers.iter().flatten().map(|n| (owner, *n)));
                    }
                }
                match change {
                    Change::Keep | Change::Drop | Change::Lift => {}
                    Change::Fit(w, h, rgba, m) => {
                        let id = picture(self.d, w, h, &rgba)?;
                        let n = self.add(&mut x, id);
                        out.extend(format!("q {} cm /{n} Do Q", m.map(num).join(" ")).bytes());
                    }
                    Change::Alpha(a) => {
                        let n = self.solid(res, a);
                        out.extend(format!("q /{n} gs\n").bytes());
                        out.extend(&s[at]);
                        out.extend(b"\nQ\n");
                    }
                    Change::Clip(a) => {
                        let back = invert(levels.last().unwrap().ctm).ok_or_else(|| anyhow!("This object uses a scale that cannot be edited."))?;
                        let p: Vec<String> = corners(a.0, a.1, a.2, a.3).iter().map(|&(x, y)| [x * back[0] + y * back[2] + back[4], x * back[1] + y * back[3] + back[5]].map(num).join(" ")).collect();
                        out.extend(format!("q {} m {} l {} l {} l h W n\n", p[0], p[1], p[2], p[3]).bytes());
                        out.extend(&s[at]);
                        out.extend(b"\nQ\n");
                    }
                    Change::Within(outline) => {
                        let back = invert(levels.last().unwrap().ctm).ok_or_else(|| anyhow!("This object uses a scale that cannot be edited."))?;
                        out.extend(format!("q {} W n\n", outline(back)).bytes());
                        out.extend(&s[at]);
                        out.extend(b"\nQ\n");
                    }
                    Change::Unclip => {
                        if clips.is_some() {
                            bail!("This drawing also limits what is shown around it, so its clipping has to stay.");
                        }
                        let mut own = s[at].to_vec();
                        if let Some(form) = inner.take().filter(|_| clipped_in) {
                            let id = self.wider(form, item.full, depth, owner, &|| Change::Unclip)?;
                            own = format!("/{} Do", self.add(&mut x, id)).into_bytes();
                        }
                        // The lowest level cannot be left unless everything is put into another one.
                        let low = !levels[0].clipped() as usize;
                        if low == 0 {
                            if stray {
                                bail!("This clipping belongs to the page as a whole and has to stay.");
                            }
                            wrap = true;
                        }
                        if levels.iter().any(Level::clipped) {
                            let these = &levels[low..];
                            out.extend(b"\nQ".repeat(these.len()));
                            out.extend(b"\nq\n");
                            these.iter().for_each(|l| out.extend(&l.bare));
                            out.extend(own);
                            out.extend(b"\nQ\n");
                            for l in these {
                                out.extend(b"q\n");
                                out.extend(&l.log);
                            }
                            end_path(&mut shapes, &mut clips);
                            continue;
                        }
                        out.extend(own);
                    }
                    Change::Reclip(t) => {
                        if clips.is_some() {
                            bail!("This drawing also limits what is shown around it, so its clipping has to stay.");
                        }
                        if let Some(form) = inner.take().filter(|_| deep) {
                            let id = self.wider(form, item.full, depth, owner, &|| Change::Reclip(t))?;
                            out.extend(format!("/{} Do", self.add(&mut x, id)).bytes());
                        } else {
                            let (k, _) = hole(&levels, item.full).ok_or_else(|| anyhow!("This clipping cannot be changed. It can only be removed."))?;
                            if k == 0 {
                                if stray {
                                    bail!("This clipping belongs to the page as a whole and has to stay.");
                                }
                                wrap = true;
                            }
                            // Leave the levels from there on, set the clipping in its new place, go back to the old
                            // coordinates for everything else, and enter the levels again for what follows.
                            let floor = if k == 0 { base } else { levels[k - 1].ctm };
                            let no = || anyhow!("This object uses a scale that cannot be edited.");
                            let to = mul(mul(floor, t), invert(floor).ok_or_else(no)?);
                            let back = mul(floor, invert(mul(levels[k].ctm, t)).ok_or_else(no)?);
                            let these = &levels[k..];
                            out.extend(b"\nQ".repeat(these.len()));
                            out.extend(format!("\nq {} cm\n", to.map(num).join(" ")).bytes());
                            out.extend(&these[0].only);
                            out.extend(format!("{} cm\n", back.map(num).join(" ")).bytes());
                            out.extend(&these[0].bare);
                            Level::enter(these, &mut out);
                            out.extend(&s[at]);
                            out.extend(b"\nQ".repeat(these.len()));
                            for l in these {
                                out.extend(b"\nq\n");
                                out.extend(&l.log);
                            }
                            end_path(&mut shapes, &mut clips);
                            continue;
                        }
                    }
                    Change::Paint(g, geo) => {
                        if let Some((o, inside, mut r, m)) = inner.take() {
                            let mut all = |_: &Item| Ok(Change::Paint(g.clone(), geo));
                            let new = Walk { alpha: self.alpha, ..Walk::new(&mut *self.d, &mut all, self.page, None) }.stream(&inside, &mut r, m, item.seen, depth + 1, owner)?;
                            let id = surgery::copy_form(self.d, &o, new.unwrap_or(inside), r);
                            out.extend(format!("/{} Do", self.add(&mut x, id)).bytes());
                        } else {
                            let ctm = levels.last().unwrap().ctm;
                            let mut all = sub(self.d, res, b"Shading");
                            let mut called = |sh: Dictionary| {
                                let n = (1..).map(|n| format!("Blend{n}")).find(|n| !all.has(n.as_bytes())).unwrap();
                                all.set(n.clone(), sh);
                                n
                            };
                            if item.shading {
                                let old = op.args.last().and_then(|a| dict(self.d, sub(self.d, res, b"Shading").get(&s[a.start + 1..a.end]).ok()?).cloned()).unwrap_or_default();
                                let (new, m) = gradient::instead(self.d, &old, &g, ctm, item.full, &geo)?;
                                out.extend(format!("q {} cm /{} sh Q", m.map(num).join(" "), called(new)).bytes());
                            } else {
                                let inv = invert(ctm).ok_or_else(|| anyhow!("This object uses a scale that cannot be edited."))?;
                                let path = String::from_utf8_lossy(&s[start..shapes.last().map_or(start, |q| q.0.end)]).into_owned();
                                let points = shapes.iter().flat_map(|q| &q.1).map(|p| hull(ctm, &[*p])).map(|a| (a.0, a.1)).collect();
                                let rule = if name.ends_with(b"*") { "*" } else { "" };
                                out.extend(gradient::fill(&g, &path, rule, points, &geo, inv, &mut called).bytes());
                                if matches!(name, b"B" | b"B*" | b"b" | b"b*") {
                                    out.extend(format!("{path} {}", if name[0] == b'b' { "s" } else { "S" }).bytes());
                                }
                            }
                            res.set("Shading", all);
                        }
                    }
                    Change::Beside(l, true) => {
                        wrap |= self.between(l, &levels, base, stray, &mut x, &mut out)?;
                        out.extend(&s[at]);
                    }
                    Change::Beside(l, false) => {
                        // A drawing that also clips does so only after the others.
                        match (clips, shapes.last()) {
                            (Some(_), Some(q)) => {
                                out.extend(&s[start..q.0.end]);
                                out.push(b' ');
                                out.extend(name);
                            }
                            _ => out.extend(&s[at]),
                        }
                        wrap |= self.between(l, &levels, base, stray, &mut x, &mut out)?;
                    }
                    Change::Around(..) => unreachable!(),
                    Change::Put(l, alpha) => {
                        clip_on(&mut out);
                        let inv = invert(levels[0].ctm).ok_or_else(|| anyhow!("This page uses a scale that cannot be edited."))?;
                        out.extend(b"\nQ".repeat(levels.len() - 1));
                        // What a person has clipped stays clipped, whatever it looks like now.
                        let kept: Vec<u8> = if item.clip == Clipping::Loose { levels[1..].iter().flat_map(|l| l.only.clone()).collect() } else { vec![] };
                        let inv = if kept.is_empty() { inv } else { invert(levels.last().unwrap().ctm).ok_or_else(|| anyhow!("This object uses a scale that cannot be edited."))? };
                        let id = l.unpack(self.d);
                        let n = self.add(&mut x, id);
                        let g = if alpha < 1.0 { format!("/{} gs ", self.solid(res, alpha)) } else { String::new() };
                        out.extend(b"\nq ");
                        out.extend(&kept);
                        out.extend(format!("{} cm {g}/{n} Do Q\n", inv.map(num).join(" ")).bytes());
                        Level::enter(&levels, &mut out);
                        end_path(&mut shapes, &mut clips);
                        continue;
                    }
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
                        Level::enter(&levels, &mut out);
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
                    let near = |a: f32, b: f32| (a - b).abs() < 0.05;
                    let square = shapes.len() == 1 && (4..6).contains(&shapes[0].1.len()) && {
                        let q: Vec<Area> = shapes[0].1.iter().map(|p| hull(top.ctm, &[*p])).collect();
                        q.iter().all(|p| (near(p.0, area.0) || near(p.0, area.2)) && (near(p.1, area.1) || near(p.1, area.3)))
                    };
                    top.clips.push((area, square));
                    if let Some(q) = shapes.last() {
                        for l in [&mut top.log, &mut top.only] {
                            l.extend(&s[start..q.0.end]);
                            l.push(b' ');
                            l.extend(w);
                            l.extend(b" n\n");
                        }
                    }
                }
                end_path(&mut shapes, &mut clips);
            }
            if let Some((l, _)) = self.wait.take_if(|_| depth == 0) {
                out.extend(&s[copied..op.all.end]);
                (copied, changed) = (op.all.end, true);
                wrap |= self.between(l, &levels, base, stray, &mut x, &mut out)?;
            }
        }
        if !changed {
            return Ok(None);
        }
        out.extend(&s[copied..]);
        if wrap {
            if stray {
                bail!("This clipping belongs to the page as a whole and has to stay.");
            }
            out.splice(0..0, *b"q\n");
            // Levels that were left open are closed too, or ours would not be the one that ends here.
            out.extend(b"\nQ".repeat(levels.len()));
        }
        if !x.is_empty() {
            res.set("XObject", x);
        }
        Ok(Some(out))
    }
}

fn corners_of(b: &[f32]) -> [(f32, f32); 4] {
    match b {
        &[l, b, r, t] => corners(l + 1.0, b + 1.0, r - 1.0, t - 1.0),
        _ => corners(0.0, 0.0, 0.0, 0.0),
    }
}
/// The description that this program keeps with a shape.
fn note(d: &Document, form: &Stream) -> Option<Rc<str>> {
    let p = dict(d, dict(d, form.dict.get(b"PieceInfo").ok()?)?.get(b"Quillfold").ok()?)?;
    Some(String::from_utf8(p.get(b"Private").ok()?.as_str().ok()?.to_vec()).ok()?.into())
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
    items_of(&mut load(pdf)?, page)
}
pub(crate) fn load(pdf: &[u8]) -> Result<Document> {
    Document::load_mem(pdf).context("This document has a structure that cannot be read.")
}
/// The same for a document that has been read already. It stays as it is.
pub(crate) fn items_of(d: &mut Document, page: usize) -> Result<Vec<Item>> {
    let id = page_id(d, page)?;
    let (mut res, data) = (resources(d, id), page_bytes(d, id));
    let mut out = vec![];
    let mut decide = |i: &Item| {
        out.push(i.clone());
        Ok(Change::Keep)
    };
    let mut w = Walk::new(d, &mut decide, id, None);
    w.stream(&data, &mut res, SAME, ANYWHERE, 0, id)?;
    let all = w.texts;
    out.iter_mut().for_each(|i| i.texts = all - i.texts.min(all));
    Ok(out)
}

/// Copies of the objects with these numbers, each with its number.
pub(crate) fn lift(pdf: &[u8], page: usize, ids: &[usize], pack: bool) -> Result<Vec<Loose>> {
    let mut d = load(pdf)?;
    let id = page_id(&d, page)?;
    let (mut res, data) = (resources(&d, id), page_bytes(&d, id));
    let mut n = 0;
    let mut decide = |_: &Item| {
        n += 1;
        Ok(if ids.contains(&(n - 1)) { Change::Lift } else { Change::Keep })
    };
    let mut w = Walk::new(&mut d, &mut decide, id, None);
    w.stream(&data, &mut res, SAME, ANYWHERE, 0, id)?;
    let mut out = w.lifted;
    if out.len() != ids.len() {
        bail!("That object is no longer there.");
    }
    if pack {
        out.iter_mut().for_each(|l| l.pack(&d));
    }
    Ok(out)
}

/// Asks what to do with each picture and drawing of a page, does it, and calls `finish` with the document and
/// the page's new content.
pub(crate) fn edit(pdf: &[u8], page: usize, cut: Option<Cut>, decide: &mut dyn FnMut(&Item) -> Result<Change>, finish: impl FnOnce(&mut Document, ObjectId, Vec<u8>, Option<Cut>) -> Result<Vec<u8>>) -> Result<Vec<u8>> {
    let mut d = Document::load_mem(pdf).context("This document has a structure that cannot be edited.")?;
    let id = page_id(&d, page)?;
    let (mut res, data) = (resources(&d, id), page_bytes(&d, id));
    let mut w = Walk::new(&mut d, decide, id, cut);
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

//! Reads 3D models in the Universal 3D format, as ECMA-363 (4th edition) describes it.
//!
//! The standard does not say how the step-by-step updates of a mesh, and the order of the neighbours
//! of a point, lead to what is stored in them. That was learned from the Universal 3D Sample Software
//! (Apache License 2.0, see THIRD-PARTY-LICENSES.txt), and is marked below with "Not in the standard".
use std::collections::{BTreeSet, HashMap};

pub(crate) type R<T> = Result<T, &'static str>;
type Four = [f32; 4];
type Matrix = [f32; 16];

/// More than this is not shown, so that one file cannot use up the memory.
pub const MOST_TRIANGLES: usize = 3_000_000;
/// The same shape can be placed many times.
const MOST_DRAWN: usize = 12_000_000;
const MOST_PLACES: usize = 50_000;
const MOST_WORK: u64 = 2_000_000_000;
pub(crate) const TOO_LARGE: &str = "This 3D model is too large to be shown.";
const DAMAGED: &str = "damaged";
const NONE: u32 = u32::MAX;
const HERE: Matrix = [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1.];

/// What can be missing from the picture of a model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Gap {
    /// A mesh in a format of its maker, which is not in the standard.
    Private,
    Damaged,
    /// A picture on a surface.
    Surface,
    /// Parts that are kept in another file.
    Elsewhere,
    Moving,
    Lettering,
}
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Faces,
    Lines,
    Points,
}
/// A run of corners with one look.
#[derive(Debug, Clone)]
pub struct Shape {
    pub kind: Kind,
    pub first: u32,
    pub count: u32,
}
#[derive(Debug, Clone, PartialEq)]
pub struct Look {
    pub color: Four,
    pub glow: [f32; 3],
    pub shine: [f32; 3],
    pub gloss: f32,
    pub lit: bool,
    /// Uses the colours that are stored with the corners.
    pub own: bool,
    pub picture: Option<usize>,
}
#[derive(Debug, Clone)]
pub struct Place {
    pub name: String,
    pub shape: usize,
    pub look: usize,
    pub at: Matrix,
}
/// A place to look from that is stored in the model.
#[derive(Debug, Clone)]
pub struct Eye {
    pub name: String,
    pub at: Matrix,
    /// Degrees from edge to edge, or the height that is seen without perspective.
    pub angle: Option<f32>,
    pub height: Option<f32>,
}
#[derive(Default)]
pub struct Scene {
    pub pos: Vec<[f32; 3]>,
    pub normal: Vec<[i8; 4]>,
    pub color: Vec<[u8; 4]>,
    pub on: Vec<[f32; 2]>,
    pub index: Vec<u32>,
    pub shapes: Vec<Shape>,
    pub looks: Vec<Look>,
    pub places: Vec<Place>,
    pub eyes: Vec<Eye>,
    pub pictures: Vec<Vec<u8>>,
    pub gaps: BTreeSet<Gap>,
    /// What each thing in the model belongs to.
    pub above: HashMap<String, String>,
}

// ---- The numbers in the file

/// How often each symbol was seen, as a tree of sums.
#[derive(Default)]
struct Counts {
    seen: Vec<u32>,
    tree: Vec<u32>,
    total: u32,
}
impl Counts {
    fn sums(&mut self) {
        let n = self.seen.len();
        self.tree = vec![0; n + 1];
        self.total = self.seen.iter().sum();
        for i in 1..=n {
            self.tree[i] += self.seen[i - 1];
            let up = i + (i & i.wrapping_neg());
            if up <= n {
                self.tree[up] += self.tree[i];
            }
        }
    }
    /// The symbol at a place among all that were seen, and how many come before it.
    fn find(&self, at: u32) -> (usize, u32) {
        let (mut i, mut before, mut step) = (0, 0, self.seen.len());
        while step > 0 {
            if i + step < self.tree.len() && before + self.tree[i + step] <= at {
                i += step;
                before += self.tree[i];
            }
            step /= 2;
        }
        (i, before)
    }
    fn add(&mut self, s: u32) {
        let s = s as usize;
        if s >= 0xffff {
            return;
        }
        if self.seen.is_empty() {
            self.seen = vec![0; 32];
            self.seen[0] = 1;
            self.sums();
        }
        if self.total >= 0x1fff {
            self.seen.iter_mut().for_each(|n| *n >>= 1);
            self.seen[0] += 1;
            self.sums();
        }
        if s >= self.seen.len() {
            self.seen.resize((s + 1).next_power_of_two(), 0);
            self.sums();
        }
        self.seen[s] += 1;
        self.total += 1;
        let mut i = s + 1;
        while i < self.tree.len() {
            self.tree[i] += 1;
            i += i & i.wrapping_neg();
        }
    }
}

/// Numbers from this one on are spread evenly over a known range.
const EVEN: u32 = 0x400;
const PLAIN: u32 = EVEN + 0x3fff;
struct Bits<'a> {
    data: &'a [u8],
    at: usize,
    low: u32,
    high: u32,
    under: u32,
    /// The whole file does without compression.
    plain: bool,
    kinds: Vec<Counts>,
}
impl<'a> Bits<'a> {
    fn new(data: &'a [u8], plain: bool) -> Self {
        Bits { data, at: 0, low: 0, high: 0xffff, under: 0, plain, kinds: vec![] }
    }
    fn bit(&self, at: usize) -> u32 {
        self.data.get(at >> 3).map_or(0, |b| (*b as u32 >> (at & 7)) & 1)
    }
    fn symbol(&mut self, kind: u32) -> R<u32> {
        if self.at > self.data.len() * 8 + 32 {
            return Err(DAMAGED);
        }
        let from = self.at + 1 + self.under as usize;
        let code = (0..15).fold(self.bit(self.at), |c, i| c << 1 | self.bit(from + i));
        let counted = kind != 0 && kind < EVEN;
        if counted && self.kinds.len() <= kind as usize {
            self.kinds.resize_with(kind as usize + 1, Counts::default);
        }
        let total = if counted { self.kinds[kind as usize].total.max(1) } else if kind == 0 { 256 } else { kind - EVEN };
        let range = self.high + 1 - self.low;
        let at = (total.wrapping_mul(1 + code.wrapping_sub(self.low)).wrapping_sub(1)) / range;
        if at >= total {
            return Err(DAMAGED);
        }
        let (value, before, count) = if !counted {
            (at + 1, at, 1)
        } else if self.kinds[kind as usize].seen.is_empty() {
            (0, 0, 1)
        } else {
            let k = &self.kinds[kind as usize];
            let (v, before) = k.find(at);
            (v as u32, before, k.seen[v])
        };
        let mut high = self.low + range * (before + count) / total - 1;
        let mut low = self.low + range * before / total;
        if counted {
            self.kinds[kind as usize].add(value);
        }
        let mut used = 0;
        while (low ^ high) & 0x8000 == 0 {
            low = (low & 0x7fff) << 1;
            high = (high & 0x7fff) << 1 | 1;
            used += 1;
            if used > 16 {
                return Err(DAMAGED);
            }
        }
        let tops = (low & 0x8000, high & 0x8000);
        if used > 0 {
            used += self.under;
            self.under = 0;
        }
        let mut under = 0;
        while low & 0x4000 != 0 && high & 0x4000 == 0 {
            low = (low & 0x3fff) << 1;
            high = (high & 0x3fff) << 1 | 1;
            under += 1;
            if under > 16 {
                return Err(DAMAGED);
            }
        }
        self.under += under;
        self.low = low & 0x7fff | tops.0;
        self.high = high & 0x7fff | tops.1;
        self.at += used as usize;
        Ok(value)
    }
    fn u8(&mut self) -> R<u8> {
        // Between compressed numbers the bytes are simply there.
        if self.low == 0 && self.high == 0xffff && self.under == 0 && self.at & 7 == 0 {
            let b = *self.data.get(self.at >> 3).ok_or(DAMAGED)?;
            self.at += 8;
            return Ok(b);
        }
        Ok(((self.symbol(0)? - 1) as u8).reverse_bits())
    }
    fn u16(&mut self) -> R<u16> {
        Ok(u16::from_le_bytes([self.u8()?, self.u8()?]))
    }
    fn u32(&mut self) -> R<u32> {
        Ok(u32::from_le_bytes([self.u8()?, self.u8()?, self.u8()?, self.u8()?]))
    }
    fn f32(&mut self) -> R<f32> {
        // What is no number would spoil everything that is reckoned with it.
        Some(f32::from_bits(self.u32()?)).filter(|v| v.is_finite()).ok_or(DAMAGED)
    }
    fn floats<const N: usize>(&mut self) -> R<[f32; N]> {
        let mut out = [0.; N];
        for v in &mut out {
            *v = self.f32()?;
        }
        Ok(out)
    }
    /// Numbers that can be missing without harm.
    fn loose<const N: usize>(&mut self) -> R<[f32; N]> {
        let mut out = [0.; N];
        for v in &mut out {
            *v = Some(f32::from_bits(self.u32()?)).filter(|v| v.is_finite()).unwrap_or(0.);
        }
        Ok(out)
    }
    fn packed(&mut self, kind: u32, whole: fn(&mut Self) -> R<u32>) -> R<u32> {
        // A range of nothing is written plainly.
        if self.plain || kind == 0 || kind == EVEN || kind >= PLAIN {
            return whole(self);
        }
        let s = self.symbol(kind)?;
        if s != 0 {
            return Ok(s - 1);
        }
        let v = whole(self)?;
        if kind < EVEN {
            self.kinds[kind as usize].add(v.wrapping_add(1));
        }
        Ok(v)
    }
    fn c32(&mut self, kind: u32) -> R<u32> {
        self.packed(kind, |r| r.u32())
    }
    fn c16(&mut self, kind: u32) -> R<u32> {
        self.packed(kind, |r| r.u16().map(u32::from))
    }
    fn c8(&mut self, kind: u32) -> R<u32> {
        self.packed(kind, |r| r.u8().map(u32::from))
    }
    /// A number below a limit.
    fn below(&mut self, limit: usize) -> R<u32> {
        let v = self.c32(EVEN.saturating_add(limit as u32))?;
        if (v as usize) < limit { Ok(v) } else { Err(DAMAGED) }
    }
    fn text(&mut self) -> R<String> {
        let n = self.u16()?;
        let mut b = vec![];
        for _ in 0..n {
            b.push(self.u8()?);
        }
        Ok(String::from_utf8_lossy(&b).into())
    }
    fn left(&self) -> usize {
        self.data.len().saturating_sub(self.at / 8)
    }
    /// How far a value is from the one that was expected.
    fn away<const N: usize>(&mut self, signs: u32, kinds: [u32; N], step: f32) -> R<[f32; N]> {
        let s = self.c8(signs)?;
        let mut out = [0.; N];
        for (i, k) in kinds.into_iter().enumerate() {
            let v = (self.c32(k)? as f32 * step).clamp(-1e18, 1e18);
            out[i] = if s >> i & 1 == 1 { -v } else { v };
        }
        Ok(out)
    }
}

// ---- Meshes

/// What a file may still use up.
struct Room {
    faces: usize,
    work: u64,
}
impl Room {
    fn take(&mut self, faces: usize) -> R<()> {
        self.faces = self.faces.checked_sub(faces).ok_or(TOO_LARGE)?;
        Ok(())
    }
    fn work(&mut self, n: usize) -> R<()> {
        self.work = self.work.checked_sub(n as u64).ok_or(TOO_LARGE)?;
        Ok(())
    }
}
#[derive(Default, Clone)]
struct Said {
    smooth: bool,
    places: usize,
    /// For each kind of surface: whether it has colours and gloss, and its layers of pictures.
    kinds: Vec<(u32, usize)>,
    layers: usize,
    /// The size of one step of places, places in pictures, and colours.
    step: [f32; 3],
}
impl Said {
    fn kinds(&mut self, r: &mut Bits) -> R<()> {
        let n = r.u32()? as usize;
        if n > r.left() {
            return Err(DAMAGED);
        }
        for _ in 0..n {
            let has = r.u32()?;
            let layers = r.u32()? as usize;
            if layers > 8 {
                return Err(DAMAGED);
            }
            for _ in 0..=layers {
                r.u32()?;
            }
            self.layers = self.layers.max(layers);
            self.kinds.push((has, layers));
        }
        Ok(())
    }
    fn steps(&mut self, r: &mut Bits) -> R<()> {
        for _ in 0..3 {
            r.u32()?;
        }
        let [place, _, on, color, _] = r.loose::<5>()?;
        self.step = [place, on, color];
        Ok(())
    }
}
#[derive(Default)]
struct Mesh {
    pos: Vec<[f32; 3]>,
    normal: Vec<[f32; 3]>,
    color: Vec<Four>,
    on: Vec<Four>,
    face: Vec<[u32; 3]>,
    face_normal: Vec<[u32; 3]>,
    face_color: Vec<[u32; 3]>,
    face_on: Vec<Vec<[u32; 3]>>,
    kind: Vec<u32>,
    /// The faces around each place, the last ones first.
    near: Vec<Vec<u32>>,
    normals: u32,
    old: [[u32; 3]; 3],
}

/// Keeps a set in falling order. Not in the standard: the order counts for what is stored.
fn insert(set: &mut Vec<u32>, v: u32) {
    if let Err(i) = set.binary_search_by(|x| v.cmp(x)) {
        set.insert(i, v);
    }
}
fn remove(set: &mut Vec<u32>, v: u32) {
    if let Ok(i) = set.binary_search_by(|x| v.cmp(x)) {
        set.remove(i);
    }
}
fn has(set: &[u32], v: u32) -> bool {
    set.binary_search_by(|x| v.cmp(x)).is_ok()
}
fn middle(all: &[Four], set: &[u32]) -> Four {
    let mut out = [0.; 4];
    for c in set.iter().filter_map(|&i| all.get(i as usize)) {
        for k in 0..4 {
            out[k] += c[k] / set.len() as f32;
        }
    }
    out
}
fn plus(a: Four, b: Four) -> Four {
    [0, 1, 2, 3].map(|k| a[k] + b[k])
}

impl Mesh {
    fn base(&mut self, r: &mut Bits, said: &Said, room: &mut Room) -> R<()> {
        let mut n = [0; 6];
        for v in &mut n {
            *v = r.u32()? as usize;
        }
        let [faces, places, normals, colors, gloss, on] = n;
        let need = (places as u64 + normals as u64) * 12 + (colors as u64 + gloss as u64 + on as u64) * 16;
        if need > r.left() as u64 || faces as u64 > r.left() as u64 * 8 {
            return Err(DAMAGED);
        }
        room.take(faces)?;
        room.work(faces * 20)?;
        let mut m = Mesh { face_on: vec![vec![]; said.layers], normals: normals as u32, ..Mesh::default() };
        for _ in 0..places {
            m.pos.push(r.floats()?);
        }
        for _ in 0..normals {
            m.normal.push(r.loose()?);
        }
        for _ in 0..colors {
            m.color.push(r.loose()?);
        }
        for _ in 0..gloss {
            r.loose::<4>()?;
        }
        for _ in 0..on {
            m.on.push(r.loose()?);
        }
        for _ in 0..faces {
            let kind = r.c32(1)?;
            let &(has, layers) = said.kinds.get(kind as usize).ok_or(DAMAGED)?;
            let mut to = [[NONE; 3]; 3];
            let mut on_to = [[NONE; 3]; 8];
            for c in 0..3 {
                to[0][c] = r.below(places)?;
                if said.smooth {
                    to[1][c] = r.below(normals)?;
                }
                if has & 1 != 0 {
                    to[2][c] = r.below(colors)?;
                }
                if has & 2 != 0 {
                    r.below(gloss)?;
                }
                for l in on_to.iter_mut().take(layers) {
                    l[c] = r.below(on)?;
                }
            }
            m.kind.push(kind);
            m.face.push(to[0]);
            m.face_normal.push(to[1]);
            m.face_color.push(to[2]);
            m.face_on.iter_mut().zip(on_to).for_each(|(l, t)| l.push(t));
        }
        if faces > 0 && !r.plain && r.u32()? != 0 {
            return Err(DAMAGED);
        }
        *self = m;
        Ok(())
    }
    /// What the faces around a place use there.
    fn used(&self, around: &[u32], place: u32, from: &[[u32; 3]]) -> Vec<u32> {
        let mut out = vec![];
        for &f in around {
            let v = self.face[f as usize].iter().position(|&p| p == place).map(|c| from[f as usize][c]);
            if let Some(v) = v.filter(|&v| v != NONE) {
                insert(&mut out, v);
            }
        }
        out
    }
    fn updates(&mut self, r: &mut Bits, said: &Said, room: &mut Room) -> R<()> {
        let (start, end) = (r.u32()?, r.u32()?);
        if start as usize != self.pos.len() || end < start {
            return Err(DAMAGED);
        }
        self.face_on.resize(said.layers, vec![]);
        self.old = [[0; 3]; 3];
        if self.near.is_empty() {
            self.near = vec![vec![]; self.pos.len()];
            for (i, f) in self.face.iter().enumerate().rev() {
                for &p in f {
                    if self.near[p as usize].last() != Some(&(i as u32)) {
                        self.near[p as usize].push(i as u32);
                    }
                }
            }
        }
        for _ in start..end {
            self.update(r, said, room)?;
        }
        Ok(())
    }
    /// One more place, taken out of one that is there. Not in the standard: what a set holds when it is used,
    /// how it is guessed which faces go along, and that colours and gloss share their numbers.
    fn update(&mut self, r: &mut Bits, said: &Said, room: &mut Room) -> R<()> {
        let new = self.pos.len() as u32;
        let split = if new == 0 { r.c32(EVEN)?.min(0) } else { r.below(new as usize)? };
        let faces = self.near.get(split as usize).cloned().unwrap_or_default();
        room.work(20 + faces.len() * 8)?;
        let mut around = vec![];
        for &f in &faces {
            self.face[f as usize].iter().for_each(|&p| insert(&mut around, p));
        }
        remove(&mut around, split);
        let tints = self.used(&faces, split, &self.face_color);
        let ons: Vec<Vec<u32>> = self.face_on.iter().map(|l| self.used(&faces, split, l)).collect();
        let (colors, places) = (self.color.len() as u32, self.on.len() as u32);

        let n = r.c16(99)?;
        room.work(n as usize * 20)?;
        let guess = middle(&self.color, &tints);
        for _ in 0..n {
            self.color.push(plus(guess, r.away(100, [60, 61, 62, 63], said.step[2])?));
        }
        let n = r.c16(101)?;
        room.work(n as usize * 20)?;
        for _ in 0..n {
            r.away(102, [60, 61, 62, 63], 0.)?;
        }
        let n = r.c16(123)?;
        room.work(n as usize * 20)?;
        let guess = middle(&self.on, ons.first().map_or(&[], |o| o));
        for _ in 0..n {
            self.on.push(plus(guess, r.away(103, [33, 34, 35, 36], said.step[1])?));
        }

        let count = r.c32(1)? as usize;
        room.take(count)?;
        let (mut left, mut right, mut fresh) = (vec![], vec![], vec![]);
        for _ in 0..count {
            let kind = r.c32(65)?;
            if kind as usize >= said.kinds.len() {
                return Err(DAMAGED);
            }
            let side = r.c8(2)?;
            let third = if r.c8(3)? == 1 {
                *around.get(r.c32(4)? as usize).ok_or(DAMAGED)?
            } else {
                let t = r.below(new as usize)?;
                insert(&mut around, t);
                t
            };
            match side {
                1 => insert(&mut left, third),
                2 => insert(&mut right, third),
                _ => return Err(DAMAGED),
            }
            // Where the old place and the new one are.
            fresh.push((kind, third, if side == 1 { [0, 1] } else { [1, 0] }));
        }

        let (mut stayed, mut went, mut moves) = (vec![], vec![], vec![]);
        for &f in &faces {
            let c = self.face[f as usize];
            let k = c.iter().position(|&p| p == split).ok_or(DAMAGED)?;
            let (next, last) = (c[(k + 1) % 3], c[(k + 2) % 3]);
            let guess = if has(&right, next) {
                1
            } else if has(&right, last) || has(&left, next) {
                2
            } else if has(&left, last) {
                1
            } else if c.iter().any(|&p| has(&went, p)) {
                3
            } else if c.iter().any(|&p| has(&stayed, p)) {
                4
            } else {
                0
            };
            let goes = r.c8(15 + guess)? == 1;
            if goes {
                moves.push((f, k));
            }
            let set = if goes { &mut went } else { &mut stayed };
            c.iter().filter(|&&p| p != split).for_each(|&p| insert(set, p));
        }
        // The colours and places in pictures of the corners that go along.
        let other = |r: &mut Bits, kinds: u32, set: &[u32], first: u32| -> R<Option<u32>> {
            if r.c8(kinds)? != 1 {
                return Ok(None);
            }
            Ok(Some(match r.c8(kinds + 1)? {
                1 => first.saturating_add(r.c32(kinds + 2)?),
                2 => *set.get(r.c32(kinds + 3)? as usize).ok_or(DAMAGED)?,
                _ => r.c32(kinds + 4)?,
            }))
        };
        let mut dots = vec![];
        for &(f, k) in &moves {
            let (has, layers) = said.kinds[self.kind[f as usize] as usize];
            if has & 1 != 0 {
                if let Some(v) = other(r, 104, &tints, colors)? {
                    dots.push((f, k, usize::MAX, v));
                }
            }
            if has & 2 != 0 && r.c8(109)? == 1 {
                let kind = r.c8(110)?;
                r.c32(110 + kind.clamp(1, 3))?;
            }
            for l in 0..layers {
                if let Some(v) = other(r, 114, &ons[l], places)? {
                    dots.push((f, k, l, v));
                }
            }
        }
        let mut marks = vec![];
        for &(kind, third, [a, b]) in &fresh {
            let (has, layers) = said.kinds[kind as usize];
            let around_third = &self.near[third as usize];
            room.work(around_third.len() * 4 + faces.len())?;
            let three = |r: &mut Bits, old: &mut [u32; 3], kinds: [u32; 4], at: &[u32], beside: &[u32]| -> R<[u32; 3]> {
                let same = r.c8(kinds[0])?;
                for i in 0..3 {
                    if same >> i & 1 == 0 {
                        old[i] = if r.c8(kinds[1])? == 2 {
                            let v = r.c32(kinds[2])? as usize;
                            // The gloss is read, but not kept.
                            if kinds[3] == NONE { 0 } else { *if i < 2 { at } else { beside }.get(v).ok_or(DAMAGED)? }
                        } else {
                            r.c32(if kinds[3] == NONE { 120 } else { kinds[3] })?
                        };
                    }
                }
                let mut out = [old[2]; 3];
                (out[a], out[b]) = (old[0], old[1]);
                Ok(out)
            };
            let mut tint = [NONE; 3];
            if has & 1 != 0 {
                let beside = self.used(around_third, third, &self.face_color);
                tint = three(r, &mut self.old[0], [56, 55, 119, 120], &tints, &beside)?;
            }
            if has & 2 != 0 {
                three(r, &mut self.old[1], [56, 55, 119, NONE], &[], &[])?;
            }
            let mut on = [[NONE; 3]; 8];
            for l in 0..layers {
                let beside = self.used(around_third, third, &self.face_on[l]);
                on[l] = three(r, &mut self.old[2], [39, 29, 121, 122], &ons[l], &beside)?;
            }
            marks.push((tint, on));
        }

        let was = self.pos.get(split as usize).copied().unwrap_or_default();
        let away = r.away(20, [21, 22, 23], said.step[0])?;
        // From here on nothing can fail halfway.
        self.pos.push([0, 1, 2].map(|k| (was[k] + away[k]).clamp(-1e18, 1e18)));
        let from = self.face.len() as u32;
        self.near.push(vec![]);
        for &(f, _) in &moves {
            remove(&mut self.near[split as usize], f);
        }
        self.near[new as usize] = moves.iter().map(|m| m.0).collect();
        // The faces that go along still count with their old corner here.
        let mut beside = vec![];
        for &(f, _) in &moves {
            self.face[f as usize].iter().for_each(|&p| insert(&mut beside, p));
        }
        for (i, (&(kind, third, [a, b]), (tint, on))) in fresh.iter().zip(marks).enumerate() {
            let mut c = [third; 3];
            (c[a], c[b]) = (split, new);
            for p in c {
                insert(&mut self.near[p as usize], from + i as u32);
                insert(&mut beside, p);
            }
            self.kind.push(kind);
            self.face.push(c);
            self.face_normal.push([NONE; 3]);
            self.face_color.push(tint);
            self.face_on.iter_mut().zip(on).for_each(|(l, t)| l.push(t));
        }
        for &(f, k) in &moves {
            self.face[f as usize][k] = new;
        }
        for (f, k, l, v) in dots {
            (if l == usize::MAX { &mut self.face_color } else { &mut self.face_on[l] })[f as usize][k] = v;
        }
        if !said.smooth {
            return Ok(());
        }
        for p in beside {
            let faces = &self.near[p as usize];
            room.work(faces.len() * 4)?;
            let n = r.c32(40)?;
            if n as usize > faces.len() {
                return Err(DAMAGED);
            }
            // The directions follow from the faces that share one: see `finish`.
            for _ in 0..n {
                r.away(41, [42, 43, 44], 0.)?;
            }
            let first = self.normals;
            self.normals = first.checked_add(n).ok_or(TOO_LARGE)?;
            for &f in faces {
                let i = r.c32(45)?;
                // Some writers say with the largest number that none of them fits.
                if n > 0 && i >= n && i != NONE {
                    return Err(DAMAGED);
                }
                if let Some(c) = self.face[f as usize].iter().position(|&q| q == p) {
                    self.face_normal[f as usize][c] = if i < n { first + i } else { NONE };
                }
            }
        }
        Ok(())
    }
    /// Directions that came with updates: the middle of the faces that share one.
    fn finish(&mut self) {
        let given = self.normal.len();
        self.normal.resize(self.normals as usize, [0.; 3]);
        if given == self.normal.len() {
            return;
        }
        for (f, to) in self.face.iter().zip(&self.face_normal) {
            let [a, b, c] = f.map(|i| self.pos[i as usize]);
            let (u, v) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| c[k] - a[k]));
            let n = unit([u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]);
            for &i in to.iter().filter(|&&i| i != NONE && i as usize >= given) {
                (0..3).for_each(|k| self.normal[i as usize][k] += n[k]);
            }
        }
    }
}
fn unit(v: [f32; 3]) -> [f32; 3] {
    let l = v.iter().map(|x| *x as f64 * *x as f64).sum::<f64>().sqrt();
    if l > 0. { v.map(|x| (x as f64 / l) as f32) } else { [0.; 3] }
}
fn short(v: [f32; 3]) -> [i8; 4] {
    let u = unit(v).map(|x| (x * 127.).round() as i8);
    [u[0], u[1], u[2], 0]
}
fn tint(c: Four) -> [u8; 4] {
    c.map(|v| (v.clamp(0., 1.) * 255.).round() as u8)
}

/// Lines, or single points.
#[derive(Default)]
struct Wires {
    pos: Vec<[f32; 3]>,
    color: Vec<Four>,
    /// The ends, and the number of the colour of each.
    ends: Vec<([u32; 2], [u32; 2])>,
    kind: Vec<u32>,
    /// The colours that were used at each place: their sum and how many.
    sum: Vec<(Four, f32)>,
}
impl Wires {
    /// Not in the standard: colours have their signs together with the directions.
    fn read(&mut self, r: &mut Bits, said: &Said, points: bool, room: &mut Room) -> R<()> {
        let (start, end) = (r.u32()?, r.u32()?);
        if start as usize != self.pos.len() || end < start {
            return Err(DAMAGED);
        }
        for new in start..end {
            room.work(20)?;
            let split = r.below((new as usize).max(1))?;
            let was = self.pos.get(split as usize).copied().unwrap_or_default();
            let away = r.away(20, [21, 22, 23], said.step[0])?;
            self.pos.push([0, 1, 2].map(|k| (was[k] + away[k]).clamp(-1e18, 1e18)));
            self.sum.push(([0.; 4], 0.));
            let n = r.c32(40)?;
            for _ in 0..n {
                room.work(5)?;
                r.away(41, [42, 43, 44], 0.)?;
            }
            let count = r.c32(1)? as usize;
            room.take(count)?;
            for _ in 0..count {
                let kind = r.c32(1)?;
                let &(has, layers) = said.kinds.get(kind as usize).ok_or(DAMAGED)?;
                let first = if points { new } else { r.below((new as usize).max(1))? };
                let mut colors = [NONE; 2];
                for c in &mut colors[if points { 1 } else { 0 }..] {
                    r.c32(45)?;
                    if has & 1 != 0 {
                        if r.c8(56)? == 0 {
                            let (sum, n) = self.sum[split as usize];
                            let guess = sum.map(|v| if n > 0. { v / n } else { 0. });
                            self.color.push(plus(guess, r.away(41, [60, 61, 62, 63], said.step[2])?));
                        }
                        *c = (self.color.len() as u32).checked_sub(1).ok_or(DAMAGED)?;
                    }
                    if has & 2 != 0 && r.c8(56)? == 0 {
                        r.away(41, [60, 61, 62, 63], 0.)?;
                    }
                    for _ in 0..layers {
                        if r.c8(39)? == 0 {
                            r.away(32, [33, 34, 35, 36], 0.)?;
                        }
                    }
                }
                if points {
                    colors[0] = colors[1];
                }
                for (p, c) in [first, new].into_iter().zip(colors) {
                    if let Some(c) = self.color.get(c as usize) {
                        let s = &mut self.sum[p as usize];
                        *s = (plus(s.0, *c), s.1 + 1.);
                    }
                }
                self.ends.push(([first, new], colors));
                self.kind.push(kind);
            }
        }
        Ok(())
    }
}

// ---- The parts of the file

struct Node {
    up: Vec<(String, Matrix)>,
    model: Option<String>,
    eye: Option<(Option<f32>, Option<f32>)>,
}
struct Shader {
    lit: bool,
    material: String,
    picture: Option<String>,
    /// It wants more than is done here.
    less: bool,
}
#[derive(Default)]
struct Sheet {
    /// The part that holds the colours. None if it is in another file, or of an unknown kind.
    part: Option<usize>,
    data: Vec<u8>,
}
/// Which shaders belong to the surfaces of a model or a place.
type Dress = Vec<(u32, Vec<Option<String>>)>;
#[derive(Default)]
struct World {
    plain: bool,
    said: HashMap<String, Said>,
    mesh: HashMap<String, Mesh>,
    wires: HashMap<String, (bool, Said, Wires)>,
    order: Vec<String>,
    node: HashMap<String, Node>,
    dress: [HashMap<String, Dress>; 2],
    shader: HashMap<String, Shader>,
    material: HashMap<String, Look>,
    sheet: HashMap<String, Sheet>,
    gaps: BTreeSet<Gap>,
}

fn word(b: &[u8], at: usize) -> Option<usize> {
    Some(u32::from_le_bytes(b.get(at..at + 4)?.try_into().ok()?) as usize)
}
impl World {
    fn blocks(&mut self, b: &[u8], mut at: usize, depth: usize, chain: &(usize, String), room: &mut Room) -> R<()> {
        while at + 12 <= b.len() {
            let (Some(kind), Some(size), Some(more)) = (word(b, at), word(b, at + 4), word(b, at + 8)) else { break };
            let start = at + 12;
            let Some(data) = start.checked_add(size).and_then(|end| b.get(start..end)) else {
                self.gaps.insert(Gap::Damaged);
                break;
            };
            room.work(50)?;
            match self.block(kind as u32, data, depth, chain, room) {
                Err(TOO_LARGE) => return Err(TOO_LARGE),
                Err(_) => {
                    self.gaps.insert(Gap::Damaged);
                }
                Ok(()) => {}
            }
            at = start.saturating_add(size.next_multiple_of(4)).saturating_add(more.next_multiple_of(4));
        }
        Ok(())
    }
    fn block(&mut self, kind: u32, data: &[u8], depth: usize, chain: &(usize, String), room: &mut Room) -> R<()> {
        let r = &mut Bits::new(data, self.plain);
        match kind {
            // Several blocks about one thing.
            0xFFFF_FF14 if depth < 4 => {
                let name = r.text()?;
                let of = (r.u32()? as usize, name);
                let has = r.u32()?;
                for _ in 0..(has & 1) * 4 + (has >> 1 & 1) * 6 {
                    r.u32()?;
                }
                let at = r.at.div_ceil(8).next_multiple_of(4) + 4;
                self.blocks(data, at, depth + 1, &of, room)?;
            }
            0xFFFF_FF12 => drop(self.gaps.insert(Gap::Elsewhere)),
            0xFFFF_FF21 | 0xFFFF_FF22 | 0xFFFF_FF24 => {
                let name = r.text()?;
                let n = r.u32()? as usize;
                if n > r.left() / 64 {
                    return Err(DAMAGED);
                }
                let mut up = vec![];
                for _ in 0..n {
                    up.push((r.text()?, r.floats()?));
                }
                let (mut model, mut eye) = (None, None);
                if kind == 0xFFFF_FF22 {
                    let m = r.text()?;
                    model = (r.u32()? != 0).then_some(m);
                } else if kind == 0xFFFF_FF24 {
                    r.text()?;
                    let how = r.u32()? & 6;
                    r.floats::<2>()?;
                    eye = Some(match how {
                        0 => (Some(r.f32()?), None),
                        2 => (None, Some(r.f32()?)),
                        _ => (Some(35.), None),
                    });
                }
                if self.node.insert(name.clone(), Node { up, model, eye }).is_none() {
                    self.order.push(name);
                }
            }
            0xFFFF_FF31 => {
                let name = r.text()?;
                r.u32()?;
                let mut s = Said { smooth: r.u32()? & 1 == 0, ..Said::default() };
                r.u32()?;
                s.places = r.u32()? as usize;
                for _ in 0..4 {
                    r.u32()?;
                }
                s.kinds(r)?;
                r.u32()?;
                r.u32()?;
                s.steps(r)?;
                // What came under the same name before is gone.
                self.mesh.remove(&name);
                self.said.insert(name, s);
            }
            0xFFFF_FF3B | 0xFFFF_FF3C => {
                let name = r.text()?;
                r.u32()?;
                let said = self.said.get(&name).ok_or(DAMAGED)?;
                let mesh = self.mesh.entry(name).or_default();
                if kind == 0xFFFF_FF3B { mesh.base(r, said, room)? } else { mesh.updates(r, said, room)? }
            }
            0xFFFF_FF36 | 0xFFFF_FF37 => {
                let name = r.text()?;
                let mut s = Said::default();
                for _ in 0..8 {
                    r.u32()?;
                }
                s.kinds(r)?;
                s.steps(r)?;
                self.wires.insert(name, (kind == 0xFFFF_FF36, s, Wires::default()));
            }
            0xFFFF_FF3E | 0xFFFF_FF3F => {
                let name = r.text()?;
                r.u32()?;
                let (points, said, w) = self.wires.get_mut(&name).ok_or(DAMAGED)?;
                w.read(r, said, *points, room)?;
            }
            0xFFFF_FF41 => drop(self.gaps.insert(Gap::Lettering)),
            0xFFFF_FF43 | 0xFFFF_FF56 => drop(self.gaps.insert(Gap::Moving)),
            0xFFFF_FF45 => {
                // Some writers put the name of the model here, so that of the whole group counts.
                r.text()?;
                r.u32()?;
                let on = r.u32()?;
                let mut lists = vec![];
                for _ in 0..r.u32()? {
                    let mut first = None;
                    for i in 0..r.u32()? {
                        let s = r.text()?;
                        if i == 0 {
                            first = Some(s);
                        }
                    }
                    lists.push(first);
                }
                self.dress[chain.0.min(1)].entry(chain.1.clone()).or_default().push((on, lists));
            }
            0xFFFF_FF53 => {
                let name = r.text()?;
                let how = r.u32()?;
                r.f32()?;
                for _ in 0..3 {
                    r.u32()?;
                }
                let layers = r.u32()? & 0xff;
                r.u32()?;
                let material = r.text()?;
                let (mut picture, mut less) = (None, false);
                if layers != 0 {
                    picture = Some(r.text()?);
                    r.f32()?;
                    let (join, _, _, places) = (r.u8()?, r.u8()?, r.f32()?, r.u8()?);
                    // Only pictures that lie on the model by themselves are shown.
                    less = places != 0 || join > 3 || layers != 1;
                    if places != 0 {
                        picture = None;
                    }
                }
                self.shader.insert(name, Shader { lit: how & 1 != 0, material, picture, less });
            }
            0xFFFF_FF54 => {
                let name = r.text()?;
                let has = r.u32()?;
                let c = r.loose::<14>()?;
                let set = |bit: u32, at: usize, or: f32| if has & bit != 0 { [c[at], c[at + 1], c[at + 2]] } else { [or; 3] };
                let [red, green, blue] = set(2, 3, 0.75);
                let color = [red, green, blue, if has & 32 != 0 { c[13] } else { 1. }];
                self.material.insert(name, Look { color, shine: set(4, 6, 0.), glow: set(8, 9, 0.), gloss: if has & 16 != 0 { c[12] } else { 0. }, lit: true, own: false, picture: None });
            }
            0xFFFF_FF55 => {
                let name = r.text()?;
                r.u32()?;
                r.u32()?;
                r.u8()?;
                let mut s = Sheet::default();
                for i in 0..r.u32()? {
                    let (kind, colors) = (r.u8()?, r.u8()?);
                    if r.u16()? & 1 != 0 {
                        self.gaps.insert(Gap::Elsewhere);
                        for _ in 0..r.u32()? {
                            r.text()?;
                        }
                    } else {
                        r.u32()?;
                        if (1..=3).contains(&kind) && colors & 0x1e != 0 && s.part.is_none() {
                            s.part = Some(i as usize);
                        }
                    }
                }
                self.sheet.insert(name, s);
            }
            0xFFFF_FF5C => {
                let name = r.text()?;
                let i = r.u32()? as usize;
                let s = self.sheet.get_mut(&name).ok_or(DAMAGED)?;
                if s.part == Some(i) {
                    s.data.extend(data.get(r.at / 8..).unwrap_or(&[]));
                }
            }
            // The kinds that makers add themselves. The one named here only describes the scene.
            0x100..=0x00FF_FFFF if kind != 0x0044_3355 => drop(self.gaps.insert(Gap::Private)),
            _ => {}
        }
        Ok(())
    }
    /// Where a node is, once for each way to it from the whole.
    fn at(&self, name: &str, depth: usize, left: &mut usize, out: &mut Vec<Matrix>, m: &Matrix) -> R<()> {
        *left = left.checked_sub(1).ok_or(TOO_LARGE)?;
        match self.node.get(name).filter(|n| !n.up.is_empty() && depth < 200) {
            None if out.len() == MOST_PLACES => return Err(TOO_LARGE),
            None => out.push(*m),
            Some(n) => {
                for (up, by) in &n.up {
                    self.at(up, depth + 1, left, out, &times(by, m))?;
                }
            }
        }
        Ok(())
    }
    fn shader(&self, node: &str, model: &str, on: u32, kind: usize) -> Option<&Shader> {
        let of = |i: usize, name: &str| {
            let (_, lists) = self.dress[i].get(name)?.iter().rev().find(|d| d.0 & on != 0 || d.0 == 0)?;
            self.shader.get(lists.get(kind)?.as_ref()?)
        };
        of(0, node).or_else(|| of(1, model))
    }
    fn scene(mut self) -> R<Scene> {
        let mut out = Scene::default();
        let mut made: HashMap<String, (Vec<(usize, u32)>, bool)> = HashMap::new();
        let (mut left, mut drawn) = (MOST_PLACES * 40, 0);
        for (name, s) in &self.said {
            // Meshes that hold less than they announce.
            if self.mesh.get(name).map_or(0, |m| m.pos.len()) < s.places {
                self.gaps.insert(Gap::Damaged);
            }
        }
        for name in std::mem::take(&mut self.order) {
            let mut at = vec![];
            self.at(&name, 0, &mut left, &mut at, &HERE)?;
            if let Some((angle, height)) = self.node[&name].eye {
                out.eyes.extend(at.iter().take(1).map(|m| Eye { name: name.clone(), at: *m, angle, height }));
            }
            let Some(model) = self.node[&name].model.clone() else { continue };
            if !made.contains_key(&model) {
                let shapes = if let Some(mut m) = self.mesh.remove(&model) {
                    m.finish();
                    (out.mesh(&m), !m.color.is_empty())
                } else if let Some((points, _, w)) = self.wires.remove(&model) {
                    (out.wires(&w, points), !w.color.is_empty())
                } else {
                    (vec![], false)
                };
                made.insert(model.clone(), shapes);
            }
            let (shapes, own) = &made[&model];
            for &(shape, kind) in shapes {
                let s = &out.shapes[shape];
                drawn += s.count as usize / 3 * at.len();
                if drawn > MOST_DRAWN || out.places.len() + at.len() > MOST_PLACES {
                    return Err(TOO_LARGE);
                }
                let on = match s.kind { Kind::Faces => 1, Kind::Lines => 2, Kind::Points => 4 };
                let shader = self.shader(&name, &model, on, kind as usize);
                let mut look = shader.and_then(|s| self.material.get(&s.material)).cloned().unwrap_or(Look { color: [0.75, 0.75, 0.75, 1.], glow: [0.; 3], shine: [0.; 3], gloss: 0., lit: true, own: false, picture: None });
                // Not as the standard says: makers set the mark for this at will. Colours that are there are meant to be seen.
                look.own = *own;
                look.lit = on == 1 && shader.is_none_or(|s| s.lit);
                let (less, want) = shader.map_or((false, None), |s| (s.less, s.picture.clone()));
                if less {
                    self.gaps.insert(Gap::Surface);
                }
                if let Some(p) = want {
                    match self.sheet.get_mut(&p) {
                        Some(s) if !s.data.is_empty() => {
                            out.pictures.push(std::mem::take(&mut s.data));
                            s.part = Some(out.pictures.len() - 1);
                            look.picture = s.part;
                        }
                        // It was taken before.
                        Some(s) => look.picture = s.part.filter(|&i| i < out.pictures.len()),
                        None => {}
                    }
                    if look.picture.is_none() {
                        self.gaps.insert(Gap::Surface);
                    }
                }
                let look = out.looks.iter().rposition(|l| *l == look).unwrap_or_else(|| {
                    out.looks.push(look);
                    out.looks.len() - 1
                });
                out.places.extend(at.iter().map(|m| Place { name: name.clone(), shape, look, at: *m }));
            }
        }
        out.gaps = self.gaps;
        out.above = self.node.into_iter().filter_map(|(n, x)| Some((n, x.up.into_iter().next()?.0))).collect();
        Ok(out)
    }
}
/// The second one first.
fn times(a: &Matrix, b: &Matrix) -> Matrix {
    let mut out = [0.; 16];
    for c in 0..4 {
        for r in 0..4 {
            out[c * 4 + r] = (0..4).map(|k| a[k * 4 + r] * b[c * 4 + k]).sum();
        }
    }
    out
}

impl Scene {
    /// Adds a corner, and returns its number.
    fn corner(&mut self, pos: [f32; 3], normal: [i8; 4], color: [u8; 4], on: [f32; 2]) -> u32 {
        self.pos.push(pos);
        self.normal.push(normal);
        self.color.push(color);
        self.on.push(on);
        self.pos.len() as u32 - 1
    }
    /// One shape for each kind of surface.
    fn mesh(&mut self, m: &Mesh) -> Vec<(usize, u32)> {
        let base = self.pos.len() as u32;
        // The corners that were made at each place, one after the other.
        let mut last = vec![NONE; m.pos.len()];
        let mut made: Vec<([u32; 3], u32)> = vec![];
        let mut order: Vec<u32> = (0..m.face.len() as u32).collect();
        order.sort_by_key(|&f| m.kind[f as usize]);
        let mut out: Vec<(usize, u32)> = vec![];
        for f in order {
            let f = f as usize;
            if out.last().is_none_or(|o| o.1 != m.kind[f]) {
                self.shapes.push(Shape { kind: Kind::Faces, first: self.index.len() as u32, count: 0 });
                out.push((self.shapes.len() - 1, m.kind[f]));
            }
            for c in 0..3 {
                let p = m.face[f][c] as usize;
                let key = [m.face_normal[f][c], m.face_color[f][c], m.face_on.first().map_or(NONE, |l| l[f][c])];
                let mut i = last[p];
                while i != NONE && made[i as usize].0 != key {
                    i = made[i as usize].1;
                }
                if i == NONE {
                    let normal = m.normal.get(key[0] as usize).map_or([0; 4], |n| short(*n));
                    let color = m.color.get(key[1] as usize).map_or([255; 4], |c| tint(*c));
                    let on = m.on.get(key[2] as usize).map_or([0.; 2], |o| [o[0], o[1]]);
                    i = self.corner(m.pos[p], normal, color, on) - base;
                    made.push((key, last[p]));
                    last[p] = i;
                }
                self.index.push(base + i);
            }
            self.shapes.last_mut().unwrap().count += 3;
        }
        out
    }
    fn wires(&mut self, w: &Wires, points: bool) -> Vec<(usize, u32)> {
        let mut order: Vec<usize> = (0..w.ends.len()).collect();
        order.sort_by_key(|&i| w.kind[i]);
        let mut out: Vec<(usize, u32)> = vec![];
        let from = if points { 1 } else { 0 };
        for i in order {
            if out.last().is_none_or(|o| o.1 != w.kind[i]) {
                self.shapes.push(Shape { kind: if points { Kind::Points } else { Kind::Lines }, first: self.index.len() as u32, count: 0 });
                out.push((self.shapes.len() - 1, w.kind[i]));
            }
            for e in from..2 {
                let color = w.color.get(w.ends[i].1[e] as usize).map_or([255; 4], |c| tint(*c));
                let c = self.corner(w.pos[w.ends[i].0[e] as usize], [0; 4], color, [0.; 2]);
                self.index.push(c);
                self.shapes.last_mut().unwrap().count += 1;
            }
        }
        out
    }
}

pub fn is_u3d(b: &[u8]) -> bool {
    b.starts_with(b"U3D\0") && b.len() >= 36
}
/// Reads a whole model. What cannot be read is left out and listed in `gaps`.
pub fn read(b: &[u8]) -> R<Scene> {
    if !is_u3d(b) {
        return Err("This is not a 3D model that is known here.");
    }
    let mut w = World { plain: word(b, 16).unwrap_or(0) & 4 != 0, ..World::default() };
    let mut room = Room { faces: MOST_TRIANGLES, work: MOST_WORK };
    w.blocks(b, 0, 0, &(0, String::new()), &mut room)?;
    w.scene()
}

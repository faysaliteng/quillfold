//! Reads the outlines of letters out of the font programs in a file, whatever kind they are.
use crate::glyphs::{standard, Program, Shapes};
use crate::webfont::Seg;
use ttf_parser::{cff, Face, GlyphId, OutlineBuilder};

/// Collects an outline, turned into parts of the font size by a matrix.
struct Pen {
    m: [f32; 6],
    at: (f32, f32),
    out: Vec<Seg>,
}
impl Pen {
    fn new(m: [f32; 6]) -> Pen {
        Pen { m, at: (0.0, 0.0), out: vec![] }
    }
    fn p(&self, x: f32, y: f32) -> (f32, f32) {
        let m = self.m;
        (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5])
    }
}
impl OutlineBuilder for Pen {
    fn move_to(&mut self, x: f32, y: f32) {
        self.at = (x, y);
        let p = self.p(x, y);
        self.out.push(Seg::Move(p.0, p.1));
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.at = (x, y);
        let p = self.p(x, y);
        self.out.push(Seg::Line(p.0, p.1));
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let a = self.at;
        let k = |a: f32, b: f32| a + (b - a) * 2.0 / 3.0;
        self.curve_to(k(a.0, x1), k(a.1, y1), k(x, x1), k(y, y1), x, y);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        self.at = (x, y);
        let (a, b, c) = (self.p(x1, y1), self.p(x2, y2), self.p(x, y));
        self.out.push(Seg::Cubic(a.0, a.1, b.0, b.1, c.0, c.1));
    }
    fn close(&mut self) {}
}

impl Program {
    /// The outline of a shape, in parts of the font size with y going up. Blanks have an empty one.
    /// None if the font cannot be read there.
    pub fn outline(&self, g: u16) -> Option<Vec<Seg>> {
        match self {
            Program::TrueType(d) => {
                let f = Face::parse(d, 0).ok()?;
                let k = 1.0 / f.units_per_em() as f32;
                let mut pen = Pen::new([k, 0.0, 0.0, k, 0.0, 0.0]);
                f.outline_glyph(GlyphId(g), &mut pen);
                (g < f.number_of_glyphs()).then_some(pen.out)
            }
            Program::Named(n) => match &n.shapes {
                Shapes::Cff(d) => {
                    let t = cff::Table::parse(d)?;
                    let m = t.matrix();
                    let mut pen = Pen::new([m.sx, m.ky, m.kx, m.sy, m.tx, m.ty]);
                    match t.outline(GlyphId(g), &mut pen) {
                        Ok(_) => Some(pen.out),
                        // Blanks count as a mistake there, and the kinds of mistakes are kept private.
                        Err(e) => (format!("{e:?}") == "ZeroBBox").then(Vec::new),
                    }
                }
                Shapes::Type1(t) => {
                    let mut r = Runner { t, pen: Pen::new(t.matrix), x: 0.0, y: 0.0, side: 0.0, flex: None, open: false };
                    r.run(t.shapes.get(g as usize)?, &mut vec![], &mut vec![], 0)?;
                    Some(r.pen.out)
                }
                Shapes::None => None,
            },
        }
    }
}

/// The instructions of a Type 1 font, already without their lock.
pub(crate) struct Type1 {
    pub matrix: [f32; 6],
    pub shapes: Vec<Vec<u8>>,
    pub pieces: Vec<Vec<u8>>,
    /// The shape for each name in the table that accents are looked up in.
    pub letters: Vec<Option<u16>>,
}
impl Type1 {
    /// Which shapes the usual table from codes to names leads to.
    pub fn letters(names: &std::collections::HashMap<String, u16>) -> Vec<Option<u16>> {
        standard().iter().map(|n| names.get((*n)?).copied()).collect()
    }
}
struct Runner<'a> {
    t: &'a Type1,
    pen: Pen,
    x: f32,
    y: f32,
    side: f32,
    /// The points of a very flat curve, which come as moves.
    flex: Option<Vec<(f32, f32)>>,
    open: bool,
}
impl Runner<'_> {
    fn go(&mut self, dx: f32, dy: f32) {
        self.x += dx;
        self.y += dy;
        if self.flex.is_none() {
            self.pen.move_to(self.x, self.y);
            self.open = true;
        }
    }
    fn line(&mut self, dx: f32, dy: f32) {
        self.x += dx;
        self.y += dy;
        self.pen.line_to(self.x, self.y);
    }
    fn curve(&mut self, v: [f32; 6]) {
        let a = (self.x + v[0], self.y + v[1]);
        let b = (a.0 + v[2], a.1 + v[3]);
        (self.x, self.y) = (b.0 + v[4], b.1 + v[5]);
        self.pen.curve_to(a.0, a.1, b.0, b.1, self.x, self.y);
    }
    /// Returns whether the shape has ended.
    fn run(&mut self, s: &[u8], v: &mut Vec<f32>, post: &mut Vec<f32>, depth: usize) -> Option<bool> {
        if depth > 10 {
            return None;
        }
        let at = |i: usize| s.get(i).map(|b| *b as i32);
        let mut i = 0;
        while i < s.len() {
            let b = at(i)?;
            i += 1;
            match b {
                32..=246 => v.push((b - 139) as f32),
                247..=250 => {
                    v.push(((b - 247) * 256 + at(i)? + 108) as f32);
                    i += 1;
                }
                251..=254 => {
                    v.push((-(b - 251) * 256 - at(i)? - 108) as f32);
                    i += 1;
                }
                255 => {
                    v.push((at(i)? << 24 | at(i + 1)? << 16 | at(i + 2)? << 8 | at(i + 3)?) as f32);
                    i += 4;
                }
                10 => {
                    let n = v.pop()? as usize;
                    if self.run(self.t.pieces.get(n)?, v, post, depth + 1)? {
                        return Some(true);
                    }
                }
                11 => return Some(false),
                14 => return Some(true),
                12 => {
                    let c = at(i)?;
                    i += 1;
                    match c {
                        6 => {
                            let [_, dx, dy, base, accent] = v[..] else { return None };
                            let gap = self.side + dx - v[0];
                            let of = |c: f32| *self.t.letters.get(c as usize)?;
                            let (base, accent) = (of(base)?, of(accent)?);
                            for (g, x, y) in [(base, 0.0, 0.0), (accent, gap, dy)] {
                                let mut m = self.t.matrix;
                                (m[4], m[5]) = (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]);
                                let mut r = Runner { t: self.t, pen: Pen::new(m), x: 0.0, y: 0.0, side: 0.0, flex: None, open: false };
                                r.run(self.t.shapes.get(g as usize)?, &mut vec![], &mut vec![], depth + 5)?;
                                self.pen.out.extend(r.pen.out);
                            }
                            return Some(true);
                        }
                        7 => {
                            (self.x, self.y) = (*v.first()?, *v.get(1)?);
                            self.side = self.x;
                            v.clear();
                        }
                        12 => {
                            let (b, a) = (v.pop()?, v.pop()?);
                            v.push(a / b);
                        }
                        16 => {
                            let (what, n) = (v.pop()? as i32, v.pop()? as usize);
                            // They come back in the order in which they were given.
                            *post = v.split_off(v.len().checked_sub(n)?).into_iter().rev().collect();
                            match what {
                                1 => self.flex = Some(vec![]),
                                2 => {
                                    let p = (self.x, self.y);
                                    self.flex.as_mut()?.push(p);
                                }
                                0 => {
                                    // The first point only says how flat the curve is.
                                    let p = self.flex.take()?;
                                    let [_, a, b, c, d, e, f] = p[..] else { return None };
                                    self.pen.curve_to(a.0, a.1, b.0, b.1, c.0, c.1);
                                    self.pen.curve_to(d.0, d.1, e.0, e.1, f.0, f.1);
                                }
                                _ => {}
                            }
                        }
                        17 => v.push(post.pop().unwrap_or(0.0)),
                        // Hints, and the place of the point, which has been kept all along.
                        _ => v.clear(),
                    }
                }
                _ => {
                    match (b, v.as_slice()) {
                        (13, &[side, _]) => {
                            (self.x, self.y) = (side, 0.0);
                            self.side = side;
                        }
                        (4, &[.., dy]) => self.go(0.0, dy),
                        (21, &[.., dx, dy]) => self.go(dx, dy),
                        (22, &[.., dx]) => self.go(dx, 0.0),
                        (5, &[.., dx, dy]) => self.line(dx, dy),
                        (6, &[.., dx]) => self.line(dx, 0.0),
                        (7, &[.., dy]) => self.line(0.0, dy),
                        (8, &[.., a, b, c, d, e, f]) => self.curve([a, b, c, d, e, f]),
                        (30, &[.., a, b, c, d]) => self.curve([0.0, a, b, c, d, 0.0]),
                        (31, &[.., a, b, c, d]) => self.curve([a, 0.0, b, c, 0.0, d]),
                        (1 | 3 | 9, _) => {}
                        _ => return None,
                    }
                    v.clear();
                }
            }
        }
        Some(false)
    }
}

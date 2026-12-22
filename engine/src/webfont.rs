//! Makes a small TrueType font out of glyph outlines, so that the window can show text with the letters of the document.

/// One piece of an outline, in parts of the font size, with y going up.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Seg {
    Move(f32, f32),
    Line(f32, f32),
    Cubic(f32, f32, f32, f32, f32, f32),
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Outline {
    pub adv: f32,
    pub segs: Vec<Seg>,
}

impl Outline {
    pub fn bounds(&self) -> Option<[f32; 4]> {
        let mut b: Option<[f32; 4]> = None;
        for s in &self.segs {
            let (x, y) = match *s {
                Seg::Move(x, y) | Seg::Line(x, y) | Seg::Cubic(_, _, _, _, x, y) => (x, y),
            };
            b = Some(b.map_or([x, y, x, y], |b| [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)]));
        }
        b
    }
}

const EM: f32 = 2048.0;

/// Points of closed curves, with whether each lies on the curve.
fn contours(o: &Outline, wide: f32) -> Vec<Vec<(i16, i16, bool)>> {
    let r = |v: f32| (v * EM).round().clamp(-16000.0, 16000.0) as i16;
    let mut out: Vec<Vec<(i16, i16, bool)>> = vec![];
    let mut at = (0.0f32, 0.0f32);
    let push = |out: &mut Vec<Vec<(i16, i16, bool)>>, x: f32, y: f32, on: bool| {
        if let Some(c) = out.last_mut() {
            c.push((r(x * wide), r(y), on));
        }
    };
    for s in &o.segs {
        match *s {
            Seg::Move(x, y) => {
                out.push(vec![]);
                push(&mut out, x, y, true);
                at = (x, y);
            }
            Seg::Line(x, y) => {
                push(&mut out, x, y, true);
                at = (x, y);
            }
            Seg::Cubic(x1, y1, x2, y2, x3, y3) => {
                // Cut into parts that a quadratic curve follows closely enough.
                let off = ((x3 - 3.0 * x2 + 3.0 * x1 - at.0).hypot(y3 - 3.0 * y2 + 3.0 * y1 - at.1)) * EM * 0.0481;
                let n = off.powf(1.0 / 3.0).ceil().clamp(1.0, 6.0) as usize;
                let p = |t: f32| {
                    let u = 1.0 - t;
                    let k = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
                    (k[0] * at.0 + k[1] * x1 + k[2] * x2 + k[3] * x3, k[0] * at.1 + k[1] * y1 + k[2] * y2 + k[3] * y3)
                };
                let d = |t: f32| {
                    let u = 1.0 - t;
                    let k = [3.0 * u * u, 6.0 * u * t, 3.0 * t * t];
                    (k[0] * (x1 - at.0) + k[1] * (x2 - x1) + k[2] * (x3 - x2), k[0] * (y1 - at.1) + k[1] * (y2 - y1) + k[2] * (y3 - y2))
                };
                for i in 0..n {
                    let (t0, t1) = (i as f32 / n as f32, (i + 1) as f32 / n as f32);
                    let (a, b, da, db, h) = (p(t0), p(t1), d(t0), d(t1), (t1 - t0) / 4.0);
                    push(&mut out, (a.0 + b.0) / 2.0 + (da.0 - db.0) * h, (a.1 + b.1) / 2.0 + (da.1 - db.1) * h, false);
                    push(&mut out, b.0, b.1, true);
                }
                at = (x3, y3);
            }
        }
    }
    for c in &mut out {
        while c.len() > 1 && c.first() == c.last() {
            c.pop();
        }
    }
    out.retain(|c| c.len() > 2);
    out
}

fn be16(v: &mut Vec<u8>, n: i32) {
    v.extend((n as u16).to_be_bytes());
}
fn be32(v: &mut Vec<u8>, n: u32) {
    v.extend(n.to_be_bytes());
}

/// Builds the font. `wide` stretches every letter sideways. The letters have to be in order and without doubles.
pub(crate) fn build(name: &str, glyphs: &[(char, Outline)], wide: f32) -> Vec<u8> {
    let (mut glyf, mut loca, mut hmtx) = (vec![], vec![0u32, 0], vec![]);
    let (mut most_points, mut most_curves, mut widest) = (0, 0, 0);
    let mut all = [0i16; 4];
    be16(&mut hmtx, 1024);
    be16(&mut hmtx, 0);
    for (_, o) in glyphs {
        let cs = contours(o, wide);
        let pts: Vec<_> = cs.iter().flatten().copied().collect();
        let adv = (o.adv * wide * EM).round().clamp(0.0, 30000.0) as i32;
        widest = widest.max(adv);
        let left = pts.iter().map(|p| p.0).min().unwrap_or(0);
        be16(&mut hmtx, adv);
        be16(&mut hmtx, left as i32);
        if !pts.is_empty() {
            most_points = most_points.max(pts.len());
            most_curves = most_curves.max(cs.len());
            let b = [left, pts.iter().map(|p| p.1).min().unwrap(), pts.iter().map(|p| p.0).max().unwrap(), pts.iter().map(|p| p.1).max().unwrap()];
            all = [all[0].min(b[0]), all[1].min(b[1]), all[2].max(b[2]), all[3].max(b[3])];
            be16(&mut glyf, cs.len() as i32);
            b.iter().for_each(|v| be16(&mut glyf, *v as i32));
            let mut end = -1;
            for c in &cs {
                end += c.len() as i32;
                be16(&mut glyf, end);
            }
            be16(&mut glyf, 0);
            glyf.extend(pts.iter().map(|p| p.2 as u8));
            for axis in [0, 1] {
                let mut last = 0;
                for p in &pts {
                    let v = if axis == 0 { p.0 } else { p.1 } as i32;
                    be16(&mut glyf, v - last);
                    last = v;
                }
            }
            while glyf.len() % 4 != 0 {
                glyf.push(0);
            }
        }
        loca.push(glyf.len() as u32);
    }
    let count = glyphs.len() as i32 + 1;

    // Runs of letters that follow each other.
    let mut runs: Vec<(u32, u32, u32)> = vec![];
    for (i, (c, _)) in glyphs.iter().enumerate() {
        let (c, g) = (*c as u32, i as u32 + 1);
        match runs.last_mut() {
            Some(r) if r.1 + 1 == c => r.1 = c,
            _ => runs.push((c, c, g)),
        }
    }
    let mut small: Vec<_> = runs.iter().filter(|r| r.1 < 0xFFFF).copied().collect();
    small.push((0xFFFF, 0xFFFF, 0));
    let mut four = vec![];
    let n = small.len() as i32;
    let log = (n as f32).log2().floor() as i32;
    for v in [4, 16 + 8 * n, 0, 2 * n, 2 << log, log, 2 * n - (2 << log)] {
        be16(&mut four, v);
    }
    small.iter().for_each(|r| be16(&mut four, r.1 as i32));
    be16(&mut four, 0);
    small.iter().for_each(|r| be16(&mut four, r.0 as i32));
    small.iter().for_each(|r| be16(&mut four, if r.0 == 0xFFFF { 1 } else { r.2 as i32 - r.0 as i32 }));
    small.iter().for_each(|_| be16(&mut four, 0));
    let mut twelve = vec![];
    be16(&mut twelve, 12);
    be16(&mut twelve, 0);
    for v in [16 + 12 * runs.len() as u32, 0, runs.len() as u32] {
        be32(&mut twelve, v);
    }
    runs.iter().for_each(|r| [r.0, r.1, r.2].iter().for_each(|v| be32(&mut twelve, *v)));
    let mut cmap = vec![];
    for v in [0, 2, 3, 1] {
        be16(&mut cmap, v);
    }
    be32(&mut cmap, 20);
    be16(&mut cmap, 3);
    be16(&mut cmap, 10);
    be32(&mut cmap, 20 + four.len() as u32);
    cmap.extend(four);
    cmap.extend(twelve);

    let mut head = vec![];
    for v in [0x00010000, 0x00010000, 0, 0x5F0F3CF5] {
        be32(&mut head, v);
    }
    be16(&mut head, 3);
    be16(&mut head, EM as i32);
    head.extend([0; 16]);
    all.iter().for_each(|v| be16(&mut head, *v as i32));
    for v in [0, 8, 2, 1, 0] {
        be16(&mut head, v);
    }
    // The same height for every font, so that lines do not move when the letters change.
    let (up, down) = (1638, -410);
    let mut hhea = vec![];
    be32(&mut hhea, 0x00010000);
    for v in [up, down, 0, widest, all[0] as i32, 0, all[2] as i32, 1, 0, 0, 0, 0, 0, 0, 0, count] {
        be16(&mut hhea, v);
    }
    let mut maxp = vec![];
    be32(&mut maxp, 0x00010000);
    for v in [count, most_points as i32, most_curves as i32, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0] {
        be16(&mut maxp, v);
    }
    let mut os2 = vec![];
    for v in [4, 1024, 400, 5, 0, 1331, 1434, 0, 287, 1331, 1434, 0, 983, 102, 530, 0] {
        be16(&mut os2, v);
    }
    os2.extend([0; 26]);
    os2.extend(b"QLFD");
    let (lo, hi) = (glyphs.first().map_or(32, |g| g.0 as u32).min(0xFFFF), glyphs.last().map_or(32, |g| g.0 as u32).min(0xFFFF));
    for v in [0x40, lo as i32, hi as i32, up, down, 0, up, -down, 1, 0, 0, 0, 1000, 1434, 0, 32, 1] {
        be16(&mut os2, v);
    }
    let names: Vec<(i32, String)> = vec![(1, name.into()), (2, "Regular".into()), (3, name.into()), (4, name.into()), (5, "Version 1.0".into()), (6, name.into())];
    let mut words = vec![];
    let mut table = vec![];
    be16(&mut table, 0);
    be16(&mut table, names.len() as i32);
    be16(&mut table, 6 + 12 * names.len() as i32);
    for (id, s) in &names {
        let b: Vec<u8> = s.encode_utf16().flat_map(u16::to_be_bytes).collect();
        for v in [3, 1, 0x409, *id, b.len() as i32, words.len() as i32] {
            be16(&mut table, v);
        }
        words.extend(b);
    }
    table.extend(words);
    let mut post = vec![];
    be32(&mut post, 0x00030000);
    post.extend([0; 28]);

    let mut offsets = vec![];
    loca.iter().for_each(|v| be32(&mut offsets, *v));
    if glyf.is_empty() {
        glyf.push(0);
    }
    let tables: [(&[u8; 4], Vec<u8>); 10] = [(b"OS/2", os2), (b"cmap", cmap), (b"glyf", glyf), (b"head", head), (b"hhea", hhea), (b"hmtx", hmtx), (b"loca", offsets), (b"maxp", maxp), (b"name", table), (b"post", post)];
    let sum = |b: &[u8]| b.chunks(4).fold(0u32, |n, c| n.wrapping_add(u32::from_be_bytes(std::array::from_fn(|i| c.get(i).copied().unwrap_or(0)))));
    let mut out = vec![];
    be32(&mut out, 0x00010000);
    for v in [tables.len() as i32, 128, 3, 32] {
        be16(&mut out, v);
    }
    let mut at = 12 + 16 * tables.len();
    let mut head_at = 0;
    for (tag, b) in &tables {
        out.extend(*tag);
        be32(&mut out, sum(b));
        be32(&mut out, at as u32);
        be32(&mut out, b.len() as u32);
        if *tag == b"head" {
            head_at = at;
        }
        at += b.len().div_ceil(4) * 4;
    }
    for (_, b) in &tables {
        out.extend(b);
        out.resize(out.len().div_ceil(4) * 4, 0);
    }
    let fix = 0xB1B0AFBAu32.wrapping_sub(sum(&out));
    out[head_at + 8..head_at + 12].copy_from_slice(&fix.to_be_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_font_made_here_can_be_read() {
        let ring = Outline { adv: 0.6, segs: vec![Seg::Move(0.1, 0.0), Seg::Cubic(0.1, 0.4, 0.5, 0.4, 0.5, 0.0), Seg::Line(0.1, 0.0)] };
        let list = [(' ', Outline { adv: 0.25, segs: vec![] }), ('A', ring.clone()), ('B', ring.clone()), ('é', ring)];
        for wide in [1.0, 0.5] {
            let b = build("Test", &list, wide);
            let f = ttf_parser::Face::parse(&b, 0).unwrap();
            assert_eq!(f.number_of_glyphs(), 5);
            let g = f.glyph_index('é').unwrap();
            assert_eq!(f.glyph_hor_advance(g), Some((0.6 * wide * 2048.0f32).round() as u16));
            let r = f.glyph_bounding_box(g).unwrap();
            // The top of this curve is at 0.75 of the height of its handles.
            assert!((r.x_max as f32 - 0.5 * wide * 2048.0).abs() < 2.0 && (r.y_max as f32 - 0.3 * 2048.0).abs() < 40.0, "{r:?}");
            assert!(f.glyph_index('C').is_none());
        }
    }
}

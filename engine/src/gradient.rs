//! Colours that run into each other: what a shading of the file looks like, and how one is written.
use crate::file::get;
use crate::graphics::{Area, Change};
use crate::shapes::{colour, to_page};
use crate::surgery::{invert, mul, num, Mat};
use crate::{Doc, Geo};
use anyhow::{bail, Context, Result};
use lopdf::{dictionary, Dictionary, Document, Object};
use serde::{Deserialize, Serialize};

type P2 = (f32, f32);
type Rgb = [u8; 3];

/// How an area is filled.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(default)]
pub struct Paint {
    pub fill: Rgb,
    /// With a second colour, the fill runs from one to the other in this direction, clockwise from left to right.
    pub fill2: Option<Rgb>,
    pub angle: f32,
    /// From the middle to the edge instead.
    pub radial: bool,
    /// Colours on the way, each with its place between 0 and 1.
    pub more: Vec<(f32, Rgb)>,
}
impl Paint {
    /// All colours in order, with their places.
    fn stops(&self) -> Vec<(f32, Rgb)> {
        let mut out = vec![(0.0, self.fill)];
        let mut more: Vec<_> = self.more.iter().filter(|m| m.0.is_finite()).take(30).copied().collect();
        more.sort_by(|a, b| a.0.total_cmp(&b.0));
        for (at, c) in more {
            // Two colours at one place make a hard edge, which needs a little room.
            let at = at.clamp(out.last().unwrap().0 + 0.001, 0.99);
            out.push((at, c));
        }
        out.push((1.0, self.fill2.unwrap_or(self.fill)));
        out
    }
    fn function(&self) -> Object {
        let real = |c: Rgb| c.map(|v| Object::from(v as f32 / 255.0)).to_vec();
        let unit = || vec![0.into(), 1.into()];
        let s = self.stops();
        let mut parts: Vec<Object> = s.windows(2).map(|w| dictionary! { "FunctionType" => 2, "Domain" => unit(), "C0" => real(w[0].1), "C1" => real(w[1].1), "N" => 1 }.into()).collect();
        if parts.len() == 1 {
            return parts.remove(0);
        }
        let bounds: Vec<Object> = s[1..s.len() - 1].iter().map(|p| p.0.into()).collect();
        let encode: Vec<Object> = parts.iter().flat_map(|_| unit()).collect();
        dictionary! { "FunctionType" => 3, "Domain" => unit(), "Functions" => parts, "Bounds" => bounds, "Encode" => encode }.into()
    }
    /// The same line of colours, whichever end it is told from.
    fn like(&self, o: &Paint) -> bool {
        let turn = (self.angle - o.angle).rem_euclid(360.0);
        self.radial == o.radial && (self.radial || turn.min(360.0 - turn) < 0.5)
    }
}

/// Where an area is, for a fill that covers it: points that limit it, its middle, and half of its two sides. All on the page.
pub(crate) struct Place {
    pub points: Vec<P2>,
    pub mid: P2,
    pub sides: [P2; 2],
    /// How far its edge is from the middle, counted in halves of its sides.
    pub reach: f32,
}
impl Place {
    /// An area whose sides are as they are displayed.
    pub fn new(points: Vec<P2>, v: Mat) -> Place {
        let back = invert(v).unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        let seen: Vec<P2> = points.iter().map(|&p| crate::shapes::apply(back, p)).collect();
        let b = seen.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |b: Area, q| (b.0.min(q.0), b.1.min(q.1), b.2.max(q.0), b.3.max(q.1)));
        let (c, w, h) = (((b.0 + b.2) / 2.0, (b.1 + b.3) / 2.0), ((b.2 - b.0) / 2.0).max(1e-3), ((b.3 - b.1) / 2.0).max(1e-3));
        let reach = seen.iter().map(|q| ((q.0 - c.0) / w).hypot((q.1 - c.1) / h)).fold(0.0, f32::max).clamp(1.0, 1.42);
        Place { points, mid: crate::shapes::apply(v, c), sides: [(w * v[0], w * v[1]), (h * v[2], h * v[3])], reach }
    }
}

/// A shading that fills an area, and the matrix from its coordinates to the page. `v` leads from the page as displayed to its coordinates.
pub(crate) fn shading(g: &Paint, at: &Place, v: Mat) -> (Dictionary, Mat) {
    let same = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
    let (kind, coords, m) = if g.radial {
        let ([a, b], r) = (at.sides, at.reach);
        (3, vec![0.0, 0.0, 0.0, 0.0, 0.0, 1.0], [a.0 * r, a.1 * r, b.0 * r, b.1 * r, at.mid.0, at.mid.1])
    } else {
        let (sin, cos) = g.angle.to_radians().sin_cos();
        let (x, y) = (cos * v[0] + sin * v[2], cos * v[1] + sin * v[3]);
        let far = at.points.iter().map(|q| ((q.0 - at.mid.0) * x + (q.1 - at.mid.1) * y).abs()).fold(1e-3, f32::max) / (x * x + y * y);
        (2, vec![at.mid.0 - x * far, at.mid.1 - y * far, at.mid.0 + x * far, at.mid.1 + y * far], same)
    };
    let coords: Vec<Object> = coords.into_iter().map(Object::from).collect();
    (dictionary! { "ShadingType" => kind, "ColorSpace" => "DeviceRGB", "Coords" => coords, "Function" => g.function(), "Extend" => vec![true.into(), true.into()] }, m)
}

// ---- Reading the shadings of others

fn floats(d: &Document, x: &Dictionary, key: &str) -> Option<Vec<f32>> {
    get(d, x, key)?.as_array().ok()?.iter().map(|o| d.dereference(o).ok()?.1.as_float().ok()).collect()
}
fn dict_of(o: &Object) -> Option<&Dictionary> {
    match o {
        Object::Dictionary(x) => Some(x),
        Object::Stream(s) => Some(&s.dict),
        _ => None,
    }
}
/// What a function with one input says for `t`. Programs in PostScript are not run.
fn value(d: &Document, f: &Object, t: f32, depth: usize) -> Option<Vec<f32>> {
    let (_, f) = d.dereference(f).ok()?;
    let x = dict_of(f)?;
    let dom = floats(d, x, "Domain")?;
    let &[lo, hi] = dom.as_slice() else { return None };
    let t = t.clamp(lo.min(hi), hi.max(lo));
    match get(d, x, "FunctionType")?.as_i64().ok()? {
        2 => {
            let c0 = floats(d, x, "C0").unwrap_or(vec![0.0]);
            let c1 = floats(d, x, "C1").unwrap_or(vec![1.0]);
            let n = get(d, x, "N")?.as_float().ok()?;
            Some(c0.iter().zip(&c1).map(|(a, b)| a + t.powf(n) * (b - a)).collect())
        }
        3 if depth < 4 => {
            let parts = get(d, x, "Functions")?.as_array().ok()?;
            let (bounds, enc) = (floats(d, x, "Bounds")?, floats(d, x, "Encode")?);
            let k = bounds.iter().take_while(|&&b| t >= b).count().min(parts.len().checked_sub(1)?);
            let a = if k == 0 { lo } else { bounds[k - 1] };
            let b = bounds.get(k).copied().unwrap_or(hi);
            let (e0, e1) = (*enc.get(2 * k)?, *enc.get(2 * k + 1)?);
            value(d, &parts[k], if (b - a).abs() < 1e-9 { e0 } else { e0 + (t - a) / (b - a) * (e1 - e0) }, depth + 1)
        }
        0 => {
            let Object::Stream(s) = f else { return None };
            let size = *floats(d, x, "Size")?.first()? as usize;
            let bits = get(d, x, "BitsPerSample")?.as_i64().ok()?;
            let range = floats(d, x, "Range")?;
            let n = range.len() / 2;
            if size == 0 || !matches!(bits, 8 | 16) {
                return None;
            }
            let data = s.get_plain_content().ok()?;
            let enc = floats(d, x, "Encode").unwrap_or(vec![0.0, size as f32 - 1.0]);
            let dec = floats(d, x, "Decode").unwrap_or(range);
            let e = (enc[0] + (t - lo) / (hi - lo) * (enc.get(1)? - enc[0])).clamp(0.0, size as f32 - 1.0);
            let sample = |i: usize, j: usize| -> Option<f32> {
                let at = i * n + j;
                let v = if bits == 8 { *data.get(at)? as f32 / 255.0 } else { u16::from_be_bytes([*data.get(2 * at)?, *data.get(2 * at + 1)?]) as f32 / 65535.0 };
                Some(dec[2 * j] + v * (dec[2 * j + 1] - dec[2 * j]))
            };
            let i = (e as usize).min(size - 1);
            (0..n).map(|j| Some(sample(i, j)? + (e - i as f32) * (sample((i + 1).min(size - 1), j)? - sample(i, j)?))).collect()
        }
        _ => None,
    }
}
pub(crate) fn to_rgb(space: &str, c: &[f32]) -> Option<Rgb> {
    let b = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    match (space, c) {
        ("gray", &[g]) => Some([b(g); 3]),
        ("rgb", &[r, g, l]) => Some([b(r), b(g), b(l)]),
        ("cmyk", &[c, m, y, k]) => Some([c, m, y].map(|v| b((1.0 - v) * (1.0 - k)))),
        _ => None,
    }
}
pub(crate) fn space(d: &Document, o: &Object) -> Option<&'static str> {
    let (_, o) = d.dereference(o).ok()?;
    Some(match o {
        Object::Name(n) => match n.as_slice() {
            b"DeviceGray" => "gray",
            b"DeviceRGB" => "rgb",
            b"DeviceCMYK" => "cmyk",
            _ => return None,
        },
        Object::Array(a) => match a.first()?.as_name().ok()? {
            b"CalGray" => "gray",
            b"CalRGB" => "rgb",
            b"ICCBased" => match get(d, dict_of(d.dereference(a.get(1)?).ok()?.1)?, "N")?.as_i64().ok()? {
                1 => "gray",
                3 => "rgb",
                4 => "cmyk",
                _ => return None,
            },
            _ => return None,
        },
        _ => return None,
    })
}

/// The colours of a shading, and the way they go in its own coordinates.
pub(crate) struct Known {
    paint: Paint,
    way: P2,
}
impl Known {
    /// One colour.
    pub fn plain(fill: Rgb) -> Known {
        Known { paint: Paint { fill, ..Paint::default() }, way: (0.0, 0.0) }
    }
    /// The same for one that is drawn with this matrix, as it is displayed.
    pub fn drawn(&self, ctm: Mat, geo: &Geo) -> Option<Paint> {
        let (m, (x, y)) = (mul(ctm, invert(to_page(geo))?), self.way);
        let deg = (x * m[1] + y * m[3]).atan2(x * m[0] + y * m[2]).to_degrees();
        Some(Paint { angle: if self.paint.radial { 0.0 } else { (deg * 100.0).round() / 100.0 }, ..self.paint.clone() })
    }
}
pub(crate) fn read(d: &Document, x: &Dictionary) -> Option<Known> {
    let kind = get(d, x, "ShadingType")?.as_i64().ok()?;
    let c = floats(d, x, "Coords")?;
    let (from, to) = match (kind, c.as_slice()) {
        (2, &[a, b, c, d]) => ((a, b), (c, d)),
        (3, c) if c.len() == 6 => ((0.0, 0.0), (1.0, 0.0)),
        _ => return None,
    };
    let sp = space(d, x.get(b"ColorSpace").ok()?)?;
    let dom = floats(d, x, "Domain").unwrap_or(vec![0.0, 1.0]);
    let f = x.get(b"Function").ok()?;
    let at = |t: f32| -> Option<Rgb> {
        let t = dom[0] + t * (*dom.get(1)? - dom[0]);
        match d.dereference(f).ok()?.1 {
            Object::Array(all) => to_rgb(sp, &all.iter().map(|f| value(d, f, t, 0)?.first().copied()).collect::<Option<Vec<f32>>>()?),
            _ => to_rgb(sp, &value(d, f, t, 0)?),
        }
    };
    // Its colours in many places, and then only those that the straight way between others does not hit.
    const N: usize = 128;
    let all: Vec<Rgb> = (0..=N).map(|i| at(i as f32 / N as f32)).collect::<Option<_>>()?;
    let mut keep = vec![0, N];
    // A colour that was put between two others shows as a joint, also while it is the one that was there anyway.
    let joints = d.dereference(f).ok().and_then(|f| floats(d, dict_of(f.1)?, "Bounds")).unwrap_or_default();
    if joints.len() <= 8 {
        keep.extend(joints.iter().map(|b| ((b - dom[0]) / (dom[1] - dom[0]) * N as f32).round() as usize).filter(|i| (1..N).contains(i)));
        keep.sort();
        keep.dedup();
    }
    loop {
        let mut worst = (5.0, 0);
        for w in keep.windows(2) {
            for i in w[0] + 1..w[1] {
                let t = (i - w[0]) as f32 / (w[1] - w[0]) as f32;
                let off = (0..3).map(|k| (all[w[0]][k] as f32 * (1.0 - t) + all[w[1]][k] as f32 * t - all[i][k] as f32).abs()).fold(0.0, f32::max);
                if off > worst.0 {
                    worst = (off, i);
                }
            }
        }
        if worst.1 == 0 || keep.len() > 12 {
            break;
        }
        keep.push(worst.1);
        keep.sort();
    }
    let one = keep.len() == 2 && all[0] == all[N];
    let more = keep[1..keep.len() - 1].iter().map(|&i| ((i as f32 / N as f32 * 100.0).round() / 100.0, all[i])).collect();
    Some(Known { paint: Paint { fill: all[0], fill2: (!one).then_some(all[N]), angle: 0.0, radial: kind == 3, more }, way: (to.0 - from.0, to.1 - from.1) })
}

/// What takes the place of the shading `x`: the same with other colours, or a new one for the area that shows it.
pub(crate) fn instead(d: &Document, x: &Dictionary, g: &Paint, ctm: Mat, seen: Area, geo: &Geo) -> Result<(Dictionary, Mat)> {
    let v = to_page(geo);
    let was = read(d, x).and_then(|k| k.drawn(ctm, geo)).context("The colours of this shading are made in a way that cannot be changed here.")?;
    // One colour needs no way, so the old one stays for the next time.
    if g.fill2.is_none() || g.like(&was) {
        let mut new = x.clone();
        new.set("ColorSpace", "DeviceRGB");
        new.set("Function", g.function());
        ["Domain", "Background"].iter().for_each(|k| drop(new.remove(k.as_bytes())));
        return Ok((new, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]));
    }
    let on = get(d, x, "Extend").and_then(|e| e.as_array().ok()).is_some_and(|a| a.len() == 2 && a.iter().all(|b| b.as_bool().unwrap_or(false)));
    if !on || [seen.0, seen.1, seen.2, seen.3].iter().any(|v| v.abs() > 1e5) {
        bail!("This shading ends inside its area, so only its colours can be changed.");
    }
    let at = Place::new(vec![(seen.0, seen.1), (seen.2, seen.1), (seen.2, seen.3), (seen.0, seen.3)], v);
    let (new, m) = shading(g, &at, v);
    let inv = invert(ctm).context("This object uses a scale that cannot be edited.")?;
    Ok((new, mul(m, inv)))
}

/// Path operators that fill it with this paint, inside of `q` and `Q`. `inv` leads from the page to the place where they are written.
/// `name` is asked for the name of the shading.
pub(crate) fn fill(g: &Paint, path: &str, rule: &str, points: Vec<P2>, geo: &Geo, inv: Mat, name: impl FnOnce(Dictionary) -> String) -> String {
    if g.fill2.is_none() {
        return format!("q {} rg {path} f{rule} Q\n", colour(g.fill));
    }
    let v = to_page(geo);
    let (sh, m) = shading(g, &Place::new(points, v), v);
    format!("q {path} W{rule} n {} cm /{} sh Q\n", mul(m, inv).map(num).join(" "), name(sh))
}

impl Doc {
    /// Fills a drawing of the file, or changes the colours of a shading.
    pub fn set_paint(&mut self, page: usize, id: usize, g: &Paint) -> Result<()> {
        self.guarded("Change fill", page, |d| {
            let geo = d.geo(page)?;
            let was = d.objects(page)?.into_iter().find(|o| o.id == id).context("That object is no longer there.")?;
            if !was.filled {
                bail!("This has no area that can be filled.");
            }
            d.alter(page, id, Some(Change::Paint(g.clone(), geo)))?;
            Ok(((), was.rect.grow(2.0)))
        })
    }
}

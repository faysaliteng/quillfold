//! Shapes that are drawn into the page. Each is a form that carries its own description, so that it can be changed later.
use crate::gradient::{self, Paint, Place};
use crate::graphics::{self, Area, Change, Clipping, Loose};
use crate::surgery::{invert, mul, num, Mat};
use crate::text::Sample;
use crate::{Doc, Geo, ObjView, Rect};
use anyhow::{bail, Context, Result};
use lopdf::{dictionary, Dictionary, Object, Stream};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::rc::Rc;

/// A shape, with its points as they are displayed on the page.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(default)]
pub struct Shape {
    /// line, polyline, polygon, curve, rect, rounded or ellipse
    pub kind: String,
    /// For the last three: the top left, top right and bottom left corner of the box around it. It can lean.
    pub points: Vec<(f32, f32)>,
    pub fill: Option<[u8; 3]>,
    /// With a second colour, the fill runs from one to the other in this direction, clockwise from left to right.
    pub fill2: Option<[u8; 3]>,
    pub angle: f32,
    /// It runs from the middle to the edge instead, and more colours lie on the way.
    pub radial: bool,
    pub more: Vec<(f32, [u8; 3])>,
    pub border: Option<[u8; 3]>,
    pub width: f32,
    /// solid, dashed or dotted
    pub dash: String,
    /// Of the corners of a rounded rectangle, in points.
    pub radius: f32,
    /// Arrow heads.
    pub start: bool,
    pub end: bool,
    /// It only covers what is under it.
    pub cover: bool,
}

type P2 = (f32, f32);
pub(crate) fn apply(m: Mat, p: P2) -> P2 {
    (p.0 * m[0] + p.1 * m[2] + m[4], p.0 * m[1] + p.1 * m[3] + m[5])
}
/// From places on the page as displayed to the coordinates of the page.
pub(crate) fn to_page(geo: &Geo) -> Mat {
    let (o, x, y) = (geo.page(0.0, 0.0), geo.page(1.0, 0.0), geo.page(0.0, 1.0));
    [x.0 - o.0, x.1 - o.1, y.0 - o.0, y.1 - o.1, o.0, o.1]
}
/// Turns a change of displayed places into one of page coordinates.
pub(crate) fn on_page(geo: &Geo, m: Mat) -> Result<Mat> {
    let v = to_page(geo);
    Ok(mul(mul(invert(v).context("This page has no size.")?, m), v))
}

pub(crate) fn colour(c: [u8; 3]) -> String {
    c.map(|v| num(v as f32 / 255.0)).join(" ")
}
fn at(p: P2) -> String {
    format!("{} {}", num(p.0), num(p.1))
}

impl Shape {
    fn check(&self) -> Result<()> {
        let need = match self.kind.as_str() {
            "line" | "polyline" | "curve" => 2,
            "polygon" | "rect" | "rounded" | "ellipse" => 3,
            _ => bail!("There is no such shape."),
        };
        if self.points.len() < need || self.points.len() > 20_000 || !self.points.iter().all(|p| p.0.is_finite() && p.1.is_finite()) {
            bail!("This shape needs more points.");
        }
        if self.fill.is_none() && self.border.is_none() {
            bail!("Choose a fill or a border, or nothing can be seen.");
        }
        Ok(())
    }
    fn closed(&self) -> bool {
        matches!(self.kind.as_str(), "polygon" | "rect" | "rounded" | "ellipse")
    }
    /// The outline as path operators, and the points that limit it. `p` holds the points on the page, `cut` shortens the ends.
    fn outline(&self, p: &[P2], scale: f32, cut: (f32, f32)) -> (String, Vec<P2>) {
        let mut s = String::new();
        let mix = |a: P2, b: P2, t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
        match self.kind.as_str() {
            "rect" | "rounded" | "ellipse" => {
                let (tl, tr, bl) = (p[0], p[1], p[2]);
                let br = (tr.0 + bl.0 - tl.0, tr.1 + bl.1 - tl.1);
                let c = [tl, tr, br, bl];
                if self.kind == "rect" {
                    s = format!("{} m {} l {} l {} l h", at(tl), at(tr), at(br), at(bl));
                } else {
                    let (w, h) = ((tr.0 - tl.0).hypot(tr.1 - tl.1).max(1e-3), (bl.0 - tl.0).hypot(bl.1 - tl.1).max(1e-3));
                    let r = if self.kind == "ellipse" { f32::MAX } else { self.radius.max(0.0) * scale };
                    // How much of each side belongs to a corner.
                    let (rw, rh) = ((r / w).min(0.5), (r / h).min(0.5));
                    let (rw, rh) = if self.kind == "ellipse" { (0.5, 0.5) } else { (rw.min(rh * h / w), rh.min(rw * w / h)) };
                    let part = |i: usize| if i % 2 == 0 { rw } else { rh };
                    let k = 1.0 - 0.552_285;
                    s += &format!("{} m", at(mix(c[0], c[1], rw)));
                    for i in 0..4 {
                        let (a, b, n) = (c[i], c[(i + 1) % 4], c[(i + 2) % 4]);
                        let (r1, r2) = (part(i), part(i + 1));
                        s += &format!(" {} l {} {} {} c", at(mix(b, a, r1)), at(mix(b, a, r1 * k)), at(mix(b, n, r2 * k)), at(mix(b, n, r2)));
                    }
                    s += " h";
                }
                (s, c.to_vec())
            }
            "curve" if p.len() > 2 => {
                // A smooth line through all points.
                s += &format!("{} m", at(p[0]));
                let mut hull = p.to_vec();
                for i in 0..p.len() - 1 {
                    let (a, b, c, d) = (p[i.saturating_sub(1)], p[i], p[i + 1], p[(i + 2).min(p.len() - 1)]);
                    let q = [(b.0 + (c.0 - a.0) / 6.0, b.1 + (c.1 - a.1) / 6.0), (c.0 - (d.0 - b.0) / 6.0, c.1 - (d.1 - b.1) / 6.0)];
                    s += &format!(" {} {} {} c", at(q[0]), at(q[1]), at(c));
                    hull.extend(q);
                }
                (s, hull)
            }
            _ => {
                let mut q = p.to_vec();
                let n = q.len();
                let short = |a: P2, b: P2, d: f32| mix(a, b, (d / (b.0 - a.0).hypot(b.1 - a.1).max(1e-3)).min(0.9));
                if self.start && !self.closed() {
                    q[0] = short(p[0], p[1], cut.0);
                }
                if self.end && !self.closed() {
                    q[n - 1] = short(p[n - 1], p[n - 2], cut.1);
                }
                for (i, a) in q.iter().enumerate() {
                    s += &format!("{} {} ", at(*a), if i == 0 { "m" } else { "l" });
                }
                if self.closed() {
                    s.push('h');
                }
                (s, p.to_vec())
            }
        }
    }

    /// Draws it as a form in page coordinates.
    pub(crate) fn form(&self, geo: &Geo) -> Result<Loose> {
        self.check()?;
        let v = to_page(geo);
        let scale = (v[0] * v[3] - v[1] * v[2]).abs().sqrt();
        let p: Vec<P2> = self.points.iter().map(|&q| apply(v, q)).collect();
        let border = self.border.filter(|_| self.width > 0.0);
        let w = if border.is_some() { self.width.clamp(0.0, 200.0) * scale } else { 0.0 };
        let head = (3.5 * w).max(6.0 * scale);
        let (path, mut ends) = self.outline(&p, scale, (head * 0.8, head * 0.8));
        let mut s = String::from("q\n");
        let mut res = Dictionary::new();
        // Lines have no inside.
        let fill = self.fill.filter(|_| self.closed());
        match (fill, self.fill2) {
            (Some(a), Some(b)) => {
                let g = Paint { fill: a, fill2: Some(b), angle: self.angle, radial: self.radial, more: self.more.clone() };
                let half = |a: P2, b: P2| ((b.0 - a.0) / 2.0, (b.1 - a.1) / 2.0);
                let area = if self.kind == "polygon" { Place::new(ends.clone(), v) } else {
                    let round = if self.kind == "ellipse" { 1.0 } else { std::f32::consts::SQRT_2 };
                    Place { mid: ((p[1].0 + p[2].0) / 2.0, (p[1].1 + p[2].1) / 2.0), sides: [half(p[0], p[1]), half(p[0], p[2])], reach: round, points: ends.clone() }
                };
                let (sh, m) = gradient::shading(&g, &area, v);
                res.set("Shading", dictionary! { "Fill" => sh });
                s += &format!("q {path} W n {} cm /Fill sh Q\n", m.map(num).join(" "));
            }
            (Some(a), None) => s += &format!("{} rg {path} f\n", colour(a)),
            _ => {}
        }
        if let Some(c) = border {
            let dash = match self.dash.as_str() {
                "dashed" => format!("[{} {}] 0 d ", num(4.0 * w), num(2.5 * w)),
                "dotted" => format!("1 J [0 {}] 0 d ", num(2.0 * w)),
                _ => String::new(),
            };
            let join = if matches!(self.kind.as_str(), "curve" | "polyline") { "1 j 1 J " } else { "" };
            s += &format!("q {} RG {} w {join}{dash}{path} S Q\n", colour(c), num(w));
            let n = p.len();
            for (on, tip, from) in [(self.start, p[0], p[1]), (self.end, p[n - 1], p[n - 2])] {
                if on && !self.closed() {
                    let len = (tip.0 - from.0).hypot(tip.1 - from.1).max(1e-3);
                    let (x, y) = ((tip.0 - from.0) / len, (tip.1 - from.1) / len);
                    let foot = (tip.0 - x * head, tip.1 - y * head);
                    let side = head * 0.42;
                    let (a, b) = ((foot.0 - y * side, foot.1 + x * side), (foot.0 + y * side, foot.1 - x * side));
                    s += &format!("{} rg {} m {} l {} l h f\n", colour(c), at(tip), at(a), at(b));
                    ends.extend([a, b]);
                }
            }
        }
        s.push('Q');
        let e = w / 2.0;
        let full = ends.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |b: Area, q| (b.0.min(q.0 - e), b.1.min(q.1 - e), b.2.max(q.0 + e), b.3.max(q.1 + e)));
        // One point of room: smooth edges reach a little further.
        let bbox = [full.0 - 1.0, full.1 - 1.0, full.2 + 1.0, full.3 + 1.0].map(Object::from).to_vec();
        // The description moves with the form, so it uses the same coordinates.
        let own = Shape { points: p, ..self.clone() };
        let now = Object::string_literal(date());
        let form = dictionary! {
            "Type" => "XObject", "Subtype" => "Form", "BBox" => bbox, "Resources" => res,
            "Group" => dictionary! { "S" => "Transparency" }, "LastModified" => now.clone(),
            "PieceInfo" => dictionary! { "Quillfold" => dictionary! { "LastModified" => now, "Private" => Object::string_literal(serde_json::to_string(&own)?) } },
        };
        let mut form = Stream::new(form, s.into_bytes());
        let _ = form.compress();
        Ok(Loose { form, parts: HashMap::new(), full })
    }
    /// Reads the description of a shape that was drawn with this matrix.
    pub(crate) fn read(note: &str, ctm: Mat, geo: &Geo) -> Option<Shape> {
        let mut s: Shape = serde_json::from_str(note).ok()?;
        let back = mul(ctm, invert(to_page(geo))?);
        s.points.iter_mut().for_each(|p| *p = apply(back, *p));
        let was = to_page(geo);
        let k = (ctm[0] * ctm[3] - ctm[1] * ctm[2]).abs().sqrt() / (was[0] * was[3] - was[1] * was[2]).abs().sqrt();
        // Turned, its colours run another way.
        let (sin, cos) = s.angle.to_radians().sin_cos();
        let way = |x: f32, y: f32, m: Mat| (x * m[0] + y * m[2], x * m[1] + y * m[3]);
        let page = way(cos, sin, was);
        let (x, y) = way(page.0, page.1, back);
        if (x * sin - y * cos).abs() > 1e-3 * x.hypot(y) || x * cos + y * sin < 0.0 {
            s.angle = (y.atan2(x).to_degrees() * 100.0).round() / 100.0;
        }
        // Resized, its border has become wider too.
        s.width *= k;
        s.radius *= k;
        Some(s)
    }
}

fn images_of(l: &Loose) -> Vec<&Stream> {
    l.parts.values().filter_map(|o| o.as_stream().ok()).filter(|s| s.dict.get(b"Subtype").is_ok_and(|n| n.as_name().is_ok_and(|n| n == b"Image"))).collect()
}

/// Now, as PDF writes it.
pub(crate) fn date() -> String {
    let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs()) as i64;
    let (days, rest) = (t / 86400, t % 86400);
    // Days since 1 March of the year 0, in cycles of 400 years.
    let z = days + 719_468;
    let e = z - z / 146_097 * 146_097;
    let y = (e - e / 1460 + e / 36_524 - e / 146_096) / 365;
    let d = e - (365 * y + y / 4 - y / 100);
    let m = (5 * d + 2) / 153;
    let (month, day) = (if m < 10 { m + 3 } else { m - 9 }, d - (153 * m + 2) / 5 + 1);
    let year = y + z / 146_097 * 400 + (month <= 2) as i64;
    format!("D:{year:04}{month:02}{day:02}{:02}{:02}{:02}Z", rest / 3600, rest / 60 % 60, rest % 60)
}

impl Doc {
    /// Draws a shape on top of the page.
    pub fn add_shape(&mut self, page: usize, shape: &Shape, alpha: f32) -> Result<()> {
        self.guarded(if shape.cover { "Cover an area" } else { "Add shape" }, page, |d| {
            let geo = d.geo(page)?;
            let l = shape.form(&geo)?;
            let f = l.full;
            d.draw_over(page, &[(l, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0])], alpha)?;
            Ok(((), geo.view_rect(f.0, f.1, f.2, f.3).grow(2.0)))
        })
    }
    /// Draws a shape again, with other points or colours.
    pub fn set_shape(&mut self, page: usize, id: usize, shape: &Shape, alpha: f32) -> Result<()> {
        self.guarded("Change shape", page, |d| {
            let geo = d.geo(page)?;
            let was = d.objects(page)?.into_iter().find(|o| o.id == id && o.shape.is_some()).context("That shape is no longer there.")?;
            let l = shape.form(&geo)?;
            let f = l.full;
            d.alter(page, id, Some(Change::Put(l, alpha.clamp(0.0, 1.0))))?;
            Ok(((), was.rect.union(geo.view_rect(f.0, f.1, f.2, f.3)).grow(2.0)))
        })
    }
    /// Draws loose objects on top of the page, each moved by a matrix of the page.
    pub(crate) fn draw_over(&mut self, page: usize, list: &[(Loose, Mat)], alpha: f32) -> Result<()> {
        self.surgery(|f| {
            let p = f.page_iter().nth(page).context("That page is not there.")?;
            let mut res = crate::objects::page_resources(f, p);
            let mut ops = String::new();
            for (l, m) in list {
                let id = l.unpack(f);
                let x = crate::file::own(f, &mut res, "XObject");
                let name = (1..).map(|n| format!("Object{n}")).find(|n| !x.has(n.as_bytes())).unwrap();
                x.set(name.clone(), id);
                let mut set = String::new();
                if alpha < 1.0 {
                    let g = crate::file::own(f, &mut res, "ExtGState");
                    let n = (1..).map(|n| format!("Solid{n}")).find(|n| !g.has(n.as_bytes())).unwrap();
                    g.set(n.clone(), dictionary! { "Type" => "ExtGState", "ca" => alpha.max(0.0), "CA" => alpha.max(0.0) });
                    set = format!("/{n} gs ");
                }
                ops += &format!("q {set}{} cm /{name} Do Q\n", m.map(num).join(" "));
            }
            f.get_dictionary_mut(p)?.set("Resources", res);
            crate::objects::append(f, p, &ops)
        })
    }
}

/// Objects that were copied, to be pasted into this or another document.
#[derive(Clone, Default)]
pub struct Copied {
    list: Vec<Loose>,
    /// How the page was seen, so that things stay upright on a page that is turned.
    from: Option<Mat>,
    texts: Option<Rc<Sample>>,
}

/// One object of a page and what happens to it, as a matrix of displayed places.
#[derive(Deserialize, Debug, Clone)]
pub struct Moved {
    pub id: usize,
    pub m: [f32; 6],
}

fn hull(m: Mat, a: Area) -> Area {
    let c = [(a.0, a.1), (a.2, a.1), (a.0, a.3), (a.2, a.3)].map(|p| apply(m, p));
    c.iter().fold((f32::MAX, f32::MAX, f32::MIN, f32::MIN), |b, q| (b.0.min(q.0), b.1.min(q.1), b.2.max(q.0), b.3.max(q.1)))
}

impl Doc {
    /// Moves, sizes, turns, mirrors or leans several objects, and moves paragraphs, in one step.
    pub fn arrange(&mut self, page: usize, objects: &[Moved], texts: &[Moved]) -> Result<()> {
        self.guarded("Arrange", page, |d| {
            let geo = d.geo(page)?;
            let mut area: Option<Rect> = None;
            let mut grow = |r: Rect| area = Some(area.map_or(r, |a| a.union(r)));
            if !texts.is_empty() {
                let shifts: Vec<(usize, f32, f32)> = texts.iter().map(|t| (t.id, t.m[4], t.m[5])).collect();
                grow(d.shift_blocks(page, &shifts)?);
            }
            if !objects.is_empty() {
                let before = graphics::items(&*d.bytes()?, page)?;
                let moves = objects.iter().map(|o| Ok((o.id, on_page(&geo, o.m)?))).collect::<Result<HashMap<_, _>>>()?;
                let mut n = 0;
                let mut decide = |_: &graphics::Item| {
                    n += 1;
                    Ok(moves.get(&(n - 1)).map_or(Change::Keep, |m| Change::Move(*m)))
                };
                let new = graphics::edit(&*d.bytes()?, page, None, &mut decide, |_, _, s, _| Ok(s))?;
                d.reload(new)?;
                d.raw.clean = true;
                let after = graphics::items(&*d.bytes()?, page)?;
                let see = |a: Area| geo.view_rect(a.0, a.1, a.2, a.3);
                for (id, m) in &moves {
                    let (Some(a), Some(b)) = (before.get(*id), after.get(*id)) else { bail!("That object is no longer there.") };
                    let (sa, sb) = (a.seen, b.seen);
                    if sa.0 > sa.2 || sa.1 > sa.3 {
                        bail!("That object is no longer there.");
                    }
                    // Cut off at the edge of a group that it belongs to.
                    let straight = m[1].abs() + m[2].abs() < 1e-4 || m[0].abs() + m[3].abs() < 1e-4;
                    let want = hull(*m, sa);
                    let lost = |g: f32, w: f32| (g - w).abs() > 2.0;
                    if straight && (lost(sb.0, want.0) || lost(sb.1, want.1) || lost(sb.2, want.2) || lost(sb.3, want.3)) {
                        bail!("This object belongs to a group and cannot be moved out of it.");
                    }
                    grow(see(sa));
                    grow(see(sb));
                    grow(see(want));
                }
            }
            Ok(((), area.context("Nothing was chosen.")?.grow(2.0)))
        })
    }

    /// Lets the last change belong to the one before it, so that one undo takes back both.
    pub fn join_last(&mut self) {
        if self.undo.len() > 1 {
            self.undo.pop();
        }
    }

    pub(crate) fn areas(&mut self, page: usize, ids: &[usize]) -> Result<Rect> {
        let all = self.objects(page)?;
        let hit: Option<Vec<Rect>> = ids.iter().map(|i| all.iter().find(|o| o.id == *i).map(|o| o.rect)).collect();
        hit.context("That object is no longer there.")?.into_iter().reduce(Rect::union).context("Nothing was chosen.")
    }

    /// Makes objects this solid: 1 hides what is behind them, 0 cannot be seen.
    pub fn set_alpha(&mut self, page: usize, ids: &[usize], alpha: f32) -> Result<()> {
        self.guarded("Opacity", page, |d| {
            let area = d.areas(page, ids)?;
            d.each(page, &|n, _| if ids.contains(&n) { Change::Alpha(alpha.clamp(0.0, 1.0)) } else { Change::Keep })?;
            Ok(((), area.grow(2.0)))
        })
    }
    /// Shows only the part of an object inside `keep`. The rest stays in the file.
    pub fn crop_object(&mut self, page: usize, id: usize, keep: Rect) -> Result<()> {
        self.guarded("Crop", page, |d| {
            let area = d.areas(page, &[id])?;
            let part = area.meet(keep);
            if part.w < 1.0 || part.h < 1.0 {
                bail!("Nothing would be left of it.");
            }
            let a = d.geo(page)?.page_rect(keep);
            d.alter(page, id, Some(Change::Clip(a)))?;
            Ok(((), area.grow(1.0)))
        })
    }
    /// Shows only what lies inside a shape. The rest stays in the file. Open lines are closed for that.
    pub fn clip_objects(&mut self, page: usize, ids: &[usize], shape: &Shape) -> Result<()> {
        let s = Shape { kind: if shape.kind == "polyline" || shape.kind == "line" { "polygon".into() } else { shape.kind.clone() }, fill: Some([0; 3]), start: false, end: false, ..shape.clone() };
        s.check()?;
        self.guarded("Clip", page, |d| {
            let area = d.areas(page, ids)?;
            let v = to_page(&d.geo(page)?);
            let s = s.clone();
            let outline = move |back: Mat| {
                let m = mul(v, back);
                let p: Vec<P2> = s.points.iter().map(|&q| apply(m, q)).collect();
                s.outline(&p, (m[0] * m[3] - m[1] * m[2]).abs().sqrt(), (0.0, 0.0)).0
            };
            let outline: std::rc::Rc<dyn Fn(Mat) -> String> = std::rc::Rc::new(outline);
            d.each(page, &|n, _| if ids.contains(&n) { Change::Within(outline.clone()) } else { Change::Keep })?;
            if d.areas(page, ids).is_err() {
                bail!("The shape does not touch everything that is chosen, so nothing would be left of it.");
            }
            Ok(((), area.grow(1.0)))
        })
    }
    /// Moves and sizes the clipping of an object, so that the box around it is `to`. The object stays where it is.
    pub fn move_clip(&mut self, page: usize, id: usize, to: Rect) -> Result<()> {
        if !(to.w >= 1.0 && to.h >= 1.0) {
            bail!("Nothing would be left of it.");
        }
        self.guarded("Change clipping", page, |d| {
            let geo = d.geo(page)?;
            let part = |d: &mut Doc| Ok::<_, anyhow::Error>(d.objects(page)?.into_iter().find(|o| o.id == id));
            let was = part(d)?.context("That object is no longer there.")?;
            let from = was.part.context("This clipping cannot be changed. It can only be removed.")?;
            let (sx, sy) = (to.w / from.w.max(0.01), to.h / from.h.max(0.01));
            let m = on_page(&geo, [sx, 0.0, 0.0, sy, to.x - from.x * sx, to.y - from.y * sy])?;
            d.alter(page, id, Some(Change::Reclip(m)))?;
            let now = part(d)?.context("Nothing would be left of it.")?;
            // Without a part that it hides, it is no clipping any more.
            let fits = |a: Rect| (a.x - to.x).abs() + (a.y - to.y).abs() + (a.w - to.w).abs() + (a.h - to.h).abs() < 1.0;
            if !now.part.map_or(now.clip != "fixed", fits) {
                bail!("This clipping cannot be changed. It can only be removed.");
            }
            Ok(((), was.rect.union(now.rect).grow(2.0)))
        })
    }
    /// Shows all of the objects again that have a clipping around them. Returns how many still have one that has to stay,
    /// because it belongs to a group with other things in it.
    pub fn unclip_objects(&mut self, page: usize, ids: &[usize]) -> Result<usize> {
        let before = graphics::items(&*self.bytes()?, page)?;
        let kind = |i: &usize| before.get(*i).map(|x| x.clip);
        if !ids.iter().any(|i| kind(i) == Some(Clipping::Loose)) {
            if ids.iter().any(|i| kind(i) == Some(Clipping::Fixed)) {
                bail!("This clipping belongs to a group in the file. Other things need it, so it has to stay.");
            }
            bail!("Nothing hides a part of this.");
        }
        self.guarded("Remove clipping", page, |d| {
            let area = d.areas(page, ids)?;
            d.each(page, &|n, i| if ids.contains(&n) && i.clip == Clipping::Loose && !i.shading { Change::Unclip } else { Change::Keep })?;
            let left = graphics::items(&*d.bytes()?, page)?.iter().enumerate().filter(|(n, i)| ids.contains(n) && i.clip == Clipping::Fixed && !i.shading).count();
            Ok((left, area.union(d.areas(page, ids)?).grow(2.0)))
        })
    }
    /// Shows another picture in the place of one, as large as it fits without changing its shape.
    pub fn replace_picture(&mut self, page: usize, id: usize, data: &[u8]) -> Result<()> {
        use image::{DynamicImage, ImageDecoder};
        let mut r = image::ImageReader::new(std::io::Cursor::new(data)).with_guessed_format()?.into_decoder().context("This picture could not be read. Use a PNG, JPEG, WebP, GIF, BMP or TIFF file.")?;
        let turn = r.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
        let mut pic = DynamicImage::from_decoder(r).context("This picture could not be read. Use a PNG, JPEG, WebP, GIF, BMP or TIFF file.")?;
        pic.apply_orientation(turn);
        let pic = pic.to_rgba8();
        self.guarded("Replace picture", page, |d| {
            let area = d.areas(page, &[id])?;
            let i = graphics::items(&*d.bytes()?, page)?.get(id).cloned().filter(|i| i.image).context("That is not a picture.")?;
            let (w, h) = (i.ctm[0].hypot(i.ctm[1]), i.ctm[2].hypot(i.ctm[3]));
            let k = (w / pic.width() as f32).min(h / pic.height() as f32);
            let (x, y) = (pic.width() as f32 * k / w, pic.height() as f32 * k / h);
            let fit = [x, 0.0, 0.0, y, (1.0 - x) / 2.0, (1.0 - y) / 2.0];
            d.alter(page, id, Some(Change::Fit(pic.width(), pic.height(), pic.as_raw().clone(), fit)))?;
            d.scrub = true;
            Ok(((), area.grow(1.0)))
        })
    }
    /// Draws objects after everything else on the page, or before it.
    pub fn order(&mut self, page: usize, ids: &[usize], front: bool) -> Result<()> {
        self.guarded(if front { "Bring to front" } else { "Send to back" }, page, |d| {
            let area = d.areas(page, ids)?;
            let loose = graphics::lift(&*d.bytes()?, page, ids, false)?;
            let (w, h) = d.geo(page)?.size();
            // Behind a coloured page nothing could be seen, so the back is in front of that.
            let paper = d.objects(page)?.first().filter(|o| o.rect.w * o.rect.h > 0.9 * w * h && !ids.contains(&o.id)).map(|o| o.id).filter(|i| ids.iter().all(|k| k > i));
            let mut n = 0;
            let mut decide = |_: &graphics::Item| {
                n += 1;
                Ok(match n - 1 {
                    i if ids.contains(&i) => Change::Drop,
                    i if !front && Some(i) == paper => Change::Beside(loose.clone(), false),
                    _ => Change::Keep,
                })
            };
            let new = graphics::edit(&*d.bytes()?, page, None, &mut decide, |_, _, s, _| Ok(s))?;
            d.reload(new)?;
            d.raw.clean = true;
            let same = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
                        if front {
                d.draw_over(page, &loose.into_iter().map(|l| (l, same)).collect::<Vec<_>>(), 1.0)?;
            } else if paper.is_none() {
                d.draw_under(page, &loose)?;
            }
            Ok(((), area.grow(2.0)))
        })
    }
    /// Draws objects right in front of the next picture or drawing that covers a part of them, or right behind the one that
    /// they cover. They keep their order among themselves. Returns their new numbers.
    pub fn step_order(&mut self, page: usize, ids: &[usize], forward: bool) -> Result<Vec<usize>> {
        self.guarded(if forward { "Bring forward" } else { "Send backward" }, page, |d| {
            let area = d.areas(page, ids)?;
            let all = graphics::items(&*d.bytes()?, page)?;
            let n = all.len();
            let on = |k: usize| ids.iter().any(|&i| if forward { i < k } else { i > k } && graphics::overlap(all[i].seen, all[k].seen)) && !ids.contains(&k);
            let (w, h) = d.geo(page)?.size();
            // Behind a coloured page nothing could be seen.
            let paper = !forward && d.objects(page)?.first().is_some_and(|o| o.id == 0 && o.rect.w * o.rect.h > 0.9 * w * h);
            let k = if forward { (0..n).find(|&k| on(k)) } else { (0..n).rev().find(|&k| on(k)) }.filter(|&k| k > 0 || !paper);
            let Some(k) = k else { bail!(if forward { "Nothing lies over this." } else { "Nothing else lies under this." }) };
            let past = |i: usize| if forward { i < k } else { i > k };
            let mut go: Vec<usize> = (0..n).filter(|i| ids.contains(i) && past(*i)).collect();
            // Between the things of a group only what belongs to the same group finds its place.
            let around = all[k].home != 0 && go.iter().any(|&i| all[i].home != all[k].home);
            if around {
                go = (0..n).filter(|&i| ids.contains(&i) && (past(i) || all[i].top == all[k].top)).collect();
            }
            let loose = graphics::lift(&*d.bytes()?, page, &go, false)?;
            let mut i = 0;
            let mut decide = |_: &graphics::Item| {
                i += 1;
                Ok(match i - 1 {
                    i if go.contains(&i) => Change::Drop,
                    i if i == k && around => Change::Around(loose.clone(), !forward),
                    i if i == k => Change::Beside(loose.clone(), !forward),
                    _ => Change::Keep,
                })
            };
            let new = graphics::edit(&*d.bytes()?, page, None, &mut decide, |_, _, s, _| Ok(s))?;
            d.reload(new)?;
            d.raw.clean = true;
            let mut now: Vec<usize> = (0..n).filter(|i| !go.contains(i)).collect();
            let near = |i: &usize| if around { all[*i].top == all[k].top } else { *i == k };
            let at = if forward { now.iter().rposition(near).map(|p| p + 1) } else { now.iter().position(near) }.unwrap_or(0);
            now.splice(at..at, go);
            Ok((ids.iter().filter_map(|i| now.iter().position(|j| j == i)).collect(), area.grow(2.0)))
        })
    }
    fn draw_under(&mut self, page: usize, list: &[Loose]) -> Result<()> {
        self.surgery(|f| {
            let p = f.page_iter().nth(page).context("That page is not there.")?;
            let mut res = crate::objects::page_resources(f, p);
            let mut ops = String::new();
            for l in list {
                let id = l.unpack(f);
                let x = crate::file::own(f, &mut res, "XObject");
                let name = (1..).map(|n| format!("Object{n}")).find(|n| !x.has(n.as_bytes())).unwrap();
                x.set(name.clone(), id);
                ops += &format!("q /{name} Do Q\n");
            }
            let old = match f.get_dictionary(p)?.get(b"Contents").cloned() {
                Ok(Object::Array(a)) => a,
                Ok(Object::Reference(r)) => match f.get_object(r) {
                    Ok(Object::Array(a)) => a.clone(),
                    _ => vec![r.into()],
                },
                _ => vec![],
            };
            let first = f.add_object(Stream::new(Dictionary::new(), ops.into_bytes()));
            let pg = f.get_dictionary_mut(p)?;
            pg.set("Resources", res);
            pg.set("Contents", [vec![first.into()], old].concat());
            Ok(())
        })
    }
    fn each(&mut self, page: usize, f: &dyn Fn(usize, &graphics::Item) -> Change) -> Result<()> {
        let mut n = 0;
        let mut decide = |i: &graphics::Item| {
            n += 1;
            Ok(f(n - 1, i))
        };
        let new = graphics::edit(&*self.bytes()?, page, None, &mut decide, |_, _, s, _| Ok(s))?;
        self.reload(new)?;
        self.raw.clean = true;
        Ok(())
    }
    /// Removes objects and paragraphs in one step.
    pub fn delete_things(&mut self, page: usize, ids: &[usize], texts: &[usize]) -> Result<()> {
        self.guarded("Delete", page, |d| {
            let mut area: Option<Rect> = None;
            if !texts.is_empty() {
                let flows = d.flow_ids(page, texts)?;
                area = Some(d.write_lines(page, texts, &crate::Lines::default(), &[])?);
                d.leave_flows(page, &flows)?;
            }
            if !ids.is_empty() {
                let r = d.areas(page, ids)?;
                area = Some(area.map_or(r, |a| a.union(r)));
                d.each(page, &|n, _| if ids.contains(&n) { Change::Drop } else { Change::Keep })?;
                d.scrub = true;
            }
            Ok(((), area.context("Nothing was chosen.")?.grow(2.0)))
        })
    }

    pub fn copy_objects(&mut self, page: usize, ids: &[usize], texts: &[usize]) -> Result<Copied> {
        let list = if ids.is_empty() { vec![] } else { graphics::lift(&*self.bytes()?, page, ids, true)? };
        let texts = if texts.is_empty() { None } else { Some(Rc::new(self.sample(page, texts)?)) };
        Ok(Copied { list, from: Some(to_page(&self.geo(page)?)), texts })
    }
    /// Puts copied objects and paragraphs on a page, moved by `dx` and `dy`. Returns where the group of them is.
    pub fn paste(&mut self, page: usize, c: &Copied, dx: f32, dy: f32) -> Result<Rect> {
        let geo = self.geo(page)?;
        let v = to_page(&geo);
        // From the page that they come from to what was displayed, and from there to this page.
        let m = mul(mul(c.from.and_then(invert).context("There is nothing to paste.")?, [1.0, 0.0, 0.0, 1.0, dx, dy]), v);
        let area = c.list.iter().map(|l| hull(m, l.full)).map(|a| geo.view_rect(a.0, a.1, a.2, a.3)).reduce(Rect::union);
        let Some(texts) = &c.texts else {
            let area = area.context("There is nothing to paste.")?;
            self.guarded("Paste", page, |d| {
                d.draw_over(page, &c.list.iter().map(|l| (l.clone(), m)).collect::<Vec<_>>(), 1.0)?;
                Ok(((), area.grow(3.0)))
            })?;
            return Ok(area);
        };
        self.change("Paste", crate::lock::MODIFY, |d| {
            d.borrow(texts)?;
            d.start = None;
            let all = d.careful(page, &|d| {
                if !c.list.is_empty() {
                    d.draw_over(page, &c.list.iter().map(|l| (l.clone(), m)).collect::<Vec<_>>(), 1.0)?;
                }
                let t = d.write_sample(page, texts, dx, dy)?;
                let all = area.map_or(t, |a| a.union(t));
                Ok((all, all.grow(3.0)))
            })?;
            d.give_back()?;
            Ok(all)
        })
    }

    /// A picture as it is in the file, without the turns, the clipping and the opacity that the page gives it, to be
    /// changed in another program and put back with `replace_picture`. Returns the data and the ending.
    pub fn picture_source(&mut self, page: usize, id: usize) -> Result<(Vec<u8>, &'static str)> {
        let (item, l) = self.picture(page, id)?;
        let images = images_of(&l);
        let is = |i: &Stream, k: &[u8], v: &[u8]| i.dict.get(k).is_ok_and(|n| n.as_name().is_ok_and(|n| n == v));
        if let [i] = images.as_slice() {
            if is(i, b"Filter", b"DCTDecode") && !is(i, b"ColorSpace", b"DeviceCMYK") && !i.dict.has(b"Decode") {
                return Ok((i.content.clone(), "jpg"));
            }
        }
        let side = |k: &[u8]| images.iter().filter_map(|i| i.dict.get(k).ok()?.as_i64().ok()).max();
        let (mut w, mut h) = match (side(b"Width"), side(b"Height")) {
            (Some(w), Some(h)) => (w as f32, h as f32),
            // Written into the page itself, where its size in pixels is not told.
            _ => (item.ctm[0].hypot(item.ctm[1]) * 3.0, item.ctm[2].hypot(item.ctm[3]) * 3.0),
        };
        let k = (6000.0 / w.max(h)).min(1.0);
        (w, h) = ((w * k).round().max(1.0), (h * k).round().max(1.0));
        let m = mul(invert(item.ctm).context("This picture uses a scale that cannot be edited.")?, [w, 0.0, 0.0, h, 0.0, 0.0]);
        // Without the clipping around it.
        let mut own = crate::Engine { p: self.p, fonts: self.fonts.clone() }.open_bytes(self.extract(&[page])?, None)?;
        if item.clip == Clipping::Loose {
            own.unclip_objects(0, &[id])?;
        }
        let l = graphics::lift(&*own.bytes()?, 0, &[id], true)?.pop().context("That object is no longer there.")?;
        // Drawn on white and on black, the difference tells how far one can see through it.
        let on = |ground: [u8; 3]| -> Result<Vec<u8>> {
            let mut d = crate::Engine { p: self.p, fonts: self.fonts.clone() }.blank(w, h)?;
            let g = Shape { kind: "rect".into(), points: vec![(-2.0, -2.0), (w + 2.0, -2.0), (-2.0, h + 2.0)], fill: Some(ground), ..Shape::default() }.form(&d.geo(0)?)?;
            d.draw_over(0, &[(g, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0]), (l.clone(), m)], 1.0)?;
            Ok(d.render(0, 1.0, None)?.2)
        };
        let (white, black) = (on([255; 3])?, on([0; 3])?);
        let mut px = Vec::with_capacity(white.len());
        for (a, b) in white.chunks_exact(4).zip(black.chunks_exact(4)) {
            let solid = 255 - (0..3).map(|i| a[i].saturating_sub(b[i])).max().unwrap_or(0);
            px.extend((0..3).map(|i| if solid == 0 { 255 } else { (b[i] as f32 * 255.0 / solid as f32).round().min(255.0) as u8 }));
            px.push((solid as f32 / item.alpha.clamp(0.01, 1.0)).round().min(255.0) as u8);
        }
        let mut out = vec![];
        let i = image::RgbaImage::from_raw(w as u32, h as u32, px).context("The picture could not be read.")?;
        let i = if i.pixels().all(|p| p[3] == 255) { image::DynamicImage::from(i).to_rgb8().into() } else { image::DynamicImage::from(i) };
        i.write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)?;
        Ok((out, "png"))
    }
    fn picture(&mut self, page: usize, id: usize) -> Result<(graphics::Item, Loose)> {
        let item = graphics::items(&*self.bytes()?, page)?.get(id).cloned().filter(|i| i.image).context("That is not a picture.")?;
        let l = graphics::lift(&*self.bytes()?, page, &[id], true)?.pop().context("That object is no longer there.")?;
        Ok((item, l))
    }
    /// A number that stays the same while a picture is moved, turned or clipped, and that is another one for another picture.
    pub fn picture_mark(&mut self, page: usize, id: usize) -> Result<String> {
        let (_, l) = self.picture(page, id)?;
        let mut all: Vec<u64> = images_of(&l).iter().map(|i| crate::file::sum(&i.content)).collect();
        if all.is_empty() {
            all.push(crate::file::sum(&l.form.content));
        }
        all.sort();
        Ok(all.iter().map(|v| format!("{v:016x}")).collect())
    }
    /// The pictures with one of these marks, the closest to a place first. A picture can be on a page several times.
    pub fn find_picture(&mut self, page: usize, marks: &[String], near: Rect) -> Result<Vec<usize>> {
        let far = |r: Rect| (r.x + r.w / 2.0 - near.x - near.w / 2.0).hypot(r.y + r.h / 2.0 - near.y - near.h / 2.0);
        let mut all: Vec<ObjView> = self.objects(page)?.into_iter().filter(|o| o.kind == "image" && !o.away).collect();
        all.sort_by(|a, b| far(a.rect).total_cmp(&far(b.rect)));
        let mut found = vec![];
        for o in all {
            if marks.contains(&self.picture_mark(page, o.id)?) {
                found.push(o.id);
            }
        }
        Ok(found)
    }

    /// An object as a picture file: the JPEG that is in the document, or else a PNG. Returns the data and the ending.
    pub fn object_picture(&mut self, page: usize, id: usize) -> Result<(Vec<u8>, &'static str)> {
        let l = graphics::lift(&*self.bytes()?, page, &[id], true)?.pop().context("That object is no longer there.")?;
        let item = graphics::items(&*self.bytes()?, page)?.get(id).cloned().context("That object is no longer there.")?;
        let images = images_of(&l);
        if let ([i], true) = (images.as_slice(), item.image) {
            let is = |k: &[u8], v: &[u8]| i.dict.get(k).is_ok_and(|n| n.as_name().is_ok_and(|n| n == v));
            if is(b"Filter", b"DCTDecode") && !is(b"ColorSpace", b"DeviceCMYK") && !i.dict.has(b"Decode") && item.shape.is_none() {
                return Ok((i.content.clone(), "jpg"));
            }
        }
        // Upright as displayed, with as many pixels as the largest picture in it has.
        let geo = self.geo(page)?;
        let r = geo.view_rect(item.full.0, item.full.1, item.full.2, item.full.3);
        let seen = geo.view_rect(item.seen.0, item.seen.1, item.seen.2, item.seen.3).meet(r);
        let most = images.iter().filter_map(|i| i.dict.get(b"Width").ok()?.as_i64().ok()).max().unwrap_or(0) as f32;
        let scale = if item.image { most / r.w.max(1.0) } else { 4.0 }.clamp(1.0, 5000.0 / seen.w.max(seen.h).max(1.0));
        let c = Copied { list: vec![l], from: Some(to_page(&geo)), texts: None };
        let mut d = crate::Engine { p: self.p, fonts: self.fonts.clone() }.blank(seen.w.max(1.0), seen.h.max(1.0))?;
        d.paste(0, &c, -seen.x, -seen.y)?;
        Ok((d.page_png(0, scale * 72.0)?, "png"))
    }
}

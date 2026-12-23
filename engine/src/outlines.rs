//! Shapes made of corners, and measurements: lengths, paths and areas with a scale.
use crate::{drawn::*, lock, Doc, Rect, Restyle};
use anyhow::{bail, Result};
use lopdf::{dictionary, text_string, Dictionary, Object};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Outline {
    Polygon,
    Cloud,
    Polyline,
}

#[derive(Deserialize, Debug, Clone)]
pub struct Figure {
    pub outline: Outline,
    pub points: Vec<(f32, f32)>,
    pub color: [u8; 3],
    pub width: f32,
    #[serde(default)]
    pub fill: Option<[u8; 3]>,
}

#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Extent {
    Distance,
    Path,
    Area,
}

/// So much on paper is so much in reality, such as 1 cm for 2.5 m.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Scale {
    pub paper: f32,
    /// in, cm, mm or pt
    pub paper_unit: String,
    pub real: f32,
    pub real_unit: String,
}

#[derive(Deserialize, Debug, Clone)]
pub struct Measurement {
    pub extent: Extent,
    pub points: Vec<(f32, f32)>,
    pub color: [u8; 3],
    pub width: f32,
    pub scale: Scale,
}

impl Scale {
    /// How long one point of the page is in reality.
    fn per_point(&self) -> Result<f32> {
        let inch = match self.paper_unit.as_str() {
            "in" => 1.0,
            "cm" => 2.54,
            "mm" => 25.4,
            "pt" => 72.0,
            u => bail!("The unit \u{201c}{u}\u{201d} is not known."),
        };
        let k = inch / 72.0 * self.real / self.paper;
        if !k.is_finite() || k <= 0.0 || self.real <= 0.0 || self.real_unit.trim().is_empty() || self.real_unit.chars().count() > 12 {
            bail!("This scale does not work. Both lengths have to be more than zero.");
        }
        Ok(k)
    }
    fn say(&self) -> String {
        let n = |v: f32| format!("{}", (v * 1000.0).round() / 1000.0);
        format!("{} {} = {} {}", n(self.paper), self.paper_unit, n(self.real), self.real_unit)
    }
}

fn length(p: &[Pt]) -> f32 {
    p.windows(2).map(|w| (w[1].0 - w[0].0).hypot(w[1].1 - w[0].1)).sum()
}
/// Twice the area, positive if the corners go around clockwise as seen.
fn sweep(p: &[Pt]) -> f32 {
    (0..p.len()).map(|i| (p[i], p[(i + 1) % p.len()])).map(|(a, b)| a.0 * b.1 - b.0 * a.1).sum()
}
fn middle(p: &[Pt]) -> Pt {
    let s = sweep(p);
    if s.abs() < 1.0 {
        let n = p.len() as f32;
        return (p.iter().map(|p| p.0).sum::<f32>() / n, p.iter().map(|p| p.1).sum::<f32>() / n);
    }
    let sum = (0..p.len()).map(|i| (p[i], p[(i + 1) % p.len()])).fold((0.0, 0.0), |t, (a, b)| {
        let k = a.0 * b.1 - b.0 * a.1;
        (t.0 + (a.0 + b.0) * k, t.1 + (a.1 + b.1) * k)
    });
    (sum.0 / (3.0 * s), sum.1 / (3.0 * s))
}
/// The corners without repeated ones.
fn corners(p: &[Pt], need: usize) -> Result<Vec<Pt>> {
    let mut v: Vec<Pt> = p.iter().copied().filter(|p| p.0.is_finite() && p.1.is_finite()).collect();
    v.dedup_by(|a, b| (a.0 - b.0).hypot(a.1 - b.1) < 0.3);
    if v.len() < need {
        bail!("{}", if need > 2 { "This needs at least three corners." } else { "This needs at least two points." });
    }
    Ok(v)
}
/// Half circles along the sides that bulge outwards.
pub(crate) fn cloud(frame: &Frame, p: &[Pt], bump: f32) -> String {
    let out = if sweep(p) > 0.0 { 1.0 } else { -1.0 };
    let (x, y) = frame.at(p[0]);
    let mut s = format!("{x:.2} {y:.2} m ");
    for i in 0..p.len() {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        let far = (b.0 - a.0).hypot(b.1 - a.1);
        let n = (far / bump).round().max(1.0);
        let (dx, dy) = ((b.0 - a.0) / n, (b.1 - a.1) / n);
        // A quarter turn to the outside, four thirds of the radius long.
        let (ox, oy) = (dy * out * 0.667, -dx * out * 0.667);
        for k in 0..n as usize {
            let q = (a.0 + dx * k as f32, a.1 + dy * k as f32);
            for (px, py, end) in [(q.0 + ox, q.1 + oy, " "), (q.0 + dx + ox, q.1 + dy + oy, " "), (q.0 + dx, q.1 + dy, " c ")] {
                let (x, y) = frame.at((px, py));
                s += &format!("{x:.2} {y:.2}{end}");
            }
        }
    }
    s + "h "
}

impl Doc {
    pub fn add_figure(&mut self, page: usize, new: &Figure) -> Result<()> {
        self.change("Add shape", lock::COMMENT, |d| d.put_figure(page, new))
    }
    /// Adds a shape as part of a larger change.
    pub(crate) fn put_figure(&mut self, page: usize, new: &Figure) -> Result<()> {
        let open = new.outline == Outline::Polyline;
        let p = corners(&new.points, if open { 2 } else { 3 })?;
        let width = new.width.clamp(0.1, 100.0);
        let geo = self.geo(page)?;
        let bump = 8.0 + 2.0 * width;
        let room = width / 2.0 + 1.0 + if new.outline == Outline::Cloud { bump * 0.75 } else { 0.0 };
        let frame = Frame { rect: around(&p).unwrap().grow(room), geo };
        let fill = new.fill.filter(|_| !open);
        let mut x = dictionary! {
            "Subtype" => if open { "PolyLine" } else { "Polygon" },
            "Rect" => frame.place(),
            "Vertices" => reals(p.iter().flat_map(|p| <[f32; 2]>::from(geo.page(p.0, p.1)))),
            "C" => color(new.color),
            "BS" => dictionary! { "W" => width, "S" => "S" }
        };
        if let Some(c) = fill {
            x.set("IC", color(c));
        }
        if new.outline == Outline::Cloud {
            x.set("IT", "PolygonCloud");
            x.set("BE", dictionary! { "S" => "C", "I" => 1 });
        }
        self.sign_off(&mut x, true);
        let path = if new.outline == Outline::Cloud { cloud(&frame, &p, bump) } else { frame.path(&p, !open) };
        let ops = format!("{} RG {}{width:.2} w 1 J 1 j {path}{}", rgb(new.color), fill.map_or(String::new(), |c| rgb(c) + " rg "), if fill.is_some() { "B" } else { "S" });
        self.surgery(|f| {
            x.set("AP", frame.picture(f, ops, Dictionary::new()));
            hang(f, page, x).map(|_| ())
        })
    }

    /// How many points one unit of the page's own measure stands for. Large plans can use more than one.
    pub fn page_unit(&mut self, page: usize) -> Result<f32> {
        let f = self.parsed()?;
        let p = f.page_iter().nth(page).and_then(|p| f.get_dictionary(p).ok()?.get(b"UserUnit").ok()?.as_float().ok());
        Ok(p.map(|u| u as f32).filter(|u| *u > 0.0 && u.is_finite()).unwrap_or(1.0))
    }

    /// Measures something on a page and leaves the result there as a comment. Returns the result.
    pub fn add_measurement(&mut self, page: usize, new: &Measurement) -> Result<String> {
        let area = new.extent == Extent::Area;
        let mut p = corners(&new.points, if area { 3 } else { 2 })?;
        if new.extent == Extent::Distance {
            p = vec![p[0], *p.last().unwrap()];
        }
        let width = new.width.clamp(0.1, 20.0);
        let k = new.scale.per_point()? * self.page_unit(page)?;
        let unit = new.scale.real_unit.trim();
        let said = if area { format!("{:.2} {unit}\u{b2}", sweep(&p).abs() / 2.0 * k * k) } else { format!("{:.2} {unit}", length(&p) * k) };
        self.change("Measure", lock::COMMENT, |d| d.put_measured(page, new.extent, &p, new.color, width, &said, Some((&new.scale, k))))?;
        Ok(said)
    }
    /// Draws lines with the value beside them. The scale comes with the length of one point.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn put_measured(&mut self, page: usize, extent: Extent, p: &[Pt], ink: [u8; 3], width: f32, said: &str, scale: Option<(&Scale, f32)>) -> Result<()> {
        let area = extent == Extent::Area;
        if p.len() < if area { 3 } else { 2 } {
            bail!("This needs more points.");
        }
        let label = self.words(said, 1000.0, &Restyle { size: Some(10.0), bold: Some(true), color: Some(ink), ..Restyle::default() })?;
        let geo = self.geo(page)?;
        let (lw, lh) = label.size();
        let (w, h) = (lw + 6.0, lh + 2.0);
        let end = |a: Pt, b: Pt| {
            let far = (b.0 - a.0).hypot(b.1 - a.1).max(0.01);
            ((b.0 - a.0) / far, (b.1 - a.1) / far)
        };
        // The middle of the label: beside the line, above it if possible, or in the middle of an area.
        let at = if area {
            middle(p)
        } else {
            let i = (1..p.len()).max_by(|&a, &b| length(&p[a - 1..=a]).total_cmp(&length(&p[b - 1..=b]))).unwrap();
            let (a, b) = (p[i - 1], p[i]);
            let (dx, dy) = end(a, b);
            let (nx, ny) = if dx > 0.0 || dx == 0.0 && dy > 0.0 { (dy, -dx) } else { (-dy, dx) };
            let off = w / 2.0 * nx.abs() + h / 2.0 * ny.abs() + 3.0 + width;
            ((a.0 + b.0) / 2.0 + nx * off, (a.1 + b.1) / 2.0 + ny * off)
        };
        let (pw, ph) = geo.size();
        let tag = Rect { x: (at.0 - w / 2.0).clamp(0.0, (pw - w).max(0.0)), y: (at.1 - h / 2.0).clamp(0.0, (ph - h).max(0.0)), w, h };
        let tick = 4.0 + width;
        let frame = Frame { rect: around(p).unwrap().grow(tick + width).union(tag), geo };

        let mut ops = format!("{} RG {} rg {width:.2} w 0 J 1 j ", rgb(ink), rgb(ink));
        if area {
            ops += &format!("/G0 gs {}f /G1 gs {}S ", frame.path(p, true), frame.path(p, true));
        } else {
            ops += &format!("{}S ", frame.path(p, false));
            for (a, b) in [(p[0], p[1]), (p[p.len() - 1], p[p.len() - 2])] {
                let (dx, dy) = end(a, b);
                ops += &format!("{}S ", frame.path(&[(a.0 - dy * tick, a.1 + dx * tick), (a.0 + dy * tick, a.1 - dx * tick)], false));
            }
        }
        let (x0, y0) = frame.at((tag.x, tag.y + tag.h));
        ops += &format!("/G2 gs 1 g {x0:.2} {y0:.2} {w:.2} {h:.2} re f /G1 gs {}", label.show("T", (x0 + 3.0, y0 + 1.0)));

        let flat = reals(p.iter().flat_map(|p| <[f32; 2]>::from(geo.page(p.0, p.1))));
        let (kind, what, points) = match extent {
            Extent::Distance => ("Line", "LineDimension", "L"),
            Extent::Path => ("PolyLine", "PolyLineDimension", "Vertices"),
            Extent::Area => ("Polygon", "PolygonDimension", "Vertices"),
        };
        let mut x = dictionary! {
            "Subtype" => kind,
            "IT" => what,
            "Rect" => frame.place(),
            "C" => color(ink),
            "BS" => dictionary! { "W" => width, "S" => "S" },
            "Contents" => text_string(said),
        };
        if let Some((scale, k)) = scale {
            let unit = scale.real_unit.trim();
            let form = |u: String, c: f32| Object::Array(vec![dictionary! { "Type" => "NumberFormat", "U" => text_string(&u), "C" => c, "D" => 100, "F" => "D" }.into()]);
            x.set("Subj", text_string(&format!("Measurement, {}", scale.say())));
            x.set("Measure", dictionary! {
                "Type" => "Measure", "Subtype" => "RL", "R" => text_string(&scale.say()),
                "X" => form(unit.into(), k), "D" => form(unit.into(), 1.0), "A" => form(format!("{unit}\u{b2}"), 1.0)
            });
        }
        x.set(points, flat);
        if !area {
            x.set("LE", vec![Object::from("Butt"), "Butt".into()]);
        }
        self.sign_off(&mut x, true);
        self.surgery(|f| {
            let label = label.put(f)?;
            let seen = |a: f32| Object::from(dictionary! { "Type" => "ExtGState", "ca" => a, "CA" => 1 });
            let res = dictionary! {
                "XObject" => dictionary! { "T" => label },
                "ExtGState" => dictionary! { "G0" => seen(0.12), "G1" => seen(1.0), "G2" => seen(0.85) }
            };
            x.set("AP", frame.picture(f, ops, res));
            hang(f, page, x).map(|_| ())
        })
    }
}

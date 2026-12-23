//! Marks of proofreaders and accountants, and the eraser for drawings.
use crate::annots::{smooth, NewAnnot};
use crate::{drawn::*, ffi::FS_POINTF, file::*, lock, Doc, Rect};
use anyhow::{bail, Result};
use lopdf::{dictionary, text_string, Dictionary, Object, Stream};
use serde::Deserialize;

#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Tick {
    Check,
    Checks,
    Cross,
    Dot,
    Ring,
    Dash,
    Plus,
    Triangle,
    Star,
    Question,
}

impl Tick {
    /// Strokes on a grid of 20 by 20 that starts at the top left. The window draws its buttons with the same ones.
    fn drawing(self) -> (&'static [&'static [(f32, f32)]], &'static str) {
        match self {
            Tick::Check => (&[&[(3.0, 11.0), (8.0, 16.0), (17.0, 4.0)]], "S"),
            Tick::Checks => (&[&[(1.5, 11.0), (5.5, 15.5), (12.5, 5.0)], &[(8.5, 13.0), (11.0, 15.5), (18.5, 5.0)]], "S"),
            Tick::Cross => (&[&[(4.0, 4.0), (16.0, 16.0)], &[(16.0, 4.0), (4.0, 16.0)]], "S"),
            Tick::Dot => (&[&[(10.0, 10.0), (10.0, 10.0)]], "S"),
            Tick::Ring => (&[], "S"),
            Tick::Dash => (&[&[(3.0, 10.0), (17.0, 10.0)]], "S"),
            Tick::Plus => (&[&[(10.0, 3.0), (10.0, 17.0)], &[(3.0, 10.0), (17.0, 10.0)]], "S"),
            Tick::Triangle => (&[&[(10.0, 3.0), (17.5, 16.5), (2.5, 16.5)]], "s"),
            Tick::Star => (&[&[(10.0, 2.0), (12.3, 7.3), (18.0, 7.8), (13.7, 11.6), (15.0, 17.2), (10.0, 14.2), (5.0, 17.2), (6.3, 11.6), (2.0, 7.8), (7.7, 7.3)]], "b"),
            Tick::Question => (&[&[(6.5, 6.5), (7.5, 4.2), (10.0, 3.2), (12.7, 4.2), (13.5, 6.5), (12.5, 8.7), (10.5, 10.3), (10.0, 12.5)], &[(10.0, 16.5), (10.0, 16.5)]], "S"),
        }
    }
    fn say(self) -> &'static str {
        match self {
            Tick::Check => "Check",
            Tick::Checks => "Double check",
            Tick::Cross => "Cross",
            Tick::Dot => "Dot",
            Tick::Ring => "Ring",
            Tick::Dash => "Dash",
            Tick::Plus => "Plus",
            Tick::Triangle => "Triangle",
            Tick::Star => "Star",
            Tick::Question => "Question mark",
        }
    }
}

impl Doc {
    /// Puts a small mark with its middle at a point.
    pub fn add_tick(&mut self, page: usize, at: (f32, f32), tick: Tick, size: f32, ink: [u8; 3]) -> Result<Rect> {
        let size = size.clamp(4.0, 300.0);
        self.change("Tick mark", lock::COMMENT, |d| {
            let geo = d.geo(page)?;
            let frame = Frame { rect: Rect { x: at.0 - size / 2.0, y: at.1 - size / 2.0, w: size, h: size }, geo };
            let k = size / 20.0;
            let on = |p: &(f32, f32)| (frame.rect.x + p.0 * k, frame.rect.y + p.1 * k);
            let (strokes, end) = tick.drawing();
            let wide = if tick == Tick::Dot { 9.0 } else { 2.4 };
            let mut ops = format!("{} RG {} rg {:.2} w 1 J 1 j ", rgb(ink), rgb(ink), wide * k);
            for s in strokes {
                ops += &format!("{}{end} ", frame.path(&s.iter().map(on).collect::<Vec<_>>(), false));
            }
            if tick == Tick::Ring {
                let turn = |i: usize| (i as f32 / 40.0 * std::f32::consts::TAU).sin_cos();
                let ring: Vec<Pt> = (0..40).map(|i| on(&(10.0 + 7.5 * turn(i).0, 10.0 + 7.5 * turn(i).1))).collect();
                ops += &format!("{}S ", frame.path(&ring, true));
            }
            let mut x = dictionary! { "Subtype" => "Stamp", "Rect" => frame.place(), "C" => color(ink), "Subj" => text_string("Tick mark"), "Contents" => text_string(tick.say()) };
            d.sign_off(&mut x, true);
            d.surgery(|f| {
                x.set("AP", frame.picture(f, ops, Dictionary::new()));
                hang(f, page, x)
            })?;
            Ok(frame.rect)
        })
    }

    /// Marks a place between letters where text should be added. `at` is the foot of the line there.
    pub fn suggest_insert(&mut self, page: usize, at: (f32, f32), tall: f32, text: &str, ink: [u8; 3]) -> Result<()> {
        if text.trim().is_empty() {
            bail!("Write what should be inserted.");
        }
        self.change("Insert text here", lock::COMMENT, |d| {
            let way = d.way(page, Rect { x: at.0, y: at.1, w: 0.0, h: 0.0 }.grow(tall * 0.5))?;
            d.caret(page, at, tall, way, text.trim(), ink, false)
        })
    }
    /// Strikes text out and says what should stand there instead. Both parts belong together.
    pub fn suggest_replace(&mut self, page: usize, rects: &[Rect], text: &str, ink: [u8; 3]) -> Result<()> {
        if text.trim().is_empty() {
            bail!("Write what should stand there instead.");
        }
        self.change("Replace text", lock::COMMENT, |d| {
            d.put_annot(page, &NewAnnot::Strikeout { rects: rects.to_vec(), color: ink })?;
            let end = rects[rects.len() - 1];
            let way = d.way(page, end)?;
            d.caret(page, way.at(&end, 1.0, 1.0), way.size(&end).1, way, text.trim(), ink, true)?;
            d.surgery(|f| {
                let n = list(f, f.get_dictionary(f.page_iter().nth(page).unwrap())?, "Annots").len();
                let (line, caret) = (annot_id(f, page, n - 2)?, annot_id(f, page, n - 1)?);
                let x = f.get_dictionary_mut(line)?;
                x.set("IRT", caret);
                x.set("RT", "Group");
                x.set("IT", "StrikeOutTextEdit");
                Ok(())
            })
        })
    }
    pub(crate) fn caret(&mut self, page: usize, at: Pt, tall: f32, way: Way, text: &str, ink: [u8; 3], replace: bool) -> Result<()> {
        let geo = self.geo(page)?;
        let (w, h) = ((tall * 0.7).clamp(5.0, 40.0), (tall * 0.55).clamp(4.0, 32.0));
        // The tip points into the text, whichever way that runs.
        let rect = match way.0 {
            1 => Rect { x: at.0 - h * 0.4, y: at.1 - w / 2.0, w: h, h: w },
            2 => Rect { x: at.0 - w / 2.0, y: at.1 - h * 0.4, w, h },
            3 => Rect { x: at.0 - h * 0.6, y: at.1 - w / 2.0, w: h, h: w },
            _ => Rect { x: at.0 - w / 2.0, y: at.1 - h * 0.6, w, h },
        };
        let frame = Frame { rect, geo };
        let corners = [(0.0, 1.0), (0.5, 0.0), (1.0, 1.0), (0.5, 0.72)].map(|(u, v)| way.at(&rect, u, v));
        let mut x = dictionary! {
            "Subtype" => "Caret", "Rect" => frame.place(), "C" => color(ink), "Sy" => "None", "Contents" => text_string(text),
            "Subj" => text_string(if replace { "Replace" } else { "Insert" })
        };
        if replace {
            x.set("IT", "Replace");
        }
        self.sign_off(&mut x, true);
        self.surgery(|f| {
            x.set("AP", frame.picture(f, format!("{} rg {}f ", rgb(ink), frame.path(&corners, true)), Dictionary::new()));
            hang(f, page, x).map(|_| ())
        })
    }

    /// Rubs out the parts of drawings that lie within `radius` of a path. Returns how many drawings changed.
    pub fn erase_ink(&mut self, page: usize, path: &[(f32, f32)], radius: f32) -> Result<usize> {
        let geo = self.geo(page)?;
        let rub: Vec<Pt> = path.iter().map(|p| geo.page(p.0, p.1)).collect();
        let radius = radius.clamp(0.5, 200.0);
        let hit = |p: Pt| rub.windows(2).any(|s| apart(p, s[0], s[1]) <= radius) || rub.first().is_some_and(|r| apart(p, *r, *r) <= radius);
        let f = self.parsed()?;
        let Some(p) = f.page_iter().nth(page) else { bail!("That page is not there.") };
        // What is left of each drawing that is touched.
        let mut left: Vec<(usize, Vec<Vec<Pt>>)> = vec![];
        for (i, a) in list(&f, f.get_dictionary(p)?, "Annots").iter().enumerate() {
            let Some(x) = f.dereference(a).ok().and_then(|a| a.1.as_dict().ok()).filter(|x| name(&f, x, "Subtype") == "Ink") else { continue };
            let ink = list(&f, x, "InkList");
            let strokes = ink.iter().filter_map(|s| {
                let v: Vec<f32> = f.dereference(s).ok()?.1.as_array().ok()?.iter().filter_map(|n| n.as_float().ok()).map(|n| n as f32).collect();
                Some(v.chunks_exact(2).map(|c| (c[0], c[1])).collect::<Vec<Pt>>())
            });
            let mut changed = false;
            let mut rest = vec![];
            for s in strokes {
                let (parts, cut) = rubbed(&s, &hit, radius);
                changed |= cut;
                rest.extend(parts);
            }
            if changed {
                left.push((i, rest));
            }
        }
        if left.is_empty() {
            return Ok(0);
        }
        let n = left.len();
        self.change("Erase", lock::COMMENT, |d| {
            d.surgery(|f| {
                let p = f.page_iter().nth(page).unwrap();
                for (i, strokes) in left.iter().filter(|l| !l.1.is_empty()) {
                    let id = annot_id(f, page, *i)?;
                    redraw_ink(f, id, strokes, &geo)?;
                }
                let empty: Vec<usize> = left.iter().filter(|l| l.1.is_empty()).map(|l| l.0).collect();
                let mut gone = Ids::new();
                drop_annots(f, p, &|i| empty.contains(&i), &mut gone)?;
                purge(f, &gone);
                Ok(())
            })
        })?;
        Ok(n)
    }
}

/// How far a point is from a line between two others.
fn apart(p: Pt, a: Pt, b: Pt) -> f32 {
    let (dx, dy) = (b.0 - a.0, b.1 - a.1);
    let n = dx * dx + dy * dy;
    let t = if n < 1e-9 { 0.0 } else { (((p.0 - a.0) * dx + (p.1 - a.1) * dy) / n).clamp(0.0, 1.0) };
    (p.0 - a.0 - dx * t).hypot(p.1 - a.1 - dy * t)
}
/// The parts of a stroke that are not hit, and whether anything was.
fn rubbed(s: &[Pt], hit: &dyn Fn(Pt) -> bool, radius: f32) -> (Vec<Vec<Pt>>, bool) {
    let (mut out, mut now, mut cut): (Vec<Vec<Pt>>, Vec<Pt>, bool) = (vec![], vec![], false);
    let between = |a: Pt, b: Pt, t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
    // The place between a point that stays and one that is hit where the stroke has to end.
    let edge = |mut stays: Pt, mut goes: Pt| {
        for _ in 0..12 {
            let m = between(stays, goes, 0.5);
            if hit(m) { goes = m } else { stays = m }
        }
        stays
    };
    // A single point that is left over would only be a speck.
    let mut end = |now: &mut Vec<Pt>| {
        let part = std::mem::take(now);
        if part.len() > 1 {
            out.push(part);
        }
    };
    for (i, &p) in s.iter().enumerate() {
        let Some(&a) = i.checked_sub(1).and_then(|i| s.get(i)) else {
            if hit(p) { cut = true } else { now.push(p) }
            continue;
        };
        let far = (p.0 - a.0).hypot(p.1 - a.1);
        let n = ((far / (radius / 3.0).max(0.3)).ceil() as usize).clamp(1, 5000);
        let (mut before, mut was) = (a, hit(a));
        for k in 1..=n {
            let q = between(a, p, k as f32 / n as f32);
            let is = hit(q);
            cut |= is;
            if is && !was {
                now.push(edge(before, q));
                end(&mut now);
            } else if was && !is {
                now.push(edge(q, before));
            }
            (before, was) = (q, is);
        }
        if !was {
            now.push(p);
        }
    }
    if now.len() == 1 && s.len() == 1 {
        out.push(now);
    } else {
        end(&mut now);
    }
    (out, cut)
}
/// Gives a drawing new strokes, in the measure of the file.
fn redraw_ink(f: &mut lopdf::Document, id: lopdf::ObjectId, strokes: &[Vec<Pt>], geo: &crate::Geo) -> Result<()> {
    let x = f.get_dictionary(id)?.clone();
    if crate::looks::drawn_here(f, &x) {
        let x = f.get_dictionary_mut(id)?;
        x.set("InkList", strokes.iter().map(|s| reals(s.iter().flat_map(|p| [p.0, p.1]))).collect::<Vec<Object>>());
        x.set("M", Object::string_literal(now()));
        return crate::looks::paint(f, id, geo);
    }
    let width = line_width(f, &x);
    let c = floats(f, &x, "C");
    let ink = match c[..] {
        [r, g, b] => format!("{r} {g} {b} RG"),
        [g] => format!("{g} G"),
        [c, m, y, k] => format!("{c} {m} {y} {k} K"),
        _ => "0 G".into(),
    };
    let clear = get(f, &x, "CA").and_then(|o| o.as_float().ok()).map_or(1.0, |v| v as f32);
    let all: Vec<Pt> = strokes.iter().flatten().copied().collect();
    let r = around(&all).unwrap_or_default().grow(width / 2.0 + 1.0);
    let area = reals([r.x, r.y, r.x + r.w, r.y + r.h]);
    let mut ops = format!("/G gs {ink} {width} w 1 J 1 j ");
    for s in strokes {
        ops += &smooth(&s.iter().map(|p| FS_POINTF { x: p.0, y: p.1 }).collect::<Vec<_>>());
    }
    let res = dictionary! { "ExtGState" => dictionary! { "G" => dictionary! { "Type" => "ExtGState", "CA" => clear } } };
    let mut pic = Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => area.clone(), "Resources" => res }, ops.into_bytes());
    let _ = pic.compress();
    let pic = f.add_object(pic);
    let x = f.get_dictionary_mut(id)?;
    x.set("InkList", strokes.iter().map(|s| reals(s.iter().flat_map(|p| [p.0, p.1]))).collect::<Vec<Object>>());
    x.set("Rect", area);
    x.set("AP", dictionary! { "N" => pic });
    x.set("M", Object::string_literal(now()));
    x.remove(b"PDFIUM_HasGeneratedAP");
    Ok(())
}

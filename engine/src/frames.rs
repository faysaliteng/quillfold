//! Cropping pages, and giving them another size.
use crate::annots::shift;
use crate::forms::inherited;
use crate::stamps::{enclose_page, page_geo, real};
use crate::surgery::{mul, num, resources, sub, Mat};
use crate::{file::*, lock, Doc, Rect};
use anyhow::{bail, Result};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use std::collections::HashMap;

/// What to cut off a page as it is seen: left, top, right and bottom, in points.
pub type Edges = [f32; 4];

/// The annotations of a page, each as an object of its own.
pub(crate) fn own_annots(f: &mut Document, page: ObjectId) -> Result<Vec<ObjectId>> {
    let mut ids = vec![];
    for a in list(f, f.get_dictionary(page)?, "Annots") {
        match a {
            Object::Reference(r) if f.get_dictionary(r).is_ok() => ids.push(r),
            Object::Dictionary(_) => ids.push(f.add_object(a)),
            _ => {}
        }
    }
    if f.get_dictionary(page)?.has(b"Annots") {
        f.get_dictionary_mut(page)?.set("Annots", ids.iter().map(|&i| i.into()).collect::<Vec<Object>>());
    }
    Ok(ids)
}

impl Doc {
    /// Hides the edges of pages. What is cut off stays in the file.
    pub fn crop_pages(&mut self, pages: &[usize], cut: Edges) -> Result<()> {
        self.check(pages)?;
        if cut.iter().any(|c| !c.is_finite() || *c < 0.0) || cut.iter().all(|c| *c == 0.0) {
            bail!("Choose how much to cut off first.");
        }
        let n = self.page_count();
        self.change("Crop pages", lock::MODIFY, |d| {
            d.surgery(|f| {
                let all = flat_pages(f, n)?;
                for &i in pages {
                    let g = page_geo(f, all[i]);
                    let (w, h) = g.size();
                    let left = Rect { x: cut[0], y: cut[1], w: w - cut[0] - cut[2], h: h - cut[1] - cut[3] };
                    if left.w < 9.0 || left.h < 9.0 {
                        bail!("Almost nothing would be left of page {}, so nothing was changed.", i + 1);
                    }
                    let (l, b, r, t) = g.page_rect(left);
                    f.get_dictionary_mut(all[i])?.set("CropBox", [l, b, r, t].map(real).to_vec());
                }
                Ok(())
            })
        })
    }
    /// Shows the whole pages again. Returns how many were cropped.
    pub fn uncrop_pages(&mut self, pages: &[usize]) -> Result<usize> {
        self.check(pages)?;
        let n = self.page_count();
        self.change("Reset crop", lock::MODIFY, |d| {
            let done = d.surgery(|f| {
                let all = flat_pages(f, n)?;
                let mut done = 0;
                for &i in pages {
                    let was = page_geo(f, all[i]).size();
                    f.get_dictionary_mut(all[i])?.remove(b"CropBox");
                    done += (page_geo(f, all[i]).size() != was) as usize;
                }
                Ok(done)
            })?;
            if done == 0 {
                bail!("These pages are not cropped.");
            }
            Ok(done)
        })
    }
    /// Gives pages another size, `w` by `h` points. `scale` fits the content to it, otherwise it is only centred.
    /// `turn` swaps the sides for pages that are wider than high, or the other way round.
    pub fn resize_pages(&mut self, pages: &[usize], (w, h): (f32, f32), scale: bool, turn: bool) -> Result<()> {
        self.check(pages)?;
        if !(w.is_finite() && h.is_finite()) || w < 18.0 || h < 18.0 || w > 14400.0 || h > 14400.0 {
            bail!("A page can be from 7 mm to 5 m wide and high.");
        }
        let n = self.page_count();
        self.change("Resize pages", lock::MODIFY, |d| {
            d.surgery(|f| {
                let all = flat_pages(f, n)?;
                let mut moved = HashMap::new();
                for &i in pages {
                    if let Some(m) = resize(f, all[i], (w, h), scale, turn)? {
                        moved.insert(all[i], m);
                    }
                }
                move_places(f, &moved);
                Ok(())
            })
        })
    }
}

/// Returns how the content has moved, or None if the page has this size already.
fn resize(f: &mut Document, page: ObjectId, (w, h): (f32, f32), scale: bool, turn: bool) -> Result<Option<Mat>> {
    let g = page_geo(f, page);
    let (vw, vh) = g.size();
    let (w, h) = if turn && (vw > vh) != (w > h) { (h, w) } else { (w, h) };
    if (vw - w).abs() < 0.1 && (vh - h).abs() < 0.1 {
        return Ok(None);
    }
    let k = if scale { (w / vw).min(h / vh) } else { 1.0 };
    // The size in the file, before the page is turned.
    let (uw, uh) = if g.rot % 2 == 0 { (w, h) } else { (h, w) };
    let (cx, cy) = (g.l + g.w / 2.0, g.t - g.h / 2.0);
    let m: Mat = [k, 0.0, 0.0, k, uw / 2.0 - cx * k, uh / 2.0 - cy * k];

    // Patterns are placed on the page itself, not where the content that uses them is.
    let mut res = resources(f, page);
    let mut patterns = sub(f, &res, b"Pattern");
    for (_, o) in patterns.iter_mut() {
        let Ok((_, mut p)) = f.dereference(o).map(|(i, p)| (i, p.clone())) else { continue };
        let x = match &mut p {
            Object::Dictionary(x) => x,
            Object::Stream(s) => &mut s.dict,
            _ => continue,
        };
        let old: Vec<f32> = list(f, x, "Matrix").iter().filter_map(|v| v.as_float().ok()).collect();
        let old = Mat::try_from(old.as_slice()).unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        x.set("Matrix", mul(old, m).map(real).to_vec());
        *o = f.add_object(p).into();
    }
    if !patterns.is_empty() {
        res.set("Pattern", patterns);
    }
    let (mut parts, _) = enclose_page(f, page);
    // What was cropped off must not come into sight at the new edges.
    let open = format!("q {} cm {} {} {} {} re W n\n", m.map(num).join(" "), num(g.l), num(g.t - g.h), num(g.w), num(g.h));
    parts.insert(0, f.add_object(Stream::new(Dictionary::new(), open.into_bytes())).into());
    parts.push(f.add_object(Stream::new(Dictionary::new(), b"\nQ\n".to_vec())).into());

    let p = f.get_dictionary_mut(page)?;
    p.set("Contents", parts);
    p.set("Resources", res);
    p.set("MediaBox", [0.0, 0.0, uw, uh].map(real).to_vec());
    for k in ["CropBox", "TrimBox", "BleedBox", "ArtBox", "UserUnit", "Thumb"] {
        p.remove(k.as_bytes());
    }
    for a in own_annots(f, page)? {
        move_annot(f, a, m)?;
    }
    Ok(Some(m))
}

fn move_annot(f: &mut Document, id: ObjectId, m: Mat) -> Result<()> {
    let mut a = f.get_dictionary(id)?.clone();
    for key in ["Rect", "QuadPoints", "InkList", "L", "Vertices", "CL"] {
        if let Some(mut v) = get(f, &a, key).cloned() {
            shift(&mut v, &mut 0, &|x| x * m[0] + m[4], &|y| y * m[3] + m[5]);
            a.set(key, v);
        }
    }
    if let Some(mut v) = get(f, &a, "RD").cloned() {
        shift(&mut v, &mut 0, &|x| x * m[0], &|y| y * m[3]);
        a.set("RD", v);
    }
    if let Some(mut b) = dict(f, &a, "BS").cloned() {
        if let Some(w) = get(f, &b, "W").and_then(|w| w.as_float().ok()) {
            b.set("W", real(w * m[0]));
            a.set("BS", b);
        }
    }
    // The size of the letters for when the text is drawn again.
    let da = if a.has(b"DA") || name(f, &a, "Subtype") == "Widget" { inherited(f, &a, b"DA") } else { None };
    if let Some(da) = da.as_ref().and_then(|d| f.dereference(d).ok()?.1.as_str().ok()) {
        a.set("DA", Object::string_literal(resize_letters(da, m[0])));
    }
    f.set_object(id, a);
    Ok(())
}
/// Changes the size in a string such as `/Helv 12 Tf 0 g`. 0 stands for a size that fits, and stays.
fn resize_letters(da: &[u8], k: f32) -> Vec<u8> {
    let s = String::from_utf8_lossy(da);
    let mut words: Vec<String> = s.split_whitespace().map(String::from).collect();
    if let Some(i) = words.iter().position(|w| w == "Tf").filter(|i| *i > 0) {
        if let Ok(v) = words[i - 1].parse::<f32>() {
            words[i - 1] = num(v * k);
        }
    }
    words.join(" ").into_bytes()
}

/// Links and bookmarks that go to a place on these pages.
fn move_places(f: &mut Document, moved: &HashMap<ObjectId, Mat>) {
    fn visit(o: &mut Object, moved: &HashMap<ObjectId, Mat>, depth: usize) {
        match o {
            _ if depth > 60 => {}
            Object::Array(a) => {
                let m = a.first().and_then(|o| moved.get(&o.as_reference().ok()?));
                let kind = a.get(1).and_then(|n| n.as_name().ok()).map(<[u8]>::to_vec);
                if let (Some(m), Some(kind)) = (m, kind) {
                    let across: &[bool] = match kind.as_slice() {
                        b"XYZ" => &[true, false],
                        b"FitH" | b"FitBH" => &[false],
                        b"FitV" | b"FitBV" => &[true],
                        b"FitR" => &[true, false, true, false],
                        _ => &[],
                    };
                    for (v, x) in a.iter_mut().skip(2).zip(across) {
                        if let Ok(n) = v.as_float() {
                            *v = real(if *x { n * m[0] + m[4] } else { n * m[3] + m[5] });
                        }
                    }
                } else {
                    a.iter_mut().for_each(|o| visit(o, moved, depth + 1));
                }
            }
            Object::Dictionary(x) => x.iter_mut().for_each(|(_, o)| visit(o, moved, depth + 1)),
            Object::Stream(s) => s.dict.iter_mut().for_each(|(_, o)| visit(o, moved, depth + 1)),
            _ => {}
        }
    }
    if !moved.is_empty() {
        f.objects.values_mut().for_each(|o| visit(o, moved, 0));
    }
}

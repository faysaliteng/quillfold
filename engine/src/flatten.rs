//! Turns comments and form fields into plain content of the page.
use crate::forms::inherited;
use crate::frames::own_annots;
use crate::layers::Layers;
use crate::stamps::{enclose_page, page_geo};
use crate::surgery::{mul, num, resources, Mat};
use crate::{damage, file::*, lock, Doc, Engine, Rect};
use anyhow::{bail, Result};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use std::collections::HashMap;

/// The kinds of annotations that are comments or drawings. Links, films and so on are not.
pub(crate) const COMMENTS: [&str; 16] = ["Text", "FreeText", "Line", "Square", "Circle", "Polygon", "PolyLine", "Highlight", "Underline", "Squiggly", "StrikeOut", "Stamp", "Caret", "Ink", "Popup", "Redact"];

impl Doc {
    /// Draws the comments or the form fields into the pages, where they cannot be changed any more.
    /// Returns how many there were.
    pub fn flatten(&mut self, comments: bool, fields: bool) -> Result<usize> {
        let n = self.page_count();
        let wanted = move |kind: &str| fields && kind == "Widget" || comments && COMMENTS.contains(&kind);
        let label = if comments { "Flatten comments" } else { "Flatten form" };
        self.change(label, lock::MODIFY, |d| {
            let mut f = d.parsed()?;
            let all = flat_pages(&mut f, n)?;
            let kind = |a: &Object| Some(name(&f, f.dereference(a).ok()?.1.as_dict().ok()?, "Subtype"));
            let some: Vec<usize> = (0..n).filter(|&i| f.get_dictionary(all[i]).is_ok_and(|p| list(&f, p, "Annots").iter().any(|a| kind(a).is_some_and(|k| wanted(&k))))).collect();
            if some.is_empty() {
                bail!("There is nothing to flatten in this document.");
            }
            drop(f);
            // Drawing a page makes PDFium add the pictures of comments and fields that have none.
            for &i in &some {
                d.render(i, 0.1, None)?;
            }
            d.raw.drop_pages();
            let mut before = Engine { p: d.p, fonts: d.fonts.clone() }.open_bytes(d.bytes()?.to_vec(), None)?;
            let (done, bare) = d.surgery(|f| {
                let all = flat_pages(f, n)?;
                let layers = Layers::of(f);
                let (mut gone, mut done, mut bare) = (Ids::new(), 0, vec![]);
                for &i in &some {
                    let (n, b) = flatten_page(f, all[i], &wanted, &layers, false, &mut gone)?;
                    done += n;
                    bare.push(b);
                }
                prune_fields(f, &mut gone)?;
                prune_struct(f, &mut gone, &Marks::new(), &HashMap::new())?;
                purge(f, &gone);
                Ok((done, bare))
            })?;
            for (&i, bare) in some.iter().zip(&bare) {
                if !d.looks_like(&mut before, i, bare)? {
                    bail!("Page {} would look different afterwards, so nothing was changed.", i + 1);
                }
            }
            Ok(done)
        })
    }
    /// Does a page look as it does in another document, apart from these areas?
    pub(crate) fn looks_like(&mut self, other: &mut Doc, page: usize, but: &[Rect]) -> Result<bool> {
        Ok(damage(&other.render_untinted(page, 1.0)?, &self.render_untinted(page, 1.0)?, but) <= 40)
    }
    /// Draws a page without the tint that shows where fields are.
    pub(crate) fn render_untinted(&mut self, page: usize, scale: f32) -> Result<(u32, u32, Vec<u8>)> {
        unsafe { self.p.FPDF_SetFormFieldHighlightAlpha(self.raw.form, 0) };
        let shown = self.render(page, scale, None);
        unsafe { self.p.FPDF_SetFormFieldHighlightAlpha(self.raw.form, 90) };
        shown
    }
}

fn numbers(f: &Document, x: &Dictionary, key: &str) -> Vec<f32> {
    list(f, x, key).iter().filter_map(|v| f.dereference(v).ok()?.1.as_float().ok()).collect()
}
/// Returns how many there were, and the places of fields that have no picture. PDFium draws a thin line around those,
/// which is not in the file. With `paper`, what is not meant for printing is left out, and otherwise what is not meant for the screen.
pub(crate) fn flatten_page(f: &mut Document, page: ObjectId, wanted: &dyn Fn(&str) -> bool, layers: &Layers, paper: bool, gone: &mut Ids) -> Result<(usize, Vec<Rect>)> {
    let geo = page_geo(f, page);
    let ids = own_annots(f, page)?;
    let turn = get(f, f.get_dictionary(page)?, "Rotate").and_then(|o| o.as_float().ok()).unwrap_or(0.0);
    let mut res = resources(f, page);
    let mut x = dict(f, &res, "XObject").cloned().unwrap_or_default();
    let (mut ops, mut hit, mut done, mut bare) = (String::new(), vec![], 0, vec![]);
    for id in ids {
        let a = f.get_dictionary(id)?.clone();
        let kind = name(f, &a, "Subtype");
        hit.push(wanted(&kind));
        if !wanted(&kind) {
            continue;
        }
        done += (kind != "Popup") as usize;
        let flags = get(f, &a, "F").and_then(|v| v.as_i64().ok()).unwrap_or(0);
        let hidden = flags & 2 != 0 || if paper { flags & 4 == 0 } else { flags & 32 != 0 };
        if kind == "Popup" || hidden || a.get(b"OC").is_ok_and(|o| layers.hides(f, o)) {
            continue;
        }
        let Some(form) = appearance(f, &a) else {
            if let [l, b, r, t] = numbers(f, &a, "Rect")[..] {
                if kind == "Widget" {
                    bare.push(geo.view_rect(l.min(r), b.min(t), l.max(r), b.max(t)));
                }
            }
            continue;
        };
        let Ok(s) = f.get_object(form).and_then(Object::as_stream) else { continue };
        let bbox: Result<[f32; 4], _> = numbers(f, &s.dict, "BBox").try_into();
        let rect: Result<[f32; 4], _> = numbers(f, &a, "Rect").try_into();
        let (Ok(b), Ok(r)) = (bbox, rect) else { continue };
        let own = Mat::try_from(numbers(f, &s.dict, "Matrix").as_slice()).unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        // The box around the turned picture is stretched to the place of the annotation.
        let corners = [(b[0], b[1]), (b[2], b[1]), (b[0], b[3]), (b[2], b[3])].map(|(x, y)| (own[0] * x + own[2] * y + own[4], own[1] * x + own[3] * y + own[5]));
        let low = corners.iter().fold((f32::MAX, f32::MAX), |m, c| (m.0.min(c.0), m.1.min(c.1)));
        let high = corners.iter().fold((f32::MIN, f32::MIN), |m, c| (m.0.max(c.0), m.1.max(c.1)));
        let (l, bottom, w, h) = (r[0].min(r[2]), r[1].min(r[3]), (r[2] - r[0]).abs(), (r[3] - r[1]).abs());
        let (bw, bh) = (high.0 - low.0, high.1 - low.1);
        if bw <= 0.0 || bh <= 0.0 {
            continue;
        }
        let (kx, ky) = (w / bw, h / bh);
        let mut m: Mat = [kx, 0.0, 0.0, ky, l - low.0 * kx, bottom - low.1 * ky];
        if flags & 16 != 0 && turn != 0.0 {
            // It stays upright on a turned page, and hangs from its top left corner.
            let (sin, cos) = turn.to_radians().sin_cos();
            let (cx, cy) = (l, bottom + h);
            m = mul(m, [cos, sin, -sin, cos, cx - cx * cos + cy * sin, cy - cx * sin - cy * cos]);
        }
        let n = (1..).map(|n| format!("Flat{n}")).find(|n| !x.has(n.as_bytes())).unwrap();
        x.set(n.clone(), form);
        ops += &format!("q {} cm /{n} Do Q\n", m.map(num).join(" "));
    }
    if !ops.is_empty() {
        res.set("XObject", x);
        let (mut parts, _) = enclose_page(f, page);
        parts.push(f.add_object(Stream::new(Dictionary::new(), ops.into_bytes())).into());
        let p = f.get_dictionary_mut(page)?;
        p.set("Contents", parts);
        p.set("Resources", res);
    }
    drop_annots(f, page, &|i| hit[i], gone)?;
    Ok((done, bare))
}
/// The picture of an annotation in its present state, as a form that can be drawn on a page.
fn appearance(f: &mut Document, a: &Dictionary) -> Option<ObjectId> {
    let normal = dict(f, a, "AP")?.get(b"N").ok()?;
    let mut o = f.dereference(normal).ok()?;
    if let Object::Dictionary(states) = o.1 {
        o = f.dereference(states.get(name(f, a, "AS").as_bytes()).ok()?).ok()?;
    }
    let mut s = o.1.as_stream().ok()?.clone();
    s.dict.set("Type", "XObject");
    s.dict.set("Subtype", "Form");
    if !s.dict.has(b"Resources") {
        // Fields may count on the fonts of the whole form.
        s.dict.set("Resources", inherited(f, a, b"DR").unwrap_or_else(|| Dictionary::new().into()));
    }
    Some(f.add_object(s))
}

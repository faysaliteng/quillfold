//! Copies of comments, to be put on another page or into another document. And pictures of pages without their comments.
use crate::{drawn::*, file::*, lock, Doc, Geo, Rect, TextBox};
use anyhow::{bail, Context, Result};
use lopdf::{dictionary, Document, Object, ObjectId};

/// Comments on their own, with everything they need, ready to be pasted any number of times.
#[derive(Clone, Default)]
pub struct CopiedNotes {
    file: Document,
    all: Vec<ObjectId>,
    /// The text boxes among them, by their place in the list.
    boxes: Vec<(usize, TextBox)>,
    geo: Option<Geo>,
    /// Where they are together, as displayed.
    pub area: Rect,
}
impl CopiedNotes {
    pub fn len(&self) -> usize {
        self.all.len()
    }
    pub fn is_empty(&self) -> bool {
        self.all.is_empty()
    }
}

/// Changes pairs of numbers in nested lists.
fn remap(o: &mut Object, to: &dyn Fn(Pt) -> Pt) {
    let Object::Array(a) = o else { return };
    if a.iter().all(|v| v.as_float().is_ok()) {
        for c in a.chunks_exact_mut(2) {
            let p = to((c[0].as_float().unwrap_or(0.0) as _, c[1].as_float().unwrap_or(0.0) as _));
            (c[0], c[1]) = (Object::Real(p.0 as _), Object::Real(p.1 as _));
        }
    } else {
        a.iter_mut().for_each(|o| remap(o, to));
    }
}

/// The kinds that are not comments, and belong to other parts of the page.
const APART: [&str; 9] = ["Link", "Widget", "Popup", "Screen", "Movie", "Sound", "RichMedia", "PrinterMark", "TrapNet"];

impl Doc {
    /// Copies comments of a page. Answers to them are left out.
    pub fn copy_annots(&mut self, page: usize, ids: &[usize]) -> Result<CopiedNotes> {
        let geo = self.geo(page)?;
        let area = self.annots(page)?.into_iter().filter(|a| ids.contains(&a.id)).map(|a| a.rect).reduce(Rect::union).context("Choose a comment first.")?;
        let boxes = ids.iter().enumerate().filter_map(|(n, &i)| Some((n, self.textbox(page, i).ok()?))).collect();
        let mut f = Document::load_mem(&self.bytes()?).context("This file is damaged.")?;
        let mut all = vec![];
        for &i in ids {
            let id = annot_id(&mut f, page, i)?;
            if APART.contains(&name(&f, f.get_dictionary(id)?, "Subtype").as_str()) {
                bail!("Only comments can be copied here.");
            }
            all.push(id);
        }
        for id in &all {
            let x = f.get_dictionary_mut(*id)?;
            for k in ["P", "Popup", "Parent", "StructParent", "A", "AA", "OC"] {
                x.remove(k.as_bytes());
            }
            // Those that act as one still do, if the first of them is copied as well.
            if x.get(b"IRT").is_ok_and(|to| !to.as_reference().is_ok_and(|to| all.contains(&to))) {
                x.remove(b"IRT");
                x.remove(b"RT");
            }
        }
        let keep = f.add_object(dictionary! { "Keep" => all.iter().map(|&a| a.into()).collect::<Vec<Object>>() });
        f.trailer = dictionary! { "Root" => keep };
        f.prune_objects();
        Ok(CopiedNotes { file: f, all, boxes, geo: Some(geo), area })
    }

    /// Puts copied comments on a page, moved by `dx` and `dy`, or as far as they stay on it. Returns their numbers.
    pub fn paste_annots(&mut self, page: usize, c: &CopiedNotes, dx: f32, dy: f32) -> Result<Vec<usize>> {
        const NONE: &str = "There are no copied comments.";
        let from = c.geo.context(NONE)?;
        let geo = self.geo(page)?;
        let (w, h) = geo.size();
        let keep = |at: f32, size: f32, room: f32| at.min(room - size).max(0.0);
        let (dx, dy) = (keep(c.area.x + dx, c.area.w, w) - c.area.x, keep(c.area.y + dy, c.area.h, h) - c.area.y);
        let to = |p: Pt| {
            let v = from.view(p.0, p.1);
            geo.page(v.0 + dx, v.1 + dy)
        };
        // How the page is turned against the one that they come from.
        let (o, x, y) = (to((0.0, 0.0)), to((1.0, 0.0)), to((0.0, 1.0)));
        let turn = [x.0 - o.0, x.1 - o.1, y.0 - o.0, y.1 - o.1].map(f32::round);
        let turned = turn != [1.0, 0.0, 0.0, 1.0];
        let author = self.author.clone();
        self.change("Paste comments", lock::COMMENT, |d| {
            let ids = d.surgery(|f| {
                let mut t = c.file.clone();
                let old: Vec<ObjectId> = t.objects.keys().copied().collect();
                t.renumber_objects_with(f.max_id + 1);
                // The new numbers follow the order of the old ones.
                let new: Vec<ObjectId> = t.objects.keys().copied().collect();
                let p = f.page_iter().nth(page).context("That page is not there.")?;
                let mut out = vec![];
                let first = list(f, f.get_dictionary(p)?, "Annots").len();
                for a in &c.all {
                    let id = new[old.iter().position(|o| o == a).context(NONE)?];
                    let x = t.get_dictionary(id)?;
                    let up = x.get(b"F").and_then(Object::as_i64).unwrap_or(0) & 16 != 0;
                    let r = floats(&t, x, "Rect");
                    let &[a, b, c, e] = &r[..] else { bail!(NONE) };
                    let (l, b, r, top) = (a.min(c), b.min(e), a.max(c), b.max(e));
                    let pic = dict(&t, x, "AP").and_then(|a| a.get(b"N").ok()?.as_reference().ok());
                    let mut lists = vec![];
                    for k in ["InkList", "L", "Vertices", "QuadPoints", "CL"] {
                        if let Some(o) = get(&t, x, k) {
                            let mut o = o.clone();
                            if let Object::Array(v) = &mut o {
                                v.iter_mut().for_each(|v| if let Ok((_, r)) = t.dereference(v) { *v = r.clone() });
                            }
                            remap(&mut o, &to);
                            lists.push((k, o));
                        }
                    }
                    let place = if up {
                        // These hang from their top left corner, whichever way the page is turned.
                        let q = to((l, top));
                        [q.0, q.1 - (top - b), q.0 + r - l, q.1]
                    } else {
                        let (p, q) = (to((l, b)), to((r, top)));
                        [p.0.min(q.0), p.1.min(q.1), p.0.max(q.0), p.1.max(q.1)]
                    };
                    let x = t.get_dictionary_mut(id)?;
                    lists.into_iter().for_each(|(k, o)| x.set(k, o));
                    x.set("Rect", reals(place));
                    x.set("P", p);
                    x.set("NM", Object::string_literal(fresh_name()));
                    let day = Object::string_literal(now());
                    x.set("M", day.clone());
                    x.set("CreationDate", day);
                    if author.is_empty() { drop(x.remove(b"T")) } else { x.set("T", lopdf::text_string(&author)) }
                    if turned && !up {
                        if let Some(s) = pic.and_then(|p| t.get_object_mut(p).ok()?.as_stream_mut().ok()) {
                            let m: Vec<f32> = s.dict.get(b"Matrix").and_then(Object::as_array).map(|a| a.iter().filter_map(|v| v.as_float().ok()).map(|v| v as f32).collect()).unwrap_or_default();
                            let m: [f32; 6] = m.try_into().unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
                            let k = |x: f32, y: f32| (turn[0] * x + turn[2] * y, turn[1] * x + turn[3] * y);
                            let (a, b, c) = (k(m[0], m[1]), k(m[2], m[3]), k(m[4], m[5]));
                            s.dict.set("Matrix", reals([a.0, a.1, b.0, b.1, c.0, c.1]));
                        }
                    }
                    out.push(id);
                }
                // Only the comments come along, not the list that held them.
                f.max_id = f.max_id.max(t.max_id);
                f.objects.append(&mut t.objects);
                let mut all = list(f, f.get_dictionary(p)?, "Annots");
                all.extend(out.iter().map(|&i| Object::from(i)));
                f.get_dictionary_mut(p)?.set("Annots", all);
                Ok((first..first + out.len()).collect::<Vec<usize>>())
            })?;
            // The words of a text box are set again, so that they are upright here as well.
            for (n, b) in c.boxes.iter().filter(|_| turned) {
                let rect = Rect { x: b.rect.x + dx, y: b.rect.y + dy, ..b.rect };
                d.write_textbox(page, Some(ids[*n]), &TextBox { rect, tip: b.tip.map(|t| (t.0 + dx, t.1 + dy)), ..b.clone() })?;
            }
            d.draw_annots(page)?;
            Ok(ids)
        })
    }
    /// Like `render`, but without comments. They stay in the document.
    pub fn render_bare(&mut self, i: usize, scale: f32, clip: Option<(i32, i32, i32, i32)>) -> Result<(u32, u32, Vec<u8>)> {
        let ids: Vec<usize> = self.annots(i)?.iter().map(|a| a.id).collect();
        let mut old = vec![];
        for id in ids {
            let a = self.annot(i, id)?;
            let was = a.flags();
            // 2 is the flag of what is hidden.
            a.set_flags(was | 2);
            old.push((id, was));
        }
        let r = self.render(i, scale, clip);
        for (id, was) in old {
            self.annot(i, id)?.set_flags(was);
        }
        r
    }
}

impl crate::annots::A {
    fn flags(&self) -> i32 {
        unsafe { self.0.FPDFAnnot_GetFlags(self.1) }
    }
    fn set_flags(&self, v: i32) {
        unsafe { self.0.FPDFAnnot_SetFlags(self.1, v) };
    }
}

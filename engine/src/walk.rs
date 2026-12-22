//! Finds what the pages of a file use: resources, fonts, pictures and how large they are shown.
use crate::file::*;
use crate::surgery::{floats, mul, page_bytes, resources, scan, sub, Mat};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use std::collections::HashMap;

/// Shows `visit` every list of resources that a page can use, also those of forms, patterns, fonts and annotations.
pub(crate) fn each_resources(d: &Document, page: ObjectId, seen: &mut Ids, visit: &mut dyn FnMut(&Dictionary)) {
    fn stream(d: &Document, o: &Object, seen: &mut Ids, visit: &mut dyn FnMut(&Dictionary), depth: usize) {
        if o.as_reference().is_ok_and(|r| !seen.insert(r)) || depth > 40 {
            return;
        }
        let Ok((_, o)) = d.dereference(o) else { return };
        let x = match o {
            Object::Stream(s) => &s.dict,
            // The states of a check box, for example.
            Object::Dictionary(x) => {
                x.iter().for_each(|(_, o)| stream(d, o, seen, visit, depth + 1));
                return;
            }
            _ => return,
        };
        if let Some(r) = dict(d, x, "Resources") {
            all(d, r, seen, visit, depth + 1);
        }
    }
    fn all(d: &Document, r: &Dictionary, seen: &mut Ids, visit: &mut dyn FnMut(&Dictionary), depth: usize) {
        visit(r);
        for k in [&b"XObject"[..], b"Pattern"] {
            for (_, o) in sub(d, r, k).iter() {
                stream(d, o, seen, visit, depth);
            }
        }
        for (_, o) in sub(d, r, b"Font").iter() {
            // Only fonts made of drawings have resources.
            let own = d.dereference(o).ok().and_then(|o| dict(d, o.1.as_dict().ok()?, "Resources"));
            if let Some(f) = own.filter(|_| depth < 40 && o.as_reference().is_ok_and(|r| seen.insert(r))) {
                all(d, f, seen, visit, depth + 1);
            }
        }
        for (_, o) in sub(d, r, b"ExtGState").iter() {
            let mask = d.dereference(o).ok().and_then(|o| dict(d, o.1.as_dict().ok()?, "SMask")?.get(b"G").ok());
            if let Some(g) = mask {
                stream(d, g, seen, visit, depth);
            }
        }
    }
    all(d, &resources(d, page), seen, visit, 0);
    let Ok(p) = d.get_dictionary(page) else { return };
    for a in list(d, p, "Annots") {
        if let Some(ap) = d.dereference(&a).ok().and_then(|a| a.1.as_dict().ok()?.get(b"AP").ok()) {
            stream(d, ap, seen, visit, 0);
        }
    }
}

pub(crate) fn is_image(s: &Stream) -> bool {
    s.dict.get(b"Subtype").is_ok_and(|n| n.as_name().is_ok_and(|n| n == b"Image"))
}
/// The pictures that the pages use, each once and in the order of the pages, with the first page that has it.
/// Masks of other pictures are not pictures of their own.
pub(crate) fn images(d: &Document, pages: &[ObjectId]) -> Vec<(ObjectId, usize)> {
    let (mut seen, mut had, mut out) = (Ids::new(), Ids::new(), vec![]);
    for (i, &p) in pages.iter().enumerate() {
        each_resources(d, p, &mut seen, &mut |r| {
            for (_, o) in sub(d, r, b"XObject").iter() {
                let Ok((Some(id), Object::Stream(s))) = d.dereference(o) else { continue };
                if is_image(s) && had.insert(id) {
                    out.push((id, i));
                }
            }
        });
    }
    out
}

/// The largest size, in points, at which each picture is drawn on a page.
pub(crate) fn shown_sizes(d: &Document, page: ObjectId, out: &mut HashMap<ObjectId, (f32, f32)>) {
    fn content(d: &Document, s: &[u8], res: &Dictionary, base: Mat, out: &mut HashMap<ObjectId, (f32, f32)>, depth: usize) {
        let x = sub(d, res, b"XObject");
        let (mut m, mut stack) = (base, vec![]);
        for op in scan(s) {
            match op.name.as_slice() {
                b"q" => stack.push(m),
                b"Q" => m = stack.pop().unwrap_or(m),
                b"cm" => {
                    if let Ok(c) = Mat::try_from(floats(s, &op).as_slice()) {
                        m = mul(c, m);
                    }
                }
                b"Do" => {
                    let Some(o) = op.args.last().and_then(|a| x.get(&s[a.start + 1..a.end]).ok()) else { continue };
                    let Ok((Some(id), Object::Stream(f))) = d.dereference(o) else { continue };
                    if is_image(f) {
                        let e = out.entry(id).or_insert((0.0, 0.0));
                        *e = (e.0.max(m[0].hypot(m[1])), e.1.max(m[2].hypot(m[3])));
                    } else if depth < 12 {
                        let v: Vec<f32> = list(d, &f.dict, "Matrix").iter().filter_map(|v| v.as_float().ok()).collect();
                        let inner = Mat::try_from(v.as_slice()).map_or(m, |f| mul(f, m));
                        let r = dict(d, &f.dict, "Resources").cloned().unwrap_or_else(|| res.clone());
                        content(d, &f.get_plain_content().unwrap_or_default(), &r, inner, out, depth + 1);
                    }
                }
                _ => {}
            }
        }
    }
    content(d, &page_bytes(d, page), &resources(d, page), [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], out, 0);
}

/// Everything that can be reached from here.
pub(crate) fn reach(d: &Document, from: &Object, seen: &mut Ids) {
    let mut todo = vec![from];
    while let Some(o) = todo.pop() {
        match o {
            Object::Reference(r) => {
                if seen.insert(*r) {
                    todo.extend(d.get_object(*r));
                }
            }
            Object::Array(a) => todo.extend(a),
            Object::Dictionary(x) => todo.extend(x.iter().map(|(_, o)| o)),
            Object::Stream(s) => todo.extend(s.dict.iter().map(|(_, o)| o)),
            _ => {}
        }
    }
}

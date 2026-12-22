//! Layers that are switched off, and taking their content out.
use crate::surgery::{dict as inner, page_bytes, resources, scan, sub};
use crate::walk::reach;
use crate::{file::*, graphics::forget_unused, stamps::content_parts};
use anyhow::{bail, Result};
use lopdf::{decode_text_string, Dictionary, Document, Object, ObjectId, Stream};

/// The layers that are not shown when the file is opened.
pub(crate) struct Layers {
    pub off: Ids,
}

fn stream<'a>(f: &'a Document, o: &'a Object) -> Option<&'a Stream> {
    f.dereference(o).ok()?.1.as_stream().ok()
}

impl Layers {
    pub fn of(f: &Document) -> Layers {
        let mut off = Ids::new();
        if let Some(oc) = f.catalog().ok().and_then(|c| dict(f, c, "OCProperties")) {
            let d = dict(f, oc, "D").cloned().unwrap_or_default();
            if name(f, &d, "BaseState") == "OFF" {
                off.extend(refs(f, oc, "OCGs"));
                for r in refs(f, &d, "ON") {
                    off.remove(&r);
                }
            }
            off.extend(refs(f, &d, "OFF"));
        }
        Layers { off }
    }
    pub fn names(&self, f: &Document) -> Vec<String> {
        let mut v: Vec<String> = self.off.iter().filter_map(|&r| decode_text_string(get(f, f.get_dictionary(r).ok()?, "Name")?).ok()).collect();
        v.sort();
        v
    }
    /// Is content with this mark hidden? Rules made of formulas are taken as visible.
    pub fn hides(&self, f: &Document, o: &Object) -> bool {
        if o.as_reference().is_ok_and(|r| self.off.contains(&r)) {
            return true;
        }
        let Some(x) = inner(f, o).filter(|x| x.has_type(b"OCMD") && !x.has(b"VE")) else { return false };
        let of = match x.get(b"OCGs") {
            Ok(Object::Reference(r)) if f.get_dictionary(*r).is_ok() => vec![*r],
            _ => refs(f, x, "OCGs"),
        };
        if of.is_empty() {
            return false;
        }
        let off = of.iter().filter(|r| self.off.contains(r)).count();
        !match &*name(f, x, "P") {
            "AllOn" => off == 0,
            "AnyOff" => off > 0,
            "AllOff" => off == of.len(),
            _ => off < of.len(),
        }
    }

    /// Takes hidden parts out of content. None if there are none.
    fn strip(&self, f: &Document, s: &[u8], res: &Dictionary) -> Option<Vec<u8>> {
        let (props, x) = (sub(f, res, b"Properties"), sub(f, res, b"XObject"));
        let named = |list: &Dictionary, a: &std::ops::Range<usize>| s[a.clone()].strip_prefix(b"/").and_then(|n| list.get(n).ok().cloned());
        // Whether each open mark is one that hides, and how many of those there are.
        let (mut marks, mut hidden) = (vec![], 0);
        let (mut out, mut at, mut some) = (vec![], 0, false);
        for op in scan(s) {
            let with: Vec<u8> = match op.name.as_slice() {
                b"BMC" => {
                    marks.push(false);
                    continue;
                }
                b"BDC" => {
                    let hides = op.args.len() == 2 && &s[op.args[0].clone()] == b"/OC" && named(&props, &op.args[1]).is_some_and(|o| self.hides(f, &o));
                    marks.push(hides);
                    if !hides {
                        continue;
                    }
                    hidden += 1;
                    vec![]
                }
                b"EMC" => {
                    if marks.pop() != Some(true) {
                        continue;
                    }
                    hidden -= 1;
                    vec![]
                }
                b"Do" => {
                    let own = op.args.last().and_then(|a| named(&x, a)).is_some_and(|o| stream(f, &o).and_then(|s| s.dict.get(b"OC").ok()).is_some_and(|o| self.hides(f, o)));
                    if hidden == 0 && !own {
                        continue;
                    }
                    vec![]
                }
                _ if hidden == 0 => continue,
                // Colours, places and clips stay as they are, because they can matter for what follows.
                b"f" | b"F" | b"f*" | b"B" | b"B*" | b"b" | b"b*" | b"S" | b"s" => b"n".to_vec(),
                b"sh" | b"BI" | b"ID" | b"Tj" | b"TJ" => vec![],
                b"'" => b"T*".to_vec(),
                b"\"" if op.args.len() == 3 => [&s[op.args[0].clone()], b" Tw ", &s[op.args[1].clone()], b" Tc T*"].concat(),
                _ => continue,
            };
            out.extend(&s[at..op.all.start]);
            out.extend(with);
            out.push(b' ');
            at = op.all.end;
            some = true;
        }
        out.extend(&s[at..]);
        some.then_some(out)
    }

    /// Takes everything on these layers out of the file. Returns the pages that were affected.
    pub fn remove(&self, f: &mut Document, pages: &[ObjectId]) -> Result<Vec<usize>> {
        let mut changed = Ids::new();
        let forms: Vec<ObjectId> = f.objects.iter().filter(|(_, o)| o.as_stream().is_ok_and(|s| s.dict.has(b"Resources"))).map(|(&id, _)| id).collect();
        for id in forms {
            let Ok(s) = f.get_object(id).and_then(Object::as_stream) else { continue };
            let Ok(data) = s.get_plain_content() else { continue };
            let res = dict(f, &s.dict, "Resources").cloned().unwrap_or_default();
            if let Some(new) = self.strip(f, &data, &res) {
                let mut n = Stream::new(s.dict.clone(), new);
                n.dict.remove(b"Filter");
                n.dict.remove(b"DecodeParms");
                let _ = n.compress();
                f.set_object(id, n);
                changed.insert(id);
            }
        }
        let (mut hit, mut gone) = (vec![], Ids::new());
        for (i, &p) in pages.iter().enumerate() {
            if content_parts(f, p).iter().any(|o| stream(f, o).is_some_and(|s| s.get_plain_content().is_err())) {
                bail!("The content of page {} could not be read, so nothing was changed.", i + 1);
            }
            let mut touched = false;
            if let Some(new) = self.strip(f, &page_bytes(f, p), &resources(f, p)) {
                let mut s = Stream::new(Dictionary::new(), new);
                let _ = s.compress();
                let c = f.add_object(s);
                f.get_dictionary_mut(p)?.set("Contents", c);
                touched = true;
            }
            let annots: Vec<bool> = list(f, f.get_dictionary(p)?, "Annots").iter().map(|a| inner(f, a).and_then(|a| a.get(b"OC").ok()).is_some_and(|o| self.hides(f, o))).collect();
            if annots.contains(&true) {
                drop_annots(f, p, &|k| annots[k], &mut gone)?;
                touched = true;
            }
            let mut uses = Ids::new();
            reach(f, &resources(f, p).into(), &mut uses);
            if touched || !uses.is_disjoint(&changed) {
                hit.push(i);
            }
        }
        prune_fields(f, &mut gone)?;
        forget_unused(f);
        // Layers that something still mentions have to stay, or that would come into sight.
        let oc = f.catalog_mut()?.remove(b"OCProperties");
        let mut used = Ids::new();
        reach(f, &f.trailer.clone().into(), &mut used);
        if let Some(oc) = oc {
            f.catalog_mut()?.set("OCProperties", oc);
        }
        gone.extend(self.off.iter().filter(|r| !used.contains(r)));
        purge(f, &gone);
        let holder = f.catalog()?.get(b"OCProperties").and_then(Object::as_reference).ok();
        let oc = match holder {
            Some(r) => f.get_object_mut(r).ok(),
            None => f.catalog_mut()?.get_mut(b"OCProperties").ok(),
        };
        if let Some(oc) = oc {
            drop_nulls(oc);
        }
        Ok(hit)
    }
}
/// Takes out the holes that `purge` leaves in lists.
pub(crate) fn drop_nulls(o: &mut Object) {
    match o {
        Object::Array(a) => {
            a.retain(|o| !o.is_null());
            a.iter_mut().for_each(drop_nulls);
        }
        Object::Dictionary(x) => x.iter_mut().for_each(|(_, o)| drop_nulls(o)),
        _ => {}
    }
}

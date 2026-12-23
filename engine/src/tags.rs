//! The structure that screen readers follow: reading it, changing its order, describing pictures, and making a simple one.
use crate::file::{dict, get, list, name, refs};
use crate::lock::MODIFY;
use crate::surgery::{hides_text, leading, mark_number, page_bytes, resources, scan, sub};
use crate::{ffi::*, fields, Doc, Rect};
use anyhow::{bail, Context, Result};
use lopdf::{dictionary, text_string, Dictionary, Document, Object, ObjectId, Stream};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

// ---- Reading

pub(crate) struct Elem {
    pub id: ObjectId,
    pub up: Option<usize>,
    /// The kind, with the document's own names looked up.
    pub kind: String,
    pub alt: String,
    /// Page and number of the marked content directly in it.
    pub marks: Vec<(usize, i64)>,
    /// Links and fields directly in it.
    pub annots: Vec<ObjectId>,
    /// Its marks and the elements in it, as they follow each other.
    pub parts: Vec<Inside>,
}
/// Something directly in an element.
pub(crate) enum Inside {
    /// Its place among the marks of the element.
    Mark(usize),
    /// Its place among all elements.
    Inner(usize),
}
impl Elem {
    fn mark(&mut self, page: usize, n: i64) {
        self.parts.push(Inside::Mark(self.marks.len()));
        self.marks.push((page, n));
    }
}
/// All elements, in reading order.
pub(crate) fn elements(d: &Document) -> Vec<Elem> {
    let Some(root) = d.catalog().ok().and_then(|c| dict(d, c, "StructTreeRoot")) else { return vec![] };
    let pages: HashMap<ObjectId, usize> = d.page_iter().enumerate().map(|(i, p)| (p, i)).collect();
    let roles = dict(d, root, "RoleMap").cloned().unwrap_or_default();
    let mut out = vec![];
    let mut seen = HashSet::new();
    kids(root).into_iter().for_each(|k| walk(d, &k, None, None, &pages, &roles, &mut out, &mut seen, 0));
    out
}
fn kids(x: &Dictionary) -> Vec<Object> {
    match x.get(b"K") {
        Ok(Object::Array(a)) => a.clone(),
        Ok(o) => vec![o.clone()],
        Err(_) => vec![],
    }
}
#[allow(clippy::too_many_arguments)]
fn walk(d: &Document, o: &Object, up: Option<usize>, page: Option<usize>, pages: &HashMap<ObjectId, usize>, roles: &Dictionary, out: &mut Vec<Elem>, seen: &mut HashSet<ObjectId>, depth: usize) {
    let Ok((id, v)) = d.dereference(o) else { return };
    match v {
        Object::Integer(n) => {
            if let (Some(u), Some(p)) = (up, page) {
                out[u].mark(p, *n);
            }
        }
        Object::Array(a) if depth < 200 => a.iter().for_each(|k| walk(d, k, up, page, pages, roles, out, seen, depth + 1)),
        Object::Dictionary(x) => {
            let page = x.get(b"Pg").ok().and_then(|p| p.as_reference().ok()).and_then(|p| pages.get(&p).copied()).or(page);
            match (name(d, x, "Type").as_str(), up) {
                ("MCR", Some(u)) => {
                    if let (Some(p), Ok(n)) = (page, x.get(b"MCID").and_then(Object::as_i64)) {
                        out[u].mark(p, n);
                    }
                }
                ("OBJR", Some(u)) => out[u].annots.extend(x.get(b"Obj").and_then(Object::as_reference).ok()),
                ("MCR" | "OBJR", None) => {}
                _ => {
                    let Some(id) = id.filter(|i| depth < 200 && seen.insert(*i)) else { return };
                    let mut kind = name(d, x, "S");
                    for _ in 0..8 {
                        match roles.get(kind.as_bytes()).ok().and_then(|r| r.as_name().ok()) {
                            Some(r) if r != kind.as_bytes() => kind = String::from_utf8_lossy(r).into(),
                            _ => break,
                        }
                    }
                    let me = out.len();
                    out.push(Elem { id, up, kind, alt: fields::text_of(d, x, "Alt"), marks: vec![], annots: vec![], parts: vec![] });
                    if let Some(u) = up {
                        out[u].parts.push(Inside::Inner(me));
                    }
                    kids(x).into_iter().for_each(|k| walk(d, &k, Some(me), page, pages, roles, out, seen, depth + 1));
                }
            }
        }
        _ => {}
    }
}
fn holds_others(kind: &str) -> bool {
    matches!(kind, "Document" | "DocumentFragment" | "Part" | "Art" | "Sect" | "Div" | "NonStruct" | "Aside")
}
/// The elements that are read as one thing: paragraphs, headings, lists, tables, pictures. With all that belongs to each.
fn units(all: &[Elem]) -> Vec<(usize, Vec<usize>)> {
    let mut out: Vec<(usize, Vec<usize>)> = vec![];
    let mut of: Vec<Option<usize>> = vec![None; all.len()];
    for (i, e) in all.iter().enumerate() {
        match e.up.and_then(|u| of[u]) {
            Some(u) => {
                of[i] = Some(u);
                out[u].1.push(i);
            }
            None if holds_others(&e.kind) && e.marks.is_empty() => {}
            None => {
                of[i] = Some(out.len());
                out.push((i, vec![i]));
            }
        }
    }
    out
}

#[derive(Serialize, Clone, Debug)]
pub struct Unit {
    /// Number of the object in the file.
    pub id: u32,
    pub kind: String,
    pub rect: Option<Rect>,
    pub text: String,
}
#[derive(Serialize, Clone, Debug)]
pub struct TagFigure {
    pub page: usize,
    pub rect: Rect,
    pub alt: String,
    /// The element, or none if the picture is not part of the structure yet.
    pub id: Option<u32>,
    /// Which picture of the page it is.
    pub picture: Option<usize>,
}

/// What a page shows, by the number of its mark.
#[derive(Default)]
pub(crate) struct Shown {
    pub marks: HashMap<i64, (Rect, String)>,
    /// Text that is neither marked nor a decoration.
    pub loose: usize,
    /// That text itself.
    pub rest: String,
    /// Pictures: which one, where, and whether it is marked or a decoration.
    pub pictures: Vec<(usize, Rect, Option<i64>, bool)>,
}

impl Doc {
    pub(crate) fn shown(&mut self, page: usize) -> Result<Shown> {
        let geo = self.geo(page)?;
        let texts: HashMap<usize, String> = self.page_text(page)?.pieces().into_iter().map(|p| (p.h, p.text)).collect();
        let h = self.raw.page(page)?;
        let p = self.p;
        let mut out = Shown::default();
        let mut number = 0;
        let mut of: HashMap<usize, i64> = HashMap::new();
        let decoration = |o: FPDF_PAGEOBJECT| unsafe {
            (0..p.FPDFPageObj_CountMarks(o)).any(|i| {
                let mut b = [0u16; 24];
                let mut n = 0;
                p.FPDFPageObjMark_GetName(p.FPDFPageObj_GetMark(o, i as _), b.as_mut_ptr(), 48, &mut n);
                n == 18 && String::from_utf16_lossy(&b[..8]) == "Artifact"
            })
        };
        unsafe {
            let top: Vec<FPDF_PAGEOBJECT> = (0..p.FPDFPage_CountObjects(h)).map(|k| p.FPDFPage_GetObject(h, k)).collect();
            let mut todo: Vec<(Vec<FPDF_PAGEOBJECT>, Option<i64>, bool, [f32; 6], usize)> = vec![(top, None, false, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], 0)];
            let mut before = Rect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 };
            let mut last = before;
            while let Some((objs, up, off, m, depth)) = todo.pop() {
                for o in objs {
                    let id = Some(p.FPDFPageObj_GetMarkedContentID(o) as i64).filter(|i| *i >= 0).filter(|_| up.is_none()).or(up);
                    let off = off || id.is_none() && decoration(o);
                    let kind = p.FPDFPageObj_GetType(o) as u32;
                    if kind == FPDF_PAGEOBJ_FORM {
                        if depth < 8 {
                            let mut f: FS_MATRIX = std::mem::zeroed();
                            p.FPDFPageObj_GetMatrix(o, &mut f);
                            todo.push(((0..p.FPDFFormObj_CountObjects(o)).map(|j| p.FPDFFormObj_GetObject(o, j as _)).collect(), id, off, crate::surgery::mul([f.a, f.b, f.c, f.d, f.e, f.f], m), depth + 1));
                        }
                        continue;
                    }
                    let (mut l, mut b, mut r, mut t) = (0.0, 0.0, 0.0, 0.0);
                    p.FPDFPageObj_GetBounds(o, &mut l, &mut b, &mut r, &mut t);
                    let at = |x: f32, y: f32| (x * m[0] + y * m[2] + m[4], x * m[1] + y * m[3] + m[5]);
                    let c = [at(l, b), at(r, b), at(l, t), at(r, t)];
                    let low = c.iter().fold((f32::MAX, f32::MAX), |a, q| (a.0.min(q.0), a.1.min(q.1)));
                    let high = c.iter().fold((f32::MIN, f32::MIN), |a, q| (a.0.max(q.0), a.1.max(q.1)));
                    let rect = geo.view_rect(low.0, low.1, high.0, high.1);
                    let text = texts.get(&(o as usize));
                    if kind == FPDF_PAGEOBJ_IMAGE && depth == 0 {
                        out.pictures.push((number, rect, id, off));
                        number += 1;
                    } else if kind == FPDF_PAGEOBJ_IMAGE {
                        out.pictures.push((usize::MAX, rect, id, off));
                    }
                    match id {
                        Some(i) => {
                            let e = out.marks.entry(i).or_insert((rect, String::new()));
                            e.0 = e.0.union(rect);
                            if let Some(t) = text {
                                of.insert(o as usize, i);
                                // The space between two words is often only a gap. A narrow 1 leaves nearly as much room after it.
                                let apart = rect.y > before.y + before.h || before.y > rect.y + rect.h || rect.x - before.x - before.w > 0.34 * rect.h.max(before.h) || rect.x < before.x - rect.h;
                                e.1 += if apart && !e.1.is_empty() && !e.1.ends_with(char::is_whitespace) && !t.starts_with(char::is_whitespace) { " " } else { "" };
                                e.1 += t;
                            }
                            // Letters without a text of their own belong to the word before them.
                            if kind == FPDF_PAGEOBJ_TEXT {
                                before = rect;
                            }
                        }
                        None if !off => {
                            if let Some(t) = text.filter(|t| !t.trim().is_empty()) {
                                out.loose += t.chars().filter(|c| !c.is_whitespace()).count();
                                let near = rect.y < last.y + last.h && last.y < rect.y + rect.h && rect.x - last.x - last.w < 0.17 * rect.h.max(last.h) && rect.x >= last.x;
                                out.rest += if near || out.rest.is_empty() || out.rest.ends_with(char::is_whitespace) { "" } else { " " };
                                out.rest += t;
                                last = rect;
                            }
                        }
                        None => {}
                    }
                }
            }
        }
        // Words that run from right to left are drawn in another order than they are read, and signs stand on letters.
        let other = |t: &str| t.chars().any(|c| crate::order::rtl(c) || crate::order::sign(c));
        if out.marks.values().any(|m| other(&m.1)) {
            for (i, t) in self.page_text(page)?.as_read(&of) {
                if let Some(m) = out.marks.get_mut(&i).filter(|m| other(&m.1)) {
                    m.1 = t;
                }
            }
        }
        Ok(out)
    }

    /// What is read on a page, in order.
    pub fn reading_order(&mut self, page: usize) -> Result<Vec<Unit>> {
        let d = self.parsed()?;
        let shown = self.shown(page)?;
        let geo = self.geo(page)?;
        let all = elements(&d);
        if all.is_empty() {
            bail!("This document has no tags, so there is no reading order to show. Tag it first.");
        }
        let here: HashSet<ObjectId> = d.page_iter().nth(page).and_then(|p| d.get_dictionary(p).ok()).map(|p| refs(&d, p, "Annots").into_iter().collect()).unwrap_or_default();
        let mut out = vec![];
        for (u, parts) in units(&all) {
            let first = parts.iter().find_map(|&i| all[i].marks.first().map(|m| m.0));
            let annots: Vec<ObjectId> = parts.iter().flat_map(|&i| all[i].annots.iter().copied()).filter(|a| here.contains(a)).collect();
            if first != Some(page) && (first.is_some() || annots.is_empty()) {
                continue;
            }
            let (mut rect, mut text): (Option<Rect>, String) = (None, String::new());
            let mut join = |r: Rect| rect = Some(rect.map_or(r, |o: Rect| o.union(r)));
            for m in parts.iter().flat_map(|&i| &all[i].marks).filter(|m| m.0 == page) {
                if let Some((r, t)) = shown.marks.get(&m.1) {
                    join(*r);
                    if text.chars().count() < 120 && !t.is_empty() {
                        text += if text.is_empty() || text.ends_with(' ') { "" } else { " " };
                        text += t.trim();
                    }
                }
            }
            for &a in &annots {
                if let Some([l, b, r, t]) = d.get_dictionary(a).ok().and_then(|x| fields::rect(&d, x)) {
                    join(geo.view_rect(l, b, r, t));
                }
            }
            if text.is_empty() {
                text = all[u].alt.clone();
            }
            // A field is known by what is read out for it.
            if let Some(&a) = annots.first().filter(|_| text.is_empty()) {
                text = ["TU", "T"].iter().filter_map(|k| fields::inherited(&d, a, k)).map(|v| fields::text(&v)).find(|t| !t.trim().is_empty()).unwrap_or_default();
            }
            out.push(Unit { id: all[u].id.0, kind: all[u].kind.clone(), rect, text: text.chars().take(120).collect() });
        }
        Ok(out)
    }
    /// Reads the things on a page in a new order. All of them have to be named.
    pub fn set_reading_order(&mut self, page: usize, ids: &[u32]) -> Result<()> {
        let now: Vec<u32> = self.reading_order(page)?.iter().map(|u| u.id).collect();
        if now.iter().collect::<BTreeSet<_>>() != ids.iter().collect::<BTreeSet<_>>() || now.len() != ids.len() {
            bail!("The page has changed in the meantime. Please try again.");
        }
        self.change("Change reading order", MODIFY, |doc| {
            doc.surgery(|d| {
                // The things swap places with each other, so what is on other pages stays where it is.
                let all = elements(d);
                let id = |n: u32| all.iter().find(|e| e.id.0 == n).map(|e| e.id).context("This part is no longer there.");
                let root = d.catalog()?.get(b"StructTreeRoot")?.as_reference()?;
                let mut slots = vec![];
                for &n in &now {
                    let e = all.iter().find(|e| e.id.0 == n).unwrap();
                    let up = e.up.map_or(root, |u| all[u].id);
                    let k = kids(d.get_dictionary(up)?);
                    slots.push((up, k.iter().position(|o| o.as_reference().is_ok_and(|r| r == e.id)).context("The structure of this document cannot be changed here.")?));
                }
                for (&(up, at), &n) in slots.iter().zip(ids) {
                    let me = id(n)?;
                    let mut k = kids(d.get_dictionary(up)?);
                    k[at] = me.into();
                    d.get_dictionary_mut(up)?.set("K", k);
                    d.get_dictionary_mut(me)?.set("P", up);
                }
                Ok(())
            })
        })
    }
    /// Says that something is a paragraph or a heading of a level.
    pub fn set_reading_kind(&mut self, id: u32, kind: &str) -> Result<()> {
        if !matches!(kind, "P" | "H1" | "H2" | "H3" | "H4" | "H5" | "H6") {
            bail!("This kind cannot be set here.");
        }
        self.change("Change kind", MODIFY, |doc| {
            doc.surgery(|d| {
                let e = elements(d).into_iter().find(|e| e.id.0 == id).context("This part is no longer there.")?;
                if !matches!(e.kind.as_str(), "P" | "H" | "H1" | "H2" | "H3" | "H4" | "H5" | "H6" | "Span" | "Title") {
                    bail!("Only paragraphs and headings can be changed into each other.");
                }
                d.get_dictionary_mut(e.id)?.set("S", kind);
                Ok(())
            })
        })
    }

    /// The pictures of a page with their descriptions.
    pub fn figures(&mut self, page: usize) -> Result<Vec<TagFigure>> {
        let d = self.parsed()?;
        let all = elements(&d);
        let shown = self.shown(page)?;
        let (w, h) = self.geo(page)?.size();
        let sheet = Rect { x: 0.0, y: 0.0, w, h };
        let mut out: Vec<TagFigure> = vec![];
        for (i, e) in all.iter().enumerate().filter(|(_, e)| e.kind == "Figure") {
            // What is inside of the picture's element belongs to it, too.
            let inside = |mut j: usize| loop {
                if j == i {
                    break true;
                }
                match all[j].up {
                    Some(u) => j = u,
                    None => break false,
                }
            };
            let marks: Vec<i64> = (i..all.len()).filter(|&j| inside(j)).flat_map(|j| &all[j].marks).filter(|m| m.0 == page).map(|m| m.1).collect();
            if let Some(rect) = marks.iter().filter_map(|m| shown.marks.get(m)).map(|m| m.0).reduce(Rect::union) {
                out.push(TagFigure { page, rect: rect.meet(sheet), alt: e.alt.clone(), id: Some(e.id.0), picture: None });
            }
        }
        // Without a structure the marks of a page mean nothing.
        let bare = all.is_empty();
        for (k, rect, mark, off) in shown.pictures {
            if (bare || !off && mark.is_none()) && k != usize::MAX && rect.w > 8.0 && rect.h > 8.0 {
                out.push(TagFigure { page, rect: rect.meet(sheet), alt: String::new(), id: None, picture: Some(k) });
            }
        }
        Ok(out)
    }
    /// Describes a picture. One that is not part of the structure yet is put at the end of its page.
    pub fn describe(&mut self, page: usize, id: Option<u32>, picture: Option<usize>, alt: &str) -> Result<()> {
        let alt = alt.trim().to_owned();
        self.change("Describe picture", MODIFY, |doc| {
            doc.surgery(|d| {
                if let Some(id) = id {
                    let e = elements(d).into_iter().find(|e| e.id.0 == id).context("This picture is no longer there.")?;
                    let x = d.get_dictionary_mut(e.id)?;
                    if alt.is_empty() { drop(x.remove(b"Alt")) } else { x.set("Alt", text_string(&alt)) }
                    return Ok(());
                }
                let k = picture.context("This picture is no longer there.")?;
                let root = d.catalog()?.get(b"StructTreeRoot").and_then(Object::as_reference).context("Tag this document first.")?;
                let p = d.page_iter().nth(page).context("That page is not there.")?;
                let all = elements(d);
                let free = all.iter().flat_map(|e| &e.marks).filter(|m| m.0 == page).map(|m| m.1 + 1).max().unwrap_or(0);
                let want = Wanted { texts: HashMap::new(), forms: HashMap::new(), images: [(k, (0, 0, 0))].into(), whole: false };
                let got = mark_page(d, p, &want, free, &|_| "Figure".into())?;
                let &(n, _) = got.first().context("This picture is drawn in a way that cannot be tagged.")?;
                let near = units(&all).into_iter().filter(|(_, parts)| parts.iter().any(|&i| all[i].marks.iter().any(|m| m.0 == page))).last().map(|(u, _)| (all[u].id, all[u].up.map_or(root, |u| all[u].id)));
                let up = near.map(|n| n.1).or(all.first().map(|e| e.id)).unwrap_or(root);
                let mut x = dictionary! { "Type" => "StructElem", "S" => "Figure", "P" => up, "Pg" => p, "K" => n };
                if !alt.is_empty() {
                    x.set("Alt", text_string(&alt));
                }
                let e = d.add_object(x);
                let mut list = kids(d.get_dictionary(up)?);
                let at = near.and_then(|(i, _)| list.iter().position(|o| o.as_reference().is_ok_and(|r| r == i))).map_or(list.len(), |i| i + 1);
                list.insert(at, e.into());
                d.get_dictionary_mut(up)?.set("K", list);
                enter(d, root, p, &[(n, e)])
            })
        })
    }
    /// Says that a picture is only a decoration, so that it is not read out.
    pub fn decorate(&mut self, page: usize, id: Option<u32>, picture: Option<usize>) -> Result<()> {
        self.change("Mark as decoration", MODIFY, |doc| {
            doc.surgery(|d| {
                let p = d.page_iter().nth(page).context("That page is not there.")?;
                let Some(id) = id else {
                    let k = picture.context("This picture is no longer there.")?;
                    let want = Wanted { texts: HashMap::new(), forms: HashMap::new(), images: [(k, DECOR)].into(), whole: false };
                    mark_page(d, p, &want, 0, &|_| String::new())?;
                    return Ok(());
                };
                let all = elements(d);
                let i = all.iter().position(|e| e.id.0 == id).context("This picture is no longer there.")?;
                if all.iter().any(|e| e.up == Some(i)) || !all[i].annots.is_empty() || all[i].marks.iter().any(|m| m.0 != page) {
                    bail!("This picture has other parts in it, so it cannot be left out.");
                }
                let gone: HashSet<i64> = all[i].marks.iter().map(|m| m.1).collect();
                let s = page_bytes(d, p);
                let props = sub(d, &resources(d, p), b"Properties");
                let mut out = vec![];
                let (mut from, mut hit) = (0, 0);
                for op in scan(&s).iter().filter(|o| o.name == b"BDC") {
                    if mark_number(d, &props, &s, op).is_some_and(|n| gone.contains(&n)) {
                        out.extend(&s[from..op.all.start]);
                        out.extend(b"/Artifact BMC");
                        from = op.all.end;
                        hit += 1;
                    }
                }
                if hit < gone.len() {
                    bail!("This picture is drawn in a way that cannot be changed.");
                }
                out.extend(&s[from..]);
                set_content(d, p, out)?;
                let up = match all[i].up {
                    Some(u) => all[u].id,
                    None => d.catalog()?.get(b"StructTreeRoot")?.as_reference()?,
                };
                let mut k = kids(d.get_dictionary(up)?);
                k.retain(|o| o.as_reference().ok() != Some(all[i].id));
                d.get_dictionary_mut(up)?.set("K", k);
                crate::file::purge(d, &[all[i].id].into());
                Ok(())
            })
        })
    }
}
fn set_content(d: &mut Document, page: ObjectId, data: Vec<u8>) -> Result<()> {
    let mut s = Stream::new(Dictionary::new(), data);
    let _ = s.compress();
    let c = d.add_object(s);
    d.get_dictionary_mut(page)?.set("Contents", c);
    Ok(())
}

/// Notes in the structure's index which element a page's marks belong to.
fn enter(d: &mut Document, root: ObjectId, page: ObjectId, marks: &[(i64, ObjectId)]) -> Result<()> {
    let mut all = index(d, root);
    let next = all.keys().max().map_or(0, |k| k + 1).max(d.get_dictionary(root)?.get(b"ParentTreeNextKey").and_then(Object::as_i64).unwrap_or(0));
    let key = match d.get_dictionary(page)?.get(b"StructParents").and_then(Object::as_i64) {
        Ok(k) => k,
        Err(_) => {
            d.get_dictionary_mut(page)?.set("StructParents", next);
            next
        }
    };
    let mut row = all.get(&key).and_then(|o| d.dereference(o).ok()?.1.as_array().ok().cloned()).unwrap_or_default();
    for (n, e) in marks {
        let n = usize::try_from(*n)?;
        if row.len() <= n {
            row.resize(n + 1, Object::Null);
        }
        row[n] = (*e).into();
    }
    all.insert(key, row.into());
    set_index(d, root, all, next + 1)
}
fn index(d: &Document, root: ObjectId) -> BTreeMap<i64, Object> {
    fn go(d: &Document, x: &Dictionary, out: &mut BTreeMap<i64, Object>, depth: usize) {
        for c in list(d, x, "Nums").chunks(2).filter(|c| c.len() == 2) {
            if let Ok(k) = c[0].as_i64() {
                out.insert(k, c[1].clone());
            }
        }
        if depth < 32 {
            list(d, x, "Kids").iter().filter_map(|k| d.dereference(k).ok()?.1.as_dict().ok()).for_each(|k| go(d, k, out, depth + 1));
        }
    }
    let mut out = BTreeMap::new();
    if let Some(x) = d.get_dictionary(root).ok().and_then(|r| dict(d, r, "ParentTree")) {
        go(d, x, &mut out, 0);
    }
    out
}
fn set_index(d: &mut Document, root: ObjectId, all: BTreeMap<i64, Object>, next: i64) -> Result<()> {
    let next = next.max(all.keys().max().map_or(0, |k| k + 1));
    let nums: Vec<Object> = all.into_iter().flat_map(|(k, v)| [k.into(), v]).collect();
    let t = d.add_object(dictionary! { "Nums" => nums });
    let r = d.get_dictionary_mut(root)?;
    r.set("ParentTree", t);
    r.set("ParentTreeNextKey", next);
    Ok(())
}

// ---- Marking content

/// Which part of the page something belongs to: part, row, cell.
type Key = (usize, usize, usize);
const DECOR: Key = (usize::MAX, 0, 0);
struct Wanted {
    /// By their number among those of the page itself.
    texts: HashMap<usize, Key>,
    forms: HashMap<usize, Key>,
    images: HashMap<usize, Key>,
    /// Marks everything else as decoration, and takes out marks that lead nowhere.
    whole: bool,
}

/// Puts marks around the content of a page. Returns their numbers with the parts they belong to, in the order they are drawn.
fn mark_page(d: &mut Document, page: ObjectId, want: &Wanted, first: i64, tag: &dyn Fn(Key) -> String) -> Result<Vec<(i64, Key)>> {
    let s = page_bytes(d, page);
    let res = resources(d, page);
    let (props, fonts, x) = (sub(d, &res, b"Properties"), sub(d, &res, b"Font"), sub(d, &res, b"XObject"));
    let ops = scan(&s);
    enum Label {
        Keep,
        Gone,
        Decor,
    }
    let mut labels = vec![];
    // Open marks that carry a hidden text, and how many things were drawn before them.
    let mut spans: Vec<Option<(usize, usize)>> = vec![];
    // What to write instead of an operator.
    let mut swap: HashMap<usize, Vec<u8>> = HashMap::new();
    // First and last operator of each thing that is drawn.
    let mut things: Vec<(usize, usize, Option<Key>)> = vec![];
    let (mut texts, mut forms, mut images) = (0, 0, 0);
    let (mut font, mut fstack) = (true, vec![]);
    let mut path: Option<usize> = None;
    for (i, op) in ops.iter().enumerate() {
        let decor = labels.iter().any(|l| matches!(l, Label::Decor));
        let mut thing = |from: usize, key: Option<&Key>| {
            if !decor && (key.is_some() || want.whole) {
                things.push((from, i, Some(key.copied().unwrap_or(DECOR))));
            }
        };
        match op.name.as_slice() {
            b"BMC" | b"BDC" => {
                spans.push((op.name == b"BDC" && hides_text(d, &props, &s, op)).then_some((i, things.len())));
                let number = if op.name == b"BDC" { mark_number(d, &props, &s, op) } else { None };
                let name = op.args.first().map(|a| &s[a.clone()]).unwrap_or_default();
                if want.whole && number.is_some() {
                    // A mark from a structure that is gone. Hidden text in it is kept.
                    let t = &s[op.args.last().unwrap().clone()];
                    if t[0] == b'<' && hides_text(d, &props, &s, op) {
                        let at = t.windows(5).position(|w| w == b"/MCID").unwrap();
                        let mut end = at + 5;
                        while end < t.len() && (t[end].is_ascii_whitespace() || t[end].is_ascii_digit()) {
                            end += 1;
                        }
                        swap.insert(i, [b"/Span ", &t[..at], b" ", &t[end..], b" BDC"].concat());
                        labels.push(Label::Keep);
                    } else {
                        swap.insert(i, vec![]);
                        labels.push(Label::Gone);
                    }
                } else {
                    labels.push(if name == b"/Artifact" { Label::Decor } else { Label::Keep });
                }
            }
            b"EMC" => {
                if let Some(Label::Gone) = labels.pop() {
                    swap.insert(i, vec![]);
                }
                // PDFium and other programs look for the hidden text in the innermost mark, so the new mark goes around it.
                if let Some((from, n)) = spans.pop().flatten() {
                    let mut keys = things[n..].iter().filter_map(|t| t.2);
                    if let Some(key) = keys.next().filter(|k| keys.all(|x| x == *k)) {
                        things.truncate(n);
                        things.push((from, i, Some(key)));
                    }
                }
            }
            b"q" => fstack.push(font),
            b"Q" => font = fstack.pop().unwrap_or(font),
            b"Tf" => font = op.args.first().is_some_and(|a| fonts.has(&s[a.start + 1..a.end])),
            b"Tj" | b"TJ" | b"'" | b"\"" => {
                if op.args.is_empty() || !leading(&s, op).1 || !font {
                    continue;
                }
                let key = want.texts.get(&texts);
                texts += 1;
                // Text that PDFium does not report is drawn twice to look bold, or empty. It joins what is around it.
                if key.is_some() || want.whole {
                    if !decor {
                        things.push((i, i, key.copied()));
                    }
                }
            }
            b"Do" => {
                let Some(a) = op.args.last() else { continue };
                let Some(Object::Stream(o)) = x.get(&s[a.start + 1..a.end]).ok().and_then(|t| d.dereference(t).ok()).map(|t| t.1) else { continue };
                let form = o.dict.get(b"Subtype").and_then(Object::as_name).is_ok_and(|n| n == b"Form");
                let (n, map) = if form { (&mut forms, &want.forms) } else { (&mut images, &want.images) };
                let key = map.get(n);
                *n += 1;
                thing(i, key);
            }
            b"ID" => {
                let key = want.images.get(&images);
                images += 1;
                thing(i.saturating_sub(1), key);
            }
            b"sh" => thing(i, None),
            b"m" | b"re" => {
                path.get_or_insert(i);
            }
            b"S" | b"s" | b"f" | b"F" | b"f*" | b"B" | b"B*" | b"b" | b"b*" | b"n" => {
                if let Some(from) = path.take().filter(|_| op.name != b"n") {
                    thing(from, None);
                }
            }
            _ => {}
        }
    }
    // Neighbours that belong together share one mark, if nothing between them would be torn apart.
    let mut groups: Vec<(usize, usize, Option<Key>)> = vec![];
    for (a, b, key) in things {
        if let Some(g) = groups.last_mut().filter(|g| g.2 == key || key.is_none() || g.2.is_none()) {
            let mut depth = 0;
            let fine = ops[g.1 + 1..a].iter().all(|o| match o.name.as_slice() {
                b"BT" | b"ET" | b"BMC" | b"BDC" | b"EMC" | b"Do" => false,
                b"q" => { depth += 1; true }
                b"Q" => { depth -= 1; depth >= 0 }
                _ => true,
            });
            if fine && depth == 0 {
                (g.1, g.2) = (b, g.2.or(key));
                continue;
            }
        }
        groups.push((a, b, key));
    }
    let mut starts: HashMap<usize, Vec<u8>> = HashMap::new();
    let mut ends = HashSet::new();
    let mut out = vec![];
    for (a, b, key) in groups {
        let key = key.unwrap_or(DECOR);
        if key == DECOR {
            starts.insert(a, b"/Artifact BMC\n".to_vec());
        } else {
            let n = first + out.len() as i64;
            starts.insert(a, format!("/{} <</MCID {n}>> BDC\n", tag(key)).into_bytes());
            out.push((n, key));
        }
        ends.insert(b);
    }
    let mut new = Vec::with_capacity(s.len() + 64);
    let mut from = 0;
    for (i, op) in ops.iter().enumerate() {
        if let Some(t) = starts.get(&i) {
            new.extend(&s[from..op.all.start]);
            new.extend(t);
            from = op.all.start;
        }
        if let Some(t) = swap.get(&i) {
            new.extend(&s[from..op.all.start]);
            new.extend(t);
            from = op.all.end;
        }
        if ends.contains(&i) {
            new.extend(&s[from..op.all.end]);
            new.extend(b"\nEMC");
            from = op.all.end;
        }
    }
    new.extend(&s[from..]);
    set_content(d, page, new)?;
    Ok(out)
}

// ---- Making a structure

/// Something on the page that is read as one thing.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Part {
    /// text, item, table or picture
    kind: String,
    rect: Rect,
    size: f32,
    bold: bool,
    text: String,
    lines: usize,
    /// Numbers of the text operators, in reading order. For a table by row and cell.
    texts: Vec<usize>,
    rows: Vec<Vec<Vec<usize>>>,
    form: Option<usize>,
    image: Option<usize>,
}
/// How a page would be tagged.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct PagePlan {
    page: usize,
    height: f32,
    parts: Vec<Part>,
    /// Text inside of a drawing that can only be tagged as one piece.
    lumps: usize,
}
#[derive(Serialize, Default, Debug)]
pub struct Tagged {
    pub headings: usize,
    pub paragraphs: usize,
    pub lists: usize,
    pub tables: usize,
    pub pictures: usize,
    /// Lines at the top or bottom that repeat on every page, and are not read out.
    pub repeated: usize,
    pub lumps: usize,
}

/// Does a line start with the sign or number of a list?
fn listed(t: &str) -> bool {
    let t = t.trim_start();
    let mut c = t.chars();
    match c.next() {
        Some('•' | '◦' | '▪' | '‣' | '·' | '●' | '○' | '■' | '–' | '\u{f0b7}' | '\u{f0a7}') => true,
        Some('-' | '*') => t[1..].starts_with(' '),
        Some(_) => {
            let n: String = t.chars().take_while(|c| c.is_alphanumeric()).collect();
            let rest = &t[n.len()..];
            let number = n.len() <= 3 && n.chars().all(|c| c.is_ascii_digit()) || n.len() == 1 && n.chars().all(|c| c.is_ascii_lowercase());
            !n.is_empty() && number && (rest.starts_with(". ") || rest.starts_with(") ") || matches!(rest, "." | ")"))
        }
        None => false,
    }
}

/// The order in which boxes on a page are read: columns one after the other, everything else from the top down.
fn in_order(r: &[Rect], picture: &[bool], of: Vec<usize>) -> Vec<usize> {
    if of.len() < 2 {
        return of;
    }
    let (top, low) = (|i: &usize| r[*i].y, |i: &usize| r[*i].y + r[*i].h);
    // Places where nothing crosses from above to below, among things sorted from the top.
    let level = |s: &[usize]| -> Vec<usize> {
        let mut end = low(&s[0]);
        (1..s.len()).filter(|&k| { let cut = top(&s[k]) >= end - 2.0; end = end.max(low(&s[k])); cut }).collect()
    };
    let down = |of: &[usize]| { let mut s = of.to_vec(); s.sort_by(|a, b| top(a).total_cmp(&top(b)).then(r[*a].x.total_cmp(&r[*b].x))); s };
    let gutter = |of: &[usize]| -> Option<(Vec<usize>, Vec<usize>)> {
        let mut s = of.to_vec();
        s.sort_by(|a, b| r[*a].x.total_cmp(&r[*b].x));
        let mut end = r[s[0]].x + r[s[0]].w;
        for k in 1..s.len() {
            if r[s[k]].x >= end + 6.0 {
                let (a, b) = (s[..k].to_vec(), s[k..].to_vec());
                let span = |v: &[usize]| (v.iter().map(top).fold(f32::MAX, f32::min), v.iter().map(low).fold(f32::MIN, f32::max));
                let (p, q) = (span(&a), span(&b));
                // Pairs that stand side by side, like a label and its value, are read line by line.
                let level_with = |i: &usize, j: &usize| low(i).min(low(j)) - top(i).max(top(j)) > 0.6 * r[*i].h.max(r[*j].h);
                let pairs = a.iter().filter(|i| b.iter().any(|j| level_with(i, j))).count();
                // One row alone is no column, like the last tick boxes of a line of them.
                let one = |v: &[usize], o: &[usize]| v.iter().all(|i| level_with(i, &v[0]) && o.iter().any(|j| level_with(i, j)));
                // Pictures beside the text are not a column of their own. They are read where they stand.
                let beside = (a.iter().all(|i| picture[*i]) || b.iter().all(|i| picture[*i])) && !level(&down(of)).is_empty();
                if p.0 < q.1 && q.0 < p.1 && !beside && !one(&a, &b) && !one(&b, &a) && !(pairs == a.len() && a.len() == b.len()) {
                    return Some((a, b));
                }
            }
            end = end.max(r[s[k]].x + r[s[k]].w);
        }
        None
    };
    if let Some((a, b)) = gutter(&of) {
        return in_order(r, picture, a).into_iter().chain(in_order(r, picture, b)).collect();
    }
    let mut s = down(&of);
    let cuts = level(&s);
    // The biggest part at the top that has columns, or else the first thing.
    match cuts.iter().rev().copied().find(|&k| k > 1 && gutter(&s[..k]).is_some()).or(cuts.first().copied()) {
        Some(k) => {
            let rest = s.split_off(k);
            in_order(r, picture, s).into_iter().chain(in_order(r, picture, rest)).collect()
        }
        None => crate::design::by_rows(&s.iter().map(|&i| (i, r[i])).collect::<Vec<_>>()),
    }
}

impl Doc {
    pub fn is_tagged(&mut self) -> Result<bool> {
        Ok(!elements(&self.parsed()?).is_empty())
    }
    /// Looks at a page and says how it would be tagged. Nothing is changed.
    pub fn tag_plan(&mut self, page: usize) -> Result<PagePlan> {
        let geo = self.geo(page)?;
        let (w, h) = geo.size();
        let pieces = self.page_text(page)?.pieces();
        let (at, _) = self.addresses(page)?;
        let view = |p: &crate::text::TextRun| geo.view_rect(p.rect.0, p.rect.1, p.rect.2, p.rect.3);
        let numbers = |p: &crate::text::TextRun| -> Vec<usize> { p.mates.iter().chain([&p.h]).filter_map(|h| at.get(h)).filter(|a| a.0.is_empty()).map(|a| a.1).collect() };
        let mut parts: Vec<Part> = vec![];
        let new = |kind: &str, rect: Rect| Part { kind: kind.into(), rect, size: 0.0, bold: false, text: String::new(), lines: 0, texts: vec![], rows: vec![], form: None, image: None };

        // ---- Tables with lines
        let mut taken: HashSet<usize> = HashSet::new();
        let own: Vec<usize> = (0..pieces.len()).filter(|&i| at.get(&pieces[i].h).is_some_and(|a| a.0.is_empty())).collect();
        for t in tables(self.page_look(page)?.cells()) {
            let area = t.iter().flatten().copied().reduce(Rect::union).unwrap();
            let mid = |i: usize| { let r = view(&pieces[i]); (r.x + r.w / 2.0, r.y + r.h / 2.0) };
            let inside = |a: &Rect, i: usize| { let (x, y) = mid(i); x > a.x && x < a.x + a.w && y > a.y && y < a.y + a.h };
            let texts: Vec<usize> = own.iter().copied().filter(|i| inside(&area, *i)).collect();
            let mut rows = vec![];
            let mut placed = 0;
            let mut filled = 0;
            for row in &t {
                let mut cells = vec![];
                for c in row {
                    let here: Vec<usize> = texts.iter().copied().filter(|&i| { let r = view(&pieces[i]); inside(c, i) && r.x > c.x - 3.0 && r.x + r.w < c.x + c.w + 3.0 }).collect();
                    placed += here.len();
                    filled += !here.is_empty() as usize;
                    cells.push(here);
                }
                rows.push(cells);
            }
            // Text that runs over the lines means that this is not a table, but only looks like one.
            if placed != texts.len() || filled * 2 < t.len() * t[0].len() {
                continue;
            }
            taken.extend(&texts);
            let mut p = new("table", area);
            p.rows = rows.into_iter().map(|r| r.into_iter().map(|c| c.into_iter().flat_map(|i| numbers(&pieces[i])).collect()).collect()).collect();
            parts.push(p);
        }
        // ---- Paragraphs and lists
        type Line = ((usize, usize), Vec<usize>, Rect, String);
        let mut rows: Vec<Line> = vec![];
        for &i in own.iter().filter(|i| !taken.contains(i)) {
            let p = &pieces[i];
            match rows.last_mut() {
                Some(r) if r.0 == (p.block, p.line) => {
                    r.1.push(i);
                    r.2 = r.2.union(view(p));
                    r.3 += &p.text;
                }
                _ => rows.push(((p.block, p.line), vec![i], view(p), p.text.clone())),
            }
        }
        // The sign of a list item often stands alone, left of its text. Some programs draw it twice.
        let sign = |r: &Line| r.3.trim().chars().count() <= 4 && listed(r.3.trim());
        let (mut signs, mut rows): (Vec<Line>, Vec<Line>) = rows.into_iter().partition(sign);
        signs.sort_by(|a, b| b.2.x.total_cmp(&a.2.x));
        let mut marked: HashSet<(usize, usize)> = HashSet::new();
        for s in signs {
            let mid = s.2.y + s.2.h / 2.0;
            let to = rows.iter_mut().filter(|r| mid > r.2.y && mid < r.2.y + r.2.h && r.2.x > s.2.x - 1.0 && r.2.x - s.2.x - s.2.w < 60.0).min_by(|a, b| a.2.x.total_cmp(&b.2.x));
            match to {
                Some(r) => {
                    marked.insert(r.0);
                    r.1.splice(0..0, s.1);
                    r.2 = r.2.union(s.2);
                }
                None => rows.push(s),
            }
        }
        let mut last = None;
        for (line, of, rect, whole) in rows {
            let item = marked.contains(&line) || listed(&whole);
            if last != Some(line.0) || item {
                parts.push(new(if item { "item" } else { "text" }, rect));
            }
            last = Some(line.0);
            let part = parts.last_mut().unwrap();
            part.lines += 1;
            if !part.text.is_empty() && !part.text.ends_with(' ') {
                part.text.push(' ');
            }
            part.bold = of.iter().all(|&i| pieces[i].bold) && (part.texts.is_empty() || part.bold);
            part.rect = part.rect.union(rect);
            part.text += &whole;
            for i in of {
                part.size = part.size.max(pieces[i].size);
                part.texts.extend(numbers(&pieces[i]));
            }
        }
        // ---- Pictures, and drawings with text in them
        let shown = self.shown(page)?;
        let page_has_text = !own.is_empty();
        for (k, r, _, _) in shown.pictures.iter().filter(|p| p.0 != usize::MAX) {
            // Specks are part of a drawing, and a scan behind recognised text is only its look.
            if r.w > 8.0 && r.h > 8.0 && !(page_has_text && r.w * r.h > 0.8 * w * h) {
                let mut p = new("picture", *r);
                p.image = Some(*k);
                parts.push(p);
            }
        }
        let mut lumps = 0;
        let mut forms: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (i, p) in pieces.iter().enumerate() {
            if let Some(&k) = at.get(&p.h).and_then(|a| a.0.first()) {
                forms.entry(k).or_default().push(i);
            }
        }
        for (k, of) in forms {
            let mut p = new("text", of.iter().map(|&i| view(&pieces[i])).reduce(Rect::union).unwrap());
            p.form = Some(k);
            p.text = of.iter().map(|&i| pieces[i].text.as_str()).collect();
            p.size = of.iter().map(|&i| pieces[i].size).fold(0.0, f32::max);
            p.lines = of.iter().map(|&i| (pieces[i].block, pieces[i].line)).collect::<HashSet<_>>().len();
            lumps += (of.iter().map(|&i| pieces[i].block).collect::<HashSet<_>>().len() > 1) as usize;
            parts.push(p);
        }
        parts.retain(|p| p.image.is_some() || p.kind == "table" || !p.text.trim().is_empty());
        let order = in_order(&parts.iter().map(|p| p.rect).collect::<Vec<_>>(), &parts.iter().map(|p| p.image.is_some()).collect::<Vec<_>>(), (0..parts.len()).collect());
        Ok(PagePlan { page, height: h, parts: order.into_iter().map(|i| parts[i].clone()).collect(), lumps })
    }

    /// Tags the document by these plans, one for each page.
    pub fn tag_document(&mut self, plans: &[PagePlan], lang: &str) -> Result<Tagged> {
        if plans.iter().map(|p| p.page).ne(0..self.page_count()) {
            bail!("The document has changed in the meantime. Please try again.");
        }
        if self.is_tagged()? {
            bail!("This document already has tags.");
        }
        let geos = self.geos(0..plans.len())?;
        let mut plans = plans.to_vec();
        let mut sum = Tagged { lumps: plans.iter().map(|p| p.lumps).sum(), ..Tagged::default() };
        // The same line in the same place on most pages is a header or footer. A header is read once, where it comes first:
        // it can be the title.
        let sign = |p: &PagePlan, x: &Part| (x.text.chars().map(|c| if c.is_ascii_digit() { '#' } else { c }).collect::<String>().replace("##", "#"), (x.rect.y / 4.0).round() as i32, x.rect.y + x.rect.h < 0.12 * p.height || x.rect.y > 0.88 * p.height);
        let mut often: HashMap<(String, i32, bool), HashSet<usize>> = HashMap::new();
        for p in &plans {
            for x in p.parts.iter().filter(|x| x.kind == "text") {
                often.entry(sign(p, x)).or_default().insert(p.page);
            }
        }
        let need = (plans.len() / 2).max(2);
        for p in &mut plans {
            let same: Vec<bool> = p.parts.iter().map(|x| { let s = sign(p, x); x.kind == "text" && s.2 && often[&s].len() >= need && (x.rect.y > 0.5 * p.height || often[&s].iter().any(|q| *q < p.page)) }).collect();
            sum.repeated += same.iter().filter(|s| **s).count();
            let mut i = 0;
            p.parts.retain(|_| { i += 1; !same[i - 1] });
        }
        let kinds = headings(&plans);
        self.change("Tag document", MODIFY, |doc| {
            doc.surgery(|d| {
                let pages: Vec<ObjectId> = d.page_iter().collect();
                let root = d.new_object_id();
                let top = d.new_object_id();
                let mut under: Vec<Object> = vec![];
                let mut index: BTreeMap<i64, Object> = BTreeMap::new();
                let mut later: Vec<(ObjectId, ObjectId)> = vec![];
                for (plan, kinds) in plans.iter().zip(&kinds) {
                    let page = pages[plan.page];
                    let mut want = Wanted { texts: HashMap::new(), forms: HashMap::new(), images: HashMap::new(), whole: true };
                    for (i, p) in plan.parts.iter().enumerate() {
                        want.texts.extend(p.texts.iter().map(|t| (*t, (i, 0, 0))));
                        for (r, row) in p.rows.iter().enumerate() {
                            row.iter().enumerate().for_each(|(c, cell)| want.texts.extend(cell.iter().map(|t| (*t, (i, r, c)))));
                        }
                        want.forms.extend(p.form.map(|f| (f, (i, 0, 0))));
                        want.images.extend(p.image.map(|f| (f, (i, 0, 0))));
                    }
                    let tag = |k: Key| match plan.parts[k.0].kind.as_str() {
                        "table" => if k.1 == 0 { "TH" } else { "TD" },
                        "item" => "LBody",
                        "picture" => "Figure",
                        _ => &kinds[k.0],
                    }.to_owned();
                    let marks = mark_page(d, page, &want, 0, &tag)?;
                    let mut row: Vec<Object> = vec![Object::Null; marks.len()];
                    let mut make = |d: &mut Document, s: &str, up: ObjectId, key: Option<Key>| {
                        let k: Vec<Object> = marks.iter().filter(|m| Some(m.1) == key).map(|m| m.0.into()).collect();
                        let e = d.add_object(dictionary! { "Type" => "StructElem", "S" => s, "P" => up, "Pg" => page, "K" => k });
                        marks.iter().filter(|m| Some(m.1) == key).for_each(|m| row[m.0 as usize] = e.into());
                        e
                    };
                    let add = |d: &mut Document, up: ObjectId, e: ObjectId| -> Result<()> {
                        let mut k = kids(d.get_dictionary(up)?);
                        k.push(e.into());
                        d.get_dictionary_mut(up)?.set("K", k);
                        Ok(())
                    };
                    let mut list = None;
                    let mut made: Vec<(ObjectId, Rect)> = vec![];
                    let mut placed: HashSet<ObjectId> = HashSet::new();
                    let start = under.len();
                    for (i, p) in plan.parts.iter().enumerate() {
                        if p.kind != "item" {
                            list = None;
                        }
                        let e = match p.kind.as_str() {
                            "item" => {
                                let l = match list {
                                    Some(l) => l,
                                    None => {
                                        let l = make(d, "L", top, None);
                                        under.push(l.into());
                                        sum.lists += 1;
                                        l
                                    }
                                };
                                list = Some(l);
                                let li = make(d, "LI", l, None);
                                add(d, l, li)?;
                                let b = make(d, "LBody", li, Some((i, 0, 0)));
                                add(d, li, b)?;
                                made.push((b, p.rect));
                                continue;
                            }
                            "table" => {
                                let t = make(d, "Table", top, None);
                                for (r, row) in p.rows.iter().enumerate() {
                                    let tr = make(d, "TR", t, None);
                                    add(d, t, tr)?;
                                    for c in 0..row.len() {
                                        let e = make(d, if r == 0 { "TH" } else { "TD" }, tr, Some((i, r, c)));
                                        if r == 0 {
                                            d.get_dictionary_mut(e)?.set("A", dictionary! { "O" => "Table", "Scope" => "Column" });
                                        }
                                        add(d, tr, e)?;
                                    }
                                }
                                sum.tables += 1;
                                t
                            }
                            "picture" => {
                                let e = make(d, "Figure", top, Some((i, 0, 0)));
                                let (l, b, r, t) = geos[&plan.page].page_rect(p.rect);
                                d.get_dictionary_mut(e)?.set("A", dictionary! { "O" => "Layout", "Placement" => "Block", "BBox" => [l, b, r, t].map(|v| Object::Real(v.into())).to_vec() });
                                sum.pictures += 1;
                                e
                            }
                            _ => {
                                if kinds[i] == "P" { sum.paragraphs += 1 } else { sum.headings += 1 }
                                make(d, &kinds[i], top, Some((i, 0, 0)))
                            }
                        };
                        under.push(e.into());
                        made.push((e, p.rect));
                    }
                    // Links belong to the text they lie on. Fields come after what is above them.
                    let geo = &geos[&plan.page];
                    for a in refs(d, d.get_dictionary(page)?, "Annots") {
                        let Ok(x) = d.get_dictionary(a) else { continue };
                        let Some([l, b, r, t]) = fields::rect(d, x) else { continue };
                        let at = geo.view_rect(l, b, r, t);
                        let kind = match name(d, x, "Subtype").as_str() {
                            "Link" => "Link",
                            "Widget" if fields::int(d, x, "F") & 2 == 0 => "Form",
                            _ => continue,
                        };
                        let mid = (at.x + at.w / 2.0, at.y + at.h / 2.0);
                        let on = made.iter().rev().find(|m| kind == "Link" && mid.0 > m.1.x && mid.0 < m.1.x + m.1.w && mid.1 > m.1.y - 2.0 && mid.1 < m.1.y + m.1.h + 2.0).map(|m| m.0);
                        let up = on.unwrap_or(top);
                        let e = make(d, kind, up, None);
                        d.get_dictionary_mut(e)?.set("K", dictionary! { "Type" => "OBJR", "Obj" => a, "Pg" => page });
                        later.push((a, e));
                        if on.is_some() {
                            add(d, up, e)?;
                            continue;
                        }
                        // The nearest text that is not below or right of the field, best in the same row.
                        let far = |m: &Rect| (at.x - m.x - m.w).max(0.0).hypot((at.y - m.y - m.h).max(0.0) * 6.0);
                        let after = made.iter().filter(|m| m.1.y + m.1.h / 2.0 < at.y + at.h && m.1.x < mid.0).min_by(|m, n| far(&m.1).total_cmp(&far(&n.1))).map(|m| m.0);
                        // An item stands inside of its list.
                        let outer = |mut e: ObjectId| loop {
                            match d.get_dictionary(e).ok().and_then(|x| x.get(b"P").ok()?.as_reference().ok()) {
                                Some(p) if p != top => e = p,
                                _ => break e,
                            }
                        };
                        let after = after.map(outer);
                        let mut spot = after.and_then(|a| under.iter().position(|o| o.as_reference().ok() == Some(a))).map_or(start, |i| i + 1);
                        // Fields after the same text keep their order.
                        while under.get(spot).and_then(|o| o.as_reference().ok()).is_some_and(|o| placed.contains(&o)) {
                            spot += 1;
                        }
                        under.insert(spot, e.into());
                        placed.insert(e);
                    }
                    let p = d.get_dictionary_mut(page)?;
                    p.set("StructParents", plan.page as i64);
                    p.set("Tabs", "S");
                    index.insert(plan.page as i64, row.into());
                }
                for (i, (a, e)) in later.into_iter().enumerate() {
                    let k = (pages.len() + i) as i64;
                    d.get_dictionary_mut(a)?.set("StructParent", k);
                    index.insert(k, e.into());
                }
                d.objects.insert(top, dictionary! { "Type" => "StructElem", "S" => "Document", "P" => root, "K" => under }.into());
                d.objects.insert(root, dictionary! { "Type" => "StructTreeRoot", "K" => vec![top.into()] }.into());
                set_index(d, root, index, 0)?;
                let c = d.catalog_mut()?;
                c.set("StructTreeRoot", root);
                c.set("MarkInfo", dictionary! { "Marked" => true });
                if !lang.is_empty() {
                    c.set("Lang", Object::string_literal(lang));
                }
                Ok(())
            })
        })?;
        Ok(sum)
    }
}

/// The tag of every part: paragraphs, and headings by the size of their letters.
fn headings(plans: &[PagePlan]) -> Vec<Vec<String>> {
    let round = |s: f32| (s * 2.0).round() as i32;
    let mut count: BTreeMap<(i32, bool), usize> = BTreeMap::new();
    for p in plans.iter().flat_map(|p| &p.parts).filter(|p| p.kind != "table" && p.kind != "picture") {
        *count.entry((round(p.size), p.bold)).or_default() += p.text.chars().count();
    }
    let body = count.iter().max_by_key(|c| c.1).map(|c| *c.0).unwrap_or((24, false));
    let level = |p: &Part| -> Option<(i32, bool)> {
        let short = p.kind == "text" && p.lines <= 3 && p.text.chars().count() <= 160 && p.text.chars().any(char::is_alphabetic) && p.form.is_none();
        let big = round(p.size) as f32 > 1.14 * body.0 as f32;
        let fat = p.bold && !body.1 && p.lines == 1 && round(p.size) >= body.0 && !p.text.trim_end().ends_with(['.', ',', ';', ':']) && p.text.chars().count() <= 80;
        (short && (big || fat)).then_some((round(p.size), p.bold && !big))
    };
    let mut sizes: Vec<(i32, bool)> = plans.iter().flat_map(|p| &p.parts).filter_map(level).collect::<BTreeSet<_>>().into_iter().collect();
    sizes.sort_by_key(|s| (-s.0, s.1));
    let mut last = 0;
    plans.iter().map(|p| p.parts.iter().map(|x| match level(x) {
        Some(l) => {
            // A level may not be left out on the way down.
            let n = (sizes.iter().position(|s| *s == l).unwrap() + 1).min(last + 1).min(6);
            last = n;
            format!("H{n}")
        }
        None => "P".into(),
    }).collect()).collect()
}

/// Groups boxes that touch into tables with the same number of cells in each row.
fn tables(cells: Vec<Rect>) -> Vec<Vec<Vec<Rect>>> {
    let touch = |a: &Rect, b: &Rect| a.x < b.x + b.w + 2.0 && b.x < a.x + a.w + 2.0 && a.y < b.y + b.h + 2.0 && b.y < a.y + a.h + 2.0;
    let mut left = cells;
    let mut out = vec![];
    while let Some(first) = left.pop() {
        let mut group = vec![first];
        let mut i = 0;
        while i < group.len() {
            let (near, far): (Vec<Rect>, Vec<Rect>) = left.into_iter().partition(|c| touch(c, &group[i]));
            group.extend(near);
            left = far;
            i += 1;
        }
        group.sort_by(|a, b| a.y.total_cmp(&b.y).then(a.x.total_cmp(&b.x)));
        let mut rows: Vec<Vec<Rect>> = vec![];
        for c in group {
            match rows.last_mut() {
                Some(r) if (r[0].y - c.y).abs() < 2.0 => r.push(c),
                _ => rows.push(vec![c]),
            }
        }
        rows.iter_mut().for_each(|r| r.sort_by(|a, b| a.x.total_cmp(&b.x)));
        if rows.len() >= 2 && rows[0].len() >= 2 && rows.iter().all(|r| r.len() == rows[0].len()) {
            out.push(rows);
        }
    }
    out
}

/// Fields of the form that the structure does not mention.
pub(crate) fn untagged_fields(d: &Document) -> usize {
    let known: HashSet<ObjectId> = elements(d).into_iter().flat_map(|e| e.annots).collect();
    fields::nodes(d).iter().filter(|n| !fields::helper(d, n.id)).flat_map(|n| &n.places).filter(|p| !known.contains(&p.id)).count()
}
/// The language that is set for the document.
pub(crate) fn language(d: &Document) -> String {
    d.catalog().ok().and_then(|c| get(d, c, "Lang")).map(fields::text).unwrap_or_default()
}

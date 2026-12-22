//! Page order, rotation, merging and splitting.
use crate::{file::*, objects::Picture, Doc, Engine};
use anyhow::{bail, Result};
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::collections::{HashMap, HashSet};
use std::ffi::c_int;

impl Doc {
    pub(crate) fn check(&self, pages: &[usize]) -> Result<()> {
        if pages.is_empty() || pages.iter().any(|&p| p >= self.page_count()) {
            bail!("Those pages are not in this document.");
        }
        Ok(())
    }
    pub fn rotate_pages(&mut self, pages: &[usize], quarter_turns: i32) -> Result<()> {
        self.check(pages)?;
        self.change("Rotate pages", crate::lock::ASSEMBLE, |d| {
            for &i in pages {
                let h = d.raw.page(i)?;
                unsafe { d.p.FPDFPage_SetRotation(h, (d.p.FPDFPage_GetRotation(h) + quarter_turns).rem_euclid(4)) };
            }
            Ok(())
        })
    }
    pub fn delete_pages(&mut self, pages: &[usize]) -> Result<()> {
        self.check(pages)?;
        let mut v = pages.to_vec();
        v.sort();
        v.dedup();
        if v.len() == self.page_count() {
            bail!("A PDF has to keep at least one page.");
        }
        let n = self.page_count();
        self.change("Delete pages", crate::lock::ASSEMBLE, |d| {
            d.surgery(|f| {
                let all = flat_pages(f, n)?;
                let keep: Vec<ObjectId> = (0..n).filter(|i| v.binary_search(i).is_err()).map(|i| all[i]).collect();
                keep_pages(f, &all, &keep)
            })
        })
    }
    /// Moves pages so that the first of them ends up at index `to`, counted without the moved pages.
    pub fn move_pages(&mut self, pages: &[usize], to: usize) -> Result<()> {
        self.check(pages)?;
        let mut once = HashSet::new();
        let pages: Vec<usize> = pages.iter().copied().filter(|p| once.insert(*p)).collect();
        let to = to.min(self.page_count() - pages.len());
        // Nothing to do, so nothing to undo.
        let mut order: Vec<usize> = (0..self.page_count()).filter(|p| !once.contains(p)).collect();
        order.splice(to..to, pages.iter().copied());
        if order.is_sorted() {
            return Ok(());
        }
        let labels = self.labels_kept()?.map(|l| order.iter().map(|&i| l[i].clone()).collect());
        let asked = self.asked()?.map(|a| order.iter().map(|&i| a[i]).collect());
        self.change("Move pages", crate::lock::ASSEMBLE, |d| {
            d.raw.drop_pages();
            let v: Vec<c_int> = pages.iter().map(|&p| p as c_int).collect();
            if unsafe { d.p.FPDF_MovePages(d.raw.doc, v.as_ptr(), v.len() as _, to as c_int) } == 0 {
                bail!("The pages could not be moved.");
            }
            d.put_labels(labels)?;
            d.put_asked(asked)
        })
    }
    pub fn insert_blank(&mut self, at: usize) -> Result<()> {
        let at = at.min(self.page_count());
        let near = at.saturating_sub(1).min(self.page_count() - 1);
        let (w, h) = self.geo(near)?.size();
        self.change("Insert page", crate::lock::ASSEMBLE, |d| d.new_pages(at, 1, w, h))
    }
    /// Empty pages between the others, which stay what they were for those who number or print them.
    pub(crate) fn new_pages(&mut self, at: usize, count: usize, w: f32, h: f32) -> Result<()> {
        let (mut labels, mut asked) = (self.labels_kept()?, self.asked()?);
        // The numbers of the others are printed on them, so the new ones have none.
        if let Some(l) = &mut labels {
            l.splice(at..at, (0..count).map(|_| crate::labels::Label::none()));
        }
        if let Some(a) = &mut asked {
            a.splice(at..at, vec![false; count]);
        }
        for _ in 0..count {
            self.new_page(at, w, h)?;
        }
        self.put_labels(labels)?;
        self.put_asked(asked)
    }
    pub(crate) fn new_page(&mut self, at: usize, w: f32, h: f32) -> Result<()> {
        self.raw.drop_pages();
        unsafe {
            let p = self.p.FPDFPage_New(self.raw.doc, at as c_int, w as f64, h as f64);
            if p.is_null() {
                bail!("The page could not be added.");
            }
            self.p.FPDFPage_GenerateContent(p);
            self.p.FPDF_ClosePage(p);
        }
        Ok(())
    }
    /// Inserts all pages of another document, with their links, form fields, layers and bookmarks.
    pub fn insert_doc(&mut self, other: &Doc, at: usize) -> Result<usize> {
        let (n, more) = (self.page_count(), other.page_count());
        let at = at.min(n);
        let o = other.parsed()?;
        self.change("Insert PDF", crate::lock::ASSEMBLE, |d| {
            d.surgery(|f| {
                let (mut pages, new) = take_in(f, n, o, more)?;
                pages.splice(at..at, new);
                set_pages(f, &pages)
            })?;
            Ok(more)
        })
    }
    /// A new file with only these pages, in this order.
    pub fn extract(&mut self, pages: &[usize]) -> Result<Vec<u8>> {
        self.check(pages)?;
        let n = self.page_count();
        let mut once = HashSet::new();
        let mut f = self.parsed()?;
        let all = flat_pages(&mut f, n)?;
        let keep: Vec<ObjectId> = pages.iter().filter(|p| once.insert(**p)).map(|&p| all[p]).collect();
        keep_pages(&mut f, &all, &keep)?;
        // What belongs to the whole document does not go along.
        let names = dict(&f, f.catalog()?, "Names").cloned();
        let c = f.catalog_mut()?;
        for k in ["PieceInfo", "OpenAction", "AA", "Perms", "Collection", "AF"] {
            c.remove(k.as_bytes());
        }
        if let Some(mut x) = names {
            x.remove(b"EmbeddedFiles");
            x.remove(b"JavaScript");
            c.set("Names", x);
        }
        f.prune_objects();
        save(&mut f)
    }
    pub fn page_png(&mut self, page: usize, dpi: f32) -> Result<Vec<u8>> {
        let (w, h, px) = self.render(page, dpi / 72.0, None)?;
        let mut out = std::io::Cursor::new(vec![]);
        image::RgbaImage::from_raw(w, h, px).unwrap().write_to(&mut out, image::ImageFormat::Png)?;
        Ok(out.into_inner())
    }
}

/// Removes the pages that are not in `keep`, so that nothing of them stays in the file.
fn keep_pages(f: &mut Document, all: &[ObjectId], keep: &[ObjectId]) -> Result<()> {
    let mut gone: Ids = all.iter().copied().filter(|p| !keep.contains(p)).collect();
    if gone.is_empty() {
        return set_pages(f, keep);
    }
    for p in gone.clone() {
        drop_annots(f, p, &|_| true, &mut gone)?;
    }
    prune_fields(f, &mut gone)?;
    prune_marks(f, &mut gone)?;
    prune_struct(f, &mut gone, &Marks::new(), &HashMap::new())?;
    set_pages(f, keep)?;
    purge(f, &gone);
    crate::articles::mend(f)
}

/// Adds another document. Returns the pages that were there, and those that are new and not in the list of pages yet.
pub(crate) fn take_in(f: &mut Document, n: usize, mut o: Document, more: usize) -> Result<(Vec<ObjectId>, Vec<ObjectId>)> {
    let pages = flat_pages(f, n)?;
    flat_pages(&mut o, more)?;
    // The order of the pages survives the new numbers, but not the numbers themselves.
    o.renumber_objects_with(f.max_id + 1);
    let new = flat_pages(&mut o, more)?;
    crate::labels::carry(f, n, &mut o, &new);
    merge(f, o)?;
    Ok((pages, new))
}

/// Adds everything in `o`, whose numbers must not collide, except for its page tree.
fn merge(f: &mut Document, mut o: Document) -> Result<()> {
    let names = named_places(&o);
    let cat = o.catalog()?.clone();
    // Links by name would look for the name in this document. The structure tree is not taken over.
    let ids: Vec<ObjectId> = o.objects.keys().copied().collect();
    for id in ids {
        let Ok(x) = o.get_object(id).cloned() else { continue };
        let x = match &x {
            Object::Dictionary(x) => x,
            Object::Stream(s) => &s.dict,
            _ => continue,
        };
        let to = (x.has(b"Dest") || x.has(b"A")).then(|| place(&o, x, &names)).flatten();
        let x = match o.objects.get_mut(&id) {
            Some(Object::Dictionary(x)) => x,
            Some(Object::Stream(s)) => &mut s.dict,
            _ => continue,
        };
        x.remove(b"StructParents");
        x.remove(b"StructParent");
        if let Some(to) = to {
            x.remove(b"A");
            x.set("Dest", to);
        }
    }
    f.max_id = f.max_id.max(o.max_id);
    let theirs = o.objects.keys().copied().collect::<Ids>();
    f.objects.extend(o.objects);

    if let Some(new) = dict(f, &cat, "AcroForm").cloned() {
        let mut form = dict(f, f.catalog()?, "AcroForm").cloned().unwrap_or_default();
        let title = |f: &Document, id: &ObjectId| f.get_dictionary(*id).ok().and_then(|x| get(f, x, "T")?.as_str().ok().map(<[u8]>::to_vec)).unwrap_or_default();
        let mut fields = refs(f, &form, "Fields");
        let mut used: HashSet<Vec<u8>> = fields.iter().map(|i| title(f, i)).collect();
        for id in refs(f, &new, "Fields") {
            // Fields with the same name would share one value.
            let old = title(f, &id);
            let mut t = old.clone();
            for n in 2.. {
                if used.insert(t.clone()) {
                    break;
                }
                let end = format!("_{n}");
                t = old.clone();
                t.extend(if old.starts_with(&[0xFE, 0xFF]) { end.bytes().flat_map(|b| [0, b]).collect() } else { end.into_bytes() });
            }
            let da = new.get(b"DA").ok().cloned();
            let x = f.get_dictionary_mut(id)?;
            x.set("T", Object::string_literal(t));
            if let (false, Some(da)) = (x.has(b"DA"), da) {
                x.set("DA", da);
            }
            fields.push(id);
        }
        form.set("Fields", fields.into_iter().map(Object::from).collect::<Vec<_>>());
        // Fonts that the new fields name.
        for (kind, x) in dict(f, &new, "DR").cloned().unwrap_or_default().iter() {
            let kind = String::from_utf8_lossy(kind).into_owned();
            let Ok((_, Object::Dictionary(x))) = f.dereference(x) else { continue };
            let x = x.clone();
            let mine = own(f, own(f, &mut form, "DR"), &kind);
            x.iter().filter(|(k, _)| !mine.has(k)).collect::<Vec<_>>().into_iter().for_each(|(k, v)| mine.set(k.clone(), v.clone()));
        }
        if let (false, Ok(da)) = (form.has(b"DA"), new.get(b"DA")) {
            form.set("DA", da.clone());
        }
        f.catalog_mut()?.set("AcroForm", form);
    }
    if let Some(new) = dict(f, &cat, "OCProperties").cloned() {
        let mut oc = dict(f, f.catalog()?, "OCProperties").cloned().unwrap_or_default();
        let join = |f: &Document, a: &mut Dictionary, b: &Dictionary, k: &str| {
            let v = [list(f, a, k), list(f, b, k)].concat();
            if !v.is_empty() {
                a.set(k, v);
            }
        };
        join(f, &mut oc, &new, "OCGs");
        let (mine, theirs) = (own(f, &mut oc, "D"), dict(f, &new, "D").cloned().unwrap_or_default());
        // Layers that are hidden have to stay hidden.
        let mut off = theirs.clone();
        if name(f, &theirs, "BaseState") == "OFF" {
            let on = refs(f, &theirs, "ON");
            off.set("OFF", refs(f, &new, "OCGs").into_iter().filter(|g| !on.contains(g)).map(Object::from).collect::<Vec<_>>());
        }
        ["OFF", "Order", "AS", "Locked"].iter().for_each(|k| join(f, mine, &off, k));
        if name(f, mine, "BaseState") == "OFF" {
            join(f, mine, &theirs, "ON");
        }
        f.catalog_mut()?.set("OCProperties", oc);
    }
    if let Some(new) = cat.get(b"Outlines").and_then(Object::as_reference).ok().filter(|r| theirs.contains(r)) {
        match f.catalog()?.get(b"Outlines").and_then(Object::as_reference) {
            Ok(mine) => {
                let all = [marks_under(f, f.get_dictionary(mine)?), marks_under(f, f.get_dictionary(new)?)].concat();
                join_marks(f, mine, &all)?;
            }
            _ => f.catalog_mut()?.set("Outlines", new),
        }
    }
    Ok(())
}

impl Engine {
    /// Turns pictures into a PDF, one page each.
    pub fn from_images(&self, files: &[Vec<u8>]) -> Result<Doc> {
        if files.is_empty() {
            bail!("Choose a picture first.");
        }
        let pics = files.iter().map(|f| Picture::read(f)).collect::<Result<Vec<_>>>()?;
        let mut d = self.blank(612.0, 792.0)?;
        for (i, f) in pics.iter().enumerate() {
            if i > 0 {
                d.new_page(i, 612.0, 792.0)?;
            }
            let k = (612.0 / f.w).min(792.0 / f.h);
            d.place(i, f, crate::Rect { x: (612.0 - f.w * k) / 2.0, y: (792.0 - f.h * k) / 2.0, w: f.w * k, h: f.h * k })?;
        }
        d.raw.drop_pages();
        Ok(d)
    }
}

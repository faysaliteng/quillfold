//! Redaction: takes the content out of the file, not only out of sight.
use crate::graphics::{self, overlap, within, Area, Change, Cut, Item};
use crate::surgery::Mat;
use crate::{damage, ffi::*, file, Doc, Engine, Rect};
use anyhow::{bail, Context, Result};
use lopdf::{Dictionary, Document, ObjectId};
use std::cell::RefCell;
use std::collections::HashMap;
use std::ffi::CString;

const REFUSED: &str = "could not be redacted safely, so nothing was changed.";

impl Doc {
    pub fn redact(&mut self, page: usize, areas: &[Rect]) -> Result<()> {
        self.redact_all(&[(page, areas.to_vec())])
    }
    /// Redacts areas of several pages in one step. If one of them fails, nothing changes.
    pub fn redact_all(&mut self, marks: &[(usize, Vec<Rect>)]) -> Result<()> {
        if marks.is_empty() || marks.iter().any(|m| m.1.is_empty()) {
            bail!("Mark an area to redact first.");
        }
        self.change("Redact", crate::lock::MODIFY, |d| {
            for (page, areas) in marks {
                let start = d.bytes()?;
                d.take_out(*page, areas, true).or_else(|e| {
                    // The rest of a text may have been cropped out of sight, and must not appear now.
                    d.reload(start)?;
                    d.take_out(*page, areas, false).map_err(|_| e)
                }).with_context(|| format!("Page {}", page + 1))?;
            }
            Ok(())
        })
    }
    /// `rest`: draw what is left of a text that is partly in an area.
    fn take_out(&mut self, page: usize, areas: &[Rect], rest: bool) -> Result<()> {
        let d = self;
        let geo = d.geo(page)?;
        let before = d.render(page, 1.0, None)?;
        // Whoever takes away a whole page also means what is cropped out of sight.
        let all = |a: &Rect| a.x <= 0.5 && a.y <= 0.5 && a.x + a.w >= before.0 as f32 - 1.0 && a.y + a.h >= before.1 as f32 - 1.0;
        let wide = Rect { x: -20_000.0, y: -20_000.0, w: 40_000.0, h: 40_000.0 };
        let boxes: Vec<Area> = areas.iter().map(|a| geo.page_rect(if all(a) { wide } else { *a })).collect();
        let e = Engine { p: d.p, fonts: d.fonts.clone() };
        let widths = RefCell::new(HashMap::new());
        let standard = |font: &str, code: u8| *widths.borrow_mut().entry((font.to_owned(), code)).or_insert_with(|| e.standard_width(font, code));
        let cut = Cut { boxes: &boxes, standard: &standard, touched: boxes.clone(), marks: Default::default(), moved: Default::default() };

        let pdf = d.bytes()?;
        let mut pictures = d.pictures(page)?;
        let pixels = RefCell::new(vec![]);
        let mut decide = |i: &Item| {
            let o = pictures.iter().position(|(m, _)| same(m, &i.ctm)).map(|k| pictures.remove(k).1);
            if !boxes.iter().any(|r| overlap(i.full, *r)) {
                return Ok(Change::Keep);
            }
            if boxes.iter().any(|r| within(i.seen, *r)) {
                return Ok(Change::Drop);
            }
            let Some(o) = o else { bail!("A picture here {REFUSED}") };
            let (new, more) = d.blanked(page, o, &i.ctm, &boxes)?;
            // Whole pixels turn black, also where they reach out of the area.
            pixels.borrow_mut().extend(boxes.iter().map(|r| graphics::meet(i.full, (r.0 - more.0, r.1 - more.1, r.2 + more.0, r.3 + more.1))));
            Ok(new)
        };
        let mut touched = vec![];
        let new = graphics::edit(&pdf, page, Some(cut), &mut decide, |doc, id, s, cut| {
            let mut cut = cut.context("no areas")?;
            touched.append(&mut cut.touched);
            touched.extend(forget(doc, id, &cut)?);
            let mut s = graphics::enclose(s);
            for r in &boxes {
                s.extend(format!("q 0 g {} {} {} {} re f Q\n", r.0, r.1, r.2 - r.0, r.3 - r.1).bytes());
            }
            Ok(s)
        })?;
        touched.append(&mut pixels.borrow_mut());
        d.reload(new)?;
        d.raw.clean = true;
        // Text in fonts that could not be taken apart.
        for r in &boxes {
            let t = d.page_text(page)?;
            touched.extend(d.cut_text(page, &t, *r, rest)?);
        }
        let touched: Vec<Rect> = touched.iter().map(|a| geo.view_rect(a.0, a.1, a.2, a.3)).collect();
        d.scrub = true;

        // Trust only what a fresh read of the page finds.
        let left = d.page_text(page)?;
        if boxes.iter().any(|r| !left.chars_in((r.0 + 0.5, r.1 + 0.5, r.2 - 0.5, r.3 - 0.5)).is_empty()) {
            bail!("Some text {REFUSED}");
        }
        if damage(&before, &d.render(page, 1.0, None)?, &touched) > 40 {
            bail!("This page {REFUSED}");
        }
        Ok(())
    }

    /// PDFium's pictures in the order they are drawn, with their place on the page.
    pub(crate) fn pictures(&mut self, page: usize) -> Result<Vec<(Mat, FPDF_PAGEOBJECT)>> {
        let h = self.raw.page(page)?;
        let p = self.p;
        let mut out = vec![];
        let mut todo: Vec<_> = unsafe { (0..p.FPDFPage_CountObjects(h)).rev().map(|k| (p.FPDFPage_GetObject(h, k), None)).collect() };
        while let Some((o, outer)) = todo.pop() {
            unsafe {
                let mut m: FS_MATRIX = std::mem::zeroed();
                p.FPDFPageObj_GetMatrix(o, &mut m);
                let m = [m.a, m.b, m.c, m.d, m.e, m.f];
                let m = outer.map_or(m, |q| crate::surgery::mul(m, q));
                match p.FPDFPageObj_GetType(o) as u32 {
                    FPDF_PAGEOBJ_IMAGE => out.push((m, o)),
                    FPDF_PAGEOBJ_FORM => todo.extend((0..p.FPDFFormObj_CountObjects(o)).rev().map(|j| (p.FPDFFormObj_GetObject(o, j as _), Some(m)))),
                    _ => {}
                }
            }
        }
        Ok(out)
    }

    /// The picture with black pixels in the areas, and how far those can reach out. The page has to be loaded again afterwards.
    fn blanked(&self, page: usize, o: FPDF_PAGEOBJECT, ctm: &Mat, boxes: &[Area]) -> Result<(Change, (f32, f32))> {
        let p = self.p;
        let h = *self.raw.pages.get(&page).context("The page is not loaded.")?;
        unsafe {
            let (mut w, mut hh) = (0, 0);
            if p.FPDFImageObj_GetImagePixelSize(o, &mut w, &mut hh) == 0 || w == 0 || hh == 0 || w as u64 * hh as u64 > 200_000_000 {
                bail!("A picture here {REFUSED}");
            }
            // Drawn upright, one point for one pixel, and without the opacity that the page sets again.
            let (mut r, mut g, mut b, mut a) = (0, 0, 0, 0);
            if p.FPDFPageObj_GetFillColor(o, &mut r, &mut g, &mut b, &mut a) != 0 {
                p.FPDFPageObj_SetFillColor(o, r, g, b, 255);
            }
            p.FPDFPageObj_SetMatrix(o, &FS_MATRIX { a: w as f32, b: 0.0, c: 0.0, d: hh as f32, e: 0.0, f: 0.0 });
            let bmp = p.FPDFImageObj_GetRenderedBitmap(self.raw.doc, h, o);
            if bmp.is_null() {
                bail!("A picture here {REFUSED}");
            }
            let (bw, bh, stride) = (p.FPDFBitmap_GetWidth(bmp) as usize, p.FPDFBitmap_GetHeight(bmp) as usize, p.FPDFBitmap_GetStride(bmp) as usize);
            let fmt = p.FPDFBitmap_GetFormat(bmp) as u32;
            let size = match fmt {
                x if x == FPDFBitmap_BGRA || x == FPDFBitmap_BGRx => 4,
                x if x == FPDFBitmap_BGR => 3,
                _ => 0,
            };
            if size == 0 || bw.abs_diff(w as usize) > 1 || bh.abs_diff(hh as usize) > 1 {
                p.FPDFBitmap_Destroy(bmp);
                bail!("A picture here {REFUSED}");
            }
            let src = std::slice::from_raw_parts(p.FPDFBitmap_GetBuffer(bmp) as *const u8, stride * bh);
            // Every pixel that the area touches, and half of one more, as pictures are smoothed when drawn.
            let (ex, ey) = (ctm[0].abs() / bw as f32 + ctm[2].abs() / bh as f32, ctm[1].abs() / bw as f32 + ctm[3].abs() / bh as f32);
            let mut px = Vec::with_capacity(bw * bh * 4);
            for y in 0..bh {
                for x in 0..bw {
                    let (u, v) = ((x as f32 + 0.5) / bw as f32, 1.0 - (y as f32 + 0.5) / bh as f32);
                    let (gx, gy) = (ctm[0] * u + ctm[2] * v + ctm[4], ctm[1] * u + ctm[3] * v + ctm[5]);
                    if boxes.iter().any(|r| gx > r.0 - ex && gx < r.2 + ex && gy > r.1 - ey && gy < r.3 + ey) {
                        px.extend([0, 0, 0, 255]);
                    } else {
                        let c = &src[y * stride + x * size..][..size];
                        px.extend([c[2], c[1], c[0], if fmt == FPDFBitmap_BGRA { c[3] } else { 255 }]);
                    }
                }
            }
            p.FPDFBitmap_Destroy(bmp);
            Ok((Change::Picture(bw as u32, bh as u32, px), (1.5 * ex, 1.5 * ey)))
        }
    }
}

impl Engine {
    /// The width of a letter in one of the 14 fonts that every reader has, in parts of the font size.
    pub(crate) fn standard_width(&self, font: &str, code: u8) -> Option<f32> {
        // Text in these fonts is almost always in the Windows code page, which is Latin-1 but for these.
        const REST: [u32; 32] = [0x20AC, 0, 0x201A, 0x192, 0x201E, 0x2026, 0x2020, 0x2021, 0x2C6, 0x2030, 0x160, 0x2039, 0x152, 0, 0x17D, 0, 0, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014, 0x2DC, 0x2122, 0x161, 0x203A, 0x153, 0, 0x17E, 0x178];
        let c = if (0x80..0xA0).contains(&code) { REST[code as usize - 0x80] } else { code as u32 };
        let name = CString::new(font).ok()?;
        let p = self.p;
        unsafe {
            let d = p.FPDF_CreateNewDocument();
            let f = p.FPDFText_LoadStandardFont(d, name.as_ptr());
            let mut w = 0.0;
            let ok = !f.is_null() && c >= 32 && p.FPDFFont_GetGlyphWidth(f, c, 1.0, &mut w) != 0;
            if !f.is_null() {
                p.FPDFFont_Close(f);
            }
            p.FPDF_CloseDocument(d);
            ok.then_some(w)
        }
    }
}

fn same(a: &Mat, b: &Mat) -> bool {
    a.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.05 + 0.002 * x.abs())
}
/// Removes what a page says about the areas outside of its content: comments, form fields, links and labels.
fn forget(d: &mut Document, page: ObjectId, cut: &Cut) -> Result<Vec<Area>> {
    let place = |k: &Dictionary| -> Option<Area> {
        let q: Vec<f32> = file::list(d, k, "Rect").iter().filter_map(|n| d.dereference(n).ok()?.1.as_float().ok()).collect();
        let q = <[f32; 4]>::try_from(q).ok()?;
        Some((q[0].min(q[2]), q[1].min(q[3]), q[0].max(q[2]), q[1].max(q[3])))
    };
    let annots = file::list(d, d.get_dictionary(page)?, "Annots");
    let all: Vec<Option<Area>> = annots.iter().map(|a| place(d.dereference(a).ok()?.1.as_dict().ok()?)).collect();
    let hit = |k: usize| all[k].is_some_and(|q| cut.boxes.iter().any(|r| overlap(q, *r)));
    let mut gone = file::Ids::new();
    file::drop_annots(d, page, &hit, &mut gone)?;
    file::prune_fields(d, &mut gone)?;
    file::prune_struct(d, &mut gone, &cut.marks, &cut.moved)?;
    file::purge(d, &gone);
    // Small pictures of the page, other programs' own copies of it, and a second copy of all form answers.
    for k in [&b"Thumb"[..], b"PieceInfo", b"Metadata"] {
        d.get_dictionary_mut(page)?.remove(k);
    }
    d.catalog_mut()?.remove(b"PieceInfo");
    if !gone.is_empty() {
        if let Some(mut form) = file::dict(d, d.catalog()?, "AcroForm").cloned() {
            form.remove(b"XFA");
            d.catalog_mut()?.set("AcroForm", form);
        }
    }
    // Answers to a removed comment are gone too.
    Ok((0..all.len()).filter(|&k| hit(k) || annots[k].as_reference().is_ok_and(|r| gone.contains(&r))).filter_map(|k| all[k]).collect())
}

/// Writes the file again with only the objects that are still in use.
pub(crate) fn scrub(pdf: &[u8]) -> Result<Vec<u8>> {
    let mut d = Document::load_mem(pdf).context("The redacted file could not be cleaned, so it was not saved.")?;
    graphics::forget_unused(&mut d);
    d.prune_objects();
    let live: std::collections::HashSet<u32> = d.objects.keys().map(|k| k.0).collect();
    d.reference_table.entries.retain(|id, _| live.contains(id));
    let mut out = vec![];
    d.save_to(&mut out).context("The redacted file could not be written.")?;
    Ok(out)
}

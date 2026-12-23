//! Comments and drawings: highlight, underline, strikeout, notes, ink and shapes.
use crate::{ffi::*, read_wide, wide, Doc, Geo, Rect};
use anyhow::{bail, Context, Result};
use lopdf::Object;
use serde::{Deserialize, Serialize};
use std::ffi::c_int;

#[derive(Serialize, Debug, Clone)]
pub struct AnnotView {
    pub id: usize,
    pub kind: String,
    pub rect: Rect,
    pub color: [u8; 3],
    pub contents: String,
    pub movable: bool,
    /// What exactly it is: callout, cloud, polyline, distance, path, area or replace. Mostly empty.
    /// `part` is one that only belongs to another comment and is not listed by itself.
    pub variant: String,
    pub author: String,
    /// When it was last changed, as written in the file.
    pub date: String,
    /// The comment that this one answers, or belongs to if it is a part.
    pub reply_to: Option<usize>,
    /// What a reviewer decided about the comment that this one answers, such as Accepted.
    pub state: String,
}

#[derive(Deserialize, Debug, Clone)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum NewAnnot {
    Highlight { rects: Vec<Rect>, color: [u8; 3] },
    Underline { rects: Vec<Rect>, color: [u8; 3] },
    Strikeout { rects: Vec<Rect>, color: [u8; 3] },
    Squiggly { rects: Vec<Rect>, color: [u8; 3] },
    Note { x: f32, y: f32, text: String, color: [u8; 3] },
    Square { rect: Rect, color: [u8; 3], width: f32 },
    Circle { rect: Rect, color: [u8; 3], width: f32 },
    /// Also used for lines, arrows and signatures.
    Ink { strokes: Vec<Vec<(f32, f32)>>, color: [u8; 3], width: f32 },
}

/// The flag of comments that stay upright on turned pages. They hang from their top left corner.
/// Viewers treat notes like that even without the flag.
const UPRIGHT: c_int = 16;

/// The place in the file of an upright comment that is displayed at `r`.
fn upright(geo: &Geo, r: Rect) -> (f32, f32, f32, f32) {
    let (x, y) = geo.page(r.x, r.y);
    (x, y - r.h, x + r.w, y)
}

fn name(t: i32) -> Option<&'static str> {
    Some(match t as u32 {
        FPDF_ANNOT_TEXT => "note",
        FPDF_ANNOT_FREETEXT => "freetext",
        FPDF_ANNOT_LINE => "line",
        FPDF_ANNOT_SQUARE => "square",
        FPDF_ANNOT_CIRCLE => "circle",
        FPDF_ANNOT_POLYGON | FPDF_ANNOT_POLYLINE => "polygon",
        FPDF_ANNOT_HIGHLIGHT => "highlight",
        FPDF_ANNOT_UNDERLINE => "underline",
        FPDF_ANNOT_SQUIGGLY => "squiggly",
        FPDF_ANNOT_STRIKEOUT => "strikeout",
        FPDF_ANNOT_STAMP => "stamp",
        FPDF_ANNOT_INK => "ink",
        FPDF_ANNOT_CARET => "caret",
        FPDF_ANNOT_FILEATTACHMENT => "file",
        _ => return None,
    })
}

/// Closes the annotation handle when dropped.
pub(crate) struct A(pub(crate) crate::P, pub(crate) FPDF_ANNOTATION);
impl Drop for A {
    fn drop(&mut self) {
        unsafe { self.0.FPDFPage_CloseAnnot(self.1) }
    }
}

impl A {
    /// How many pieces of text it marks.
    /// What kind it is, as a number of PDFium.
    pub(crate) fn kind(&self) -> u32 {
        unsafe { self.0.FPDFAnnot_GetSubtype(self.1) as u32 }
    }
    pub(crate) fn quads(&self) -> usize {
        unsafe { self.0.FPDFAnnot_CountAttachmentPoints(self.1) }
    }
    /// The area of one of them in the file: left, bottom, right, top.
    pub(crate) fn quad(&self, i: usize) -> Option<(f32, f32, f32, f32)> {
        let mut q = FS_QUADPOINTSF { x1: 0.0, y1: 0.0, x2: 0.0, y2: 0.0, x3: 0.0, y3: 0.0, x4: 0.0, y4: 0.0 };
        if unsafe { self.0.FPDFAnnot_GetAttachmentPoints(self.1, i, &mut q) } == 0 {
            return None;
        }
        let (x, y) = ([q.x1, q.x2, q.x3, q.x4], [q.y1, q.y2, q.y3, q.y4]);
        let (low, high) = (|v: [f32; 4]| v.into_iter().fold(f32::MAX, f32::min), |v: [f32; 4]| v.into_iter().fold(f32::MIN, f32::max));
        Some((low(x), low(y), high(x), high(y)))
    }
    /// PDFium tells the colour only of comments without an appearance, so otherwise it is taken from there.
    unsafe fn color(&self) -> [u8; 3] {
        let (p, a) = (self.0, self.1);
        let (mut r, mut g, mut b, mut o) = (0, 0, 0, 255);
        if p.FPDFAnnot_GetColor(a, FPDFANNOT_COLORTYPE_FPDFANNOT_COLORTYPE_Color, &mut r, &mut g, &mut b, &mut o) != 0 {
            return [r as u8, g as u8, b as u8];
        }
        let ap = read_wide(|b, n| p.FPDFAnnot_GetAP(a, FPDF_ANNOT_APPEARANCEMODE_NORMAL as i32, b, n as _) as u64);
        let words: Vec<&str> = ap.split_whitespace().collect();
        let num = |k: usize| words.get(k).and_then(|w| w.parse::<f32>().ok()).unwrap_or(0.0).clamp(0.0, 1.0);
        for (i, w) in words.iter().enumerate() {
            let c = match *w {
                "rg" | "RG" if i >= 3 => [num(i - 3), num(i - 2), num(i - 1)],
                "g" | "G" if i >= 1 => [num(i - 1); 3],
                "k" | "K" if i >= 4 => [4, 3, 2].map(|j| (1.0 - num(i - j)) * (1.0 - num(i - 1))),
                _ => continue,
            };
            return c.map(|v| (v * 255.0).round() as u8);
        }
        [0; 3]
    }
}

impl Doc {
    pub(crate) fn annot(&mut self, page: usize, id: usize) -> Result<A> {
        let h = self.raw.page(page)?;
        let a = unsafe { self.p.FPDFPage_GetAnnot(h, id as c_int) };
        if a.is_null() {
            bail!("That comment is no longer there.");
        }
        Ok(A(self.p, a))
    }

    pub fn annots(&mut self, page: usize) -> Result<Vec<AnnotView>> {
        let geo = self.geo(page)?;
        let h = self.raw.page(page)?;
        let p = self.p;
        let mut out = vec![];
        for id in 0..unsafe { p.FPDFPage_GetAnnotCount(h) } as usize {
            // Damaged lists have entries that are no comments.
            let Ok(a) = self.annot(page, id) else { continue };
            unsafe {
                let t = p.FPDFAnnot_GetSubtype(a.1);
                let Some(kind) = name(t) else { continue };
                let mut r = FS_RECTF { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 };
                p.FPDFAnnot_GetRect(a.1, &mut r);
                let said = |key: &std::ffi::CStr| read_wide(|b, n| p.FPDFAnnot_GetStringValue(a.1, key.as_ptr(), b, n as _) as u64);
                // Comments can also be tied together to act as one, which is not an answer.
                let answers = p.FPDFAnnot_HasKey(a.1, c"IRT".as_ptr()) != 0 && said(c"RT") != "Group";
                let part = p.FPDFAnnot_HasKey(a.1, c"IRT".as_ptr()) != 0 && !answers;
                let variant = match (t as u32, said(c"IT").as_str()) {
                    _ if part => "part",
                    (FPDF_ANNOT_STAMP, _) if p.FPDFAnnot_HasKey(a.1, crate::tape::KEPT.as_ptr()) != 0 => "tape",
                    (FPDF_ANNOT_POLYLINE, "PolyLineDimension") => "path",
                    (FPDF_ANNOT_POLYLINE, _) => "polyline",
                    (_, "LineDimension") => "distance",
                    (_, "PolygonDimension") => "area",
                    (_, "PolygonCloud") => "cloud",
                    (_, "FreeTextCallout") => "callout",
                    (_, "Replace") => "replace",
                    _ => "",
                };
                out.push(AnnotView {
                    id,
                    kind: kind.into(),
                    rect: if p.FPDFAnnot_GetFlags(a.1) & UPRIGHT != 0 {
                        let (x, y) = geo.view(r.left, r.top);
                        Rect { x, y, w: r.right - r.left, h: r.top - r.bottom }
                    } else {
                        geo.view_rect(r.left, r.bottom, r.right, r.top)
                    },
                    color: a.color(),
                    contents: said(c"Contents"),
                    movable: !matches!(kind, "highlight" | "underline" | "strikeout" | "squiggly" | "caret"),
                    variant: variant.into(),
                    author: said(c"T"),
                    date: Some(said(c"M")).filter(|m| !m.is_empty()).unwrap_or_else(|| said(c"CreationDate")),
                    reply_to: if answers || part {
                        let to = A(p, p.FPDFAnnot_GetLinkedAnnot(a.1, c"IRT".as_ptr()));
                        if to.1.is_null() { None } else { usize::try_from(p.FPDFPage_GetAnnotIndex(h, to.1)).ok() }
                    } else {
                        None
                    },
                    state: said(c"State"),
                });
            }
        }
        Ok(out)
    }

    pub fn add_annot(&mut self, page: usize, new: &NewAnnot) -> Result<()> {
        let label = match new {
            NewAnnot::Highlight { .. } => "Highlight",
            NewAnnot::Underline { .. } => "Underline",
            NewAnnot::Strikeout { .. } => "Strike out",
            NewAnnot::Squiggly { .. } => "Squiggly line",
            NewAnnot::Note { .. } => "Add note",
            NewAnnot::Square { .. } | NewAnnot::Circle { .. } => "Add shape",
            NewAnnot::Ink { .. } => "Draw",
        };
        self.change(label, crate::lock::COMMENT, |d| d.put_annot(page, new))
    }
    /// Adds a comment as part of a larger change. It becomes the last one of the page.
    pub(crate) fn put_annot(&mut self, page: usize, new: &NewAnnot) -> Result<()> {
        let d = self;
        let mut own = None;
        let geo = d.geo(page)?;
        // Lines go along the text, also where it is turned.
        let ways = match new {
            NewAnnot::Highlight { rects, .. } | NewAnnot::Underline { rects, .. } | NewAnnot::Strikeout { rects, .. } | NewAnnot::Squiggly { rects, .. } => rects.iter().map(|r| d.way(page, *r)).collect::<Result<Vec<_>>>()?,
            _ => vec![],
        };
        d.raw.touch();
        let h = d.raw.page(page)?;
        let p = d.p;
        let (kind, color) = match new {
            NewAnnot::Highlight { color, .. } => (FPDF_ANNOT_HIGHLIGHT, color),
            NewAnnot::Underline { color, .. } => (FPDF_ANNOT_UNDERLINE, color),
            NewAnnot::Strikeout { color, .. } => (FPDF_ANNOT_STRIKEOUT, color),
            NewAnnot::Squiggly { color, .. } => (FPDF_ANNOT_SQUIGGLY, color),
            NewAnnot::Note { color, .. } => (FPDF_ANNOT_TEXT, color),
            NewAnnot::Square { color, .. } => (FPDF_ANNOT_SQUARE, color),
            NewAnnot::Circle { color, .. } => (FPDF_ANNOT_CIRCLE, color),
            NewAnnot::Ink { color, .. } => (FPDF_ANNOT_INK, color),
        };
        unsafe {
            let raw = p.FPDFPage_CreateAnnot(h, kind as i32);
            if raw.is_null() {
                bail!("The comment could not be added.");
            }
            let a = A(p, raw);
            let set_rect = |r: (f32, f32, f32, f32)| {
                let r = FS_RECTF { left: r.0, bottom: r.1, right: r.2, top: r.3 };
                p.FPDFAnnot_SetRect(a.1, &r)
            };
            let [r, g, b] = color.map(|c| c as u32);
            p.FPDFAnnot_SetColor(a.1, FPDFANNOT_COLORTYPE_FPDFANNOT_COLORTYPE_Color, r, g, b, 255);
            // 4 is the print flag.
            p.FPDFAnnot_SetFlags(a.1, 4);
            let say = |key: &std::ffi::CStr, v: &str| p.FPDFAnnot_SetStringValue(a.1, key.as_ptr(), wide(v).as_ptr());
            let now = crate::drawn::now();
            say(c"M", &now);
            say(c"CreationDate", &now);
            say(c"NM", &crate::drawn::fresh_name());
            if !d.author.is_empty() {
                say(c"T", &d.author);
            }
            let f = |c: u32| c as f32 / 255.0;
            let rgb = format!("{:.3} {:.3} {:.3}", f(r), f(g), f(b));
            let mut ap = String::new();
            match new {
                NewAnnot::Highlight { rects, .. } | NewAnnot::Underline { rects, .. } | NewAnnot::Strikeout { rects, .. } | NewAnnot::Squiggly { rects, .. } => {
                    if rects.is_empty() {
                        bail!("Select some text first.");
                    }
                    let all = rects.iter().copied().reduce(Rect::union).unwrap();
                    set_rect(geo.page_rect(all));
                    for (q, way) in rects.iter().zip(&ways) {
                        let c = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].map(|(u, v)| way.at(q, u, v)).map(|p| geo.page(p.0, p.1));
                        let quad = FS_QUADPOINTSF { x1: c[0].0, y1: c[0].1, x2: c[1].0, y2: c[1].1, x3: c[2].0, y3: c[2].1, x4: c[3].0, y4: c[3].1 };
                        p.FPDFAnnot_AppendAttachmentPoints(a.1, &quad);
                        // PDFium draws highlights well, but gets lines wrong on turned pages.
                        let at = match new {
                            NewAnnot::Underline { .. } => 0.93,
                            NewAnnot::Strikeout { .. } => 0.55,
                            NewAnnot::Squiggly { .. } => {
                                ap += &wave(&geo, q, *way, &rgb);
                                continue;
                            }
                            _ => continue,
                        };
                        let w = (way.size(q).1 * 0.06).clamp(0.5, 3.0);
                        ap += &format!("{rgb} RG {w:.2} w {} S ", line(&geo, way.at(q, 0.0, at), way.at(q, 1.0, at)));
                    }
                }
                NewAnnot::Note { x, y, text, .. } => {
                    let q = upright(&geo, Rect { x: *x, y: *y, w: 20.0, h: 20.0 });
                    set_rect(q);
                    p.FPDFAnnot_SetFlags(a.1, 4 | UPRIGHT);
                    p.FPDFAnnot_SetStringValue(a.1, c"Contents".as_ptr(), wide(text).as_ptr());
                    ap = format!("{rgb} rg 0.25 0.25 0.25 RG 0.8 w {:.2} {:.2} 18 15 re B 1 w ", q.0 + 1.0, q.1 + 4.0);
                    for k in [8.0, 11.5, 15.0] {
                        ap += &format!("{:.2} {:.2} m {:.2} {1:.2} l S ", q.0 + 4.0, q.1 + k, q.0 + 16.0);
                    }
                }
                NewAnnot::Square { rect, width, .. } | NewAnnot::Circle { rect, width, .. } => {
                    set_rect(geo.page_rect(*rect));
                    p.FPDFAnnot_SetBorder(a.1, 0.0, 0.0, *width);
                }
                NewAnnot::Ink { strokes, width, .. } => {
                    let mut all: Option<Rect> = None;
                    ap = format!("{rgb} RG {width} w 1 J 1 j ");
                    for s in strokes.iter().filter(|s| !s.is_empty()) {
                        for &(x, y) in s {
                            let r = Rect { x, y, w: 0.0, h: 0.0 };
                            all = Some(all.map_or(r, |a| a.union(r)));
                        }
                        let pts: Vec<FS_POINTF> = s.iter().map(|&(x, y)| geo.page(x, y)).map(|(x, y)| FS_POINTF { x, y }).collect();
                        p.FPDFAnnot_AddInkStroke(a.1, pts.as_ptr(), pts.len() as _);
                        ap += &smooth(&pts);
                    }
                    let Some(all) = all else { bail!("Nothing was drawn.") };
                    set_rect(geo.page_rect(all.grow(width / 2.0 + 1.0)));
                    p.FPDFAnnot_SetBorder(a.1, 0.0, 0.0, *width);
                }
            }
            if !ap.is_empty() {
                // Written out so that every PDF viewer shows the same picture.
                p.FPDFAnnot_SetAP(a.1, FPDF_ANNOT_APPEARANCEMODE_NORMAL as i32, wide(&ap).as_ptr());
                own = usize::try_from(p.FPDFPage_GetAnnotCount(h) - 1).ok();
            }
        }
        if let Some(id) = own {
            // Apple's viewers draw everything in black if this entry is missing.
            d.surgery(|f| {
                let ap = annot_dict(f, page, id)?.get(b"AP")?.as_dict()?.get(b"N")?.as_reference()?;
                f.get_object_mut(ap)?.as_stream_mut()?.dict.set("Resources", lopdf::Dictionary::new());
                Ok(())
            })?;
        }
        d.draw_annots(page)
    }

    /// Makes PDFium add the pictures of comments that have none, so that other viewers show them too.
    pub(crate) fn draw_annots(&mut self, page: usize) -> Result<()> {
        self.raw.touch();
        self.raw.drop_pages();
        self.render(page, 0.05, None).map(|_| ())
    }

    /// Also removes the replies to the comment, and their pop-up windows.
    pub fn delete_annot(&mut self, page: usize, id: usize) -> Result<()> {
        self.delete_annots(page, &[id])
    }
    pub fn delete_annots(&mut self, page: usize, ids: &[usize]) -> Result<()> {
        self.change(if ids.len() > 1 { "Delete comments" } else { "Delete comment" }, crate::lock::COMMENT, |d| {
            let (h, p) = (d.raw.page(page)?, d.p);
            let mut gone: Vec<c_int> = vec![];
            for &id in ids {
                d.annot(page, id)?;
                if !gone.contains(&(id as c_int)) {
                    gone.push(id as c_int);
                }
            }
            unsafe {
                let n = p.FPDFPage_GetAnnotCount(h);
                let linked = |k: c_int, key: &std::ffi::CStr| {
                    let a = A(p, p.FPDFPage_GetAnnot(h, k));
                    let to = A(p, p.FPDFAnnot_GetLinkedAnnot(a.1, key.as_ptr()));
                    if to.1.is_null() { -1 } else { p.FPDFPage_GetAnnotIndex(h, to.1) }
                };
                let mut k = 0;
                while k < gone.len() {
                    let (g, was) = (gone[k], gone.len());
                    gone.push(linked(g, c"Popup"));
                    gone.extend((0..n).filter(|&j| linked(j, c"IRT") == g || linked(j, c"Parent") == g));
                    let new: Vec<_> = gone.drain(was..).collect();
                    for x in new {
                        if x >= 0 && !gone.contains(&x) {
                            gone.push(x);
                        }
                    }
                    k += 1;
                }
                gone.sort();
                for &g in gone.iter().rev() {
                    if p.FPDFPage_RemoveAnnot(h, g) == 0 {
                        bail!("The comment could not be deleted.");
                    }
                }
            }
            Ok(())
        })
    }

    /// Moves or resizes a comment. Its picture stretches with it; shapes are drawn again.
    pub fn move_annot(&mut self, page: usize, id: usize, to: Rect) -> Result<()> {
        self.change("Move comment", crate::lock::COMMENT, |d| {
            d.shift_annot(page, id, to)?;
            d.draw_annots(page)
        })
    }
    /// The same as part of a larger change. New pictures still have to be drawn.
    pub(crate) fn shift_annot(&mut self, page: usize, id: usize, to: Rect) -> Result<()> {
        let d = self;
        let up = unsafe { d.p.FPDFAnnot_GetFlags(d.annot(page, id)?.1) } & UPRIGHT != 0;
        let geo = d.geo(page)?;
        let (l, b, r, t) = if up { upright(&geo, to) } else { geo.page_rect(to) };
        d.surgery(|f| {
            // Comments that are drawn again keep the room around their lines, so only the lines are stretched.
            let at = crate::drawn::annot_id(f, page, id)?;
            let again = crate::looks::drawn_here(f, f.get_dictionary(at)?);
            let core = if again { crate::looks::core_of(f, f.get_dictionary(at)?) } else { None };
            let a = annot_dict(f, page, id)?;
            let old: Vec<f32> = a.get(b"Rect").and_then(Object::as_array)?.iter().filter_map(|v| v.as_float().ok()).collect();
            let &[x0, y0, x1, y1] = &old[..] else { bail!("The comment could not be moved.") };
            let (x0, x1, y0, y1) = (x0.min(x1), x0.max(x1), y0.min(y1), y0.max(y1));
            let k = |new: f32, old: f32| if old < 0.01 { 1.0 } else { new / old };
            let resized = (r - l - x1 + x0).abs() > 0.01 || (t - b - y1 + y0).abs() > 0.01;
            let ((l0, b0, r0, t0), (x0, y0, x1, y1)) = match core {
                Some(c) if resized => ((l + c.0 - x0, b + c.1 - y0, r + c.2 - x1, t + c.3 - y1), c),
                _ => ((l, b, r, t), (x0, y0, x1, y1)),
            };
            let (sx, sy) = (k((r0 - l0).max(0.0), x1 - x0), k((t0 - b0).max(0.0), y1 - y0));
            for key in ["InkList", "L", "Vertices", "QuadPoints", "CL"] {
                if let Ok(o) = a.get_mut(key.as_bytes()) {
                    shift(o, &mut 0, &|x| l0 + (x - x0) * sx, &|y| b0 + (y - y0) * sy);
                }
            }
            a.set("Rect", [l, b, r, t].map(|v| Object::Real(v.into())).to_vec());
            if a.has(b"PDFIUM_HasGeneratedAP") {
                a.remove(b"AP");
                a.remove(b"PDFIUM_HasGeneratedAP");
            }
            a.set("M", Object::string_literal(crate::drawn::now()));
            // Lines keep their width.
            if resized && again {
                crate::looks::paint(f, at, &geo)?;
            }
            Ok(())
        })
    }

    pub fn set_note(&mut self, page: usize, id: usize, text: &str) -> Result<()> {
        self.change("Edit note", crate::lock::COMMENT, |d| {
            let a = d.annot(page, id)?;
            unsafe {
                if d.p.FPDFAnnot_GetSubtype(a.1) as u32 == FPDF_ANNOT_FREETEXT {
                    bail!("The text of this kind of comment cannot be changed.");
                }
                d.p.FPDFAnnot_SetStringValue(a.1, c"Contents".as_ptr(), wide(text).as_ptr());
                d.p.FPDFAnnot_SetStringValue(a.1, c"M".as_ptr(), wide(&crate::drawn::now()).as_ptr());
                let rich = d.p.FPDFAnnot_HasKey(a.1, c"RC".as_ptr()) != 0;
                drop(a);
                if rich {
                    // A second, formatted copy of the text, which some viewers prefer.
                    d.surgery(|f| Ok(annot_dict(f, page, id)?.remove(b"RC").map(|_| ())))?;
                }
            }
            Ok(())
        })
    }
}

/// The dictionary of an annotation, given the numbers PDFium uses.
pub(crate) fn annot_dict(f: &mut lopdf::Document, page: usize, id: usize) -> Result<&mut lopdf::Dictionary> {
    let p = f.page_iter().nth(page).context("That page is not there.")?;
    let holder = f.get_dictionary(p)?.get(b"Annots")?.as_reference().ok();
    let list = match holder {
        Some(h) => f.get_object(h)?,
        None => f.get_dictionary(p)?.get(b"Annots")?,
    };
    let target = list.as_array()?.get(id).context("That comment is no longer there.")?.as_reference().ok();
    Ok(match (target, holder) {
        (Some(t), _) => f.get_dictionary_mut(t)?,
        (None, Some(h)) => f.get_object_mut(h)?.as_array_mut()?[id].as_dict_mut()?,
        (None, None) => f.get_dictionary_mut(p)?.get_mut(b"Annots")?.as_array_mut()?[id].as_dict_mut()?,
    })
}

/// Changes the x and y numbers that take turns in nested lists.
pub(crate) fn shift(o: &mut Object, n: &mut usize, x: &dyn Fn(f32) -> f32, y: &dyn Fn(f32) -> f32) {
    if let Object::Array(a) = o {
        a.iter_mut().for_each(|o| shift(o, n, x, y));
    } else if let Ok(v) = o.as_float() {
        *o = Object::Real(if *n % 2 == 0 { x(v) } else { y(v) }.into());
        *n += 1;
    }
}

/// A line between two points given as displayed.
fn line(geo: &Geo, a: (f32, f32), b: (f32, f32)) -> String {
    let (a, b) = (geo.page(a.0, a.1), geo.page(b.0, b.1));
    format!("{:.2} {:.2} m {:.2} {:.2} l", a.0, a.1, b.0, b.1)
}

/// A zigzag along the foot of the text in an area.
fn wave(geo: &Geo, q: &Rect, way: crate::drawn::Way, rgb: &str) -> String {
    let (long, tall) = way.size(q);
    let up = (tall * 0.07).clamp(0.6, 3.0);
    let n = ((long / (1.6 * up)).round() as usize).clamp(2, 4000);
    let mut s = format!("{rgb} RG {:.2} w 1 j ", up * 0.6);
    for i in 0..=n {
        let p = way.at(q, i as f32 / n as f32, 1.0 - up / tall.max(0.1) * if i % 2 == 0 { 0.6 } else { 1.8 });
        let (x, y) = geo.page(p.0, p.1);
        s += &format!("{x:.2} {y:.2} {} ", if i == 0 { "m" } else { "l" });
    }
    s + "S "
}

/// A path through the points, with rounded joints for freehand strokes.
pub(crate) fn smooth(p: &[FS_POINTF]) -> String {
    let mut s = format!("{:.2} {:.2} m ", p[0].x, p[0].y);
    if p.len() < 5 {
        for q in if p.len() == 1 { p } else { &p[1..] } {
            s += &format!("{:.2} {:.2} l ", q.x, q.y);
        }
        return s + "S ";
    }
    for i in 0..p.len() - 1 {
        let (a, b, c, d) = (p[i.saturating_sub(1)], p[i], p[i + 1], p[(i + 2).min(p.len() - 1)]);
        s += &format!("{:.2} {:.2} {:.2} {:.2} {:.2} {:.2} c ", b.x + (c.x - a.x) / 6.0, b.y + (c.y - a.y) / 6.0, c.x - (d.x - b.x) / 6.0, c.y - (d.y - b.y) / 6.0, c.x, c.y);
    }
    s + "S "
}

//! Pictures and drawings on the page.
use crate::gradient::Paint;
use crate::graphics::{self, Change};
use crate::shapes::Shape;
use crate::{ffi::*, file::*, Doc, Engine, Geo, Rect};
use anyhow::{bail, Context, Result};
use image::{metadata::Orientation, ImageDecoder, ImageFormat, ImageReader};
use lopdf::{Dictionary, Object, Stream};
use serde::Serialize;
use std::ffi::{c_int, c_uchar, c_ulong, c_void};
use std::io::Cursor;
use std::rc::Rc;

#[derive(Serialize, Debug, Clone)]
pub struct ObjView {
    pub id: usize,
    /// image, path or shading
    pub kind: String,
    pub rect: Rect,
    /// Whether it lies beside the page, where it cannot be seen.
    pub away: bool,
    /// Whether it is drawn after all text, so that it covers what is under it.
    pub over: bool,
    /// 1 hides what is behind it.
    pub alpha: f32,
    /// Whether something hides a part of it: empty, `loose` if that can be taken away, or `fixed`.
    pub clip: String,
    /// The box around its clipping, if that can be changed, and all of it without the clipping.
    pub part: Option<Rect>,
    pub whole: Rect,
    /// How to draw it, if it was drawn with this program.
    pub shape: Option<Shape>,
    /// Whether it has an area whose colours can be changed, and which ones a shading has.
    pub filled: bool,
    pub paint: Option<Paint>,
}

/// The parts of larger files take up too much memory to be kept.
const MOST_KEPT: usize = 64 << 20;

impl Doc {
    pub fn objects(&mut self, page: usize) -> Result<Vec<ObjView>> {
        let geo = self.geo(page)?;
        let (w, h) = geo.size();
        let edge = geo.page_rect(Rect { x: 0.0, y: 0.0, w, h });
        let list = self.items(page)?;
        Ok(list
            .iter()
            .enumerate()
            // A shading without an edge fills the page.
            .map(|(id, i)| (id, i, if [i.seen.0, i.seen.1, i.seen.2, i.seen.3].iter().any(|v| v.abs() > 1e6) { graphics::meet(i.seen, edge) } else { i.seen }))
            .filter(|(_, _, a)| a.0 <= a.2 && a.1 <= a.3)
            .map(|(id, i, a)| ObjView {
                id,
                kind: if i.image { "image" } else if i.shading { "shading" } else { "path" }.into(),
                rect: geo.view_rect(a.0, a.1, a.2, a.3),
                away: (|b: graphics::Area| b.0 > b.2 || b.1 > b.3)(graphics::meet(a, edge)),
                over: i.texts == 0,
                alpha: i.alpha,
                clip: match i.clip { graphics::Clipping::No => "", graphics::Clipping::Loose => "loose", graphics::Clipping::Fixed => "fixed" }.into(),
                part: i.hole.map(|a| geo.view_rect(a.0, a.1, a.2, a.3)),
                whole: (|a: graphics::Area| geo.view_rect(a.0, a.1, a.2, a.3))(i.full),
                shape: i.shape.as_ref().and_then(|s| Shape::read(s, i.ctm, &geo)),
                filled: i.filled,
                paint: i.paint.as_ref().and_then(|p| p.drawn(i.ctm, &geo)),
            })
            .collect())
    }
    /// Lists what is drawn on a page. The parts of the file are kept for the next page, because reading them takes long.
    fn items(&mut self, page: usize) -> Result<Vec<graphics::Item>> {
        let bytes = self.bytes()?;
        if !self.parts.as_ref().is_some_and(|p| Rc::ptr_eq(&p.0, &bytes)) {
            self.parts = Some((bytes.clone(), graphics::load(&bytes)?));
        }
        let f = &mut self.parts.as_mut().unwrap().1;
        let was = f.max_id;
        let list = graphics::items_of(f, page);
        if self.changing || bytes.len() > MOST_KEPT || f.max_id != was {
            self.parts = None;
        }
        list
    }
    fn object(&mut self, page: usize, id: usize) -> Result<Rect> {
        self.objects(page)?.into_iter().find(|o| o.id == id).map(|o| o.rect).context("That object is no longer there.")
    }
    pub(crate) fn alter(&mut self, page: usize, id: usize, mut change: Option<Change>) -> Result<()> {
        let mut n = 0;
        let mut decide = |_: &graphics::Item| {
            n += 1;
            Ok(if n == id + 1 { change.take() } else { None }.unwrap_or(Change::Keep))
        };
        let new = graphics::edit(&*self.bytes()?, page, None, &mut decide, |_, _, s, _| Ok(s))?;
        self.reload(new)?;
        self.raw.clean = true;
        Ok(())
    }
    pub fn move_object(&mut self, page: usize, id: usize, to: Rect) -> Result<()> {
        self.guarded("Move object", page, |d| {
            let was = d.object(page, id)?;
            let geo = d.geo(page)?;
            let (a, b) = (geo.page_rect(was), geo.page_rect(to));
            let k = |x: f32, y: f32| if x.abs() < 0.01 { 1.0 } else { y / x };
            let (sx, sy) = (k(a.2 - a.0, b.2 - b.0), k(a.3 - a.1, b.3 - b.1));
            d.alter(page, id, Some(Change::Move([sx, 0.0, 0.0, sy, b.0 - a.0 * sx, b.1 - a.1 * sy])))?;
            // It may be cut off at the edge of a group that it belongs to.
            let (w, h) = geo.size();
            let paper = Rect { x: 0.0, y: 0.0, w, h };
            let want = to.meet(paper);
            let now = d.object(page, id).unwrap_or_default().meet(paper);
            let near = |x: f32, y: f32| (x - y).abs() < 2.0;
            if !(near(now.x, want.x) && near(now.y, want.y) && near(now.w, want.w) && near(now.h, want.h)) {
                bail!("This object belongs to a group and cannot be moved out of it.");
            }
            Ok(((), was.union(to)))
        })
    }
    pub fn delete_object(&mut self, page: usize, id: usize) -> Result<()> {
        self.guarded("Delete object", page, |d| {
            let was = d.object(page, id)?;
            d.alter(page, id, Some(Change::Drop))?;
            // The picture itself leaves the file when it is saved, unless something else uses it.
            d.scrub = true;
            Ok(((), was))
        })
    }
    /// Adds a PNG or JPEG. Without a height, the picture keeps its shape.
    /// The rest of the page is not written again, because PDFium can lose text when it does that.
    pub fn add_image(&mut self, page: usize, data: &[u8], at: Rect) -> Result<Rect> {
        let pic = Picture::read(data)?;
        let at = if at.h > 0.0 { at } else { Rect { h: at.w * pic.h / pic.w, ..at } };
        let m = pic.matrix(&self.geo(page)?, at);
        // PDFium packs the picture into a page of its own first.
        let mut t = Engine { p: self.p, fonts: self.fonts.clone() }.blank(10.0, 10.0)?;
        t.place(0, &pic, Rect { x: 0.0, y: 0.0, w: 10.0, h: 10.0 })?;
        let mut t = t.parsed()?;
        self.change("Add picture", crate::lock::MODIFY, |d| {
            d.surgery(|f| {
                t.renumber_objects_with(f.max_id + 1);
                let from = t.page_iter().next().context("The picture could not be added.")?;
                let used = dict(&t, t.get_dictionary(from)?, "Resources").and_then(|r| dict(&t, r, "XObject")?.iter().next()?.1.as_reference().ok());
                let id = used.context("The picture could not be added.")?;
                f.max_id = f.max_id.max(t.max_id);
                f.objects.append(&mut t.objects);
                let p = f.page_iter().nth(page).context("That page is not there.")?;
                let mut res = page_resources(f, p);
                let x = own(f, &mut res, "XObject");
                let name = (1..).map(|n| format!("Picture{n}")).find(|n| !x.has(n.as_bytes())).unwrap();
                x.set(name.clone(), id);
                f.get_dictionary_mut(p)?.set("Resources", res);
                append(f, p, &format!("q {} {} {} {} {} {} cm /{name} Do Q", m.a, m.b, m.c, m.d, m.e, m.f))
            })?;
            Ok(at)
        })
    }
    /// Puts a picture on a page that PDFium made itself.
    pub(crate) fn place(&mut self, page: usize, pic: &Picture, at: Rect) -> Result<()> {
        let m = pic.matrix(&self.geo(page)?, at);
        let h = self.raw.page(page)?;
        let o = match pic.jpeg.as_ref().and_then(|j| self.new_jpeg(j)) {
            Some(o) => o,
            None => {
                let i = image::load_from_memory(pic.data).ok().context(UNREADABLE)?.to_rgba8();
                self.new_image(h, i.width(), i.height(), i.as_raw())?
            }
        };
        unsafe {
            self.p.FPDFPageObj_SetMatrix(o, &m);
            self.p.FPDFPage_InsertObject(h, o);
        }
        self.raw.touch();
        if unsafe { self.p.FPDFPage_GenerateContent(h) } == 0 {
            bail!("The picture could not be added.");
        }
        Ok(())
    }
    /// Stores a JPEG as it is, without unpacking it.
    fn new_jpeg(&self, data: &[u8]) -> Option<FPDF_PAGEOBJECT> {
        unsafe extern "C" fn block(all: *mut c_void, at: c_ulong, out: *mut c_uchar, n: c_ulong) -> c_int {
            let all: &[u8] = *(all as *const &[u8]);
            let part = all.get(at as usize..at as usize + n as usize);
            part.map_or(0, |p| {
                std::ptr::copy_nonoverlapping(p.as_ptr(), out, p.len());
                1
            })
        }
        unsafe {
            let o = self.p.FPDFPageObj_NewImageObj(self.raw.doc);
            let mut f = FPDF_FILEACCESS { m_FileLen: data.len() as _, m_GetBlock: Some(block), m_Param: &data as *const &[u8] as *mut c_void };
            if self.p.FPDFImageObj_LoadJpegFileInline(std::ptr::null_mut(), 0, o, &mut f) == 0 {
                self.p.FPDFPageObj_Destroy(o);
                return None;
            }
            Some(o)
        }
    }
    pub(crate) fn new_image(&self, page: FPDF_PAGE, w: u32, h: u32, rgba: &[u8]) -> Result<FPDF_PAGEOBJECT> {
        let mut bgra: Vec<u8> = rgba.chunks_exact(4).flat_map(|c| [c[2], c[1], c[0], c[3]]).collect();
        let opaque = rgba.chunks_exact(4).all(|c| c[3] == 255);
        unsafe {
            let fmt = if opaque { FPDFBitmap_BGRx } else { FPDFBitmap_BGRA };
            let bmp = self.p.FPDFBitmap_CreateEx(w as i32, h as i32, fmt as i32, bgra.as_mut_ptr() as _, w as i32 * 4);
            let o = self.p.FPDFPageObj_NewImageObj(self.raw.doc);
            let mut pages = [page];
            let ok = self.p.FPDFImageObj_SetBitmap(pages.as_mut_ptr(), 1, o, bmp);
            self.p.FPDFBitmap_Destroy(bmp);
            if ok == 0 {
                bail!("The picture could not be added.");
            }
            Ok(o)
        }
    }
}

/// The resources of a page, which can be inherited, as a dictionary of its own.
pub(crate) fn page_resources(f: &lopdf::Document, page: lopdf::ObjectId) -> Dictionary {
    let mut at = f.get_dictionary(page).ok();
    for _ in 0..32 {
        let Some(x) = at else { break };
        if let Some(r) = dict(f, x, "Resources") {
            return r.clone();
        }
        at = dict(f, x, "Parent");
    }
    Dictionary::new()
}
/// Adds drawing after the content of a page, which itself stays as it is.
pub(crate) fn append(f: &mut lopdf::Document, page: lopdf::ObjectId, ops: &str) -> Result<()> {
    let data = f.get_page_content(page);
    // Undo what the page leaves set.
    let mut open = 0i32;
    for o in lopdf::content::Content::decode(&data).map(|c| c.operations).unwrap_or_default() {
        open += (o.operator == "q") as i32 - (o.operator == "Q" && open > 0) as i32;
    }
    let old = match f.get_dictionary(page)?.get(b"Contents").cloned() {
        Ok(Object::Array(a)) => a,
        Ok(Object::Reference(r)) => match f.get_object(r) {
            Ok(Object::Array(a)) => a.clone(),
            _ => vec![r.into()],
        },
        _ => vec![],
    };
    let first = f.add_object(Stream::new(Dictionary::new(), b"q\n".to_vec()));
    let last = f.add_object(Stream::new(Dictionary::new(), format!("\n{}{ops}\n", "Q ".repeat(open as usize + 1)).into_bytes()));
    f.get_dictionary_mut(page)?.set("Contents", [vec![first.into()], old, vec![last.into()]].concat());
    Ok(())
}

const UNREADABLE: &str = "This picture could not be read. Use a PNG, JPEG, WebP, GIF, BMP or TIFF file.";

/// A picture file, with its size as it should be shown.
pub(crate) struct Picture<'a> {
    data: &'a [u8],
    /// A JPEG without the details about camera and place.
    jpeg: Option<Vec<u8>>,
    turn: Orientation,
    pub w: f32,
    pub h: f32,
}

impl Picture<'_> {
    pub fn read(data: &[u8]) -> Result<Picture<'_>> {
        let r = ImageReader::new(Cursor::new(data)).with_guessed_format()?;
        let jpeg = if r.format() == Some(ImageFormat::Jpeg) { bare_jpeg(data) } else { None };
        let mut i = r.into_decoder().ok().context(UNREADABLE)?;
        let turn = i.orientation().unwrap_or(Orientation::NoTransforms);
        let (w, h) = i.dimensions();
        if w == 0 || h == 0 || w as u64 * h as u64 > 400_000_000 {
            bail!("This picture is too large.");
        }
        let side = matches!(turn, Orientation::Rotate90 | Orientation::Rotate270 | Orientation::Rotate90FlipH | Orientation::Rotate270FlipH);
        let (w, h) = if side { (h, w) } else { (w, h) };
        Ok(Picture { data, jpeg, turn, w: w as f32, h: h as f32 })
    }
    /// Places the picture so that it is upright in the displayed area.
    fn matrix(&self, geo: &Geo, at: Rect) -> FS_MATRIX {
        // Where the stored picture's bottom left, bottom right and top left corners go, in parts of the shown one.
        let c = match self.turn {
            Orientation::NoTransforms => [(0, 1), (1, 1), (0, 0)],
            Orientation::FlipHorizontal => [(1, 1), (0, 1), (1, 0)],
            Orientation::Rotate180 => [(1, 0), (0, 0), (1, 1)],
            Orientation::FlipVertical => [(0, 0), (1, 0), (0, 1)],
            Orientation::Rotate90 => [(0, 0), (0, 1), (1, 0)],
            Orientation::Rotate270 => [(1, 1), (1, 0), (0, 1)],
            Orientation::Rotate90FlipH => [(1, 0), (1, 1), (0, 0)],
            Orientation::Rotate270FlipH => [(0, 1), (0, 0), (1, 1)],
        };
        let [bl, br, tl] = c.map(|(x, y)| geo.page(at.x + at.w * x as f32, at.y + at.h * y as f32));
        FS_MATRIX { a: br.0 - bl.0, b: br.1 - bl.1, c: tl.0 - bl.0, d: tl.1 - bl.1, e: bl.0, f: bl.1 }
    }
}

/// Copies a JPEG without its comments and EXIF data, which can tell where and by whom it was taken.
fn bare_jpeg(b: &[u8]) -> Option<Vec<u8>> {
    let mut out = b.get(..2)?.to_vec();
    let mut i = 2;
    loop {
        if *b.get(i)? != 0xFF {
            return None;
        }
        let kind = *b.get(i + 1)?;
        if kind == 0xFF {
            i += 1;
            continue;
        }
        let end = i + 2 + u16::from_be_bytes([*b.get(i + 2)?, *b.get(i + 3)?]) as usize;
        let part = b.get(i..end)?;
        // Of the application parts and comments, only colour information stays.
        if !matches!(kind, 0xE0..=0xEF | 0xFE) || kind == 0xE0 || kind == 0xEE || kind == 0xE2 && part[4..].starts_with(b"ICC_PROFILE") {
            out.extend_from_slice(part);
        }
        i = end;
        if kind == 0xDA {
            out.extend_from_slice(&b[i..]);
            return Some(out);
        }
    }
}

/// Reads a picture file and turns it the way it should be shown.
pub(crate) fn upright(data: &[u8]) -> Result<image::DynamicImage> {
    let turn = Picture::read(data)?.turn;
    let mut i = image::load_from_memory(data).context(UNREADABLE)?;
    i.apply_orientation(turn);
    Ok(i)
}

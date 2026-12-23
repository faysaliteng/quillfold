//! Saving pages and the pictures of a document as picture files.
use crate::shrink::plain_jpeg;
use crate::walk::{images, reach};
use crate::{ffi::*, file::*, lock, Doc, Engine};
use anyhow::{bail, Context, Result};
use image::codecs::jpeg::{JpegEncoder, PixelDensity};
use image::RgbImage;
use lopdf::{dictionary, Document, Object, ObjectId, Stream};
use serde::Serialize;
use std::cell::RefCell;
use std::io::{Seek, Write};
use std::rc::Rc;
use tiff::encoder::{colortype::RGB8, Compression, DeflateLevel, Predictor, Rational, TiffEncoder};
use tiff::tags::ResolutionUnit;

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct PictureInfo {
    /// The first page that shows it.
    pub page: usize,
    pub w: u32,
    pub h: u32,
}

/// Copying out of the file, which an author can forbid.
const COPY: u32 = 1 << 4;

/// Writes down how large a PNG is on paper, right after its first part.
fn png_with_size(png: Vec<u8>, dpi: f32) -> Vec<u8> {
    let n = ((dpi / 0.0254).round() as u32).to_be_bytes();
    let part = [&b"pHYs"[..], &n, &n, &[1]].concat();
    let mut crc = flate2::Crc::new();
    crc.update(&part);
    let first = 33.min(png.len());
    [&png[..first], &9u32.to_be_bytes(), &part, &crc.sum().to_be_bytes(), &png[first..]].concat()
}

/// A TIFF, which can hold many pages. Each is written as it is added.
pub struct Tiff<W: Write + Seek>(TiffEncoder<Shared<W>>, Shared<W>);
/// The encoder never gives back what it writes to, so that is held twice.
struct Shared<W>(Rc<RefCell<W>>);
impl<W: Write> Write for Shared<W> {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        self.0.borrow_mut().write(b)
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.0.borrow_mut().flush()
    }
}
impl<W: Seek> Seek for Shared<W> {
    fn seek(&mut self, to: std::io::SeekFrom) -> std::io::Result<u64> {
        self.0.borrow_mut().seek(to)
    }
}
impl<W: Write + Seek> Tiff<W> {
    pub fn new(to: W) -> Result<Tiff<W>> {
        let to = Rc::new(RefCell::new(to));
        Ok(Tiff(TiffEncoder::new(Shared(to.clone()))?.with_compression(Compression::Deflate(DeflateLevel::Balanced)).with_predictor(Predictor::Horizontal), Shared(to)))
    }
    /// Without this, a full disk would go unnoticed.
    pub fn finish(mut self) -> Result<()> {
        Ok(self.1.flush()?)
    }
    pub fn add(&mut self, d: &mut Doc, page: usize, dpi: f32) -> Result<()> {
        let i = d.page_dots(page, dpi)?;
        let mut e = self.0.new_image::<RGB8>(i.width(), i.height())?;
        e.resolution(ResolutionUnit::Inch, Rational { n: (dpi * 100.0).round() as u32, d: 100 });
        e.write_data(&i).context("The picture could not be written. A TIFF can hold 4 GB at most.")
    }
}

impl Doc {
    pub(crate) fn may_copy(&self) -> Result<()> {
        if self.rights & (COPY | lock::MODIFY) == 0 {
            bail!("The author has protected this file against copying. Open it with the owner's password to do this.");
        }
        Ok(())
    }
    /// The dots of a page: width, height, and three bytes for each dot.
    fn page_dots(&mut self, page: usize, dpi: f32) -> Result<RgbImage> {
        self.check(&[page])?;
        self.may_copy()?;
        if !(10.0..=1200.0).contains(&dpi) {
            bail!("Choose between 10 and 1200 dots per inch.");
        }
        let (w, h, mut px) = self.on_paper(page, dpi / 72.0).with_context(|| format!("Page {} is too large for this many dots per inch", page + 1))?;
        // Without the fourth byte of each dot. In place, as a large page fills a gigabyte.
        let dots = px.len() / 4;
        for k in 1..dots {
            px.copy_within(4 * k..4 * k + 3, 3 * k);
        }
        px.truncate(3 * dots);
        RgbImage::from_raw(w, h, px).context("The picture could not be made.")
    }
    /// A page as a picture: a JPEG of this quality, or a PNG.
    pub fn page_picture(&mut self, page: usize, dpi: f32, jpeg: Option<u8>) -> Result<Vec<u8>> {
        let i = self.page_dots(page, dpi)?;
        let mut out = std::io::Cursor::new(vec![]);
        if let Some(q) = jpeg {
            if i.width() > 65500 || i.height() > 65500 {
                bail!("Page {} is too large for a JPEG with this many dots per inch.", page + 1);
            }
            let mut e = JpegEncoder::new_with_quality(&mut out, q.clamp(20, 100));
            e.set_pixel_density(PixelDensity::dpi(dpi.round() as u16));
            e.encode_image(&i)?;
            return Ok(out.into_inner());
        }
        i.write_to(&mut out, image::ImageFormat::Png)?;
        Ok(png_with_size(out.into_inner(), dpi))
    }
    /// A page as a BMP.
    pub fn page_bitmap(&mut self, page: usize, dpi: f32) -> Result<Vec<u8>> {
        let mut out = std::io::Cursor::new(vec![]);
        self.page_dots(page, dpi)?.write_to(&mut out, image::ImageFormat::Bmp)?;
        let mut out = out.into_inner();
        // How many dots a metre has, across and down, stands at this place of the first part.
        let n = ((dpi / 0.0254).round() as u32).to_le_bytes();
        out.get_mut(38..46).context("The picture could not be made.")?.copy_from_slice(&[n, n].concat());
        Ok(out)
    }
    /// A page as JPEG 2000: exact to the dot, or smaller with this quality.
    pub fn page_jp2(&mut self, page: usize, dpi: f32, quality: Option<u8>) -> Result<Vec<u8>> {
        use openjp2::{ColorSpace, CoreImage, CoreImageComp, EncodeParameters, Image};
        let i = self.page_dots(page, dpi)?;
        let (w, h) = i.dimensions();
        // The work needs some 30 bytes for each dot.
        if w as u64 * h as u64 > 100_000_000 {
            bail!("Page {} is too large for a JPEG 2000 with this many dots per inch.", page + 1);
        }
        let comps = (0..3)
            .map(|k| CoreImageComp { dx: 1, dy: 1, w, h, x0: 0, y0: 0, prec: 8, bpp: 8, sgnd: 0, resno_decoded: 0, factor: 0, alpha: 0, data: i.as_raw()[k..].iter().step_by(3).map(|&v| v as i32).collect() })
            .collect();
        drop(i);
        let all = CoreImage { x0: 0, y0: 0, x1: w, y1: h, numcomps: 3, color_space: ColorSpace::Srgb, comps, icc_profile_buf: vec![], icc_profile_is_cielab: false };
        // Each halving of the size needs dots to work with.
        let mut p = EncodeParameters::new().num_resolutions((w.min(h).ilog2() + 1).min(6));
        if let Some(q) = quality {
            p = p.irreversible(true);
            let l = p.low_level();
            // How close it comes, in decibels. A page is mostly paper, so thin letters need high numbers.
            (l.cp_fixed_quality, l.tcp_numlayers) = (1, 1);
            l.tcp_distoratio[0] = 40.0 + q.clamp(30, 100) as f32 * 0.15;
        }
        let out = Image::from_core_image(all).encode_jp2(p).map_err(|e| anyhow::anyhow!("The picture could not be made: {e}"))?;
        jp2_with_size(out, dpi).context("The picture could not be made.")
    }
    /// Draws a page as it is on paper: with the answers in the fields, but without what helps to find the fields.
    fn on_paper(&mut self, page: usize, scale: f32) -> Result<(u32, u32, Vec<u8>)> {
        if !self.fields(page)?.is_empty() {
            let mut one = Engine { p: self.p, fonts: self.fonts.clone() }.open_bytes(self.extract(&[page])?, None)?;
            if one.flatten(false, true).is_ok() {
                return one.render(0, scale, None);
            }
        }
        self.render_untinted(page, scale)
    }
    /// The pictures that the pages show, without those smaller than `least` points on a side.
    pub fn all_pictures(&mut self, least: u32) -> Result<Vec<PictureInfo>> {
        self.may_copy()?;
        let mut f = self.parsed()?;
        let pages = flat_pages(&mut f, self.page_count())?;
        let (mut ids, mut out) = (vec![], vec![]);
        for (id, page) in images(&f, &pages) {
            let x = &f.get_object(id)?.as_stream()?.dict;
            let side = |k| get(&f, x, k).and_then(|v| v.as_i64().ok()).and_then(|v| u32::try_from(v).ok()).unwrap_or(0);
            let (w, h) = (side("Width"), side("Height"));
            if w.min(h) >= least.max(1) {
                ids.push(id);
                out.push(PictureInfo { page, w, h });
            }
        }
        self.found = Some((self.rev, f, ids));
        Ok(out)
    }
    /// One of the pictures that `all_pictures` found, as a file, with its ending.
    pub fn picture_file(&mut self, k: usize) -> Result<(&'static str, Vec<u8>)> {
        let (_, f, ids) = self.found.as_ref().filter(|p| p.0 == self.rev).context("The document has changed in the meantime. Start again.")?;
        let id = *ids.get(k).context("That picture is not there.")?;
        let s = f.get_object(id)?.as_stream()?;
        // Those that are a file of their own already are not packed again.
        let out = if plain_jpeg(f, s) {
            ("jpg", s.content.clone())
        } else {
            let one = alone(f, id)?;
            let mut d = Engine { p: self.p, fonts: self.fonts.clone() }.open_bytes(one, None)?;
            ("png", d.clear_png()?)
        };
        if k + 1 == ids.len() {
            self.found = None;
        }
        Ok(out)
    }
    /// The first page as a PNG, one pixel per point, on nothing.
    fn clear_png(&mut self) -> Result<Vec<u8>> {
        let (w, h) = self.geo(0)?.size();
        let (w, h) = ((w.round() as i32).max(1), (h.round() as i32).max(1));
        if w as i64 * h as i64 > 400_000_000 {
            bail!("This picture is too large.");
        }
        let page = self.raw.page(0)?;
        let mut px = vec![0u8; w as usize * h as usize * 4];
        unsafe {
            let b = self.p.FPDFBitmap_CreateEx(w, h, FPDFBitmap_BGRA as i32, px.as_mut_ptr() as _, w * 4);
            self.p.FPDF_RenderPageBitmap(b, page, 0, 0, w, h, 0, FPDF_REVERSE_BYTE_ORDER as i32);
            self.p.FPDFBitmap_Destroy(b);
        }
        let i = image::RgbaImage::from_raw(w as u32, h as u32, px).context("The picture could not be made.")?;
        let solid = i.pixels().all(|p| p.0[3] == 255);
        let i = image::DynamicImage::ImageRgba8(i);
        let i = if solid { image::DynamicImage::ImageRgb8(i.into_rgb8()) } else { i };
        let mut out = std::io::Cursor::new(vec![]);
        i.write_to(&mut out, image::ImageFormat::Png)?;
        Ok(out.into_inner())
    }
}

/// A file with nothing but this picture, as large as it has points.
fn alone(f: &Document, id: ObjectId) -> Result<Vec<u8>> {
    let mut ids = Ids::new();
    reach(f, &Object::Reference(id), &mut ids);
    let mut d = Document::with_version("1.7");
    for i in ids {
        if let Ok(o) = f.get_object(i) {
            d.set_object(i, o.clone());
        }
    }
    d.max_id = f.max_id;
    let s = d.get_object_mut(id)?.as_stream_mut()?;
    s.dict.remove(b"OC");
    let x = d.get_object(id)?.as_stream()?.dict.clone();
    let side = |k| get(&d, &x, k).and_then(|v| v.as_i64().ok()).unwrap_or(1);
    let (w, h) = (side("Width"), side("Height"));
    let c = d.add_object(Stream::new(dictionary! {}, format!("{w} 0 0 {h} 0 0 cm /I Do").into_bytes()));
    let root = d.new_object_id();
    let p = d.add_object(dictionary! { "Type" => "Page", "Parent" => root, "MediaBox" => vec![0.into(), 0.into(), w.into(), h.into()], "Contents" => c, "Resources" => dictionary! { "XObject" => dictionary! { "I" => id } } });
    d.set_object(root, dictionary! { "Type" => "Pages", "Count" => 1, "Kids" => vec![p.into()] });
    let c = d.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
    d.trailer.set("Root", c);
    save(&mut d)
}

/// Writes the dots per inch into the head of a JPEG 2000 file, which is a list of boxes with their lengths in front.
fn jp2_with_size(mut b: Vec<u8>, dpi: f32) -> Option<Vec<u8>> {
    let mut at = 0;
    loop {
        let len = u32::from_be_bytes(b.get(at..at + 4)?.try_into().ok()?);
        if b.get(at + 4..at + 8)? == b"jp2h" {
            // Dots for each metre, down and across, as fractions.
            let n = ((dpi / 0.0254).round() as u16).to_be_bytes();
            let mut size = [&26u32.to_be_bytes()[..], b"res ", &18u32.to_be_bytes(), b"resc"].concat();
            size.extend([n[0], n[1], 0, 1, n[0], n[1], 0, 1, 0, 0]);
            let end = at + len as usize;
            b[at..at + 4].copy_from_slice(&(len + size.len() as u32).to_be_bytes());
            b.splice(end..end, size);
            return Some(b);
        }
        // The dots themselves come last, with a length of nothing.
        at += (len >= 8).then_some(len as usize)?;
    }
}

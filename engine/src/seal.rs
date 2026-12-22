//! Stamps: words in a frame, or a picture, on top of the page.
use crate::{drawn::*, lock, objects::Picture, Doc, Rect, Restyle};
use anyhow::{bail, Context, Result};
use image::{DynamicImage, ImageDecoder, ImageReader};
use lopdf::{dictionary, text_string, Dictionary};
use serde::Deserialize;
use std::io::Cursor;

#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum SealLook {
    /// A thick line around the words.
    Frame,
    /// A thick and a thin line.
    Double,
    /// Light words on colour.
    Solid,
}

#[derive(Deserialize, Debug, Clone)]
pub struct Seal {
    pub title: String,
    /// A smaller line below, such as a date and a name.
    #[serde(default)]
    pub line: String,
    pub color: [u8; 3],
    pub look: SealLook,
}

/// Longest side of a picture that is kept as a stamp.
const LARGEST: u32 = 900;

/// A frame with round corners.
fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> String {
    let k = r * 0.4477;
    let (x1, y1) = (x + w, y + h);
    format!(
        "{:.2} {y:.2} m {:.2} {y:.2} l {:.2} {y:.2} {x1:.2} {:.2} {x1:.2} {:.2} c {x1:.2} {:.2} l {x1:.2} {:.2} {:.2} {y1:.2} {:.2} {y1:.2} c {:.2} {y1:.2} l {:.2} {y1:.2} {x:.2} {:.2} {x:.2} {:.2} c {x:.2} {:.2} l {x:.2} {:.2} {:.2} {y:.2} {:.2} {y:.2} c h ",
        x + r, x1 - r, x1 - k, y + k, y + r, y1 - r, y1 - k, x1 - k, x1 - r, x + r, x + k, y1 - k, y1 - r, y + r, y + k, x + k, x + r
    )
}

impl Doc {
    /// Puts a stamp with its middle at a point, moved if needed so that it is on the page. Returns where it is.
    pub fn add_stamp(&mut self, page: usize, at: (f32, f32), stamp: &Seal) -> Result<Rect> {
        let title = stamp.title.trim();
        if title.is_empty() {
            bail!("A stamp needs some words.");
        }
        let ink = if stamp.look == SealLook::Solid { [255; 3] } else { stamp.color };
        let style = |size, bold| Restyle { size: Some(size), bold: Some(bold), color: Some(ink), ..Restyle::default() };
        let big = self.words(title, 2000.0, &style(22.0, true))?;
        let small = match stamp.line.trim() {
            "" => None,
            t => Some(self.words(t, 2000.0, &style(9.0, false))?),
        };
        let ((w1, h1), (w2, h2)) = (big.size(), small.as_ref().map_or((0.0, 0.0), |s| s.size()));
        let (w, h) = (w1.max(w2) + 26.0, h1 + h2 + if small.is_some() { 15.0 } else { 12.0 });
        let mut ops = match stamp.look {
            SealLook::Solid => format!("{} rg {}f ", rgb(stamp.color), rounded(0.0, 0.0, w, h, 6.0)),
            look => {
                let mut s = format!("{} RG 2.5 w {}S ", rgb(stamp.color), rounded(1.25, 1.25, w - 2.5, h - 2.5, 6.0));
                if look == SealLook::Double {
                    s += &format!("0.8 w {}S ", rounded(4.5, 4.5, w - 9.0, h - 9.0, 3.5));
                }
                s
            }
        };
        ops += &big.show("T", ((w - w1) / 2.0, if small.is_some() { h2 + 7.5 } else { 5.0 }));
        if let Some(s) = &small {
            ops += &s.show("L", ((w - w2) / 2.0, 7.5));
        }
        let said = [title, stamp.line.trim()].iter().filter(|s| !s.is_empty()).copied().collect::<Vec<_>>().join(", ");
        self.press(page, at, (w, h), &said, |f| {
            let mut x = dictionary! { "T" => big.put(f)? };
            if let Some(s) = small {
                x.set("L", s.put(f)?);
            }
            Ok((ops, x))
        })
    }
    /// Uses a PNG or JPEG as a stamp, `width` points wide.
    pub fn add_picture_stamp(&mut self, page: usize, at: (f32, f32), width: f32, data: &[u8]) -> Result<Rect> {
        let pic = Picture::read(data)?;
        let (pw, ph) = self.geo(page)?.size();
        let k = (width / pic.w).min(pw / pic.w).min(ph / pic.h);
        let (w, h) = (pic.w * k, pic.h * k);
        let mut t = self.blank_sheet(w, h)?;
        let whole = Rect { x: 0.0, y: 0.0, w, h };
        t.place(0, &pic, whole)?;
        let drawn = Drawn::of(&mut t, whole)?;
        let ops = drawn.show("T", (0.0, 0.0));
        self.press(page, at, (w, h), "", |f| Ok((ops, dictionary! { "T" => drawn.put(f)? })))
    }
    fn press(&mut self, page: usize, at: (f32, f32), size: (f32, f32), said: &str, draw: impl FnOnce(&mut lopdf::Document) -> Result<(String, Dictionary)>) -> Result<Rect> {
        self.change("Add stamp", lock::COMMENT, |d| {
            let geo = d.geo(page)?;
            let (pw, ph) = geo.size();
            // A stamp that is larger than the page is made smaller.
            let k = (pw / size.0).min(ph / size.1).min(1.0);
            let (w, h) = (size.0 * k, size.1 * k);
            let rect = Rect { x: (at.0 - w / 2.0).clamp(0.0, pw - w), y: (at.1 - h / 2.0).clamp(0.0, ph - h), w, h };
            let mut x = dictionary! { "Subtype" => "Stamp", "Rect" => Frame { rect, geo }.place(), "Subj" => text_string("Stamp") };
            if !said.is_empty() {
                x.set("Contents", text_string(said));
            }
            d.sign_off(&mut x, true);
            d.surgery(|f| {
                let (ops, parts) = draw(f)?;
                let whole = Frame { rect: Rect { w: size.0, h: size.1, ..rect }, geo };
                x.set("AP", whole.picture(f, ops, dictionary! { "XObject" => parts }));
                hang(f, page, x)
            })?;
            Ok(rect)
        })
    }
}

/// Makes a picture ready to be kept as a stamp: upright, not too large, as PNG. Returns its width and height too.
pub fn stamp_picture(data: &[u8]) -> Result<(Vec<u8>, u32, u32)> {
    Picture::read(data)?;
    let unreadable = "This picture could not be read. Use a PNG, JPEG, WebP, GIF, BMP or TIFF file.";
    let mut r = ImageReader::new(Cursor::new(data)).with_guessed_format()?.into_decoder().context(unreadable)?;
    let turn = r.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let mut i = DynamicImage::from_decoder(r).context(unreadable)?;
    i.apply_orientation(turn);
    if i.width().max(i.height()) > LARGEST {
        i = i.resize(LARGEST, LARGEST, image::imageops::FilterType::Triangle);
    }
    let mut out = Cursor::new(vec![]);
    i.write_to(&mut out, image::ImageFormat::Png)?;
    Ok((out.into_inner(), i.width(), i.height()))
}

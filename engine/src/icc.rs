//! Colour profiles made here, from public numbers and from the way this program shows print colours.
use crate::Engine;
use anyhow::{bail, Result};

fn tag_text(kind: &[u8; 4], text: &str) -> Vec<u8> {
    let mut b = [&kind[..], &[0; 4]].concat();
    if kind == b"desc" {
        b.extend((text.len() as u32 + 1).to_be_bytes());
        b.extend(text.bytes());
        // No text in other scripts: its language, its length, a Macintosh code, a length and 67 blank bytes.
        b.extend([0; 1 + 4 + 4 + 2 + 1 + 67]);
    } else {
        b.extend(text.bytes());
        b.push(0);
    }
    b
}
fn fixed(v: f64) -> [u8; 4] {
    ((v * 65536.0).round() as i32).to_be_bytes()
}
fn xyz(v: [f64; 3]) -> Vec<u8> {
    [&b"XYZ \0\0\0\0"[..], &v.map(fixed).concat()].concat()
}
/// The white of paper under the usual light, which all profiles refer to.
const WHITE: [f64; 3] = [0.9642, 1.0, 0.8249];
const RIGHTS: &str = "No copyright, use freely";

fn profile(class: &[u8; 4], space: &[u8; 4], links: &[u8; 4], parts: &[(&[u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut head = vec![0u8; 128];
    // Version 2.1, which every program and every level of the standard accepts.
    head[8..12].copy_from_slice(&[2, 0x10, 0, 0]);
    head[12..16].copy_from_slice(class);
    head[16..20].copy_from_slice(space);
    head[20..24].copy_from_slice(links);
    for (i, v) in [2026u16, 1, 1, 0, 0, 0].iter().enumerate() {
        head[24 + 2 * i..26 + 2 * i].copy_from_slice(&v.to_be_bytes());
    }
    head[36..40].copy_from_slice(b"acsp");
    head[68..80].copy_from_slice(&WHITE.map(fixed).concat());
    let mut table = (parts.len() as u32).to_be_bytes().to_vec();
    let mut data: Vec<u8> = vec![];
    let start = 128 + 4 + 12 * parts.len();
    let mut had: Vec<(&[u8], usize)> = vec![];
    for (name, d) in parts {
        // Equal parts, such as the three curves, are stored once.
        let at = had.iter().find(|h| h.0 == d).map(|h| h.1).unwrap_or_else(|| {
            let at = start + data.len();
            data.extend(d);
            data.resize(data.len().next_multiple_of(4), 0);
            at
        });
        had.push((d, at));
        table.extend(*name);
        table.extend((at as u32).to_be_bytes());
        table.extend((d.len() as u32).to_be_bytes());
    }
    let mut out = [head, table, data].concat();
    let n = out.len() as u32;
    out[..4].copy_from_slice(&n.to_be_bytes());
    out
}

fn linear(v: f64) -> f64 {
    if v <= 0.04045 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) }
}
/// The colours of screens, sRGB as IEC 61966-2-1 describes it, seen under the light of the reference white.
const RED: [f64; 3] = [0.43607, 0.22249, 0.01392];
const GREEN: [f64; 3] = [0.38515, 0.71687, 0.09708];
const BLUE: [f64; 3] = [0.14307, 0.06061, 0.71410];

pub(crate) fn srgb() -> Vec<u8> {
    let mut curve = b"curv\0\0\0\0".to_vec();
    curve.extend(1024u32.to_be_bytes());
    curve.extend((0..1024).flat_map(|i| ((linear(i as f64 / 1023.0) * 65535.0).round() as u16).to_be_bytes()));
    profile(b"mntr", b"RGB ", b"XYZ ", &[
        (b"desc", tag_text(b"desc", "sRGB colours (IEC 61966-2-1)")),
        (b"cprt", tag_text(b"text", RIGHTS)),
        (b"wtpt", xyz([0.95045, 1.0, 1.08905])),
        (b"rXYZ", xyz(RED)),
        (b"gXYZ", xyz(GREEN)),
        (b"bXYZ", xyz(BLUE)),
        (b"rTRC", curve.clone()),
        (b"gTRC", curve.clone()),
        (b"bTRC", curve),
    ])
}
fn lab(rgb: [u8; 3]) -> [f64; 3] {
    let c = rgb.map(|v| linear(v as f64 / 255.0));
    let f = |i: usize| {
        let t = (RED[i] * c[0] + GREEN[i] * c[1] + BLUE[i] * c[2]) / WHITE[i];
        if t > 216.0 / 24389.0 { t.cbrt() } else { (24389.0 / 27.0 * t + 16.0) / 116.0 }
    };
    let (x, y, z) = (f(0), f(1), f(2));
    [116.0 * y - 16.0, 500.0 * (x - y), 200.0 * (y - z)]
}

/// How many steps of each ink the table for print colours has.
const STEPS: usize = 9;

impl Engine {
    /// A profile for the four print colours that gives exactly the colours in which they are shown here.
    pub(crate) fn print_colours(&self) -> Result<Vec<u8>> {
        let level = |i: usize| i as f32 / (STEPS - 1) as f32;
        let n = STEPS * STEPS;
        // Every mixture as a square of four dots, so that its middle is only that colour.
        let mut ops = String::new();
        for i in 0..n * n {
            let ink = [i / (n * STEPS), i / n % STEPS, i / STEPS % STEPS, i % STEPS].map(|v| format!("{:.4}", level(v)));
            ops += &format!("{} k {} {} 4 4 re f\n", ink.join(" "), i % n * 4, i / n * 4);
        }
        let side = (n * 4) as i64;
        let mut d = lopdf::Document::with_version("1.7");
        let c = d.add_object(lopdf::Stream::new(lopdf::Dictionary::new(), ops.into_bytes()));
        let root = d.new_object_id();
        let p = d.add_object(lopdf::dictionary! { "Type" => "Page", "Parent" => root, "MediaBox" => vec![0.into(), 0.into(), side.into(), side.into()], "Contents" => c, "Resources" => lopdf::Dictionary::new() });
        d.set_object(root, lopdf::dictionary! { "Type" => "Pages", "Count" => 1, "Kids" => vec![p.into()] });
        let cat = d.add_object(lopdf::dictionary! { "Type" => "Catalog", "Pages" => root });
        d.trailer.set("Root", cat);
        let (w, _, px) = self.open_bytes(crate::file::save(&mut d)?, None)?.render(0, 1.0, None)?;
        if w as i64 != side {
            bail!("The table of print colours could not be made.");
        }
        let mut lut = b"mft2\0\0\0\0".to_vec();
        lut.extend([4, 3, STEPS as u8, 0]);
        lut.extend([1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0].map(fixed).concat());
        lut.extend([2u16, 2].iter().flat_map(|v| v.to_be_bytes()));
        // Straight lines before and after the table.
        lut.extend([0u16, 65535].repeat(4).iter().flat_map(|v| v.to_be_bytes()));
        for i in 0..n * n {
            // The page begins at the bottom, the picture at the top.
            let (x, y) = (i % n * 4 + 2, side as usize - 1 - (i / n * 4 + 2));
            let at = (y * w as usize + x) * 4;
            let [l, a, b] = lab([px[at], px[at + 1], px[at + 2]]);
            for v in [l * 652.8, (a + 128.0) * 256.0, (b + 128.0) * 256.0] {
                lut.extend((v.round().clamp(0.0, 65535.0) as u16).to_be_bytes());
            }
        }
        lut.extend([0u16, 65535].repeat(3).iter().flat_map(|v| v.to_be_bytes()));
        Ok(profile(b"scnr", b"CMYK", b"Lab ", &[
            (b"desc", tag_text(b"desc", "Print colours as Quillfold shows them")),
            (b"cprt", tag_text(b"text", RIGHTS)),
            (b"wtpt", xyz(WHITE)),
            (b"A2B0", lut),
        ]))
    }
    /// One of the fonts that every PDF program has to know, as the data that PDFium draws it with.
    pub(crate) fn usual_font(&self, name: &str) -> Option<Vec<u8>> {
        let name = std::ffi::CString::new(name).ok()?;
        unsafe {
            let doc = self.p.FPDF_CreateNewDocument();
            let f = self.p.FPDFText_LoadStandardFont(doc, name.as_ptr());
            let mut out = None;
            if !f.is_null() {
                let mut n = 0;
                if self.p.FPDFFont_GetFontData(f, std::ptr::null_mut(), 0, &mut n) != 0 && n > 0 {
                    let mut b = vec![0u8; n];
                    if self.p.FPDFFont_GetFontData(f, b.as_mut_ptr(), n, &mut n) != 0 {
                        out = Some(b);
                    }
                }
                self.p.FPDFFont_Close(f);
            }
            self.p.FPDF_CloseDocument(doc);
            out
        }
    }
}

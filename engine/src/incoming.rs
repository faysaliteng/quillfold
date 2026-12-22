//! New documents: from files of other kinds, from pictures, empty ones and ones from a pattern.
use crate::helper::{system_picture, OFFICE};
use crate::objects::Picture;
use crate::{Doc, Engine, Paper, Rect, Source};
use anyhow::{bail, Context, Result};
use std::path::Path;

/// How a file becomes a PDF.
#[derive(Clone, Copy, PartialEq)]
pub enum Way {
    Pdf,
    Picture,
    /// Set by Quillfold itself.
    Set(Source),
    /// Read by an office program. See `Helper`.
    Office,
}
impl Way {
    pub fn of(path: &Path) -> Option<Way> {
        let e = path.extension()?.to_string_lossy().to_ascii_lowercase();
        Some(match e.as_str() {
            "pdf" => Way::Pdf,
            "png" | "jpg" | "jpeg" | "jfif" | "gif" | "bmp" | "webp" | "tif" | "tiff" | "heic" | "heif" => Way::Picture,
            _ if OFFICE.contains(&e.as_str()) => Way::Office,
            _ => Way::Set(Source::from_ending(&e)?),
        })
    }
}
/// What an empty page has on it.
#[derive(Clone, Copy, PartialEq, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Pattern {
    Empty,
    Lined,
    Grid,
    Dots,
    Letter,
    Invoice,
}

/// The pages of a TIFF file, each as a file of its own. Other pictures come back as they are.
fn picture_pages(data: Vec<u8>) -> Vec<Vec<u8>> {
    let little = match data.get(..4) {
        Some([b'I', b'I', 42, 0]) => true,
        Some([b'M', b'M', 0, 42]) => false,
        _ => return vec![data],
    };
    let number = |at: usize, n: usize| {
        let b = data.get(at..at.checked_add(n)?)?;
        Some(if little { b.iter().rev().fold(0, |a, b| a << 8 | *b as usize) } else { b.iter().fold(0, |a, b| a << 8 | *b as usize) })
    };
    // Each page has a list of facts, which ends with the place of the next one.
    let mut starts: Vec<usize> = vec![];
    let mut at = number(4, 4);
    while let Some(a) = at.filter(|a| *a > 0 && !starts.contains(a) && starts.len() < 2000) {
        let Some(n) = number(a, 2) else { break };
        // A small preview of another page is not a page.
        let preview = (0..n).any(|i| number(a + 2 + i * 12, 2) == Some(254) && number(a + 10 + i * 12, 4).is_some_and(|v| v & 1 == 1));
        if !preview {
            starts.push(a);
        }
        at = number(a + 2 + n * 12, 4);
    }
    if starts.len() < 2 {
        return vec![data];
    }
    // A reader looks at the first page only, so each copy names another page as the first.
    starts.iter().map(|&s| {
        let mut d = data.clone();
        d[4..8].copy_from_slice(&if little { (s as u32).to_le_bytes() } else { (s as u32).to_be_bytes() });
        d
    }).collect()
}

/// Reads a file with a picture, or with several pages of pictures.
pub fn read_pictures(path: &Path) -> Result<Vec<Vec<u8>>> {
    let ending = path.extension().unwrap_or_default().to_string_lossy().to_ascii_lowercase();
    let data = if matches!(ending.as_str(), "heic" | "heif") { system_picture(path)? } else { std::fs::read(path).with_context(|| format!("Could not read {}", path.display()))? };
    Ok(picture_pages(data))
}

impl Engine {
    /// Makes a document of a file that needs no help from other programs.
    pub fn read_file(&self, path: &Path, password: Option<&str>, paper: &Paper) -> Result<Doc> {
        match Way::of(path) {
            Some(Way::Pdf) => self.open(path, password),
            Some(Way::Set(kind)) => {
                let data = std::fs::read(path).with_context(|| format!("Could not read {}", path.display()))?;
                self.typeset(kind, &crate::read_text(&data), path.parent(), paper)
            }
            Some(Way::Picture) => self.from_pictures(&read_pictures(path)?, paper),
            _ => bail!("Files of this kind cannot be turned into a PDF."),
        }
    }
    /// Each picture gets a page of its own. The paper is turned to the shape of the picture.
    pub fn from_pictures(&self, pictures: &[Vec<u8>], paper: &Paper) -> Result<Doc> {
        let mut out: Option<Doc> = None;
        for data in pictures {
            let f = Picture::read(data)?;
            let (a, b) = (paper.w.min(paper.h), paper.w.max(paper.h));
            let (w, h) = if f.w > f.h { (b, a) } else { (a, b) };
            let m = paper.edge.clamp(0.0, a / 3.0);
            let k = ((w - 2.0 * m) / f.w).min((h - 2.0 * m) / f.h);
            let at = Rect { x: (w - f.w * k) / 2.0, y: (h - f.h * k) / 2.0, w: f.w * k, h: f.h * k };
            let i = out.as_ref().map_or(0, Doc::page_count);
            let d = match &mut out {
                Some(d) => {
                    d.new_page(i, w, h)?;
                    d
                }
                None => out.insert(self.blank(w, h)?),
            };
            d.place(i, &f, at)?;
        }
        let mut d = out.context("This picture has no pages.")?;
        d.raw.drop_pages();
        d.raw.clean = false;
        Ok(d)
    }
    /// A new document with empty pages, or pages with a pattern.
    pub fn new_doc(&self, w: f32, h: f32, pages: usize, pattern: Pattern) -> Result<Doc> {
        if !(36.0..=14400.0).contains(&w) || !(36.0..=14400.0).contains(&h) {
            bail!("A page has to be between 0.5 and 200 inches wide and high.");
        }
        if let Pattern::Letter | Pattern::Invoice = pattern {
            let text = if pattern == Pattern::Letter { include_str!("letter.html") } else { include_str!("invoice.html") };
            return self.typeset(Source::Html, text, None, &Paper { w, h, size: 11.0, ..Paper::default() });
        }
        let mut d = self.blank(w, h)?;
        for i in 1..pages.clamp(1, 1000) {
            d.new_page(i, w, h)?;
        }
        if pattern != Pattern::Empty {
            let art = art(w, h, pattern);
            d.raw.drop_pages();
            d.surgery(|f| {
                let pages: Vec<_> = f.page_iter().collect();
                let id = f.add_object(lopdf::Stream::new(lopdf::Dictionary::new(), art.into_bytes()));
                for p in pages {
                    f.get_dictionary_mut(p)?.set("Contents", id);
                }
                Ok(())
            })?;
        }
        Ok(d)
    }
}
impl Doc {
    /// Forgets how the document was made, and gives it a name until it is saved. `keep` says that closing it would lose something.
    pub fn as_new(mut self, name: &str, keep: bool) -> Doc {
        self.path = None;
        self.name = Some(name.into());
        self.undo.clear();
        self.redo.clear();
        self.rev = keep as u64;
        self.saved_rev = 0;
        self.next_rev = 2;
        self
    }
}

/// Lines, squares or dots, drawn from the middle outwards so that the edges are even.
fn art(w: f32, h: f32, pattern: Pattern) -> String {
    const MM: f32 = 72.0 / 25.4;
    let mut s = String::from("q\n");
    let step = if pattern == Pattern::Lined { 8.0 } else { 5.0 } * MM;
    let margin = 10.0 * MM;
    let places = |len: f32| {
        let n = ((len - 2.0 * margin) / step).floor().max(1.0);
        let first = (len - n * step) / 2.0;
        (0..=n as usize).map(|i| first + i as f32 * step).collect::<Vec<_>>()
    };
    let (xs, ys) = (places(w), places(h));
    let (l, r, b, t) = (xs[0], xs[xs.len() - 1], ys[0], ys[ys.len() - 1]);
    match pattern {
        Pattern::Lined => {
            s += "0.6 w 0.72 0.79 0.88 RG\n";
            // Room for a heading above the first line.
            ys.iter().filter(|y| **y < h - 26.0 * MM).for_each(|y| s += &format!("0 {y:.2} m {w:.2} {y:.2} l\n"));
            s += &format!("S\n0.9 0.6 0.6 RG\n{0:.2} 0 m {0:.2} {h:.2} l\nS\n", 25.0 * MM);
        }
        Pattern::Grid => {
            s += "0.4 w 0.76 0.81 0.88 RG\n";
            xs.iter().for_each(|x| s += &format!("{x:.2} {b:.2} m {x:.2} {t:.2} l\n"));
            ys.iter().for_each(|y| s += &format!("{l:.2} {y:.2} m {r:.2} {y:.2} l\n"));
            s += "S\n";
        }
        _ => {
            // A line without length and with round ends is a dot.
            s += "1 J 1.1 w 0.62 0.67 0.75 RG\n";
            ys.iter().for_each(|y| xs.iter().for_each(|x| s += &format!("{x:.2} {y:.2} m {x:.2} {y:.2} l\n")));
            s += "S\n";
        }
    }
    s + "Q\n"
}

//! Builds small PDFs in code, and reads results with tools that do not share code with the engine.
#![allow(dead_code)]
#[path = "../common/mod.rs"]
mod common;
pub use common::*;
pub use engine::*;
pub use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

pub fn r(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}
pub fn open(b: &[u8]) -> Doc {
    eng().open_bytes(b.to_vec(), None).unwrap()
}
pub fn close(a: Rect, b: Rect, d: f32) -> bool {
    (a.x - b.x).abs() <= d && (a.y - b.y).abs() <= d && (a.x + a.w - b.x - b.w).abs() <= d && (a.y + a.h - b.y - b.h).abs() <= d
}

/// A document under construction. Each page gets content, resources and more keys.
pub struct Mk {
    pub d: Document,
    pub root: ObjectId,
    pub pages: Vec<ObjectId>,
}
impl Mk {
    pub fn new() -> Mk {
        let mut d = Document::with_version("1.7");
        let root = d.new_object_id();
        Mk { d, root, pages: vec![] }
    }
    pub fn page(&mut self, content: &str, res: Dictionary, more: Dictionary) -> ObjectId {
        let c = self.d.add_object(Stream::new(dictionary! {}, content.as_bytes().to_vec()));
        let mut p = dictionary! { "Type" => "Page", "Parent" => self.root, "MediaBox" => ints(&[0, 0, 612, 792]), "Contents" => c, "Resources" => res };
        put(&mut p, &more);
        let id = self.d.add_object(p);
        self.pages.push(id);
        id
    }
    pub fn stream(&mut self, dict: Dictionary, data: &[u8]) -> ObjectId {
        self.d.add_object(Stream::new(dict, data.to_vec()))
    }
    pub fn form(&mut self, more: Dictionary, content: &str) -> ObjectId {
        let mut dict = dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => ints(&[0, 0, 612, 792]) };
        put(&mut dict, &more);
        self.stream(dict, content.as_bytes())
    }
    pub fn done(self) -> Vec<u8> {
        self.done_with(dictionary! {}, dictionary! {})
    }
    pub fn done_with(mut self, catalog: Dictionary, info: Dictionary) -> Vec<u8> {
        let kids: Vec<Object> = self.pages.iter().map(|&p| p.into()).collect();
        self.d.objects.insert(self.root, dictionary! { "Type" => "Pages", "Count" => kids.len() as i64, "Kids" => kids }.into());
        let mut c = dictionary! { "Type" => "Catalog", "Pages" => self.root };
        put(&mut c, &catalog);
        let c = self.d.add_object(c);
        self.d.trailer.set("Root", c);
        let i = self.d.add_object(info);
        self.d.trailer.set("Info", i);
        let mut out = vec![];
        self.d.save_to(&mut out).unwrap();
        out
    }
}
fn put(to: &mut Dictionary, more: &Dictionary) {
    more.iter().for_each(|(k, v)| to.set(k.clone(), v.clone()));
}
pub fn ints(v: &[i64]) -> Object {
    Object::Array(v.iter().map(|&i| i.into()).collect())
}
pub fn helv() -> Dictionary {
    dictionary! { "Font" => dictionary! { "F1" => dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding" } } }
}
/// One page with this content, Helvetica as /F1, and more page keys.
pub fn one(content: &str, more: Dictionary) -> Vec<u8> {
    let mut m = Mk::new();
    m.page(content, helv(), more);
    m.done()
}
pub fn text_at(x: i32, y: i32, s: &str) -> String {
    format!("BT /F1 12 Tf {x} {y} Td ({s}) Tj ET\n")
}

pub fn file(bytes: &[u8], ext: &str) -> PathBuf {
    static N: AtomicUsize = AtomicUsize::new(0);
    let dir = root().join("tmp/t");
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join(format!("{}-{}.{ext}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    std::fs::write(&f, bytes).unwrap();
    f
}
/// Runs a program on the bytes, and returns what it prints.
pub fn tool(name: &str, before: &[&str], bytes: &[u8], after: &[&str]) -> Vec<u8> {
    let f = file(bytes, "pdf");
    let o = Command::new(name).args(before).arg(&f).args(after).output().unwrap_or_else(|e| panic!("{name} is needed for the tests (brew install poppler qpdf): {e}"));
    std::fs::remove_file(&f).ok();
    // Poppler for Windows says at every start which of the usual fonts are not on the computer.
    let err: String = String::from_utf8_lossy(&o.stderr).lines().filter(|l| !l.contains("No display font for") && !l.contains("Couldn't find a font for")).collect();
    assert!(o.status.success() && !err.contains("Error"), "{name}: {err}");
    o.stdout
}
pub fn poppler_text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(&tool("pdftotext", &["-layout"], bytes, &["-"])).into()
}
pub struct Pic {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}
impl Pic {
    pub fn at(&self, x: f32, y: f32) -> [u8; 3] {
        let i = (y as usize * self.w + x as usize) * 3;
        self.px[i..i + 3].try_into().unwrap()
    }
    /// Pixels of about this colour in an area.
    pub fn count(&self, a: Rect, c: [u8; 3]) -> usize {
        let mut n = 0;
        for y in a.y as usize..((a.y + a.h) as usize).min(self.h) {
            for x in a.x as usize..((a.x + a.w) as usize).min(self.w) {
                n += like(self.at(x as f32, y as f32), c) as usize;
            }
        }
        n
    }
}
pub fn like(a: [u8; 3], b: [u8; 3]) -> bool {
    (0..3).all(|i| a[i].abs_diff(b[i]) < 40)
}
/// A page drawn by poppler, one pixel per point.
pub fn poppler(bytes: &[u8], page: usize) -> Pic {
    let n = (page + 1).to_string();
    let o = tool("pdftoppm", &["-r", "72", "-cropbox", "-f", &n, "-l", &n], bytes, &[]);
    let mut at = 0;
    let mut word = || {
        let s = at;
        while !o[at].is_ascii_whitespace() { at += 1 }
        at += 1;
        String::from_utf8_lossy(&o[s..at - 1]).into_owned()
    };
    assert_eq!(word(), "P6");
    let (w, h) = (word().parse().unwrap(), word().parse().unwrap());
    word();
    Pic { w, h, px: o[at..].to_vec() }
}
pub fn engine_pic(d: &mut Doc, page: usize) -> Pic {
    let (w, h, px) = d.render(page, 1.0, None).unwrap();
    Pic { w: w as _, h: h as _, px: px.chunks_exact(4).flat_map(|c| [c[0], c[1], c[2]]).collect() }
}

/// Every place where a text can be found in a file: raw, in decompressed streams, hex, UTF-16, and split over text operators.
pub fn leaks(bytes: &[u8], secret: &str) -> Vec<String> {
    let mut out = vec![];
    let be: Vec<u8> = secret.encode_utf16().flat_map(|u| u.to_be_bytes()).collect();
    let le: Vec<u8> = secret.encode_utf16().flat_map(|u| u.to_le_bytes()).collect();
    let hex = |b: &[u8]| b.iter().map(|b| format!("{b:02x}")).collect::<String>().into_bytes();
    let forms = [secret.as_bytes().to_vec(), be.clone(), le, hex(secret.as_bytes()), hex(&be)];
    let mut look = |place: String, b: &[u8]| {
        let low = b.to_ascii_lowercase();
        for (i, f) in forms.iter().enumerate() {
            if low.windows(f.len()).any(|w| w == f.to_ascii_lowercase()) {
                out.push(format!("{place} (form {i})"));
            }
        }
    };
    look("raw file".into(), bytes);
    let d = Document::load_mem(bytes).unwrap();
    let mut n = 0;
    for (id, o) in &d.objects {
        walk(o, &mut |s| look(format!("string in {id:?}"), s));
        if let Object::Stream(s) = o {
            n += 1;
            let data = s.get_plain_content().unwrap_or_else(|_| s.content.clone());
            look(format!("stream {id:?}"), &data);
            if !s.dict.has_type(b"XRef") && !s.dict.has(b"Width") && !s.dict.has(b"Length1") {
                look(format!("shown text in {id:?}"), &shown(&data));
            }
        }
    }
    assert!(n > 0 || d.objects.len() > 1);
    out
}
pub fn walk(o: &Object, f: &mut dyn FnMut(&[u8])) {
    match o {
        Object::String(s, _) => f(s),
        Object::Array(a) => a.iter().for_each(|o| walk(o, f)),
        Object::Dictionary(d) => d.iter().for_each(|(_, o)| walk(o, f)),
        Object::Stream(s) => s.dict.iter().for_each(|(_, o)| walk(o, f)),
        _ => {}
    }
}
/// The bytes of all strings in a content stream, joined.
pub fn shown(data: &[u8]) -> Vec<u8> {
    let mut out = vec![];
    let Ok(c) = lopdf::content::Content::decode(data) else { return out };
    for o in c.operations {
        for a in &o.operands {
            walk(a, &mut |s| out.extend_from_slice(s));
        }
    }
    out
}
pub fn load(b: &[u8]) -> Document {
    Document::load_mem(b).unwrap()
}

//! Finds lines and paragraphs on a page, and rewrites them with new text.
use crate::fonts::{Glyph, Look, Subset};
use crate::surgery::{Act, Addr};
use crate::{ffi::*, Doc, Geo, Rect, P};
use anyhow::{bail, Result};
use fontdb::ID;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::ops::Range;

#[path = "copy.rs"]
mod copy;
pub(crate) use copy::Sample;
#[path = "find.rs"]
mod find;
#[path = "flow.rs"]
mod flow;
#[path = "rich.rs"]
mod rich;
#[path = "translate.rs"]
mod translate;
pub(crate) use find::Searched;
pub use find::*;
pub use flow::*;
pub use rich::*;
pub use translate::{Left, NewWording, Wording};

#[derive(Clone, Copy, Debug)]
pub(crate) struct Ch {
    u: char,
    /// Position along and across the writing direction.
    s: f32,
    t: f32,
    adv: f32,
    obj: usize,
    /// A space that the page shows only as a gap.
    gap: bool,
    /// Place in the reading order of the page, and whether PDFium saw a word end before it.
    seq: i32,
    apart: bool,
    /// Box of the drawn shape around the origin, for font size 1. Only for level text.
    ink: Ink,
}

type Ink = Option<[f32; 4]>;

/// How to write a character with a font of the document.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Code {
    Text(char),
    Number(u32),
}

#[derive(Clone, Debug)]
pub(crate) struct Obj {
    h: FPDF_PAGEOBJECT,
    font: FPDF_FONT,
    size: f32,
    m: [f32; 4],
    color: [u32; 4],
    mode: i32,
    look: Look,
    /// Has no outlines that could be used for new text.
    type3: bool,
    /// Further objects that draw parts of the same text, which PDFium reports only once.
    mates: Vec<FPDF_PAGEOBJECT>,
    chars: Vec<Ch>,
    rect: (f32, f32, f32, f32),
    /// What the window noted about the paragraph when it wrote this, and whether this is only its bullet or number.
    note: Option<Note>,
}

impl Obj {
    /// The size as seen on the page.
    fn eff(&self) -> f32 {
        self.size * self.m[2].hypot(self.m[3])
    }
    fn xscale(&self) -> f32 {
        self.m[0].hypot(self.m[1])
    }
    fn dir(&self) -> (f32, f32) {
        let l = self.xscale().max(1e-6);
        (self.m[0] / l, self.m[1] / l)
    }
    /// How wide the letters are drawn, compared to their height.
    fn wide(&self) -> f32 {
        self.xscale() / self.m[2].hypot(self.m[3]).max(1e-6)
    }
    fn is_mark(&self) -> bool {
        self.note.as_ref().is_some_and(|n| n.mark)
    }
}

#[derive(Clone, Debug)]
struct Line {
    objs: Vec<usize>,
    chars: Vec<Ch>,
    left: f32,
    right: f32,
    base: f32,
    size: f32,
    note: Option<Note>,
    /// The objects of the bullet or number in front of it.
    marks: Vec<usize>,
    /// The paragraph runs from right to left.
    rtl: bool,
    /// Some letters stand in another order than they are read.
    mixed: bool,
    /// Its brackets are stored as they are read, not as they look.
    turned: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Block {
    lines: Vec<Line>,
    dir: (f32, f32),
}

pub(crate) struct PageText {
    objs: Vec<Obj>,
    blocks: Vec<Block>,
}

/// One text object, for tools that only look at the text of a page.
pub(crate) struct TextRun {
    pub h: usize,
    /// Objects that draw parts of the same text.
    pub mates: Vec<usize>,
    pub text: String,
    /// Left, bottom, right, top on the page.
    pub rect: (f32, f32, f32, f32),
    pub size: f32,
    pub color: [u32; 4],
    pub bold: bool,
    /// Drawn without ink, as behind a scanned page.
    pub hidden: bool,
    pub block: usize,
    pub line: usize,
}
impl PageText {
    pub(crate) fn pieces(&self) -> Vec<TextRun> {
        let mut out = vec![];
        for (block, b) in self.blocks.iter().enumerate() {
            for (line, l) in b.lines.iter().enumerate() {
                for &o in &l.objs {
                    let x = &self.objs[o];
                    out.push(TextRun { h: x.h as usize, mates: x.mates.iter().map(|&m| m as usize).collect(), text: x.chars.iter().map(|c| c.u).collect(), rect: x.rect, size: x.eff(), color: x.color, bold: x.look.bold, hidden: x.mode == 3 || x.mode == 7, block, line });
                }
            }
        }
        out
    }
    /// The text of groups of objects, each in the order in which it is read. `of` says to which group an object belongs.
    pub(crate) fn as_read(&self, of: &HashMap<usize, i64>) -> HashMap<i64, String> {
        let mut out: HashMap<i64, (usize, String)> = HashMap::new();
        for (n, l) in self.blocks.iter().flat_map(|b| &b.lines).enumerate() {
            for c in &l.chars {
                let Some(g) = of.get(&(self.objs[c.obj].h as usize)) else { continue };
                let (line, t) = out.entry(*g).or_insert((n, String::new()));
                if *line != n && !t.ends_with(char::is_whitespace) {
                    t.push(' ');
                }
                *line = n;
                t.push(c.u);
            }
        }
        out.into_iter().map(|(g, (_, t))| (g, t)).collect()
    }
}

#[derive(Serialize, Debug, Clone)]
pub struct LineView {
    pub text: String,
    pub rect: Rect,
    /// Height of the baseline below the top of `rect`.
    pub base: f32,
    pub size: f32,
    pub family: String,
    pub serif: bool,
    pub mono: bool,
    pub bold: bool,
    pub italic: bool,
}

#[derive(Serialize, Debug, Clone)]
pub struct BlockView {
    pub id: usize,
    pub rect: Rect,
    /// Clockwise rotation on screen, in degrees.
    pub angle: f32,
    pub size: f32,
    pub color: [u8; 3],
    pub family: String,
    pub bold: bool,
    pub italic: bool,
    pub editable: bool,
    /// The number of the box, if it was written here.
    pub own: Option<u32>,
    pub lines: Vec<LineView>,
}

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct Restyle {
    pub family: Option<String>,
    pub size: Option<f32>,
    pub color: Option<[u8; 3]>,
    pub bold: Option<bool>,
    pub italic: Option<bool>,
}

impl Restyle {
    fn is_empty(&self) -> bool {
        self.family.is_none() && self.size.is_none() && self.color.is_none() && self.bold.is_none() && self.italic.is_none()
    }
}

#[derive(Serialize, Debug, Clone)]
pub struct Hit {
    pub page: usize,
    pub rects: Vec<Rect>,
}

/// A paragraph for a page that PDFium made itself.
#[derive(Clone, Debug, Default)]
pub(crate) struct Para {
    pub text: String,
    /// Its left edge, or its middle if it is centred.
    pub x: f32,
    pub width: f32,
    pub centred: bool,
    /// Room above it.
    pub gap: f32,
    pub style: Restyle,
}
/// A piece of a line as it is seen, without wide gaps, for turning pages into other kinds of files.
#[derive(Clone, Debug)]
pub(crate) struct Seg {
    pub x0: f32,
    pub x1: f32,
    /// Height of the baseline below the top of the page.
    pub base: f32,
    pub size: f32,
    /// Clockwise, in degrees. For text that is not level, `x0`, `x1` and `base` are the box and its lower edge.
    pub angle: f32,
    pub rect: Rect,
    pub chars: Vec<SegCh>,
}
#[derive(Clone, Debug)]
pub(crate) struct SegCh {
    pub u: char,
    pub x: f32,
    pub w: f32,
    /// How far it is raised above the line.
    pub rise: f32,
    pub face: usize,
}
/// How text looks.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Face {
    pub look: Look,
    pub size: f32,
    pub color: [u8; 3],
}

/// How one character of the new text is drawn.
#[derive(Clone, Debug, PartialEq)]
struct Style {
    obj: usize,
    size: f32,
    color: [u32; 4],
    look: Look,
    rise: f32,
    /// Uses the font of `obj` if none.
    face: Option<ID>,
    /// Width of the letters compared to their height.
    wide: f32,
    /// What was chosen to be added after every letter, and to spaces.
    track: Option<f32>,
    space: Option<f32>,
    /// The same as measured on the page, for letters that get new neighbours.
    loose: (f32, f32),
    under: Option<Rule>,
    strike: Option<Rule>,
}

/// A line under or through letters: its middle above the baseline and its height in parts of the font size.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Rule {
    pub off: f32,
    pub thick: f32,
    pub color: [u32; 4],
}

impl Style {
    /// As the object draws it.
    fn of(at: usize, o: &Obj) -> Style {
        Style { obj: at, size: o.eff(), color: o.color, look: o.look.clone(), rise: 0.0, face: None, wide: o.wide(), track: None, space: None, loose: (0.0, 0.0), under: None, strike: None }
    }
}

#[derive(Clone, Debug)]
struct NewCh {
    u: char,
    /// Where it was: line and index.
    old: Option<(usize, usize)>,
    style: Style,
}

fn median(mut v: Vec<f32>) -> f32 {
    v.sort_by(f32::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.0)
}

fn dummy_obj(look: Look, size: f32, color: [u32; 4], m: [f32; 4]) -> Obj {
    Obj { h: std::ptr::null_mut(), font: std::ptr::null_mut(), size, m, color, mode: 0, look, type3: false, mates: vec![], chars: vec![], rect: (0.0, 0.0, 0.0, 0.0), note: None }
}

/// The box of what a character draws, relative to its origin.
unsafe fn ink(p: P, tp: FPDF_TEXTPAGE, k: i32, x: f32, y: f32, size: f32) -> Ink {
    let (mut l, mut r, mut b, mut t) = (0.0, 0.0, 0.0, 0.0);
    (p.FPDFText_GetCharBox(tp, k, &mut l, &mut r, &mut b, &mut t) != 0 && size > 0.0).then(|| [l as f32 - x, b as f32 - y, r as f32 - x, t as f32 - y].map(|v| v / size))
}

/// Width of a letter for font size 1.
fn glyph_width(p: P, font: FPDF_FONT, u: char) -> Option<f32> {
    let mut w = 0.0;
    (unsafe { p.FPDFFont_GetGlyphWidth(font, u as u32, 1.0, &mut w) } != 0 && w > 0.0).then_some(w)
}

/// How far a letter written from left to right moves the next one on. `x` is where it starts and `size` its width scale.
/// PDFium's box also holds what the letter draws, and an italic f draws far beyond its own width.
unsafe fn advance(p: P, tp: FPDF_TEXTPAGE, k: i32, font: FPDF_FONT, u: char, x: f32, size: f32, loose: &FS_RECTF) -> f32 {
    let all = loose.right - loose.left;
    // A glyph that stands for several letters is as wide as its box, of which each letter gets a part.
    let me = k;
    let shared = |k: i32| {
        let (mut nx, mut ny) = (0.0, 0.0);
        k >= 0 && p.FPDFText_IsGenerated(tp, k) != 1 && p.FPDFText_GetTextObject(tp, k) == p.FPDFText_GetTextObject(tp, me) && p.FPDFText_GetCharOrigin(tp, k, &mut nx, &mut ny) != 0 && (nx as f32 - x).abs() < 0.001
    };
    if shared(k - 1) || shared(k + 1) {
        return all;
    }
    let (mut l, mut r, mut b, mut t) = (0.0, 0.0, 0.0, 0.0);
    if p.FPDFText_GetCharBox(tp, k, &mut l, &mut r, &mut b, &mut t) == 0 || r <= l || loose.right > r as f32 + 0.0005 * size {
        return all;
    }
    glyph_width(p, font, u).map(|w| w * size).filter(|w| *w <= all).unwrap_or(all)
}

pub(crate) fn font_look(p: P, font: FPDF_FONT) -> Look {
    unsafe {
        let mut b = vec![0u8; 256];
        let n = p.FPDFFont_GetBaseFontName(font, b.as_mut_ptr() as _, b.len() as _) as usize;
        let name = String::from_utf8_lossy(&b[..n.clamp(1, 256) - 1]).into_owned();
        Look::parse(&name, p.FPDFFont_GetFlags(font))
    }
}

/// Replaces text without regard to capital letters. Also returns how often.
fn swap(text: &str, find: &str, with: &str) -> (String, usize) {
    let low = |c: char| c.to_lowercase().next().unwrap_or(c);
    let (t, f): (Vec<char>, Vec<char>) = (text.chars().collect(), find.chars().map(low).collect());
    let (mut out, mut n, mut i) = (String::with_capacity(text.len()), 0, 0);
    while i < t.len() {
        if !f.is_empty() && t.len() - i >= f.len() && t[i..i + f.len()].iter().zip(&f).all(|(a, b)| low(*a) == *b) {
            out.push_str(with);
            (n, i) = (n + 1, i + f.len());
        } else {
            out.push(t[i]);
            i += 1;
        }
    }
    (out, n)
}

impl Doc {
    pub(crate) fn page_text(&mut self, i: usize) -> Result<PageText> {
        let page = self.raw.page(i)?;
        let p = self.p;
        let mut objs: Vec<Obj> = vec![];
        let mut index: HashMap<usize, usize> = HashMap::new();
        let mut parts: HashMap<(usize, usize), f32> = HashMap::new();
        let mut looks: HashMap<usize, (Look, bool)> = HashMap::new();
        unsafe {
            let tp = p.FPDFText_LoadPage(page);
            if tp.is_null() {
                bail!("The text of page {} could not be read.", i + 1);
            }
            let mut apart = true;
            let mut last = (usize::MAX, 0.0, 0.0, 0.0, 0.0);
            for k in 0..p.FPDFText_CountChars(tp) {
                if p.FPDFText_IsGenerated(tp, k) == 1 {
                    apart = true;
                    continue;
                }
                let u = match p.FPDFText_GetUnicode(tp, k) {
                    2 | 0xAD => '-',
                    0x200B => {
                        // A later part of joined letters. It adds to their width.
                        let o = index.get(&(p.FPDFText_GetTextObject(tp, k) as usize)).copied();
                        let mut r = FS_RECTF { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 };
                        p.FPDFText_GetLooseCharBox(tp, k, &mut r);
                        if let Some(o) = o {
                            let d = objs[o].dir();
                            *parts.entry((o, objs[o].chars.len())).or_insert(0.0) += (r.right - r.left) * d.0.abs() + (r.top - r.bottom) * d.1.abs();
                        }
                        continue;
                    }
                    u => match char::from_u32(u) {
                        Some(c) if c >= ' ' && c != '\u{200b}' && c != '\u{fffe}' && c != '\u{ffff}' => c,
                        _ => continue,
                    },
                };
                let h = p.FPDFText_GetTextObject(tp, k);
                if h.is_null() {
                    // In lines that run from right to left, PDFium does not say that such a space is its own.
                    apart |= u == ' ';
                    continue;
                }
                let o = match index.get(&(h as usize)) {
                    Some(&o) => o,
                    None => {
                        let mut m: FS_MATRIX = std::mem::zeroed();
                        p.FPDFText_GetMatrix(tp, k, &mut m);
                        let mut size = 0.0;
                        p.FPDFTextObj_GetFontSize(h, &mut size);
                        let mut c = [0u32, 0, 0, 255];
                        let [r, g, b, a] = &mut c;
                        p.FPDFPageObj_GetFillColor(h, r, g, b, a);
                        let font = p.FPDFTextObj_GetFont(h);
                        let (look, type3) = looks
                            .entry(font as usize)
                            .or_insert_with(|| {
                                let mut n = 0;
                                let ok = p.FPDFFont_GetFontData(font, std::ptr::null_mut(), 0, &mut n);
                                (font_look(p, font), ok == 0 || n == 0)
                            })
                            .clone();
                        objs.push(Obj { h, font, size, m: [m.a, m.b, m.c, m.d], color: c, mode: p.FPDFTextObj_GetTextRenderMode(h), look, type3, mates: vec![], chars: vec![], rect: (f32::MAX, f32::MAX, f32::MIN, f32::MIN), note: Note::of(p, h) });
                        index.insert(h as usize, objs.len() - 1);
                        objs.len() - 1
                    }
                };
                let (mut x, mut y) = (0.0f64, 0.0f64);
                p.FPDFText_GetCharOrigin(tp, k, &mut x, &mut y);
                let mut r = FS_RECTF { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 };
                p.FPDFText_GetLooseCharBox(tp, k, &mut r);
                let ob = &mut objs[o];
                let (dx, dy) = ob.dir();
                let (x, y) = (x as f32, y as f32);
                // All characters of one glyph can report the whole glyph as their box. Count it once.
                let again = last == (o, r.left, r.bottom, x, y);
                last = (o, r.left, r.bottom, x, y);
                let adv = if again { 0.0 } else if dx > 0.99 { advance(p, tp, k, ob.font, u, x, ob.size * ob.xscale(), &r) } else if dx.abs() > 0.99 { r.right - r.left } else if dy.abs() > 0.99 { r.top - r.bottom } else { glyph_width(p, ob.font, u).unwrap_or(0.5) * ob.size * ob.xscale() };
                ob.chars.push(Ch { u, s: x * dx + y * dy, t: -x * dy + y * dx, adv, obj: o, gap: false, seq: k, apart, ink: if dy == 0.0 && dx > 0.0 { ink(p, tp, k, x, y, ob.eff()) } else { None } });
                apart = false;
                ob.rect = (ob.rect.0.min(r.left), ob.rect.1.min(r.bottom), ob.rect.2.max(r.right), ob.rect.3.max(r.top));
            }
            p.FPDFText_ClosePage(tp);
        }
        self.find_mates(page, &mut objs);
        for (i, o) in objs.iter_mut().enumerate() {
            // Several characters of one glyph share an origin. Spread them so that they keep an order.
            let mut k = 0;
            if o.chars.iter().any(|c| crate::order::rtl(c.u)) {
                // In a line that runs from right to left a space is often said to be at the letter before it. The gap
                // between the letters shows where it really is.
                let inside = |c: &Ch, l: &Ch| c.u == ' ' && l.u != ' ' && c.s > l.s - 0.2 && c.s < l.s + 0.5 * l.adv;
                let stay: Vec<bool> = o.chars.iter().map(|c| !o.chars.iter().any(|l| inside(c, l))).collect();
                let mut stay = stay.into_iter();
                o.chars.retain(|_| stay.next().unwrap_or(true));
            }
            while k < o.chars.len() {
                let n = o.chars[k..].iter().take_while(|c| (c.s - o.chars[k].s).abs() < 0.001).count();
                let more = parts.get(&(i, k + n)).copied().unwrap_or(0.0);
                if n > 1 || more > 0.0 {
                    let s = o.chars[k].s;
                    // Glyphs can overlap, so the group ends at the latest where the next one starts.
                    let room = o.chars.get(k + n).map(|c| c.s - s).filter(|r| *r > 0.0).unwrap_or(f32::MAX);
                    let a = (o.chars[k..k + n].iter().map(|c| c.adv).sum::<f32>() + more).min(room) / n as f32;
                    for (j, c) in o.chars[k..k + n].iter_mut().enumerate() {
                        c.s = s + a * j as f32;
                        c.adv = a;
                    }
                }
                k += n;
            }
        }
        self.find_mates(page, &mut objs);
        let blocks = group(&objs);
        Ok(PageText { objs, blocks })
    }

    /// A word can carry one hidden text for all the objects that draw it.
    fn find_mates(&self, page: FPDF_PAGE, objs: &mut [Obj]) {
        let p = self.p;
        let label = |o: FPDF_PAGEOBJECT| unsafe {
            (0..p.FPDFPageObj_CountMarks(o)).map(|i| p.FPDFPageObj_GetMark(o, i as _)).rfind(|&m| p.FPDFPageObjMark_GetParamValueType(m, c"ActualText".as_ptr()) == FPDF_OBJECT_STRING as i32)
        };
        let known: HashMap<usize, usize> = objs.iter().enumerate().map(|(i, o)| (o.h as usize, i)).collect();
        let mut todo: Vec<Vec<FPDF_PAGEOBJECT>> = vec![unsafe { (0..p.FPDFPage_CountObjects(page)).map(|k| p.FPDFPage_GetObject(page, k)).collect() }];
        while let Some(list) = todo.pop() {
            let mut cur: Option<(FPDF_PAGEOBJECTMARK, Vec<FPDF_PAGEOBJECT>)> = None;
            let mut groups = vec![];
            for o in list {
                match unsafe { p.FPDFPageObj_GetType(o) } as u32 {
                    FPDF_PAGEOBJ_FORM => todo.push(unsafe { (0..p.FPDFFormObj_CountObjects(o)).map(|j| p.FPDFFormObj_GetObject(o, j as _)).collect() }),
                    FPDF_PAGEOBJ_TEXT => match (label(o), &mut cur) {
                        (Some(m), Some((c, v))) if m == *c => v.push(o),
                        (m, _) => {
                            groups.extend(cur.take());
                            cur = m.map(|m| (m, vec![o]));
                        }
                    },
                    _ => {}
                }
            }
            groups.extend(cur);
            for (_, g) in groups.into_iter().filter(|g| g.1.len() > 1) {
                let Some(&main) = g.iter().find_map(|o| known.get(&(*o as usize))) else { continue };
                let silent: Vec<_> = g.into_iter().filter(|o| !known.contains_key(&(*o as usize))).collect();
                let ob = &mut objs[main];
                let d = ob.dir();
                let mut end = f32::MIN;
                for &o in silent.iter().chain([&ob.h]) {
                    let (mut l, mut b, mut r, mut t) = (0.0, 0.0, 0.0, 0.0);
                    unsafe { p.FPDFPageObj_GetBounds(o, &mut l, &mut b, &mut r, &mut t) };
                    if r > l {
                        end = end.max(l * d.0 + b * d.1).max(r * d.0 + t * d.1);
                        ob.rect = (ob.rect.0.min(l), ob.rect.1.min(b), ob.rect.2.max(r), ob.rect.3.max(t));
                    }
                }
                let (s, n) = (ob.chars[0].s, ob.chars.len() as f32);
                if end > s {
                    for (k, c) in ob.chars.iter_mut().enumerate() {
                        c.adv = (end - s) / n;
                        c.s = s + c.adv * k as f32;
                    }
                }
                ob.mates = silent;
            }
        }
    }

    pub fn blocks(&mut self, page: usize) -> Result<Vec<BlockView>> {
        let geo = self.geo(page)?;
        let t = self.page_text(page)?;
        Ok(t.blocks.iter().enumerate().map(|(id, b)| b.view(id, &t.objs, &geo)).collect())
    }

    pub fn text(&mut self, page: usize) -> Result<String> {
        let t = self.page_text(page)?;
        Ok(t.blocks.iter().map(|b| b.text()).collect::<Vec<_>>().join("\n\n"))
    }

    pub fn search(&mut self, needle: &str) -> Result<Vec<Hit>> {
        self.search_in(0..self.page_count(), needle)
    }
    /// Searches some pages, so that the window can go through a long document step by step.
    pub fn search_in(&mut self, pages: Range<usize>, needle: &str) -> Result<Vec<Hit>> {
        let mut hits = vec![];
        if needle.trim().is_empty() {
            return Ok(hits);
        }
        let w = crate::wide(needle);
        for i in pages.start..pages.end.min(self.page_count()) {
            let geo = self.geo(i)?;
            let page = self.raw.page(i)?;
            let p = self.p;
            unsafe {
                let tp = p.FPDFText_LoadPage(page);
                let f = p.FPDFText_FindStart(tp, w.as_ptr(), 0, 0);
                while p.FPDFText_FindNext(f) != 0 && hits.len() < 5000 {
                    let (at, n) = (p.FPDFText_GetSchResultIndex(f), p.FPDFText_GetSchCount(f));
                    let rects = (0..p.FPDFText_CountRects(tp, at, n))
                        .map(|k| {
                            let (mut l, mut t, mut r, mut b) = (0.0, 0.0, 0.0, 0.0);
                            p.FPDFText_GetRect(tp, k, &mut l, &mut t, &mut r, &mut b);
                            geo.view_rect(l as f32, b as f32, r as f32, t as f32)
                        })
                        .collect();
                    hits.push(Hit { page: i, rects });
                }
                p.FPDFText_FindClose(f);
                p.FPDFText_ClosePage(tp);
            }
        }
        Ok(hits)
    }

    /// Replaces text on every page, no matter if its letters are capital or small. Returns how often.
    pub fn replace_all(&mut self, find: &str, with: &str) -> Result<usize> {
        let mut any = false;
        for page in 0..self.page_count() {
            any = any || self.page_text(page)?.blocks.iter().any(|b| swap(&b.text(), find, with).1 > 0);
        }
        if !any {
            return Ok(0);
        }
        self.change("Replace all", crate::lock::MODIFY, |d| {
            let mut n = 0;
            for page in 0..d.page_count() {
                // Going from the last block to the first keeps the numbers of the rest valid.
                for id in (0..d.page_text(page)?.blocks.len()).rev() {
                    let t = d.page_text(page)?;
                    let Some(b) = t.blocks.get(id) else { continue };
                    let (text, k) = swap(&b.text(), find, with);
                    if k > 0 && b.editable(&t.objs) {
                        d.careful(page, &|d: &mut Doc| {
                            let t = d.page_text(page)?;
                            Ok(((), d.rewrite(page, t, id, &text, &Restyle::default())?))
                        })?;
                        n += k;
                    }
                }
            }
            Ok(n)
        })
    }

    pub fn edit_block(&mut self, page: usize, id: usize, text: &str, style: &Restyle) -> Result<()> {
        self.guarded("Edit text", page, |d| {
            let t = d.page_text(page)?;
            Ok(((), d.rewrite(page, t, id, text, style)?))
        })
    }

    pub fn delete_block(&mut self, page: usize, id: usize) -> Result<()> {
        self.guarded("Delete text", page, |d| Ok(((), d.write_lines(page, &[id], &Lines::default(), &[])?)))
    }

    pub fn move_block(&mut self, page: usize, id: usize, dx: f32, dy: f32) -> Result<()> {
        self.guarded("Move text", page, |d| Ok(((), d.shift_blocks(page, &[(id, dx, dy)])?)))
    }

    /// Adds new text with its first baseline one line below the point. `width` wraps it.
    pub fn add_text(&mut self, page: usize, x: f32, y: f32, width: Option<f32>, text: &str, style: &Restyle) -> Result<()> {
        if text.trim().is_empty() {
            bail!("There is no text to add.");
        }
        self.change("Add text", crate::lock::MODIFY, |d| {
            let geo = d.geo(page)?;
            let (o, e) = (geo.page(x, y), geo.page(x + 1.0, y));
            let dir = (e.0 - o.0, e.1 - o.1);
            let size = style.size.unwrap_or(12.0).clamp(1.0, 1000.0);
            let c = style.color.unwrap_or([0, 0, 0]);
            let look = Look { family: style.family.clone().unwrap_or("Helvetica".into()), bold: style.bold == Some(true), italic: style.italic == Some(true), ..Look::default() };
            let obj = dummy_obj(look.clone(), size, [c[0] as u32, c[1] as u32, c[2] as u32, 255], [dir.0, dir.1, -dir.1, dir.0]);
            let (s0, t0) = (o.0 * dir.0 + o.1 * dir.1, -o.0 * dir.1 + o.1 * dir.0);
            let mut w = Setter::new(d, vec![obj.clone()], dir);
            let style = Style { obj: 0, size, color: obj.color, look: look.clone(), rise: 0.0, face: Some(d.fonts.pick(&look)?), ..Style::of(0, &obj) };
            let mut base = t0 - size;
            for para in text.split('\n') {
                w.right = crate::order::most(para.chars()) == Some(true);
                let chars: Vec<NewCh> = para.chars().map(|u| NewCh { u, old: None, style: style.clone() }).collect();
                let chars = w.resolve(d, chars)?;
                for line in w.wrap(&chars, width.unwrap_or(f32::MAX), width.unwrap_or(f32::MAX))? {
                    w.place(&chars[line], s0, base, None)?;
                    base -= size * 1.2;
                }
            }
            let made = w.finish()?;
            d.operate(page, &HashMap::new(), made)
        })
    }

    /// Writes paragraphs below each other on the last page, which has to be one that PDFium made itself, from
    /// `top` down. What does not fit above `bottom` goes on new pages of the same size. Characters that no font
    /// has are an error, or a question mark if `loose`. Returns the widest line, and the place below the last one.
    pub(crate) fn typeset(&mut self, paras: &[Para], top: f32, bottom: f32, loose: bool) -> Result<(f32, f32)> {
        let page = self.page_count() - 1;
        let (pw, ph) = self.geo(page)?.size();
        let (mut widest, mut y) = (0f32, top);
        let setter = |d: &Doc| Setter::new(d, vec![dummy_obj(Look::default(), 12.0, [0; 4], [1.0, 0.0, 0.0, 1.0])], (1.0, 0.0));
        let mut pages = vec![setter(self)];
        for para in paras {
            let size = para.style.size.unwrap_or(12.0).clamp(1.0, 1000.0);
            let c = para.style.color.unwrap_or([0, 0, 0]);
            let bold = para.style.bold == Some(true);
            let look = Look { family: para.style.family.clone().unwrap_or("Helvetica".into()), bold, italic: para.style.italic == Some(true), ..Look::default() };
            let face = self.fonts.pick(&look)?;
            let color = [c[0] as u32, c[1] as u32, c[2] as u32, 255];
            y += para.gap;
            for (n, line) in para.text.split('\n').enumerate() {
                let chars = line.chars().map(|u| if u == '\t' || u == '\u{a0}' { ' ' } else { u }).filter(|u| !u.is_control());
                let mut new = vec![];
                for u in chars {
                    let u = if loose && u != ' ' && self.fonts.for_char(face, u, &look).is_none() { '?' } else { u };
                    new.push(NewCh { u, old: None, style: Style { obj: 0, size, color, look: look.clone(), rise: 0.0, face: Some(face), wide: 1.0, track: None, space: None, loose: (0.0, 0.0), under: None, strike: None } });
                }
                let right = crate::order::most(line.chars()) == Some(true);
                pages[0].right = right;
                let new = pages[0].resolve(self, new)?;
                for r in pages[0].wrap_all(&new, para.width)? {
                    // A heading does not stay behind at the end of a page.
                    let need = if bold && n == 0 { 3.0 } else { 1.0 } * size * 1.2;
                    if y + need > bottom && y > top {
                        pages.push(setter(self));
                        y = top;
                    }
                    let wide = pages[0].width(&new[r.clone()])?;
                    widest = widest.max(wide);
                    pages.last_mut().unwrap().right = right;
                    pages.last_mut().unwrap().place(&new[r], if para.centred { para.x - wide / 2.0 } else { para.x }, ph - y - size, None)?;
                    y += size * 1.2;
                }
            }
        }
        self.raw.drop_pages();
        let (count, mut told) = (pages.len(), false);
        for (i, mut w) in pages.into_iter().enumerate() {
            w.lone();
            told |= w.runs.iter().any(|r| r.told.is_some());
            let made = w.finish()?;
            unsafe {
                let h = if i == 0 { self.p.FPDF_LoadPage(self.raw.doc, page as _) } else { self.p.FPDFPage_New(self.raw.doc, (page + i) as _, pw as _, ph as _) };
                for o in made {
                    self.p.FPDFPage_InsertObject(h, o);
                }
                let ok = self.p.FPDFPage_GenerateContent(h);
                self.p.FPDF_ClosePage(h);
                if ok == 0 {
                    bail!("The text could not be written.");
                }
            }
        }
        self.raw.touch();
        if told {
            self.surgery(|d| {
                for id in d.get_pages().into_values().skip(page).take(count).collect::<Vec<_>>() {
                    let s = lopdf::Stream::new(lopdf::Dictionary::new(), crate::surgery::tell_inside(crate::surgery::page_bytes(d, id)));
                    let s = d.add_object(s);
                    d.get_object_mut(id)?.as_dict_mut()?.set("Contents", s);
                }
                Ok(())
            })?;
        }
        Ok((widest, y))
    }

    /// The place of every text object in the page's data, and the way from each to the next one,
    /// along its own direction in 1/1000 of the font size.
    pub(crate) fn addresses(&mut self, page: usize) -> Result<(HashMap<usize, Addr>, HashMap<usize, f32>)> {
        let h = self.raw.page(page)?;
        let p = self.p;
        let (mut at, mut next) = (HashMap::new(), HashMap::new());
        let top = unsafe { (0..p.FPDFPage_CountObjects(h)).map(|k| p.FPDFPage_GetObject(h, k)).collect() };
        let mut todo: Vec<(Vec<usize>, Vec<FPDF_PAGEOBJECT>)> = vec![(vec![], top)];
        while let Some((path, objs)) = todo.pop() {
            let (mut texts, mut forms) = (0, 0);
            let mut last: Option<(FPDF_PAGEOBJECT, FS_MATRIX)> = None;
            for o in objs {
                unsafe {
                    match p.FPDFPageObj_GetType(o) as u32 {
                        FPDF_PAGEOBJ_TEXT => {
                            at.insert(o as usize, (path.clone(), texts));
                            texts += 1;
                            let mut m: FS_MATRIX = std::mem::zeroed();
                            p.FPDFPageObj_GetMatrix(o, &mut m);
                            if let Some((l, n)) = last {
                                let mut size = 0.0;
                                p.FPDFTextObj_GetFontSize(l, &mut size);
                                let k = (n.a * n.a + n.b * n.b) * size;
                                next.insert(l as usize, if k.abs() < 1e-9 { 0.0 } else { ((m.e - n.e) * n.a + (m.f - n.f) * n.b) / k * 1000.0 });
                            }
                            last = Some((o, m));
                        }
                        FPDF_PAGEOBJ_FORM => {
                            let mut inner = path.clone();
                            inner.push(forms);
                            forms += 1;
                            todo.push((inner, (0..p.FPDFFormObj_CountObjects(o)).map(|j| p.FPDFFormObj_GetObject(o, j as _)).collect()));
                        }
                        _ => {}
                    }
                }
            }
        }
        Ok((at, next))
    }

    /// Finds the silent objects that go with `of`, each with the index of the text it belongs to.
    /// Some programs draw text twice, slightly shifted, to make it look bold, and PDFium reports it once.
    fn silent(&mut self, page: usize, t: &PageText, of: &[FPDF_PAGEOBJECT]) -> Result<Vec<(FPDF_PAGEOBJECT, usize)>> {
        let p = self.p;
        let known: HashSet<usize> = t.objs.iter().flat_map(|o| o.mates.iter().chain([&o.h])).map(|&h| h as usize).collect();
        let (at, _) = self.addresses(page)?;
        let origin = |h: FPDF_PAGEOBJECT| unsafe {
            let mut m: FS_MATRIX = std::mem::zeroed();
            p.FPDFPageObj_GetMatrix(h, &mut m);
            (m.e, m.f)
        };
        let of: Vec<_> = (0..t.objs.len()).filter(|&g| of.contains(&t.objs[g].h)).map(|g| (g, origin(t.objs[g].h), &at[&(t.objs[g].h as usize)].0)).collect();
        let mates = of.iter().flat_map(|&(g, _, _)| t.objs[g].mates.iter().map(move |&h| (h, g)));
        Ok(at
            .iter()
            .filter(|(o, _)| !known.contains(o))
            .filter_map(|(&o, (path, _))| {
                let (x, y) = origin(o as FPDF_PAGEOBJECT);
                let g = of.iter().find(|(g, q, qp)| *qp == path && (q.0 - x).hypot(q.1 - y) < 0.15 * t.objs[*g].size.abs().max(t.objs[*g].eff()))?;
                Some((o as FPDF_PAGEOBJECT, g.0))
            })
            .chain(mates)
            .collect())
    }

    /// Removes the given text objects, and draws new ones.
    fn exchange(&mut self, page: usize, t: &PageText, gone: &[FPDF_PAGEOBJECT], made: Vec<FPDF_PAGEOBJECT>) -> Result<()> {
        let also = self.silent(page, t, gone)?;
        let (addr, next) = self.addresses(page)?;
        let mut acts = HashMap::new();
        for h in gone.iter().copied().chain(also.into_iter().map(|t| t.0)) {
            let Some(a) = addr.get(&(h as usize)) else { bail!("This text is part of a graphic that cannot be edited.") };
            acts.insert(a.clone(), Act::Cut(next.get(&(h as usize)).copied().unwrap_or(0.0)));
        }
        self.operate(page, &acts, made)
    }

    /// Puts new text into a block. Returns the area that may look different.
    fn rewrite(&mut self, page: usize, t: PageText, id: usize, text: &str, style: &Restyle) -> Result<Rect> {
        let geo = self.geo(page)?;
        let Some(b) = t.blocks.get(id).cloned() else { bail!("That text is no longer there.") };
        if !b.editable(&t.objs) {
            bail!("This text is drawn in a way that cannot be edited.");
        }
        let mut area = b.view(id, &t.objs, &geo).rect.grow(b.lines[0].size * 0.4);
        let text = text.replace("\r\n", "\n").replace(['\r', '\u{2028}', '\u{2029}'], "\n").replace(['\u{a0}', '\t'], " ");
        let text = text.trim_end_matches(['\n', ' ']);
        let mut keep = vec![false; b.lines.len()];
        let mut made = vec![];
        if !text.trim().is_empty() {
            let new = self.diff(&b, &t.objs, text, style)?;
            let mut w = Setter::new(self, t.objs.clone(), b.dir);
            for (i, l) in b.lines.iter().enumerate() {
                w.gaps(i, l);
            }
            w.learn(self, &new)?;
            let new = w.resolve(self, new)?;
            let right = b.reflow(&mut w, &new, &mut keep, !style.is_empty(), (geo_left(&geo, &b), geo_right(&geo, &b)))?;
            area = area.union(right.view(&geo, b.dir)).grow(b.lines[0].size * 0.4);
            made = w.finish()?;
        }

        let gone: Vec<_> = b.lines.iter().enumerate().filter(|(i, _)| !keep[*i]).flat_map(|(_, l)| &l.objs).map(|&o| t.objs[o].h).collect();
        if gone.is_empty() && made.is_empty() {
            return Ok(area);
        }
        self.exchange(page, &t, &gone, made)?;
        let mut want = t.count();
        b.text().chars().for_each(|c| *want.entry(c).or_default() -= 1);
        text.chars().for_each(|c| *want.entry(c).or_default() += 1);
        self.expect(page, want)?;
        Ok(area)
    }
    /// Reads the page again: every letter has to be there, and none more.
    fn expect(&mut self, page: usize, mut want: HashMap<char, i32>) -> Result<()> {
        for (c, n) in self.page_text(page)?.count() {
            *want.entry(c).or_default() -= n;
        }
        // Programs do not agree which of the two brackets stands in a line that runs from right to left.
        for (c, n) in want.clone().into_iter().filter(|(c, _)| crate::order::mirror(*c) < *c) {
            want.remove(&c);
            *want.entry(crate::order::mirror(c)).or_default() += n;
        }
        if let Some((c, _)) = want.iter().find(|(c, n)| **n != 0 && !c.is_whitespace()) {
            bail!("The character \u{201c}{c}\u{201d} would not come out right in this document, so nothing was changed.");
        }
        Ok(())
    }

    /// Matches the new text to the old, so that every kept character keeps its look.
    fn diff(&self, b: &Block, objs: &[Obj], text: &str, re: &Restyle) -> Result<Vec<NewCh>> {
        let mut old: Vec<(char, (usize, usize))> = vec![];
        for (i, l) in b.lines.iter().enumerate() {
            old.extend(l.chars.iter().enumerate().map(|(k, c)| (c.u, (i, k))));
            if i + 1 < b.lines.len() {
                old.push(('\n', (i, usize::MAX)));
            }
        }
        let a: Vec<char> = old.iter().map(|c| c.0).collect();
        let n: Vec<char> = text.chars().collect();
        let mut from = vec![None; n.len()];
        for op in similar::capture_diff_slices(similar::Algorithm::Myers, &a, &n) {
            if let similar::DiffOp::Equal { old_index, new_index, len } = op {
                for k in 0..len {
                    from[new_index + k] = Some(old[old_index + k].1);
                }
            }
        }
        let style_of = |(i, k): (usize, usize)| {
            let l = &b.lines[i];
            let c = l.chars[k];
            let o = &objs[c.obj];
            let r = c.t - l.base;
            Style { rise: if r.abs() > 0.02 * l.size { r } else { 0.0 }, ..Style::of(c.obj, o) }
        };
        let solid = |f: &Option<(usize, usize)>| f.filter(|&(i, k)| k != usize::MAX && !b.lines[i].chars[k].gap);
        // New letters at the start of a word look like the rest of it, or like what stood there before.
        let mut lead = vec![None; n.len()];
        for op in similar::capture_diff_slices(similar::Algorithm::Myers, &a, &n) {
            let (new, gone) = match op {
                similar::DiffOp::Insert { new_index, new_len, .. } => (new_index..new_index + new_len, 0..0),
                similar::DiffOp::Replace { new_index, new_len, old_index, old_len } => (new_index..new_index + new_len, old_index..old_index + old_len),
                _ => continue,
            };
            let word = n[..new.start].last().is_some_and(|c| !c.is_whitespace());
            let was = gone.clone().filter(|&k| !old[k].0.is_whitespace()).find_map(|k| solid(&Some(old[k].1)));
            let next = || (!word && !n[new.clone()].iter().any(|c| c.is_whitespace())).then(|| from.get(new.end).and_then(solid).filter(|_| !n[new.end].is_whitespace())).flatten();
            if let Some(at) = was.or_else(next) {
                lead[new.start] = Some(at);
            }
        }
        let first = from.iter().find_map(solid).unwrap_or_else(|| (0, b.lines[0].chars.iter().position(|c| !c.gap).unwrap_or(0)));
        let mut last = style_of(first);
        let mut out = vec![];
        for ((u, f), lead) in n.into_iter().zip(from).zip(lead) {
            if let Some(at) = solid(&f).or(lead) {
                last = style_of(at);
            }
            let mut style = last.clone();
            if f.is_none() {
                // New text next to a footnote mark is ordinary text, unless it is typed inside one.
                style.rise = last.rise;
            }
            if re.family.is_some() || re.bold.is_some() || re.italic.is_some() {
                if let Some(f) = &re.family {
                    style.look.family = f.clone();
                }
                style.look.bold = re.bold.unwrap_or(style.look.bold);
                style.look.italic = re.italic.unwrap_or(style.look.italic);
                style.face = Some(self.fonts.pick(&style.look)?);
            }
            if let Some(s) = re.size {
                style.size = s.clamp(1.0, 1000.0);
            }
            if let Some(c) = re.color {
                style.color = [c[0] as u32, c[1] as u32, c[2] as u32, style.color[3]];
            }
            out.push(NewCh { u, old: f, style });
        }
        Ok(out)
    }
}

/// The furthest that a line may reach before it leaves the page.
fn geo_right(g: &Geo, b: &Block) -> f32 {
    let (w, h) = g.size();
    let c = [g.page(0.0, 0.0), g.page(w, h)];
    c.iter().map(|c| c.0 * b.dir.0 + c.1 * b.dir.1).fold(f32::MIN, f32::max) - 18.0
}

/// The same at the other side.
fn geo_left(g: &Geo, b: &Block) -> f32 {
    let (w, h) = g.size();
    let c = [g.page(0.0, 0.0), g.page(w, h)];
    c.iter().map(|c| c.0 * b.dir.0 + c.1 * b.dir.1).fold(f32::MAX, f32::min) + 18.0
}

/// A box along the writing direction.
struct Span {
    s0: f32,
    s1: f32,
    t0: f32,
    t1: f32,
}

impl Span {
    fn view(&self, g: &Geo, d: (f32, f32)) -> Rect {
        let at = |s: f32, t: f32| g.view(s * d.0 - t * d.1, s * d.1 + t * d.0);
        let c = [at(self.s0, self.t0), at(self.s1, self.t0), at(self.s0, self.t1), at(self.s1, self.t1)];
        Rect::from_corners(c[0], c[3]).union(Rect::from_corners(c[1], c[2]))
    }
}

/// Groups text objects into lines, and lines into paragraphs.
fn group(objs: &[Obj]) -> Vec<Block> {
    let mut used: Vec<usize> = (0..objs.len()).filter(|&o| !objs[o].chars.is_empty() && objs[o].eff() > 0.1 && !objs[o].is_mark()).collect();
    let boxed = |o: usize| objs[o].note.as_ref().map(|n| n.id);
    let key = |o: usize| {
        let d = objs[o].dir();
        (d.1.atan2(d.0).to_degrees().round() as i32).rem_euclid(360)
    };
    let base = |o: usize| objs[o].chars[0].t;
    // What was written here says which line it is in, however close the next one is.
    let place = |o: usize| objs[o].note.as_ref().and_then(|n| Some((n.id, n.line?)));
    // Big text first, so that a small raised mark joins the line it belongs to.
    used.sort_by(|&a, &b| key(a).cmp(&key(b)).then(base(b).total_cmp(&base(a))).then(objs[a].chars[0].s.total_cmp(&objs[b].chars[0].s)));
    let mut rows: Vec<(i32, bool, f32, f32, Vec<usize>)> = vec![];
    let mut by_size = used.clone();
    // Signs that stand above or below a letter have no line of their own, so they come after all letters.
    let signs = |o: usize| objs[o].chars.iter().all(|c| crate::order::sign(c.u) || c.u == ' ') && objs[o].chars.iter().any(|c| c.u != ' ');
    let ends = |o: usize| objs[o].chars.iter().fold((f32::MAX, f32::MIN), |r, c| (r.0.min(c.s), r.1.max(c.s + c.adv)));
    by_size.sort_by(|&a, &b| signs(a).cmp(&signs(b)).then(objs[b].eff().total_cmp(&objs[a].eff())));
    for o in by_size {
        let (k, t, e, hidden) = (key(o), base(o), objs[o].eff(), objs[o].mode == 3);
        let row = rows.iter_mut().filter(|r| r.0 == k && r.1 == hidden && place(r.4[0]) == place(o)).filter(|r| {
            let d = t - r.2;
            if signs(o) {
                let (l, q) = ends(o);
                return d.abs() < r.3.max(e) && r.4.iter().map(|&x| ends(x)).any(|x| l < x.1 + 0.3 * e && q > x.0 - 0.3 * e);
            }
            d.abs() < 0.12 * r.3 || e < 0.85 * r.3 && d > -0.3 * r.3 && d < 0.55 * r.3
        });
        match row.min_by(|a, b| (t - a.2).abs().total_cmp(&(t - b.2).abs())) {
            Some(r) => r.4.push(o),
            None => rows.push((k, hidden, t, e, vec![o])),
        }
    }
    let mut lines: Vec<(i32, bool, Line)> = vec![];
    let end = |o: usize| objs[o].chars.iter().map(|c| c.s + c.adv).fold(f32::MIN, f32::max);
    let start = |o: usize| objs[o].chars.iter().map(|c| c.s).fold(f32::MAX, f32::min);
    // A paragraph that has grown may lie on the next one, line on line. Those are still two lines.
    let mut lanes: Vec<(i32, bool, Vec<usize>)> = vec![];
    for (k, hidden, _, _, mut os) in rows {
        os.sort_by(|&a, &b| start(a).total_cmp(&start(b)));
        let from = lanes.len();
        for o in os {
            let word = |o: usize| !signs(o) && objs[o].chars.iter().filter(|c| c.u != ' ').count() > 1;
            let on = |l: &(i32, bool, Vec<usize>)| {
                word(o) && l.2.iter().any(|&x| {
                    let (a, b) = (objs[o].eff(), objs[x].eff());
                    word(x) && a.min(b) > 0.85 * a.max(b) && end(x).min(end(o)) - start(o) > a
                })
            };
            let far = |l: &(i32, bool, Vec<usize>)| l.2.iter().map(|&x| x.abs_diff(o)).min();
            match (from..lanes.len()).filter(|&i| !on(&lanes[i])).min_by_key(|&i| far(&lanes[i])) {
                Some(i) => lanes[i].2.push(o),
                None => lanes.push((k, hidden, vec![o])),
            }
        }
    }
    for (k, hidden, os) in lanes {
        let mut cur: Vec<usize> = vec![];
        let mut right = f32::MIN;
        let mut flush = |cur: &mut Vec<usize>| {
            if let Some(l) = Line::new(objs, std::mem::take(cur)) {
                lines.push((k, hidden, l));
            }
        };
        for o in os {
            let blank = objs[o].chars.iter().all(|c| c.u == ' ');
            let apart = cur.last().is_some_and(|&c| boxed(c) != boxed(o) || boxed(o).is_none() && start(o) - right > 1.1 * objs[o].eff().max(objs[cur[0]].eff()));
            if apart {
                flush(&mut cur);
                right = f32::MIN;
            }
            // Trailing blanks must not bridge the gap between two columns.
            right = if blank { right.max(start(o)) } else { right.max(end(o)) };
            cur.push(o);
        }
        flush(&mut cur);
    }
    lines.sort_by(|a, b| a.0.cmp(&b.0).then(b.2.base.total_cmp(&a.2.base)).then(a.2.left.total_cmp(&b.2.left)));
    let mut open: Vec<(i32, bool, Vec<Line>)> = vec![];
    // How far apart two lines were drawn.
    let drawn = |a: &Line, b: &Line| a.objs.iter().map(|&x| b.objs.iter().map(|&y| x.abs_diff(y)).min().unwrap_or(0)).min().unwrap_or(0);
    let mut lines = std::collections::VecDeque::from(lines);
    while let Some((k, hidden, l)) = lines.pop_front() {
        let fits = |ls: &Vec<Line>, l: &Line| {
            // What was written as one box stays one, however it is spaced.
            if ls[0].box_id().is_some() || l.box_id().is_some() {
                return ls[0].box_id() == l.box_id();
            }
            let p = &ls[ls.len() - 1];
            let gap = p.base - l.base;
            let same = ls.len() < 2 || (gap - (ls[ls.len() - 2].base - p.base)).abs() < 0.15 * l.size;
            let (left, right) = (ls.iter().map(|x| x.left).fold(f32::MAX, f32::min), ls.iter().map(|x| x.right).fold(f32::MIN, f32::max));
            let aligned = (l.left - left).abs() < 0.6 * l.size || l.rtl && ls[0].rtl && (l.right - right).abs() < 0.6 * l.size || ls.len() == 1 && (l.left - left).abs() < 3.0 * l.size && l.right - l.left > 8.0 * l.size && right - left > 8.0 * l.size;
            let centred = ((l.left + l.right) - (left + right)).abs() < 0.8 * l.size;
            let ended = !l.rtl && p.right < right - 0.35 * (right - left) && ls.len() > 1 && l.left > p.left + 0.5 * l.size;
            gap > 0.5 * l.size && gap < 1.75 * l.size && same && (l.size / p.size - 1.0).abs() < 0.08 && l.look_bold(objs) == p.look_bold(objs) && (aligned || centred) && !ended
        };
        // Of lines that lie on each other, the one that was drawn next goes on with a paragraph.
        let rival = |ls: &Vec<Line>| {
            let end = &ls[ls.len() - 1];
            lines.iter().take_while(|r| r.0 == k && (r.2.base - l.base).abs() < 0.3 * l.size).any(|r| r.1 == hidden && r.2.right.min(l.right) - r.2.left.max(l.left) > l.size && fits(ls, &r.2) && drawn(end, &r.2) < drawn(end, &l))
        };
        let near = |b: &(i32, bool, Vec<Line>)| (b.2[0].left - l.left).abs();
        let next = |b: &(i32, bool, Vec<Line>)| drawn(&b.2[b.2.len() - 1], &l);
        let found = (0..open.len()).filter(|&i| open[i].0 == k && open[i].1 == hidden && fits(&open[i].2, &l) && !rival(&open[i].2));
        let found = found.min_by(|&a, &b| {
            let (a, b) = (&open[a], &open[b]);
            if (near(a) - near(b)).abs() < 0.1 { next(a).cmp(&next(b)) } else { near(a).total_cmp(&near(b)) }
        });
        match found.map(|i| &mut open[i]) {
            Some(b) => b.2.push(l),
            None => open.push((k, hidden, vec![l])),
        }
    }
    // A bullet belongs to the first line of its own paragraph.
    for (o, ob) in objs.iter().enumerate().filter(|(_, o)| o.is_mark() && !o.chars.is_empty()) {
        let lines = open.iter_mut().flat_map(|b| &mut b.2).filter(|l| l.note.as_ref().is_some_and(|n| Some(&n.text) == ob.note.as_ref().map(|n| &n.text)));
        if let Some(l) = lines.min_by(|a, b| (a.base - ob.chars[0].t).abs().total_cmp(&(b.base - ob.chars[0].t).abs())) {
            l.marks.push(o);
        }
    }
    let whole = |(_, _, mut lines): (i32, bool, Vec<Line>)| {
        let right = lines.iter().find_map(|l| l.note.as_ref()?.rtl).or_else(|| crate::order::most(lines.iter().flat_map(|l| l.chars.iter().map(|c| c.u)))) == Some(true);
        lines.iter_mut().for_each(|l| l.read(right));
        pair(&mut lines);
        Block { dir: objs[lines[0].objs[0]].dir(), lines }
    };
    open.into_iter().map(whole).collect()
}

/// Where text runs from right to left, some files store a bracket as it is read and others as it looks. A pair that
/// closes before it opens is of the other kind.
fn pair(lines: &mut [Line]) {
    use crate::order::{levels, mirror};
    let mut all = vec![];
    for (i, l) in lines.iter().enumerate().filter(|(_, l)| l.mixed) {
        let text: Vec<char> = l.chars.iter().map(|c| c.u).collect();
        let Some(deep) = levels(&text, l.rtl) else { continue };
        all.extend((0..text.len()).filter(|&k| deep[k].is_rtl() && "()[]{}".contains(text[k])).map(|k| (i, k, text[k])));
    }
    let mut open = vec![];
    let mut n = 0;
    while n < all.len() {
        let (i, k, c) = all[n];
        if "([{".contains(c) {
            open.push(c);
        } else if open.last() == Some(&mirror(c)) {
            open.pop();
        } else if let Some(&(j, m, d)) = all.get(n + 1).filter(|d| open.is_empty() && d.2 == mirror(c)) {
            lines[i].chars[k].u = d;
            lines[j].chars[m].u = c;
            lines[i].turned = true;
            lines[j].turned = true;
            n += 1;
        }
        n += 1;
    }
}

impl Line {
    fn new(objs: &[Obj], os: Vec<usize>) -> Option<Line> {
        let mut raw: Vec<Ch> = os.iter().flat_map(|&o| objs[o].chars.clone()).collect();
        raw.sort_by(|a, b| a.s.total_cmp(&b.s));
        // PDFium also names spaces without a width in the middle of a letter, where signs stand on letters.
        if raw.iter().any(|c| crate::order::rtl(c.u)) {
            let letters: Vec<(f32, f32)> = raw.iter().filter(|c| c.u != ' ').map(|c| (c.s, c.s + c.adv)).collect();
            raw.retain(|c| c.u != ' ' || c.adv > 0.0 || !letters.iter().any(|l| l.0 < c.s && c.s < l.1));
        }
        while raw.last()?.u == ' ' {
            raw.pop();
        }
        let size = os.iter().max_by_key(|&&o| objs[o].chars.len() * 1000 + objs[o].eff() as usize).map(|&o| objs[o].eff())?;
        let base = median(raw.iter().filter(|c| objs[c.obj].eff() > 0.9 * size).map(|c| c.t).collect());
        let note = os.iter().find_map(|&o| objs[o].note.clone());
        // In a box that was written here with its letters set wide, not every gap is a space.
        let even = match &note {
            Some(n) if n.wide && raw.len() > 1 => median(raw.windows(2).map(|c| c[1].s - c[0].s - c[0].adv).collect()).max(0.0),
            _ => 0.0,
        };
        let mut chars: Vec<Ch> = vec![];
        for c in raw {
            // A sign stands on a letter, or takes a part of its width.
            let sign = crate::order::sign(c.u);
            if let Some(n) = chars.iter().rposition(|p| sign || !crate::order::sign(p.u)) {
                let p = chars[n];
                let g = c.s - chars[n..].iter().map(|p| p.s + p.adv).fold(f32::MIN, f32::max);
                // Joined letters reach into the space beside them. PDFium has seen it there if it counts one between them.
                let back = crate::order::rtl(c.u) && crate::order::rtl(p.u);
                let seen = back && c.seq == p.seq - 2 && p.apart;
                let wide = if seen { 0.05 } else if back { 0.13 } else { 0.17 } * objs[c.obj].eff().min(objs[p.obj].eff());
                // Letters that run from right to left are counted the other way.
                let turn = crate::order::rtl(c.u) != crate::order::rtl(p.u);
                let apart = turn || if c.seq == p.seq - 1 { p.apart } else { c.apart || c.seq != p.seq + 1 };
                if g > wide + even && !sign && c.u != ' ' && p.u != ' ' && (apart || (objs[c.obj].eff() / objs[p.obj].eff() - 1.0).abs() > 0.3) {
                    chars.push(Ch { u: ' ', s: p.s + p.adv, t: p.t, adv: g, obj: p.obj, gap: true, seq: 0, apart: false, ink: None });
                }
            } else if c.u == ' ' {
                continue;
            }
            chars.push(c);
        }
        let (left, right) = (chars.first()?.s, chars.iter().map(|c| c.s + c.adv).fold(f32::MIN, f32::max));
        let rtl = crate::order::most(chars.iter().map(|c| c.u)) == Some(true);
        Some(Line { objs: os, chars, left, right, base, size, note, marks: vec![], rtl, mixed: false, turned: false })
    }
    /// Puts the characters, which are in the order of their places, into the order in which they are read.
    fn read(&mut self, right: bool) {
        use crate::order;
        self.rtl = right;
        if !self.chars.iter().any(|c| order::rtl(c.u)) && !right {
            return;
        }
        let (signs, mut letters): (Vec<Ch>, Vec<Ch>) = self.chars.iter().partition(|c| order::sign(c.u));
        // A letter that is one glyph with its signs starts where the glyph starts, not at its own even part of it.
        let start = |l: &Ch| {
            let mine = |s: &&Ch| s.obj == l.obj && s.seq < l.seq && order::rtl(l.u) && (l.adv - s.adv).abs() < 0.01 * self.size && ((l.s - s.s) / s.adv.max(1e-3) - (l.seq - s.seq) as f32).abs() < 0.05;
            signs.iter().filter(mine).map(|s| s.s).fold(l.s, f32::min)
        };
        letters.sort_by(|a, b| start(a).total_cmp(&start(b)));
        let seen: Vec<char> = letters.iter().map(|c| c.u).collect();
        let Some(at) = order::read(&seen, right).filter(|_| !seen.is_empty()) else { return };
        // A sign follows the letter that it stands on.
        let mut on: HashMap<usize, Vec<Ch>> = HashMap::new();
        for s in signs {
            let mid = |c: &Ch| (c.s + c.adv / 2.0 - s.s - s.adv / 2.0).abs();
            let near = |c: &Ch| s.s + s.adv > c.s - 0.3 * self.size && s.s < c.s + c.adv + 0.3 * self.size;
            // Mostly the one that comes before it in the file.
            let same = |k: &usize| letters[*k].u != ' ' && letters[*k].obj == s.obj;
            let before = (0..letters.len()).filter(|k| same(k) && letters[*k].seq < s.seq).max_by_key(|&k| letters[k].seq);
            let after = (0..letters.len()).filter(|k| same(k) && letters[*k].seq > s.seq).min_by_key(|&k| letters[k].seq);
            // A glyph that stands for a letter with its signs is cut into even parts. Where these run on to a letter
            // on the right, the file names them from left to right, and the letter comes last. Else it comes first.
            let part = |k: usize, way: f32| {
                let n = way * (letters[k].s - s.s) / s.adv.max(1e-3);
                order::rtl(letters[k].u) && (letters[k].adv - s.adv).abs() < 0.01 * self.size && n > 0.5 && n < 6.5 && (n - n.round()).abs() < 0.05
            };
            let whole = after.filter(|&k| part(k, 1.0)).or(before.filter(|&k| part(k, -1.0)));
            // Where its middle is well inside of just one letter, that is the one.
            let m = s.s + s.adv / 2.0;
            let mut inside = (0..letters.len()).filter(|&k| letters[k].u != ' ' && m > letters[k].s + 0.12 * letters[k].adv && m < letters[k].s + 0.88 * letters[k].adv);
            let inside = inside.next().filter(|_| inside.next().is_none());
            let before = whole.or(inside.or(before).or(after).filter(|&k| near(&letters[k])));
            let k = before.or_else(|| (0..letters.len()).filter(|&k| letters[k].u != ' ').min_by(|&a, &b| mid(&letters[a]).total_cmp(&mid(&letters[b])))).unwrap_or(0);
            // How high it stands comes from the font; it is not raised text.
            on.entry(k).or_default().push(Ch { t: letters.get(k).map_or(s.t, |l| l.t), ..s });
        }
        on.values_mut().for_each(|v| v.sort_by_key(|c| c.seq));
        self.chars = at.iter().flat_map(|k| std::iter::once(letters[*k]).chain(on.remove(k).unwrap_or_default())).collect();
        self.mixed = true;
    }
    /// The bullet or number in front of the line.
    fn mark(&self, objs: &[Obj]) -> Option<Line> {
        let mut l = Line::new(objs, self.marks.clone())?;
        l.read(self.rtl);
        Some(l)
    }
    /// The distance from the start of each character to the start of the one on its right.
    fn steps(&self) -> Vec<f32> {
        if !self.mixed {
            return self.chars.windows(2).map(|c| c[1].s - c[0].s).chain(self.chars.last().map(|c| self.right - c.s)).collect();
        }
        let next = |c: &Ch| self.chars.iter().filter(|n| n.s > c.s + 0.001 && !crate::order::sign(n.u)).map(|n| n.s).fold(self.right, f32::min);
        self.chars.iter().map(|c| if crate::order::sign(c.u) { c.adv } else { next(c) - c.s }).collect()
    }
    fn text(&self) -> String {
        self.chars.iter().map(|c| c.u).collect()
    }
    fn box_id(&self) -> Option<u32> {
        self.note.as_ref().map(|n| n.id)
    }
    fn look_bold(&self, objs: &[Obj]) -> bool {
        let n = self.chars.iter().filter(|c| objs[c.obj].look.bold).count();
        n * 10 > self.chars.len() * 9
    }
    fn main<'a>(&self, objs: &'a [Obj]) -> &'a Obj {
        &objs[*self.objs.iter().max_by_key(|&&o| objs[o].chars.len()).unwrap()]
    }
}

#[derive(PartialEq, Clone, Copy, Debug)]
enum Align {
    Left,
    Center,
    Right,
    Both,
}

impl Block {
    fn text(&self) -> String {
        self.lines.iter().map(Line::text).collect::<Vec<_>>().join("\n")
    }
    fn editable(&self, objs: &[Obj]) -> bool {
        self.lines.iter().flat_map(|l| &l.objs).all(|&o| {
            let m = objs[o].m;
            objs[o].mode != 3 && m[0] * m[3] - m[1] * m[2] > 0.0
        })
    }
    fn left(&self) -> f32 {
        self.lines.iter().map(|l| l.left).fold(f32::MAX, f32::min)
    }
    fn right(&self) -> f32 {
        self.lines.iter().map(|l| l.right).fold(f32::MIN, f32::max)
    }
    fn view(&self, id: usize, objs: &[Obj], geo: &Geo) -> BlockView {
        let lines: Vec<LineView> = self
            .lines
            .iter()
            .map(|l| {
                let o = l.main(objs);
                let r = Span { s0: l.left, s1: l.right, t0: l.base - 0.25 * l.size, t1: l.base + 0.85 * l.size }.view(geo, self.dir);
                LineView { text: l.text(), rect: r, base: 0.85 * l.size, size: l.size, family: o.look.family.clone(), serif: o.look.serif, mono: o.look.mono, bold: o.look.bold, italic: o.look.italic }
            })
            .collect();
        let o = self.lines.iter().max_by_key(|l| l.chars.len()).unwrap().main(objs);
        let (a, b) = (geo.view(0.0, 0.0), geo.view(self.dir.0, self.dir.1));
        BlockView {
            id,
            rect: lines.iter().map(|l| l.rect).reduce(Rect::union).unwrap(),
            angle: (b.1 - a.1).atan2(b.0 - a.0).to_degrees(),
            size: o.eff(),
            color: [o.color[0] as u8, o.color[1] as u8, o.color[2] as u8],
            family: o.look.family.clone(),
            bold: o.look.bold,
            italic: o.look.italic,
            editable: self.editable(objs),
            own: self.lines[0].box_id(),
            lines,
        }
    }
    fn align(&self) -> Align {
        let n = self.lines.len();
        let rtl = self.lines[0].rtl;
        if n < 2 {
            return if rtl { Align::Right } else { Align::Left };
        }
        let tol = 0.12 * self.lines[0].size;
        let spread = |v: Vec<f32>| v.iter().copied().fold(f32::MIN, f32::max) - v.iter().copied().fold(f32::MAX, f32::min);
        let lefts = spread(self.lines[if rtl { 0..n - 1 } else { 1..n }].iter().map(|l| l.left).collect());
        let rights = spread(self.lines.iter().map(|l| l.right).collect());
        // Punctuation may hang over the edge, so a few lines can differ.
        let edge = self.flush_right();
        let inner = self.lines[..n - 1].iter().filter(|l| (l.right - edge).abs() < 2.0 * tol).count();
        let mids = spread(self.lines.iter().map(|l| (l.left + l.right) / 2.0).collect());
        let all_left = spread(self.lines.iter().map(|l| l.left).collect());
        if n > 2 && lefts < tol && inner * 10 >= (n - 1) * 9 && self.stretched() {
            Align::Both
        } else if all_left > tol && mids < 2.0 * tol {
            Align::Center
        } else if (all_left > tol || rtl) && rights < tol {
            Align::Right
        } else {
            Align::Left
        }
    }
    /// Whether the room between words differs from line to line, as it does when both edges are straight.
    /// A few lines can also end at the same place by chance.
    fn stretched(&self) -> bool {
        let gaps: Vec<f32> = self.lines[..self.lines.len() - 1]
            .iter()
            .filter_map(|l| {
                let mut chars = l.chars.clone();
                chars.sort_by(|a, b| a.s.total_cmp(&b.s));
                let gaps: Vec<f32> = chars.windows(2).enumerate().filter(|(_, w)| w[1].u == ' ' && w[0].u != ' ').filter_map(|(i, w)| {
                    let next = chars[i + 1..].iter().find(|c| c.u != ' ')?;
                    Some((next.s - w[0].s - w[0].adv) / l.size)
                }).collect();
                (!gaps.is_empty()).then(|| median(gaps))
            })
            .collect();
        gaps.len() < 2 || gaps.iter().any(|g| (g - gaps[0]).abs() > 0.008)
    }
    /// The common right edge of all lines but the last.
    fn flush_right(&self) -> f32 {
        median(self.lines[..(self.lines.len() - 1).max(1)].iter().map(|l| l.right).collect())
    }
    /// Whether the line ended only because the next word had no room.
    fn soft(&self, i: usize, right: f32) -> bool {
        let Some(n) = self.lines.get(i + 1) else { return false };
        let word: f32 = n.chars.iter().take_while(|c| c.u != ' ').map(|c| c.adv).sum();
        let l = &self.lines[i];
        if l.rtl {
            return l.left - word - 0.2 * l.size < self.left();
        }
        l.right + word + 0.2 * l.size > right
    }

    fn reflow(&self, w: &mut Setter, new: &[NewCh], keep: &mut [bool], restyled: bool, page: (f32, f32)) -> Result<Span> {
        let align = self.align();
        let rtl = self.lines[0].rtl;
        w.right = rtl;
        let (left, right) = (self.left(), if align == Align::Both { self.flush_right() } else { self.right() });
        let n = self.lines.len();
        let edge = if n == 1 && !rtl { page.1.max(right) } else { right };
        // Text that runs to the left has its room there.
        let more = if n == 1 && rtl { left - page.0.min(left) } else { 0.0 };
        let lead = if n > 1 { median(self.lines.windows(2).map(|p| p[0].base - p[1].base).collect()) } else { self.lines[0].size * 1.2 };
        let scale = if restyled { new.iter().map(|c| c.style.size).fold(0.0, f32::max) / self.lines.iter().map(|l| l.size).fold(0.0, f32::max) } else { 1.0 };
        let lead = if scale > 1.02 || scale < 0.98 { lead * scale } else { lead };
        let moved = lead != 0.0 && (scale - 1.0).abs() > 0.02;

        // Paragraphs end at a new line break, or at an old one that was not caused by wrapping.
        let mut paras: Vec<Vec<NewCh>> = vec![vec![]];
        for (k, c) in new.iter().enumerate() {
            if c.u != '\n' {
                paras.last_mut().unwrap().push(c.clone());
                continue;
            }
            match c.old {
                Some((i, _)) if self.soft(i, right) => {
                    let cur = paras.last_mut().unwrap();
                    if cur.last().is_some_and(|c| c.u != ' ' && c.u != '-') && new.get(k + 1).is_some_and(|c| c.u != ' ') {
                        let style = cur.last().unwrap().style.clone();
                        // `usize::MAX` marks a joint, which disappears if the line breaks there again.
                        cur.push(NewCh { u: ' ', old: Some((i, usize::MAX)), style });
                    }
                }
                _ => paras.push(vec![]),
            }
        }

        let mut span = Span { s0: left, s1: right, t0: self.lines[n - 1].base, t1: self.lines[0].base + self.lines[0].size };
        let mut row = 0;
        let mut base = self.lines[0].base;
        for para in &paras {
            let start = para.iter().find_map(|c| c.old).map(|o| o.0);
            let indent = start.filter(|&i| align == Align::Left || align == Align::Both || i == 0).map_or(left, |i| self.lines[i].left);
            let indent = if align == Align::Center || align == Align::Right { left } else { indent };
            let body = if n > 1 && start.is_some_and(|i| i + 1 < n && self.soft(i, right)) && align != Align::Center && align != Align::Right { self.lines[start.unwrap() + 1].left } else { left.max(indent.min(left + 0.01)) };
            let lines = w.wrap(para, edge - indent + more, edge - body + more)?;
            let count = lines.len();
            for (j, r) in lines.into_iter().enumerate() {
                if row > 0 {
                    // Old rows keep their exact height on the page.
                    base = if row < n && !moved { self.lines[row].base } else { base - lead };
                }
                let part = &para[r];
                let same = !restyled && row < n && {
                    let l = &self.lines[row];
                    part.len() == l.chars.len() && part.iter().enumerate().all(|(k, c)| c.old == Some((row, k)))
                };
                if same {
                    keep[row] = true;
                } else if !part.is_empty() {
                    let s = if j == 0 { indent } else { body };
                    let width = w.width(part)?;
                    let (s, fill) = match align {
                        Align::Left => (s, None),
                        Align::Center => ((self.lines[0].left + self.lines[0].right - width) / 2.0, None),
                        Align::Right => (right - width, None),
                        Align::Both if j + 1 < count => (s, Some(right - s)),
                        Align::Both if rtl => (right - width, None),
                        Align::Both => (s, None),
                    };
                    w.place(part, s, base, fill)?;
                    span.s0 = span.s0.min(s);
                    span.s1 = span.s1.max(s + width);
                    span.t1 = span.t1.max(base + part.iter().map(|c| c.style.size).fold(0.0, f32::max));
                }
                span.t0 = span.t0.min(base);
                row += 1;
            }
        }
        span.t0 -= 0.35 * self.lines[0].size * scale.max(1.0);
        Ok(span)
    }
}

/// A piece of output that becomes one text object.
struct Run {
    style: Style,
    /// Code or character, its text, and its place along the line.
    items: Vec<(Code, char, f32)>,
    base: f32,
    note: Option<Note>,
    /// The text that readers have to be told, because its glyphs do not say it: see `lone` and `place`.
    told: Option<String>,
}

/// Measures characters and builds text objects.
struct Setter {
    p: P,
    doc: FPDF_DOCUMENT,
    fonts: std::rc::Rc<crate::FontStore>,
    objs: Vec<Obj>,
    dir: (f32, f32),
    /// Widths of the characters that a font of the document can draw, by font size 1.
    known: HashMap<(usize, char), f32>,
    codes: HashMap<(usize, char), Code>,
    subsets: HashMap<ID, Subset>,
    shaped: HashMap<(ID, String, Option<bool>), Vec<Glyph>>,
    /// Exact distance from each old character to the next, by line and index.
    gaps: HashMap<(usize, usize), f32>,
    runs: Vec<Run>,
    /// Lines under and through text: from, to, baseline, look, font size.
    rules: Vec<(f32, f32, f32, Rule, f32)>,
    /// Width of a space in fonts that have none.
    blank: HashMap<usize, f32>,
    /// All spaces of the line get the same width.
    even: bool,
    /// The next letter begins a new object.
    fresh: bool,
    /// The paragraph runs from right to left.
    right: bool,
    /// The document's own font cannot be asked for brackets there, see `pair`.
    turned: bool,
    /// What to note about the text that is placed next.
    note: Option<Note>,
    /// A last change to everything: turning and moving on the page.
    after: Option<crate::surgery::Mat>,
}

enum Unit {
    Own(usize, f32),
    Sys(Range<usize>, Vec<Glyph>),
}

impl Setter {
    fn new(d: &Doc, objs: Vec<Obj>, dir: (f32, f32)) -> Self {
        Setter { p: d.p, doc: d.raw.doc, fonts: d.fonts.clone(), objs, dir, known: HashMap::new(), codes: HashMap::new(), subsets: HashMap::new(), shaped: HashMap::new(), gaps: HashMap::new(), runs: vec![], rules: vec![], blank: HashMap::new(), even: false, fresh: false, right: false, turned: false, note: None, after: None }
    }

    /// Finds out which characters the document's own fonts can draw, and how wide those are.
    fn learn(&mut self, d: &Doc, new: &[NewCh]) -> Result<()> {
        if d.plain_fonts {
            return Ok(());
        }
        let mut want: HashMap<usize, HashSet<char>> = HashMap::new();
        let turns = new.iter().any(|c| crate::order::rtl(c.u));
        for c in new.iter().filter(|c| c.style.face.is_none() && c.u != '\n' && !self.objs[c.style.obj].type3) {
            let w = want.entry(self.objs[c.style.obj].font as usize).or_default();
            w.insert(c.u);
            if self.right || turns {
                w.insert(crate::order::mirror(c.u));
            }
        }
        for (f, chars) in want {
            // What the page shows of this font.
            let mut seen: HashMap<char, Ink> = HashMap::new();
            for o in self.objs.iter().filter(|o| o.font as usize == f) {
                for (i, c) in o.chars.iter().enumerate() {
                    // The letters of a ligature are not proof that the font has them one by one.
                    let part = |a: &Ch, b: &Ch| (a.adv - b.adv).abs() < 1e-6 && (a.s + a.adv - b.s).abs() < 1e-4 && "fil".contains(a.u) && "fil".contains(b.u);
                    if !(i > 0 && part(&o.chars[i - 1], c) || o.chars.get(i + 1).is_some_and(|n| part(c, n))) {
                        let e = seen.entry(c.u).or_insert(c.ink);
                        *e = e.or(c.ink);
                    }
                }
            }
            let font = f as FPDF_FONT;
            let more = self.beyond(font);
            let mut need: Vec<char> = chars.into_iter().filter(|c| seen.contains_key(c) || more(*c)).collect();
            // In a fixed order, so that a font measured twice has the same widths to the last digit.
            need.sort_unstable();
            let text: Vec<Code> = need.iter().map(|c| Code::Text(*c)).collect();
            let all: Vec<Code> = (0..256).map(Code::Number).collect();
            let fits = |c: char, ink: Ink| {
                let drawn = ink.is_some_and(|i| i[2] - i[0] > 0.001 && i[3] - i[1] > 0.001);
                match seen.get(&c).copied().flatten() {
                    _ if c == ' ' => true,
                    // It has to be the very shape that the page shows for this character.
                    Some(was) if was[2] - was[0] > 0.001 => drawn && was.iter().zip(ink.unwrap()).all(|(a, b)| (a - b).abs() < 0.02),
                    _ => drawn,
                }
            };
            let numbers: HashMap<char, (Code, f32)> = self.probe(font, &all)?.into_iter().filter(|x| fits(x.1, x.3)).map(|x| (x.1, (x.0, x.2))).collect();
            let found = if need.iter().all(|c| numbers.contains_key(c)) {
                numbers
            } else {
                let mut m = numbers;
                m.extend(self.probe(font, &text)?.into_iter().filter(|x| x.0 == Code::Text(x.1) && fits(x.1, x.3)).map(|x| (x.1, (x.0, x.2))));
                m
            };
            for c in need {
                if let Some(&(code, w)) = found.get(&c) {
                    self.known.insert((f, c), w);
                    self.codes.insert((f, c), code);
                }
            }
        }
        Ok(())
    }

    /// Characters that a font can be trusted to have although the page does not show them.
    fn beyond(&self, font: FPDF_FONT) -> impl Fn(char) -> bool {
        let mut name = [0u8; 256];
        let data = unsafe {
            self.p.FPDFFont_GetBaseFontName(font, name.as_mut_ptr() as _, 256);
            let mut n = 0;
            self.p.FPDFFont_GetFontData(font, std::ptr::null_mut(), 0, &mut n);
            let mut b = vec![0u8; n as usize];
            self.p.FPDFFont_GetFontData(font, b.as_mut_ptr(), b.len() as _, &mut n);
            b
        };
        // Such a name marks a font that holds only the letters the document needed.
        let part = name[6] == b'+';
        let embedded = unsafe { self.p.FPDFFont_GetIsEmbedded(font) } == 1;
        move |c| match (ttf_parser::Face::parse(&data, 0), embedded) {
            _ if part => false,
            (Ok(f), true) => f.glyph_index(c).is_some_and(|g| c == ' ' || f.glyph_bounding_box(g).is_some()),
            (_, false) => (' '..='~').contains(&c) || ('\u{a1}'..='\u{ff}').contains(&c),
            _ => false,
        }
    }

    /// Writes characters on a spare page and reads them back: code, character, width and shape.
    fn probe(&self, font: FPDF_FONT, codes: &[Code]) -> Result<Vec<(Code, char, f32, Ink)>> {
        const STEP: f32 = 400.0;
        let mut out = vec![];
        unsafe {
            let o = self.p.FPDFPageObj_CreateTextObj(self.doc, font, 100.0);
            if o.is_null() || codes.is_empty() {
                return Ok(out);
            }
            let numbers: Vec<u32> = codes.iter().filter_map(|c| if let Code::Number(n) = c { Some(*n) } else { None }).collect();
            if numbers.is_empty() {
                let s: String = codes.iter().filter_map(|c| if let Code::Text(c) = c { Some(*c) } else { None }).collect();
                self.p.FPDFText_SetText(o, crate::wide(&s).as_ptr());
            } else {
                self.p.FPDFText_SetCharcodes(o, numbers.as_ptr(), numbers.len() as _);
            }
            let at: Vec<f32> = (1..codes.len()).map(|i| i as f32 * STEP).collect();
            if !at.is_empty() && self.p.FPDFText_SetPositions(o, at.as_ptr(), at.len() as _) == 0 {
                self.p.FPDFPageObj_Destroy(o);
                return Ok(out);
            }
            let last = self.p.FPDF_GetPageCount(self.doc);
            let page = self.p.FPDFPage_New(self.doc, last, (codes.len() as f32 * STEP) as f64, 200.0);
            self.p.FPDFPageObj_Transform(o, 1.0, 0.0, 0.0, 1.0, 0.0, 50.0);
            self.p.FPDFPage_InsertObject(page, o);
            let tp = self.p.FPDFText_LoadPage(page);
            let mut before = usize::MAX;
            for k in 0..self.p.FPDFText_CountChars(tp) {
                if self.p.FPDFText_IsGenerated(tp, k) == 1 {
                    continue;
                }
                let (mut x, mut y) = (0.0f64, 0.0f64);
                self.p.FPDFText_GetCharOrigin(tp, k, &mut x, &mut y);
                let i = (x as f32 / STEP).round() as usize;
                if i == before {
                    // One code for several letters cannot stand for the first of them.
                    if out.last().is_some_and(|l: &(Code, char, f32, Ink)| l.0 == codes[i]) {
                        out.pop();
                    }
                    continue;
                }
                before = i;
                let u = match self.p.FPDFText_GetUnicode(tp, k) {
                    2 | 0xAD => '-',
                    u => char::from_u32(u).unwrap_or('\0'),
                };
                let mut r = FS_RECTF { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 };
                self.p.FPDFText_GetLooseCharBox(tp, k, &mut r);
                if i < codes.len() && r.right > r.left {
                    let w = advance(self.p, tp, k, font, u, x as f32, 100.0, &r);
                    out.push((codes[i], u, w / 100.0, ink(self.p, tp, k, x as f32, y as f32, 100.0)));
                }
            }
            self.p.FPDFText_ClosePage(tp);
            self.p.FPDF_ClosePage(page);
            self.p.FPDFPage_Delete(self.doc, last);
        }
        Ok(out)
    }

    /// Gives a system font to every character that the document's own font cannot draw.
    fn resolve(&self, d: &Doc, mut new: Vec<NewCh>) -> Result<Vec<NewCh>> {
        use crate::order;
        let levels = order::levels(&new.iter().map(|c| c.u).collect::<Vec<_>>(), self.right);
        // The document's own font draws letters one by one. Those that join or carry signs need a real font.
        let hard = |i: usize, new: &[NewCh]| levels.is_some() && (self.turned && levels.as_ref().is_some_and(|l| l[i].is_rtl()) && order::mirror(new[i].u) != new[i].u || order::joins(new[i].u) || order::sign(new[i].u) || new.get(i + 1).is_some_and(|n| order::sign(n.u)));
        for i in 0..new.len() {
            let c = &new[i];
            if c.u == '\n' {
                continue;
            }
            let drawn = if levels.as_ref().is_some_and(|l| l[i].is_rtl()) { order::mirror(c.u) } else { c.u };
            let own = c.style.face.is_none() && !hard(i, &new) && (self.known.contains_key(&(self.objs[c.style.obj].font as usize, drawn)) || c.u == ' ' && !self.objs[c.style.obj].type3);
            if own {
                continue;
            }
            let first = match c.style.face {
                Some(f) => f,
                None => d.fonts.pick(&c.style.look)?,
            };
            let Some(f) = d.fonts.for_char(first, c.u, &c.style.look) else { bail!("No font on this computer has the character \u{201c}{}\u{201d}.", c.u) };
            new[i].style.face = Some(f);
        }
        // Letters that join, such as Bengali, have to come from one font within a word.
        for i in 1..new.len() {
            let (a, b) = new.split_at_mut(i);
            let (p, c) = (&a[i - 1], &mut b[0]);
            let mark = c.u as u32 > 0x2FF && !c.u.is_whitespace();
            if mark && c.style.face.is_some() && p.style.face.is_some() && p.style.face != c.style.face && !p.u.is_whitespace() && d.fonts.for_char(p.style.face.unwrap(), c.u, &c.style.look) == p.style.face {
                c.style.face = p.style.face;
            }
        }
        Ok(new)
    }

    /// Splits a word into characters of the document's fonts and shaped pieces of system fonts.
    fn units(&mut self, part: &[NewCh]) -> Result<Vec<Unit>> {
        let mut out = vec![];
        let levels = self.levels(part);
        let level = |i: usize| levels.as_ref().map(|l| l[i]);
        let mut i = 0;
        while i < part.len() {
            let c = &part[i];
            let Some(face) = c.style.face else {
                let o = &self.objs[c.style.obj];
                let k = c.style.size / (o.size * o.m[2].hypot(o.m[3]));
                let plain = self.known.get(&(o.font as usize, c.u)).or_else(|| self.blank.get(&(o.font as usize))).map_or(0.25, |w| *w) * c.style.size * c.style.wide;
                let k = if levels.is_none() && (c.style.wide / o.wide().max(1e-6) - 1.0).abs() < 1e-3 { k } else { 0.0 };
                // Neighbours that stay neighbours keep their exact distance, and so their kerning.
                let adv = match (c.old, part.get(i + 1).and_then(|n| n.old)) {
                    (Some((l, a)), Some((m, b))) if l == m && a != usize::MAX && b == a + 1 && k > 0.0 && c.style.track.is_none() && !(c.u == ' ' && (self.even || c.style.space.is_some())) => self.gaps.get(&(l, a)).map_or(plain, |g| g * k),
                    _ => plain + self.extra(c),
                };
                out.push(Unit::Own(i, adv));
                i += 1;
                continue;
            };
            let mut j = i + 1;
            while j < part.len() && part[j].style == c.style && (part[j].u == ' ') == (c.u == ' ') && level(j) == level(i) {
                j += 1;
            }
            let word: String = part[i..j].iter().map(|c| c.u).collect();
            let right = level(i).map(|l| l.is_rtl());
            let g = match self.shaped.get(&(face, word.clone(), right)) {
                Some(g) => g.clone(),
                None => {
                    let g = self.fonts.shape(face, &word, right)?;
                    self.shaped.insert((face, word, right), g.clone());
                    g
                }
            };
            let g = g.into_iter().map(|g| self.spaced(g, c)).collect();
            out.push(Unit::Sys(i..j, g));
            i = j;
        }
        Ok(out)
    }

    fn levels(&self, part: &[NewCh]) -> Option<Vec<unicode_bidi::Level>> {
        crate::order::levels(&part.iter().map(|c| c.u).collect::<Vec<_>>(), self.right)
    }
    /// Remembers how far the letters of a line are apart.
    fn gaps(&mut self, i: usize, l: &Line) {
        self.turned |= l.turned;
        if !l.mixed {
            self.gaps.extend(l.chars.windows(2).enumerate().map(|(k, c)| ((i, k), c[1].s - c[0].s)));
        }
    }

    /// The room after a letter beyond its own width.
    fn extra(&self, c: &NewCh) -> f32 {
        let st = &c.style;
        let (track, mut space) = (st.track.unwrap_or(st.loose.0), st.space.unwrap_or(st.loose.1));
        if st.track.is_some() || st.space.is_some() {
            // Words that come closer than this could no longer be told apart.
            space = space.max(-0.06 * st.size - 2.0 * track.min(0.0));
        }
        track + if c.u == ' ' && !self.even { space } else { 0.0 }
    }
    /// Widens a glyph of a system font as its style asks. Letters that join must not be pulled apart.
    fn spaced(&self, mut g: Glyph, c: &NewCh) -> Glyph {
        let st = &c.style;
        let joined = g.text.chars().next().is_none_or(|c| (0x590..0x1D00).contains(&(c as u32)));
        g.adv = g.adv * st.wide + if joined { 0.0 } else { self.extra(c) / st.size };
        g.dx *= st.wide;
        g
    }

    fn width(&mut self, part: &[NewCh]) -> Result<f32> {
        Ok(self
            .units(part)?
            .iter()
            .map(|u| match u {
                Unit::Own(_, a) => *a,
                Unit::Sys(r, g) => g.iter().map(|g| g.adv).sum::<f32>() * part[r.start].style.size,
            })
            .sum())
    }

    /// Greedy line breaking. The ranges leave out the blanks at the breaks.
    fn wrap(&mut self, chars: &[NewCh], first: f32, rest: f32) -> Result<Vec<Range<usize>>> {
        let mut words: Vec<Range<usize>> = vec![];
        let mut i = 0;
        while i < chars.len() {
            if chars[i].u == ' ' {
                i += 1;
                continue;
            }
            // A word may also break after a hyphen between two letters.
            let j = (i..chars.len()).find(|&j| chars[j].u == ' ' || j > i + 1 && chars[j - 1].u == '-' && chars[j].u.is_alphabetic() && chars[j - 2].u.is_alphabetic()).unwrap_or(chars.len());
            words.push(i..j);
            i = j;
        }
        let Some(head) = words.first() else { return Ok(vec![0..0]) };
        // Blanks typed at the start of a paragraph are kept.
        let mut lines = vec![0..head.end];
        for w in words.into_iter().skip(1) {
            let limit = if lines.len() == 1 { first } else { rest };
            let cur = lines.last_mut().unwrap();
            if self.width(&chars[cur.start..w.end])? <= limit + 0.3 {
                cur.end = w.end;
            } else {
                lines.push(w);
            }
        }
        Ok(lines)
    }

    /// Like `wrap`, but also breaks words that are wider than a line on their own.
    fn wrap_all(&mut self, chars: &[NewCh], width: f32) -> Result<Vec<Range<usize>>> {
        let mut out = vec![];
        for mut r in self.wrap(chars, width, width)? {
            while r.len() > 1 && self.width(&chars[r.clone()])? > width + 0.3 {
                let mut n = 1;
                while n < r.len() && self.width(&chars[r.start..r.start + n + 1])? <= width {
                    n += 1;
                }
                // A letter keeps the marks that belong to it.
                let mark = |i: usize| matches!(chars[r.start + i].u, '\u{300}'..='\u{36f}' | '\u{200d}' | '\u{fe00}'..='\u{fe0f}') || !crate::fonts::joining(chars[r.start + i].u).is_empty();
                n = (1..=n).rev().find(|&i| i < r.len() && !mark(i)).unwrap_or(n);
                out.push(r.start..r.start + n);
                r.start += n;
            }
            out.push(r);
        }
        Ok(out)
    }

    /// Lays out one line. `fill` stretches the blanks so that the line gets that width.
    fn place(&mut self, part: &[NewCh], s: f32, base: f32, fill: Option<f32>) -> Result<()> {
        let blanks = part.iter().filter(|c| c.u == ' ').count();
        let extra = match fill {
            Some(w) if blanks > 0 => {
                let e = (w - self.width(part)?) / blanks as f32;
                // A few words on a wide line look worse stretched than ragged.
                if e < part[0].style.size { e } else { 0.0 }
            }
            _ => 0.0,
        };
        let mut at = s;
        let head = |u: &Unit| match u { Unit::Own(i, _) => *i, Unit::Sys(r, _) => r.start };
        let levels = self.levels(part);
        let mut units: Vec<Option<Unit>> = self.units(part)?.into_iter().map(Some).collect();
        let order: Vec<usize> = match &levels {
            Some(l) => crate::order::shown(&units.iter().flatten().map(|u| l[head(u)]).collect::<Vec<_>>()),
            None => (0..units.len()).collect(),
        };
        for u in order {
            let Some(u) = units[u].take() else { continue };
            let (from, first) = (at, head(&u));
            match u {
                Unit::Own(i, adv) => {
                    let c = &part[i];
                    let u = if levels.as_ref().is_some_and(|l| l[i].is_rtl()) { crate::order::mirror(c.u) } else { c.u };
                    if let Some(&code) = self.codes.get(&(self.objs[c.style.obj].font as usize, u)) {
                        self.push(&c.style, base + c.style.rise, (code, u, at));
                    }
                    at += adv + if c.u == ' ' { extra } else { 0.0 };
                }
                Unit::Sys(r, glyphs) => {
                    let c = &part[r.start];
                    let face = c.style.face.unwrap();
                    // Where one letter is drawn in several parts, as in Bengali, the word says its text as a whole.
                    // Otherwise other programs find something between its letters.
                    let back = levels.as_ref().is_some_and(|l| l[r.start].is_rtl());
                    let word = (!back && glyphs.iter().any(|g| g.text.is_empty()) && glyphs.windows(2).all(|g| g[0].dy == g[1].dy)).then(|| part[r.clone()].iter().map(|c| c.u).collect::<String>());
                    let before = self.runs.len();
                    self.fresh = word.is_some();
                    for g in glyphs {
                        let cid = self.subsets.entry(face).or_default().cid(&g);
                        self.push(&c.style, base + c.style.rise + g.dy * c.style.size, (Code::Number(cid), c.u, at + g.dx * c.style.size));
                        at += g.adv * c.style.size + if c.u == ' ' { extra } else { 0.0 };
                        self.fresh = false;
                    }
                    if self.runs.len() == before + 1 {
                        if let Some(r) = self.runs.last_mut().filter(|_| word.is_some()) {
                            r.told = word;
                        }
                    }
                }
            }
            let st = &part[first].style;
            for rule in [st.under, st.strike].into_iter().flatten() {
                match self.rules.iter_mut().rev().take(2).find(|r| r.3 == rule && r.4 == st.size && (r.1 - from).abs() < 0.01 && r.2 == base + st.rise) {
                    Some(r) => r.1 = at,
                    None => self.rules.push((from, at, base + st.rise, rule, st.size)),
                }
            }
        }
        Ok(())
    }

    fn push(&mut self, style: &Style, base: f32, item: (Code, char, f32)) {
        let font = |s: &Style, o: &[Obj]| s.face.is_none().then(|| o[s.obj].font as usize);
        if let Some(r) = self.runs.last_mut() {
            let same = r.style.face == style.face && r.style.size == style.size && r.style.color == style.color && r.style.wide == style.wide && r.note == self.note && font(&r.style, &self.objs) == font(style, &self.objs) && self.objs[r.style.obj].mode == self.objs[style.obj].mode && self.objs[r.style.obj].m == self.objs[style.obj].m;
            let last = r.items.last().map_or(0.0, |i| i.2);
            let kind = matches!(r.items[0].0, Code::Number(_)) == matches!(item.0, Code::Number(_));
            if !self.fresh && r.told.is_none() && same && kind && (r.base - base).abs() < 1e-3 && item.2 >= last && item.2 - last < 6.0 * style.size {
                r.items.push(item);
                return;
            }
        }
        self.runs.push(Run { style: style.clone(), items: vec![item], base, note: self.note.clone(), told: None });
    }

    /// PDFium takes a letter for the second print of a bold one if the same letter stands close before it, measured by
    /// its own size. Next to small text a huge letter is too close by that, and would be left out when the page is read.
    /// Such letters become objects of their own that say which text they are.
    fn lone(&mut self) {
        let font = |r: &Run| r.style.face.map_or_else(|| Err(self.objs[r.style.obj].font as usize), Ok);
        let old = self.objs.iter().flat_map(|o| o.chars.iter().map(|c| (Err(o.font as usize), c.u, c.s, c.t, o.eff())));
        let new = self.runs.iter().flat_map(|r| r.items.iter().map(move |i| (font(r), i.1, i.2, r.base, r.style.size)));
        let all: Vec<_> = old.chain(new).filter(|c| c.1 != ' ').collect();
        let close = |r: &Run, i: &(Code, char, f32)| {
            let (f, reach) = (font(r), 0.08 * r.style.size * r.style.wide.max(1.0));
            all.iter().any(|c| c.4 < 0.9 * r.style.size && c.1 == i.1 && c.0 == f && (c.2 - i.2).abs() < reach && (c.3 - r.base).abs() < reach)
        };
        let mut out = vec![];
        for r in std::mem::take(&mut self.runs) {
            if r.told.is_some() {
                out.push(r);
                continue;
            }
            let r = &r;
            let mut rest = r.items.clone();
            while !rest.is_empty() {
                let told = close(r, &rest[0]).then(|| rest[0].1.to_string());
                let n = if told.is_some() { 1 } else { rest.iter().position(|i| close(r, i)).unwrap_or(rest.len()) };
                let next = rest.split_off(n);
                out.push(Run { style: r.style.clone(), items: std::mem::replace(&mut rest, next), base: r.base, note: r.note.clone(), told });
            }
        }
        self.runs = out;
    }

    fn finish(mut self) -> Result<Vec<FPDF_PAGEOBJECT>> {
        self.lone();
        let mut fonts = HashMap::new();
        for (id, s) in &self.subsets {
            fonts.insert(*id, s.embed(&self.fonts, self.p, self.doc, *id)?);
        }
        let mut out = vec![];
        for r in std::mem::take(&mut self.runs) {
            if r.items.iter().all(|i| i.1 == ' ') {
                continue;
            }
            let o = &self.objs[r.style.obj];
            let (font, size, m) = match r.style.face {
                Some(f) => (fonts[&f], r.style.size, [self.dir.0 * r.style.wide, self.dir.1 * r.style.wide, -self.dir.1, self.dir.0]),
                None => {
                    let k = r.style.size / o.eff();
                    let w = k * r.style.wide / o.wide().max(1e-6);
                    (o.font, o.size, [o.m[0] * w, o.m[1] * w, o.m[2] * k, o.m[3] * k])
                }
            };
            unsafe {
                let t = self.p.FPDFPageObj_CreateTextObj(self.doc, font, size);
                if t.is_null() {
                    bail!("New text could not be created.");
                }
                let numbers: Vec<u32> = r.items.iter().filter_map(|i| if let Code::Number(n) = i.0 { Some(n) } else { None }).collect();
                let ok = if numbers.is_empty() {
                    let s: String = r.items.iter().map(|i| i.1).collect();
                    self.p.FPDFText_SetText(t, crate::wide(&s).as_ptr())
                } else {
                    self.p.FPDFText_SetCharcodes(t, numbers.as_ptr(), numbers.len() as _)
                };
                if ok == 0 {
                    bail!("New text could not be written.");
                }
                let k = m[0].hypot(m[1]);
                let pos: Vec<f32> = r.items[1..].iter().map(|i| (i.2 - r.items[0].2) / k).collect();
                if !pos.is_empty() && self.p.FPDFText_SetPositions(t, pos.as_ptr(), pos.len() as _) == 0 {
                    bail!("New text could not be placed.");
                }
                let c = r.style.color;
                self.p.FPDFPageObj_SetFillColor(t, c[0], c[1], c[2], c[3]);
                if o.mode > 0 && o.mode <= 3 {
                    self.p.FPDFTextObj_SetTextRenderMode(t, o.mode);
                    self.p.FPDFPageObj_SetStrokeColor(t, c[0], c[1], c[2], c[3]);
                }
                let (s, b) = (r.items[0].2, r.base);
                let full = [m[0], m[1], m[2], m[3], s * self.dir.0 - b * self.dir.1, s * self.dir.1 + b * self.dir.0];
                let [a, b, c, d, e, f] = self.after.map_or(full, |x| crate::surgery::mul(full, x));
                self.p.FPDFPageObj_SetMatrix(t, &FS_MATRIX { a, b, c, d, e, f });
                if let Some(n) = &r.note {
                    n.write(self.p, self.doc, t);
                }
                if let Some(told) = &r.told {
                    let m = self.p.FPDFPageObj_AddMark(t, c"Span".as_ptr());
                    let text: Vec<u8> = [0xFE, 0xFF].into_iter().chain(told.encode_utf16().flat_map(u16::to_be_bytes)).collect();
                    self.p.FPDFPageObjMark_SetBlobParam(self.doc, t, m, c"ActualText".as_ptr(), text.as_ptr() as _, text.len() as _);
                }
                out.push(t);
            }
        }
        for (_, f) in fonts {
            unsafe { self.p.FPDFFont_Close(f) };
        }
        out.extend(self.rules.iter().map(|r| self.rule(r)));
        Ok(out)
    }
}

impl PageText {
    fn count(&self) -> HashMap<char, i32> {
        let mut n = HashMap::new();
        self.objs.iter().flat_map(|o| &o.chars).for_each(|c| *n.entry(c.u).or_default() += 1);
        n
    }
    /// The visible or the hidden lines of the page, and the looks that their letters refer to.
    pub(crate) fn segs(&self, geo: &Geo, hidden: bool) -> (Vec<Seg>, Vec<Face>) {
        let faces = self.objs.iter().map(|o| Face { look: o.look.clone(), size: o.eff(), color: [o.color[0] as u8, o.color[1] as u8, o.color[2] as u8] }).collect();
        let mut out = vec![];
        for b in &self.blocks {
            let v = b.view(0, &self.objs, geo);
            let angle = if v.angle.abs() < 1.0 { 0.0 } else { v.angle };
            for (l, lv) in b.lines.iter().zip(&v.lines).filter(|(l, _)| (self.objs[l.objs[0]].mode == 3) == hidden) {
                let d = b.dir;
                let at = |s: f32| geo.view(s * d.0 - l.base * d.1, s * d.1 + l.base * d.0);
                let ch = |c: &Ch| SegCh { u: c.u, x: if angle == 0.0 { at(c.s).0 } else { lv.rect.x }, w: c.adv, rise: c.t - l.base, face: c.obj };
                if angle != 0.0 {
                    out.push(Seg { x0: lv.rect.x, x1: lv.rect.x + lv.rect.w, base: lv.rect.y + lv.rect.h, size: l.size, angle, rect: lv.rect, chars: l.chars.iter().map(ch).collect() });
                    continue;
                }
                // Wide gaps may stand between two columns.
                let mut from = 0;
                let mut last: Option<&Ch> = None;
                for i in 0..=l.chars.len() {
                    let c = l.chars.get(i);
                    if c.is_some_and(|c| c.u.is_whitespace()) {
                        continue;
                    }
                    if let Some(p) = last.filter(|p| c.is_none_or(|c| c.s - p.s - p.adv > 0.5 * l.size)) {
                        let part = &l.chars[from..i];
                        let part = &part[..part.iter().rposition(|c| !c.u.is_whitespace()).map_or(0, |k| k + 1)];
                        let (x0, x1) = (at(part[0].s).0, at(p.s + p.adv).0);
                        out.push(Seg { x0, x1, base: at(l.left).1, size: l.size, angle, rect: Rect { x: x0, w: x1 - x0, ..lv.rect }, chars: part.iter().map(ch).collect() });
                        from = i;
                    }
                    if last.is_none() {
                        from = i;
                    }
                    last = c;
                }
            }
        }
        (out, faces)
    }
    /// The number of letters in the fonts that are asked for by name.
    pub(crate) fn count_of(&self, font: impl Fn(&str) -> bool) -> usize {
        self.objs.iter().filter(|o| font(&o.look.family)).map(|o| o.chars.iter().filter(|c| c.u != ' ').count()).sum()
    }
    /// Where the letters in those fonts are.
    pub(crate) fn boxes(&self, font: impl Fn(&str) -> bool) -> Vec<(f32, f32, f32, f32)> {
        self.objs.iter().filter(|o| font(&o.look.family)).flat_map(|o| o.chars.iter().filter(|c| c.u != ' ').map(|c| o.space(c, -0.25, 0.85))).collect()
    }
    pub(crate) fn chars_in(&self, r: (f32, f32, f32, f32)) -> String {
        self.objs.iter().flat_map(|o| o.chars.iter().filter(|c| c.u != ' ' && o.covered(c, r)).map(|c| c.u)).collect()
    }
}

impl Obj {
    fn covered(&self, c: &Ch, r: (f32, f32, f32, f32)) -> bool {
        // The part of the character between its baseline and the height of a small letter.
        // A little narrower than its space, just as in `cut`, so that a letter that only touches the area stays.
        let e = (0.02 * self.eff()).min(c.adv.abs() * 0.1);
        crate::graphics::overlap(self.space(&Ch { s: c.s + e, adv: c.adv - 2.0 * e, ..*c }, 0.0, 0.5), r)
    }
    /// The space of a character on the page, between two heights in parts of the font size.
    fn space(&self, c: &Ch, low: f32, high: f32) -> (f32, f32, f32, f32) {
        let (d, e) = (self.dir(), self.eff());
        let at = |s: f32, t: f32| (s * d.0 - t * d.1, s * d.1 + t * d.0);
        let (p, q) = (at(c.s, c.t + low * e), at(c.s + c.adv, c.t + high * e));
        (p.0.min(q.0), p.1.min(q.1), p.0.max(q.0), p.1.max(q.1))
    }
}

impl Doc {
    /// Removes the characters inside an area, and leaves the others of the same objects exactly in place.
    /// Without `rest`, the others are removed as well. Returns where the characters in the area were.
    pub(crate) fn cut_text(&mut self, page: usize, t: &PageText, r: (f32, f32, f32, f32), rest: bool) -> Result<Vec<(f32, f32, f32, f32)>> {
        let ids: Vec<usize> = (0..t.objs.len()).filter(|&o| t.objs[o].chars.iter().any(|c| t.objs[o].covered(c, r))).collect();
        if ids.is_empty() {
            return Ok(vec![]);
        }
        let mut made = vec![];
        for &o in &ids {
            let ob = t.objs[o].clone();
            let left: Vec<Ch> = ob.chars.iter().filter(|c| rest && !ob.covered(c, r)).copied().collect();
            let mut w = Setter::new(self, t.objs.clone(), ob.dir());
            let style = Style::of(o, &ob);
            let new: Vec<NewCh> = left.iter().map(|c| NewCh { u: c.u, old: None, style: style.clone() }).collect();
            w.learn(self, &new)?;
            let new = w.resolve(self, new)?;
            for (c, n) in left.iter().zip(&new) {
                if c.u != ' ' {
                    w.place(std::slice::from_ref(n), c.s, c.t, None)?;
                }
            }
            made.extend(w.finish()?);
        }
        let gone: Vec<_> = ids.iter().map(|&o| t.objs[o].h).collect();
        self.exchange(page, t, &gone, made)?;
        Ok(ids.iter().flat_map(|&o| t.objs[o].chars.iter().map(move |c| (o, c))).filter(|(o, c)| t.objs[*o].covered(c, r)).map(|(o, c)| t.objs[o].space(c, -0.4, 1.1)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tahoma on Windows draws a letter and its two signs as one glyph, which starts left of the quotation mark's end.
    #[test]
    fn a_letter_starts_where_its_glyph_starts() {
        let places = [('"', 100.0, 4.81, 17), ('\u{5df}', 104.82, 4.33, 16), ('\u{5b5}', 109.16, 3.88, 12), ('\u{5bc}', 113.03, 3.88, 13), ('"', 116.61, 4.81, 11), ('\u{5db}', 116.91, 3.88, 14)];
        let chars = places.map(|(u, s, adv, seq)| Ch { u, s, t: 0.0, adv, obj: 0, gap: false, seq, apart: false, ink: None }).to_vec();
        let mut l = Line { objs: vec![0], chars, left: 100.0, right: 121.42, base: 0.0, size: 12.0, note: None, marks: vec![], rtl: true, mixed: false, turned: false };
        l.read(true);
        assert_eq!(l.text(), "\"\u{5db}\u{5b5}\u{5bc}\u{5df}\"");
    }
}

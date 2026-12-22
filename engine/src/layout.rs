//! Finds out what a page is made of, in the order in which it is read: paragraphs, lists, tables, pictures and
//! columns. The writers of other kinds of files start from this.
use crate::fonts::Look;
use crate::surgery::{mul, Mat};
use crate::text::{Face, Seg, SegCh};
use crate::{ffi::*, Doc, Geo, Rect};
use anyhow::Result;
use std::io::Cursor;

/// A page as it is shown. All places are in points from its top left.
pub struct Laid {
    pub w: f32,
    pub h: f32,
    /// One below the other. Each has one or more columns.
    pub bands: Vec<Band>,
    /// Text that is not level.
    pub leaning: Vec<LaidPara>,
    /// The page is a picture with recognised text over it.
    pub scanned: bool,
    /// The last paragraph or table of the page before goes on here.
    pub flows: bool,
}
pub struct Band {
    pub columns: Vec<Column>,
}
pub struct Column {
    pub x0: f32,
    pub x1: f32,
    pub parts: Vec<LaidPart>,
    /// The last paragraph of the column before goes on here.
    pub flows: bool,
}
pub enum LaidPart {
    LaidPara(LaidPara),
    Table(Table),
    Picture(Image),
    /// A line across the page.
    Rule(Rect, [u8; 3]),
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
    Both,
}
#[derive(Clone, Debug)]
pub struct LaidPara {
    pub runs: Vec<Run>,
    pub rect: Rect,
    /// Clockwise, in degrees.
    pub angle: f32,
    pub align: Align,
    /// Where the first line and the others start, from the left edge of the column.
    pub first: f32,
    pub left: f32,
    /// How far long text stays away from the right edge of the column.
    pub right: f32,
    /// Distance from one line to the next. 0 if there is only one.
    pub lead: f32,
    /// Empty space above it.
    pub before: f32,
    /// Size of most of its text.
    pub size: f32,
    pub lines: usize,
    pub item: Option<Item>,
    pub rtl: bool,
}
/// The sign or number in front of a list item. It is not part of the text.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub sign: String,
    /// The value, for numbers and letters.
    pub number: Option<u32>,
    /// How deep the list is nested.
    pub level: usize,
}
#[derive(Clone, Debug, PartialEq)]
pub struct Run {
    pub text: String,
    pub look: Look,
    pub size: f32,
    pub color: [u8; 3],
    /// Raised or lowered against the line.
    pub shift: i8,
    pub underline: bool,
    pub link: Option<String>,
}
pub struct Table {
    pub rect: Rect,
    pub widths: Vec<f32>,
    pub rows: Vec<LaidRow>,
    pub ruled: bool,
}
pub struct LaidRow {
    pub height: f32,
    pub cells: Vec<Cell>,
}
pub struct Cell {
    pub column: usize,
    pub columns: usize,
    pub rows: usize,
    pub fill: Option<[u8; 3]>,
    pub paras: Vec<LaidPara>,
}
#[derive(Clone)]
pub struct Image {
    pub rect: Rect,
    /// A PNG or JPEG file.
    pub data: Vec<u8>,
    pub jpeg: bool,
}

impl LaidPara {
    pub fn text(&self) -> String {
        self.runs.iter().map(|r| r.text.as_str()).collect()
    }
    pub fn bold(&self) -> bool {
        self.runs.iter().filter(|r| !r.text.trim().is_empty()).all(|r| r.look.bold)
    }
}
impl Cell {
    pub fn text(&self) -> String {
        self.paras.iter().map(|p| match &p.item {
            Some(i) => format!("{} {}", i.sign, p.text()),
            None => p.text(),
        }).collect::<Vec<_>>().join("\n")
    }
}
impl Laid {
    pub fn parts(&self) -> impl Iterator<Item = &LaidPart> {
        self.bands.iter().flat_map(|b| &b.columns).flat_map(|c| &c.parts)
    }
    pub fn tables(&self) -> impl Iterator<Item = &Table> {
        self.parts().filter_map(|p| if let LaidPart::Table(t) = p { Some(t) } else { None })
    }
    /// All paragraphs, also those in tables.
    pub fn paras(&self) -> impl Iterator<Item = &LaidPara> {
        self.parts().flat_map(|p| match p {
            LaidPart::LaidPara(p) => vec![p],
            LaidPart::Table(t) => t.rows.iter().flat_map(|r| &r.cells).flat_map(|c| &c.paras).collect(),
            _ => vec![],
        }).chain(&self.leaning)
    }
}

/// What is drawn on a page besides text.
#[derive(Default)]
struct Art {
    /// Level lines: height, left and right end. Upright ones: place, upper and lower end.
    level: Vec<(f32, f32, f32, [u8; 3])>,
    upright: Vec<(f32, f32, f32)>,
    fills: Vec<(Rect, [u8; 3])>,
    /// Anything else that is not just boxes and lines.
    shapes: Vec<Rect>,
}

/// A line of text, put together from its pieces.
#[derive(Clone)]
struct Line {
    x0: f32,
    x1: f32,
    base: f32,
    size: f32,
    chars: Vec<SegCh>,
}

enum Thing {
    Text(Seg),
    Box(LaidPart),
}
impl Thing {
    fn x(&self) -> (f32, f32) {
        match self {
            Thing::Text(s) => (s.x0, s.x1),
            Thing::Box(p) => {
                let r = p.rect();
                (r.x, r.x + r.w)
            }
        }
    }
    /// Lower letters only, so that close lines do not touch.
    fn y(&self) -> (f32, f32) {
        match self {
            Thing::Text(s) => (s.base - 0.55 * s.size, s.base),
            Thing::Box(p) => {
                let r = p.rect();
                (r.y, r.y + r.h)
            }
        }
    }
}
impl LaidPart {
    pub fn rect(&self) -> Rect {
        match self {
            LaidPart::LaidPara(p) => p.rect,
            LaidPart::Table(t) => t.rect,
            LaidPart::Picture(i) => i.rect,
            LaidPart::Rule(r, _) => *r,
        }
    }
}

/// What the builders need to know about the whole page.
struct Page<'a> {
    faces: &'a [Face],
    links: &'a [(Rect, String)],
    /// Lines right below text.
    under: Vec<(f32, f32, f32)>,
    words: std::collections::HashSet<String>,
}

const HOLE: f32 = 0.01;

impl Doc {
    /// Reads the structure of a page.
    pub fn laid_out(&mut self, page: usize) -> Result<Laid> {
        self.structure(page, true)
    }
    /// `pictures` is off if only the text is wanted, for example because it will stand over a picture of the page.
    pub(crate) fn structure(&mut self, page: usize, pictures: bool) -> Result<Laid> {
        let geo = self.geo(page)?;
        let (w, h) = geo.size();
        let t = self.page_text(page)?;
        let (mut segs, mut faces) = t.segs(&geo, false);
        let hidden = t.segs(&geo, true);
        let count = |s: &[Seg]| s.iter().map(|s| s.chars.len()).sum::<usize>();
        let scanned = count(&hidden.0) > 20 && count(&hidden.0) > 3 * count(&segs);
        if scanned {
            let n = faces.len();
            // The font of recognised text says nothing.
            faces.extend(hidden.1.into_iter().map(|f| Face { look: Look { family: "Arial".into(), ..Look::default() }, size: (f.size * 2.0).round() / 2.0, color: [0; 3] }));
            segs.extend(hidden.0.into_iter().map(|mut s| {
                s.chars.iter_mut().for_each(|c| c.face += n);
                s
            }));
        }
        let page_box = Rect { x: 0.0, y: 0.0, w, h };
        segs.retain(|s| s.rect.overlaps(page_box));
        let (mut leaning, mut segs): (Vec<_>, Vec<_>) = segs.into_iter().partition(|s| s.angle != 0.0);
        let mut art = self.art(page, &geo)?;
        let links = self.web_links(page, &geo)?;

        let mut things: Vec<Thing> = vec![];
        let grids = grids(&art);
        let words = segs.iter().flat_map(|s| s.chars.iter().map(|c| c.u).collect::<String>().split_whitespace().map(|w| w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase()).collect::<Vec<_>>()).collect();
        let mut info = Page { faces: &faces, links: &links, under: vec![], words };
        for g in &grids {
            let area = g.rect();
            split_at_rules(&mut segs, g);
            let (inside, rest): (Vec<_>, Vec<_>) = segs.into_iter().partition(|s| middle(s.rect).0 > area.x && middle(s.rect).0 < area.x + area.w && s.base - 0.3 * s.size > area.y && s.base - 0.3 * s.size < area.y + area.h);
            segs = rest;
            match g.table(&info, &art, inside) {
                Ok(t) => {
                    let near = t.rect.grow(2.0);
                    art.level.retain(|l| !(l.0 > near.y && l.0 < near.y + near.h && l.1 > near.x && l.2 < near.x + near.w));
                    art.fills.retain(|f| f.0.meet(near).w * f.0.meet(near).h < 0.8 * f.0.w * f.0.h);
                    things.push(Thing::Box(LaidPart::Table(t)));
                }
                Err(mut back) => segs.append(&mut back),
            }
        }

        // A drawing is taken over as a picture, together with the few words in it.
        let taken: Vec<Rect> = things.iter().map(|t| if let Thing::Box(p) = t { p.rect() } else { Rect::default() }).collect();
        for mut r in drawings(&art, page_box).into_iter().filter(|_| pictures).filter(|r| !taken.iter().any(|t| t.overlaps(*r))) {
            // Shapes that cannot be seen often reach over the text above or below.
            let whole = r;
            // Counts all pieces of a line.
            let long = |s: &Seg| segs.iter().filter(|o| (o.base - s.base).abs() < 1.0).map(|o| o.chars.len()).sum::<usize>() > 45;
            for s in segs.iter().filter(|s| s.rect.overlaps(whole) && long(s)) {
                let (top, end) = (s.base - s.size, r.y + r.h);
                if top > r.y + 0.6 * r.h {
                    r.h = r.h.min(top - r.y);
                } else if s.base > r.y && s.base < r.y + 0.3 * r.h {
                    r = Rect { y: s.base + 0.3 * s.size, h: end - s.base - 0.3 * s.size, ..r };
                }
            }
            let inside = |s: &Seg| r.overlaps(Rect { x: middle(s.rect).0, y: middle(s.rect).1, w: HOLE, h: HOLE });
            let letters: usize = segs.iter().filter(|s| inside(s)).map(|s| s.chars.len()).sum();
            let many = segs.iter().filter(|s| inside(s) && s.chars.len() > 45).count();
            if many > 1 || letters > 400 {
                continue;
            }
            segs.retain(|s| !inside(s));
            leaning.retain(|s| !inside(s));
            art.level.retain(|l| !r.overlaps(Rect { x: l.1, y: l.0, w: l.2 - l.1, h: HOLE }));
            things.push(Thing::Box(LaidPart::Picture(self.cutout(page, r)?)));
        }
        for i in if pictures { self.images(page, &geo)? } else { vec![] } {
            let all = i.rect.w * i.rect.h > 0.6 * w * h;
            let drawn = things.iter().any(|t| matches!(t, Thing::Box(LaidPart::Picture(p)) if p.rect.meet(i.rect) == i.rect));
            // The picture of a page that was read is not needed twice, and neither is a background.
            if !(drawn || scanned && all || all && count(&segs) > 200) {
                things.push(Thing::Box(LaidPart::Picture(i)));
            }
        }
        for l in &art.level {
            let text = segs.iter().any(|s| l.0 > s.base && l.0 < s.base + 0.3 * s.size && l.1 < s.x1 && l.2 > s.x0 && l.2 - l.1 < s.x1 - s.x0 + 0.6 * s.size);
            if text {
                info.under.push((l.0, l.1, l.2));
            } else if l.2 - l.1 > 0.3 * w {
                things.push(Thing::Box(LaidPart::Rule(Rect { x: l.1, y: l.0, w: l.2 - l.1, h: 0.0 }, l.3)));
            }
        }
        things.extend(segs.into_iter().map(Thing::Text));
        // The space that text can fill. On a page with little on it, the paper tells where its middle is.
        let (l, r) = things.iter().map(Thing::x).fold((w, 0.0f32), |a, x| (a.0.min(x.0), a.1.max(x.1)));
        let (l, r) = if r - l > 0.6 * w { (l, r) } else { let m = l.min(w - r).max(0.0); (m, w - m) };
        let bands = arrange(&info, things, (l, r), 0);
        let leaning = leaning.into_iter().map(|s| {
            let (rect, angle) = (s.rect, s.angle);
            let l = Line { x0: s.x0, x1: s.x1, base: s.base, size: s.size, chars: s.chars };
            LaidPara { angle, ..para(&info, &[l], rect.x, rect.x + rect.w, None) }
        }).collect();
        Ok(Laid { w, h, bands, leaning, scanned, flows: false })
    }

    /// The places of links to the web.
    fn web_links(&mut self, page: usize, geo: &Geo) -> Result<Vec<(Rect, String)>> {
        let h = self.raw.page(page)?;
        let p = self.p;
        let (mut out, mut at) = (vec![], 0);
        unsafe {
            let mut l = std::ptr::null_mut();
            while p.FPDFLink_Enumerate(h, &mut at, &mut l) != 0 {
                let mut r: FS_RECTF = std::mem::zeroed();
                let mut b = vec![0u8; 4096];
                let n = p.FPDFAction_GetURIPath(self.raw.doc, p.FPDFLink_GetAction(l), b.as_mut_ptr() as _, b.len() as _) as usize;
                if n > 1 && n <= b.len() && p.FPDFLink_GetAnnotRect(l, &mut r) != 0 {
                    out.push((geo.view_rect(r.left, r.bottom, r.right, r.top), String::from_utf8_lossy(&b[..n - 1]).into_owned()));
                }
            }
        }
        Ok(out)
    }

    /// Lines, boxes and other shapes.
    fn art(&mut self, page: usize, geo: &Geo) -> Result<Art> {
        let h = self.raw.page(page)?;
        let p = self.p;
        let (w, high) = geo.size();
        let mut art = Art::default();
        let mut todo: Vec<(FPDF_PAGEOBJECT, Mat)> = unsafe { (0..p.FPDFPage_CountObjects(h)).rev().map(|k| (p.FPDFPage_GetObject(h, k), [1.0, 0.0, 0.0, 1.0, 0.0, 0.0])).collect() };
        while let Some((o, outer)) = todo.pop() {
            unsafe {
                let mut m: FS_MATRIX = std::mem::zeroed();
                p.FPDFPageObj_GetMatrix(o, &mut m);
                let m = mul([m.a, m.b, m.c, m.d, m.e, m.f], outer);
                match p.FPDFPageObj_GetType(o) as u32 {
                    FPDF_PAGEOBJ_FORM => todo.extend((0..p.FPDFFormObj_CountObjects(o)).rev().map(|j| (p.FPDFFormObj_GetObject(o, j as _), m))),
                    FPDF_PAGEOBJ_PATH => {
                        let (mut fill, mut stroke) = (0, 0);
                        p.FPDFPath_GetDrawMode(o, &mut fill, &mut stroke);
                        let color = |get: unsafe extern "C" fn(FPDF_PAGEOBJECT, *mut u32, *mut u32, *mut u32, *mut u32) -> i32| {
                            let (mut r, mut g, mut b, mut a) = (0, 0, 0, 255);
                            get(o, &mut r, &mut g, &mut b, &mut a);
                            ([r as u8, g as u8, b as u8], a)
                        };
                        let (inner, edge) = (color(p.FPDFPageObj_GetFillColor), color(p.FPDFPageObj_GetStrokeColor));
                        let (fill, stroke) = (fill != 0 && inner.1 > 0, stroke != 0 && edge.1 > 0);
                        if !fill && !stroke {
                            continue;
                        }
                        let mut parts: Vec<Vec<(f32, f32)>> = vec![];
                        let mut curved = false;
                        for k in 0..p.FPDFPath_CountSegments(o) {
                            let s = p.FPDFPath_GetPathSegment(o, k);
                            let (mut x, mut y) = (0.0, 0.0);
                            p.FPDFPathSegment_GetPoint(s, &mut x, &mut y);
                            let at = geo.view(x * m[0] + y * m[2] + m[4], x * m[1] + y * m[3] + m[5]);
                            let kind = p.FPDFPathSegment_GetType(s);
                            curved |= kind == FPDF_SEGMENT_BEZIERTO as i32;
                            if kind == FPDF_SEGMENT_MOVETO as i32 || parts.is_empty() {
                                parts.push(vec![]);
                            }
                            let part = parts.last_mut().unwrap();
                            part.push(at);
                            if p.FPDFPathSegment_GetClose(s) != 0 && part[0] != at {
                                let start = part[0];
                                part.push(start);
                            }
                        }
                        let hull = |q: &[(f32, f32)]| q.iter().map(|&a| Rect::from_corners(a, a)).reduce(Rect::union).unwrap_or_default();
                        if curved {
                            art.shapes.push(hull(&parts.concat()));
                            continue;
                        }
                        for q in parts.iter().filter(|q| q.len() > 1) {
                            let r = hull(q);
                            if r.x > w || r.y > high || r.x + r.w < 0.0 || r.y + r.h < 0.0 {
                                continue;
                            }
                            let straight = q.windows(2).all(|s| (s[0].0 - s[1].0).abs() < 0.5 || (s[0].1 - s[1].1).abs() < 0.5);
                            if !straight {
                                art.shapes.push(r);
                                continue;
                            }
                            if fill && !stroke && r.h <= 2.5 && r.w > 4.0 {
                                art.level.push((r.y + r.h / 2.0, r.x, r.x + r.w, inner.0));
                            } else if fill && !stroke && r.w <= 2.5 && r.h > 4.0 {
                                art.upright.push((r.x + r.w / 2.0, r.y, r.y + r.h));
                            } else if fill && q.len() >= 4 {
                                if q.len() <= 5 { art.fills.push((r, inner.0)) } else { art.shapes.push(r) }
                            }
                            if stroke {
                                for s in q.windows(2) {
                                    let e = Rect::from_corners(s[0], s[1]);
                                    if e.h < 0.5 && e.w > 2.0 {
                                        art.level.push((e.y, e.x, e.x + e.w, edge.0));
                                    } else if e.w < 0.5 && e.h > 2.0 {
                                        art.upright.push((e.x, e.y, e.y + e.h));
                                    }
                                }
                            }
                        }
                    }
                    FPDF_PAGEOBJ_SHADING => {
                        let (mut l, mut b, mut r, mut t) = (0.0, 0.0, 0.0, 0.0);
                        p.FPDFPageObj_GetBounds(o, &mut l, &mut b, &mut r, &mut t);
                        art.shapes.push(geo.view_rect(l, b, r, t).meet(Rect { x: 0.0, y: 0.0, w, h: high }));
                    }
                    _ => {}
                }
            }
        }
        // Paper, and what cannot be seen on it.
        art.fills.retain(|(r, c)| *c != [255; 3] && r.w * r.h < 0.8 * w * high);
        art.shapes.retain(|r| r.w * r.h < 0.8 * w * high);
        // Lines that are drawn in pieces.
        art.level.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        art.level = join(art.level, |a, b| (a.0 - b.0).abs() < 0.6 && b.1 < a.2 + 1.5 && b.2 > a.1 - 1.5, |a, b| (a.1, a.2) = (a.1.min(b.1), a.2.max(b.2)));
        art.upright.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
        art.upright = join(art.upright, |a, b| (a.0 - b.0).abs() < 0.6 && b.1 < a.2 + 1.5 && b.2 > a.1 - 1.5, |a, b| (a.1, a.2) = (a.1.min(b.1), a.2.max(b.2)));
        Ok(art)
    }

    /// A part of the page as a picture.
    pub(crate) fn cutout(&mut self, page: usize, r: Rect) -> Result<Image> {
        const K: f32 = 200.0 / 72.0;
        let (x, y) = ((r.x * K).floor() as i32, (r.y * K).floor() as i32);
        let clip = (x, y, ((r.x + r.w) * K).ceil() as i32 - x, ((r.y + r.h) * K).ceil() as i32 - y);
        let (w, h, px) = self.render(page, K, Some(clip))?;
        let data = pack(w, h, px, false)?;
        Ok(Image { rect: Rect { x: x as f32 / K, y: y as f32 / K, w: w as f32 / K, h: h as f32 / K }, data: data.0, jpeg: data.1 })
    }

    /// The pictures of a page, as they are seen.
    pub(crate) fn images(&mut self, page: usize, geo: &Geo) -> Result<Vec<Image>> {
        let (w, high) = geo.size();
        let list = self.pictures(page)?;
        let handle = self.raw.page(page)?;
        let p = self.p;
        let mut out = vec![];
        for (m, o) in list {
            let at = |x: f32, y: f32| geo.view(x * m[0] + y * m[2] + m[4], x * m[1] + y * m[3] + m[5]);
            let (a, b, c, d) = (at(0.0, 0.0), at(1.0, 0.0), at(0.0, 1.0), at(1.0, 1.0));
            let rect = [b, c, d].iter().fold(Rect::from_corners(a, a), |r, q| r.union(Rect::from_corners(*q, *q)));
            let seen = rect.meet(Rect { x: 0.0, y: 0.0, w, h: high });
            if seen.w < 3.0 || seen.h < 3.0 {
                continue;
            }
            let (mut iw, mut ih) = (0, 0);
            unsafe { p.FPDFImageObj_GetImagePixelSize(o, &mut iw, &mut ih) };
            let wide = (b.0 - a.0).hypot(b.1 - a.1).max(0.1);
            // At its own size, but no finer than 300 dots per inch.
            let k = (iw as f32 / wide).clamp(1.0, 300.0 / 72.0);
            let bmp = unsafe {
                let m = FS_MATRIX { a: (b.0 - a.0) * k, b: (a.1 - b.1) * k, c: (c.0 - a.0) * k, d: (a.1 - c.1) * k, e: (a.0 - rect.x) * k, f: (rect.y + rect.h - a.1) * k };
                p.FPDFPageObj_SetMatrix(o, &m);
                p.FPDFImageObj_GetRenderedBitmap(self.raw.doc, handle, o)
            };
            if bmp.is_null() {
                continue;
            }
            let (bw, bh, px) = unsafe { pixels(p, bmp) };
            if bw == 0 || bh == 0 {
                continue;
            }
            let photo = unsafe {
                let mut name = [0u8; 32];
                let n = p.FPDFImageObj_GetImageFilterCount(o);
                n > 0 && p.FPDFImageObj_GetImageFilter(o, n - 1, name.as_mut_ptr() as _, 32) > 0 && matches!(name.split(|b| *b == 0).next(), Some(b"DCTDecode" | b"JPXDecode"))
            };
            let (data, jpeg) = pack(bw, bh, px, photo)?;
            out.push(Image { rect, data, jpeg });
        }
        // The objects were scaled for this. The page is read again when it is needed.
        self.raw.drop_pages();
        Ok(out)
    }
}

/// Takes the pixels out of a picture of PDFium as RGBA, and frees it.
pub(crate) unsafe fn pixels(p: crate::P, bmp: FPDF_BITMAP) -> (u32, u32, Vec<u8>) {
    let (w, h, stride) = (p.FPDFBitmap_GetWidth(bmp) as usize, p.FPDFBitmap_GetHeight(bmp) as usize, p.FPDFBitmap_GetStride(bmp) as usize);
    let fmt = p.FPDFBitmap_GetFormat(bmp) as u32;
    let size = match fmt {
        x if x == FPDFBitmap_BGRA || x == FPDFBitmap_BGRx => 4,
        x if x == FPDFBitmap_BGR => 3,
        x if x == FPDFBitmap_Gray => 1,
        _ => 0,
    };
    let mut px = Vec::with_capacity(w * h * 4);
    if size > 0 {
        let src = std::slice::from_raw_parts(p.FPDFBitmap_GetBuffer(bmp) as *const u8, stride * h);
        for line in src.chunks(stride) {
            for c in line[..w * size].chunks_exact(size) {
                px.extend(if size == 1 { [c[0], c[0], c[0], 255] } else { [c[2], c[1], c[0], if fmt == FPDFBitmap_BGRA { c[3] } else { 255 }] });
            }
        }
    }
    p.FPDFBitmap_Destroy(bmp);
    if size > 0 { (w as u32, h as u32, px) } else { (0, 0, vec![]) }
}
/// Makes a file of a picture: JPEG for photos, PNG for everything else.
pub(crate) fn pack(w: u32, h: u32, px: Vec<u8>, photo: bool) -> Result<(Vec<u8>, bool)> {
    let clear = px.chunks_exact(4).all(|c| c[3] == 255);
    let mut out = Cursor::new(vec![]);
    let i = image::RgbaImage::from_raw(w, h, px).unwrap_or_default();
    if clear {
        let i = image::DynamicImage::ImageRgba8(i).into_rgb8();
        if photo {
            image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88).encode_image(&i)?;
        } else {
            i.write_to(&mut out, image::ImageFormat::Png)?;
        }
    } else {
        i.write_to(&mut out, image::ImageFormat::Png)?;
    }
    Ok((out.into_inner(), clear && photo))
}

/// Joins neighbours in a sorted list.
fn join<T>(v: Vec<T>, near: impl Fn(&T, &T) -> bool, add: impl Fn(&mut T, &T)) -> Vec<T> {
    let mut out: Vec<T> = vec![];
    for x in v {
        match out.iter_mut().rev().take(24).find(|o| near(o, &x)) {
            Some(o) => add(o, &x),
            None => out.push(x),
        }
    }
    out
}
fn middle(r: Rect) -> (f32, f32) {
    (r.x + r.w / 2.0, r.y + r.h / 2.0)
}
fn median(mut v: Vec<f32>) -> f32 {
    v.sort_by(f32::total_cmp);
    v.get(v.len() / 2).copied().unwrap_or(0.0)
}

/// Groups of shapes that make a drawing.
fn drawings(art: &Art, page: Rect) -> Vec<Rect> {
    // Curves and slanted lines count more than boxes, which may only be a background.
    let mut all: Vec<(Rect, usize)> = art.shapes.iter().map(|r| (*r, 3)).chain(art.fills.iter().map(|f| (f.0, 1))).map(|(r, n)| (r.meet(page), n)).collect();
    all.extend(art.level.iter().map(|l| (Rect { x: l.1, y: l.0, w: l.2 - l.1, h: 0.0 }, 0)));
    all.extend(art.upright.iter().map(|l| (Rect { x: l.0, y: l.1, w: 0.0, h: l.2 - l.1 }, 0)));
    if all.len() > 4000 {
        // A map or a plan. Everything belongs together.
        return all.into_iter().map(|a| a.0).reduce(Rect::union).into_iter().filter(|r| r.w * r.h < 0.95 * page.w * page.h).collect();
    }
    loop {
        let mut out: Vec<(Rect, usize)> = vec![];
        let before = all.len();
        for (r, n) in all {
            match out.iter_mut().find(|o| o.0.grow(4.0).overlaps(r.grow(0.1))) {
                Some(o) => *o = (o.0.union(r), o.1 + n),
                None => out.push((r, n)),
            }
        }
        all = out;
        if all.len() == before {
            break;
        }
    }
    all.into_iter().filter(|(r, n)| *n >= 3 && r.w > 20.0 && r.h > 20.0).map(|a| a.0.grow(1.0).meet(page)).collect()
}

/// Lines that cross and so make a table.
struct Grid {
    xs: Vec<f32>,
    ys: Vec<f32>,
    level: Vec<(f32, f32, f32)>,
    upright: Vec<(f32, f32, f32)>,
}

fn grids(art: &Art) -> Vec<Grid> {
    const NEAR: f32 = 3.0;
    let (l, u) = (&art.level, &art.upright);
    // Each line starts as a group of its own, and crossing ones are joined.
    let mut group: Vec<usize> = (0..l.len() + u.len()).collect();
    fn root(g: &mut [usize], mut i: usize) -> usize {
        while g[i] != i {
            g[i] = g[g[i]];
            i = g[i];
        }
        i
    }
    if l.len() * u.len() > 4_000_000 {
        return vec![];
    }
    for (i, a) in l.iter().enumerate() {
        for (j, b) in u.iter().enumerate() {
            if b.0 > a.1 - NEAR && b.0 < a.2 + NEAR && a.0 > b.1 - NEAR && a.0 < b.2 + NEAR {
                let (x, y) = (root(&mut group, i), root(&mut group, l.len() + j));
                group[x] = y;
            }
        }
    }
    let ids: Vec<usize> = (0..group.len()).map(|i| root(&mut group, i)).collect();
    let mut seen = std::collections::BTreeSet::new();
    let steps = |v: Vec<f32>| {
        let mut v = v;
        v.sort_by(f32::total_cmp);
        let mut out: Vec<f32> = vec![];
        for x in v {
            if out.last().is_none_or(|l| x - l > 4.0) {
                out.push(x);
            }
        }
        out
    };
    let mut out = vec![];
    for &id in &ids {
        if !seen.insert(id) {
            continue;
        }
        let level: Vec<_> = (0..l.len()).filter(|&i| ids[i] == id).map(|i| (l[i].0, l[i].1, l[i].2)).collect();
        let upright: Vec<_> = (0..u.len()).filter(|&j| ids[l.len() + j] == id).map(|j| u[j]).collect();
        if level.is_empty() || upright.is_empty() {
            continue;
        }
        // Tables without lines at their sides still end where the other lines do.
        let ends = |v: &[(f32, f32, f32)]| [v.iter().map(|a| a.1).fold(f32::MAX, f32::min), v.iter().map(|a| a.2).fold(f32::MIN, f32::max)];
        let mut xs = steps(upright.iter().map(|a| a.0).collect());
        let mut ys = steps(level.iter().map(|a| a.0).collect());
        let (ex, ey) = (ends(&level), ends(&upright));
        if ex[0] < xs[0] - 8.0 { xs.insert(0, ex[0]) }
        if ex[1] > xs[xs.len() - 1] + 8.0 { xs.push(ex[1]) }
        if ey[0] < ys[0] - 6.0 { ys.insert(0, ey[0]) }
        if ey[1] > ys[ys.len() - 1] + 6.0 { ys.push(ey[1]) }
        let (c, r) = (xs.len() - 1, ys.len() - 1);
        if (c >= 2 && r >= 1 || c == 1 && r >= 3) && c <= 200 && c * r <= 60_000 {
            out.push(Grid { xs, ys, level, upright });
        }
    }
    out
}

/// Text of neighbouring cells can be so close that it was read as one.
fn split_at_rules(segs: &mut Vec<Seg>, g: &Grid) {
    let mut more = vec![];
    for s in segs.iter_mut() {
        let y = s.base - 0.3 * s.size;
        let mut cuts: Vec<f32> = g.upright.iter().filter(|u| u.1 < y && u.2 > y && u.0 > s.x0 + 1.0 && u.0 < s.x1 - 1.0).map(|u| u.0).collect();
        cuts.sort_by(f32::total_cmp);
        for x in cuts.into_iter().rev() {
            let n = s.chars.iter().position(|c| c.x + c.w / 2.0 > x).unwrap_or(s.chars.len());
            let tail: Vec<SegCh> = s.chars.drain(n..).skip_while(|c| c.u == ' ').collect();
            while s.chars.last().is_some_and(|c| c.u == ' ') {
                s.chars.pop();
            }
            if let Some(t) = trimmed(s, tail) {
                more.push(t);
            }
        }
        if s.chars.is_empty() {
            s.x1 = s.x0;
        } else {
            let own = std::mem::take(&mut s.chars);
            if let Some(t) = trimmed(s, own) {
                *s = t;
            }
        }
    }
    segs.retain(|s| !s.chars.is_empty());
    segs.append(&mut more);
}
fn trimmed(s: &Seg, chars: Vec<SegCh>) -> Option<Seg> {
    let (x0, x1) = (chars.first()?.x, chars.iter().map(|c| c.x + c.w).fold(f32::MIN, f32::max));
    Some(Seg { x0, x1, rect: Rect { x: x0, w: x1 - x0, ..s.rect }, chars, ..*s })
}

impl Grid {
    fn rect(&self) -> Rect {
        Rect::from_corners((self.xs[0], self.ys[0]), (self.xs[self.xs.len() - 1], self.ys[self.ys.len() - 1]))
    }
    /// Is there a line between a cell and the one to its right, or below?
    fn wall(&self, r: usize, c: usize, below: bool) -> bool {
        let covers = |v: &[(f32, f32, f32)], at: f32, a: f32, b: f32| {
            let m = (b - a) * 0.3;
            v.iter().any(|l| (l.0 - at).abs() <= 4.0 && l.1 < a + m && l.2 > b - m)
        };
        if below { covers(&self.level, self.ys[r + 1], self.xs[c], self.xs[c + 1]) } else { covers(&self.upright, self.xs[c + 1], self.ys[r], self.ys[r + 1]) }
    }
    /// Makes the table, or gives the text back if this is only a frame.
    fn table(&self, info: &Page, art: &Art, segs: Vec<Seg>) -> std::result::Result<Table, Vec<Seg>> {
        let (rows, cols) = (self.ys.len() - 1, self.xs.len() - 1);
        // The first cell of the area that each cell belongs to.
        let mut head: Vec<(usize, usize)> = (0..rows * cols).map(|i| (i / cols, i % cols)).collect();
        let mut size = vec![(1, 1); rows * cols];
        for r in 0..rows {
            for c in 0..cols {
                if head[r * cols + c] != (r, c) {
                    continue;
                }
                let mut wide = 1;
                while c + wide < cols && head[r * cols + c + wide] == (r, c + wide) && !self.wall(r, c + wide - 1, false) {
                    wide += 1;
                }
                let mut tall = 1;
                while r + tall < rows && (c..c + wide).all(|k| !self.wall(r + tall - 1, k, true) && head[(r + tall) * cols + k] == (r + tall, k)) && (c..c + wide - 1).all(|k| !self.wall(r + tall, k, false)) {
                    tall += 1;
                }
                for y in r..r + tall {
                    for x in c..c + wide {
                        head[y * cols + x] = (r, c);
                    }
                }
                size[r * cols + c] = (tall, wide);
            }
        }
        let place = |s: &Seg| {
            let (x, y) = (middle(s.rect).0, s.base - 0.3 * s.size);
            let c = self.xs[1..cols].iter().filter(|v| **v < x).count();
            let r = self.ys[1..rows].iter().filter(|v| **v < y).count();
            head[r * cols + c]
        };
        let mut inside: std::collections::BTreeMap<(usize, usize), Vec<Seg>> = Default::default();
        for s in &segs {
            inside.entry(place(s)).or_default().push(s.clone());
        }
        let cells = (0..rows * cols).filter(|&i| head[i] == (i / cols, i % cols)).count();
        // One full cell is a frame around text. Empty boxes are a form or a drawing.
        if inside.len() < 2 || cells < 2 || inside.len() * 12 < cells {
            return Err(segs);
        }
        let mut out = vec![];
        for r in 0..rows {
            let mut row = vec![];
            for c in 0..cols {
                if head[r * cols + c] != (r, c) {
                    continue;
                }
                let (tall, wide) = size[r * cols + c];
                let area = Rect::from_corners((self.xs[c], self.ys[r]), (self.xs[c + wide], self.ys[r + tall]));
                let m = middle(area);
                let fill = art.fills.iter().rev().find(|f| f.0.overlaps(Rect { x: m.0, y: m.1, w: HOLE, h: HOLE })).map(|f| f.1);
                let paras = inside.remove(&(r, c)).map(|s| paras(info, s, area.x + 1.0, area.x + area.w - 1.0)).unwrap_or_default();
                row.push(Cell { column: c, columns: wide, rows: tall, fill, paras });
            }
            out.push(LaidRow { height: self.ys[r + 1] - self.ys[r], cells: row });
        }
        let mut t = Table { rect: self.rect(), widths: self.xs.windows(2).map(|w| w[1] - w[0]).collect(), rows: out, ruled: true };
        align_cells(&mut t, &self.xs);
        Ok(t)
    }
}

/// Between lines, the space on both sides of the text tells how it is aligned. `xs` holds the upright lines.
fn align_cells(t: &mut Table, xs: &[f32]) {
    let gaps = |c: &Cell| {
        let area = c.paras.iter().map(|p| p.rect).reduce(Rect::union)?;
        Some(((area.x - xs[c.column]).max(0.0), (xs[c.column + c.columns] - area.x - area.w).max(0.0)))
    };
    // The space that every cell keeps to its lines.
    let least = t.rows.iter().flat_map(|r| &r.cells).filter_map(gaps).map(|g| g.0.min(g.1)).fold(f32::MAX, f32::min);
    for c in t.rows.iter_mut().flat_map(|r| &mut r.cells) {
        let Some((l, r)) = gaps(c) else { continue };
        let align = if l < least + 2.0 {
            continue;
        } else if (l - r).abs() < 1.5 {
            Align::Center
        } else if r < least + 2.0 {
            Align::Right
        } else {
            continue;
        };
        // Lines of different kinds in one cell keep what they have.
        if c.paras.iter().any(|p| p.item.is_some() || p.rtl || p.align == Align::Both) {
            continue;
        }
        for p in &mut c.paras {
            (p.align, p.left, p.first, p.right) = (align, 0.0, 0.0, 0.0);
        }
    }
}

/// The empty strips that run from top to bottom between things.
fn gutters(xs: &mut [(f32, f32)], least: f32) -> Vec<(f32, f32)> {
    xs.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut right = f32::MAX;
    let mut out = vec![];
    for &(a, b) in xs.iter() {
        if a - right >= least {
            out.push((right, a));
        }
        right = if right == f32::MAX { b } else { right.max(b) };
    }
    out
}

/// Puts things in reading order: from top to bottom, and where there are columns, one column after the other.
fn arrange(info: &Page, mut things: Vec<Thing>, room: (f32, f32), depth: usize) -> Vec<Band> {
    things.sort_by(|a, b| a.y().0.total_cmp(&b.y().0));
    // Strips have empty space above and below them.
    let mut strips: Vec<(f32, f32, Vec<Thing>)> = vec![];
    for t in things {
        let y = t.y();
        match strips.last_mut().filter(|s| y.0 < s.1 - 0.5) {
            Some(s) => {
                s.1 = s.1.max(y.1);
                s.2.push(t);
            }
            None => strips.push((y.0, y.1, vec![t])),
        }
    }
    let size = median(strips.iter().flat_map(|s| &s.2).filter_map(|t| if let Thing::Text(s) = t { Some(s.size) } else { None }).collect()).max(4.0);
    let spans = |s: &[(f32, f32, Vec<Thing>)]| s.iter().flat_map(|s| &s.2).map(Thing::x).collect::<Vec<_>>();
    let mut bands: Vec<Band> = vec![];
    let mut plain: Vec<Thing> = vec![];
    let mut rest: std::collections::VecDeque<_> = strips.into();
    while let Some(first) = rest.pop_front() {
        let mut run = vec![first];
        let mut xs = spans(&run);
        let mut found = gutters(&mut xs, 0.5 * size);
        if found.is_empty() || depth > 3 {
            plain.append(&mut run.pop().unwrap().2);
            continue;
        }
        while let Some(next) = rest.front() {
            xs.extend(next.2.iter().map(Thing::x));
            let g = gutters(&mut xs, 0.5 * size);
            if g.is_empty() {
                break;
            }
            found = g;
            run.push(rest.pop_front().unwrap());
        }
        match columns_or_table(info, run, &found, size) {
            Found::Columns(cols, back) => {
                flush(info, &mut plain, room, &mut bands);
                let columns: Vec<Column> = cols.into_iter().map(|(x0, x1, t)| Column { x0, x1, flows: false, parts: arrange(info, t, (x0, x1), depth + 1).into_iter().flat_map(|b| b.columns).flat_map(|c| c.parts).collect() }).collect();
                bands.push(Band { columns });
                back.into_iter().rev().for_each(|s| rest.push_front(s));
            }
            Found::Table(before, t, back) => {
                plain.extend(before);
                plain.push(Thing::Box(LaidPart::Table(t)));
                back.into_iter().rev().for_each(|s| rest.push_front(s));
            }
            Found::Nothing(mut run) => {
                // Only the first strip is sure not to be the start of something.
                plain.append(&mut run.remove(0).2);
                run.into_iter().rev().for_each(|s| rest.push_front(s));
            }
        }
    }
    flush(info, &mut plain, room, &mut bands);
    let mut bottom = None;
    for b in &mut bands {
        let rects = |b: &Band| b.columns.iter().flat_map(|c| &c.parts).map(LaidPart::rect).map(|r| r.y + r.h).fold(0.0, f32::max);
        for c in &mut b.columns {
            if let (Some(y), Some(LaidPart::LaidPara(p))) = (bottom, c.parts.first_mut()) {
                p.before = f32::max(p.rect.y - y, 0.0);
            }
        }
        bottom = Some(rects(b));
    }
    bands
}
/// Makes one column of the things so far.
fn flush(info: &Page, plain: &mut Vec<Thing>, (x0, x1): (f32, f32), bands: &mut Vec<Band>) {
    if plain.is_empty() {
        return;
    }
    let mut parts: Vec<LaidPart> = vec![];
    let mut segs = vec![];
    for t in std::mem::take(plain) {
        match t {
            Thing::Text(s) => segs.push(s),
            Thing::Box(b) => {
                parts.extend(paras(info, std::mem::take(&mut segs), x0, x1).into_iter().map(LaidPart::LaidPara));
                parts.push(b);
            }
        }
    }
    parts.extend(paras(info, segs, x0, x1).into_iter().map(LaidPart::LaidPara));
    // Pictures side by side are read from the left.
    for i in 1..parts.len() {
        if let (LaidPart::Picture(a), LaidPart::Picture(b)) = (&parts[i - 1], &parts[i]) {
            if b.rect.y < a.rect.y + 0.5 * a.rect.h && b.rect.x + b.rect.w < a.rect.x + 2.0 {
                parts.swap(i - 1, i);
            }
        }
    }
    // The space above a paragraph is also measured against pictures and tables.
    for i in 1..parts.len() {
        let above = parts[i - 1].rect();
        if let LaidPart::LaidPara(p) = &mut parts[i] {
            p.before = (p.rect.y - above.y - above.h).max(0.0);
        }
    }
    bands.push(Band { columns: vec![Column { x0, x1, parts, flows: false }] });
}

type Strip = (f32, f32, Vec<Thing>);
enum Found {
    Columns(Vec<(f32, f32, Vec<Thing>)>, Vec<Strip>),
    Table(Vec<Thing>, Table, Vec<Strip>),
    Nothing(Vec<Strip>),
}

fn columns_or_table(info: &Page, mut run: Vec<Strip>, gutters: &[(f32, f32)], size: f32) -> Found {
    let edges: Vec<f32> = gutters.iter().map(|g| (g.0 + g.1) / 2.0).collect();
    let n = edges.len() + 1;
    let column = |t: &Thing, edges: &[f32]| edges.iter().filter(|e| **e < t.x().0).count();
    // Width and letters of the text that a strip has in a column, and its widest gap.
    let line = |s: &Strip, c: usize, edges: &[f32]| {
        let mut v: Vec<&Seg> = s.2.iter().filter(|t| column(t, edges) == c).filter_map(|t| if let Thing::Text(s) = t { Some(s) } else { None }).collect();
        v.sort_by(|a, b| a.x0.total_cmp(&b.x0));
        let gap = v.windows(2).map(|w| w[1].x0 - w[0].x1).fold(0.0, f32::max);
        Some((v.last()?.x1 - v[0].x0, v.iter().map(|s| s.chars.len()).sum::<usize>(), gap))
    };
    // Columns of prose have long lines that fill them.
    let mut prose = 0;
    let mut tall = 0;
    for c in 0..n {
        let t: Vec<_> = run.iter().filter_map(|s| line(s, c, &edges)).collect();
        let full = t.iter().map(|t| t.0).fold(0.0, f32::max);
        let long = median(t.iter().map(|t| t.1 as f32).collect());
        prose += (t.len() >= 3 && long >= 22.0 && median(t.iter().map(|t| t.0).collect()) > 0.6 * full) as usize;
        tall += (t.len() >= 4) as usize;
    }
    let pictures = run.iter().flat_map(|s| &s.2).any(|t| matches!(t, Thing::Box(p) if !matches!(p, LaidPart::Rule(..))));
    let several = |s: &Strip| {
        let mut c: Vec<usize> = s.2.iter().filter(|t| matches!(t, Thing::Text(_))).map(|t| column(t, &edges)).collect();
        c.dedup();
        c.sort();
        c.dedup();
        c.len()
    };
    let shared = run.iter().filter(|s| several(s) > 1).count();
    if gutters.iter().any(|g| g.1 - g.0 > 0.7 * size) && (prose >= 2 || prose == 1 && (tall >= 2 && shared * 3 < run.len() || pictures && n == 2)) {
        // Narrow gaps can be chance. Only those between real columns count.
        let wide: Vec<f32> = gutters.iter().filter(|g| g.1 - g.0 > 0.7 * size).map(|g| (g.0 + g.1) / 2.0).collect();
        // Text far below the columns that stands only on one side comes after them.
        let both = |s: &Strip| s.2.iter().map(|t| column(t, &wide)).collect::<std::collections::BTreeSet<_>>().len() > 1;
        let last = run.iter().rposition(both).unwrap_or(run.len() - 1);
        let split = |s: &Strip| (0..=wide.len()).any(|c| line(s, c, &wide).is_some_and(|l| l.2 > 2.0 * size));
        let last = (0..=last).find(|&i| split(&run[i]) && run[i + 1..=last].iter().all(split)).map_or(last, |i| run[..i].iter().rposition(both).unwrap_or(last));
        let pitch = median(run.windows(2).map(|w| w[1].0 - w[0].0).collect());
        let mut cut = (last + 1..run.len()).find(|&i| run[i].0 - run[i - 1].1 > 2.2 * size || split(&run[i])).unwrap_or(run.len());
        // A single line that stands apart belongs to what follows the columns.
        while cut > last + 1 && run[cut - 1].0 - run[cut - 2].0 > 1.1 * pitch.min(1.4 * size) {
            cut -= 1;
        }
        let back = run.split_off(cut);
        let mut cols: Vec<(f32, f32, Vec<Thing>)> = (0..=wide.len()).map(|_| (f32::MAX, f32::MIN, vec![])).collect();
        for t in run.into_iter().flat_map(|s| s.2) {
            let c = &mut cols[column(&t, &wide)];
            (c.0, c.1) = (c.0.min(t.x().0), c.1.max(t.x().1));
            c.2.push(t);
        }
        cols.retain(|c| !c.2.is_empty());
        return Found::Columns(cols, back);
    }
    if pictures {
        return Found::Nothing(run);
    }
    // A table has rows with something in several columns, at an even distance.
    let first = run.iter().position(|s| several(s) > 1).unwrap_or(0);
    let pitch = median(run.windows(2).map(|w| w[1].0 - w[0].0).collect());
    let mut end = first + 1;
    while end < run.len() && run[end].0 - run[end - 1].0 < (2.2 * pitch).max(3.0 * size) {
        end += 1;
    }
    while end > first + 1 && several(&run[end - 1]) < 2 && (run[end - 1].0 - run[end - 2].0 > 1.25 * pitch || run[end - 1].2.iter().any(|t| column(t, &edges) == 0)) {
        end -= 1;
    }
    let shared = run[first..end].iter().filter(|s| several(s) > 1).count();
    let signs = (first..end).filter(|&i| run[i].2.iter().find_map(|t| if let Thing::Text(s) = t { Some(s) } else { None }).is_some_and(|s| sign_only(&s.chars))).count();
    let wide = gutters.iter().filter(|g| g.1 - g.0 > size).count();
    if !(shared >= 3 || shared == 2 && wide >= 2) || shared * 2 < end - first || signs * 2 > shared {
        return Found::Nothing(run);
    }
    let back = run.split_off(end);
    let body = run.split_off(first);
    // The columns are found again without what stood above and below.
    let mut xs: Vec<(f32, f32)> = body.iter().flat_map(|s| &s.2).filter(|t| matches!(t, Thing::Text(_))).map(Thing::x).collect();
    let (left, right) = (xs.iter().map(|x| x.0).fold(f32::MAX, f32::min), xs.iter().map(|x| x.1).fold(f32::MIN, f32::max));
    let inner = self::gutters(&mut xs, 0.5 * size);
    let mut bounds = vec![left - 2.0];
    bounds.extend(inner.iter().map(|g| (g.0 + g.1) / 2.0));
    bounds.push(right + 2.0);
    let edges = &bounds[1..bounds.len() - 1];
    let n = edges.len() + 1;
    // Lines without anything in the first column go on from the row above.
    let mut rows: Vec<(f32, f32, Vec<Vec<Seg>>)> = vec![];
    for (y0, y1, things) in body {
        let mut cells: Vec<Vec<Seg>> = vec![vec![]; n];
        for t in things {
            if let Thing::Text(s) = t {
                let c = edges.iter().filter(|e| **e < s.x0).count();
                cells[c].push(s);
            }
        }
        if cells.iter().all(Vec::is_empty) {
            continue;
        }
        let tight = rows.last().is_some_and(|r| y0 - r.1 < 0.9 * size);
        let few = cells.iter().filter(|c| !c.is_empty()).count();
        match rows.last_mut().filter(|r| cells[0].is_empty() && few * 2 <= n && tight && cells.iter().zip(&r.2).all(|(a, b)| a.is_empty() || !b.is_empty())) {
            Some(r) => {
                r.1 = y1;
                cells.into_iter().zip(&mut r.2).for_each(|(c, o)| o.extend(c));
            }
            None => rows.push((y0, y1, cells)),
        }
    }
    let area = |r: &(f32, f32, Vec<Vec<Seg>>)| r.2.iter().flatten().map(|s| s.rect).reduce(Rect::union).unwrap_or_default();
    let rect = rows.iter().map(area).reduce(Rect::union).unwrap_or_default();
    let tops: Vec<f32> = rows.iter().map(|r| area(r).y).chain([rect.y + rect.h]).collect();
    let rows = rows.into_iter().enumerate().map(|(i, r)| LaidRow {
        height: (tops[i + 1] - tops[i]).max(size),
        cells: r.2.into_iter().enumerate().map(|(c, s)| Cell { column: c, columns: 1, rows: 1, fill: None, paras: paras(info, s, bounds[c], bounds[c + 1]) }).collect(),
    }).collect();
    let mut t = Table { rect: Rect { x: bounds[0], w: right + 2.0 - bounds[0], ..rect }, widths: bounds.windows(2).map(|w| w[1] - w[0]).collect(), rows, ruled: false };
    settle(&mut t);
    Found::Table(run.into_iter().flat_map(|s| s.2).collect(), t, back)
}

/// In a column without lines, the edge that all its cells share tells how they are aligned.
fn settle(t: &mut Table) {
    let mut x = t.rect.x;
    for c in 0..t.widths.len() {
        let all: Vec<Rect> = t.rows.iter().skip(1).flat_map(|r| &r.cells[c].paras).map(|p| p.rect).collect();
        let low = |f: &dyn Fn(&Rect) -> f32| all.iter().map(f).fold(f32::MAX, f32::min);
        let high = |f: &dyn Fn(&Rect) -> f32| all.iter().map(f).fold(f32::MIN, f32::max);
        let spread = |f: &dyn Fn(&Rect) -> f32| high(f) - low(f);
        let (l, r, m) = (spread(&|r| r.x), spread(&|r| r.x + r.w), spread(&|r| r.x + r.w / 2.0));
        let align = if l < 2.0 || all.len() < 2 { Align::Left } else if r < 2.0 { Align::Right } else if m < 2.0 { Align::Center } else { Align::Left };
        // The cell ends where its text ends.
        if align == Align::Right && c + 1 < t.widths.len() {
            let end = (high(&|r| r.x + r.w) + 2.0).min(x + t.widths[c]);
            t.widths[c + 1] += x + t.widths[c] - end;
            t.widths[c] = end - x;
        }
        let w = t.widths[c];
        let start = if all.is_empty() { 0.0 } else { (low(&|r| r.x) - x).max(0.0) };
        for p in t.rows.iter_mut().flat_map(|r| &mut r.cells[c].paras) {
            // A heading may be aligned in its own way.
            let own = if align == Align::Right && (x + w - p.rect.x - p.rect.w) > p.rect.x - x { Align::Left } else { align };
            (p.align, p.left, p.first) = (own, start, start);
        }
        x += w;
    }
}

const SIGNS: &str = "•◦▪▫‣⁃·●○■□❖✓✔➢➤►▶◆◇–—-*";
fn is_sign(c: char) -> bool {
    SIGNS.contains(c) || ('\u{f000}'..='\u{f0ff}').contains(&c)
}
/// Whether this is just the sign or number of a list item, with its text further to the right.
fn sign_only(c: &[SegCh]) -> bool {
    let s: String = c.iter().map(|c| c.u).collect();
    s.chars().count() < 7 && sign_of(&format!("{s} x")).is_some_and(|(_, n)| n == s.chars().count())
}
/// The sign or number in front of a list item, and how many letters it takes.
fn sign_of(s: &str) -> Option<(Item, usize)> {
    let c: Vec<char> = s.chars().take(9).collect();
    let blank = |i: usize| c.get(i).is_some_and(|c| c.is_whitespace()) && s.chars().skip(i).any(|c| !c.is_whitespace());
    if is_sign(*c.first()?) && blank(1) {
        let sign = if ('\u{f000}'..='\u{f0ff}').contains(&c[0]) { '•' } else { c[0] };
        return Some((Item { sign: sign.to_string(), number: None, level: 0 }, 1));
    }
    let open = (c[0] == '(') as usize;
    let end = (open..c.len()).find(|&i| !c[i].is_ascii_alphanumeric())?;
    let close = c[end];
    let word: String = c[open..end].iter().collect();
    if word.is_empty() || !(close == ')' || close == '.' && open == 0) || !blank(end + 1) {
        return None;
    }
    let number = if word.len() <= 3 && word.chars().all(|c| c.is_ascii_digit()) {
        word.parse().ok()?
    } else if word.len() == 1 && (word.chars().all(|c| c.is_ascii_lowercase()) || close == ')' && word.chars().all(|c| c.is_ascii_uppercase())) {
        word.to_ascii_lowercase().bytes().next()? as u32 - 96
    } else {
        ["ii", "iii", "iv", "vi", "vii", "viii", "ix"].iter().position(|r| *r == word).map(|i| [2, 3, 4, 6, 7, 8, 9][i])?
    };
    Some((Item { sign: c[..=end].iter().collect(), number: Some(number), level: 0 }, end + 1))
}

/// Puts the pieces together to lines, and the lines to paragraphs.
fn paras(info: &Page, mut segs: Vec<Seg>, x0: f32, x1: f32) -> Vec<LaidPara> {
    segs.sort_by(|a, b| a.base.total_cmp(&b.base));
    let mut rows: Vec<Vec<Seg>> = vec![];
    for s in segs {
        // Raised and lowered text stands further from the line than text of the same size could.
        let near = |r: &Vec<Seg>| {
            let main = r.iter().max_by(|a, b| a.size.total_cmp(&b.size)).unwrap();
            let large = s.size.max(main.size);
            (main.base - s.base).abs() < if s.size.min(main.size) < 0.8 * large { 0.6 } else { 0.35 } * large
        };
        match rows.last_mut().filter(|r| near(r)) {
            Some(r) => r.push(s),
            None => rows.push(vec![s]),
        }
    }
    let mut lines: Vec<Line> = vec![];
    for mut r in rows {
        r.sort_by(|a, b| a.x0.total_cmp(&b.x0));
        let main = r.iter().max_by_key(|s| s.chars.len()).map(|s| (s.base, s.size)).unwrap_or_default();
        let mut l: Option<Line> = None;
        for s in r {
            match &mut l {
                None => l = Some(Line { x0: s.x0, x1: s.x1, base: main.0, size: main.1, chars: s.chars }),
                Some(l) => {
                    l.chars.push(SegCh { u: if s.x0 - l.x1 > 1.5 * main.1 { '\t' } else { ' ' }, x: l.x1, w: (s.x0 - l.x1).max(0.0), rise: 0.0, face: s.chars[0].face });
                    l.chars.extend(s.chars);
                    l.x1 = l.x1.max(s.x1);
                }
            }
        }
        lines.extend(l);
    }
    // Where the text of a list item starts.
    let signs: Vec<Option<(Item, f32)>> = lines.iter().map(|l| {
        let s: String = l.chars.iter().map(|c| c.u).collect();
        let (item, n) = sign_of(&s)?;
        Some((item, l.chars[n..].iter().find(|c| !c.u.is_whitespace())?.x))
    }).collect();
    // A dash or number at the start of a line in the middle of a paragraph is no list.
    let mut out: Vec<LaidPara> = vec![];
    let mut from = 0;
    while from < lines.len() {
        // Lines that are at an even distance and look alike.
        let f = &lines[from];
        let mut to = from + 1;
        while to < lines.len() {
            let (p, l) = (&lines[to - 1], &lines[to]);
            let gap = l.base - p.base;
            let even = to - from < 2 || (gap - (p.base - lines[to - 2].base)).abs() < 0.12 * l.size;
            if gap > 1.9 * l.size || !even || (l.size / f.size - 1.0).abs() > 0.08 || bold(info, l) != bold(info, p) {
                break;
            }
            to += 1;
        }
        // The larger distance after a paragraph belongs to what follows.
        if to < lines.len() && to - from == 2 && lines[to].base - lines[to - 1].base < 0.88 * (lines[to - 1].base - lines[to - 2].base) && (lines[to].size / lines[to - 1].size - 1.0).abs() < 0.08 {
            to = from + 1;
        }
        let part = &lines[from..to];
        let right = part.iter().map(|l| l.x1).fold(f32::MIN, f32::max);
        let left = part.iter().map(|l| l.x0).fold(f32::MAX, f32::min);
        let centred = part.len() > 1 && part.iter().any(|l| l.x0 - left > 0.8 * l.size) && part.iter().all(|l| ((l.x0 + l.x1) - (left + right)).abs() < 1.2 * l.size);
        let mut start = 0;
        for i in 1..=part.len() {
            let new = i == part.len() || {
                let (p, l) = (&part[i - 1], &part[i]);
                let word: f32 = l.chars.iter().take_while(|c| !c.u.is_whitespace()).map(|c| c.w).sum();
                let ended = !centred && p.x1 + word + 0.35 * p.size < right;
                let body = signs[from + start].as_ref().map_or(left, |s| s.1);
                // The first line of a paragraph is often indented.
                let indented = !centred && signs[from + start].is_none() && l.x0 > left + 0.8 * l.size && p.x0 < l.x0 - 0.5 * l.size && (i > start + 1 || part.get(i + 1).is_some_and(|n| n.x0 < l.x0 - 0.5 * l.size));
                let outdented = signs[from + start].is_some() && l.x0 < body - 1.5 * l.size && (l.x0 - part[start].x0).abs() > 0.5 * l.size;
                signs[from + i].as_ref().is_some_and(|s| s.0.number.is_none() || signs[from + start].is_some() || ended || i == 1) || ended || indented || outdented || p.chars.last().is_some_and(|c| c.u == '\t')
            };
            if new {
                let sign = signs[from + start].clone();
                let mut p = para(info, &part[start..i], x0, x1, sign);
                if centred && i - start < part.len() || centred {
                    p.align = Align::Center;
                }
                out.push(p);
                start = i;
            }
        }
        from = to;
    }
    let mut last: Option<f32> = None;
    for p in &mut out {
        p.before = last.map_or(0.0, |l| (p.rect.y - l).max(0.0));
        last = Some(p.rect.y + p.rect.h);
    }
    // The depth of list items shows in how far they are indented.
    let mut open: Vec<f32> = vec![];
    for p in &mut out {
        let Some(item) = &mut p.item else {
            if p.left < open.first().copied().unwrap_or(f32::MAX) + 3.0 {
                open.clear();
            }
            continue;
        };
        while open.last().is_some_and(|l| p.first < l - 3.0) {
            open.pop();
        }
        if open.last().is_none_or(|l| p.first > l + 3.0) {
            open.push(p.first);
        }
        item.level = open.len() - 1;
    }
    out
}
fn bold(info: &Page, l: &Line) -> bool {
    l.chars.iter().filter(|c| info.faces[c.face].look.bold).count() * 10 > l.chars.len() * 9
}

fn is_rtl(c: char) -> bool {
    matches!(c as u32, 0x590..=0x8FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF)
}
/// Puts the letters of a line that runs to the left in the order in which they are read.
fn logical(mut c: Vec<SegCh>) -> Vec<SegCh> {
    c.reverse();
    let mut i = 0;
    while i < c.len() {
        // Numbers and Latin words inside run to the right.
        let j = (i..c.len()).take_while(|&j| !is_rtl(c[j].u)).last().map_or(i, |j| j + 1);
        if j > i {
            let (mut a, mut b) = (i, j);
            while a < b && !c[a].u.is_alphanumeric() { a += 1 }
            while b > a && !c[b - 1].u.is_alphanumeric() { b -= 1 }
            c[a..b].reverse();
        }
        i = j.max(i + 1);
    }
    c
}

fn para(info: &Page, lines: &[Line], x0: f32, x1: f32, sign: Option<(Item, f32)>) -> LaidPara {
    let letters: Vec<char> = lines.iter().flat_map(|l| &l.chars).map(|c| c.u).filter(|c| c.is_alphabetic()).collect();
    let rtl = letters.iter().filter(|c| is_rtl(**c)).count() * 2 > letters.len();
    let mut runs: Vec<Run> = vec![];
    let mut push = |text: &str, r: &Run| match runs.last_mut().filter(|l| Run { text: String::new(), ..(*l).clone() } == *r) {
        Some(l) => l.text.push_str(text),
        None => runs.push(Run { text: text.into(), ..r.clone() }),
    };
    let mut last: Option<Run> = None;
    for (i, l) in lines.iter().enumerate() {
        let mut chars = l.chars.clone();
        if let (0, Some((_, x))) = (i, &sign) {
            chars.retain(|c| c.x >= x - 0.01);
        }
        if rtl {
            chars = logical(chars);
        }
        // A word that was divided at the end of the line.
        let tail: String = chars.iter().rev().take_while(|c| !c.u.is_whitespace()).map(|c| c.u).collect::<Vec<_>>().into_iter().rev().collect();
        let next: String = lines.get(i + 1).map(|n| n.chars.iter().map(|c| c.u).take_while(|c| !c.is_whitespace()).collect()).unwrap_or_default();
        let mut joined = false;
        if tail.chars().count() > 2 && tail.ends_with(['-', '\u{2010}']) && next.chars().next().is_some_and(char::is_lowercase) && tail.chars().rev().nth(1).is_some_and(char::is_lowercase) {
            joined = true;
            let whole = format!("{tail}{next}").trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
            if !info.words.contains(&whole) && !tail[..tail.len() - 1].contains('-') {
                chars.pop();
            }
        }
        for (k, c) in chars.iter().enumerate() {
            let f = &info.faces[c.face];
            let (mx, my) = (c.x + c.w / 2.0, l.base - 0.3 * l.size);
            let small = f.size < 0.8 * l.size;
            let r = Run {
                text: String::new(),
                look: f.look.clone(),
                size: if small && c.rise.abs() > 0.05 * l.size { l.size } else { f.size },
                color: f.color,
                shift: if small && c.rise > 0.15 * l.size { 1 } else if small && c.rise < -0.05 * l.size { -1 } else { 0 },
                underline: info.under.iter().any(|u| u.0 > l.base && u.0 < l.base + 0.3 * l.size && u.1 <= mx && u.2 >= mx),
                link: info.links.iter().find(|(r, _)| mx > r.x && mx < r.x + r.w && my > r.y && my < r.y + r.h).map(|l| l.1.clone()),
            };
            // Blanks look like the text before them.
            let r = if c.u.is_whitespace() && k > 0 { last.clone().unwrap_or(r) } else { r };
            push(c.u.encode_utf8(&mut [0; 4]), &r);
            last = Some(r);
        }
        let asian = |s: Option<char>| s.is_some_and(|c| matches!(c as u32, 0x2E80..=0x9FFF | 0xFF00..=0xFFEF));
        if let (true, false, Some(r)) = (i + 1 < lines.len(), joined || asian(tail.chars().last()) && asian(next.chars().next()), &last) {
            push(" ", r);
        }
    }
    let size = median(lines.iter().map(|l| l.size).collect());
    let at = |l: &Line| Rect { x: l.x0, y: l.base - 0.85 * l.size, w: l.x1 - l.x0, h: 1.1 * l.size };
    let rect = lines.iter().map(at).reduce(Rect::union).unwrap_or_default();
    let (left, right) = (lines.iter().skip(1).map(|l| l.x0).fold(f32::MAX, f32::min), lines.iter().map(|l| l.x1).fold(f32::MIN, f32::max));
    let left = if lines.len() < 2 { lines[0].x0 } else { left };
    let n = lines.len();
    let full = lines[..n - 1].iter().filter(|l| right - l.x1 < 0.12 * l.size).count();
    let ragged = |f: &dyn Fn(&Line) -> f32| lines.iter().map(f).fold(f32::MIN, f32::max) - lines.iter().map(f).fold(f32::MAX, f32::min) > 0.8 * size;
    let (space_l, space_r) = (rect.x - x0, x1 - rect.x - rect.w);
    let align = if sign.is_some() {
        if n > 2 && full == n - 1 { Align::Both } else { Align::Left }
    } else if n > 2 && full * 10 >= (n - 1) * 9 && !ragged(&|l| if l.x0 > left + 0.1 { left } else { l.x0 }) {
        Align::Both
    } else if n > 2 && !ragged(&|l| l.x0) {
        if full * 2 > n { Align::Both } else { Align::Left }
    } else if n > 1 && ragged(&|l| l.x0) && !ragged(&|l| l.x1) && lines[1..].iter().any(|l| l.x0 - lines[0].x0 > size || lines[0].x0 - l.x0 > 4.0 * size) {
        Align::Right
    } else if space_l > 2.0 * size && (space_l - space_r).abs() < 0.9 * size {
        Align::Center
    } else if space_l > 2.0 * size && space_r < 0.3 * size && space_l > 0.35 * (x1 - x0) {
        Align::Right
    } else {
        Align::Left
    };
    let align = if rtl && align == Align::Right { Align::Left } else { align };
    let lead = if n > 1 { median(lines.windows(2).map(|w| w[1].base - w[0].base).collect()) } else { 0.0 };
    let start = sign.as_ref().map_or(left, |s| if n > 1 { left.max(s.1 - 2.0).min(s.1) } else { s.1 });
    let far = if n > 2 && space_r > 2.0 * size { space_r } else { 0.0 };
    LaidPara { runs, rect, angle: 0.0, align, first: lines[0].x0 - x0, left: start - x0, right: far, lead, before: 0.0, size, lines: n, item: sign.map(|s| s.0), rtl }
}

//! Puts pages on sheets of paper, as they go to the printer: one or several on a sheet, as a booklet, or one page over
//! many sheets. The sheets are a PDF of their own, always upright, because that is how paper goes through a printer.
use crate::flatten::{flatten_page, COMMENTS};
use crate::layers::Layers;
use crate::stamps::{content_parts, page_geo, real, upright};
use crate::surgery::{invert, mul, num, resources, scan, Mat};
use crate::{file::*, lock, Doc, Engine};
use anyhow::{bail, Context, Result};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use serde::Deserialize;
use std::collections::HashMap;

/// What is printed, and how it sits on the paper. Lengths are in points.
#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct PrintPlan {
    pub pages: Vec<usize>,
    pub paper: (f32, f32),
    /// What stays empty around the edge of the paper. Few printers reach the edge.
    pub edge: f32,
    pub way: PrintWay,
    pub direction: Direction,
    /// In the middle of the paper, not in its top left corner.
    pub centre: bool,
    /// The last sheet first.
    pub reverse: bool,
    pub sides: Sides,
    pub gray: bool,
    pub comments: bool,
    pub fields: bool,
    /// Only what was filled in, for paper that has the form on it already.
    pub only_fields: bool,
}
impl Default for PrintPlan {
    fn default() -> Self {
        PrintPlan { pages: vec![], paper: (595.28, 841.89), edge: 12.0, way: PrintWay::default(), direction: Direction::Auto, centre: true, reverse: false, sides: Sides::One, gray: false, comments: true, fields: true, only_fields: false }
    }
}
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    /// Wide pages turn the paper.
    Auto,
    Upright,
    Sideways,
}
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Sides {
    One,
    /// The sheets are turned over like the pages of a book.
    Book,
    /// They are turned over at the top.
    Pad,
}
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum PrintWay {
    Pages { size: PageSize },
    Several {
        cols: usize,
        rows: usize,
        /// First down, then across.
        down: bool,
        /// From right to left.
        right: bool,
        lines: bool,
        /// Columns and rows may change places if the pages get larger that way.
        best: bool,
    },
    Booklet {
        /// Bound on the right, for writing that runs that way.
        right: bool,
        side: Side,
    },
    Poster {
        /// 2 for twice as wide and high.
        scale: f32,
        overlap: f32,
        marks: bool,
        names: bool,
        /// Pages that fit on one sheet are printed as usual.
        whole: bool,
    },
}
impl Default for PrintWay {
    fn default() -> Self {
        PrintWay::Pages { size: PageSize::Fit }
    }
}
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum PageSize {
    /// As large as the paper lets it be.
    Fit,
    /// Only made smaller, if it does not fit.
    Shrink,
    /// 1 for the real size.
    Scale(f32),
}
/// Which sides of a booklet. One after the other is for printers that print on one side only.
#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Side {
    Both,
    Front,
    Back,
}

/// How a printer has to turn the paper over.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Turn {
    One,
    Long,
    Short,
}

/// A page on a sheet. Places are counted from the bottom left of the sheet as it is read.
#[derive(Clone, Debug)]
pub struct PrintPart {
    pub page: usize,
    m: Mat,
    /// Left, bottom, right, top.
    pub at: [f32; 4],
}
#[derive(Clone, Debug, Default)]
pub struct PrintSheet {
    /// It is read with the paper turned to the side.
    pub sideways: bool,
    pub parts: Vec<PrintPart>,
    lines: Vec<[f32; 4]>,
    words: Option<(f32, f32, String)>,
}

/// Room for the marks at the edge of a part of a poster.
const MARGIN: f32 = 16.0;
/// Between pages that share a sheet.
const GAP: f32 = 9.0;
const MOST: usize = 20_000;

/// The place on the paper, as it goes through the printer, for a place on a sheet that is read sideways.
fn sideways((w, _): (f32, f32)) -> Mat {
    [0.0, 1.0, -1.0, 0.0, w, 0.0]
}
/// Puts a page of this size into the middle of a box.
fn into((w, h): (f32, f32), k: f32, turn: bool, b: [f32; 4]) -> (Mat, [f32; 4]) {
    let (pw, ph) = if turn { (h * k, w * k) } else { (w * k, h * k) };
    let (x, y) = ((b[0] + b[2] - pw) / 2.0, (b[1] + b[3] - ph) / 2.0);
    let m = if turn { [0.0, k, -k, 0.0, x + pw, y] } else { [k, 0.0, 0.0, k, x, y] };
    (m, [x, y, x + pw, y + ph])
}
fn fits((w, h): (f32, f32), (bw, bh): (f32, f32)) -> f32 {
    (bw / w).min(bh / h)
}
fn wide((w, h): (f32, f32)) -> bool {
    w > h * 1.001
}

impl PrintPlan {
    fn check(&self, sizes: &[(f32, f32)]) -> Result<()> {
        if self.pages.is_empty() || self.pages.iter().any(|&p| p >= sizes.len()) {
            bail!("Those pages are not in this document.");
        }
        let (w, h) = self.paper;
        if ![w, h].iter().all(|v| (70.0..=14400.0).contains(v)) {
            bail!("The paper has to be from 25 mm to 5 m wide and high.");
        }
        if !(self.edge >= 0.0 && w.min(h) - 2.0 * self.edge >= 36.0) {
            bail!("The margin leaves no room on the paper.");
        }
        Ok(())
    }
    fn paper(&self) -> (f32, f32) {
        (self.paper.0.min(self.paper.1), self.paper.0.max(self.paper.1))
    }
    /// The size of the paper as it is read.
    fn read(&self, sideways: bool) -> (f32, f32) {
        let (w, h) = self.paper();
        if sideways { (h, w) } else { (w, h) }
    }
    fn room(&self, sideways: bool) -> [f32; 4] {
        let (w, h) = self.read(sideways);
        [self.edge, self.edge, w - self.edge, h - self.edge]
    }

    /// Where everything goes, for pages of these sizes.
    pub fn sheets(&self, sizes: &[(f32, f32)]) -> Result<Vec<PrintSheet>> {
        self.check(sizes)?;
        let mut out = vec![];
        match self.way {
            PrintWay::Pages { size } => {
                if let PageSize::Scale(k) = size {
                    if !(0.01..=100.0).contains(&k) {
                        bail!("The size can be from 1 to 10000 percent.");
                    }
                }
                out.extend(self.pages.iter().map(|&p| self.single(p, sizes[p], size)));
            }
            PrintWay::Several { cols, rows, down, right, lines, best } => self.several(sizes, (cols, rows), (down, right, lines, best), &mut out)?,
            PrintWay::Booklet { right, side } => self.booklet(sizes, right, side, &mut out),
            PrintWay::Poster { .. } => {
                for &p in &self.pages {
                    self.poster(p, sizes[p], &mut out)?;
                    if out.len() > MOST {
                        bail!("This would take more than {MOST} sheets of paper.");
                    }
                }
            }
        }
        if self.reverse {
            if self.turn(&out) == Turn::One {
                out.reverse();
            } else {
                // The two sides of a sheet stay together.
                if out.len() % 2 == 1 {
                    out.push(PrintSheet::default());
                }
                out = out.chunks(2).rev().flatten().cloned().collect();
            }
        }
        Ok(out)
    }
    /// How the paper is turned over, for the sheets that belong to this.
    pub fn turn(&self, sheets: &[PrintSheet]) -> Turn {
        match self.way {
            PrintWay::Booklet { side: Side::Both, .. } => return Turn::Short,
            PrintWay::Booklet { .. } | PrintWay::Poster { .. } => return Turn::One,
            _ => {}
        }
        // A job has one way to turn the paper over, so what most of the sheets need counts.
        let used = sheets.iter().filter(|s| !s.parts.is_empty());
        let (lying, all) = used.fold((0, 0), |n, s| (n.0 + s.sideways as usize, n.1 + 1));
        let sideways = 2 * lying > all;
        match self.sides {
            Sides::One => Turn::One,
            Sides::Book if sideways => Turn::Short,
            Sides::Book => Turn::Long,
            Sides::Pad if sideways => Turn::Long,
            Sides::Pad => Turn::Short,
        }
    }
    fn single(&self, page: usize, s: (f32, f32), size: PageSize) -> PrintSheet {
        let sideways = match self.direction {
            Direction::Auto => wide(s),
            d => d == Direction::Sideways,
        };
        let (paper, room) = (self.read(sideways), self.room(sideways));
        let (rw, rh) = (room[2] - room[0], room[3] - room[1]);
        let most = fits(s, (rw, rh));
        let k = match size {
            PageSize::Fit => most,
            PageSize::Shrink => most.min(1.0),
            PageSize::Scale(k) => k,
        };
        let (w, h) = (s.0 * k, s.1 * k);
        let at = if self.centre {
            [0.0, 0.0, paper.0, paper.1]
        } else {
            // What is as large as the paper begins at its corner, or the margin would cut off the other side.
            let e = if w <= rw + 0.1 && h <= rh + 0.1 { self.edge } else { 0.0 };
            [e, paper.1 - e - h, e + w, paper.1 - e]
        };
        let (m, at) = into(s, k, false, at);
        PrintSheet { sideways, parts: vec![PrintPart { page, m, at }], ..PrintSheet::default() }
    }
    fn several(&self, sizes: &[(f32, f32)], (cols, rows): (usize, usize), (down, right, lines, best): (bool, bool, bool, bool), out: &mut Vec<PrintSheet>) -> Result<()> {
        if !(1..=20).contains(&cols) || !(1..=20).contains(&rows) {
            bail!("Up to 20 pages fit beside and below each other.");
        }
        let first = sizes[self.pages[0]];
        let cell = |sideways: bool, c: usize, r: usize| {
            let b = self.room(sideways);
            ((b[2] - b[0] - GAP * (c - 1) as f32) / c as f32, (b[3] - b[1] - GAP * (r - 1) as f32) / r as f32)
        };
        let mut ways = vec![];
        for sideways in [false, true] {
            if self.direction == Direction::Auto || (self.direction == Direction::Sideways) == sideways {
                ways.push((sideways, cols, rows));
                if best {
                    ways.push((sideways, rows, cols));
                }
            }
        }
        // The first of those that make the pages largest.
        let good = |w: &(bool, usize, usize)| fits(first, cell(w.0, w.1, w.2));
        let most = ways.iter().map(good).fold(0.0, f32::max);
        let (sideways, cols, rows) = ways.into_iter().find(|w| good(w) > most * 0.999).unwrap();
        let (cw, ch) = cell(sideways, cols, rows);
        if cw.min(ch) < 9.0 {
            bail!("So many pages do not fit on this paper.");
        }
        let b = self.room(sideways);
        for group in self.pages.chunks(cols * rows) {
            let mut s = PrintSheet { sideways, ..PrintSheet::default() };
            for (i, &page) in group.iter().enumerate() {
                let (mut c, r) = if down { (i / rows, i % rows) } else { (i % cols, i / cols) };
                if right {
                    c = cols - 1 - c;
                }
                let (x, y) = (b[0] + c as f32 * (cw + GAP), b[3] - ch - r as f32 * (ch + GAP));
                let size = sizes[page];
                let turn = self.direction == Direction::Auto && wide(size) != wide((cw, ch)) && fits((size.1, size.0), (cw, ch)) > fits(size, (cw, ch)) * 1.001;
                let k = if turn { fits((size.1, size.0), (cw, ch)) } else { fits(size, (cw, ch)) };
                let (m, at) = into(size, k, turn, [x, y, x + cw, y + ch]);
                if lines {
                    let [l, b, r, t] = at;
                    s.lines.extend([[l, b, r, b], [r, b, r, t], [r, t, l, t], [l, t, l, b]]);
                }
                s.parts.push(PrintPart { page, m, at });
            }
            out.push(s);
        }
        Ok(())
    }
    fn booklet(&self, sizes: &[(f32, f32)], right: bool, side: Side, out: &mut Vec<PrintSheet>) {
        let n = self.pages.len().div_ceil(4) * 4;
        let (w, _) = self.read(true);
        let room = self.room(true);
        for s in 0..n / 4 {
            let front = [n - 1 - 2 * s, 2 * s];
            let back = [2 * s + 1, n - 2 - 2 * s];
            for (pair, on) in [(front, side != Side::Back), (back, side != Side::Front)] {
                if !on {
                    continue;
                }
                let mut sheet = PrintSheet { sideways: true, ..PrintSheet::default() };
                for (half, i) in pair.into_iter().enumerate() {
                    let Some(&page) = self.pages.get(i) else { continue };
                    let left = (half == 0) != right;
                    let b = if left { [room[0], room[1], w / 2.0, room[3]] } else { [w / 2.0, room[1], room[2], room[3]] };
                    let (m, at) = into(sizes[page], fits(sizes[page], (b[2] - b[0], b[3] - b[1])), false, b);
                    sheet.parts.push(PrintPart { page, m, at });
                }
                out.push(sheet);
            }
        }
    }
    fn poster(&self, page: usize, s: (f32, f32), out: &mut Vec<PrintSheet>) -> Result<()> {
        let PrintWay::Poster { scale, overlap, marks, names, whole } = self.way else { return Ok(()) };
        if !(0.01..=100.0).contains(&scale) || !(overlap >= 0.0) {
            bail!("The size can be from 1 to 10000 percent.");
        }
        let (w, h) = (s.0 * scale, s.1 * scale);
        let (pw, ph) = self.paper();
        if whole && w.min(h) <= pw + 1.0 && w.max(h) <= ph + 1.0 {
            // At its size, or as much smaller as the margin needs.
            let k = scale.min(fits((w.min(h), w.max(h)), (pw - 2.0 * self.edge, ph - 2.0 * self.edge)) * scale);
            out.push(self.single(page, s, PageSize::Scale(k)));
            return Ok(());
        }
        let m = if marks || names { MARGIN } else { 0.0 };
        let grid = |sideways: bool| {
            let b = self.room(sideways);
            let (tw, th) = (b[2] - b[0] - 2.0 * m, b[3] - b[1] - 2.0 * m);
            let count = |all: f32, one: f32| (((all - overlap) / (one - overlap) - 0.001).ceil().max(1.0)) as usize;
            (sideways, tw, th, count(w, tw), count(h, th))
        };
        let ways: Vec<_> = [false, true].into_iter().filter(|&o| self.direction == Direction::Auto || (self.direction == Direction::Sideways) == o).map(grid).collect();
        if ways.iter().any(|g| g.1.min(g.2) - overlap < 36.0) {
            bail!("The overlap and the margin leave no room on the paper.");
        }
        let (sideways, tw, th, cols, rows) = ways.into_iter().min_by_key(|g| g.3.saturating_mul(g.4)).unwrap();
        if cols.saturating_mul(rows) > MOST {
            bail!("This would take more than {MOST} sheets of paper.");
        }
        let (dx, dy) = (tw - overlap, th - overlap);
        // What the last sheets have left over is shared out to all sides.
        let spare = |n: usize, d: f32, all: f32| if self.centre { (n as f32 * d + overlap - all).max(0.0) / 2.0 } else { 0.0 };
        let (sx, sy) = (spare(cols, dx, w), spare(rows, dy, h));
        let b = self.room(sideways);
        let (l, t) = (b[0] + m, b[3] - m);
        for r in 0..rows {
            for c in 0..cols {
                let x = l + sx - c as f32 * dx;
                let top = t - sy + r as f32 * dy;
                let at = [x.max(l), (top - h).max(t - th), (x + w).min(l + tw), top.min(t)];
                let mut sheet = PrintSheet { sideways, parts: vec![PrintPart { page, m: [scale, 0.0, 0.0, scale, x, top - h], at }], ..PrintSheet::default() };
                if marks {
                    for (x, dx) in [(at[0], -1.0), (at[2], 1.0)] {
                        for (y, dy) in [(at[1], -1.0), (at[3], 1.0)] {
                            sheet.lines.push([x + dx * 3.0, y, x + dx * 13.0, y]);
                            sheet.lines.push([x, y + dy * 3.0, x, y + dy * 13.0]);
                        }
                    }
                }
                if names {
                    sheet.words = Some((at[0] + 8.0, at[1] - 11.0, format!("Page {}, row {} of {rows}, column {} of {cols}", page + 1, r + 1, c + 1)));
                }
                out.push(sheet);
            }
        }
        Ok(())
    }
}

/// The order in which sheets leave a printer that knows nothing of copies. None is an empty side.
pub fn with_copies(sheets: usize, copies: usize, collate: bool, turn: Turn) -> Vec<Option<usize>> {
    let sides = if turn == Turn::One { 1 } else { 2 };
    // Each copy begins on a new sheet of paper.
    let n = sheets.div_ceil(sides) * sides;
    let one: Vec<Option<usize>> = (0..n).map(|i| (i < sheets).then_some(i)).collect();
    if collate {
        return one.repeat(copies.max(1));
    }
    one.chunks(sides).flat_map(|c| c.repeat(copies.max(1))).collect()
}

/// A copy of a document, ready to be put on paper.
pub struct Press {
    f: Document,
    ids: Vec<ObjectId>,
    pub sizes: Vec<(f32, f32)>,
    /// The author only lets it be printed as a coarse picture.
    pub coarse: bool,
}

/// Pictures of these are part of the page, not something that was added to it.
const ALWAYS: [&str; 5] = ["Watermark", "Screen", "Movie", "RichMedia", "3D"];

impl Doc {
    pub fn print_ready(&mut self) -> Result<Press> {
        if self.rights & (lock::PRINT | lock::MODIFY) == 0 {
            bail!("The author of this PDF does not allow printing it.");
        }
        let coarse = self.rights & (lock::PRINT_WELL | lock::MODIFY) == 0;
        let n = self.page_count();
        let read = |d: &Doc| {
            let mut f = d.parsed().context("This file is built in a way that cannot be printed here. Open it in another app to print it.")?;
            let ids = flat_pages(&mut f, n)?;
            Ok::<_, anyhow::Error>((f, ids))
        };
        let (mut f, mut ids) = read(self)?;
        // PDFium adds the pictures of comments and fields that have none when it draws a page.
        let bare = |a: &Object| f.dereference(a).ok().and_then(|a| a.1.as_dict().ok()).is_some_and(|a| !a.has(b"AP") && name(&f, a, "Subtype") != "Link" && name(&f, a, "Subtype") != "Popup");
        let some: Vec<usize> = (0..n).filter(|&i| f.get_dictionary(ids[i]).is_ok_and(|p| list(&f, p, "Annots").iter().any(bare))).collect();
        if !some.is_empty() {
            let mut copy = Engine { p: self.p, fonts: self.fonts.clone() }.open_bytes(self.bytes()?.to_vec(), None)?;
            for i in some {
                copy.render(i, 0.1, None)?;
            }
            copy.raw.drop_pages();
            (f, ids) = read(&copy)?;
        }
        layers_for_paper(&mut f)?;
        let sizes = ids.iter().map(|&p| { let (g, u) = (page_geo(&f, p).size(), unit(&f, p)); (g.0 * u, g.1 * u) }).collect();
        Ok(Press { f, ids, sizes, coarse })
    }
    /// Gives a file that was made of this document the same protection.
    pub fn locked(&self, pdf: Vec<u8>) -> Result<Vec<u8>> {
        self.lock.as_ref().map_or(Ok(pdf.clone()), |l| l.close(&pdf))
    }
}

/// Large pages can count in units that are longer than a point.
fn unit(f: &Document, page: ObjectId) -> f32 {
    f.get_dictionary(page).ok().and_then(|p| get(f, p, "UserUnit")?.as_float().ok()).filter(|u| (0.001..=10_000.0).contains(u)).unwrap_or(1.0)
}

/// Some layers show only on paper, others only on the screen.
fn layers_for_paper(f: &mut Document) -> Result<()> {
    let Some(mut oc) = dict(f, f.catalog()?, "OCProperties").cloned() else { return Ok(()) };
    let mut d = dict(f, &oc, "D").cloned().unwrap_or_default();
    let mut to: Vec<(ObjectId, bool)> = vec![];
    for a in list(f, &d, "AS") {
        let Some(a) = f.dereference(&a).ok().and_then(|a| a.1.as_dict().ok()) else { continue };
        if name(f, a, "Event") != "Print" {
            continue;
        }
        for g in refs(f, a, "OCGs") {
            let state = f.get_dictionary(g).ok().and_then(|g| dict(f, dict(f, g, "Usage")?, "Print")).map(|p| name(f, p, "PrintState")).unwrap_or_default();
            if !state.is_empty() {
                to.push((g, state == "ON"));
            }
        }
    }
    if to.is_empty() {
        return Ok(());
    }
    for (key, on) in [("ON", true), ("OFF", false)] {
        let mut v: Vec<ObjectId> = refs(f, &d, key).into_iter().filter(|g| !to.iter().any(|t| t.0 == *g)).collect();
        v.extend(to.iter().filter(|t| t.1 == on).map(|t| t.0));
        d.set(key, v.into_iter().map(Object::from).collect::<Vec<_>>());
    }
    oc.set("D", d);
    f.catalog_mut()?.set("OCProperties", oc);
    Ok(())
}

/// The content of a page, with every state that it saves also restored.
fn balanced(f: &Document, page: ObjectId, number: usize) -> Result<Vec<u8>> {
    let mut all = vec![];
    for o in content_parts(f, page) {
        if let Some(s) = f.dereference(&o).ok().and_then(|o| o.1.as_stream().ok()) {
            all.extend(s.get_plain_content().with_context(|| format!("The content of page {number} could not be read."))?);
            all.push(b'\n');
        }
    }
    let (mut depth, mut low) = (0i32, 0i32);
    for op in scan(&all) {
        depth += (op.name == b"q") as i32 - (op.name == b"Q") as i32;
        low = low.min(depth);
    }
    let mut out = b"q\n".repeat(-low as usize);
    out.extend(all);
    out.extend(b"Q\n".repeat((depth - low) as usize));
    Ok(out)
}

impl Press {
    /// Writes these sheets as a PDF. With `upright`, sheets that are read sideways are shown that way.
    pub fn print(&self, plan: &PrintPlan, sheets: &[PrintSheet], upright_: bool) -> Result<Vec<u8>> {
        let mut f = self.f.clone();
        let layers = Layers::of(&f);
        let wanted = |kind: &str| if kind == "Widget" { plan.fields || plan.only_fields } else { !plan.only_fields && (ALWAYS.contains(&kind) || plan.comments && (COMMENTS.contains(&kind) || kind == "FileAttachment")) };
        let mut forms: HashMap<usize, (ObjectId, Mat)> = HashMap::new();
        let (pw, ph) = plan.paper();
        let mut made = vec![];
        let root = f.catalog()?.get(b"Pages")?.as_reference()?;
        for s in sheets {
            let mut names = Dictionary::new();
            let mut ops = String::new();
            if plan.gray {
                // Paper is white. Without it, the color below would have nothing to work on.
                ops += &format!("1 g 0 0 {} {} re f\n", num(pw), num(ph));
            }
            ops += "q\n";
            if s.sideways {
                ops += &format!("{} cm\n", sideways((pw, ph)).map(num).join(" "));
            }
            let mut group = None;
            for (k, part) in s.parts.iter().enumerate() {
                let (form, to) = match forms.get(&part.page) {
                    Some(&x) => x,
                    None => {
                        let x = self.form(&mut f, part.page, plan.only_fields, &wanted, &layers)?;
                        forms.insert(part.page, x);
                        x
                    }
                };
                group = group.or_else(|| f.get_dictionary(self.ids[part.page]).ok().and_then(|p| dict(&f, p, "Group")).cloned());
                names.set(format!("P{k}"), form);
                let [l, b, r, t] = part.at;
                ops += &format!("q {} {} {} {} re W n {} cm /P{k} Do Q\n", num(l), num(b), num(r - l), num(t - b), mul(to, part.m).map(num).join(" "));
            }
            if !s.lines.is_empty() {
                ops += "q 0 G 0.4 w\n";
                s.lines.iter().for_each(|[a, b, c, d]| ops += &format!("{} {} m {} {} l S\n", num(*a), num(*b), num(*c), num(*d)));
                ops += "Q\n";
            }
            let mut res = Dictionary::new();
            if let Some((x, y, words)) = &s.words {
                ops += &format!("q 0 g BT /F0 6.5 Tf {} {} Td ({words}) Tj ET Q\n", num(*x), num(*y));
                res.set("Font", dictionary! { "F0" => dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding" } });
            }
            ops += "Q\n";
            if plan.gray {
                // Takes the color from everything, and leaves how light or dark it is.
                ops += &format!("q /Gray gs 1 g 0 0 {} {} re f Q\n", num(pw), num(ph));
                res.set("ExtGState", dictionary! { "Gray" => dictionary! { "Type" => "ExtGState", "BM" => "Color", "ca" => 1, "SMask" => "None" } });
                group = Some(dictionary! { "Type" => "Group", "S" => "Transparency", "CS" => "DeviceRGB", "I" => true });
            }
            res.set("XObject", names);
            let mut c = Stream::new(Dictionary::new(), ops.into_bytes());
            let _ = c.compress();
            let c = f.add_object(c);
            let mut p = dictionary! { "Type" => "Page", "Parent" => root, "MediaBox" => [0.0, 0.0, pw, ph].map(real).to_vec(), "Contents" => c, "Resources" => res };
            if let Some(g) = group {
                p.set("Group", g);
            }
            if upright_ && s.sideways {
                p.set("Rotate", 90);
            }
            made.push(f.add_object(p));
        }
        set_pages(&mut f, &made)?;
        let c = f.catalog_mut()?;
        let kept: Dictionary = c.iter().filter(|(k, _)| [&b"Type"[..], b"Pages", b"OCProperties", b"OutputIntents", b"Extensions", b"Version"].contains(&&k[..])).map(|(k, v)| (k.clone(), v.clone())).collect();
        *c = kept;
        f.trailer.remove(b"Info");
        if f.version.as_str() < "1.5" {
            f.version = "1.5".into();
        }
        f.prune_objects();
        save(&mut f)
    }
    /// Makes a page into something that can be drawn on a sheet. Also returns the way from its own places to those of the
    /// page as it is seen.
    fn form(&self, f: &mut Document, page: usize, only_fields: bool, wanted: &dyn Fn(&str) -> bool, layers: &Layers) -> Result<(ObjectId, Mat)> {
        let id = self.ids[page];
        if only_fields {
            f.get_dictionary_mut(id)?.remove(b"Contents");
        }
        // Checked first, because flattening goes on without what it cannot read.
        balanced(f, id, page + 1)?;
        flatten_page(f, id, wanted, layers, true, &mut Ids::new())?;
        let data = balanced(f, id, page + 1)?;
        let geo = page_geo(f, id);
        let (w, h) = geo.size();
        let (l, b, r, t) = geo.page_rect(crate::Rect { x: 0.0, y: 0.0, w, h });
        let mut s = Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => [l, b, r, t].map(real).to_vec(), "Resources" => resources(f, id) }, data);
        let _ = s.compress();
        let u = unit(f, id);
        let seen = invert(upright(&geo)).context("This page has no size.")?;
        Ok((f.add_object(s), mul(seen, [u, 0.0, 0.0, u, 0.0, 0.0])))
    }

    /// One sheet as a picture of its whole paper: as it is read, or as it goes through the printer.
    pub fn picture(&self, e: &Engine, plan: &PrintPlan, sheet: &PrintSheet, dpi: f32, upright: bool) -> Result<(u32, u32, Vec<u8>)> {
        on_white(&mut e.open_bytes(self.print(plan, std::slice::from_ref(sheet), upright)?, None)?, 0, dpi)
    }
}
/// A page as a picture without holes: where nothing is, the paper shows.
pub fn on_white(d: &mut Doc, page: usize, dpi: f32) -> Result<(u32, u32, Vec<u8>)> {
    if !(5.0..=1200.0).contains(&dpi) {
        bail!("Choose up to 1200 dots per inch.");
    }
    let mut pic = d.render(page, dpi / 72.0, None)?;
    pic.2.chunks_exact_mut(4).for_each(|p| p[3] = 255);
    Ok(pic)
}

/// Sheets that were turned into pictures, put together again.
#[derive(Default)]
pub struct Pictured {
    sheets: Vec<(Vec<u8>, u32, u32, bool)>,
}
impl Pictured {
    pub fn add(&mut self, (w, h, px): (u32, u32, Vec<u8>), gray: bool, sideways: bool) -> Result<()> {
        use image::{codecs::jpeg::JpegEncoder, ImageEncoder};
        if w > 65500 || h > 65500 {
            bail!("The paper is too large for so many dots per inch.");
        }
        let mut out = vec![];
        let e = JpegEncoder::new_with_quality(&mut out, 92);
        if gray {
            let g: Vec<u8> = px.chunks_exact(4).map(|p| ((p[0] as u32 * 299 + p[1] as u32 * 587 + p[2] as u32 * 114 + 500) / 1000) as u8).collect();
            e.write_image(&g, w, h, image::ExtendedColorType::L8)?;
        } else {
            let c: Vec<u8> = px.chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
            e.write_image(&c, w, h, image::ExtendedColorType::Rgb8)?;
        }
        self.sheets.push((out, w, h, sideways));
        Ok(())
    }
    pub fn done(self, plan: &PrintPlan, gray: bool, upright: bool) -> Result<Vec<u8>> {
        let (pw, ph) = plan.paper();
        let mut f = Document::with_version("1.5");
        let root = f.new_object_id();
        let mut kids: Vec<Object> = vec![];
        for (data, w, h, sideways) in self.sheets {
            let x = f.add_object(Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => w, "Height" => h, "BitsPerComponent" => 8, "ColorSpace" => if gray { "DeviceGray" } else { "DeviceRGB" }, "Filter" => "DCTDecode" }, data));
            let c = f.add_object(Stream::new(Dictionary::new(), format!("q {} 0 0 {} 0 0 cm /P0 Do Q\n", num(pw), num(ph)).into_bytes()));
            let mut p = dictionary! { "Type" => "Page", "Parent" => root, "MediaBox" => [0.0, 0.0, pw, ph].map(real).to_vec(), "Contents" => c, "Resources" => dictionary! { "XObject" => dictionary! { "P0" => x } } };
            if upright && sideways {
                p.set("Rotate", 90);
            }
            kids.push(f.add_object(p).into());
        }
        f.objects.insert(root, dictionary! { "Type" => "Pages", "Count" => kids.len() as i64, "Kids" => kids }.into());
        let c = f.add_object(dictionary! { "Type" => "Catalog", "Pages" => root });
        f.trailer.set("Root", c);
        save(&mut f)
    }
}

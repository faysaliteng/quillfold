//! Finds pages that are only pictures of text, and lays the words that the system reads there over the picture,
//! invisible, so that they can be selected, searched, copied and redacted.
use crate::file::{dict, get, own};
use crate::recognise::{self, Piece, Pixels, Row};
use crate::objects::{append, page_resources};
use crate::surgery::{floats, mul, num, page_bytes, scan, Mat};
use crate::{ffi::*, Doc, Geo, Rect};
use anyhow::{bail, Context, Result};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Marks the form that holds the invisible words of a page.
const LAYER: &[u8] = b"QuillfoldText";
/// The font of the invisible words. All its letters are the same box, half as wide as the font is high.
const FONT: &str = "QuillfoldBlank";
const WIDE: f32 = 0.5;
/// Parts of the font size below and above the baseline that the box of a word takes, as everywhere in the engine.
const LOW: f32 = 0.25;
const HIGH: f32 = 0.85;
/// Words that the system is less sure of are worth a look.
const DOUBT: u8 = 60;

/// A word as it stands on the page as displayed, in points.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Word {
    pub text: String,
    /// The left end of the lower edge of its box.
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    /// Clockwise, in degrees.
    pub angle: f32,
    /// How certain the system is, from 0 to 100.
    pub sure: u8,
    /// Whether a blank follows.
    pub blank: bool,
}

impl Word {
    pub fn doubtful(&self) -> bool {
        self.sure < DOUBT
    }
    /// The upright box around the word.
    pub fn rect(&self) -> Rect {
        let (s, c) = self.angle.to_radians().sin_cos();
        let at = |u: f32, v: f32| (self.x + u * c + v * s, self.y + u * s - v * c);
        Rect::from_corners(at(0.0, 0.0), at(self.w, self.h)).union(Rect::from_corners(at(self.w, 0.0), at(0.0, self.h)))
    }
}

/// What a page holds, as far as reading text is concerned.
#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum PageKind {
    /// Shows something, but has no text to select.
    Scan,
    /// Its text was recognised here before.
    Read,
    Text,
    Blank,
}

/// The words of one page, and how to put the page straight.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Reading {
    pub page: usize,
    pub words: Vec<Word>,
    /// Quarter turns that put the text upright.
    pub turns: i32,
    /// Degrees that the text leans clockwise, if the page can safely be straightened.
    pub tilt: f32,
    /// How much smaller the page has to be drawn so that nothing is lost at the edges when it is straightened.
    pub shrink: f32,
    /// Places that look like a line of text, but in which the system read nothing.
    pub unread: usize,
}

/// The languages that this system can read, as tags such as "de-DE". Empty if it cannot read at all.
pub fn ocr_languages() -> Vec<String> {
    recognise::languages()
}

impl Doc {
    pub fn page_kind(&mut self, page: usize) -> Result<PageKind> {
        let t = self.page_text(page)?;
        let own = t.count_of(|f| f == FONT);
        let other = t.count_of(|f| f != FONT);
        let geo = self.geo(page)?;
        let (w, h) = geo.size();
        let pictures: f32 = self.objects(page)?.iter().filter(|o| o.kind == "image").map(|o| o.rect.w * o.rect.h).fold(0.0, f32::max);
        // A page number or a stamp that another program put on a scan does not make it a page with text.
        if other > 0 && !(other < 60 && pictures > 0.5 * w * h) {
            return Ok(PageKind::Text);
        }
        if own > 0 {
            return Ok(PageKind::Read);
        }
        let p = self.pixels(page, 600)?;
        let paper = &p.px[..3];
        let same = p.px.chunks_exact(4).all(|c| (0..3).all(|i| c[i].abs_diff(paper[i]) < 24));
        Ok(if same { PageKind::Blank } else { PageKind::Scan })
    }

    /// The page without comments and form fields, at 300 dots per inch if `longest` allows it.
    fn pixels(&mut self, page: usize, longest: u32) -> Result<Pixels> {
        let (w, h) = self.geo(page)?.size();
        let k = (300.0f32 / 72.0).min(longest as f32 / w.max(h));
        let (pw, ph) = (((w * k).round() as i32).max(1), ((h * k).round() as i32).max(1));
        let handle = self.raw.page(page)?;
        let mut px = vec![255u8; pw as usize * ph as usize * 4];
        unsafe {
            let bmp = self.p.FPDFBitmap_CreateEx(pw, ph, FPDFBitmap_BGRx as i32, px.as_mut_ptr() as _, pw * 4);
            self.p.FPDF_RenderPageBitmap(bmp, handle, 0, 0, pw, ph, 0, FPDF_REVERSE_BYTE_ORDER as i32);
            self.p.FPDFBitmap_Destroy(bmp);
        }
        Ok(Pixels { w: pw as u32, h: ph as u32, px })
    }

    /// Reads the text that a page shows as a picture. Text that can already be selected is left out.
    /// Changes nothing: `add_readings` does that. Without languages, the system finds out by itself.
    pub fn read_page(&mut self, page: usize, languages: &[String]) -> Result<Reading> {
        let geo = self.geo(page)?;
        let (w, h) = geo.size();
        let p = self.pixels(page, recognise::longest_side())?;
        let k = p.w as f32 / w;
        let (turns, rows, unread) = read_all(&p, languages)?;
        let mut words: Vec<Word> = rows.iter().flat_map(|r| words_of(r, k)).collect();
        if turns != 0 {
            // Back from the turned picture to the page as it is displayed.
            for q in &mut words {
                (q.x, q.y) = match turns {
                    1 => (q.y, h - q.x),
                    2 => (w - q.x, h - q.y),
                    _ => (w - q.y, q.x),
                };
                q.angle -= 90.0 * turns as f32;
            }
        }
        let known = self.page_text(page)?.boxes(|f| f != FONT);
        let known: Vec<Rect> = known.iter().map(|b| geo.view_rect(b.0, b.1, b.2, b.3)).collect();
        let before = words.len();
        words.retain(|q| {
            let r = q.rect();
            let hidden: f32 = known.iter().map(|b| b.meet(r)).map(|m| m.w * m.h).sum();
            hidden < 0.3 * r.w * r.h
        });
        let mut out = Reading { page, turns: upright(&words), shrink: 1.0, unread, ..Reading::default() };
        if let Some(lean) = lean(&words) {
            align(&mut words, lean);
            // Text and comments that stand on the page by themselves would no longer fit to a page that was turned a little.
            let alone = before == words.len() && known.is_empty() && self.annots(page)?.is_empty() && self.fields(page)?.is_empty();
            if alone && lean != 0.0 && lean.abs() <= 8.0 {
                out.tilt = lean;
                out.shrink = room(&p, lean);
            }
        }
        out.words = words;
        Ok(out)
    }

    /// Lays the words over their pages. Words from an earlier time are replaced.
    pub fn add_readings(&mut self, pages: &[Reading], straighten: bool) -> Result<()> {
        if pages.is_empty() {
            bail!("No text was found.");
        }
        let geos = pages.iter().map(|r| self.geo(r.page)).collect::<Result<Vec<_>>>()?;
        self.change("Recognise text", crate::lock::MODIFY, |d| {
            d.surgery(|f| {
                let font = blank_font(f)?;
                let all: Vec<ObjectId> = f.page_iter().collect();
                for (r, geo) in pages.iter().zip(&geos) {
                    let id = *all.get(r.page).context("That page is not there.")?;
                    let mut words = r.words.clone();
                    if straighten && r.tilt != 0.0 {
                        let (w, h) = geo.size();
                        let turn = straight(r.tilt, r.shrink, w, h);
                        for q in &mut words {
                            (q.x, q.y) = turn(q.x, q.y);
                            (q.w, q.h) = (q.w * r.shrink, q.h * r.shrink);
                            q.angle -= r.tilt;
                        }
                        lay_straight(f, id, geo, &turn)?;
                    }
                    lay_words(f, id, geo, &words, font)?;
                    if straighten && r.turns != 0 {
                        let now = turn_of(f, id);
                        f.get_dictionary_mut(id)?.set("Rotate", (now + 90 * r.turns as i64).rem_euclid(360));
                    }
                }
                Ok(())
            })
        })
    }

    /// The words that were recognised on a page, with their numbers.
    pub fn read_words(&mut self, page: usize) -> Result<Vec<Word>> {
        let geo = self.geo(page)?;
        let f = self.parsed()?;
        let id = f.page_iter().nth(page).context("That page is not there.")?;
        let Some((_, form)) = layer(&f, id) else { return Ok(vec![]) };
        let s = f.get_object(form)?.as_stream()?.get_plain_content()?;
        Ok(entries(&s).iter().map(|e| e.word(&geo)).collect())
    }
    /// Corrects recognised words by page and number. A word without text is taken away. The rest stays as it is.
    pub fn fix_words(&mut self, fixes: &BTreeMap<usize, BTreeMap<usize, String>>) -> Result<()> {
        self.change("Correct words", crate::lock::MODIFY, |d| {
            d.surgery(|f| {
                let pages: Vec<_> = f.page_iter().collect();
                for (&page, fixes) in fixes {
                    let id = *pages.get(page).context("That page is not there.")?;
                    let (_, form) = layer(f, id).context("This page has no recognised text.")?;
                    let s = f.get_object(form)?.as_stream()?.get_plain_content()?;
                    let all = entries(&s);
                    let (mut out, mut at) = (Vec::with_capacity(s.len()), 0);
                    for (&n, text) in fixes {
                        let e = all.get(n).context("That word is no longer there.")?;
                        out.extend(&s[at..e.all.start]);
                        let text: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
                        if !text.is_empty() {
                            out.extend(entry(&text, e.blank, e.at, e.size, e.wide, 100).bytes());
                        }
                        at = e.all.end;
                    }
                    out.extend(&s[at..]);
                    let x = f.get_object_mut(form)?.as_stream_mut()?;
                    x.set_plain_content(out);
                    let _ = x.compress();
                }
                Ok(())
            })
        })
    }
}

/// Reads the picture the right way up, and then once more where it shows lines that were missed.
/// Vision sometimes leaves out a line that it reads without trouble in a smaller part of the picture.
fn read_all(p: &Pixels, languages: &[String]) -> Result<(usize, Vec<Row>, usize)> {
    let (turns, rows) = best_way_up(p, languages)?;
    complete(p, turns, rows, languages)
}

/// Looks for the lines that are not in `rows`, which were read in the picture after it was turned.
/// Also counts the places that look like a line, but could not be read. On one Mac, Vision left out clear lines in every
/// run of one program, and read them in a copy of it with another name. That cannot be repaired here, but it can be told.
fn complete(p: &Pixels, mut turns: usize, mut rows: Vec<Row>, languages: &[String]) -> Result<(usize, Vec<Row>, usize)> {
    let mut unread = 0;
    if rows.is_empty() {
        let side = p.turned(1);
        unread = missed(&side, &[]).into_iter().filter(|part| strokes(&side, *part)).count();
    }
    // Vision also reads text that stands sideways, but missed lines are only found where they are level.
    let aside = if turns == 0 { standing(&rows) } else { 0 };
    if aside != 0 {
        let (w, h) = (p.w as f32, p.h as f32);
        for c in rows.iter_mut().flatten().flat_map(|q| &mut q.at) {
            *c = match aside {
                1 => (h - c.1, c.0),
                2 => (w - c.0, h - c.1),
                _ => (c.1, w - c.0),
            };
        }
        turns = aside;
    }
    let turned;
    let p = if turns == 0 {
        p
    } else {
        turned = p.turned(turns);
        &turned
    };
    let mut blank = 0;
    let boxes: Vec<[f32; 4]> = rows.iter().flatten().map(edges).collect();
    for part in missed(p, &boxes) {
        let [l, t, r, b] = part;
        let (w, h) = ((r - l) as usize, (b - t) as usize);
        let px = (t as usize..t as usize + h).flat_map(|y| &p.px[(y * p.w as usize + l as usize) * 4..][..w * 4]).copied().collect();
        // What cannot be read there was no text.
        let Ok(more) = read_in(&Pixels { w: w as u32, h: h as u32, px }, languages) else { continue };
        blank += (more.is_empty() && strokes(p, part)) as usize;
        for mut row in more {
            for q in &mut row {
                q.at.iter_mut().for_each(|c| *c = (c.0 + l as f32, c.1 + t as f32));
            }
            row.retain(|q| {
                let e = edges(q);
                let (x, y) = ((e[0] + e[2]) / 2.0, (e[1] + e[3]) / 2.0);
                q.sure.unwrap_or(75) >= 50 && !boxes.iter().any(|b| x > b[0] && x < b[2] && y > b[1] && y < b[3])
            });
            if row.iter().map(|q| q.text.chars().filter(|c| c.is_alphanumeric()).count()).sum::<usize>() < 2 {
                continue;
            }
            put_in(&mut rows, row);
        }
    }
    unread = unread.max(blank);
    Ok((turns, rows, unread))
}

/// Puts a line in front of the line that follows, seen the way this line stands.
fn put_in(rows: &mut Vec<Row>, row: Row) {
    let ([a, b, c], n) = (row[0].at, row.len() - 1);
    let (down, along) = ((a.0 - c.0, a.1 - c.1), (b.0 - a.0, b.1 - a.1));
    let on = |v: (f32, f32), d: (f32, f32)| v.0 * d.0 + v.1 * d.1;
    let below = |r: &Row| on(r[0].at[0], down) > on(a, down) && on(r[0].at[0], along) < on(row[n].at[1], along) && on(r[r.len() - 1].at[1], along) > on(a, along);
    let at = rows.iter().position(|r| !r.is_empty() && below(r)).unwrap_or(rows.len());
    rows.insert(at, row);
}

/// Languages that the system can only read well by themselves, each with the letters that tell them.
fn letters_of(language: &str) -> fn(char) -> bool {
    match language.split('-').next().unwrap_or("") {
        "ar" | "ars" => |c| matches!(c as u32, 0x600..=0x77F | 0xFB50..=0xFEFF),
        "hi" | "mr" => |c| matches!(c as u32, 0x900..=0x97F),
        "th" => |c| matches!(c as u32, 0xE00..=0xE7F),
        "ja" => |c| matches!(c as u32, 0x3040..=0x30FF | 0x3400..=0x9FFF),
        "ko" => |c| matches!(c as u32, 0x1100..=0x11FF | 0xAC00..=0xD7AF),
        "zh" | "yue" => |c| matches!(c as u32, 0x3400..=0x9FFF),
        _ => |c| matches!(c as u32, 0x41..=0x58F),
    }
}

/// Reads the picture once for each kind of letters, and keeps for every line the reading that fits its language.
/// Given a language with Latin and one with other letters, Vision only sees those of the first.
fn read_in(p: &Pixels, languages: &[String]) -> Result<Vec<Row>> {
    let probe = ['a', 'ب', 'क', 'ก', 'か', '한'];
    let kind = |l: &String| (probe.map(letters_of(l)), l.starts_with("ja"));
    let mut groups: Vec<Vec<String>> = vec![];
    for l in languages {
        // Chinese has no letter among those above, which tells it as well.
        match groups.iter_mut().find(|g| kind(&g[0]) == kind(l)) {
            Some(g) => g.push(l.clone()),
            None => groups.push(vec![l.clone()]),
        }
    }
    if groups.len() < 2 {
        return recognise::read(p, languages);
    }
    let readings = groups.iter().map(|g| Ok((letters_of(&g[0]), recognise::read(p, g)?))).collect::<Result<Vec<_>>>()?;
    Ok(best_lines(readings))
}
fn best_lines(readings: Vec<(fn(char) -> bool, Vec<Row>)>) -> Vec<Row> {
    let mut lines: Vec<(f32, [f32; 4], Row)> = vec![];
    for (fits, rows) in readings {
        for row in rows.into_iter().filter(|r| !r.is_empty()) {
            let all = || row.iter().flat_map(|q| q.text.chars()).filter(|c| c.is_alphabetic());
            let share = if all().next().is_none() { 0.3 } else { all().filter(|c| fits(*c)).count() as f32 / all().count() as f32 };
            let sure = row.iter().map(|q| q.sure.unwrap_or(75) as f32).sum::<f32>() / row.len() as f32;
            let area = row.iter().map(edges).reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]).unwrap();
            lines.push((share * sure, area, row));
        }
    }
    lines.sort_by(|a, b| b.0.total_cmp(&a.0));
    let size = |a: &[f32; 4]| (a[2] - a[0]).max(0.0) * (a[3] - a[1]).max(0.0);
    let mut kept: Vec<(f32, [f32; 4], Row)> = vec![];
    for l in lines {
        let same = |k: &(f32, [f32; 4], Row)| {
            let (a, b) = (&k.1, &l.1);
            size(&[a[0].max(b[0]), a[1].max(b[1]), a[2].min(b[2]), a[3].min(b[3])]) > 0.3 * size(a).min(size(b))
        };
        if !kept.iter().any(same) {
            kept.push(l);
        }
    }
    kept.sort_by(|a, b| a.1[1].total_cmp(&b.1[1]));
    let mut rows = vec![];
    for (_, _, row) in kept {
        put_in(&mut rows, row);
    }
    rows
}

/// Left, top, right and bottom of a piece.
fn edges(q: &Piece) -> [f32; 4] {
    let [a, b, c] = q.at;
    let d = (b.0 + c.0 - a.0, b.1 + c.1 - a.1);
    let (x, y) = ([a.0, b.0, c.0, d.0], [a.1, b.1, c.1, d.1]);
    let low = |v: [f32; 4]| v.into_iter().fold(f32::MAX, f32::min);
    let high = |v: [f32; 4]| v.into_iter().fold(f32::MIN, f32::max);
    [low(x), low(y), high(x), high(y)]
}

/// Whether many strokes stand next to each other here, as in a line of text, and not only dust or an empty frame.
fn strokes(p: &Pixels, [l, t, r, b]: [u32; 4]) -> bool {
    let row = |y: u32| {
        let line = &p.px[((y * p.w + l) * 4) as usize..((y * p.w + r) * 4) as usize];
        let dark: Vec<bool> = line.chunks_exact(4).map(|c| c[1] < 110).collect();
        dark.chunk_by(|a, b| a == b).filter(|c| c[0] && (3..60).contains(&c.len())).count() >= 10
    };
    (t..b).filter(|y| row(*y)).count() >= 5
}

/// Parts of the picture with something of the shape of a level line of text outside of the boxes.
fn missed(p: &Pixels, boxes: &[[f32; 4]]) -> Vec<[u32; 4]> {
    /// Side of the squares into which the picture is divided, the gap that belongs to a line in squares, and the border around it.
    const SIDE: usize = 8;
    const GAP: usize = 5;
    const ROOM: u32 = 48;
    let (w, h) = (p.w as usize / SIDE, p.h as usize / SIDE);
    let mut ink = vec![false; w * h];
    for (i, cell) in ink.iter_mut().enumerate() {
        let (x, y) = (i % w * SIDE, i / w * SIDE);
        let (mut low, mut high) = (255u8, 0u8);
        for v in (y..y + SIDE).flat_map(|v| p.px[(v * p.w as usize + x) * 4..][..SIDE * 4].chunks_exact(4)) {
            (low, high) = (low.min(v[1]), high.max(v[1]));
        }
        *cell = high - low > 70;
    }
    for b in boxes {
        let cell = |v: f32, d: f32, n: usize| ((v / SIDE as f32 + d).max(0.0) as usize).min(n);
        for y in cell(b[1], -1.0, h)..cell(b[3], 2.0, h) {
            ink[y * w + cell(b[0], -1.0, w)..y * w + cell(b[2], 2.0, w)].fill(false);
        }
    }
    let mut parts: Vec<[u32; 4]> = vec![];
    for i in 0..ink.len() {
        if !std::mem::take(&mut ink[i]) {
            continue;
        }
        let (mut todo, mut l, mut t, mut r, mut b) = (vec![i], i % w, i / w, i % w, i / w);
        while let Some(i) = todo.pop() {
            let (x, y) = (i % w, i / w);
            (l, t, r, b) = (l.min(x), t.min(y), r.max(x), b.max(y));
            for v in y.saturating_sub(1)..(y + 2).min(h) {
                for u in x.saturating_sub(GAP)..(x + GAP + 1).min(w) {
                    if std::mem::take(&mut ink[v * w + u]) {
                        todo.push(v * w + u);
                    }
                }
            }
        }
        let (wide, high) = (r + 1 - l, b + 1 - t);
        // Neither a rule nor a picture.
        if (3..=40).contains(&high) && wide * 2 >= high * 3 {
            let side = SIDE as u32;
            parts.push([(l as u32 * side).saturating_sub(ROOM), (t as u32 * side).saturating_sub(ROOM), ((r as u32 + 1) * side + ROOM).min(p.w), ((b as u32 + 1) * side + ROOM).min(p.h)]);
        }
    }
    // Lines close to each other are read together.
    let mut i = 0;
    while i < parts.len() {
        let a = parts[i];
        if let Some(k) = (i + 1..parts.len()).find(|k| { let b = parts[*k]; a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3] }) {
            let b = parts.swap_remove(k);
            parts[i] = [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])];
            i = 0;
        } else {
            i += 1;
        }
    }
    // A page full of such things is a drawing.
    parts.sort_by_key(|p| std::cmp::Reverse(p[2] - p[0]));
    parts.truncate(8);
    parts.sort_by_key(|p| p[1]);
    parts
}

/// Reads the picture as it is, and also sideways and upside down if that gives nothing sensible.
/// Vision reads text in every direction by itself, Windows only text that is almost level.
fn best_way_up(p: &Pixels, languages: &[String]) -> Result<(usize, Vec<Row>)> {
    let letters = |q: &Piece| q.text.chars().filter(|c| c.is_alphanumeric()).count() as f32;
    let sureness = |q: &Piece| q.sure.map_or(if torn(&q.text) { -0.75 } else { 0.75 }, |s| s as f32 / 100.0);
    let worth = |rows: &[Row]| rows.iter().flatten().filter(|q| letters(q) > 1.0).map(|q| letters(q) * sureness(q)).sum::<f32>();
    let rows = read_in(p, languages)?;
    let n = rows.iter().flatten().count().max(1) as f32;
    let sure = rows.iter().flatten().map(|q| q.sure.unwrap_or(75) as f32).sum::<f32>() / n;
    let all = rows.iter().flatten().map(letters).sum::<f32>();
    // Windows does not say how sure it is. It reads single letters in a page on its side, and torn words in one upside down.
    let junk = rows.iter().flatten().all(|q| q.sure.is_none()) && (all / n < 2.5 || rows.iter().flatten().filter(|q| torn(&q.text)).map(letters).sum::<f32>() > TORN * all);
    if sure > 45.0 && !junk {
        return Ok((0, rows));
    }
    // In doubt it stays as it is.
    let edge = if rows.iter().flatten().any(|q| q.sure.is_some()) { 1.2 } else { 1.0 };
    let mut best = (worth(&rows) * edge + 3.0, 0, rows);
    for turns in 1..4 {
        let rows = read_in(&p.turned(turns), languages)?;
        let v = worth(&rows);
        if v > best.0 {
            best = (v, turns, rows);
        }
    }
    Ok((best.1, best.2))
}

/// Puts the pieces of a row on one line. `k` is the number of pixels for a point.
fn words_of(row: &Row, k: f32) -> Vec<Word> {
    let (Some(a), Some(z)) = (row.first(), row.last()) else { return vec![] };
    let own = |q: &Piece| (q.at[1].0 - q.at[0].0, q.at[1].1 - q.at[0].1);
    // Right to left, the last word stands at the left.
    let (mut dx, mut dy) = (z.at[1].0 - a.at[0].0, z.at[1].1 - a.at[0].1);
    let lead = own(row.iter().max_by(|a, b| own(a).0.hypot(own(a).1).total_cmp(&own(b).0.hypot(own(b).1))).unwrap());
    if row.len() == 1 || dx * lead.0 + dy * lead.1 < 0.0 {
        (dx, dy) = lead;
    }
    let l = dx.hypot(dy);
    if l < 1.0 {
        return vec![];
    }
    let (c, s) = (dx / l, dy / l);
    let mid = |mut v: Vec<f32>| {
        v.sort_by(f32::total_cmp);
        v[v.len() / 2]
    };
    let across = |p: (f32, f32)| -p.0 * s + p.1 * c;
    let bottom = mid(row.iter().map(|q| (across(q.at[0]) + across(q.at[1])) / 2.0).collect());
    let high = mid(row.iter().map(|q| across(q.at[0]) - across(q.at[2])).collect());
    if high < 1.0 {
        return vec![];
    }
    row.iter()
        .filter_map(|q| {
            let (from, to) = (q.at[0].0 * c + q.at[0].1 * s, q.at[1].0 * c + q.at[1].1 * s);
            (to - from > 0.5).then(|| Word {
                text: q.text.clone(),
                x: (from * c - bottom * s) / k,
                y: (from * s + bottom * c) / k,
                w: (to - from) / k,
                h: high / k,
                angle: s.atan2(c).to_degrees(),
                sure: q.sure.unwrap_or(if odd_word(&q.text) { 50 } else { 90 }),
                blank: q.blank,
            })
        })
        .collect()
}
/// Letters and digits in one word are often a mistake. Only asked if the system does not say how certain it is.
fn odd_word(s: &str) -> bool {
    let inner = s.trim_matches(|c: char| !c.is_alphanumeric());
    inner.chars().any(char::is_alphabetic) && inner.chars().any(|c| c.is_ascii_digit()) || inner.is_empty()
}

/// Whether digits, marks or capitals stand in the middle of a word, as in "uO!6eJ", which is "region" upside down.
fn torn(s: &str) -> bool {
    let inner: Vec<char> = s.trim_matches(|c: char| !c.is_alphanumeric()).chars().collect();
    odd_word(s) || s.contains('!') || inner.iter().any(|c| "|\\•()".contains(*c)) || inner.windows(2).any(|c| c[0].is_lowercase() && c[1].is_uppercase())
}
/// If more of the letters than this are in torn words, the page may be upside down, and it is read the other ways up too.
const TORN: f32 = 0.06;

/// The quarter turns that make most of the text in a picture level.
fn standing(rows: &[Row]) -> usize {
    let mut letters = [0; 4];
    for q in rows.iter().flatten() {
        let angle = (q.at[1].1 - q.at[0].1).atan2(q.at[1].0 - q.at[0].0).to_degrees();
        letters[(-angle / 90.0).round().rem_euclid(4.0) as usize] += q.text.chars().count();
    }
    (0..4).max_by_key(|&i| letters[i] * 2 + (i == 0) as usize).unwrap()
}

/// The quarter turns that put most of the text upright.
fn upright(words: &[Word]) -> i32 {
    let mut letters = [0; 4];
    words.iter().for_each(|q| letters[(-q.angle / 90.0).round().rem_euclid(4.0) as usize] += q.text.chars().count());
    // A page that is mostly level stays as it is.
    (0..4).max_by_key(|&i| letters[i] * 2 + (i == 0) as usize).unwrap() as i32
}
/// Finds the lines, which are runs of words with the same angle and height.
fn lines(words: &[Word]) -> Vec<std::ops::Range<usize>> {
    let mut out: Vec<std::ops::Range<usize>> = vec![];
    for (i, q) in words.iter().enumerate() {
        match out.last_mut().filter(|r| (words[r.start].angle, words[r.start].h) == (q.angle, q.h)) {
            Some(r) => r.end = i + 1,
            None => out.push(i..i + 1),
        }
    }
    out
}
/// How many degrees the lines of a page lean clockwise, if they agree.
fn lean(words: &[Word]) -> Option<f32> {
    // Only long lines tell the angle well.
    let mut all: Vec<f32> = lines(words).into_iter().filter(|r| words[r.clone()].iter().map(|q| q.w).sum::<f32>() > 100.0).map(|r| words[r.start].angle).map(|a| a - (a / 90.0).round() * 90.0).collect();
    all.sort_by(f32::total_cmp);
    let mid = *all.get(all.len() / 2)?;
    let agree = all.iter().filter(|a| (*a - mid).abs() < 0.6).count();
    (all.len() >= 3 && agree * 5 >= all.len() * 4).then_some(if mid.abs() < 0.25 { 0.0 } else { mid })
}
/// The system measures each line a little differently. Gives them the angle of the page, around their middle.
fn align(words: &mut [Word], lean: f32) {
    for r in lines(words) {
        let line = &mut words[r];
        let old = line[0].angle;
        let new = (old / 90.0).round() * 90.0 + lean;
        if (old - new).abs() > 1.2 {
            continue;
        }
        let (first, last) = (&line[0], &line[line.len() - 1]);
        let mid = ((first.x + last.x) / 2.0, (first.y + last.y) / 2.0);
        let (s, c) = (new - old).to_radians().sin_cos();
        for q in line {
            let (x, y) = (q.x - mid.0, q.y - mid.1);
            (q.x, q.y, q.angle) = (mid.0 + x * c - y * s, mid.1 + x * s + y * c, new);
        }
    }
}

/// Where a point of the page goes when the page is straightened.
fn straight(tilt: f32, shrink: f32, w: f32, h: f32) -> impl Fn(f32, f32) -> (f32, f32) {
    let (s, c) = (-tilt).to_radians().sin_cos();
    let (mx, my) = (w / 2.0, h / 2.0);
    move |x, y| (mx + shrink * ((x - mx) * c - (y - my) * s), my + shrink * ((x - mx) * s + (y - my) * c))
}
/// Finds out if turning the page would push something over its edge. If so, says how much smaller it has to become.
fn room(p: &Pixels, tilt: f32) -> f32 {
    let (w, h) = (p.w as f32, p.h as f32);
    let turn = straight(tilt, 1.0, w, h);
    let mut lost = 0;
    for y in (0..p.h).step_by(4) {
        for x in (0..p.w).step_by(4) {
            let c = &p.px[(y as usize * p.w as usize + x as usize) * 4..][..3];
            if c.iter().any(|v| *v < 160) {
                let (u, v) = turn(x as f32, y as f32);
                lost += (u < 0.0 || v < 0.0 || u > w || v > h) as usize;
            }
        }
    }
    if lost < 12 {
        return 1.0;
    }
    let (s, c) = tilt.abs().to_radians().sin_cos();
    (w / (w * c + h * s)).min(h / (h * c + w * s))
}
/// Turns everything that the page draws.
fn lay_straight(f: &mut Document, page: ObjectId, geo: &Geo, turn: &dyn Fn(f32, f32) -> (f32, f32)) -> Result<()> {
    let to = |x: f32, y: f32| {
        let v = geo.view(x, y);
        let v = turn(v.0, v.1);
        geo.page(v.0, v.1)
    };
    // Far points make up for rounding.
    let (o, x, y) = (to(0.0, 0.0), to(1000.0, 0.0), to(0.0, 1000.0));
    let m: Mat = [(x.0 - o.0) / 1000.0, (x.1 - o.1) / 1000.0, (y.0 - o.0) / 1000.0, (y.1 - o.1) / 1000.0, o.0, o.1];
    let mut s = format!("q {} cm\n", m.map(num).join(" ")).into_bytes();
    s.extend(crate::graphics::enclose(page_bytes(f, page)));
    s.extend(b"Q\n");
    let mut s = Stream::new(Dictionary::new(), s);
    let _ = s.compress();
    let s = f.add_object(s);
    f.get_dictionary_mut(page)?.set("Contents", s);
    Ok(())
}
fn turn_of(f: &Document, page: ObjectId) -> i64 {
    let mut at = f.get_dictionary(page).ok();
    for _ in 0..32 {
        let Some(x) = at else { break };
        if let Some(r) = get(f, x, "Rotate") {
            return r.as_i64().unwrap_or(0);
        }
        at = dict(f, x, "Parent");
    }
    0
}

/// The form with the invisible words of a page, and its name there.
fn layer(f: &Document, page: ObjectId) -> Option<(Vec<u8>, ObjectId)> {
    let res = page_resources(f, page);
    let x = dict(f, &res, "XObject")?;
    let marked: Vec<_> = x
        .iter()
        .filter_map(|(k, o)| {
            let id = o.as_reference().ok()?;
            f.get_object(id).ok()?.as_stream().ok()?.dict.has(LAYER).then(|| (k.clone(), id))
        })
        .collect();
    if marked.is_empty() {
        return None;
    }
    // An edit can leave an older copy in the list. Only one of them is drawn.
    let s = page_bytes(f, page);
    let drawn: Vec<&[u8]> = scan(&s).iter().filter(|o| o.name == b"Do").filter_map(|o| o.args.last()).map(|a| &s[a.start + 1..a.end]).collect();
    marked.into_iter().find(|m| drawn.contains(&m.0.as_slice()))
}

pub(crate) fn lay_words(f: &mut Document, page: ObjectId, geo: &Geo, words: &[Word], font: ObjectId) -> Result<()> {
    let mut s = String::from("BT 3 Tr\n");
    for q in words.iter().filter(|q| !q.text.is_empty()) {
        let size = q.h / (LOW + HIGH);
        let (sin, cos) = q.angle.to_radians().sin_cos();
        let at = |u: f32, v: f32| geo.page(q.x + u * cos + v * sin, q.y + u * sin - v * cos);
        let (o, e) = (at(0.0, LOW * size), at(100.0, LOW * size));
        s += &entry(&q.text, q.blank, [(e.0 - o.0) / 100.0, (e.1 - o.1) / 100.0, o.0, o.1], size, q.w, q.sure);
    }
    s += "ET\n";
    let big: Vec<Object> = [-20000, -20000, 20000, 20000].map(Object::Integer).to_vec();
    let mut form = Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => big, "Resources" => dictionary! { "Font" => dictionary! { "F" => font } } }, s.into_bytes());
    form.dict.set(LAYER, true);
    let _ = form.compress();
    if let Some((_, id)) = layer(f, page) {
        // Another page can use the same form if the page was copied.
        let shared = f.page_iter().filter(|p| *p != page).any(|p| layer(f, p).is_some_and(|l| l.1 == id));
        if !shared {
            f.objects.insert(id, form.into());
            return Ok(());
        }
    }
    let old = layer(f, page).map(|l| l.0);
    let id = f.add_object(form);
    let mut res = page_resources(f, page);
    let x = own(f, &mut res, "XObject");
    let name = old.clone().unwrap_or_else(|| (1..).map(|n| format!("Words{n}").into_bytes()).find(|n| !x.has(n)).unwrap());
    x.set(name.clone(), id);
    f.get_dictionary_mut(page)?.set("Resources", res);
    if old.is_none() {
        append(f, page, &format!("/{} Do", String::from_utf8_lossy(&name)))?;
    }
    Ok(())
}

/// One word in the layer. `at` holds the direction and the start of the baseline.
fn entry(text: &str, blank: bool, at: [f32; 4], size: f32, wide: f32, sure: u8) -> String {
    let rtl = text.chars().any(|c| matches!(c as u32, 0x590..=0x8FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF));
    // Readers expect the letters in the order in which they stand on the page.
    let shown: String = if rtl { text.chars().rev().collect() } else { text.to_owned() };
    let n = shown.encode_utf16().count() as f32;
    let k = wide / (n * WIDE * size);
    let blank = if !blank { "" } else if rtl { return entry_rtl(&shown, at, size, k, sure) } else { " " };
    write_entry(&format!("{shown}{blank}"), at, size, k, sure)
}
/// The blank after a word that runs to the left stands at its left.
fn entry_rtl(shown: &str, at: [f32; 4], size: f32, k: f32, sure: u8) -> String {
    let back = WIDE * size * k;
    write_entry(&format!(" {shown}"), [at[0], at[1], at[2] - at[0] * back, at[3] - at[1] * back], size, k, sure)
}
fn write_entry(shown: &str, at: [f32; 4], size: f32, k: f32, sure: u8) -> String {
    let [c, s, x, y] = at;
    let m = [k * c, k * s, -s, c, x, y].map(num).join(" ");
    let hex: String = shown.encode_utf16().map(|u| format!("{u:04X}")).collect();
    format!("/Sure{sure} MP /F {} Tf {m} Tm <{hex}> Tj\n", num(size))
}

/// A word as it is written in the layer.
struct Entry {
    text: String,
    blank: bool,
    at: [f32; 4],
    size: f32,
    wide: f32,
    sure: u8,
    /// Its bytes.
    all: std::ops::Range<usize>,
}
impl Entry {
    fn word(&self, geo: &Geo) -> Word {
        let [c, s, x, y] = self.at;
        let low = -LOW * self.size;
        let on = |u: f32, v: f32| geo.view(x + u * c - v * s, y + u * s + v * c);
        let (a, b) = (on(0.0, low), on(self.wide, low));
        Word { text: self.text.clone(), x: a.0, y: a.1, w: self.wide, h: self.size * (LOW + HIGH), angle: (b.1 - a.1).atan2(b.0 - a.0).to_degrees(), sure: self.sure, blank: self.blank }
    }
}
fn entries(s: &[u8]) -> Vec<Entry> {
    let mut out: Vec<Entry> = vec![];
    let (mut start, mut sure, mut size, mut m) = (0, 100, 1.0, None::<Mat>);
    for op in scan(s) {
        match op.name.as_slice() {
            b"MP" => {
                start = op.all.start;
                sure = op.args.first().and_then(|a| std::str::from_utf8(&s[a.clone()]).ok()?.strip_prefix("/Sure")?.parse().ok()).unwrap_or(100);
            }
            b"Tf" => size = floats(s, &op).last().copied().unwrap_or(1.0),
            b"Tm" => m = Mat::try_from(floats(s, &op).as_slice()).ok(),
            b"Tj" | b"TJ" => {
                let (Some(a), Some(mut t)) = (op.args.last(), m.take()) else { continue };
                // Redaction can have taken letters out, and left distances in their place.
                let (mut codes, mut wide, mut lead) = (vec![], 0.0, None);
                for part in crate::cut::parts(&s[a.clone()]) {
                    match part {
                        crate::cut::Part::Number(n) => wide -= n / 1000.0,
                        crate::cut::Part::Text(b) => {
                            if !b.is_empty() {
                                lead.get_or_insert(wide);
                            }
                            codes.extend(b.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])));
                            wide += b.len() as f32 / 2.0 * WIDE;
                        }
                    }
                }
                let Some(lead) = lead else { continue };
                let shown = String::from_utf16_lossy(&codes);
                let (first, last) = (shown.starts_with(' '), shown.ends_with(' '));
                let rtl = shown.chars().any(|c| matches!(c as u32, 0x590..=0x8FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFF));
                let text = shown.trim();
                if text.is_empty() {
                    continue;
                }
                let skip = lead + if first { WIDE } else { 0.0 };
                let k = t[0].hypot(t[1]);
                t = mul([1.0, 0.0, 0.0, 1.0, skip * size, 0.0], t);
                out.push(Entry {
                    text: if rtl { text.chars().rev().collect() } else { text.to_owned() },
                    blank: first || last,
                    at: [t[3], -t[2], t[4], t[5]],
                    size,
                    wide: (wide - skip - if last { WIDE } else { 0.0 }) * size * k,
                    sure,
                    all: start..op.all.end,
                });
            }
            _ => {}
        }
    }
    out
}

/// Finds or makes the font of the invisible words. The code of a letter is its number in Unicode.
pub(crate) fn blank_font(f: &mut Document) -> Result<ObjectId> {
    let is = |o: &Object| o.as_dict().is_ok_and(|x| x.get(b"BaseFont").is_ok_and(|n| n.as_name().is_ok_and(|n| n == FONT.as_bytes())) && x.has(b"ToUnicode"));
    if let Some((id, _)) = f.objects.iter().find(|(_, o)| is(o)) {
        return Ok(*id);
    }
    let mut cmap = String::from("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n");
    // A range must not go beyond codes that begin with the same byte.
    for part in (0u32..256).collect::<Vec<_>>().chunks(100) {
        cmap += &format!("{} beginbfrange\n", part.len());
        part.iter().for_each(|h| cmap += &format!("<{h:02X}00> <{h:02X}FF> <{h:02X}00>\n"));
        cmap += "endbfrange\n";
    }
    cmap += "endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n";
    let mut pack = |dict: Dictionary, data: Vec<u8>| {
        let mut s = Stream::new(dict, data);
        let _ = s.compress();
        f.add_object(s)
    };
    let cmap = pack(Dictionary::new(), cmap.into_bytes());
    let data = blank_face();
    let file = pack(dictionary! { "Length1" => data.len() as i64 }, data);
    let map = pack(Dictionary::new(), [0, 1].repeat(65536));
    let (up, down) = ((HIGH * 1000.0) as i64, -(LOW * 1000.0) as i64);
    let about = f.add_object(dictionary! {
        "Type" => "FontDescriptor", "FontName" => FONT, "Flags" => 4, "FontBBox" => vec![0.into(), down.into(), 500.into(), up.into()],
        "ItalicAngle" => 0, "Ascent" => up, "Descent" => down, "CapHeight" => 700, "StemV" => 80, "FontFile2" => file
    });
    let kid = f.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "CIDFontType2", "BaseFont" => FONT, "FontDescriptor" => about, "DW" => (WIDE * 1000.0) as i64, "CIDToGIDMap" => map,
        "CIDSystemInfo" => dictionary! { "Registry" => Object::string_literal("Adobe"), "Ordering" => Object::string_literal("Identity"), "Supplement" => 0 }
    });
    Ok(f.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type0", "BaseFont" => FONT, "Encoding" => "Identity-H", "DescendantFonts" => vec![kid.into()], "ToUnicode" => cmap }))
}

/// The smallest TrueType font: nothing, and a box half as wide as it is high. The box is never painted, but
/// programs measure it to mark what was found.
fn blank_face() -> Vec<u8> {
    let words = |v: &[i32]| v.iter().flat_map(|n| (*n as i16).to_be_bytes()).collect::<Vec<u8>>();
    let (up, down) = ((HIGH * 1000.0) as i32, -(LOW * 1000.0) as i32);
    let head = words(&[1, 0, 1, 0, 0, 0, 0x5F0F, 0x3CF5, 0, 1000, 0, 0, 0, 0, 0, 0, 0, 0, 0, down, 500, up, 0, 8, 2, 0, 0]);
    let hhea = words(&[1, 0, up, down, 0, 500, 0, 0, 500, 1, 0, 0, 0, 0, 0, 0, 0, 2]);
    let maxp = words(&[1, 0, 2, 4, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0]);
    // One outline of four corners, given as steps from one to the next.
    let glyf = words(&[1, 0, down, 500, up, 3, 0, 0x0101, 0x0101, 0, 0, 500, 0, down, up - down, 0, down - up, 0]);
    // No character leads to a shape: the PDF says itself which shape a code means.
    let cmap = words(&[0, 1, 3, 1, 0, 12, 4, 24, 0, 2, 2, 0, 0, -1, 0, -1, 1, 0]);
    let post = [words(&[3, 0]), vec![0; 28]].concat();
    let tables: [(&[u8; 4], Vec<u8>); 8] = [
        (b"cmap", cmap), (b"glyf", glyf), (b"head", head), (b"hhea", hhea), (b"hmtx", words(&[500, 0, 500, 0])), (b"loca", words(&[0, 0, 18])), (b"maxp", maxp), (b"post", post),
    ];
    let sum = |b: &[u8]| b.chunks(4).fold(0u32, |a, c| a.wrapping_add(c.iter().enumerate().fold(0, |v, (i, b)| v | (*b as u32) << (24 - 8 * i))));
    let mut out = words(&[1, 0, 8, 128, 3, 0]);
    let mut at = 12 + 16 * tables.len();
    for (tag, t) in &tables {
        out.extend(*tag);
        [sum(t), at as u32, t.len() as u32].iter().for_each(|v| out.extend(v.to_be_bytes()));
        at += t.len().next_multiple_of(4);
    }
    let mut place = 0;
    for (tag, t) in &tables {
        if *tag == b"head" {
            place = out.len() + 8;
        }
        out.extend(t);
        out.resize(out.len().next_multiple_of(4), 0);
    }
    let all = 0xB1B0AFBAu32.wrapping_sub(sum(&out));
    out[place..place + 4].copy_from_slice(&all.to_be_bytes());
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many of the letters are in torn words.
    fn torn_share(t: &str) -> f32 {
        let n = |w: &str| w.chars().filter(|c| c.is_alphanumeric()).count() as f32;
        t.split_whitespace().filter(|w| torn(w)).map(n).sum::<f32>() / n(t)
    }
    #[test]
    fn text_upside_down_is_told_from_text() {
        // What the reader of Windows made of the same page, four times upside down.
        for t in [
            "•peuueld peq em ueql peuedo esnoqaem MOU 'quou ell) Inq uO!6eJ u! petxoudw! sunsel Kweueno •ueepun s! 6u!VIÅue J! eAlJ pue eu!u ueeM1eq sn Ileo 10 'qwow JO pue é10Jeq spunod Ked eseeld •speen u! OOIJJO ell) 01 qouen uo wes sem eo!0AL1!",
            "•peuueld peq em ueql peuedo esnoqaem meu eueqm 'quou Inq uO!6eJ Kuerxe u! peA0Jdw! sunseu Kweueno •ueepun s! 6u!VIKue J! pue etou ueemqeq sn Ileo JO 'qwow JO pue eql aojeq spunod Ked eseeld •speen u! OOIJJO ell) 01 uo lues sem eo!0AL1!",
            "•peuueld peq em Lieu) peuedo esnoqaem MOU eueqm 'quou Inq u! pet\\0Jdw! sunse] Kweueno •ueepun s! 6u!MIÅue J! pue eu!u ueemleq sn Ileo JO 'UIUOW JO pue é10Jeq spunod Ked eseeld •speen u! OO!JJO 01 uo wes sem eo!0ALl!",
            "•peuueld peq em uel.l) peuedo esnoqeuem MOU eueqm 'quou Inq uO!6eJ u! pemudw! sunseJ Kpeueno ueepun s! 6uWIKue J! pue eu!u ueempq sn Ileo JO 'qwow JO pue euoJeq spunod Ked eseeld •speen u! OO!JJO 01 L10Jevy uo wes sem eo!0ALl!",
        ] {
            assert!(torn_share(t) > 2.0 * TORN, "{}", torn_share(t));
        }
        for t in [
            "The invoice was sent on 14 March 2026 to the office in Leeds. Please pay 1284.50 pounds before the end of the month!",
            "L'été dernier, nous avons visité un château près de Tours. ¿Dónde está la estación más cercana? (Mañana, a las 7:30.)",
            "Die Straße über den Fluss ist seit gestern für alle Fahrzeuge gesperrt. Příliš žluťoučký kůň úpěl ďábelské ódy.",
            "Сегодня хорошая погода, и мы идём гулять в парк. الطقس جميل اليوم وسوف نذهب إلى الحديقة. כל בני האדם נולדו בני חורין",
            "वर्षा के बाद मौसम बहुत अच्छा है। วันนี้อากาศดีมาก 今日は天気がとても良いので、公園を散歩します。 오늘은 날씨가 아주 좋아서",
        ] {
            assert!(torn_share(t) < TORN, "{} {t}", torn_share(t));
        }
        // Names and numbers may look like it. Then the page is read the other ways up too, and this reading is still worth more.
        let t = "JANE McDONALD, 12B High Street, PowerPoint and Excel for the 1st to 3rd of May: write to sales@example.com or see www.example.com/help";
        assert!((TORN..0.3).contains(&torn_share(t)), "{}", torn_share(t));
    }
    #[test]
    fn the_blank_font_is_sound() {
        let b = blank_face();
        let f = ttf_parser::Face::parse(&b, 0).unwrap();
        assert_eq!((f.units_per_em(), f.number_of_glyphs(), f.ascender(), f.descender()), (1000, 2, 850, -250));
        assert_eq!(f.glyph_hor_advance(ttf_parser::GlyphId(1)), Some(500));
        let b = f.glyph_bounding_box(ttf_parser::GlyphId(1)).unwrap();
        assert_eq!((b.x_min, b.y_min, b.x_max, b.y_max), (0, -250, 500, 850));
    }

    #[test]
    fn lines_that_were_missed_are_found_on_a_page_on_its_side() {
        let en = vec!["en-US".to_owned()];
        if recognise::languages().is_empty() {
            return;
        }
        let _alone = crate::alone();
        let e = crate::Engine::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../vendor").join(format!("{}pdfium{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX))).unwrap();
        let mut d = e.open_bytes(include_bytes!("../../tests-pdf/garden.pdf").to_vec(), None).unwrap();
        let level = d.pixels(0, 2200).unwrap();
        let text = |rows: &[Row]| rows.iter().flatten().map(|q| q.text.clone()).collect::<Vec<_>>().join(" ");
        // Windows reads level text only, and `best_way_up` turns the picture for it.
        for way in 0..if cfg!(windows) { 1 } else { 4 } {
            let p = level.turned(way);
            // Only the title was read, whatever the system would say.
            let mut rows = read_in(&p, &en).unwrap();
            rows.retain(|r| r.iter().any(|q| q.text == "Spring"));
            assert_eq!(rows.len(), 1, "{way}");
            let (turns, rows, _) = complete(&p, 0, rows, &en).unwrap();
            assert_eq!((turns + way) % 4, 0);
            let all = text(&rows);
            for want in ["northern beds", "buckets of compost", "Saturday, 28 March"] {
                assert!(all.contains(want), "{way} {want}: {all}");
            }
        }
    }

    #[test]
    fn what_cannot_be_read_is_counted() {
        if recognise::languages().is_empty() {
            return;
        }
        let empty = || Pixels { w: 1000, h: 1400, px: vec![255; 1000 * 1400 * 4] };
        let mut p = empty();
        // Three lines of dots.
        for (x, y) in [300, 600, 900].into_iter().flat_map(|t| (t..t + 40).flat_map(move |y| (100..800).map(move |x| (x, y)))).filter(|(x, y)| (x / 5 + y / 9) % 2 == 0) {
            p.px[(y * 1000 + x) * 4..][..3].fill(0);
        }
        for way in 0..4 {
            assert_eq!(complete(&p.turned(way), 0, vec![], &["en-US".into()]).unwrap().2, 3, "{way}");
        }
        // An empty frame has the shape of a line, but is nothing to tell of.
        let mut p = empty();
        for (x, y) in (200..900).flat_map(|x| (300..444).map(move |y| (x, y))).filter(|(x, y)| !(205..895).contains(x) || !(305..439).contains(y)) {
            p.px[(y * 1000 + x) * 4..][..3].fill(0);
        }
        assert!(!missed(&p, &[]).is_empty());
        assert_eq!(complete(&p, 0, vec![], &["en-US".into()]).unwrap().2, 0);
        assert_eq!(complete(&empty(), 0, vec![], &["en-US".into()]).unwrap().2, 0);
    }

    #[test]
    fn lines_that_were_missed_are_found() {
        let mut p = Pixels { w: 1000, h: 1400, px: vec![255; 1000 * 1400 * 4] };
        let mut mark = |l: usize, t: usize, r: usize, b: usize| (t..b).flat_map(|y| (l..r).map(move |x| (x, y))).filter(|(x, y)| (x / 5 + y / 9) % 2 == 0).for_each(|(x, y)| p.px[(y * 1000 + x) * 4..][..3].fill(0));
        mark(100, 200, 800, 240); // a line that was read
        mark(100, 260, 500, 300); // a line that was not
        mark(100, 600, 900, 606); // a rule
        mark(100, 700, 800, 1300); // a picture
        let found = missed(&p, &[[100.0, 200.0, 800.0, 240.0]]);
        assert_eq!(found, [[48, 208, 552, 352]]);
        assert!(missed(&p, &[[100.0, 200.0, 800.0, 240.0], [100.0, 260.0, 500.0, 300.0]]).is_empty());
    }

    #[test]
    fn each_line_is_taken_from_the_language_that_fits() {
        let line = |y: f32, text: &str, sure: u8| vec![Piece { text: text.into(), at: [(10.0, y + 10.0), (110.0, y + 10.0), (10.0, y)], sure: Some(sure), blank: false }];
        let latin = vec![line(0.0, "Straße", 100), line(40.0, "7EB", 30)];
        let arabic = vec![line(1.0, "StraBe", 75), line(20.0, "مرحبا", 75), line(40.0, "الطقس", 75)];
        let out = best_lines(vec![(letters_of("de-DE"), latin), (letters_of("ar-SA"), arabic)]);
        assert_eq!(out.iter().map(|r| r[0].text.as_str()).collect::<Vec<_>>(), ["Straße", "مرحبا", "الطقس"]);
    }

    #[test]
    fn a_word_is_written_and_read_the_same() {
        let geo = Geo { l: 10.0, t: 800.0, w: 600.0, h: 780.0, rot: 1 };
        for (text, blank) in [("Straße", true), ("مرحبا", true), ("東京", false)] {
            let q = Word { text: text.into(), x: 100.0, y: 200.0, w: 80.0, h: 14.0, angle: 3.0, sure: 42, blank };
            let (s, c) = q.angle.to_radians().sin_cos();
            let size = q.h / (LOW + HIGH);
            let at = |u: f32, v: f32| geo.page(q.x + u * c + v * s, q.y + u * s - v * c);
            let (o, e) = (at(0.0, LOW * size), at(1.0, LOW * size));
            let s = entry(text, blank, [e.0 - o.0, e.1 - o.1, o.0, o.1], size, q.w, q.sure);
            let r = entries(s.as_bytes())[0].word(&geo);
            assert_eq!((r.text.as_str(), r.blank, r.sure), (text, blank, 42));
            for (a, b) in [(r.x, q.x), (r.y, q.y), (r.w, q.w), (r.h, q.h), (r.angle, q.angle)] {
                assert!((a - b).abs() < 0.05, "{r:?}");
            }
        }
    }
}

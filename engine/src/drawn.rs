//! What comments with a picture of their own have in common: stamps, text boxes, shapes and measurements.
use crate::text::{Para, Restyle};
use crate::{annot_dict, file::*, page_resources, Doc, Engine, Geo, Rect};
use anyhow::{bail, Context, Result};
use lopdf::{dictionary, text_string, Dictionary, Document, Object, ObjectId, Stream};
use std::time::{SystemTime, UNIX_EPOCH};

pub(crate) type Pt = (f32, f32);

pub(crate) fn reals(v: impl IntoIterator<Item = f32>) -> Object {
    Object::Array(v.into_iter().map(|v| Object::Real(v as _)).collect())
}
/// A colour as numbers for a drawing instruction.
pub(crate) fn rgb(c: [u8; 3]) -> String {
    c.map(|v| format!("{:.3}", v as f32 / 255.0)).join(" ")
}
pub(crate) fn color(c: [u8; 3]) -> Object {
    reals(c.map(|v| v as f32 / 255.0))
}
/// Numbers of a dictionary's array. Empty if there is none.
pub(crate) fn floats(d: &Document, x: &Dictionary, key: &str) -> Vec<f32> {
    list(d, x, key).iter().filter_map(|o| d.dereference(o).ok()?.1.as_float().ok()).map(|v| v as f32).collect()
}
pub(crate) fn string(d: &Document, x: &Dictionary, key: &str) -> String {
    get(d, x, key).and_then(|o| lopdf::decode_text_string(o).ok()).unwrap_or_default()
}

/// The time in the way PDF files write it, in UTC.
pub(crate) fn now() -> String {
    stamp(SystemTime::now())
}
/// A time as PDF writes it.
pub(crate) fn stamp(t: SystemTime) -> String {
    let s = t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    // Howard Hinnant's way from days to a date.
    let z = (s / 86400) as i64 + 719468;
    let era = z / 146097;
    let doe = z - era * 146097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let (day, month) = (doy - (153 * mp + 2) / 5 + 1, if mp < 10 { mp + 3 } else { mp - 9 });
    let year = yoe + era * 400 + (month <= 2) as i64;
    format!("D:{year:04}{month:02}{day:02}{:02}{:02}{:02}Z", s / 3600 % 24, s / 60 % 60, s % 60)
}
/// A name for a comment that no other one has.
pub(crate) fn fresh_name() -> String {
    let mut b = [0u8; 12];
    let _ = getrandom::fill(&mut b);
    b.iter().map(|b| format!("{b:02x}")).collect()
}

/// How thick the line of a comment is, which files say in two ways.
pub(crate) fn line_width(f: &Document, x: &Dictionary) -> f32 {
    let new = dict(f, x, "BS").and_then(|b| get(f, b, "W")?.as_float().ok()).map(|w| w as f32);
    new.or_else(|| floats(f, x, "Border").get(2).copied()).unwrap_or(1.0)
}

/// Something that PDFium drew on a page of its own, ready to go into another file.
pub(crate) struct Drawn {
    file: Document,
    /// The part of that page that counts: left, bottom, width and height.
    area: [f32; 4],
}

impl Drawn {
    /// Takes the first page of `d`, cut to an area that is counted from its top left.
    pub fn of(d: &mut Doc, area: Rect) -> Result<Drawn> {
        let tall = d.geo(0)?.size().1;
        Ok(Drawn { file: d.parsed()?, area: [area.x, tall - area.y - area.h, area.w, area.h] })
    }
    pub fn size(&self) -> Pt {
        (self.area[2], self.area[3])
    }
    /// The instructions that show it with its bottom left corner at `to`.
    pub fn show(&self, name: &str, to: Pt) -> String {
        format!("q 1 0 0 1 {:.3} {:.3} cm /{name} Do Q ", to.0 - self.area[0], to.1 - self.area[1])
    }
    /// Adds the drawing to a file as a form, which can be shown like a picture.
    pub fn put(mut self, f: &mut Document) -> Result<ObjectId> {
        let t = &mut self.file;
        t.renumber_objects_with(f.max_id + 1);
        let page = t.page_iter().next().context("The drawing could not be made.")?;
        let [l, b, w, h] = self.area;
        let mut form = Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => reals([l, b, l + w, b + h]), "Resources" => page_resources(t, page) }, t.get_page_content(page));
        let _ = form.compress();
        let id = t.add_object(form);
        f.max_id = f.max_id.max(t.max_id);
        f.objects.append(&mut t.objects);
        Ok(id)
    }
}

/// Where the picture of a comment goes. It stands upright on the page as displayed.
pub(crate) struct Frame {
    pub rect: Rect,
    pub geo: Geo,
}

impl Frame {
    /// A point of the page as displayed, in the picture's own measure, which starts at the bottom left.
    pub fn at(&self, p: Pt) -> Pt {
        (p.0 - self.rect.x, self.rect.h - (p.1 - self.rect.y))
    }
    pub fn path(&self, p: &[Pt], close: bool) -> String {
        let mut s = String::new();
        for (i, &p) in p.iter().enumerate() {
            let (x, y) = self.at(p);
            s += &format!("{x:.2} {y:.2} {} ", if i == 0 { "m" } else { "l" });
        }
        s + if close { "h " } else { "" }
    }
    /// The area in the file.
    pub fn place(&self) -> Object {
        let (l, b, r, t) = self.geo.page_rect(self.rect);
        reals([l, b, r, t])
    }
    /// Turns drawing instructions into the appearance of the comment.
    pub fn picture(&self, f: &mut Document, ops: String, res: Dictionary) -> Object {
        let (o, x, y) = (self.geo.page(0.0, 0.0), self.geo.page(1.0, 0.0), self.geo.page(0.0, -1.0));
        let turn = [x.0 - o.0, x.1 - o.1, y.0 - o.0, y.1 - o.1, 0.0, 0.0].map(f32::round);
        let mut s = Stream::new(
            dictionary! { "Type" => "XObject", "Subtype" => "Form", "FormType" => 1, "BBox" => reals([0.0, 0.0, self.rect.w, self.rect.h]), "Matrix" => reals(turn), "Resources" => res },
            ops.into_bytes(),
        );
        let _ = s.compress();
        dictionary! { "N" => f.add_object(s) }.into()
    }
}

/// The direction in which text runs on the page as displayed, in quarter turns to the right.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) struct Way(pub u8);

impl Way {
    /// A point of an area with such text: `u` goes along the text, `v` from the top of its letters down, both from 0 to 1.
    pub fn at(self, r: &Rect, u: f32, v: f32) -> Pt {
        let (x, y) = match self.0 {
            1 => (1.0 - v, u),
            2 => (1.0 - u, 1.0 - v),
            3 => (v, 1.0 - u),
            _ => (u, v),
        };
        (r.x + r.w * x, r.y + r.h * y)
    }
    /// How long the text is and how tall its letters are.
    pub fn size(self, r: &Rect) -> Pt {
        if self.0 % 2 == 1 { (r.h, r.w) } else { (r.w, r.h) }
    }
}

/// The smallest area around points.
pub(crate) fn around(p: &[Pt]) -> Option<Rect> {
    p.iter().map(|&(x, y)| Rect { x, y, w: 0.0, h: 0.0 }).reduce(Rect::union)
}

/// Adds an annotation to a page, on top of the others.
pub(crate) fn hang(f: &mut Document, page: usize, mut x: Dictionary) -> Result<ObjectId> {
    let p = f.page_iter().nth(page).context("That page is not there.")?;
    x.set("Type", "Annot");
    x.set("P", p);
    let id = f.add_object(x);
    let mut all = list(f, f.get_dictionary(p)?, "Annots");
    all.push(id.into());
    f.get_dictionary_mut(p)?.set("Annots", all);
    Ok(id)
}
/// The number of an annotation as something others can point to.
pub(crate) fn annot_id(f: &mut Document, page: usize, id: usize) -> Result<ObjectId> {
    let p = f.page_iter().nth(page).context("That page is not there.")?;
    let mut all = list(f, f.get_dictionary(p)?, "Annots");
    let at = all.get_mut(id).context("That comment is no longer there.")?;
    if let Ok(r) = at.as_reference() {
        return Ok(r);
    }
    let r = f.add_object(at.clone());
    *at = r.into();
    f.get_dictionary_mut(p)?.set("Annots", all);
    Ok(r)
}

impl Doc {
    /// An empty page in a document of its own, to draw something apart from the one being edited.
    pub(crate) fn blank_sheet(&self, w: f32, h: f32) -> Result<Doc> {
        if !(w.is_finite() && h.is_finite()) || w > 14400.0 || h > 14400.0 {
            bail!("This is too large for a page.");
        }
        Engine { p: self.p, fonts: self.fonts.clone() }.blank(w.max(1.0), h.max(1.0))
    }
    /// Text set in one piece, as large as it needs to be. Lines wrap at `width`.
    pub(crate) fn words(&self, text: &str, width: f32, style: &Restyle) -> Result<Drawn> {
        let mut t = self.blank_sheet(width.min(5000.0), 1000.0)?;
        let (wide, tall) = t.typeset(&[Para { text: text.into(), width, style: style.clone(), ..Para::default() }], 0.0, f32::MAX, false)?;
        // Slanted letters lean out a little.
        Drawn::of(&mut t, Rect { x: 0.0, y: 0.0, w: wide.max(1.0) + 1.0, h: tall })
    }
    /// Which way the text in an area runs. Slanted text counts as level.
    pub(crate) fn way(&mut self, page: usize, r: Rect) -> Result<Way> {
        let wide = |o: Rect| (r.x + r.w).min(o.x + o.w) - r.x.max(o.x);
        let tall = |o: Rect| (r.y + r.h).min(o.y + o.h) - r.y.max(o.y);
        let blocks = self.blocks(page)?;
        let lines = blocks.iter().flat_map(|b| b.lines.iter().map(move |l| (b.angle, l.rect)));
        let best = lines.map(|(a, o)| (a, wide(o).max(0.0) * tall(o).max(0.0))).max_by(|a, b| a.1.total_cmp(&b.1));
        let angle = best.filter(|b| b.1 > 0.0).map_or(0.0, |b| b.0);
        let turns = (angle / 90.0).round();
        Ok(Way(if (angle - turns * 90.0).abs() < 1.0 { turns.rem_euclid(4.0) as u8 } else { 0 }))
    }
    /// Who made a comment, and when. `new` is for one that was not there before.
    pub(crate) fn sign_off(&self, x: &mut Dictionary, new: bool) {
        let t = now();
        if new {
            if !self.author.is_empty() {
                x.set("T", text_string(&self.author));
            }
            x.set("CreationDate", Object::string_literal(t.clone()));
            x.set("NM", Object::string_literal(fresh_name()));
            x.set("F", 4);
        }
        x.set("M", Object::string_literal(t));
    }
    /// A copy of the dictionary of an annotation, and the file it is in.
    pub(crate) fn annot_copy(&self, page: usize, id: usize) -> Result<(Document, Dictionary)> {
        let mut f = Document::load_mem(&self.bytes()?).context("This file is damaged.")?;
        let x = annot_dict(&mut f, page, id)?.clone();
        Ok((f, x))
    }
}

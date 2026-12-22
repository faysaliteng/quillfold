//! Paragraphs that are copied and pasted, also into another document. They bring their fonts along.
use super::*;
use crate::append::load;
use crate::file;
use anyhow::Context;
use lopdf::{Object, ObjectId};
use std::hash::{BuildHasher, Hash, Hasher};

/// A document of one page, on which these paragraphs are.
pub(crate) struct Sample {
    pdf: Vec<u8>,
    ids: Vec<usize>,
    rect: Rect,
}

/// A number for what an object says, with everything that it refers to.
fn sum_of(d: &lopdf::Document, o: &Object, seen: &mut Vec<ObjectId>, h: &mut impl Hasher) {
    match o {
        Object::Reference(r) => match seen.iter().position(|s| s == r) {
            Some(i) => i.hash(h),
            None => {
                seen.push(*r);
                if let Ok(o) = d.get_object(*r) {
                    sum_of(d, o, seen, h);
                }
            }
        },
        Object::Array(a) => {
            a.len().hash(h);
            a.iter().for_each(|o| sum_of(d, o, seen, h));
        }
        Object::Dictionary(x) => {
            let mut all: Vec<_> = x.iter().collect();
            all.sort_by_key(|e| e.0);
            for (k, v) in all {
                k.hash(h);
                sum_of(d, v, seen, h);
            }
        }
        Object::Stream(s) => {
            s.content.hash(h);
            sum_of(d, &Object::Dictionary(s.dict.clone()), seen, h);
        }
        o => format!("{o:?}").hash(h),
    }
}
/// Fonts of a new page that the document already has are not taken a second time.
fn share_fonts(d: &mut lopdf::Document, page: ObjectId, old: u32) -> Result<()> {
    let sum = |id: ObjectId| {
        let mut h = std::hash::DefaultHasher::new();
        sum_of(d, &Object::Reference(id), &mut vec![], &mut h);
        h.finish()
    };
    let name = |id: ObjectId| d.get_dictionary(id).ok().filter(|x| x.has_type(b"Font"))?.get(b"BaseFont").ok()?.as_name().ok();
    let mut res = crate::objects::page_resources(d, page);
    let mut fonts = file::dict(d, &res, "Font").cloned().unwrap_or_default();
    let mut same = vec![];
    for (k, v) in fonts.iter() {
        let Ok(id) = v.as_reference() else { continue };
        let Some(n) = name(id) else { continue };
        let own = sum(id);
        if let Some(o) = d.objects.keys().find(|o| o.0 <= old && name(**o) == Some(n) && sum(**o) == own) {
            same.push((k.clone(), *o));
        }
    }
    same.into_iter().for_each(|(k, o)| fonts.set(k, o));
    res.set("Font", fonts);
    d.get_dictionary_mut(page)?.set("Resources", res);
    Ok(())
}

impl Doc {
    /// Copies paragraphs of a page.
    pub(crate) fn sample(&mut self, page: usize, ids: &[usize]) -> Result<Sample> {
        let geo = self.geo(page)?;
        let t = self.page_text(page)?;
        let mut rect: Option<Rect> = None;
        for &i in ids {
            let b = t.merged(&[i])?;
            if !b.editable(&t.objs) {
                bail!("This text is drawn in a way that cannot be copied.");
            }
            let r = b.view(i, &t.objs, &geo).rect;
            rect = Some(rect.map_or(r, |a| a.union(r)));
        }
        let mut d = load(&self.extract(&[page])?, "")?;
        let c = d.catalog_mut()?;
        for k in ["AcroForm", "OCProperties", "Outlines", "Names", "Dests", "StructTreeRoot", "MarkInfo", "Metadata"] {
            c.remove(k.as_bytes());
        }
        let p = d.page_iter().next().context("That page is not there.")?;
        let p = d.get_dictionary_mut(p)?;
        for k in ["Annots", "PieceInfo", "Thumb", "B", "AA"] {
            p.remove(k.as_bytes());
        }
        d.prune_objects();
        let mut pdf = vec![];
        d.save_to(&mut pdf)?;
        Ok(Sample { pdf, ids: ids.to_vec(), rect: rect.context("Nothing was chosen.")? })
    }
    /// Puts the page with copied paragraphs at the end of the document for a while.
    pub(crate) fn borrow(&mut self, s: &Sample) -> Result<()> {
        let n = self.page_count();
        let o = load(&s.pdf, "")?;
        self.surgery(|d| {
            let old = d.max_id;
            let (mut pages, new) = crate::pages::take_in(d, n, o, 1)?;
            share_fonts(d, new[0], old)?;
            pages.extend(new);
            file::set_pages(d, &pages)
        })
    }
    pub(crate) fn give_back(&mut self) -> Result<()> {
        let n = self.page_count();
        self.surgery(|d| {
            let pages = file::flat_pages(d, n)?;
            file::set_pages(d, &pages[..n - 1])
        })
    }
    /// Writes the borrowed paragraphs on a page, moved by `dx` and `dy`. Returns where they are.
    pub(crate) fn write_sample(&mut self, page: usize, s: &Sample, dx: f32, dy: f32) -> Result<Rect> {
        let last = self.page_count() - 1;
        // They are boxes of their own, but those that belonged together still do.
        let mut boxes: HashMap<u64, u32> = HashMap::new();
        let fresh = || std::hash::RandomState::new().build_hasher().finish() as u32 >> 1;
        let mut area = Rect { x: s.rect.x + dx, y: s.rect.y + dy, ..s.rect };
        for &id in &s.ids {
            let sheet = self.sheet(last, &[id], &[])?;
            let at = (sheet.origin.0 + dx, sheet.origin.1 + dy);
            let note = |t: &str, boxes: &mut HashMap<u64, u32>| -> Option<String> {
                let mut v: serde_json::Value = serde_json::from_str(t).ok()?;
                let x = v.as_object_mut()?;
                let b = x.get("b")?.as_u64()?;
                let new = *boxes.entry(b).or_insert_with(fresh);
                x.insert("b".into(), new.into());
                // It does not run on into the boxes of the original.
                ["c", "j", "g", "u"].iter().for_each(|k| drop(x.remove(*k)));
                Some(v.to_string())
            };
            // Close to the original, only a number of its own keeps other text from becoming one paragraph with it.
            let own = fresh();
            let lines = sheet.lines.iter().enumerate().map(|(i, l)| NewLine {
                x: l.x,
                y: l.y,
                rtl: Some(l.rtl),
                note: l.note.as_deref().and_then(|t| note(t, &mut boxes)).or_else(|| Some(format!("{{\"b\":{own},\"i\":{i}}}"))),
                pieces: l.runs.iter().map(|r| Piece { text: r.text.clone(), at: Some(r.at), ..Piece::default() }).collect(),
                mark: l.mark.iter().map(|r| {
                    let basic = Restyle { size: Some(r.size), color: Some([r.color[0] as u8, r.color[1] as u8, r.color[2] as u8]), ..Restyle::default() };
                    Piece { text: r.text.clone(), like: Some((i, 0)), style: Dress { basic, ..Dress::default() }, ..Piece::default() }
                }).collect(),
                mark_x: l.mark.first().map_or(0.0, |r| r.x),
                ..NewLine::default()
            }).collect();
            let new = Lines { origin: Some(at), lines, turn: sheet.angle, about: Some(at), shift: (0.0, 0.0) };
            area = area.union(self.write_lines(page, &[], &new, &[(last, vec![id])])?);
        }
        Ok(area)
    }
}

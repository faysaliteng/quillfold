//! Cross references: the links that lead to a place in the same document, with the words they stand on and lead to.
use crate::{Doc, Place, Rect, Target};
use anyhow::Result;
use serde::Serialize;

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct CrossRef {
    /// The number of the link on its page.
    pub id: usize,
    pub rect: Rect,
    /// The words that it covers. Empty over a picture.
    pub text: String,
    pub to: Place,
    /// The first words at the place it leads to.
    pub toward: String,
}

/// So many letters of a text are enough to tell it from others.
const SHOWN: usize = 120;
fn short(t: &str) -> String {
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.chars().count() > SHOWN { t.chars().take(SHOWN).collect::<String>().trim_end().to_owned() + "…" } else { t }
}

impl Doc {
    pub fn cross_refs(&mut self, page: usize) -> Result<Vec<CrossRef>> {
        let mut out = vec![];
        for l in self.links(page)? {
            let Target::Page(to) = l.to else { continue };
            let to = self.link_place(page, l.id)?.unwrap_or(to);
            let text = l.parts.iter().map(|r| self.words_under(page, *r)).collect::<Result<Vec<_>>>()?.join(" ");
            let toward = self.words_from(to)?;
            out.push(CrossRef { id: l.id, rect: l.rect, text: short(&text), to, toward });
        }
        Ok(out)
    }
    /// The letters inside an area.
    fn words_under(&mut self, page: usize, r: Rect) -> Result<String> {
        let (l, b, right, t) = self.geo(page)?.page_rect(r);
        let h = self.raw.page(page)?;
        let p = self.p;
        unsafe {
            let tp = p.FPDFText_LoadPage(h);
            if tp.is_null() {
                return Ok(String::new());
            }
            let read = |to: *mut u16, n: i32| p.FPDFText_GetBoundedText(tp, l as _, t as _, right as _, b as _, to, n);
            let mut buf = vec![0u16; read(std::ptr::null_mut(), 0).max(0) as usize];
            read(buf.as_mut_ptr(), buf.len() as i32);
            p.FPDFText_ClosePage(tp);
            Ok(String::from_utf16_lossy(&buf).replace('\0', ""))
        }
    }
    /// The first line at a place or below it. For a whole page it is the one that is read first, also where the text runs
    /// down or up the page.
    fn words_from(&mut self, to: Place) -> Result<String> {
        let blocks = self.blocks(to.page)?;
        let lines = || blocks.iter().flat_map(|b| b.lines.iter().map(move |l| (b.angle, l))).filter(|(_, l)| !l.text.trim().is_empty());
        // A link to a page as a whole is kept as its upper edge.
        let top = to.y.filter(|y| *y > 1.0);
        let most = |a: f32| lines().filter(|(b, _)| (b - a).abs() < 1.0).count();
        let way = if top.is_some() { 0.0 } else { lines().map(|(a, _)| a).max_by_key(|a| most(*a)).unwrap_or(0.0).to_radians() };
        let along = |r: &Rect| (r.y + r.h / 2.0) * way.cos() - (r.x + r.w / 2.0) * way.sin();
        let first = lines().map(|(_, l)| l).filter(|l| top.is_none_or(|y| l.rect.y + l.rect.h / 2.0 > y - 2.0)).min_by(|a, b| along(&a.rect).total_cmp(&along(&b.rect)).then(a.rect.x.total_cmp(&b.rect.x)));
        Ok(first.map(|l| short(&l.text)).unwrap_or_default())
    }
}

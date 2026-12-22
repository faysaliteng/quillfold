//! How a file wants to be printed. Print windows begin with these settings; whoever prints can change them.
use crate::{file::*, Doc};
use anyhow::{bail, Result};
use lopdf::{Dictionary, Document, Object, ObjectId};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(default)]
pub struct PrintWish {
    /// In actual size, not fitted to the paper.
    pub actual: bool,
    /// Empty for no wish, one, book or pad.
    pub sides: String,
    /// 0 for no wish.
    pub copies: u32,
    /// Counted from 0, in rising order. Empty for no wish.
    pub pages: Vec<usize>,
}
const SIDES: [(&str, &str); 3] = [("one", "Simplex"), ("book", "DuplexFlipLongEdge"), ("pad", "DuplexFlipShortEdge")];
const MOST: u32 = 999;

pub(crate) fn read(f: &Document, look: &Dictionary, n: usize) -> PrintWish {
    let said = name(f, look, "Duplex");
    PrintWish {
        actual: name(f, look, "PrintScaling") == "None",
        sides: SIDES.iter().find(|s| s.1 == said).map(|s| s.0.to_owned()).unwrap_or_default(),
        copies: get(f, look, "NumCopies").and_then(|c| c.as_i64().ok()).map_or(0, |c| c.clamp(0, MOST as i64) as u32),
        pages: ranges(f, look, n),
    }
}
/// The file has pairs of a first and a last page, counted from 1.
fn ranges(f: &Document, look: &Dictionary, n: usize) -> Vec<usize> {
    let all: Vec<i64> = list(f, look, "PrintPageRange").iter().filter_map(|o| f.dereference(o).ok()?.1.as_i64().ok()).collect();
    let mut on = vec![false; n];
    // A damaged file may name the same pages many times over.
    for p in all.chunks_exact(2).take(1000) {
        let (a, b) = (p[0].max(1), p[1].min(n as i64));
        if a <= b {
            on[a as usize - 1..b as usize].fill(true);
        }
    }
    (0..n).filter(|i| on[*i]).collect()
}
fn set_ranges(look: &mut Dictionary, pages: &[usize]) {
    let mut pairs: Vec<(usize, usize)> = vec![];
    for &p in pages {
        match pairs.last_mut() {
            Some(l) if l.1 + 1 == p => l.1 = p,
            _ => pairs.push((p, p)),
        }
    }
    if pairs.is_empty() {
        look.remove(b"PrintPageRange");
    } else {
        look.set("PrintPageRange", pairs.into_iter().flat_map(|(a, b)| [Object::Integer(a as i64 + 1), Object::Integer(b as i64 + 1)]).collect::<Vec<_>>());
    }
}
pub(crate) fn check(p: &PrintWish, n: usize) -> Result<()> {
    if p.copies > MOST {
        bail!("A file can ask for {MOST} copies at most.");
    }
    if !p.sides.is_empty() && !SIDES.iter().any(|s| s.0 == p.sides) {
        bail!("“{}” is no way to print on both sides.", p.sides);
    }
    if p.pages.iter().any(|i| *i >= n) || !p.pages.windows(2).all(|w| w[0] < w[1]) {
        bail!("These pages are not all in the document.");
    }
    Ok(())
}
/// Writes only what is different, so that a word this app does not know stays.
pub(crate) fn write(look: &mut Dictionary, old: &PrintWish, p: &PrintWish) {
    let mut put = |k: &str, v: Option<Object>| match v {
        Some(v) => look.set(k, v),
        None => drop(look.remove(k.as_bytes())),
    };
    if p.actual != old.actual {
        put("PrintScaling", p.actual.then(|| "None".into()));
    }
    if p.sides != old.sides {
        put("Duplex", SIDES.iter().find(|s| s.0 == p.sides).map(|s| s.1.into()));
    }
    if p.copies != old.copies {
        put("NumCopies", (p.copies > 0).then(|| (p.copies as i64).into()));
    }
    if p.pages != old.pages {
        set_ranges(look, &p.pages);
    }
}
/// The wish is for certain pages, wherever they are now.
pub(crate) fn follow(f: &mut Document, before: &[ObjectId], now: &[ObjectId]) -> Result<()> {
    if before == now {
        return Ok(());
    }
    let Some(mut look) = dict(f, f.catalog()?, "ViewerPreferences").cloned() else { return Ok(()) };
    let had = ranges(f, &look, before.len());
    if had.is_empty() {
        return Ok(());
    }
    let wanted: std::collections::HashSet<ObjectId> = had.iter().map(|i| before[*i]).collect();
    set_ranges(&mut look, &(0..now.len()).filter(|i| wanted.contains(&now[*i])).collect::<Vec<_>>());
    f.catalog_mut()?.set("ViewerPreferences", look);
    Ok(())
}

impl Doc {
    /// Which pages the file asks to be printed. None if it does not say.
    pub(crate) fn asked(&self) -> Result<Option<Vec<bool>>> {
        if unsafe { self.p.FPDF_VIEWERREF_GetPrintPageRange(self.raw.doc) }.is_null() {
            return Ok(None);
        }
        let f = self.parsed()?;
        let mut on = vec![false; self.page_count()];
        if let Some(look) = dict(&f, f.catalog()?, "ViewerPreferences") {
            ranges(&f, look, on.len()).into_iter().for_each(|i| on[i] = true);
        }
        Ok(Some(on))
    }
    /// The same for the pages in their new places.
    pub(crate) fn put_asked(&mut self, on: Option<Vec<bool>>) -> Result<()> {
        let Some(on) = on else { return Ok(()) };
        self.surgery(|f| {
            let mut look = dict(f, f.catalog()?, "ViewerPreferences").cloned().unwrap_or_default();
            set_ranges(&mut look, &(0..on.len()).filter(|i| on[*i]).collect::<Vec<_>>());
            f.catalog_mut()?.set("ViewerPreferences", look);
            Ok(())
        })
    }
    /// The second value says whether the pages follow each other from right to left.
    pub fn print_wish(&mut self) -> Result<(PrintWish, bool)> {
        let f = self.parsed()?;
        let look = dict(&f, f.catalog()?, "ViewerPreferences").cloned().unwrap_or_default();
        Ok((read(&f, &look, self.page_count()), name(&f, &look, "Direction") == "R2L"))
    }
}

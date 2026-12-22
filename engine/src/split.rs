//! Cutting a document into several files.
use crate::{file::*, Doc};
use anyhow::{bail, Result};
use lopdf::{decode_text_string, Document, Object};
use serde::Serialize;

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Chapter {
    pub title: String,
    pub page: usize,
}

/// Writes the objects packed together, which makes most files a good deal smaller. None if it does not.
pub(crate) fn pack(pdf: &[u8]) -> Option<Vec<u8>> {
    let mut d = Document::load_mem(pdf).ok()?;
    // Leaves out what only older versions of the file needed.
    d.prune_objects();
    let mut out = vec![];
    d.save_with_options(&mut out, lopdf::SaveOptions::builder().use_object_streams(true).use_xref_streams(true).compression_level(9).build()).ok()?;
    let pages = Document::load_mem(&out).ok()?.get_pages().len();
    (out.len() < pdf.len() && pages == d.get_pages().len()).then_some(out)
}

impl Doc {
    /// The bookmarks at the top level, in the order of their pages.
    pub fn chapters(&mut self) -> Result<Vec<Chapter>> {
        let mut f = self.parsed()?;
        let pages = flat_pages(&mut f, self.page_count())?;
        let names = named_places(&f);
        let Some(root) = dict(&f, f.catalog()?, "Outlines") else { return Ok(vec![]) };
        let mut out: Vec<Chapter> = vec![];
        for id in marks_under(&f, root) {
            let x = f.get_dictionary(id)?;
            let to = place(&f, x, &names).and_then(|p| match p.as_array().ok()?.first()? {
                Object::Reference(r) => pages.iter().position(|p| p == r),
                n => usize::try_from(n.as_i64().ok()?).ok().filter(|n| *n < pages.len()),
            });
            if let Some(page) = to {
                let title = get(&f, x, "Title").and_then(|t| decode_text_string(t).ok()).unwrap_or_default();
                out.push(Chapter { title: title.trim().into(), page });
            }
        }
        out.sort_by_key(|c| c.page);
        Ok(out)
    }
    /// A file with only these pages, as small as it gets without losing anything, and with the same protection.
    pub fn piece(&mut self, pages: &[usize]) -> Result<Vec<u8>> {
        let b = self.extract(pages)?;
        match &self.lock {
            Some(l) => l.close(&b),
            None => Ok(pack(&b).unwrap_or(b)),
        }
    }
    /// How many pages from `from` on fit into a file of `limit` bytes. At least one, even if that is too large.
    pub fn piece_that_fits(&mut self, from: usize, limit: usize) -> Result<usize> {
        let left = self.page_count().saturating_sub(from);
        if left == 0 {
            bail!("Those pages are not in this document.");
        }
        let mut fits = |n: usize| -> Result<bool> { Ok(self.piece(&(from..from + n).collect::<Vec<_>>())?.len() <= limit) };
        // Doubles the number as long as it fits, then halves the gap.
        let (mut good, mut bad) = (1, left + 1);
        while good * 2 <= left {
            if !fits(good * 2)? {
                bad = good * 2;
                break;
            }
            good *= 2;
        }
        while bad - good > 1 {
            let mid = (good + bad) / 2;
            if fits(mid)? { good = mid } else { bad = mid }
        }
        Ok(good)
    }
}

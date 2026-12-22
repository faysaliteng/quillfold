//! Moving pages around in larger ways: another order, copies, and pages of another file.
use crate::{file::*, pages::take_in, shrink::merge_doubles, lock, Doc};
use anyhow::{bail, Result};
use lopdf::{Document, Object, ObjectId};
use std::collections::HashMap;

impl Doc {
    /// Puts all pages in this order. Every page has to be named once.
    pub fn order_pages(&mut self, order: &[usize]) -> Result<()> {
        let n = self.page_count();
        let mut sorted = order.to_vec();
        sorted.sort();
        if !sorted.iter().copied().eq(0..n) {
            bail!("The new order does not name every page once.");
        }
        if order.is_sorted() {
            return Ok(());
        }
        self.change("Reorder pages", lock::ASSEMBLE, |d| {
            d.surgery(|f| {
                let all = flat_pages(f, n)?;
                set_pages(f, &order.iter().map(|&i| all[i]).collect::<Vec<_>>())
            })
        })
    }
    /// Puts copies of these pages in front of page `at`. They share their pictures and fonts with the originals.
    pub fn duplicate_pages(&mut self, pages: &[usize], at: usize) -> Result<usize> {
        let mut o = Document::load_mem(&self.extract(pages)?)?;
        // The bookmarks go to the original pages.
        o.catalog_mut()?.remove(b"Outlines");
        let (n, more) = (self.page_count(), o.get_pages().len());
        let at = at.min(n);
        self.change("Duplicate pages", lock::ASSEMBLE, |d| {
            d.surgery(|f| {
                let (mut all, new) = take_in(f, n, o, more)?;
                all.splice(at..at, new);
                set_pages(f, &all)?;
                merge_doubles(f);
                Ok(more)
            })
        })
    }
    /// Exchanges pages for as many pages of another document, from its page `from` on.
    /// Links and bookmarks go to the new pages.
    pub fn replace_pages(&mut self, pages: &[usize], other: &mut Doc, from: usize) -> Result<()> {
        self.check(pages)?;
        let mut pages = pages.to_vec();
        pages.sort();
        pages.dedup();
        let take: Vec<usize> = (from..from + pages.len()).collect();
        if take.iter().any(|&p| p >= other.page_count()) {
            bail!("The other file has only {} pages, so there are not enough from page {} on.", other.page_count(), from + 1);
        }
        let mut o = Document::load_mem(&other.extract(&take)?)?;
        o.catalog_mut()?.remove(b"Outlines");
        let n = self.page_count();
        self.change("Replace pages", lock::MODIFY, |d| {
            d.surgery(|f| {
                let (all, new) = take_in(f, n, o, take.len())?;
                let old: Vec<ObjectId> = pages.iter().map(|&p| all[p]).collect();
                // What belongs to the old pages goes with them.
                let mut gone = Ids::new();
                for &p in &old {
                    drop_annots(f, p, &|_| true, &mut gone)?;
                }
                prune_fields(f, &mut gone)?;
                gone.extend(&old);
                prune_struct(f, &mut gone, &Marks::new(), &HashMap::new())?;
                gone.retain(|g| !old.contains(g));
                purge(f, &gone);
                // The new page takes the place of the old object, so that everything that led there still does.
                let mut to = HashMap::new();
                for (&a, &b) in old.iter().zip(&new) {
                    if let Some(p) = f.objects.remove(&b) {
                        f.objects.insert(a, p);
                        to.insert(b, a);
                    }
                }
                f.objects.values_mut().for_each(|o| redirect(o, &to));
                set_pages(f, &all)
            })
        })
    }
    /// Takes pages from this document and another one in turn, as for the fronts and backs of scanned sheets.
    /// `backwards`: the pages of the other one are in the opposite order. What is left over goes to the end.
    pub fn interleave(&mut self, other: &Doc, backwards: bool) -> Result<usize> {
        let (n, more) = (self.page_count(), other.page_count());
        let o = other.parsed()?;
        self.change("Interleave pages", lock::ASSEMBLE, |d| {
            d.surgery(|f| {
                let (mine, mut new) = take_in(f, n, o, more)?;
                if backwards {
                    new.reverse();
                }
                let all: Vec<ObjectId> = (0..n.max(more)).flat_map(|i| [mine.get(i), new.get(i)]).flatten().copied().collect();
                set_pages(f, &all)?;
                Ok(more)
            })
        })
    }
}
fn redirect(o: &mut Object, to: &HashMap<ObjectId, ObjectId>) {
    match o {
        Object::Reference(r) => *r = *to.get(r).unwrap_or(r),
        Object::Array(a) => a.iter_mut().for_each(|o| redirect(o, to)),
        Object::Dictionary(x) => x.iter_mut().for_each(|(_, o)| redirect(o, to)),
        Object::Stream(s) => s.dict.iter_mut().for_each(|(_, o)| redirect(o, to)),
        _ => {}
    }
}

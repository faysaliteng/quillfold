//! Articles: boxes on one or several pages that are read one after the other, whatever else is around them.
use crate::{drawn::*, file::*, lock, Doc, Geo, Rect};
use anyhow::{bail, Context, Result};
use lopdf::{dictionary, text_string, Document, Object, ObjectId};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(default)]
pub struct ArticleWords {
    pub title: String,
    pub subject: String,
    pub author: String,
    pub keywords: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy)]
pub struct ArticleBox {
    pub page: usize,
    pub rect: Rect,
}

#[derive(Serialize, Debug, Clone)]
pub struct Article {
    /// Its place in the list of the file.
    pub id: usize,
    #[serde(flatten)]
    pub words: ArticleWords,
    pub boxes: Vec<ArticleBox>,
}

/// Smallest side of a box, in points.
const LEAST: f32 = 4.0;

struct Bead {
    id: ObjectId,
    page: usize,
    /// Left, bottom, right and top in the file.
    area: [f32; 4],
}

/// The boxes of an article in the order of reading. Those whose page is gone are left out.
fn beads(f: &Document, thread: ObjectId, pages: &[ObjectId]) -> Vec<Bead> {
    let (mut out, mut seen) = (vec![], Ids::new());
    let link = |id: ObjectId, key: &str| f.get_dictionary(id).ok()?.get(key.as_bytes()).ok()?.as_reference().ok();
    let mut next = link(thread, "F");
    while let Some(id) = next.filter(|id| seen.insert(*id)) {
        let on = link(id, "P").or_else(|| pages.iter().copied().find(|p| f.get_dictionary(*p).is_ok_and(|p| refs(f, p, "B").contains(&id))));
        if let (Some(page), Ok(x)) = (on.and_then(|p| pages.iter().position(|q| *q == p)), f.get_dictionary(id)) {
            if let [a, b, c, d] = floats(f, x, "R")[..] {
                out.push(Bead { id, page, area: [a.min(c), b.min(d), a.max(c), b.max(d)] });
            }
        }
        next = link(id, "N");
    }
    out
}
fn threads(f: &Document) -> Vec<ObjectId> {
    f.catalog().map(|c| refs(f, c, "Threads")).unwrap_or_default()
}
fn set_threads(f: &mut Document, all: &[ObjectId]) -> Result<()> {
    let c = f.catalog_mut()?;
    if all.is_empty() { drop(c.remove(b"Threads")) } else { c.set("Threads", all.iter().map(|&t| t.into()).collect::<Vec<Object>>()) }
    Ok(())
}
/// Ties the boxes of an article together in this order. Without any, the article is gone.
fn tie(f: &mut Document, thread: ObjectId, all: &[Bead], pages: &[ObjectId]) -> Result<()> {
    let mine = |f: &Document, o: &Object| o.as_reference().is_ok_and(|r| f.get_dictionary(r).is_ok_and(|b| b.get(b"T").and_then(Object::as_reference).is_ok_and(|t| t == thread)));
    for b in all {
        f.get_dictionary_mut(b.id)?.set("T", thread);
    }
    for (i, &p) in pages.iter().enumerate() {
        let had = list(f, f.get_dictionary(p)?, "B");
        let mut new: Vec<Object> = had.iter().filter(|o| !mine(f, o) && o.as_reference().is_ok_and(|r| f.objects.contains_key(&r))).cloned().collect();
        new.extend(all.iter().filter(|b| b.page == i).map(|b| Object::from(b.id)));
        if new != had {
            let p = f.get_dictionary_mut(p)?;
            if new.is_empty() { drop(p.remove(b"B")) } else { p.set("B", new) }
        }
    }
    let n = all.len();
    for (i, b) in all.iter().enumerate() {
        let x = f.get_dictionary_mut(b.id)?;
        x.set("Type", "Bead");
        x.set("N", all[(i + 1) % n].id);
        x.set("V", all[(i + n - 1) % n].id);
        x.set("P", pages[b.page]);
        x.set("R", reals(b.area));
    }
    match all.first() {
        Some(b) => f.get_dictionary_mut(thread)?.set("F", b.id),
        None => {
            let left: Vec<ObjectId> = threads(f).into_iter().filter(|t| *t != thread).collect();
            set_threads(f, &left)?;
        }
    }
    Ok(())
}
/// Ties all articles again after pages were taken away.
pub(crate) fn mend(f: &mut Document) -> Result<()> {
    let pages: Vec<ObjectId> = f.page_iter().collect();
    for t in threads(f) {
        let all = beads(f, t, &pages);
        tie(f, t, &all, &pages)?;
    }
    Ok(())
}
fn put_words(f: &mut Document, thread: ObjectId, w: &ArticleWords) -> Result<()> {
    let mut x = dict(f, f.get_dictionary(thread)?, "I").cloned().unwrap_or_default();
    for (k, v) in [("Title", &w.title), ("Subject", &w.subject), ("Author", &w.author), ("Keywords", &w.keywords)] {
        if v.trim().is_empty() { drop(x.remove(k.as_bytes())) } else { x.set(k, text_string(v.trim())) }
    }
    let t = f.get_dictionary_mut(thread)?;
    if x.is_empty() { drop(t.remove(b"I")) } else { t.set("I", x) }
    Ok(())
}
/// The part of a box that is on the page.
fn area(geo: &Geo, r: Rect) -> Result<[f32; 4]> {
    let (w, h) = geo.size();
    let (x, y) = (r.x.max(0.0), r.y.max(0.0));
    let on = Rect { x, y, w: (r.x + r.w).min(w) - x, h: (r.y + r.h).min(h) - y };
    if !(on.w >= LEAST && on.h >= LEAST) || ![r.x, r.y, r.w, r.h].iter().all(|v| v.is_finite()) {
        bail!("This box is too small, or not on the page.");
    }
    let (l, b, r, t) = geo.page_rect(on);
    Ok([l, b, r, t])
}

impl Doc {
    pub fn articles(&mut self) -> Result<Vec<Article>> {
        let f = Document::load_mem(&self.bytes()?).context("The articles of this file could not be read.")?;
        let pages: Vec<ObjectId> = f.page_iter().collect();
        let mut out = vec![];
        for (id, t) in threads(&f).into_iter().enumerate() {
            let boxes = beads(&f, t, &pages).iter().map(|b| Ok(ArticleBox { page: b.page, rect: self.geo(b.page)?.view_rect(b.area[0], b.area[1], b.area[2], b.area[3]) })).collect::<Result<Vec<_>>>()?;
            if boxes.is_empty() {
                continue;
            }
            let info = f.get_dictionary(t).ok().and_then(|x| dict(&f, x, "I")).cloned().unwrap_or_default();
            let say = |k| string(&f, &info, k);
            out.push(Article { id, words: ArticleWords { title: say("Title"), subject: say("Subject"), author: say("Author"), keywords: say("Keywords") }, boxes });
        }
        Ok(out)
    }
    /// Starts an article with one box. Returns its place in the list.
    pub fn add_article(&mut self, first: ArticleBox, words: &ArticleWords) -> Result<usize> {
        self.change("Add article", lock::MODIFY, |d| {
            let area = area(&d.geo(first.page)?, first.rect)?;
            d.surgery(|f| {
                let pages: Vec<ObjectId> = f.page_iter().collect();
                let t = f.add_object(dictionary! { "Type" => "Thread" });
                put_words(f, t, words)?;
                let id = f.add_object(dictionary! {});
                let mut all = threads(f);
                all.push(t);
                set_threads(f, &all)?;
                tie(f, t, &[Bead { id, page: first.page, area }], &pages)?;
                Ok(all.len() - 1)
            })
        })
    }
    pub fn set_article(&mut self, id: usize, words: &ArticleWords) -> Result<()> {
        self.change("Change article", lock::MODIFY, |d| {
            d.surgery(|f| {
                let t = *threads(f).get(id).context("That article is no longer there.")?;
                put_words(f, t, words)
            })
        })
    }
    pub fn delete_article(&mut self, id: usize) -> Result<()> {
        self.with_article("Remove article", id, |_, all| {
            all.clear();
            Ok(())
        })
    }
    /// Adds a box, to be read as number `at` of the article, counted from 0.
    pub fn add_article_box(&mut self, id: usize, at: usize, new: ArticleBox) -> Result<()> {
        let area = area(&self.geo(new.page)?, new.rect)?;
        self.with_article("Add article box", id, |f, all| {
            let id = f.add_object(dictionary! {});
            all.insert(at.min(all.len()), Bead { id, page: new.page, area });
            Ok(())
        })
    }
    pub fn move_article_box(&mut self, id: usize, n: usize, to: ArticleBox) -> Result<()> {
        let area = area(&self.geo(to.page)?, to.rect)?;
        self.with_article("Move article box", id, |_, all| {
            let b = all.get_mut(n).context("That box is no longer there.")?;
            (b.page, b.area) = (to.page, area);
            Ok(())
        })
    }
    /// Has a box read earlier or later.
    pub fn order_article_box(&mut self, id: usize, n: usize, to: usize) -> Result<()> {
        self.with_article("Order article boxes", id, |_, all| {
            if n >= all.len() || to >= all.len() {
                bail!("That box is no longer there.");
            }
            let b = all.remove(n);
            all.insert(to, b);
            Ok(())
        })
    }
    /// Removes a box. The article goes with its last one.
    pub fn delete_article_box(&mut self, id: usize, n: usize) -> Result<()> {
        self.with_article("Remove article box", id, |_, all| {
            if n >= all.len() {
                bail!("That box is no longer there.");
            }
            all.remove(n);
            Ok(())
        })
    }
    fn with_article(&mut self, label: &str, id: usize, f: impl FnOnce(&mut Document, &mut Vec<Bead>) -> Result<()>) -> Result<()> {
        self.change(label, lock::MODIFY, |d| {
            d.surgery(|g| {
                let pages: Vec<ObjectId> = g.page_iter().collect();
                let t = *threads(g).get(id).context("That article is no longer there.")?;
                let mut all = beads(g, t, &pages);
                // A box that only its page knows would otherwise stay there.
                for b in &all {
                    g.get_dictionary_mut(b.id)?.set("T", t);
                }
                f(g, &mut all)?;
                tie(g, t, &all, &pages)
            })
        })
    }
}

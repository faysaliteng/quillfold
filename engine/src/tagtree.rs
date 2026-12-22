//! The tags of a document as a tree: what is in each, where it is, and changing their kind and order.
use crate::tags::elements;
use crate::{fields, file::*, lock::MODIFY, Doc, Rect};
use anyhow::{bail, Context, Result};
use lopdf::{text_string, Dictionary, Document, Object, ObjectId};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;

#[derive(Serialize, Debug, Clone)]
pub struct Tag {
    /// Number of the object in the file.
    pub id: u32,
    /// Place of the tag that it is in, in the same list.
    pub up: Option<usize>,
    pub kind: String,
    /// What the document itself calls this kind, if that is something else.
    pub own_kind: Option<String>,
    pub title: String,
    pub alt: String,
    /// The page where it begins.
    pub page: Option<usize>,
}
/// What a tag holds on one page.
#[derive(Serialize, Debug, Clone)]
pub struct TagText {
    pub id: u32,
    pub rect: Rect,
    pub text: String,
}
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct TagChange {
    pub kind: Option<String>,
    pub title: Option<String>,
    pub alt: Option<String>,
}

/// The kinds that can be given to a tag.
pub const TAG_KINDS: [&str; 41] = [
    "Document", "Part", "Art", "Sect", "Div", "Aside", "BlockQuote", "Caption", "TOC", "TOCI", "Index", "NonStruct", "P", "Title", "H", "H1", "H2", "H3", "H4", "H5", "H6", "L", "LI", "Lbl", "LBody", "Table", "TR", "TH", "TD",
    "THead", "TBody", "TFoot", "Span", "Quote", "Note", "Reference", "Code", "Link", "Figure", "Formula", "Form",
];
const GONE: &str = "This tag is no longer there.";

fn kids(f: &Document, x: &Dictionary) -> Vec<Object> {
    match get(f, x, "K") {
        Some(Object::Array(a)) => a.clone(),
        Some(_) => x.get(b"K").map(|o| vec![o.clone()]).unwrap_or_default(),
        None => vec![],
    }
}

impl Doc {
    /// All tags in reading order, each after the one that it is in.
    pub fn tag_tree(&mut self) -> Result<Vec<Tag>> {
        let f = self.parsed()?;
        let all = elements(&f);
        let pages: std::collections::HashMap<ObjectId, usize> = f.page_iter().enumerate().map(|(i, p)| (p, i)).collect();
        let mut page: Vec<Option<usize>> = all.iter().map(|e| e.marks.first().map(|m| m.0).or_else(|| e.annots.iter().find_map(|a| pages.get(&f.get_dictionary(*a).ok()?.get(b"P").ok()?.as_reference().ok()?).copied()))).collect();
        // What holds others begins where the first of them does.
        for i in (0..all.len()).rev() {
            if let (Some(u), Some(p)) = (all[i].up, page[i]) {
                page[u] = Some(page[u].map_or(p, |q| q.min(p)));
            }
        }
        Ok(all
            .iter()
            .enumerate()
            .map(|(i, e)| {
                let x = f.get_dictionary(e.id).ok();
                let raw = x.map(|x| name(&f, x, "S")).unwrap_or_default();
                Tag { id: e.id.0, up: e.up, own_kind: (raw != e.kind).then_some(raw), kind: e.kind.clone(), title: x.map(|x| fields::text_of(&f, x, "T")).unwrap_or_default(), alt: e.alt.clone(), page: page[i] }
            })
            .collect())
    }
    /// Where the tags of a page are, and what they hold themselves.
    pub fn tag_page(&mut self, page: usize) -> Result<Vec<TagText>> {
        self.check(&[page])?;
        let f = self.parsed()?;
        let (shown, geo) = (self.shown(page)?, self.geo(page)?);
        let here: HashSet<ObjectId> = f.page_iter().nth(page).and_then(|p| f.get_dictionary(p).ok()).map(|p| refs(&f, p, "Annots").into_iter().collect()).unwrap_or_default();
        let mut out = vec![];
        for e in elements(&f) {
            let marks = e.marks.iter().filter(|m| m.0 == page).filter_map(|m| shown.marks.get(&m.1));
            let (mut rect, mut text): (Option<Rect>, String) = (None, String::new());
            for (r, t) in marks {
                rect = Some(rect.map_or(*r, |o| o.union(*r)));
                if text.len() < 200 {
                    text += if text.is_empty() || text.ends_with(' ') { "" } else { " " };
                    text += t.trim();
                }
            }
            for a in e.annots.iter().filter(|a| here.contains(a)) {
                if let Some([l, b, r, t]) = f.get_dictionary(*a).ok().and_then(|x| fields::rect(&f, x)) {
                    let r = geo.view_rect(l, b, r, t);
                    rect = Some(rect.map_or(r, |o| o.union(r)));
                }
            }
            if let Some(rect) = rect {
                out.push(TagText { id: e.id.0, rect, text: text.trim().chars().take(120).collect() });
            }
        }
        Ok(out)
    }
    /// Changes the kind of a tag, its title, or the words that are read out instead of it.
    pub fn set_tag(&mut self, id: u32, c: &TagChange) -> Result<()> {
        if c.kind.as_ref().is_some_and(|k| !TAG_KINDS.contains(&&**k)) {
            bail!("This kind of tag is not known.");
        }
        self.change("Change tag", MODIFY, |d| {
            d.surgery(|f| {
                let e = elements(f).into_iter().find(|e| e.id.0 == id).context(GONE)?;
                let x = f.get_dictionary_mut(e.id)?;
                if let Some(k) = &c.kind {
                    x.set("S", &**k);
                }
                for (key, v) in [("T", &c.title), ("Alt", &c.alt)] {
                    if let Some(v) = v {
                        if v.trim().is_empty() { drop(x.remove(key.as_bytes())) } else { x.set(key, text_string(v.trim())) }
                    }
                }
                // The document may use a name of the standard for something of its own.
                if let Some(k) = &c.kind {
                    if elements(f).iter().any(|e| e.id.0 == id && e.kind != *k) {
                        bail!("This document uses the name {k} for something else.");
                    }
                }
                Ok(())
            })
        })
    }
    /// Puts a tag into another one, or on the first level, as number `at` among the tags there. What is in it goes along.
    pub fn move_tag(&mut self, id: u32, up: Option<u32>, at: usize) -> Result<()> {
        self.change("Move tag", MODIFY, |d| {
            d.surgery(|f| {
                let all = elements(f);
                let find = |n: u32| all.iter().position(|e| e.id.0 == n).context(GONE);
                let me = find(id)?;
                let root = f.catalog()?.get(b"StructTreeRoot")?.as_reference().context("The structure of this document cannot be changed here.")?;
                let to = up.map(find).transpose()?;
                let mut above = to;
                while let Some(i) = above {
                    if i == me {
                        bail!("A tag cannot go into itself.");
                    }
                    above = all[i].up;
                }
                let holder = |i: Option<usize>| i.map_or(root, |i| all[i].id);
                let (old, new) = (holder(all[me].up), holder(to));
                // Content that goes by the page of what it was in has to know its page by itself.
                let mut x = f.get_dictionary(all[me].id)?.clone();
                if !x.has(b"Pg") {
                    let mut i = all[me].up;
                    while let Some(k) = i {
                        if let Ok(p) = f.get_dictionary(all[k].id)?.get(b"Pg") {
                            x.set("Pg", p.clone());
                            break;
                        }
                        i = all[k].up;
                    }
                }
                x.set("P", new);
                f.set_object(all[me].id, x);
                let is = |o: &Object, id: ObjectId| o.as_reference().is_ok_and(|r| r == id);
                let mut k = kids(f, f.get_dictionary(old)?);
                let n = k.len();
                k.retain(|o| !is(o, all[me].id));
                if k.len() + 1 != n {
                    bail!("The structure of this document cannot be changed here.");
                }
                f.get_dictionary_mut(old)?.set("K", k);
                let mut k = kids(f, f.get_dictionary(new)?);
                // Only tags count, not the content between them.
                let tags: Vec<usize> = k.iter().enumerate().filter(|(_, o)| all.iter().any(|e| is(o, e.id))).map(|(i, _)| i).collect();
                let place = tags.get(at).copied().unwrap_or_else(|| tags.last().map_or(k.len(), |i| i + 1));
                k.insert(place, all[me].id.into());
                f.get_dictionary_mut(new)?.set("K", k);
                Ok(())
            })
        })
    }
}

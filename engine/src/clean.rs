//! Finds and removes what a file holds without showing it.
use crate::flatten::COMMENTS;
use crate::layers::{drop_nulls, Layers};
use crate::{file::*, lock, Doc, Engine};
use anyhow::{bail, Result};
use lopdf::{decode_text_string, Dictionary, Document, Object, ObjectId};
use serde::Serialize;
use std::collections::HashMap;

#[derive(Serialize, Debug, Clone)]
pub struct Hidden {
    /// One of `HIDDEN_KINDS`.
    pub id: &'static str,
    pub count: usize,
    /// What it is, for example names. Not always everything.
    pub details: Vec<String>,
}
pub const HIDDEN_KINDS: [&str; 9] = ["properties", "metadata", "files", "scripts", "comments", "layers", "thumbnails", "programs", "versions"];

/// Actions that run something or send something away.
const ACTIVE: [&str; 5] = ["JavaScript", "Launch", "SubmitForm", "ImportData", "Rendition"];
const OWNER: &[u8] = b"Quillfold";

fn active(f: &Document, o: &Object) -> bool {
    f.dereference(o).ok().and_then(|o| o.1.as_dict().ok()).is_some_and(|x| ACTIVE.contains(&&*name(f, x, "S")))
}
/// All dictionaries, also those inside others, with the key under which they are.
fn each_dict(f: &mut Document, change: &mut dyn FnMut(&mut Dictionary)) {
    fn visit(o: &mut Object, change: &mut dyn FnMut(&mut Dictionary)) {
        let x = match o {
            Object::Dictionary(x) => x,
            Object::Stream(s) => &mut s.dict,
            Object::Array(a) => return a.iter_mut().for_each(|o| visit(o, change)),
            _ => return,
        };
        change(x);
        x.iter_mut().for_each(|(_, o)| visit(o, change));
    }
    f.objects.values_mut().for_each(|o| visit(o, change));
}
fn annots(f: &Document, page: ObjectId) -> Vec<Dictionary> {
    let Ok(p) = f.get_dictionary(page) else { return vec![] };
    list(f, p, "Annots").iter().map(|a| f.dereference(a).ok().and_then(|a| a.1.as_dict().ok()).cloned().unwrap_or_default()).collect()
}
fn text(f: &Document, x: &Dictionary, key: &str) -> String {
    get(f, x, key).and_then(|t| decode_text_string(t).ok()).unwrap_or_default().trim().to_owned()
}
/// How often a file was saved by adding to its end. The older versions are still in it.
fn older_versions(b: &[u8]) -> usize {
    let word = b"startxref";
    let n = b.iter().enumerate().filter(|(i, c)| **c == b's' && b[*i..].starts_with(word)).count();
    // Files made for the web have two tables from the start.
    let web = b[..b.len().min(2048)].windows(11).any(|w| w == b"/Linearized");
    n.saturating_sub(1 + web as usize)
}
fn attached(f: &Document) -> Vec<String> {
    fn tree(f: &Document, x: &Dictionary, out: &mut Vec<String>, depth: usize) {
        for p in list(f, x, "Names").chunks_exact(2) {
            let spec = f.dereference(&p[1]).ok().and_then(|s| s.1.as_dict().ok()).cloned().unwrap_or_default();
            let n = [text(f, &spec, "UF"), text(f, &spec, "F"), decode_text_string(&p[0]).unwrap_or_default()];
            out.push(n.into_iter().find(|n| !n.is_empty()).unwrap_or("A file".into()));
        }
        if depth < 32 {
            refs(f, x, "Kids").into_iter().filter_map(|k| f.get_dictionary(k).ok()).for_each(|k| tree(f, k, out, depth + 1));
        }
    }
    let mut out = vec![];
    if let Some(x) = f.catalog().ok().and_then(|c| dict(f, dict(f, c, "Names")?, "EmbeddedFiles")) {
        tree(f, x, &mut out, 0);
    }
    out
}

impl Doc {
    /// What the file holds without showing it. Kinds of which there is nothing are left out.
    pub fn hidden(&mut self) -> Result<Vec<Hidden>> {
        let mut f = self.parsed()?;
        let pages = flat_pages(&mut f, self.page_count())?;
        // Things that nothing refers to are not carried over when the file is saved after cleaning.
        f.prune_objects();
        let f = &f;
        let mut out = vec![];
        let mut found = |id: &'static str, count: usize, details: Vec<String>| {
            if count > 0 {
                out.push(Hidden { id, count, details });
            }
        };
        let info = dict(f, &f.trailer, "Info").cloned().unwrap_or_default();
        let facts: Vec<String> = info.iter().filter_map(|(k, _)| {
            let k = String::from_utf8_lossy(k).into_owned();
            Some(text(f, &info, &k)).filter(|v| !v.is_empty()).map(|v| format!("{k}: {v}"))
        }).collect();
        found("properties", facts.len(), facts);

        let mut meta = 0;
        let (mut code, mut other) = (vec![], 0);
        let mut copy = f.clone();
        let mut buttons = 0;
        each_dict(&mut copy, &mut |x| {
            meta += x.has(b"Metadata") as usize;
            if let Ok(p) = x.get(b"PieceInfo") {
                let p = f.dereference(p).ok().and_then(|p| p.1.as_dict().ok());
                other += p.is_some_and(|p| p.iter().any(|(k, _)| k != OWNER)) as usize;
            }
            buttons += x.get(b"A").is_ok_and(|a| active(f, a)) as usize + x.has(b"AA") as usize;
        });
        found("metadata", meta, vec![]);

        let cat = f.catalog()?;
        let mut files = attached(f);
        let (mut notes, mut thumbs) = (vec![], 0);
        for (i, &p) in pages.iter().enumerate() {
            thumbs += f.get_dictionary(p)?.has(b"Thumb") as usize;
            for a in annots(f, p) {
                let kind = name(f, &a, "Subtype");
                if kind == "FileAttachment" {
                    let spec = dict(f, &a, "FS").cloned().unwrap_or_default();
                    files.push(format!("{} (page {})", Some(text(f, &spec, "UF")).filter(|t| !t.is_empty()).unwrap_or(text(f, &spec, "F")), i + 1));
                } else if COMMENTS.contains(&&*kind) && kind != "Popup" {
                    let says = text(f, &a, "Contents");
                    notes.push(if says.is_empty() { format!("Page {}: {kind}", i + 1) } else { format!("Page {}: {says}", i + 1) });
                }
            }
        }
        found("files", files.len(), files);

        if dict(f, cat, "Names").is_some_and(|n| n.has(b"JavaScript")) {
            code.push("Scripts of the whole document".to_owned());
        }
        if cat.get(b"OpenAction").is_ok_and(|a| active(f, a)) {
            code.push("An action when the file is opened".into());
        }
        if buttons > 0 {
            code.push(format!("Actions of pages, links, buttons or fields: {buttons}"));
        }
        found("scripts", code.len().max(buttons), code);
        found("comments", notes.len(), notes);
        let layers = Layers::of(f).names(f);
        found("layers", layers.len(), layers);
        found("thumbnails", thumbs, vec![]);
        found("programs", other, vec![]);
        // What is written here never holds older versions, so only a file that is still as it was can have them.
        if !self.dirty() {
            let n = self.path.as_ref().and_then(|p| std::fs::read(p).ok()).map_or(0, |b| older_versions(&b));
            found("versions", n, vec![]);
        }
        for h in &mut out {
            h.details.truncate(50);
        }
        Ok(out)
    }

    /// Removes these kinds of hidden things. Everything that can be seen stays as it is, except for comments.
    pub fn clean(&mut self, kinds: &[String]) -> Result<()> {
        if kinds.is_empty() || kinds.iter().any(|k| !HIDDEN_KINDS.contains(&&**k)) {
            bail!("Choose what to remove first.");
        }
        let has = |k: &str| kinds.iter().any(|x| x == k);
        let n = self.page_count();
        self.change("Remove hidden information", lock::MODIFY, |d| {
            let start = d.bytes()?;
            // Pages that must look the same afterwards.
            let hit = d.surgery(|f| {
                let pages = flat_pages(f, n)?;
                let mut hit = vec![];
                if has("layers") {
                    let l = Layers::of(f);
                    if !l.off.is_empty() {
                        hit = l.remove(f, &pages)?;
                    }
                }
                if has("properties") {
                    f.trailer.remove(b"Info");
                }
                if has("metadata") {
                    each_dict(f, &mut |x| drop(x.remove(b"Metadata")));
                }
                if has("thumbnails") {
                    each_dict(f, &mut |x| drop(x.remove(b"Thumb")));
                }
                if has("programs") {
                    let copy = f.clone();
                    each_dict(f, &mut |x| {
                        let Some(p) = dict(&copy, x, "PieceInfo").filter(|p| p.iter().any(|(k, _)| k != OWNER)) else { return };
                        match p.get(OWNER) {
                            Ok(own) => {
                                let mut left = Dictionary::new();
                                left.set(OWNER, own.clone());
                                x.set("PieceInfo", left);
                            }
                            Err(_) => drop(x.remove(b"PieceInfo")),
                        }
                    });
                }
                let mut gone = Ids::new();
                if has("comments") || has("files") {
                    for &p in &pages {
                        let kinds: Vec<String> = annots(f, p).iter().map(|a| name(f, a, "Subtype")).collect();
                        let hit = |i: usize| has("comments") && COMMENTS.contains(&&*kinds[i]) || has("files") && kinds[i] == "FileAttachment";
                        if (0..kinds.len()).any(hit) {
                            drop_annots(f, p, &hit, &mut gone)?;
                        }
                    }
                }
                if has("files") {
                    each_dict(f, &mut |x| drop(x.remove(b"AF")));
                    drop_name(f, "EmbeddedFiles")?;
                    // The view that lists the files of a portfolio.
                    f.catalog_mut()?.remove(b"Collection");
                }
                if has("scripts") {
                    drop_name(f, "JavaScript")?;
                    let copy = f.clone();
                    each_dict(f, &mut |x| {
                        x.remove(b"AA");
                        for k in [&b"A"[..], b"OpenAction", b"Next"] {
                            match x.get(k) {
                                Ok(Object::Array(a)) if k == b"Next" => {
                                    let left: Vec<Object> = a.iter().filter(|o| !active(&copy, o)).cloned().collect();
                                    x.set("Next", left);
                                }
                                Ok(o) if active(&copy, o) => drop(x.remove(k)),
                                _ => {}
                            }
                        }
                    });
                }
                if !gone.is_empty() {
                    prune_struct(f, &mut gone, &Marks::new(), &HashMap::new())?;
                    purge(f, &gone);
                    for p in pages {
                        if let Ok(a) = f.get_dictionary_mut(p)?.get_mut(b"Annots") {
                            drop_nulls(a);
                        }
                    }
                }
                Ok(hit)
            })?;
            // Nothing that is cut loose may stay in the file.
            d.scrub = true;
            if !hit.is_empty() {
                let mut before = Engine { p: d.p, fonts: d.fonts.clone() }.open_bytes(start.to_vec(), None)?;
                if has("comments") || has("files") {
                    // Only what is on layers is compared, so the comments have to go there too.
                    let gone: Vec<String> = kinds.iter().filter(|k| ["comments", "files"].contains(&&***k)).cloned().collect();
                    before.clean(&gone)?;
                }
                for i in hit {
                    if !d.looks_like(&mut before, i, &[])? {
                        bail!("The hidden layers cannot be taken out of page {} without changing how it looks, so nothing was changed.", i + 1);
                    }
                }
            }
            Ok(())
        })
    }
}
/// Takes one of the lists of named things out of the catalog.
fn drop_name(f: &mut Document, key: &str) -> Result<()> {
    if let Some(mut n) = dict(f, f.catalog()?, "Names").cloned() {
        n.remove(key.as_bytes());
        f.catalog_mut()?.set("Names", n);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_older_versions() {
        assert_eq!(older_versions(b"%PDF startxref 1 %%EOF"), 0);
        assert_eq!(older_versions(b"%PDF startxref 1 %%EOF startxref 2 %%EOF startxref 3 %%EOF"), 2);
        assert_eq!(older_versions(b"%PDF << /Linearized 1 >> startxref 0 %%EOF startxref 2 %%EOF"), 0);
    }
}

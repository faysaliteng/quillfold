//! Tells what takes the space in a file.
use crate::walk::is_image;
use crate::{file::*, Doc};
use anyhow::Result;
use lopdf::{Dictionary, Document, Object, ObjectId};
use serde::Serialize;
use std::collections::{BTreeMap, HashMap};

#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Pictures,
    Fonts,
    /// Text and drawings of the pages.
    Pages,
    /// How comments and form fields look.
    Comments,
    /// Attached files, sound and video.
    Files,
    /// Descriptions of colours, of the document, and whatever else is stored as data.
    Other,
    /// The rest: page tree, bookmarks, tags, links, and the lists that hold the file together.
    Structure,
}
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Part {
    pub kind: Kind,
    pub bytes: usize,
    pub count: usize,
}
/// One of the largest things in the file.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Large {
    pub kind: Kind,
    pub bytes: usize,
    /// The name of a font.
    pub name: String,
    /// The first page with a picture, and its size in dots.
    pub page: Option<usize>,
    pub size: Option<(i64, i64)>,
}
#[derive(Serialize, Clone, Debug)]
pub struct Space {
    pub total: usize,
    /// The largest first.
    pub parts: Vec<Part>,
    pub large: Vec<Large>,
}

/// The things that an object refers to, by what they are for it.
fn sort(f: &Document, x: &Dictionary, kinds: &mut HashMap<ObjectId, Kind>) {
    let mut put = |o: Option<&Object>, k: Kind| {
        if let Some(Object::Reference(r)) = o {
            kinds.entry(*r).or_insert(k);
        }
    };
    for k in ["FontFile", "FontFile2", "FontFile3", "ToUnicode", "CIDToGIDMap", "CIDSet"] {
        put(x.get(k.as_bytes()).ok(), Kind::Fonts);
    }
    if let Some(e) = dict(f, x, "EF") {
        e.iter().for_each(|(_, o)| put(Some(o), Kind::Files));
    }
    if x.has_type(b"Font") {
        put(x.get(b"Encoding").ok(), Kind::Fonts);
        if let Some(c) = dict(f, x, "CharProcs") {
            c.iter().for_each(|(_, o)| put(Some(o), Kind::Fonts));
        }
    }
    if x.has_type(b"Page") {
        match x.get(b"Contents") {
            Ok(Object::Array(a)) => a.iter().for_each(|o| put(Some(o), Kind::Pages)),
            Ok(o) => {
                put(Some(o), Kind::Pages);
                if let Some(Object::Array(a)) = get(f, x, "Contents") {
                    a.iter().for_each(|o| put(Some(o), Kind::Pages));
                }
            }
            _ => {}
        }
    }
    if let Some(ap) = dict(f, x, "AP") {
        for (_, o) in ap.iter() {
            put(Some(o), Kind::Comments);
            if let Ok((_, Object::Dictionary(states))) = f.dereference(o) {
                states.iter().for_each(|(_, o)| put(Some(o), Kind::Comments));
            }
        }
    }
}

impl Doc {
    /// Where the bytes of the file go, as it would be saved now.
    pub fn space(&mut self) -> Result<Space> {
        let mut f = self.parsed()?;
        let on_disk = self.path.as_ref().filter(|_| !self.dirty()).and_then(|p| std::fs::metadata(p).ok()).map(|m| m.len() as usize);
        let total = match on_disk {
            Some(n) => n,
            None => self.to_bytes()?.len(),
        };
        let pages = flat_pages(&mut f, self.page_count())?;
        let shown: HashMap<ObjectId, usize> = crate::walk::images(&f, &pages).into_iter().collect();
        let mut kinds = HashMap::new();
        for o in f.objects.values() {
            each_dict(o, &mut |x| sort(&f, x, &mut kinds));
        }
        let mut sums: BTreeMap<Kind, (usize, usize)> = BTreeMap::new();
        let mut large = vec![];
        let mut used = 0;
        for (id, o) in &f.objects {
            let Object::Stream(s) = o else { continue };
            // These hold the file together, and are made anew when it is saved.
            if s.dict.has_type(b"XRef") || s.dict.has_type(b"ObjStm") {
                continue;
            }
            let n = s.content.len();
            let kind = if is_image(s) {
                Kind::Pictures
            } else if s.dict.has_type(b"EmbeddedFile") {
                Kind::Files
            } else {
                kinds.get(id).copied().unwrap_or(if name(&f, &s.dict, "Subtype") == "Form" { Kind::Pages } else { Kind::Other })
            };
            used += n;
            let e = sums.entry(kind).or_default();
            *e = (e.0 + n, e.1 + 1);
            if kind == Kind::Pictures {
                let side = |k| get(&f, &s.dict, k).and_then(|v| v.as_i64().ok()).unwrap_or(0);
                large.push(Large { kind, bytes: n, name: String::new(), page: shown.get(id).copied(), size: Some((side("Width"), side("Height"))) });
            }
        }
        let mut fonts: BTreeMap<ObjectId, (String, usize)> = BTreeMap::new();
        for o in f.objects.values() {
            each_dict(o, &mut |x| {
                for k in ["FontFile", "FontFile2", "FontFile3"] {
                    let Ok(id) = x.get(k.as_bytes()).and_then(Object::as_reference) else { continue };
                    if let Ok(Object::Stream(s)) = f.get_object(id) {
                        fonts.entry(id).or_insert_with(|| (plain(&name(&f, x, "FontName")), s.content.len()));
                    }
                }
            });
        }
        if let Some(e) = sums.get_mut(&Kind::Fonts) {
            e.1 = fonts.len();
        }
        large.extend(fonts.into_values().map(|(name, bytes)| Large { kind: Kind::Fonts, bytes, name, page: None, size: None }));
        large.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.name.cmp(&b.name)).then(a.page.cmp(&b.page)));
        large.truncate(10);
        let mut parts: Vec<Part> = sums.into_iter().filter(|(_, v)| v.0 > 0).map(|(kind, (bytes, count))| Part { kind, bytes, count }).collect();
        parts.push(Part { kind: Kind::Structure, bytes: total.saturating_sub(used), count: 0 });
        parts.sort_by_key(|p| std::cmp::Reverse(p.bytes));
        Ok(Space { total, parts, large })
    }
}

/// The name of a font without the letters that mark a part of it.
fn plain(n: &str) -> String {
    match n.split_once('+') {
        Some((tag, rest)) if tag.len() == 6 && tag.bytes().all(|b| b.is_ascii_uppercase()) => rest.into(),
        _ => n.into(),
    }
}
/// Every dictionary inside of an object, also those of streams.
fn each_dict(o: &Object, visit: &mut dyn FnMut(&Dictionary)) {
    match o {
        Object::Dictionary(x) => {
            visit(x);
            x.iter().for_each(|(_, o)| each_dict(o, visit));
        }
        Object::Stream(s) => {
            visit(&s.dict);
            s.dict.iter().for_each(|(_, o)| each_dict(o, visit));
        }
        Object::Array(a) => a.iter().for_each(|o| each_dict(o, visit)),
        _ => {}
    }
}

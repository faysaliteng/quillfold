//! Named places in a document: a list to go by, and changing it.
use crate::{bookmarks::goal, file::*, lock, Doc, Place};
use anyhow::{bail, Context, Result};
use lopdf::{decode_text_string, dictionary, text_string, Dictionary, Document, Object, StringFormat};
use serde::Serialize;

#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct Named {
    /// Its number in the list, which holds until the next change.
    pub id: usize,
    pub name: String,
    pub page: Option<usize>,
    pub y: Option<f32>,
}

const GONE: &str = "That place is no longer there.";

/// The names as they are in the file, sorted by how people read them. True: from the older of the two lists.
fn all(f: &Document) -> Vec<(Vec<u8>, bool, Object)> {
    let old = f.catalog().ok().and_then(|c| dict(f, c, "Dests")).cloned().unwrap_or_default();
    let mut out: Vec<_> = named_places(f).into_iter().map(|(n, o)| (old.has(&n) && !in_tree(f, &n), n, o)).map(|(is_old, n, o)| (n, is_old, o)).collect();
    out.sort_by_cached_key(|x| (read(&x.0).to_lowercase(), x.0.clone()));
    out
}
fn in_tree(f: &Document, n: &[u8]) -> bool {
    tree(f).iter().any(|x| x.0 == n)
}
fn read(n: &[u8]) -> String {
    decode_text_string(&Object::String(n.to_vec(), StringFormat::Literal)).unwrap_or_else(|_| String::from_utf8_lossy(n).into())
}
/// The newer list, which is a tree.
fn tree(f: &Document) -> Vec<(Vec<u8>, Object)> {
    fn walk(f: &Document, x: &Dictionary, seen: &mut Ids, out: &mut Vec<(Vec<u8>, Object)>) {
        for p in list(f, x, "Names").chunks_exact(2) {
            if let Ok(n) = f.dereference(&p[0]).and_then(|n| n.1.as_str()) {
                out.push((n.to_vec(), p[1].clone()));
            }
        }
        for k in refs(f, x, "Kids") {
            if let Some(x) = f.get_dictionary(k).ok().filter(|_| seen.insert(k)) {
                walk(f, x, seen, out);
            }
        }
    }
    let mut out = vec![];
    if let Some(x) = f.catalog().ok().and_then(|c| dict(f, dict(f, c, "Names")?, "Dests")) {
        walk(f, x, &mut Ids::new(), &mut out);
    }
    out
}
fn set_tree(f: &mut Document, mut new: Vec<(Vec<u8>, Object)>) -> Result<()> {
    // Programs look names up by halves, so they have to be in order.
    new.sort_by(|a, b| a.0.cmp(&b.0));
    new.dedup_by(|a, b| a.0 == b.0);
    let mut cat = f.catalog()?.clone();
    let mut names = std::mem::take(own(f, &mut cat, "Names"));
    if new.is_empty() {
        names.remove(b"Dests");
    } else {
        // The order goes by bytes, but some programs look for the decoded name and stop at the first that comes later.
        // So a new part begins wherever the two orders differ.
        let mut parts: Vec<Vec<(Vec<u8>, Object)>> = vec![];
        for x in new {
            match parts.last_mut() {
                Some(p) if read(&p[p.len() - 1].0) <= read(&x.0) => p.push(x),
                _ => parts.push(vec![x]),
            }
        }
        let text = |n: &Vec<u8>| Object::String(n.clone(), StringFormat::Literal);
        let mut leaves: Vec<Dictionary> = parts.into_iter().map(|p| {
            let ends = vec![text(&p[0].0), text(&p[p.len() - 1].0)];
            dictionary! { "Limits" => ends, "Names" => p.into_iter().flat_map(|(n, o)| [text(&n), o]).collect::<Vec<Object>>() }
        }).collect();
        let root = if leaves.len() == 1 {
            let mut one = leaves.remove(0);
            one.remove(b"Limits");
            one
        } else {
            dictionary! { "Kids" => leaves.into_iter().map(|l| f.add_object(l).into()).collect::<Vec<Object>>() }
        };
        names.set("Dests", f.add_object(root));
    }
    let cat = f.catalog_mut()?;
    if names.is_empty() { drop(cat.remove(b"Names")) } else { cat.set("Names", names) }
    Ok(())
}
/// Changes every link and bookmark that goes by a name.
fn each_use(f: &mut Document, change: &dyn Fn(&[u8]) -> Option<Object>) {
    fn walk(o: &mut Object, change: &dyn Fn(&[u8]) -> Option<Object>) {
        let x = match o {
            Object::Array(a) => return a.iter_mut().for_each(|o| walk(o, change)),
            Object::Dictionary(x) => x,
            Object::Stream(s) => &mut s.dict,
            _ => return,
        };
        let goes = x.get(b"S").is_ok_and(|s| s.as_name().is_ok_and(|s| s == b"GoTo"));
        for key in [&b"Dest"[..], b"D"] {
            if key == b"Dest" || goes {
                if let Some(new) = x.get(key).ok().and_then(|v| match v { Object::Name(n) | Object::String(n, _) => change(n), _ => None }) {
                    x.set(key, new);
                }
            }
        }
        x.iter_mut().for_each(|(_, o)| walk(o, change));
    }
    f.objects.values_mut().for_each(|o| walk(o, change));
    // Where the file opens can be a name, too.
    if let Some(new) = f.catalog().ok().and_then(|c| match c.get(b"OpenAction").ok()? { Object::Name(n) | Object::String(n, _) => change(n), _ => None }) {
        if let Ok(c) = f.catalog_mut() {
            c.set("OpenAction", new);
        }
    }
}
fn clean(name: &str) -> Result<String> {
    let t = name.split_whitespace().collect::<Vec<_>>().join(" ");
    if t.is_empty() {
        bail!("A place needs a name.");
    }
    Ok(t.chars().take(200).collect())
}
fn bytes(name: &str) -> Vec<u8> {
    match text_string(name) {
        Object::String(b, _) => b,
        _ => name.as_bytes().to_vec(),
    }
}

impl Doc {
    /// The named places, by name.
    pub fn places(&mut self) -> Result<Vec<Named>> {
        let f = self.parsed()?;
        let pages: std::collections::HashMap<_, _> = f.page_iter().enumerate().map(|(i, p)| (p, i)).collect();
        let names = named_places(&f);
        let mut out = vec![];
        for (id, (name, _, _)) in all(&f).into_iter().enumerate() {
            let to = place(&f, &dictionary! { "Dest" => Object::String(name.clone(), StringFormat::Literal) }, &names).and_then(|o| o.as_array().ok().cloned()).unwrap_or_default();
            let page = match to.first() {
                Some(Object::Reference(r)) => pages.get(r).copied(),
                Some(o) => o.as_i64().ok().and_then(|n| usize::try_from(n).ok()).filter(|n| *n < pages.len()),
                None => None,
            };
            let num = |i: usize| to.get(i).and_then(|o| f.dereference(o).ok()?.1.as_float().ok());
            let (x, y) = match to.get(1).and_then(|k| k.as_name().ok()) {
                Some(b"XYZ") => (num(2), num(3)),
                Some(b"FitH" | b"FitBH") => (None, num(2)),
                Some(b"FitR") => (num(2), num(5)),
                _ => (None, None),
            };
            let y = match page {
                Some(p) => {
                    let geo = self.geo(p)?;
                    // On a page that lies on its side, how far down something is depends on x.
                    let side = geo.page(0.0, 1.0).0 != geo.page(0.0, 0.0).0;
                    (if side { x } else { y }).map(|_| geo.view(x.unwrap_or(0.0), y.unwrap_or(0.0)).1.clamp(0.0, geo.size().1))
                }
                None => None,
            };
            out.push(Named { id, name: read(&name), page, y });
        }
        Ok(out)
    }
    pub fn add_place(&mut self, name: &str, to: Place) -> Result<()> {
        let name = clean(name)?;
        self.change("Add place", lock::ASSEMBLE, |d| {
            let spot = d.spot(to)?;
            d.surgery(|f| {
                if all(f).iter().any(|x| read(&x.0) == name) {
                    bail!("There is a place with this name already.");
                }
                let mut t = tree(f);
                let dest = goal(f, to.page, spot)?;
                t.push((bytes(&name), dest));
                set_tree(f, t)
            })
        })
    }
    /// Makes a name stand for another place.
    pub fn aim_place(&mut self, id: usize, to: Place) -> Result<()> {
        self.change("Change place", lock::ASSEMBLE, |d| {
            let spot = d.spot(to)?;
            d.surgery(|f| {
                let (name, is_old, _) = all(f).into_iter().nth(id).context(GONE)?;
                let dest = goal(f, to.page, spot)?;
                put(f, &name, is_old, Some((name.clone(), dest)))
            })
        })
    }
    /// Gives a place another name. Links and bookmarks that go by the name follow.
    pub fn rename_place(&mut self, id: usize, name: &str) -> Result<()> {
        let name = clean(name)?;
        self.change("Rename place", lock::ASSEMBLE, |d| {
            d.surgery(|f| {
                let list = all(f);
                let (old, is_old, dest) = list.get(id).cloned().context(GONE)?;
                if list.iter().enumerate().any(|(i, x)| i != id && read(&x.0) == name) {
                    bail!("There is a place with this name already.");
                }
                let new = bytes(&name);
                put(f, &old, is_old, Some((new.clone(), dest)))?;
                each_use(f, &|n| (n == old).then(|| if is_old { Object::Name(new.clone()) } else { Object::String(new.clone(), StringFormat::Literal) }));
                Ok(())
            })
        })
    }
    /// Takes a name away. Links and bookmarks that went by it still lead to the same place.
    pub fn delete_place(&mut self, id: usize) -> Result<()> {
        self.change("Delete place", lock::ASSEMBLE, |d| {
            d.surgery(|f| {
                let (old, is_old, _) = all(f).into_iter().nth(id).context(GONE)?;
                let to = place(f, &dictionary! { "Dest" => Object::String(old.clone(), StringFormat::Literal) }, &named_places(f));
                put(f, &old, is_old, None)?;
                if let Some(to) = to {
                    each_use(f, &|n| (n == old).then(|| to.clone()));
                }
                Ok(())
            })
        })
    }
}
/// Puts something else in the place of a name, or nothing.
fn put(f: &mut Document, name: &[u8], is_old: bool, new: Option<(Vec<u8>, Object)>) -> Result<()> {
    if is_old {
        let mut cat = f.catalog()?.clone();
        let d = own(f, &mut cat, "Dests");
        d.remove(name);
        if let Some((n, o)) = new {
            d.set(n, o);
        }
        let d = std::mem::take(d);
        f.catalog_mut()?.set("Dests", d);
        return Ok(());
    }
    let mut t = tree(f);
    t.retain(|x| x.0 != name);
    t.extend(new);
    set_tree(f, t)
}

//! Work on the objects of a PDF file: page tree, form fields, structure tree, bookmarks.
use anyhow::{bail, Result};
use lopdf::{Dictionary, Document, Object, ObjectId};
use std::collections::{HashMap, HashSet};

pub(crate) type Ids = HashSet<ObjectId>;

pub(crate) fn get<'a>(d: &'a Document, x: &'a Dictionary, key: &str) -> Option<&'a Object> {
    d.dereference(x.get(key.as_bytes()).ok()?).ok().map(|o| o.1).filter(|o| !o.is_null())
}
pub(crate) fn dict<'a>(d: &'a Document, x: &'a Dictionary, key: &str) -> Option<&'a Dictionary> {
    match get(d, x, key)? {
        Object::Dictionary(v) => Some(v),
        Object::Stream(s) => Some(&s.dict),
        _ => None,
    }
}
pub(crate) fn list(d: &Document, x: &Dictionary, key: &str) -> Vec<Object> {
    get(d, x, key).and_then(|o| o.as_array().ok()).cloned().unwrap_or_default()
}
pub(crate) fn refs(d: &Document, x: &Dictionary, key: &str) -> Vec<ObjectId> {
    list(d, x, key).iter().filter_map(|o| o.as_reference().ok()).collect()
}
pub(crate) fn name(d: &Document, x: &Dictionary, key: &str) -> String {
    get(d, x, key).and_then(|o| o.as_name().ok()).map(|n| String::from_utf8_lossy(n).into()).unwrap_or_default()
}
/// The dictionary itself, or the one it refers to, as something of its own that can be changed.
pub(crate) fn own<'a>(d: &Document, x: &'a mut Dictionary, key: &str) -> &'a mut Dictionary {
    let v = dict(d, x, key).cloned().unwrap_or_default();
    x.set(key, v);
    x.get_mut(key.as_bytes()).unwrap().as_dict_mut().unwrap()
}
pub(crate) fn save(d: &mut Document) -> Result<Vec<u8>> {
    let mut out = vec![];
    d.save_to(&mut out)?;
    Ok(out)
}

/// Puts all pages directly under the root of the page tree, with nothing left to inherit.
pub(crate) fn flat_pages(d: &mut Document, count: usize) -> Result<Vec<ObjectId>> {
    const KEYS: [&str; 4] = ["Resources", "MediaBox", "CropBox", "Rotate"];
    fn walk(d: &Document, id: ObjectId, up: &Dictionary, seen: &mut Ids, out: &mut Vec<(ObjectId, Dictionary)>) {
        let Ok(x) = d.get_dictionary(id) else { return };
        let mut has = up.clone();
        for k in KEYS {
            if let Ok(v) = x.get(k.as_bytes()) {
                has.set(k, v.clone());
            }
        }
        if !x.has(b"Kids") {
            out.push((id, has));
        } else if seen.insert(id) {
            refs(d, x, "Kids").into_iter().for_each(|k| walk(d, k, &has, seen, out));
        }
    }
    let root = d.catalog()?.get(b"Pages")?.as_reference()?;
    let mut found = vec![];
    walk(d, root, &Dictionary::new(), &mut Ids::new(), &mut found);
    if found.len() != count {
        bail!("The list of pages in this file is damaged.");
    }
    let pages: Vec<ObjectId> = found.iter().map(|p| p.0).collect();
    for (id, has) in found {
        let p = d.get_dictionary_mut(id)?;
        has.iter().for_each(|(k, v)| p.set(k.clone(), v.clone()));
    }
    // The list becomes flat, with the same pages in the same order.
    let root = d.catalog()?.get(b"Pages")?.as_reference()?;
    d.get_dictionary_mut(root)?.set("Kids", pages.iter().map(|&p| p.into()).collect::<Vec<Object>>());
    set_pages(d, &pages)?;
    Ok(pages)
}
pub(crate) fn set_pages(d: &mut Document, pages: &[ObjectId]) -> Result<()> {
    let root = d.catalog()?.get(b"Pages")?.as_reference()?;
    let before = refs(d, d.get_dictionary(root)?, "Kids");
    crate::labels::follow(d, &before, pages)?;
    crate::wishes::follow(d, &before, pages)?;
    for &p in pages {
        d.get_dictionary_mut(p)?.set("Parent", root);
    }
    let r = d.get_dictionary_mut(root)?;
    r.set("Kids", pages.iter().map(|&p| p.into()).collect::<Vec<Object>>());
    r.set("Count", pages.len() as i64);
    ["Resources", "MediaBox", "CropBox", "Rotate"].iter().for_each(|k| drop(r.remove(k.as_bytes())));
    Ok(())
}

/// Removes these objects, and everything that mentions them, so that nothing keeps them in the file.
pub(crate) fn purge(d: &mut Document, gone: &Ids) {
    fn sweep(o: &mut Object, gone: &Ids) {
        let hit = |o: &Object| matches!(o, Object::Reference(r) if gone.contains(r));
        match o {
            Object::Array(a) => a.iter_mut().for_each(|o| if hit(o) { *o = Object::Null } else { sweep(o, gone) }),
            Object::Dictionary(x) => sweep_dict(x, gone),
            Object::Stream(s) => sweep_dict(&mut s.dict, gone),
            _ => {}
        }
    }
    fn sweep_dict(x: &mut Dictionary, gone: &Ids) {
        let dead: Vec<Vec<u8>> = x.iter().filter(|(_, v)| matches!(v, Object::Reference(r) if gone.contains(r))).map(|(k, _)| k.clone()).collect();
        dead.iter().for_each(|k| drop(x.remove(k)));
        x.iter_mut().for_each(|(_, v)| sweep(v, gone));
    }
    gone.iter().for_each(|id| drop(d.objects.remove(id)));
    d.objects.values_mut().for_each(|o| sweep(o, gone));
}

/// Takes annotations off a page, with their replies and pop-ups. Adds all of them to `gone`.
pub(crate) fn drop_annots(d: &mut Document, page: ObjectId, hit: &dyn Fn(usize) -> bool, gone: &mut Ids) -> Result<()> {
    let all = list(d, d.get_dictionary(page)?, "Annots");
    let link = |o: &Object, key: &str| d.dereference(o).ok()?.1.as_dict().ok()?.get(key.as_bytes()).ok()?.as_reference().ok();
    let mut out: Vec<bool> = (0..all.len()).map(hit).collect();
    loop {
        let mut more = false;
        for i in 0..all.len() {
            if out[i] {
                gone.extend(all[i].as_reference().ok());
                gone.extend(link(&all[i], "Popup"));
            } else if [link(&all[i], "IRT"), link(&all[i], "Parent").filter(|_| link(&all[i], "FT").is_none())].iter().flatten().any(|r| gone.contains(r)) || all[i].as_reference().is_ok_and(|r| gone.contains(&r)) {
                out[i] = true;
                more = true;
            }
        }
        if !more {
            break;
        }
    }
    let keep: Vec<Object> = all.into_iter().zip(out).filter(|(_, o)| !o).map(|(a, _)| a).collect();
    d.get_dictionary_mut(page)?.set("Annots", keep);
    Ok(())
}

/// Takes form fields out of the form that have no place left on a page.
pub(crate) fn prune_fields(d: &mut Document, gone: &mut Ids) -> Result<()> {
    fn keep(d: &mut Document, id: ObjectId, gone: &mut Ids, depth: usize) -> bool {
        if gone.contains(&id) {
            return false;
        }
        let Ok(x) = d.get_dictionary(id).cloned() else { return false };
        let kids = refs(d, &x, "Kids");
        if kids.is_empty() || depth > 64 {
            return true;
        }
        let states = |d: &Document, k: ObjectId| -> Vec<Vec<u8>> {
            d.get_dictionary(k).ok().and_then(|k| dict(d, dict(d, k, "AP")?, "N")).map(|n| n.iter().map(|(k, _)| k.clone()).collect()).unwrap_or_default()
        };
        let all: HashMap<ObjectId, _> = kids.iter().map(|&k| (k, states(d, k))).collect();
        let left: Vec<ObjectId> = kids.iter().copied().filter(|&k| keep(d, k, gone, depth + 1)).collect();
        if left.is_empty() {
            gone.insert(id);
            return false;
        }
        if left.len() < kids.len() {
            let Ok(f) = d.get_dictionary_mut(id) else { return false };
            f.set("Kids", left.iter().map(|&k| k.into()).collect::<Vec<Object>>());
            // A chosen radio button that is gone must not stay behind as the value.
            if let Ok(v) = f.get(b"V").and_then(Object::as_name).map(<[u8]>::to_vec) {
                if !left.iter().any(|k| all[k].contains(&v)) {
                    f.set("V", "Off");
                }
            }
        }
        true
    }
    let Some(form) = dict(d, d.catalog()?, "AcroForm").cloned() else { return Ok(()) };
    let fields: Vec<Object> = refs(d, &form, "Fields").into_iter().filter(|&f| keep(d, f, gone, 0)).map(Object::from).collect();
    let order: Vec<Object> = refs(d, &form, "CO").into_iter().filter(|f| !gone.contains(f)).map(Object::from).collect();
    if fields.is_empty() {
        d.catalog_mut()?.remove(b"AcroForm");
        return Ok(());
    }
    let mut form = form;
    form.set("Fields", fields);
    if form.has(b"CO") {
        form.set("CO", order);
    }
    d.catalog_mut()?.set("AcroForm", form);
    Ok(())
}

/// Pieces of content that were redacted: the page or form they are in, and their number.
pub(crate) type Marks = HashSet<(ObjectId, i64)>;

/// Cleans the structure tree. Parts whose content is all gone are dropped,
/// and where content was redacted, the texts that describe it are too.
/// `moved` tells which copy a page now uses instead of a form.
pub(crate) fn prune_struct(d: &mut Document, gone: &mut Ids, marks: &Marks, moved: &HashMap<(ObjectId, ObjectId), ObjectId>) -> Result<()> {
    struct Walk<'a> {
        gone: &'a mut Ids,
        marks: &'a Marks,
        moved: &'a HashMap<(ObjectId, ObjectId), ObjectId>,
        seen: Ids,
    }
    /// What is left of a child, and whether something in it was redacted.
    fn kid(d: &mut Document, w: &mut Walk, o: Object, page: Option<ObjectId>) -> (Option<Object>, bool) {
        let marked = |w: &Walk, s: Option<ObjectId>, n: &Object| s.is_some_and(|s| n.as_i64().is_ok_and(|n| w.marks.contains(&(s, n))));
        match &o {
            Object::Integer(_) => {
                let hit = marked(w, page, &o);
                (page.is_none_or(|p| !w.gone.contains(&p)).then_some(o), hit)
            }
            Object::Reference(id) => {
                let id = *id;
                if w.gone.contains(&id) || !w.seen.insert(id) {
                    return (None, false);
                }
                let Ok(x) = d.get_dictionary(id).cloned() else { return (None, false) };
                let (left, hit) = element(d, w, x, page);
                match left {
                    Some(x) => {
                        d.objects.insert(id, x.into());
                        (Some(o), hit)
                    }
                    None => {
                        w.gone.insert(id);
                        (None, hit)
                    }
                }
            }
            Object::Dictionary(x) => {
                let (left, hit) = element(d, w, x.clone(), page);
                (left.map(Object::from), hit)
            }
            _ => (None, false),
        }
    }
    fn element(d: &mut Document, w: &mut Walk, mut x: Dictionary, page: Option<ObjectId>) -> (Option<Dictionary>, bool) {
        let at = |k: &str| x.get(k.as_bytes()).and_then(Object::as_reference).ok();
        let page = at("Pg").or(page);
        if x.has_type(b"OBJR") {
            let dead = at("Obj").is_none_or(|o| w.gone.contains(&o));
            return ((!dead).then_some(x), dead);
        }
        if x.has_type(b"MCR") {
            let mcid = x.get(b"MCID").cloned().unwrap_or(Object::Null).as_i64().unwrap_or(-1);
            let mut stm = at("Stm");
            if let Some(&n) = page.zip(stm).and_then(|k| w.moved.get(&k)) {
                x.set("Stm", n);
                stm = Some(n);
            }
            let dead = page.is_some_and(|p| w.gone.contains(&p));
            return ((!dead).then_some(x), stm.or(page).is_some_and(|s| w.marks.contains(&(s, mcid))));
        }
        let had = get(d, &x, "K").cloned();
        let mut hit = false;
        if let Some(k) = had {
            // A single child can be given without a list.
            let kids = match (k, x.get(b"K")) {
                (Object::Array(a), _) => a,
                (_, Ok(k)) => vec![k.clone()],
                _ => vec![],
            };
            let n = kids.len();
            let mut left = vec![];
            for k in kids {
                let (k, h) = kid(d, w, k, page);
                left.extend(k);
                hit |= h;
            }
            if left.is_empty() && n > 0 {
                return (None, hit);
            }
            x.set("K", left);
        }
        if hit {
            ["ActualText", "Alt", "E", "T", "Phoneme"].iter().for_each(|k| drop(x.remove(k.as_bytes())));
            if get(d, &x, "A").is_some_and(|a| has_text(d, a, 0)) {
                x.remove(b"A");
            }
        }
        if page.is_some_and(|p| w.gone.contains(&p)) {
            x.remove(b"Pg");
        }
        (Some(x), hit)
    }
    let Some(root) = d.catalog()?.get(b"StructTreeRoot").and_then(Object::as_reference).ok() else { return Ok(()) };
    let Ok(mut x) = d.get_dictionary(root).cloned() else { return Ok(()) };
    let kids = match x.get(b"K") {
        Ok(Object::Array(a)) => a.clone(),
        Ok(Object::Reference(r)) => match d.get_object(*r) {
            Ok(Object::Array(a)) => a.clone(),
            _ => vec![Object::Reference(*r)],
        },
        _ => vec![],
    };
    let mut w = Walk { gone, marks, moved, seen: Ids::from([root]) };
    let left: Vec<Object> = kids.into_iter().filter_map(|k| kid(d, &mut w, k, None).0).collect();
    x.set("K", left);
    d.objects.insert(root, x.into());
    Ok(())
}
fn has_text(d: &Document, o: &Object, depth: usize) -> bool {
    match o {
        _ if depth > 6 => true,
        Object::String(..) => true,
        Object::Array(a) => a.iter().any(|o| has_text(d, o, depth + 1)),
        Object::Dictionary(x) => x.iter().any(|(_, o)| has_text(d, o, depth + 1)),
        Object::Reference(r) => d.get_object(*r).is_ok_and(|o| has_text(d, o, depth + 1)),
        _ => false,
    }
}

/// All named places in the document.
pub(crate) fn named_places(d: &Document) -> HashMap<Vec<u8>, Object> {
    fn tree(d: &Document, x: &Dictionary, out: &mut HashMap<Vec<u8>, Object>, depth: usize) {
        for p in list(d, x, "Names").chunks_exact(2) {
            if let Ok(n) = p[0].as_str() {
                out.insert(n.to_vec(), p[1].clone());
            }
        }
        if depth < 32 {
            for k in refs(d, x, "Kids") {
                if let Ok(k) = d.get_dictionary(k) {
                    tree(d, k, out, depth + 1);
                }
            }
        }
    }
    let mut out = HashMap::new();
    let Ok(c) = d.catalog() else { return out };
    if let Some(x) = dict(d, c, "Dests") {
        out.extend(x.iter().map(|(k, v)| (k.clone(), v.clone())));
    }
    if let Some(x) = dict(d, c, "Names").and_then(|n| dict(d, n, "Dests")) {
        tree(d, x, &mut out, 0);
    }
    out
}
/// The list that says where a link or bookmark goes, with names looked up.
pub(crate) fn place(d: &Document, x: &Dictionary, names: &HashMap<Vec<u8>, Object>) -> Option<Object> {
    let go = || dict(d, x, "A").filter(|a| name(d, a, "S") == "GoTo").and_then(|a| get(d, a, "D"));
    let mut o = get(d, x, "Dest").or_else(go)?.clone();
    if let Object::Name(n) | Object::String(n, _) = &o {
        o = d.dereference(names.get(n)?).ok()?.1.clone();
    }
    if let Object::Dictionary(x) = &o {
        o = get(d, x, "D")?.clone();
    }
    o.as_array().is_ok().then_some(o)
}

/// The bookmarks directly below one.
pub(crate) fn marks_under(d: &Document, x: &Dictionary) -> Vec<ObjectId> {
    let mut out = vec![];
    let mut at = x.get(b"First").and_then(Object::as_reference).ok();
    while let Some(i) = at.filter(|i| !out.contains(i)) {
        out.push(i);
        at = d.get_dictionary(i).ok().and_then(|x| x.get(b"Next").ok()?.as_reference().ok());
    }
    out
}
/// Links these bookmarks together as the children of `up`. Returns how many there are.
pub(crate) fn join_marks(d: &mut Document, up: ObjectId, kids: &[ObjectId]) -> Result<()> {
    for (i, &k) in kids.iter().enumerate() {
        let x = d.get_dictionary_mut(k)?;
        x.set("Parent", up);
        for (key, other) in [("Prev", i.checked_sub(1)), ("Next", Some(i + 1))] {
            match other.and_then(|o| kids.get(o)) {
                Some(&o) => x.set(key, o),
                None => drop(x.remove(key.as_bytes())),
            }
        }
    }
    let x = d.get_dictionary_mut(up)?;
    let open = x.get(b"Count").and_then(Object::as_i64).unwrap_or(0) >= 0;
    for (key, k) in [("First", kids.first()), ("Last", kids.last())] {
        match k {
            Some(&k) => x.set(key, k),
            None => drop(x.remove(key.as_bytes())),
        }
    }
    x.set("Count", if open { kids.len() as i64 } else { -(kids.len() as i64) });
    Ok(())
}
/// Removes bookmarks that go to pages in `gone`, unless they hold others that stay.
pub(crate) fn prune_marks(d: &mut Document, gone: &mut Ids) -> Result<()> {
    fn visit(d: &mut Document, up: ObjectId, names: &HashMap<Vec<u8>, Object>, gone: &mut Ids, depth: usize) -> Result<bool> {
        let kids = marks_under(d, d.get_dictionary(up)?);
        let mut left = vec![];
        for &k in &kids {
            let some = depth < 64 && visit(d, k, names, gone, depth + 1)?;
            let to = place(d, d.get_dictionary(k)?, names).and_then(|p| p.as_array().ok()?.first()?.as_reference().ok());
            if some || to.is_none_or(|t| !gone.contains(&t)) {
                left.push(k);
            } else {
                gone.insert(k);
            }
        }
        if left.len() < kids.len() {
            join_marks(d, up, &left)?;
        }
        Ok(!left.is_empty())
    }
    let Some(root) = d.catalog()?.get(b"Outlines").and_then(Object::as_reference).ok() else { return Ok(()) };
    if d.get_dictionary(root).is_ok() && !visit(d, root, &named_places(d), gone, 0)? {
        d.catalog_mut()?.remove(b"Outlines");
    }
    Ok(())
}

/// A number for some bytes. The same bytes always give the same one while the program runs.
pub(crate) fn sum(b: &[u8]) -> u64 {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    b.hash(&mut h);
    h.finish()
}

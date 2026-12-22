//! Adds changes behind the end of a file, which itself stays byte for byte as it was. Signatures only survive that way.
use crate::file::{dict, get, refs};
use anyhow::{bail, Context, Result};
use lopdf::{Dictionary, Document, IncrementalDocument, LoadOptions, Object, ObjectId, Stream};

/// Reads a file that is signed or about to be, also if it is protected.
pub(crate) fn load(bytes: &[u8], password: &str) -> Result<Document> {
    const WHY: &str = "This file is built in a way that cannot be read here.";
    let mut d = Document::load_mem_with_options(bytes, LoadOptions::with_password(password)).context(WHY)?;
    if d.is_encrypted() {
        bail!(WHY);
    }
    // A list of contents does not always name itself, but the number it has is taken all the same.
    if let Ok(n @ 1..=8_388_608) = d.trailer.get(b"Size").and_then(|n| n.as_i64()) {
        d.max_id = d.max_id.max(n as u32 - 1);
    }
    Ok(d)
}

/// Changes a file by adding only the objects that `edit` changes or makes.
pub(crate) fn append<T>(bytes: &[u8], password: &str, edit: impl FnOnce(&mut Document) -> Result<T>) -> Result<(Vec<u8>, T)> {
    let old = load(bytes, password)?;
    if old.xref_start == 0 || old.xref_recovery.is_some() {
        bail!("The list of contents of this file is damaged, so nothing can be added without breaking its signatures.");
    }
    let mut new = old.clone();
    let v = edit(&mut new)?;
    let changed = |id: &ObjectId, o: &Object| old.objects.get(id).is_none_or(|p| !same(p, o));
    let objects = new.objects.iter().filter(|(id, o)| changed(id, o)).map(|(id, o)| (*id, o.clone())).collect();
    let mut inc = IncrementalDocument::create_from(bytes.to_vec(), old);
    let add = &mut inc.new_document;
    add.objects = objects;
    add.max_id = new.max_id;
    for k in [&b"Root"[..], b"Info"] {
        if let Ok(v) = new.trailer.get(k) {
            add.trailer.set(k, v.clone());
        }
    }
    // The second half of the identifier tells the versions of a file apart.
    if let Ok(Object::Array(id)) = add.trailer.get(b"ID").cloned() {
        let mut fresh = vec![0; 16];
        getrandom::fill(&mut fresh).map_err(|e| anyhow::anyhow!("No random numbers: {e}"))?;
        add.trailer.set("ID", vec![id[0].clone(), Object::String(fresh, lopdf::StringFormat::Hexadecimal)]);
    }
    let mut out = vec![];
    inc.save_to(&mut out).context("The change could not be added to the file.")?;
    Ok((out, v))
}

/// Whether two objects mean the same. Programs write numbers and strings in different ways.
pub(crate) fn same(a: &Object, b: &Object) -> bool {
    let num = |o: &Object| match o {
        Object::Integer(i) => Some(*i as f64),
        Object::Real(r) => Some(*r),
        _ => None,
    };
    let dicts = |a: &Dictionary, b: &Dictionary, skip: &[&[u8]]| {
        let part = |x: &Dictionary, y: &Dictionary| x.iter().all(|(k, v)| skip.contains(&&k[..]) || v.is_null() || y.get(k).is_ok_and(|w| same(v, w)));
        part(a, b) && b.iter().all(|(k, v)| skip.contains(&&k[..]) || v.is_null() || a.has(k))
    };
    match (a, b) {
        (Object::String(a, _), Object::String(b, _)) => a == b,
        (Object::Array(a), Object::Array(b)) => a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b)),
        (Object::Dictionary(a), Object::Dictionary(b)) => dicts(a, b, &[]),
        (Object::Stream(a), Object::Stream(b)) => same_data(a, b).is_some_and(|skip| dicts(&a.dict, &b.dict, skip)),
        _ => match (num(a), num(b)) {
            (Some(x), Some(y)) => (x - y).abs() <= 1e-5 * x.abs().max(1.0),
            _ => a == b,
        },
    }
}

/// The keys that do not matter for comparing two streams, if their data is the same. Programs compress data that was not.
pub(crate) fn same_data(a: &Stream, b: &Stream) -> Option<&'static [&'static [u8]]> {
    if a.content == b.content && a.dict.get(b"Filter").ok() == b.dict.get(b"Filter").ok() {
        return Some(&[b"Length"]);
    }
    let plain = |s: &Stream| if s.dict.has(b"Filter") { s.decompressed_content().ok() } else { Some(s.content.clone()) };
    (plain(a)? == plain(b)?).then_some(&[b"Length", b"Filter", b"DecodeParms"])
}

/// Everything that these objects lead to.
pub(crate) fn reach(d: &Document, from: &Object) -> crate::file::Ids {
    let (mut seen, mut todo) = (crate::file::Ids::new(), vec![from]);
    while let Some(o) = todo.pop() {
        match o {
            Object::Reference(r) if seen.insert(*r) => todo.extend(d.objects.get(r)),
            Object::Array(a) => todo.extend(a),
            Object::Dictionary(x) | Object::Stream(Stream { dict: x, .. }) => todo.extend(x.iter().map(|(_, v)| v)),
            _ => {}
        }
    }
    seen
}

/// A field for a signature.
#[derive(Clone, Debug)]
pub(crate) struct SigField {
    pub id: ObjectId,
    pub name: String,
    /// The signature, once there is one.
    pub value: Option<Dictionary>,
    /// Where it shows on pages. That can be the field itself.
    pub widgets: Vec<ObjectId>,
}

pub(crate) fn words(o: &Object) -> String {
    lopdf::decode_text_string(o).unwrap_or_default()
}
/// All fields for signatures, and also signatures on pages that the form does not list.
pub(crate) fn sig_fields(d: &Document) -> Vec<SigField> {
    let mut out: Vec<SigField> = vec![];
    each_field(d, &mut |f| {
        if f.kind == b"Sig" {
            out.push(SigField { id: f.id, name: f.name.clone(), value: f.value.as_ref().and_then(|v| d.dereference(v).ok()?.1.as_dict().ok().cloned()), widgets: f.widgets.clone() });
        }
    });
    let known: Vec<ObjectId> = out.iter().flat_map(|f| f.widgets.iter().copied().chain([f.id])).collect();
    for p in d.page_iter() {
        let Ok(p) = d.get_dictionary(p) else { continue };
        for a in refs(d, p, "Annots") {
            let Ok(x) = d.get_dictionary(a) else { continue };
            if crate::file::name(d, x, "FT") == "Sig" && !known.contains(&a) && !out.iter().any(|f| f.id == a) {
                out.push(SigField { id: a, name: get(d, x, "T").map(words).unwrap_or_default(), value: dict(d, x, "V").cloned(), widgets: vec![a] });
            }
        }
    }
    out
}

pub(crate) struct AnyField {
    pub id: ObjectId,
    pub name: String,
    pub kind: Vec<u8>,
    pub value: Option<Object>,
    pub widgets: Vec<ObjectId>,
}
/// Goes through the fields of the form, with what they inherit from the fields above them.
pub(crate) fn each_field(d: &Document, f: &mut dyn FnMut(&AnyField)) {
    fn walk(d: &Document, id: ObjectId, up: (&str, &[u8], Option<&Object>), seen: &mut crate::file::Ids, f: &mut dyn FnMut(&AnyField)) {
        let Ok(x) = d.get_dictionary(id) else { return };
        if !seen.insert(id) || seen.len() > 200_000 {
            return;
        }
        let own = get(d, x, "T").map(words);
        let name = match own {
            Some(t) if up.0.is_empty() => t,
            Some(t) => format!("{}.{t}", up.0),
            None => up.0.to_owned(),
        };
        let kind = get(d, x, "FT").and_then(|o| o.as_name().ok()).unwrap_or(up.1);
        let value = x.get(b"V").ok().filter(|v| !v.is_null()).or(up.2);
        // Children with a name are fields of their own, the others are places where this one shows.
        let (fields, places): (Vec<_>, Vec<_>) = refs(d, x, "Kids").into_iter().partition(|k| d.get_dictionary(*k).is_ok_and(|k| k.has(b"T")));
        if fields.is_empty() {
            let widgets = if places.is_empty() { vec![id] } else { places };
            f(&AnyField { id, name, kind: kind.to_vec(), value: value.cloned(), widgets });
        } else {
            fields.into_iter().for_each(|k| walk(d, k, (&name, kind, value), seen, f));
        }
    }
    let Some(form) = d.catalog().ok().and_then(|c| dict(d, c, "AcroForm")) else { return };
    let mut seen = crate::file::Ids::new();
    refs(d, form, "Fields").into_iter().for_each(|k| walk(d, k, ("", b"", None), &mut seen, f));
}
/// The change limit that a certifying signature sets: 1 nothing, 2 filling in and signing, 3 also comments.
pub(crate) fn limit(d: &Document, sig: &Dictionary) -> Option<u8> {
    crate::file::list(d, sig, "Reference").iter().find_map(|r| {
        let r = d.dereference(r).ok()?.1.as_dict().ok()?;
        (crate::file::name(d, r, "TransformMethod") == "DocMDP").then(|| dict(d, r, "TransformParams").and_then(|p| get(d, p, "P")?.as_i64().ok()).unwrap_or(2).clamp(1, 3) as u8)
    })
}

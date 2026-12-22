//! The form inside the file: its tree of fields, their names, and where each one shows on the pages.
use crate::file::{dict, get, list, own, refs, Ids};
use crate::Result;
use anyhow::{bail, Context};
use lopdf::{decode_text_string, dictionary, text_string, Dictionary, Document, Object, ObjectId};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU32, Ordering};

/// Bits of a field's /Ff entry.
pub(crate) const READONLY: i64 = 1;
pub(crate) const REQUIRED: i64 = 1 << 1;
pub(crate) const MULTILINE: i64 = 1 << 12;
pub(crate) const PASSWORD: i64 = 1 << 13;
pub(crate) const KEEP_ONE: i64 = 1 << 14;
pub(crate) const RADIO: i64 = 1 << 15;
pub(crate) const PUSH: i64 = 1 << 16;
pub(crate) const COMBO: i64 = 1 << 17;
pub(crate) const EDIT: i64 = 1 << 18;
pub(crate) const SEVERAL: i64 = 1 << 21;
pub(crate) const COMB: i64 = 1 << 24;

/// The colour that lies over fields on the screen, as blue, green and red. It is never part of the file.
pub(crate) static TINT: AtomicU32 = AtomicU32::new(0xFFE6D9);
pub(crate) const NO_TINT: u32 = u32::MAX;
/// Chooses the colour that shows where fields are, or none.
pub fn set_field_tint(color: Option<[u8; 3]>) {
    TINT.store(color.map_or(NO_TINT, |[r, g, b]| u32::from_be_bytes([0, b, g, r])), Ordering::Relaxed);
}

/// Bits of the /F entry of a place, which say where it is seen.
pub(crate) const HIDDEN: i64 = 1 << 1;
pub(crate) const PRINTS: i64 = 1 << 2;
pub(crate) const NO_VIEW: i64 = 1 << 5;
/// It cannot be moved or deleted, and what is in it may still be changed.
pub(crate) const LOCKED: i64 = 1 << 7;

/// Marks the hidden fields that a difference needs, with the field that they belong to.
pub(crate) const PART_OF: &str = "QuillfoldPartOf";

/// One place where a field shows: the page, the number in that page's list of annotations, and the object.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Place {
    pub page: usize,
    pub at: usize,
    pub id: ObjectId,
}
#[derive(Clone, Debug)]
pub(crate) struct Node {
    pub id: ObjectId,
    pub name: String,
    pub places: Vec<Place>,
}

/// The text of a string, in whichever way it is stored.
pub(crate) fn text(o: &Object) -> String {
    match o {
        Object::String(b, _) => decode_text_string(o).unwrap_or_else(|_| String::from_utf8_lossy(b).into()),
        Object::Name(n) => String::from_utf8_lossy(n).into(),
        _ => String::new(),
    }
}
pub(crate) fn text_of(d: &Document, x: &Dictionary, key: &str) -> String {
    match get(d, x, key) {
        // Long values may be kept in a stream.
        Some(Object::Stream(s)) => text(&Object::string_literal(s.get_plain_content().unwrap_or_default())),
        Some(o) => text(o),
        None => String::new(),
    }
}
pub(crate) fn int(d: &Document, x: &Dictionary, key: &str) -> i64 {
    get(d, x, key).and_then(|o| o.as_i64().ok()).unwrap_or(0)
}
/// Left, bottom, right, top.
pub(crate) fn rect(d: &Document, x: &Dictionary) -> Option<[f32; 4]> {
    numbers(d, x, "Rect")
}
/// Left, bottom, right, top.
pub(crate) fn numbers(d: &Document, x: &Dictionary, key: &str) -> Option<[f32; 4]> {
    let v: Vec<f32> = list(d, x, key).iter().filter_map(|n| d.dereference(n).ok()?.1.as_float().ok()).collect();
    let q = <[f32; 4]>::try_from(v).ok()?;
    Some([q[0].min(q[2]), q[1].min(q[3]), q[0].max(q[2]), q[1].max(q[3])])
}
pub(crate) fn node<'a>(d: &'a Document, id: ObjectId) -> Option<&'a Dictionary> {
    d.get_dictionary(id).ok()
}

/// Gives every annotation and every field an object of its own, so that each can be pointed at.
pub(crate) fn tidy(d: &mut Document) -> Result<()> {
    let split = |d: &mut Document, all: Vec<Object>| -> Option<Vec<Object>> {
        all.iter().any(|o| o.as_dict().is_ok()).then(|| all.into_iter().map(|o| if o.as_dict().is_ok() { d.add_object(o).into() } else { o }).collect())
    };
    for p in d.page_iter().collect::<Vec<_>>() {
        let all = list(d, d.get_dictionary(p)?, "Annots");
        if let Some(new) = split(d, all) {
            d.get_dictionary_mut(p)?.set("Annots", new);
        }
    }
    if let Some(form) = dict(d, d.catalog()?, "AcroForm").cloned() {
        let all = list(d, &form, "Fields");
        if let Some(new) = split(d, all) {
            let mut form = form;
            form.set("Fields", new);
            d.catalog_mut()?.set("AcroForm", form);
        }
    }
    Ok(())
}

/// All fields that hold a value, in the order of the form.
pub(crate) fn nodes(d: &Document) -> Vec<Node> {
    struct Walk<'a> {
        d: &'a Document,
        places: HashMap<ObjectId, Vec<Place>>,
        seen: Ids,
        out: Vec<Node>,
    }
    fn visit(w: &mut Walk, id: ObjectId, up: &str, depth: usize) {
        let Some(x) = node(w.d, id) else { return };
        if depth > 64 || !w.seen.insert(id) {
            return;
        }
        let part = text_of(w.d, x, "T");
        let name = if up.is_empty() || part.is_empty() { format!("{up}{part}") } else { format!("{up}.{part}") };
        let kids = refs(w.d, x, "Kids");
        let (fields, widgets): (Vec<_>, Vec<_>) = kids.into_iter().partition(|&k| node(w.d, k).is_some_and(|k| k.has(b"T")));
        if fields.is_empty() || !widgets.is_empty() {
            let mut at: Vec<ObjectId> = widgets;
            if at.is_empty() {
                at.push(id);
            }
            let places = at.iter().flat_map(|k| w.places.get(k).cloned().unwrap_or_default()).collect();
            w.out.push(Node { id, name: name.clone(), places });
        }
        fields.into_iter().for_each(|k| visit(w, k, &name, depth + 1));
    }
    let mut places: HashMap<ObjectId, Vec<Place>> = HashMap::new();
    for (page, p) in d.page_iter().enumerate() {
        let Some(x) = node(d, p) else { continue };
        for (at, o) in list(d, x, "Annots").iter().enumerate() {
            let Ok(id) = o.as_reference() else { continue };
            if node(d, id).is_some_and(|a| crate::file::name(d, a, "Subtype") == "Widget") {
                places.entry(id).or_default().push(Place { page, at, id });
            }
        }
    }
    let mut w = Walk { d, places, seen: Ids::new(), out: vec![] };
    if let Some(form) = d.catalog().ok().and_then(|c| dict(d, c, "AcroForm")) {
        refs(d, form, "Fields").into_iter().for_each(|f| visit(&mut w, f, "", 0));
    }
    w.out
}
/// Whether this field only helps another one to calculate.
pub(crate) fn helper(d: &Document, id: ObjectId) -> bool {
    node(d, id).is_some_and(|x| x.has(PART_OF.as_bytes()))
}

/// An entry of a field, or what it takes over from the fields above it and from the form.
pub(crate) fn inherited(d: &Document, id: ObjectId, key: &str) -> Option<Object> {
    let mut at = node(d, id)?;
    for _ in 0..64 {
        if let Some(v) = get(d, at, key) {
            return Some(v.clone());
        }
        let Some(up) = at.get(b"Parent").ok().and_then(|p| p.as_reference().ok()).and_then(|p| node(d, p)) else { break };
        at = up;
    }
    matches!(key, "DA" | "Q").then(|| get(d, dict(d, d.catalog().ok()?, "AcroForm")?, key).cloned()).flatten()
}
pub(crate) fn flags(d: &Document, id: ObjectId) -> i64 {
    inherited(d, id, "Ff").and_then(|o| o.as_i64().ok()).unwrap_or(0)
}
/// text, barcode, check, radio, button, picture, combo, list, signature, or nothing if it is not known.
pub(crate) fn kind(d: &Document, id: ObjectId) -> &'static str {
    let f = flags(d, id);
    match inherited(d, id, "FT").as_ref().and_then(|o| o.as_name().ok()) {
        Some(b"Tx") if crate::barcode::is(d, id) => "barcode",
        Some(b"Tx") => "text",
        Some(b"Btn") if f & PUSH != 0 => {
            // A button that shows only a picture is a place for one.
            let first = node(d, id).filter(|x| !x.has(b"MK")).and_then(|x| refs(d, x, "Kids").first().copied()).unwrap_or(id);
            let only = node(d, first).and_then(|x| dict(d, x, "MK")).is_some_and(|m| int(d, m, "TP") == 1);
            if only { "picture" } else { "button" }
        }
        Some(b"Btn") if f & RADIO != 0 => "radio",
        Some(b"Btn") => "check",
        Some(b"Ch") if f & COMBO != 0 => "combo",
        Some(b"Ch") => "list",
        Some(b"Sig") => "signature",
        _ => "",
    }
}
/// What a tick box or radio button is called when it is on.
pub(crate) fn on_state(d: &Document, widget: ObjectId) -> Option<String> {
    let ap = dict(d, node(d, widget)?, "AP")?;
    ["N", "D"].iter().filter_map(|k| get(d, ap, k)?.as_dict().ok()).flat_map(|n| n.iter()).map(|(k, _)| k).find(|k| *k != b"Off").map(|k| String::from_utf8_lossy(k).into())
}
/// The choices of a list: what is stored, and what is shown.
pub(crate) fn options(d: &Document, id: ObjectId) -> Vec<(String, String)> {
    let Some(Object::Array(a)) = inherited(d, id, "Opt") else { return vec![] };
    a.iter()
        .filter_map(|o| match d.dereference(o).ok()?.1 {
            Object::Array(p) => {
                let t = |i: usize| p.get(i).and_then(|o| d.dereference(o).ok()).map(|o| text(o.1)).unwrap_or_default();
                Some((t(0), if p.len() > 1 { t(1) } else { t(0) }))
            }
            o => Some((text(o), text(o))),
        })
        .collect()
}

// ---- Changes to the form

/// The form as something of its own that can be changed. Put it back with `set_form`.
pub(crate) fn form(d: &Document) -> Dictionary {
    d.catalog().ok().and_then(|c| dict(d, c, "AcroForm")).cloned().unwrap_or_default()
}
pub(crate) fn set_form(d: &mut Document, form: Dictionary) -> Result<()> {
    match d.catalog()?.get(b"AcroForm").and_then(Object::as_reference) {
        Ok(id) => drop(d.objects.insert(id, form.into())),
        Err(_) => {
            let id = d.add_object(form);
            d.catalog_mut()?.set("AcroForm", id);
        }
    }
    Ok(())
}
/// Makes sure that there is a form that fields can be added to, and that no second copy of it contradicts the change.
pub(crate) fn ensure_form(d: &mut Document) -> Result<()> {
    let mut f = form(d);
    let old = f.clone();
    if f.has(b"XFA") {
        if list(d, &f, "Fields").is_empty() {
            bail!("This form is made in a special way (XFA) that only Adobe programs can change.");
        }
        f.remove(b"XFA");
    }
    if !f.has(b"Fields") {
        f.set("Fields", Object::Array(vec![]));
    }
    if !f.has(b"DA") {
        f.set("DA", Object::string_literal("/Helv 0 Tf 0 g"));
    }
    if f != old {
        set_form(d, f)?;
    }
    standard_font(d, "Helvetica").map(drop)
}
/// A font that every reader has, from the fonts of the form. Adds it if needed. Returns its name there.
pub(crate) fn standard_font(d: &mut Document, base: &str) -> Result<(String, ObjectId)> {
    let mut f = form(d);
    let fonts = dict(d, &f, "DR").and_then(|r| dict(d, r, "Font")).cloned().unwrap_or_default();
    for (k, v) in fonts.iter() {
        let Ok(id) = v.as_reference() else { continue };
        let fits = node(d, id).is_some_and(|x| crate::file::name(d, x, "BaseFont") == base && crate::file::name(d, x, "Subtype") == "Type1" && crate::file::name(d, x, "Encoding") == "WinAnsiEncoding");
        if fits {
            return Ok((String::from_utf8_lossy(k).into(), id));
        }
    }
    let short = base.split('-').next().unwrap_or(base).get(..4).unwrap_or("Font").to_owned() + if base.contains("Bold") { "Bo" } else { "" } + if base.ends_with("lique") || base.ends_with("Italic") { "It" } else { "" };
    let name = std::iter::once(short.clone()).chain((2..).map(|n| format!("{short}{n}"))).find(|n| !fonts.has(n.as_bytes())).unwrap();
    let id = d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => base, "Encoding" => "WinAnsiEncoding" });
    let res = own(d, &mut f, "DR");
    own(d, res, "Font").set(name.clone(), id);
    set_form(d, f)?;
    Ok((name, id))
}

/// Checks a name that somebody typed.
pub(crate) fn check_name(name: &str) -> Result<()> {
    if name.trim().is_empty() || name.split('.').any(|p| p.trim().is_empty()) {
        bail!("A field needs a name. A dot in it separates a group from the name in the group.");
    }
    if name.chars().any(char::is_control) || name.len() > 400 {
        bail!("This name cannot be used.");
    }
    Ok(())
}
/// The name itself, or with a number behind it if it is taken.
pub(crate) fn free_name(want: &str, taken: &dyn Fn(&str) -> bool) -> String {
    if !taken(want) {
        return want.into();
    }
    let stem = want.trim_end_matches(|c: char| c.is_ascii_digit()).trim_end();
    let stem = if stem.is_empty() || stem.ends_with('.') { want } else { stem };
    (2..).map(|n| format!("{stem} {n}")).find(|n| !taken(n)).unwrap()
}
/// Whether a name is in use, for a field or for a group of fields.
pub(crate) fn used<'a>(names: impl IntoIterator<Item = &'a String>, name: &str) -> bool {
    names.into_iter().any(|n| n.strip_prefix(name).is_some_and(|r| r.is_empty() || r.starts_with('.')))
}
/// Puts a field into the form under its full name. Groups in the name are made if they are missing.
pub(crate) fn attach(d: &mut Document, id: ObjectId, name: &str) -> Result<()> {
    check_name(name)?;
    let parts: Vec<&str> = name.split('.').collect();
    let (last, groups) = parts.split_last().context("no name")?;
    let mut up: Option<ObjectId> = None;
    for g in groups {
        let here = match up {
            Some(u) => refs(d, d.get_dictionary(u)?, "Kids"),
            None => refs(d, &form(d), "Fields"),
        };
        let found = here.iter().copied().find(|&k| node(d, k).is_some_and(|x| text_of(d, x, "T") == *g));
        let next = match found {
            Some(k) => {
                let x = d.get_dictionary(k)?;
                let holds = !x.has(b"Kids") || refs(d, x, "Kids").iter().any(|&k| node(d, k).is_some_and(|k| !k.has(b"T")));
                if holds {
                    bail!("“{g}” is already the name of a field, so it cannot be a group too.");
                }
                k
            }
            None => {
                let k = d.add_object(dictionary! { "T" => text_string(g), "Kids" => Object::Array(vec![]) });
                hang(d, k, up)?;
                k
            }
        };
        up = Some(next);
    }
    let here = match up {
        Some(u) => refs(d, d.get_dictionary(u)?, "Kids"),
        None => refs(d, &form(d), "Fields"),
    };
    if here.iter().any(|&k| node(d, k).is_some_and(|x| text_of(d, x, "T") == *last)) {
        bail!("There already is a group of fields called “{name}”.");
    }
    d.get_dictionary_mut(id)?.set("T", text_string(last));
    hang(d, id, up)
}
fn hang(d: &mut Document, id: ObjectId, up: Option<ObjectId>) -> Result<()> {
    match up {
        Some(u) => {
            let mut kids = list(d, d.get_dictionary(u)?, "Kids");
            kids.push(id.into());
            d.get_dictionary_mut(u)?.set("Kids", kids);
            d.get_dictionary_mut(id)?.set("Parent", u);
        }
        None => {
            let mut f = form(d);
            let mut all = list(d, &f, "Fields");
            all.push(id.into());
            f.set("Fields", all);
            set_form(d, f)?;
            d.get_dictionary_mut(id)?.remove(b"Parent");
        }
    }
    Ok(())
}
/// Takes a field out of its place in the form, with everything that it took over from there.
pub(crate) fn detach(d: &mut Document, id: ObjectId) -> Result<()> {
    for key in ["FT", "Ff", "V", "DV", "DA", "Q", "MaxLen", "Opt"] {
        if !d.get_dictionary(id)?.has(key.as_bytes()) {
            if let Some(v) = inherited(d, id, key) {
                d.get_dictionary_mut(id)?.set(key, v);
            }
        }
    }
    let mut child = id;
    let mut up = d.get_dictionary(id)?.get(b"Parent").and_then(Object::as_reference).ok();
    for _ in 0..64 {
        let is = |o: &Object| o.as_reference().ok() == Some(child);
        let Some(u) = up else {
            let mut f = form(d);
            let mut all = list(d, &f, "Fields");
            all.retain(|o| !is(o));
            f.set("Fields", all);
            return set_form(d, f);
        };
        let mut kids = list(d, d.get_dictionary(u)?, "Kids");
        kids.retain(|o| !is(o));
        let empty = kids.is_empty();
        d.get_dictionary_mut(u)?.set("Kids", kids);
        if !empty {
            break;
        }
        // A group with nothing left in it goes too.
        child = u;
        up = d.get_dictionary(u)?.get(b"Parent").and_then(Object::as_reference).ok();
    }
    Ok(())
}

/// Entries that belong to one place of a field, not to its value.
const PLACE_KEYS: [&str; 17] = ["Type", "Subtype", "Rect", "P", "NM", "M", "F", "AP", "AS", "Border", "C", "StructParent", "H", "MK", "A", "BS", "OC"];
/// Separates a field from the only place where it shows, so that it can show in more places.
/// The place keeps its object, because the page points at it. Returns the object of the field.
pub(crate) fn split(d: &mut Document, id: ObjectId) -> Result<ObjectId> {
    let x = d.get_dictionary(id)?.clone();
    if x.has(b"Kids") {
        return Ok(id);
    }
    let (mut field, mut place) = (Dictionary::new(), Dictionary::new());
    for (k, v) in x.iter() {
        let own = PLACE_KEYS.iter().any(|p| p.as_bytes() == &k[..]);
        if own || k == b"DA" || k == b"Q" {
            place.set(k.clone(), v.clone());
        }
        if !own {
            field.set(k.clone(), v.clone());
        }
    }
    field.set("Kids", vec![Object::Reference(id)]);
    let new = d.add_object(field);
    place.set("Parent", new);
    // Whatever listed the field now lists its new object: the form, the group above it, and the order of calculation.
    let turn = |all: Vec<Object>| -> Vec<Object> { all.into_iter().map(|o| if o.as_reference().ok() == Some(id) { new.into() } else { o }).collect() };
    if let Ok(up) = x.get(b"Parent").and_then(Object::as_reference) {
        let kids = turn(list(d, d.get_dictionary(up)?, "Kids"));
        d.get_dictionary_mut(up)?.set("Kids", kids);
    }
    let mut f = form(d);
    for key in ["Fields", "CO"] {
        if f.has(key.as_bytes()) {
            let all = turn(list(d, &f, key));
            f.set(key, all);
        }
    }
    set_form(d, f)?;
    for o in d.objects.values_mut() {
        if let Object::Dictionary(o) = o {
            if o.get(PART_OF.as_bytes()).and_then(Object::as_reference).ok() == Some(id) {
                o.set(PART_OF, new);
            }
        }
    }
    d.objects.insert(id, place.into());
    Ok(new)
}

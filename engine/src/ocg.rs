//! The layers of a document: listing and changing them, and showing pages with some of them switched on or off.
use crate::layers::{drop_nulls, Layers};
use crate::surgery::{page_bytes, resources, scan, sub};
use crate::{file::*, graphics, graphics::Change, lock, Doc, Raw};
use anyhow::{bail, Context, Result};
use lopdf::{dictionary, text_string, Dictionary, Document, Object, ObjectId, Stream};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::rc::Rc;

/// A layer, or a heading over some of them, which has no number.
#[derive(Serialize, Clone, Debug, Default)]
pub struct Layer {
    pub id: Option<u32>,
    pub name: String,
    pub kids: Vec<Layer>,
    /// Whether it shows now, and whether it does when the file is opened.
    pub on: bool,
    pub opens: bool,
    /// The author does not want it to be switched.
    pub locked: bool,
    /// Whether it is printed and exported. None: whenever it shows.
    pub print: Option<bool>,
    pub export: Option<bool>,
}
/// What to change about a layer. What is left out stays.
#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct LayerChange {
    pub name: Option<String>,
    pub opens: Option<bool>,
    pub locked: Option<bool>,
    /// yes, no, or as shown.
    pub print: Option<String>,
    pub export: Option<String>,
}

/// The document as it is drawn with these layers, made once for each revision.
pub(crate) struct Face {
    rev: u64,
    raw: Raw,
}
/// Layers that were switched for looking only, and what comes of that.
#[derive(Default)]
pub(crate) struct Seen {
    pub switched: BTreeMap<u32, bool>,
    /// PDFium decides otherwise about some layers than the file asks for, so pages are drawn from a copy.
    odd: Option<(u64, bool)>,
    face: Option<Face>,
}

const GONE: &str = "This layer is no longer there.";

fn props(f: &Document) -> Option<&Dictionary> {
    dict(f, f.catalog().ok()?, "OCProperties")
}
/// All layers of the file.
fn groups(f: &Document) -> Vec<ObjectId> {
    let mut seen = Ids::new();
    props(f).map(|oc| refs(f, oc, "OCGs")).unwrap_or_default().into_iter().filter(|r| f.get_dictionary(*r).is_ok() && seen.insert(*r)).collect()
}
fn usage(f: &Document, id: ObjectId, kind: &str) -> Option<bool> {
    let u = dict(f, f.get_dictionary(id).ok()?, "Usage")?;
    let v = name(f, dict(f, u, kind)?, &format!("{kind}State"));
    (!v.is_empty()).then(|| v != "OFF")
}
/// The layers that an event switches by what they say about themselves.
fn automatic(f: &Document, event: &str) -> Ids {
    let Some(d) = props(f).and_then(|oc| dict(f, oc, "D")) else { return Ids::new() };
    let all = list(f, d, "AS");
    let all = all.iter().filter_map(|a| f.dereference(a).ok()?.1.as_dict().ok());
    all.filter(|a| name(f, a, "Event") == event && list(f, a, "Category").iter().any(|c| c.as_name().is_ok_and(|n| n == event.as_bytes()))).flat_map(|a| refs(f, a, "OCGs")).collect()
}
/// The layers that do not show when the file is opened.
fn closed(f: &Document) -> Ids {
    let mut off = Layers::of(f).off;
    for id in automatic(f, "View") {
        match usage(f, id, "View") {
            Some(true) => drop(off.remove(&id)),
            Some(false) => drop(off.insert(id)),
            None => {}
        }
    }
    off
}
/// Changes the list of layers, wherever the file keeps it.
fn with_props<T>(f: &mut Document, change: impl FnOnce(&mut Document, &mut Dictionary) -> T) -> Result<T> {
    let mut cat = f.catalog()?.clone();
    let mut oc = std::mem::take(own(f, &mut cat, "OCProperties"));
    let mut d = std::mem::take(own(f, &mut oc, "D"));
    for k in ["Order", "OFF", "ON", "Locked", "RBGroups", "AS"] {
        if d.has(k.as_bytes()) {
            let v = list(f, &d, k);
            d.set(k, v);
        }
    }
    let all = list(f, &oc, "OCGs");
    oc.set("OCGs", all);
    oc.set("D", d);
    let v = change(f, &mut oc);
    f.catalog_mut()?.set("OCProperties", oc);
    Ok(v)
}
fn conf(oc: &mut Dictionary) -> &mut Dictionary {
    oc.get_mut(b"D").unwrap().as_dict_mut().unwrap()
}
/// Puts a layer into a list of the configuration, or takes it out.
fn mention(d: &mut Dictionary, key: &str, id: ObjectId, yes: bool) {
    let mut v = d.get(key.as_bytes()).and_then(Object::as_array).cloned().unwrap_or_default();
    v.retain(|o| o.as_reference().ok() != Some(id));
    if yes {
        v.push(id.into());
    }
    if v.is_empty() { drop(d.remove(key.as_bytes())) } else { d.set(key, v) }
}
fn set_opens(d: &mut Dictionary, id: ObjectId, on: bool) {
    let base_off = d.get(b"BaseState").is_ok_and(|b| b.as_name().is_ok_and(|n| n == b"OFF"));
    mention(d, "OFF", id, !on);
    mention(d, "ON", id, on && base_off);
}
/// Takes layers out of the tree. What was under one of them moves up to its place.
fn untie(a: &[Object], f: &Document, gone: &Ids) -> Vec<Object> {
    let mut out: Vec<Object> = vec![];
    let mut lost = false;
    for o in a {
        match f.dereference(o).map(|o| o.1) {
            Ok(Object::Array(kids)) => {
                let kids = untie(kids, f, gone);
                if std::mem::take(&mut lost) { out.extend(kids) } else if !kids.is_empty() { out.push(kids.into()) }
            }
            _ => {
                lost = o.as_reference().is_ok_and(|r| gone.contains(&r));
                if !lost {
                    out.push(o.clone());
                }
            }
        }
    }
    out
}
/// Forgets layers whose content is taken care of.
fn drop_groups(f: &mut Document, gone: &Ids) -> Result<()> {
    with_props(f, |f, oc| {
        let d = conf(oc);
        let order = d.get(b"Order").and_then(Object::as_array).map(|a| untie(a, f, gone));
        if let Ok(o) = order {
            d.set("Order", o);
        }
    })?;
    purge(f, gone);
    with_props(f, |_, oc| {
        oc.iter_mut().for_each(|(_, o)| drop_nulls(o));
        // A rule that names no layer any more, or a choice of one, says nothing.
        if let Ok(Object::Array(a)) = conf(oc).get_mut(b"RBGroups") {
            a.retain(|g| g.as_array().is_ok_and(|g| g.len() > 1));
        }
        if let Ok(Object::Array(a)) = conf(oc).get_mut(b"AS") {
            a.retain(|g| g.as_dict().is_ok_and(|g| g.get(b"OCGs").and_then(Object::as_array).is_ok_and(|g| !g.is_empty())));
        }
    })
}
/// Changes every mention of a layer in the pages, but not in the list of layers.
fn each_mention(f: &mut Document, change: &mut dyn FnMut(&mut Object)) -> Result<()> {
    let list = f.catalog_mut()?.remove(b"OCProperties");
    let holder = list.as_ref().and_then(|o| o.as_reference().ok());
    fn walk(o: &mut Object, change: &mut dyn FnMut(&mut Object)) {
        change(o);
        match o {
            Object::Array(a) => a.iter_mut().for_each(|o| walk(o, change)),
            Object::Dictionary(x) => x.iter_mut().for_each(|(_, o)| walk(o, change)),
            Object::Stream(s) => s.dict.iter_mut().for_each(|(_, o)| walk(o, change)),
            _ => {}
        }
    }
    f.objects.iter_mut().filter(|(id, _)| Some(**id) != holder).for_each(|(_, o)| walk(o, change));
    if let Some(l) = list {
        f.catalog_mut()?.set("OCProperties", l);
    }
    Ok(())
}

/// Takes the marks of these layers off content and off whole objects, which then always show.
fn unlayer(f: &mut Document, gone: &Ids, pages: &[ObjectId]) -> Result<()> {
    // A rule over several layers goes on with those that stay.
    let rules: Vec<ObjectId> = f.objects.iter().filter(|(_, o)| o.as_dict().is_ok_and(|x| x.has_type(b"OCMD"))).map(|(&id, _)| id).collect();
    let mut free = gone.clone();
    for id in rules {
        let x = f.get_dictionary(id)?;
        let of = match x.get(b"OCGs") {
            Ok(Object::Reference(r)) if f.get_dictionary(*r).is_ok() => vec![*r],
            _ => refs(f, x, "OCGs"),
        };
        if !of.is_empty() && of.iter().all(|r| gone.contains(r)) {
            free.insert(id);
        }
    }
    let layered = |f: &Document, o: &Object| match o {
        Object::Reference(r) => free.contains(r),
        // A rule can also stand where it is used.
        Object::Dictionary(x) if x.has_type(b"OCMD") => { let of = refs(f, x, "OCGs"); !of.is_empty() && of.iter().all(|r| gone.contains(r)) }
        _ => false,
    };
    let bare = |f: &Document, s: &[u8], res: &Dictionary| -> Option<Vec<u8>> {
        let list = sub(f, res, b"Properties");
        let (mut open, mut out, mut at, mut some) = (vec![], vec![], 0, false);
        for op in scan(s) {
            let cut = match op.name.as_slice() {
                b"BMC" => { open.push(false); false }
                b"BDC" => {
                    let hit = op.args.len() == 2 && &s[op.args[0].clone()] == b"/OC" && s[op.args[1].clone()].strip_prefix(b"/").and_then(|n| list.get(n).ok()).is_some_and(|o| layered(f, o));
                    open.push(hit);
                    hit
                }
                b"EMC" => open.pop() == Some(true),
                _ => false,
            };
            if cut {
                out.extend(&s[at..op.all.start]);
                out.push(b' ');
                at = op.all.end;
                some = true;
            }
        }
        out.extend(&s[at..]);
        some.then_some(out)
    };
    let forms: Vec<ObjectId> = f.objects.iter().filter(|(_, o)| o.as_stream().is_ok_and(|s| s.dict.has(b"Resources"))).map(|(&id, _)| id).collect();
    for id in forms {
        let s = f.get_object(id)?.as_stream()?;
        let Ok(data) = s.get_plain_content() else { continue };
        let res = dict(f, &s.dict, "Resources").cloned().unwrap_or_default();
        if let Some(new) = bare(f, &data, &res) {
            let mut n = Stream::new(s.dict.clone(), new);
            n.dict.remove(b"Filter");
            n.dict.remove(b"DecodeParms");
            let _ = n.compress();
            f.set_object(id, n);
        }
    }
    for &p in pages {
        if let Some(new) = bare(f, &page_bytes(f, p), &resources(f, p)) {
            let mut s = Stream::new(Dictionary::new(), new);
            let _ = s.compress();
            let c = f.add_object(s);
            f.get_dictionary_mut(p)?.set("Contents", c);
        }
    }
    let marked: Vec<ObjectId> = f.objects.iter().filter(|(_, o)| {
        let x = match o { Object::Dictionary(x) => x, Object::Stream(s) => &s.dict, _ => return false };
        x.get(b"OC").is_ok_and(|o| layered(f, o))
    }).map(|(&id, _)| id).collect();
    for id in marked {
        match f.get_object_mut(id)? {
            Object::Dictionary(x) => drop(x.remove(b"OC")),
            Object::Stream(s) => drop(s.dict.remove(b"OC")),
            _ => {}
        }
    }
    purge(f, &free.difference(gone).copied().collect());
    Ok(())
}

impl Doc {
    fn group(f: &Document, id: u32) -> Result<ObjectId> {
        groups(f).into_iter().find(|g| g.0 == id).context(GONE)
    }
    /// The layers as the file orders them, in groups. Those that it does not order come last.
    pub fn layers(&mut self) -> Result<Vec<Layer>> {
        let f = self.parsed()?;
        let all = groups(&f);
        if all.is_empty() {
            return Ok(vec![]);
        }
        let d = props(&f).and_then(|oc| dict(&f, oc, "D")).cloned().unwrap_or_default();
        let (off, locked): (Ids, Ids) = (closed(&f), refs(&f, &d, "Locked").into_iter().collect());
        let make = |id: ObjectId| Layer {
            id: Some(id.0),
            name: f.get_dictionary(id).ok().and_then(|x| get(&f, x, "Name")).and_then(|n| lopdf::decode_text_string(n).ok()).unwrap_or_default(),
            kids: vec![],
            on: self.seen.switched.get(&id.0).copied().unwrap_or(!off.contains(&id)),
            opens: !off.contains(&id),
            locked: locked.contains(&id),
            print: usage(&f, id, "Print"),
            export: usage(&f, id, "Export"),
        };
        fn tree(f: &Document, a: &[Object], all: &[ObjectId], used: &mut HashSet<ObjectId>, make: &dyn Fn(ObjectId) -> Layer, deep: usize) -> Vec<Layer> {
            let mut out: Vec<Layer> = vec![];
            // An array belongs to the layer in front of it, unless it begins with a heading.
            let mut host = false;
            for o in a {
                match f.dereference(o) {
                    Ok((_, Object::Array(kids))) if deep < 30 => {
                        let head = kids.first().and_then(|k| f.dereference(k).ok()).filter(|k| matches!(k.1, Object::String(..))).and_then(|k| lopdf::decode_text_string(k.1).ok());
                        let under = tree(f, if head.is_some() { &kids[1..] } else { kids }, all, used, make, deep + 1);
                        match (head, out.last_mut().filter(|_| host)) {
                            (Some(name), _) => out.push(Layer { name, kids: under, ..Layer::default() }),
                            (None, Some(up)) => up.kids.extend(under),
                            (None, None) => out.extend(under),
                        }
                        host = false;
                    }
                    Ok((Some(id), Object::Dictionary(_))) if all.contains(&id) => {
                        host = used.insert(id);
                        if host {
                            out.push(make(id));
                        }
                    }
                    _ => host = false,
                }
            }
            out
        }
        let mut used = HashSet::new();
        let mut out = tree(&f, &list(&f, &d, "Order"), &all, &mut used, &make, 0);
        out.extend(all.iter().filter(|id| !used.contains(id)).map(|&id| make(id)));
        Ok(out)
    }
    /// Switches layers for looking only. The file stays as it is. Of a group of alternatives, only one shows at a time.
    pub fn show_layers(&mut self, ids: &[u32], on: bool) -> Result<Vec<Layer>> {
        let f = self.parsed()?;
        let d = props(&f).and_then(|oc| dict(&f, oc, "D")).cloned().unwrap_or_default();
        let choices: Vec<Vec<ObjectId>> = list(&f, &d, "RBGroups").iter().filter_map(|g| Some(f.dereference(g).ok()?.1.as_array().ok()?.iter().filter_map(|r| r.as_reference().ok()).collect())).collect();
        for &id in ids {
            let g = Self::group(&f, id)?;
            if on {
                for other in choices.iter().filter(|c| c.contains(&g)).flatten().filter(|o| **o != g) {
                    self.seen.switched.insert(other.0, false);
                }
            }
            self.seen.switched.insert(id, on);
        }
        self.seen.face = None;
        self.layers()
    }
    /// Shows the layers again as the file asks for.
    pub fn reset_layers(&mut self) -> Result<Vec<Layer>> {
        self.seen.switched.clear();
        self.seen.face = None;
        self.layers()
    }
    /// Draws, or does something else, with the layers as they are switched.
    pub fn as_seen<T>(&mut self, f: impl FnOnce(&mut Doc) -> Result<T>) -> Result<T> {
        if self.seen.switched.is_empty() && self.seen.odd != Some((self.rev, true)) {
            return f(self);
        }
        if self.seen.face.as_ref().is_none_or(|x| x.rev != self.rev) {
            let raw = Raw::load(self.p, Rc::new(self.dressed()?), None)?;
            self.seen.face = Some(Face { rev: self.rev, raw });
        }
        let mut face = self.seen.face.take().unwrap();
        std::mem::swap(&mut self.raw, &mut face.raw);
        let r = f(self);
        std::mem::swap(&mut self.raw, &mut face.raw);
        self.seen.face = Some(face);
        r
    }
    /// Whether PDFium shows other layers than the file asks for. Looked up when somebody wants to see the layers.
    pub fn check_layers(&mut self) -> Result<bool> {
        if let Some((rev, odd)) = self.seen.odd {
            if rev == self.rev {
                return Ok(odd);
            }
        }
        let f = self.parsed()?;
        let (off, plain) = (closed(&f), Layers::of(&f).off);
        // It takes what a layer says about itself for more than the state that the file gives it.
        let odd = groups(&f).into_iter().any(|g| usage(&f, g, "View").unwrap_or(!plain.contains(&g)) == off.contains(&g));
        self.seen.odd = Some((self.rev, odd));
        Ok(odd)
    }
    /// The layers that do not show at the moment.
    fn unseen(&self, f: &Document) -> Ids {
        let mut off = closed(f);
        for g in groups(f) {
            match self.seen.switched.get(&g.0) {
                Some(true) => drop(off.remove(&g)),
                Some(false) => drop(off.insert(g)),
                None => {}
            }
        }
        off
    }
    /// A copy of the file in which the layers stand as they are switched.
    fn dressed(&self) -> Result<Vec<u8>> {
        let mut f = self.parsed()?;
        let off = self.unseen(&f);
        for g in groups(&f) {
            f.get_dictionary_mut(g)?.remove(b"Usage");
        }
        with_props(&mut f, |_, oc| {
            let d = conf(oc);
            for k in [&b"BaseState"[..], b"ON", b"AS"] {
                d.remove(k);
            }
            d.set("OFF", off.iter().map(|&r| r.into()).collect::<Vec<Object>>());
        })?;
        save(&mut f)
    }

    /// Adds an empty layer. Returns its number.
    pub fn add_layer(&mut self, name: &str) -> Result<u32> {
        let name = named(name)?;
        self.change("Add layer", lock::MODIFY, |d| {
            d.surgery(|f| {
                let g = f.add_object(dictionary! { "Type" => "OCG", "Name" => text_string(&name) });
                with_props(f, |f, oc| {
                    // Without an order, the layers that are there would go out of sight in other programs.
                    let before: Vec<Object> = oc.get(b"OCGs").and_then(Object::as_array).cloned().unwrap_or_default();
                    let mut all = before.clone();
                    all.push(g.into());
                    oc.set("OCGs", all);
                    let d = conf(oc);
                    let mut order = if d.has(b"Order") { list(f, d, "Order") } else { before };
                    order.push(g.into());
                    d.set("Order", order);
                    set_opens(d, g, true);
                })?;
                if f.version.as_str() < "1.5" {
                    f.version = "1.5".into();
                }
                Ok(g.0)
            })
        })
    }
    pub fn set_layer(&mut self, id: u32, c: &LayerChange) -> Result<()> {
        let new = c.name.as_deref().map(named).transpose()?;
        self.change("Change layer", lock::MODIFY, |d| {
            d.surgery(|f| {
                let g = Self::group(f, id)?;
                if let Some(n) = new {
                    f.get_dictionary_mut(g)?.set("Name", text_string(&n));
                }
                if let Some(on) = c.opens {
                    // What the layer says about itself would win over the list.
                    if usage(f, g, "View").is_some() {
                        let mut x = f.get_dictionary(g)?.clone();
                        own(f, &mut x, "Usage").set("View", dictionary! { "ViewState" => if on { "ON" } else { "OFF" } });
                        f.set_object(g, x);
                    }
                    with_props(f, |_, oc| set_opens(conf(oc), g, on))?;
                }
                if let Some(yes) = c.locked {
                    with_props(f, |_, oc| mention(conf(oc), "Locked", g, yes))?;
                }
                for (kind, v) in [("Print", &c.print), ("Export", &c.export)] {
                    if let Some(v) = v {
                        rule(f, g, kind, match v.as_str() { "yes" => Some(true), "no" => Some(false), _ => None })?;
                    }
                }
                Ok(())
            })
        })?;
        if c.opens.is_some() {
            self.seen.switched.remove(&id);
        }
        Ok(())
    }
    /// Takes a layer away, with what is on it or without.
    pub fn delete_layer(&mut self, id: u32, content: bool) -> Result<Vec<usize>> {
        let n = self.page_count();
        let hit = self.change("Delete layer", lock::MODIFY, |d| {
            d.scrub |= content;
            d.surgery(|f| {
                let g = Self::group(f, id)?;
                let one: Ids = [g].into();
                let pages = flat_pages(f, n)?;
                let hit = if content { Layers { off: one.clone() }.remove(f, &pages)? } else { vec![] };
                if groups(f).contains(&g) {
                    unlayer(f, &one, &pages)?;
                    drop_groups(f, &one)?;
                }
                Ok(hit)
            })
        })?;
        self.seen.switched.remove(&id);
        Ok(hit)
    }
    /// Puts what is on these layers onto another one, and takes them away.
    pub fn merge_layers(&mut self, ids: &[u32], into: u32) -> Result<()> {
        if !ids.iter().any(|i| *i != into) {
            bail!("Choose two layers or more.");
        }
        self.change("Merge layers", lock::MODIFY, |d| {
            d.surgery(|f| {
                let to = Self::group(f, into)?;
                let gone = ids.iter().filter(|i| **i != into).map(|&i| Self::group(f, i)).collect::<Result<Ids>>()?;
                each_mention(f, &mut |o| if matches!(o, Object::Reference(r) if gone.contains(r)) { *o = to.into() })?;
                drop_groups(f, &gone)
            })
        })?;
        for i in ids {
            self.seen.switched.remove(i);
        }
        self.seen.switched.remove(&into);
        Ok(())
    }
    /// Makes one of all layers: what shows now stays, what does not is taken out.
    pub fn flatten_layers(&mut self) -> Result<Vec<usize>> {
        let n = self.page_count();
        let hit = self.change("Flatten layers", lock::MODIFY, |d| {
            let f = d.parsed()?;
            let (all, off): (Ids, Ids) = (groups(&f).into_iter().collect(), d.unseen(&f));
            if all.is_empty() {
                bail!("This document has no layers.");
            }
            d.scrub = true;
            d.surgery(|f| {
                let pages = flat_pages(f, n)?;
                let hit = Layers { off }.remove(f, &pages)?;
                unlayer(f, &all, &pages)?;
                f.catalog_mut()?.remove(b"OCProperties");
                purge(f, &all);
                Ok(hit)
            })
        })?;
        self.seen.switched.clear();
        Ok(hit)
    }
    /// Puts pictures and drawings of a page on a layer.
    pub fn put_on_layer(&mut self, page: usize, ids: &[usize], layer: u32) -> Result<()> {
        self.check(&[page])?;
        if ids.is_empty() {
            bail!("Choose objects first.");
        }
        self.guarded("Put on layer", page, |d| {
            let area = d.areas(page, ids)?;
            let g = Self::group(&d.parsed()?, layer)?;
            let mut loose = graphics::lift(&*d.bytes()?, page, ids, false)?.into_iter();
            let mut n = 0;
            let mut decide = |_: &graphics::Item| {
                n += 1;
                Ok(match ids.contains(&(n - 1)).then(|| loose.next()).flatten() {
                    Some(mut l) => {
                        l.form.dict.set("OC", g);
                        Change::Put(l, 1.0)
                    }
                    None => Change::Keep,
                })
            };
            let new = graphics::edit(&*d.bytes()?, page, None, &mut decide, |_, _, s, _| Ok(s))?;
            d.reload(new)?;
            d.raw.clean = true;
            Ok(((), area.grow(1.0)))
        })
    }
}

fn named(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        bail!("Type a name for the layer.");
    }
    Ok(name.chars().take(200).collect())
}
/// Says whether a layer is printed or exported, and that programs should go by that.
fn rule(f: &mut Document, g: ObjectId, kind: &str, yes: Option<bool>) -> Result<()> {
    let mut x = f.get_dictionary(g)?.clone();
    let u = own(f, &mut x, "Usage");
    match yes {
        Some(on) => u.set(kind, dictionary! { format!("{kind}State") => if on { "ON" } else { "OFF" } }),
        None => drop(u.remove(kind.as_bytes())),
    }
    if u.is_empty() {
        x.remove(b"Usage");
    }
    f.set_object(g, x);
    with_props(f, |f, oc| {
        let d = conf(oc);
        let mut all: Vec<Dictionary> = list(f, d, "AS").iter().filter_map(|a| f.dereference(a).ok()?.1.as_dict().ok().cloned()).collect();
        for a in &mut all {
            let of = refs(f, a, "OCGs");
            if name(f, a, "Event") == kind {
                a.set("OCGs", of.into_iter().filter(|r| *r != g).map(Object::from).collect::<Vec<_>>());
            }
        }
        if yes.is_some() {
            match all.iter_mut().find(|a| name(f, a, "Event") == kind) {
                Some(a) => a.get_mut(b"OCGs").unwrap().as_array_mut().unwrap().push(g.into()),
                None => all.push(dictionary! { "Event" => kind, "Category" => vec![kind.into()], "OCGs" => vec![g.into()] }),
            }
        }
        all.retain(|a| !refs(f, a, "OCGs").is_empty());
        if all.is_empty() { drop(d.remove(b"AS")) } else { d.set("AS", all.into_iter().map(Object::from).collect::<Vec<_>>()) }
    })
}

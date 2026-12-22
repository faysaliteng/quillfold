//! Making and changing form fields.
use crate::fields::*;
use crate::file::{self, dict, get, list, name, own, refs, Ids};
use crate::lock::MODIFY;
use crate::paint::{self, Type};
use crate::surgery::num;
use crate::{actions, barcode, formdata, sums, Action, Allowed, Barcode, Calc, Doc, Engine, FieldFormat, Geo, Rect};
use anyhow::{bail, Context, Result};
use lopdf::{dictionary, text_string, Dictionary, Document, Object, ObjectId};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// Everything that can be set for a field.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Spec {
    /// text, check, radio, combo, list, button, picture, barcode or signature
    pub kind: String,
    pub name: String,
    pub tip: String,
    pub required: bool,
    pub readonly: bool,
    /// What is in the field before somebody fills it in. For a tick box or radio button, "true" if it is on.
    pub value: String,
    pub max_len: Option<usize>,
    /// Each character gets a box of its own.
    pub comb: bool,
    pub multiline: bool,
    pub password: bool,
    /// The choices of a list, as "shown" or "stored | shown".
    pub options: Vec<String>,
    /// A drop-down that also takes other text.
    pub custom: bool,
    /// A list in which several choices can be picked.
    pub several: bool,
    /// What a tick box or radio button stands for when it is on.
    pub export: String,
    /// check, cross, circle, square, diamond or star
    pub mark: String,
    /// The words on a button.
    pub caption: String,
    pub action: Action,
    /// Helvetica, Times or Courier
    pub font: String,
    /// 0 fits the text to the field.
    pub size: f32,
    pub color: [u8; 3],
    pub fill: Option<[u8; 3]>,
    pub border: Option<[u8; 3]>,
    pub width: f32,
    /// solid, dashed, raised, sunken or underline
    pub line: String,
    /// How far it is turned against the clock, as seen on the page: 0, 90, 180 or 270.
    pub turn: i64,
    /// visible, hidden, screen (it is not printed) or print (it is only printed)
    pub seen: String,
    /// It cannot be moved, changed or deleted before this is taken back. It can still be filled in.
    pub locked: bool,
    /// 0 left, 1 centred, 2 right
    pub align: i64,
    pub format: FieldFormat,
    pub allowed: Option<Allowed>,
    pub calc: Option<Calc>,
    pub barcode: Option<Barcode>,
}
impl Default for Spec {
    fn default() -> Spec {
        Spec {
            kind: "text".into(), name: String::new(), tip: String::new(), required: false, readonly: false, value: String::new(), max_len: None, comb: false, multiline: false, password: false,
            options: vec![], custom: false, several: false, export: String::new(), mark: String::new(), caption: String::new(), action: Action::None, font: "Helvetica".into(), size: 0.0, color: [0; 3],
            fill: None, border: None, width: 1.0, line: "solid".into(), turn: 0, seen: "visible".into(), locked: false, align: 0, format: FieldFormat::None, allowed: None, calc: None, barcode: None,
        }
    }
}

/// A field in one of its places.
#[derive(Serialize, Clone, Debug)]
pub struct Designed {
    pub page: usize,
    pub id: usize,
    pub rect: Rect,
    /// In how many places the same field shows.
    pub places: usize,
    #[serde(flatten)]
    pub spec: Spec,
}

/// A new field.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct NewField {
    pub page: usize,
    pub rect: Rect,
    #[serde(flatten)]
    pub spec: Spec,
}

/// The page and number of a field.
pub type At = (usize, usize);

const MARKS: [(&str, &str); 6] = [("check", "4"), ("cross", "8"), ("circle", "l"), ("square", "n"), ("diamond", "u"), ("star", "H")];
const FONTS: [(&str, &str); 3] = [("Helvetica", "Helvetica"), ("Times", "Times-Roman"), ("Courier", "Courier")];

fn bytes(c: [f32; 3]) -> [u8; 3] {
    c.map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)
}
fn part(c: [u8; 3]) -> [f32; 3] {
    c.map(|v| v as f32 / 255.0)
}
fn split_option(s: &str) -> (String, String) {
    let (a, b) = s.split_once(" | ").unwrap_or((s, s));
    (a.trim().into(), b.trim().into())
}

/// How a frame is drawn, by the name that the file has for it.
const LINES: [(&str, &str); 5] = [("solid", "S"), ("dashed", "D"), ("raised", "B"), ("sunken", "I"), ("underline", "U")];
/// Where a field is seen, by the bits of /F that say so.
const SEEN: [(&str, i64); 4] = [("visible", PRINTS), ("hidden", HIDDEN | PRINTS), ("screen", 0), ("print", PRINTS | NO_VIEW)];
fn seen(f: i64) -> &'static str {
    if f & HIDDEN != 0 { "hidden" } else { SEEN.iter().find(|s| s.1 == f & (PRINTS | NO_VIEW)).map_or("hidden", |s| s.0) }
}
/// How far the page of a field is turned.
fn page_turn(d: &Document, w: ObjectId) -> i64 {
    let named = node(d, w).and_then(|w| w.get(b"P").and_then(Object::as_reference).ok()).filter(|p| node(d, *p).is_some());
    let page = named.or_else(|| d.page_iter().find(|p| node(d, *p).is_some_and(|p| refs(d, p, "Annots").contains(&w))));
    page.and_then(|p| inherited(d, p, "Rotate")).and_then(|r| r.as_i64().ok()).unwrap_or(0).rem_euclid(360)
}

/// Reads how a field is set up.
fn spec_of(d: &Document, all: &[Node], n: &Node, widget: ObjectId) -> Spec {
    let empty = Dictionary::new();
    let (x, w) = (node(d, n.id).unwrap_or(&empty), node(d, widget).unwrap_or(&empty));
    let what = kind(d, n.id);
    let ff = flags(d, n.id);
    let mk = dict(d, w, "MK").unwrap_or(&empty);
    let frame = paint::frame_of(d, widget);
    let Type { base, size, color } = paint::type_of(d, widget);
    let ca = text_of(d, mk, "CA");
    let on = on_state(d, widget).unwrap_or_default();
    let first = |key: &str| match inherited(d, n.id, key) {
        Some(Object::Array(a)) => a.first().map(text).unwrap_or_default(),
        Some(o) => text(&o),
        None => String::new(),
    };
    let ticks = matches!(what, "check" | "radio");
    let options = options(d, n.id);
    let start = first("DV");
    Spec {
        kind: what.into(),
        name: n.name.clone(),
        tip: text_of(d, x, "TU"),
        required: ff & REQUIRED != 0,
        readonly: ff & READONLY != 0,
        value: match what {
            "check" | "radio" => if !on.is_empty() && start == on { "true".into() } else { String::new() },
            "combo" | "list" => options.iter().find(|o| o.0 == start).map_or(start, |o| o.1.clone()),
            "button" | "picture" | "signature" | "barcode" => String::new(),
            _ => start,
        },
        max_len: inherited(d, n.id, "MaxLen").and_then(|m| usize::try_from(m.as_i64().ok()?).ok()).filter(|m| *m > 0),
        comb: what == "text" && ff & COMB != 0,
        multiline: what == "text" && ff & MULTILINE != 0,
        password: what == "text" && ff & PASSWORD != 0,
        options: options.into_iter().map(|(a, b)| if a == b { a } else { format!("{a} | {b}") }).collect(),
        custom: what == "combo" && ff & EDIT != 0,
        several: what == "list" && ff & SEVERAL != 0,
        export: if ticks { on } else { String::new() },
        mark: if ticks { MARKS.iter().find(|m| m.1 == ca).map_or(if what == "radio" { "circle" } else { "check" }, |m| m.0).into() } else { String::new() },
        caption: if what == "button" { ca } else { String::new() },
        action: if matches!(what, "button" | "check" | "radio") { actions::click(d, w) } else { Action::None },
        font: FONTS.iter().find(|f| base.starts_with(f.0)).map_or("Helvetica", |f| f.0).into(),
        size,
        color: bytes(color),
        fill: frame.fill.map(bytes),
        border: frame.border.map(bytes),
        width: frame.width,
        line: LINES.iter().find(|l| l.1 == frame.line).map_or("solid", |l| l.0).into(),
        turn: (int(d, mk, "R") - page_turn(d, widget)).rem_euclid(360) / 90 * 90,
        seen: seen(int(d, w, "F")).into(),
        locked: int(d, w, "F") & LOCKED != 0,
        align: inherited(d, widget, "Q").and_then(|q| q.as_i64().ok()).unwrap_or(0).clamp(0, 2),
        format: if what == "barcode" { FieldFormat::None } else { sums::format(d, n.id) },
        allowed: sums::allowed(d, n.id),
        calc: if what == "barcode" { None } else { sums::calc(d, all, n.id) },
        barcode: barcode::read(d, n.id).map(|b| {
            let [l, b0, r, t] = rect(d, w).unwrap_or_default();
            let turned = int(d, mk, "R").rem_euclid(180) == 90;
            let size = if turned { (t - b0, r - l) } else { (r - l, t - b0) };
            let light = crate::access::contrast(bytes(color), frame.fill.map_or([255; 3], bytes)) >= 3.0 && color.iter().sum::<f32>() < frame.fill.map_or(3.0, |f| f.iter().sum());
            Barcode { problem: barcode::problem(d, n.id, size, light), ..b }
        }),
    }
}

/// Writes the parts of a specification that are named in `keys`.
fn write(d: &mut Document, field: ObjectId, widget: ObjectId, s: &Spec, keys: &HashSet<&str>) -> Result<()> {
    let has = |k: &str| keys.contains(k);
    let what = s.kind.as_str();
    // ---- What belongs to the field
    let old = flags(d, field);
    let mut ff = old;
    let mut bit = |key: &str, bit: i64, on: bool| {
        if has(key) {
            ff = if on { ff | bit } else { ff & !bit };
        }
    };
    bit("required", REQUIRED, s.required);
    bit("readonly", READONLY, s.readonly);
    if what == "text" {
        bit("multiline", MULTILINE, s.multiline);
        bit("password", PASSWORD, s.password);
        bit("comb", COMB, s.comb);
        if ["multiline", "password", "comb", "max_len"].iter().any(|k| has(k)) && s.comb {
            if s.max_len.is_none() {
                bail!("Give the number of characters first. Each one gets a box.");
            }
            if s.multiline || s.password {
                bail!("A field with a box for each character has one line, and cannot hide what is typed.");
            }
        }
        if s.multiline && s.password && (has("multiline") || has("password")) {
            bail!("A password field has only one line.");
        }
        if s.password && has("value") && !s.value.is_empty() {
            bail!("A password field starts empty, because anybody could read the password in the file.");
        }
    }
    if what == "combo" {
        bit("custom", EDIT, s.custom);
    }
    if what == "list" {
        bit("several", SEVERAL, s.several);
    }
    let x = d.get_dictionary_mut(field)?;
    if ff != old || !x.has(b"Ff") && ff != 0 {
        x.set("Ff", ff);
    }
    if has("password") && s.password && what == "text" {
        x.remove(b"V");
        x.remove(b"DV");
    }
    if has("tip") {
        if s.tip.trim().is_empty() { drop(x.remove(b"TU")) } else { x.set("TU", text_string(s.tip.trim())) }
    }
    if has("max_len") && what == "text" {
        match s.max_len {
            Some(n) if n > 0 && n <= 32000 => {
                if ["V", "DV"].iter().any(|k| x.get(k.as_bytes()).is_ok_and(|v| text(v).encode_utf16().count() > n)) {
                    bail!("The field already holds more than {n} characters. Shorten them first.");
                }
                x.set("MaxLen", n as i64);
            }
            Some(_) => bail!("The number of characters is out of range."),
            None => drop(x.remove(b"MaxLen")),
        }
    }
    if has("options") && matches!(what, "combo" | "list") {
        let all: Vec<(String, String)> = s.options.iter().map(|o| split_option(o)).filter(|o| !o.1.is_empty()).collect();
        if all.is_empty() {
            bail!("Give at least one choice.");
        }
        let mut seen = HashSet::new();
        if let Some(twice) = all.iter().find(|o| !seen.insert(o.0.clone())) {
            bail!("The choice “{}” is there twice.", twice.1);
        }
        x.set("Opt", all.iter().map(|(a, b)| if a == b { text_string(a) } else { vec![text_string(a), text_string(b)].into() }).collect::<Vec<Object>>());
        // What was chosen may not be there any more.
        for key in ["V", "DV"] {
            let gone = !s.custom && x.get(key.as_bytes()).is_ok_and(|v| v.as_str().is_ok() && !all.iter().any(|o| o.0 == text(v)));
            if gone {
                x.remove(key.as_bytes());
            }
        }
        x.remove(b"I");
        x.remove(b"TI");
    }
    if has("format") && what == "text" {
        sums::set_format(d, field, &s.format)?;
    }
    if has("allowed") && what == "text" {
        sums::set_allowed(d, field, s.allowed)?;
    }
    // ---- What belongs to the place
    let page = page_turn(d, widget);
    let mut w = d.get_dictionary(widget)?.clone();
    if has("font") || has("size") || has("color") {
        if !(0.0..=300.0).contains(&s.size) {
            bail!("The font size is out of range.");
        }
        let was = paint::type_of(d, widget);
        let base = if has("font") { FONTS.iter().find(|f| f.0 == s.font).context("This font cannot be used in a field.")?.1 } else { &was.base };
        let (font, _) = standard_font(d, base)?;
        let c = if has("color") { part(s.color) } else { was.color };
        let da = Object::string_literal(format!("/{font} {} Tf {} rg", num(if has("size") { s.size } else { was.size }), c.map(num).join(" ")));
        w.set("DA", da);
    }
    if has("align") {
        w.set("Q", s.align.clamp(0, 2));
    }
    let mk = own(d, &mut w, "MK");
    for (key, name, c) in [("fill", "BG", s.fill), ("border", "BC", s.border)] {
        if has(key) {
            match c {
                Some(c) => mk.set(name, part(c).map(|v| Object::Real(v.into())).to_vec()),
                None => drop(mk.remove(name.as_bytes())),
            }
        }
    }
    if has("mark") && matches!(what, "check" | "radio") {
        mk.set("CA", Object::string_literal(MARKS.iter().find(|m| m.0 == s.mark).map_or(if what == "radio" { "l" } else { "4" }, |m| m.1)));
    }
    if has("caption") && what == "button" {
        mk.set("CA", text_string(&s.caption));
    }
    if has("turn") {
        if s.turn.rem_euclid(90) != 0 {
            bail!("A field can only be turned by a quarter, a half or three quarters.");
        }
        let r = (page + s.turn).rem_euclid(360);
        if r == 0 { drop(mk.remove(b"R")) } else { mk.set("R", r) }
    }
    if has("seen") || has("locked") {
        let mut f = int(d, &w, "F");
        if has("seen") {
            f = f & !(HIDDEN | PRINTS | NO_VIEW) | SEEN.iter().find(|v| v.0 == s.seen).context("This setting cannot be used.")?.1;
        }
        if has("locked") {
            f = if s.locked { f | LOCKED } else { f & !LOCKED };
        }
        w.set("F", f);
    }
    if has("width") || has("line") {
        if !(0.0..=12.0).contains(&s.width) {
            bail!("The width of the frame is out of range.");
        }
        let mut bs = dictionary! { "Type" => "Border", "W" => Object::Real(s.width.into()), "S" => LINES.iter().find(|l| l.0 == s.line).context("This frame is not known.")?.1 };
        if s.line == "dashed" {
            bs.set("D", vec![3.into(), 2.into()]);
        }
        w.set("BS", bs);
        w.remove(b"Border");
    }
    if has("action") && matches!(what, "button" | "check" | "radio") && s.action != Action::Other {
        match actions::write(d, &s.action)? {
            Some(a) => w.set("A", a),
            None => drop(w.remove(b"A")),
        }
        // The other place for what a click does.
        if let Some(mut aa) = dict(d, &w, "AA").cloned() {
            aa.remove(b"U");
            if aa.is_empty() { drop(w.remove(b"AA")) } else { w.set("AA", aa) }
        }
    }
    d.objects.insert(widget, w.into());
    if has("export") && matches!(what, "check" | "radio") {
        rename_state(d, field, widget, s.export.trim())?;
    }
    if has("value") {
        start_value(d, field, widget, s)?;
    }
    Ok(())
}

/// Changes what a tick box is called when it is on.
fn rename_state(d: &mut Document, field: ObjectId, widget: ObjectId, new: &str) -> Result<()> {
    if new.is_empty() || new == "Off" || new.len() > 100 || new.chars().any(char::is_control) {
        bail!("Give the value that stands for this box, for example Yes. It cannot be “Off”.");
    }
    let was = on_state(d, widget);
    if was.as_deref() == Some(new) {
        return Ok(());
    }
    // The pictures are made by `paint`, which takes the name from here.
    let mut n = Dictionary::new();
    n.set(new, Object::Null);
    d.get_dictionary_mut(widget)?.set("AP", dictionary! { "N" => n });
    let x = d.get_dictionary_mut(field)?;
    for key in ["V", "DV"] {
        if was.is_some() && x.get(key.as_bytes()).ok().map(text) == was {
            x.set(key, Object::Name(new.into()));
        }
    }
    // Another list of names, which would win over the pictures.
    x.remove(b"Opt");
    Ok(())
}

/// Sets what a field holds before it is filled in. A field that still held the old one follows.
fn start_value(d: &mut Document, field: ObjectId, widget: ObjectId, s: &Spec) -> Result<()> {
    let old = d.get_dictionary(field)?.get(b"DV").ok().cloned();
    let now = d.get_dictionary(field)?.get(b"V").ok().cloned();
    let word = |o: &Option<Object>| o.as_ref().map(text).filter(|t| t != "Off").unwrap_or_default();
    let new = match s.kind.as_str() {
        "check" | "radio" => {
            let on = on_state(d, widget).unwrap_or("Yes".into());
            if s.value == "true" {
                Some(Object::Name(on.into_bytes()))
            } else if old.is_none() || word(&old) == on {
                None
            } else {
                // Another button of the group is the one at the start.
                return Ok(());
            }
        }
        "combo" | "list" if !s.value.is_empty() => {
            let all = options(d, field);
            match all.iter().find(|o| o.1 == s.value || o.0 == s.value) {
                Some(o) => Some(text_string(&o.0)),
                None if s.custom => Some(text_string(&s.value)),
                None => bail!("The value at the start has to be one of the choices."),
            }
        }
        "text" if !s.value.is_empty() => {
            let v = sums::accept(d, field, &s.value, false)?;
            if s.max_len.is_some_and(|m| v.encode_utf16().count() > m) {
                bail!("The value at the start is longer than the field allows.");
            }
            Some(text_string(&v))
        }
        _ => None,
    };
    let follow = word(&now).is_empty() || word(&now) == word(&old);
    let ticks = matches!(s.kind.as_str(), "check" | "radio");
    let x = d.get_dictionary_mut(field)?;
    match new {
        Some(v) => {
            x.set("DV", v.clone());
            if follow {
                x.set("V", v);
            }
        }
        None => {
            x.remove(b"DV");
            if follow {
                if ticks { x.set("V", "Off") } else { drop(x.remove(b"V")) }
            }
        }
    }
    x.remove(b"I");
    Ok(())
}

/// What a new field gets if nothing else is said.
fn defaults(s: &mut Spec) {
    if s.mark.is_empty() {
        s.mark = if s.kind == "radio" { "circle" } else { "check" }.into();
    }
    if s.export.is_empty() {
        s.export = "Yes".into();
    }
}
const ALL: [&str; 30] = [
    "tip", "required", "readonly", "value", "max_len", "comb", "multiline", "password", "options", "custom", "several", "export", "mark", "caption", "action", "font", "size", "color", "fill", "border", "width", "line", "turn", "seen", "locked", "align",
    "format", "allowed", "calc", "barcode",
];

/// Makes a place on a page for a field, which `write` then fills in.
fn new_widget(d: &mut Document, page: ObjectId, geo: &Geo, at: Rect) -> Result<ObjectId> {
    let (l, b, r, t) = geo.page_rect(at);
    // On a turned page the field is turned back, so that its text stands upright.
    let mk = if geo.rot == 0 { Dictionary::new() } else { dictionary! { "R" => geo.rot as i64 * 90 } };
    let id = d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "F" => 4, "P" => page, "Rect" => [l, b, r, t].map(|v| Object::Real(v.into())).to_vec(), "MK" => mk });
    let mut all = list(d, d.get_dictionary(page)?, "Annots");
    all.push(id.into());
    d.get_dictionary_mut(page)?.set("Annots", all);
    Ok(id)
}
fn page_id(d: &Document, page: usize) -> Result<ObjectId> {
    d.page_iter().nth(page).context("That page is not there.")
}
fn fit(at: Rect, geo: &Geo) -> Result<Rect> {
    let (w, h) = geo.size();
    if ![at.x, at.y, at.w, at.h].iter().all(|v| v.is_finite()) {
        bail!("This place is not on the page.");
    }
    let (w1, h1) = (at.w.clamp(3.0, w.max(3.0)), at.h.clamp(3.0, h.max(3.0)));
    Ok(Rect { x: at.x.clamp(0.0, (w - w1).max(0.0)), y: at.y.clamp(0.0, (h - h1).max(0.0)), w: w1, h: h1 })
}
/// The field and the place that a page number and a number on that page stand for.
fn pick(all: &[Node], at: At) -> Result<(Node, Place)> {
    all.iter().find_map(|n| n.places.iter().find(|p| (p.page, p.at) == at).map(|p| (n.clone(), *p))).context("That form field is no longer there.")
}
fn unlocked(d: &Document, n: &Node, p: &Place) -> Result<()> {
    if node(d, p.id).is_some_and(|w| int(d, w, "F") & LOCKED != 0) {
        bail!("The field “{}” is locked. Unlock it first.", n.name);
    }
    Ok(())
}
/// Works out the calculations, and draws again whatever changed.
pub(crate) fn settle(d: &mut Document, e: &Engine, mut redraw: BTreeSet<ObjectId>) -> Result<()> {
    redraw.extend(sums::recount(d)?);
    redraw.extend(barcode::refresh(d)?);
    for n in nodes(d).iter().filter(|n| redraw.contains(&n.id)) {
        if helper(d, n.id) {
            continue;
        }
        for p in &n.places {
            paint::draw(d, e, n.id, p.id)?;
        }
    }
    Ok(())
}

impl Doc {
    pub(crate) fn maker(&self) -> Engine {
        Engine { p: self.p, fonts: self.fonts.clone() }
    }
    pub(crate) fn geos(&mut self, pages: impl IntoIterator<Item = usize>) -> Result<BTreeMap<usize, Geo>> {
        let count = self.page_count();
        pages.into_iter().map(|p| if p < count { Ok((p, self.geo(p)?)) } else { bail!("That page is not there.") }).collect()
    }
    /// One change to the form in the file itself.
    pub(crate) fn reform<T>(&mut self, label: &str, need: u32, f: impl FnOnce(&mut Document, &Engine) -> Result<T>) -> Result<T> {
        self.change(label, need, |d| {
            let e = d.maker();
            d.surgery(|x| {
                tidy(x)?;
                f(x, &e)
            })
        })
    }

    /// All fields of the document, in the order of the pages and of each page's list.
    pub fn design(&mut self) -> Result<Vec<Designed>> {
        let mut d = self.parsed()?;
        tidy(&mut d)?;
        let all = nodes(&d);
        let geos = self.geos(all.iter().flat_map(|n| n.places.iter().map(|p| p.page)).collect::<BTreeSet<_>>())?;
        let mut out = vec![];
        for n in all.iter().filter(|n| !helper(&d, n.id) && !kind(&d, n.id).is_empty()) {
            for p in &n.places {
                let Some([l, b, r, t]) = node(&d, p.id).and_then(|w| rect(&d, w)) else { continue };
                out.push(Designed { page: p.page, id: p.at, rect: geos[&p.page].view_rect(l, b, r, t), places: n.places.len(), spec: spec_of(&d, &all, n, p.id) });
            }
        }
        out.sort_by_key(|f| (f.page, f.id));
        Ok(out)
    }

    /// Adds fields in one step. A radio button with the name of a group joins it; other names get a number if they are taken.
    pub fn add_fields(&mut self, new: &[NewField]) -> Result<Vec<At>> {
        if new.is_empty() {
            bail!("There is no field to add.");
        }
        let geos = self.geos(new.iter().map(|n| n.page).collect::<BTreeSet<_>>())?;
        self.reform(if new.len() == 1 { "Add field" } else { "Add fields" }, MODIFY, |d, e| {
            ensure_form(d)?;
            let mut taken: HashMap<String, ObjectId> = nodes(d).into_iter().map(|n| (n.name, n.id)).collect();
            let (mut made, mut codes) = (vec![], vec![]);
            let mut redraw = BTreeSet::new();
            for n in new {
                let mut s = n.spec.clone();
                defaults(&mut s);
                let page = page_id(d, n.page)?;
                let w = new_widget(d, page, &geos[&n.page], fit(n.rect, &geos[&n.page])?)?;
                let group = (s.kind == "radio").then(|| taken.get(s.name.trim()).copied()).flatten().filter(|&g| kind(d, g) == "radio");
                let field = match group {
                    Some(g) => split(d, g)?,
                    None => {
                        let x = d.get_dictionary_mut(w)?;
                        let (ft, ff) = match s.kind.as_str() {
                            "text" => ("Tx", 0),
                            // Nobody types into it, and the content can have several lines.
                            "barcode" => ("Tx", READONLY | MULTILINE),
                            "check" => ("Btn", 0),
                            "radio" => ("Btn", RADIO | KEEP_ONE),
                            "button" => ("Btn", PUSH),
                            "picture" => ("Btn", PUSH),
                            "combo" => ("Ch", COMBO),
                            "list" => ("Ch", 0),
                            "signature" => ("Sig", 0),
                            _ => bail!("This kind of field is not known."),
                        };
                        x.set("FT", ft);
                        x.set("Ff", ff);
                        if s.kind == "barcode" {
                            s.readonly = true;
                            x.set(barcode::KEY, Dictionary::new());
                        }
                        if ft == "Btn" {
                            x.set("H", "P");
                        }
                        if s.kind == "picture" {
                            // Shows only a picture, as large as fits, with its own proportions.
                            let mk = x.get_mut(b"MK")?.as_dict_mut()?;
                            mk.set("TP", 1);
                            mk.set("IF", dictionary! { "SW" => "A", "S" => "P", "A" => vec![Object::Real(0.5), Object::Real(0.5)] });
                        }
                        let name = free_name(s.name.trim(), &|n| used(taken.keys(), n));
                        attach(d, w, &name)?;
                        // The buttons of a group are always kept below it.
                        let f = if s.kind == "radio" { split(d, w)? } else { w };
                        taken.insert(name, f);
                        f
                    }
                };
                if s.kind == "radio" {
                    let kids = refs(d, d.get_dictionary(field)?, "Kids");
                    let names: Vec<String> = kids.iter().filter_map(|&k| on_state(d, k)).collect();
                    s.export = free_name(&s.export, &|n| names.iter().any(|x| x == n));
                    if let Some(old) = group {
                        taken.values_mut().filter(|v| **v == old).for_each(|v| *v = field);
                        d.get_dictionary_mut(w)?.set("H", "P");
                        add_kid(d, field, w)?;
                    }
                }
                let mut keys: HashSet<&str> = ALL.into();
                if group.is_some() {
                    keys.retain(|k| !matches!(*k, "tip" | "required" | "readonly"));
                    if s.value != "true" {
                        keys.remove("value");
                    }
                }
                write(d, field, w, &s, &keys)?;
                redraw.insert(field);
                made.push((w, field, s.calc.clone()));
                if s.kind == "barcode" {
                    // It may show fields that come later in the list.
                    codes.push((field, s.barcode.clone().unwrap_or_default()));
                } else {
                    paint::draw(d, e, field, w)?;
                }
            }
            let all = nodes(d);
            for (field, b) in &codes {
                barcode::write(d, &all, *field, b)?;
            }
            for (_, field, calc) in made.iter().filter(|m| m.2.is_some()) {
                sums::set_calc(d, *field, calc.as_ref())?;
            }
            settle(d, e, redraw)?;
            find(d, &made.iter().map(|m| m.0).collect::<Vec<_>>())
        })
    }

    /// Changes the given entries of fields. `set` has them by name, as in `Spec`.
    pub fn change_fields(&mut self, at: &[At], set: &serde_json::Map<String, Value>) -> Result<()> {
        self.reform("Change field", MODIFY, |d, e| {
            ensure_form(d)?;
            let mut names = HashMap::new();
            let mut redraw = BTreeSet::new();
            for &a in at {
                let all = nodes(d);
                let (n, p) = pick(&all, a)?;
                let was = spec_of(d, &all, &n, p.id);
                let mut v = serde_json::to_value(&was)?;
                let keys: HashSet<&str> = ALL.iter().copied().filter(|k| set.contains_key(*k)).collect();
                for k in &keys {
                    v[*k] = set[*k].clone();
                }
                let s: Spec = serde_json::from_value(v).ok().context("This setting cannot be used.")?;
                if was.locked && s.locked {
                    bail!("The field “{}” is locked. Unlock it first.", n.name);
                }
                write(d, n.id, p.id, &s, &keys)?;
                if keys.contains("format") && s.format != was.format {
                    // The values take on the new form, or go if they do not fit.
                    let x = d.get_dictionary(n.id)?.clone();
                    for key in ["V", "DV"] {
                        if let Some(v) = get(d, &x, key).map(text).filter(|v| !v.is_empty()) {
                            let new = sums::accept(d, n.id, &v, true).unwrap_or_default();
                            let x = d.get_dictionary_mut(n.id)?;
                            if new.is_empty() { drop(x.remove(key.as_bytes())) } else { x.set(key, text_string(&new)) }
                        }
                    }
                }
                if keys.contains("calc") {
                    sums::set_calc(d, n.id, s.calc.as_ref())?;
                }
                if let Some(b) = s.barcode.as_ref().filter(|_| keys.contains("barcode") && s.kind == "barcode") {
                    barcode::write(d, &all, n.id, b)?;
                }
                let mut field = n.id;
                if let Some(want) = set.get("name").and_then(Value::as_str).map(str::trim).filter(|w| *w != n.name) {
                    if let Some(other) = all.iter().find(|o| o.name == want) {
                        if s.kind != "radio" || kind(d, other.id) != "radio" {
                            bail!("There already is a field called “{want}”.");
                        }
                        field = move_button(d, &n, p.id, Some(other.id), want)?;
                    } else if s.kind == "radio" && n.places.len() > 1 && at.len() < n.places.len() {
                        field = move_button(d, &n, p.id, None, want)?;
                    } else {
                        check_name(want)?;
                        detach(d, n.id)?;
                        attach(d, n.id, want)?;
                        names.insert(n.name.clone(), Some(want.to_owned()));
                    }
                }
                redraw.insert(field);
            }
            sums::renamed(d, &names)?;
            barcode::renamed(d, &names)?;
            actions::renamed(d, &names)?;
            settle(d, e, redraw)
        })
    }

    /// Moves and resizes fields.
    pub fn place_fields(&mut self, to: &[(usize, usize, Rect)]) -> Result<()> {
        let geos = self.geos(to.iter().map(|t| t.0).collect::<BTreeSet<_>>())?;
        self.reform("Move field", MODIFY, |d, e| {
            let all = nodes(d);
            for &(page, id, at) in to {
                let (n, p) = pick(&all, (page, id))?;
                unlocked(d, &n, &p)?;
                let geo = &geos[&page];
                let (l, b, r, t) = geo.page_rect(fit(at, geo)?);
                let was = rect(d, d.get_dictionary(p.id)?).unwrap_or_default();
                d.get_dictionary_mut(p.id)?.set("Rect", [l, b, r, t].map(|v| Object::Real(v.into())).to_vec());
                let resized = (was[2] - was[0] - (r - l)).abs() > 0.05 || (was[3] - was[1] - (t - b)).abs() > 0.05;
                // Without this, viewers would stretch the letters. Pictures on buttons are better stretched.
                let mk = dict(d, d.get_dictionary(p.id)?, "MK").cloned().unwrap_or_default();
                let plain = !matches!(kind(d, n.id), "button" | "check" | "radio") || mk.has(b"CA") && !mk.has(b"I");
                if resized && plain {
                    paint::draw(d, e, n.id, p.id)?;
                }
            }
            Ok(())
        })
    }

    pub fn delete_fields(&mut self, at: &[At]) -> Result<()> {
        self.reform("Delete field", MODIFY, |d, e| {
            let all = nodes(d);
            let mut gone = Ids::new();
            let mut names = HashMap::new();
            let mut ids = Ids::new();
            for &a in at {
                let (n, p) = pick(&all, a)?;
                unlocked(d, &n, &p)?;
                ids.insert(p.id);
            }
            let mut extra = vec![];
            for n in all.iter().filter(|n| !n.places.is_empty() && n.places.iter().all(|p| ids.contains(&p.id))) {
                names.insert(n.name.clone(), None);
                extra.extend(sums::helpers(d, &all, n.id).iter().map(|h| h.id));
            }
            sums::drop_fields(d, &extra)?;
            sums::renamed(d, &names)?;
            barcode::renamed(d, &names)?;
            actions::renamed(d, &names)?;
            for p in d.page_iter().collect::<Vec<_>>() {
                let here = list(d, d.get_dictionary(p)?, "Annots");
                let hit = |i: usize| here[i].as_reference().is_ok_and(|r| ids.contains(&r));
                if (0..here.len()).any(hit) {
                    file::drop_annots(d, p, &hit, &mut gone)?;
                }
            }
            file::prune_fields(d, &mut gone)?;
            file::prune_struct(d, &mut gone, &file::Marks::new(), &HashMap::new())?;
            file::purge(d, &gone);
            if d.catalog()?.has(b"AcroForm") {
                sums::order(d)?;
            }
            settle(d, e, BTreeSet::new())
        })
    }

    /// Copies fields to pages. With `same`, the copies show the same value as the original; otherwise they are fields of their own.
    pub fn copy_fields(&mut self, at: &[At], pages: &[usize], same: bool, dx: f32, dy: f32) -> Result<Vec<At>> {
        let geos = self.geos(at.iter().map(|a| a.0).chain(pages.iter().copied()).collect::<BTreeSet<_>>())?;
        self.reform("Copy field", MODIFY, |d, e| {
            let mut made = vec![];
            for &page in pages {
                made.extend(copy(d, e, at, page, same, (dx, dy), &geos)?);
            }
            find(d, &made)
        })
    }

    /// Sets the order in which the Tab key goes through the fields of a page: by "rows", by "columns", or as listed.
    pub fn order_fields(&mut self, page: usize, by: &str, ids: &[usize]) -> Result<()> {
        let geo = self.geo(page)?;
        self.reform("Change tab order", MODIFY, |d, _| arrange(d, page, &geo, by, ids))
    }
}

/// Puts the fields in a page's list into a new order.
pub(crate) fn arrange(d: &mut Document, page: usize, geo: &Geo, by: &str, ids: &[usize]) -> Result<()> {
    let p = page_id(d, page)?;
    let mut all = list(d, d.get_dictionary(p)?, "Annots");
    let spots = spots(d, p, geo);
    let order: Vec<usize> = match by {
        "rows" => by_rows(&spots),
        // The same as by rows, with the page turned over.
        "columns" => by_rows(&spots.iter().map(|(i, r)| (*i, Rect { x: r.y, y: r.x, w: r.h, h: r.w })).collect::<Vec<_>>()),
        _ => {
            let mut o: Vec<usize> = vec![];
            // Fields that were not named follow in their old order.
            for i in ids.iter().copied().filter(|i| spots.iter().any(|s| s.0 == *i)).chain(spots.iter().map(|s| s.0)) {
                if !o.contains(&i) {
                    o.push(i);
                }
            }
            o
        }
    };
    let old = all.clone();
    for (s, o) in spots.iter().zip(order) {
        all[s.0] = old[o].clone();
    }
    let x = d.get_dictionary_mut(p)?;
    x.set("Annots", all);
    // Without this entry programs go by the list.
    x.remove(b"Tabs");
    Ok(())
}
/// The fields of a page that can be seen: their numbers and places.
pub(crate) fn spots(d: &Document, page: ObjectId, geo: &Geo) -> Vec<(usize, Rect)> {
    let Some(x) = node(d, page) else { return vec![] };
    let seen = |(i, o): (usize, &Object)| {
        let x = o.as_reference().ok().and_then(|r| node(d, r))?;
        let [l, b, r, t] = rect(d, x)?;
        (name(d, x, "Subtype") == "Widget" && int(d, x, "F") & 2 == 0).then(|| (i, geo.view_rect(l, b, r, t)))
    };
    list(d, x, "Annots").iter().enumerate().filter_map(seen).collect()
}

/// Copies fields to one page. Returns the objects of the copies.
pub(crate) fn copy(d: &mut Document, e: &Engine, at: &[At], page: usize, same: bool, (dx, dy): (f32, f32), geos: &BTreeMap<usize, Geo>) -> Result<Vec<ObjectId>> {
    let all = nodes(d);
    let mut taken: HashSet<String> = all.iter().map(|n| n.name.clone()).collect();
    // What the copies are called, with their object, by the name of the original.
    let mut new: HashMap<String, (String, ObjectId)> = HashMap::new();
    let mut sums: Vec<(ObjectId, Calc)> = vec![];
    let mut redraw = BTreeSet::new();
    let mut made = vec![];
    for &a in at {
        let (n, p) = pick(&all, a)?;
        let to = &geos[&page];
        let x = d.get_dictionary(p.id)?.clone();
        let [l, b, r, t] = rect(d, &x).context("This field is on no page.")?;
        let v = geos[&a.0].view_rect(l, b, r, t);
        let into = page_id(d, page)?;
        let w = new_widget(d, into, to, fit(Rect { x: v.x + dx, y: v.y + dy, ..v }, to)?)?;
        let on = on_state(d, p.id);
        let mut y = d.get_dictionary(w)?.clone();
        let turn = y.get(b"MK").and_then(|m| m.as_dict()?.get(b"R")).ok().cloned();
        for key in ["MK", "BS", "Border", "A", "H", "F", "C"] {
            if let Some(v) = get(d, &x, key) {
                y.set(key, v.clone());
            }
        }
        // What the mouse does belongs to the place, and the scripts for the value belong to the field.
        let mouse: Vec<_> = dict(d, &x, "AA").map(|a| a.iter().filter(|(k, _)| !matches!(k.as_slice(), b"K" | b"F" | b"V" | b"C")).map(|(k, v)| (k.clone(), v.clone())).collect()).unwrap_or_default();
        if !mouse.is_empty() {
            y.set("AA", mouse.iter().cloned().collect::<Dictionary>());
        }
        for key in ["DA", "Q"] {
            if let Some(v) = inherited(d, p.id, key) {
                y.set(key, v);
            }
        }
        let mk = own(d, &mut y, "MK");
        match turn {
            Some(r) => mk.set("R", r),
            None => drop(mk.remove(b"R")),
        }
        // A copy is turned like the original, as seen on the page, and can be moved.
        let own_turn = (int(d, dict(d, &x, "MK").unwrap_or(&Dictionary::new()), "R") - page_turn(d, p.id)).rem_euclid(360);
        let r = (int(d, mk, "R") + own_turn).rem_euclid(360);
        if r == 0 { drop(mk.remove(b"R")) } else { mk.set("R", r) }
        let f = int(d, &y, "F") & !LOCKED;
        y.set("F", f);
        let what = kind(d, n.id);
        match on {
            Some(on) => {
                let mut s = Dictionary::new();
                s.set(on, Object::Null);
                y.set("AP", dictionary! { "N" => s });
            }
            // A picture on a button cannot be drawn again, so it is taken over.
            None if what == "button" && dict(d, &x, "MK").is_some_and(|m| m.has(b"I")) => y.set("AP", x.get(b"AP").cloned().unwrap_or(Object::Null)),
            None => {}
        }
        d.objects.insert(w, y.into());
        let field = if same {
            // An earlier copy may have separated the field from its place already.
            let now = nodes(d).into_iter().find(|x| x.name == n.name).map_or(n.id, |x| x.id);
            let f = split(d, now)?;
            add_kid(d, f, w)?;
            f
        } else if let Some((_, f)) = new.get(&n.name).filter(|_| what == "radio") {
            add_kid(d, *f, w)?;
            *f
        } else {
            for key in ["FT", "Ff", "V", "DV", "MaxLen", "Opt", "TU", "AA", "PMD", barcode::KEY] {
                if let Some(mut v) = inherited(d, n.id, key) {
                    if let (true, Ok(a)) = (key == "AA", v.as_dict_mut()) {
                        mouse.iter().for_each(|(k, o)| a.set(k.clone(), o.clone()));
                    }
                    d.get_dictionary_mut(w)?.set(key, v);
                }
            }
            let name = free_name(&n.name, &|t| used(&taken, t));
            sums.extend(sums::calc(d, &all, n.id).map(|c| (w, c)));
            attach(d, w, &name)?;
            let f = if what == "radio" { split(d, w)? } else { w };
            taken.insert(name.clone());
            new.insert(n.name.clone(), (name, f));
            f
        };
        if !d.get_dictionary(w)?.has(b"AP") || what != "button" {
            paint::draw(d, e, field, w)?;
            redraw.insert(field);
        }
        made.push(w);
    }
    for (w, mut c) in sums {
        c.of.iter_mut().for_each(|o| if let Some((n, _)) = new.get(o) { *o = n.clone() });
        sums::set_calc(d, w, Some(&c))?;
    }
    if !same {
        // Copied barcodes and buttons go with the copies of their fields, where there are any.
        let to = |o: &str| Some(new.get(o).map_or(o.to_owned(), |n| n.0.clone()));
        for &w in &made {
            barcode::rename(d, w, &to)?;
            actions::rename(d, w, &to)?;
        }
    }
    settle(d, e, redraw)?;
    Ok(made)
}
fn add_kid(d: &mut Document, field: ObjectId, w: ObjectId) -> Result<()> {
    let mut kids = list(d, d.get_dictionary(field)?, "Kids");
    kids.push(w.into());
    d.get_dictionary_mut(field)?.set("Kids", kids);
    d.get_dictionary_mut(w)?.set("Parent", field);
    Ok(())
}
/// Moves one radio button into another group, or into a new one.
fn move_button(d: &mut Document, from: &Node, w: ObjectId, to: Option<ObjectId>, name: &str) -> Result<ObjectId> {
    let old = split(d, from.id)?;
    let was = d.get_dictionary(old)?.clone();
    let mut kids = refs(d, &was, "Kids");
    kids.retain(|k| *k != w);
    let on = on_state(d, w).unwrap_or("Yes".into());
    let new = match to {
        Some(t) => split(d, t)?,
        None => {
            let mut x = dictionary! { "FT" => "Btn", "Ff" => flags(d, old), "V" => "Off", "Kids" => Object::Array(vec![]) };
            if let Ok(t) = was.get(b"TU") {
                x.set("TU", t.clone());
            }
            let id = d.add_object(x);
            attach(d, id, name)?;
            id
        }
    };
    if kids.is_empty() {
        detach(d, old)?;
        d.objects.remove(&old);
    } else {
        let lost = was.get(b"V").ok().map(text).as_ref() == Some(&on) && !kids.iter().any(|&k| on_state(d, k).as_ref() == Some(&on));
        let x = d.get_dictionary_mut(old)?;
        x.set("Kids", kids.into_iter().map(Object::from).collect::<Vec<_>>());
        if lost {
            x.set("V", "Off");
        }
    }
    let names: Vec<String> = refs(d, d.get_dictionary(new)?, "Kids").into_iter().filter_map(|k| on_state(d, k)).collect();
    let free = free_name(&on, &|n| names.iter().any(|x| x == n));
    add_kid(d, new, w)?;
    let mut n = Dictionary::new();
    n.set(free, Object::Null);
    d.get_dictionary_mut(w)?.set("AP", dictionary! { "N" => n });
    Ok(new)
}
/// The page and number of each of these objects.
fn find(d: &Document, ids: &[ObjectId]) -> Result<Vec<At>> {
    let all = nodes(d);
    Ok(ids.iter().filter_map(|i| all.iter().flat_map(|n| &n.places).find(|p| p.id == *i)).map(|p| (p.page, p.at)).collect())
}
/// The numbers of the fields from top to bottom, and from left to right in each row.
pub(crate) fn by_rows(spots: &[(usize, Rect)]) -> Vec<usize> {
    let mut left = spots.to_vec();
    left.sort_by(|a, b| a.1.y.total_cmp(&b.1.y));
    let mut out = vec![];
    while !left.is_empty() {
        let first = left[0].1;
        let (mut row, rest): (Vec<_>, Vec<_>) = left.into_iter().enumerate().partition(|(i, (_, r))| {
            let shared = (first.y + first.h).min(r.y + r.h) - first.y.max(r.y);
            *i == 0 || shared > 0.5 * first.h.min(r.h)
        });
        row.sort_by(|a, b| a.1 .1.x.total_cmp(&b.1 .1.x));
        out.extend(row.iter().map(|r| r.1 .0));
        left = rest.into_iter().map(|r| r.1).collect();
    }
    out
}

impl Doc {
    /// Puts a picture into a picture field, or takes it out.
    pub fn set_picture(&mut self, page: usize, id: usize, data: Option<&[u8]>) -> Result<()> {
        let pic = data.map(crate::objects::upright).transpose()?;
        self.reform("Choose picture", crate::lock::FILL, |d, e| {
            let (n, p) = pick(&nodes(d), (page, id))?;
            if kind(d, n.id) != "picture" {
                bail!("This field does not hold a picture.");
            }
            let icon = match pic {
                None => None,
                Some(mut i) => {
                    // More points than a good printer shows only make the file big.
                    let [l, b, r, t] = rect(d, d.get_dictionary(p.id)?).context("This field is on no page.")?;
                    let most = ((r - l).max(t - b) / 72.0 * 400.0).max(300.0) as u32;
                    if i.width() > most || i.height() > most {
                        i = i.resize(most, most, image::imageops::FilterType::Lanczos3);
                    }
                    let (w, h) = (i.width(), i.height());
                    let x = crate::graphics::picture(d, w, h, &i.into_rgba8())?;
                    let content = format!("q {w} 0 0 {h} 0 0 cm /Im Do Q").into_bytes();
                    Some(d.add_object(lopdf::Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => vec![0.into(), 0.into(), (w as i64).into(), (h as i64).into()], "Resources" => dictionary! { "XObject" => dictionary! { "Im" => x } } }, content)))
                }
            };
            for p in &n.places {
                let mut w = d.get_dictionary(p.id)?.clone();
                let mk = own(d, &mut w, "MK");
                match icon {
                    Some(i) => mk.set("I", i),
                    None => drop(mk.remove(b"I")),
                }
                d.objects.insert(p.id, w.into());
                paint::draw(d, e, n.id, p.id)?;
            }
            Ok(())
        })
    }

    /// Adds copies of a page behind it, whose fields have names of their own.
    pub fn repeat_page(&mut self, page: usize, times: usize) -> Result<()> {
        if !(1..=100).contains(&times) {
            bail!("Between 1 and 100 copies can be added at a time.");
        }
        let count = self.page_count();
        let geo = self.geos([page])?.remove(&page).unwrap();
        self.reform("Repeat page", MODIFY, |d, e| {
            let mut pages = file::flat_pages(d, count)?;
            let from = pages[page];
            let all = nodes(d);
            let mut ids: Vec<At> = all.iter().filter(|n| !helper(d, n.id) && !kind(d, n.id).is_empty()).flat_map(|n| n.places.iter().filter(|p| p.page == page).map(|p| (p.page, p.at))).collect();
            ids.sort();
            crate::labels::lend(d, &pages, page);
            let links: Vec<Dictionary> = refs(d, d.get_dictionary(from)?, "Annots").into_iter().filter_map(|a| node(d, a)).filter(|x| name(d, x, "Subtype") == "Link").cloned().collect();
            for _ in 0..times {
                let mut p = d.get_dictionary(from)?.clone();
                // These belong to one page only.
                ["Annots", "StructParents", "B", "AA", "Metadata", "PieceInfo"].iter().for_each(|k| drop(p.remove(k.as_bytes())));
                let new = d.add_object(p);
                let mut annots: Vec<Object> = vec![];
                for l in &links {
                    let mut l = l.clone();
                    ["StructParent", "NM"].iter().for_each(|k| drop(l.remove(k.as_bytes())));
                    l.set("P", new);
                    annots.push(d.add_object(l).into());
                }
                d.get_dictionary_mut(new)?.set("Annots", annots);
                pages.insert(page + 1, new);
            }
            file::set_pages(d, &pages)?;
            for i in 1..=times {
                let geos = BTreeMap::from([(page, geo), (page + i, geo)]);
                copy(d, e, &ids, page + i, false, (0.0, 0.0), &geos)?;
            }
            // The new pages are there to be filled in.
            formdata::start_over(d, e, &|n| n.places.iter().all(|p| (page + 1..=page + times).contains(&p.page)))
        })
    }
}

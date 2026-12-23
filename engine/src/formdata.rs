//! What is filled into a form: in and out as FDF, XFDF, CSV and JSON, empty required fields, and starting again.
use crate::fields::*;
use crate::file::{dict, list};
use crate::lock::FILL;
use crate::{design, sums, Doc, Engine, Rect};
use anyhow::{bail, Context, Result};
use lopdf::{text_string, Document, Object, ObjectId};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// The value of one field.
#[derive(Serialize, Clone, Debug)]
pub struct Datum {
    pub name: String,
    pub kind: String,
    /// What is stored. Only a list can have more than one. A box that is not ticked has none.
    pub values: Vec<String>,
    pub tip: String,
    pub required: bool,
    pub readonly: bool,
    /// Hides what is typed, so its value is not handed out.
    pub password: bool,
    pub empty: bool,
    /// Where it shows first.
    pub page: Option<usize>,
    pub id: Option<usize>,
    pub rect: Option<Rect>,
}
/// Names and values. A field can have several values.
pub type Row = Vec<(String, Vec<String>)>;

#[derive(Serialize, Default, Debug)]
pub struct Imported {
    pub set: usize,
    /// Names that this form does not have.
    pub unknown: Vec<String>,
    /// Fields that did not take the value, and why.
    pub refused: Vec<(String, String)>,
}

#[derive(Deserialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum DataKind {
    Fdf,
    Xfdf,
    Csv,
    Json,
}

pub(crate) fn values(d: &Document, id: ObjectId) -> Vec<String> {
    let v = crate::paint::chosen(d, id);
    match kind(d, id) {
        "check" | "radio" => v.into_iter().filter(|v| v != "Off" && !v.is_empty()).take(1).collect(),
        _ => v.into_iter().filter(|v| !v.is_empty()).map(|v| v.replace("\r\n", "\n").replace('\r', "\n")).collect(),
    }
}

impl Doc {
    pub fn form_data(&mut self) -> Result<Vec<Datum>> {
        let mut d = self.parsed()?;
        tidy(&mut d)?;
        let all = nodes(&d);
        let geos = self.geos(all.iter().filter_map(|n| Some(n.places.first()?.page)).collect::<BTreeSet<_>>())?;
        let mut out = vec![];
        for n in &all {
            let kind = kind(&d, n.id);
            if helper(&d, n.id) || matches!(kind, "" | "button" | "picture" | "barcode") {
                continue;
            }
            let ff = flags(&d, n.id);
            let at = n.places.first();
            let values = if kind == "signature" { vec![] } else { values(&d, n.id) };
            let empty = if kind == "signature" { inherited(&d, n.id, "V").is_none() } else { values.iter().all(|v| v.trim().is_empty()) };
            out.push(Datum {
                name: n.name.clone(),
                kind: kind.into(),
                values,
                tip: inherited(&d, n.id, "TU").map(|t| text(&t)).unwrap_or_default(),
                required: ff & REQUIRED != 0,
                readonly: ff & READONLY != 0,
                password: kind == "text" && ff & PASSWORD != 0,
                empty,
                page: at.map(|p| p.page),
                id: at.map(|p| p.at),
                rect: at.and_then(|p| node(&d, p.id).and_then(|w| rect(&d, w)).map(|[l, b, r, t]| geos[&p.page].view_rect(l, b, r, t))),
            });
        }
        Ok(out)
    }
    /// The names and values that are handed out: no buttons, signatures or passwords.
    pub fn form_row(&mut self) -> Result<Row> {
        let row: Row = self.form_data()?.into_iter().filter(|f| f.kind != "signature" && !f.password).map(|f| (f.name, f.values)).collect();
        if row.is_empty() {
            bail!("This document has no form that can be filled in.");
        }
        Ok(row)
    }
    pub fn export_form(&mut self, kind: DataKind) -> Result<Vec<u8>> {
        let data: Vec<Datum> = self.form_data()?.into_iter().filter(|f| f.kind != "signature" && !f.password).collect();
        if data.is_empty() {
            bail!("This document has no form that can be filled in.");
        }
        let file = self.info().name;
        Ok(match kind {
            DataKind::Fdf => write_fdf(&data, &file),
            DataKind::Xfdf => write_xfdf(&data, &file).into_bytes(),
            DataKind::Json => {
                let of = |f: &Datum| match (f.kind.as_str(), &f.values[..]) {
                    ("check", v) => Value::Bool(!v.is_empty()),
                    (_, []) => Value::String(String::new()),
                    (_, [v]) => Value::String(v.clone()),
                    (_, v) => v.to_vec().into(),
                };
                let map: serde_json::Map<String, Value> = data.iter().map(|f| (f.name.clone(), of(f))).collect();
                serde_json::to_vec_pretty(&map)?
            }
            DataKind::Csv => csv(&[data.iter().map(|f| f.name.clone()).collect(), data.iter().map(cell).collect()]),
        })
    }
    /// Fills the form with these values. What does not fit is left as it was, and reported.
    pub fn import_form(&mut self, row: &Row) -> Result<Imported> {
        let locked = self.locked_fields();
        self.reform("Import form data", FILL, |d, e| {
            let all = nodes(d);
            if all.is_empty() {
                bail!("This document has no form that can be filled in.");
            }
            without_copy(d)?;
            let mut out = Imported::default();
            let mut redraw = BTreeSet::new();
            for (name, values) in row {
                let Some(n) = all.iter().find(|n| n.name == *name && !helper(d, n.id)) else {
                    out.unknown.push(name.clone());
                    continue;
                };
                if matches!(kind(d, n.id), "button" | "picture" | "signature" | "barcode" | "") {
                    continue;
                }
                if locked.contains(name) {
                    out.refused.push((name.clone(), "A signature locks this field.".into()));
                    continue;
                }
                match put(d, n, values) {
                    Ok(draw) => {
                        out.set += 1;
                        if draw {
                            redraw.insert(n.id);
                        }
                    }
                    Err(e) => out.refused.push((name.clone(), format!("{e:#}"))),
                }
            }
            if out.set == 0 {
                bail!("None of the fields in this file is in the form, or takes the value that the file has for it.");
            }
            design::settle(d, e, redraw)?;
            Ok(out)
        })
    }
    /// Puts every field back to what it held at the start.
    pub fn reset_form(&mut self) -> Result<()> {
        let locked = self.locked_fields();
        self.reform("Reset form", FILL, |d, e| {
            without_copy(d)?;
            start_over(d, e, &|n| !locked.contains(&n.name))
        })
    }
}
/// Sets fields back to their value at the start.
pub(crate) fn start_over(d: &mut Document, e: &Engine, which: &dyn Fn(&Node) -> bool) -> Result<()> {
    let mut redraw = BTreeSet::new();
    for n in nodes(d).iter().filter(|n| !n.places.is_empty() && which(n)) {
        let what = kind(d, n.id);
        if helper(d, n.id) || matches!(what, "button" | "picture" | "signature" | "barcode" | "") {
            continue;
        }
        let start = inherited(d, n.id, "DV");
        if matches!(what, "check" | "radio") {
            turn(d, n, &start.map(|v| text(&v)).unwrap_or("Off".into()))?;
            continue;
        }
        hold(d, n.id, start)?;
        redraw.insert(n.id);
    }
    design::settle(d, e, redraw)
}
/// Stores a value as it is, or makes the field empty.
pub(crate) fn hold(d: &mut Document, id: ObjectId, value: Option<Object>) -> Result<()> {
    let x = d.get_dictionary_mut(id)?;
    let bare = value.is_none();
    match value {
        Some(v) => x.set("V", v),
        None => drop(x.remove(b"V")),
    }
    x.remove(b"I");
    x.remove(b"RV");
    // The value of a group above would show through, or in some programs the one at the start.
    if bare && ["V", "DV"].iter().any(|k| inherited(d, id, k).is_some()) {
        d.get_dictionary_mut(id)?.set("V", text_string(""));
    }
    Ok(())
}
/// Takes out the second copy of the form, which Adobe programs would show instead of the new values.
pub(crate) fn without_copy(d: &mut Document) -> Result<()> {
    let mut f = form(d);
    if f.remove(b"XFA").is_some() {
        set_form(d, f)?;
    }
    Ok(())
}
/// Sets which button of a field is on.
fn turn(d: &mut Document, n: &Node, state: &str) -> Result<()> {
    d.get_dictionary_mut(n.id)?.set("V", Object::Name(state.into()));
    for p in &n.places {
        let on = on_state(d, p.id).is_some_and(|s| s == state);
        d.get_dictionary_mut(p.id)?.set("AS", Object::Name(if on { state } else { "Off" }.into()));
    }
    Ok(())
}
/// Sets a value that comes from a file. Returns whether the picture of the field has to be drawn again.
fn put(d: &mut Document, n: &Node, values: &[String]) -> Result<bool> {
    let what = kind(d, n.id);
    let first = values.first().map(String::as_str).unwrap_or_default();
    if matches!(what, "check" | "radio") {
        let states: Vec<String> = n.places.iter().filter_map(|p| on_state(d, p.id)).collect();
        // Some forms name their buttons 0, 1, 2 and keep the real values in a list.
        let named = options(d, n.id).iter().position(|o| o.0 == first).and_then(|i| states.get(i).cloned());
        let low = first.trim().to_lowercase();
        let state = if first.trim().is_empty() || first == "Off" {
            "Off".into()
        } else if let Some(s) = states.iter().find(|s| *s == first).cloned().or(named) {
            s
        } else if what == "check" && matches!(low.as_str(), "true" | "yes" | "on" | "1" | "x") && !states.is_empty() {
            states[0].clone()
        } else if what == "check" && matches!(low.as_str(), "false" | "no" | "off" | "0") {
            "Off".into()
        } else {
            bail!("“{first}” is not one of the choices.");
        };
        turn(d, n, &state)?;
        return Ok(false);
    }
    let value = match what {
        "text" => {
            let v = sums::accept(d, n.id, first, true)?;
            let max = inherited(d, n.id, "MaxLen").and_then(|m| m.as_i64().ok()).unwrap_or(0);
            if max > 0 && v.encode_utf16().count() as i64 > max {
                bail!("The value is longer than {max} characters.");
            }
            text_string(&v)
        }
        _ => {
            let all = options(d, n.id);
            let ff = flags(d, n.id);
            let known = |v: &str| all.iter().find(|o| o.0 == v).or(all.iter().find(|o| o.1 == v)).map(|o| o.0.clone());
            let mut want: Vec<String> = values.iter().filter(|v| !v.is_empty()).cloned().collect();
            if what == "list" && want.len() == 1 && known(&want[0]).is_none() {
                want = want[0].split("; ").map(str::to_owned).collect();
            }
            if want.len() > 1 && (what != "list" || ff & SEVERAL == 0) {
                bail!("Only one of the choices can be picked.");
            }
            let mut picked = vec![];
            for w in &want {
                match known(w) {
                    Some(k) => picked.push(text_string(&k)),
                    None if what == "combo" && ff & EDIT != 0 => picked.push(text_string(w)),
                    None => bail!("“{w}” is not one of the choices."),
                }
            }
            if picked.len() > 1 { picked.into() } else { picked.pop().unwrap_or(text_string("")) }
        }
    };
    let x = d.get_dictionary_mut(n.id)?;
    x.set("V", value);
    // The chosen rows by number, and a formatted copy of the text. Both would contradict the new value.
    x.remove(b"I");
    x.remove(b"RV");
    Ok(true)
}

// ---- Writing

/// The value as one piece of text, for a table.
fn cell(f: &Datum) -> String {
    match (f.kind.as_str(), f.values.is_empty()) {
        ("check" | "radio", true) => "Off".into(),
        _ => f.values.join("; "),
    }
}
fn csv(rows: &[Vec<String>]) -> Vec<u8> {
    // The mark at the start tells spreadsheet programs that this is UTF-8.
    let mut out = String::from("\u{feff}");
    for r in rows {
        let cells: Vec<String> = r.iter().map(|c| if c.contains(['"', ',', ';', '\n', '\r', '\t']) || c.starts_with(' ') || c.ends_with(' ') { format!("\"{}\"", c.replace('"', "\"\"")) } else { c.clone() }).collect();
        out += &(cells.join(",") + "\r\n");
    }
    out.into_bytes()
}
/// One table of several filled copies of a form: a line for each, and a column for each field in any of them.
pub fn form_table(rows: &[(String, Row)]) -> Result<Vec<u8>> {
    if rows.is_empty() {
        bail!("There is no form to put into a table.");
    }
    let mut names: Vec<&String> = vec![];
    for (n, _) in rows.iter().flat_map(|r| &r.1) {
        if !names.contains(&n) {
            names.push(n);
        }
    }
    let mut out = vec![std::iter::once(FILE_COLUMN.to_owned()).chain(names.iter().map(|n| (*n).clone())).collect::<Vec<_>>()];
    for (file, row) in rows {
        let map: BTreeMap<&String, &Vec<String>> = row.iter().map(|(n, v)| (n, v)).collect();
        out.push(std::iter::once(file.clone()).chain(names.iter().map(|n| map.get(n).map(|v| v.join("; ")).unwrap_or_default())).collect());
    }
    Ok(csv(&out))
}
const FILE_COLUMN: &str = "File name";

/// The fields as a tree: groups with what is in them, in their order.
enum Tree<'a> {
    Leaf(&'a Datum),
    Group(Vec<(String, Tree<'a>)>),
}
fn tree(data: &[Datum]) -> Vec<(String, Tree<'_>)> {
    let mut root = vec![];
    for f in data {
        let parts: Vec<&str> = f.name.split('.').collect();
        let mut at = &mut root;
        for (i, p) in parts.iter().enumerate() {
            if i + 1 == parts.len() {
                at.push((p.to_string(), Tree::Leaf(f)));
                break;
            }
            let k = match at.iter().position(|(n, t)| n == p && matches!(t, Tree::Group(_))) {
                Some(k) => k,
                None => {
                    at.push((p.to_string(), Tree::Group(vec![])));
                    at.len() - 1
                }
            };
            let Tree::Group(g) = &mut at[k].1 else { break };
            at = g;
        }
    }
    root
}
pub(crate) fn write_fdf(data: &[Datum], file: &str) -> Vec<u8> {
    let s = |t: &str| -> String {
        let Object::String(b, _) = text_string(t) else { return "()".into() };
        format!("<{}>", b.iter().map(|b| format!("{b:02X}")).collect::<String>())
    };
    let name = |t: &str| -> String { t.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-_+".contains(&b) { (b as char).to_string() } else { format!("#{b:02X}") }).collect() };
    fn go(t: &[(String, Tree)], s: &dyn Fn(&str) -> String, name: &dyn Fn(&str) -> String) -> String {
        t.iter().map(|(n, t)| match t {
            Tree::Group(g) => format!("<</T {}/Kids [\n{}]>>\n", s(n), go(g, s, name)),
            Tree::Leaf(f) => {
                let v = match (f.kind.as_str(), &f.values[..]) {
                    ("check" | "radio", v) => format!("/{}", name(v.first().map_or("Off", |v| v))),
                    (_, []) => "()".into(),
                    (_, [v]) => s(v),
                    (_, v) => format!("[{}]", v.iter().map(|v| s(v)).collect::<Vec<_>>().join(" ")),
                };
                format!("<</T {}/V {v}>>\n", s(n))
            }
        }).collect()
    }
    let mut out = b"%FDF-1.2\n%\xE2\xE3\xCF\xD3\n".to_vec();
    out.extend(format!("1 0 obj\n<</FDF <</F {}/Fields [\n{}]>>>>\nendobj\ntrailer\n<</Root 1 0 R>>\n%%EOF\n", s(file), go(&tree(data), &s, &name)).bytes());
    out
}
pub(crate) fn write_xfdf(data: &[Datum], file: &str) -> String {
    fn esc(t: &str) -> String {
        t.chars().filter(|c| !c.is_control() || matches!(c, '\n' | '\t')).map(|c| match c {
            '&' => "&amp;".into(),
            '<' => "&lt;".into(),
            '>' => "&gt;".into(),
            '"' => "&quot;".into(),
            '\n' => "&#10;".into(),
            '\t' => "&#9;".into(),
            c => c.to_string(),
        }).collect()
    }
    fn go(t: &[(String, Tree)]) -> String {
        t.iter().map(|(n, t)| {
            let inner = match t {
                Tree::Group(g) => format!("\n{}", go(g)),
                Tree::Leaf(f) if f.values.is_empty() => format!("<value>{}</value>", if matches!(f.kind.as_str(), "check" | "radio") { "Off" } else { "" }),
                Tree::Leaf(f) => f.values.iter().map(|v| format!("<value>{}</value>", esc(v))).collect(),
            };
            format!("<field name=\"{}\">{inner}</field>\n", esc(n))
        }).collect()
    }
    format!("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<xfdf xmlns=\"http://ns.adobe.com/xfdf/\" xml:space=\"preserve\">\n<f href=\"{}\"/>\n<fields>\n{}</fields>\n</xfdf>\n", esc(file), go(&tree(data)))
}

// ---- Reading

/// Reads a data file of any of the four kinds. Only a table can have more than one row.
pub fn read_form_data(bytes: &[u8]) -> Result<Vec<Row>> {
    let start = bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(bytes);
    if bytes[..bytes.len().min(1024)].windows(5).any(|w| w == b"%FDF-") {
        return read_fdf(bytes).map(|r| vec![r]);
    }
    let t = match std::str::from_utf8(start) {
        Ok(t) => t.to_owned(),
        // Older spreadsheet programs write UTF-16, or the code page of Windows.
        Err(_) if bytes.starts_with(&[0xFF, 0xFE]) => String::from_utf16_lossy(&bytes[2..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<_>>()),
        Err(_) => start.iter().map(|&b| if b < 0x80 { b as char } else { (b as u32..=0x2122).filter_map(char::from_u32).find(|c| crate::paint::code(*c) == Some(b)).unwrap_or('?') }).collect(),
    };
    let head = t.trim_start();
    if head.starts_with('{') || head.starts_with('[') {
        read_json(head)
    } else if head.starts_with('<') {
        read_xfdf(head).map(|r| vec![r])
    } else {
        read_csv(&t)
    }
}
fn read_json(t: &str) -> Result<Vec<Row>> {
    fn row(m: &serde_json::Map<String, Value>, up: &str, out: &mut Row) {
        for (k, v) in m {
            let name = if up.is_empty() { k.clone() } else { format!("{up}.{k}") };
            let word = |v: &Value| match v {
                Value::String(s) => s.clone(),
                Value::Null => String::new(),
                v => v.to_string(),
            };
            match v {
                Value::Object(m) => row(m, &name, out),
                Value::Array(a) => out.push((name, a.iter().map(word).collect())),
                v => out.push((name, vec![word(v)])),
            }
        }
    }
    let v: Value = serde_json::from_str(t).ok().context("This JSON file could not be read.")?;
    let all = match v {
        Value::Array(a) => a,
        v => vec![v],
    };
    let rows: Vec<Row> = all.iter().filter_map(Value::as_object).map(|m| { let mut r = vec![]; row(m, "", &mut r); r }).filter(|r| !r.is_empty()).collect();
    if rows.is_empty() {
        bail!("This JSON file has no names with values.");
    }
    Ok(rows)
}
fn read_xfdf(t: &str) -> Result<Row> {
    // Parts that are fetched or defined elsewhere are not allowed by the reader, so nothing is loaded from outside.
    let x = roxmltree::Document::parse(t).ok().context("This XFDF file could not be read.")?;
    fn go(n: roxmltree::Node, up: &str, out: &mut Row, depth: usize) {
        for f in n.children().filter(|c| c.tag_name().name() == "field") {
            let part = f.attribute("name").unwrap_or_default();
            let name = if up.is_empty() { part.to_owned() } else { format!("{up}.{part}") };
            let v: Vec<String> = f.children().filter(|c| c.tag_name().name() == "value").map(|c| c.descendants().filter_map(|t| if t.is_text() { t.text() } else { None }).collect()).collect();
            if !v.is_empty() {
                out.push((name.clone(), v));
            }
            if depth < 32 {
                go(f, &name, out, depth + 1);
            }
        }
    }
    let mut out = vec![];
    if x.root_element().tag_name().name() == "xfdf" {
        x.root_element().children().filter(|c| c.tag_name().name() == "fields").for_each(|f| go(f, "", &mut out, 0));
    }
    if out.is_empty() {
        bail!("This file has no form data.");
    }
    Ok(out)
}
fn read_csv(t: &str) -> Result<Vec<Row>> {
    // Spreadsheet programs separate with what is usual in the country.
    let first = t.lines().next().unwrap_or_default();
    let mut quoted = false;
    let mut count = [(',', 0), (';', 0), ('\t', 0)];
    for c in first.chars() {
        quoted ^= c == '"';
        if !quoted {
            count.iter_mut().filter(|k| k.0 == c).for_each(|k| k.1 += 1);
        }
    }
    let sep = count.iter().rev().max_by_key(|k| k.1).unwrap().0;
    let mut table: Vec<Vec<String>> = vec![vec![String::new()]];
    let mut c = t.chars().peekable();
    let mut inside = false;
    while let Some(x) = c.next() {
        let row = table.last_mut().unwrap();
        let cell = row.last_mut().unwrap();
        match x {
            '"' if inside && c.peek() == Some(&'"') => { c.next(); cell.push('"') }
            '"' if inside => inside = false,
            '"' if cell.is_empty() => inside = true,
            x if inside => cell.push(x),
            x if x == sep => row.push(String::new()),
            '\r' => {}
            '\n' => table.push(vec![String::new()]),
            x => cell.push(x),
        }
    }
    if inside {
        bail!("This table is damaged: a quotation mark is missing.");
    }
    table.retain(|r| r.iter().any(|c| !c.is_empty()));
    if table.len() < 2 {
        bail!("No form data was found. A table needs a line with the names of the fields, and at least one line with values.");
    }
    let names = table.remove(0);
    Ok(table.into_iter().map(|r| names.iter().zip(r).filter(|(n, _)| !n.trim().is_empty() && *n != FILE_COLUMN).map(|(n, v)| (n.trim().to_owned(), vec![v])).collect()).collect())
}
/// FDF has the objects of a PDF file but no list of where they are. That list is added, and then it is read like one.
fn read_fdf(b: &[u8]) -> Result<Row> {
    let mut pdf = b"%PDF-1.7\n".to_vec();
    let from = b.windows(5).position(|w| w == b"%FDF-").unwrap_or(0);
    let shift = pdf.len();
    pdf.extend(&b[from..]);
    pdf.push(b'\n');
    let body = &b[from..];
    let mut at: BTreeMap<u32, (usize, u32)> = BTreeMap::new();
    for o in crate::surgery::scan(body).iter().filter(|o| o.name == b"obj" && o.args.len() >= 2) {
        let n = |i: usize| std::str::from_utf8(&body[o.args[i].clone()]).ok()?.parse::<u32>().ok();
        let k = o.args.len();
        if let (Some(id), Some(g)) = (n(k - 2), n(k - 1)) {
            at.insert(id, (o.args[k - 2].start + shift, g));
        }
    }
    let end = pdf.len();
    pdf.extend(b"xref\n0 1\n0000000000 65535 f \n");
    for (id, (at, g)) in &at {
        pdf.extend(format!("{id} 1\n{at:010} {g:05} n \n").bytes());
    }
    let root = at.keys().next().context("This FDF file could not be read.")?;
    pdf.extend(format!("trailer\n<</Size {}/Root {root} 0 R>>\nstartxref\n{end}\n%%EOF\n", at.keys().last().unwrap_or(&0) + 1).bytes());
    let d = Document::load_mem(&pdf).ok().context("This FDF file could not be read.")?;
    fn go(d: &Document, o: &Object, up: &str, out: &mut Row, depth: usize) {
        let Some(x) = d.dereference(o).ok().and_then(|o| o.1.as_dict().ok()) else { return };
        let part = text_of(d, x, "T");
        let name = if up.is_empty() || part.is_empty() { format!("{up}{part}") } else { format!("{up}.{part}") };
        match crate::file::get(d, x, "V") {
            Some(Object::Array(a)) => out.push((name.clone(), a.iter().filter_map(|o| d.dereference(o).ok()).map(|o| text(o.1)).collect())),
            Some(_) => out.push((name.clone(), vec![text_of(d, x, "V")])),
            None => {}
        }
        if depth < 32 {
            list(d, x, "Kids").iter().for_each(|k| go(d, k, &name, out, depth + 1));
        }
    }
    let fdf = d.objects.values().filter_map(|o| o.as_dict().ok()).find_map(|x| dict(&d, x, "FDF")).context("This file has no form data.")?;
    let mut out = vec![];
    list(&d, fdf, "Fields").iter().for_each(|f| go(&d, f, "", &mut out, 0));
    if out.is_empty() {
        bail!("This file has no form data.");
    }
    Ok(out)
}

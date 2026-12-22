//! Number and date formats, and simple calculations between fields.
//!
//! No script from a file is ever run. A few calls that every form program knows are recognized by their text, and
//! their meaning is worked out here. Only those calls are written, too.
use crate::fields::*;
use crate::file::{dict, get, refs};
use crate::Result;
use anyhow::{bail, Context};
use lopdf::{dictionary, text_string, Dictionary, Document, Object, ObjectId};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// How a value is shown, and what may be typed.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum FieldFormat {
    #[default]
    None,
    /// `style`: 0 is 1,234.56, 1 is 1234.56, 2 is 1.234,56, 3 is 1234,56.
    Number { decimals: usize, style: u8, #[serde(default)] symbol: String, #[serde(default)] before: bool },
    /// The pattern is made of d, dd, m, mm, mmm, mmmm, yy and yyyy.
    Date { pattern: String },
    /// Something else that another program put there. It stays as it is.
    Other,
}

/// What a field is worked out from.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Calc {
    /// sum, product, average, min, max, difference (the first minus all others), or other.
    pub op: String,
    #[serde(default)]
    pub of: Vec<String>,
}

const OPS: [(&str, &str); 5] = [("sum", "SUM"), ("product", "PRD"), ("average", "AVG"), ("min", "MIN"), ("max", "MAX")];

// ---- Reading and writing the known calls

#[derive(Debug, PartialEq)]
enum Arg {
    Text(String),
    Number(f64),
    Bool(bool),
    List(Vec<String>),
}

/// Reads a script that is nothing but one call with plain values.
fn call(js: &str) -> Option<(String, Vec<Arg>)> {
    struct R<'a>(&'a str);
    impl R<'_> {
        fn eat(&mut self, t: &str) -> bool {
            self.0 = self.0.trim_start();
            match self.0.strip_prefix(t) {
                Some(r) => { self.0 = r; true }
                None => false,
            }
        }
        fn word(&mut self) -> String {
            self.0 = self.0.trim_start();
            let n = self.0.find(|c: char| !c.is_ascii_alphanumeric() && c != '_').unwrap_or(self.0.len());
            let (w, r) = self.0.split_at(n);
            self.0 = r;
            w.into()
        }
        fn string(&mut self) -> Option<String> {
            self.0 = self.0.trim_start();
            let end = self.0.chars().next().filter(|c| matches!(c, '"' | '\''))?;
            let mut out = String::new();
            let mut i = self.0.char_indices().skip(1);
            while let Some((at, c)) = i.next() {
                match c {
                    '\\' => match i.next()?.1 {
                        'n' => out.push('\n'),
                        't' => out.push('\t'),
                        'u' => out.push(char::from_u32(u32::from_str_radix(&(0..4).filter_map(|_| i.next()).map(|c| c.1).collect::<String>(), 16).ok()?)?),
                        c => out.push(c),
                    },
                    c if c == end => {
                        self.0 = &self.0[at + 1..];
                        return Some(out);
                    }
                    c => out.push(c),
                }
            }
            None
        }
        fn strings(&mut self, end: &str) -> Option<Vec<String>> {
            let mut out = vec![];
            while !self.eat(end) {
                out.push(self.string()?);
                if !self.eat(",") {
                    return self.eat(end).then_some(out);
                }
            }
            Some(out)
        }
        fn arg(&mut self) -> Option<Arg> {
            self.0 = self.0.trim_start();
            if self.0.starts_with(['"', '\'']) {
                return self.string().map(Arg::Text);
            }
            if self.eat("[") {
                return self.strings("]").map(Arg::List);
            }
            if self.0.starts_with(|c: char| c.is_ascii_digit() || c == '-' || c == '.') {
                let n = self.0.find(|c: char| !c.is_ascii_digit() && c != '-' && c != '.').unwrap_or(self.0.len());
                let v = self.0[..n].parse().ok()?;
                self.0 = &self.0[n..];
                return Some(Arg::Number(v));
            }
            match self.word().as_str() {
                "true" => Some(Arg::Bool(true)),
                "false" => Some(Arg::Bool(false)),
                "new" if self.word() == "Array" && self.eat("(") => self.strings(")").map(Arg::List),
                _ => None,
            }
        }
    }
    let mut r = R(js);
    let name = r.word();
    let mut args = vec![];
    if name.is_empty() || !r.eat("(") {
        return None;
    }
    while !r.eat(")") {
        args.push(r.arg()?);
        if !r.eat(",") {
            if !r.eat(")") {
                return None;
            }
            break;
        }
    }
    r.eat(";");
    r.0.trim().is_empty().then_some((name, args))
}
fn quote(s: &str) -> String {
    let mut out = String::from("\"");
    for u in s.chars() {
        match u {
            '"' | '\\' => out.extend(['\\', u]),
            ' '..='~' => out.push(u),
            _ => u.encode_utf16(&mut [0; 2]).iter().for_each(|n| out += &format!("\\u{n:04x}")),
        }
    }
    out + "\""
}

/// The script that a field runs for one event: K for typing, F for showing, C for calculating.
fn script(d: &Document, id: ObjectId, event: &str) -> Option<String> {
    let mut at = node(d, id)?;
    for _ in 0..64 {
        if let Some(a) = dict(d, at, "AA").and_then(|a| dict(d, a, event)) {
            return (crate::file::name(d, a, "S") == "JavaScript").then(|| text_of(d, a, "JS"));
        }
        at = node(d, at.get(b"Parent").ok()?.as_reference().ok()?)?;
    }
    None
}
fn set_script(d: &mut Document, id: ObjectId, event: &str, js: Option<String>) -> Result<()> {
    let mut x = d.get_dictionary(id)?.clone();
    let aa = crate::file::own(d, &mut x, "AA");
    match js {
        Some(js) => aa.set(event, dictionary! { "S" => "JavaScript", "JS" => text_string(&js) }),
        None => drop(aa.remove(event.as_bytes())),
    }
    if aa.is_empty() {
        x.remove(b"AA");
    }
    d.objects.insert(id, x.into());
    Ok(())
}

const DATES: [&str; 12] = ["m/d", "m/d/yy", "mm/dd/yy", "mm/yy", "d-mmm", "d-mmm-yy", "dd-mmm-yy", "yy-mm-dd", "mmm-yy", "mmmm-yy", "mmm d, yyyy", "mmmm d, yyyy"];

/// What a format does with a value. Percentages are only read, so they are not a `FieldFormat`.
enum Shape {
    Number { decimals: usize, style: u8, symbol: String, before: bool, brackets: bool },
    Percent { decimals: usize, style: u8 },
    Date(String),
}
fn shape(d: &Document, id: ObjectId) -> Option<Shape> {
    let (name, a) = call(&script(d, id, "F")?)?;
    let n = |i: usize| match a.get(i) { Some(Arg::Number(v)) => Some(*v as i64), _ => None };
    let decimals = || n(0).map(|v| v.clamp(0, 10) as usize);
    let style = || n(1).map(|v| v.clamp(0, 4) as u8);
    Some(match name.as_str() {
        "AFNumber_Format" => Shape::Number {
            decimals: decimals()?,
            style: style()?,
            symbol: match a.get(4) { Some(Arg::Text(t)) => t.clone(), _ => String::new() },
            before: a.get(5) == Some(&Arg::Bool(true)),
            brackets: matches!(n(2), Some(2 | 3)),
        },
        "AFPercent_Format" => Shape::Percent { decimals: decimals()?, style: style()? },
        "AFDate_FormatEx" => match a.first() { Some(Arg::Text(t)) if parts(t).is_some() => Shape::Date(t.clone()), _ => return None },
        "AFDate_Format" => Shape::Date((*DATES.get(usize::try_from(n(0)?).ok()?)?).into()),
        _ => return None,
    })
}
pub(crate) fn format(d: &Document, id: ObjectId) -> FieldFormat {
    if script(d, id, "F").is_none() && script(d, id, "K").is_none() {
        return FieldFormat::None;
    }
    match shape(d, id) {
        Some(Shape::Number { decimals, style, symbol, before, brackets: false }) if style < 4 => FieldFormat::Number { decimals, style, symbol, before },
        Some(Shape::Date(pattern)) => FieldFormat::Date { pattern },
        _ => FieldFormat::Other,
    }
}
pub(crate) fn set_format(d: &mut Document, id: ObjectId, f: &FieldFormat) -> Result<()> {
    let js = match f {
        FieldFormat::Other => return Ok(()),
        FieldFormat::None => None,
        FieldFormat::Number { decimals, style, symbol, before } => {
            if *decimals > 10 || *style > 3 || symbol.chars().count() > 12 || symbol.chars().any(char::is_control) {
                bail!("This number format cannot be used.");
            }
            Some(format!("AFNumber_Format({decimals}, {style}, 0, 0, {}, {before});", quote(symbol)))
        }
        FieldFormat::Date { pattern } => {
            parts(pattern).context("Write the date format with d, m and y, for example dd/mm/yyyy.")?;
            Some(format!("AFDate_FormatEx({});", quote(pattern)))
        }
    };
    // A rule for typing that another program made for the old format would contradict the new one.
    set_script(d, id, "K", None)?;
    set_script(d, id, "F", js)
}

// ---- Values

/// A number as it is stored: with a dot, and nothing else.
pub(crate) fn plain(v: f64) -> String {
    // Ten decimals hide the small errors of sums. A number that was typed is short already.
    let short = v.to_string();
    let s = if short.split_once('.').is_none_or(|p| p.1.len() <= 10) { format!("{short}.") } else { format!("{v:.10}") };
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() { "0".into() } else { s.into() }
}
/// Reads a number the way people write it, with separators and signs of money. `comma` is what stands before the decimals.
fn read_number(t: &str, comma: bool, symbol: &str) -> Option<f64> {
    let t = t.trim();
    let t = if symbol.trim().is_empty() { t.to_owned() } else { t.replace(symbol.trim(), "") };
    let mut s: String = t.chars().filter(|c| !c.is_whitespace() && !matches!(c, '\'' | '’' | '\u{202f}' | '%')).collect();
    s = s.trim_matches(|c: char| "€$£¥₹৳".contains(c)).replace('−', "-");
    let brackets = s.starts_with('(') && s.ends_with(')');
    let s = if brackets { &s[1..s.len() - 1] } else { &s[..] };
    let (point, group) = if comma { (',', '.') } else { ('.', ',') };
    let digits = s.trim_start_matches(['-', '+']);
    let (whole, rest) = digits.split_once(point).unwrap_or((digits, ""));
    let grouped = {
        let g: Vec<&str> = whole.split(group).collect();
        g.len() > 1 && (1..=3).contains(&g[0].len()) && g[1..].iter().all(|p| p.len() == 3)
    };
    let out = if whole.contains(group) && !grouped {
        // 1234.5 where a comma is usual, or the other way round.
        if digits.contains(point) || digits.matches(group).count() > 1 {
            return None;
        }
        digits.replace(group, ".")
    } else {
        format!("{}.{rest}", whole.replace(group, ""))
    };
    if !out.chars().any(|c| c.is_ascii_digit()) || !out.chars().all(|c| c.is_ascii_digit() || c == '.') {
        return None;
    }
    let v: f64 = out.trim_end_matches('.').parse().ok()?;
    Some(if s.starts_with('-') || brackets { -v } else { v })
}
fn show_number(v: f64, decimals: usize, style: u8) -> String {
    // Halves go up even if the computer stores them a hair too small.
    let k = 10f64.powi(decimals as i32);
    let r = (v.abs() * k * (1.0 + 1e-14) + 1e-9).round() / k;
    let s = format!("{r:.decimals$}");
    let (whole, rest) = s.split_once('.').unwrap_or((&s, ""));
    let (group, point) = match style { 0 => (",", "."), 1 => ("", "."), 2 => (".", ","), 3 => ("", ","), _ => ("'", ".") };
    let mut out = String::new();
    for (i, c) in whole.chars().enumerate() {
        if i > 0 && (whole.len() - i) % 3 == 0 {
            out += group;
        }
        out.push(c);
    }
    if !rest.is_empty() {
        out = out + point + rest;
    }
    out
}

#[derive(Clone, Debug, PartialEq)]
enum Part {
    Day(usize),
    Month(usize),
    Year(usize),
    Between(String),
}
/// Takes a date pattern apart. Patterns with the time of day are not known.
fn parts(p: &str) -> Option<Vec<Part>> {
    let mut out: Vec<Part> = vec![];
    let c: Vec<char> = p.chars().collect();
    let mut i = 0;
    while i < c.len() {
        let n = c[i..].iter().take_while(|x| **x == c[i]).count();
        match c[i] {
            'd' if n <= 2 => out.push(Part::Day(n)),
            'm' if n <= 4 => out.push(Part::Month(n)),
            'y' if n == 2 || n == 4 => out.push(Part::Year(n)),
            x if x.is_alphabetic() || x.is_control() => return None,
            x => {
                let t: String = std::iter::repeat_n(x, n).collect();
                match out.last_mut() {
                    Some(Part::Between(b)) => *b += &t,
                    _ => out.push(Part::Between(t)),
                }
            }
        }
        i += n;
    }
    let has = |f: &dyn Fn(&Part) -> bool| out.iter().filter(|p| f(p)).count();
    let (d, m, y) = (has(&|p| matches!(p, Part::Day(_))), has(&|p| matches!(p, Part::Month(_))), has(&|p| matches!(p, Part::Year(_))));
    (d <= 1 && m == 1 && y <= 1 && d + y > 0).then_some(out)
}
const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];

/// Year, month and day of a date that was typed. The pattern tells what comes first.
fn read_date(t: &str, pattern: &str) -> Option<(i32, u32, u32)> {
    let all = parts(pattern)?;
    let mut words: Vec<String> = vec![];
    for c in t.chars() {
        let fits = words.last().and_then(|w| w.chars().next()).is_some_and(|f| c.is_alphanumeric() && f.is_ascii_digit() == c.is_ascii_digit());
        if fits { words.last_mut().unwrap().push(c) } else if c.is_alphanumeric() { words.push(c.into()) } else { words.push(String::new()) }
    }
    words.retain(|w| !w.is_empty());
    // Endings such as in 3rd.
    words.retain(|w| !matches!(w.to_lowercase().as_str(), "st" | "nd" | "rd" | "th" | "of"));
    let month = |w: &str| -> Option<u32> {
        if let Ok(n) = w.parse() {
            return Some(n);
        }
        let w = w.to_lowercase();
        (w.len() >= 3).then(|| MONTHS.iter().position(|m| m.to_lowercase().starts_with(&w))).flatten().map(|i| i as u32 + 1)
    };
    let mut want: Vec<char> = all.iter().filter_map(|p| match p { Part::Day(_) => Some('d'), Part::Month(_) => Some('m'), Part::Year(_) => Some('y'), _ => None }).collect();
    let named = words.iter().position(|w| w.chars().all(char::is_alphabetic));
    if words.len() == 1 && words[0].len() == 8 && want.len() == 3 {
        // 31122026
        let w = words[0].clone();
        let mut at = 0;
        words = want.iter().map(|c| { let n = if *c == 'y' { 4 } else { 2 }; at += n; w[at - n..at].to_owned() }).collect();
    } else if words.len() == 3 && words[0].len() == 4 && want.len() == 3 {
        want = vec!['y', 'm', 'd'];
    } else if let (Some(n), 3) = (named, want.len()) {
        // A month in letters can only be the month. The day comes before the year.
        want = vec!['d', 'y'];
        want.insert(n.min(2), 'm');
    }
    if words.len() != want.len() {
        return None;
    }
    let (mut y, mut m, mut d) = (2000, 1, 1);
    for (c, w) in want.iter().zip(&words) {
        match c {
            'd' => d = w.parse().ok()?,
            'm' => m = month(w)?,
            _ => {
                y = w.parse().ok()?;
                match w.len() {
                    1 | 2 => y += if y < 50 { 2000 } else { 1900 },
                    4 => {}
                    _ => return None,
                }
            }
        }
    }
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let last = match m { 2 => if leap || !want.contains(&'y') { 29 } else { 28 }, 4 | 6 | 9 | 11 => 30, 1..=12 => 31, _ => return None };
    (1..=last).contains(&d).then_some((y, m, d))
}
fn show_date((y, m, d): (i32, u32, u32), pattern: &str) -> String {
    let month = MONTHS[(m as usize - 1).min(11)];
    parts(pattern).unwrap_or_default().iter().map(|p| match p {
        Part::Day(1) => d.to_string(),
        Part::Day(_) => format!("{d:02}"),
        Part::Month(1) => m.to_string(),
        Part::Month(2) => format!("{m:02}"),
        Part::Month(3) => month[..3].into(),
        Part::Month(_) => month.into(),
        Part::Year(2) => format!("{:02}", y.rem_euclid(100)),
        Part::Year(_) => format!("{y:04}"),
        Part::Between(t) => t.clone(),
    }).collect()
}

/// Checks what was typed into a field with a format, and brings it into the form in which it is stored.
/// `stored` says that the value comes from a file with stored values, where numbers always have a dot.
pub(crate) fn accept(d: &Document, id: ObjectId, value: &str, stored: bool) -> Result<String> {
    if value.trim().is_empty() || kind(d, id) != "text" {
        return Ok(value.into());
    }
    let number = |style: u8, symbol: &str| {
        let direct = stored.then(|| value.trim().parse::<f64>().ok().filter(|v| v.is_finite())).flatten();
        direct.or_else(|| read_number(value, matches!(style, 2 | 3), symbol)).map(plain).context("This field takes a number.")
    };
    match shape(d, id) {
        Some(Shape::Number { style, symbol, .. }) => number(style, &symbol),
        Some(Shape::Percent { style, .. }) => number(style, "%"),
        Some(Shape::Date(p)) => read_date(value, &p).map(|v| show_date(v, &p)).with_context(|| format!("This field takes a date like {}.", show_date((2026, 12, 31), &p))),
        None => Ok(value.into()),
    }
}
/// Whether the value of a field is shown differently from how it is stored.
pub(crate) fn formatted(d: &Document, id: ObjectId) -> bool {
    kind(d, id) == "text" && shape(d, id).is_some()
}
/// The value of a field as it is shown.
pub(crate) fn shown(d: &Document, id: ObjectId) -> String {
    let v = chosen_text(d, id);
    if v.trim().is_empty() {
        return v;
    }
    match (kind(d, id), shape(d, id)) {
        ("combo", _) => options(d, id).into_iter().find(|o| o.0 == v).map_or(v, |o| o.1),
        ("text", Some(Shape::Number { decimals, style, symbol, before, brackets })) => {
            let Some(n) = number_of(&v) else { return v };
            let s = show_number(n, decimals, style);
            let minus = n < 0.0 && s.chars().any(|c| ('1'..='9').contains(&c));
            let s = if before { format!("{symbol}{s}") } else { format!("{s}{symbol}") };
            if !minus { s } else if brackets { format!("({s})") } else { format!("-{s}") }
        }
        ("text", Some(Shape::Percent { decimals, style })) => {
            let Some(n) = number_of(&v) else { return v };
            format!("{}{}%", if n < 0.0 { "-" } else { "" }, show_number(n * 100.0, decimals, style))
        }
        ("text", Some(Shape::Date(p))) => read_date(&v, &p).map_or(v, |d| show_date(d, &p)),
        _ => v,
    }
}
fn chosen_text(d: &Document, id: ObjectId) -> String {
    match inherited(d, id, "V") {
        Some(Object::Array(a)) => a.first().and_then(|o| d.dereference(o).ok()).map(|o| text(o.1)).unwrap_or_default(),
        Some(Object::Stream(s)) => text(&Object::string_literal(s.get_plain_content().unwrap_or_default())),
        Some(o) => text(&o),
        None => String::new(),
    }
}
/// The number in a stored value, for calculating.
fn number_of(v: &str) -> Option<f64> {
    v.trim().parse::<f64>().ok().filter(|v| v.is_finite()).or_else(|| read_number(v, false, "")).or_else(|| read_number(v, true, ""))
}

// ---- Calculations

/// The function and the names in the known call for calculating.
fn simple(d: &Document, id: ObjectId) -> Option<(String, Vec<String>)> {
    let (name, a) = call(&script(d, id, "C")?)?;
    match (name.as_str(), &a[..]) {
        ("AFSimple_Calculate", [Arg::Text(op), Arg::List(of)]) => Some((op.to_uppercase(), of.clone())),
        // An older way to write the list.
        ("AFSimple_Calculate", [Arg::Text(op), Arg::Text(of)]) => Some((op.to_uppercase(), of.split(',').map(|s| s.trim().to_owned()).collect())),
        _ => None,
    }
}
/// The hidden fields that belong to a field with a difference.
pub(crate) fn helpers(d: &Document, all: &[Node], id: ObjectId) -> Vec<Node> {
    all.iter().filter(|n| node(d, n.id).and_then(|x| x.get(PART_OF.as_bytes()).ok()?.as_reference().ok()) == Some(id)).cloned().collect()
}
pub(crate) fn calc(d: &Document, all: &[Node], id: ObjectId) -> Option<Calc> {
    script(d, id, "C")?;
    let Some((op, of)) = simple(d, id) else { return Some(Calc { op: "other".into(), of: vec![] }) };
    let parts = helpers(d, all, id);
    if op == "SUM" && !parts.is_empty() {
        // Each hidden field is one of the others times minus one.
        let back = |n: &String| match parts.iter().find(|p| p.name == *n) {
            Some(p) => simple(d, p.id).and_then(|s| s.1.first().cloned()),
            None => Some(n.clone()),
        };
        return Some(Calc { op: "difference".into(), of: of.iter().filter_map(back).collect() });
    }
    let op = OPS.iter().find(|o| o.1 == op).map_or("other", |o| o.0);
    Some(Calc { op: op.into(), of })
}
fn js(op: &str, of: &[String]) -> String {
    format!("AFSimple_Calculate(\"{op}\", new Array({}));", of.iter().map(|n| quote(n)).collect::<Vec<_>>().join(", "))
}

/// Sets what a field is worked out from. `page` is where hidden helpers go.
pub(crate) fn set_calc(d: &mut Document, id: ObjectId, c: Option<&Calc>) -> Result<()> {
    if c.is_some_and(|c| c.op == "other") {
        return Ok(());
    }
    let all = nodes(d);
    drop_fields(d, &helpers(d, &all, id).iter().map(|n| n.id).collect::<Vec<_>>())?;
    let Some(c) = c.filter(|c| !c.op.is_empty()) else {
        set_script(d, id, "C", None)?;
        return order(d);
    };
    let me = all.iter().find(|n| n.id == id).context("That form field is no longer there.")?;
    let of: Vec<String> = c.of.iter().filter(|n| !n.trim().is_empty()).cloned().collect();
    if of.is_empty() {
        bail!("Choose the fields to calculate with.");
    }
    for n in &of {
        if *n == me.name {
            bail!("A field cannot be calculated from itself.");
        }
        if !all.iter().any(|a| a.name == *n || a.name.starts_with(&format!("{n}."))) {
            bail!("There is no field called “{n}”.");
        }
    }
    let script = if c.op == "difference" {
        let mut names = vec![of[0].clone()];
        let place = me.places.first().copied().context("This field is on no page.")?;
        let mut taken: HashSet<String> = all.iter().map(|n| n.name.clone()).collect();
        let one = hidden(d, id, place, "minus one", &mut taken)?;
        d.get_dictionary_mut(one.0)?.set("V", text_string("-1"));
        for n in &of[1..] {
            let part = hidden(d, id, place, "minus", &mut taken)?;
            set_script(d, part.0, "C", Some(js("PRD", &[n.clone(), one.1.clone()])))?;
            names.push(part.1);
        }
        js("SUM", &names)
    } else {
        js(OPS.iter().find(|o| o.0 == c.op).context("This calculation is not known.")?.1, &of)
    };
    set_script(d, id, "C", Some(script))?;
    order(d)
}
/// Other programs know no difference, only sums and products. So it is written as a sum with hidden fields.
fn hidden(d: &mut Document, owner: ObjectId, place: Place, name: &str, taken: &mut HashSet<String>) -> Result<(ObjectId, String)> {
    let name = free_name(&format!("quillfold {name}"), &|n| taken.contains(n));
    taken.insert(name.clone());
    let page = d.page_iter().nth(place.page).context("That page is not there.")?;
    let zero: Vec<Object> = vec![0.into(); 4];
    // 2 hides it, 1 << 2 has it follow the page when that is printed.
    let mut x = dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "Ff" => READONLY, "F" => 2, "Rect" => zero, "P" => page };
    x.set(PART_OF, owner);
    let id = d.add_object(x);
    let mut list = crate::file::list(d, d.get_dictionary(page)?, "Annots");
    list.push(id.into());
    d.get_dictionary_mut(page)?.set("Annots", list);
    attach(d, id, &name)?;
    Ok((id, name))
}
/// Takes whole fields out of the document.
pub(crate) fn drop_fields(d: &mut Document, ids: &[ObjectId]) -> Result<()> {
    if ids.is_empty() {
        return Ok(());
    }
    let gone: crate::file::Ids = ids.iter().copied().chain(ids.iter().flat_map(|&i| node(d, i).map(|x| refs(d, x, "Kids")).unwrap_or_default())).collect();
    for p in d.page_iter().collect::<Vec<_>>() {
        let mut list = crate::file::list(d, d.get_dictionary(p)?, "Annots");
        let n = list.len();
        list.retain(|o| !o.as_reference().is_ok_and(|r| gone.contains(&r)));
        if list.len() < n {
            d.get_dictionary_mut(p)?.set("Annots", list);
        }
    }
    for &i in ids {
        detach(d, i)?;
    }
    let mut f = form(d);
    if f.has(b"CO") {
        let mut co = crate::file::list(d, &f, "CO");
        co.retain(|o| !o.as_reference().is_ok_and(|r| gone.contains(&r)));
        f.set("CO", co);
        set_form(d, f)?;
    }
    crate::file::purge(d, &gone);
    Ok(())
}

/// The fields that each calculated field needs.
fn needs(d: &Document, all: &[Node]) -> HashMap<ObjectId, Vec<ObjectId>> {
    all.iter().filter_map(|n| {
        let of = simple(d, n.id)?.1;
        Some((n.id, of.iter().flat_map(|w| under(all, w)).map(|n| n.id).collect()))
    }).collect()
}
/// The field with this name, or all fields of the group with this name.
fn under<'a>(all: &'a [Node], name: &str) -> Vec<&'a Node> {
    match all.iter().find(|n| n.name == name) {
        Some(n) => vec![n],
        None => all.iter().filter(|n| n.name.starts_with(&format!("{name}."))).collect(),
    }
}
/// Writes the order of calculation, so that each field comes after those that it needs.
pub(crate) fn order(d: &mut Document) -> Result<()> {
    let all = nodes(d);
    let needs = needs(d, &all);
    let mut f = form(d);
    let mut old = refs(d, &f, "CO");
    old.retain(|&i| all.iter().any(|n| n.id == i) && script(d, i, "C").is_some());
    let new: Vec<ObjectId> = all.iter().map(|n| n.id).filter(|i| needs.contains_key(i) && !old.contains(i)).collect();
    old.extend(new);
    fn visit(i: ObjectId, needs: &HashMap<ObjectId, Vec<ObjectId>>, state: &mut HashMap<ObjectId, bool>, out: &mut Vec<ObjectId>) -> Result<()> {
        match state.get(&i) {
            Some(true) => return Ok(()),
            Some(false) => bail!("These fields would need each other’s result, so none of them could be calculated."),
            None => {}
        }
        state.insert(i, false);
        for &n in needs.get(&i).into_iter().flatten() {
            if needs.contains_key(&n) {
                visit(n, needs, state, out)?;
            }
        }
        state.insert(i, true);
        out.push(i);
        Ok(())
    }
    let (mut state, mut out) = (HashMap::new(), vec![]);
    for i in old {
        visit(i, &needs, &mut state, &mut out)?;
    }
    if out.is_empty() {
        f.remove(b"CO");
    } else {
        f.set("CO", out.into_iter().map(Object::from).collect::<Vec<_>>());
    }
    set_form(d, f)
}
/// Follows a change of names in all known calculations. None means that the field is gone.
pub(crate) fn renamed(d: &mut Document, names: &HashMap<String, Option<String>>) -> Result<()> {
    if names.is_empty() {
        return Ok(());
    }
    let all = nodes(d);
    for n in &all {
        if helper(d, n.id) {
            continue;
        }
        let Some(c) = calc(d, &all, n.id).filter(|c| c.op != "other" && c.of.iter().any(|o| names.contains_key(o))) else { continue };
        let minuend_gone = c.op == "difference" && c.of.first().is_some_and(|o| names.get(o) == Some(&None));
        let of: Vec<String> = c.of.iter().filter_map(|o| names.get(o).cloned().unwrap_or(Some(o.clone()))).collect();
        let left = !minuend_gone && of.len() >= if c.op == "difference" { 2 } else { 1 };
        set_calc(d, n.id, left.then_some(&Calc { op: c.op, of }))?;
    }
    order(d)
}

/// Works out all known calculations. Returns the fields whose value changed.
pub(crate) fn recount(d: &mut Document) -> Result<Vec<ObjectId>> {
    let co = refs(d, &form(d), "CO");
    if co.is_empty() {
        return Ok(vec![]);
    }
    let all = nodes(d);
    let mut out = vec![];
    for id in co {
        let Some((op, of)) = simple(d, id) else { continue };
        let v: Vec<f64> = of.iter().flat_map(|w| under(&all, w)).map(|n| number_of(&chosen_text(d, n.id)).unwrap_or(0.0)).collect();
        if v.is_empty() {
            continue;
        }
        let r = match op.as_str() {
            "SUM" => v.iter().sum(),
            "PRD" => v.iter().product(),
            "AVG" => v.iter().sum::<f64>() / v.len() as f64,
            "MIN" => v.iter().copied().fold(f64::MAX, f64::min),
            "MAX" => v.iter().copied().fold(f64::MIN, f64::max),
            _ => continue,
        };
        let new = if r.is_finite() { plain(r) } else { String::new() };
        if chosen_text(d, id) != new {
            d.get_dictionary_mut(id)?.set("V", text_string(&new));
            out.push(id);
        }
    }
    Ok(out)
}
/// Whether anything in the form is calculated in a way that is known here.
pub(crate) fn any(d: &Document) -> bool {
    refs(d, &form(d), "CO").into_iter().any(|i| simple(d, i).is_some())
}
/// An address that a button opens, or nothing.
pub(crate) fn web(d: &Document, a: &Dictionary) -> Option<String> {
    (crate::file::name(d, a, "S") == "URI").then(|| get(d, a, "URI").map(text)).flatten()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_plain_calls() {
        assert_eq!(call(r#" AFNumber_Format(2, 0, 0, 0, "\u20ac ", true); "#), Some(("AFNumber_Format".into(), vec![Arg::Number(2.0), Arg::Number(0.0), Arg::Number(0.0), Arg::Number(0.0), Arg::Text("€ ".into()), Arg::Bool(true)])));
        assert_eq!(call(r#"AFSimple_Calculate("SUM", new Array ("a\"b", "c"));"#).unwrap().1[1], Arg::List(vec!["a\"b".into(), "c".into()]));
        assert_eq!(call(r#"AFSimple_Calculate('SUM', ['a'])"#).unwrap().1[1], Arg::List(vec!["a".into()]));
        for bad in ["", "x", "f(", "f(1", "f(1) g(2)", "f(1); g()", "event.value = 1", "f(g())", "f(\"a)", "f(1+2)", "f(\"\\"] {
            assert_eq!(call(bad), None, "{bad}");
        }
        let odd = "say \"hi\" \\ ü 你😀";
        assert_eq!(call(&format!("f({})", quote("a\"\\ü你"))).unwrap().1[0], Arg::Text("a\"\\ü你".into()));
        assert!(quote(odd).is_ascii());
    }

    #[test]
    fn numbers_in_and_out() {
        for (t, comma, v) in [("1,234.56", false, 1234.56), ("1.234,56", true, 1234.56), ("1234.5", true, 1234.5), ("$ 12", false, 12.0), ("(5.25)", false, -5.25), ("-3", true, -3.0), ("1.234", true, 1234.0), (".5", false, 0.5), ("1 234,5", true, 1234.5), ("€1.000.000", true, 1e6), ("12,5", false, 12.5)] {
            assert_eq!(read_number(t, comma, ""), Some(v), "{t}");
        }
        for t in ["", "abc", "1.2.3", "12a", "--", "1,2,3", "NaN", "1e5"] {
            assert_eq!(read_number(t, false, ""), None, "{t}");
        }
        assert_eq!([show_number(1234567.891, 2, 0), show_number(1234567.891, 0, 1), show_number(-0.5, 1, 2), show_number(1000.0, 2, 2), show_number(2.675, 2, 1), show_number(1.005, 2, 3)], ["1,234,567.89", "1234568", "0,5", "1.000,00", "2.68", "1,01"]);
        assert_eq!([plain(0.1 + 0.2), plain(-0.0), plain(1e6), plain(1.0 / 3.0), plain(1234567.891), plain(-0.05)], ["0.3", "0", "1000000", "0.3333333333", "1234567.891", "-0.05"]);
    }

    #[test]
    fn dates_in_and_out() {
        for (t, p, want) in [
            ("3/4/2026", "dd/mm/yyyy", Some("03/04/2026")), ("3/4/2026", "mm/dd/yyyy", Some("03/04/2026")), ("2026-04-03", "dd/mm/yyyy", Some("03/04/2026")),
            ("31.12.26", "dd/mm/yyyy", Some("31/12/2026")), ("31122026", "dd.mm.yyyy", Some("31.12.2026")), ("3 April 2026", "mm/dd/yyyy", Some("04/03/2026")),
            ("April 3rd, 2026", "yyyy-mm-dd", Some("2026-04-03")), ("29/2/2024", "d mmm yyyy", Some("29 Feb 2024")), ("29/2/2026", "d mmm yyyy", None), ("31/4/2026", "dd/mm/yyyy", None),
            ("13/13/2026", "dd/mm/yyyy", None), ("soon", "dd/mm/yyyy", None), ("4/2026", "mm/yyyy", Some("04/2026")), ("", "dd/mm/yyyy", None), ("0/1/2026", "dd/mm/yyyy", None),
        ] {
            assert_eq!(read_date(t, p).map(|d| show_date(d, p)).as_deref(), want, "{t} with {p}");
        }
        assert!(parts("HH:MM").is_none() && parts("dd").is_none() && parts("m/d/yy h:MM tt").is_none() && parts("ddd").is_none());
    }
}

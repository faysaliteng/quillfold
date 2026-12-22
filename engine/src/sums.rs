//! Number, date, time and other formats, allowed ranges, and calculations between fields.
//!
//! No script from a file is ever run. A few calls that every form program knows are recognized by their text, and
//! their meaning is worked out here. Only those calls are written, too.
use crate::fields::*;
use crate::file::{dict, refs};
use crate::formula::Sum;
use crate::Result;
use anyhow::{bail, Context};
use lopdf::{dictionary, text_string, Document, Object, ObjectId};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

/// How a value is shown, and what may be typed.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum FieldFormat {
    #[default]
    None,
    /// `style`: 0 is 1,234.56, 1 is 1234.56, 2 is 1.234,56, 3 is 1234,56.
    Number { decimals: usize, style: u8, #[serde(default)] symbol: String, #[serde(default)] before: bool, /** Below zero: 0 has a minus, 1 is red, 2 has brackets, 3 is red with brackets. */ #[serde(default, skip_serializing_if = "is_zero")] below: u8 },
    /// Stored as a part of one, so that 0.5 is shown as 50%.
    Percent { decimals: usize, style: u8 },
    /// The pattern is made of d, dd, m, mm, mmm, mmmm, yy and yyyy, and a time of day may follow.
    Date { pattern: String },
    /// The pattern is made of H, HH, h, hh, MM, ss and tt.
    Time { pattern: String },
    /// American numbers: zip, zip4, phone or ssn.
    Special { what: String },
    /// 9 stands for a digit, A for a letter, O for either and X for anything. Other signs stand for themselves.
    Mask { pattern: String },
    /// Something else that another program put there. It stays as it is.
    Other,
}

/// What a field is worked out from.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Calc {
    /// sum, product, average, min, max, difference (the first minus all others), formula, or other.
    pub op: String,
    #[serde(default)]
    pub of: Vec<String>,
    /// For a formula, such as `Price * [Number of people]`.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub formula: String,
}
fn is_zero(n: &u8) -> bool {
    *n == 0
}
/// The smallest and the largest number that a field takes.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Default)]
pub struct Allowed {
    pub least: Option<f64>,
    pub most: Option<f64>,
}

const OPS: [(&str, &str); 5] = [("sum", "SUM"), ("product", "PRD"), ("average", "AVG"), ("min", "MIN"), ("max", "MAX")];

// ---- Reading and writing the known calls

#[derive(Debug, PartialEq)]
pub(crate) enum Arg {
    Text(String),
    Number(f64),
    Bool(bool),
    List(Vec<String>),
}

/// Reads a script that is nothing but one call with plain values.
pub(crate) fn call(js: &str) -> Option<(String, Vec<Arg>)> {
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
/// The text in quotation marks at the start, and what comes behind it.
pub(crate) fn quoted(js: &str) -> Option<(String, &str)> {
    let end = js.chars().next().filter(|c| matches!(c, '"' | '\''))?;
    let mut before = ' ';
    let stop = js.char_indices().skip(1).find(|&(_, c)| {
        let hit = c == end && before != '\\';
        // Two backslashes stand for one, which does not belong to what follows.
        before = if before == '\\' { ' ' } else { c };
        hit
    })?.0;
    let (t, rest) = js.split_at(stop + 1);
    match call(&format!("f({t})"))?.1.pop()? {
        Arg::Text(t) => Some((t, rest)),
        _ => None,
    }
}
pub(crate) fn quote(s: &str) -> String {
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

/// The script that a field runs for one event: K for typing, F for showing, V for checking, C for calculating.
pub(crate) fn script(d: &Document, id: ObjectId, event: &str) -> Option<String> {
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

const TIMES: [&str; 4] = ["HH:MM", "h:MM tt", "HH:MM:ss", "h:MM:ss tt"];
const SPECIAL: [&str; 4] = ["zip", "zip4", "phone", "ssn"];

/// What a format does with a value.
enum Shape {
    Number { decimals: usize, style: u8, symbol: String, before: bool, below: u8 },
    Percent { decimals: usize, style: u8 },
    Date(String),
    Time(String),
    Special(&'static str),
    Mask(String),
}
fn shape(d: &Document, id: ObjectId) -> Option<Shape> {
    let Some(js) = script(d, id, "F") else {
        // A field can have a rule for typing only.
        return match call(&script(d, id, "K")?)? {
            (name, a) if name == "AFSpecial_KeystrokeEx" => match a.first() { Some(Arg::Text(t)) if !t.is_empty() => Some(Shape::Mask(t.clone())), _ => None },
            _ => None,
        };
    };
    let (name, a) = call(&js)?;
    let n = |i: usize| match a.get(i) { Some(Arg::Number(v)) => Some(*v as i64), _ => None };
    let decimals = || n(0).map(|v| v.clamp(0, 10) as usize);
    let style = || n(1).map(|v| v.clamp(0, 4) as u8);
    Some(match name.as_str() {
        "AFNumber_Format" => Shape::Number {
            decimals: decimals()?,
            style: style()?,
            symbol: match a.get(4) { Some(Arg::Text(t)) => t.clone(), _ => String::new() },
            before: a.get(5) == Some(&Arg::Bool(true)),
            below: n(2).unwrap_or(0).clamp(0, 3) as u8,
        },
        "AFPercent_Format" => Shape::Percent { decimals: decimals()?, style: style()? },
        "AFDate_FormatEx" | "AFTime_FormatEx" => match a.first() {
            Some(Arg::Text(t)) if parts(t).is_some() => Shape::Date(t.clone()),
            Some(Arg::Text(t)) if clock(t).is_some() => Shape::Time(t.clone()),
            _ => return None,
        },
        "AFTime_Format" => Shape::Time((*TIMES.get(usize::try_from(n(0)?).ok()?)?).into()),
        "AFSpecial_Format" => Shape::Special(SPECIAL.get(usize::try_from(n(0)?).ok()?)?),
        "AFDate_Format" => Shape::Date((*DATES.get(usize::try_from(n(0)?).ok()?)?).into()),
        _ => return None,
    })
}
pub(crate) fn format(d: &Document, id: ObjectId) -> FieldFormat {
    if script(d, id, "F").is_none() && script(d, id, "K").is_none() {
        return FieldFormat::None;
    }
    match shape(d, id) {
        Some(Shape::Number { decimals, style, symbol, before, below }) if style < 4 => FieldFormat::Number { decimals, style, symbol, before, below },
        Some(Shape::Percent { decimals, style }) if style < 4 => FieldFormat::Percent { decimals, style },
        Some(Shape::Date(pattern)) => FieldFormat::Date { pattern },
        Some(Shape::Time(pattern)) => FieldFormat::Time { pattern },
        Some(Shape::Special(what)) => FieldFormat::Special { what: what.into() },
        Some(Shape::Mask(pattern)) => FieldFormat::Mask { pattern },
        _ => FieldFormat::Other,
    }
}
pub(crate) fn set_format(d: &mut Document, id: ObjectId, f: &FieldFormat) -> Result<()> {
    // The rule for typing and the one for showing, which other programs need both.
    let both = |name: &str, args: String| (Some(format!("{name}_Keystroke({args});")), Some(format!("{name}_Format({args});")));
    let (typing, js) = match f {
        FieldFormat::Other => return Ok(()),
        FieldFormat::None => (None, None),
        FieldFormat::Number { decimals, style, symbol, before, below } => {
            if *decimals > 10 || *style > 3 || *below > 3 || symbol.chars().count() > 12 || symbol.chars().any(char::is_control) {
                bail!("This number format cannot be used.");
            }
            both("AFNumber", format!("{decimals}, {style}, {below}, 0, {}, {before}", quote(symbol)))
        }
        FieldFormat::Percent { decimals, style } => {
            if *decimals > 10 || *style > 3 {
                bail!("This number format cannot be used.");
            }
            both("AFPercent", format!("{decimals}, {style}"))
        }
        FieldFormat::Date { pattern } => {
            parts(pattern).context("Write the date format with d, m and y, for example dd/mm/yyyy.")?;
            (Some(format!("AFDate_KeystrokeEx({});", quote(pattern))), Some(format!("AFDate_FormatEx({});", quote(pattern))))
        }
        FieldFormat::Time { pattern } => {
            clock(pattern).context("Write the time format with HH or h, MM and ss, for example HH:MM.")?;
            match TIMES.iter().position(|t| t == pattern) {
                Some(i) => both("AFTime", i.to_string()),
                None => (Some(format!("AFTime_KeystrokeEx({});", quote(pattern))), Some(format!("AFTime_FormatEx({});", quote(pattern)))),
            }
        }
        FieldFormat::Special { what } => both("AFSpecial", SPECIAL.iter().position(|s| s == what).context("This format is not known.")?.to_string()),
        FieldFormat::Mask { pattern } => {
            if !pattern.contains(['9', 'A', 'O', 'X']) || pattern.chars().count() > 100 || pattern.chars().any(char::is_control) {
                bail!("Write the pattern with 9 for a digit, A for a letter, O for either and X for anything, for example AA-999.");
            }
            (Some(format!("AFSpecial_KeystrokeEx({});", quote(pattern))), None)
        }
    };
    set_script(d, id, "K", typing)?;
    set_script(d, id, "F", js)
}
/// Whether a script for typing is one whose rule is applied here when the field is left.
pub(crate) fn known_typing(js: &str) -> bool {
    call(js).is_some_and(|c| ["AFNumber_Keystroke", "AFPercent_Keystroke", "AFDate_Keystroke", "AFDate_KeystrokeEx", "AFTime_Keystroke", "AFTime_KeystrokeEx", "AFSpecial_Keystroke", "AFSpecial_KeystrokeEx"].contains(&c.0.as_str()))
}
/// Drop-downs show their choice as it is, which is also right for the usual formats of other programs.
pub(crate) fn known_showing(js: &str) -> bool {
    call(js).is_some_and(|c| c.0.starts_with("AF"))
}
/// The numbers that a field takes, if a rule that is known here limits them.
pub(crate) fn allowed(d: &Document, id: ObjectId) -> Option<Allowed> {
    let (name, a) = call(&script(d, id, "V")?)?;
    if name != "AFRange_Validate" {
        return None;
    }
    let end = |i: usize| match (a.get(i), a.get(i + 1)) {
        (Some(Arg::Bool(true) | Arg::Number(1.0)), Some(Arg::Number(n))) => Some(*n),
        (Some(Arg::Bool(true)), Some(Arg::Text(t))) => number_of(t),
        _ => None,
    };
    Some(Allowed { least: end(0), most: end(2) })
}
pub(crate) fn set_allowed(d: &mut Document, id: ObjectId, a: Option<Allowed>) -> Result<()> {
    let Some(a) = a.filter(|a| a.least.is_some() || a.most.is_some()) else { return set_script(d, id, "V", None) };
    if [a.least, a.most].iter().flatten().any(|v| !v.is_finite() || v.abs() > 1e15) || matches!((a.least, a.most), (Some(l), Some(m)) if l > m) {
        bail!("The smallest number has to come before the largest.");
    }
    let end = |v: Option<f64>| format!("{}, {}", v.is_some(), plain(v.unwrap_or(0.0)));
    set_script(d, id, "V", Some(format!("AFRange_Validate({}, {});", end(a.least), end(a.most))))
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
    /// How many digits it has, and whether the day has 24 of them.
    Hour(usize, bool),
    Minute(usize),
    Second(usize),
    /// am or pm
    Half,
    Between(String),
}
impl Part {
    fn of_day(&self) -> bool {
        matches!(self, Part::Hour(..) | Part::Minute(_) | Part::Second(_) | Part::Half)
    }
}
/// Takes a pattern of a date, a time or both apart.
fn pieces(p: &str) -> Option<Vec<Part>> {
    let mut out: Vec<Part> = vec![];
    let c: Vec<char> = p.chars().collect();
    let mut i = 0;
    while i < c.len() {
        let n = c[i..].iter().take_while(|x| **x == c[i]).count();
        match c[i] {
            'd' if n <= 2 => out.push(Part::Day(n)),
            'm' if n <= 4 => out.push(Part::Month(n)),
            'y' if n == 2 || n == 4 => out.push(Part::Year(n)),
            'H' if n <= 2 => out.push(Part::Hour(n, true)),
            'h' if n <= 2 => out.push(Part::Hour(n, false)),
            'M' if n <= 2 => out.push(Part::Minute(n)),
            's' if n <= 2 => out.push(Part::Second(n)),
            't' if n == 2 => out.push(Part::Half),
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
    Some(out)
}
/// Whether the time in a pattern is whole: an hour and minutes, and am or pm just where the hours need it.
fn timed(all: &[Part]) -> bool {
    let has = |f: &dyn Fn(&Part) -> bool| all.iter().filter(|p| f(p)).count();
    let (h, half) = (has(&|p| matches!(p, Part::Hour(_, true))), has(&|p| matches!(p, Part::Hour(_, false))));
    h + half == 1 && has(&|p| *p == Part::Half) == half && has(&|p| matches!(p, Part::Minute(_))) == 1 && has(&|p| matches!(p, Part::Second(_))) <= 1
}
/// The parts of a pattern for the time of day alone.
fn clock(p: &str) -> Option<Vec<Part>> {
    pieces(p).filter(|a| timed(a) && a.iter().all(|p| p.of_day() || matches!(p, Part::Between(_))))
}
/// The parts of a pattern for a date. A time of day can follow it.
fn parts(p: &str) -> Option<Vec<Part>> {
    let out = pieces(p)?;
    let has = |f: &dyn Fn(&Part) -> bool| out.iter().filter(|p| f(p)).count();
    if has(&Part::of_day) > 0 {
        // The time comes last, so that it can be told from the date.
        let first = out.iter().position(Part::of_day)?;
        if !timed(&out) || out[first..].iter().any(|p| !p.of_day() && !matches!(p, Part::Between(_))) {
            return None;
        }
    }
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
/// Hour, minute and second of a time that was typed, such as 17:05, 5.05 pm or 5pm.
fn read_time(t: &str) -> Option<(u32, u32, u32)> {
    let low = t.trim().to_lowercase().replace("a.m.", "am").replace("p.m.", "pm");
    let (body, half) = match (low.strip_suffix("am"), low.strip_suffix("pm")) {
        (Some(b), _) => (b, Some(0)),
        (_, Some(b)) => (b, Some(12)),
        _ => (&low[..], None),
    };
    let v: Vec<u32> = body.trim().split([':', '.']).map(|p| p.trim().parse().ok().filter(|_| p.trim().len() <= 2)).collect::<Option<_>>()?;
    let (mut h, m, s) = match v[..] { [h] if half.is_some() => (h, 0, 0), [h, m] => (h, m, 0), [h, m, s] => (h, m, s), _ => return None };
    if let Some(add) = half {
        if !(1..=12).contains(&h) {
            return None;
        }
        h = h % 12 + add;
    }
    (h < 24 && m < 60 && s < 60).then_some((h, m, s))
}
type Date = (i32, u32, u32);
type Time = (u32, u32, u32);
/// A date, with a time if the pattern has one. Without a time it is midnight.
fn read_moment(t: &str, pattern: &str) -> Option<(Date, Time)> {
    if !parts(pattern)?.iter().any(Part::of_day) {
        return Some((read_date(t, pattern)?, (0, 0, 0)));
    }
    if let Some(d) = read_date(t, pattern) {
        return Some((d, (0, 0, 0)));
    }
    // The date ends at the last space behind which there is a time.
    t.char_indices().filter(|c| c.1.is_whitespace()).find_map(|(i, _)| Some((read_date(&t[..i], pattern)?, read_time(&t[i..])?)))
}
#[cfg(test)]
fn show_date(d: Date, pattern: &str) -> String {
    show_moment(d, (0, 0, 0), pattern)
}
fn show_moment((y, m, d): Date, (h, min, s): Time, pattern: &str) -> String {
    let month = MONTHS[(m as usize - 1).min(11)];
    let two = |v: u32, n: &usize| if *n == 1 { v.to_string() } else { format!("{v:02}") };
    pieces(pattern).unwrap_or_default().iter().map(|p| match p {
        Part::Hour(n, true) => two(h, n),
        Part::Hour(n, false) => two((h + 11) % 12 + 1, n),
        Part::Minute(n) => two(min, n),
        Part::Second(n) => two(s, n),
        Part::Half => if h < 12 { "am" } else { "pm" }.into(),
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

/// The digits of an American number, if there are as many as it needs. A phone number can lack the area.
fn digits_of(t: &str, what: &str) -> Option<String> {
    let v: String = t.chars().filter(|c| !c.is_whitespace() && !matches!(c, '-' | '(' | ')' | '.' | '/')).collect();
    let fits = match what { "zip" => &[5][..], "zip4" => &[9], "phone" => &[7, 10], _ => &[9] };
    (v.bytes().all(|c| c.is_ascii_digit()) && fits.contains(&v.len())).then_some(v)
}
fn show_digits(v: &str, what: &str) -> String {
    match (what, v.len()) {
        ("zip4", 9) => format!("{}-{}", &v[..5], &v[5..]),
        ("phone", 7) => format!("{}-{}", &v[..3], &v[3..]),
        ("phone", 10) => format!("({}) {}-{}", &v[..3], &v[3..6], &v[6..]),
        ("ssn", 9) => format!("{}-{}-{}", &v[..3], &v[3..5], &v[5..]),
        _ => v.into(),
    }
}
/// Fits what was typed into a pattern. The signs in between can be left out.
fn fit_mask(t: &str, mask: &str) -> Option<String> {
    let mut left = t.trim().chars().peekable();
    let mut out = String::new();
    for m in mask.chars() {
        match m {
            '9' | 'A' | 'O' | 'X' => out.push(left.next().filter(|c| match m { '9' => c.is_ascii_digit(), 'A' => c.is_alphabetic(), 'O' => c.is_alphanumeric(), _ => true })?),
            m => {
                left.next_if_eq(&m);
                out.push(m);
            }
        }
    }
    left.next().is_none().then_some(out)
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
    let out = match shape(d, id) {
        Some(Shape::Number { style, symbol, .. }) => number(style, &symbol)?,
        Some(Shape::Percent { style, .. }) => {
            // 50% is stored as 0.5. Without the sign a number is taken as it is, as other programs do.
            let v = number(style, "%")?;
            if value.contains('%') { plain(v.parse::<f64>().unwrap_or(0.0) / 100.0) } else { v }
        }
        Some(Shape::Date(p)) => read_moment(value, &p).map(|(d, t)| show_moment(d, t, &p)).with_context(|| format!("This field takes a date like {}.", show_moment((2026, 12, 31), (17, 30, 0), &p)))?,
        Some(Shape::Time(p)) => read_time(value).map(|t| show_moment((2000, 1, 1), t, &p)).with_context(|| format!("This field takes a time like {}.", show_moment((2000, 1, 1), (17, 30, 0), &p)))?,
        Some(Shape::Special(s)) => digits_of(value, s).with_context(|| format!("This field takes a number like {}.", show_digits(match s { "zip" => "12345", "phone" => "5551234567", _ => "123456789" }, s)))?,
        Some(Shape::Mask(m)) => fit_mask(value, &m).with_context(|| format!("This field takes text like {m}, where 9 is a digit, A a letter, O either and X anything."))?,
        None => value.into(),
    };
    if let Some(a) = allowed(d, id) {
        let v = number_of(&out).context("This field takes a number.")?;
        let small = a.least.is_some_and(|l| v < l);
        if small || a.most.is_some_and(|m| v > m) {
            let say = |v: f64| match shape(d, id) { Some(Shape::Percent { .. }) => format!("{}%", plain(v * 100.0)), _ => plain(v) };
            match (a.least, a.most) {
                (Some(l), Some(m)) => bail!("This field takes a number from {} to {}.", say(l), say(m)),
                (Some(l), None) => bail!("This field takes a number of {} or more.", say(l)),
                (_, m) => bail!("This field takes a number of {} or less.", say(m.unwrap_or_default())),
            }
        }
    }
    Ok(out)
}
/// Whether a value is shown in red, which is one way to write a number below zero.
pub(crate) fn red(d: &Document, id: ObjectId) -> bool {
    kind(d, id) == "text" && matches!(shape(d, id), Some(Shape::Number { below: 1 | 3, .. })) && number_of(&chosen_text(d, id)).is_some_and(|n| n < 0.0)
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
        ("text", Some(Shape::Number { decimals, style, symbol, before, below })) => {
            let Some(n) = number_of(&v) else { return v };
            let s = show_number(n, decimals, style);
            let minus = n < 0.0 && s.chars().any(|c| ('1'..='9').contains(&c));
            let s = if before { format!("{symbol}{s}") } else { format!("{s}{symbol}") };
            // Red alone says that it is below zero.
            if !minus || below == 1 { s } else if below > 1 { format!("({s})") } else { format!("-{s}") }
        }
        ("text", Some(Shape::Percent { decimals, style })) => {
            let Some(n) = number_of(&v) else { return v };
            format!("{}{}%", if n < 0.0 { "-" } else { "" }, show_number(n * 100.0, decimals, style))
        }
        ("text", Some(Shape::Date(p))) => read_moment(&v, &p).map_or(v, |(d, t)| show_moment(d, t, &p)),
        ("text", Some(Shape::Time(p))) => read_time(&v).map_or(v, |t| show_moment((2000, 1, 1), t, &p)),
        ("text", Some(Shape::Special(s))) => digits_of(&v, s).map_or(v, |n| show_digits(&n, s)),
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
pub(crate) fn number_of(v: &str) -> Option<f64> {
    v.trim().parse::<f64>().ok().filter(|v| v.is_finite()).or_else(|| read_number(v, false, "")).or_else(|| read_number(v, true, ""))
}

// ---- Calculations

/// The function and the names in the known call for calculating.
pub(crate) fn simple(d: &Document, id: ObjectId) -> Option<(String, Vec<String>)> {
    let (name, a) = call(&script(d, id, "C")?)?;
    match (name.as_str(), &a[..]) {
        ("AFSimple_Calculate", [Arg::Text(op), Arg::List(of)]) => Some((op.to_uppercase(), of.clone())),
        // An older way to write the list.
        ("AFSimple_Calculate", [Arg::Text(op), Arg::Text(of)]) => Some((op.to_uppercase(), of.split(',').map(|s| s.trim().to_owned()).collect())),
        _ => None,
    }
}
/// The sum with several steps that a field is worked out from.
pub(crate) fn formula(d: &Document, id: ObjectId) -> Option<Sum> {
    crate::formula::scripted(&script(d, id, "C")?)
}
/// The hidden fields that belong to a field with a difference.
pub(crate) fn helpers(d: &Document, all: &[Node], id: ObjectId) -> Vec<Node> {
    all.iter().filter(|n| node(d, n.id).and_then(|x| x.get(PART_OF.as_bytes()).ok()?.as_reference().ok()) == Some(id)).cloned().collect()
}
pub(crate) fn calc(d: &Document, all: &[Node], id: ObjectId) -> Option<Calc> {
    script(d, id, "C")?;
    if let Some(f) = formula(d, id) {
        return Some(Calc { op: "formula".into(), of: f.names(), formula: f.words() });
    }
    let new = |op: &str, of: Vec<String>| Some(Calc { op: op.into(), of, formula: String::new() });
    let Some((op, of)) = simple(d, id) else { return new("other", vec![]) };
    let parts = helpers(d, all, id);
    if op == "SUM" && !parts.is_empty() {
        // Each hidden field is one of the others times minus one.
        let back = |n: &String| match parts.iter().find(|p| p.name == *n) {
            Some(p) => simple(d, p.id).and_then(|s| s.1.first().cloned()),
            None => Some(n.clone()),
        };
        return new("difference", of.iter().filter_map(back).collect());
    }
    new(OPS.iter().find(|o| o.1 == op).map_or("other", |o| o.0), of)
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
    let sum = if c.op == "formula" { Some(crate::formula::typed(&c.formula)?) } else { None };
    let of: Vec<String> = sum.as_ref().map_or_else(|| c.of.iter().filter(|n| !n.trim().is_empty()).cloned().collect(), Sum::names);
    if of.is_empty() && sum.is_none() {
        bail!("Choose the fields to calculate with.");
    }
    for n in &of {
        if *n == me.name {
            bail!("A field cannot be calculated from itself.");
        }
        // A formula takes one value for each name, so a group does not do.
        if !all.iter().any(|a| a.name == *n || sum.is_none() && a.name.starts_with(&format!("{n}."))) {
            bail!("There is no field called “{n}”.");
        }
    }
    let script = if let Some(s) = sum {
        s.script()
    } else if c.op == "difference" {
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
        let of = simple(d, n.id).map(|s| s.1).or_else(|| formula(d, n.id).map(|f| f.names()))?;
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
        if c.op == "formula" {
            // The script itself is changed, because it may say more than what people can type.
            let gone = c.of.iter().any(|o| names.get(o) == Some(&None));
            let js = formula(d, n.id).filter(|_| !gone).map(|mut f| {
                f.rename(&|o| names.get(o).cloned().flatten().unwrap_or(o.into()));
                f.script()
            });
            set_script(d, n.id, "C", js)?;
            continue;
        }
        let minuend_gone = c.op == "difference" && c.of.first().is_some_and(|o| names.get(o) == Some(&None));
        let of: Vec<String> = c.of.iter().filter_map(|o| names.get(o).cloned().unwrap_or(Some(o.clone()))).collect();
        let left = !minuend_gone && of.len() >= if c.op == "difference" { 2 } else { 1 };
        set_calc(d, n.id, left.then_some(&Calc { op: c.op, of, formula: String::new() }))?;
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
        if let Some(f) = formula(d, id) {
            let of = |n: &str| all.iter().find(|a| a.name == n).map(|a| chosen_text(d, a.id)).unwrap_or_default();
            let new = f.result(&of);
            if chosen_text(d, id) != new {
                d.get_dictionary_mut(id)?.set("V", text_string(&new));
                out.push(id);
            }
            continue;
        }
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
    refs(d, &form(d), "CO").into_iter().any(|i| simple(d, i).is_some() || formula(d, i).is_some())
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
        assert!(parts("HH:MM").is_none() && parts("dd").is_none() && parts("ddd").is_none() && parts("HH:MM d/m/yy").is_none() && parts("d/m/yy h:MM").is_none());
    }

    #[test]
    fn times_in_and_out() {
        for (t, p, want) in [
            ("17:05", "HH:MM", Some("17:05")), ("5:05 pm", "HH:MM", Some("17:05")), ("17:05", "h:MM tt", Some("5:05 pm")), ("0:30", "h:MM tt", Some("12:30 am")), ("12:00 PM", "HH:MM:ss", Some("12:00:00")), ("5pm", "HH:MM", Some("17:00")),
            ("9.15", "HH:MM", Some("09:15")), ("23:59:58", "h:MM:ss tt", Some("11:59:58 pm")), ("24:00", "HH:MM", None), ("12:60", "HH:MM", None), ("13:00 pm", "HH:MM", None), ("0:10 am", "HH:MM", None), ("noon", "HH:MM", None), ("5", "HH:MM", None), ("", "HH:MM", None),
        ] {
            assert_eq!(read_time(t).map(|v| show_moment((2000, 1, 1), v, p)).as_deref(), want, "{t} with {p}");
        }
        assert!(clock("HH:MM").is_some() && clock("h:MM").is_none() && clock("HH").is_none() && clock("HH:MM tt").is_none() && clock("dd HH:MM").is_none());
        for (t, want) in [("24/12/2026 5:30 pm", Some("24/12/2026 17:30")), ("24 Dec 2026 08:00", Some("24/12/2026 08:00")), ("24/12/2026", Some("24/12/2026 00:00")), ("24/12/2026 25:00", None), ("17:30", None)] {
            assert_eq!(read_moment(t, "dd/mm/yyyy HH:MM").map(|(d, v)| show_moment(d, v, "dd/mm/yyyy HH:MM")).as_deref(), want, "{t}");
        }
    }

    #[test]
    fn numbers_with_a_pattern() {
        for (t, w, want) in [("12345", "zip", Some("12345")), ("1234", "zip", None), ("12345-6789", "zip4", Some("12345-6789")), ("555.123.4567", "phone", Some("(555) 123-4567")), ("1234567", "phone", Some("123-4567")), ("55512345678", "phone", None), ("000 00 0000", "ssn", Some("000-00-0000")), ("00a000000", "ssn", None)] {
            assert_eq!(digits_of(t, w).map(|v| show_digits(&v, w)).as_deref(), want, "{t}");
        }
        for (t, m, want) in [("ab-123", "AA-999", Some("ab-123")), ("ab123", "AA-999", Some("ab-123")), ("a1-123", "AA-999", None), ("ab-12", "AA-999", None), ("ab-1234", "AA-999", None), ("é9 ", "AO", Some("é9")), ("(12) x", "(99) X", Some("(12) x"))] {
            assert_eq!(fit_mask(t, m).as_deref(), want, "{t} with {m}");
        }
    }
}

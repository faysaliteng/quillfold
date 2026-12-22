//! Finds private data in the text of a page: addresses, numbers with a known form, and what the person looks for.
//! Everything happens on this computer.
use crate::{ffi::FPDF_TEXTPAGE as TextPage, Doc, Geo, Rect};
use anyhow::{anyhow, bail, Result};
use regex::{Regex, RegexBuilder};
use serde::{Deserialize, Serialize};
use std::ops::Range;
use std::sync::LazyLock;

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Hash)]
#[serde(rename_all = "lowercase")]
pub enum PrivateKind {
    Email,
    Web,
    Iban,
    Card,
    /// Numbers of persons that a state gives out.
    Id,
    Date,
    Phone,
    /// Words and patterns that the person typed.
    Own,
}
use PrivateKind::*;

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Wanted {
    pub kinds: Vec<PrivateKind>,
    /// Found no matter if their letters are capital or small.
    pub words: Vec<String>,
    /// A regular expression.
    pub pattern: String,
}

#[derive(Serialize, Clone, Debug)]
pub struct Finding {
    pub kind: PrivateKind,
    pub text: String,
    /// What kind of number it is, if that is known.
    pub about: String,
    pub before: String,
    pub after: String,
    /// In a form field or a comment, not in the text of the page.
    pub place: &'static str,
    pub rects: Vec<Rect>,
}

macro_rules! patterns {
    ($($name:ident = $re:expr;)*) => { $(static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($re).unwrap());)* };
}
patterns! {
    EMAIL = r"(?i)[\p{L}0-9._%+'-]+@[\p{L}0-9-]+(?:\.[\p{L}0-9-]+)*\.\p{L}{2,24}";
    WEB = r"(?i)(?:https?://|ftp://|www\.)[^\s<>\x22\u{201C}\u{201D}|]{3,}";
    IBAN = r"[A-Z]{2}[0-9]{2}(?:[ \u{A0}]?[A-Z0-9]){11,30}";
    CARD = r"[2-6][0-9]{3}[ \u{A0}-][0-9]{4}[ \u{A0}-][0-9]{4}[ \u{A0}-][0-9]{4}|3[0-9]{3}[ \u{A0}-][0-9]{6}[ \u{A0}-][0-9]{4,5}|[2-6][0-9]{12,18}";
    IBAN_START = r"[A-Z]{2}[0-9]{2}[ \u{A0}]$";
    PHONE = r"(?:\+|00)[1-9](?:[ \u{A0}()./-]{0,2}[0-9]){6,14}|\(?[0-9]{3}\)?[ \u{A0}.-][0-9]{3}[ .-][0-9]{4}|\(?0[1-9](?:[ \u{A0}()/-]{0,2}[0-9]){7,10}";
    DATE_NUMBERS = r"([0-9]{1,2})([./-])([0-9]{1,2})([./-])([0-9]{4}|[0-9]{2})|([0-9]{4})([./-])([0-9]{1,2})([./-])([0-9]{1,2})";
    LABELLED = r"(?i)\b(passport|passeport|reisepass|pasaporte|national id|identity card|id card|personalausweis|nid|driving licen[cs]e|driver'?s licen[cs]e|social security|tax id)\b[^0-9\n]{0,24}?\b([A-Z]{0,3}[0-9][A-Z0-9-]*(?: [0-9][A-Z0-9-]*){0,4})\b";
}
const MONTHS: &str = "(?:january|february|march|april|may|june|july|august|september|october|november|december|jan|feb|mar|apr|jun|jul|aug|sept|sep|oct|nov|dec|januar|februar|märz|mai|juni|juli|oktober|dezember|janvier|février|mars|avril|juin|juillet|août|septembre|octobre|novembre|décembre|enero|febrero|marzo|abril|mayo|junio|julio|agosto|septiembre|octubre|noviembre|diciembre)";
const WORDED_FORM: &str = r"(?ix) (?:[0-9]{1,2}(?:st|nd|rd|th|\.|er|º)?[\x20\u{A0}](?:de\x20)? MONTHS \.?,?[\x20\u{A0}](?:de\x20)?[0-9]{4}) | (?: MONTHS \.?[\x20\u{A0}][0-9]{1,2}(?:st|nd|rd|th)?,?[\x20\u{A0}][0-9]{4})";
static WORDED: LazyLock<Regex> = LazyLock::new(|| Regex::new(&WORDED_FORM.replace("MONTHS", MONTHS)).unwrap());

/// Checks the bare digits and letters of a number.
type Test = fn(&str) -> bool;
/// Numbers of persons: name, form and check.
static NUMBERS: LazyLock<Vec<(&str, Regex, Test)>> = LazyLock::new(|| {
    let list: [(&str, &str, Test); 13] = [
        ("US social security number", r"[0-9]{3}-[0-9]{2}-[0-9]{4}", |s| !matches!(&s[..3], "000" | "666") && !s.starts_with('9') && &s[3..5] != "00" && &s[5..] != "0000"),
        ("UK national insurance number", r"[A-CEGHJ-PR-TW-Z][A-CEGHJ-NPR-TW-Z] ?[0-9]{2} ?[0-9]{2} ?[0-9]{2} ?[A-D]", |s| !matches!(&s[..2], "BG" | "GB" | "NK" | "KN" | "TN" | "NT" | "ZZ")),
        ("Indian Aadhaar number", r"[2-9][0-9]{3}[ -][0-9]{4}[ -][0-9]{4}", verhoeff),
        ("Indian PAN", r"[A-Z]{3}[ABCFGHJLPT][A-Z][0-9]{4}[A-Z]", |_| true),
        ("Spanish DNI or NIE", r"[XYZ0-9][0-9]{7}[ -]?[A-Z]", spanish),
        ("French social security number", r"[12] ?[0-9]{2} ?[0-9]{2} ?[0-9][0-9AB] ?[0-9]{3} ?[0-9]{3} ?[0-9]{2}", french),
        ("Italian tax code", r"[A-Z]{6}[0-9LMNPQRSTUV]{2}[A-EHLMPRST][0-9LMNPQRSTUV]{2}[A-Z][0-9LMNPQRSTUV]{3}[A-Z]", italian),
        ("German tax number of a person", r"[1-9][0-9] ?[0-9]{3} ?[0-9]{3} ?[0-9]{3}", german),
        ("Brazilian CPF", r"[0-9]{3}\.[0-9]{3}\.[0-9]{3}-[0-9]{2}", brazilian),
        ("Canadian social insurance number", r"[1-79][0-9]{2}[ -][0-9]{3}[ -][0-9]{3}", luhn),
        ("Belgian national number", r"[0-9]{2}\.[0-9]{2}\.[0-9]{2}-[0-9]{3}\.[0-9]{2}", belgian),
        ("Polish PESEL", r"[0-9]{11}", polish),
        ("Chinese resident number", r"[1-9][0-9]{16}[0-9X]", chinese),
    ];
    list.into_iter().map(|(n, r, t)| (n, Regex::new(r).unwrap(), t)).collect()
});

fn digits(s: &str) -> Vec<u32> {
    s.chars().filter_map(|c| c.to_digit(10)).collect()
}
fn luhn(s: &str) -> bool {
    let d = digits(s);
    let sum: u32 = d.iter().rev().enumerate().map(|(i, &v)| if i % 2 == 1 { if v > 4 { v * 2 - 9 } else { v * 2 } } else { v }).sum();
    sum % 10 == 0 && d.iter().any(|v| *v != d[0])
}
/// The rest of a long number, given as digits.
fn rest(d: impl IntoIterator<Item = u32>, by: u64) -> u64 {
    d.into_iter().fold(0, |r, v| (r * if v > 9 { 100 } else { 10 } + v as u64) % by)
}
fn iban(s: &str) -> bool {
    const LONG: &str = "AD24AE23AL28AT20AZ28BA20BE16BG22BH22BR29BY28CH21CR22CY28CZ24DE22DK18DO28EE20EG29ES24FI18FO18FR27GB22GE22GI23GL18GR27GT28HR21HU28IE22IL23IQ23IS26IT27JO30KW30KZ20LB28LC32LI21LT20LU20LV21LY25MC27MD24ME22MK19MR27MT31MU30NL18NO15PK24PL28PS29PT25QA29RO24RS22SA24SC31SD18SE24SI19SK24SM27ST25SV28TL23TN24TR26UA29VA22VG24XK20";
    let Some(want) = LONG.as_bytes().chunks(4).find(|c| s.as_bytes().starts_with(&c[..2])) else { return false };
    s.len() == (want[2] - b'0') as usize * 10 + (want[3] - b'0') as usize && rest(s[4..].chars().chain(s[..4].chars()).filter_map(|c| c.to_digit(36)), 97) == 1
}
fn verhoeff(s: &str) -> bool {
    // Multiplication in the group of turns and flips of a pentagon, and its permutation.
    let mul = |a: u32, b: u32| match (a < 5, b < 5) {
        (true, true) => (a + b) % 5,
        (true, false) => (a + b - 5) % 5 + 5,
        (false, true) => (a - 5 + 5 - b) % 5 + 5,
        (false, false) => (a + 5 - b) % 5,
    };
    const TURN: [u32; 10] = [1, 5, 7, 6, 2, 8, 3, 0, 9, 4];
    digits(s).iter().rev().enumerate().fold(0, |c, (i, &v)| mul(c, (0..i % 8).fold(v, |v, _| TURN[v as usize]))) == 0
}
fn spanish(s: &str) -> bool {
    let (body, last) = s.split_at(s.len() - 1);
    let n = body.replace('X', "0").replace('Y', "1").replace('Z', "2");
    n.parse::<usize>().is_ok_and(|n| b"TRWAGMYFPDXBNJZSQVHLCKE"[n % 23] == last.as_bytes()[0])
}
fn french(s: &str) -> bool {
    // The two halves of Corsica count as numbers of their own.
    let (n, key) = s.split_at(13);
    let n = n.replacen("2A", "19", 1).replacen("2B", "18", 1);
    let month: u32 = n[3..5].parse().unwrap_or(0);
    ((1..=12).contains(&month) || month >= 20) && key.parse::<u64>().is_ok_and(|k| 97 - rest(digits(&n), 97) == k)
}
fn italian(s: &str) -> bool {
    const ODD: [u32; 26] = [1, 0, 5, 7, 9, 13, 15, 17, 19, 21, 2, 4, 18, 20, 11, 3, 6, 8, 12, 14, 16, 10, 22, 25, 24, 23];
    let v = |b: u8| if b.is_ascii_digit() { b - b'0' } else { b - b'A' } as u32;
    let b = s.as_bytes();
    b[..15].iter().enumerate().map(|(i, &c)| if i % 2 == 0 { ODD[v(c) as usize] } else { v(c) }).sum::<u32>() % 26 == v(b[15])
}
fn german(s: &str) -> bool {
    let d = digits(s);
    // One digit comes two or three times among the first ten, and at least one is missing.
    let most = (0..10).map(|v| d[..10].iter().filter(|x| **x == v).count()).max();
    let p = d[..10].iter().fold(10, |p, v| { let s = (v + p) % 10; (if s == 0 { 10 } else { s }) * 2 % 11 });
    matches!(most, Some(2 | 3)) && (11 - p) % 10 == d[10]
}
fn brazilian(s: &str) -> bool {
    let d = digits(s);
    let check = |n: usize| { let r = (0..n).map(|i| d[i] * (n + 1 - i) as u32).sum::<u32>() * 10 % 11; r % 10 == d[n] };
    check(9) && check(10) && d.iter().any(|v| *v != d[0])
}
fn belgian(s: &str) -> bool {
    let n: u64 = s[..9].parse().unwrap_or(0);
    let k: u64 = s[9..].parse().unwrap_or(0);
    97 - n % 97 == k || 97 - (2_000_000_000 + n) % 97 == k
}
fn polish(s: &str) -> bool {
    let d = digits(s);
    let sum: u32 = d.iter().zip([1, 3, 7, 9, 1, 3, 7, 9, 1, 3, 1]).map(|(a, b)| a * b).sum();
    let (month, day) = ((d[2] * 10 + d[3]) % 20, d[4] * 10 + d[5]);
    sum % 10 == 0 && (1..=12).contains(&month) && (1..=31).contains(&day)
}
fn chinese(s: &str) -> bool {
    let sum = s.chars().map(|c| c.to_digit(10).unwrap_or(10)).fold(0, |r, v| (r * 2 + v) % 11);
    let (month, day) = (s[10..12].parse().unwrap_or(0), s[12..14].parse().unwrap_or(0));
    sum == 1 && matches!(&s[6..8], "19" | "20") && (1..=12).contains(&month) && (1..=31).contains(&day)
}
fn dated(c: &regex::Captures) -> bool {
    let n = |i: usize| c.get(i).and_then(|m| m.as_str().parse::<u32>().ok()).unwrap_or(0);
    let same = |i: usize, j: usize| c.get(i).map(|m| m.as_str()) == c.get(j).map(|m| m.as_str());
    let fits = |a: u32, b: u32| (1..=31).contains(&a) && (1..=31).contains(&b) && a.min(b) <= 12;
    if c.get(1).is_some() { same(2, 4) && fits(n(1), n(3)) } else { same(7, 9) && fits(n(8), n(10)) && n(8) <= 12 && (1000..3000).contains(&n(6)) }
}

/// Digits of other scripts count like the usual ones.
fn usual(c: char) -> char {
    [0x660, 0x6F0, 0x966, 0x9E6, 0xFF10].iter().find_map(|z| char::from_digit((c as u32).checked_sub(*z)?, 10)).unwrap_or(c)
}

/// What to look for, ready to be used on many texts.
struct Search<'a> {
    kinds: &'a [PrivateKind],
    own: Vec<Regex>,
}
impl Search<'_> {
    fn new(w: &Wanted) -> Result<Search<'_>> {
        let mut own = vec![];
        let make = |p: &str| RegexBuilder::new(p).case_insensitive(true).size_limit(1 << 20).build();
        for t in w.words.iter().filter(|t| !t.trim().is_empty()) {
            // A name can be broken over two lines.
            let p = t.split_whitespace().map(|w| regex::escape(&w.chars().map(usual).collect::<String>())).collect::<Vec<_>>().join(r"\s+");
            own.push(make(&p).map_err(|_| anyhow!("“{t}” is too long to look for."))?);
        }
        if !w.pattern.trim().is_empty() {
            own.push(make(w.pattern.trim()).map_err(|_| anyhow!("The pattern is not a regular expression that can be used here."))?);
        }
        if own.is_empty() && w.kinds.is_empty() {
            bail!("Choose what to look for.");
        }
        Ok(Search { kinds: &w.kinds, own })
    }
    /// The places in a text, in bytes. Whatever was taken for one kind is not taken for another one.
    fn run(&self, s: &str) -> Vec<(PrivateKind, Range<usize>, &'static str)> {
        let mut out: Vec<(PrivateKind, Range<usize>, &'static str)> = vec![];
        let edge = |r: &Range<usize>| !s[..r.start].chars().next_back().is_some_and(char::is_alphanumeric) && !s[r.end..].chars().next().is_some_and(char::is_alphanumeric);
        let bare = |r: &Range<usize>| s[r.clone()].chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>();
        let free = |out: &[(PrivateKind, Range<usize>, &str)], r: &Range<usize>| out.iter().all(|o| o.1.end <= r.start || r.end <= o.1.start);
        let mut put = |k, r: Range<usize>, about| {
            if !r.is_empty() && free(&out, &r) {
                out.push((k, r, about));
            }
        };
        for m in EMAIL.find_iter(s) {
            put(Email, m.range(), "");
        }
        for m in WEB.find_iter(s) {
            put(Web, m.start()..m.start() + m.as_str().trim_end_matches(['.', ',', ';', ':', '!', '?', ')', ']', '\'', '\u{2019}']).len(), "");
        }
        for m in IBAN.find_iter(s) {
            // Words that follow can look like the end of the number.
            let ends = m.as_str().char_indices().map(|(i, c)| m.start() + i + c.len_utf8()).rev();
            if let Some(end) = ends.filter(|&e| edge(&(m.start()..e))).find(|&e| iban(&bare(&(m.start()..e)))) {
                put(Iban, m.start()..end, "");
            }
        }
        for (name, re, test) in NUMBERS.iter() {
            for m in re.find_iter(s).filter(|m| edge(&m.range()) && test(&bare(&m.range()))) {
                put(Id, m.range(), name);
            }
        }
        for c in LABELLED.captures_iter(s) {
            if let Some(m) = c.get(2).filter(|m| m.as_str().chars().filter(char::is_ascii_digit).count() >= 5) {
                put(Id, m.range(), "Stands behind a word for such a number");
            }
        }
        for m in CARD.find_iter(s).filter(|m| edge(&m.range()) && luhn(m.as_str()) && !IBAN_START.is_match(&s[..m.start()])) {
            put(Card, m.range(), "");
        }
        for c in DATE_NUMBERS.captures_iter(s).filter(dated) {
            let r = c.get(0).unwrap().range();
            if edge(&r) {
                put(Date, r, "");
            }
        }
        for m in WORDED.find_iter(s).filter(|m| edge(&m.range())) {
            put(Date, m.range(), "");
        }
        for m in PHONE.find_iter(s).filter(|m| edge(&m.range())) {
            // Numbers with parts of a price or a version around them are something else.
            let near = |c: Option<char>| c.is_some_and(|c| matches!(c, '-' | '/' | '+' | '€' | '$' | '%' | '£'));
            let n = digits(m.as_str()).len();
            if (8..=15).contains(&n) && !near(s[..m.start()].chars().next_back()) && !near(s[m.end()..].chars().next()) {
                put(Phone, m.range(), "");
            }
        }
        out.retain(|o| self.kinds.contains(&o.0));
        for m in self.own.iter().flat_map(|re| re.find_iter(s)).filter(|m| !m.as_str().trim().is_empty()) {
            if !out.iter().any(|o| o.0 == Own && o.1 == m.range()) {
                out.push((Own, m.range(), ""));
            }
        }
        out.sort_by_key(|o| o.1.start);
        out.truncate(5000);
        out
    }
}

/// The words around a place in a text, on one line.
fn around(s: &str, r: &Range<usize>) -> (String, String, String) {
    const MOST: usize = 48;
    let line = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ");
    let (all_before, all_after) = (&s[..r.start], &s[r.end..]);
    let mut before = all_before.char_indices().rev().nth(MOST - 1).map_or(all_before, |(i, _)| &all_before[i..]);
    let mut after = all_after.char_indices().nth(MOST).map_or(all_after, |(i, _)| &all_after[..i]);
    // Half words at the ends are left out.
    let (mut open, mut close) = ("", "");
    if before.len() < all_before.len() {
        (open, before) = ("… ", before.split_once(char::is_whitespace).map_or(before, |x| x.1));
    }
    if after.len() < all_after.len() {
        (close, after) = (" …", after.rsplit_once(char::is_whitespace).map_or(after, |x| x.0));
    }
    let gap = |yes: bool| if yes { " " } else { "" };
    let (b, a) = (line(before), line(after));
    let b = format!("{open}{b}{}", gap(!b.is_empty() && before.ends_with(char::is_whitespace)));
    let a = format!("{}{a}{close}", gap(!a.is_empty() && after.starts_with(char::is_whitespace)));
    (b, line(&s[r.clone()]), a)
}

impl Doc {
    /// Looks for private data on a page: in its text, its form fields and its comments. Text in pictures is not found.
    pub fn find_private(&mut self, page: usize, wanted: &Wanted) -> Result<Vec<Finding>> {
        let search = Search::new(wanted)?;
        let geo = self.geo(page)?;
        let h = self.raw.page(page)?;
        let p = self.p;
        let mut out = vec![];
        unsafe {
            let tp = p.FPDFText_LoadPage(h);
            if !tp.is_null() {
                let chars: Vec<char> = (0..p.FPDFText_CountChars(tp)).map(|i| char::from_u32(p.FPDFText_GetUnicode(tp, i)).unwrap_or('\u{FFFD}')).collect();
                // The number of the character at each byte.
                let (mut real, mut plain, mut index) = (String::new(), String::new(), vec![]);
                let mut starts = vec![];
                for (i, &c) in chars.iter().enumerate() {
                    starts.push((plain.len(), real.len()));
                    real.push(c);
                    plain.push(usual(c));
                    index.resize(plain.len(), i);
                }
                index.push(chars.len());
                starts.push((plain.len(), real.len()));
                for (kind, r, about) in search.run(&plain) {
                    let (from, to) = (index[r.start], index[r.end]);
                    let (before, text, after) = around(&real, &(starts[from].1..starts[to].1));
                    let rects = rects(p, tp, &geo, from, to);
                    if !rects.is_empty() {
                        out.push(Finding { kind, text, about: about.into(), before, after, place: "", rects });
                    }
                }
                p.FPDFText_ClosePage(tp);
            }
        }
        let mut more = vec![];
        for f in self.fields(page)? {
            if matches!(&f.kind[..], "text" | "combo" | "list") {
                more.push((f.value, f.rect, "field"));
            }
        }
        for a in self.annots(page)? {
            more.push((a.contents, a.rect, "comment"));
        }
        for (s, rect, place) in more {
            let plain: String = s.chars().map(usual).collect();
            for (kind, r, about) in search.run(&plain) {
                let (before, text, after) = around(&plain, &r);
                out.push(Finding { kind, text, about: about.into(), before, after, place, rects: vec![rect] });
            }
        }
        Ok(out)
    }
}
/// Where characters stand on the page, one area for each line.
unsafe fn rects(p: crate::P, tp: TextPage, geo: &Geo, from: usize, to: usize) -> Vec<Rect> {
    (0..p.FPDFText_CountRects(tp, from as i32, (to - from) as i32))
        .filter_map(|k| {
            let (mut l, mut t, mut r, mut b) = (0.0, 0.0, 0.0, 0.0);
            (p.FPDFText_GetRect(tp, k, &mut l, &mut t, &mut r, &mut b) != 0).then(|| geo.view_rect(l as f32, b as f32, r as f32, t as f32))
        })
        .filter(|r| r.w > 0.0 && r.h > 0.0)
        .collect()
}

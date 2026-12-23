//! Reads font programs that are inside a file: which shapes they hold, what those are called and how wide they are.
use crate::letterforms::Type1;
use std::collections::HashMap;
use std::sync::OnceLock;
use ttf_parser::{cff, Face, GlyphId, RawFace, Tag};

/// A PostScript font: every shape has a name, or a number in fonts for thousands of characters.
#[derive(Default)]
pub(crate) struct Named {
    pub names: HashMap<String, u16>,
    /// The shape for each number, for fonts that are sorted by numbers.
    pub cids: Option<HashMap<u16, u16>>,
    /// The font's own table from codes to shapes.
    pub own: HashMap<u8, u16>,
    /// Thousandths of the size for each shape. None where the shape could not be read.
    pub widths: Vec<Option<f32>>,
    pub shapes: Shapes,
}
/// The data that the outlines are read from.
#[derive(Default)]
pub(crate) enum Shapes {
    #[default]
    None,
    Cff(Vec<u8>),
    Type1(Type1),
}
pub(crate) enum Program {
    TrueType(Vec<u8>),
    Named(Named),
}

impl Program {
    /// Reads the data of FontFile (`Type1`), FontFile2 or FontFile3.
    pub fn read(data: &[u8]) -> Option<Program> {
        if data.starts_with(b"OTTO") || data.starts_with(&[0, 1, 0, 0]) && RawFace::parse(data, 0).is_ok_and(|f| f.table(Tag::from_bytes(b"CFF ")).is_some()) {
            return named(RawFace::parse(data, 0).ok()?.table(Tag::from_bytes(b"CFF "))?).map(Program::Named);
        }
        if data.starts_with(&[0, 1, 0, 0]) || data.starts_with(b"true") {
            Face::parse(data, 0).ok()?;
            return Some(Program::TrueType(data.to_vec()));
        }
        if data.first() == Some(&1) {
            return named(data).map(Program::Named);
        }
        type1(data).map(Program::Named)
    }
    pub fn count(&self) -> usize {
        match self {
            Program::TrueType(d) => Face::parse(d, 0).map_or(0, |f| f.number_of_glyphs() as usize),
            Program::Named(n) => n.widths.len(),
        }
    }
}

// ---- Names of letters

/// Common names that are left out of the list for new fonts.
const OLD: [(char, &str); 9] = [('\u{FB00}', "ff"), ('\u{FB01}', "fi"), ('\u{FB02}', "fl"), ('\u{FB03}', "ffi"), ('\u{FB04}', "ffl"), ('\u{A0}', "nbspace"), ('\u{AD}', "sfthyphen"), ('\u{394}', "Deltagreek"), ('\u{3A9}', "Omegagreek")];
fn pairs() -> &'static (HashMap<&'static str, char>, HashMap<char, &'static str>) {
    static T: OnceLock<(HashMap<&str, char>, HashMap<char, &str>)> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = (HashMap::new(), HashMap::new());
        for &(c, n) in glyph_names::GLYPH_NAME_PAIRS.iter().chain(&OLD) {
            t.0.insert(n, c);
            t.1.entry(c).or_insert(n);
        }
        for (names, texts) in [SYMBOL, DINGBATS] {
            listed(names).zip(texts.chars()).for_each(|((_, n), c)| {
                t.0.entry(n).or_insert(c);
            });
        }
        t
    })
}
pub(crate) fn name_of(c: char) -> Option<&'static str> {
    pairs().1.get(&c).copied()
}
/// The text that a shape with this name stands for.
pub(crate) fn text_of(name: &str) -> Option<String> {
    let base = name.split('.').next().filter(|b| !b.is_empty())?;
    let one = |n: &str| -> Option<String> {
        if let Some(c) = pairs().0.get(n) {
            return Some(c.to_string());
        }
        let hex = |h: &str| u32::from_str_radix(h, 16).ok().and_then(char::from_u32);
        if let Some(h) = n.strip_prefix("uni").filter(|h| h.len() >= 4 && h.len() % 4 == 0 && h.is_ascii()) {
            return (0..h.len() / 4).map(|i| hex(&h[4 * i..4 * i + 4])).collect();
        }
        n.strip_prefix('u').filter(|h| (4..=6).contains(&h.len())).and_then(hex).map(String::from)
    };
    base.split('_').map(one).collect()
}

// ---- CFF

struct Reader<'a>(&'a [u8], usize);
impl<'a> Reader<'a> {
    fn num(&mut self, n: usize) -> Option<usize> {
        let b = self.0.get(self.1..self.1.checked_add(n)?)?;
        self.1 += n;
        Some(b.iter().fold(0, |v, b| v << 8 | *b as usize))
    }
    /// A list of pieces of data.
    fn index(&mut self) -> Option<Vec<&'a [u8]>> {
        let n = self.num(2)?;
        if n == 0 {
            return Some(vec![]);
        }
        let size = self.num(1).filter(|s| (1..=4).contains(s))?;
        let at: Vec<usize> = (0..=n).map(|_| self.num(size)).collect::<Option<_>>()?;
        let from = self.1.checked_sub(1)?;
        self.1 = from.checked_add(*at.last()?)?;
        at.windows(2).map(|w| self.0.get(from.checked_add(w[0])?..from.checked_add(w[1])?)).collect()
    }
}
/// The settings of a CFF font, each with its numbers.
fn settings(d: &[u8]) -> Option<HashMap<u16, Vec<f64>>> {
    let (mut out, mut v, mut i) = (HashMap::new(), vec![], 0);
    let at = |i: usize| d.get(i).map(|b| *b as i32);
    while i < d.len() {
        let b = at(i)?;
        i += 1;
        match b {
            0..=21 => {
                let mut op = b as u16;
                if b == 12 {
                    op = 1200 + at(i)? as u16;
                    i += 1;
                }
                out.insert(op, std::mem::take(&mut v));
            }
            28 => {
                v.push(((at(i)? << 8 | at(i + 1)?) as i16) as f64);
                i += 2;
            }
            29 => {
                v.push((at(i)? << 24 | at(i + 1)? << 16 | at(i + 2)? << 8 | at(i + 3)?) as f64);
                i += 4;
            }
            30 => {
                let mut s = String::new();
                'number: loop {
                    let b = at(i)?;
                    i += 1;
                    for n in [b >> 4, b & 15] {
                        match n {
                            0..=9 => s.push((b'0' + n as u8) as char),
                            10 => s.push('.'),
                            11 => s.push('E'),
                            12 => s += "E-",
                            14 => s.push('-'),
                            _ => break 'number,
                        }
                    }
                }
                v.push(s.parse().ok()?);
            }
            32..=246 => v.push((b - 139) as f64),
            247..=250 => {
                v.push(((b - 247) * 256 + at(i)? + 108) as f64);
                i += 1;
            }
            251..=254 => {
                v.push((-(b - 251) * 256 - at(i)? - 108) as f64);
                i += 1;
            }
            _ => return None,
        }
    }
    Some(out)
}
/// What the instructions of a shape say about its width: the difference to the usual one, if there is any.
struct Look<'a> {
    all: &'a [&'a [u8]],
    own: &'a [&'a [u8]],
}
enum Said {
    Width(Option<f64>),
    More,
}
impl Look<'_> {
    fn run(&self, s: &[u8], v: &mut Vec<f64>, depth: usize) -> Option<Said> {
        let at = |i: usize| s.get(i).map(|b| *b as i32);
        let first = |v: &[f64], usual: usize| Some(Said::Width(if v.len() > usual { v.first().copied() } else { None }));
        let mut i = 0;
        while i < s.len() {
            let b = at(i)?;
            i += 1;
            match b {
                1 | 3 | 18 | 19 | 20 | 23 => return Some(Said::Width(if v.len() % 2 == 1 { v.first().copied() } else { None })),
                21 => return first(v, 2),
                4 | 22 => return first(v, 1),
                14 => return Some(Said::Width(if v.len() == 1 || v.len() == 5 { v.first().copied() } else { None })),
                10 | 29 => {
                    let list = if b == 10 { self.own } else { self.all };
                    let bias = if list.len() < 1240 { 107 } else if list.len() < 33900 { 1131 } else { 32768 };
                    let to = usize::try_from(v.pop()? as i64 + bias).ok()?;
                    if depth > 10 {
                        return None;
                    }
                    if let Said::Width(w) = self.run(list.get(to)?, v, depth + 1)? {
                        return Some(Said::Width(w));
                    }
                }
                11 => return Some(Said::More),
                28 => {
                    v.push(((at(i)? << 8 | at(i + 1)?) as i16) as f64);
                    i += 2;
                }
                32..=246 => v.push((b - 139) as f64),
                247..=250 => {
                    v.push(((b - 247) * 256 + at(i)? + 108) as f64);
                    i += 1;
                }
                251..=254 => {
                    v.push((-(b - 251) * 256 - at(i)? - 108) as f64);
                    i += 1;
                }
                255 => {
                    v.push((at(i)? << 24 | at(i + 1)? << 16 | at(i + 2)? << 8 | at(i + 3)?) as f64 / 65536.0);
                    i += 4;
                }
                _ => return None,
            }
        }
        Some(Said::More)
    }
}
fn cff_widths(d: &[u8]) -> Option<Vec<Option<f32>>> {
    let mut r = Reader(d, *d.get(2)? as usize);
    r.index()?;
    let top = settings(r.index()?.first()?)?;
    r.index()?;
    let all = r.index()?;
    let offset = |x: &HashMap<u16, Vec<f64>>, k: u16| x.get(&k).and_then(|v| v.first()).map(|v| *v as usize);
    let shapes = Reader(d, offset(&top, 17)?).index()?;
    // The usual width, what differences count from, how large a unit is, and the shared pieces.
    let private = |x: &HashMap<u16, Vec<f64>>, scale: f64| {
        let Some([size, at]) = x.get(&18).and_then(|v| <[f64; 2]>::try_from(v.as_slice()).ok()) else { return Some((0.0, 0.0, scale, vec![])) };
        let (size, at) = (size as usize, at as usize);
        let p = settings(d.get(at..at.checked_add(size)?)?)?;
        let one = |k| p.get(&k).and_then(|v| v.first()).copied().unwrap_or(0.0);
        let own = match offset(&p, 19) {
            Some(o) => Reader(d, at.checked_add(o)?).index()?,
            None => vec![],
        };
        Some((one(20), one(21), scale, own))
    };
    let unit = |x: &HashMap<u16, Vec<f64>>| x.get(&1207).and_then(|m| m.first()).copied();
    let (parts, which): (Vec<_>, Box<dyn Fn(usize) -> usize>) = match offset(&top, 1236) {
        Some(at) => {
            let parts = Reader(d, at).index()?.into_iter().map(|p| {
                let p = settings(p)?;
                let scale = match (unit(&top), unit(&p)) {
                    (Some(a), Some(b)) => a * b,
                    (a, b) => a.or(b).unwrap_or(0.001),
                };
                private(&p, scale)
            });
            let parts = parts.collect::<Option<Vec<_>>>()?;
            let at = offset(&top, 1237)?;
            let mut of = vec![0usize; shapes.len()];
            let mut r = Reader(d, at);
            if r.num(1)? == 0 {
                for o in &mut of {
                    *o = r.num(1)?;
                }
            } else {
                let n = r.num(2)?;
                let mut from = r.num(2)?;
                for _ in 0..n {
                    let (k, next) = (r.num(1)?, r.num(2)?);
                    of.get_mut(from..next.min(shapes.len()))?.fill(k);
                    from = next;
                }
            }
            (parts, Box::new(move |g| of[g]))
        }
        None => (vec![private(&top, unit(&top).unwrap_or(0.001))?], Box::new(|_| 0)),
    };
    let one = |(g, s): (usize, &&[u8])| {
        let (usual, from, scale, own) = parts.get(which(g))?;
        let w = match (Look { all: &all, own }).run(s, &mut vec![], 0)? {
            Said::Width(Some(w)) => from + w,
            _ => *usual,
        };
        Some((w * scale * 1000.0) as f32)
    };
    Some(shapes.iter().enumerate().map(one).collect())
}
fn named(d: &[u8]) -> Option<Named> {
    let t = cff::Table::parse(d)?;
    let widths = cff_widths(d)?;
    let mut n = Named { widths, shapes: Shapes::Cff(d.to_vec()), ..Named::default() };
    let all = (0..t.number_of_glyphs()).map(GlyphId);
    if t.glyph_cid(GlyphId(0)).is_some() {
        n.cids = Some(all.filter_map(|g| Some((t.glyph_cid(g)?, g.0))).collect());
        return Some(n);
    }
    for g in all {
        if let Some(name) = t.glyph_name(g) {
            n.names.entry(name.to_owned()).or_insert(g.0);
        }
    }
    n.own = (0..=255u8).filter_map(|c| Some((c, t.glyph_index(c)?.0))).filter(|g| g.1 != 0).collect();
    Some(n)
}

// ---- Type 1

fn unlock(d: &[u8], mut key: u16, skip: usize) -> Vec<u8> {
    let mut out = Vec::with_capacity(d.len());
    for &c in d {
        out.push(c ^ (key >> 8) as u8);
        key = (c as u16).wrapping_add(key).wrapping_mul(52845).wrapping_add(22719);
    }
    out.drain(..skip.min(out.len()));
    out
}
fn find(s: &[u8], word: &[u8], from: usize) -> Option<usize> {
    s.get(from..)?.windows(word.len()).position(|w| w == word).map(|p| p + from)
}
/// The words of a PostScript program from a place on. Names keep their slash.
struct Words<'a>(&'a [u8], usize);
impl<'a> Iterator for Words<'a> {
    type Item = &'a [u8];
    fn next(&mut self) -> Option<&'a [u8]> {
        let s = self.0;
        while s.get(self.1)?.is_ascii_whitespace() || s[self.1] == b'%' {
            if s[self.1] == b'%' {
                while !matches!(s.get(self.1)?, b'\n' | b'\r') {
                    self.1 += 1;
                }
            } else {
                self.1 += 1;
            }
        }
        let from = self.1;
        let stop = |c: &u8| c.is_ascii_whitespace() || b"/[]{}()<>%".contains(c);
        self.1 += 1;
        if s[from] == b'/' || !stop(&s[from]) {
            while s.get(self.1).is_some_and(|c| !stop(c)) {
                self.1 += 1;
            }
        }
        Some(&s[from..self.1])
    }
}
fn int(w: &[u8]) -> Option<i64> {
    std::str::from_utf8(w).ok()?.parse().ok()
}
/// The width that a shape begins with.
fn type1_width(s: &[u8]) -> Option<f64> {
    let (mut v, mut i): (Vec<f64>, usize) = (vec![], 0);
    let at = |i: usize| s.get(i).map(|b| *b as i32);
    loop {
        let b = at(i)?;
        i += 1;
        match b {
            13 => return v.get(1).copied(),
            12 => {
                let c = at(i)?;
                i += 1;
                match c {
                    7 => return v.get(2).copied(),
                    12 => {
                        let (b, a) = (v.pop()?, v.pop()?);
                        v.push(a / b);
                    }
                    _ => return None,
                }
            }
            32..=246 => v.push((b - 139) as f64),
            247..=250 => {
                v.push(((b - 247) * 256 + at(i)? + 108) as f64);
                i += 1;
            }
            251..=254 => {
                v.push((-(b - 251) * 256 - at(i)? - 108) as f64);
                i += 1;
            }
            255 => {
                v.push((at(i)? << 24 | at(i + 1)? << 16 | at(i + 2)? << 8 | at(i + 3)?) as f64);
                i += 4;
            }
            _ => return None,
        }
    }
}
/// The pieces that shapes share. Each comes as `dup`, its number, how long it is, one word, one blank, and the data.
fn pieces(d: &[u8], from: usize, lead: usize) -> Vec<Vec<u8>> {
    let (mut out, mut w) = (vec![], Words(d, from));
    while let Some(t) = w.next() {
        if t != b"dup" {
            continue;
        }
        let mut next = || w.next().and_then(int).and_then(|v| usize::try_from(v).ok());
        let (Some(n), Some(len)) = (next().filter(|n| *n < 65536), next()) else { continue };
        w.next();
        let Some(s) = (w.1 + 1).checked_add(len).and_then(|end| d.get(w.1 + 1..end)) else { break };
        w.1 += 1 + len;
        if out.len() <= n {
            out.resize(n + 1, vec![]);
        }
        out[n] = unlock(s, 4330, lead);
    }
    out
}
fn type1(d: &[u8]) -> Option<Named> {
    // Fonts for Windows are cut into parts with a head of six bytes each.
    let mut joined = vec![];
    let mut at = 0;
    while d.get(at) == Some(&0x80) && matches!(d.get(at + 1), Some(1 | 2)) {
        let n = u32::from_le_bytes(d.get(at + 2..at + 6)?.try_into().ok()?) as usize;
        joined.extend(d.get(at + 6..at.checked_add(6)?.checked_add(n)?)?);
        at += 6 + n;
    }
    let d = if joined.is_empty() { d } else { &joined };
    if !d.starts_with(b"%!") {
        return None;
    }
    let mut from = find(d, b"eexec", 0)? + 5;
    let open = &d[..from];
    while d.get(from).is_some_and(u8::is_ascii_whitespace) {
        from += 1;
    }
    let locked = &d[from..];
    let hex = locked.get(..4)?.iter().all(u8::is_ascii_hexdigit);
    let inner = if hex {
        let digits: Vec<u8> = locked.iter().filter_map(|c| (*c as char).to_digit(16)).map(|v| v as u8).collect();
        unlock(&digits.chunks_exact(2).map(|p| p[0] << 4 | p[1]).collect::<Vec<_>>(), 55665, 4)
    } else {
        unlock(locked, 55665, 4)
    };
    let matrix: Vec<f32> = find(open, b"/FontMatrix", 0).map_or(vec![], |p| Words(open, p + 11).filter_map(|w| std::str::from_utf8(w).ok()?.parse().ok()).take(6).collect());
    let matrix = <[f32; 6]>::try_from(matrix).ok().filter(|m| m[0] > 0.0).unwrap_or([0.001, 0.0, 0.0, 0.001, 0.0, 0.0]);
    let scale = matrix[0] as f64;
    let lead = find(&inner, b"/lenIV", 0).and_then(|p| int(Words(&inner, p + 6).next()?)).and_then(|n| usize::try_from(n).ok()).unwrap_or(4);
    // Number 0 always stands for letters that are missing, wherever its shape is in the file.
    let mut n = Named { widths: vec![None], ..Named::default() };
    let begin = find(&inner, b"/CharStrings", 0)?;
    let (mut shapes, pieces) = (vec![vec![]], find(&inner[..begin], b"/Subrs", 0).map_or(vec![], |p| pieces(&inner[..begin], p + 6, lead)));
    let mut w = Words(&inner, begin + 12);
    // Each shape: its name, how long it is, one word, one blank, and the data.
    loop {
        let Some(t) = w.next() else { break };
        if t == b"end" {
            break;
        }
        let Some(name) = t.strip_prefix(b"/") else { continue };
        let Some(len) = w.next().and_then(int).and_then(|l| usize::try_from(l).ok()) else { continue };
        w.next()?;
        let from = w.1 + 1;
        let s = inner.get(from..from.checked_add(len)?)?;
        w.1 = from + len;
        let s = unlock(s, 4330, lead);
        let width = type1_width(&s).map(|v| (v * scale * 1000.0) as f32);
        if name == b".notdef" {
            n.names.insert(".notdef".into(), 0);
            n.widths[0] = width;
            shapes[0] = s;
        } else {
            n.names.insert(String::from_utf8_lossy(name).into(), n.widths.len() as u16);
            n.widths.push(width);
            shapes.push(s);
        }
    }
    if n.names.is_empty() {
        return None;
    }
    n.shapes = Shapes::Type1(Type1 { matrix, shapes, pieces, letters: Type1::letters(&n.names) });
    let table = find(open, b"/Encoding", 0)? + 9;
    let mut w = Words(open, table);
    if w.next()? == b"StandardEncoding" {
        n.own = standard().iter().enumerate().filter_map(|(c, name)| Some((c as u8, *n.names.get((*name)?)?))).collect();
    } else {
        while let Some(t) = w.next() {
            match t {
                b"dup" => {
                    let (Some(c), Some(g)) = (w.next(), w.next()) else { break };
                    let c = match c.split(|c| *c == b'#').collect::<Vec<_>>()[..] {
                        [base, v] => int(base).and_then(|b| i64::from_str_radix(std::str::from_utf8(v).ok()?, u32::try_from(b).ok().filter(|b| (2..=36).contains(b))?).ok()),
                        _ => int(c),
                    };
                    if let (Some(c), Some(g)) = (c.and_then(|c| u8::try_from(c).ok()), g.strip_prefix(b"/").and_then(|g| n.names.get(&*String::from_utf8_lossy(g)))) {
                        n.own.insert(c, *g);
                    }
                }
                b"def" | b"readonly" => break,
                _ => {}
            }
        }
    }
    Some(n)
}

// ---- Tables from codes to names

type Names = [Option<&'static str>; 256];
fn table(name: &str) -> Names {
    // lopdf knows the tables, but only gives them out for a font.
    let f = lopdf::dictionary! { "Type" => "Font", "Encoding" => lopdf::Object::Name(name.into()) };
    let d = lopdf::Document::new();
    let mut out = [None; 256];
    if let Ok(lopdf::Encoding::OneByteEncoding(t)) = f.get_font_encoding(&d) {
        for (o, g) in out.iter_mut().zip(t) {
            *o = g.and_then(|g| name_of(char::from_u32(g.utf16_code_unit() as u32)?));
        }
    }
    out
}
pub(crate) fn standard() -> &'static Names {
    static T: OnceLock<Names> = OnceLock::new();
    T.get_or_init(|| table("StandardEncoding"))
}
pub(crate) fn win() -> &'static Names {
    static T: OnceLock<Names> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = table("WinAnsiEncoding");
        t[0xA0] = Some("space");
        t[0xAD] = Some("hyphen");
        t.iter_mut().skip(0x21).for_each(|n| *n = n.or(Some("bullet")));
        t
    })
}
pub(crate) fn mac() -> &'static Names {
    static T: OnceLock<Names> = OnceLock::new();
    T.get_or_init(|| {
        let mut t = table("MacRomanEncoding");
        t[0xCA] = Some("space");
        t
    })
}

/// What the codes of the two usual fonts of signs mean, as names, and as text in the same order. A number is the code
/// of the name behind it. From the tables of Adobe that Unicode hands out (MAPPINGS/VENDORS/ADOBE).
const SYMBOL: (&str, &str) = (
    "32 space exclam universal numbersign existential percent ampersand suchthat parenleft parenright asteriskmath plus comma minus period slash zero one two three four five six seven eight nine colon semicolon less equal greater question congruent Alpha Beta Chi Delta Epsilon Phi Gamma Eta Iota theta1 Kappa Lambda Mu Nu Omicron Pi Theta Rho Sigma Tau Upsilon sigma1 Omega Xi Psi Zeta bracketleft therefore bracketright perpendicular underscore radicalex alpha beta chi delta epsilon phi gamma eta iota phi1 kappa lambda mu nu omicron pi theta rho sigma tau upsilon omega1 omega xi psi zeta braceleft bar braceright similar 160 Euro Upsilon1 minute lessequal fraction infinity florin club diamond heart spade arrowboth arrowleft arrowup arrowright arrowdown degree plusminus second greaterequal multiply proportional partialdiff bullet divide notequal equivalence approxequal ellipsis arrowvertex arrowhorizex carriagereturn aleph Ifraktur Rfraktur weierstrass circlemultiply circleplus emptyset intersection union propersuperset reflexsuperset notsubset propersubset reflexsubset element notelement angle gradient registerserif copyrightserif trademarkserif product radical dotmath logicalnot logicaland logicalor arrowdblboth arrowdblleft arrowdblup arrowdblright arrowdbldown lozenge angleleft registersans copyrightsans trademarksans summation parenlefttp parenleftex parenleftbt bracketlefttp bracketleftex bracketleftbt bracelefttp braceleftmid braceleftbt braceex 241 angleright integral integraltp integralex integralbt parenrighttp parenrightex parenrightbt bracketrighttp bracketrightex bracketrightbt bracerighttp bracerightmid bracerightbt",
    " !∀#∃%&∋()∗+,−./0123456789:;<=>?≅ΑΒΧΔΕΦΓΗΙϑΚΛΜΝΟΠΘΡΣΤΥςΩΞΨΖ[∴]⊥_\u{F8E5}αβχδεφγηιϕκλµνοπθρστυϖωξψζ{|}∼€ϒ′≤⁄∞ƒ♣♦♥♠↔←↑→↓°±″≥×∝∂•÷≠≡≈…\u{F8E6}\u{F8E7}↵ℵℑℜ℘⊗⊕∅∩∪⊃⊇⊄⊂⊆∈∉∠∇\u{F6DA}\u{F6D9}\u{F6DB}∏√⋅¬∧∨⇔⇐⇑⇒⇓◊〈\u{F8E8}\u{F8E9}\u{F8EA}∑\u{F8EB}\u{F8EC}\u{F8ED}\u{F8EE}\u{F8EF}\u{F8F0}\u{F8F1}\u{F8F2}\u{F8F3}\u{F8F4}〉∫⌠\u{F8F5}⌡\u{F8F6}\u{F8F7}\u{F8F8}\u{F8F9}\u{F8FA}\u{F8FB}\u{F8FC}\u{F8FD}\u{F8FE}",
);
const DINGBATS: (&str, &str) = (
    "32 space a1 a2 a202 a3 a4 a5 a119 a118 a117 a11 a12 a13 a14 a15 a16 a105 a17 a18 a19 a20 a21 a22 a23 a24 a25 a26 a27 a28 a6 a7 a8 a9 a10 a29 a30 a31 a32 a33 a34 a35 a36 a37 a38 a39 a40 a41 a42 a43 a44 a45 a46 a47 a48 a49 a50 a51 a52 a53 a54 a55 a56 a57 a58 a59 a60 a61 a62 a63 a64 a65 a66 a67 a68 a69 a70 a71 a72 a73 a74 a203 a75 a204 a76 a77 a78 a79 a81 a82 a83 a84 a97 a98 a99 a100 128 a89 a90 a93 a94 a91 a92 a205 a85 a206 a86 a87 a88 a95 a96 161 a101 a102 a103 a104 a106 a107 a108 a112 a111 a110 a109 a120 a121 a122 a123 a124 a125 a126 a127 a128 a129 a130 a131 a132 a133 a134 a135 a136 a137 a138 a139 a140 a141 a142 a143 a144 a145 a146 a147 a148 a149 a150 a151 a152 a153 a154 a155 a156 a157 a158 a159 a160 a161 a163 a164 a196 a165 a192 a166 a167 a168 a169 a170 a171 a172 a173 a162 a174 a175 a176 a177 a178 a179 a193 a180 a199 a181 a200 a182 241 a201 a183 a184 a197 a185 a194 a198 a186 a195 a187 a188 a189 a190 a191",
    " ✁✂✃✄☎✆✇✈✉☛☞✌✍✎✏✐✑✒✓✔✕✖✗✘✙✚✛✜✝✞✟✠✡✢✣✤✥✦✧★✩✪✫✬✭✮✯✰✱✲✳✴✵✶✷✸✹✺✻✼✽✾✿❀❁❂❃❄❅❆❇❈❉❊❋●❍■❏❐❑❒▲▼◆❖◗❘❙❚❛❜❝❞\u{F8D7}\u{F8D8}\u{F8D9}\u{F8DA}\u{F8DB}\u{F8DC}\u{F8DD}\u{F8DE}\u{F8DF}\u{F8E0}\u{F8E1}\u{F8E2}\u{F8E3}\u{F8E4}❡❢❣❤❥❦❧♣♦♥♠①②③④⑤⑥⑦⑧⑨⑩❶❷❸❹❺❻❼❽❾❿➀➁➂➃➄➅➆➇➈➉➊➋➌➍➎➏➐➑➒➓➔→↔↕➘➙➚➛➜➝➞➟➠➡➢➣➤➥➦➧➨➩➪➫➬➭➮➯➱➲➳➴➵➶➷➸➹➺➻➼➽➾",
);
fn listed(t: &'static str) -> impl Iterator<Item = (usize, &'static str)> {
    let mut next = 0;
    t.split(' ').filter_map(move |w| {
        if let Ok(n) = w.parse() {
            next = n;
            return None;
        }
        next += 1;
        Some((next - 1, w))
    })
}
/// The names for the codes of a usual font of signs. The font inside PDFium does not say them itself.
pub(crate) fn signs(font: &str) -> Option<&'static Names> {
    static T: OnceLock<[Names; 2]> = OnceLock::new();
    let i = match font {
        "Symbol" => 0,
        "ZapfDingbats" => 1,
        _ => return None,
    };
    let all = T.get_or_init(|| {
        [SYMBOL, DINGBATS].map(|t| {
            let mut out = [None; 256];
            listed(t.0).for_each(|(c, n)| out[c] = Some(n));
            out
        })
    });
    Some(&all[i])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signs_have_names_and_texts() {
        let of = |f: &str, c: u8| signs(f).unwrap()[c as usize];
        assert_eq!((of("Symbol", b'a'), of("Symbol", 0xA5), of("Symbol", 0xFE), of("Symbol", 0xF0)), (Some("alpha"), Some("infinity"), Some("bracerightbt"), None));
        assert_eq!((of("ZapfDingbats", b'4'), of("ZapfDingbats", 0xFE), of("ZapfDingbats", 0xF0)), (Some("a20"), Some("a191"), None));
        assert_eq!((text_of("alpha"), text_of("infinity"), text_of("a20"), text_of("a191")), (Some("α".into()), Some("∞".into()), Some("✔".into()), Some("➾".into())));
        for t in [SYMBOL, DINGBATS] {
            assert_eq!(listed(t.0).count(), t.1.chars().count());
        }
    }
    #[test]
    fn tables_and_names() {
        assert_eq!((win()[65], win()[0x80], win()[0xE4], win()[0x95]), (Some("A"), Some("Euro"), Some("adieresis"), Some("bullet")));
        assert_eq!((mac()[0x8A], mac()[0xDE], mac()[0xCA]), (Some("adieresis"), Some("fi"), Some("space")));
        assert_eq!((standard()[0x27], standard()[0xAE], standard()[0x2D]), (Some("quoteright"), Some("fi"), Some("hyphen")));
        for t in [standard(), win(), mac()] {
            assert!((0x20..0x7F).all(|c| t[c].is_some()), "{:?}", (0x20..0x7F).filter(|c| t[*c].is_none()).collect::<Vec<_>>());
        }
        assert_eq!(text_of("uni00E4"), Some("ä".into()));
        assert_eq!(text_of("f_i.alt"), Some("fi".into()));
        assert_eq!(text_of("g123"), None);
        assert_eq!(text_of(".notdef"), None);
    }
}

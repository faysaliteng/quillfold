//! Barcodes: as form fields that follow other fields, and as plain drawings on a page.
use crate::fields::*;
use crate::file::{dict, get, list, name};
use crate::graphics::Loose;
use crate::shapes::to_page;
use crate::surgery::num;
use crate::{sums, Doc, Rect, Result};
use anyhow::{bail, Context};
use lopdf::{dictionary, text_string, Dictionary, Document, Object, ObjectId, Stream};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// What a barcode is and where its content comes from.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Barcode {
    /// qr, pdf417, datamatrix, code128, code39 or ean13
    pub code: String,
    /// `text` always says the same, `fields` follows other fields, `other` was made by another program and stays as it is.
    pub from: String,
    pub text: String,
    pub of: Vec<String>,
    /// How several fields are put together: `lines` has a line for each, `named` puts the name in front, `table` has a line
    /// of names and a line of values, with tabs between them.
    pub layout: String,
    /// How much may be damaged: 0 to 3 for a QR code, 0 to 8 for PDF417. Nothing chooses by itself.
    pub ecc: Option<u8>,
    /// Shows the content below the bars. Only for the kinds that are made of one row of bars.
    pub words: bool,
    /// Why the barcode cannot be drawn. It is only told, never read.
    #[serde(skip_deserializing)]
    pub problem: String,
}
impl Default for Barcode {
    fn default() -> Barcode {
        Barcode { code: "qr".into(), from: "text".into(), text: String::new(), of: vec![], layout: "lines".into(), ecc: None, words: true, problem: String::new() }
    }
}

/// The entry of a field that holds the description. PDF itself knows no fields that follow others without a script.
pub(crate) const KEY: &str = "QuillfoldBarcode";
/// The names in the dictionary that describes a barcode for other programs. It knows only these three.
const PAPER: [(&str, &str); 3] = [("qr", "QRCode"), ("pdf417", "PDF417"), ("datamatrix", "DataMatrix")];
const FLAT: [&str; 3] = ["code128", "code39", "ean13"];
/// Bars are as wide as whole dots of a printer with this many dots per inch.
const DOTS: f32 = 600.0;
const DOT: f32 = 72.0 / DOTS;
/// Finer bars than this, about 0.17 mm, are not read reliably from paper.
const LEAST: usize = 4;

// ---- The patterns

/// A barcode as dark and light squares, or as one row of bars.
struct Pattern {
    w: usize,
    /// 1 for a row of bars, which is as high as there is room.
    h: usize,
    dark: Vec<bool>,
    /// The empty space that scanners need: left, right, and above and below.
    quiet: (usize, usize, usize),
    /// How many squares high each row is.
    tall: usize,
    ecc: Option<u8>,
}

fn qr(t: &str, ecc: Option<u8>) -> Result<Pattern> {
    use qrcodegen::{QrCode, QrCodeEcc::*, QrSegment};
    let mut segs = QrSegment::make_segments(t);
    if !t.is_ascii() {
        // Says that the bytes are UTF-8. Without it a reader has to guess.
        segs.insert(0, QrSegment::make_eci(26));
    }
    let level = [Low, Medium, Quartile, High][ecc.unwrap_or(1).min(3) as usize];
    let code = QrCode::encode_segments_advanced(&segs, level, qrcodegen::Version::MIN, qrcodegen::Version::MAX, None, ecc.is_none()).ok().context("This is too much for a QR code. PDF417 or less text may do.")?;
    let n = code.size() as usize;
    let dark = (0..n * n).map(|i| code.get_module((i % n) as i32, (i / n) as i32)).collect();
    let now = code.error_correction_level() as u8;
    Ok(Pattern { w: n, h: n, dark, quiet: (4, 4, 4), tall: 1, ecc: Some(now) })
}

fn datamatrix(t: &str, (w, h): (f32, f32)) -> Result<Pattern> {
    use datamatrix::{DataMatrix, SymbolList};
    let one = |list: SymbolList| -> Option<Pattern> {
        let m = DataMatrix::encode_str(t, list).ok()?.bitmap();
        Some(Pattern { w: m.width(), h: m.height(), dark: m.bits().to_vec(), quiet: (2, 2, 2), tall: 1, ecc: None })
    };
    let all = [one(SymbolList::default().enforce_square()), one(SymbolList::default().enforce_rectangular())];
    all.into_iter().flatten().max_by_key(|p| p.dots(w, h)).context("This is too much for a Data Matrix. A QR code or less text may do.")
}

// ---- PDF417

/// The bars of each code word, 929 in each of three groups. The first bar is left out, it is always there.
/// The table comes from the package `pdf417`; its licence is beside it.
static WORDS: &[u8] = include_bytes!("pdf417.bin");

/// Text as code words of the kind for text, or nothing if it has letters that need bytes.
fn letters(t: &str) -> Option<Vec<u32>> {
    const MIXED: &str = "0123456789&\r\t,:#-.$/+%*=^";
    const SIGNS: &str = ";<>@[\\]_`~!\r\t,:\n-.$/\"|*()?{}'";
    #[derive(Clone, Copy, PartialEq)]
    enum Mode { Upper, Lower, Mixed }
    let mut out: Vec<u32> = vec![];
    let mut mode = Mode::Upper;
    let all: Vec<char> = t.chars().collect();
    for (i, &c) in all.iter().enumerate() {
        let (upper, lower) = (c.is_ascii_uppercase(), c.is_ascii_lowercase());
        let mixed = MIXED.chars().position(|m| m == c).map(|m| m as u32);
        if c == ' ' {
            out.push(26);
        } else if upper {
            let more = all.get(i + 1).is_some_and(char::is_ascii_uppercase);
            match mode {
                Mode::Upper => {}
                Mode::Lower if !more => out.push(27),
                Mode::Lower => { out.extend([28, 28]); mode = Mode::Upper }
                Mode::Mixed => { out.push(28); mode = Mode::Upper }
            }
            out.push(c as u32 - 'A' as u32);
        } else if lower {
            if mode != Mode::Lower {
                out.push(27);
                mode = Mode::Lower;
            }
            out.push(c as u32 - 'a' as u32);
        } else if let Some(m) = mixed {
            if mode != Mode::Mixed {
                out.push(28);
                mode = Mode::Mixed;
            }
            out.push(m);
        } else {
            out.extend([29, SIGNS.chars().position(|s| s == c)? as u32]);
        }
    }
    if out.len() % 2 == 1 {
        out.push(29);
    }
    Some(out.chunks(2).map(|p| p[0] * 30 + p[1]).collect())
}
fn data417(t: &str) -> Vec<u32> {
    if let Some(v) = letters(t) {
        return v;
    }
    let b = t.as_bytes();
    // 927 and 26 say that the bytes are UTF-8.
    let mut out = vec![927, 26, if b.len() % 6 == 0 { 924 } else { 901 }];
    let six = b.chunks_exact(6);
    let rest = six.remainder();
    for s in six {
        let mut v = s.iter().fold(0u64, |v, &b| v * 256 + b as u64);
        let mut w = [0u32; 5];
        for x in w.iter_mut().rev() {
            *x = (v % 900) as u32;
            v /= 900;
        }
        out.extend(w);
    }
    out.extend(rest.iter().map(|&b| b as u32));
    out
}
/// The code words that make up for damage.
fn repair(data: &[u32], n: usize) -> Vec<u32> {
    // The polynomial with the zeros 3, 9, 27 and so on, lowest power first and without the highest one, which is 1.
    let mut g = vec![1u32];
    let mut root = 1;
    for _ in 0..n {
        root = root * 3 % 929;
        let mut next = vec![0; g.len() + 1];
        for (i, &c) in g.iter().enumerate() {
            next[i + 1] = (next[i + 1] + c) % 929;
            next[i] = (next[i] + c * (929 - root)) % 929;
        }
        g = next;
    }
    let mut e = vec![0u32; n];
    for &d in data {
        let t = (d + e[n - 1]) % 929;
        for j in (0..n).rev() {
            let up = if j > 0 { e[j - 1] } else { 0 };
            e[j] = (up + 929 - t * g[j] % 929) % 929;
        }
    }
    e.iter().rev().map(|&v| (929 - v) % 929).collect()
}
fn pdf417(t: &str, ecc: Option<u8>, (w, h): (f32, f32)) -> Result<Pattern> {
    const TALL: usize = 3;
    let mut data = data417(t);
    // The usual amount, which grows with the text.
    let level = ecc.map_or(match data.len() { 0..=39 => 2, 40..=159 => 3, 160..=319 => 4, _ => 5 }, |e| e.min(8)) as usize;
    let fix = 2usize << level;
    let need = data.len() + 1 + fix;
    let blank = |cols: usize, rows: usize| Pattern { w: 17 * cols + 69, h: rows, dark: vec![], quiet: (2, 2, 2), tall: TALL, ecc: Some(level as u8) };
    let shapes = (1..=30).filter_map(|cols| {
        let rows = need.div_ceil(cols).max(3);
        (rows <= 90 && rows * cols <= 928).then_some((cols, rows))
    });
    // The shape in which the bars come out widest.
    let (cols, rows) = shapes.max_by_key(|&(c, r)| (blank(c, r).dots(w, h), std::cmp::Reverse(c * r))).context("This is too much for a PDF417 barcode. Use less text or less error correction.")?;
    let room = cols * rows - fix;
    data.insert(0, room as u32);
    data.resize(room, 900);
    let more = repair(&data, fix);
    data.extend(more);
    let mut out = blank(cols, rows);
    for (r, line) in data.chunks(cols).enumerate() {
        let (r, rows, cols, level) = (r as u32, rows as u32, cols as u32, level as u32);
        let (a, b, c) = ((rows - 1) / 3, level * 3 + (rows - 1) % 3, cols - 1);
        let (left, right) = match r % 3 { 0 => (a, c), 1 => (b, a), _ => (c, b) };
        let mut bits = |v: u32, n: u32| out.dark.extend((0..n).rev().map(|i| v >> i & 1 == 1));
        let word = |v: u32| {
            let i = 2 * (r as usize % 3 * 929 + v as usize);
            1 << 16 | (WORDS[i] as u32) << 8 | WORDS[i + 1] as u32
        };
        bits(0b1_1111_1110_1010_1000, 17);
        bits(word(30 * (r / 3) + left), 17);
        line.iter().for_each(|&v| bits(word(v), 17));
        bits(word(30 * (r / 3) + right), 17);
        bits(0b11_1111_1010_0010_1001, 18);
    }
    Ok(out)
}

// ---- One row of bars

fn row(dark: Vec<bool>, left: usize, right: usize) -> Pattern {
    Pattern { w: dark.len(), h: 1, dark, quiet: (left, right, 0), tall: 1, ecc: None }
}
/// The widths of the bars and gaps of Code 128, in turn.
const C128: [&str; 107] = [
    "212222", "222122", "222221", "121223", "121322", "131222", "122213", "122312", "132212", "221213", "221312", "231212", "112232", "122132", "122231", "113222", "123122", "123221", "223211", "221132", "221231", "213212",
    "223112", "312131", "311222", "321122", "321221", "312212", "322112", "322211", "212123", "212321", "232121", "111323", "131123", "131321", "112313", "132113", "132311", "211313", "231113", "231311", "112133", "112331",
    "132131", "113123", "113321", "133121", "313121", "211331", "231131", "213113", "213311", "213131", "311123", "311321", "331121", "312113", "312311", "332111", "314111", "221411", "431111", "111224", "111422", "121124",
    "121421", "141122", "141221", "112214", "112412", "122114", "122411", "142112", "142211", "241211", "221114", "413111", "241112", "134111", "111242", "121142", "121241", "114212", "124112", "124211", "411212", "421112",
    "421211", "212141", "214121", "412121", "111143", "111341", "131141", "114113", "114311", "411113", "411311", "113141", "114131", "311141", "411131", "211412", "211214", "211232", "2331112",
];
fn code128(t: &str) -> Result<Pattern> {
    if let Some(c) = t.chars().find(|c| *c as u32 > 126) {
        bail!("Code 128 cannot hold “{c}”. A QR code can.");
    }
    let b = t.as_bytes();
    let digits = |i: usize| b[i..].iter().take_while(|c| c.is_ascii_digit()).count();
    // The three sets of signs: A has signs for control, B has small letters, C has two digits in one.
    let mut set = ' ';
    let mut out: Vec<usize> = vec![];
    let mut i = 0;
    while i < b.len() {
        let n = digits(i);
        let all = i + n == b.len();
        let want = if set == 'C' && n >= 2 || n >= 6 && n % 2 == 0 || all && n >= 4 && n % 2 == 0 || i == 0 && b.len() == 2 && n == 2 {
            'C'
        } else if b[i] < 32 {
            'A'
        } else if set == 'A' && b[i] < 96 {
            'A'
        } else {
            'B'
        };
        if want != set {
            let start = out.is_empty();
            out.push(match want { 'A' => if start { 103 } else { 101 }, 'B' => if start { 104 } else { 100 }, _ => if start { 105 } else { 99 } });
            set = want;
        }
        if set == 'C' {
            out.push(((b[i] - b'0') * 10 + b[i + 1] - b'0') as usize);
            i += 2;
        } else {
            out.push(if b[i] < 32 { b[i] as usize + 64 } else { b[i] as usize - 32 });
            i += 1;
        }
    }
    let sum = out.iter().enumerate().map(|(i, v)| v * i.max(1)).sum::<usize>() % 103;
    out.extend([sum, 106]);
    let bars = out.iter().flat_map(|&v| C128[v].bytes().enumerate().flat_map(|(i, n)| std::iter::repeat_n(i % 2 == 0, (n - b'0') as usize)));
    Ok(row(bars.collect(), 10, 10))
}
const C39: &str = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ-. $/+%*";
/// Which of the nine bars and gaps of each sign of Code 39 are wide.
const WIDE: [u16; 44] = [
    0o064, 0o441, 0o141, 0o540, 0o061, 0o460, 0o160, 0o045, 0o444, 0o144, 0o411, 0o111, 0o510, 0o031, 0o430, 0o130, 0o015, 0o414, 0o114, 0o034, 0o403, 0o103, 0o502, 0o023, 0o422, 0o122, 0o007, 0o406, 0o106, 0o026, 0o601,
    0o301, 0o700, 0o221, 0o620, 0o320, 0o205, 0o604, 0o304, 0o250, 0o242, 0o212, 0o052, 0o224,
];
fn code39(t: &str) -> Result<Pattern> {
    let mut dark = vec![];
    for c in format!("*{t}*").chars() {
        let at = C39.find(c).filter(|_| c != '*' || dark.is_empty() || !t.contains('*')).with_context(|| format!("Code 39 cannot hold “{c}”. It has capital letters, digits, spaces and - . $ / + %."))?;
        if !dark.is_empty() {
            dark.push(false);
        }
        for i in 0..9 {
            dark.extend(std::iter::repeat_n(i % 2 == 0, if WIDE[at] >> (8 - i) & 1 == 1 { 3 } else { 1 }));
        }
    }
    Ok(row(dark, 10, 10))
}
/// Thirteen digits, with the last one worked out if it is missing.
fn digits13(t: &str) -> Result<String> {
    let t: String = t.chars().filter(|c| !c.is_whitespace() && *c != '-').collect();
    if !matches!(t.len(), 12 | 13) || !t.bytes().all(|c| c.is_ascii_digit()) {
        bail!("EAN-13 holds 12 digits and a check digit.");
    }
    let sum: u32 = t.bytes().take(12).enumerate().map(|(i, c)| (c - b'0') as u32 * if i % 2 == 0 { 1 } else { 3 }).sum();
    let last = (10 - sum % 10) % 10;
    if t.len() == 13 && t.as_bytes()[12] != b'0' + last as u8 {
        bail!("The last digit of this EAN-13 number does not fit the others. It would be {last}.");
    }
    Ok(format!("{}{last}", &t[..12]))
}
fn ean13(t: &str) -> Result<Pattern> {
    const LEFT: [u8; 10] = [0b0001101, 0b0011001, 0b0010011, 0b0111101, 0b0100011, 0b0110001, 0b0101111, 0b0111011, 0b0110111, 0b0001011];
    /// Which of the digits 2 to 7 are mirrored. It stands for the first digit.
    const MIRROR: [u8; 10] = [0, 0b001011, 0b001101, 0b001110, 0b010011, 0b011001, 0b011100, 0b010101, 0b010110, 0b011010];
    let v: Vec<usize> = digits13(t)?.bytes().map(|c| (c - b'0') as usize).collect();
    let mut dark = vec![true, false, true];
    let mut put = |bits: u8, n: u8| dark.extend((0..n).rev().map(|i| bits >> i & 1 == 1));
    for i in 1..=6 {
        let l = LEFT[v[i]];
        put(if MIRROR[v[0]] >> (6 - i) & 1 == 1 { (!l & 0x7f).reverse_bits() >> 1 } else { l }, 7);
    }
    put(0b01010, 5);
    for &n in &v[7..] {
        put(!LEFT[n] & 0x7f, 7);
    }
    put(0b101, 3);
    Ok(row(dark, 11, 7))
}

impl Pattern {
    /// How many printer dots wide a square can be in this space.
    fn dots(&self, w: f32, h: f32) -> usize {
        let (l, r, q) = self.quiet;
        let across = w / ((self.w + l + r) as f32 * DOT);
        let down = if self.h == 1 { f32::MAX } else { h / ((self.h * self.tall + 2 * q) as f32 * DOT) };
        (across.min(down) + 1e-3) as usize
    }
}

// ---- Drawing

/// A barcode that was laid out in a frame.
pub(crate) struct Drawn {
    /// The dark parts as one path, measured from the lower left corner.
    path: String,
    /// Words below the bars, with their size, the middle and the height of their line.
    words: Option<(String, f32, f32, f32)>,
    /// The width of a square in printer dots, how many squares high a row is, and the error correction that was used.
    dots: usize,
    tall: usize,
    ecc: Option<u8>,
    size: (usize, usize),
}
fn lay(b: &Barcode, content: &str, (w, h): (f32, f32)) -> Result<Drawn> {
    let flat = FLAT.contains(&b.code.as_str());
    let p = match b.code.as_str() {
        "qr" => qr(content, b.ecc)?,
        "pdf417" => pdf417(content, b.ecc, (w, h))?,
        "datamatrix" => datamatrix(content, (w, h))?,
        "code128" => code128(content)?,
        "code39" => code39(content)?,
        "ean13" => ean13(content)?,
        _ => bail!("This kind of barcode is not known."),
    };
    let dots = p.dots(w, h);
    if dots < LEAST || h < 4.0 {
        bail!("The barcode has to be larger to hold this much.");
    }
    let one = dots as f32 * DOT;
    let (l, r, _) = p.quiet;
    let mut words = None;
    let (high, y0) = if flat {
        let size = (h * 0.2).clamp(5.0, 10.0);
        let below = if b.words && h > 3.0 * size { size * 1.15 } else { 0.0 };
        let used = one * (p.w + l + r) as f32;
        let mid = (w - used) / 2.0 + one * (l as f32 + p.w as f32 / 2.0);
        if below > 0.0 {
            let t = if b.code == "ean13" { digits13(content)? } else { content.chars().map(|c| if c.is_control() { ' ' } else { c }).collect() };
            words = Some((t, size, mid, size * 0.25));
        }
        let edge = (h * 0.04).min(3.0);
        (h - below - 2.0 * edge, below + edge)
    } else {
        let high = one * p.tall as f32;
        (high, (h - high * p.h as f32) / 2.0)
    };
    let x0 = (w - one * (p.w + l + r) as f32) / 2.0 + one * l as f32;
    let mut path = String::new();
    for (i, line) in p.dark.chunks(p.w).enumerate() {
        let y = y0 + high * (p.h - 1 - i) as f32;
        let mut x = 0;
        while x < p.w {
            let n = line[x..].iter().take_while(|d| **d == line[x]).count();
            if line[x] {
                path += &format!("{} {} {} {} re\n", num(x0 + one * x as f32), num(y), num(one * n as f32), num(high));
            }
            x += n;
        }
    }
    Ok(Drawn { path, words, dots, tall: p.tall, ecc: p.ecc, size: (p.w, p.h) })
}

// ---- Barcodes as fields

/// Reads the description of a barcode field. One of another program has only the usual dictionary.
pub(crate) fn read(d: &Document, id: ObjectId) -> Option<Barcode> {
    let x = node(d, id)?;
    if let Some(b) = dict(d, x, KEY) {
        let word = |k: &str| text_of(d, b, k);
        return Some(Barcode {
            code: word("Code"),
            from: word("From"),
            text: word("Text"),
            of: list(d, b, "Of").iter().map(text).collect(),
            layout: word("Layout"),
            ecc: get(d, b, "ECC").and_then(|e| u8::try_from(e.as_i64().ok()?).ok()),
            words: get(d, b, "Words").and_then(|w| w.as_bool().ok()).unwrap_or(true),
            problem: String::new(),
        });
    }
    let p = dict(d, x, "PMD")?;
    let sym = name(d, p, "Symbology");
    let code = PAPER.iter().find(|k| k.1 == sym).map_or("", |k| k.0);
    Some(Barcode { code: code.into(), from: "other".into(), ecc: get(d, p, "ECC").and_then(|e| u8::try_from(e.as_i64().ok()?).ok()).filter(|_| code != "datamatrix"), words: false, ..Barcode::default() })
}
/// Whether this field is a barcode, made here or elsewhere.
pub(crate) fn is(d: &Document, id: ObjectId) -> bool {
    node(d, id).is_some_and(|x| x.has(KEY.as_bytes()) || x.has(b"PMD"))
}
fn ours(d: &Document, id: ObjectId) -> bool {
    node(d, id).is_some_and(|x| x.has(KEY.as_bytes()))
}
/// Whether the form has a barcode that is kept up to date here.
pub(crate) fn any(d: &Document) -> bool {
    d.objects.values().any(|o| o.as_dict().is_ok_and(|x| x.has(KEY.as_bytes())))
}
/// Writes what a barcode is. `settle` fills in its content and draws it.
pub(crate) fn write(d: &mut Document, all: &[Node], id: ObjectId, b: &Barcode) -> Result<()> {
    if b.from == "other" {
        return Ok(());
    }
    let known = |v: &str, of: &[&str]| of.contains(&v);
    if !PAPER.iter().any(|p| p.0 == b.code) && !FLAT.contains(&b.code.as_str()) {
        bail!("This kind of barcode is not known.");
    }
    if !known(&b.from, &["text", "fields"]) || !known(&b.layout, &["lines", "named", "table"]) {
        bail!("This setting cannot be used.");
    }
    if b.ecc.is_some_and(|e| e > if b.code == "pdf417" { 8 } else { 3 }) {
        bail!("There is no such error correction.");
    }
    if b.text.len() > 10_000 {
        bail!("This is too much for a barcode.");
    }
    for n in &b.of {
        let f = all.iter().find(|f| f.name == *n).with_context(|| format!("There is no field called “{n}”."))?;
        if f.id == id || !usable(d, f.id) {
            bail!("The barcode cannot show the field “{n}”.");
        }
    }
    let mut x = dictionary! {
        "Code" => Object::Name(b.code.clone().into_bytes()), "From" => Object::Name(b.from.clone().into_bytes()), "Layout" => Object::Name(b.layout.clone().into_bytes()),
        "Text" => text_string(&b.text), "Of" => b.of.iter().map(|n| text_string(n)).collect::<Vec<_>>(), "Words" => b.words,
    };
    if let Some(e) = b.ecc.filter(|_| matches!(b.code.as_str(), "qr" | "pdf417")) {
        x.set("ECC", e as i64);
    }
    let f = d.get_dictionary_mut(id)?;
    f.set(KEY, x);
    // The script of another program would go on to fill it with something else.
    f.remove(b"AA");
    f.remove(b"MaxLen");
    f.remove(b"DV");
    Ok(())
}
/// Whether a barcode can show what is in this field. A password must not be read by anybody with a phone.
fn usable(d: &Document, id: ObjectId) -> bool {
    let what = kind(d, id);
    !helper(d, id) && (matches!(what, "check" | "radio" | "combo" | "list") || what == "text" && flags(d, id) & PASSWORD == 0)
}
fn content(d: &Document, all: &[Node], b: &Barcode) -> String {
    if b.from == "text" {
        return b.text.clone();
    }
    let v: Vec<(&str, String)> = b.of.iter().filter_map(|n| all.iter().find(|f| f.name == *n)).filter(|f| usable(d, f.id)).map(|f| {
        let v = match kind(d, f.id) {
            "check" | "radio" => crate::paint::chosen(d, f.id).into_iter().find(|v| v != "Off").unwrap_or_default(),
            "list" => crate::paint::chosen(d, f.id).join(", "),
            _ => sums::shown(d, f.id),
        };
        (f.name.as_str(), v.replace("\r\n", "\n").replace('\r', "\n"))
    }).collect();
    if v.iter().all(|f| f.1.trim().is_empty()) {
        return String::new();
    }
    // In a table, a tab or a new line inside of a value would shift everything behind it.
    let flat = |t: &str| t.replace(['\t', '\n'], " ");
    match b.layout.as_str() {
        "named" => v.iter().map(|f| format!("{}: {}", f.0, f.1)).collect::<Vec<_>>().join("\n"),
        "table" => format!("{}\n{}", v.iter().map(|f| flat(f.0)).collect::<Vec<_>>().join("\t"), v.iter().map(|f| flat(&f.1)).collect::<Vec<_>>().join("\t")),
        _ => v.into_iter().map(|f| f.1).collect::<Vec<_>>().join("\n"),
    }
}
/// Puts the present values into all barcodes. Returns those that changed.
pub(crate) fn refresh(d: &mut Document) -> Result<Vec<ObjectId>> {
    if !any(d) {
        return Ok(vec![]);
    }
    let all = nodes(d);
    let mut out = vec![];
    for n in &all {
        let Some(b) = read(d, n.id).filter(|b| b.from != "other") else { continue };
        let new = content(d, &all, &b);
        if text_of(d, d.get_dictionary(n.id)?, "V") != new {
            d.get_dictionary_mut(n.id)?.set("V", text_string(&new));
            out.push(n.id);
        }
    }
    Ok(out)
}
/// Follows a change of names. None means that the field is gone.
pub(crate) fn renamed(d: &mut Document, names: &HashMap<String, Option<String>>) -> Result<()> {
    if names.is_empty() || !any(d) {
        return Ok(());
    }
    for n in nodes(d) {
        rename(d, n.id, &|o| names.get(o).cloned().unwrap_or(Some(o.into())))?;
    }
    Ok(())
}
pub(crate) fn rename(d: &mut Document, id: ObjectId, to: &dyn Fn(&str) -> Option<String>) -> Result<()> {
    if !ours(d, id) {
        return Ok(());
    }
    let Some(b) = read(d, id) else { return Ok(()) };
    let of: Vec<Object> = b.of.iter().filter_map(|o| to(o)).map(|n| text_string(&n)).collect();
    let mut x = d.get_dictionary(id)?.clone();
    crate::file::own(d, &mut x, KEY).set("Of", of);
    d.objects.insert(id, x.into());
    Ok(())
}
/// Tells why a barcode cannot be drawn in its place, or nothing.
pub(crate) fn problem(d: &Document, id: ObjectId, size: (f32, f32), light: bool) -> String {
    let Some(b) = read(d, id).filter(|b| b.from != "other") else { return String::new() };
    let t = node(d, id).map(|x| text_of(d, x, "V")).unwrap_or_default();
    if !light {
        return "Scanners need dark bars on a light background.".into();
    }
    if t.is_empty() { String::new() } else { lay(&b, &t, size).err().map(|e| e.to_string()).unwrap_or_default() }
}
/// Draws a barcode field, and describes it for other programs. Returns the drawing and words to write: the text, size, middle
/// and height. If there is no room for the code, the words say so.
pub(crate) fn field(d: &mut Document, id: ObjectId, (w, h): (f32, f32), ink: [f32; 3]) -> Result<(String, Option<(String, f32, f32, f32)>)> {
    let Some(b) = read(d, id) else { return Ok((String::new(), None)) };
    let t = text_of(d, d.get_dictionary(id)?, "V");
    // An empty barcode is still described, with the finest bars that would do.
    let drawn = if t.is_empty() { None } else { Some(lay(&b, &t, (w, h))) };
    let (dots, tall, ecc) = match &drawn { Some(Ok(x)) => (x.dots, x.tall, x.ecc), _ => (LEAST, if b.code == "pdf417" { 3 } else { 1 }, None) };
    let x = d.get_dictionary_mut(id)?;
    match PAPER.iter().find(|p| p.0 == b.code) {
        Some(p) => {
            let inch = |v: f32| Object::Real((v / 72.0).into());
            let mut m = dictionary! {
                "Type" => "PaperMetaData", "Version" => 1, "Resolution" => DOTS as i64, "Symbology" => p.1, "Width" => inch(w), "Height" => inch(h),
                "XSymWidth" => dots as i64, "XSymHeight" => (dots * tall) as i64,
            };
            if b.code != "datamatrix" {
                m.set("ECC", ecc.or(b.ecc).unwrap_or(if b.code == "qr" { 1 } else { 2 }) as i64);
            }
            if let (Some(Ok(x)), "pdf417") = (&drawn, b.code.as_str()) {
                m.set("nCodeWordCol", (x.size.0 as i64 - 69) / 17);
                m.set("nCodeWordRow", x.size.1 as i64);
            }
            x.set("PMD", m);
        }
        None => drop(x.remove(b"PMD")),
    }
    Ok(match drawn {
        None => (String::new(), None),
        Some(Ok(x)) => (paint(&x, ink), x.words),
        Some(Err(e)) => (String::new(), Some((e.to_string(), 0.0, w / 2.0, h / 2.0 - 2.0))),
    })
}
fn paint(x: &Drawn, ink: [f32; 3]) -> String {
    format!("q {} rg\n{}f Q\n", ink.map(num).join(" "), x.path)
}

// ---- Barcodes on a page

impl Doc {
    /// Draws a barcode into the page, where it stays as it is.
    pub fn add_barcode(&mut self, page: usize, at: Rect, b: &Barcode, ink: [u8; 3]) -> Result<()> {
        if b.text.is_empty() {
            bail!("Give the text of the barcode.");
        }
        let x = lay(b, &b.text, (at.w, at.h))?;
        let ink = ink.map(|v| v as f32 / 255.0);
        let mut body = format!("q 1 1 1 rg 0 0 {} {} re f Q\n", num(at.w), num(at.h)) + &paint(&x, ink);
        let mut res = Dictionary::new();
        if let Some((t, size, mid, y)) = &x.words {
            let e = self.maker();
            let (words, _) = crate::paint::line(&e, "Helvetica", t, *size, *mid, *y, at.w, ink);
            body += &words;
            res.set("Font", dictionary! { "F1" => dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding" } });
        }
        self.guarded("Add barcode", page, |d| {
            let geo = d.geo(page)?;
            // The drawing is measured from its lower left corner upwards, places on the page from the top.
            let v = to_page(&geo);
            let (l, b) = (at.x, at.y + at.h);
            let m = [v[0], v[1], -v[2], -v[3], l * v[0] + b * v[2] + v[4], l * v[1] + b * v[3] + v[5]];
            let bbox = [0.0, 0.0, at.w, at.h].map(Object::from).to_vec();
            let mut form = Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => bbox, "Resources" => res.clone() }, body.clone().into_bytes());
            let _ = form.compress();
            d.draw_over(page, &[(Loose { form, parts: HashMap::new(), full: (0.0, 0.0, at.w, at.h) }, m)], 1.0)?;
            Ok(((), at.grow(1.0)))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tables_are_whole() {
        assert_eq!(WORDS.len(), 2 * 3 * 929);
        // Every sign has the same width, and no two are alike.
        for (i, c) in C128.iter().enumerate() {
            assert_eq!(c.bytes().map(|b| (b - b'0') as usize).sum::<usize>(), if i == 106 { 13 } else { 11 }, "{i}");
            assert!(!C128[..i].contains(c), "{i}");
        }
        for (i, w) in WIDE.iter().enumerate() {
            assert_eq!(w.count_ones(), 3, "{i}");
            assert!(!WIDE[..i].contains(w), "{i}");
        }
    }
    #[test]
    fn check_digits() {
        assert_eq!(digits13("400638133393").unwrap(), "4006381333931");
        assert_eq!(digits13("400-6381 333931").unwrap(), "4006381333931");
        for bad in ["", "4006381333932", "12345", "40063813339x", "40063813339311"] {
            assert!(digits13(bad).is_err(), "{bad}");
        }
    }
    #[test]
    fn what_each_kind_cannot_hold() {
        let big = (400.0, 400.0);
        let b = |code: &str| Barcode { code: code.into(), ..Barcode::default() };
        assert!(lay(&b("code39"), "abc", big).is_err() && lay(&b("code39"), "A*B", big).is_err() && lay(&b("code128"), "ü", big).is_err() && lay(&b("nothing"), "A", big).is_err());
        assert!(lay(&b("qr"), &"x".repeat(5000), big).is_err() && lay(&b("pdf417"), &"x".repeat(3000), big).is_err() && lay(&b("datamatrix"), &"x".repeat(4000), big).is_err());
        assert!(lay(&b("qr"), "x", (5.0, 5.0)).is_err() && lay(&b("code128"), "much too long for this", (40.0, 30.0)).is_err());
    }
}

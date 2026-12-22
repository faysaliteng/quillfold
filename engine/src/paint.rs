//! Draws the pictures of form fields, so that every program shows them the same way.
use crate::fields::*;
use crate::file::{dict, get, list, name};
use crate::fonts::Look;
use crate::surgery::num;
use crate::{sums, Engine, Rect, Restyle, Result};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use std::cell::RefCell;
use std::collections::HashMap;

/// How text in a field looks.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Type {
    /// One of the fonts that every reader has.
    pub base: String,
    /// 0 fits the text to the field.
    pub size: f32,
    /// Between 0 and 1.
    pub color: [f32; 3],
}
/// The frame of a field.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Frame {
    pub fill: Option<[f32; 3]>,
    pub border: Option<[f32; 3]>,
    pub width: f32,
    /// The name of the way it is drawn: S, D, B, I or U.
    pub line: String,
}
impl Frame {
    /// How much of the field it takes on each side. A raised or sunken one has an edge inside of the line.
    pub fn takes(&self) -> f32 {
        let bent = matches!(self.line.as_str(), "B" | "I");
        self.border.map_or(0.0, |_| self.width) + if bent { self.width } else { 0.0 }
    }
}

/// Red, green and blue of a colour with one, three or four numbers.
fn rgb(v: &[f32]) -> Option<[f32; 3]> {
    match *v {
        [g] => Some([g; 3]),
        [r, g, b] => Some([r, g, b]),
        [c, m, y, k] => Some([c, m, y].map(|v| (1.0 - v) * (1.0 - k))),
        _ => None,
    }
}
fn paint(c: [f32; 3], op: &str) -> String {
    format!("{} {op}\n", c.map(num).join(" "))
}

/// Reads the font, size and colour that a field asks for.
pub(crate) fn type_of(d: &Document, id: ObjectId) -> Type {
    let da = inherited(d, id, "DA").map(|o| text(&o)).unwrap_or_default();
    let t: Vec<&str> = da.split_whitespace().collect();
    let value = |i: usize| t.get(i).and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
    let mut out = Type { base: "Helvetica".into(), size: 0.0, color: [0.0; 3] };
    for (i, w) in t.iter().enumerate() {
        match *w {
            "Tf" if i >= 2 => {
                out.size = value(i - 1).abs();
                let f = form(d);
                let font = dict(d, &f, "DR").and_then(|r| dict(d, r, "Font")).and_then(|f| dict(d, f, t[i - 2].trim_start_matches('/')));
                let look = Look::parse(&font.map(|f| name(d, f, "BaseFont")).unwrap_or_default(), 0);
                let (serif, slant) = if look.serif { ("Times", "Italic") } else if look.mono { ("Courier", "Oblique") } else { ("Helvetica", "Oblique") };
                out.base = match (look.bold, look.italic) {
                    (false, false) if look.serif => "Times-Roman".into(),
                    (false, false) => serif.into(),
                    (b, s) => format!("{serif}-{}{}", if b { "Bold" } else { "" }, if s { slant } else { "" }),
                };
            }
            "g" | "rg" | "k" => {
                let n = match *w { "g" => 1, "rg" => 3, _ => 4 };
                if i >= n {
                    out.color = rgb(&(i - n..i).map(value).collect::<Vec<_>>()).unwrap_or_default();
                }
            }
            _ => {}
        }
    }
    out
}
/// Whether a field uses one of the standard fonts in the way that they are written here, so that its text can be drawn
/// here with the same letters.
pub(crate) fn standard(d: &Document, id: ObjectId) -> bool {
    let da = inherited(d, id, "DA").map(|o| text(&o)).unwrap_or_default();
    let font = da.split_whitespace().find_map(|w| w.strip_prefix('/')).unwrap_or_default().to_owned();
    let f = form(d);
    let font = dict(d, &f, "DR").and_then(|r| dict(d, r, "Font")).and_then(|f| dict(d, f, &font));
    font.is_some_and(|f| !f.has(b"FontDescriptor") && name(d, f, "Subtype") == "Type1" && name(d, f, "Encoding") == "WinAnsiEncoding" && ["Helvetica", "Times-", "Courier"].iter().any(|n| name(d, f, "BaseFont").starts_with(n)))
}
pub(crate) fn frame_of(d: &Document, widget: ObjectId) -> Frame {
    let empty = Dictionary::new();
    let x = node(d, widget).unwrap_or(&empty);
    let mk = dict(d, x, "MK").unwrap_or(&empty);
    let color = |key: &str| rgb(&list(d, mk, key).iter().filter_map(|v| v.as_float().ok()).collect::<Vec<_>>());
    let bs = dict(d, x, "BS");
    let old = list(d, x, "Border");
    let width = bs.and_then(|b| get(d, b, "W")).or(old.get(2)).and_then(|w| w.as_float().ok()).unwrap_or(1.0).clamp(0.0, 20.0);
    Frame { fill: color("BG"), border: color("BC"), width, line: bs.map(|b| name(d, b, "S")).filter(|s| !s.is_empty()).unwrap_or("S".into()) }
}

/// The Windows code page, which the standard fonts are used with.
pub(crate) fn code(c: char) -> Option<u8> {
    const HIGH: &str = "€\u{81}‚ƒ„…†‡ˆ‰Š‹Œ\u{8d}Ž\u{8f}\u{90}‘’“”•–—˜™š›œ\u{9d}žŸ";
    match c {
        ' '..='~' | '\u{a0}'..='ÿ' => Some(c as u8),
        _ if (c as u32) < 0xA0 => None,
        _ => HIGH.chars().position(|h| h == c).map(|i| 0x80 + i as u8),
    }
}
thread_local! {
    static WIDTHS: RefCell<HashMap<String, Vec<f32>>> = RefCell::default();
}
/// The width of a text in a standard font of size 1.
fn width(e: &Engine, base: &str, t: &[u8]) -> f32 {
    WIDTHS.with(|w| {
        let mut w = w.borrow_mut();
        let w = w.entry(base.into()).or_insert_with(|| (0..=255).map(|c| if c < 32 { 0.0 } else { e.standard_width(base, c).unwrap_or(0.5) }).collect());
        t.iter().map(|&c| w[c as usize]).sum()
    })
}
fn show(t: &[u8]) -> Vec<u8> {
    let mut out = b"<".to_vec();
    out.extend(t.iter().flat_map(|b| format!("{b:02X}").into_bytes()));
    out.extend(b"> Tj\n");
    out
}
/// One line around the middle `mid`, in the font /F1. It gets smaller if there is no room. Returns the size, too.
#[allow(clippy::too_many_arguments)]
pub(crate) fn line(e: &Engine, base: &str, t: &str, size: f32, mid: f32, y: f32, room: f32, ink: [f32; 3]) -> (String, f32) {
    let t: Vec<u8> = t.chars().filter_map(code).collect();
    let wide = width(e, base, &t).max(0.01);
    let size = size.min((room - 2.0).max(1.0) / wide);
    let x = (mid - size * wide / 2.0).clamp(1.0, (room - size * wide - 1.0).max(1.0));
    (format!("BT /F1 {} Tf {}{} {} Td {}ET\n", num(size), paint(ink, "rg"), num(x), num(y), String::from_utf8_lossy(&show(&t))), size)
}
/// A sentence in the middle of a field, instead of what cannot be drawn there.
fn notice(e: &Engine, t: &str, w: f32, h: f32) -> String {
    let t: Vec<u8> = t.chars().filter_map(code).collect();
    let mut size = 9.0f32;
    let lines = loop {
        let lines = wrap(e, "Helvetica", &t, (w - 4.0).max(1.0) / size);
        if size <= 2.0 || lines.len() as f32 * size * 1.2 <= h - 2.0 {
            break lines;
        }
        size -= 0.5;
    };
    let top = (h + lines.len() as f32 * size * 1.2) / 2.0;
    lines.iter().enumerate().map(|(i, l)| line(e, "Helvetica", &l.iter().map(|&b| b as char).collect::<String>(), size, w / 2.0, top - size * (0.95 + 1.2 * i as f32), w, [0.6, 0.0, 0.0]).0).collect()
}
/// Breaks a line into pieces that fit.
fn wrap(e: &Engine, base: &str, t: &[u8], room: f32) -> Vec<Vec<u8>> {
    let mut out: Vec<Vec<u8>> = vec![vec![]];
    for word in t.split_inclusive(|c| *c == b' ') {
        let last = out.last().unwrap();
        let bare = word.strip_suffix(b" ").unwrap_or(word);
        if !last.is_empty() && width(e, base, last) + width(e, base, bare) > room {
            out.push(vec![]);
        }
        for &c in word {
            let last = out.last_mut().unwrap();
            // A word that is longer than the line is broken anywhere.
            if c != b' ' && !last.is_empty() && width(e, base, last) + width(e, base, &[c]) > room {
                out.push(vec![]);
            }
            out.last_mut().unwrap().push(c);
        }
    }
    out
}

/// Draws a field again in one of its places.
pub(crate) fn draw(d: &mut Document, e: &Engine, field: ObjectId, widget: ObjectId) -> Result<()> {
    let x = d.get_dictionary(widget)?.clone();
    let Some([l, b, r, t]) = rect(d, &x) else { return Ok(()) };
    let (pw, ph) = ((r - l).max(0.1), (t - b).max(0.1));
    let turn = dict(d, &x, "MK").map_or(0, |m| int(d, m, "R")).rem_euclid(360) / 90;
    let (w, h) = if turn % 2 == 0 { (pw, ph) } else { (ph, pw) };
    let matrix = match turn {
        0 => [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
        1 => [0.0, 1.0, -1.0, 0.0, pw, 0.0],
        2 => [-1.0, 0.0, 0.0, -1.0, pw, ph],
        _ => [0.0, -1.0, 1.0, 0.0, 0.0, ph],
    };
    let frame = frame_of(d, widget);
    let what = kind(d, field);
    let mark = dict(d, &x, "MK").map(|m| text_of(d, m, "CA")).unwrap_or_default();
    let round = what == "radio" && (mark.is_empty() || mark == "l");
    let base = background(&frame, w, h, round);
    let put = |d: &mut Document, content: Vec<u8>, res: Dictionary| -> ObjectId {
        let mut s = Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Form", "Resources" => res,
                "BBox" => [0.0, 0.0, w, h].map(|v| Object::Real(v.into())).to_vec(),
                "Matrix" => matrix.map(|v| Object::Real(v.into())).to_vec(),
            },
            content,
        );
        let _ = s.compress();
        d.add_object(s)
    };
    let ap = match what {
        "check" | "radio" => {
            let on = on_state(d, widget).unwrap_or("Yes".into());
            let ink = type_of(d, widget).color;
            let off = put(d, base.clone().into_bytes(), Dictionary::new());
            let on_pic = put(d, (base + &tick(&mark, what == "radio", w, h, &frame, ink)).into_bytes(), Dictionary::new());
            let mut n = Dictionary::new();
            n.set(on.clone(), on_pic);
            n.set("Off", off);
            let state = inherited(d, field, "V").map(|v| text(&v)).filter(|v| *v == on).unwrap_or("Off".into());
            d.get_dictionary_mut(widget)?.set("AS", Object::Name(state.into_bytes()));
            dictionary! { "N" => n }
        }
        "picture" => {
            let mut body = base;
            let mut res = Dictionary::new();
            let icon = dict(d, &x, "MK").and_then(|m| m.get(b"I").ok()?.as_reference().ok()).and_then(|i| Some((i, d.get_object(i).ok()?.as_stream().ok()?.dict.clone())));
            if let Some((i, [l, b, r, t])) = icon.and_then(|(i, x)| Some((i, numbers(d, &x, "BBox")?))) {
                // Programs draw pictures up to whole dots, which would hide the frame.
                let edge = frame.takes() + if frame.border.is_some() { 1.0 } else { 0.0 };
                let (iw, ih) = ((r - l).max(0.01), (t - b).max(0.01));
                let k = ((w - 2.0 * edge) / iw).min((h - 2.0 * edge) / ih).max(0.0);
                body += &format!("q {k} 0 0 {k} {} {} cm /Icon Do Q\n", num((w - k * iw) / 2.0 - l * k), num((h - k * ih) / 2.0 - b * k), k = num(k));
                res.set("XObject", dictionary! { "Icon" => i });
            }
            dictionary! { "N" => put(d, body.into_bytes(), res) }
        }
        "barcode" => {
            // One that another program made is only right as that program drew it.
            if crate::barcode::read(d, field).is_none_or(|b| b.from == "other") {
                return Ok(());
            }
            let ink = type_of(d, widget).color;
            let (path, words) = crate::barcode::field(d, field, (w, h), ink)?;
            let mut body = base + &path;
            let mut res = Dictionary::new();
            if let Some((t, size, mid, y)) = words {
                let (_, font) = standard_font(d, "Helvetica")?;
                res.set("Font", dictionary! { "F1" => font });
                body += &if size > 0.0 { line(e, "Helvetica", &t, size, mid, y, w, ink).0 } else { notice(e, &t, w, h) };
            }
            dictionary! { "N" => put(d, body.into_bytes(), res) }
        }
        "signature" | "" => dictionary! { "N" => put(d, base.into_bytes(), Dictionary::new()) },
        _ => {
            let words = match what {
                "button" => mark,
                _ => sums::shown(d, field),
            };
            let mut body = base.into_bytes();
            if what != "button" {
                body.extend(b"/Tx BMC\n");
            }
            let mut res = Dictionary::new();
            if !words.is_empty() || what == "list" {
                let (content, r) = written(d, e, field, widget, what, &words, &frame, (w, h))?;
                let edge = frame.takes();
                body.extend(format!("q {0} {0} {1} {2} re W n\n", num(edge), num((w - 2.0 * edge).max(0.0)), num((h - 2.0 * edge).max(0.0))).bytes());
                body.extend(content);
                body.extend(b"\nQ\n");
                res = r;
            }
            if what != "button" {
                body.extend(b"EMC\n");
            }
            dictionary! { "N" => put(d, body, res) }
        }
    };
    d.get_dictionary_mut(widget)?.set("AP", ap);
    Ok(())
}

fn background(f: &Frame, w: f32, h: f32, round: bool) -> String {
    let mut s = String::new();
    let shape = |inset: f32| {
        if !round {
            return format!("{0} {0} {1} {2} re", num(inset), num((w - 2.0 * inset).max(0.0)), num((h - 2.0 * inset).max(0.0)));
        }
        circle(w / 2.0, h / 2.0, (w.min(h) / 2.0 - inset).max(0.1))
    };
    if let Some(c) = f.fill {
        s += &format!("q {}{} f Q\n", paint(c, "rg"), shape(0.0));
    }
    if f.width > 0.0 && !round && matches!(f.line.as_str(), "B" | "I") {
        // Light and shade inside of the line: above and to the left, then below and to the right.
        let (a, b) = (f.border.map_or(0.0, |_| f.width), f.border.map_or(0.0, |_| f.width) + f.width);
        let dark = f.fill.unwrap_or([0.75; 3]).map(|v| v * 0.6);
        let corner = |x0: f32, y0: f32, x1: f32, y1: f32, x2: f32, y2: f32| format!("{} {} m {} {} l {} {} l {} {} l {} {} l {} {} l f", num(x0), num(y0), num(x0), num(y1), num(x1), num(y1), num(x2), num(y2), num(if x0 < x1 { b } else { w - b }), num(y2), num(if x0 < x1 { b } else { w - b }), num(if x0 < x1 { b } else { h - b }));
        let (light, shade) = if f.line == "B" { ([1.0; 3], dark) } else { ([0.5; 3], [0.75; 3]) };
        s += &format!("q {}{} Q\n", paint(light, "rg"), corner(a, a, w - a, h - a, w - b, h - b));
        s += &format!("q {}{} Q\n", paint(shade, "rg"), corner(w - a, h - a, a, a, b, b));
    }
    if let Some(c) = f.border.filter(|_| f.width > 0.0) {
        let line = if f.line == "U" && !round { format!("0 {0} m {1} {0} l", num(f.width / 2.0), num(w)) } else { shape(f.width / 2.0) };
        s += &format!("q {}{} w {}{line} S Q\n", paint(c, "RG"), num(f.width), if f.line == "D" { "[3 2] 0 d " } else { "" });
    }
    s
}
fn circle(x: f32, y: f32, r: f32) -> String {
    let k = r * 0.5523;
    let p = |a: f32, b: f32| format!("{} {}", num(x + a), num(y + b));
    format!("{} m {} {} {} c {} {} {} c {} {} {} c {} {} {} c h", p(r, 0.0), p(r, k), p(k, r), p(0.0, r), p(-k, r), p(-r, k), p(-r, 0.0), p(-r, -k), p(-k, -r), p(0.0, -r), p(k, -r), p(r, -k), p(r, 0.0))
}
/// The sign in a tick box that is on. Drawn as a shape, because not every program has the font with the signs.
fn tick(mark: &str, radio: bool, w: f32, h: f32, f: &Frame, ink: [f32; 3]) -> String {
    let edge = f.takes();
    let s = (w.min(h) - 2.0 * edge).max(1.0);
    let (x0, y0) = ((w - s) / 2.0, (h - s) / 2.0);
    let path = |pts: &[(f32, f32)]| pts.iter().enumerate().map(|(i, (x, y))| format!("{} {} {}", num(x0 + x * s), num(y0 + y * s), if i == 0 { "m" } else { "l" })).collect::<Vec<_>>().join(" ");
    let fill = |p: String| format!("q {}{p} f Q\n", paint(ink, "rg"));
    let line = |p: String| format!("q {}{} w 1 J 1 j {p} S Q\n", paint(ink, "RG"), num(s * 0.13));
    match mark {
        "8" => line(format!("{} {}", path(&[(0.22, 0.22), (0.78, 0.78)]), path(&[(0.22, 0.78), (0.78, 0.22)]))),
        "n" => fill(path(&[(0.24, 0.24), (0.76, 0.24), (0.76, 0.76), (0.24, 0.76)])),
        "u" => fill(path(&[(0.5, 0.14), (0.86, 0.5), (0.5, 0.86), (0.14, 0.5)])),
        "H" => fill(path(&(0..10).map(|i| {
            let (a, r) = (std::f32::consts::PI * (0.5 + i as f32 / 5.0), if i % 2 == 0 { 0.44 } else { 0.18 });
            (0.5 + r * a.cos(), 0.48 + r * a.sin())
        }).collect::<Vec<_>>())),
        "l" => fill(circle(w / 2.0, h / 2.0, s * 0.27)),
        "" if radio => fill(circle(w / 2.0, h / 2.0, s * 0.27)),
        _ => line(path(&[(0.2, 0.5), (0.42, 0.26), (0.8, 0.76)])),
    }
}

/// The text of a field: its content and the fonts for it.
#[allow(clippy::too_many_arguments)]
fn written(d: &mut Document, e: &Engine, field: ObjectId, widget: ObjectId, what: &str, words: &str, frame: &Frame, (w, h): (f32, f32)) -> Result<(Vec<u8>, Dictionary)> {
    let mut look = type_of(d, widget);
    if what == "text" && sums::red(d, field) {
        look.color = [0.8, 0.0, 0.0];
    }
    let ff = flags(d, field);
    let side = if what == "button" { 1 } else { inherited(d, widget, "Q").and_then(|q| q.as_i64().ok()).unwrap_or(0) };
    let many = what == "text" && ff & MULTILINE != 0;
    let pad = 2.0f32.max(frame.takes() + frame.border.map_or(0.0, |_| frame.width));
    let room = (w - 2.0 * pad).max(1.0);
    let words = if ff & PASSWORD != 0 && what == "text" { "*".repeat(words.chars().count()) } else { words.replace("\r\n", "\n").replace('\r', "\n").replace('\t', " ") };
    let words = if many { words } else { words.replace('\n', " ") };
    let max = inherited(d, field, "MaxLen").and_then(|m| m.as_i64().ok()).unwrap_or(0).clamp(0, 1000) as usize;
    let comb = what == "text" && ff & COMB != 0 && max > 0;
    let mut out = vec![];
    if comb {
        // Lines between the letters, as programs that fill in the form draw them.
        if let Some(c) = frame.border.filter(|_| frame.width > 0.0) {
            out.extend(format!("q {}{} w ", paint(c, "RG"), num(frame.width)).bytes());
            for i in 1..max {
                let x = num(w * i as f32 / max as f32);
                out.extend(format!("{x} 0 m {x} {} l S ", num(h)).bytes());
            }
            out.extend(b"Q\n");
        }
    }
    let all: Vec<(String, String)> = if what == "list" { options(d, field) } else { vec![] };
    let first = if what == "list" { first_row(d, field, &all, h, if look.size > 0.0 { look.size } else { 12.0 }) } else { 0 };
    if !words.chars().chain(all.iter().flat_map(|o| o.1.chars())).all(|c| c == '\n' || code(c).is_some()) {
        let (more, res) = shaped(d, e, &look, what, &words, &all[first..], side, many, pad, (w, h), chosen(d, field), comb.then_some(max))?;
        out.extend(more);
        return Ok((out, res));
    }
    let enc = |s: &str| -> Vec<u8> { s.chars().filter_map(code).collect() };
    let (font, font_id) = standard_font(d, &look.base)?;
    let mut fonts = Dictionary::new();
    fonts.set(font.clone(), font_id);
    let res = dictionary! { "Font" => fonts };
    let start = |x: f32, y: f32, size: f32, c: [f32; 3]| format!("BT /{font} {} Tf {}1 0 0 1 {} {} Tm ", num(size), paint(c, "rg"), num(x), num(y));
    let at = |used: f32| match side {
        1 => (w - used) / 2.0,
        2 => w - pad - used,
        _ => pad,
    };
    if what == "list" {
        let size = if look.size > 0.0 { look.size } else { 12.0 };
        let on = chosen(d, field);
        for (i, o) in all.iter().skip(first).enumerate() {
            let row = h - 2.0 - size * 1.2 * (i as f32 + 1.0);
            if row < -size {
                break;
            }
            let t = enc(&o.1);
            let picked = on.contains(&o.0);
            if picked {
                out.extend(format!("q 0 0.2 0.44 rg {} {} {} {} re f Q\n", num(pad / 2.0), num(row), num(w - pad), num(size * 1.2)).bytes());
            }
            out.extend(start(at(size * width(e, &look.base, &t)), row + size * 0.3, size, if picked { [1.0; 3] } else { look.color }).bytes());
            out.extend(show(&t));
            out.extend(b"ET\n");
        }
        return Ok((out, res));
    }
    if comb {
        let cell = w / max as f32;
        let size = if look.size > 0.0 { look.size } else { (h * 0.7).clamp(4.0, 12.0) };
        for (i, c) in enc(&words).into_iter().take(max).enumerate() {
            let x = cell * i as f32 + (cell - size * width(e, &look.base, &[c])) / 2.0;
            out.extend(start(x, h / 2.0 - 0.35 * size, size, look.color).bytes());
            out.extend(show(&[c]));
            out.extend(b"ET\n");
        }
        return Ok((out, res));
    }
    let mut size = if look.size > 0.0 { look.size } else if many { 12.0 } else { (h * 0.7).clamp(4.0, 12.0) };
    let lines = loop {
        let lines: Vec<Vec<u8>> = if many { words.split('\n').flat_map(|l| wrap(e, &look.base, &enc(l), room / size)).collect() } else { vec![enc(&words)] };
        let fits = if many { lines.len() as f32 * size * 1.2 + pad <= h } else { size * width(e, &look.base, &lines[0]) <= room };
        if look.size > 0.0 || size <= 4.0 || fits {
            break lines;
        }
        size -= 0.5;
    };
    for (i, t) in lines.iter().enumerate() {
        let y = if many { h - pad - size * (0.9 + 1.2 * i as f32) } else { h / 2.0 - 0.35 * size };
        if y < -size {
            break;
        }
        let trimmed = t.strip_suffix(b" ").unwrap_or(t);
        out.extend(start(at(size * width(e, &look.base, trimmed)), y, size, look.color).bytes());
        out.extend(show(t));
        out.extend(b"ET\n");
    }
    Ok((out, res))
}
/// The stored values that are chosen.
pub(crate) fn chosen(d: &Document, field: ObjectId) -> Vec<String> {
    match inherited(d, field, "V") {
        Some(Object::Array(a)) => a.iter().filter_map(|o| d.dereference(o).ok()).map(|o| text(o.1)).collect(),
        Some(o) => vec![text(&o)],
        None => vec![],
    }
}

/// The first line of a list that shows. It moves so far that what is chosen can be seen.
fn first_row(d: &mut Document, field: ObjectId, all: &[(String, String)], h: f32, size: f32) -> usize {
    let was = inherited(d, field, "TI").and_then(|t| usize::try_from(t.as_i64().ok()?).ok()).filter(|t| *t < all.len()).unwrap_or(0);
    let fit = (((h - 2.0) / (size * 1.2)) as usize).max(1);
    let on = chosen(d, field);
    let now = match all.iter().position(|o| on.contains(&o.0)) {
        Some(i) if i < was || i >= was + fit => (i + 1).saturating_sub(fit),
        _ => was,
    };
    if now != was {
        if let Ok(x) = d.get_dictionary_mut(field) {
            x.set("TI", now as i64);
        }
    }
    now
}

/// Text that the standard fonts do not have. It is shaped with fonts of this computer, which are put into the file.
#[allow(clippy::too_many_arguments)]
fn shaped(d: &mut Document, e: &Engine, look: &Type, what: &str, words: &str, all: &[(String, String)], side: i64, many: bool, pad: f32, (w, h): (f32, f32), on: Vec<String>, comb: Option<usize>) -> Result<(Vec<u8>, Dictionary)> {
    let base = Look::parse(&look.base, 0);
    let first = e.fonts.pick(&base)?;
    let sample = words.chars().chain(all.iter().flat_map(|o| o.1.chars()));
    let family = sample.filter(|&c| c != '\n' && code(c).is_none()).find_map(|c| e.fonts.for_char(first, c, &base)).map(|f| e.fonts.family_of(f));
    let style = |size: f32, c: [f32; 3]| Restyle { family: family.clone().or(Some(base.family.clone())), size: Some(size), color: Some(c.map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8)), bold: Some(base.bold), italic: Some(base.italic) };
    let room = (w - 2.0 * pad).max(1.0);
    let mut size = if look.size > 0.0 { look.size } else if many { 11.0 } else { (h * 0.62).clamp(4.0, 12.0) };
    let mut out = vec![];
    // Each piece of text is written onto an empty page of the size of the field, measured there, and then shifted.
    let mut res = Dictionary::new();
    let piece = |t: &str, y: f32, size: f32, wrap: Option<f32>, c: [f32; 3]| -> Result<(crate::Doc, Rect)> {
        let mut p = e.blank(w.max(1.0), h.max(1.0))?;
        p.add_text(0, 0.0, y, wrap, t, &style(size, c))?;
        let used = p.blocks(0)?.iter().map(|b| b.rect).reduce(Rect::union).unwrap_or_default();
        Ok((p, used))
    };
    let mut put = |d: &mut Document, mut p: crate::Doc, dx: f32| -> Result<()> {
        let mut from = Document::load_mem(&p.to_bytes()?)?;
        from.renumber_objects_with(d.max_id + 1);
        let src = from.page_iter().next().unwrap_or_default();
        let content = from.get_page_content(src);
        let r = from.get_dictionary(src)?.get(b"Resources").cloned().unwrap_or(Dictionary::new().into());
        d.max_id = from.max_id.max(d.max_id);
        d.objects.append(&mut from.objects);
        let f = d.add_object(Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => [0.0, 0.0, w, h].map(|v| Object::Real(v.into())).to_vec(), "Matrix" => [1.0, 0.0, 0.0, 1.0, dx, 0.0].map(|v| Object::Real(v.into())).to_vec(), "Resources" => r }, content));
        let key = format!("T{}", res.len() + 1);
        out.extend(format!("/{key} Do\n").bytes());
        res.set(key, f);
        Ok(())
    };
    let at = |used: Rect| match side {
        1 => (w - used.w) / 2.0 - used.x,
        2 => w - pad - used.w - used.x,
        _ => pad,
    };
    if what == "list" {
        let size = if look.size > 0.0 { look.size } else { 12.0 };
        let mut bars = vec![];
        for (i, o) in all.iter().enumerate() {
            let top = 2.0 + size * 1.2 * i as f32;
            if top > h || o.1.trim().is_empty() {
                continue;
            }
            let picked = on.contains(&o.0);
            if picked {
                bars.extend(format!("q 0 0.2 0.44 rg {} {} {} {} re f Q\n", num(pad / 2.0), num(h - top - size * 1.2), num(w - pad), num(size * 1.2)).bytes());
            }
            let (p, used) = piece(&o.1, top - size * 0.1, size, None, if picked { [1.0; 3] } else { look.color })?;
            put(d, p, at(used))?;
        }
        bars.extend(out);
        return Ok((bars, dictionary! { "XObject" => res }));
    }
    if let Some(max) = comb {
        let cell = w / max as f32;
        for (i, c) in words.chars().take(max).enumerate().filter(|c| !c.1.is_whitespace()) {
            let (p, used) = piece(&c.to_string(), h / 2.0 - 0.65 * size, size, None, look.color)?;
            put(d, p, cell * i as f32 + (cell - used.w) / 2.0 - used.x)?;
        }
        return Ok((out, dictionary! { "XObject" => res }));
    }
    if words.trim().is_empty() {
        return Ok((out, Dictionary::new()));
    }
    loop {
        let y = if many { pad / 2.0 } else { h / 2.0 - 0.65 * size };
        let (p, used) = piece(words, y, size, many.then_some(room), look.color)?;
        let fits = if many { used.y + used.h <= h } else { used.w <= room };
        if look.size > 0.0 || size <= 4.0 || fits {
            put(d, p, at(used).max(0.0))?;
            break;
        }
        size -= 0.5;
    }
    Ok((out, dictionary! { "XObject" => res }))
}

//! The tape of an adding machine: a list of sums with notes, worked out without any rounding on the way. On a page it
//! is a stamp with a picture of its own, which every program shows. The lines are kept with it, so that they can be
//! changed later.
use crate::{annot_dict, drawn::*, fonts, lock, looks::fade, typeset::Typeset, Doc, Rect};
use anyhow::{bail, Context, Result};
use lopdf::{dictionary, text_string, Dictionary, ObjectId};
use num_bigint::{BigInt, Sign};
use num_rational::BigRational;
use num_traits::{Signed, Zero};
use serde::{Deserialize, Serialize};

/// Where the lines are kept in the comment.
pub(crate) const KEPT: &std::ffi::CStr = c"QuillfoldTape";
const MOST: usize = 500;

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum TapeKey {
    #[default]
    Plus,
    Minus,
    Times,
    Divide,
    /// Shows the sum so far, and goes on with it.
    Subtotal,
    /// Shows the sum, and starts again at nothing.
    Total,
}
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct TapeLine {
    pub key: TapeKey,
    /// As it was typed. With a percent sign after it, it is a part of the sum so far for plus and minus.
    #[serde(default)]
    pub value: String,
    #[serde(default)]
    pub note: String,
}
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq, Default)]
pub struct Tape {
    #[serde(default)]
    pub title: String,
    /// Digits after the decimal mark in sums. Only what is shown is rounded.
    pub decimals: usize,
    /// Whether the decimal mark is a comma, as in 1.234,50.
    #[serde(default)]
    pub comma: bool,
    pub lines: Vec<TapeLine>,
}
/// What came out of a line.
#[derive(Serialize, Debug, Clone, PartialEq, Default)]
pub struct TapeSum {
    /// The number as it stands on the tape.
    pub value: String,
    /// The sum after this line.
    pub sum: String,
    /// What is wrong with the line. Nothing after it is worked out.
    pub fault: Option<String>,
}

/// A typed number: its exact value, its digits after the mark, and whether it is a percentage.
fn number(text: &str, comma: bool) -> Result<(BigRational, usize, bool)> {
    let bare: String = text.trim().chars().filter(|c| !c.is_whitespace() && !"'’\u{202f}\u{a0}".contains(*c)).collect();
    let (bare, percent) = match bare.strip_suffix('%') {
        Some(b) => (b, true),
        None => (&bare[..], false),
    };
    let (mark, group) = if comma { (',', '.') } else { ('.', ',') };
    let (minus, digits) = match bare.strip_prefix(['-', '−']) {
        Some(b) => (true, b),
        None => (false, bare.strip_prefix('+').unwrap_or(bare)),
    };
    if digits.is_empty() {
        bail!("Type a number.");
    }
    let (whole, part) = digits.split_once(mark).unwrap_or((digits, ""));
    let groups: Vec<&str> = whole.split(group).collect();
    let plain = |s: &str| s.chars().all(|c| c.is_ascii_digit());
    // A mark between thousands stands before every three digits. Anything else might mean another number.
    let grouped = groups.len() == 1 || !groups[0].is_empty() && groups[0].len() <= 3 && groups[1..].iter().all(|g| g.len() == 3);
    if !groups.iter().all(|g| plain(g)) || !plain(part) || !grouped || whole.len() + part.len() == 0 {
        bail!("“{}” is not a number. The decimal mark is {}.", text.trim(), if comma { "a comma" } else { "a point" });
    }
    let all = groups.concat() + part;
    if all.len() > 30 {
        bail!("This number is too long.");
    }
    let n = BigInt::parse_bytes(all.as_bytes(), 10).context("Type a number.")?;
    let v = BigRational::new(if minus { -n } else { n }, BigInt::from(10).pow(part.len() as u32));
    Ok((v, part.len(), percent))
}
/// A number with this many digits after the mark. A half goes up, and down below nothing.
fn say(v: &BigRational, decimals: usize, comma: bool) -> String {
    let (n, d) = (v.numer().abs() * BigInt::from(10).pow(decimals as u32), v.denom());
    let whole: BigInt = (n * 2 + d) / (d * 2);
    let digits = format!("{:0>1$}", whole.to_string(), decimals + 1);
    let (a, b) = digits.split_at(digits.len() - decimals);
    let (mark, group) = if comma { (',', '.') } else { ('.', ',') };
    let mut out = String::from(if v.numer().sign() == Sign::Minus && !whole.is_zero() { "-" } else { "" });
    for (i, c) in a.chars().enumerate() {
        if i > 0 && (a.len() - i) % 3 == 0 {
            out.push(group);
        }
        out.push(c);
    }
    if decimals > 0 {
        out.push(mark);
        out += b;
    }
    out
}

impl Tape {
    /// Works out every line, from top to bottom.
    pub fn sums(&self) -> Vec<TapeSum> {
        let (mut sum, mut stopped) = (BigRational::zero(), false);
        let decimals = self.decimals.min(8);
        self.lines.iter().map(|l| {
            if stopped {
                return TapeSum::default();
            }
            let show = |v: &BigRational| say(v, decimals, self.comma);
            if let TapeKey::Subtotal | TapeKey::Total = l.key {
                let s = show(&sum);
                if l.key == TapeKey::Total {
                    sum = BigRational::zero();
                }
                return TapeSum { value: s.clone(), sum: s, fault: None };
            }
            let step = number(&l.value, self.comma).and_then(|(v, digits, percent)| {
                let value = say(&v, if percent { digits } else { digits.max(decimals) }, self.comma) + if percent { "%" } else { "" };
                let part = if percent { &v / BigInt::from(100) } else { v };
                let new = match l.key {
                    TapeKey::Plus if percent => &sum + &sum * part,
                    TapeKey::Minus if percent => &sum - &sum * part,
                    TapeKey::Plus => &sum + part,
                    TapeKey::Minus => &sum - part,
                    TapeKey::Times => &sum * part,
                    _ if part.is_zero() => bail!("Nothing can be divided by zero."),
                    _ => &sum / part,
                };
                Ok((value, new))
            });
            match step {
                Ok((value, new)) => {
                    sum = new;
                    TapeSum { value, sum: show(&sum), fault: None }
                }
                Err(e) => {
                    stopped = true;
                    TapeSum { fault: Some(e.to_string()), ..TapeSum::default() }
                }
            }
        }).collect()
    }
    fn check(&self) -> Result<Vec<TapeSum>> {
        if self.lines.is_empty() {
            bail!("The tape is empty. Type a number first.");
        }
        if self.lines.len() > MOST {
            bail!("A tape can have {MOST} lines at most. Start another one for the rest.");
        }
        if self.title.chars().count() > 100 || self.lines.iter().any(|l| l.note.chars().count() > 100) {
            bail!("A note on the tape can have 100 letters at most.");
        }
        let sums = self.sums();
        if let Some((i, f)) = sums.iter().enumerate().find_map(|(i, s)| Some((i, s.fault.as_ref()?))) {
            bail!("Line {}: {f}", i + 1);
        }
        Ok(sums)
    }
    /// The rows of the tape: note, number and sign.
    fn rows(&self, sums: &[TapeSum]) -> Vec<(String, String, &'static str)> {
        self.lines.iter().zip(sums).map(|(l, s)| {
            let (sign, name) = match l.key {
                TapeKey::Plus => ("+", ""),
                TapeKey::Minus => ("-", ""),
                TapeKey::Times => ("×", ""),
                TapeKey::Divide => ("÷", ""),
                TapeKey::Subtotal => ("=", "Subtotal"),
                TapeKey::Total => ("=", "Total"),
            };
            let note = l.note.trim();
            (if note.is_empty() { name } else { note }.to_owned(), s.value.clone(), sign)
        }).collect()
    }
    /// The tape as text, for lists of comments and for screen readers.
    fn text(&self, sums: &[TapeSum]) -> String {
        let rows = self.rows(sums).into_iter().map(|(note, v, sign)| format!("{sign} {v}  {note}").trim_end().to_owned());
        Some(self.title.trim().to_owned()).filter(|t| !t.is_empty()).into_iter().chain(rows).collect::<Vec<_>>().join("\n")
    }
}

const SIZE: f32 = 10.0;
const ROW: f32 = 14.0;
const EDGE: f32 = 8.0;

impl Doc {
    /// Puts a tape on a page, with its top left corner at `at` as far as there is room. Returns its place.
    pub fn add_tape(&mut self, page: usize, at: (f32, f32), tape: &Tape) -> Result<Rect> {
        self.change("Add calculator tape", lock::COMMENT, |d| d.write_tape(page, None, at, 1.0, tape))
    }
    /// Gives a tape other lines. It keeps its corner and the size of its letters.
    pub fn set_tape(&mut self, page: usize, id: usize, tape: &Tape) -> Result<Rect> {
        self.change("Change calculator tape", lock::COMMENT, |d| {
            let geo = d.geo(page)?;
            let (f, x) = d.annot_copy(page, id)?;
            let r = floats(&f, &x, "Rect");
            let &[a, b, c, e] = &r[..] else { bail!("This tape is damaged.") };
            let r = geo.view_rect(a.min(c), b.min(e), a.max(c), b.max(e));
            let row = floats(&f, &x, "QuillfoldTapeSize").first().copied().filter(|w| *w > 1.0).unwrap_or(r.w);
            d.write_tape(page, Some(id), (r.x, r.y), (r.w / row).clamp(0.05, 20.0), tape)
        })
    }
    /// The lines of a tape on a page.
    pub fn tape(&self, page: usize, id: usize) -> Result<Tape> {
        let (f, x) = self.annot_copy(page, id)?;
        let kept = string(&f, &x, KEPT.to_str()?);
        serde_json::from_str(&kept).ok().context("The lines of this tape can no longer be read, so it cannot be changed.")
    }
    fn write_tape(&mut self, page: usize, id: Option<usize>, at: Pt, scale: f32, tape: &Tape) -> Result<Rect> {
        let sums = tape.check()?;
        let rows = tape.rows(&sums);
        let geo = self.geo(page)?;
        let (pw, ph) = geo.size();
        let store = self.fonts.clone();
        let mut x = Dictionary::new();
        self.sign_off(&mut x, id.is_none());
        let kept = Tape { lines: tape.lines.iter().map(|l| TapeLine { value: if let TapeKey::Subtotal | TapeKey::Total = l.key { String::new() } else { l.value.trim().into() }, note: l.note.trim().into(), ..l.clone() }).collect(), title: tape.title.trim().into(), ..tape.clone() };
        let kept = serde_json::to_string(&kept)?;
        let text = tape.text(&sums);
        self.surgery(|f| {
            let mut set = Typeset::new(&store, fonts::Look { family: "Helvetica".into(), ..fonts::Look::default() });
            let title = Some(tape.title.trim()).filter(|t| !t.is_empty()).map(|t| set.line(f, t)).transpose()?;
            let lines = rows.iter().map(|(a, b, c)| Ok([set.line(f, a)?, set.line(f, b)?, set.line(f, c)?])).collect::<Result<Vec<_>>>()?;
            let wide = |i: usize| lines.iter().map(|l| l[i].width).fold(0.0, f32::max) * SIZE;
            let (notes, numbers, signs) = (wide(0), wide(1), wide(2));
            let gap = if notes > 0.0 { 16.0 } else { 0.0 };
            let inner = (notes + gap + numbers + 6.0 + signs).max(title.as_ref().map_or(0.0, |t| t.width * SIZE)).max(70.0);
            let head = if title.is_some() { ROW + 4.0 } else { 0.0 };
            let (w, h) = (inner + 2.0 * EDGE, head + ROW * lines.len() as f32 + 2.0 * EDGE);
            // It fits on the page, as long as it can still be read.
            let k = scale.min((pw - 4.0) / w).min((ph - 4.0) / h);
            if k < 0.35 * scale.min(1.0) {
                bail!("This tape is too long for the page. Make two of it, for example at a subtotal.");
            }
            let rect = Rect { x: at.0.min(pw - w * k - 2.0).max(2.0), y: at.1.min(ph - h * k - 2.0).max(2.0), w: w * k, h: h * k };
            let frame = Frame { rect, geo };
            // From here on in the measure of the tape, with the origin at the bottom left.
            let mut ops = format!("q {k:.5} 0 0 {k:.5} 0 0 cm 1 1 0.96 rg 0.6 G 0.8 w 0.4 0.4 {:.2} {:.2} re B 0 g ", w - 0.8, h - 0.8);
            let mut fonts = Dictionary::new();
            let (sign_at, right) = (w - EDGE - signs, w - EDGE - signs - 6.0);
            let mut words = String::new();
            if let Some(t) = &title {
                words += &set.draw(t, EDGE, h - EDGE - SIZE, SIZE, &mut fonts);
                ops += &format!("0.6 G 0.5 w {EDGE} {y:.2} m {:.2} {y:.2} l S ", w - EDGE, y = h - EDGE - ROW);
            }
            for (i, [note, number, sign]) in lines.iter().enumerate() {
                let base = h - EDGE - head - ROW * i as f32 - SIZE;
                words += &set.draw(note, EDGE, base, SIZE, &mut fonts);
                words += &set.draw(number, right - number.width * SIZE, base, SIZE, &mut fonts);
                words += &set.draw(sign, sign_at, base, SIZE, &mut fonts);
                let mut rule = |y: f32| ops += &format!("0.2 G 0.6 w {:.2} {y:.2} m {right:.2} {y:.2} l S ", right - numbers);
                match tape.lines[i].key {
                    TapeKey::Subtotal => rule(base + SIZE - 0.6),
                    TapeKey::Total => [base + SIZE - 0.6, base - 2.2, base - 3.8].into_iter().for_each(rule),
                    _ => {}
                }
            }
            set.finish(f)?;
            ops += &format!("BT {words}ET Q ");
            let mut new = dictionary! {
                "Subtype" => "Stamp", "Rect" => frame.place(), "Subj" => text_string("Calculator tape"), "Contents" => text_string(&text),
                KEPT.to_str()? => text_string(&kept), "QuillfoldTapeSize" => reals([w]),
                "AP" => frame.picture(f, ops, dictionary! { "Font" => fonts })
            };
            x.iter().for_each(|(key, v)| new.set(key.clone(), v.clone()));
            match id {
                None => {
                    hang(f, page, new)?;
                }
                Some(id) => {
                    let old = annot_dict(f, page, id)?;
                    if !old.has(KEPT.to_bytes()) {
                        bail!("That tape is no longer there.");
                    }
                    // A second copy of the text, and what chose between pictures.
                    ["RC", "AS"].iter().for_each(|key| drop(old.remove(key.as_bytes())));
                    new.iter().for_each(|(key, v)| old.set(key.clone(), v.clone()));
                    let id: ObjectId = annot_id(f, page, id)?;
                    fade(f, id)?;
                }
            }
            Ok(rect)
        })
    }
}

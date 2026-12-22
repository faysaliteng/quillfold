//! Changes single text operators in a page's content and leaves every other byte alone.
//!
//! PDFium can only write a whole page again, which loses what it does not model (Type 3 text, colour
//! spaces, tags). So PDFium finds the text and draws the new text on a spare page, and this module cuts
//! the old operators out and puts the spare page's content in as a form XObject.
use crate::cut::{parts, Part};
use anyhow::{anyhow, bail, Context, Result};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use std::collections::HashMap;
use std::ops::Range;

/// Where a text object is: which form in the page, which form in that one and so on, and which text in there.
pub(crate) type Addr = (Vec<usize>, usize);

#[derive(Clone, Copy, Debug)]
pub(crate) enum Act {
    /// Remove the text. The number keeps the text that directly follows in place, in 1/1000 of the font size.
    Cut(f32),
    /// Move the text along and across its direction, in 1/1000 of the font size and in text units.
    Shift(f32, f32),
}

pub(crate) struct Op {
    pub name: Vec<u8>,
    pub args: Vec<Range<usize>>,
    pub all: Range<usize>,
}

fn blank(c: u8) -> bool {
    matches!(c, 0 | 9 | 10 | 12 | 13 | 32)
}
fn delim(c: u8) -> bool {
    matches!(c, b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%')
}

/// Finds the end of the token at `i`. Arrays and dictionaries count as one token.
fn token(s: &[u8], i: usize) -> usize {
    let mut j = i + 1;
    match s[i] {
        b'(' => {
            let mut depth = 1;
            while j < s.len() && depth > 0 {
                match s[j] {
                    b'\\' => j += 1,
                    b'(' => depth += 1,
                    b')' => depth -= 1,
                    _ => {}
                }
                j += 1;
            }
        }
        b'<' if s.get(j) != Some(&b'<') => {
            while j < s.len() && s[j] != b'>' {
                j += 1;
            }
            j += 1;
        }
        c @ (b'[' | b'<') => {
            if c == b'<' {
                j += 1;
            }
            while j < s.len() {
                if s[j] == b']' && c == b'[' {
                    j += 1;
                    break;
                }
                if c == b'<' && s[j..].starts_with(b">>") {
                    j += 2;
                    break;
                }
                j = if blank(s[j]) { j + 1 } else { token(s, j) };
            }
        }
        b'%' => {
            while j < s.len() && s[j] != b'\n' && s[j] != b'\r' {
                j += 1;
            }
        }
        b')' | b']' | b'>' | b'{' | b'}' => {}
        _ => {
            while j < s.len() && !blank(s[j]) && !delim(s[j]) {
                j += 1;
            }
        }
    }
    j.min(s.len())
}

pub(crate) fn scan(s: &[u8]) -> Vec<Op> {
    let (mut ops, mut args) = (vec![], vec![]);
    let mut i = 0;
    while i < s.len() {
        if blank(s[i]) {
            i += 1;
            continue;
        }
        let j = token(s, i);
        let t = &s[i..j];
        if t[0] == b'%' {
        } else if t[0].is_ascii_alphabetic() && !matches!(t, b"true" | b"false" | b"null") || matches!(t, b"'" | b"\"") {
            let mut end = j;
            if t == b"ID" {
                // The data of an inline picture ends at a lone EI.
                end = (j + 1..s.len().saturating_sub(1)).find(|&k| &s[k..k + 2] == b"EI" && blank(s[k - 1]) && s.get(k + 2).is_none_or(|c| blank(*c))).map_or(s.len(), |k| k + 2);
            }
            let start = args.first().map_or(i, |a: &Range<usize>| a.start);
            ops.push(Op { name: t.to_vec(), args: std::mem::take(&mut args), all: start..end });
            i = end;
            continue;
        } else {
            args.push(i..j);
        }
        i = j;
    }
    ops
}

pub(crate) type Mat = [f32; 6];
pub(crate) fn mul(a: Mat, b: Mat) -> Mat {
    [a[0] * b[0] + a[1] * b[2], a[0] * b[1] + a[1] * b[3], a[2] * b[0] + a[3] * b[2], a[2] * b[1] + a[3] * b[3], a[4] * b[0] + a[5] * b[2] + b[4], a[4] * b[1] + a[5] * b[3] + b[5]]
}
pub(crate) fn invert(m: Mat) -> Option<Mat> {
    let d = m[0] * m[3] - m[1] * m[2];
    (d.abs() > 1e-9).then(|| [m[3] / d, -m[1] / d, -m[2] / d, m[0] / d, (m[2] * m[5] - m[3] * m[4]) / d, (m[1] * m[4] - m[0] * m[5]) / d])
}
pub(crate) fn num(v: f32) -> String {
    let s = format!("{v:.5}");
    let s = s.trim_end_matches('0').trim_end_matches('.');
    if s == "-0" || s.is_empty() { "0".into() } else { s.into() }
}
pub(crate) fn floats(s: &[u8], op: &Op) -> Vec<f32> {
    op.args.iter().filter_map(|a| std::str::from_utf8(&s[a.clone()]).ok()?.parse().ok()).collect()
}

pub(crate) fn dict<'a>(d: &'a Document, o: &'a Object) -> Option<&'a Dictionary> {
    d.dereference(o).ok()?.1.as_dict().ok()
}
/// The page's resources, which it may share with the pages around it.
pub(crate) fn resources(d: &Document, page: ObjectId) -> Dictionary {
    let mut at = d.get_dictionary(page).ok();
    for _ in 0..64 {
        let Some(p) = at else { break };
        if let Ok(r) = p.get(b"Resources") {
            return dict(d, r).cloned().unwrap_or_default();
        }
        at = p.get(b"Parent").ok().and_then(|p| dict(d, p));
    }
    Dictionary::new()
}
pub(crate) fn sub(d: &Document, r: &Dictionary, key: &[u8]) -> Dictionary {
    r.get(key).ok().and_then(|x| dict(d, x)).cloned().unwrap_or_default()
}
pub(crate) fn page_bytes(d: &Document, page: ObjectId) -> Vec<u8> {
    let Ok(c) = d.get_dictionary(page).and_then(|p| p.get(b"Contents")) else { return vec![] };
    let parts = match d.dereference(c) {
        Ok((_, Object::Array(a))) => a.clone(),
        _ => vec![c.clone()],
    };
    let mut out = vec![];
    for p in parts {
        if let Ok((_, Object::Stream(s))) = d.dereference(&p) {
            out.extend(s.get_plain_content().unwrap_or_default());
            out.push(b'\n');
        }
    }
    out
}

/// The distance in front of the first letter that an operator shows, and whether it shows any.
pub(crate) fn leading(s: &[u8], op: &Op) -> (f32, bool) {
    let mut sum = 0.0;
    for part in op.args.last().map(|a| parts(&s[a.clone()])).unwrap_or_default() {
        match part {
            Part::Number(n) => sum += n,
            Part::Text(t) if t.is_empty() => {}
            Part::Text(_) => return (sum, true),
        }
    }
    (sum, false)
}
/// Does this mark carry hidden text for what is inside?
pub(crate) fn hides_text(d: &Document, props: &Dictionary, s: &[u8], op: &Op) -> bool {
    op.args.last().is_some_and(|a| {
        let t = &s[a.clone()];
        let has = |k: &[u8]| if t[0] == b'/' { props.get(&t[1..]).ok().and_then(|p| dict(d, p)).is_some_and(|p| p.has(k)) } else { t.windows(k.len()).any(|w| w == k) };
        has(b"ActualText") || has(b"Alt")
    })
}
/// The number of a marked piece of content.
pub(crate) fn mark_number(d: &Document, props: &Dictionary, s: &[u8], op: &Op) -> Option<i64> {
    let t = &s[op.args.last()?.clone()];
    if t[0] == b'/' {
        return dict(d, props.get(&t[1..]).ok()?)?.get(b"MCID").ok()?.as_i64().ok();
    }
    let at = t.windows(5).position(|w| w == b"/MCID")? + 5;
    let n: String = t[at..].iter().map(|c| *c as char).skip_while(|c| c.is_whitespace()).take_while(char::is_ascii_digit).collect();
    n.parse().ok()
}
/// A copy of a form with new content. The original may be in use elsewhere.
pub(crate) fn copy_form(d: &mut Document, form: &Stream, data: Vec<u8>, res: Dictionary) -> ObjectId {
    let mut f = Stream::new(form.dict.clone(), data);
    f.dict.remove(b"Filter");
    f.dict.remove(b"DecodeParms");
    // What a program noted about the old content does not fit any more.
    f.dict.remove(b"PieceInfo");
    f.dict.set("Resources", res);
    let _ = f.compress();
    d.add_object(f)
}

struct Patch<'a> {
    d: Document,
    acts: &'a HashMap<Addr, Act>,
    done: usize,
    names: usize,
}

impl Patch<'_> {
    fn name(&mut self, x: &Dictionary, stem: &str) -> String {
        loop {
            self.names += 1;
            let n = format!("{stem}{}", self.names);
            if !x.has(n.as_bytes()) {
                return n;
            }
        }
    }

    /// Applies the changes to one content stream. Also returns the place for new content and the matrix there.
    fn stream(&mut self, s: &[u8], res: &mut Dictionary, path: &[usize]) -> Result<(Vec<u8>, usize, Mat)> {
        let ops = scan(s);
        let mut x = sub(&self.d, res, b"XObject");
        let fonts = sub(&self.d, res, b"Font");
        let props = sub(&self.d, res, b"Properties");
        let mut labels: Vec<Option<Range<usize>>> = vec![];
        let mut out: Vec<u8> = Vec::with_capacity(s.len() + 64);
        let (mut copied, mut texts, mut forms) = (0, 0, 0);
        let one: Mat = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
        let (mut ctm, mut rise, mut font) = (one, 0.0f32, true);
        // The size of the text and how wide it is drawn.
        let mut size = (0.0f32, 1.0f32);
        let mut stack = vec![];
        let mut in_text = false;
        let mut place: Option<(usize, Mat)> = None;
        let mut wanted = false;
        for (i, op) in ops.iter().enumerate() {
            match op.name.as_slice() {
                b"q" => stack.push((ctm, rise, font, size)),
                b"Q" => (ctm, rise, font, size) = stack.pop().unwrap_or((ctm, rise, font, size)),
                b"cm" => {
                    if let Ok(m) = Mat::try_from(floats(s, op).as_slice()) {
                        ctm = mul(m, ctm);
                    }
                }
                // Hidden text for what is inside. It has to go if any of that goes.
                b"BMC" => labels.push(None),
                b"BDC" => {
                    let hidden = hides_text(&self.d, &props, s, op);
                    out.extend(&s[copied..op.all.start]);
                    copied = op.all.start;
                    labels.push(hidden.then(|| {
                        out.extend(&s[op.all.clone()]);
                        copied = op.all.end;
                        out.len() - op.all.len()..out.len()
                    }));
                }
                b"EMC" => {
                    labels.pop();
                }
                b"BT" => in_text = true,
                b"ET" => in_text = false,
                b"Ts" => rise = floats(s, op).first().copied().unwrap_or(0.0),
                b"Tf" => {
                    font = op.args.first().is_some_and(|a| fonts.has(&s[a.start + 1..a.end]));
                    size.0 = floats(s, op).last().copied().unwrap_or(0.0);
                }
                b"Tz" => size.1 = floats(s, op).first().map_or(1.0, |v| v / 100.0),
                b"Do" => {
                    let Some(a) = op.args.last() else { continue };
                    let target = x.get(&s[a.start + 1..a.end]).ok().cloned();
                    let Some(Object::Stream(form)) = target.and_then(|t| self.d.dereference(&t).ok().map(|t| t.1.clone())) else { continue };
                    if form.dict.get(b"Subtype").ok().and_then(|n| n.as_name().ok()) != Some(b"Form") {
                        continue;
                    }
                    let mut inner = path.to_vec();
                    inner.push(forms);
                    forms += 1;
                    if !self.acts.keys().any(|k| k.0.starts_with(&inner)) {
                        continue;
                    }
                    // The form may be in use elsewhere, so this place gets its own copy.
                    let mut r = form.dict.get(b"Resources").ok().and_then(|r| dict(&self.d, r)).cloned().unwrap_or_else(|| res.clone());
                    let (data, _, _) = self.stream(&form.get_plain_content().unwrap_or_default(), &mut r, &inner)?;
                    let id = copy_form(&mut self.d, &form, data, r);
                    let n = self.name(&x, "PkForm");
                    x.set(n.clone(), id);
                    out.extend(&s[copied..op.all.start]);
                    out.extend(format!("/{n} Do").bytes());
                    copied = op.all.end;
                    wanted = true;
                }
                b"Tj" | b"TJ" | b"'" | b"\"" => {
                    let Some(a) = op.args.last() else { continue };
                    let t = &s[a.clone()];
                    let some = leading(s, op).1;
                    if !some || !font {
                        continue;
                    }
                    let act = self.acts.get(&(path.to_vec(), texts)).copied();
                    texts += 1;
                    let Some(act) = act else { continue };
                    self.done += 1;
                    wanted = true;
                    out.extend(&s[copied..op.all.start]);
                    copied = op.all.end;
                    if matches!(act, Act::Cut(_)) {
                        // Overwritten with the same length, so that other places in `out` stay valid.
                        for r in labels.iter_mut().filter_map(Option::take) {
                            let n = r.len();
                            out[r].copy_from_slice(format!("{:<n$}", "/Span BMC").as_bytes());
                        }
                    }
                    if op.name == b"\"" && op.args.len() == 3 {
                        let v = |k: usize| String::from_utf8_lossy(&s[op.args[k].clone()]).into_owned();
                        out.extend(format!("{} Tw {} Tc ", v(0), v(1)).bytes());
                    }
                    if matches!(op.name.as_slice(), b"'" | b"\"") {
                        out.extend(b"T* ");
                    }
                    match act {
                        Act::Cut(adv) => {
                            // Only matters if the next text starts where this one ended. `adv` is measured from
                            // letter to letter, so the distances written in front of both have to be left out.
                            let mut gap = adv - leading(s, op).0;
                            let mut now = size;
                            for o in &ops[i + 1..] {
                                match o.name.as_slice() {
                                    b"Tf" => now.0 = floats(s, o).last().copied().unwrap_or(0.0),
                                    b"Tz" => now.1 = floats(s, o).first().map_or(1.0, |v| v / 100.0),
                                    b"Tj" | b"TJ" => {
                                        let (lead, text) = leading(s, o);
                                        let k = now.0 * now.1 / (size.0 * size.1);
                                        gap += if k.is_finite() { lead * k } else { 0.0 };
                                        if text {
                                            out.extend(format!("[{}] TJ", num(-gap)).bytes());
                                            break;
                                        }
                                    }
                                    b"'" | b"\"" | b"Td" | b"TD" | b"Tm" | b"T*" | b"ET" => break,
                                    _ => {}
                                }
                            }
                        }
                        Act::Shift(along, across) => {
                            out.extend(format!("{} Ts [{}] TJ ", num(rise + across), num(-along)).bytes());
                            out.extend(t);
                            out.extend(if op.name == b"TJ" { &b" TJ"[..] } else { &b" Tj"[..] });
                            out.extend(format!(" [{}] TJ {} Ts", num(along), num(rise)).bytes());
                        }
                    }
                }
                _ => {}
            }
            // New content goes right after the old, but out of any clip that was made for the old.
            if wanted && place.is_none() && stack.is_empty() && !in_text {
                out.extend(&s[copied..op.all.end]);
                copied = op.all.end;
                place = Some((out.len(), ctm));
            }
        }
        out.extend(&s[copied..]);
        if !x.is_empty() {
            res.set("XObject", x);
        }
        let (at, m) = place.unwrap_or_else(|| {
            out.extend(std::iter::repeat_n(&b"\nQ"[..], stack.len()).flatten());
            (out.len(), stack.first().map_or(ctm, |s| s.0))
        });
        Ok((out, at, m))
    }
}

/// Applies `acts` to a page. With `overlay`, the last page of the file is taken out and drawn over this one.
pub(crate) fn operate(pdf: &[u8], page: usize, acts: &HashMap<Addr, Act>, overlay: bool) -> Result<Vec<u8>> {
    let d = Document::load_mem(pdf).context("This document has a structure that cannot be edited.")?;
    let pages = d.get_pages();
    let id = *pages.get(&(page as u32 + 1)).ok_or_else(|| anyhow!("Page {} was not found.", page + 1))?;
    let spare = overlay.then(|| pages.values().next_back().copied()).flatten();
    let mut p = Patch { d, acts, done: 0, names: 0 };
    let mut res = resources(&p.d, id);
    let old = page_bytes(&p.d, id);
    let (mut data, at, ctm) = if acts.is_empty() {
        let s = crate::graphics::enclose(old);
        let n = s.len();
        (s, n, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0])
    } else {
        p.stream(&old, &mut res, &[])?
    };
    if p.done != acts.len() {
        bail!("This text could not be found in the page's own data, so nothing was changed.");
    }
    if let Some(sp) = spare {
        // Text settings of the page would carry over into the form.
        let mut content = b"0 Tc 0 Tw 100 Tz 0 Ts 0 Tr\n".to_vec();
        content.extend(tell_inside(page_bytes(&p.d, sp)));
        let big: Vec<Object> = [-20000, -20000, 20000, 20000].map(Object::Integer).to_vec();
        let mut f = Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => big, "Resources" => resources(&p.d, sp) }, content);
        let _ = f.compress();
        let f = p.d.add_object(f);
        remove_page(&mut p.d, sp)?;
        let mut x = sub(&p.d, &res, b"XObject");
        let n = p.name(&x, "PkText");
        x.set(n.clone(), f);
        res.set("XObject", x);
        let inv = invert(ctm).ok_or_else(|| anyhow!("This page uses a scale that cannot be edited."))?;
        let m = inv.map(num).join(" ");
        data.splice(at..at, format!("\nq {m} cm /{n} Do Q\n").into_bytes());
    }
    let mut s = Stream::new(Dictionary::new(), data);
    let _ = s.compress();
    let c = p.d.add_object(s);
    let pg = p.d.get_object_mut(id)?.as_dict_mut()?;
    pg.set("Contents", c);
    pg.set("Resources", res);
    let mut out = Vec::with_capacity(pdf.len() + 4096);
    p.d.save_to(&mut out).context("The edited page could not be written.")?;
    Ok(out)
}

/// PDFium writes the marks that tell the text of glyphs around the whole piece, where the font is already forgotten at
/// their end. Poppler then finds text without height, and takes it for a line of its own. So they move next to the text.
pub(crate) fn tell_inside(s: Vec<u8>) -> Vec<u8> {
    let ops = scan(&s);
    let (mut out, mut copied) = (Vec::with_capacity(s.len()), 0);
    for (i, op) in ops.iter().enumerate() {
        let told = op.name == b"BDC" && s[op.all.clone()].windows(11).any(|w| w == b"/ActualText") && s[op.all.clone()].trim_ascii_start().starts_with(b"/Span");
        let after = &ops[i + 1..];
        // Only where nothing but a single piece of text stands between the marks.
        let Some(end) = after.iter().position(|o| matches!(o.name.as_slice(), b"EMC" | b"BDC" | b"BMC")).filter(|&n| told && after[n].name == b"EMC") else { continue };
        let find = |name: &[u8]| {
            let mut all = after[..end].iter().filter(|o| o.name == name);
            all.next().filter(|_| all.next().is_none())
        };
        let (Some(begin), Some(close)) = (find(b"BT"), find(b"ET")) else { continue };
        if begin.all.end > close.all.start || op.all.start < copied {
            continue;
        }
        out.extend(&s[copied..op.all.start]);
        out.extend(&s[op.all.end..begin.all.end]);
        out.push(b' ');
        out.extend(&s[op.all.clone()]);
        out.extend(&s[begin.all.end..close.all.start]);
        out.extend(b" EMC ");
        out.extend(&s[close.all.start..after[end].all.start]);
        copied = after[end].all.end;
    }
    out.extend(&s[copied..]);
    out
}

fn remove_page(d: &mut Document, id: ObjectId) -> Result<()> {
    let mut child = id;
    let mut parent = d.get_dictionary(id)?.get(b"Parent")?.as_reference()?;
    let kids = d.get_object_mut(parent)?.as_dict_mut()?;
    let list: Vec<Object> = match kids.get(b"Kids")? {
        Object::Array(a) => a.clone(),
        o => {
            let r = o.as_reference()?;
            d.get_object(r)?.as_array()?.clone()
        }
    };
    let list: Vec<Object> = list.into_iter().filter(|k| k.as_reference().ok() != Some(child)).collect();
    d.get_object_mut(parent)?.as_dict_mut()?.set("Kids", list);
    loop {
        let p = d.get_object_mut(parent)?.as_dict_mut()?;
        let n = p.get(b"Count")?.as_i64()?;
        p.set("Count", n - 1);
        child = parent;
        match d.get_dictionary(child)?.get(b"Parent").and_then(|p| p.as_reference()) {
            Ok(p) => parent = p,
            Err(_) => break,
        }
    }
    d.objects.remove(&id);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scans_every_kind_of_token() {
        let s = b"q 1 0 0 1 5 6 cm /A <</B [1 (x\\)y(z))] /C <</D 1>>>> BDC [(a) -20 <0041>] TJ % note Tj\nBI /W 1 /H 1 ID xEIx EI Q (it's)' 1 2 (b)\"".to_vec();
        let ops = scan(&s);
        let names: Vec<_> = ops.iter().map(|o| String::from_utf8_lossy(&o.name).into_owned()).collect();
        assert_eq!(names, ["q", "cm", "BDC", "TJ", "BI", "ID", "Q", "'", "\""]);
        assert_eq!(floats(&s, &ops[1]), [1.0, 0.0, 0.0, 1.0, 5.0, 6.0]);
        assert_eq!(ops[8].args.len(), 3);
    }

    #[test]
    fn inverse_undoes_a_matrix() {
        let m = [0.5, 0.2, -0.3, 2.0, 10.0, -7.0];
        let i = mul(m, invert(m).unwrap());
        for (a, b) in i.iter().zip([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]) {
            assert!((a - b).abs() < 1e-4);
        }
    }

    #[test]
    fn numbers_are_short() {
        assert_eq!([num(1.0), num(-0.0000001), num(0.25), num(-3.5)], ["1", "0", "0.25", "-3.5"]);
    }
}

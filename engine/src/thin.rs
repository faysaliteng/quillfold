//! Fonts that lie in the file as a whole are thinned to the letters that the document shows.
//!
//! The shapes of the other letters are emptied and nothing is given a new number, so every place that names a letter stays
//! right. Only fonts are touched of which everything is known: TrueType fonts whose text can be read completely, and
//! none that a form may need for typing. `shrink` draws every page before and after, and takes back what looks different.
use crate::file::*;
use crate::surgery::{page_bytes, resources, scan, sub};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use std::collections::{BTreeSet, HashMap, HashSet};

/// What was changed, to put it back.
pub(crate) struct Thinned {
    old: Vec<(ObjectId, Object)>,
    /// The fonts as the pages name them.
    fonts: HashSet<ObjectId>,
}
impl Thinned {
    pub fn put_back(self, f: &mut Document) {
        for (id, o) in self.old {
            f.objects.insert(id, o);
        }
    }
}

/// The codes that are shown with each font, on every page and in everything that a page can draw.
#[derive(Default)]
struct Used {
    codes: HashMap<ObjectId, BTreeSet<u8>>,
    pairs: HashMap<ObjectId, BTreeSet<u16>>,
    seen: HashSet<(ObjectId, Option<ObjectId>)>,
    /// Something could not be read, so nothing is certain.
    lost: bool,
    depth: usize,
}
impl Used {
    fn page(&mut self, d: &Document, page: ObjectId) {
        self.content(d, &page_bytes(d, page), &resources(d, page), Some(page));
        let Ok(p) = d.get_dictionary(page) else { return };
        for a in list(d, p, "Annots") {
            let Some(ap) = d.dereference(&a).ok().and_then(|a| dict(d, a.1.as_dict().ok()?, "AP")) else { continue };
            for (_, o) in ap.iter() {
                match d.dereference(o) {
                    Ok((_, Object::Dictionary(states))) => states.iter().for_each(|(_, o)| self.stream(d, o, &Dictionary::new(), None)),
                    _ => self.stream(d, o, &Dictionary::new(), None),
                }
            }
        }
    }
    /// A form or a pattern. Without resources of its own it uses those of the place where it stands.
    fn stream(&mut self, d: &Document, o: &Object, outer: &Dictionary, place: Option<ObjectId>) {
        let Ok((id, Object::Stream(s))) = d.dereference(o) else { return };
        if crate::walk::is_image(s) {
            return;
        }
        let own = dict(d, &s.dict, "Resources").cloned();
        if id.is_some_and(|id| !self.seen.insert((id, if own.is_some() { None } else { place }))) {
            return;
        }
        if self.depth > 30 || self.seen.len() > 200_000 {
            self.lost = true;
            return;
        }
        self.depth += 1;
        match s.get_plain_content() {
            Ok(c) => self.content(d, &c, own.as_ref().unwrap_or(outer), if own.is_some() { id } else { place }),
            Err(_) => self.lost = true,
        }
        self.depth -= 1;
    }
    fn content(&mut self, d: &Document, s: &[u8], res: &Dictionary, place: Option<ObjectId>) {
        // Everything that could be drawn from here counts, whether it is drawn or not.
        for k in [&b"XObject"[..], b"Pattern"] {
            for (_, o) in sub(d, res, k).iter() {
                self.stream(d, o, res, place);
            }
        }
        for (_, o) in sub(d, res, b"ExtGState").iter() {
            let Some(g) = d.dereference(o).ok().and_then(|o| o.1.as_dict().ok()) else { continue };
            // A second way to choose a font. Hardly anybody uses it.
            self.lost |= g.has(b"Font");
            if let Some(m) = dict(d, g, "SMask").and_then(|m| m.get(b"G").ok()) {
                self.stream(d, m, res, place);
            }
        }
        let fonts = sub(d, res, b"Font");
        for (_, o) in fonts.iter() {
            let Some((id, x)) = d.dereference(o).ok().and_then(|(id, o)| Some((id, o.as_dict().ok()?))) else { continue };
            if name(d, x, "Subtype") == "Type3" && id.is_none_or(|id| self.seen.insert((id, None))) {
                // Letters that are drawings, which may show other letters.
                if self.depth > 30 {
                    self.lost = true;
                    continue;
                }
                let own = dict(d, x, "Resources").cloned();
                self.depth += 1;
                for (_, g) in dict(d, x, "CharProcs").into_iter().flat_map(|c| c.iter()) {
                    if let Ok((_, Object::Stream(g))) = d.dereference(g) {
                        match g.get_plain_content() {
                            Ok(c) => self.content(d, &c, own.as_ref().unwrap_or(res), id),
                            Err(_) => self.lost = true,
                        }
                    }
                }
                self.depth -= 1;
            }
        }
        // The font of a form that begins without one is not known here, and stays `None`.
        let (mut now, mut stack): (Option<ObjectId>, Vec<Option<ObjectId>>) = (None, vec![]);
        for op in scan(s) {
            match op.name.as_slice() {
                b"q" => stack.push(now),
                b"Q" => now = stack.pop().unwrap_or(now),
                b"Tf" => {
                    let n = op.args.first().map(|a| plain_name(&s[a.clone()]));
                    now = n.and_then(|n| fonts.get(&n).ok()?.as_reference().ok());
                }
                b"Tj" | b"TJ" | b"'" | b"\"" => {
                    let Some(a) = op.args.last() else { continue };
                    let text = strings(&s[a.clone()]);
                    if text.iter().all(|t| t.is_empty()) {
                        continue;
                    }
                    let Some(id) = now else {
                        self.lost = true;
                        continue;
                    };
                    let composite = d.get_dictionary(id).is_ok_and(|x| name(d, x, "Subtype") == "Type0");
                    for t in text {
                        if composite {
                            self.lost |= t.len() % 2 == 1;
                            self.pairs.entry(id).or_default().extend(t.chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])));
                        } else {
                            self.codes.entry(id).or_default().extend(t);
                        }
                    }
                }
                _ => {}
            }
        }
    }
}
/// `/F1`, where `#20` stands for a blank.
fn plain_name(t: &[u8]) -> Vec<u8> {
    let (t, mut out, mut i) = (t.strip_prefix(b"/").unwrap_or(t), vec![], 0);
    while i < t.len() {
        let hex = t.get(i + 1..i + 3).filter(|_| t[i] == b'#').and_then(|h| u8::from_str_radix(std::str::from_utf8(h).ok()?, 16).ok());
        out.push(hex.unwrap_or(t[i]));
        i += if hex.is_some() { 3 } else { 1 };
    }
    out
}
/// The strings in a piece of a page: `(text)`, `<74657874>`, or a list with numbers between them.
fn strings(s: &[u8]) -> Vec<Vec<u8>> {
    let (mut out, mut i) = (vec![], 0);
    while i < s.len() {
        match s[i] {
            b'(' => {
                let (mut t, mut depth) = (vec![], 1);
                i += 1;
                while i < s.len() {
                    match s[i] {
                        b'\\' => {
                            i += 1;
                            match s.get(i) {
                                Some(b'n') => t.push(b'\n'),
                                Some(b'r') => t.push(b'\r'),
                                Some(b't') => t.push(b'\t'),
                                Some(b'b') => t.push(8),
                                Some(b'f') => t.push(12),
                                // The line goes on.
                                Some(b'\r') => i += (s.get(i + 1) == Some(&b'\n')) as usize,
                                Some(b'\n') => {}
                                Some(b'0'..=b'7') => {
                                    let n = s[i..].iter().take(3).take_while(|c| (b'0'..=b'7').contains(c)).count();
                                    t.push(s[i..i + n].iter().fold(0u32, |v, c| v * 8 + (c - b'0') as u32) as u8);
                                    i += n - 1;
                                }
                                Some(c) => t.push(*c),
                                None => {}
                            }
                        }
                        b'\r' => {
                            t.push(b'\n');
                            i += (s.get(i + 1) == Some(&b'\n')) as usize;
                        }
                        c => {
                            depth += (c == b'(') as i32 - (c == b')') as i32;
                            if depth == 0 {
                                break;
                            }
                            t.push(c);
                        }
                    }
                    i += 1;
                }
                out.push(t);
            }
            b'<' => {
                let end = s[i..].iter().position(|c| *c == b'>').map_or(s.len(), |n| i + n);
                let mut hex: Vec<u8> = s[i + 1..end.max(i + 1)].iter().filter_map(|c| (*c as char).to_digit(16)).map(|d| d as u8).collect();
                if hex.len() % 2 == 1 {
                    hex.push(0);
                }
                out.push(hex.chunks(2).map(|p| p[0] * 16 + p[1]).collect());
                i = end;
            }
            _ => {}
        }
        i += 1;
    }
    out
}

/// The upper half of the old Mac letters, which one kind of table in fonts counts by.
const MAC: &str = "ÄÅÇÉÑÖÜáàâäãåçéèêëíìîïñóòôöõúùûü†°¢£§•¶ß®©™´¨≠ÆØ∞±≤≥¥µ∂∑∏π∫ªºΩæø¿¡¬√ƒ≈∆«»…\u{a0}ÀÃÕŒœ–—“”‘’÷◊ÿŸ⁄€‹›ﬁﬂ‡·‚„‰ÂÊÁËÈÍÎÏÌÓÔ\u{f8ff}ÒÚÛÙıˆ˜¯˘˙˚¸˝˛ˇ";

/// The shapes that these codes may lead to, by every way in which a viewer may look them up. None if one leads nowhere.
fn simple_shapes(d: &Document, font: &Dictionary, face: &ttf_parser::Face, codes: &BTreeSet<u8>) -> Option<BTreeSet<u16>> {
    let mut plain = dictionary! { "Type" => "Font", "Subtype" => "TrueType" };
    let mut differences = HashMap::new();
    let enc = get(d, font, "Encoding").cloned();
    if let Some(e) = &enc {
        plain.set("Encoding", e.clone());
        let mut at = 0i64;
        for o in e.as_dict().map(|e| list(d, e, "Differences")).unwrap_or_default() {
            match d.dereference(&o).ok()?.1 {
                Object::Name(n) => {
                    differences.insert(u8::try_from(at).ok()?, String::from_utf8_lossy(n).into_owned());
                    at += 1;
                }
                o => at = o.as_i64().ok()?,
            }
        }
    }
    let enc = plain.get_font_encoding(d).ok()?;
    let maps: Vec<_> = face.tables().cmap.map(|c| c.subtables.into_iter().collect()).unwrap_or_default();
    let mut out = BTreeSet::new();
    for &c in codes {
        let mut found = BTreeSet::new();
        let mut look = |v: u32| found.extend(maps.iter().filter_map(|m| m.glyph_index(v)).map(|g| g.0));
        for v in [0, 0xf000, 0xf100, 0xf200] {
            look(v + c as u32);
        }
        let mut letters = enc.bytes_to_string(&[c]).unwrap_or_default();
        // Many fonts do not hold the names of their letters, so it has to be known what the name means.
        letters.extend(differences.get(&c).and_then(|n| crate::glyphs::text_of(n)));
        for u in letters.chars() {
            look(u as u32);
            if let Some(i) = MAC.chars().position(|m| m == u) {
                look(128 + i as u32);
            }
        }
        if let Some(n) = differences.get(&c) {
            found.extend(face.glyph_index_by_name(n).map(|g| g.0));
        }
        found.remove(&0);
        // A blank that the font does not have does no harm. For everything else it is not known what is shown.
        if found.is_empty() && !matches!(c, 9 | 10 | 13 | 32 | 160) {
            return None;
        }
        out.extend(found);
    }
    Some(out)
}
/// The same for fonts with two bytes for each letter.
fn wide_shapes(d: &Document, font: &Dictionary, pairs: &BTreeSet<u16>) -> Option<BTreeSet<u16>> {
    if !matches!(&*name(d, font, "Encoding"), "Identity-H" | "Identity-V") {
        return None;
    }
    let kids = list(d, font, "DescendantFonts");
    let kid = d.dereference(kids.first()?).ok()?.1.as_dict().ok()?;
    if name(d, kid, "Subtype") != "CIDFontType2" {
        return None;
    }
    match get(d, kid, "CIDToGIDMap") {
        None => Some(pairs.clone()),
        Some(Object::Name(n)) if n == b"Identity" => Some(pairs.clone()),
        Some(Object::Stream(s)) => {
            let map = s.get_plain_content().ok()?;
            Some(pairs.iter().filter_map(|&c| Some(u16::from_be_bytes([*map.get(c as usize * 2)?, *map.get(c as usize * 2 + 1)?]))).collect())
        }
        _ => None,
    }
}

fn u16_at(b: &[u8], i: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(i..i + 2)?.try_into().ok()?))
}
fn u32_at(b: &[u8], i: usize) -> Option<u32> {
    Some(u32::from_be_bytes(b.get(i..i + 4)?.try_into().ok()?))
}
/// What a font needs to be drawn, and to be known by its name. Small pictures of the letters, for old screens, are not used.
const NEEDED: [&[u8; 4]; 16] = [b"OS/2", b"cmap", b"cvt ", b"fpgm", b"gasp", b"glyf", b"head", b"hhea", b"hmtx", b"loca", b"maxp", b"name", b"post", b"prep", b"vhea", b"vmtx"];
/// Tables that change or replace the shapes. Such a font is left alone.
const STRANGE: [&[u8; 4]; 8] = [b"fvar", b"gvar", b"sbix", b"CBDT", b"COLR", b"SVG ", b"CFF ", b"CFF2"];

/// The same font with empty shapes for all letters but these.
fn only(data: &[u8], keep: &BTreeSet<u16>) -> Option<Vec<u8>> {
    if !matches!(data.get(..4)?, [0, 1, 0, 0] | b"true") {
        return None;
    }
    let mut tables: Vec<([u8; 4], &[u8])> = vec![];
    for i in 0..u16_at(data, 4)? as usize {
        let at = 12 + i * 16;
        let tag: [u8; 4] = data.get(at..at + 4)?.try_into().ok()?;
        let (from, len) = (u32_at(data, at + 8)? as usize, u32_at(data, at + 12)? as usize);
        tables.push((tag, data.get(from..from.checked_add(len)?)?));
    }
    if tables.iter().any(|t| STRANGE.contains(&&t.0)) {
        return None;
    }
    let table = |tag: &[u8; 4]| tables.iter().find(|t| t.0 == *tag).map(|t| t.1);
    let (head, loca, glyf) = (table(b"head")?, table(b"loca")?, table(b"glyf")?);
    let n = u16_at(table(b"maxp")?, 4)? as usize;
    let long = u16_at(head, 50)? != 0;
    let at = |i: usize| if long { u32_at(loca, i * 4).map(|v| v as usize) } else { u16_at(loca, i * 2).map(|v| v as usize * 2) };
    let shape = |i: usize| glyf.get(at(i)?..at(i + 1)?);
    let (mut all, mut todo) = (BTreeSet::new(), vec![0u16]);
    todo.extend(keep);
    while let Some(g) = todo.pop() {
        if g as usize >= n || !all.insert(g) {
            continue;
        }
        let s = shape(g as usize)?;
        // A letter that is put together from others needs those too.
        if s.len() >= 10 && s[0] & 0x80 != 0 {
            let mut i = 10;
            loop {
                let flags = u16_at(s, i)?;
                todo.push(u16_at(s, i + 2)?);
                i += 4 + if flags & 1 != 0 { 4 } else { 2 };
                i += if flags & 8 != 0 { 2 } else if flags & 0x40 != 0 { 4 } else if flags & 0x80 != 0 { 8 } else { 0 };
                if flags & 0x20 == 0 {
                    break;
                }
            }
        }
    }
    let (mut shapes, mut places) = (vec![], vec![]);
    for i in 0..=n {
        if long { places.extend((shapes.len() as u32).to_be_bytes()) } else { places.extend(u16::try_from(shapes.len() / 2).ok()?.to_be_bytes()) }
        if i < n && all.contains(&(i as u16)) {
            shapes.extend(shape(i)?);
            shapes.resize(shapes.len().next_multiple_of(4), 0);
        }
    }
    let mut head = head.to_vec();
    head.get_mut(8..12)?.fill(0);
    let mut new: Vec<([u8; 4], Vec<u8>)> = tables.iter().filter(|t| NEEDED.contains(&&t.0)).map(|(tag, t)| (*tag, match tag { b"glyf" => shapes.clone(), b"loca" => places.clone(), b"head" => head.clone(), _ => t.to_vec() })).collect();
    new.sort_by_key(|t| t.0);
    let sum = |b: &[u8]| b.chunks(4).fold(0u32, |s, c| { let mut w = [0; 4]; w[..c.len()].copy_from_slice(c); s.wrapping_add(u32::from_be_bytes(w)) });
    let k = new.len();
    let power = 1u16 << k.ilog2();
    let mut out = data[..4].to_vec();
    for v in [k as u16, power * 16, k.ilog2() as u16, (k as u16 - power) * 16] {
        out.extend(v.to_be_bytes());
    }
    let (mut from, mut body, mut head_at) = (12 + k * 16, vec![], 0);
    for (tag, t) in &new {
        if tag == b"head" {
            head_at = from;
        }
        out.extend(tag);
        for v in [sum(t), from as u32, t.len() as u32] {
            out.extend(v.to_be_bytes());
        }
        body.extend(t);
        body.resize(body.len().next_multiple_of(4), 0);
        from = 12 + k * 16 + body.len();
    }
    out.extend(body);
    let whole = 0xb1b0_afbau32.wrapping_sub(sum(&out));
    out[head_at + 8..head_at + 12].copy_from_slice(&whole.to_be_bytes());
    ttf_parser::Face::parse(&out, 0).ok()?;
    Some(out)
}

/// Whether the name already says that this is a part of a font.
fn part(name: &str) -> bool {
    name.as_bytes().get(6) == Some(&b'+') && name.as_bytes()[..6].iter().all(u8::is_ascii_uppercase)
}

/// Thins what can be thinned.
pub(crate) fn thin(f: &mut Document, pages: &[ObjectId]) -> Vec<Thinned> {
    // Files for archives have further rules for parts of fonts.
    let meta = f.catalog().ok().and_then(|c| get(f, c, "Metadata")?.as_stream().ok()?.get_plain_content().ok()).unwrap_or_default();
    if meta.windows(7).any(|w| w == b"pdfaid:") {
        return vec![];
    }
    let mut used = Used::default();
    for &p in pages {
        used.page(f, p);
        if used.lost {
            return vec![];
        }
    }
    // Forms type with these, and nobody knows what.
    let mut typed: HashSet<ObjectId> = HashSet::new();
    if let Some(r) = f.catalog().ok().and_then(|c| dict(f, dict(f, c, "AcroForm")?, "DR")) {
        typed.extend(sub(f, r, b"Font").iter().filter_map(|(_, o)| o.as_reference().ok()));
    }
    // Every font of the file, by the data that it draws from.
    let mut by_file: HashMap<ObjectId, Vec<(ObjectId, Vec<ObjectId>)>> = HashMap::new();
    for (&id, o) in &f.objects {
        let Ok(x) = o.as_dict() else { continue };
        if name(f, x, "Type") != "Font" || name(f, x, "Subtype").starts_with("CIDFont") {
            continue;
        }
        let kid = list(f, x, "DescendantFonts").first().and_then(|k| k.as_reference().ok());
        let holder = kid.and_then(|k| f.get_dictionary(k).ok()).unwrap_or(x);
        let Some(about) = holder.get(b"FontDescriptor").ok().and_then(|a| a.as_reference().ok()) else { continue };
        let Some(file) = f.get_dictionary(about).ok().and_then(|a| a.get(b"FontFile2").ok()?.as_reference().ok()) else { continue };
        by_file.entry(file).or_default().push((id, [Some(id), kid, Some(about)].into_iter().flatten().collect()));
    }
    let mut files: Vec<_> = by_file.into_iter().collect();
    files.sort_by_key(|x| x.0);
    let mut done = vec![];
    for (file, fonts) in files {
        if let Some(t) = one(f, file, &fonts, &used, &typed) {
            done.push(t);
        }
    }
    done
}
fn one(f: &mut Document, file: ObjectId, fonts: &[(ObjectId, Vec<ObjectId>)], used: &Used, typed: &HashSet<ObjectId>) -> Option<Thinned> {
    let s = f.get_object(file).ok()?.as_stream().ok()?;
    let data = s.get_plain_content().ok()?;
    let face = ttf_parser::Face::parse(&data, 0).ok()?;
    let mut keep = BTreeSet::new();
    for (id, _) in fonts {
        let x = f.get_dictionary(*id).ok()?;
        if typed.contains(id) || part(&name(f, x, "BaseFont")) {
            return None;
        }
        keep.extend(match (used.codes.get(id), used.pairs.get(id)) {
            (Some(c), None) if name(f, x, "Subtype") == "TrueType" => simple_shapes(f, x, &face, c)?,
            (None, Some(p)) => wide_shapes(f, x, p)?,
            // Never shown, or in a way that is not known.
            _ => return None,
        });
    }
    let new = only(&data, &keep)?;
    // Not worth it.
    if new.len() * 10 > data.len() * 9 {
        return None;
    }
    // Six letters in front of the name say that this is a part. They have to differ from one part to the next.
    let mut h = new.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ *b as u64).wrapping_mul(0x100_0000_01b3)) ^ file.0 as u64;
    let tag: String = (0..6).map(|_| { let c = (b'A' + (h % 26) as u8) as char; h /= 26; c }).collect();
    let mut old = vec![(file, f.get_object(file).ok()?.clone())];
    let all: BTreeSet<ObjectId> = fonts.iter().flat_map(|x| x.1.iter().copied()).collect();
    for id in all {
        old.push((id, f.get_object(id).ok()?.clone()));
        let x = f.get_dictionary_mut(id).ok()?;
        for k in [&b"BaseFont"[..], b"FontName"] {
            if let Ok(Object::Name(n)) = x.get(k) {
                let n = [tag.as_bytes(), b"+", n].concat();
                x.set(k, Object::Name(n));
            }
        }
    }
    let size = new.len() as i64;
    f.set_object(file, Stream::new(dictionary! { "Length1" => size }, new));
    Some(Thinned { old, fonts: fonts.iter().map(|x| x.0).collect() })
}
/// Takes back the fonts that a page uses. Returns whether there were any.
pub(crate) fn untouch(f: &mut Document, page: ObjectId, done: &mut Vec<Thinned>) -> bool {
    let mut here = HashSet::new();
    crate::walk::each_resources(f, page, &mut Ids::new(), &mut |r| here.extend(sub(f, r, b"Font").iter().filter_map(|(_, o)| o.as_reference().ok())));
    let n = done.len();
    for t in std::mem::take(done) {
        if t.fonts.iter().any(|x| here.contains(x)) { t.put_back(f) } else { done.push(t) }
    }
    done.len() < n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_of_a_page() {
        assert_eq!(strings(br"[(a\(b\)\051) -20 (x(y)z) <41 4> (\101\n\\)]"), [b"a(b))".to_vec(), b"x(y)z".to_vec(), vec![0x41, 0x40], b"A\n\\".to_vec()]);
        assert_eq!(strings(b"(a\\\r\nb)"), [b"ab"]);
        for bad in [&b"(open"[..], b"<", b"(\\", b"<zz>", b"[", b"(\\7"] {
            strings(bad);
        }
        assert_eq!(MAC.chars().count(), 128);
    }
}

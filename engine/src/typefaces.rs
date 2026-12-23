//! Puts fonts into a file that it only names, and puts right how the fonts in it are described.
use crate::archive::uses;
use crate::file::*;
use crate::fonts::{embeddable, Look};
use crate::glyphs::{text_of, Named, Program};
use crate::retune::{retune, Want};
use crate::standard::{code_faults, font_faults, Standard};
use crate::usage::{held, Font, Kind, Shown};
use crate::Engine;
use anyhow::Result;
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use std::collections::{BTreeMap, BTreeSet};

type Codes = BTreeMap<u32, Shown>;

fn packed(f: &mut Document, dict: Dictionary, data: Vec<u8>) -> ObjectId {
    let mut s = Stream::new(dict, data);
    let _ = s.compress();
    f.add_object(s)
}
/// Six letters in front of the name say that this is only a part of a font.
fn tagged(name: &str, seed: u32) -> Object {
    let mut n = name.bytes().fold(seed.wrapping_mul(2_654_435_761), |a, b| a.wrapping_mul(31).wrapping_add(b as u32));
    let tag: String = (0..6).map(|_| { let c = (b'A' + (n % 26) as u8) as char; n /= 26; c }).collect();
    Object::Name(format!("{tag}+{name}").into_bytes())
}
/// The table that says which text each code stands for.
fn text_table(all: &[(u32, String)], wide: bool) -> Vec<u8> {
    let n = if wide { 4 } else { 2 };
    let mut s = String::from("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n");
    s += if wide { "<0000> <FFFF>\n" } else { "<00> <FF>\n" };
    s += "endcodespacerange\n";
    for part in all.chunks(100) {
        s += &format!("{} beginbfchar\n", part.len());
        for (c, t) in part {
            s += &format!("<{c:0n$X}> <{}>\n", t.encode_utf16().map(|u| format!("{u:04X}")).collect::<String>());
        }
        s += "endbfchar\n";
    }
    (s + "endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend\n").into_bytes()
}
/// The codes with names, as a table of its own that needs no other one.
fn names_table(names: &[(u8, String)]) -> Object {
    let mut v: Vec<Object> = vec![];
    let mut next = 256;
    for (c, n) in names {
        if *c as usize != next {
            v.push((*c as i64).into());
        }
        v.push(Object::Name(n.clone().into_bytes()));
        next = *c as usize + 1;
    }
    dictionary! { "Type" => "Encoding", "Differences" => v }.into()
}
fn real(v: f32) -> Object {
    Object::Real((v as f64 * 100.0).round() / 100.0)
}

/// The names of the fonts that every program for PDF files knows, for names that mean the same letters.
fn usual(name: &str, look: &Look) -> Option<(&'static str, bool)> {
    let n: String = name.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect();
    let own = !["arial", "timesnewroman", "couriernew"].iter().any(|k| n.starts_with(k));
    let kind = |all: [&'static str; 4]| all[look.bold as usize + 2 * look.italic as usize];
    let left = |k: &str| {
        let rest = n.strip_prefix(k)?;
        let rest = ["bold", "oblique", "italic", "roman", "regular", "psmt", "ps", "mt"].iter().fold(rest.to_owned(), |r, w| r.replace(w, ""));
        rest.is_empty().then_some(())
    };
    let f = if n == "symbol" || n == "symbolmt" {
        "Symbol"
    } else if n == "zapfdingbats" {
        "ZapfDingbats"
    } else if left("helvetica").or(left("arial")).is_some() {
        kind(["Helvetica", "Helvetica-Bold", "Helvetica-Oblique", "Helvetica-BoldOblique"])
    } else if left("timesnewroman").or(left("times")).is_some() {
        kind(["Times-Roman", "Times-Bold", "Times-Italic", "Times-BoldItalic"])
    } else if left("couriernew").or(left("courier")).is_some() {
        kind(["Courier", "Courier-Bold", "Courier-Oblique", "Courier-BoldOblique"])
    } else {
        return None;
    };
    Some((f, own))
}

/// Embeds every font that the pages draw with and that is missing. Returns whether there was one that could be
/// embedded, and the names of the others.
pub(crate) fn embed_missing(e: &Engine, f: &mut Document, pages: &[ObjectId]) -> Result<(bool, Vec<String>)> {
    let (uses, fonts) = uses(f, pages);
    let (mut some, mut left) = (false, BTreeSet::new());
    for (id, codes) in &uses {
        let t = &fonts[id];
        if t.kind == Kind::Type3 || t.inside || !codes.values().any(|u| u.drawn) {
            continue;
        }
        if embed(e, f, *id, t, codes)? {
            some = true;
        } else {
            left.insert(t.name.clone());
        }
    }
    Ok((some, left.into_iter().collect()))
}

fn embed(e: &Engine, f: &mut Document, id: ObjectId, t: &Font, codes: &Codes) -> Result<bool> {
    let x = f.get_dictionary(id)?.clone();
    let about = dict(f, &x, "FontDescriptor").cloned().unwrap_or_default();
    let flags = get(f, &about, "Flags").and_then(|v| v.as_i64().ok()).unwrap_or(0);
    let look = Look::parse(&t.name, flags as i32);
    let drawn: Vec<u32> = codes.iter().filter(|c| c.1.drawn).map(|c| *c.0).collect();
    let known = usual(&t.name, &look);
    // The letters of these two are signs with an order of their own.
    let signs = !t.wide() && !t.encoded && known.is_some_and(|k| matches!(k.0, "Symbol" | "ZapfDingbats"));
    let own = |f: &mut Document| -> Result<bool> {
        let Some((name, _)) = known.filter(|_| !t.wide()) else { return Ok(false) };
        let Some(data) = e.usual_font(name) else { return Ok(false) };
        match Program::read(&data) {
            Some(Program::Named(p)) => built_in(f, id, &x, t, name, data, &p, &drawn, &about),
            // Where the system has a font of this kind, that one is taken instead of the one inside PDFium.
            Some(Program::TrueType(_)) if embeddable(&data, 0) => {
                let part = cut(t, signs, x.has(b"Widths"), codes, &data, 0);
                part.map_or(Ok(false), |p| put(f, id, &x, t, p, &about))
            }
            _ => Ok(false),
        }
    };
    let system = |f: &mut Document| -> Result<bool> {
        for face in e.fonts.same(&t.name, &look) {
            let part = e.fonts.with(face, |d, i| cut(t, signs, t.wide() || x.has(b"Widths"), codes, d, i)).flatten();
            if part.map_or(Ok(false), |p| put(f, id, &x, t, p, &about))? {
                return Ok(true);
            }
        }
        Ok(false)
    };
    // Real names of these fonts mean the ones that this program draws them with. The others are looked for first.
    if known.is_some_and(|k| k.1) { Ok(own(f)? || system(f)?) } else { Ok(system(f)? || own(f)?) }
}

#[allow(clippy::too_many_arguments)]
fn built_in(f: &mut Document, id: ObjectId, x: &Dictionary, t: &Font, name: &str, data: Vec<u8>, p: &Named, drawn: &[u32], about: &Dictionary) -> Result<bool> {
    let signs = crate::glyphs::signs(name);
    let names: Vec<(u8, String)> = (0..=255u8)
        .filter_map(|c| {
            let held = |n: &String| p.names.contains_key(n);
            let n = t.names[c as usize].clone().filter(held).or_else(|| signs?[c as usize].map(str::to_owned).filter(held))?;
            Some((c, n))
        })
        .collect();
    let width = |c: u32| names.iter().find(|n| n.0 as u32 == c).and_then(|n| p.widths[p.names[&n.1] as usize]);
    let given = x.has(b"Widths");
    for &c in drawn {
        let Some(w) = width(c) else { return Ok(false) };
        if given && (t.width(c) - w).abs() > 1.0 {
            return Ok(false);
        }
    }
    let widths: Vec<Object> = (0..256u32)
        .map(|c| {
            let own = width(c).unwrap_or(0.0);
            real(if given && (t.width(c) - own).abs() <= 1.0 { t.width(c) } else if given { own } else { own.round() })
        })
        .collect();
    let file = packed(f, dictionary! { "Subtype" => "Type1C" }, data);
    let italic = name.contains("Oblique") || name.contains("Italic");
    let flags = if signs.is_some() { 4 } else { 32 } | name.starts_with("Courier") as i64 | (name.starts_with("Times") as i64) << 1 | (italic as i64) << 6;
    let base = Object::Name(if t.name.is_empty() { name } else { &t.name }.as_bytes().to_vec());
    let bold = name.contains("Bold");
    let mut d = dictionary! {
        "Type" => "FontDescriptor", "FontBBox" => vec![(-200).into(), (-300).into(), 1200.into(), 1000.into()], "ItalicAngle" => if italic { -12 } else { 0 },
        "Ascent" => 720, "Descent" => -210, "CapHeight" => 720, "StemV" => if bold { 140 } else { 88 }
    };
    for k in ["FontBBox", "ItalicAngle", "Ascent", "Descent", "CapHeight", "StemV", "XHeight"] {
        if let Some(v) = get(f, about, k) {
            d.set(k, v.clone());
        }
    }
    d.set("Flags", flags);
    d.set("FontName", base.clone());
    d.set("FontFile3", file);
    let d = f.add_object(d);
    let mut x = x.clone();
    x.set("Type", "Font");
    x.set("Subtype", "Type1");
    x.set("BaseFont", base);
    x.set("FirstChar", 0);
    x.set("LastChar", 255);
    x.set("Widths", widths);
    x.set("Encoding", names_table(&names));
    x.set("FontDescriptor", d);
    f.objects.insert(id, x.into());
    Ok(true)
}

/// The part of a font of this computer that the codes need: each code with its shape, its width and its text.
/// None if a letter is missing there or has another width. Without widths in the file, all programs take whole ones.
fn cut(t: &Font, signs: bool, given: bool, codes: &Codes, d: &[u8], i: u32) -> Option<(Vec<u8>, Vec<(Want, String)>)> {
    let p = ttf_parser::Face::parse(d, i).ok()?;
    let em = p.units_per_em() as f32;
    let tables: Vec<ttf_parser::cmap::Subtable> = p.tables().cmap?.subtables.into_iter().collect();
    let table = |id, kind| tables.iter().find(|s| s.platform_id == id && s.encoding_id == kind);
    let sign = |c: u32| table(ttf_parser::PlatformId::Windows, 0).and_then(|s| s.glyph_index(0xF000 + c)).or_else(|| if signs { table(ttf_parser::PlatformId::Macintosh, 0)?.glyph_index(c) } else { None });
    let mut by: BTreeMap<u16, String> = BTreeMap::new();
    if signs {
        tables.iter().filter(|s| s.is_unicode()).for_each(|s| s.codepoints(|c| {
            if let (Some(g), Some(c)) = (s.glyph_index(c), char::from_u32(c).filter(|c| *c >= ' ' && !('\u{E000}'..='\u{F8FF}').contains(c))) {
                by.entry(g.0).or_insert(c.to_string());
            }
        }));
    }
    let mut wants: Vec<(Want, String)> = vec![];
    let all: Vec<u32> = if t.wide() { codes.keys().copied().collect() } else { (0..256).collect() };
    for c in all {
        let mut text = t.text(c).unwrap_or_default();
        // The name of a letter says what is drawn. What is copied can be something else.
        let named = if t.wide() { None } else { t.names[c as usize].as_deref().and_then(text_of) };
        let letter = named.unwrap_or_else(|| text.clone());
        let mut chars = letter.chars();
        let one = chars.next().filter(|_| chars.next().is_none());
        let g = if (t.symbolic || signs) && !t.wide() { sign(c) } else { None }.or_else(|| p.glyph_index(one?)).filter(|g| g.0 != 0);
        let own = g.and_then(|g| p.glyph_hor_advance(g)).map(|w| w as f32 * 1000.0 / em);
        let used = codes.get(&c).is_some_and(|u| u.drawn);
        match (g, own) {
            (Some(g), Some(w)) if !given || (w - t.width(c)).abs() <= 1.0 => {
                // The names that these codes have in other fonts say nothing about signs.
                if signs || text.is_empty() {
                    text = by.get(&g.0).cloned().unwrap_or_default();
                }
                wants.push((Want { code: if t.wide() { t.cid(c) } else { c }, shape: Some(g.0), width: if given { t.width(c) } else { w.round() } }, text))
            }
            _ if used => return None,
            _ => {}
        }
    }
    let mut map = subsetter::GlyphRemapper::new();
    for (w, _) in &mut wants {
        w.shape = w.shape.map(|g| map.remap(g));
    }
    Some((subsetter::subset(d, i, &map).ok()?, wants))
}
fn put(f: &mut Document, id: ObjectId, x: &Dictionary, t: &Font, (data, wants): (Vec<u8>, Vec<(Want, String)>), about: &Dictionary) -> Result<bool> {
    if wants.is_empty() || t.sealed() {
        return Ok(false);
    }
    let (texts, wants): (Vec<(u32, String)>, Vec<Want>) = wants.into_iter().map(|(w, t)| ((w.code, t), w)).unzip();
    let Some((data, shapes)) = retune(&data, &wants, !t.wide()) else { return Ok(false) };
    let base = tagged(if t.name.is_empty() { "Font" } else { &t.name }, wants.len() as u32);
    let file = packed(f, dictionary! { "Length1" => data.len() as i64 }, data);
    let mut d = dictionary! { "FontBBox" => vec![(-500).into(), (-300).into(), 1500.into(), 1100.into()], "ItalicAngle" => 0, "Ascent" => 900, "Descent" => -210, "CapHeight" => 720, "StemV" => 88 };
    let mut x = x.clone();
    let kid = if t.wide() { list(f, &x, "DescendantFonts").first().and_then(|k| f.dereference(k).ok()?.1.as_dict().ok()).cloned() } else { None };
    let old = kid.as_ref().and_then(|k| dict(f, k, "FontDescriptor")).unwrap_or(about).clone();
    old.iter().filter(|(k, _)| !matches!(k.as_slice(), b"CIDSet" | b"CharSet")).for_each(|(k, v)| d.set(k.clone(), v.clone()));
    let flags = get(f, &old, "Flags").and_then(|v| v.as_i64().ok()).unwrap_or(0);
    d.set("Type", "FontDescriptor");
    d.set("Flags", flags & !32 | 4);
    d.set("FontName", base.clone());
    d.set("FontFile2", file);
    let d = f.add_object(d);
    x.set("Type", "Font");
    x.set("BaseFont", base.clone());
    if let Some(mut k) = kid {
        let mut map = vec![0u8; 2 * (wants.iter().map(|w| w.code).max().unwrap_or(0) as usize + 1)];
        for (w, g) in wants.iter().zip(&shapes) {
            map[2 * w.code as usize..][..2].copy_from_slice(&g.to_be_bytes());
        }
        let map = packed(f, Dictionary::new(), map);
        k.set("Type", "Font");
        k.set("Subtype", "CIDFontType2");
        k.set("BaseFont", base);
        k.set("CIDToGIDMap", map);
        k.set("FontDescriptor", d);
        let k = f.add_object(k);
        x.set("DescendantFonts", vec![k.into()]);
    } else {
        let (lo, hi) = (wants[0].code, wants[wants.len() - 1].code);
        let widths: Vec<Object> = (lo..=hi).map(|c| wants.iter().find(|w| w.code == c).map_or(0.into(), |w| real(w.width))).collect();
        x.set("Subtype", "TrueType");
        x.set("FirstChar", lo as i64);
        x.set("LastChar", hi as i64);
        x.set("Widths", widths);
        x.set("FontDescriptor", d);
        x.remove(b"Encoding");
        if !x.has(b"ToUnicode") {
            let texts: Vec<(u32, String)> = texts.into_iter().filter(|t| !t.1.is_empty()).collect();
            x.set("ToUnicode", packed(f, Dictionary::new(), text_table(&texts, false)));
        }
    }
    f.objects.insert(id, x.into());
    Ok(true)
}

/// Embeds what is missing and puts right what is described wrongly. Returns remarks with their pages.
pub(crate) fn settle(e: &Engine, f: &mut Document, pages: &[ObjectId], level: Standard) -> Result<Vec<(String, Vec<usize>)>> {
    let (all, fonts) = uses(f, pages);
    let mut notes: Vec<(String, Vec<usize>)> = vec![];
    for (id, codes) in &all {
        let t = &fonts[id];
        if t.kind == Kind::Type3 {
            f.get_dictionary_mut(*id)?.set("Type", "Font");
            if level == Standard::A2u {
                texts(f, *id, t, codes)?;
            }
            continue;
        }
        if !t.inside && codes.values().any(|u| u.drawn) && embed(e, f, *id, t, codes)? {
            let on: BTreeSet<usize> = codes.values().flat_map(|u| u.pages.iter().copied()).collect();
            notes.push((format!("The font “{}” is put into the copy.", t.name), on.into_iter().collect()));
        }
        let now = Font::read(f, f.get_dictionary(*id)?);
        repair(f, *id, &now, codes, level)?;
        if level == Standard::A2u {
            let now = Font::read(f, f.get_dictionary(*id)?);
            texts(f, *id, &now, codes)?;
        }
    }
    Ok(notes)
}
/// Says for every code which text it stands for, as far as the font can tell.
fn texts(f: &mut Document, id: ObjectId, t: &Font, codes: &Codes) -> Result<()> {
    let bad = |s: &Option<String>| s.as_ref().is_none_or(|s| s.chars().any(|c| matches!(c, '\0' | '\u{FEFF}' | '\u{FFFE}')));
    if !codes.keys().any(|c| bad(&t.text(*c))) {
        return Ok(());
    }
    let mut by: BTreeMap<u16, String> = BTreeMap::new();
    match &t.program {
        Some(Program::TrueType(d)) => {
            if let Some(c) = ttf_parser::Face::parse(d, 0).ok().and_then(|p| p.tables().cmap) {
                for s in c.subtables.into_iter().filter(|s| s.is_unicode()) {
                    s.codepoints(|c| {
                        if let (Some(g), Some(c)) = (s.glyph_index(c), char::from_u32(c).filter(|c| !matches!(*c as u32, 0..=31 | 0xE000..=0xF8FF))) {
                            by.entry(g.0).or_insert(c.to_string());
                        }
                    });
                }
            }
        }
        Some(Program::Named(n)) => by.extend(n.names.iter().filter_map(|(n, g)| Some((*g, text_of(n)?)))),
        None => {}
    }
    let all: Vec<(u32, String)> = codes.keys().filter_map(|c| Some((*c, Some(t.text(*c)).filter(|t| !bad(t)).flatten().or_else(|| by.get(&t.shape(*c)?).cloned())?))).collect();
    if all.is_empty() || t.sealed() {
        return Ok(());
    }
    let table = packed(f, Dictionary::new(), text_table(&all, t.wide()));
    f.get_dictionary_mut(id)?.set("ToUnicode", table);
    Ok(())
}

/// A name for a font without the letters from U+0080 to U+00FF. The standard allows them, but veraPDF 1.30.4 takes such
/// names for broken: it decodes them a second time (GFPDFont.getBaseFont).
fn plain_letters(name: &str) -> String {
    let mut out = String::new();
    for c in name.chars().filter(|c| *c != '\u{FFFD}') {
        match c {
            'ß' => out += "ss",
            '\u{80}'..='\u{FF}' => out.extend(crate::glyphs::name_of(c).filter(|_| c.is_alphabetic()).and_then(|n| n.chars().next())),
            _ => out.push(c),
        }
    }
    out
}
fn repair(f: &mut Document, id: ObjectId, t: &Font, codes: &Codes, level: Standard) -> Result<()> {
    let mut x = f.get_dictionary(id)?.clone();
    let at = list(f, &x, "DescendantFonts").first().cloned();
    let mut base = match &at {
        Some(k) => f.dereference(k)?.1.as_dict().cloned().unwrap_or_default(),
        None => x.clone(),
    };
    let mut about = dict(f, &base, "FontDescriptor").cloned();
    let wrong = |rule: &str| font_faults(f, &x, t, codes, level).iter().any(|w| w.1 == rule) || codes.iter().any(|(c, u)| code_faults(t, *c, u.drawn, level).iter().any(|w| w.1 == rule));
    let anew = wrong("font codes") || wrong("letter missing") || wrong("letter width") || t.kind == Kind::TrueType && wrong("font");
    // A blank does not need a shape that is there, only one that is empty.
    let empty = |c: u32| t.text(c).is_some_and(|t| t.chars().all(char::is_whitespace));
    let mut title = plain_letters(&name(f, &x, "BaseFont"));
    if title.is_empty() || title.ends_with('+') {
        title += "Font";
    }
    if let (Some(a), Some(p)) = (&mut about, &t.program) {
        a.set("Type", "FontDescriptor");
        let raw = ["FontFile", "FontFile2", "FontFile3"].iter().find_map(|k| crate::usage::stream_data(f, a, k)).unwrap_or_default();
        match p {
            Program::TrueType(data) => {
                let mut data = std::borrow::Cow::Borrowed(data);
                let mut fresh = false;
                if t.kind == Kind::TrueType && anew {
                    let wants: Vec<Want> = (0..256).filter_map(|c| {
                        let used = codes.contains_key(&c);
                        let shape = t.shape(c);
                        (shape.is_some() || used && empty(c)).then(|| Want { code: c, shape, width: if used { t.width(c) } else { shape.and_then(|g| t.own_width(g)).unwrap_or(0.0) } })
                    }).collect();
                    if let Some((d, _)) = if wants.is_empty() { None } else { retune(&data, &wants, true) } {
                        data = std::borrow::Cow::Owned(d);
                        fresh = true;
                        // The codes lead straight to the shapes now, so what they mean is said in the other table.
                        if x.remove(b"Encoding").is_some() || !x.has(b"ToUnicode") {
                            let texts: Vec<(u32, String)> = wants.iter().filter_map(|w| Some((w.code, t.text(w.code)?))).collect();
                            if !texts.is_empty() && t.text.is_none() {
                                x.set("ToUnicode", packed(f, Dictionary::new(), text_table(&texts, false)));
                            }
                        }
                        let flags = get(f, a, "Flags").and_then(|v| v.as_i64().ok()).unwrap_or(0);
                        a.set("Flags", flags & !32 | 4);
                    }
                } else if t.kind == Kind::WideTrueType && !t.sealed() {
                    if wrong("letter missing") || wrong("letter width") {
                        let wants: Vec<Want> = codes.keys().filter(|c| t.shape(**c).is_some() || empty(**c)).map(|c| Want { code: t.cid(*c), shape: t.shape(*c), width: t.width(*c) }).collect();
                        if let Some((d, shapes)) = retune(&data, &wants, false) {
                            let count = ttf_parser::Face::parse(&data, 0).map_or(0, |f| f.number_of_glyphs());
                            let mut map = crate::usage::stream_data(f, &base, "CIDToGIDMap").unwrap_or_else(|| (0..count).flat_map(u16::to_be_bytes).collect());
                            for (w, g) in wants.iter().zip(shapes) {
                                let i = 2 * w.code as usize;
                                if map.len() < i + 2 {
                                    map.resize(i + 2, 0);
                                }
                                map[i..i + 2].copy_from_slice(&g.to_be_bytes());
                            }
                            base.set("CIDToGIDMap", packed(f, Dictionary::new(), map));
                            data = std::borrow::Cow::Owned(d);
                            fresh = true;
                        }
                    }
                    if !base.has(b"CIDToGIDMap") {
                        base.set("CIDToGIDMap", "Identity");
                    }
                }
                if fresh || !a.has(b"FontFile2") {
                    ["FontFile", "FontFile3"].iter().for_each(|k| drop(a.remove(k.as_bytes())));
                    let file = packed(f, dictionary! { "Length1" => data.len() as i64 }, data.into_owned());
                    a.set("FontFile2", file);
                }
            }
            Program::Named(n) => {
                let bare = raw.first() == Some(&1);
                let is_type1 = raw.starts_with(b"%!") || raw.first() == Some(&0x80);
                if !is_type1 {
                    let sort = if !bare && !level.first() { "OpenType" } else if t.wide() { "CIDFontType0C" } else { "Type1C" };
                    let now = get(f, a, "FontFile3").and_then(|s| s.as_stream().ok()).map(|s| name(f, &s.dict, "Subtype"));
                    if now.as_deref() != Some(sort) {
                        ["FontFile", "FontFile2"].iter().for_each(|k| drop(a.remove(k.as_bytes())));
                        let data = if bare || !level.first() { raw } else { ttf_parser::RawFace::parse(&raw, 0).ok().and_then(|r| r.table(ttf_parser::Tag::from_bytes(b"CFF ")).map(<[u8]>::to_vec)).unwrap_or(raw) };
                        let file = packed(f, dictionary! { "Subtype" => sort }, data);
                        a.set("FontFile3", file);
                    }
                }
                if t.kind == Kind::TrueType {
                    // Shapes with names belong to the other kind of font.
                    let names: Vec<(u8, String)> = (0..=255u8).filter_map(|c| Some((c, t.names[c as usize].clone().filter(|k| n.names.contains_key(k))?))).collect();
                    x.set("Subtype", "Type1");
                    x.set("Encoding", names_table(&names));
                }
            }
        }
        for k in ["CIDSet", "CharSet"] {
            a.remove(k.as_bytes());
        }
    }
    if !t.wide() && t.kind != Kind::Type3 && t.program.is_some() {
        let first = get(f, &x, "FirstChar").and_then(|v| v.as_i64().ok());
        let last = get(f, &x, "LastChar").and_then(|v| v.as_i64().ok());
        let n = list(f, &x, "Widths").len() as i64;
        if first.zip(last).is_none_or(|(a, b)| b - a + 1 != n) {
            let given = n > 0;
            let widths: Vec<Object> = (0..256).map(|c| real(if given { t.width(c) } else { t.shape(c).and_then(|g| t.own_width(g)).unwrap_or(0.0) })).collect();
            x.set("FirstChar", 0);
            x.set("LastChar", 255);
            x.set("Widths", widths);
        }
    }
    if let Some(Object::Stream(s)) = get(f, &x, "Encoding").cloned().filter(|_| t.wide()) {
        let mut s = s;
        if let Some(i) = dict(f, &base, "CIDSystemInfo").cloned() {
            s.dict.set("CIDSystemInfo", i);
        }
        s.dict.set("WMode", t.cmap.as_ref().is_some_and(|m| m.upright) as i64);
        let e = f.add_object(s);
        x.set("Encoding", e);
    }
    x.set("Type", "Font");
    x.set("BaseFont", Object::Name(title.clone().into_bytes()));
    if let Some(mut a) = about {
        a.set("FontName", Object::Name(title.clone().into_bytes()));
        if level.first() && title.contains('+') {
            // PDF/A-1 wants a list of what is in a part of a font. It goes by the font as it is now.
            let mut probe = x.clone();
            let d = f.add_object(a.clone());
            if at.is_some() {
                let mut b = base.clone();
                b.set("FontDescriptor", d);
                probe.set("DescendantFonts", vec![b.into()]);
            } else {
                probe.set("FontDescriptor", d);
            }
            let now = Font::read(f, &probe);
            if now.wide() {
                let all = held(&now, codes);
                let mut bits = vec![0u8; all.iter().max().map_or(1, |m| *m as usize / 8 + 1)];
                bits[0] |= 0x80;
                all.iter().for_each(|c| bits[*c as usize / 8] |= 0x80 >> (c % 8));
                a.set("CIDSet", packed(f, Dictionary::new(), bits));
            } else if let Some(Program::Named(n)) = &now.program {
                let mut all: Vec<&String> = n.names.keys().filter(|n| *n != ".notdef").collect();
                all.sort();
                a.set("CharSet", Object::string_literal(all.iter().map(|n| format!("/{n}")).collect::<String>()));
            }
        }
        let a = f.add_object(a);
        if at.is_some() { base.set("FontDescriptor", a) } else { x.set("FontDescriptor", a) }
    }
    if at.is_some() {
        base.set("Type", "Font");
        base.set("BaseFont", Object::Name(title.into_bytes()));
        let b = f.add_object(base);
        x.set("DescendantFonts", vec![b.into()]);
    }
    f.objects.insert(id, x.into());
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn names_of_the_usual_fonts() {
        let of = |n: &str| usual(n, &Look::parse(n, 0));
        assert_eq!(of("Helvetica-BoldOblique"), Some(("Helvetica-BoldOblique", true)));
        assert_eq!(of("Arial,Bold"), Some(("Helvetica-Bold", false)));
        assert_eq!(of("TimesNewRomanPS-ItalicMT"), Some(("Times-Italic", false)));
        assert_eq!(of("Times-Roman"), Some(("Times-Roman", true)));
        assert_eq!(of("ArialNarrow"), None);
        assert_eq!(of("HelveticaNeue-Light"), None);
    }
    #[test]
    fn names_that_every_program_reads() {
        for (n, want) in [("ABCDEF+Grün", "ABCDEF+Grun"), ("Weiß-Bold", "Weiss-Bold"), ("宋体", "宋体"), ("Arial\u{FFFD}", "Arial"), ("ABCDEF+\u{A7}", "ABCDEF+")] {
            assert_eq!(plain_letters(n), want);
        }
    }
    #[test]
    fn the_usual_fonts_can_be_read() {
        let _alone = crate::alone();
        let e = Engine::new(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../vendor").join(crate::LIBRARY)).unwrap();
        for (n, code, shape, width) in [("Helvetica", b'A', "A", 667.0), ("Times-BoldItalic", b'a', "a", 500.0), ("Courier", b'i', "i", 600.0), ("Symbol", b'a', "alpha", 631.0), ("ZapfDingbats", b'4', "a20", 846.0)] {
            let data = e.usual_font(n).unwrap();
            let p = match Program::read(&data) {
                Some(Program::Named(p)) => p,
                // Where the system has such a font, that one comes.
                Some(Program::TrueType(d)) => {
                    let f = ttf_parser::Face::parse(&d, 0).unwrap();
                    assert!(n == "Symbol" || n == "ZapfDingbats" || (f.glyph_hor_advance(f.glyph_index(code as char).unwrap()).unwrap() as f32 * 1000.0 / f.units_per_em() as f32 - width).abs() < 1.5, "{n}");
                    continue;
                }
                None => panic!("{n} cannot be read: {:?}", &data[..8]),
            };
            let g = p.names.get(shape).unwrap_or_else(|| panic!("{n} has no {shape}: {:?}", p.names));
            assert!((p.widths[*g as usize].unwrap() - width).abs() < 1.5, "{n}: {:?}", p.widths[*g as usize]);
            if let Some(t) = crate::glyphs::signs(n) {
                assert_eq!(t[code as usize], Some(shape), "{n}");
            }
        }
    }
}

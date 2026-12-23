//! System fonts: matching a PDF font's name, shaping text and embedding subsets.
use crate::ffi::*;
use crate::webfont::{Outline, Seg};
use crate::P;
use anyhow::{anyhow, bail, Result};
use fontdb::{Database, Style, Weight, ID};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::ffi::CString;
use std::sync::OnceLock;

#[derive(Default)]
pub struct FontStore {
    fallback: RefCell<HashMap<(char, bool, bool), Option<ID>>>,
    /// What `pick` has found. Comparing the names of all fonts takes long, and it is asked for each letter.
    picked: RefCell<HashMap<Look, ID>>,
}

/// What is known about a font from its name and flags.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Default)]
pub struct Look {
    pub family: String,
    pub bold: bool,
    pub italic: bool,
    pub serif: bool,
    pub mono: bool,
}

/// One shaped glyph, in units of the font size.
#[derive(Clone, Debug)]
pub struct Glyph {
    pub gid: u16,
    /// The text that this glyph stands for. Empty for the later glyphs of a cluster.
    pub text: String,
    pub adv: f32,
    pub dx: f32,
    pub dy: f32,
}

/// The font tables' names for scripts whose letters join or move. A font without rules for them draws them wrongly.
pub(crate) fn joining(c: char) -> &'static [&'static [u8; 4]] {
    match c as u32 {
        0x964 | 0x965 => &[],
        0x600..=0x6FF | 0x750..=0x77F | 0x8A0..=0x8FF => &[b"arab"],
        0x700..=0x74F => &[b"syrc"],
        0x900..=0x97F => &[b"dev3", b"dev2", b"deva"],
        0x980..=0x9FF => &[b"bng3", b"bng2", b"beng"],
        0xA00..=0xA7F => &[b"gur3", b"gur2", b"guru"],
        0xA80..=0xAFF => &[b"gjr3", b"gjr2", b"gujr"],
        0xB00..=0xB7F => &[b"ory3", b"ory2", b"orya"],
        0xB80..=0xBFF => &[b"tml3", b"tml2", b"taml"],
        0xC00..=0xC7F => &[b"tel3", b"tel2", b"telu"],
        0xC80..=0xCFF => &[b"knd3", b"knd2", b"knda"],
        0xD00..=0xD7F => &[b"mlm3", b"mlm2", b"mlym"],
        0xD80..=0xDFF => &[b"sinh"],
        0x1000..=0x109F => &[b"mym2", b"mymr"],
        0x1780..=0x17FF => &[b"khmr"],
        _ => &[],
    }
}

fn squash(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

impl Look {
    pub fn parse(name: &str, flags: i32) -> Look {
        let name = match name.split_once('+') {
            Some((tag, rest)) if tag.len() == 6 => rest,
            _ => name,
        };
        let low = name.to_lowercase();
        let has = |keys: &[&str]| keys.iter().any(|k| low.contains(k));
        let flags = flags.max(0);
        let bold = has(&["bold", "black", "heavy", "demi", "-bd", "medi", "blk", "cmb", "sfbx"]) || flags & (1 << 18) != 0;
        let italic = has(&["italic", "oblique", "-it", "bdit", "ital", "cmti", "cmmi", "sfti"]) || flags & 64 != 0;
        let mono = has(&["courier", "mono", "cmtt", "sftt", "consol", "menlo"]) || flags & 1 != 0;
        let serif = !mono && (has(&["times", "nimbusrom", "roman no", "cmr", "sfrm", "lmroman", "georgia", "garamond", "serif", "cambria", "minion"]) && !has(&["sans"]) || flags & 2 != 0);
        let base = name.split(['-', ',']).next().unwrap_or(name);
        let family = if has(&["times", "nimbusrom"]) {
            "Times New Roman".into()
        } else if has(&["helvetica", "nimbussan"]) {
            "Helvetica".into()
        } else if has(&["arial", "liberationsans"]) {
            "Arial".into()
        } else if has(&["courier"]) {
            "Courier New".into()
        } else {
            base.trim_end_matches("MT").trim_end_matches("PS").to_owned()
        };
        Look { family, bold, italic, serif, mono }
    }
}

/// The fonts of this computer, read once.
fn db() -> &'static Database {
    static DB: OnceLock<Database> = OnceLock::new();
    DB.get_or_init(|| {
        let mut db = Database::new();
        db.load_system_fonts();
        db
    })
}
/// Only TrueType outlines can be embedded the way we do it, and a variable font would lose its weight.
pub(crate) fn embeddable(d: &[u8], i: u32) -> bool {
    ttf_parser::Face::parse(d, i).is_ok_and(|f| f.tables().glyf.is_some() && !f.is_variable() && f.permissions() != Some(ttf_parser::Permissions::Restricted))
}
fn usable() -> &'static HashSet<ID> {
    static USABLE: OnceLock<HashSet<ID>> = OnceLock::new();
    USABLE.get_or_init(|| {
        db().faces().filter(|f| db().with_face_data(f.id, embeddable) == Some(true)).map(|f| f.id).collect()
    })
}

impl FontStore {
    pub fn new() -> Self {
        Self::default()
    }
    /// Reads the fonts of this computer in the background, so that nobody waits for them later.
    pub fn warm() {
        std::thread::spawn(usable);
    }
    fn db(&self) -> &'static Database {
        db()
    }
    fn usable(&self, id: ID) -> bool {
        usable().contains(&id)
    }
    pub fn families(&self) -> Vec<String> {
        let mut v: Vec<(String, ID)> = self.db().faces().filter(|f| f.style == Style::Normal && f.weight == Weight::NORMAL).filter_map(|f| f.families.first().map(|n| (n.0.clone(), f.id))).filter(|(n, _)| !n.starts_with('.')).collect();
        v.sort();
        v.dedup_by(|a, b| a.0 == b.0);
        v.into_iter().filter(|(_, id)| self.usable(*id)).map(|(n, _)| n).collect()
    }
    pub fn family_of(&self, id: ID) -> String {
        self.db().face(id).and_then(|f| f.families.first().map(|n| n.0.clone())).unwrap_or_default()
    }
    /// The fonts of this computer that have exactly this name and look.
    pub(crate) fn same(&self, name: &str, l: &Look) -> Vec<ID> {
        let (full, family) = (squash(name), squash(&l.family));
        let mut v: Vec<(bool, ID)> = self
            .db()
            .faces()
            .filter(|f| (f.weight.0 >= 600) == l.bold && (f.style != Style::Normal) == l.italic && f.stretch == fontdb::Stretch::Normal)
            .filter(|f| squash(&f.post_script_name) == full || f.families.iter().any(|n| squash(&n.0) == family))
            .map(|f| (squash(&f.post_script_name) != full, f.id))
            .collect();
        v.sort();
        v.into_iter().map(|f| f.1).filter(|f| self.usable(*f)).collect()
    }
    /// Lets `read` look at the data of a font.
    pub(crate) fn with<T>(&self, id: ID, read: impl FnOnce(&[u8], u32) -> T) -> Option<T> {
        self.db().with_face_data(id, read)
    }
    /// The shapes of these letters, for those that the font has.
    pub(crate) fn outlines(&self, id: ID, chars: &[char]) -> Vec<(char, Outline)> {
        struct Pen(Vec<Seg>, (f32, f32), f32);
        impl ttf_parser::OutlineBuilder for Pen {
            fn move_to(&mut self, x: f32, y: f32) {
                self.1 = (x * self.2, y * self.2);
                self.0.push(Seg::Move(self.1 .0, self.1 .1));
            }
            fn line_to(&mut self, x: f32, y: f32) {
                self.1 = (x * self.2, y * self.2);
                self.0.push(Seg::Line(self.1 .0, self.1 .1));
            }
            fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
                let ((x0, y0), k) = (self.1, self.2);
                let (a, b, x, y) = (a * k, b * k, x * k, y * k);
                self.0.push(Seg::Cubic(x0 + (a - x0) * 2.0 / 3.0, y0 + (b - y0) * 2.0 / 3.0, x + (a - x) * 2.0 / 3.0, y + (b - y) * 2.0 / 3.0, x, y));
                self.1 = (x, y);
            }
            fn curve_to(&mut self, a: f32, b: f32, c: f32, d: f32, x: f32, y: f32) {
                let k = self.2;
                self.0.push(Seg::Cubic(a * k, b * k, c * k, d * k, x * k, y * k));
                self.1 = (x * k, y * k);
            }
            fn close(&mut self) {}
        }
        let read = |d: &[u8], i: u32| {
            let f = ttf_parser::Face::parse(d, i).ok()?;
            let k = 1.0 / f.units_per_em() as f32;
            let one = |&c: &char| {
                let g = f.glyph_index(c)?;
                let mut pen = Pen(vec![], (0.0, 0.0), k);
                f.outline_glyph(g, &mut pen);
                Some((c, Outline { adv: f.glyph_hor_advance(g)? as f32 * k, segs: pen.0 }))
            };
            Some(chars.iter().filter_map(one).collect())
        };
        self.db().with_face_data(id, read).flatten().unwrap_or_default()
    }
    pub fn pick(&self, l: &Look) -> Result<ID> {
        if let Some(f) = self.picked.borrow().get(l) {
            return Ok(*f);
        }
        let f = self.choose(l)?;
        self.picked.borrow_mut().insert(l.clone(), f);
        Ok(f)
    }
    fn choose(&self, l: &Look) -> Result<ID> {
        let generic = if l.mono { "Courier New" } else if l.serif { "Times New Roman" } else { "Arial" };
        for fam in [l.family.as_str(), generic, "Arial", "Helvetica", "DejaVu Sans"] {
            let want = squash(fam);
            let best = self
                .db()
                .faces()
                .filter(|f| f.families.iter().any(|n| squash(&n.0) == want))
                .filter(|f| self.usable(f.id))
                .min_by_key(|f| (f.weight.0.abs_diff(if l.bold { 700 } else { 400 }), (f.style != Style::Normal) != l.italic, f.stretch != fontdb::Stretch::Normal));
            if let Some(f) = best {
                return Ok(f.id);
            }
        }
        bail!("No usable font was found on this computer.")
    }
    fn covers(&self, id: ID, c: char) -> bool {
        let rules = joining(c);
        self.db()
            .with_face_data(id, |d, i| {
                ttf_parser::Face::parse(d, i).is_ok_and(|f| {
                    let t = f.tables();
                    f.glyph_index(c).is_some_and(|g| g.0 != 0) && (rules.is_empty() || t.morx.is_some() || t.gsub.is_some_and(|g| rules.iter().any(|r| g.scripts.index(ttf_parser::Tag::from_bytes(r)).is_some())))
                })
            })
            .unwrap_or(false)
    }
    /// The first choice if it has the character, or else any font on the system that does.
    pub fn for_char(&self, first: ID, c: char, l: &Look) -> Option<ID> {
        if c.is_whitespace() || self.covers(first, c) {
            return Some(first);
        }
        if let Some(&f) = self.fallback.borrow().get(&(c, l.bold, l.italic)) {
            return f;
        }
        let mut faces: Vec<_> = self.db().faces().filter(|f| !f.families.iter().any(|n| n.0.starts_with('.') || n.0.contains("LastResort"))).collect();
        faces.sort_by_key(|f| (f.weight.0.abs_diff(if l.bold { 700 } else { 400 }), f.post_script_name.contains("Bold") != l.bold, (f.style != Style::Normal) != l.italic, f.id));
        let found = faces.iter().find(|f| self.covers(f.id, c) && self.usable(f.id)).map(|f| f.id);
        self.fallback.borrow_mut().insert((c, l.bold, l.italic), found);
        found
    }
    /// How far a glyph moves on by itself, in units of the font size.
    pub fn advance(&self, id: ID, gid: u16) -> f32 {
        self.db().with_face_data(id, |d, i| ttf_parser::Face::parse(d, i).ok().map(|f| f.glyph_hor_advance(ttf_parser::GlyphId(gid)).unwrap_or(0) as f32 / f.units_per_em() as f32)).flatten().unwrap_or(0.0)
    }
    /// The glyphs of a text from left to right. `right` says which way it runs, if that is known.
    pub fn shape(&self, id: ID, text: &str, right: Option<bool>) -> Result<Vec<Glyph>> {
        self.db()
            .with_face_data(id, |d, i| {
                let face = rustybuzz::Face::from_slice(d, i)?;
                let em = face.units_per_em() as f32;
                let mut b = rustybuzz::UnicodeBuffer::new();
                b.push_str(text);
                // Signs that get a glyph of their own also keep their own text, so that other readers can search it.
                b.set_cluster_level(rustybuzz::BufferClusterLevel::MonotoneCharacters);
                b.guess_segment_properties();
                if let Some(r) = right {
                    b.set_direction(if r { rustybuzz::Direction::RightToLeft } else { rustybuzz::Direction::LeftToRight });
                }
                let g = rustybuzz::shape(&face, &[], b);
                let mut starts: Vec<usize> = g.glyph_infos().iter().map(|x| x.cluster as usize).collect();
                starts.push(text.len());
                starts.sort();
                starts.dedup();
                // Letters that share glyphs are told by the first of them, or by the widest where signs may stand first.
                let mut teller: HashMap<u32, (usize, i32)> = HashMap::new();
                for (k, (n, p)) in g.glyph_infos().iter().zip(g.glyph_positions()).enumerate() {
                    let t = teller.entry(n.cluster).or_insert((k, p.x_advance));
                    if right == Some(true) && p.x_advance > t.1 {
                        *t = (k, p.x_advance);
                    }
                }
                Some(
                    g.glyph_infos()
                        .iter()
                        .zip(g.glyph_positions())
                        .enumerate()
                        .map(|(k, (n, p))| {
                            let s = n.cluster as usize;
                            let e = starts[starts.binary_search(&s).unwrap_or(0) + 1];
                            let t = if teller[&n.cluster].0 == k { text[s..e].to_owned() } else { String::new() };
                            // A bracket is turned around there, and other readers expect the text to say what is drawn.
                            let t = if right == Some(true) { t.chars().map(crate::order::mirror).collect() } else { t };
                            Glyph { gid: n.glyph_id as u16, text: t, adv: p.x_advance as f32 / em, dx: p.x_offset as f32 / em, dy: p.y_offset as f32 / em }
                        })
                        .collect(),
                )
            })
            .flatten()
            .ok_or_else(|| anyhow!("A system font could not be read."))
    }
}

/// Collects the glyphs used from one face, then embeds just those.
#[derive(Default)]
pub struct Subset {
    cids: HashMap<(u16, String), u32>,
    order: Vec<(u16, String)>,
}

impl Subset {
    pub fn cid(&mut self, g: &Glyph) -> u32 {
        let key = (g.gid, g.text.clone());
        if let Some(&c) = self.cids.get(&key) {
            return c;
        }
        self.order.push(key.clone());
        let c = self.order.len() as u32;
        self.cids.insert(key, c);
        c
    }
    /// The name of the font, with six letters in front that say that it is only a part of it.
    fn name(&self, store: &FontStore, id: ID) -> String {
        let name = store.db().face(id).map(|f| f.post_script_name.clone()).unwrap_or_default();
        let mut sum = self.order.iter().fold(id_sum(&name), |s, (g, t)| s.wrapping_mul(31).wrapping_add(*g as u32 + t.len() as u32));
        let tag: String = (0..6).map(|_| { let c = (b'A' + (sum % 26) as u8) as char; sum /= 26; c }).collect();
        let name: String = name.chars().filter(|c| c.is_ascii_graphic() && !"()[]<>{}/%#".contains(*c)).take(56).collect();
        format!("{tag}+{}", if name.is_empty() { "Font" } else { &name })
    }
    /// The font with only these glyphs, the glyph that each code means, and a table with the text of each code.
    fn pack(&self, store: &FontStore, id: ID) -> Result<(Vec<u8>, Vec<u8>, String)> {
        let mut map = subsetter::GlyphRemapper::new();
        let mut gids = vec![0u8, 0];
        for (g, _) in &self.order {
            gids.extend(map.remap(*g).to_be_bytes());
        }
        let data = store.db().with_face_data(id, |d, i| subsetter::subset(d, i, &map)).ok_or_else(|| anyhow!("A system font could not be read."))?.map_err(|e| anyhow!("The font could not be embedded: {e}"))?;
        let data = named(&data, &self.name(store, id)).unwrap_or(data);
        let mut cmap = String::from("/CIDInit /ProcSet findresource begin\n12 dict begin\nbegincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /Adobe-Identity-UCS def\n/CMapType 2 def\n1 begincodespacerange\n<0000> <FFFF>\nendcodespacerange\n");
        // Readers show the bare code of a glyph without text, so the later parts of a cluster get an invisible character.
        let texts: Vec<_> = self.order.iter().map(|(_, t)| if t.is_empty() { "\u{200b}" } else { t }).enumerate().collect();
        for part in texts.chunks(100) {
            cmap += &format!("{} beginbfchar\n", part.len());
            for (i, t) in part {
                cmap += &format!("<{:04X}> <{}>\n", i + 1, t.encode_utf16().map(|u| format!("{u:04X}")).collect::<String>());
            }
            cmap += "endbfchar\n";
        }
        cmap += "endcmap\nCMapName currentdict /CMap defineresource pop\nend\nend";
        Ok((data, gids, cmap))
    }
    pub fn embed(&self, store: &FontStore, p: P, doc: FPDF_DOCUMENT, id: ID) -> Result<FPDF_FONT> {
        let (data, gids, cmap) = self.pack(store, id)?;
        let cmap = CString::new(cmap)?;
        let f = unsafe { p.FPDFText_LoadCidType2Font(doc, data.as_ptr(), data.len() as u32, cmap.as_ptr(), gids.as_ptr(), gids.len() as u32) };
        if f.is_null() {
            bail!("The font could not be embedded.");
        }
        Ok(f)
    }
    /// Writes the font into a file without the help of PDFium, as the object `to`.
    pub fn write(&self, store: &FontStore, d: &mut Document, id: ID, to: ObjectId) -> Result<()> {
        let (data, gids, cmap) = self.pack(store, id)?;
        let name = self.name(store, id);
        let (widths, [ascent, descent, cap], bbox) = store
            .db()
            .with_face_data(id, |d, i| {
                let f = ttf_parser::Face::parse(d, i).ok()?;
                let k = |v: i16| (v as f32 * 1000.0 / f.units_per_em() as f32).round() as i64;
                let w: Vec<Object> = self.order.iter().map(|(g, _)| Object::Real((f.glyph_hor_advance(ttf_parser::GlyphId(*g)).unwrap_or(0) as f64 * 1e5 / f.units_per_em() as f64).round() / 100.0)).collect();
                let b = f.global_bounding_box();
                Some((w, [k(f.ascender()), k(f.descender()), k(f.capital_height().unwrap_or(f.ascender()))], [k(b.x_min), k(b.y_min), k(b.x_max), k(b.y_max)]))
            })
            .flatten()
            .ok_or_else(|| anyhow!("A system font could not be read."))?;
        let mut packed = |dict: Dictionary, data: Vec<u8>| {
            let mut s = Stream::new(dict, data);
            let _ = s.compress();
            d.add_object(s)
        };
        let file = packed(dictionary! { "Length1" => data.len() as i64 }, data);
        let map = packed(Dictionary::new(), gids);
        let text = packed(Dictionary::new(), cmap.into_bytes());
        let about = d.add_object(dictionary! {
            "Type" => "FontDescriptor", "FontName" => Object::Name(name.clone().into()), "Flags" => 4, "FontBBox" => bbox.map(Object::Integer).to_vec(),
            "ItalicAngle" => 0, "Ascent" => ascent, "Descent" => descent, "CapHeight" => cap, "StemV" => 80, "FontFile2" => file
        });
        let system = dictionary! { "Registry" => Object::string_literal("Adobe"), "Ordering" => Object::string_literal("Identity"), "Supplement" => 0 };
        let kid = d.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "CIDFontType2", "BaseFont" => Object::Name(name.clone().into()), "CIDSystemInfo" => system,
            "FontDescriptor" => about, "DW" => 0, "W" => vec![1.into(), Object::Array(widths)], "CIDToGIDMap" => map
        });
        d.set_object(to, dictionary! {
            "Type" => "Font", "Subtype" => "Type0", "BaseFont" => Object::Name(name.into()), "Encoding" => "Identity-H", "DescendantFonts" => vec![kid.into()], "ToUnicode" => text
        });
        Ok(())
    }
}
/// A font file with this name in it. PDFium takes the name from the file, and calls a font without one “Untitled”.
fn named(font: &[u8], name: &str) -> Option<Vec<u8>> {
    let short = |at: usize| Some(u16::from_be_bytes(font.get(at..at + 2)?.try_into().ok()?));
    let long = |at: usize| Some(u32::from_be_bytes(font.get(at..at + 4)?.try_into().ok()?) as usize);
    let mut tables = vec![];
    for i in 0..short(4)? as usize {
        let at = 12 + 16 * i;
        let from = long(at + 8)?;
        tables.push((font.get(at..at + 4)?.to_vec(), font.get(from..from.checked_add(long(at + 12)?)?)?.to_vec()));
    }
    tables.retain(|t| t.0 != b"name");
    // One record for the family, the whole name and the PostScript name each.
    let text: Vec<u8> = name.encode_utf16().flat_map(u16::to_be_bytes).collect();
    let mut table: Vec<u8> = [0u16, 3, 6 + 3 * 12].iter().flat_map(|v| v.to_be_bytes()).collect();
    for kind in [1, 4, 6] {
        table.extend([3, 1, 0x409, kind, text.len() as u16, 0].iter().flat_map(|v: &u16| v.to_be_bytes()));
    }
    table.extend(text);
    tables.push((b"name".to_vec(), table));
    font_file(font.get(..4)?, tables)
}
/// A font file made of these tables.
pub(crate) fn font_file<T: AsRef<[u8]> + Ord + Clone>(kind: &[u8], mut tables: Vec<(T, Vec<u8>)>) -> Option<Vec<u8>> {
    tables.sort_by_key(|t| t.0.clone());
    let (n, sum) = (tables.len(), |b: &[u8]| b.chunks(4).fold(0u32, |s, c| s.wrapping_add(c.iter().enumerate().fold(0, |v, (i, b)| v | (*b as u32) << (24 - 8 * i)))));
    let power = 1usize << n.ilog2();
    let mut out = kind.to_vec();
    for v in [n, 16 * power, power.ilog2() as usize, 16 * (n - power)] {
        out.extend((v as u16).to_be_bytes());
    }
    let (mut body, mut head) = (vec![], None);
    for (tag, mut data) in tables {
        let at = 12 + 16 * n + body.len();
        if tag.as_ref() == b"head" {
            data.get_mut(8..12)?.fill(0);
            head = Some(at + 8);
        }
        out.extend(tag.as_ref());
        for v in [sum(&data), at as u32, data.len() as u32] {
            out.extend(v.to_be_bytes());
        }
        data.resize(data.len().next_multiple_of(4), 0);
        body.extend(data);
    }
    out.extend(body);
    let all = 0xB1B0_AFBAu32.wrapping_sub(sum(&out));
    out.get_mut(head?..head? + 4)?.copy_from_slice(&all.to_be_bytes());
    Some(out)
}
fn id_sum(s: &str) -> u32 {
    s.bytes().fold(7, |a, b| a.wrapping_mul(31).wrapping_add(b as u32))
}

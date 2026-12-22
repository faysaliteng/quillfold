//! Follows what the pages of a file draw, and with which fonts: every code that is shown, its shape and its width.
use crate::cut::{parts, Part};
use crate::file::*;
use crate::glyphs::{mac, signs, standard, text_of, win, Program};
use crate::surgery::{page_bytes, resources, scan, sub, Op};
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::rc::Rc;
use ttf_parser::{Face, GlyphId, PlatformId};

// ---- CMaps

/// A table from codes to numbers of shapes, or to text.
#[derive(Default, Clone)]
pub(crate) struct CMap {
    /// How many bytes a code has, and from which to which.
    pub spaces: Vec<(usize, u32, u32)>,
    ids: Vec<(u32, u32, u32)>,
    texts: Vec<(u32, u32, Vec<u16>)>,
    /// It builds on another table that is not here.
    pub based: bool,
    pub upright: bool,
}
fn hex(t: &[u8]) -> Vec<u8> {
    let mut v: Vec<u8> = t.iter().filter_map(|c| (*c as char).to_digit(16)).map(|v| v as u8).collect();
    if v.len() % 2 == 1 {
        v.push(0);
    }
    v.chunks(2).map(|p| p[0] << 4 | p[1]).collect()
}
fn code(b: &[u8]) -> u32 {
    b.iter().take(4).fold(0, |v, b| v << 8 | *b as u32)
}
fn units(b: &[u8]) -> Vec<u16> {
    b.chunks(2).map(|p| if p.len() == 2 { (p[0] as u16) << 8 | p[1] as u16 } else { p[0] as u16 }).collect()
}
impl CMap {
    pub fn read(s: &[u8]) -> CMap {
        let mut m = CMap::default();
        for op in scan(s) {
            let a: Vec<&[u8]> = op.args.iter().map(|a| &s[a.clone()]).collect();
            let number = |t: &[u8]| std::str::from_utf8(t).ok().and_then(|t| t.parse::<u32>().ok());
            match op.name.as_slice() {
                b"endcodespacerange" => m.spaces.extend(a.chunks_exact(2).map(|p| (hex(p[0]).len(), code(&hex(p[0])), code(&hex(p[1]))))),
                b"endcidrange" => m.ids.extend(a.chunks_exact(3).filter_map(|p| Some((code(&hex(p[0])), code(&hex(p[1])), number(p[2])?)))),
                b"endcidchar" => m.ids.extend(a.chunks_exact(2).filter_map(|p| Some((code(&hex(p[0])), code(&hex(p[0])), number(p[1])?)))),
                b"endbfchar" => m.texts.extend(a.chunks_exact(2).map(|p| (code(&hex(p[0])), code(&hex(p[0])), units(&hex(p[1]))))),
                b"endbfrange" => {
                    for p in a.chunks_exact(3) {
                        let (lo, hi) = (code(&hex(p[0])), code(&hex(p[1])));
                        if p[2].starts_with(b"[") {
                            let each = p[2].split(|c| *c == b'<').skip(1).map(|t| units(&hex(t.split(|c| *c == b'>').next().unwrap_or_default())));
                            m.texts.extend((lo..=hi).zip(each).map(|(c, t)| (c, c, t)));
                        } else {
                            m.texts.push((lo, hi, units(&hex(p[2]))));
                        }
                    }
                }
                b"usecmap" => m.based = true,
                b"def" if a.len() == 2 && a[0] == b"/WMode" => m.upright = a[1] == b"1",
                _ => {}
            }
        }
        m.ids.sort();
        m.texts.sort();
        m
    }
    pub fn id(&self, c: u32) -> Option<u32> {
        let i = self.ids.partition_point(|r| r.0 <= c);
        self.ids[..i].iter().rev().take(4).find(|r| c <= r.1).map(|r| r.2 + c - r.0)
    }
    /// The text of a code. Nothing for codes that the table leaves out.
    pub fn text(&self, c: u32) -> Option<Vec<u16>> {
        let i = self.texts.partition_point(|r| r.0 <= c);
        let r = self.texts[..i].iter().rev().take(4).find(|r| c <= r.1)?;
        let mut t = r.2.clone();
        if let Some(l) = t.last_mut() {
            *l = l.wrapping_add((c - r.0) as u16);
        }
        Some(t)
    }
    /// Cuts a string into codes.
    fn cut(&self, s: &[u8]) -> Vec<u32> {
        let (mut out, mut i) = (vec![], 0);
        while i < s.len() {
            let fits = |n: usize| s.len() >= i + n && self.spaces.iter().any(|r| r.0 == n && (0..n).all(|k| (r.1 >> (8 * (n - 1 - k)) & 255..=r.2 >> (8 * (n - 1 - k)) & 255).contains(&(s[i + k] as u32))));
            let n = (1..=4).find(|n| fits(*n)).unwrap_or(self.spaces.iter().map(|r| r.0).min().unwrap_or(2)).clamp(1, s.len() - i);
            out.push(code(&s[i..i + n]));
            i += n;
        }
        out
    }
}

// ---- Fonts

#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Kind {
    Type1,
    TrueType,
    Type3,
    /// Fonts for many characters, with outlines of one sort or the other.
    WideCff,
    WideTrueType,
}
pub(crate) struct Font {
    /// The name without the letters in front that mark a part of a font.
    pub name: String,
    pub kind: Kind,
    /// Data for the shapes is in the file.
    pub inside: bool,
    pub program: Option<Program>,
    pub symbolic: bool,
    /// What the shape of each code is called, for fonts of 256 codes.
    pub names: Vec<Option<String>>,
    /// The file says itself what the codes mean.
    pub encoded: bool,
    widths: HashMap<u32, f32>,
    usual: f32,
    /// None if the table is one that is not in the file.
    pub cmap: Option<CMap>,
    straight: bool,
    /// From numbers to shapes, two bytes each. None if they are the same.
    shapes: Option<Vec<u8>>,
    pub text: Option<CMap>,
}
pub(crate) fn stream_data(d: &Document, x: &Dictionary, key: &str) -> Option<Vec<u8>> {
    get(d, x, key)?.as_stream().ok()?.get_plain_content().ok()
}
pub(crate) fn plain(name: &str) -> &str {
    match name.split_once('+') {
        Some((t, rest)) if t.len() == 6 && t.bytes().all(|b| b.is_ascii_uppercase()) => rest,
        _ => name,
    }
}
fn number(d: &Document, o: &Object) -> Option<f32> {
    d.dereference(o).ok()?.1.as_float().ok().map(|v| v as f32)
}

impl Font {
    pub fn read(d: &Document, x: &Dictionary) -> Font {
        let sort = name(d, x, "Subtype");
        let kid = list(d, x, "DescendantFonts").first().and_then(|k| d.dereference(k).ok()?.1.as_dict().ok()).cloned();
        let base = kid.as_ref().unwrap_or(x);
        let about = dict(d, base, "FontDescriptor").cloned().unwrap_or_default();
        let data = ["FontFile", "FontFile2", "FontFile3"].iter().find_map(|k| stream_data(d, &about, k));
        let inside = ["FontFile", "FontFile2", "FontFile3"].iter().any(|k| get(d, &about, k).is_some_and(|o| o.as_stream().is_ok()));
        let program = data.as_deref().and_then(Program::read);
        let kind = match (&*sort, &*name(d, base, "Subtype")) {
            ("Type3", _) => Kind::Type3,
            ("Type0", "CIDFontType2") => Kind::WideTrueType,
            ("Type0", _) => Kind::WideCff,
            ("TrueType", _) => Kind::TrueType,
            _ => Kind::Type1,
        };
        let flags = get(d, &about, "Flags").and_then(|f| f.as_i64().ok()).unwrap_or(0);
        let mut f = Font {
            name: plain(&name(d, x, "BaseFont")).to_owned(),
            kind,
            inside,
            symbolic: flags & 4 != 0,
            names: vec![],
            encoded: x.has(b"Encoding"),
            widths: HashMap::new(),
            usual: get(d, &about, "MissingWidth").and_then(|w| number(d, w)).unwrap_or(0.0),
            cmap: None,
            straight: false,
            shapes: None,
            text: stream_data(d, x, "ToUnicode").map(|s| CMap::read(&s)),
            program,
        };
        if matches!(kind, Kind::WideCff | Kind::WideTrueType) {
            f.usual = get(d, base, "DW").and_then(|w| number(d, w)).unwrap_or(1000.0);
            let w = list(d, base, "W");
            let mut i = 0;
            while i + 1 < w.len() {
                let Some(from) = number(d, &w[i]).map(|v| v as u32) else { break };
                if let Ok((_, Object::Array(a))) = d.dereference(&w[i + 1]) {
                    f.widths.extend(a.iter().enumerate().filter_map(|(k, v)| Some((from + k as u32, number(d, v)?))));
                    i += 2;
                } else {
                    let (Some(to), Some(v)) = (number(d, &w[i + 1]), w.get(i + 2).and_then(|v| number(d, v))) else { break };
                    f.widths.extend((from..=(to as u32).min(65535)).map(|c| (c, v)));
                    i += 3;
                }
            }
            match get(d, x, "Encoding") {
                Some(Object::Name(n)) if n == b"Identity-H" || n == b"Identity-V" => f.straight = true,
                Some(Object::Stream(s)) => {
                    let mut m = CMap::read(&s.get_plain_content().unwrap_or_default());
                    m.based |= s.dict.has(b"UseCMap");
                    f.cmap = Some(m).filter(|m| !m.based);
                }
                _ => {}
            }
            f.shapes = stream_data(d, base, "CIDToGIDMap");
            return f;
        }
        let first = get(d, x, "FirstChar").and_then(|c| c.as_i64().ok()).unwrap_or(0).max(0) as u32;
        f.widths.extend(list(d, x, "Widths").iter().enumerate().filter_map(|(k, v)| Some((first + k as u32, number(d, v)?))));
        let own: HashMap<u8, String> = match &f.program {
            Some(Program::Named(n)) => {
                let by: HashMap<u16, &String> = n.names.iter().map(|(k, v)| (*v, k)).collect();
                n.own.iter().filter_map(|(c, g)| Some((*c, (*by.get(g)?).clone()))).collect()
            }
            _ => HashMap::new(),
        };
        let table = |n: &str| match n {
            "WinAnsiEncoding" => Some(win()),
            "MacRomanEncoding" => Some(mac()),
            "StandardEncoding" => Some(standard()),
            _ => None,
        };
        let set = |t: &[Option<&str>; 256]| t.iter().map(|n| n.map(str::to_owned)).collect::<Vec<_>>();
        let usual = |f: &Font| match (&f.program, f.symbolic && f.kind == Kind::TrueType) {
            (Some(Program::Named(_)), _) => (0..=255u8).map(|c| own.get(&c).cloned()).collect(),
            (_, true) => vec![None; 256],
            (None, _) => set(signs(&f.name).unwrap_or(standard())),
            _ => set(standard()),
        };
        f.names = match get(d, x, "Encoding") {
            Some(Object::Name(n)) => table(&String::from_utf8_lossy(n)).map_or_else(|| usual(&f), set),
            Some(Object::Dictionary(e)) => {
                let mut t = table(&name(d, e, "BaseEncoding")).map_or_else(|| usual(&f), set);
                let mut at = 0;
                for o in list(d, e, "Differences") {
                    match d.dereference(&o).map(|o| o.1) {
                        Ok(Object::Name(n)) => {
                            if let Some(t) = t.get_mut(at) {
                                *t = Some(String::from_utf8_lossy(n).into());
                            }
                            at += 1;
                        }
                        Ok(o) => at = o.as_i64().map_or(256, |v| v.clamp(0, 256) as usize),
                        _ => {}
                    }
                }
                t
            }
            _ => usual(&f),
        };
        f
    }
    pub fn wide(&self) -> bool {
        matches!(self.kind, Kind::WideCff | Kind::WideTrueType)
    }
    /// What a code means cannot be told from the file.
    pub fn sealed(&self) -> bool {
        self.wide() && !self.straight && self.cmap.is_none()
    }
    pub fn codes(&self, s: &[u8]) -> Vec<u32> {
        if !self.wide() {
            return s.iter().map(|c| *c as u32).collect();
        }
        match &self.cmap {
            Some(m) if !m.spaces.is_empty() => m.cut(s),
            _ => s.chunks(2).map(code).collect(),
        }
    }
    /// The number that a wide font has for a code.
    pub fn cid(&self, c: u32) -> u32 {
        match &self.cmap {
            Some(m) => m.id(c).unwrap_or(0),
            None => c,
        }
    }
    /// The width that the file gives a code, in thousandths of the size.
    pub fn width(&self, c: u32) -> f32 {
        let k = if self.wide() { self.cid(c) } else { c };
        self.widths.get(&k).copied().unwrap_or(self.usual)
    }
    /// The number of the shape for a code. None if the font has none for it.
    pub fn shape(&self, c: u32) -> Option<u16> {
        let p = self.program.as_ref()?;
        let g = match (p, self.wide()) {
            (Program::Named(n), true) => match &n.cids {
                Some(t) => t.get(&(self.cid(c) as u16)).copied()?,
                None => match &self.shapes {
                    Some(t) if self.kind == Kind::WideTrueType => pair(t, self.cid(c))?,
                    _ => self.cid(c) as u16,
                },
            },
            (Program::TrueType(_), true) => match &self.shapes {
                Some(t) => pair(t, self.cid(c))?,
                None => self.cid(c) as u16,
            },
            (Program::Named(n), false) => *n.names.get(self.names.get(c as usize)?.as_deref()?)?,
            (Program::TrueType(t), false) => self.look_up(&Face::parse(t, 0).ok()?, c)?,
        };
        (g != 0 && (g as usize) < p.count()).then_some(g)
    }
    /// Follows the tables of a TrueType font of 256 codes as viewers do.
    fn look_up(&self, f: &Face, c: u32) -> Option<u16> {
        let table = |p: PlatformId, e: u16| f.tables().cmap.and_then(|t| t.subtables.into_iter().find(|s| s.platform_id == p && s.encoding_id == e));
        let some = |g: Option<GlyphId>| g.map(|g| g.0).filter(|g| *g != 0);
        let direct = || {
            if let Some(t) = table(PlatformId::Windows, 0) {
                if let Some(g) = [c, 0xF000 + c, 0xF100 + c, 0xF200 + c].iter().find_map(|c| some(t.glyph_index(*c))) {
                    return Some(g);
                }
            }
            some(table(PlatformId::Macintosh, 0).and_then(|t| t.glyph_index(c)))
        };
        let named = || {
            let n = self.names.get(c as usize)?.as_deref()?;
            let text = text_of(n).and_then(|t| t.chars().next());
            let wide = table(PlatformId::Windows, 1).or_else(|| table(PlatformId::Windows, 10)).or_else(|| f.tables().cmap?.subtables.into_iter().find(|s| s.platform_id == PlatformId::Unicode));
            some(text.and_then(|t| wide?.glyph_index(t as u32)))
                .or_else(|| some(table(PlatformId::Macintosh, 0)?.glyph_index(mac().iter().position(|m| *m == Some(n))? as u32)))
                .or_else(|| some(f.glyph_index_by_name(n)))
        };
        if self.encoded && !(self.symbolic && table(PlatformId::Windows, 0).is_some()) { named().or_else(direct) } else { direct().or_else(named) }
    }
    /// The width that the font itself has for a shape.
    pub fn own_width(&self, g: u16) -> Option<f32> {
        match self.program.as_ref()? {
            Program::Named(n) => *n.widths.get(g as usize)?,
            Program::TrueType(t) => {
                let f = Face::parse(t, 0).ok()?;
                Some(f.glyph_hor_advance(GlyphId(g))? as f32 * 1000.0 / f.units_per_em() as f32)
            }
        }
    }
    /// The text of a code, as other programs can find it out.
    pub fn text(&self, c: u32) -> Option<String> {
        let told = self.text.as_ref().and_then(|t| t.text(c)).map(|t| String::from_utf16_lossy(&t));
        told.or_else(|| if self.wide() { None } else { text_of(self.names.get(c as usize)?.as_deref()?) }).filter(|t| !t.is_empty())
    }
}
fn pair(t: &[u8], i: u32) -> Option<u16> {
    let i = 2 * i as usize;
    Some(u16::from_be_bytes(t.get(i..i + 2)?.try_into().ok()?))
}

// ---- Following the pages

/// A name in content, which may hold letters written as numbers.
pub(crate) fn word(s: &[u8], a: &Range<usize>) -> Vec<u8> {
    let t = s[a.clone()].strip_prefix(b"/").unwrap_or(&s[a.clone()]);
    let (mut out, mut i) = (vec![], 0);
    while i < t.len() {
        let digit = |k: usize| t.get(i + k).and_then(|c| (*c as char).to_digit(16));
        match (t[i], digit(1), digit(2)) {
            (b'#', Some(a), Some(b)) => {
                out.push((a << 4 | b) as u8);
                i += 3;
            }
            (c, ..) => {
                out.push(c);
                i += 1;
            }
        }
    }
    out
}

/// Whoever wants to know what is drawn.
pub(crate) trait Seer {
    /// An instruction, with the lists of what its names mean, and how many settings are stacked up.
    fn op(&mut self, _d: &Document, _page: usize, _s: &[u8], _op: &Op, _res: &Dictionary, _deep: usize) {}
    /// A stream with content, before it is followed. `own` says that it has a list of resources.
    fn stream(&mut self, _d: &Document, _page: usize, _id: ObjectId, _s: &Stream, _own: bool) {}
}

/// Where a code is shown.
#[derive(Default, Clone)]
pub(crate) struct Shown {
    /// Drawn somewhere, and not only there to be found by a search.
    pub drawn: bool,
    pub pages: BTreeSet<usize>,
}
pub(crate) type Uses = BTreeMap<ObjectId, BTreeMap<u32, Shown>>;

pub(crate) struct Follow<'a, S: Seer> {
    d: &'a Document,
    page: usize,
    pub fonts: HashMap<ObjectId, Rc<Font>>,
    pub uses: Uses,
    seen: HashSet<(ObjectId, Option<ObjectId>, i64)>,
    pub seer: &'a mut S,
}
#[derive(Clone, Copy, Default)]
struct State {
    font: Option<ObjectId>,
    mode: i64,
}

impl<'a, S: Seer> Follow<'a, S> {
    pub fn new(d: &'a Document, seer: &'a mut S) -> Self {
        Follow { d, page: 0, fonts: HashMap::new(), uses: Uses::new(), seen: HashSet::new(), seer }
    }
    /// A page with its annotations.
    pub fn page(&mut self, page: usize, id: ObjectId) {
        self.page = page;
        self.seen.clear();
        let d = self.d;
        self.content(&page_bytes(d, id), &resources(d, id), State::default(), 0);
        let Ok(p) = d.get_dictionary(id) else { return };
        for a in list(d, p, "Annots") {
            let ap = d.dereference(&a).ok().and_then(|a| dict(d, a.1.as_dict().ok()?, "AP"));
            for (_, o) in ap.into_iter().flat_map(|x| x.iter()) {
                match d.dereference(o) {
                    Ok((_, Object::Dictionary(states))) => states.iter().for_each(|(_, o)| self.stream(o, &Dictionary::new(), State::default(), 1)),
                    _ => self.stream(o, &Dictionary::new(), State::default(), 1),
                }
            }
        }
    }
    fn stream(&mut self, o: &Object, up: &Dictionary, st: State, depth: usize) {
        let Ok((Some(id), Object::Stream(s))) = self.d.dereference(o) else { return };
        if depth > 24 || !self.seen.insert((id, st.font, st.mode)) {
            return;
        }
        let own = dict(self.d, &s.dict, "Resources");
        self.seer.stream(self.d, self.page, id, s, own.is_some());
        if let Ok(c) = s.get_plain_content() {
            self.content(&c, own.unwrap_or(up), st, depth);
        }
    }
    fn font(&mut self, id: ObjectId) -> Option<Rc<Font>> {
        if !self.fonts.contains_key(&id) {
            self.fonts.insert(id, Rc::new(Font::read(self.d, self.d.get_dictionary(id).ok()?)));
        }
        self.fonts.get(&id).cloned()
    }
    fn show(&mut self, s: &[u8], st: State, res: &Dictionary, depth: usize) {
        let Some((id, f)) = st.font.and_then(|id| Some((id, self.font(id)?))) else { return };
        let used = self.uses.entry(id).or_default();
        for c in f.codes(s) {
            let u = used.entry(c).or_default();
            // The drawings of a Type 3 font do not care about the way text is painted.
            u.drawn |= st.mode != 3;
            u.pages.insert(self.page);
        }
        if f.kind == Kind::Type3 && self.seen.insert((id, None, -1)) {
            let Ok(x) = self.d.get_dictionary(id) else { return };
            let own = dict(self.d, x, "Resources").unwrap_or(res).clone();
            for (_, o) in dict(self.d, x, "CharProcs").into_iter().flat_map(|c| c.iter()) {
                self.stream(o, &own, State::default(), depth + 1);
            }
        }
    }
    fn content(&mut self, s: &[u8], res: &Dictionary, mut st: State, depth: usize) {
        let d = self.d;
        let [fonts, objects, looks, patterns] = [&b"Font"[..], b"XObject", b"ExtGState", b"Pattern"].map(|k| sub(d, res, k));
        let mut stack = vec![];
        for op in scan(s) {
            self.seer.op(d, self.page, s, &op, res, stack.len());
            let last = || op.args.last().map(|a| word(s, a));
            match op.name.as_slice() {
                b"q" => stack.push(st),
                b"Q" => st = stack.pop().unwrap_or(st),
                b"Tf" => st.font = op.args.first().and_then(|a| fonts.get(&word(s, a)).ok()?.as_reference().ok()),
                b"Tr" => st.mode = op.args.last().and_then(|a| std::str::from_utf8(&s[a.clone()]).ok()?.parse().ok()).unwrap_or(0),
                b"Tj" | b"TJ" | b"'" | b"\"" => {
                    for p in op.args.last().map(|a| parts(&s[a.clone()])).unwrap_or_default() {
                        if let Part::Text(t) = p {
                            self.show(&t, st, res, depth);
                        }
                    }
                }
                b"gs" => {
                    let Some(g) = last().and_then(|n| d.dereference(looks.get(&n).ok()?).ok()?.1.as_dict().ok()) else { continue };
                    if let Some(f) = list(d, g, "Font").first().and_then(|f| f.as_reference().ok()) {
                        st.font = Some(f);
                    }
                    if let Some(m) = dict(d, g, "SMask").and_then(|m| m.get(b"G").ok()) {
                        self.stream(m, res, State::default(), depth + 1);
                    }
                }
                b"Do" => {
                    if let Some(o) = last().and_then(|n| objects.get(&n).ok()) {
                        let form = d.dereference(o).is_ok_and(|o| o.1.as_stream().is_ok_and(|s| name(d, &s.dict, "Subtype") == "Form"));
                        if form {
                            self.stream(o, res, st, depth + 1);
                        }
                    }
                }
                b"scn" | b"SCN" => {
                    if let Some(o) = op.args.last().filter(|a| s[a.start] == b'/').and_then(|a| patterns.get(&word(s, a)).ok()) {
                        self.stream(o, res, State::default(), depth + 1);
                    }
                }
                _ => {}
            }
        }
    }
}

/// Fonts that stand inside a list of resources become objects of their own, so that they can be told apart.
pub(crate) fn lift_fonts(d: &mut Document) {
    fn lift(fonts: &mut Dictionary, next: &mut u32, out: &mut Vec<(ObjectId, Object)>) {
        for (_, f) in fonts.iter_mut() {
            if matches!(f, Object::Dictionary(x) if x.has(b"Subtype")) {
                *next += 1;
                out.push(((*next, 0), std::mem::replace(f, Object::Reference((*next, 0)))));
            }
        }
    }
    fn lists_of(o: &Object, out: &mut HashSet<ObjectId>) {
        let x = match o {
            Object::Dictionary(x) => x,
            Object::Stream(s) => &s.dict,
            Object::Array(a) => return a.iter().for_each(|o| lists_of(o, out)),
            _ => return,
        };
        if let Ok(Object::Reference(r)) = x.get(b"Font") {
            out.insert(*r);
        }
        x.iter().for_each(|(_, o)| lists_of(o, out));
    }
    fn visit(o: &mut Object, next: &mut u32, out: &mut Vec<(ObjectId, Object)>) {
        let x = match o {
            Object::Dictionary(x) => x,
            Object::Stream(s) => &mut s.dict,
            Object::Array(a) => return a.iter_mut().for_each(|o| visit(o, next, out)),
            _ => return,
        };
        for (k, v) in x.iter_mut() {
            if let (b"Font", Object::Dictionary(fonts)) = (k.as_slice(), &mut *v) {
                lift(fonts, next, out);
            }
            visit(v, next, out);
        }
    }
    let (mut next, mut out) = (d.max_id, vec![]);
    // The list itself may be an object of its own too.
    let mut lists = HashSet::new();
    d.objects.values().for_each(|o| lists_of(o, &mut lists));
    for l in lists {
        if let Ok(fonts) = d.get_dictionary_mut(l) {
            lift(fonts, &mut next, &mut out);
        }
    }
    d.objects.values_mut().for_each(|o| visit(o, &mut next, &mut out));
    d.max_id = next;
    d.objects.extend(out);
}
/// The tables from codes to shapes that a TrueType font has: whose they are and of which kind.
pub(crate) fn tables(f: &Font) -> Vec<(u16, u16)> {
    let Some(Program::TrueType(t)) = &f.program else { return vec![] };
    let Some(c) = Face::parse(t, 0).ok().and_then(|f| f.tables().cmap) else { return vec![] };
    let kind = |p| match p {
        PlatformId::Unicode => 0,
        PlatformId::Macintosh => 1,
        PlatformId::Iso => 2,
        PlatformId::Windows => 3,
        PlatformId::Custom => 4,
    };
    c.subtables.into_iter().map(|s| (kind(s.platform_id), s.encoding_id)).collect()
}
/// The numbers of all shapes in a font for many characters, and of the blanks that are used.
pub(crate) fn held(f: &Font, codes: &BTreeMap<u32, Shown>) -> BTreeSet<u16> {
    let mut all: BTreeSet<u16> = codes.keys().filter(|c| f.shape(**c).is_some()).map(|c| f.cid(*c) as u16).collect();
    all.extend(match &f.program {
        Some(Program::Named(n)) => match &n.cids {
            Some(c) => c.keys().copied().collect(),
            None => (0..n.widths.len() as u16).collect(),
        },
        Some(Program::TrueType(t)) => match &f.shapes {
            // An empty outline is nothing that is held.
            Some(m) => (0..(m.len() / 2) as u32).filter(|c| pair(m, *c).is_some_and(|g| g != 0)).map(|c| c as u16).collect(),
            None => Face::parse(t, 0).map_or(vec![], |f| (0..f.number_of_glyphs()).filter(|g| f.glyph_bounding_box(GlyphId(*g)).is_some()).collect()),
        },
        None => vec![],
    });
    all
}
/// Every number that leads to a place in a font for many characters, also to an empty one.
pub(crate) fn numbered(f: &Font) -> BTreeSet<u16> {
    let Some(p) = &f.program else { return BTreeSet::new() };
    match (p, &f.shapes) {
        (Program::Named(crate::glyphs::Named { cids: Some(c), .. }), _) => c.keys().copied().collect(),
        (Program::TrueType(_), Some(m)) => (0..(m.len() / 2) as u32).filter(|c| pair(m, *c).is_some_and(|g| (g as usize) < p.count())).map(|c| c as u16).collect(),
        _ => (0..p.count() as u16).collect(),
    }
}
/// Reads a value as it is written in content.
pub(crate) fn value(s: &[u8]) -> Option<Object> {
    lopdf::content::Content::decode(&[s, b" Do"].concat()).ok()?.operations.into_iter().next()?.operands.into_iter().next()
}

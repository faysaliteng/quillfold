//! Tells whether a file keeps the rules of PDF/A, the standard for files that are kept for a long time.
//! It reads the finished file and knows nothing of the way it was made.
use crate::append::each_field;
use crate::drawn::string;
use crate::file::*;
use crate::surgery::{resources, Op};
use crate::usage::{stream_data, word, Follow, Font, Kind, Seer, Shown, Uses};
use crate::walk::is_image;
use crate::{xmp, Doc};
use anyhow::Result;
use lopdf::xref::XrefEntry;
use lopdf::{Dictionary, Document, Object, ObjectId, Stream};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::rc::Rc;

/// The levels that a file can be made for.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Standard {
    A1b,
    A2b,
    A2u,
    A3b,
}
impl Standard {
    pub const ALL: [Standard; 4] = [Standard::A1b, Standard::A2b, Standard::A2u, Standard::A3b];
    pub fn part(self) -> i64 {
        match self {
            Standard::A1b => 1,
            Standard::A2b | Standard::A2u => 2,
            Standard::A3b => 3,
        }
    }
    pub fn letter(self) -> &'static str {
        if self == Standard::A2u { "U" } else { "B" }
    }
    pub fn name(self) -> &'static str {
        match self {
            Standard::A1b => "PDF/A-1b",
            Standard::A2b => "PDF/A-2b",
            Standard::A2u => "PDF/A-2u",
            Standard::A3b => "PDF/A-3b",
        }
    }
    pub(crate) fn first(self) -> bool {
        self == Standard::A1b
    }
}

/// What can be done about something that breaks a rule.
#[derive(Serialize, Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
#[serde(rename_all = "lowercase")]
pub enum Help {
    /// Saving a copy for archiving puts it right.
    Copy,
    /// It may be that the page has to become a picture.
    Picture,
    Nothing,
}
#[derive(Serialize, Clone, Debug)]
pub struct Fault {
    /// A short name of the rule.
    pub rule: &'static str,
    pub text: String,
    pub pages: Vec<usize>,
    pub help: Help,
}

/// Actions that a file for archiving must not have. Those of the first kind only in PDF/A-1.
const FORBIDDEN: [&str; 12] = ["Launch", "Sound", "Movie", "ResetForm", "ImportData", "Hide", "SetOCGState", "Rendition", "Trans", "GoTo3DView", "JavaScript", "set-state"];
pub(crate) fn forbidden(d: &Document, x: &Dictionary, first: bool) -> bool {
    if x.has_type(b"StructElem") || x.has(b"K") && x.has(b"P") {
        return false;
    }
    let s = name(d, x, "S");
    FORBIDDEN.contains(&&*s) || first && s == "GoToE" || s == "Named" && x.has(b"N") && !["NextPage", "PrevPage", "FirstPage", "LastPage"].contains(&&*name(d, x, "N"))
}
/// Kinds of annotations that are allowed.
pub(crate) fn allowed_annot(kind: &str, first: bool) -> bool {
    match kind {
        "Text" | "Link" | "FreeText" | "Line" | "Square" | "Circle" | "Highlight" | "Underline" | "Squiggly" | "StrikeOut" | "Stamp" | "Ink" | "Popup" | "Widget" | "PrinterMark" | "TrapNet" => true,
        "Polygon" | "PolyLine" | "Caret" | "FileAttachment" | "Watermark" | "Redact" => !first,
        _ => false,
    }
}
pub(crate) const BLENDS: [&str; 17] = ["Normal", "Compatible", "Multiply", "Screen", "Overlay", "Darken", "Lighten", "ColorDodge", "ColorBurn", "HardLight", "SoftLight", "Difference", "Exclusion", "Hue", "Saturation", "Color", "Luminosity"];
pub(crate) const INTENTS: [&str; 4] = ["RelativeColorimetric", "AbsoluteColorimetric", "Perceptual", "Saturation"];
/// The instructions that content may have.
const OPS: [&str; 73] = [
    "b", "B", "b*", "B*", "BDC", "BI", "BMC", "BT", "BX", "c", "cm", "CS", "cs", "d", "d0", "d1", "Do", "DP", "EI", "EMC", "ET", "EX", "f", "F", "f*", "G", "g", "gs", "h", "i", "ID", "j", "J", "K", "k", "l", "m", "M", "MP", "n", "q", "Q", "re", "RG", "rg", "ri", "s", "S", "SC", "sc", "SCN", "scn", "sh", "T*", "Tc", "Td", "TD", "Tf", "Tj", "TJ", "TL", "Tm", "Tr", "Ts", "Tw", "Tz", "v", "w", "W", "W*", "y", "'", "\"",
];
pub(crate) fn known_op(o: &[u8]) -> bool {
    OPS.iter().any(|k| k.as_bytes() == o)
}
pub(crate) const FILTERS: [&str; 16] = ["ASCIIHexDecode", "ASCII85Decode", "FlateDecode", "RunLengthDecode", "CCITTFaxDecode", "JBIG2Decode", "DCTDecode", "JPXDecode", "AHx", "A85", "Fl", "RL", "CCF", "DCT", "JBIG2", "JPX"];
pub(crate) fn filter_names(d: &Document, x: &Dictionary) -> Vec<String> {
    let o = x.get(b"Filter").or_else(|_| x.get(b"F")).ok().and_then(|o| d.dereference(o).ok()).map(|o| o.1);
    let text = |o: &Object| o.as_name().ok().map(|n| String::from_utf8_lossy(n).into_owned());
    match o {
        Some(Object::Array(a)) => a.iter().filter_map(|o| text(d.dereference(o).ok()?.1)).collect(),
        Some(o) => text(o).into_iter().collect(),
        None => vec![],
    }
}
/// The settings of a picture that stands in the content itself, with their full names.
pub(crate) fn inline_dict(s: &[u8], op: &Op) -> Dictionary {
    let mut out = Dictionary::new();
    for p in op.args.chunks_exact(2) {
        let key = word(s, &p[0]);
        let key: &[u8] = match key.as_slice() {
            b"BPC" => b"BitsPerComponent",
            b"CS" => b"ColorSpace",
            b"D" => b"Decode",
            b"DP" => b"DecodeParms",
            b"F" => b"Filter",
            b"H" => b"Height",
            b"IM" => b"ImageMask",
            b"I" => b"Interpolate",
            b"W" => b"Width",
            k => k,
        };
        // The small parser of the file format reads the value.
        let text = [b"[", &s[p[1].clone()], b"]"].concat();
        if let Some(Object::Array(mut a)) = crate::usage::value(&text) {
            if let Some(v) = a.pop() {
                out.set(key, v);
            }
        }
    }
    out
}

/// Changes the names that people read: of fonts, of inks and of the parts of a tagged text. All else that has a name is
/// looked up by programs only.
pub(crate) fn said(o: &mut Object, change: &mut dyn FnMut(&mut Vec<u8>)) {
    let mut one = |o: &mut Object| if let Object::Name(n) = o { change(n) };
    match o {
        Object::Array(a) => {
            match a.first().and_then(|k| k.as_name().ok()) {
                Some(b"Separation") => a.iter_mut().skip(1).take(1).for_each(one),
                Some(b"DeviceN") => if let Some(Object::Array(inks)) = a.get_mut(1) { inks.iter_mut().for_each(one) },
                _ => {}
            }
            a.iter_mut().for_each(|o| said(o, change));
        }
        Object::Dictionary(x) | Object::Stream(Stream { dict: x, .. }) => {
            for k in ["BaseFont", "FontName"] {
                x.get_mut(k.as_bytes()).into_iter().for_each(&mut one);
            }
            if x.has_type(b"StructElem") || x.has(b"P") && x.has(b"K") {
                x.get_mut(b"S").into_iter().for_each(&mut one);
            }
            for k in ["Colorants", "RoleMap"] {
                if let Ok(Object::Dictionary(list)) = x.get_mut(k.as_bytes()) {
                    *list = std::mem::take(list).into_iter().map(|(mut k, mut v)| { change(&mut k); if let Object::Name(n) = &mut v { change(n) } (k, v) }).collect();
                }
            }
            x.iter_mut().for_each(|(_, o)| said(o, change));
        }
        _ => {}
    }
}
/// The class, the colours and the number of values of a profile, if it is one that may be used.
pub(crate) fn good_profile(data: &[u8], n: i64, first: bool, output: bool) -> bool {
    let Some(h) = data.get(..128) else { return false };
    let class = matches!(&h[12..16], b"prtr" | b"mntr") || !output && matches!(&h[12..16], b"scnr" | b"spac");
    let count = match &h[16..20] {
        b"GRAY" => 1,
        b"RGB " => 3,
        b"Lab " if !output => 3,
        b"CMYK" => 4,
        _ => 0,
    };
    class && count == n && &h[36..40] == b"acsp" && h[8] < if first { 3 } else { 5 }
}
/// An object written out with everything that it leads to, to tell whether two are the same.
pub(crate) fn spelled(d: &Document, o: &Object, out: &mut Vec<u8>, depth: usize) {
    match o {
        _ if depth > 12 => out.push(b'!'),
        Object::Reference(r) => match d.get_object(*r) {
            Ok(o) => spelled(d, o, out, depth + 1),
            Err(_) => out.extend(b"null "),
        },
        Object::Array(a) => {
            out.push(b'[');
            a.iter().for_each(|o| spelled(d, o, out, depth + 1));
            out.push(b']');
        }
        Object::Dictionary(x) | Object::Stream(Stream { dict: x, .. }) => {
            let mut keys: Vec<_> = x.iter().filter(|(k, _)| !matches!(k.as_slice(), b"Length" | b"Filter")).collect();
            keys.sort_by(|a, b| a.0.cmp(b.0));
            out.push(b'<');
            for (k, v) in keys {
                out.push(b'/');
                out.extend(k);
                spelled(d, v, out, depth + 1);
            }
            out.push(b'>');
            if let Object::Stream(s) = o {
                out.extend(s.get_plain_content().unwrap_or_default());
            }
        }
        Object::Integer(i) => out.extend(format!("{i} ").bytes()),
        Object::Real(r) => out.extend(format!("{r} ").bytes()),
        o => out.extend(format!("{o:?} ").bytes()),
    }
}

/// Collects what is wrong, with equal things on many pages told once.
#[derive(Default)]
pub(crate) struct Faults(BTreeMap<(Help, &'static str, String), BTreeSet<usize>>);
impl Faults {
    pub fn add(&mut self, help: Help, rule: &'static str, text: impl Into<String>, page: Option<usize>) {
        self.0.entry((help, rule, text.into())).or_default().extend(page);
    }
    pub fn list(self) -> Vec<Fault> {
        self.0.into_iter().rev().map(|((help, rule, text), pages)| Fault { rule, text, pages: pages.into_iter().collect(), help }).collect()
    }
}

/// Looks at what the pages draw.
struct Judge {
    level: Standard,
    out: Faults,
    /// The colours of the profile for the whole file.
    target: Option<[u8; 4]>,
    inks: HashMap<Vec<u8>, Vec<u8>>,
    spaces: HashSet<(ObjectId, usize)>,
    bare: Vec<bool>,
}
use Help::{Copy as ByCopy, Nothing, Picture};

impl Judge {
    fn space(&mut self, d: &Document, page: usize, o: &Object, res: &Dictionary, depth: usize) {
        if o.as_reference().is_ok_and(|r| !self.spaces.insert((r, page))) || depth > 8 {
            return;
        }
        let Ok((_, o)) = d.dereference(o) else { return };
        let own = dict(d, res, "ColorSpace");
        match o {
            Object::Name(n) => {
                let (usual, wants): (&str, Option<[u8; 4]>) = match n.as_slice() {
                    b"DeviceGray" | b"G" | b"CalGray" => ("DefaultGray", None),
                    b"DeviceRGB" | b"RGB" | b"CalRGB" => ("DefaultRGB", Some(*b"RGB ")),
                    b"DeviceCMYK" | b"CMYK" | b"CalCMYK" => ("DefaultCMYK", Some(*b"CMYK")),
                    b"Pattern" => return,
                    n => {
                        match own.and_then(|c| c.get(n).ok()) {
                            Some(o) => self.space(d, page, o, res, depth + 1),
                            None => self.out.add(Picture, "content", "A colour is used that the file does not describe.", Some(page)),
                        }
                        return;
                    }
                };
                if own.is_some_and(|c| c.has(usual.as_bytes())) {
                    return;
                }
                if self.target.is_none() {
                    self.out.add(ByCopy, "colour", "The file does not say how its colours are meant (it has no colour profile).", None);
                } else if wants.is_some() && wants != self.target {
                    self.out.add(ByCopy, "colour", if usual == "DefaultCMYK" { "Colours for print are used without a profile for them." } else { "Colours for screens are used without a profile for them." }, Some(page));
                }
            }
            Object::Array(a) => {
                let kind = a.first().and_then(|n| d.dereference(n).ok()?.1.as_name().ok()).unwrap_or_default();
                match kind {
                    b"ICCBased" => {
                        let s = a.get(1).and_then(|s| d.dereference(s).ok()?.1.as_stream().ok());
                        let good = s.is_some_and(|s| good_profile(&s.get_plain_content().unwrap_or_else(|_| s.content.clone()), get(d, &s.dict, "N").and_then(|n| n.as_i64().ok()).unwrap_or(0), self.level.first(), false));
                        if !good {
                            self.out.add(ByCopy, "profile", "A colour profile is damaged, or of a kind that is not allowed.", Some(page));
                        }
                    }
                    b"Indexed" | b"I" | b"Pattern" => {
                        if let Some(o) = a.get(1) {
                            self.space(d, page, o, res, depth + 1);
                        }
                    }
                    b"Separation" | b"DeviceN" => {
                        if let Some(o) = a.get(2) {
                            self.space(d, page, o, res, depth + 1);
                        }
                        if kind == b"Separation" {
                            let ink = a.get(1).and_then(|n| d.dereference(n).ok()?.1.as_name().ok()).unwrap_or_default().to_vec();
                            let mut how = vec![];
                            a.iter().skip(2).take(2).for_each(|o| spelled(d, o, &mut how, 0));
                            if *self.inks.entry(ink).or_insert_with(|| how.clone()) != how {
                                self.out.add(Picture, "ink", "The same ink is described in two ways.", Some(page));
                            }
                        } else {
                            let inks: Vec<Vec<u8>> = a.get(1).and_then(|n| d.dereference(n).ok()?.1.as_array().ok()).into_iter().flatten().filter_map(|n| Some(d.dereference(n).ok()?.1.as_name().ok()?.to_vec())).collect();
                            let more = a.get(4).and_then(|m| d.dereference(m).ok()?.1.as_dict().ok());
                            let known = more.and_then(|m| dict(d, m, "Colorants"));
                            if inks.len() > if self.level.first() { 8 } else { 32 } {
                                self.out.add(Picture, "ink", "Too many inks are mixed at once.", Some(page));
                            }
                            let usual = |n: &[u8]| matches!(n, b"Cyan" | b"Magenta" | b"Yellow" | b"Black" | b"None");
                            if !self.level.first() && inks.iter().any(|n| !usual(n) && !known.is_some_and(|k| k.has(n))) {
                                self.out.add(Picture, "ink", "A mixture of inks does not say what each ink looks like.", Some(page));
                            }
                            for (_, o) in known.into_iter().flat_map(|k| k.iter()) {
                                self.space(d, page, o, res, depth + 1);
                            }
                        }
                    }
                    b"DeviceGray" | b"DeviceRGB" | b"DeviceCMYK" => self.space(d, page, &a[0], res, depth + 1),
                    _ => {}
                }
            }
            _ => {}
        }
    }
    /// A picture, either an object of its own or one that stands in the content.
    fn image(&mut self, d: &Document, page: usize, x: &Dictionary, res: &Dictionary, own: Option<&Stream>) {
        let first = self.level.first();
        let on = |k: &str| get(d, x, k).and_then(|v| v.as_bool().ok()) == Some(true);
        let mask = on("ImageMask");
        let bits = get(d, x, "BitsPerComponent").and_then(|b| b.as_i64().ok());
        if on("Interpolate") {
            self.out.add(ByCopy, "picture", "A picture asks to be smoothed, which looks different in every program.", Some(page));
        }
        if x.has(b"Alternates") || x.has(b"OPI") {
            self.out.add(ByCopy, "picture", "A picture has other versions of itself beside it.", Some(page));
        }
        let filters = filter_names(d, x);
        let jpx = filters.iter().any(|f| f == "JPXDecode");
        let good = if mask { bits.is_none_or(|b| b == 1) } else { bits.is_none_or(|b| [1, 2, 4, 8].contains(&b) || b == 16 && !first) };
        if !good {
            self.out.add(Picture, "picture", "A picture is stored with a number of shades that is not allowed.", Some(page));
        }
        if jpx && first {
            self.out.add(Picture, "picture", "A picture is stored as JPEG 2000, which PDF/A-1 does not know.", Some(page));
        } else if jpx && !own.is_some_and(|s| good_jpx(&s.content, x.has(b"ColorSpace"))) {
            self.out.add(Picture, "picture", "A JPEG 2000 picture is stored in a way that is not allowed.", Some(page));
        }
        if first && get(d, x, "SMask").is_some_and(|m| m.as_name().is_err()) {
            self.out.add(Picture, "transparency", "A picture is partly transparent, which PDF/A-1 does not allow.", Some(page));
        }
        self.intent(d, page, x.get(b"Intent").ok());
        if let (Ok(c), false) = (x.get(b"ColorSpace"), mask) {
            self.space(d, page, c, res, 0);
        }
        for k in ["SMask", "Mask"] {
            if let Some(Object::Stream(m)) = get(d, x, k) {
                self.image(d, page, &m.dict, res, Some(m));
            }
        }
    }
    fn intent(&mut self, d: &Document, page: usize, o: Option<&Object>) {
        let n = o.and_then(|o| d.dereference(o).ok()?.1.as_name().ok());
        if n.is_some_and(|n| !INTENTS.iter().any(|i| i.as_bytes() == n)) {
            self.out.add(ByCopy, "content", "A way of matching colours is asked for that does not exist.", Some(page));
        }
    }
    fn look(&mut self, d: &Document, page: usize, g: &Dictionary) {
        let first = self.level.first();
        let named = |k: &str| get(d, g, k).map(|o| o.as_name().map(|n| String::from_utf8_lossy(n).into_owned()).unwrap_or_default());
        if g.has(b"TR") || named("TR2").is_some_and(|n| n != "Default") || g.has(b"HTP") {
            self.out.add(ByCopy, "content", "Settings for a certain printer change the colours.", Some(page));
        }
        if let Some(h) = dict(d, g, "HT").filter(|_| !first) {
            let kind = get(d, h, "HalftoneType").and_then(|v| v.as_i64().ok());
            if !matches!(kind, Some(1 | 5)) || h.has(b"HalftoneName") || h.has(b"TransferFunction") {
                self.out.add(ByCopy, "content", "Settings for a certain printer change the colours.", Some(page));
            }
        }
        self.intent(d, page, g.get(b"RI").ok());
        let blends: Vec<String> = match get(d, g, "BM") {
            Some(Object::Array(a)) => a.iter().filter_map(|n| Some(String::from_utf8_lossy(d.dereference(n).ok()?.1.as_name().ok()?).into_owned())).collect(),
            Some(_) => named("BM").into_iter().collect(),
            None => vec![],
        };
        if blends.iter().any(|b| !BLENDS.contains(&&**b)) {
            self.out.add(ByCopy, "transparency", "Colours are mixed in a way that does not exist.", Some(page));
        }
        let over = |k: &str| get(d, g, k).and_then(|v| v.as_bool().ok()) == Some(true);
        if !first && get(d, g, "OPM").and_then(|v| v.as_i64().ok()) == Some(1) && (over("OP") || over("op")) {
            self.out.add(ByCopy, "content", "Inks are printed over each other in a way that is not allowed.", Some(page));
        }
        if first {
            let clear = |k: &str| get(d, g, k).and_then(|v| v.as_float().ok()).is_some_and(|v| (v - 1.0).abs() > 1e-6);
            if g.has(b"SMask") && named("SMask").is_none_or(|n| n != "None") || clear("CA") || clear("ca") || blends.iter().any(|b| b != "Normal" && b != "Compatible") {
                self.out.add(Picture, "transparency", "Something is partly transparent, which PDF/A-1 does not allow.", Some(page));
            }
        }
    }
    fn fonts(&mut self, uses: &Uses, fonts: &HashMap<ObjectId, Rc<Font>>, d: &Document) {
        for (id, codes) in uses {
            let (Some(f), Ok(x)) = (fonts.get(id), d.get_dictionary(*id)) else { continue };
            for (help, rule, text, on) in font_faults(d, x, f, codes, self.level) {
                // What is wrong with the font as a whole matters where it is used.
                for u in codes.values().filter(|u| u.drawn || !on) {
                    u.pages.iter().for_each(|p| self.out.add(help, rule, text.clone(), Some(*p)));
                }
            }
            for (c, u) in codes {
                for (help, rule, text) in code_faults(f, *c, u.drawn, self.level) {
                    u.pages.iter().for_each(|p| self.out.add(help, rule, text.clone(), Some(*p)));
                }
            }
        }
    }
}
/// What is wrong with a font as a whole. The last value says that it only matters for text that is drawn.
pub(crate) fn font_faults(d: &Document, x: &Dictionary, f: &Font, codes: &BTreeMap<u32, Shown>, level: Standard) -> Vec<(Help, &'static str, String, bool)> {
    let mut out = vec![];
    let n = if f.name.is_empty() { "without a name".to_owned() } else { format!("“{}”", f.name) };
    if f.kind == Kind::Type3 {
        if !x.has(b"FirstChar") || !x.has(b"Widths") {
            out.push((Picture, "font", "A font made of drawings is described incompletely.".into(), false));
        }
        return out;
    }
    if !f.inside {
        out.push((Picture, "font missing", format!("The font {n} is not inside the file."), true));
        return out;
    }
    if f.program.is_none() {
        out.push((Picture, "font damaged", format!("The font {n} cannot be read."), true));
        return out;
    }
    let kids = list(d, x, "DescendantFonts");
    let base = kids.first().and_then(|k| d.dereference(k).ok()?.1.as_dict().ok()).unwrap_or(x);
    let about = dict(d, base, "FontDescriptor");
    if f.sealed() {
        out.push((Picture, "font table", format!("The table of codes of the font {n} is not in the file, so its text cannot be checked."), false));
    }
    let kind = about.and_then(|a| get(d, a, "FontFile3")?.as_stream().ok()).map(|s| name(d, &s.dict, "Subtype"));
    let sorted = kind.as_deref().is_none_or(|k| ["Type1C", "CIDFontType0C"].contains(&k) || k == "OpenType" && !level.first());
    let whole = f.wide() || x.has(b"FirstChar") && x.has(b"LastChar") && {
        let at = |k: &str| get(d, x, k).and_then(|v| v.as_i64().ok()).unwrap_or(0);
        list(d, x, "Widths").len() as i64 == at("LastChar") - at("FirstChar") + 1
    };
    if !sorted || !whole || !x.has_type(b"Font") || !base.has_type(b"Font") || f.name.is_empty() {
        out.push((ByCopy, "font", format!("The font {n} is described incompletely."), false));
    }
    match f.kind {
        Kind::WideTrueType if !base.has(b"CIDToGIDMap") => out.push((ByCopy, "font", format!("The font {n} is described incompletely."), false)),
        Kind::TrueType => {
            let coded = get(d, x, "Encoding");
            let plain = |o: &Object| o.as_name().is_ok_and(|n| n == b"WinAnsiEncoding" || n == b"MacRomanEncoding");
            let maps = crate::usage::tables(f);
            let good = if f.symbolic { coded.is_none() && (maps.len() == 1 || !level.first() && maps.contains(&(3, 0))) } else { coded.is_some_and(plain) && !maps.is_empty() && (level.first() || maps != [(3, 0)]) };
            if !good {
                out.push((ByCopy, "font codes", format!("It is not clear which letters the codes of the font {n} stand for."), false));
            }
        }
        _ => {}
    }
    if let Some(m) = f.cmap.as_ref().filter(|_| f.wide()) {
        let e = get(d, x, "Encoding").and_then(|e| e.as_stream().ok());
        let same = |k: &str| {
            let of = |x: &Dictionary| dict(d, x, "CIDSystemInfo").map(|i| string(d, i, k));
            e.is_some_and(|e| of(&e.dict) == of(base))
        };
        let up = e.is_some_and(|e| get(d, &e.dict, "WMode").and_then(|w| w.as_i64().ok()) == Some(1));
        if !same("Registry") || !same("Ordering") || up != m.upright {
            out.push((ByCopy, "font table", format!("The table of codes does not fit the font {n}."), false));
        }
    }
    let part = name(d, x, "BaseFont").contains('+');
    let lists = if f.wide() { "CIDSet" } else { "CharSet" };
    let has = about.is_some_and(|a| a.has(lists.as_bytes()));
    if part && (level.first() && !has && matches!(f.kind, Kind::Type1 | Kind::WideCff | Kind::WideTrueType) || has && !full_list(d, about.unwrap(), f, codes, level)) {
        out.push((ByCopy, "font list", format!("The list of the letters in the font {n} is missing or wrong."), false));
    }
    out
}
/// Does the list of the shapes that a font holds name all of them?
fn full_list(d: &Document, about: &Dictionary, f: &Font, codes: &BTreeMap<u32, Shown>, level: Standard) -> bool {
    use crate::glyphs::Program;
    if f.wide() {
        let Some(bits) = stream_data(d, about, "CIDSet") else { return false };
        let set = |c: usize| bits.get(c / 8).is_some_and(|b| b >> (7 - c % 8) & 1 == 1);
        // PDF/A-1 asks for what the text needs, and that means its blanks too. Later levels ask for every number that the
        // font has a place for, and for no other.
        if level.first() {
            return crate::usage::held(f, codes).iter().all(|c| set(*c as usize));
        }
        let all = crate::usage::numbered(f);
        return (1..(8 * bits.len()).max(65536)).all(|c| set(c) == u16::try_from(c).is_ok_and(|c| all.contains(&c)));
    }
    let Some(Program::Named(n)) = &f.program else { return true };
    let text = get(d, about, "CharSet").and_then(|o| o.as_str().ok()).map(|s| String::from_utf8_lossy(s).into_owned()).unwrap_or_default();
    let said: HashSet<&str> = text.split('/').map(str::trim).collect();
    n.names.keys().all(|k| k == ".notdef" || said.contains(k.as_str()))
}
pub(crate) fn code_faults(f: &Font, c: u32, drawn: bool, level: Standard) -> Vec<(Help, &'static str, String)> {
    let mut out = vec![];
    let n = if f.name.is_empty() { "without a name".into() } else { format!("“{}”", f.name) };
    if f.kind != Kind::Type3 && f.program.is_some() && !f.sealed() {
        match f.shape(c) {
            None if drawn => out.push((Picture, "letter missing", format!("The font {n} in the file has no shape for some of the text."))),
            None if !level.first() && !f.wide() && f.names.get(c as usize).is_some_and(|n| n.as_deref().is_none_or(|n| n == ".notdef")) && f.kind == Kind::Type1 => out.push((Picture, "letter missing", format!("The font {n} in the file has no shape for some of the text."))),
            None if !level.first() && f.wide() && f.cid(c) == 0 => out.push((Picture, "letter missing", format!("The font {n} in the file has no shape for some of the text."))),
            Some(g) if drawn && !f.own_width(g).is_some_and(|w| (w - f.width(c)).abs() <= 1.0) => out.push((Picture, "letter width", format!("The font {n} says other widths for its letters than the file."))),
            _ => {}
        }
    }
    if level == Standard::A2u && f.text(c).is_none_or(|t| t.chars().any(|c| matches!(c, '\0' | '\u{FEFF}' | '\u{FFFE}'))) {
        out.push((Picture, "text", format!("For some of the text in the font {n}, the file does not say which letters it stands for. PDF/A-2b allows that.")));
    }
    out
}
fn good_jpx(d: &[u8], coloured: bool) -> bool {
    // The boxes of the file: their length, their name and what is in them.
    fn boxes(d: &[u8]) -> Vec<(&[u8], &[u8])> {
        let (mut out, mut i) = (vec![], 0);
        while let Some(h) = d.get(i..i + 8) {
            let mut n = u32::from_be_bytes(h[..4].try_into().unwrap()) as usize;
            let mut head = 8;
            if n == 1 {
                n = d.get(i + 8..i + 16).map_or(0, |b| u64::from_be_bytes(b.try_into().unwrap()) as usize);
                head = 16;
            }
            let end = if n == 0 { d.len() } else { i.saturating_add(n).min(d.len()) };
            if end < i + head {
                break;
            }
            out.push((&h[4..8], &d[i + head..end]));
            i = end;
        }
        out
    }
    let all = boxes(d);
    let Some(jp2h) = all.iter().find(|b| b.0 == b"jp2h") else { return false };
    let inner = boxes(jp2h.1);
    let Some(i) = inner.iter().find(|b| b.0 == b"ihdr").filter(|b| b.1.len() >= 14) else { return false };
    let colours: Vec<_> = inner.iter().filter(|b| b.0 == b"colr" && b.1.len() >= 3).collect();
    let several = colours.len() > 1 && colours.iter().filter(|c| c.1[2] == 1).count() != 1;
    let named = |c: &[u8]| (1..=3).contains(&c[0]) && !(c[0] == 1 && c.get(3..7) == Some(&19u32.to_be_bytes()));
    let extra = inner.iter().find(|b| b.0 == b"cdef").map_or(0, |b| b.1.get(2..).unwrap_or_default().chunks_exact(6).filter(|c| c[3] != 0).count());
    let count = u16::from_be_bytes([i.1[8], i.1[9]]) as usize - extra.min(u16::from_be_bytes([i.1[8], i.1[9]]) as usize);
    let palette = inner.iter().any(|b| b.0 == b"pclr");
    [1, 3, 4].contains(&count) && i.1[10] != 255 && i.1[10] & 127 < 38 && !palette && (coloured || !several && colours.first().is_some_and(|c| named(c.1)))
}

impl Seer for Judge {
    fn stream(&mut self, d: &Document, page: usize, _: ObjectId, s: &Stream, own: bool) {
        let x = &s.dict;
        if x.has(b"PS") || x.has(b"Ref") || x.has(b"OPI") || name(d, x, "Subtype2") == "PS" {
            self.out.add(ByCopy, "content", "A drawing points to another file, or to instructions for printers only.", Some(page));
        }
        self.group(d, page, x);
        if s.get_plain_content().is_err() {
            self.out.add(Nothing, "damaged", "A part of the page cannot be read.", Some(page));
        }
        if !own {
            self.bare.resize(self.bare.len().max(page + 1), false);
            self.bare[page] = true;
        }
    }
    fn op(&mut self, d: &Document, page: usize, s: &[u8], op: &Op, res: &Dictionary, deep: usize) {
        let first = self.level.first();
        let last = || op.args.last().map(|a| word(s, a)).unwrap_or_default();
        if !known_op(&op.name) {
            self.out.add(ByCopy, "content", "The page has instructions that do not exist.", Some(page));
        }
        if deep >= 28 && op.name == b"q" {
            self.out.add(Picture, "content", "Settings are stacked too deep.", Some(page));
        }
        for a in &op.args {
            let t = &s[a.clone()];
            if t[0] == b'<' && t.get(1) != Some(&b'<') && t.iter().filter(|c| c.is_ascii_hexdigit()).count() % 2 == 1 {
                self.out.add(ByCopy, "content", "A text is written down incompletely.", Some(page));
            }
            if matches!(t[0], b'0'..=b'9' | b'-' | b'+' | b'.') {
                let v: f64 = std::str::from_utf8(t).ok().and_then(|t| t.parse().ok()).unwrap_or(0.0);
                if first && t.contains(&b'.') && v.abs() > 32767.0 || v.abs() > 3.403e38 || !t.contains(&b'.') && !(-2147483648.0..=2147483647.0).contains(&v) {
                    self.out.add(ByCopy, "number", "A number is too large.", Some(page));
                }
            }
        }
        // Names of things that the lists of the page do not have.
        let lost = |list: &str, n: &[u8]| !dict(d, res, list).is_some_and(|l| l.get(n).is_ok_and(|o| d.dereference(o).is_ok_and(|o| !o.1.is_null())));
        let missing = match op.name.as_slice() {
            b"Do" => lost("XObject", &last()),
            b"gs" => lost("ExtGState", &last()),
            b"sh" => lost("Shading", &last()),
            b"Tf" => op.args.first().is_none_or(|a| lost("Font", &word(s, a))),
            b"scn" | b"SCN" => op.args.last().is_some_and(|a| s[a.start] == b'/' && lost("Pattern", &word(s, a))),
            _ => false,
        };
        if missing {
            self.out.add(Picture, "content", "The page uses something that is not in the file.", Some(page));
            return;
        }
        match op.name.as_slice() {
            b"g" | b"G" => self.space(d, page, &"DeviceGray".into(), res, 0),
            b"rg" | b"RG" => self.space(d, page, &"DeviceRGB".into(), res, 0),
            b"k" | b"K" => self.space(d, page, &"DeviceCMYK".into(), res, 0),
            b"cs" | b"CS" => self.space(d, page, &Object::Name(last()), res, 0),
            b"ri" => self.intent(d, page, Some(&Object::Name(last()))),
            b"gs" => {
                if let Some(g) = dict(d, res, "ExtGState").and_then(|l| dict(d, l, &String::from_utf8_lossy(&last()))) {
                    self.look(d, page, g);
                }
            }
            b"sh" => {
                if let Some(c) = dict(d, res, "Shading").and_then(|l| dict(d, l, &String::from_utf8_lossy(&last()))).and_then(|x| x.get(b"ColorSpace").ok()) {
                    self.space(d, page, c, res, 0);
                }
            }
            b"scn" | b"SCN" => {
                let p = op.args.last().filter(|a| s[a.start] == b'/').and_then(|_| dict(d, dict(d, res, "Pattern")?, &String::from_utf8_lossy(&last())));
                if let Some(p) = p {
                    if let Some(c) = dict(d, p, "Shading").and_then(|x| x.get(b"ColorSpace").ok()) {
                        self.space(d, page, c, res, 0);
                    }
                    if let Some(g) = dict(d, p, "ExtGState") {
                        self.look(d, page, g);
                    }
                }
            }
            b"Do" => {
                let o = dict(d, res, "XObject").and_then(|l| l.get(&last()).ok()).and_then(|o| d.dereference(o).ok());
                if let Some((_, Object::Stream(i))) = o {
                    if is_image(i) {
                        self.image(d, page, &i.dict, res, Some(i));
                    } else if name(d, &i.dict, "Subtype") != "Form" {
                        self.out.add(ByCopy, "content", "A drawing points to another file, or to instructions for printers only.", Some(page));
                    }
                }
            }
            b"ID" => {
                let x = inline_dict(s, op);
                self.image(d, page, &x, res, None);
                if filter_names(d, &x).iter().any(|f| !FILTERS.contains(&&**f)) {
                    self.out.add(ByCopy, "packing", "Data is packed with a method that is not allowed (LZW).", Some(page));
                }
            }
            _ => {}
        }
    }
}
impl Judge {
    fn group(&mut self, d: &Document, page: usize, x: &Dictionary) {
        let Some(g) = dict(d, x, "Group").filter(|g| name(d, g, "S") == "Transparency") else { return };
        if self.level.first() {
            self.out.add(ByCopy, "transparency", "Something is marked as partly transparent, which PDF/A-1 does not allow.", Some(page));
        }
        if let Ok(c) = g.get(b"CS") {
            self.space(d, page, c, &Dictionary::new(), 0);
        }
    }
    /// The numbers, names and texts of an object, and the streams.
    fn plain(&mut self, d: &Document, o: &Object, depth: usize) {
        let first = self.level.first();
        match o {
            Object::Integer(i) if i32::try_from(*i).is_err() => self.out.add(ByCopy, "number", "A number is too large.", None),
            Object::Real(r) if first && r.abs() > 32767.0 => self.out.add(ByCopy, "number", "A number is too large.", None),
            Object::Name(n) if n.len() > 127 => self.out.add(Nothing, "name", "A name in the file is too long.", None),
            Object::String(s, _) if s.len() > if first { 65535 } else { 32767 } => self.out.add(Nothing, "text length", "A text in the file is too long.", None),
            Object::Array(a) => {
                if first && a.len() > 8191 {
                    self.out.add(Nothing, "list", "A list in the file is too long.", None);
                }
                a.iter().for_each(|o| self.plain(d, o, depth + 1));
            }
            Object::Dictionary(x) => self.keys(d, x, depth),
            Object::Stream(s) => {
                self.keys(d, &s.dict, depth);
                if ["F", "FFilter", "FDecodeParms"].iter().any(|k| s.dict.has(k.as_bytes())) {
                    self.out.add(Nothing, "outside", "Data of the file lies in another file.", None);
                }
                if filter_names(d, &s.dict).iter().any(|f| !FILTERS[..8].contains(&&**f)) && s.dict.has(b"Filter") {
                    self.out.add(ByCopy, "packing", "Data is packed with a method that is not allowed (LZW).", None);
                }
            }
            _ => {}
        }
    }
    fn keys(&mut self, d: &Document, x: &Dictionary, depth: usize) {
        if self.level.first() && x.len() > 4095 {
            self.out.add(Nothing, "list", "A list in the file is too long.", None);
        }
        if forbidden(d, x, self.level.first()) {
            let script = name(d, x, "S") == "JavaScript";
            self.out.add(ByCopy, "action", if script { "The file has scripts in it." } else { "The file starts something that is not allowed, such as another program or a film." }, None);
        }
        if x.has(b"EF") && self.level.part() < 3 {
            self.out.add(ByCopy, "files", format!("Other files are attached, which only PDF/A-3 allows{}.", if self.level.first() { "" } else { " in general" }), None);
        } else if x.has(b"EF") {
            let good = x.has(b"F") && x.has(b"UF") && !name(d, x, "AFRelationship").is_empty() && dict(d, x, "EF").and_then(|e| dict(d, e, "F")).is_some_and(|f| name(d, f, "Subtype").contains('/'));
            if !good {
                self.out.add(ByCopy, "files", "An attached file is described incompletely.", None);
            }
        }
        for (k, v) in x.iter() {
            if k.len() > 127 {
                self.out.add(Nothing, "name", "A name in the file is too long.", None);
            }
            self.plain(d, v, depth + 1);
        }
    }
    fn whole(&mut self, d: &Document, pages: &[ObjectId]) -> Result<()> {
        let first = self.level.first();
        let cat = d.catalog()?.clone();
        if cat.has(b"AA") {
            self.out.add(ByCopy, "action", "The file does something by itself when it is opened, closed or printed.", None);
        }
        let names = dict(d, &cat, "Names").cloned().unwrap_or_default();
        if names.has(b"JavaScript") {
            self.out.add(ByCopy, "action", "The file has scripts in it.", None);
        }
        if names.has(b"EmbeddedFiles") && self.level.part() < 3 {
            self.out.add(ByCopy, "files", format!("Other files are attached, which only PDF/A-3 allows{}.", if first { "" } else { " in general" }), None);
        }
        if names.has(b"AlternatePresentations") || cat.has(b"Requirements") || get(d, &cat, "NeedsRendering").and_then(|v| v.as_bool().ok()) == Some(true) {
            self.out.add(ByCopy, "whole", "The file asks for a certain program to be shown.", None);
        }
        if dict(d, &cat, "Perms").is_some_and(|p| p.iter().any(|(k, _)| k != b"DocMDP" && k != b"UR3")) {
            self.out.add(ByCopy, "whole", "The file has rights in it that do not exist.", None);
        }
        if let Some(oc) = dict(d, &cat, "OCProperties") {
            if first {
                self.out.add(ByCopy, "layers", "The file has layers, which PDF/A-1 does not allow.", None);
            } else {
                let all = refs(d, oc, "OCGs");
                let kinds: Vec<Dictionary> = dict(d, oc, "D").cloned().into_iter().chain(list(d, oc, "Configs").iter().filter_map(|c| d.dereference(c).ok()?.1.as_dict().ok().cloned())).collect();
                let titles: Vec<String> = kinds.iter().map(|c| string(d, c, "Name")).collect();
                fn listed(d: &Document, o: &Object, out: &mut Ids, depth: usize) {
                    match o {
                        Object::Reference(r) => match d.get_object(*r) {
                            Ok(Object::Array(a)) if depth < 32 => a.iter().for_each(|o| listed(d, o, out, depth + 1)),
                            _ => drop(out.insert(*r)),
                        },
                        Object::Array(a) if depth < 32 => a.iter().for_each(|o| listed(d, o, out, depth + 1)),
                        _ => {}
                    }
                }
                let ordered = kinds.iter().all(|c| {
                    let mut seen = Ids::new();
                    let order = get(d, c, "Order");
                    order.into_iter().for_each(|o| listed(d, o, &mut seen, 0));
                    order.is_none() || all.iter().all(|g| seen.contains(g))
                });
                if titles.iter().any(String::is_empty) || titles.iter().collect::<HashSet<_>>().len() < titles.len() || !ordered || kinds.iter().any(|c| c.has(b"AS")) {
                    self.out.add(ByCopy, "layers", "The layers of the file are described incompletely.", None);
                }
            }
        }
        if let Some(form) = dict(d, &cat, "AcroForm") {
            if get(d, form, "NeedAppearances").and_then(|v| v.as_bool().ok()) == Some(true) {
                self.out.add(ByCopy, "form", "The form asks the program to draw its fields anew.", None);
            }
            if form.has(b"XFA") {
                self.out.add(ByCopy, "form", "The form has a second version of itself in it (XFA).", None);
            }
            fn below(d: &Document, id: ObjectId, seen: &mut Ids) -> bool {
                seen.insert(id) && d.get_dictionary(id).is_ok_and(|x| x.has(b"AA") || refs(d, x, "Kids").into_iter().any(|k| below(d, k, seen)))
            }
            let mut seen = Ids::new();
            if refs(d, form, "Fields").into_iter().any(|f| below(d, f, &mut seen)) {
                self.out.add(ByCopy, "action", "Fields of the form start scripts or other actions.", None);
            }
            each_field(d, &mut |f| {
                let sig = f.value.as_ref().filter(|_| f.kind == b"Sig").and_then(|v| d.dereference(v).ok()?.1.as_dict().ok());
                if sig.is_some_and(|s| s.has(b"Contents")) {
                    self.out.add(ByCopy, "signature", "The file is signed. A signature would have to be checked in ways that this check does not know.", None);
                }
            });
        }
        for (i, id) in pages.iter().enumerate() {
            let p = d.get_dictionary(*id)?;
            if p.has(b"AA") || p.has(b"PresSteps") {
                self.out.add(ByCopy, "action", "A page does something by itself when it is opened or closed.", Some(i));
            }
            for k in ["MediaBox", "CropBox", "BleedBox", "TrimBox", "ArtBox"] {
                let b = crate::drawn::floats(d, p, k);
                if let ([l, b, r, t], false) = (&b[..], first) {
                    if ![(r - l).abs(), (t - b).abs()].iter().all(|v| (3.0..=14400.0).contains(v)) {
                        self.out.add(Nothing, "page size", "The page is too large or too small.", Some(i));
                    }
                }
            }
            self.group(d, i, p);
            for a in list(d, p, "Annots") {
                let Ok((_, Object::Dictionary(a))) = d.dereference(&a) else { continue };
                self.annot(d, i, a);
            }
        }
        Ok(())
    }
    fn annot(&mut self, d: &Document, page: usize, a: &Dictionary) {
        let first = self.level.first();
        let kind = name(d, a, "Subtype");
        if !allowed_annot(&kind, first) || kind == "FileAttachment" && self.level.part() < 3 {
            self.out.add(ByCopy, "annotation", "The page has a kind of note, film or sound that is not allowed.", Some(page));
        }
        let flags = get(d, a, "F").and_then(|f| f.as_i64().ok());
        let good = |f: i64| f & 4 != 0 && f & (1 | 2 | 32) == 0 && (first || f & 256 == 0);
        if !flags.map_or(kind == "Popup" && !first, good) {
            self.out.add(ByCopy, "annotation", "Something on the page is hidden, or would not be printed.", Some(page));
        }
        if first && get(d, a, "CA").and_then(|v| v.as_float().ok()).is_some_and(|v| v != 1.0) {
            self.out.add(ByCopy, "transparency", "A note is partly transparent, which PDF/A-1 does not allow.", Some(page));
        }
        if first && (a.has(b"C") || a.has(b"IC")) && self.target != Some(*b"RGB ") {
            self.out.add(ByCopy, "colour", "The file does not say how its colours are meant (it has no colour profile).", None);
        }
        let mut field = Some(a);
        let mut sort = String::new();
        for _ in 0..32 {
            let Some(f) = field else { break };
            sort = name(d, f, "FT");
            if !sort.is_empty() {
                break;
            }
            field = dict(d, f, "Parent");
        }
        let r = crate::drawn::floats(d, a, "Rect");
        let flat = matches!(r[..], [l, b, r, t] if l == r && b == t);
        let good = match dict(d, a, "AP") {
            None => !first && (flat || kind == "Popup" || kind == "Link") || first && kind != "Widget",
            Some(ap) => {
                let n = get(d, ap, "N");
                let button = kind == "Widget" && sort == "Btn";
                ap.len() == 1 && if button { n.is_some_and(|n| n.as_dict().is_ok_and(|n| n.iter().all(|(_, s)| d.dereference(s).is_ok_and(|s| s.1.as_stream().is_ok())))) } else { n.is_some_and(|n| n.as_stream().is_ok()) }
            }
        };
        if !good {
            self.out.add(ByCopy, "annotation", "A note or field does not say in the way that is asked for how it looks.", Some(page));
        }
        if kind == "Widget" && (a.has(b"A") || a.has(b"AA")) {
            self.out.add(ByCopy, "action", "Fields of the form start scripts or other actions.", Some(page));
        }
        if a.has(b"AA") {
            self.out.add(ByCopy, "action", "Something on the page does something by itself.", Some(page));
        }
    }
    fn target(&mut self, d: &Document, cat: &Dictionary) {
        let all: Vec<Dictionary> = list(d, cat, "OutputIntents").iter().filter_map(|o| d.dereference(o).ok()?.1.as_dict().ok().cloned()).collect();
        let held: Vec<ObjectId> = all.iter().filter_map(|o| o.get(b"DestOutputProfile").ok()?.as_reference().ok()).collect();
        if held.windows(2).any(|w| w[0] != w[1]) {
            self.out.add(ByCopy, "colour", "The file has several colour profiles for the whole of it.", None);
        }
        let ours = all.iter().find(|o| name(d, o, "S") == "GTS_PDFA1");
        let Some(s) = ours.and_then(|o| get(d, o, "DestOutputProfile")?.as_stream().ok()) else { return };
        let data = s.get_plain_content().unwrap_or_else(|_| s.content.clone());
        let n = get(d, &s.dict, "N").and_then(|n| n.as_i64().ok()).unwrap_or(0);
        if good_profile(&data, n, self.level.first(), true) {
            self.target = data[16..20].try_into().ok();
        } else {
            self.out.add(ByCopy, "profile", "A colour profile is damaged, or of a kind that is not allowed.", None);
        }
    }
}

/// The way the file is put together, byte by byte.
fn frame(b: &[u8], d: &Document, level: Standard, out: &mut Faults) {
    let mut bad = || out.add(ByCopy, "structure", "The file is not put together as strictly as the standard asks for.", None);
    let line = b.iter().position(|c| *c == b'\n' || *c == b'\r').unwrap_or(0);
    let mark = line + 1 + (b.get(line..line + 2) == Some(b"\r\n")) as usize;
    let version = b.starts_with(b"%PDF-1.") && line == 8 && (b'0'..=b'7').contains(&b[7]);
    let second = b.get(mark..mark + 5).is_some_and(|m| m[0] == b'%' && m[1..].iter().all(|c| *c > 127));
    let end = b.trim_ascii_end();
    if !version || !second || !end.ends_with(b"%%EOF") || b.len() - end.len() > 2 {
        bad();
    }
    if !d.trailer.get(b"ID").is_ok_and(|i| i.as_array().is_ok_and(|a| a.len() == 2 && a.iter().all(|s| s.as_str().is_ok_and(|s| !s.is_empty())))) {
        bad();
    }
    let blank = |c: Option<&u8>| matches!(c, Some(b'\n' | b'\r'));
    for (n, e) in &d.reference_table.entries {
        match e {
            XrefEntry::Compressed { .. } if level.first() => {
                bad();
                break;
            }
            XrefEntry::Normal { offset, generation } => {
                let at = *offset as usize;
                let head = format!("{n} {generation} obj");
                let good = b.get(at..).is_some_and(|s| s.starts_with(head.as_bytes()) && blank(s.get(head.len()))) && at > 0 && blank(b.get(at - 1));
                let whole = match d.objects.get(&(*n, *generation)) {
                    Some(Object::Stream(s)) => b.get(at..).is_some_and(|t| framed(t, s)),
                    _ => true,
                };
                if !good || !whole {
                    bad();
                    break;
                }
            }
            _ => {}
        }
    }
    if level.first() && d.objects.values().any(|o| o.as_stream().is_ok_and(|s| s.dict.has_type(b"XRef"))) || b.windows(5).any(|w| w == b"/XRef") && level.first() {
        bad();
    }
}
/// Does the data of a stream begin and end where its length says?
fn framed(t: &[u8], s: &Stream) -> bool {
    let n = s.content.len();
    let Some(at) = t.windows(6).take(1 << 16).position(|w| w == b"stream") else { return false };
    let from = match (t.get(at + 6), t.get(at + 7)) {
        (Some(b'\r'), Some(b'\n')) => at + 8,
        (Some(b'\n'), _) => at + 7,
        _ => return false,
    };
    let Some(rest) = t.get(from + n..) else { return false };
    let skip = if rest.starts_with(b"\r\n") { 2 } else if rest.starts_with(b"\n") || rest.starts_with(b"\r") { 1 } else { return false };
    rest[skip..].starts_with(b"endstream")
}

/// Everything in a file that breaks the rules of a level. An empty list means that this check found nothing.
pub(crate) fn judge(bytes: &[u8], level: Standard) -> Result<Vec<Fault>> {
    let mut d = Document::load_mem(bytes)?;
    let mut j = Judge { level, out: Faults::default(), target: None, inks: HashMap::new(), spaces: HashSet::new(), bare: vec![] };
    frame(bytes, &d, level, &mut j.out);
    let had = d.clone();
    crate::usage::lift_fonts(&mut d);
    let pages: Vec<ObjectId> = d.page_iter().collect();
    if d.trailer.has(b"Encrypt") {
        j.out.add(ByCopy, "lock", "The file is encrypted.", None);
    }
    let cat = d.catalog()?.clone();
    j.target(&d, &cat);
    j.whole(&d, &pages)?;
    let mut held = Ids::new();
    crate::walk::reach(&had, &Object::Dictionary(had.trailer.clone()), &mut held);
    for (_, o) in had.objects.iter().filter(|(id, o)| held.contains(id) && !o.as_stream().is_ok_and(|s| s.dict.has_type(b"XRef") || s.dict.has_type(b"ObjStm"))) {
        j.plain(&had, o, 0);
    }
    if !level.first() {
        let (mut had, mut odd) = (had, false);
        had.objects.iter_mut().filter(|o| held.contains(o.0)).for_each(|o| said(o.1, &mut |n| odd |= std::str::from_utf8(n).is_err()));
        if odd {
            j.out.add(ByCopy, "name", "The name of a font or of a colour is written in a way that only some programs can read.", None);
        }
    }
    let info = dict(&d, &d.trailer, "Info").cloned().unwrap_or_default();
    let about = get(&d, &cat, "Metadata").and_then(|m| m.as_stream().ok());
    let text = about.filter(|m| !m.dict.has(b"Filter")).map(|m| m.content.clone());
    for wrong in xmp::check(&d, text.as_deref(), &info, level) {
        j.out.add(ByCopy, "description", wrong, None);
    }
    for (i, p) in pages.iter().enumerate() {
        // Things that a page takes over from the list of pages are not its own.
        if !d.get_dictionary(*p)?.has(b"Resources") && !resources(&d, *p).is_empty() && !level.first() {
            j.out.add(ByCopy, "structure", "The file is not put together as strictly as the standard asks for.", Some(i));
        }
    }
    let mut f = Follow::new(&d, &mut j);
    for (i, p) in pages.iter().enumerate() {
        f.page(i, *p);
    }
    let (uses, fonts) = (f.uses, f.fonts);
    j.fonts(&uses, &fonts, &d);
    if !level.first() {
        for i in (0..j.bare.len()).filter(|i| j.bare[*i]).collect::<Vec<_>>() {
            j.out.add(ByCopy, "structure", "The file is not put together as strictly as the standard asks for.", Some(i));
        }
    }
    Ok(j.out.list())
}

impl Doc {
    /// What keeps this file from being a file of this level.
    pub fn check_standard(&mut self, level: Standard) -> Result<Vec<Fault>> {
        let b = match &self.path {
            // As it is on the disk, because the way it is written counts too.
            Some(p) if !self.dirty() && self.lock.is_none() => std::fs::read(p)?,
            _ => self.bytes()?.to_vec(),
        };
        let mut out = judge(&b, level)?;
        if self.lock.is_some() {
            out.insert(0, Fault { rule: "lock", text: "The file is encrypted.".into(), pages: vec![], help: ByCopy });
        }
        Ok(out)
    }
}

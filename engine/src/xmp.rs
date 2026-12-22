//! The description of a file that other programs read: who wrote it, when, and which standard it follows.
use crate::file::*;
use crate::standard::Standard;
use lopdf::{decode_text_string, text_string, Dictionary, Document, Object};

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const DC: &str = "http://purl.org/dc/elements/1.1/";
const XMP: &str = "http://ns.adobe.com/xap/1.0/";
const PDF: &str = "http://ns.adobe.com/pdf/1.3/";
const ID: &str = "http://www.aiim.org/pdfa/ns/id/";
const UA: &str = "http://www.aiim.org/pdfua/ns/id/";
const EXTENSION: &str = "http://www.aiim.org/pdfa/ns/extension/";
/// Lists of properties that need no explanation in the file.
const KNOWN: [&str; 16] = [
    DC, XMP, PDF, ID, EXTENSION, "http://ns.adobe.com/xap/1.0/rights/", "http://ns.adobe.com/xap/1.0/mm/", "http://ns.adobe.com/xap/1.0/bj/", "http://ns.adobe.com/xap/1.0/t/pg/", "http://ns.adobe.com/xmp/1.0/DynamicMedia/", "http://ns.adobe.com/photoshop/1.0/",
    "http://ns.adobe.com/camera-raw-settings/1.0/", "http://ns.adobe.com/tiff/1.0/", "http://ns.adobe.com/exif/1.0/", "http://ns.adobe.com/exif/1.0/aux/", RDF,
];

/// A moment, as `YYYY-MM-DDThh:mm:ss` with the distance to the time in London in minutes.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Moment([i64; 6], i64);
impl Moment {
    /// Reads `D:20261222140359+06'00'` as well as `2026-12-22T14:03:59+06:00`. What is left out counts as zero.
    pub fn read(s: &str) -> Option<Moment> {
        let s = s.trim().trim_start_matches("D:");
        let day = if s.get(4..5) == Some("-") { s.find('T').unwrap_or(s.len()) } else { s.len() };
        // The sign of the distance comes after the time, not between the parts of the day.
        let cut = s.char_indices().skip(8).find(|(i, c)| matches!(c, 'Z' | 'z' | '+') || *c == '-' && (*i > day || day == s.len() && !s.contains('T'))).map_or(s.len(), |c| c.0);
        let digits = |s: &str| s.chars().filter(char::is_ascii_digit).collect::<String>();
        let (t, z) = (digits(s.get(..cut)?), digits(s.get(cut..)?));
        let part = |s: &str, a: usize, n: usize, or: i64| s.get(a..a + n).map_or(Some(or), |v| v.parse().ok());
        let v = [part(&t, 0, 4, 0)?, part(&t, 4, 2, 1)?, part(&t, 6, 2, 1)?, part(&t, 8, 2, 0)?, part(&t, 10, 2, 0)?, part(&t, 12, 2, 0)?];
        let good = t.len() >= 4 && (1..=9999).contains(&v[0]) && (1..=12).contains(&v[1]) && (1..=31).contains(&v[2]) && v[3] < 24 && v[4] < 60 && v[5] < 60;
        let off = part(&z, 0, 2, 0)? * 60 + part(&z, 2, 2, 0)?;
        (good && off < 24 * 60).then_some(Moment(v, if s[cut..].starts_with('-') { -off } else { off }))
    }
    fn zone(&self, apart: &str) -> String {
        if self.1 == 0 { "Z".into() } else { format!("{}{:02}{apart}{:02}", if self.1 < 0 { '-' } else { '+' }, self.1.abs() / 60, self.1.abs() % 60) }
    }
    pub fn iso(&self) -> String {
        let [y, m, d, h, i, s] = self.0;
        format!("{y:04}-{m:02}-{d:02}T{h:02}:{i:02}:{s:02}{}", self.zone(":"))
    }
    pub fn pdf(&self) -> String {
        let [y, m, d, h, i, s] = self.0;
        let z = self.zone("'");
        format!("D:{y:04}{m:02}{d:02}{h:02}{i:02}{s:02}{z}{}", if z == "Z" { "" } else { "'" })
    }
}

/// Text that may stand in XML: without the signs that control old printers.
fn clean(s: &str) -> String {
    s.chars().filter(|c| !c.is_control() || matches!(c, '\t' | '\n')).filter(|c| !matches!(c, '\u{FFFE}' | '\u{FFFF}')).collect::<String>().trim().to_owned()
}
fn escaped(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
}
fn words(d: &Document, x: &Dictionary, key: &str) -> Option<String> {
    get(d, x, key).and_then(|v| decode_text_string(v).ok()).map(|t| clean(&t)).filter(|t| !t.is_empty())
}
/// The value of a property: its own text, or the first entry of its list.
fn property(doc: &roxmltree::Document, space: &str, key: &str) -> Vec<String> {
    let text = |n: roxmltree::Node| n.descendants().filter(|c| c.is_text()).filter_map(|c| c.text()).collect::<String>();
    for n in doc.descendants() {
        if let Some(v) = n.attribute((space, key)).filter(|_| n.has_tag_name((RDF, "Description"))) {
            return vec![v.to_owned()];
        }
        if n.has_tag_name((space, key)) {
            let list: Vec<String> = n.descendants().filter(|c| c.has_tag_name((RDF, "li"))).map(text).collect();
            return if list.is_empty() { vec![text(n)] } else { list };
        }
    }
    vec![]
}

/// Makes the short facts of a file tidy, and writes the same facts as XMP.
pub(crate) fn describe(d: &Document, info: &mut Dictionary, old: Option<&[u8]>, level: Standard, now: &str) -> String {
    let old = old.map(|o| String::from_utf8_lossy(o).into_owned()).unwrap_or_default();
    let old = roxmltree::Document::parse(old.trim_start_matches('\u{FEFF}').trim_matches('\0')).ok();
    let had = |space: &str, key: &str| old.as_ref().map(|o| property(o, space, key)).unwrap_or_default().iter().map(|t| clean(t)).filter(|t| !t.is_empty()).collect::<Vec<_>>();
    // Text goes by the short facts, which programs show, and by the old description where those are silent.
    for (key, space, name) in [("Title", DC, "title"), ("Author", DC, "creator"), ("Subject", DC, "description"), ("Keywords", PDF, "Keywords"), ("Creator", XMP, "CreatorTool"), ("Producer", PDF, "Producer")] {
        match words(d, info, key).or_else(|| Some(had(space, name).join(", ")).filter(|t| !t.is_empty())) {
            Some(t) => info.set(key, text_string(&t)),
            None => drop(info.remove(key.as_bytes())),
        }
    }
    let created = words(d, info, "CreationDate").and_then(|t| Moment::read(&t)).or_else(|| Moment::read(had(XMP, "CreateDate").first()?));
    let changed = Moment::read(now);
    for (key, m) in [("CreationDate", &created), ("ModDate", &changed)] {
        match m {
            Some(m) => info.set(key, Object::string_literal(m.pdf())),
            None => drop(info.remove(key.as_bytes())),
        }
    }
    let said = |k: &str| words(d, info, k).map(|t| escaped(&t));
    let mut out = String::from("<?xpacket begin=\"\u{FEFF}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\n<rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\n");
    let mut part = |prefix: &str, space: &str, body: String| {
        if !body.is_empty() {
            out += &format!("<rdf:Description rdf:about=\"\" xmlns:{prefix}=\"{space}\">\n{body}</rdf:Description>\n");
        }
    };
    part("pdfaid", ID, format!("<pdfaid:part>{}</pdfaid:part>\n<pdfaid:conformance>{}</pdfaid:conformance>\n", level.part(), level.letter()));
    let other = |key: &str, t: String| format!("<dc:{key}><rdf:Alt><rdf:li xml:lang=\"x-default\">{t}</rdf:li></rdf:Alt></dc:{key}>\n");
    let mut dc = String::from("<dc:format>application/pdf</dc:format>\n");
    dc.extend(said("Title").map(|t| other("title", t)));
    dc.extend(said("Author").map(|t| format!("<dc:creator><rdf:Seq><rdf:li>{t}</rdf:li></rdf:Seq></dc:creator>\n")));
    dc.extend(said("Subject").map(|t| other("description", t)));
    dc.extend(had(DC, "rights").first().map(|t| other("rights", escaped(t))));
    part("dc", DC, dc);
    let mut x = String::new();
    x.extend(said("Creator").map(|t| format!("<xmp:CreatorTool>{t}</xmp:CreatorTool>\n")));
    x.extend(created.map(|m| format!("<xmp:CreateDate>{}</xmp:CreateDate>\n", m.iso())));
    x.extend(changed.map(|m| format!("<xmp:ModifyDate>{0}</xmp:ModifyDate>\n<xmp:MetadataDate>{0}</xmp:MetadataDate>\n", m.iso())));
    part("xmp", XMP, x);
    let mut p = String::new();
    p.extend(said("Keywords").map(|t| format!("<pdf:Keywords>{t}</pdf:Keywords>\n")));
    p.extend(said("Producer").map(|t| format!("<pdf:Producer>{t}</pdf:Producer>\n")));
    part("pdf", PDF, p);
    // The mark for files that everybody can read out loud has to be explained in the file itself.
    if had(UA, "part").first().is_some_and(|p| p == "1") {
        part("pdfuaid", UA, "<pdfuaid:part>1</pdfuaid:part>\n".into());
        out += &format!(
            "<rdf:Description rdf:about=\"\" xmlns:pdfaExtension=\"{EXTENSION}\" xmlns:pdfaSchema=\"http://www.aiim.org/pdfa/ns/schema#\" xmlns:pdfaProperty=\"http://www.aiim.org/pdfa/ns/property#\">\n<pdfaExtension:schemas><rdf:Bag><rdf:li rdf:parseType=\"Resource\">\n<pdfaSchema:schema>PDF/UA identification</pdfaSchema:schema>\n<pdfaSchema:namespaceURI>{UA}</pdfaSchema:namespaceURI>\n<pdfaSchema:prefix>pdfuaid</pdfaSchema:prefix>\n<pdfaSchema:property><rdf:Seq><rdf:li rdf:parseType=\"Resource\">\n<pdfaProperty:name>part</pdfaProperty:name>\n<pdfaProperty:valueType>Integer</pdfaProperty:valueType>\n<pdfaProperty:category>internal</pdfaProperty:category>\n<pdfaProperty:description>The part of PDF/UA that the file follows</pdfaProperty:description>\n</rdf:li></rdf:Seq></pdfaSchema:property>\n</rdf:li></rdf:Bag></pdfaExtension:schemas>\n</rdf:Description>\n"
        );
    }
    out + "</rdf:RDF>\n</x:xmpmeta>\n<?xpacket end=\"w\"?>"
}

/// The level that a file says it follows, such as `2B`.
pub(crate) fn claim(text: &[u8]) -> Option<String> {
    let t = std::str::from_utf8(text).ok()?;
    let doc = roxmltree::Document::parse(t.trim_start_matches('\u{FEFF}')).ok()?;
    let one = |k: &str| property(&doc, ID, k).first().map(|v| v.trim().to_owned()).unwrap_or_default();
    Some(one("part") + &one("conformance")).filter(|c| !c.is_empty())
}
/// What is wrong with the description. Nothing if it is as the standard wants it.
pub(crate) fn check(d: &Document, text: Option<&[u8]>, info: &Dictionary, level: Standard) -> Vec<String> {
    let none = || vec!["The file has no description that says which standard it follows.".to_owned()];
    let Some(t) = text.and_then(|t| std::str::from_utf8(t).ok()) else { return none() };
    let head = t.split("?>").next().unwrap_or_default();
    let Ok(doc) = roxmltree::Document::parse(t.trim_start_matches('\u{FEFF}')) else { return none() };
    let mut out = vec![];
    let fits = claim(t.as_bytes()).is_some_and(|c| {
        let (part, letter) = c.split_at(1);
        part == level.part().to_string() && if level == Standard::A2u { ["U", "A"].contains(&letter) } else { ["B", "A"].contains(&letter) || !level.first() && letter == "U" }
    });
    if !fits {
        out.push(format!("The file does not say that it follows {}.", level.name()));
    }
    if !head.starts_with("<?xpacket") || head.contains("bytes=") || head.contains("encoding=") {
        out.push("The description of the file is written in an old way.".into());
    }
    let mut same = true;
    for (key, space, name) in [("Title", DC, "title"), ("Author", DC, "creator"), ("Subject", DC, "description"), ("Keywords", PDF, "Keywords"), ("Creator", XMP, "CreatorTool"), ("Producer", PDF, "Producer")] {
        if let Some(v) = get(d, info, key).and_then(|v| decode_text_string(v).ok()) {
            same &= property(&doc, space, name) == [v];
        }
    }
    for (key, name) in [("CreationDate", "CreateDate"), ("ModDate", "ModifyDate")] {
        if let Some(v) = get(d, info, key).and_then(|v| decode_text_string(v).ok()) {
            same &= Moment::read(&v).is_some() && property(&doc, XMP, name).first().and_then(|v| Moment::read(v)) == Moment::read(&v);
        }
    }
    if !same {
        out.push("The file describes itself in two ways that do not agree (title, author, dates).".into());
    }
    let explained: Vec<&str> = doc.descendants().filter(|n| n.has_tag_name(("http://www.aiim.org/pdfa/ns/schema#", "namespaceURI"))).filter_map(|n| n.text()).collect();
    let strange = |s: Option<&str>| s.is_some_and(|s| !KNOWN.contains(&s) && !explained.contains(&s) && s != "http://www.w3.org/XML/1998/namespace");
    let unknown = doc.descendants().filter(|n| n.has_tag_name((RDF, "Description")) && n.parent().is_some_and(|p| p.has_tag_name((RDF, "RDF")))).any(|n| n.attributes().any(|a| strange(a.namespace())) || n.children().filter(|c| c.is_element()).any(|c| strange(c.tag_name().namespace())));
    if unknown {
        out.push("The description of the file has entries that it does not explain.".into());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn moments() {
        let m = Moment::read("D:20261222140359+06'00'").unwrap();
        assert_eq!((m.iso().as_str(), m.pdf().as_str()), ("2026-12-22T14:03:59+06:00", "D:20261222140359+06'00'"));
        assert_eq!(Moment::read(&m.iso()), Some(m));
        assert_eq!(Moment::read("D:20261222140359-05'30").unwrap().iso(), "2026-12-22T14:03:59-05:30");
        assert_eq!(Moment::read("D:20261222140359Z").unwrap().pdf(), "D:20261222140359Z");
        assert_eq!(Moment::read("2026-12-22").unwrap().iso(), "2026-12-22T00:00:00Z");
        assert_eq!(Moment::read("D:2026").unwrap().iso(), "2026-01-01T00:00:00Z");
        for bad in ["", "yesterday", "D:20261322", "D:20261222256100"] {
            assert_eq!(Moment::read(bad), None, "{bad}");
        }
    }
}

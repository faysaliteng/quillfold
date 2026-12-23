//! Microsoft's sensitivity labels: what other programs have written about them into a file is read and shown. Giving a file
//! such a label, and opening what Microsoft's rights service protects, needs a contract with Microsoft, so neither is done.
use crate::file::*;
use lopdf::{decode_text_string, Dictionary, Document, Object};
use serde::Serialize;
use std::collections::BTreeMap;

/// A label that a file carries.
#[derive(Serialize, Debug, Clone, Default, PartialEq)]
pub struct Label {
    /// Empty if the file only holds its number.
    pub name: String,
    /// The day it was set, such as 2026-12-22, or empty.
    pub since: String,
    /// hand, rule, or empty if the file does not say.
    pub by: &'static str,
    /// What the label has put on the pages: header, footer, watermark.
    pub marks: Vec<&'static str>,
    /// The label says that the file is protected.
    pub protected: bool,
}

const START: &str = "MSIP_Label_";
type Found = BTreeMap<String, BTreeMap<String, String>>;

/// Takes `MSIP_Label_`, the number of the label, and the name of the entry apart.
fn note(found: &mut Found, key: &str, value: String) {
    let Some((id, what)) = key.strip_prefix(START).and_then(|r| r.split_once('_')) else { return };
    if id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-') {
        found.entry(id.to_lowercase()).or_default().entry(what.to_lowercase()).or_insert(value);
    }
}
/// The entries in the second description of a file, as elements or in the short way as parts of a tag.
fn described(found: &mut Found, xml: &str) {
    for (at, _) in xml.match_indices(START) {
        let rest = &xml[at..];
        let end = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-')).unwrap_or(rest.len());
        let closing = xml[..at].rfind('<').is_some_and(|i| xml[i..].starts_with("</"));
        let after = &rest[end..];
        let value = if closing {
            None
        } else if let Some(v) = after.strip_prefix('>') {
            v.find('<').map(|n| &v[..n])
        } else {
            let v = after.trim_start().strip_prefix('=').map(str::trim_start);
            v.and_then(|v| { let q = v.chars().next().filter(|c| matches!(c, '"' | '\''))?; v[1..].find(q).map(|n| &v[1..n + 1]) })
        };
        if let Some(v) = value {
            note(found, &rest[..end], v.trim().replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&amp;", "&"));
        }
    }
}
/// The labels of a file that are in force.
pub(crate) fn labels(f: &Document, info: &Dictionary) -> Vec<Label> {
    let mut found = Found::new();
    for (k, _) in info.iter() {
        let k = String::from_utf8_lossy(k);
        if let Some(v) = get(f, info, &k).and_then(|v| decode_text_string(v).ok()) {
            note(&mut found, &k, v);
        }
    }
    let xml = f.catalog().ok().and_then(|c| get(f, c, "Metadata")).and_then(|o| o.as_stream().ok()).and_then(|s| s.get_plain_content().ok());
    if let Some(x) = xml {
        described(&mut found, &String::from_utf8_lossy(&x));
    }
    let on = |m: &BTreeMap<String, String>| m.get("enabled").is_some_and(|v| v.eq_ignore_ascii_case("true"));
    found.into_values().filter(on).map(|m| {
        let text = |k: &str| m.get(k).map_or("", |v| v.trim());
        let bits = text("contentbits").parse::<u32>().unwrap_or(0);
        let day = text("setdate").get(..10).filter(|d| d.bytes().enumerate().all(|(i, b)| if i == 4 || i == 7 { b == b'-' } else { b.is_ascii_digit() }));
        Label {
            name: text("name").into(),
            since: day.unwrap_or_default().into(),
            by: match &*text("method").to_lowercase() {
                "privileged" => "hand",
                "standard" => "rule",
                _ => "",
            },
            marks: [(1, "header"), (2, "footer"), (4, "watermark")].into_iter().filter(|(b, _)| bits & b != 0).map(|(_, n)| n).collect(),
            protected: bits & 8 != 0,
        }
    }).collect()
}

/// What a file cannot be opened for that is protected by Microsoft's rights service.
pub const RIGHTS: &str = "This PDF is protected by Microsoft's rights service (a sensitivity label or IRM). Quillfold cannot open it. Microsoft Edge can, if you were given the right to read it.";
/// Whether data that does not open is such a file: either packed as a whole, or with that way of protection.
pub(crate) fn rights(data: &[u8]) -> bool {
    data.starts_with(b".pfile") || data.windows(21).any(|w| w == b"/MicrosoftIRMServices")
}

impl crate::Doc {
    /// Whether the pages are only a cover, and the real document lies protected inside (ISO 32000-2, 7.6.7). Gives the name of the
    /// protection.
    pub fn cover_of(&self) -> anyhow::Result<Option<String>> {
        let f = self.parsed()?;
        let own = f.catalog().map(|c| list(&f, c, "AF").to_vec()).unwrap_or_default();
        let all = crate::attach::listed(&f).into_iter().map(|(_, o)| o).chain(own);
        let mut specs = all.filter_map(|o| match o {
            Object::Reference(r) => f.get_dictionary(r).ok().cloned(),
            o => o.as_dict().ok().cloned(),
        });
        Ok(specs.find(|x| name(&f, x, "AFRelationship") == "EncryptedPayload").map(|x| dict(&f, &x, "EP").map(|e| name(&f, e, "Subtype")).unwrap_or_default()))
    }
}

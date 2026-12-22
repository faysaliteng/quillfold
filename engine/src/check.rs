//! Checks the signatures in a document, and says in plain words what was found and what was not checked.
use crate::append::{each_field, limit, load, sig_fields, SigField};
use crate::cms::{self, Fault, Kind};
use crate::file::{dict, get, list, name};
use crate::ids::{person, Person};
use crate::trust::trusted;
use crate::{Doc, Rect};
use anyhow::{Context, Result};
use lopdf::{Dictionary, Document, Object, ObjectId};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashSet};

#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum State {
    /// Nothing has changed since.
    Whole,
    /// The signed part is as it was, and what came later is of a kind that signatures allow.
    Later,
    /// The signed part is as it was, but what the document shows now is something else.
    Changed,
    /// The signature is wrong.
    Bad,
    /// This program cannot tell.
    Unknown,
}

/// What is known about whose certificate it is.
#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Trust {
    /// The person at this computer put the certificate on their own list.
    Own,
    System,
    No,
    Unknown,
}

#[derive(Serialize, Clone, Debug)]
pub struct SignatureView {
    pub field: String,
    /// Where it shows, if it does.
    pub at: Option<(usize, Rect)>,
    /// Only a time stamp, which nobody signed.
    pub stamp: bool,
    /// The limit for later changes that a certifying signature sets.
    pub certifies: Option<u8>,
    pub person: Option<Person>,
    /// The certificate of the signer, as a file for the list of trusted ones.
    #[serde(skip)]
    pub certificate: Option<Vec<u8>>,
    pub state: State,
    pub trust: Trust,
    pub headline: String,
    pub facts: Vec<String>,
    /// How much of the file belongs to the version that was signed.
    pub covers: Option<usize>,
}

impl Doc {
    /// Checks all signatures in the document as it would be saved now. `own` are the certificates that the person trusts.
    pub fn check_signatures(&mut self, own: &[Vec<u8>]) -> Result<Vec<SignatureView>> {
        if self.signed && self.lock.as_ref().is_some_and(|l| l.for_chosen()) {
            anyhow::bail!("This document is encrypted for chosen people. Signatures in such files cannot be checked here.");
        }
        let bytes = self.to_bytes()?;
        let password = self.lock.as_ref().map(|l| l.password().to_owned()).unwrap_or_default();
        let now = load(&bytes, &password)?;
        let mut out = vec![];
        for f in sig_fields(&now) {
            let Some(sig) = &f.value else { continue };
            let mut v = one(&bytes, &password, &now, &f, sig, own);
            v.at = crate::sign::spot(&now, f.widgets.first()).and_then(|s| {
                let r = self.geo(s.page).ok()?.view_rect(s.rect[0], s.rect[1], s.rect[2], s.rect[3]);
                (r.w >= 1.0 && r.h >= 1.0).then_some((s.page, r))
            });
            out.push(v);
        }
        // In the order in which they were made.
        out.sort_by_key(|v| v.covers.unwrap_or(usize::MAX));
        Ok(out)
    }
    /// The file as it was when the signature in this field was made.
    pub fn signed_version(&mut self, field: &str) -> Result<Vec<u8>> {
        let v = self.check_signatures(&[])?.into_iter().find(|v| v.field == field).context("That signature is no longer there.")?;
        let end = v.covers.context("The version that was signed cannot be told apart in this file.")?;
        let mut b = self.to_bytes()?;
        b.truncate(end);
        Ok(b)
    }
}

pub(crate) fn time(t: i64) -> String {
    chrono::DateTime::from_timestamp(t, 0).map_or("an unknown time".into(), |t| t.with_timezone(&chrono::Local).format("%Y-%m-%d %H:%M %:z").to_string())
}

fn one(bytes: &[u8], password: &str, now: &Document, f: &SigField, sig: &Dictionary, own: &[Vec<u8>]) -> SignatureView {
    let sub = name(now, sig, "SubFilter");
    let mut v = SignatureView {
        field: f.name.clone(),
        at: None,
        stamp: sub == "ETSI.RFC3161",
        certifies: limit(now, sig),
        person: None,
        certificate: None,
        state: State::Bad,
        trust: Trust::Unknown,
        headline: String::new(),
        facts: vec![],
        covers: None,
    };
    let fail = |mut v: SignatureView, why: Fault| {
        let (state, head, why) = match why {
            Fault::Bad(w) => (State::Bad, "This signature is not valid.", w),
            Fault::Unknown(w) => (State::Unknown, "This signature could not be checked.", w),
        };
        (v.state, v.headline) = (state, head.into());
        v.facts.insert(0, why);
        v
    };
    let (start, end, stop) = match range(bytes, now, sig) {
        Ok(r) => r,
        Err(why) => return fail(v, why),
    };
    let kind = match &sub[..] {
        "ETSI.RFC3161" => Kind::Stamp,
        "adbe.pkcs7.sha1" => Kind::Sha1Inside,
        "adbe.pkcs7.detached" | "ETSI.CAdES.detached" => Kind::Apart,
        _ => return fail(v, Fault::Unknown("It is of an old or unusual kind that this program does not know.".into())),
    };
    let raw = get(now, sig, "Contents").and_then(|c| c.as_str().ok()).unwrap_or_default();
    let parts = [&bytes[..start], &bytes[end..stop]];
    let c = match cms::check(raw, &parts, kind) {
        Ok(c) => c,
        Err(why) => return fail(v, why),
    };
    // From here on, the bytes are right. The rest is about what they mean, and who signed.
    let who = person(&c.cert);
    let mut proven = None;
    if kind == Kind::Stamp {
        match cms::check_stamp(raw, &parts) {
            Ok(s) => {
                proven = Some(s.when);
                v.facts.push(format!("The time stamp says that this version existed on {}.", time(s.when)));
            }
            Err(why) => return fail(v, why),
        }
    } else {
        let told = c.when.or_else(|| get(now, sig, "M").and_then(|m| date(&crate::append::words(m))));
        if let Some(t) = told {
            v.facts.push(format!("Signed on {}, going by the clock of the signer's computer.", time(t)));
        }
        match &c.stamp {
            Some(Ok(s)) => {
                let sure = trusted(&s.certs) == Some(true);
                if sure {
                    proven = Some(s.when);
                }
                v.facts.push(format!("A time stamp from {} says that the signature existed on {}.{}", s.by, time(s.when), if sure { "" } else { " Your system does not vouch for that time stamp server." }));
            }
            Some(Err(_)) => v.facts.push("The time stamp in this signature is not valid, so it proves nothing about the time.".into()),
            None => {}
        }
        for (k, what) in [("Reason", "Reason"), ("Location", "Place"), ("ContactInfo", "Contact")] {
            let t = get(now, sig, k).map(crate::append::words).unwrap_or_default();
            if !t.trim().is_empty() {
                v.facts.push(format!("{what}, as the signer wrote it: {}", t.trim()));
            }
        }
        // Programs show this name, but the signer can write any name there.
        let shown = get(now, sig, "Name").map(crate::append::words).unwrap_or_default();
        if !shown.trim().is_empty() && shown.trim() != who.name {
            v.facts.push(format!("The signature carries the name \"{}\", but the certificate is for \"{}\".", shown.trim(), who.name));
        }
    }
    v.facts.extend(c.weak.clone());
    v.trust = identity(&c, &who, own, proven, &mut v.facts);
    v.certificate = c.certs.first().cloned();
    v.person = Some(who);
    v.covers = Some(stop);

    let later = if bytes[stop..].iter().all(u8::is_ascii_whitespace) {
        Later::default()
    } else {
        match load(&bytes[..stop], password) {
            Ok(old) if old.xref_recovery.is_none() => {
                // The entry that is read now has to be the one that was signed.
                let same = sig_fields(&old).iter().any(|o| o.id == f.id && o.value.as_ref().is_some_and(|o| crate::append::same(&o.clone().into(), &sig.clone().into())));
                if !same {
                    return fail(v, Fault::Bad("What the document says about this signature is not what was signed.".into()));
                }
                Later::between(&old, now)
            }
            _ => return fail(v, Fault::Bad("The signed part is not a complete document, so the signature does not vouch for what is shown.".into())),
        }
    };
    let locked = later.filled.iter().any(|n| locks(now, sig, n));
    let refused = match v.certifies {
        Some(1) => later.signatures + later.filled.len() + later.comments.len() > 0,
        Some(2) => !later.comments.is_empty(),
        _ => false,
    } || locked;
    let what = if v.stamp { "time stamp was made" } else { "document was signed" };
    (v.state, v.headline) = if !later.other.is_empty() {
        (State::Changed, format!("The document no longer shows what it showed when the {what}."))
    } else if refused {
        (State::Changed, "The document was changed later in a way that the signer did not allow.".into())
    } else if later.any() {
        (State::Later, format!("The signed part is unchanged. Something was added after the {what}."))
    } else {
        (State::Whole, format!("Nothing has changed since the {what}."))
    };
    later.tell(&mut v.facts);
    if locked {
        v.facts.push("The signature was meant to lock some of the form entries that were changed.".into());
    }
    if let Some(p) = v.certifies {
        v.facts.push(match p {
            1 => "The signer certified the document and allows no later changes.",
            2 => "The signer certified the document and allows only filling in forms and signing.",
            _ => "The signer certified the document and allows filling in forms, signing and comments.",
        }.into());
    }
    v
}

/// Says what is known about the owner of a certificate. Never more than what was checked.
fn identity(c: &cms::Checked, who: &Person, own: &[Vec<u8>], proven: Option<i64>, facts: &mut Vec<String>) -> Trust {
    let now = chrono::Utc::now().timestamp();
    let t = c.cert.tbs_certificate();
    let usage = t.get_extension::<x509_cert::ext::pkix::KeyUsage>().ok().flatten();
    if usage.is_some_and(|(_, u)| !u.digital_signature() && !u.non_repudiation()) {
        facts.push("The certificate is not meant for signing.".into());
        return Trust::No;
    }
    if now < who.from {
        facts.push(format!("The certificate is only valid from {} on.", time(who.from)));
        return Trust::No;
    }
    let expired = now > who.to;
    if expired {
        facts.push(match proven {
            Some(p) if p >= who.from && p <= who.to => format!("The certificate expired on {}. The time stamp shows that the signature is older than that.", time(who.to)),
            _ => format!("The certificate expired on {}. Nothing proves that the signature is older than that.", time(who.to)),
        });
    }
    if c.certs.first().is_some_and(|c| own.contains(c)) {
        facts.push("This certificate is on your own list of trusted certificates.".into());
        return Trust::Own;
    }
    if who.self_signed {
        facts.push(format!("The certificate is self-signed: only \"{}\" vouches for the name. Anybody can make such a certificate with any name.", who.name));
        return Trust::No;
    }
    if expired {
        facts.push(format!("Issued by {}. The system does not vouch for expired certificates.", who.issuer));
        return Trust::No;
    }
    match trusted(&c.certs) {
        Some(true) => {
            facts.push(format!("Issued by {}, which your system trusts. Whether the certificate was withdrawn since was not checked.", who.issuer));
            Trust::System
        }
        Some(false) => {
            facts.push(format!("Issued by {}, which your system does not trust. The name is not confirmed.", who.issuer));
            Trust::No
        }
        None => {
            facts.push(format!("Issued by {}. Whether that issuer can be trusted could not be checked on this system.", who.issuer));
            Trust::Unknown
        }
    }
}

/// The start and end of the gap in the signed part, and the end of the signed part.
/// Known forgeries hide other content in a gap that is too wide, or sign only a piece of the file.
fn range(bytes: &[u8], d: &Document, sig: &Dictionary) -> Result<(usize, usize, usize), Fault> {
    let bad = |s: &str| Fault::Bad(s.into());
    let r: Vec<i64> = list(d, sig, "ByteRange").iter().filter_map(|n| n.as_i64().ok()).collect();
    let [0, a, b, n] = r[..] else { return Err(bad("The signature does not say properly which part of the file it covers.")) };
    let (Ok(a), Ok(b), Ok(n)) = (usize::try_from(a), usize::try_from(b), usize::try_from(n)) else { return Err(bad("The signature does not say properly which part of the file it covers.")) };
    let stop = b.checked_add(n).filter(|&s| a < b && s <= bytes.len()).ok_or_else(|| bad("The signature claims to cover more than there is in the file."))?;
    let hole = &bytes[a..b];
    let held = get(d, sig, "Contents").and_then(|c| c.as_str().ok()).unwrap_or_default();
    let hex = hole.strip_prefix(b"<").and_then(|h| h.strip_suffix(b">")).filter(|h| h.iter().all(u8::is_ascii_hexdigit));
    let read: Option<Vec<u8>> = hex.map(|h| h.chunks(2).map(|c| c.iter().fold(0, |v, &d| v << 4 | (d as char).to_digit(16).unwrap_or(0) as u8) << (4 * (2 - c.len()))).collect());
    if read.is_none_or(|r| r != held) {
        return Err(bad("What was signed is no longer in the file as it was. Either the document was changed and saved anew after signing, or somebody tampered with the signature."));
    }
    let tail = &bytes[b..stop];
    let last = tail.iter().rposition(|c| !c.is_ascii_whitespace()).map_or(0, |i| i + 1);
    if !tail[..last].ends_with(b"%%EOF") {
        return Err(bad("The signed part does not reach the end of a document, so the signature does not vouch for what is shown."));
    }
    Ok((a, b, stop))
}
/// Reads a date such as D:20261222140500+01'00'.
fn date(s: &str) -> Option<i64> {
    let s: String = s.strip_prefix("D:").unwrap_or(s).chars().filter(|c| *c != '\'').collect();
    let t = chrono::NaiveDateTime::parse_from_str(s.get(..14)?, "%Y%m%d%H%M%S").ok()?.and_utc().timestamp();
    let zone = &s[14..];
    let off = zone.get(1..3).and_then(|h| h.parse::<i64>().ok()).unwrap_or(0) * 3600 + zone.get(3..5).and_then(|m| m.parse::<i64>().ok()).unwrap_or(0) * 60;
    Some(if zone.starts_with('-') { t + off } else { t - off })
}
/// Whether a signature locks a form field with this name.
fn locks(d: &Document, sig: &Dictionary, field: &str) -> bool {
    list(d, sig, "Reference").iter().any(|r| {
        let Some(r) = d.dereference(r).ok().and_then(|r| r.1.as_dict().ok()) else { return false };
        let Some(p) = dict(d, r, "TransformParams").filter(|_| name(d, r, "TransformMethod") == "FieldMDP") else { return false };
        let named = list(d, p, "Fields").iter().map(crate::append::words).any(|n| field == n || field.strip_prefix(&n[..]).is_some_and(|r| r.starts_with('.')));
        match &name(d, p, "Action")[..] {
            "All" => true,
            "Include" => named,
            "Exclude" => !named,
            _ => false,
        }
    })
}

/// What came after a signature.
#[derive(Default, Debug)]
struct Later {
    signatures: usize,
    stamps: usize,
    /// The names of form fields.
    filled: BTreeSet<String>,
    /// The pages with new, changed or removed comments, from 1.
    comments: BTreeSet<usize>,
    /// Sentences about changes that no signature allows.
    other: BTreeSet<String>,
    /// Data that helps to check signatures later, or that does not show.
    side: bool,
}

/// Kinds that are not comments, but do something.
const ACTIVE: [&str; 5] = ["Link", "Movie", "Screen", "RichMedia", "3D"];

impl Later {
    fn any(&self) -> bool {
        self.signatures + self.stamps + self.filled.len() + self.comments.len() > 0 || self.side
    }
    fn tell(self, facts: &mut Vec<String>) {
        let many = |n: usize, one: &str, more: &str| if n == 1 { format!("1 {one}") } else { format!("{n} {more}") };
        facts.extend(self.other);
        if self.signatures > 0 {
            facts.push(format!("Added later: {}.", many(self.signatures, "signature", "signatures")));
        }
        if self.stamps > 0 {
            facts.push(format!("Added later: {}.", many(self.stamps, "time stamp", "time stamps")));
        }
        if !self.filled.is_empty() {
            let names: Vec<&str> = self.filled.iter().take(6).map(|s| &s[..]).collect();
            facts.push(format!("Form entries filled in or changed later: {}{}.", names.join(", "), if self.filled.len() > 6 { format!(" and {} more", self.filled.len() - 6) } else { String::new() }));
        }
        if !self.comments.is_empty() {
            let pages: Vec<String> = self.comments.iter().take(12).map(usize::to_string).collect();
            facts.push(format!("Comments or drawings added, changed or removed later on page {}{}. They can cover parts of the page.", pages.join(", "), if self.comments.len() > 12 { " and others" } else { "" }));
        }
        if self.side {
            facts.push("Data that does not show on the pages was added later.".into());
        }
    }
    fn between(old: &Document, new: &Document) -> Later {
        let mut l = Later::default();
        let (was, is): (Vec<ObjectId>, Vec<ObjectId>) = (old.page_iter().collect(), new.page_iter().collect());
        if was.len() != is.len() {
            l.other.insert(format!("The document had {} pages when it was signed, and has {} now.", was.len(), is.len()));
        }
        for (i, (a, b)) in was.iter().zip(&is).enumerate() {
            if !alike(old, &page(old, *a), new, &page(new, *b)) {
                l.other.insert(format!("Page {} was changed later.", i + 1));
            }
            l.annots(old, *a, new, *b, i + 1);
        }
        l.fields(old, new);
        l.catalog(old, new);
        l
    }
    fn annots(&mut self, old: &Document, a: ObjectId, new: &Document, b: ObjectId, page: usize) {
        let of = |d: &Document, p: ObjectId| d.get_dictionary(p).map(|p| list(d, p, "Annots")).unwrap_or_default();
        let (was, mut is) = (of(old, a), of(new, b));
        let kind = |d: &Document, o: &Object| as_dict(d, o).map(|x| name(d, x, "Subtype")).unwrap_or_default();
        for o in &was {
            let at = is.iter().position(|n| match (o, n) {
                (Object::Reference(o), Object::Reference(n)) => o == n,
                _ => alike(old, o, new, n),
            });
            let after = at.map(|i| is.remove(i));
            let k = kind(old, o);
            let (Some(x), y) = (as_dict(old, o), after.as_ref().and_then(|n| as_dict(new, n))) else { continue };
            // What filling in and signing change in a field; its value is looked at on its own.
            const LOOK: [&str; 9] = ["AP", "AS", "V", "F", "DA", "MK", "M", "Parent", "P"];
            if k == "Widget" {
                let place = |d: &Dictionary| { let mut d = d.clone(); LOOK.iter().for_each(|k| drop(d.remove(k.as_bytes()))); Object::from(d) };
                match y {
                    Some(y) if alike(old, &place(x), new, &place(y)) => {
                        let look = |d: &Dictionary| Object::from(["AP", "AS", "F", "MK"].iter().filter_map(|k| Some((k.as_bytes().to_vec(), d.get(k.as_bytes()).ok()?.clone()))).collect::<Dictionary>());
                        let title = full_name(old, x);
                        if !alike(old, &look(x), new, &look(y)) {
                            let signed = dict(old, x, "V").is_some() && field_kind(old, x) == "Sig";
                            if signed {
                                self.other.insert(format!("The picture of the signature \"{title}\" was changed later."));
                            } else if field_kind(old, x) != "Sig" {
                                self.filled.insert(title);
                            }
                        }
                    }
                    _ => drop(self.other.insert(format!("Form fields on page {page} were moved, altered or removed later."))),
                }
            } else {
                let bare = |d: &Dictionary| { let mut d = d.clone(); ["P", "Parent"].iter().for_each(|k| drop(d.remove(k.as_bytes()))); Object::from(d) };
                if !y.is_some_and(|y| alike(old, &bare(x), new, &bare(y))) {
                    self.annot(&k, page);
                }
            }
        }
        for n in &is {
            let k = kind(new, n);
            // New fields are found by their names.
            if k != "Widget" {
                self.annot(&k, page);
            }
        }
    }
    fn annot(&mut self, kind: &str, page: usize) {
        if ACTIVE.contains(&kind) {
            self.other.insert(format!("Links or media on page {page} were added, changed or removed later."));
        } else {
            self.comments.insert(page);
        }
    }
    fn fields(&mut self, old: &Document, new: &Document) {
        let all = |d: &Document| {
            let mut m = BTreeMap::new();
            each_field(d, &mut |f| drop(m.insert(f.name.clone(), (f.kind.clone(), f.value.clone()))));
            m
        };
        let (was, is) = (all(old), all(new));
        for (n, (kind, value)) in &is {
            let before = was.get(n);
            if kind == b"Sig" {
                if value.is_some() && before.is_none_or(|b| b.1.is_none()) {
                    let stamp = value.as_ref().and_then(|v| as_dict(new, v)).is_some_and(|s| name(new, s, "SubFilter") == "ETSI.RFC3161");
                    *(if stamp { &mut self.stamps } else { &mut self.signatures }) += 1;
                }
                continue;
            }
            let null = Object::Null;
            match before {
                Some((k, v)) if k == kind => {
                    if !alike(old, v.as_ref().unwrap_or(&null), new, value.as_ref().unwrap_or(&null)) {
                        self.filled.insert(n.clone());
                    }
                }
                _ => drop(self.other.insert("Form fields were added or replaced later.".into())),
            }
        }
        if was.iter().any(|(n, (k, v))| is.get(n).is_none_or(|(l, w)| l != k || k == b"Sig" && v.is_some() && w.is_none())) {
            self.other.insert("Form fields or signatures were removed later.".into());
        }
    }
    fn catalog(&mut self, old: &Document, new: &Document) {
        let (Ok(a), Ok(b)) = (old.catalog(), new.catalog()) else { return };
        let keys: BTreeSet<&[u8]> = a.iter().chain(b.iter()).map(|(k, _)| &k[..]).collect();
        let part = |d: &Document, x: &Dictionary, y: &Dictionary, n: &Document, k: &[u8]| alike(d, x.get(k).unwrap_or(&Object::Null), n, y.get(k).unwrap_or(&Object::Null));
        for k in keys {
            match k {
                // Looked at on their own.
                b"Pages" | b"AcroForm" => {}
                b"DSS" | b"Extensions" | b"Version" | b"Metadata" | b"StructTreeRoot" | b"MarkInfo" => self.side |= !part(old, a, b, new, k),
                b"Perms" if !a.has(k) => {}
                _ if part(old, a, b, new, k) => {}
                b"OCProperties" => drop(self.other.insert("The layers that show were changed later.".into())),
                b"Names" | b"OpenAction" | b"AA" => drop(self.other.insert("Scripts, actions or attached files were changed later.".into())),
                _ => drop(self.other.insert("Settings of the document were changed later.".into())),
            }
        }
        let form = |d: &Document, c: &Dictionary| dict(d, c, "AcroForm").cloned().unwrap_or_default();
        let (x, y) = (form(old, a), form(new, b));
        if ["XFA", "CO"].iter().any(|k| !part(old, &x, &y, new, k.as_bytes())) {
            self.other.insert("The form itself was changed later.".into());
        }
    }
}

fn as_dict<'a>(d: &'a Document, o: &'a Object) -> Option<&'a Dictionary> {
    d.dereference(o).ok()?.1.as_dict().ok()
}
/// A page with what it inherits, without its comments and fields.
fn page(d: &Document, id: ObjectId) -> Object {
    let mut x = d.get_dictionary(id).cloned().unwrap_or_default();
    let mut up = dict(d, &x, "Parent").cloned();
    for _ in 0..64 {
        let Some(u) = up else { break };
        for k in ["Resources", "MediaBox", "CropBox", "Rotate"] {
            if let (false, Ok(v)) = (x.has(k.as_bytes()), u.get(k.as_bytes())) {
                x.set(k, v.clone());
            }
        }
        up = dict(d, &u, "Parent").cloned();
    }
    for k in ["Annots", "Parent", "LastModified", "PieceInfo", "Metadata", "Tabs"] {
        x.remove(k.as_bytes());
    }
    x.into()
}
fn up<T>(d: &Document, x: &Dictionary, f: &mut dyn FnMut(&Dictionary) -> Option<T>) -> Option<T> {
    let mut at = Some(x);
    for _ in 0..64 {
        if let Some(v) = f(at?) {
            return Some(v);
        }
        at = dict(d, at?, "Parent");
    }
    None
}
fn field_kind(d: &Document, x: &Dictionary) -> String {
    up(d, x, &mut |x| x.has(b"FT").then(|| name(d, x, "FT"))).unwrap_or_default()
}
fn full_name(d: &Document, x: &Dictionary) -> String {
    let mut parts = vec![];
    up(d, x, &mut |x| {
        parts.extend(get(d, x, "T").map(crate::append::words));
        None::<()>
    });
    parts.reverse();
    parts.join(".")
}

/// Whether two objects from two versions of a file mean the same, with everything that they refer to.
/// Pages that they refer to only have to be the same page.
fn alike(old: &Document, a: &Object, new: &Document, b: &Object) -> bool {
    let mut seen: HashSet<(ObjectId, ObjectId)> = HashSet::new();
    let mut todo = vec![(a, b)];
    let null = Object::Null;
    while let Some((a, b)) = todo.pop() {
        if let (Object::Reference(x), Object::Reference(y)) = (a, b) {
            if !seen.insert((*x, *y)) {
                continue;
            }
            let leaf = |d: &Document, id| d.get_dictionary(id).is_ok_and(|x| x.has_type(b"Page") || x.has_type(b"Pages"));
            if leaf(old, *x) || leaf(new, *y) {
                if x != y {
                    return false;
                }
                continue;
            }
        }
        let a = old.dereference(a).map_or(&null, |a| a.1);
        let b = new.dereference(b).map_or(&null, |b| b.1);
        let pairs = |a: &'_ Dictionary, b: &'_ Dictionary, skip: &[&[u8]]| -> Vec<Vec<u8>> {
            a.iter().chain(b.iter()).map(|(k, _)| k.clone()).filter(|k| !skip.contains(&&k[..])).collect::<BTreeSet<_>>().into_iter().collect()
        };
        match (a, b) {
            (Object::Array(x), Object::Array(y)) => {
                if x.len() != y.len() {
                    return false;
                }
                todo.extend(x.iter().zip(y));
            }
            (Object::Dictionary(x), Object::Dictionary(y)) => {
                for k in pairs(x, y, &[]) {
                    todo.push((x.get(&k).unwrap_or(&Object::Null), y.get(&k).unwrap_or(&Object::Null)));
                }
            }
            (Object::Stream(x), Object::Stream(y)) => {
                let Some(skip) = crate::append::same_data(x, y) else { return false };
                for k in pairs(&x.dict, &y.dict, skip) {
                    todo.push((x.dict.get(&k).unwrap_or(&Object::Null), y.dict.get(&k).unwrap_or(&Object::Null)));
                }
            }
            _ if !crate::append::same(a, b) => return false,
            _ => {}
        }
    }
    true
}

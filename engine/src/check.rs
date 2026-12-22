//! Checks the signatures in a document, and says in plain words what was found and what was not checked.
use crate::append::{each_field, limit, load, sig_fields, SigField};
use crate::chain::{chain, sound, Link, Own};
use crate::cms::{self, Fault, Kind};
use crate::file::{dict, get, list, name};
use crate::ids::{person, Person};
use crate::trust::trusted;
use crate::withdrawn::{Evidence, Said};
use crate::{Doc, Rect};
use anyhow::{Context, Result};
use lopdf::{Dictionary, Document, Object, ObjectId};
use serde::Serialize;
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::rc::Rc;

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
    /// The person at this computer put the certificate on their own list, or that of whoever issued it.
    Own,
    System,
    No,
    Unknown,
}

/// What is known about whether the certificate was withdrawn.
#[derive(Serialize, Clone, Copy, Debug, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Standing {
    /// Its owner made it, so nobody else can withdraw it.
    Alone,
    /// Its issuer, and everybody above, said that it was not.
    Good,
    /// Not everybody has said so.
    Unasked,
    Withdrawn,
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
    /// That certificate, then those of whoever issued it, as far as they are known.
    #[serde(skip)]
    pub chain: Vec<Vec<u8>>,
    pub state: State,
    pub trust: Trust,
    pub standing: Standing,
    /// The file holds what is needed to check this once the certificates have expired.
    pub lasting: bool,
    pub headline: String,
    pub facts: Vec<String>,
    /// How much of the file belongs to the version that was signed.
    pub covers: Option<usize>,
}

/// What a check can rely on.
struct Ground<'a> {
    own: &'a [Own],
    /// Certificates that lie in the file.
    pool: Vec<Vec<u8>>,
    /// Lists and answers about withdrawn certificates, and whether they lie in the file.
    proof: Vec<(Rc<Evidence>, bool)>,
    /// A time stamp around everything before it shows that it existed at this time.
    since: Option<i64>,
}
/// A certificate whose issuer should say whether it was withdrawn.
pub(crate) struct Open {
    pub cert: Link,
    /// Missing if nobody knows the certificate of the issuer.
    pub issuer: Option<Link>,
    /// Somebody that this computer trusts stands behind it.
    pub trusted: bool,
}
/// What one signature was judged by.
#[derive(Default)]
pub(crate) struct Basis {
    pub contents: Vec<u8>,
    pub name: String,
    /// Something shows when it was made.
    pub timed: bool,
    pub certs: Vec<Vec<u8>>,
    pub proof: Vec<Rc<Evidence>>,
    pub open: Vec<Open>,
}

impl Doc {
    /// Checks all signatures in the document as it would be saved now. `own` are the certificates that the person trusts.
    /// Nobody is asked for anything over the network.
    pub fn check_signatures(&mut self, own: &[Own]) -> Result<Vec<SignatureView>> {
        Ok(self.examine(own)?.into_iter().map(|v| v.0).collect())
    }
    pub(crate) fn examine(&mut self, own: &[Own]) -> Result<Vec<(SignatureView, Basis)>> {
        if self.signed && self.lock.as_ref().is_some_and(|l| l.for_chosen()) {
            anyhow::bail!("This document is encrypted for chosen people. Signatures in such files cannot be checked here.");
        }
        let bytes = self.to_bytes()?;
        let password = self.lock.as_ref().map(|l| l.password().to_owned()).unwrap_or_default();
        let now = load(&bytes, &password)?;
        let (pool, kept) = crate::lasting::kept(&now);
        let proof = kept.into_iter().map(|e| (Rc::new(e), true)).chain(self.answers.iter().map(|e| (e.clone(), false))).collect();
        let mut ground = Ground { own, pool, proof, since: None };
        let mut all: Vec<(usize, SigField, Dictionary)> = sig_fields(&now).into_iter().filter_map(|f| {
            let sig = f.value.clone()?;
            Some((range(&bytes, &now, &sig).map_or(usize::MAX, |r| r.2), f, sig))
        }).collect();
        // The last ones first, because a time stamp tells about what came before it.
        all.sort_by_key(|a| std::cmp::Reverse(a.0));
        let mut out = vec![];
        for (_, f, sig) in &all {
            let (mut v, basis) = one(&bytes, &password, &now, f, sig, &mut ground);
            v.at = crate::sign::spot(&now, f.widgets.first()).and_then(|s| {
                let r = self.geo(s.page).ok()?.view_rect(s.rect[0], s.rect[1], s.rect[2], s.rect[3]);
                (r.w >= 1.0 && r.h >= 1.0).then_some((s.page, r))
            });
            out.push((v, basis));
        }
        // In the order in which they were made.
        out.reverse();
        out.sort_by_key(|v| v.0.covers.unwrap_or(usize::MAX));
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

fn one(bytes: &[u8], password: &str, now: &Document, f: &SigField, sig: &Dictionary, g: &mut Ground) -> (SignatureView, Basis) {
    let sub = name(now, sig, "SubFilter");
    let mut v = SignatureView {
        field: f.name.clone(),
        at: None,
        stamp: sub == "ETSI.RFC3161",
        certifies: limit(now, sig),
        person: None,
        certificate: None,
        chain: vec![],
        state: State::Bad,
        trust: Trust::Unknown,
        standing: Standing::Unasked,
        lasting: false,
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
        (v, Basis::default())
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
    let mut basis = Basis { contents: raw.to_vec(), name: who.name.clone(), ..Basis::default() };
    g.pool.extend(c.certs.iter().cloned());
    g.proof.extend(c.proof.into_iter().map(|e| (Rc::new(e), true)));
    let mut proven = g.since;
    let mut clock = None;
    let mut held = true;
    if kind == Kind::Stamp {
        match cms::check_stamp(raw, &parts) {
            Ok(s) => {
                clock = Some(s.when);
                v.facts.push(format!("The time stamp says that this version existed on {}.", time(s.when)));
            }
            Err(why) => return fail(v, why),
        }
    } else {
        let told = c.when.or_else(|| get(now, sig, "M").and_then(|m| date(&crate::append::words(m))));
        if let Some(t) = told {
            v.facts.push(format!("Signed on {}, going by the clock of the signer's computer.", time(t)));
        }
        match c.stamp {
            Some(Ok(s)) => {
                g.pool.extend(s.certs.iter().cloned());
                g.proof.extend(s.proof.into_iter().map(|e| (Rc::new(e), true)));
                let i = identity(&s.certs[0], g, g.since);
                let sure = i.relied_on(g.since);
                if sure {
                    proven = Some(g.since.map_or(s.when, |t| t.min(s.when)));
                }
                held = i.held;
                v.facts.push(format!("A time stamp from {} says that the signature existed on {}.{}", s.by, time(s.when), if sure { "" } else { " Your system does not vouch for that time stamp server, and it is not on your own list, so this is not certain." }));
                if i.standing == Standing::Withdrawn {
                    v.facts.push("The certificate of that server was withdrawn, so its time stamp proves nothing.".into());
                }
                i.into_basis(&mut basis);
            }
            Some(Err(_)) => v.facts.push("The time stamp in this signature is not valid, so it proves nothing about the time.".into()),
            None => {}
        }
        if let (Some(t), true) = (g.since, proven == g.since) {
            v.facts.push(format!("A later time stamp in this document shows that the signature existed on {}.", time(t)));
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
    v.facts.extend(c.weak);
    let i = identity(&c.certs[0], g, proven);
    v.facts.extend(i.facts.iter().cloned());
    (v.trust, v.standing) = (i.trust, i.standing);
    v.chain = i.chain.iter().map(|l| l.der.clone()).collect();
    v.certificate = c.certs.first().cloned();
    // Only a time stamp that can be relied on tells about what came before it.
    let since = clock.filter(|_| i.relied_on(proven)).map(|t| g.since.map_or(t, |s| s.min(t)));
    basis.timed = proven.is_some();
    v.lasting = held && i.held && (proven.is_some() || clock.is_some());
    if v.lasting && !v.stamp {
        v.facts.push("The file holds the proof that is needed to check this signature later, once the certificates have expired.".into());
    }
    i.into_basis(&mut basis);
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
    g.since = since.or(g.since);
    (v, basis)
}

/// What was found out about the owner of a certificate.
struct Identity {
    trust: Trust,
    standing: Standing,
    /// All proof about withdrawn certificates lies in the file.
    held: bool,
    life: (i64, i64),
    facts: Vec<String>,
    chain: Vec<Link>,
    proof: Vec<Rc<Evidence>>,
    open: Vec<Open>,
}
impl Identity {
    /// Whether this can be the ground for something else. `at` is the time that counts, or none for now.
    fn relied_on(&self, at: Option<i64>) -> bool {
        let at = at.unwrap_or_else(|| chrono::Utc::now().timestamp());
        matches!(self.trust, Trust::Own | Trust::System) && (self.life.0..=self.life.1).contains(&at)
    }
    fn into_basis(self, b: &mut Basis) {
        b.certs.extend(self.chain.into_iter().map(|l| l.der));
        b.proof.extend(self.proof);
        b.open.extend(self.open);
    }
}

/// Says what is known about the owner of a certificate. Never more than what was checked.
/// `proven` is a time at which the signature existed for certain.
fn identity(cert: &[u8], g: &Ground, proven: Option<i64>) -> Identity {
    let now = chrono::Utc::now().timestamp();
    let at = proven.unwrap_or(now);
    let chain = chain(cert, &g.pool, g.own);
    let mut i = Identity { trust: Trust::No, standing: Standing::Unasked, held: false, life: (0, 0), facts: vec![], chain, proof: vec![], open: vec![] };
    let Some(first) = i.chain.first().cloned() else { return i };
    let who = person(&first.cert);
    i.life = first.life();
    // An issuer on the person's own list, somewhere above.
    let anchor = i.chain.iter().skip(1).position(|l| g.own.iter().any(|o| o.issues && o.cert == l.der)).map(|p| p + 1);
    standing(&mut i, g, anchor, proven);
    let about = std::mem::take(&mut i.facts);
    i.trust = trust(&mut i, &first, &who, g, anchor, proven, at);
    i.facts.extend(about);
    if i.standing == Standing::Withdrawn {
        i.trust = Trust::No;
    }
    let sure = matches!(i.trust, Trust::Own | Trust::System);
    i.open.iter_mut().for_each(|o| o.trusted = sure);
    i
}
fn trust(i: &mut Identity, first: &Link, who: &Person, g: &Ground, anchor: Option<usize>, proven: Option<i64>, at: i64) -> Trust {
    let facts = &mut i.facts;
    let usage = first.cert.tbs_certificate().get_extension::<x509_cert::ext::pkix::KeyUsage>().ok().flatten();
    if usage.is_some_and(|(_, u)| !u.digital_signature() && !u.non_repudiation()) {
        facts.push("The certificate is not meant for signing.".into());
        return Trust::No;
    }
    if at < who.from {
        facts.push(format!("The certificate is only valid from {} on.", time(who.from)));
        return Trust::No;
    }
    let expired = at > who.to;
    if chrono::Utc::now().timestamp() > who.to {
        facts.push(if expired { format!("The certificate expired on {}. Nothing proves that the signature is older than that.", time(who.to)) } else { format!("The certificate expired on {}. The time stamp shows that the signature is older than that.", time(who.to)) });
    }
    if g.own.iter().any(|o| o.cert == first.der) {
        facts.push("This certificate is on your own list of trusted certificates.".into());
        return Trust::Own;
    }
    if who.self_signed {
        facts.push(format!("The certificate is self-signed: only \"{}\" vouches for the name. Anybody can make such a certificate with any name.", who.name));
        return Trust::No;
    }
    let way = |n: usize| i.chain[1..n].iter().map(|l| l.name()).collect::<Vec<_>>().join(", then by ");
    if let Some(n) = anchor.filter(|_| !expired) {
        match sound(&i.chain, n, at) {
            Ok(()) => {
                let top = i.chain[n].name();
                facts.push(if n == 1 { format!("Issued by {top}, which is on your own list of trusted issuers.") } else { format!("Issued by {}. Above that stands {top}, which is on your own list of trusted issuers.", way(n)) });
                return Trust::Own;
            }
            Err(why) => facts.push(why),
        }
    }
    if expired {
        facts.push(format!("Issued by {}. The system does not vouch for expired certificates.", who.issuer));
        return Trust::No;
    }
    let mut certs: Vec<Vec<u8>> = i.chain.iter().map(|l| l.der.clone()).collect();
    // There can be other ways up than the one that was followed here.
    certs.extend(g.pool.iter().filter(|c| !i.chain.iter().any(|l| l.der == **c)).take(100).cloned());
    match trusted(&certs, proven) {
        Some(true) => {
            facts.push(format!("Issued by {}, which your system trusts.", who.issuer));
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
/// Looks for what the issuers said about whether the certificates were withdrawn.
fn standing(i: &mut Identity, g: &Ground, anchor: Option<usize>, proven: Option<i64>) {
    let at = proven.unwrap_or_else(|| chrono::Utc::now().timestamp());
    (i.standing, i.held) = (if i.chain.len() == 1 && i.chain[0].top { Standing::Alone } else { Standing::Good }, true);
    for (n, l) in i.chain.iter().enumerate() {
        // Whoever stands at the top answers for itself.
        if l.top || anchor == Some(n) {
            break;
        }
        let whose = if n == 0 { "the certificate".to_owned() } else { format!("the certificate of {}", l.name()) };
        let issuer = i.chain.get(n + 1);
        let mut said: Vec<(Said, &Rc<Evidence>, bool)> = issuer.map(|by| g.proof.iter().filter_map(|(e, held)| Some((e.says(l, by, at)?, e, *held))).collect()).unwrap_or_default();
        // The first withdrawal counts, and else what lies in the file, and of that the newest.
        said.sort_by_key(|(s, _, held)| match s { Said::Gone(t) => (0, *t), Said::Fine(t) => (if *held { 1 } else { 2 }, -*t) });
        let Some((what, e, held)) = said.first() else {
            i.held = false;
            if i.standing != Standing::Withdrawn {
                i.standing = Standing::Unasked;
            }
            i.open.push(Open { cert: l.clone(), issuer: issuer.cloned(), trusted: false });
            i.facts.push(format!("Whether {whose} was withdrawn is not known."));
            continue;
        };
        let by = issuer.map(Link::name).unwrap_or_default();
        i.proof.push((*e).clone());
        i.held &= held;
        i.facts.push(match what {
            Said::Fine(t) => format!("On {}, {by} said that {whose} was not withdrawn{}.", time(*t), if *held { ". The file holds the proof of that" } else { "" }),
            Said::Gone(t) if proven.is_some() && *t > at => format!("{by} withdrew {whose} on {}. The time stamp shows that the signature is older than that.", time(*t)),
            Said::Gone(t) => {
                i.standing = Standing::Withdrawn;
                format!("{by} withdrew {whose} on {}. Nothing proves that the signature is older than that.", time(*t))
            }
        });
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
        covers(d, p, field)
    })
}
/// Whether a rule about locking fields is about the one with this name.
pub(crate) fn covers(d: &Document, rule: &Dictionary, field: &str) -> bool {
    let named = list(d, rule, "Fields").iter().map(crate::append::words).any(|n| field == n || field.strip_prefix(&n[..]).is_some_and(|r| r.starts_with('.')));
    match &name(d, rule, "Action")[..] {
        "All" => true,
        "Include" => named,
        "Exclude" => !named,
        _ => false,
    }
}
/// The form fields that signatures in this file lock.
pub(crate) fn locked(d: &Document) -> BTreeSet<String> {
    let signed: Vec<Dictionary> = sig_fields(d).into_iter().filter_map(|f| f.value).collect();
    let mut out = BTreeSet::new();
    each_field(d, &mut |f| if f.kind != b"Sig" && signed.iter().any(|s| locks(d, s, &f.name)) { out.insert(f.name.clone()); });
    out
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
    /// Data that does not show.
    side: bool,
    /// Proof for checking the signatures. It changes nothing in the document.
    proof: bool,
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
        if self.proof {
            facts.push("Proof for checking the signatures was added later. It changes nothing in the document.".into());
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
                b"DSS" => self.proof = !part(old, a, b, new, k),
                b"Extensions" | b"Version" | b"Metadata" | b"StructTreeRoot" | b"MarkInfo" => self.side |= !part(old, a, b, new, k),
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

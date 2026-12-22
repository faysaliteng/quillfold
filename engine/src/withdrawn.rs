//! Whether a certificate was withdrawn: reads and checks the lists (CRL, RFC 5280) and answers (OCSP, RFC 6960) of whoever
//! issued it, and asks for them. Asking happens only when the person wants it.
use crate::chain::{Link, SignedPart};
use crate::ids::Cert;
use anyhow::{anyhow, bail, Context, Result};
use der::asn1::{Any, BitString, ObjectIdentifier, OctetString};
use der::{Decode, Encode, Sequence, Tag, Tagged};
use std::io::Read;
use x509_cert::certificate::{Raw, Version};
use x509_cert::crl::RevokedCert;
use x509_cert::ext::pkix::crl::IssuingDistributionPoint;
use x509_cert::ext::pkix::name::{DistributionPointName, GeneralName};
use x509_cert::ext::Extension;
use x509_cert::name::Name;
use x509_cert::spki::AlgorithmIdentifierOwned;
use x509_cert::time::Time;

const BASIC: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.6.1.5.5.7.48.1.1");
const NONCE: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.6.1.5.5.7.48.1.2");
const ANSWERS: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.6.1.5.5.7.3.9");
/// Clocks differ a little.
const SLACK: i64 = 600;

/// Which certificate an answer is about.
#[derive(Clone, Sequence)]
struct CertId {
    method: AlgorithmIdentifierOwned,
    name: OctetString,
    key: OctetString,
    serial: Any,
}
#[derive(Clone, Sequence)]
struct Ask {
    list: Vec<AskOne>,
    #[asn1(context_specific = "2", tag_mode = "EXPLICIT", optional = "true")]
    more: Option<Vec<Extension>>,
}
#[derive(Clone, Sequence)]
struct AskOne {
    cert: CertId,
}
#[derive(Clone, Sequence)]
struct AskAll {
    ask: Ask,
}

/// A list of withdrawn certificates. The one of the crate cannot read those of the first version, which have no number.
#[derive(Clone, Sequence)]
struct List {
    body: Listed,
    how: AlgorithmIdentifierOwned,
    signature: BitString,
}
#[derive(Clone, Sequence)]
struct Listed {
    version: Option<Version>,
    how: AlgorithmIdentifierOwned,
    issuer: Name,
    from: Time,
    until: Option<Time>,
    gone: Option<Vec<RevokedCert<Raw>>>,
    #[asn1(context_specific = "0", tag_mode = "EXPLICIT", optional = "true")]
    more: Option<Vec<Extension>>,
}

/// What an issuer said at some time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Said {
    /// Not withdrawn when this was said.
    Fine(i64),
    /// Withdrawn since this time.
    Gone(i64),
}

struct Answer {
    id: CertId,
    said: Said,
    until: Option<i64>,
}
enum Kind {
    List(Box<Listed>),
    Answers { made: i64, all: Vec<Answer>, certs: Vec<Vec<u8>>, nonce: Option<Vec<u8>> },
}
/// A list or an answer, not yet checked.
pub(crate) struct Evidence {
    pub der: Vec<u8>,
    part: SignedPart,
    kind: Kind,
}

/// The time in the form that answers use, of which parts of seconds are left out.
fn moment(a: &Any) -> Option<i64> {
    let t = std::str::from_utf8(a.value()).ok().filter(|_| a.tag() == Tag::GeneralizedTime)?.strip_suffix('Z')?;
    Some(chrono::NaiveDateTime::parse_from_str(t.get(..14)?, "%Y%m%d%H%M%S").ok()?.and_utc().timestamp())
}
/// The number of a part with a tag of its own.
fn number(a: &Any) -> Option<u32> {
    match a.tag() {
        Tag::ContextSpecific { number, .. } => Some(number.value()),
        _ => None,
    }
}
fn items(der: &[u8]) -> Option<Vec<Any>> {
    Vec::<Any>::from_der(der).ok()
}
fn inner(a: &Any) -> Option<Vec<Any>> {
    items(&a.to_der().ok()?)
}

impl Evidence {
    pub fn list(der: &[u8]) -> Option<Evidence> {
        let l = List::from_der(der).ok()?.body;
        Some(Evidence { part: SignedPart::read(der)?, der: der.to_vec(), kind: Kind::List(Box::new(l)) })
    }
    pub fn is_list(&self) -> bool {
        matches!(self.kind, Kind::List(_))
    }
    /// Reads an answer. Some programs keep only its inner part.
    pub fn answer(der: &[u8]) -> Option<Evidence> {
        let outer = items(der)?;
        let basic = if outer.first()?.tag() == Tag::Enumerated {
            if outer[0].value() != [0] {
                return None;
            }
            let body = items(outer.get(1).filter(|b| number(b) == Some(0))?.value())?;
            if ObjectIdentifier::from_der(&body.first()?.to_der().ok()?).ok()? != BASIC {
                return None;
            }
            body.get(1).filter(|b| b.tag() == Tag::OctetString)?.value().to_vec()
        } else {
            der.to_vec()
        };
        let parts = items(&basic)?;
        let certs = match parts.get(3).filter(|p| number(p) == Some(0)) {
            Some(c) => items(c.value())?.iter().filter_map(|c| c.to_der().ok()).collect(),
            None => vec![],
        };
        let data = inner(&parts[0])?;
        // The version is left out if it is the first.
        let at = data.iter().position(|p| p.tag() == Tag::GeneralizedTime)?;
        let made = moment(&data[at])?;
        let list = inner(data.get(at + 1)?)?;
        let all = list.iter().filter_map(|one| {
            let p = inner(one)?;
            let from = moment(p.get(2)?)?;
            let said = match number(&p[1])? {
                0 => Said::Fine(from),
                // The time comes first, then perhaps a reason.
                1 => {
                    let raw = p[1].value();
                    Said::Gone(moment(&Any::new(Tag::GeneralizedTime, raw.get(2..2 + *raw.get(1)? as usize)?).ok()?)?)
                }
                _ => return None,
            };
            let until = p.iter().skip(3).find(|x| number(x) == Some(0)).and_then(|x| moment(&Any::from_der(x.value()).ok()?));
            Some(Answer { id: CertId::from_der(&p[0].to_der().ok()?).ok()?, said, until })
        });
        let all: Vec<Answer> = all.collect();
        let more = data.iter().skip(at + 2).find(|p| number(p) == Some(1)).and_then(|p| Vec::<Extension>::from_der(p.value()).ok()).unwrap_or_default();
        if more.iter().any(|e| e.critical && e.extn_id != NONCE) {
            return None;
        }
        let nonce = more.iter().find(|e| e.extn_id == NONCE).map(|e| e.extn_value.as_bytes().to_vec());
        Some(Evidence { part: SignedPart::read(&basic)?, der: der.to_vec(), kind: Kind::Answers { made, all, certs, nonce } })
    }

    /// What this says about a certificate, if it comes from the one who issued it and tells about the time that matters.
    pub fn says(&self, cert: &Link, issuer: &Link, at: i64) -> Option<Said> {
        let now = chrono::Utc::now().timestamp();
        let (said, until) = match &self.kind {
            Kind::List(l) => self.listed(l, cert, issuer)?,
            Kind::Answers { all, .. } => {
                let a = all.iter().find(|a| about(cert, issuer, &a.id).unwrap_or(false))?;
                (a.said, a.until)
            }
        };
        let fits = match said {
            Said::Gone(t) => t <= now + SLACK,
            // Once a certificate has expired, its issuer need not tell any more.
            Said::Fine(t) => t <= now + SLACK && t <= cert.life().1 && (t >= at || until.map_or(at - t <= SLACK, |u| at <= u)),
        };
        // The signature takes longest, so it comes last.
        (fits && self.from(issuer)).then_some(said)
    }
    fn listed(&self, t: &Listed, cert: &Link, issuer: &Link) -> Option<(Said, Option<i64>)> {
        if t.issuer != *issuer.cert.tbs_certificate().subject() || !issuer.may_sign_lists() {
            return None;
        }
        for e in t.more.iter().flatten().filter(|e| e.critical) {
            if e.extn_id.to_string() != "2.5.29.28" {
                return None;
            }
        }
        // A list can be only for some of the certificates.
        for e in t.more.iter().flatten().filter(|e| e.extn_id.to_string() == "2.5.29.28") {
            let p = IssuingDistributionPoint::from_der(e.extn_value.as_bytes()).ok()?;
            if p.only_some_reasons.is_some() || p.indirect_crl || p.only_contains_attribute_certs || p.only_contains_user_certs && cert.is_issuer() || p.only_contains_ca_certs && !cert.is_issuer() {
                return None;
            }
            match &p.distribution_point {
                None => {}
                Some(DistributionPointName::FullName(n)) => {
                    let mine = cert.asks().1;
                    if !n.iter().any(|n| matches!(n, GeneralName::UniformResourceIdentifier(u) if mine.contains(&u.to_string()))) {
                        return None;
                    }
                }
                Some(_) => return None,
            }
        }
        let secs = |t: &Time| t.to_unix_duration().as_secs() as i64;
        let serial = cert.cert.tbs_certificate().serial_number().as_bytes();
        let gone = t.gone.iter().flatten().find(|r| r.serial_number.as_bytes() == serial);
        Some((gone.map_or(Said::Fine(secs(&t.from)), |g| Said::Gone(secs(&g.revocation_date))), t.until.as_ref().map(secs)))
    }
    /// Whether the issuer signed this, or somebody whom it appointed for that.
    fn from(&self, issuer: &Link) -> bool {
        if self.part.old_method() {
            return false;
        }
        let Kind::Answers { made, certs, .. } = &self.kind else { return issuer.signed(&self.part) };
        issuer.signed(&self.part) || certs.iter().filter_map(|c| Link::read(c)).any(|c| {
            let (from, to) = c.life();
            c.is_for(ANSWERS) && (from..=to).contains(made) && c.cert.tbs_certificate().issuer() == issuer.cert.tbs_certificate().subject() && SignedPart::read(&c.der).is_some_and(|p| !p.old_method() && issuer.signed(&p)) && c.signed(&self.part)
        })
    }
}

fn key_of(c: &Cert) -> &[u8] {
    c.tbs_certificate().subject_public_key_info().subject_public_key.raw_bytes()
}
fn about(cert: &Link, issuer: &Link, id: &CertId) -> Option<bool> {
    let name = issuer.cert.tbs_certificate().subject().to_der().ok()?;
    let same = |v: &[u8], o: &OctetString| crate::cms::hash(id.method.oid, &[v]).is_some_and(|h| h == o.as_bytes());
    Some(id.serial.value() == cert.cert.tbs_certificate().serial_number().as_bytes() && same(&name, &id.name) && same(key_of(&issuer.cert), &id.key))
}

// ---- Asking

/// Sends something and returns the answer. A server cannot pass the question on to another one, which nobody agreed to.
fn send(url: &str, body: Option<&[u8]>, most: u64) -> Result<Vec<u8>> {
    let agent = crate::cms::agent(15, 0);
    let r = match body {
        Some(b) => agent.post(url).header("Content-Type", "application/ocsp-request").header("Accept", "application/ocsp-response").config().http_status_as_error(false).build().send(b),
        None => agent.get(url).config().http_status_as_error(false).build().call(),
    };
    let mut r = r.map_err(|e| anyhow!("It did not answer ({e})."))?;
    if r.status().as_u16() != 200 {
        bail!("It did not answer the question (status {}).", r.status().as_u16());
    }
    let mut out = vec![];
    r.body_mut().as_reader().take(most + 1).read_to_end(&mut out).context("Its answer broke off.")?;
    if out.len() as u64 > most {
        bail!("Its answer is too long.");
    }
    Ok(out)
}
/// Asks one server about a certificate. The answer counts only if it is signed by the issuer and fits the question.
pub(crate) fn ask(url: &str, list: bool, cert: &Link, issuer: &Link) -> Result<Evidence> {
    let now = chrono::Utc::now().timestamp();
    let odd = "Its answer is not one that can be relied on.";
    let e = if list {
        let raw = send(url, None, 64 << 20)?;
        // Some servers send lists as text.
        let raw = if raw.starts_with(b"-----BEGIN") { der::pem::decode_vec(&raw).map_err(|_| anyhow!(odd))?.1 } else { raw };
        Evidence::list(&raw).context(odd)?
    } else {
        let mut nonce = [0u8; 16];
        getrandom::fill(&mut nonce).map_err(|e| anyhow!("No random numbers: {e}"))?;
        let nonce = OctetString::new(nonce)?.to_der()?;
        let sha1 = |v: &[u8]| OctetString::new(crate::cms::hash(crate::cms::SHA1, &[v]).unwrap_or_default());
        // Every server knows certificates by SHA-1. It only names the certificate here, and protects nothing.
        let id = CertId {
            method: AlgorithmIdentifierOwned { oid: crate::cms::SHA1, parameters: Some(Any::null()) },
            name: sha1(&issuer.cert.tbs_certificate().subject().to_der()?)?,
            key: sha1(key_of(&issuer.cert))?,
            serial: Any::new(Tag::Integer, cert.cert.tbs_certificate().serial_number().as_bytes())?,
        };
        let q = AskAll { ask: Ask { list: vec![AskOne { cert: id }], more: Some(vec![Extension { extn_id: NONCE, critical: false, extn_value: OctetString::new(nonce.clone())? }]) } };
        let e = Evidence::answer(&send(url, Some(&q.to_der()?), 1 << 20)?).context(odd)?;
        // Many servers send answers that they made beforehand. But if there is a number, it has to be ours.
        if matches!(&e.kind, Kind::Answers { nonce: Some(n), .. } if *n != nonce) {
            bail!(odd);
        }
        e
    };
    if e.says(cert, issuer, now).is_none() {
        bail!("Its answer is out of date, is about something else, or is not signed by the issuer.");
    }
    Ok(e)
}

//! Follows a certificate up to whoever stands behind it, and says whether the way there keeps to the rules (RFC 5280).
use crate::cms;
use crate::ids::{called, name_part, person, Cert, Person, ORGANISATION};
use anyhow::{Context, Result};
use der::asn1::{Any, BitString, ObjectIdentifier};
use der::{Decode, Encode};
use serde::Serialize;
use x509_cert::ext::pkix::name::{DistributionPointName, GeneralName};
use x509_cert::ext::pkix::{AuthorityInfoAccessSyntax, BasicConstraints, CrlDistributionPoints, ExtendedKeyUsage, KeyUsage};
use x509_cert::spki::AlgorithmIdentifierOwned;

const OCSP: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.3.6.1.5.5.7.48.1");

/// A certificate that the person at this computer trusts.
#[derive(Clone, Debug, Default)]
pub struct Own {
    pub cert: Vec<u8>,
    /// Also trust the certificates that it issued.
    pub issues: bool,
}

/// A certificate, both as it is stored and read.
#[derive(Clone)]
pub(crate) struct Link {
    pub der: Vec<u8>,
    pub cert: Cert,
    /// It signed itself, so nobody stands above it.
    pub top: bool,
}
impl Link {
    pub fn read(der: &[u8]) -> Option<Link> {
        let cert = Cert::from_der(der).ok()?;
        Some(Link { der: der.to_vec(), top: cms::self_signed(&cert), cert })
    }
    pub fn name(&self) -> String {
        called(self.cert.tbs_certificate().subject())
    }
    /// From when to when it is valid.
    pub fn life(&self) -> (i64, i64) {
        let v = self.cert.tbs_certificate().validity();
        (v.not_before.to_unix_duration().as_secs() as i64, v.not_after.to_unix_duration().as_secs() as i64)
    }
    fn extension<'a, T: Decode<'a, Error = der::Error> + der::oid::AssociatedOid>(&'a self) -> Option<T> {
        self.cert.tbs_certificate().get_extension::<T>().ok().flatten().map(|e| e.1)
    }
    pub fn is_issuer(&self) -> bool {
        self.extension::<BasicConstraints>().is_some_and(|b| b.ca)
    }
    pub fn may_sign_lists(&self) -> bool {
        self.extension::<KeyUsage>().is_none_or(|u| u.crl_sign())
    }
    pub fn is_for(&self, use_: ObjectIdentifier) -> bool {
        self.extension::<ExtendedKeyUsage>().is_some_and(|u| u.0.contains(&use_))
    }
    /// Whether this key made the signature on what the other holds.
    pub fn signed(&self, s: &SignedPart) -> bool {
        matches!(cms::verify(self.cert.tbs_certificate().subject_public_key_info(), &s.how, cms::SHA256, &[&s.body], &s.signature), Ok(true))
    }
    /// The addresses where its issuer says whether it was withdrawn: those for a question, then those of lists.
    pub fn asks(&self) -> (Vec<String>, Vec<String>) {
        let web = |n: &GeneralName| match n {
            GeneralName::UniformResourceIdentifier(u) if ["http://", "https://"].iter().any(|s| u.as_str().to_ascii_lowercase().starts_with(s)) => Some(u.to_string()),
            _ => None,
        };
        let ask = self.extension::<AuthorityInfoAccessSyntax>().map(|a| a.0.iter().filter(|d| d.access_method == OCSP).filter_map(|d| web(&d.access_location)).collect());
        let lists = self.extension::<CrlDistributionPoints>().map(|c| {
            // Lists by somebody else than the issuer, or for some reasons only, would not answer the question.
            let whole = c.0.iter().filter(|p| p.reasons.is_none() && p.crl_issuer.is_none());
            whole.filter_map(|p| match &p.distribution_point {
                Some(DistributionPointName::FullName(n)) => n.iter().find_map(web),
                _ => None,
            }).collect()
        });
        (ask.unwrap_or_default(), lists.unwrap_or_default())
    }
    /// Why this certificate does not vouch for one below it, which has this many issuers between itself and the end.
    fn refuses(&self, below: usize, at: i64) -> Option<String> {
        let me = self.name();
        let Some(rules) = self.extension::<BasicConstraints>().filter(|b| b.ca) else { return Some(format!("The certificate of {me} is not one that may issue others.")) };
        if self.extension::<KeyUsage>().is_some_and(|u| !u.key_cert_sign()) {
            return Some(format!("The certificate of {me} is not one that may issue others."));
        }
        if rules.path_len_constraint.is_some_and(|n| below > n as usize) {
            return Some(format!("The certificate of {me} does not allow this many issuers below it."));
        }
        let (from, to) = self.life();
        if !(from..=to).contains(&at) {
            return Some(format!("The certificate of the issuer {me} was not valid at that time."));
        }
        self.odd()
    }
    /// A rule in it that has to be kept, and that this program does not know.
    fn odd(&self) -> Option<String> {
        // Basic constraints, key usage, extended key usage, other names, policies.
        const KNOWN: [&str; 5] = ["2.5.29.19", "2.5.29.15", "2.5.29.37", "2.5.29.17", "2.5.29.32"];
        let all = self.cert.tbs_certificate().extensions()?;
        all.iter().any(|e| e.critical && !KNOWN.contains(&&e.extn_id.to_string()[..])).then(|| format!("The certificate of {} has a rule that cannot be checked here.", self.name()))
    }
}

/// The parts that certificates, lists of withdrawn ones and answers about them have in common.
pub(crate) struct SignedPart {
    pub body: Vec<u8>,
    pub how: AlgorithmIdentifierOwned,
    pub signature: Vec<u8>,
}
impl SignedPart {
    /// Takes the bytes as they are. Written anew they could differ.
    pub fn read(der: &[u8]) -> Option<SignedPart> {
        let parts = Vec::<Any>::from_der(der).ok()?;
        let bits = BitString::from_der(&parts.get(2)?.to_der().ok()?).ok()?;
        Some(SignedPart { body: parts[0].to_der().ok()?, how: AlgorithmIdentifierOwned::from_der(&parts[1].to_der().ok()?).ok()?, signature: bits.raw_bytes().to_vec() })
    }
    /// Made with SHA-1, which no longer protects against forgery.
    pub fn old_method(&self) -> bool {
        ["1.2.840.113549.1.1.5", "1.2.840.10045.4.1"].contains(&&self.how.oid.to_string()[..])
    }
}

/// The way from a certificate up: the certificate, its issuer, and so on as far as it can be followed.
pub(crate) fn chain(first: &[u8], pool: &[Vec<u8>], own: &[Own]) -> Vec<Link> {
    let Some(first) = Link::read(first) else { return vec![] };
    let mut all: Vec<Link> = vec![];
    for c in pool.iter().chain(own.iter().map(|o| &o.cert)) {
        if all.len() < 300 && !all.iter().any(|a| a.der == *c) {
            all.extend(Link::read(c));
        }
    }
    let anchor = |l: &Link| own.iter().any(|o| o.issues && o.cert == l.der);
    // One issuer can have several certificates, so all ways are tried. Files made to keep us busy are cut short.
    let (mut best, mut todo, mut left) = (vec![], vec![vec![first]], 400);
    while let Some(way) = todo.pop() {
        let last = way.last().unwrap();
        if anchor(last) && way.len() > 1 {
            return way;
        }
        let end = last.top;
        let rank = |w: &[Link]| (w.last().is_some_and(|l| l.top), w.len());
        if best.is_empty() || rank(&way) > rank(&best) {
            best = way.clone();
        }
        left -= 1;
        if end || way.len() > 8 || left == 0 {
            if left == 0 { break }
            continue;
        }
        let Some(part) = SignedPart::read(&last.der) else { continue };
        let by = last.cert.tbs_certificate().issuer();
        for c in all.iter().filter(|c| c.cert.tbs_certificate().subject() == by && !way.iter().any(|w| w.der == c.der)) {
            if c.signed(&part) {
                todo.push([&way[..], &[c.clone()]].concat());
            }
        }
    }
    best
}
/// Whether the way from the first certificate up to the one at `end` keeps to the rules. An error says why not.
pub(crate) fn sound(chain: &[Link], end: usize, at: i64) -> Result<(), String> {
    if let Some(why) = chain[0].odd() {
        return Err(why);
    }
    for i in 1..=end {
        if SignedPart::read(&chain[i - 1].der).is_none_or(|p| p.old_method()) {
            return Err(format!("{} signed the certificate below it with SHA-1, an old method that no longer protects against forgery.", chain[i].name()));
        }
        // An issuer that signs for itself does not count for the length.
        let below = chain[1..i].iter().filter(|c| !c.top).count();
        if let Some(why) = chain[i].refuses(below, at) {
            return Err(why);
        }
    }
    Ok(())
}

/// What a certificate says about itself.
#[derive(Serialize, Clone, Debug)]
pub struct Details {
    pub person: Person,
    /// The organisation that issued it, if that is named.
    pub issuer_organisation: String,
    pub serial: String,
    /// May issue certificates for others.
    pub issues: bool,
    /// What it is meant for, in words.
    pub uses: Vec<String>,
    /// The servers that know whether it was withdrawn.
    pub servers: Vec<String>,
}
/// Reads the details of a certificate for people to look at.
pub fn certificate_details(der: &[u8]) -> Result<Details> {
    let l = Link::read(der).context("This certificate cannot be read.")?;
    let t = l.cert.tbs_certificate();
    let mut uses = vec![];
    if let Some(u) = l.extension::<KeyUsage>() {
        for (on, what) in [(u.digital_signature() || u.non_repudiation(), "Signing"), (u.key_encipherment() || u.data_encipherment() || u.key_agreement(), "Encryption"), (u.key_cert_sign(), "Issuing certificates"), (u.crl_sign(), "Lists of withdrawn certificates")] {
            uses.extend(on.then(|| what.to_owned()));
        }
    }
    if let Some(u) = l.extension::<ExtendedKeyUsage>() {
        for (id, what) in [("1.3.6.1.5.5.7.3.8", "Time stamps"), ("1.3.6.1.5.5.7.3.4", "Email"), ("1.3.6.1.5.5.7.3.9", "Answers about withdrawn certificates"), ("1.3.6.1.5.5.7.3.36", "Signing documents"), ("1.3.6.1.5.5.7.3.3", "Signing programs"), ("1.3.6.1.5.5.7.3.1", "Web servers"), ("1.3.6.1.5.5.7.3.2", "Signing in to servers")] {
            uses.extend(u.0.iter().any(|o| o.to_string() == id).then(|| what.to_owned()));
        }
    }
    let (ask, lists) = l.asks();
    Ok(Details {
        person: person(&l.cert),
        issuer_organisation: name_part(t.issuer(), ORGANISATION).unwrap_or_default(),
        serial: t.serial_number().as_bytes().iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" "),
        issues: l.is_issuer(),
        uses,
        servers: [ask, lists].concat(),
    })
}

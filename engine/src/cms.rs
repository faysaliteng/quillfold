//! Makes and checks the signed messages (CMS, RFC 5652) that a signature in a PDF consists of, and time stamps (RFC 3161).
use crate::ids::{called, Cert, DigitalId, Key};
use crate::withdrawn::Evidence;
use anyhow::{anyhow, bail, Context, Result};
use cms::cert::IssuerAndSerialNumber;
use cms::content_info::{CmsVersion, ContentInfo};
use cms::signed_data::{EncapsulatedContentInfo, SignerIdentifier, SignerInfo, SignerInfos};
use der::asn1::{Any, Int, ObjectIdentifier, OctetString, SetOfVec};
use der::{Decode, Encode, EncodingRules, Sequence, SliceReader, Tag, Tagged};
use rsa::pkcs1::DecodeRsaPublicKey;
use rsa::signature::hazmat::PrehashVerifier;
use rsa::traits::PublicKeyParts;
use sha1::Sha1;
use sha2::{Digest, Sha256, Sha384, Sha512};
use std::io::Read;
use std::time::Duration;
use x509_cert::attr::{Attribute, Attributes};
use x509_cert::spki::{AlgorithmIdentifierOwned, SubjectPublicKeyInfoOwned};

const fn oid(s: &str) -> ObjectIdentifier {
    ObjectIdentifier::new_unwrap(s)
}
const DATA: ObjectIdentifier = oid("1.2.840.113549.1.7.1");
const SIGNED_DATA: ObjectIdentifier = oid("1.2.840.113549.1.7.2");
const CONTENT_TYPE: ObjectIdentifier = oid("1.2.840.113549.1.9.3");
const MESSAGE_DIGEST: ObjectIdentifier = oid("1.2.840.113549.1.9.4");
const SIGNING_TIME: ObjectIdentifier = oid("1.2.840.113549.1.9.5");
const SIGNING_CERT: ObjectIdentifier = oid("1.2.840.113549.1.9.16.2.12");
const SIGNING_CERT_V2: ObjectIdentifier = oid("1.2.840.113549.1.9.16.2.47");
const TIME_STAMP: ObjectIdentifier = oid("1.2.840.113549.1.9.16.2.14");
/// Answers and lists about withdrawn certificates that some programs put into the signature.
const PROOF: ObjectIdentifier = oid("1.2.840.113583.1.1.8");
const TST_INFO: ObjectIdentifier = oid("1.2.840.113549.1.9.16.1.4");
pub(crate) const SHA1: ObjectIdentifier = oid("1.3.14.3.2.26");
pub(crate) const SHA256: ObjectIdentifier = oid("2.16.840.1.101.3.4.2.1");
const SHA384: ObjectIdentifier = oid("2.16.840.1.101.3.4.2.2");
const SHA512: ObjectIdentifier = oid("2.16.840.1.101.3.4.2.3");
const RSA: ObjectIdentifier = oid("1.2.840.113549.1.1.1");
const RSA_PSS: ObjectIdentifier = oid("1.2.840.113549.1.1.10");
const RSA_SHA1: ObjectIdentifier = oid("1.2.840.113549.1.1.5");
const RSA_SHA256: ObjectIdentifier = oid("1.2.840.113549.1.1.11");
const RSA_SHA384: ObjectIdentifier = oid("1.2.840.113549.1.1.12");
const RSA_SHA512: ObjectIdentifier = oid("1.2.840.113549.1.1.13");
const EC: ObjectIdentifier = oid("1.2.840.10045.2.1");
const EC_SHA1: ObjectIdentifier = oid("1.2.840.10045.4.1");
const EC_SHA256: ObjectIdentifier = oid("1.2.840.10045.4.3.2");
const EC_SHA384: ObjectIdentifier = oid("1.2.840.10045.4.3.3");
const EC_SHA512: ObjectIdentifier = oid("1.2.840.10045.4.3.4");
const P256: ObjectIdentifier = oid("1.2.840.10045.3.1.7");
const P384: ObjectIdentifier = oid("1.3.132.0.34");

/// SignedData with the certificates left as they are, because their exact bytes count.
#[derive(Clone, Sequence)]
struct Signed {
    version: CmsVersion,
    digests: SetOfVec<AlgorithmIdentifierOwned>,
    content: EncapsulatedContentInfo,
    #[asn1(context_specific = "0", tag_mode = "IMPLICIT", constructed = "true", optional = "true")]
    certs: Option<SetOfVec<Any>>,
    #[asn1(context_specific = "1", tag_mode = "IMPLICIT", constructed = "true", optional = "true")]
    revoked: Option<SetOfVec<Any>>,
    signers: SignerInfos,
}
/// SigningCertificateV2 of RFC 5035. Without a method it is SHA-256.
#[derive(Clone, Sequence)]
struct SigningCertV2 {
    certs: Vec<CertIdV2>,
    #[asn1(optional = "true")]
    policies: Option<Any>,
}
#[derive(Clone, Sequence)]
struct CertIdV2 {
    #[asn1(optional = "true")]
    method: Option<AlgorithmIdentifierOwned>,
    hash: OctetString,
    #[asn1(optional = "true")]
    issuer: Option<Any>,
}
#[derive(Clone, Sequence)]
struct Imprint {
    method: AlgorithmIdentifierOwned,
    hash: OctetString,
}
#[derive(Clone, Sequence)]
struct StampRequest {
    version: u8,
    imprint: Imprint,
    nonce: Int,
    want_cert: bool,
}
#[derive(Clone, Sequence)]
struct StampReply {
    status: Vec<Any>,
    #[asn1(optional = "true")]
    token: Option<Any>,
}

pub(crate) fn hash(method: ObjectIdentifier, parts: &[&[u8]]) -> Option<Vec<u8>> {
    fn run<D: Digest>(parts: &[&[u8]]) -> Vec<u8> {
        let mut d = D::new();
        parts.iter().for_each(|p| d.update(p));
        d.finalize().to_vec()
    }
    Some(match method {
        SHA1 => run::<Sha1>(parts),
        SHA256 => run::<Sha256>(parts),
        SHA384 => run::<Sha384>(parts),
        SHA512 => run::<Sha512>(parts),
        _ => return None,
    })
}
fn plain(oid: ObjectIdentifier) -> AlgorithmIdentifierOwned {
    AlgorithmIdentifierOwned { oid, parameters: None }
}
fn attribute(oid: ObjectIdentifier, value: &impl Encode) -> Result<Attribute> {
    Ok(Attribute { oid, values: SetOfVec::try_from(vec![Any::from_der(&value.to_der()?)?])? })
}

// ---- Making

/// Signs these bytes. `when` is written into the signature itself, which only the older format does.
pub(crate) fn sign(id: &DigitalId, parts: &[&[u8]], when: Option<i64>, stamp: Option<&str>) -> Result<Vec<u8>> {
    let (method, algorithm) = match id.key {
        Key::Rsa(_) => (SHA256, AlgorithmIdentifierOwned { oid: RSA, parameters: Some(Any::null()) }),
        Key::P256(_) => (SHA256, plain(EC_SHA256)),
        Key::P384(_) => (SHA384, plain(EC_SHA384)),
    };
    let digest = hash(method, parts).context("no digest")?;
    let own = CertIdV2 { method: None, hash: OctetString::new(Sha256::digest(&id.certs[0]).to_vec())?, issuer: None };
    let mut attrs = vec![
        attribute(CONTENT_TYPE, &DATA)?,
        attribute(MESSAGE_DIGEST, &OctetString::new(digest)?)?,
        attribute(SIGNING_CERT_V2, &SigningCertV2 { certs: vec![own], policies: None })?,
    ];
    if let Some(t) = when {
        attrs.push(attribute(SIGNING_TIME, &x509_cert::time::Time::UtcTime(der::asn1::UtcTime::from_unix_duration(Duration::from_secs(t as u64))?))?);
    }
    let attrs = Attributes::try_from(attrs)?;
    let signature = id.key.sign(&attrs.to_der()?)?;
    let unsigned = match stamp {
        Some(url) => Some(Attributes::try_from(vec![Attribute { oid: TIME_STAMP, values: SetOfVec::try_from(vec![Any::from_der(&ask_stamp(url, &[&signature])?)?])? }])?),
        None => None,
    };
    let t = x509_cert::Certificate::from_der(&id.certs[0]).context("The certificate of this digital ID could not be read.")?;
    let signer = SignerInfo {
        version: CmsVersion::V1,
        sid: SignerIdentifier::IssuerAndSerialNumber(IssuerAndSerialNumber { issuer: t.tbs_certificate().issuer().clone(), serial_number: t.tbs_certificate().serial_number().clone() }),
        digest_alg: plain(method),
        signed_attrs: Some(attrs),
        signature_algorithm: algorithm,
        signature: OctetString::new(signature)?,
        unsigned_attrs: unsigned,
    };
    let certs = id.certs.iter().map(|c| Any::from_der(c)).collect::<Result<Vec<_>, _>>()?;
    let signed = Signed {
        version: CmsVersion::V1,
        digests: SetOfVec::try_from(vec![plain(method)])?,
        content: EncapsulatedContentInfo { econtent_type: DATA, econtent: None },
        certs: Some(SetOfVec::try_from(certs)?),
        revoked: None,
        signers: SignerInfos::try_from(vec![signer])?,
    };
    Ok(ContentInfo { content_type: SIGNED_DATA, content: Any::from_der(&signed.to_der()?)? }.to_der()?)
}

/// What talks to servers. It gives up after some seconds, and lets a server pass the question on this many times.
pub(crate) fn agent(seconds: u64, passed_on: u32) -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
    ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(seconds))).max_redirects(passed_on).tls_config(tls).build().into()
}
/// Asks a time stamp server to confirm that these bytes exist now. It gets to see only a digest of them.
pub(crate) fn ask_stamp(url: &str, parts: &[&[u8]]) -> Result<Vec<u8>> {
    let url = url.trim();
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        bail!("The address of the time stamp server has to start with https:// or http://.");
    }
    let digest = hash(SHA256, parts).context("no digest")?;
    let mut nonce = [0u8; 9];
    getrandom::fill(&mut nonce[1..]).map_err(|e| anyhow!("No random numbers: {e}"))?;
    // A positive number without needless zeros.
    nonce[1] = nonce[1] & 0x7F | 0x40;
    let ask = StampRequest { version: 1, imprint: Imprint { method: plain(SHA256), hash: OctetString::new(digest)? }, nonce: Int::new(&nonce[1..])?, want_cert: true }.to_der()?;
    let mut reply = agent(20, 10).post(url).header("Content-Type", "application/timestamp-query").send(&ask[..]).map_err(|e| anyhow!("The time stamp server did not answer ({e}). Nothing was signed."))?;
    let mut body = vec![];
    reply.body_mut().as_reader().take(1 << 20).read_to_end(&mut body).context("The answer of the time stamp server could not be read. Nothing was signed.")?;
    let odd = "The time stamp server sent an answer that is not right. Nothing was signed.";
    let reply = StampReply::from_der(&body).context(odd)?;
    let status = reply.status.first().and_then(|s| s.value().last().copied());
    let token = match (status, reply.token) {
        (Some(0 | 1), Some(t)) => t.to_der()?,
        _ => bail!("The time stamp server refused to give a time stamp. Nothing was signed."),
    };
    let info = stamp_info(&token).context(odd)?;
    if info.nonce.as_deref() != Some(&nonce[1..]) || check_stamp(&token, parts).is_err() {
        bail!(odd);
    }
    Ok(token)
}

// ---- Checking

/// Why a signature is not accepted.
#[derive(Debug)]
pub(crate) enum Fault {
    /// It is wrong.
    Bad(String),
    /// It may be right, but this program cannot tell.
    Unknown(String),
}
fn bad<T>(s: &str) -> Result<T, Fault> {
    Err(Fault::Bad(s.into()))
}
fn unknown<T>(s: &str) -> Result<T, Fault> {
    Err(Fault::Unknown(s.into()))
}
const ODD_FORM: &str = "The signature is stored in a form that cannot be checked here.";

pub(crate) struct Checked {
    pub cert: Cert,
    /// The certificates in the signature, that of the signer first.
    pub certs: Vec<Vec<u8>>,
    /// The time that the signer's computer wrote into the signature.
    pub when: Option<i64>,
    pub stamp: Option<Result<Stamp, Fault>>,
    /// Lists and answers about withdrawn certificates that lie in the signature, not yet checked.
    pub proof: Vec<Evidence>,
    /// Made with a method that is no longer safe.
    pub weak: Option<String>,
}
pub(crate) struct Stamp {
    pub when: i64,
    pub by: String,
    pub certs: Vec<Vec<u8>>,
    pub proof: Vec<Evidence>,
}

/// How the content belongs to the signature.
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Kind {
    /// The content is outside.
    Apart,
    /// An old form: the signature holds a SHA-1 digest of the content.
    Sha1Inside,
    /// A time stamp, which holds a digest of the content.
    Stamp,
}

fn open(cms: &[u8]) -> Result<Signed, Fault> {
    // The room for the signature is filled up with zeros.
    let mut r = SliceReader::new_with_encoding_rules(cms, EncodingRules::Ber).map_err(|_| Fault::Bad("The signature is empty.".into()))?;
    let info = ContentInfo::decode(&mut r).map_err(|_| Fault::Bad("The signature itself is damaged.".into()))?;
    if info.content_type != SIGNED_DATA {
        return unknown(ODD_FORM);
    }
    let raw = info.content.to_der().map_err(|_| Fault::Unknown(ODD_FORM.into()))?;
    Signed::from_ber(&raw).map_err(|_| Fault::Unknown(ODD_FORM.into()))
}
fn only<'a>(a: &'a Attributes, oid: ObjectIdentifier) -> Result<Option<&'a Any>, Fault> {
    let mut all = a.iter().filter(|a| a.oid == oid);
    match (all.next(), all.next()) {
        (None, _) => Ok(None),
        (Some(a), None) if a.values.len() == 1 => Ok(a.values.get(0)),
        _ => bad("The signature contradicts itself."),
    }
}

/// Checks that the signature was made for exactly these bytes, by the owner of the certificate in it.
pub(crate) fn check(cms: &[u8], parts: &[&[u8]], kind: Kind) -> Result<Checked, Fault> {
    let s = open(cms)?;
    let mut signers = s.signers.0.iter();
    let (Some(who), None) = (signers.next(), signers.next()) else { return bad("The signature does not name exactly one signer.") };
    let certs: Vec<Vec<u8>> = s.certs.iter().flat_map(|c| c.iter()).filter_map(|c| c.to_der().ok()).collect();
    let mut read: Vec<(Vec<u8>, Cert)> = certs.into_iter().filter_map(|c| Cert::from_der(&c).ok().map(|x| (c, x))).collect();
    let mine = read.iter().position(|(_, c)| {
        let t = c.tbs_certificate();
        match &who.sid {
            SignerIdentifier::IssuerAndSerialNumber(n) => *t.issuer() == n.issuer && t.serial_number().as_bytes() == n.serial_number.as_bytes(),
            SignerIdentifier::SubjectKeyIdentifier(k) => t.get_extension::<x509_cert::ext::pkix::SubjectKeyIdentifier>().ok().flatten().is_some_and(|(_, x)| x == *k),
        }
    });
    let Some(mine) = mine else { return bad("The certificate of the signer is missing in the signature.") };
    read.swap(0, mine);

    let method = who.digest_alg.oid;
    if hash(method, &[]).is_none() {
        return unknown("The signature uses a method that cannot be checked here.");
    }
    // What the signature is about: the bytes themselves, or what it holds.
    let inside = match (&s.content.econtent, kind) {
        (None, Kind::Apart) => None,
        (Some(c), Kind::Sha1Inside | Kind::Stamp) => Some(OctetString::from_ber(&c.to_der().unwrap_or_default()).map_err(|_| Fault::Unknown(ODD_FORM.into()))?.into_bytes().to_vec()),
        _ => return bad("The signature does not belong to this document."),
    };
    const CHANGED: &str = "The signed part of the document is not what was signed.";
    if let Some(c) = &inside {
        let right = match kind {
            Kind::Stamp => s.content.econtent_type == TST_INFO && tst(c).is_some_and(|t| hash(t.method, parts).is_some_and(|h| h == t.hash)),
            _ => hash(SHA1, parts).as_ref() == Some(c),
        };
        if !right {
            return bad(CHANGED);
        }
    }
    let content: Vec<&[u8]> = inside.as_ref().map_or(parts.to_vec(), |c| vec![&c[..]]);

    let signature = who.signature.as_bytes();
    let key = read[0].1.tbs_certificate().subject_public_key_info();
    let mut when = None;
    let right = match &who.signed_attrs {
        Some(a) => {
            let Some(d) = only(a, MESSAGE_DIGEST)? else { return bad("The signature does not say what was signed.") };
            if Some(d.value()) != hash(method, &content).as_deref() {
                return bad(CHANGED);
            }
            if only(a, CONTENT_TYPE)?.is_none_or(|t| t.value() != s.content.econtent_type.as_bytes()) {
                return bad("The signature contradicts itself.");
            }
            if !names_cert(a, &read[0].0)? {
                return bad("The signature names a different certificate than the one that comes with it.");
            }
            when = only(a, SIGNING_TIME)?.and_then(|t| x509_cert::time::Time::from_der(&t.to_der().ok()?).ok()).map(|t| t.to_unix_duration().as_secs() as i64);
            // Some programs do not put the parts in the order that the standard asks for.
            let stored = a.to_der().unwrap_or_default();
            let sorted = Attributes::from_der(&stored).and_then(|a| a.to_der()).unwrap_or_default();
            verify(key, &who.signature_algorithm, method, &[&stored], signature)? || verify(key, &who.signature_algorithm, method, &[&sorted], signature)?
        }
        None if kind == Kind::Stamp => return bad("The time stamp is not complete."),
        None => verify(key, &who.signature_algorithm, method, &content, signature)?,
    };
    if !right {
        return bad("The signature was not made with the key that belongs to its certificate.");
    }
    let stamp = who.unsigned_attrs.as_ref().and_then(|a| a.iter().find(|a| a.oid == TIME_STAMP)?.values.get(0)).map(|t| check_stamp(&t.to_der().unwrap_or_default(), &[signature]));
    let mut proof: Vec<Evidence> = s.revoked.iter().flat_map(|r| r.iter()).filter_map(|r| Evidence::list(&r.to_der().ok()?)).collect();
    if let Some(v) = who.signed_attrs.as_ref().and_then(|a| a.iter().find(|a| a.oid == PROOF)?.values.get(0)) {
        // Lists have the number 0, answers 1.
        for part in Vec::<Any>::from_ber(&v.to_der().unwrap_or_default()).unwrap_or_default() {
            let Tag::ContextSpecific { number, .. } = part.tag() else { continue };
            for one in Vec::<Any>::from_ber(part.value()).unwrap_or_default() {
                let raw = one.to_der().unwrap_or_default();
                proof.extend(match number.value() { 0 => Evidence::list(&raw), 1 => Evidence::answer(&raw), _ => None });
            }
        }
    }
    let short = weak_key(key);
    let weak = if method == SHA1 || kind == Kind::Sha1Inside { Some("It was made with SHA-1, an old method that no longer protects against forgery.".into()) } else { short };
    Ok(Checked { cert: read[0].1.clone(), certs: read.into_iter().map(|c| c.0).collect(), when, stamp, proof, weak })
}
/// Whether the certificate is the one that the signer meant, if the signature says so.
fn names_cert(a: &Attributes, cert: &[u8]) -> Result<bool, Fault> {
    let first = |v: &Any| {
        let list = Vec::<Any>::from_ber(&v.to_der().ok()?).ok()?;
        Vec::<Any>::from_ber(&list.first()?.to_der().ok()?).ok()?.into_iter().next()?.to_der().ok()
    };
    if let Some(v) = only(a, SIGNING_CERT_V2)? {
        let Some(c) = first(v).and_then(|c| CertIdV2::from_ber(&c).ok()) else { return unknown(ODD_FORM) };
        let Some(h) = hash(c.method.map_or(SHA256, |m| m.oid), &[cert]) else { return unknown(ODD_FORM) };
        return Ok(h == c.hash.as_bytes());
    }
    if let Some(v) = only(a, SIGNING_CERT)? {
        let Some(c) = first(v).and_then(|c| Vec::<Any>::from_ber(&c).ok()) else { return unknown(ODD_FORM) };
        return Ok(c.first().is_some_and(|h| hash(SHA1, &[cert]).as_deref() == Some(h.value())));
    }
    Ok(true)
}

pub(crate) fn verify(key: &SubjectPublicKeyInfoOwned, how: &AlgorithmIdentifierOwned, method: ObjectIdentifier, parts: &[&[u8]], signature: &[u8]) -> Result<bool, Fault> {
    const KIND: &str = "The signature uses a kind of key or method that cannot be checked here.";
    let method = match how.oid {
        RSA_SHA1 | EC_SHA1 => SHA1,
        RSA_SHA256 | EC_SHA256 => SHA256,
        RSA_SHA384 | EC_SHA384 => SHA384,
        RSA_SHA512 | EC_SHA512 => SHA512,
        RSA | EC | RSA_PSS => method,
        _ => return unknown(KIND),
    };
    let bits = key.subject_public_key.raw_bytes();
    macro_rules! each_hash {
        ($method:expr, |$d:ident| $e:expr) => {
            match $method {
                SHA1 => { type $d = Sha1; $e }
                SHA256 => { type $d = Sha256; $e }
                SHA384 => { type $d = Sha384; $e }
                SHA512 => { type $d = Sha512; $e }
                _ => return unknown(KIND),
            }
        };
    }
    if key.algorithm.oid == RSA || key.algorithm.oid == RSA_PSS {
        let Ok(k) = rsa::PublicKey::from_pkcs1_der(bits) else { return unknown(KIND) };
        if how.oid == RSA_PSS {
            let Some((method, salt)) = pss(how) else { return unknown(KIND) };
            let digest = hash(method, parts).unwrap_or_default();
            let Ok(s) = rsa::pss::Signature::try_from(signature) else { return Ok(false) };
            return Ok(each_hash!(method, |D| rsa::pss::VerifyingKey::<D>::new_with_salt_len(k, salt).verify_prehash(&digest, &s).is_ok()));
        }
        let digest = hash(method, parts).unwrap_or_default();
        let Ok(s) = rsa::pkcs1v15::Signature::try_from(signature) else { return Ok(false) };
        return Ok(each_hash!(method, |D| rsa::pkcs1v15::VerifyingKey::<D>::new(k).verify_prehash(&digest, &s).is_ok()));
    }
    if key.algorithm.oid != EC {
        return unknown(KIND);
    }
    let digest = hash(method, parts).unwrap_or_default();
    match key.algorithm.parameters.as_ref().and_then(|p| p.decode_as::<ObjectIdentifier>().ok()) {
        Some(P256) => {
            let Ok(k) = p256::ecdsa::VerifyingKey::from_sec1_bytes(bits) else { return bad("The key in the certificate is damaged.") };
            Ok(p256::ecdsa::Signature::from_der(signature).is_ok_and(|s| k.verify_prehash(&digest, &s).is_ok()))
        }
        Some(P384) => {
            let Ok(k) = p384::ecdsa::VerifyingKey::from_sec1_bytes(bits) else { return bad("The key in the certificate is damaged.") };
            Ok(p384::ecdsa::Signature::from_der(signature).is_ok_and(|s| k.verify_prehash(&digest, &s).is_ok()))
        }
        _ => unknown(KIND),
    }
}
/// The method and the length of the salt of an RSA-PSS signature. Both digests in it have to be the same.
fn pss(how: &AlgorithmIdentifierOwned) -> Option<(ObjectIdentifier, usize)> {
    let (mut method, mut mask, mut salt) = (SHA1, SHA1, 20);
    let list = how.parameters.as_ref().map(|p| Vec::<Any>::from_der(&p.to_der().unwrap_or_default())).transpose().ok()?.unwrap_or_default();
    for p in list {
        let v = p.value();
        match p.tag() {
            Tag::ContextSpecific { number, .. } if number.value() == 0 => method = AlgorithmIdentifierOwned::from_der(v).ok()?.oid,
            Tag::ContextSpecific { number, .. } if number.value() == 1 => mask = AlgorithmIdentifierOwned::from_der(&AlgorithmIdentifierOwned::from_der(v).ok()?.parameters?.to_der().ok()?).ok()?.oid,
            Tag::ContextSpecific { number, .. } if number.value() == 2 => salt = u16::from_der(v).ok()? as usize,
            _ => {}
        }
    }
    (method == mask).then_some((method, salt))
}

/// Whether the certificate vouches only for itself.
pub(crate) fn is_rsa(key: &SubjectPublicKeyInfoOwned) -> bool {
    key.algorithm.oid == RSA
}
pub(crate) fn self_signed(c: &Cert) -> bool {
    let t = c.tbs_certificate();
    let Ok(body) = t.to_der() else { return false };
    t.subject() == t.issuer() && verify(t.subject_public_key_info(), c.signature_algorithm(), SHA256, &[&body], c.signature().raw_bytes()).unwrap_or(false)
}
pub(crate) fn method(key: &SubjectPublicKeyInfoOwned) -> String {
    if let Ok(k) = rsa::PublicKey::from_pkcs1_der(key.subject_public_key.raw_bytes()) {
        return format!("RSA, {} bits", k.size() * 8);
    }
    match key.algorithm.parameters.as_ref().and_then(|p| p.decode_as::<ObjectIdentifier>().ok()) {
        Some(P256) => "Elliptic curve P-256".into(),
        Some(P384) => "Elliptic curve P-384".into(),
        _ => "Another method".into(),
    }
}
fn weak_key(key: &SubjectPublicKeyInfoOwned) -> Option<String> {
    let k = rsa::PublicKey::from_pkcs1_der(key.subject_public_key.raw_bytes()).ok()?;
    (k.size() < 256).then(|| format!("Its key is short ({} bits) and no longer safe against forgery.", k.size() * 8))
}

// ---- Time stamps

struct Tst {
    method: ObjectIdentifier,
    hash: Vec<u8>,
    when: i64,
    nonce: Option<Vec<u8>>,
}
/// Reads what a time stamp says. The time can have parts of seconds, which the ASN.1 library does not take.
fn tst(der: &[u8]) -> Option<Tst> {
    let parts = Vec::<Any>::from_ber(der).ok()?;
    let imprint = Imprint::from_ber(&parts.get(2)?.to_der().ok()?).ok()?;
    let time = parts.get(4).filter(|t| t.tag() == Tag::GeneralizedTime)?;
    let time = std::str::from_utf8(time.value()).ok()?.strip_suffix('Z')?;
    let when = chrono::NaiveDateTime::parse_from_str(time.get(..14)?, "%Y%m%d%H%M%S").ok()?.and_utc().timestamp();
    let nonce = parts[5..].iter().find(|p| p.tag() == Tag::Integer).map(|p| p.value().to_vec());
    Some(Tst { method: imprint.method.oid, hash: imprint.hash.into_bytes().to_vec(), when, nonce })
}
fn stamp_info(token: &[u8]) -> Option<Tst> {
    let s = open(token).ok()?;
    let c = OctetString::from_ber(&s.content.econtent?.to_der().ok()?).ok()?;
    tst(c.as_bytes())
}
/// Checks that the time stamp was given for exactly these bytes.
pub(crate) fn check_stamp(token: &[u8], parts: &[&[u8]]) -> Result<Stamp, Fault> {
    let c = check(token, parts, Kind::Stamp)?;
    let Some(info) = stamp_info(token) else { return unknown(ODD_FORM) };
    // Only certificates that are made for it may give time stamps.
    let usage = c.cert.tbs_certificate().get_extension::<x509_cert::ext::pkix::ExtendedKeyUsage>().ok().flatten();
    if usage.is_none_or(|(_, u)| !u.0.contains(&oid("1.3.6.1.5.5.7.3.8"))) {
        return bad("The time stamp was made with a certificate that is not meant for time stamps.");
    }
    Ok(Stamp { when: info.when, by: called(c.cert.tbs_certificate().subject()), certs: c.certs, proof: c.proof })
}

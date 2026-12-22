//! Digital IDs: a private key with the certificate that says whose it is, kept in a .p12 or .pfx file.
use anyhow::{anyhow, bail, Context, Result};
use der::asn1::{Any, Ia5String, ObjectIdentifier, SetOfVec};
use der::{Decode, Encode, Tag, Tagged};
use getrandom::{rand_core::UnwrapErr, SysRng};
use p256::elliptic_curve::Generate;
use p12_keystore::{error::Error as P12Error, KeyStore, KeyStoreEntry, Pkcs12Archive, PrivateKey, PrivateKeyChain};
use rsa::pkcs8::{DecodePrivateKey, EncodePrivateKey, EncodePublicKey};
use rsa::signature::{RandomizedSigner, SignatureEncoding, Signer};
use rsa::traits::PublicKeyParts;
use serde::{Deserialize, Serialize};
use sha2::Sha256;
use std::time::Duration;
use x509_cert::attr::AttributeTypeAndValue;
use x509_cert::builder::{profile::BuilderProfile, Builder, CertificateBuilder};
use x509_cert::certificate::{CertificateInner, Raw};
use x509_cert::ext::pkix::name::GeneralName;
use x509_cert::ext::pkix::{BasicConstraints, KeyUsage, KeyUsages, SubjectAltName, SubjectKeyIdentifier};
use x509_cert::ext::{Extension, ToExtension};
use x509_cert::name::{Name, RdnSequence, RelativeDistinguishedName};
use x509_cert::serial_number::SerialNumber;
use x509_cert::spki::{SubjectPublicKeyInfoOwned, SubjectPublicKeyInfoRef};
use x509_cert::time::Validity;
use zeroize::Zeroizing;

/// A certificate as other programs wrote it, without the stricter rules for new ones.
pub(crate) type Cert = CertificateInner<Raw>;

pub(crate) const COMMON_NAME: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.5.4.3");
pub(crate) const ORGANISATION: ObjectIdentifier = ObjectIdentifier::new_unwrap("2.5.4.10");
pub(crate) const EMAIL: ObjectIdentifier = ObjectIdentifier::new_unwrap("1.2.840.113549.1.9.1");

pub(crate) fn random() -> UnwrapErr<SysRng> {
    UnwrapErr(SysRng)
}

pub(crate) enum Key {
    Rsa(Box<rsa::PrivateKey>),
    P256(p256::ecdsa::SigningKey),
    P384(p384::ecdsa::SigningKey),
}

pub struct DigitalId {
    pub(crate) key: Key,
    /// The own certificate first, then those of whoever issued it.
    pub(crate) certs: Vec<Vec<u8>>,
    pub(crate) cert: Cert,
}

/// What a certificate says about its owner.
#[derive(Serialize, Clone, Debug, Default, PartialEq)]
pub struct Person {
    pub name: String,
    pub organisation: String,
    pub email: String,
    /// Who issued the certificate.
    pub issuer: String,
    pub self_signed: bool,
    /// Seconds since 1970.
    pub from: i64,
    pub to: i64,
    /// The method, such as "RSA, 3072 bits".
    pub method: String,
}

/// What a new digital ID is made from.
#[derive(Deserialize, Clone, Debug, Default)]
pub struct NewId {
    pub name: String,
    #[serde(default)]
    pub organisation: String,
    #[serde(default)]
    pub email: String,
    pub years: u32,
    /// Elliptic curve P-256 instead of RSA.
    #[serde(default)]
    pub curve: bool,
}

const UNREADABLE: &str = "This file is not a digital ID that can be used here. It has to be a .p12 or .pfx file.";

impl DigitalId {
    pub fn open(data: &[u8], password: &str) -> Result<DigitalId> {
        let all = Pkcs12Archive::from_pkcs12(data, password).map_err(|e| match e {
            P12Error::MacError(_) | P12Error::UnpadError | P12Error::Pkcs5Error(_) => anyhow!("The password of the digital ID is not right."),
            P12Error::UnsupportedEncryptionScheme | P12Error::UnsupportedMacAlgorithm => anyhow!("This digital ID is protected in a way that is not supported."),
            _ => anyhow!(UNREADABLE),
        })?;
        if all.keys.is_empty() {
            bail!("This file holds only certificates. To sign, it must also hold the private key.");
        }
        let mut why = anyhow!("The certificate that belongs to the key is missing in this file.");
        for k in &all.keys {
            let key = match Key::read(k.key.as_der()) {
                Ok(k) => k,
                Err(e) => {
                    why = e;
                    continue;
                }
            };
            let public = key.public()?;
            let certs: Vec<(Vec<u8>, Cert)> = all.certs.iter().filter_map(|c| Some((c.cert.as_der().to_vec(), Cert::from_der(c.cert.as_der()).ok()?))).collect();
            let mine = certs.iter().position(|(_, c)| c.tbs_certificate().subject_public_key_info().to_der().is_ok_and(|d| d == public));
            let Some(mine) = mine else { continue };
            // The chain in order, without anything else that is in the file.
            let mut chain = vec![mine];
            while let Some(next) = certs.iter().position(|(_, c)| c.tbs_certificate().subject() == certs[chain[chain.len() - 1]].1.tbs_certificate().issuer()).filter(|n| !chain.contains(n)) {
                chain.push(next);
            }
            return Ok(DigitalId { key, cert: certs[mine].1.clone(), certs: chain.into_iter().map(|i| certs[i].0.clone()).collect() });
        }
        Err(why)
    }
    /// Makes a digital ID that nobody else vouches for.
    pub fn create(n: &NewId) -> Result<DigitalId> {
        let name = n.name.trim();
        if name.is_empty() {
            bail!("Type the name that the digital ID is for.");
        }
        if !(1..=30).contains(&n.years) {
            bail!("A digital ID can be valid for 1 to 30 years.");
        }
        let mail = n.email.trim();
        if !mail.is_empty() && !(mail.is_ascii() && mail.contains('@')) {
            bail!("The email address does not look right.");
        }
        let key = if n.curve { Key::P256(p256::ecdsa::SigningKey::generate_from_rng(&mut random())) } else { Key::Rsa(Box::new(rsa::PrivateKey::new(&mut random(), 3072).context("The key could not be made.")?)) };
        let mut parts = vec![text(COMMON_NAME, name)?];
        if !n.organisation.trim().is_empty() {
            parts.push(text(ORGANISATION, n.organisation.trim())?);
        }
        if !mail.is_empty() {
            parts.push(AttributeTypeAndValue { oid: EMAIL, value: Any::new(Tag::Ia5String, mail.as_bytes())? });
        }
        let mut subject = RdnSequence::default();
        for p in parts {
            subject.push(RelativeDistinguishedName::try_from(SetOfVec::try_from(vec![p])?)?);
        }
        let own = Own { name: Name::from_der(&subject.to_der()?)?, mail: (!mail.is_empty()).then(|| Ia5String::new(mail)).transpose()? };
        let life = Validity::from_now(Duration::from_secs(n.years as u64 * 31_557_600))?;
        let b = CertificateBuilder::new(own, SerialNumber::generate(&mut random()), life, SubjectPublicKeyInfoOwned::from_der(&key.public()?)?).map_err(failed)?;
        let cert = match &key {
            Key::Rsa(k) => b.build_with_rng(&rsa::pkcs1v15::SigningKey::<Sha256>::new((**k).clone()), &mut random()),
            Key::P256(k) => b.build::<_, p256::ecdsa::DerSignature>(k),
            Key::P384(k) => b.build::<_, p384::ecdsa::DerSignature>(k),
        };
        let cert = cert.map_err(failed)?.to_der()?;
        Ok(DigitalId { key, cert: Cert::from_der(&cert)?, certs: vec![cert] })
    }
    /// The file to keep, protected with a password.
    pub fn to_p12(&self, password: &str) -> Result<Vec<u8>> {
        if password.chars().count() < 6 {
            bail!("Choose a password with at least 6 characters. Whoever has the file and the password can sign in your name.");
        }
        let key = PrivateKey::from_der(&self.key.private()?).context("The digital ID could not be written.")?;
        let certs = self.certs.iter().map(|c| p12_keystore::Certificate::from_der(c)).collect::<Result<Vec<_>, _>>().context("The digital ID could not be written.")?;
        let mut store = KeyStore::new();
        // The label is stored in 16-bit characters.
        let label: String = self.person().name.chars().filter(|c| (*c as u32) < 0x10000).collect();
        store.add_entry(&label, KeyStoreEntry::PrivateKeyChain(PrivateKeyChain::new("1", key, certs)));
        store.writer(password).encryption_iterations(200_000).mac_iterations(200_000).write().context("The digital ID could not be written.")
    }
    /// The part that others may have, to check signatures and to encrypt files for the owner.
    pub fn certificate(&self) -> &[u8] {
        &self.certs[0]
    }
    pub fn person(&self) -> Person {
        person(&self.cert)
    }
}

/// Reads a certificate file, as text (PEM) or bytes (DER). Returns it in bytes, and whose it is.
pub fn read_certificate(data: &[u8]) -> Result<(Vec<u8>, Person)> {
    const WHY: &str = "This file is not a certificate that can be read here. It has to be a .cer, .crt or .pem file.";
    if data.windows(11).any(|w| w == b"PRIVATE KEY") {
        bail!("This file holds a private key. Choose the file with the certificate only.");
    }
    let der = match data.windows(27).position(|w| w == b"-----BEGIN CERTIFICATE-----") {
        Some(i) => {
            const END: &[u8] = b"-----END CERTIFICATE-----";
            let end = data[i..].windows(END.len()).position(|w| w == END).context(WHY)?;
            der::pem::decode_vec(&data[i..i + end + END.len()]).ok().context(WHY)?.1
        }
        None => data.to_vec(),
    };
    let c = Cert::from_der(&der).ok().context(WHY)?;
    Ok((der, person(&c)))
}
/// The digest that tells certificates apart, as other programs show it.
pub fn fingerprint(der: &[u8]) -> String {
    use sha2::Digest;
    Sha256::digest(der).iter().map(|b| format!("{b:02X}")).collect::<Vec<_>>().join(" ")
}

fn failed(e: x509_cert::builder::Error) -> anyhow::Error {
    anyhow!("The certificate could not be made ({e}).")
}
fn text(oid: ObjectIdentifier, s: &str) -> Result<AttributeTypeAndValue> {
    if s.chars().count() > 64 || s.chars().any(char::is_control) {
        bail!("Names can have at most 64 characters.");
    }
    Ok(AttributeTypeAndValue { oid, value: Any::new(Tag::Utf8String, s.as_bytes())? })
}

/// A certificate that its owner signs.
struct Own {
    name: Name,
    mail: Option<Ia5String>,
}
impl BuilderProfile for Own {
    fn get_issuer(&self, subject: &Name) -> Name {
        subject.clone()
    }
    fn get_subject(&self) -> Name {
        self.name.clone()
    }
    fn build_extensions(&self, key: SubjectPublicKeyInfoRef<'_>, _: SubjectPublicKeyInfoRef<'_>, tbs: &x509_cert::TbsCertificate) -> x509_cert::builder::Result<Vec<Extension>> {
        let (name, mut all) = (tbs.subject(), vec![]);
        all.push(BasicConstraints { ca: false, path_len_constraint: None }.to_extension(name, &all)?);
        let mut uses = KeyUsages::DigitalSignature | KeyUsages::NonRepudiation;
        if crate::cms::is_rsa(tbs.subject_public_key_info()) {
            // Others can also encrypt files for the owner.
            uses |= KeyUsages::KeyEncipherment;
        }
        all.push(KeyUsage(uses).to_extension(name, &all)?);
        all.push(SubjectKeyIdentifier::try_from(key)?.to_extension(name, &all)?);
        if let Some(m) = &self.mail {
            all.push(SubjectAltName(vec![GeneralName::Rfc822Name(m.clone())]).to_extension(name, &all)?);
        }
        Ok(all)
    }
}

impl Key {
    fn read(pkcs8: &[u8]) -> Result<Key> {
        if let Ok(k) = rsa::PrivateKey::from_pkcs8_der(pkcs8) {
            if k.size() < 256 {
                bail!("The key of this digital ID is too short to be safe. It has {} bits; 2048 are needed.", k.size() * 8);
            }
            return Ok(Key::Rsa(Box::new(k)));
        }
        if let Ok(k) = p256::ecdsa::SigningKey::from_pkcs8_der(pkcs8) {
            return Ok(Key::P256(k));
        }
        if let Ok(k) = p384::ecdsa::SigningKey::from_pkcs8_der(pkcs8) {
            return Ok(Key::P384(k));
        }
        bail!("The key of this digital ID is of a kind that is not supported. RSA and the elliptic curves P-256 and P-384 are.")
    }
    fn private(&self) -> Result<Zeroizing<Vec<u8>>> {
        let d = match self {
            Key::Rsa(k) => k.to_pkcs8_der(),
            Key::P256(k) => k.to_pkcs8_der(),
            Key::P384(k) => k.to_pkcs8_der(),
        };
        Ok(Zeroizing::new(d.map_err(|_| anyhow!("The key could not be written."))?.as_bytes().to_vec()))
    }
    fn public(&self) -> Result<Vec<u8>> {
        let d = match self {
            Key::Rsa(k) => k.to_public_key().to_public_key_der(),
            Key::P256(k) => k.verifying_key().to_public_key_der(),
            Key::P384(k) => k.verifying_key().to_public_key_der(),
        };
        Ok(d.map_err(|_| anyhow!("The key could not be read."))?.into_vec())
    }
    /// Signs with SHA-256, or SHA-384 for the larger curve.
    pub(crate) fn sign(&self, data: &[u8]) -> Result<Vec<u8>> {
        const WHY: &str = "The digital ID could not sign.";
        Ok(match self {
            Key::Rsa(k) => rsa::pkcs1v15::SigningKey::<Sha256>::new((**k).clone()).try_sign_with_rng(&mut random(), data).context(WHY)?.to_vec(),
            Key::P256(k) => Signer::<p256::ecdsa::DerSignature>::try_sign(k, data).context(WHY)?.to_vec(),
            Key::P384(k) => Signer::<p384::ecdsa::DerSignature>::try_sign(k, data).context(WHY)?.to_vec(),
        })
    }
}

/// The text of a part of a name, whatever it is stored as.
pub(crate) fn name_part(n: &Name, oid: ObjectIdentifier) -> Option<String> {
    let v = &n.iter().find(|a| a.oid == oid)?.value;
    Some(match v.tag() {
        Tag::BmpString => String::from_utf16_lossy(&v.value().chunks_exact(2).map(|c| u16::from_be_bytes([c[0], c[1]])).collect::<Vec<_>>()),
        Tag::TeletexString => v.value().iter().map(|&b| b as char).collect(),
        _ => String::from_utf8_lossy(v.value()).into(),
    })
}
/// What to call the owner of a name.
pub(crate) fn called(n: &Name) -> String {
    [COMMON_NAME, ORGANISATION, EMAIL].iter().find_map(|o| name_part(n, *o)).unwrap_or_else(|| n.to_string())
}
pub(crate) fn person(c: &Cert) -> Person {
    let t = c.tbs_certificate();
    let mail = || {
        let (_, alt) = t.get_extension::<SubjectAltName>().ok()??;
        alt.0.into_iter().find_map(|n| match n {
            GeneralName::Rfc822Name(m) => Some(m.to_string()),
            _ => None,
        })
    };
    Person {
        name: called(t.subject()),
        organisation: name_part(t.subject(), ORGANISATION).unwrap_or_default(),
        email: mail().or_else(|| name_part(t.subject(), EMAIL)).unwrap_or_default(),
        issuer: called(t.issuer()),
        self_signed: crate::cms::self_signed(c),
        from: t.validity().not_before.to_unix_duration().as_secs() as i64,
        to: t.validity().not_after.to_unix_duration().as_secs() as i64,
        method: crate::cms::method(t.subject_public_key_info()),
    }
}

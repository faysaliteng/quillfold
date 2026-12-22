//! Files that only chosen people can open, each with their own digital ID (ISO 32000-2, 7.6.5).
//! The contents are protected like in a file with a password. Only the way to the key differs: it is sealed
//! once for every person, with the public key from their certificate.
use crate::file::get;
use crate::ids::{called, Cert, DigitalId, Key};
use crate::*;
use cbc::cipher::{block_padding::Pkcs7, BlockModeDecrypt, BlockModeEncrypt, KeyIvInit};
use ::cms::cert::IssuerAndSerialNumber;
use ::cms::content_info::{CmsVersion, ContentInfo};
use ::cms::enveloped_data::{EncryptedContentInfo, EnvelopedData, KeyTransRecipientInfo, RecipientIdentifier, RecipientInfo, RecipientInfos};
use der::asn1::{Any, ObjectIdentifier, OctetString};
use der::{Decode, Encode, EncodingRules, SliceReader};
use lopdf::{dictionary, Dictionary, Document, IncrementalDocument, Object, StringFormat};
use rsa::pkcs1::DecodeRsaPublicKey;
use rsa::traits::PublicKeyParts;
use rsa::Pkcs1v15Encrypt;
use sha2::{Digest, Sha256};
use x509_cert::ext::pkix::{KeyUsage, KeyUsages, SubjectKeyIdentifier};
use x509_cert::spki::AlgorithmIdentifierOwned;
use zeroize::Zeroizing;

const fn oid(s: &str) -> ObjectIdentifier {
    ObjectIdentifier::new_unwrap(s)
}
const DATA: ObjectIdentifier = oid("1.2.840.113549.1.7.1");
const ENVELOPED: ObjectIdentifier = oid("1.2.840.113549.1.7.3");
const RSA: ObjectIdentifier = oid("1.2.840.113549.1.1.1");
const AES128: ObjectIdentifier = oid("2.16.840.1.101.3.4.1.2");
const AES192: ObjectIdentifier = oid("2.16.840.1.101.3.4.1.22");
const AES256: ObjectIdentifier = oid("2.16.840.1.101.3.4.1.42");
const TRIPLE_DES: ObjectIdentifier = oid("1.2.840.113549.3.7");
const RC2: ObjectIdentifier = oid("1.2.840.113549.3.2");

/// The error text the UI looks for to ask for a digital ID.
pub const NEED_ID: &str = "This file is encrypted for chosen people. It opens only with the digital ID of one of them.";
const DAMAGED: &str = "The list of people who can open this file is damaged.";
const OLDER: &str = "This file is encrypted for chosen people in an older way, which cannot be opened here.";
const FILTER: &str = "DefaultCryptFilter";

pub(crate) type FileKey = Zeroizing<[u8; 32]>;

fn random<const N: usize>() -> Result<Zeroizing<[u8; N]>> {
    let mut b = Zeroizing::new([0; N]);
    getrandom::fill(&mut *b).map_err(|e| anyhow!("No random numbers: {e}"))?;
    Ok(b)
}

/// Seals a new key for these people. Returns it with what the file says about its protection.
pub(crate) fn seal(certs: &[Vec<u8>]) -> Result<(FileKey, Dictionary)> {
    if certs.is_empty() {
        bail!("Choose at least one person who can open the file.");
    }
    let (seed, key, iv) = (random::<20>()?, random::<32>()?, random::<16>()?);
    let people = certs.iter().map(|c| recipient(c, &*key)).collect::<Result<Vec<_>>>()?;
    // Everybody on the list may do everything.
    let mut secret = Zeroizing::new(seed.to_vec());
    secret.extend([0xFF; 4]);
    let sealed = cbc::Encryptor::<aes::Aes256>::new_from_slices(&*key, &*iv)?.encrypt_padded_vec::<Pkcs7>(&secret);
    let envelope = EnvelopedData {
        version: CmsVersion::V0,
        originator_info: None,
        recip_infos: RecipientInfos::try_from(people)?,
        encrypted_content: EncryptedContentInfo {
            content_type: DATA,
            content_enc_alg: AlgorithmIdentifierOwned { oid: AES256, parameters: Some(Any::from_der(&OctetString::new(iv.to_vec())?.to_der()?)?) },
            encrypted_content: Some(OctetString::new(sealed)?),
        },
        unprotected_attrs: None,
    };
    let list = ContentInfo { content_type: ENVELOPED, content: Any::from_der(&envelope.to_der()?)? }.to_der()?;
    let key = file_key(&*seed, &[&list], true);
    let filter = dictionary! {
        "Type" => "CryptFilter", "CFM" => "AESV3", "AuthEvent" => "DocOpen", "Length" => 256, "EncryptMetadata" => true,
        "Recipients" => vec![Object::String(list, StringFormat::Hexadecimal)],
    };
    let about = dictionary! {
        "Filter" => "Adobe.PubSec", "SubFilter" => "adbe.pkcs7.s5", "V" => 5, "Length" => 256, "EncryptMetadata" => true,
        "CF" => dictionary! { FILTER => filter }, "StmF" => FILTER, "StrF" => FILTER,
    };
    Ok((key, about))
}
/// Why a file cannot be encrypted for the owner of this certificate, if so.
pub fn cannot_receive(cert: &[u8]) -> Option<String> {
    recipient(cert, &[0; 32]).err().map(|e| e.to_string())
}
/// The key sealed for one person.
fn recipient(cert: &[u8], key: &[u8]) -> Result<RecipientInfo> {
    let c = x509_cert::Certificate::from_der(cert).context("A certificate could not be read.")?;
    let t = c.tbs_certificate();
    let name = called(Cert::from_der(cert)?.tbs_certificate().subject());
    let info = t.subject_public_key_info();
    if info.algorithm.oid != RSA {
        bail!("The certificate of \u{201c}{name}\u{201d} has an elliptic curve key. Encrypting works only with RSA certificates.");
    }
    if let Ok(Some((_, KeyUsage(u)))) = t.get_extension::<KeyUsage>() {
        if !u.contains(KeyUsages::KeyEncipherment) {
            bail!("The certificate of \u{201c}{name}\u{201d} was made for signing only, not for encrypting.");
        }
    }
    let public = rsa::PublicKey::from_pkcs1_der(info.subject_public_key.raw_bytes()).context("A certificate could not be read.")?;
    if public.size() < 256 {
        bail!("The key of \u{201c}{name}\u{201d} is too short to be safe.");
    }
    let sealed = public.encrypt(&mut ids::random(), Pkcs1v15Encrypt, key).context("The file could not be encrypted.")?;
    Ok(RecipientInfo::Ktri(KeyTransRecipientInfo {
        version: CmsVersion::V0,
        rid: RecipientIdentifier::IssuerAndSerialNumber(IssuerAndSerialNumber { issuer: t.issuer().clone(), serial_number: t.serial_number().clone() }),
        key_enc_alg: AlgorithmIdentifierOwned { oid: RSA, parameters: Some(Any::null()) },
        enc_key: OctetString::new(sealed)?,
    }))
}
fn file_key(seed: &[u8], lists: &[&[u8]], metadata: bool) -> FileKey {
    let mut d = Sha256::new();
    d.update(seed);
    lists.iter().for_each(|l| d.update(l));
    if !metadata {
        d.update([0xFF; 4]);
    }
    Zeroizing::new(d.finalize().into())
}

/// What a file says about its protection, if it is meant for chosen people.
pub(crate) fn about(pdf: &[u8]) -> Option<(Document, Dictionary)> {
    // Reading a large file takes a while, so files without the word are not looked at any further.
    if !pdf.windows(13).any(|w| w == b"/Adobe.PubSec") {
        return None;
    }
    let d = Document::load_mem(pdf).ok()?;
    let e = d.trailer.get(b"Encrypt").ok().and_then(|o| d.dereference(o).ok())?.1.as_dict().ok()?.clone();
    e.get(b"Filter").and_then(Object::as_name).is_ok_and(|n| n == b"Adobe.PubSec").then_some((d, e))
}
/// Opens the sealed key with a digital ID. Returns it with the rights that come with it.
pub(crate) fn unseal(d: &Document, about: &Dictionary, id: &DigitalId) -> Result<(FileKey, u32)> {
    let name = |k: &str| about.get(k.as_bytes()).and_then(Object::as_name).unwrap_or(b"");
    let filter = get(d, about, "CF").and_then(|c| c.as_dict().ok()).and_then(|c| get(d, c, &String::from_utf8_lossy(name("StmF")))).and_then(|f| f.as_dict().ok()).context(OLDER)?;
    if !filter.get(b"CFM").and_then(Object::as_name).is_ok_and(|n| n == b"AESV3") || name("StmF") != name("StrF") {
        bail!(OLDER);
    }
    let lists: Vec<&[u8]> = match get(d, filter, "Recipients") {
        Some(Object::Array(a)) => a.iter().filter_map(|o| d.dereference(o).ok()?.1.as_str().ok()).collect(),
        Some(Object::String(s, _)) => vec![s],
        _ => bail!(DAMAGED),
    };
    let metadata = [filter, about].iter().all(|x| get(d, x, "EncryptMetadata").and_then(|o| o.as_bool().ok()) != Some(false));
    for l in &lists {
        if let Some(secret) = open_envelope(l, id)? {
            let (Some(seed), Some(bits)) = (secret.get(..20), secret.get(20..24)) else { bail!(DAMAGED) };
            let bits = u32::from_be_bytes([bits[0], bits[1], bits[2], bits[3]]);
            // The second bit stands for everything.
            return Ok((file_key(seed, &lists, metadata), if bits & 2 != 0 { u32::MAX } else { bits }));
        }
    }
    bail!("This file is not meant for \u{201c}{}\u{201d}. Choose the digital ID that it was encrypted for.", id.person().name)
}
fn open_envelope(cms: &[u8], id: &DigitalId) -> Result<Option<Zeroizing<Vec<u8>>>> {
    let mut r = SliceReader::new_with_encoding_rules(cms, EncodingRules::Ber).ok().context(DAMAGED)?;
    let info = ContentInfo::decode(&mut r).ok().context(DAMAGED)?;
    if info.content_type != ENVELOPED {
        bail!(DAMAGED);
    }
    let e = EnvelopedData::from_ber(&info.content.to_der()?).ok().context(DAMAGED)?;
    let t = id.cert.tbs_certificate();
    let (issuer, serial) = (t.issuer().to_der()?, t.serial_number().to_der()?);
    let mine = |r: &RecipientIdentifier| match r {
        RecipientIdentifier::IssuerAndSerialNumber(n) => n.issuer.to_der().is_ok_and(|i| i == issuer) && n.serial_number.to_der().is_ok_and(|s| s == serial),
        RecipientIdentifier::SubjectKeyIdentifier(k) => t.get_extension::<SubjectKeyIdentifier>().ok().flatten().is_some_and(|(_, own)| own == *k),
    };
    let sealed = e.recip_infos.0.iter().find_map(|r| match r {
        RecipientInfo::Ktri(k) if mine(&k.rid) => Some(k),
        _ => None,
    });
    let Some(sealed) = sealed else { return Ok(None) };
    let Key::Rsa(key) = &id.key else { return Ok(None) };
    if sealed.key_enc_alg.oid != RSA {
        bail!(OLDER);
    }
    let key = Zeroizing::new(key.decrypt(Pkcs1v15Encrypt, sealed.enc_key.as_bytes()).ok().context(DAMAGED)?);
    let c = &e.encrypted_content;
    let data = c.encrypted_content.as_ref().context(DAMAGED)?.as_bytes();
    // The start value stands alone, or behind a number that tells the strength.
    let more = c.content_enc_alg.parameters.as_ref().context(DAMAGED)?;
    let iv = match c.content_enc_alg.oid {
        RC2 => more.decode_as::<Vec<Any>>().ok().and_then(|v| v.last().cloned()).context(DAMAGED)?.value().to_vec(),
        _ => more.value().to_vec(),
    };
    fn plain<C: KeyIvInit + BlockModeDecrypt>(key: &[u8], iv: &[u8], data: &[u8]) -> Option<Zeroizing<Vec<u8>>> {
        C::new_from_slices(key, iv).ok()?.decrypt_padded_vec::<Pkcs7>(data).ok().map(Zeroizing::new)
    }
    let open = match c.content_enc_alg.oid {
        AES128 => plain::<cbc::Decryptor<aes::Aes128>>,
        AES192 => plain::<cbc::Decryptor<aes::Aes192>>,
        AES256 => plain::<cbc::Decryptor<aes::Aes256>>,
        TRIPLE_DES => plain::<cbc::Decryptor<des::TdesEde3>>,
        RC2 if key.len() == 16 => plain::<cbc::Decryptor<rc2::Rc2>>,
        _ => bail!(OLDER),
    };
    Ok(Some(open(&key, &iv, data).context(DAMAGED)?))
}

/// The same file, with a password in place of the list of people. PDFium and lopdf can read that.
pub(crate) fn with_password(pdf: &[u8], mut d: Document, password: Dictionary) -> Result<Vec<u8>> {
    if d.xref_start == 0 || d.xref_recovery.is_some() {
        bail!("This file is damaged, so it cannot be decrypted.");
    }
    // Objects that could not be read yet have numbers too.
    d.max_id = d.max_id.max(d.trailer.get(b"Size").and_then(Object::as_i64).ok().and_then(|n| u32::try_from(n).ok()).unwrap_or(0));
    // The new protection takes the place of the old one.
    d.trailer.remove(b"Encrypt");
    let mut inc = IncrementalDocument::create_from(pdf.to_vec(), d);
    let id = inc.new_document.add_object(password);
    inc.new_document.trailer.set("Encrypt", id);
    let mut out = vec![];
    inc.save_to(&mut out).context("The file could not be decrypted.")?;
    Ok(out)
}

impl Engine {
    /// Opens a file that is encrypted for chosen people.
    pub fn open_for(&self, path: &Path, id: &DigitalId) -> Result<Doc> {
        let data = std::fs::read(path).with_context(|| format!("Could not read {}", path.display()))?;
        let mut d = self.open_bytes_for(data, id)?;
        d.path = Some(path.to_owned());
        Ok(d)
    }
    pub fn open_bytes_for(&self, data: Vec<u8>, id: &DigitalId) -> Result<Doc> {
        let Some((file, about)) = about(&data) else { return self.open_bytes(data, None) };
        let (key, rights) = unseal(&file, &about, id)?;
        let lock = lock::Lock::for_people(key, about)?;
        let mut d = self.open_bytes(lock.readable(&data)?, Some(lock.password()))?;
        d.lock = Some(Rc::new(lock));
        d.disk_lock = d.lock.clone();
        d.rights = rights;
        if d.signed {
            // Saved unchanged it stays as it is. Nothing can be added behind the signatures, though.
            d.disk = Some(Rc::new(data));
            d.rewrite = true;
        }
        Ok(d)
    }
}
impl Doc {
    /// From the next time it is saved, only the owners of these certificates can open the file.
    pub fn encrypt_for(&mut self, certs: &[Vec<u8>]) -> Result<()> {
        self.owns()?;
        let (key, about) = seal(certs)?;
        let lock = Rc::new(lock::Lock::for_people(key, about)?);
        self.change("Encrypt for people", lock::MODIFY, |d| {
            d.lock = Some(lock);
            Ok(())
        })
    }
}

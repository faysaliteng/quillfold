//! Certificate signatures, permissions, private data and the safety check.
use super::Done;
use crate::arg;
use anyhow::{Context, Result};
use base64::{prelude::BASE64_STANDARD, Engine as _};
use engine::{cannot_receive, certificate_details, fingerprint, read_certificate, DigitalId, Doc, Engine, NewId, Own, Person, Rights, Signing, Wanted};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use zeroize::Zeroizing;

fn read(path: PathBuf) -> Result<Zeroizing<Vec<u8>>> {
    Ok(Zeroizing::new(std::fs::read(&path).with_context(|| format!("Could not read {}", path.display()))?))
}
/// Writes a file that other users of the computer cannot read.
fn write_private(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    std::io::Write::write_all(&mut o.open(path)?, bytes)
}
/// Opens a digital ID. Its password is wiped from memory right after.
fn digital_id(a: &Value) -> Result<DigitalId> {
    let password = Zeroizing::new(arg::<String>(a, "secret")?);
    DigitalId::open(&read(arg(a, "id")?)?, &password)
}

/// The digital ID that comes with a request to open a file, if any.
pub fn with_id(a: &Value) -> Result<Option<DigitalId>> {
    a.get("id").filter(|i| i.is_string() && a.get("secret").is_some()).map(|_| digital_id(a)).transpose()
}
fn about(der: &[u8], person: Person) -> Value {
    json!({ "data": BASE64_STANDARD.encode(der), "print": fingerprint(der), "person": person })
}

/// The certificates that the person at this computer trusts.
fn trusted(a: &Value) -> Result<Vec<Own>> {
    #[derive(serde::Deserialize)]
    struct One {
        data: String,
        #[serde(default)]
        issues: bool,
    }
    Ok(arg::<Vec<One>>(a, "trusted")?.into_iter().filter_map(|c| Some(Own { cert: BASE64_STANDARD.decode(c.data).ok()?, issues: c.issues })).collect())
}

/// Commands that need no open document.
pub fn alone(cmd: &str, a: &Value) -> Result<Option<Value>> {
    Ok(Some(match cmd {
        "id_make" => {
            let id = DigitalId::create(&arg::<NewId>(a, "about")?)?;
            let password = Zeroizing::new(arg::<String>(a, "secret")?);
            let path = arg::<PathBuf>(a, "to")?;
            write_private(&path, &id.to_p12(&password)?).with_context(|| format!("Could not write {}", path.display()))?;
            about(id.certificate(), id.person())
        }
        "id_read" => {
            let id = digital_id(a)?;
            about(id.certificate(), id.person())
        }
        "certificate_read" => {
            let (der, person) = read_certificate(&read(arg(a, "from")?)?)?;
            about(&der, person)
        }
        "certificate_details" => {
            let der = BASE64_STANDARD.decode(arg::<String>(a, "data")?)?;
            let d = certificate_details(&der)?;
            let mut v = about(&der, d.person.clone());
            v["details"] = json!(d);
            v
        }
        // For each certificate, why it cannot be used, or null.
        "receivers" => arg::<Vec<String>>(a, "certificates")?.iter().map(|c| Ok(json!(cannot_receive(&BASE64_STANDARD.decode(c)?)))).collect::<Result<Value>>()?,
        "certificate_save" => {
            let path = arg::<PathBuf>(a, "to")?;
            std::fs::write(&path, BASE64_STANDARD.decode(arg::<String>(a, "data")?)?).with_context(|| format!("Could not write {}", path.display()))?;
            Value::Null
        }
        _ => return Ok(None),
    }))
}

pub fn run(_engine: &Engine, d: &mut Doc, cmd: &str, a: &Value) -> Result<Option<Done>> {
    let options = || -> Result<Signing> {
        let mut o = arg::<Signing>(a, "options")?;
        o.picture = match (arg::<Option<String>>(a, "drawn")?, arg::<Option<PathBuf>>(a, "picture")?) {
            (Some(b64), _) => Some(BASE64_STANDARD.decode(b64)?),
            (_, Some(p)) => Some(std::fs::read(p).context("Could not read the picture")?),
            _ => None,
        };
        o.logo = arg::<Option<String>>(a, "logo")?.map(|b| BASE64_STANDARD.decode(b)).transpose()?;
        Ok(o)
    };
    let to = || arg::<PathBuf>(a, "to");
    Ok(Some(match cmd {
        "may_sign" => Done::Told(json!(d.may_sign()?)),
        "signature_fields" => Done::Told(json!(d.empty_fields()?)),
        "signature_look" => Done::Told(json!(BASE64_STANDARD.encode(d.signature_png(&arg::<String>(a, "name")?, &options()?, arg(a, "w")?, arg(a, "h")?)?))),
        "sign" => {
            d.sign(&digital_id(a)?, &options()?, &to()?)?;
            Done::Changed(Value::Null)
        }
        "time_stamp" => {
            d.time_stamp(&arg::<String>(a, "server")?, &to()?)?;
            Done::Changed(Value::Null)
        }
        "signatures" => {
            let all = d.check_signatures(&trusted(a)?)?.into_iter().map(|s| {
                let mut v = json!(s);
                if let Some(c) = &s.certificate {
                    v["data"] = json!(BASE64_STANDARD.encode(c));
                    v["print"] = json!(fingerprint(c));
                }
                v["chain"] = s.chain.iter().map(|c| json!(BASE64_STANDARD.encode(c))).collect();
                v
            });
            Done::Told(all.collect())
        }
        "withdrawal_questions" => Done::Told(json!(d.questions(&trusted(a)?)?)),
        "ask_withdrawn" => {
            d.ask_withdrawn(&trusted(a)?, &arg::<String>(a, "id")?)?;
            Done::Told(Value::Null)
        }
        "signature_proof" => Done::Told(json!(d.proof(&trusted(a)?)?)),
        "add_proof" => {
            d.add_proof(&trusted(a)?, &to()?)?;
            Done::Changed(Value::Null)
        }
        "signed_version" => {
            let path = to()?;
            std::fs::write(&path, d.signed_version(&arg::<String>(a, "field")?)?).with_context(|| format!("Could not write {}", path.display()))?;
            Done::Told(Value::Null)
        }
        "protection" => Done::Told(json!(d.protection())),
        "protect" => {
            d.protect(arg::<Option<String>>(a, "open")?.as_deref(), &arg::<String>(a, "owner")?, arg::<Rights>(a, "rights")?)?;
            Done::Changed(Value::Null)
        }
        "encrypt_for" => {
            let certs = arg::<Vec<String>>(a, "certificates")?.iter().map(|c| Ok(BASE64_STANDARD.decode(c)?)).collect::<Result<Vec<_>>>()?;
            d.encrypt_for(&certs)?;
            Done::Changed(Value::Null)
        }
        "find_private" => Done::Told(json!(d.find_private(arg(a, "page")?, &arg::<Wanted>(a, "wanted")?)?)),
        "risks" => Done::Told(json!(d.risks()?)),
        "active" | "trusted_place" => return Ok(super::places::run(d, cmd, a)?.map(Done::Told)),
        "remove_risks" => {
            d.remove_risks(&arg::<Vec<String>>(a, "ids")?)?;
            Done::Changed(Value::Null)
        }
        _ => return Ok(None),
    }))
}

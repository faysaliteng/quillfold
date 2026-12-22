//! Certificate signatures, permissions, private data and the safety check.
use super::Done;
use crate::arg;
use anyhow::{Context, Result};
use base64::{prelude::BASE64_STANDARD, Engine as _};
use engine::{fingerprint, read_certificate, DigitalId, Doc, Engine, NewId, Rights, Signing, Wanted};
use serde_json::{json, Value};
use std::path::PathBuf;
use zeroize::Zeroizing;

fn read(path: PathBuf) -> Result<Zeroizing<Vec<u8>>> {
    Ok(Zeroizing::new(std::fs::read(&path).with_context(|| format!("Could not read {}", path.display()))?))
}
/// Opens a digital ID. Its password is wiped from memory right after.
fn digital_id(a: &Value) -> Result<DigitalId> {
    let password = Zeroizing::new(arg::<String>(a, "secret")?);
    DigitalId::open(&read(arg(a, "id")?)?, &password)
}

/// Commands that need no open document.
pub fn alone(cmd: &str, a: &Value) -> Result<Option<Value>> {
    Ok(Some(match cmd {
        "id_make" => {
            let id = DigitalId::create(&arg::<NewId>(a, "about")?)?;
            let password = Zeroizing::new(arg::<String>(a, "secret")?);
            let path = arg::<PathBuf>(a, "to")?;
            std::fs::write(&path, id.to_p12(&password)?).with_context(|| format!("Could not write {}", path.display()))?;
            json!(id.person())
        }
        "id_read" => json!(digital_id(a)?.person()),
        "certificate_read" => {
            let (der, person) = read_certificate(&read(arg(a, "from")?)?)?;
            json!({ "data": BASE64_STANDARD.encode(&der), "print": fingerprint(&der), "person": person })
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
        Ok(o)
    };
    let to = || arg::<PathBuf>(a, "to");
    Ok(Some(match cmd {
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
            let own = arg::<Vec<String>>(a, "trusted")?.iter().filter_map(|c| BASE64_STANDARD.decode(c).ok()).collect::<Vec<_>>();
            let all = d.check_signatures(&own)?.into_iter().map(|s| {
                let mut v = json!(s);
                if let Some(c) = &s.certificate {
                    v["data"] = json!(BASE64_STANDARD.encode(c));
                    v["print"] = json!(fingerprint(c));
                }
                v
            });
            Done::Told(all.collect())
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
        "find_private" => Done::Told(json!(d.find_private(arg(a, "page")?, &arg::<Wanted>(a, "wanted")?)?)),
        "risks" => Done::Told(json!(d.risks()?)),
        "remove_risks" => {
            d.remove_risks(&arg::<Vec<String>>(a, "ids")?)?;
            Done::Changed(Value::Null)
        }
        _ => return Ok(None),
    }))
}

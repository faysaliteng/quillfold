//! Secrets such as API keys, in the key store of the system: the Keychain on a Mac, the Credential Manager on Windows.
//! Each is filed under a service and under the address that it belongs to, so that it is never sent anywhere else.
//! Only Rust code gets to see them. The window may learn whether there is one, and never what it is.
use anyhow::{bail, Result};
use zeroize::Zeroizing;

/// A secret. It wipes itself, and does not show itself in messages.
#[derive(Clone)]
pub struct Secret(Zeroizing<String>);

impl Secret {
    pub fn new(s: impl Into<String>) -> Secret {
        Secret(Zeroizing::new(s.into()))
    }
    /// The secret itself. Not for messages, logs, files, addresses or the window.
    pub fn show(&self) -> &str {
        &self.0
    }
}
impl std::fmt::Debug for Secret {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("(secret)")
    }
}

/// What people call the place where the secrets are.
pub const PLACE: &str = if cfg!(windows) { "Windows Credential Manager" } else { "Mac's Keychain" };
/// Windows takes no more, and what works on one system should work on the other.
const LONGEST: usize = 2560;

/// Keeps a secret, instead of an older one for the same service and address.
pub fn set(service: &str, address: &str, secret: &Secret) -> Result<()> {
    named(service, address)?;
    if secret.show().is_empty() {
        bail!("There is nothing to keep.");
    }
    if secret.show().len() > LONGEST {
        bail!("This is too long to be kept.");
    }
    store::set(service, address, secret)
}
pub fn get(service: &str, address: &str) -> Result<Option<Secret>> {
    named(service, address)?;
    store::get(service, address)
}
pub fn has(service: &str, address: &str) -> Result<bool> {
    Ok(list(service)?.iter().any(|a| a == address))
}
/// Removes a secret. It is no error if there is none.
pub fn remove(service: &str, address: &str) -> Result<()> {
    named(service, address)?;
    store::remove(service, address)
}
/// The addresses that a service has secrets for. This does not read the secrets.
pub fn list(service: &str) -> Result<Vec<String>> {
    let mut all = store::list(service)?;
    all.sort();
    Ok(all)
}

/// An empty name would stand for any.
fn named(service: &str, address: &str) -> Result<()> {
    if service.is_empty() || address.is_empty() {
        bail!("A secret needs a service and an address.");
    }
    Ok(())
}

/// For tests: the real store belongs to the person at this computer.
#[cfg(any(test, feature = "devserver"))]
mod store {
    use super::Secret;
    use anyhow::Result;
    use std::collections::BTreeMap;
    use std::sync::{Mutex, MutexGuard};

    type All = BTreeMap<(String, String), Secret>;
    static ALL: Mutex<All> = Mutex::new(BTreeMap::new());

    fn all() -> MutexGuard<'static, All> {
        ALL.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn set(service: &str, address: &str, secret: &Secret) -> Result<()> {
        all().insert((service.into(), address.into()), Secret::new(secret.show()));
        Ok(())
    }
    pub fn get(service: &str, address: &str) -> Result<Option<Secret>> {
        Ok(all().get(&(service.into(), address.into())).map(|s| Secret::new(s.show())))
    }
    pub fn remove(service: &str, address: &str) -> Result<()> {
        all().remove(&(service.into(), address.into()));
        Ok(())
    }
    pub fn list(service: &str) -> Result<Vec<String>> {
        Ok(all().keys().filter(|k| k.0 == service).map(|k| k.1.clone()).collect())
    }
}

#[cfg(not(any(test, feature = "devserver")))]
mod store {
    use super::{Secret, PLACE};
    use anyhow::{anyhow, Result};
    use keyring_core::{CredentialStore, Entry, Error};
    use std::collections::HashMap;
    use std::sync::Arc;
    use zeroize::Zeroizing;

    /// How a service is called in the lists that the system shows.
    fn full(service: &str) -> String {
        format!("Quillfold {service}")
    }
    /// What went wrong, in plain words. Some errors of the store carry the secret, so none is passed on.
    fn plain(e: Error) -> anyhow::Error {
        match e {
            Error::NoStorageAccess(_) => anyhow!("The {PLACE} is locked, or did not let Quillfold in."),
            Error::TooLong(..) => anyhow!("This is too long for the {PLACE}."),
            Error::BadEncoding(_) | Error::BadDataFormat(..) => anyhow!("What the {PLACE} has kept is damaged. Remove it and enter it again."),
            _ => anyhow!("The {PLACE} could not be used."),
        }
    }

    #[cfg(target_os = "macos")]
    fn open() -> Result<Arc<CredentialStore>, Error> {
        Ok(apple_native_keyring_store::keychain::Store::new()?)
    }
    #[cfg(windows)]
    fn open() -> Result<Arc<CredentialStore>, Error> {
        Ok(windows_native_keyring_store::Store::new()?)
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    fn open() -> Result<Arc<CredentialStore>, Error> {
        Err(Error::NoDefaultStore)
    }
    fn entry(service: &str, address: &str) -> Result<Entry> {
        Entry::new_in_store(&open().map_err(plain)?, &full(service), address).map_err(plain)
    }

    pub fn set(service: &str, address: &str, secret: &Secret) -> Result<()> {
        entry(service, address)?.set_secret(secret.show().as_bytes()).map_err(plain)
    }
    pub fn get(service: &str, address: &str) -> Result<Option<Secret>> {
        let bytes = match entry(service, address)?.get_secret() {
            Ok(b) => Zeroizing::new(b),
            Err(Error::NoEntry) => return Ok(None),
            Err(e) => return Err(plain(e)),
        };
        std::str::from_utf8(&bytes).map(|s| Some(Secret::new(s))).map_err(|_| plain(Error::BadEncoding(vec![])))
    }
    pub fn remove(service: &str, address: &str) -> Result<()> {
        match entry(service, address)?.delete_credential() {
            Ok(()) | Err(Error::NoEntry) => Ok(()),
            Err(e) => Err(plain(e)),
        }
    }
    pub fn list(service: &str) -> Result<Vec<String>> {
        let service = full(service);
        // Windows finds all that is kept, and the names say which are ours.
        let which = if cfg!(target_os = "macos") { HashMap::from([("service", service.as_str())]) } else { HashMap::new() };
        let found = open().and_then(|s| s.search(&which)).map_err(plain)?;
        Ok(found.iter().filter_map(Entry::get_specifiers).filter(|s| s.0 == service).map(|s| s.1).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kept(service: &str, address: &str) -> Option<String> {
        get(service, address).unwrap().map(|s| s.show().to_owned())
    }

    #[test]
    fn a_secret_is_kept_replaced_and_removed() {
        let (s, a) = ("keep", "https://a.example");
        assert!(!has(s, a).unwrap());
        assert_eq!(kept(s, a), None);
        set(s, a, &Secret::new("first")).unwrap();
        assert!(has(s, a).unwrap());
        assert_eq!(kept(s, a).as_deref(), Some("first"));
        set(s, a, &Secret::new("second")).unwrap();
        assert_eq!(kept(s, a).as_deref(), Some("second"));
        assert_eq!(list(s).unwrap(), [a]);
        remove(s, a).unwrap();
        assert!(!has(s, a).unwrap());
        assert_eq!(kept(s, a), None);
        remove(s, a).unwrap();
    }

    #[test]
    fn a_secret_belongs_to_its_service_and_address() {
        set("one", "https://b.example", &Secret::new("b")).unwrap();
        set("one", "https://a.example", &Secret::new("a")).unwrap();
        set("two", "https://a.example", &Secret::new("other")).unwrap();
        for other in ["http://a.example", "https://a.example/", "https://a.example:8443", "https://a.example.com", "HTTPS://A.EXAMPLE"] {
            assert!(!has("one", other).unwrap() && kept("one", other).is_none(), "{other}");
        }
        assert_eq!(list("one").unwrap(), ["https://a.example", "https://b.example"]);
        remove("one", "https://a.example").unwrap();
        assert_eq!(list("one").unwrap(), ["https://b.example"]);
        assert_eq!(kept("two", "https://a.example").as_deref(), Some("other"));
    }

    #[test]
    fn nothing_says_the_secret() {
        let s = Secret::new("sk-very-secret");
        assert_eq!(format!("{s:?} {:?}", Some(&s)), "(secret) Some((secret))");
        let long = Secret::new("sk-very-secret".repeat(500));
        for (service, address, s) in [("x", "a", &long), ("", "a", &s), ("x", "", &s), ("x", "a", &Secret::new(""))] {
            let e = format!("{:?}", set(service, address, s).unwrap_err());
            assert!(!e.contains("secret-") && !e.contains("sk-"), "{e}");
        }
        assert!(list("x").unwrap().is_empty());
    }
}

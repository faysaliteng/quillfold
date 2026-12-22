//! Where secrets lie: only in the key store of the system. Everything the cloud part has to remember is one entry there.
use std::fmt;
use zeroize::Zeroizing;

/// A token or a key. It cannot be printed by accident.
#[derive(Clone, Default)]
pub struct Secret(Zeroizing<String>);
impl Secret {
    pub fn new(s: impl Into<String>) -> Secret {
        Secret(Zeroizing::new(s.into()))
    }
    pub fn open(&self) -> &str {
        &self.0
    }
}
impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str("Secret")
    }
}

pub type Bytes = Zeroizing<Vec<u8>>;

/// The place for the one entry. The errors are sentences for the window.
pub trait Keys: Send + Sync {
    fn read(&self) -> Result<Option<Bytes>, String>;
    fn write(&self, data: &[u8]) -> Result<(), String>;
    fn clear(&self) -> Result<(), String>;
    /// Whether the entry is still there after the app was closed.
    fn lasting(&self) -> bool {
        true
    }
}

/// Keeps the entry in memory only: for tests, and for systems without a key store that can be used here.
#[derive(Default)]
pub struct Memory(std::sync::Mutex<Option<Bytes>>);
impl Keys for Memory {
    fn read(&self) -> Result<Option<Bytes>, String> {
        Ok(self.0.lock().unwrap().clone())
    }
    fn write(&self, data: &[u8]) -> Result<(), String> {
        *self.0.lock().unwrap() = Some(Zeroizing::new(data.to_vec()));
        Ok(())
    }
    fn clear(&self) -> Result<(), String> {
        *self.0.lock().unwrap() = None;
        Ok(())
    }
    fn lasting(&self) -> bool {
        false
    }
}

/// The key store of this computer. The test server never touches it.
pub fn of_this_computer() -> Box<dyn Keys> {
    #[cfg(all(target_os = "macos", not(any(test, feature = "devserver"))))]
    return Box::new(mac::Keychain);
    #[cfg(all(windows, not(any(test, feature = "devserver"))))]
    return Box::new(win::Vault);
    #[cfg(any(test, feature = "devserver", not(any(windows, target_os = "macos"))))]
    return Box::new(Memory::default());
}

#[cfg(all(target_os = "macos", not(any(test, feature = "devserver"))))]
mod mac {
    use super::*;
    use security_framework::passwords::{delete_generic_password, get_generic_password, set_generic_password};

    const PLACE: (&str, &str) = ("io.github.faysaliteng.quillfold", "Cloud connections");
    /// errSecItemNotFound
    const NONE: i32 = -25300;

    pub struct Keychain;
    impl Keys for Keychain {
        fn read(&self) -> Result<Option<Bytes>, String> {
            match get_generic_password(PLACE.0, PLACE.1) {
                Ok(b) => Ok(Some(Zeroizing::new(b))),
                Err(e) if e.code() == NONE => Ok(None),
                Err(_) => Err("The Mac’s keychain did not let Quillfold read its entry. The connections are kept there. Allow it, then try again.".into()),
            }
        }
        fn write(&self, data: &[u8]) -> Result<(), String> {
            set_generic_password(PLACE.0, PLACE.1, data).map_err(|_| "The Mac’s keychain did not take the connection.".into())
        }
        fn clear(&self) -> Result<(), String> {
            match delete_generic_password(PLACE.0, PLACE.1) {
                Err(e) if e.code() != NONE => Err("The Mac’s keychain did not remove the connection.".into()),
                _ => Ok(()),
            }
        }
    }
}

/// Windows keeps at most 2560 bytes in one entry, so that longer ones are cut into parts. The first entry names the parts.
#[cfg(any(test, windows))]
mod parts {
    use super::*;
    const MOST: usize = 2400;

    /// A store of small entries.
    pub trait Small {
        fn get(&self, name: &str) -> Result<Option<Bytes>, String>;
        fn put(&self, name: &str, data: &[u8]) -> Result<(), String>;
        fn drop(&self, name: &str) -> Result<(), String>;
    }
    const FIRST: &str = "Quillfold cloud connections";
    fn name(set: u32, i: usize) -> String {
        format!("{FIRST} {set}.{i}")
    }
    fn head(s: &impl Small) -> Result<Option<(u32, usize)>, String> {
        let Some(b) = s.get(FIRST)? else { return Ok(None) };
        Ok(std::str::from_utf8(&b).ok().and_then(|t| t.split_once('.')).and_then(|(a, b)| Some((a.parse().ok()?, b.parse().ok()?))))
    }
    pub fn read(s: &impl Small) -> Result<Option<Bytes>, String> {
        let Some((set, n)) = head(s)? else { return Ok(None) };
        let mut all = Bytes::default();
        for i in 0..n {
            match s.get(&name(set, i))? {
                Some(b) => all.extend_from_slice(&b),
                None => return Ok(None),
            }
        }
        Ok(Some(all))
    }
    /// The new parts are written before the first entry points to them, so that a break in between loses nothing.
    pub fn write(s: &impl Small, data: &[u8]) -> Result<(), String> {
        let old = head(s)?;
        let set = old.map_or(0, |o| o.0.wrapping_add(1));
        let parts = data.chunks(MOST).collect::<Vec<_>>();
        for (i, p) in parts.iter().enumerate() {
            s.put(&name(set, i), p)?;
        }
        s.put(FIRST, format!("{set}.{}", parts.len()).as_bytes())?;
        remove(s, old)
    }
    pub fn clear(s: &impl Small) -> Result<(), String> {
        let old = head(s)?;
        s.drop(FIRST)?;
        remove(s, old)
    }
    fn remove(s: &impl Small, old: Option<(u32, usize)>) -> Result<(), String> {
        let Some((set, n)) = old else { return Ok(()) };
        (0..n).try_for_each(|i| s.drop(&name(set, i)))
    }
}

#[cfg(all(windows, not(any(test, feature = "devserver"))))]
mod win {
    use super::*;
    use windows::core::{HSTRING, PWSTR};
    use windows::Win32::Foundation::ERROR_NOT_FOUND;
    use windows::Win32::Security::Credentials::{CredDeleteW, CredFree, CredReadW, CredWriteW, CREDENTIALW, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC};

    pub struct Vault;
    impl parts::Small for Vault {
        fn get(&self, name: &str) -> Result<Option<Bytes>, String> {
            let mut found = std::ptr::null_mut::<CREDENTIALW>();
            match unsafe { CredReadW(&HSTRING::from(name), CRED_TYPE_GENERIC, None, &mut found) } {
                Ok(()) => unsafe {
                    let c = &*found;
                    let data = match c.CredentialBlobSize {
                        0 => Bytes::default(),
                        n => Zeroizing::new(std::slice::from_raw_parts(c.CredentialBlob, n as usize).to_vec()),
                    };
                    CredFree(found as _);
                    Ok(Some(data))
                },
                Err(e) if e.code() == ERROR_NOT_FOUND.to_hresult() => Ok(None),
                Err(_) => Err("The credential store of Windows did not answer. The connections are kept there.".into()),
            }
        }
        fn put(&self, name: &str, data: &[u8]) -> Result<(), String> {
            let (mut name, mut data) = (HSTRING::from(name).to_vec(), Zeroizing::new(data.to_vec()));
            name.push(0);
            let c = CREDENTIALW {
                Type: CRED_TYPE_GENERIC,
                TargetName: PWSTR(name.as_mut_ptr()),
                CredentialBlobSize: data.len() as u32,
                CredentialBlob: data.as_mut_ptr(),
                Persist: CRED_PERSIST_LOCAL_MACHINE,
                ..Default::default()
            };
            unsafe { CredWriteW(&c, 0) }.map_err(|_| "The credential store of Windows did not take the connection.".into())
        }
        fn drop(&self, name: &str) -> Result<(), String> {
            match unsafe { CredDeleteW(&HSTRING::from(name), CRED_TYPE_GENERIC, None) } {
                Err(e) if e.code() != ERROR_NOT_FOUND.to_hresult() => Err("The credential store of Windows did not remove the connection.".into()),
                _ => Ok(()),
            }
        }
    }
    impl Keys for Vault {
        fn read(&self) -> Result<Option<Bytes>, String> {
            parts::read(self)
        }
        fn write(&self, data: &[u8]) -> Result<(), String> {
            parts::write(self, data)
        }
        fn clear(&self) -> Result<(), String> {
            parts::clear(self)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};
    use std::collections::BTreeMap;

    #[derive(Default)]
    struct Drawer(RefCell<BTreeMap<String, Vec<u8>>>, Cell<usize>);
    impl parts::Small for Drawer {
        fn get(&self, name: &str) -> Result<Option<Bytes>, String> {
            Ok(self.0.borrow().get(name).cloned().map(Zeroizing::new))
        }
        fn put(&self, name: &str, data: &[u8]) -> Result<(), String> {
            assert!(data.len() <= 2560);
            if self.1.get() == 1 {
                return Err("full".into());
            }
            self.1.set(self.1.get().saturating_sub(1));
            self.0.borrow_mut().insert(name.into(), data.into());
            Ok(())
        }
        fn drop(&self, name: &str) -> Result<(), String> {
            self.0.borrow_mut().remove(name);
            Ok(())
        }
    }
    #[test]
    fn long_entries_are_cut_and_put_together_again() {
        let d = Drawer::default();
        assert!(parts::read(&d).unwrap().is_none());
        let long = (0..9000u32).map(|i| i as u8).collect::<Vec<_>>();
        parts::write(&d, &long).unwrap();
        assert_eq!(*parts::read(&d).unwrap().unwrap(), long);
        // A break while a new one is written leaves the old one.
        d.1.set(3);
        assert!(parts::write(&d, &[7; 6000]).is_err());
        d.1.set(0);
        assert_eq!(*parts::read(&d).unwrap().unwrap(), long);
        parts::write(&d, b"short").unwrap();
        assert_eq!(*parts::read(&d).unwrap().unwrap(), b"short");
        parts::clear(&d).unwrap();
        assert!(parts::read(&d).unwrap().is_none());
        // What a broken attempt left behind is written over by the next one, never read.
        assert!(d.0.borrow().keys().all(|k| k.contains(' ')));
    }
    #[test]
    fn a_secret_is_not_printed() {
        assert_eq!(format!("{:?}", Secret::new("hunter2")), "Secret");
    }
}

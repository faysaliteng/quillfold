//! Password protection. An open document is worked on without it, and gets it back whenever it is written to disk.
use crate::*;
use lopdf::encryption::crypt_filters::{Aes256CryptFilter, CryptFilter};
use lopdf::{Document, EncryptionState, EncryptionVersion, Object, Permissions};
use std::sync::Arc;

/// Bits of the permissions that an author can give to readers.
pub(crate) const MODIFY: u32 = 1 << 3;
pub(crate) const COPY: u32 = 1 << 4;
pub(crate) const COMMENT: u32 = 1 << 5;
pub(crate) const FILL: u32 = 1 << 8;
pub(crate) const ASSEMBLE: u32 = 1 << 10;

pub(crate) struct Lock {
    state: EncryptionState,
    /// Older kinds of protection only work together with the file's identifier.
    id: Option<Object>,
    password: String,
}

impl Lock {
    /// Reads the protection of a file, which `password` opens.
    pub(crate) fn of(pdf: &[u8], password: &str) -> Result<Lock> {
        let d = Document::load_mem_with_options(pdf, lopdf::LoadOptions::with_password(password)).context("This PDF uses a kind of protection that is not supported.")?;
        let state = d.encryption_state.clone().context("This PDF uses a kind of protection that is not supported.")?;
        Ok(Lock { state, id: d.trailer.get(b"ID").ok().cloned(), password: password.into() })
    }
    fn new(password: &str) -> Result<Lock> {
        let mut key = [0u8; 32];
        getrandom::fill(&mut key).map_err(|e| anyhow!("No random numbers: {e}"))?;
        let filter: Arc<dyn CryptFilter> = Arc::new(Aes256CryptFilter);
        let state = EncryptionState::try_from(EncryptionVersion::V5 {
            encrypt_metadata: true,
            crypt_filters: [(b"StdCF".to_vec(), filter)].into(),
            file_encryption_key: &key,
            stream_filter: b"StdCF".to_vec(),
            string_filter: b"StdCF".to_vec(),
            owner_password: password,
            user_password: password,
            permissions: Permissions::all(),
        })
        .context("This password cannot be used.")?;
        Ok(Lock { state, id: None, password: password.into() })
    }
    pub(crate) fn password(&self) -> &str {
        &self.password
    }
    pub(crate) fn close(&self, pdf: &[u8]) -> Result<Vec<u8>> {
        let mut d = Document::load_mem(pdf).context("The protected copy could not be made.")?;
        if let Some(id) = &self.id {
            d.trailer.set("ID", id.clone());
        }
        // Objects inside object streams have to be written on their own to be protected.
        d.encrypt(&self.state).context("The protected copy could not be made.")?;
        let mut out = vec![];
        d.save_to(&mut out)?;
        Ok(out)
    }
}

impl Doc {
    /// Sets the password that is needed to open the saved file, or removes it.
    pub fn set_password(&mut self, password: Option<&str>) -> Result<()> {
        let lock = match password {
            Some("") => bail!("The password is empty."),
            Some(p) => Some(Rc::new(Lock::new(p)?)),
            None => None,
        };
        self.change(if lock.is_some() { "Set password" } else { "Remove password" }, MODIFY, |d| {
            d.lock = lock;
            Ok(())
        })
    }
}

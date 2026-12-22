//! Password protection. An open document is worked on without it, and gets it back whenever it is written to disk.
use crate::*;
use lopdf::encryption::crypt_filters::{Aes256CryptFilter, CryptFilter};
use lopdf::{Document, EncryptionState, EncryptionVersion, Object, Permissions};
use std::sync::Arc;

/// Bits of the permissions that an author can give to readers.
pub(crate) const PRINT: u32 = 1 << 2;
pub(crate) const MODIFY: u32 = 1 << 3;
pub(crate) const COPY: u32 = 1 << 4;
pub(crate) const COMMENT: u32 = 1 << 5;
pub(crate) const FILL: u32 = 1 << 8;
const ACCESS: u32 = 1 << 9;
pub(crate) const ASSEMBLE: u32 = 1 << 10;
pub(crate) const PRINT_WELL: u32 = 1 << 11;

/// What readers may do who do not know the owner's password.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(default)]
pub struct Rights {
    pub print: bool,
    /// In full quality, not only as a coarse picture.
    pub print_well: bool,
    pub change: bool,
    pub comment: bool,
    pub fill: bool,
    /// Turn, add and remove pages.
    pub assemble: bool,
    pub copy: bool,
    /// Let screen readers read the text.
    pub access: bool,
}
impl Rights {
    fn list(&mut self) -> [(&mut bool, u32); 8] {
        [(&mut self.print, PRINT), (&mut self.print_well, PRINT_WELL), (&mut self.change, MODIFY), (&mut self.comment, COMMENT), (&mut self.fill, FILL), (&mut self.assemble, ASSEMBLE), (&mut self.copy, COPY), (&mut self.access, ACCESS)]
    }
    fn of(bits: u32) -> Rights {
        let mut r = Rights::default();
        r.list().into_iter().for_each(|(on, bit)| *on = bits & bit != 0);
        r
    }
    fn bits(mut self) -> u32 {
        // Older programs look only at the wider of two related bits.
        self.print |= self.print_well;
        self.access |= self.copy;
        self.fill |= self.comment;
        self.assemble |= self.change;
        self.list().into_iter().filter(|(on, _)| **on).fold(0, |b, (_, bit)| b | bit)
    }
}

/// The protection of a file as it is now.
#[derive(Serialize, Debug, Clone)]
pub struct Protection {
    /// The method, or nothing if the file is not protected.
    pub method: String,
    /// A password is needed to open it.
    pub password: bool,
    /// Only chosen people can open it, with their digital IDs.
    pub people: bool,
    pub rights: Rights,
    /// Whoever has it open now may do everything.
    pub owner: bool,
}

#[derive(Clone)]
pub(crate) struct Lock {
    state: EncryptionState,
    /// Older kinds of protection only work together with the file's identifier.
    id: Option<Object>,
    /// Opens the file again with the rights that this session has.
    password: String,
    /// The file does not open without a password.
    asks: bool,
    /// Stands in the file in place of the password, if only chosen people can open it.
    people: Option<lopdf::Dictionary>,
}

impl Lock {
    /// Reads the protection of a file, which `password` opens.
    pub(crate) fn of(pdf: &[u8], password: &str, asks: bool) -> Result<Lock> {
        let d = Document::load_mem_with_options(pdf, lopdf::LoadOptions::with_password(password)).context("This PDF uses a kind of protection that is not supported.")?;
        let state = d.encryption_state.clone().context("This PDF uses a kind of protection that is not supported.")?;
        Ok(Lock { state, id: d.trailer.get(b"ID").ok().cloned(), password: password.into(), asks, people: None })
    }
    /// `open` may be empty: then everybody can open the file, and the limits apply.
    fn new(open: &str, owner: &str, rights: Permissions) -> Result<Lock> {
        let mut key = [0u8; 32];
        getrandom::fill(&mut key).map_err(|e| anyhow!("No random numbers: {e}"))?;
        Lock::with_key(open, owner, rights, &key)
    }
    fn with_key(open: &str, owner: &str, rights: Permissions, key: &[u8]) -> Result<Lock> {
        for word in [open, owner] {
            let tidy = stringprep::saslprep(word).ok().context("This password has a character that cannot be used, such as a control character. Choose another one.")?;
            // Readers look only at the first 127 bytes, so a longer one would lock everybody out.
            if tidy.len() > 127 {
                bail!("This password is too long. It can have at most 127 letters, or about 40 to 60 in scripts such as Greek, Arabic or Bengali.");
            }
            if tidy.is_empty() && !word.is_empty() {
                bail!("This password has only invisible characters. Choose another one.");
            }
        }
        let filter: Arc<dyn CryptFilter> = Arc::new(Aes256CryptFilter);
        let state = EncryptionState::try_from(EncryptionVersion::V5 {
            encrypt_metadata: true,
            crypt_filters: [(b"StdCF".to_vec(), filter)].into(),
            file_encryption_key: key,
            stream_filter: b"StdCF".to_vec(),
            string_filter: b"StdCF".to_vec(),
            owner_password: owner,
            user_password: open,
            permissions: rights,
        })
        .context("This password cannot be used.")?;
        Ok(Lock { state, id: None, password: owner.into(), asks: !open.is_empty(), people: None })
    }
    /// The password is only a random one that never leaves this program.
    pub(crate) fn for_people(key: people::FileKey, about: lopdf::Dictionary) -> Result<Lock> {
        let mut b = [0u8; 16];
        getrandom::fill(&mut b).map_err(|e| anyhow!("No random numbers: {e}"))?;
        let password: String = b.iter().map(|b| format!("{b:02x}")).collect();
        Ok(Lock { people: Some(about), asks: false, ..Lock::with_key(&password, &password, Permissions::all(), &*key)? })
    }
    pub(crate) fn password(&self) -> &str {
        &self.password
    }
    pub(crate) fn asks(&self) -> bool {
        self.asks
    }
    pub(crate) fn for_chosen(&self) -> bool {
        self.people.is_some()
    }
    /// The saved file in a form that opens with `password`.
    pub(crate) fn readable(&self, pdf: &[u8]) -> Result<Vec<u8>> {
        match self.people {
            Some(_) => people::with_password(pdf, Document::load_mem(pdf).context("This file is damaged.")?, self.state.encode()?),
            None => Ok(pdf.to_vec()),
        }
    }
    fn bits(&self) -> u32 {
        self.state.permissions().bits() as u32
    }
    fn method(&self) -> String {
        let s = &self.state;
        let filter = s.crypt_filters().get(s.default_stream_filter()).map(|f| f.method().to_vec()).unwrap_or_default();
        match (s.version(), &filter[..]) {
            (5, _) => "AES, 256 bits".into(),
            (_, b"AESV2") => "AES, 128 bits (older)".into(),
            _ => format!("RC4, {} bits (old and easy to break)", s.key_length().unwrap_or(40)),
        }
    }
    pub(crate) fn close(&self, pdf: &[u8]) -> Result<Vec<u8>> {
        let mut d = Document::load_mem(pdf).context("The protected copy could not be made.")?;
        if let Some(id) = &self.id {
            d.trailer.set("ID", id.clone());
        }
        // Objects inside object streams have to be written on their own to be protected.
        d.encrypt(&self.state).context("The protected copy could not be made.")?;
        if let Some(p) = &self.people {
            let at = d.trailer.get(b"Encrypt")?.as_reference()?;
            d.set_object(at, p.clone());
        }
        let mut out = vec![];
        d.save_to(&mut out)?;
        Ok(out)
    }
}

/// The error text when somebody without the owner's password wants to change the protection.
const NOT_OWNER: &str = "Only the owner's password allows changing the protection of this file. Open it with that password first.";

impl Doc {
    /// Whoever may do everything may also change the protection.
    fn owner(&self) -> bool {
        Rights::of(self.rights) == Rights::of(u32::MAX)
    }
    pub(crate) fn owns(&self) -> Result<()> {
        if !self.owner() {
            bail!(if self.rights & MODIFY == 0 { RESTRICTED } else { NOT_OWNER });
        }
        Ok(())
    }
    /// Sets the password that is needed to open the saved file, or removes it. Limits for readers stay if there is a password.
    pub fn set_password(&mut self, password: Option<&str>) -> Result<()> {
        self.owns()?;
        let limits = self.lock.as_ref().filter(|l| Rights::of(l.bits()) != Rights::of(u32::MAX));
        let lock = match (password, limits) {
            (Some(""), _) => bail!("The password is empty."),
            (Some(p), Some(l)) if l.password == p => bail!("This is the owner's password already. Choose another one for opening the file."),
            (Some(p), Some(l)) => Some(Rc::new(Lock::new(p, &l.password, l.state.permissions())?)),
            (Some(p), None) => Some(Rc::new(Lock::new(p, p, Permissions::all())?)),
            (None, _) => None,
        };
        self.change(if lock.is_some() { "Set password" } else { "Remove password" }, MODIFY, |d| {
            d.lock = lock;
            Ok(())
        })
    }
    pub fn protection(&self) -> Protection {
        let Some(l) = &self.lock else { return Protection { method: String::new(), password: false, people: false, rights: Rights::of(u32::MAX), owner: true } };
        Protection { method: l.method(), password: l.asks, people: l.for_chosen(), rights: Rights::of(if l.for_chosen() { self.rights } else { l.bits() }), owner: self.owner() }
    }
    /// Limits what readers may do who do not know the owner's password. With `open`, they also need that one to open the file.
    pub fn protect(&mut self, open: Option<&str>, owner: &str, rights: Rights) -> Result<()> {
        self.owns()?;
        let open = open.unwrap_or_default();
        if owner.is_empty() {
            bail!("Type an owner's password. Without it, anybody could lift the limits.");
        }
        if owner == open {
            bail!("The two passwords have to be different. Otherwise everybody who can open the file is its owner.");
        }
        let lock = Rc::new(Lock::new(open, owner, Permissions::from_bits_truncate(rights.bits() as _))?);
        self.change("Set permissions", MODIFY, |d| {
            d.lock = Some(lock);
            Ok(())
        })
    }
}

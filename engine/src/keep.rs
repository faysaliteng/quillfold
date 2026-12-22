//! A copy of the unsaved document, for after a crash. Taking it is quick; what takes time can be done on another thread.
use crate::{redact, sign, Doc};
use anyhow::Result;
use std::path::PathBuf;

/// The document at one moment. It holds everything that is needed to write it, so it can be sent to another thread.
pub struct Copy {
    now: Vec<u8>,
    /// The signed file that stays in front, while its signatures are still valid.
    disk: Option<Vec<u8>>,
    lock: Option<crate::lock::Lock>,
    scrub: bool,
    /// The person has taken the protection off, but the file on the disk still has it.
    pub freed: bool,
}

impl Copy {
    /// The file to keep. What is protected on the disk is protected here too, with the same password.
    pub fn file(self) -> Result<Vec<u8>> {
        if let Some(disk) = &self.disk {
            let word = self.lock.as_ref().map(|l| l.password()).unwrap_or_default();
            if let Some(b) = sign::behind(disk, &self.now, word)? {
                return Ok(b);
            }
        }
        let b = if self.scrub { redact::scrub(&self.now)? } else { self.now };
        match &self.lock {
            Some(l) => l.close(&b),
            None => Ok(b),
        }
    }
}

impl Doc {
    pub fn copy(&mut self) -> Result<Copy> {
        let disk = self.disk.as_ref().filter(|_| !self.rewrite && !self.scrub).map(|d| d.to_vec());
        let lock = self.lock.as_ref().or(self.disk_lock.as_ref()).map(|l| (**l).clone());
        Ok(Copy { now: self.bytes()?.to_vec(), disk, lock, scrub: self.scrub, freed: self.lock.is_none() && self.disk_lock.is_some() })
    }
    /// Takes a kept copy up again, as unsaved work on the file at `path`, or on none.
    pub fn taken_up(mut self, path: Option<PathBuf>, name: &str, freed: bool) -> Doc {
        self = self.as_new(name, true);
        self.path = path;
        if freed {
            self.lock = None;
        }
        self
    }
}

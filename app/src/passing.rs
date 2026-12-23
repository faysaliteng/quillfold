//! Folders for documents that are handed to another program: a copy to print, a file for a message, a page of the web.
//!
//! They hold people's documents, so they are gone when the app quits. If it could not tidy up, the next start does: every
//! folder has a file `alive` that is locked for as long as its run lives. The system lets go of the lock however the run ends.
use anyhow::{Context, Result};
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

pub static PRINT: Passing = Passing::new("print");
pub static MAIL: Passing = Passing::new("mail");
pub static WEB: Passing = Passing::new("web");
const ALIVE: &str = "alive";

pub struct Passing {
    kind: &'static str,
    here: Mutex<Option<(PathBuf, File)>>,
}
impl Passing {
    const fn new(kind: &'static str) -> Self {
        Passing { kind, here: Mutex::new(None) }
    }
    /// The folder of this run. It is made when it is needed for the first time, and nobody else can read it.
    pub fn dir(&self) -> Result<PathBuf> {
        let mut here = self.here.lock().unwrap();
        if let Some((d, _)) = here.as_ref().filter(|h| h.0.is_dir()) {
            return Ok(d.clone());
        }
        let made = make(&std::env::temp_dir(), self.kind).context("The file could not be written.")?;
        let d = made.0.clone();
        *here = Some(made);
        Ok(d)
    }
    /// A new empty folder in it.
    pub fn fresh(&self) -> Result<PathBuf> {
        let dir = self.dir()?;
        let own = (1..).map(|n| dir.join(n.to_string())).find(|p| !p.exists()).unwrap();
        fs::create_dir(&own).context("The file could not be written.")?;
        Ok(own)
    }
}
/// When the app quits.
pub fn clear() {
    for p in [&PRINT, &MAIL, &WEB] {
        if let Some((d, alive)) = p.here.lock().unwrap().take() {
            drop(alive);
            let _ = fs::remove_dir_all(d);
        }
    }
}
/// Removes what earlier runs have left behind, and nothing of a run that still goes on.
pub fn tidy() {
    tidy_in(&std::env::temp_dir());
}

fn make(temp: &Path, kind: &str) -> std::io::Result<(PathBuf, File)> {
    #[cfg(not(unix))]
    let b = fs::DirBuilder::new();
    // Nobody else on this computer may look into it.
    #[cfg(unix)]
    let b = {
        let mut b = fs::DirBuilder::new();
        std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
        b
    };
    let first = format!("quillfold-{kind}-{}", std::process::id());
    for n in 1..100 {
        let d = temp.join(if n == 1 { first.clone() } else { format!("{first}-{n}") });
        match b.create(&d) {
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            r => r?,
        }
        // Another run that tidies up at this moment may have been quicker. Then this folder is lost, and the next is tried.
        if let Some(alive) = File::create(d.join(ALIVE)).ok().filter(|f| f.try_lock().is_ok()) {
            return Ok((d, alive));
        }
    }
    Err(std::io::ErrorKind::AlreadyExists.into())
}
/// `quillfold-print-123` or `quillfold-print-123-2`.
fn ours(name: &str) -> bool {
    let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    let mut parts = name.split('-');
    parts.next() == Some("quillfold") && matches!(parts.next(), Some("print" | "mail" | "web")) && parts.next().is_some_and(number) && parts.next().is_none_or(number) && parts.next().is_none()
}
fn tidy_in(temp: &Path) {
    for e in fs::read_dir(temp).into_iter().flatten().flatten() {
        // A link is not a folder here, so nothing outside is ever touched.
        if !ours(&e.file_name().to_string_lossy()) || !e.file_type().is_ok_and(|t| t.is_dir()) {
            continue;
        }
        // Without the file it is not known whose folder this is.
        let Ok(alive) = File::options().write(true).open(e.path().join(ALIVE)) else { continue };
        if alive.try_lock().is_ok() {
            // The file that says whose folder it is goes last, so that a folder that is still in use can be tried again.
            for x in fs::read_dir(e.path()).into_iter().flatten().flatten().filter(|x| x.file_name() != ALIVE) {
                let _ = if x.file_type().is_ok_and(|t| t.is_dir()) { fs::remove_dir_all(x.path()) } else { fs::remove_file(x.path()) };
            }
            if fs::read_dir(e.path()).is_ok_and(|r| r.count() == 1) {
                drop(alive);
                let _ = fs::remove_dir_all(e.path());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_is_left_behind_goes() {
        let t = std::env::temp_dir().join(format!("quillfold-test-passing-{}", std::process::id()));
        fs::create_dir_all(&t).unwrap();
        let (now, lock) = make(&t, "print").unwrap();
        let (left, gone) = make(&t, "print").unwrap();
        assert_ne!(now, left);
        for d in [&now, &left] {
            fs::create_dir(d.join("1")).unwrap();
            fs::write(d.join("1/letter.pdf"), "words").unwrap();
        }
        // As the system does when the program is gone.
        drop(gone);
        // Things with other names, without the file, or that only look like a folder.
        let others = ["quillfold-print-12x", "quillfold-pictures-12", "quillfold-print-", "print-12", "quillfold-mail-77"];
        for o in others {
            fs::create_dir(t.join(o)).unwrap();
            if o != "quillfold-mail-77" {
                fs::write(t.join(o).join(ALIVE), "").unwrap();
            }
        }
        fs::write(t.join("quillfold-web-5"), "a file").unwrap();
        #[cfg(unix)]
        {
            fs::create_dir(t.join("mine")).unwrap();
            fs::write(t.join("mine").join(ALIVE), "").unwrap();
            std::os::unix::fs::symlink(t.join("mine"), t.join("quillfold-web-6")).unwrap();
        }
        tidy_in(&t);
        assert!(!left.exists() && now.join("1/letter.pdf").exists());
        assert!(others.iter().all(|o| t.join(o).exists()) && t.join("quillfold-web-5").exists());
        #[cfg(unix)]
        assert!(t.join("mine").join(ALIVE).exists());
        // The run that went on ends as well.
        drop(lock);
        tidy_in(&t);
        assert!(!now.exists());
        fs::remove_dir_all(&t).unwrap();
    }
}

//! Copies of unsaved work beside the app's own data, for after a crash or a power cut.
//!
//! Every run has a folder of its own, and holds the file `alive` in it locked. The system lets go of the lock however the
//! run ends, so whatever lies in a folder that can be locked was left behind by a run that is over.
use anyhow::{bail, Context, Result};
use engine::{Copy, Doc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

/// The folder for the app's own data on this computer. Set once, at the start.
pub static DATA: OnceLock<PathBuf> = OnceLock::new();

/// What is known about a copy, besides its pages.
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct About {
    pub name: String,
    /// The file that the work belongs to, if it was ever saved.
    pub path: Option<PathBuf>,
    /// Size and time of that file when the copy was made. If they differ now, somebody else has changed it.
    stamp: Option<(u64, u64)>,
    /// Milliseconds since 1970.
    pub when: u64,
    freed: bool,
    /// The person knows the password of the author, so without it the work could not go on.
    owned: bool,
}
/// A copy that an earlier run has left behind.
#[derive(Serialize, Debug)]
pub struct Left {
    kept: String,
    name: String,
    path: Option<PathBuf>,
    when: u64,
}

fn ms(t: SystemTime) -> u64 {
    t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}
pub(crate) fn stamp(path: &Path) -> Option<(u64, u64)> {
    let m = fs::metadata(path).ok()?;
    Some((m.len(), m.modified().map_or(0, ms)))
}
/// Makes a folder that other users of the computer cannot look into.
pub(crate) fn private_folder(at: &Path) -> std::io::Result<()> {
    let mut b = fs::DirBuilder::new();
    b.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut b, 0o700);
    b.create(at)
}
/// Writes the whole file and waits until it is on the disk, so that a power cut leaves the old one or the new one.
pub(crate) fn write(at: &Path, data: &[u8]) -> Result<PathBuf> {
    let new = at.with_extension("new");
    let mut f = File::create(&new)?;
    std::io::Write::write_all(&mut f, data)?;
    f.sync_all()?;
    Ok(new)
}
/// Puts a file that was written in its place, also for the case that the power goes right after.
pub(crate) fn place(new: &Path, at: &Path) -> std::io::Result<()> {
    fs::rename(new, at)?;
    #[cfg(unix)]
    File::open(at.parent().unwrap_or(at))?.sync_all()?;
    Ok(())
}

#[derive(Default)]
struct Shared {
    /// The newest copy that was asked for, by document. A copy that is finished later than a newer one is dropped.
    wanted: HashMap<u32, u64>,
    /// Why the last copy could not be written.
    trouble: Option<String>,
}
struct Task {
    doc: u32,
    turn: u64,
    copy: Copy,
    about: About,
}

pub struct Shelf {
    /// The folder of all runs, and the one of this run.
    all: PathBuf,
    own: PathBuf,
    _alive: File,
    /// Folders of runs that are over. They stay locked, so that another window does not offer the same work.
    old: Vec<(String, PathBuf, File)>,
    shared: Arc<Mutex<Shared>>,
    writer: mpsc::Sender<Task>,
    turn: u64,
    /// The revision that was kept last, by document.
    kept: HashMap<u32, u64>,
}

impl Shelf {
    pub fn open(data: &Path) -> Result<Shelf> {
        let all = data.join("Unsaved");
        private_folder(&all)?;
        let own = all.join(format!("{}-{}", ms(SystemTime::now()), std::process::id()));
        private_folder(&own)?;
        let alive = File::create(own.join("alive"))?;
        alive.try_lock()?;
        let shared = Arc::new(Mutex::new(Shared::default()));
        let (writer, tasks) = mpsc::channel::<Task>();
        let (to, state) = (own.clone(), shared.clone());
        std::thread::spawn(move || tasks.into_iter().for_each(|t| finish(&to, &state, t)));
        Ok(Shelf { all, own, _alive: alive, old: vec![], shared, writer, turn: 0, kept: HashMap::new() })
    }

    /// Keeps a copy of a document with unsaved changes. The writing goes on behind the scenes.
    pub fn keep(&mut self, id: u32, d: &mut Doc) -> Result<bool> {
        if let Some(e) = self.shared.lock().unwrap().trouble.take() {
            self.kept.clear();
            bail!("Unsaved work cannot be kept for after a crash: {e}");
        }
        let info = d.info();
        if !info.dirty || self.kept.get(&id) == Some(&info.rev) {
            return Ok(false);
        }
        let copy = d.copy()?;
        let about = About { name: info.name, stamp: d.path.as_deref().and_then(stamp), path: d.path.clone(), when: ms(SystemTime::now()), freed: copy.freed, owned: !info.restricted };
        self.turn += 1;
        self.shared.lock().unwrap().wanted.insert(id, self.turn);
        self.kept.insert(id, info.rev);
        let _ = self.writer.send(Task { doc: id, turn: self.turn, copy, about });
        Ok(true)
    }
    /// Removes the copy of a document that was saved or given up. One that is still being written does not appear any more.
    pub fn drop(&mut self, id: u32) {
        if self.kept.remove(&id).is_none() {
            return;
        }
        let mut s = self.shared.lock().unwrap();
        s.wanted.remove(&id);
        for end in ["json", "pdf"] {
            let _ = fs::remove_file(self.own.join(format!("{id}.{end}")));
        }
    }

    /// What runs that are over have left behind, the newest first.
    pub fn left(&mut self) -> Result<Vec<Left>> {
        for e in fs::read_dir(&self.all)?.flatten() {
            let (name, at) = (e.file_name().to_string_lossy().into_owned(), e.path());
            if at == self.own || !at.is_dir() || self.old.iter().any(|o| o.0 == name) {
                continue;
            }
            // Another window may be starting right now, before it holds its lock.
            let young = name.split('-').next().and_then(|t| t.parse().ok()).is_none_or(|t: u64| t + 5000 > ms(SystemTime::now()));
            if young && copies(&at).is_empty() {
                continue;
            }
            let Ok(alive) = File::options().write(true).create(true).truncate(false).open(at.join("alive")) else { continue };
            if alive.try_lock().is_ok() {
                self.old.push((name, at, alive));
            }
        }
        let mut out = vec![];
        self.old.retain(|(name, at, _)| {
            let found: Vec<Left> = copies(at).into_iter().map(|(n, a)| Left { kept: format!("{name}/{n}"), name: a.name, path: a.path, when: a.when }).collect();
            if found.is_empty() {
                clear(at);
            }
            let some = !found.is_empty();
            out.extend(found);
            some
        });
        out.sort_by_key(|l| std::cmp::Reverse(l.when));
        Ok(out)
    }
    fn find(&self, kept: &str) -> Result<(PathBuf, About)> {
        const GONE: &str = "This unsaved work is no longer there.";
        let (run, n) = kept.split_once('/').context(GONE)?;
        let at = &self.old.iter().find(|o| o.0 == run).context(GONE)?.1;
        let (n, about) = copies(at).into_iter().find(|c| c.0 == n).context(GONE)?;
        Ok((at.join(n), about))
    }
    /// Opens what was left behind, with a function that knows the password.
    pub fn take_up(&mut self, kept: &str, id: u32, open: impl FnOnce(&Path) -> Result<Doc>) -> Result<Doc> {
        let (from, about) = self.find(kept)?;
        let mut d = open(&from.with_extension("pdf"))?;
        if about.owned && d.info().restricted {
            bail!(engine::NEED_PASSWORD);
        }
        // Work on a file that has changed since then must not be saved over it by accident.
        let same = about.path.as_deref().is_some_and(|p| about.stamp.is_some() && stamp(p) == about.stamp);
        let name = if same || about.path.is_none() { about.name.clone() } else { format!("{} (unsaved work).pdf", about.name.trim_end_matches(".pdf")) };
        let mut d = d.taken_up(about.path.clone().filter(|_| same), &name, about.freed);
        // From now on it is unsaved work of this run.
        let to = self.own.join(id.to_string());
        fs::rename(from.with_extension("pdf"), to.with_extension("pdf"))?;
        let about = About { path: d.path.clone(), name, ..about };
        place(&write(&to.with_extension("json"), &serde_json::to_vec(&about)?)?, &to.with_extension("json"))?;
        let _ = fs::remove_file(from.with_extension("json"));
        self.kept.insert(id, d.info().rev);
        Ok(d)
    }
    pub fn forget(&mut self, kept: &str) -> Result<()> {
        let (at, _) = self.find(kept)?;
        for end in ["json", "pdf"] {
            fs::remove_file(at.with_extension(end)).with_context(|| format!("Could not remove {}", at.display()))?;
        }
        Ok(())
    }
}

/// The copies in a folder that are complete: number, and what is known about them.
fn copies(at: &Path) -> Vec<(String, About)> {
    let all = fs::read_dir(at).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "json") && p.with_extension("pdf").is_file());
    all.filter_map(|p| Some((p.file_stem()?.to_string_lossy().into_owned(), serde_json::from_slice(&fs::read(&p).ok()?).ok()?))).collect()
}
/// Takes a folder of a run away, with what is in it. It only ever holds files of ours.
pub(crate) fn clear(at: &Path) {
    for e in fs::read_dir(at).into_iter().flatten().flatten() {
        let _ = fs::remove_file(e.path());
    }
    let _ = fs::remove_dir(at);
}

fn finish(own: &Path, shared: &Mutex<Shared>, t: Task) {
    let newest = |s: &Shared| s.wanted.get(&t.doc) == Some(&t.turn);
    if !newest(&shared.lock().unwrap()) {
        return;
    }
    let to = own.join(t.doc.to_string());
    let done = (|| -> Result<()> {
        let pdf = write(&to.with_extension("pdf"), &t.copy.file()?)?;
        let json = own.join(format!("{}-about.new", t.doc));
        fs::write(&json, serde_json::to_vec(&t.about)?)?;
        // Nothing may appear for a document that was saved or closed in the meantime.
        let s = shared.lock().unwrap();
        if newest(&s) {
            place(&pdf, &to.with_extension("pdf"))?;
            place(&json, &to.with_extension("json"))?;
        } else {
            let _ = (fs::remove_file(&pdf), fs::remove_file(&json));
        }
        Ok(())
    })();
    if let Err(e) = done {
        shared.lock().unwrap().trouble = Some(format!("{e:#}"));
    }
}

impl Drop for Shelf {
    /// A run that ends in order leaves nothing behind but what belongs to documents that are still unsaved.
    fn drop(&mut self) {
        if copies(&self.own).is_empty() {
            clear(&self.own);
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use engine::{Engine, Restyle};
    use std::time::{Duration, Instant};

    /// PDFium works for one thread at a time, so tests that use it wait for each other.
    pub static ALONE: Mutex<()> = Mutex::new(());

    pub fn empty_folder(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("quillfold-shelf-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }
    /// Waits for the writer.
    fn wait(s: &Shelf, n: usize) {
        let end = Instant::now() + Duration::from_secs(20);
        while copies(&s.own).len() != n {
            assert!(Instant::now() < end, "nothing was written: {:?}", s.shared.lock().unwrap().trouble);
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    /// As if the program had been killed: the lock is let go, and nothing is tidied up.
    fn kill(s: Shelf) {
        let Shelf { _alive, .. } = &s;
        _alive.unlock().unwrap();
        std::mem::forget(s);
    }

    #[test]
    fn unsaved_work_survives() {
        let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        let e = Engine::new(&crate::pdfium_path()).unwrap();
        let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests-pdf");
        let dir = empty_folder("work");
        let file = dir.join("report.pdf");
        fs::copy(samples.join("report.pdf"), &file).unwrap();
        let style = Restyle::default();
        let write_on = |d: &mut Doc, word: &str| d.add_text(0, 72.0, 760.0, None, word, &style).unwrap();
        let has = |d: &mut Doc, word: &str| d.text(0).unwrap().contains(word);

        let mut s = Shelf::open(&dir).unwrap();
        let mut d = e.open(&file, None).unwrap();
        assert!(!s.keep(1, &mut d).unwrap(), "nothing has changed yet");
        write_on(&mut d, "Zebra");
        assert!(s.keep(1, &mut d).unwrap() && !s.keep(1, &mut d).unwrap(), "once for each change");
        wait(&s, 1);
        // Another window that is open at the same time does not take the work of this one.
        assert!(Shelf::open(&dir).unwrap().left().unwrap().is_empty());
        kill(s);

        let mut s = Shelf::open(&dir).unwrap();
        let left = s.left().unwrap();
        assert!(left.len() == 1 && left[0].name == "report.pdf" && left[0].path.as_deref() == Some(&*file));
        let mut d = s.take_up(&left[0].kept, 7, |p| e.open(p, None)).unwrap();
        assert!(has(&mut d, "Zebra"), "{}", d.text(0).unwrap());
        assert!(d.dirty() && d.path.as_deref() == Some(&*file), "{} {:?} {:?}", d.dirty(), d.path, stamp(&file));
        assert!(s.left().unwrap().is_empty() && copies(&s.own).len() == 1, "it belongs to this run now");
        // Killed again before anything was changed, it is still there.
        kill(s);
        let mut s = Shelf::open(&dir).unwrap();
        let left = s.left().unwrap();
        // The file was changed by somebody else in the meantime.
        fs::copy(samples.join("quartz.pdf"), &file).unwrap();
        let mut d = s.take_up(&left[0].kept, 1, |p| e.open(p, None)).unwrap();
        assert!(d.path.is_none() && d.info().name == "report (unsaved work).pdf" && has(&mut d, "Zebra"));
        s.drop(1);
        assert!(copies(&s.own).is_empty());
        // Saved or given up while it is being written: nothing appears afterwards.
        write_on(&mut d, "Yak");
        s.keep(1, &mut d).unwrap();
        s.drop(1);
        std::thread::sleep(Duration::from_millis(400));
        assert!(copies(&s.own).is_empty());
        let own = s.own.clone();
        drop(s);
        assert!(!own.exists(), "a run that ends in order leaves nothing");

        // What is protected on the disk is protected here, also after the protection was taken off.
        for (freed, n) in [(false, "locked-aes256.pdf"), (true, "locked-aes256.pdf"), (true, "locked-rc4.pdf")] {
            let mut s = Shelf::open(&dir).unwrap();
            let mut d = e.open(&samples.join(n), Some("author")).unwrap();
            if freed {
                d.set_password(None).unwrap();
            } else {
                write_on(&mut d, "Zebra");
            }
            s.keep(1, &mut d).unwrap();
            wait(&s, 1);
            let own = s.own.join("1.pdf");
            let raw = fs::read(&own).unwrap();
            assert!(raw.windows(8).any(|w| w == b"/Encrypt"), "{n}");
            assert_eq!(e.open(&own, None).err().unwrap().to_string(), engine::NEED_PASSWORD);
            // Windows lets nobody read the file that is locked, and it is empty.
            assert_eq!(fs::metadata(s.own.join("alive")).unwrap().len(), 0);
            for f in fs::read_dir(&s.own).unwrap().flatten().filter(|f| f.file_name() != "alive") {
                let b = fs::read(f.path()).unwrap();
                assert!(!b.windows(6).any(|w| w == b"author"), "the password lies in {:?}", f.path());
            }
            kill(s);
            let mut s = Shelf::open(&dir).unwrap();
            let left = s.left().unwrap();
            let kept = &left[0].kept;
            assert_eq!(s.take_up(kept, 1, |p| e.open(p, None)).err().unwrap().to_string(), engine::NEED_PASSWORD);
            let mut d = s.take_up(kept, 1, |p| e.open(p, Some("author"))).unwrap();
            assert_eq!(d.info().password, !freed, "{n}");
            assert!(freed || has(&mut d, "Zebra"));
            s.drop(1);
        }

        // What only the author may change asks for the author's password again.
        let mut s = Shelf::open(&dir).unwrap();
        let mut d = e.open(&samples.join("restricted.pdf"), Some("author")).unwrap();
        write_on(&mut d, "Zebra");
        s.keep(1, &mut d).unwrap();
        wait(&s, 1);
        kill(s);
        let mut s = Shelf::open(&dir).unwrap();
        let kept = s.left().unwrap()[0].kept.clone();
        assert_eq!(s.take_up(&kept, 1, |p| e.open(p, None)).err().unwrap().to_string(), engine::NEED_PASSWORD);
        assert!(!s.take_up(&kept, 1, |p| e.open(p, Some("author"))).unwrap().info().restricted);
        s.drop(1);

        // Thrown away by the person.
        let mut s = Shelf::open(&dir).unwrap();
        let mut d = e.blank(200.0, 200.0).unwrap();
        write_on(&mut d, "Zebra");
        s.keep(1, &mut d).unwrap();
        wait(&s, 1);
        kill(s);
        let mut s = Shelf::open(&dir).unwrap();
        let left = s.left().unwrap();
        assert!(left[0].path.is_none());
        s.forget(&left[0].kept).unwrap();
        assert!(s.left().unwrap().is_empty());
        drop(s);
        fs::remove_dir_all(&dir).unwrap();
    }
}

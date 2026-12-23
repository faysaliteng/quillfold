//! The words of the PDFs in a folder, kept beside the app's own data so that the next search does not have to open the files.
//!
//! Made only when the person asks for it. Each file is known by its size and time: once they differ, its words count for
//! nothing until they are read again. A search asks the same code as in an open document, so it finds the same.
use crate::recovery::{clear, place, private_folder, stamp, write};
use anyhow::{Context, Result};
use engine::{Doc, Query, Words};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// Another version may read text in another way, so it starts anew.
const MADE_BY: &str = concat!(env!("CARGO_PKG_VERSION"), " 1");
/// As many pages at a time, and as many matches in one file, as a search without an index has.
const STEP: usize = 40;
const MOST: usize = 2000;

type Stamp = (u64, u64);

#[derive(Serialize, Deserialize, Clone)]
struct Known {
    stamp: Stamp,
    /// The name of the file with its words.
    n: u64,
    bytes: u64,
    /// Why it has no words: it is protected.
    why: Option<String>,
}
/// What is written for one PDF. It names the PDF, so that words can never be taken for those of another one.
#[derive(Serialize, Deserialize)]
struct Kept {
    path: PathBuf,
    stamp: Stamp,
    pages: Vec<Words>,
}
#[derive(Serialize, Deserialize)]
struct Table {
    made_by: String,
    folder: PathBuf,
    when: u64,
    next: u64,
    files: BTreeMap<PathBuf, Known>,
}
struct Index {
    at: PathBuf,
    table: Table,
    written: Instant,
    changed: bool,
}
/// A file whose words are being read, a few pages at a time.
struct Reading {
    folder: PathBuf,
    kept: Kept,
}

pub struct Indexes {
    all: PathBuf,
    list: Vec<Index>,
    reading: HashMap<u32, Reading>,
}

fn now() -> u64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

impl Index {
    fn save(&mut self) -> Result<()> {
        let to = self.at.join("list.json");
        place(&write(&to, &serde_json::to_vec(&self.table)?)?, &to)?;
        (self.written, self.changed) = (Instant::now(), false);
        Ok(())
    }
    /// The list is written now and then while files are read. What a crash loses is only read again.
    fn save_later(&mut self) -> Result<()> {
        self.changed = true;
        if self.written.elapsed() > Duration::from_secs(3) {
            self.save()?;
        }
        Ok(())
    }
    fn words_at(&self, n: u64) -> PathBuf {
        self.at.join(format!("{n}.words"))
    }
    fn known(&self, path: &Path) -> Option<&Known> {
        self.table.files.get(path).filter(|k| stamp(path) == Some(k.stamp))
    }
    fn put(&mut self, path: PathBuf, stamp: Stamp, words: Option<&Kept>, why: Option<String>) -> Result<()> {
        let n = self.table.files.get(&path).map_or(self.table.next, |k| k.n);
        self.table.next = self.table.next.max(n + 1);
        let to = self.words_at(n);
        let mut bytes = 0;
        match words {
            Some(w) => {
                let data = serde_json::to_vec(w)?;
                bytes = data.len() as u64;
                // No waiting for the disk: a file that a power cut has damaged is noticed and read again.
                let new = to.with_extension("new");
                fs::write(&new, data)?;
                fs::rename(new, to)?;
            }
            None => drop(fs::remove_file(to)),
        }
        self.table.files.insert(path, Known { stamp, n, bytes, why });
        self.table.when = now();
        self.save_later()
    }
    /// Forgets files that are no longer there.
    fn tidy(&mut self) -> Result<()> {
        let gone: Vec<PathBuf> = self.table.files.keys().filter(|p| matches!(p.try_exists(), Ok(false))).cloned().collect();
        for p in &gone {
            if let Some(k) = self.table.files.remove(p) {
                let _ = fs::remove_file(self.words_at(k.n));
            }
        }
        if !gone.is_empty() || self.changed {
            self.save()?;
        }
        Ok(())
    }
    fn about(&self) -> Value {
        let t = &self.table;
        let without: Vec<_> = t.files.iter().filter_map(|(p, k)| Some((p, k.why.as_ref()?))).collect();
        json!({ "folder": t.folder, "without": without, "files": t.files.values().filter(|k| k.why.is_none()).count(), "bytes": t.files.values().map(|k| k.bytes).sum::<u64>(), "when": t.when })
    }
    /// The matches in a file, or nothing if its words are not known as it is now.
    fn look(&self, path: &Path, q: &engine::Seeker) -> Option<Value> {
        let k = self.known(path)?;
        if let Some(why) = &k.why {
            return Some(json!({ "why": why }));
        }
        let kept: Kept = serde_json::from_slice(&fs::read(self.words_at(k.n)).ok()?).ok()?;
        if kept.path != path || kept.stamp != k.stamp {
            return None;
        }
        let mut hits = vec![];
        for (i, step) in kept.pages.chunks(STEP).enumerate() {
            hits.extend(step.iter().enumerate().flat_map(|(p, words)| q.look(i * STEP + p, words)));
            if hits.len() >= MOST {
                break;
            }
        }
        Some(json!({ "hits": hits.into_iter().filter(|h| h.1).map(|h| h.0).collect::<Vec<_>>() }))
    }
}

impl Indexes {
    pub fn open(data: &Path) -> Result<Indexes> {
        let all = data.join("Search");
        let mut list = vec![];
        for e in fs::read_dir(&all).into_iter().flatten().flatten() {
            let at = e.path();
            let Some(mut table) = fs::read(at.join("list.json")).ok().and_then(|b| serde_json::from_slice::<Table>(&b).ok()) else { continue };
            if table.made_by != MADE_BY {
                (table.made_by, table.files) = (MADE_BY.into(), BTreeMap::new());
            }
            list.push(Index { at, table, written: Instant::now(), changed: false });
        }
        list.sort_by(|a, b| a.table.folder.cmp(&b.table.folder));
        Ok(Indexes { all, list, reading: HashMap::new() })
    }
    fn of(&mut self, folder: &Path) -> Option<&mut Index> {
        self.list.iter_mut().find(|i| i.table.folder == folder)
    }

    /// What the search panel asks for, except what needs a document.
    pub fn run(&mut self, cmd: &str, folder: Option<PathBuf>, paths: Vec<PathBuf>, query: Option<Query>) -> Result<Value> {
        if cmd == "index_list" {
            return Ok(self.list.iter().map(Index::about).collect());
        }
        let folder = folder.context("bad argument: folder")?;
        match cmd {
            // Tidies up as well, because it is asked before each search.
            "index_state" => Ok(match self.of(&folder) {
                Some(i) => {
                    i.tidy()?;
                    i.about()
                }
                None => Value::Null,
            }),
            "index_make" => {
                if self.of(&folder).is_none() {
                    let at = (1..).map(|n| self.all.join(n.to_string())).find(|p| !p.exists()).context("no name is free")?;
                    private_folder(&at)?;
                    let table = Table { made_by: MADE_BY.into(), folder, when: now(), next: 1, files: BTreeMap::new() };
                    self.list.push(Index { at, table, written: Instant::now(), changed: true });
                    self.list.last_mut().unwrap().save()?;
                }
                Ok(Value::Null)
            }
            "index_remove" => {
                if let Some(k) = self.list.iter().position(|i| i.table.folder == folder) {
                    clear(&self.list[k].at);
                    self.list.remove(k);
                    self.reading.retain(|_, r| r.folder != folder);
                }
                Ok(Value::Null)
            }
            // Which of these files have to be read.
            "index_stale" => {
                let i = self.of(&folder).context("There is no index of this folder.")?;
                Ok(json!(paths.iter().filter(|p| i.known(p).is_none()).collect::<Vec<_>>()))
            }
            "index_find" => {
                let q = query.context("bad argument: query")?.ready()?;
                Ok(match self.of(&folder) {
                    Some(i) => paths.iter().map(|p| i.look(p, &q)).collect(),
                    None => vec![Value::Null; paths.len()].into(),
                })
            }
            _ => anyhow::bail!("unknown command: {cmd}"),
        }
    }

    /// Opens a file to read its words. One that is protected is only noted.
    pub fn begin(&mut self, id: u32, folder: PathBuf, path: PathBuf, open: impl FnOnce(&Path) -> Result<Doc>) -> Result<Option<Doc>> {
        // Taken before the file is read: if it is changed right now, it counts as changed.
        let stamp = stamp(&path);
        let i = self.of(&folder).context("There is no index of this folder.")?;
        match (open(&path), stamp) {
            (Ok(d), Some(stamp)) => {
                self.reading.insert(id, Reading { folder, kept: Kept { path, stamp, pages: vec![] } });
                Ok(Some(d))
            }
            (Err(e), Some(stamp)) if [engine::NEED_PASSWORD, engine::NEED_ID].contains(&e.to_string().as_str()) => {
                i.put(path, stamp, None, Some(e.to_string()))?;
                Ok(None)
            }
            (Err(e), _) => Err(e),
            (Ok(_), None) => anyhow::bail!("This file is no longer there."),
        }
    }
    /// Reads the words of the next pages. Says whether that was all.
    pub fn go_on(&mut self, id: u32, d: &mut Doc) -> Result<bool> {
        let r = self.reading.get_mut(&id).context("This file is not being read.")?;
        let from = r.kept.pages.len();
        for page in from..(from + STEP).min(d.page_count()) {
            r.kept.pages.push(d.page_words(page)?);
        }
        if r.kept.pages.len() < d.page_count() {
            return Ok(false);
        }
        let r = self.reading.remove(&id).unwrap();
        if let Some(i) = self.of(&r.folder) {
            i.put(r.kept.path.clone(), r.kept.stamp, Some(&r.kept), None)?;
        }
        Ok(true)
    }
    pub fn closed(&mut self, id: u32) {
        self.reading.remove(&id);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::recovery::tests::{empty_folder, ALONE};
    use engine::{Engine, Restyle};

    /// Reads what has to be read, as the window does. Returns how many files that were.
    fn update(all: &mut Indexes, e: &Engine, folder: &Path, files: &[PathBuf]) -> usize {
        let stale: Vec<PathBuf> = serde_json::from_value(all.run("index_stale", Some(folder.into()), files.to_vec(), None).unwrap()).unwrap();
        for p in &stale {
            if let Ok(Some(mut d)) = all.begin(1, folder.into(), p.clone(), |p| e.open(p, None)) {
                while !all.go_on(1, &mut d).unwrap() {}
            }
        }
        all.run("index_state", Some(folder.into()), vec![], None).unwrap();
        stale.len()
    }
    fn count(all: &mut Indexes, folder: &Path, files: &[PathBuf], text: &str) -> Vec<Option<usize>> {
        let q = Query { text: text.into(), ..Query::default() };
        let v = all.run("index_find", Some(folder.into()), files.to_vec(), Some(q)).unwrap();
        v.as_array().unwrap().iter().map(|f| f["hits"].as_array().map(Vec::len)).collect()
    }

    #[test]
    fn an_index_follows_its_files() {
        let _alone = ALONE.lock().unwrap_or_else(|e| e.into_inner());
        let e = Engine::new(&crate::pdfium_path()).unwrap();
        let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests-pdf");
        let (data, folder) = (empty_folder("index"), empty_folder("indexed"));
        let files: Vec<PathBuf> = ["one.pdf", "two.pdf", "locked.pdf", "broken.pdf"].iter().map(|n| folder.join(n)).collect();
        for (n, f) in ["report.pdf", "quartz.pdf", "locked-aes256.pdf"].iter().zip(&files) {
            fs::copy(samples.join(n), f).unwrap();
        }
        fs::write(&files[3], "%PDF-1.4 nothing").unwrap();

        let mut all = Indexes::open(&data).unwrap();
        assert!(all.run("index_state", Some(folder.clone()), vec![], None).unwrap().is_null() && !data.join("Search").exists(), "nothing is kept without being asked");
        all.run("index_make", Some(folder.clone()), vec![], None).unwrap();
        assert_eq!(update(&mut all, &e, &folder, &files), 4);
        let live = |f: &Path, text: &str| e.open(f, None).unwrap().find(0..usize::MAX, &Query { text: text.into(), ..Query::default() }).unwrap().len();
        let (one, two) = (live(&files[0], "the"), live(&files[1], "the"));
        assert!(one > 0);
        assert_eq!(count(&mut all, &folder, &files, "the"), [Some(one), Some(two), None, None]);
        let v = all.run("index_find", Some(folder.clone()), files.clone(), Some(Query { text: "the".into(), ..Query::default() })).unwrap();
        assert!(v[2]["why"] == engine::NEED_PASSWORD && v[3].is_null(), "protected is known, broken is tried again: {v}");

        assert_eq!(all.run("index_list", None, vec![], None).unwrap()[0]["without"], json!([[files[2], engine::NEED_PASSWORD]]));

        // Another run of the app knows all of it.
        let mut all = Indexes::open(&data).unwrap();
        assert_eq!(update(&mut all, &e, &folder, &files), 1, "only the broken one");
        assert_eq!(count(&mut all, &folder, &files, "the"), [Some(one), Some(two), None, None]);

        // A changed file counts for nothing until it is read again, a new one is read, and one that is gone leaves nothing.
        let mut d = e.open(&files[0], None).unwrap();
        d.add_text(0, 72.0, 760.0, None, "Zebra", &Restyle::default()).unwrap();
        d.save(&files[0]).unwrap();
        assert_eq!(count(&mut all, &folder, &files[..1], "Zebra"), [None]);
        fs::copy(samples.join("report.pdf"), folder.join("new.pdf")).unwrap();
        fs::remove_file(&files[1]).unwrap();
        fs::remove_file(&files[3]).unwrap();
        let files = [files[0].clone(), folder.join("new.pdf"), files[2].clone()];
        assert_eq!(update(&mut all, &e, &folder, &files), 2);
        assert_eq!(count(&mut all, &folder, &files, "Zebra"), [Some(1), Some(0), None]);
        let own = all.list[0].at.clone();
        let words = || fs::read_dir(&own).unwrap().flatten().filter(|f| f.path().extension().is_some_and(|x| x == "words")).count();
        assert_eq!((all.list[0].table.files.len(), words()), (3, 2));

        // Words that were damaged, or that belong to another file, are not used.
        let (a, b) = (all.list[0].known(&files[0]).unwrap().n, all.list[0].known(&files[1]).unwrap().n);
        fs::copy(all.list[0].words_at(a), all.list[0].words_at(b)).unwrap();
        fs::write(all.list[0].words_at(a), "{").unwrap();
        assert_eq!(count(&mut all, &folder, &files[..2], "e"), [None, None]);

        // What another version has made is made anew.
        let list = own.join("list.json");
        fs::write(&list, fs::read_to_string(&list).unwrap().replace(MADE_BY, "0.9")).unwrap();
        let mut all = Indexes::open(&data).unwrap();
        assert_eq!(update(&mut all, &e, &folder, &files), 3);
        assert_eq!(count(&mut all, &folder, &files, "Zebra"), [Some(1), Some(0), None]);

        all.run("index_remove", Some(folder.clone()), vec![], None).unwrap();
        assert!(!own.exists() && files[0].exists());
        for d in [data.join("Search"), data, folder] {
            clear(&d);
        }
    }
}

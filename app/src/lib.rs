//! Runs editor commands on the one thread that owns the PDF engine.
//! Both front doors use it: the Tauri window (main.rs) and the test server (bin/devserver.rs).
mod cloud;
mod features;
mod index;
pub mod ai;
pub mod keys;
pub mod mail;
pub mod outside;
mod printer;
pub mod recovery;
mod spelling;
pub mod webpage;

use anyhow::{anyhow, bail, Context, Result};
use base64::{prelude::BASE64_STANDARD, Engine as _};
use engine::{read_pictures, Doc, Engine, FontStore, Look, NewAnnot, Rect, Restyle};
use index::Indexes;
use recovery::Shelf;
use serde::{de::DeserializeOwned, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::env::consts::{DLL_PREFIX, DLL_SUFFIX};
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

pub enum Reply {
    Json(Value),
    Bytes(Vec<u8>),
}

struct Job {
    cmd: String,
    args: Value,
    done: Box<dyn FnOnce(Result<Reply, String>) + Send>,
}

/// How long somebody waits for the answer: pictures of pages come first, then what lies on them, then long searches.
/// Everything else changes something, so it keeps its place, and nothing is moved past it.
fn rank(cmd: &str) -> Option<u8> {
    match cmd {
        // How the file wants to be opened decides which pictures are needed.
        "render" | "opening" => Some(0),
        "blocks" | "annots" | "fields" | "objects" | "sheet" => Some(1),
        "find" | "search" | "active" => Some(2),
        _ => None,
    }
}
/// The number of the job to do next.
fn next<'a>(jobs: impl Iterator<Item = &'a str>) -> usize {
    // Of two that are alike, the one that was asked first is the least.
    jobs.map_while(rank).enumerate().min_by_key(|j| j.1).map_or(0, |j| j.0)
}

#[derive(Default)]
struct Line {
    jobs: Mutex<VecDeque<Job>>,
    more: Condvar,
}
impl Line {
    /// Waits for a job. None if there was none for `most`.
    fn take(&self, most: Option<Duration>) -> Option<Job> {
        let jobs = self.jobs.lock().unwrap();
        let mut jobs = match most {
            Some(t) => self.more.wait_timeout_while(jobs, t, |j| j.is_empty()).unwrap().0,
            None => self.more.wait_while(jobs, |j| j.is_empty()).unwrap(),
        };
        let i = next(jobs.iter().map(|j| &*j.cmd));
        jobs.remove(i)
    }
}

/// A handle to the engine thread. Commands run one at a time. Those that change something run in the order they were sent.
#[derive(Clone)]
pub struct Worker {
    line: Arc<Line>,
    cloud: Arc<cloud::Cloud>,
}

/// After this time without a command, the engine gets ready for the next change.
const PAUSE: Duration = Duration::from_millis(250);

impl Worker {
    pub fn start(lib: PathBuf) -> Worker {
        Worker::with(lib, Arc::default())
    }
    fn with(lib: PathBuf, cloud: Arc<cloud::Cloud>) -> Worker {
        let line = Arc::new(Line::default());
        let mine = line.clone();
        FontStore::warm();
        let shared = cloud.clone();
        std::thread::spawn(move || {
            let mut session = Engine::new(&lib).map(|e| Session::new(e, shared)).map_err(|e| format!("{e:#}"));
            let mut ready = true;
            loop {
                let Some(job) = mine.take((!ready).then_some(PAUSE)) else {
                    if let (false, Ok(s)) = (ready, &mut session) {
                        // Stops as soon as there is something to do.
                        ready = catch_unwind(AssertUnwindSafe(|| s.prepare(&|| !mine.jobs.lock().unwrap().is_empty()))).unwrap_or(true);
                    }
                    continue;
                };
                ready = false;
                (job.done)(match &mut session {
                    Ok(s) => catch_unwind(AssertUnwindSafe(|| s.dispatch(&job.cmd, job.args)))
                        .unwrap_or_else(|_| Err(anyhow!("Something went wrong inside the editor. Save a copy of your work and open the file again.")))
                        .map_err(|e| format!("{e:#}")),
                    Err(e) => Err(e.clone()),
                });
            }
        });
        Worker { line, cloud }
    }
    pub fn send(&self, cmd: String, args: Value, done: impl FnOnce(Result<Reply, String>) + Send + 'static) {
        // Waiting for a model must not hold up the document.
        if ai::knows(&cmd) {
            std::thread::spawn(move || {
                let told = catch_unwind(AssertUnwindSafe(|| ai::run(&cmd, &args))).unwrap_or_else(|_| Err(anyhow!("internal error")));
                done(told.map(Reply::Json).map_err(|e| format!("{e:#}")));
            });
            return;
        }
        // What waits for the network must not hold up the engine.
        if cmd.starts_with("cloud_") && cmd != "cloud_open" {
            let me = self.clone();
            std::thread::spawn(move || {
                let r = catch_unwind(AssertUnwindSafe(|| me.cloud.command(&me, &cmd, &args)));
                done(r.unwrap_or_else(|_| Err(anyhow!("Something went wrong with the cloud. Your document is still open. Try again."))).map_err(|e| format!("{e:#}")));
            });
            return;
        }
        self.line.jobs.lock().unwrap().push_back(Job { cmd, args, done: Box::new(done) });
        self.line.more.notify_one();
    }
}

/// Finds PDFium next to the program, inside the app bundle, or in the source tree.
pub fn pdfium_path() -> PathBuf {
    // libpdfium.dylib, pdfium.dll or libpdfium.so
    let name = &format!("{DLL_PREFIX}pdfium{DLL_SUFFIX}");
    let exe = std::env::current_exe().unwrap_or_default();
    let dir = exe.parent().unwrap_or(Path::new("."));
    [dir.join(name), dir.join("../Frameworks").join(name)]
        .into_iter()
        .chain(dir.ancestors().map(|a| a.join("vendor").join(name)))
        .find(|p| p.exists())
        .unwrap_or_else(|| name.into())
}

/// Copies handed to another program for printing. Removed when the app quits.
pub fn print_dir() -> PathBuf {
    std::env::temp_dir().join(format!("pdf-print-{}", std::process::id()))
}

/// Shows a copy in the program that prints it: Preview on a Mac, Edge on Windows. The usual PDF viewer
/// will not do, because that may be this very app.
fn print_with_viewer(copy: &Path) -> std::io::Result<std::process::Child> {
    let (program, args): (PathBuf, &[&str]) = if cfg!(target_os = "macos") {
        ("open".into(), &["-a", "Preview"])
    } else if cfg!(windows) {
        let edge = ["ProgramFiles(x86)", "ProgramFiles"].iter().filter_map(std::env::var_os).map(|p| Path::new(&p).join("Microsoft/Edge/Application/msedge.exe")).find(|p| p.exists());
        (edge.unwrap_or("explorer".into()), &[])
    } else {
        ("xdg-open".into(), &[])
    };
    std::process::Command::new(program).args(args).arg(copy).spawn()
}

pub(crate) fn arg<T: DeserializeOwned>(args: &Value, key: &str) -> Result<T> {
    serde_json::from_value(args.get(key).cloned().unwrap_or(Value::Null)).with_context(|| format!("bad argument: {key}"))
}

fn json(v: impl Serialize) -> Result<Reply> {
    Ok(Reply::Json(serde_json::to_value(v)?))
}

fn write(path: PathBuf, data: impl AsRef<[u8]>) -> Result<Reply> {
    std::fs::write(&path, data).with_context(|| format!("Could not write {}", path.display()))?;
    json(())
}

fn info(d: &mut Doc, extra: Value) -> Result<Reply> {
    let mut v = serde_json::to_value(d.info())?;
    if let (Some(v), Value::Object(extra)) = (v.as_object_mut(), extra) {
        v.extend(extra);
    }
    json(v)
}

/// Shows an address in the program that the system uses for it.
pub fn open_address(url: &str) -> std::io::Result<()> {
    let mut c = if cfg!(target_os = "macos") {
        std::process::Command::new("/usr/bin/open")
    } else if cfg!(windows) {
        let mut c = std::process::Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler");
        c
    } else {
        std::process::Command::new("xdg-open")
    };
    // The address cannot be taken for an option: it starts with http, https or mailto.
    let url = engine::web_address(url).map_err(std::io::Error::other)?;
    c.arg(url).spawn().map(drop)
}

struct Session {
    engine: Engine,
    cloud: Arc<cloud::Cloud>,
    docs: HashMap<u32, Doc>,
    next: u32,
    /// The document that was used last.
    last: u32,
    /// Where unsaved work is kept for after a crash. Opened when it is first needed.
    shelf: Option<Shelf>,
    /// The words of folders that are searched often.
    indexes: Option<Indexes>,
}

/// Opens a file with the password or the digital ID that comes with the request.
fn open_file(engine: &Engine, path: &PathBuf, a: &Value) -> Result<Doc> {
    match features::secure::with_id(a)? {
        Some(id) => engine.open_for(path, &id),
        None => engine.open(path, arg::<Option<String>>(a, "password")?.as_deref()),
    }
}

impl Session {
    fn new(engine: Engine, cloud: Arc<cloud::Cloud>) -> Session {
        Session { engine, cloud, docs: HashMap::new(), next: 1, last: 0, shelf: None, indexes: None }
    }

    fn shelf(&mut self) -> Result<&mut Shelf> {
        if self.shelf.is_none() {
            let data = recovery::DATA.get().context("There is no folder for the data of the app.")?;
            self.shelf = Some(Shelf::open(data)?);
        }
        self.shelf.as_mut().context("There is no folder for unsaved work.")
    }

    fn indexes(&mut self) -> Result<&mut Indexes> {
        if self.indexes.is_none() {
            let data = recovery::DATA.get().context("There is no folder for the data of the app.")?;
            self.indexes = Some(Indexes::open(data)?);
        }
        self.indexes.as_mut().context("There is no folder for the index.")
    }

    fn add(&mut self, d: Doc) -> Result<Reply> {
        self.add_from(d, json!({}))
    }
    fn add_from(&mut self, mut d: Doc, mut extra: Value) -> Result<Reply> {
        let id = self.next;
        self.next += 1;
        extra["id"] = json!(id);
        let reply = info(&mut d, extra);
        self.docs.insert(id, d);
        reply
    }

    /// Does in advance what the next change would have to wait for. Returns whether that is done, or was not stopped.
    fn prepare(&mut self, stop: &dyn Fn() -> bool) -> bool {
        self.docs.get_mut(&self.last).is_none_or(|d| d.prepare(stop))
    }

    fn dispatch(&mut self, cmd: &str, a: Value) -> Result<Reply> {
        match cmd {
            "fonts" => return json(self.engine.fonts().families()),
            "open" => {
                let mut d = open_file(&self.engine, &arg(&a, "path")?, &a)?;
                // The start of a combined document must not be saved over its first part.
                if arg::<Option<bool>>(&a, "untitled")? == Some(true) {
                    d.path = None;
                }
                return self.add(d);
            }
            // A file that was fetched from the cloud. It stays there until it opens, for the case that it needs a password.
            "cloud_open" => {
                let ticket = arg::<u32>(&a, "ticket")?;
                let (data, name) = self.cloud.take(ticket)?;
                let mut d = match features::secure::with_id(&a)? {
                    Some(id) => self.engine.open_bytes_for(data, &id),
                    None => self.engine.open_bytes(data, arg::<Option<String>>(&a, "password")?.as_deref()),
                }?;
                d.call_it(&name);
                let from = self.cloud.opened(ticket, self.next);
                return self.add_from(d, json!({ "cloud": from }));
            }
            // To look into an attached document, or to go on with it as a file of its own.
            "open_attachment" => {
                let from = self.docs.get_mut(&arg(&a, "doc")?).context("This document is no longer open.")?;
                let id = arg::<usize>(&a, "id")?;
                let name = from.attachments()?.into_iter().find(|x| x.id == id).map(|x| x.name);
                let data = from.attachment(id)?.0;
                let mut d = self.engine.open_bytes(data, arg::<Option<String>>(&a, "password")?.as_deref())?;
                d.name = name;
                return self.add(d);
            }
            "from_images" => {
                let files = arg::<Vec<PathBuf>>(&a, "paths")?.iter().map(|p| read_pictures(p)).collect::<Result<Vec<_>>>()?.concat();
                let d = self.engine.from_images(&files)?;
                return self.add(d);
            }
            "picture_size" => {
                let data = read_pictures(&arg::<PathBuf>(&a, "path")?)?.swap_remove(0);
                let r = image::ImageReader::new(std::io::Cursor::new(&data)).with_guessed_format()?;
                return json(r.into_dimensions().context("This picture could not be read. Use a PNG, JPEG, WebP, GIF, BMP or TIFF file.")?);
            }
            "close" => {
                let id = arg(&a, "doc")?;
                self.docs.remove(&id);
                if let Some(s) = &mut self.shelf {
                    s.drop(id);
                }
                if let Some(i) = &mut self.indexes {
                    i.closed(id);
                }
                self.cloud.closed(id);
                return json(());
            }
            "index_open" => {
                self.indexes()?;
                let (id, engine) = (self.next, &self.engine);
                let d = self.indexes.as_mut().unwrap().begin(id, arg(&a, "folder")?, arg(&a, "path")?, |p| engine.open(p, None))?;
                return d.map_or_else(|| json(()), |d| self.add(d));
            }
            "index_pages" => {
                self.indexes()?;
                let id = arg(&a, "doc")?;
                let d = self.docs.get_mut(&id).context("This document is no longer open.")?;
                return json(self.indexes.as_mut().unwrap().go_on(id, d)?);
            }
            _ if cmd.starts_with("index_") => {
                let paths = arg::<Option<_>>(&a, "paths")?.unwrap_or_default();
                return json(self.indexes()?.run(cmd, arg(&a, "folder")?, paths, arg(&a, "query")?)?);
            }
            "unsaved_left" => return json(self.shelf()?.left()?),
            "unsaved_forget" => return json(self.shelf()?.forget(&arg::<String>(&a, "kept")?)?),
            "unsaved_open" => {
                self.shelf()?;
                let (id, engine) = (self.next, &self.engine);
                let d = self.shelf.as_mut().unwrap().take_up(&arg::<String>(&a, "kept")?, id, |p| open_file(engine, &p.to_owned(), &a))?;
                return self.add(d);
            }
            "unsaved_keep" => {
                self.shelf()?;
                let id = arg(&a, "doc")?;
                let d = self.docs.get_mut(&id).context("This document is no longer open.")?;
                return json(self.shelf.as_mut().unwrap().keep(id, d)?);
            }
            _ => {
                for alone in [features::secure::alone, features::window::alone, features::places::alone] {
                    if let Some(v) = alone(cmd, &a)? {
                        return json(v);
                    }
                }
                match features::make(&self.engine, cmd, &a)? {
                    Some(features::Made::Doc(d)) => return self.add(d),
                    Some(features::Made::Told(v)) => return json(v),
                    None => {}
                }
            }
        }

        // Comparing looks at a second open document.
        if let (one, Some(two)) = (arg::<u32>(&a, "doc")?, arg::<Option<u32>>(&a, "other")?) {
            if one == two {
                bail!("Choose two different documents.");
            }
            if let [Some(x), Some(y)] = self.docs.get_disjoint_mut([&one, &two]) {
                if let Some(v) = features::marks::run_pair(x, y, cmd, &a)? {
                    return json(v);
                }
            }
            bail!("This document is no longer open.");
        }
        self.last = arg(&a, "doc")?;
        let d = self.docs.get_mut(&self.last).context("This document is no longer open.")?;
        let page = || arg::<usize>(&a, "page");
        let pages = || arg::<Vec<usize>>(&a, "pages");
        let id = || arg::<usize>(&a, "id");
        let path = || arg::<PathBuf>(&a, "path");
        let text = || arg::<String>(&a, "text");
        let mut extra = json!({});
        match cmd {
            "render" => {
                let (scale, clip, page) = (arg(&a, "scale")?, arg(&a, "clip")?, page()?);
                let (without, bare, thin) = (arg::<Option<Vec<usize>>>(&a, "without")?, arg::<Option<bool>>(&a, "bare")? == Some(true), arg::<Option<bool>>(&a, "thin")? == Some(true));
                let draw = |d: &mut Doc| match &without {
                    Some(ids) => d.render_without(page, ids, scale, clip),
                    None if bare => d.render_bare(page, scale, clip),
                    None => d.render(page, scale, clip),
                };
                let (w, h, mut px) = d.as_seen(|d| if thin { d.with_thin_lines(page, draw) } else { draw(d) })?;
                // The size follows the pixels, so that they do not have to be moved.
                px.extend(w.to_le_bytes());
                px.extend(h.to_le_bytes());
                return Ok(Reply::Bytes(px));
            }
            "blocks" => return json(d.blocks(page()?)?),
            "annots" => return json(d.annots(page()?)?),
            "fields" => return json(d.fields(page()?)?),
            "objects" => return json(d.objects(page()?)?),
            "search" => return json(d.search_in(arg(&a, "from")?..arg(&a, "to")?, &text()?)?),
            "extract" => return write(path()?, d.piece(&pages()?)?),
            "export_png" => return write(path()?, d.page_png(page()?, 200.0)?),
            "export_text" => {
                let all = (0..d.page_count()).map(|i| d.text(i)).collect::<Result<Vec<_>>>()?;
                return write(path()?, all.join("\n\n\u{c}"));
            }
            "print" => {
                std::fs::create_dir_all(print_dir())?;
                let copy = print_dir().join(d.info().name);
                std::fs::write(&copy, d.to_bytes()?)?;
                print_with_viewer(&copy).context("The PDF viewer could not be opened.")?;
                return json(());
            }

            "save" => {
                let to = arg::<Option<PathBuf>>(&a, "path")?.or(d.path.clone()).context("Choose where to save this document.")?;
                d.save(&to)?;
            }
            // For saving somewhere else than on this computer: the file, then the number of the state that it holds.
            "document_bytes" => {
                let mut b = d.checked_bytes()?;
                b.extend(d.revision().to_le_bytes());
                return Ok(Reply::Bytes(b));
            }
            "document_stored" => {
                d.stored(arg(&a, "rev")?);
                if let Some(name) = arg::<Option<String>>(&a, "name")? {
                    d.call_it(&name);
                }
            }
            "undo" => drop(d.undo()?),
            "redo" => drop(d.redo()?),
            "edit_block" => d.edit_block(page()?, id()?, &text()?, &arg::<Restyle>(&a, "style")?)?,
            "delete_block" => d.delete_block(page()?, id()?)?,
            "move_block" => d.move_block(page()?, id()?, arg(&a, "dx")?, arg(&a, "dy")?)?,
            "add_text" => d.add_text(page()?, arg(&a, "x")?, arg(&a, "y")?, None, &text()?, &arg::<Restyle>(&a, "style")?)?,
            "replace_all" => {
                extra = json!({ "count": d.replace_all(&text()?, &arg::<String>(&a, "with")?)? });
            }
            "add_annot" => d.add_annot(page()?, &arg::<NewAnnot>(&a, "annot")?)?,
            "delete_annot" => d.delete_annot(page()?, id()?)?,
            "move_annot" => d.move_annot(page()?, id()?, arg(&a, "to")?)?,
            "set_note" => d.set_note(page()?, id()?, &text()?)?,
            "set_field" => d.set_field(page()?, id()?, &arg::<String>(&a, "value")?)?,
            "move_object" => d.move_object(page()?, id()?, arg(&a, "to")?)?,
            "delete_object" => d.delete_object(page()?, id()?)?,
            "add_image" => {
                let data = match arg::<Option<String>>(&a, "data")? {
                    Some(b64) => BASE64_STANDARD.decode(b64)?,
                    None => read_pictures(&path()?)?.swap_remove(0),
                };
                d.add_image(page()?, &data, arg(&a, "at")?)?;
            }
            "set_password" => d.set_password(arg::<Option<String>>(&a, "password")?.as_deref())?,
            "rotate_pages" => d.rotate_pages(&pages()?, arg(&a, "turns")?)?,
            "delete_pages" => d.delete_pages(&pages()?)?,
            "move_pages" => d.move_pages(&pages()?, arg(&a, "to")?)?,
            "insert_blank" => d.insert_blank(arg(&a, "at")?)?,
            "insert_doc" => {
                let other = open_file(&self.engine, &path()?, &a)?;
                d.insert_doc(&other, arg(&a, "at")?)?;
            }
            "redact" => {
                let marks = arg::<BTreeMap<usize, Vec<Rect>>>(&a, "marks")?;
                d.redact_all(&marks.into_iter().collect::<Vec<_>>())?;
            }
            _ => match features::run(&self.engine, d, cmd, &a)? {
                Some(features::Done::Told(v)) => return json(v),
                Some(features::Done::File(b)) => return Ok(Reply::Bytes(b)),
                Some(features::Done::Doc(d)) => return self.add(d),
                Some(features::Done::Changed(v)) => extra = v,
                None => bail!("unknown command: {cmd}"),
            },
        }
        // How a new comment looks beyond what its kind asks for, as part of the same step.
        if let Some(look) = arg::<Option<Look>>(&a, "dress")? {
            d.dress_last(page()?, &look)?;
        }
        // Saved, signed or undone: there is nothing left to keep.
        if let (false, Some(s)) = (d.dirty(), &mut self.shelf) {
            s.drop(arg(&a, "doc")?);
        }
        info(d, extra)
    }
}

#[cfg(test)]
mod tests {
    use super::next;

    #[test]
    fn pictures_come_before_searches_but_never_before_changes() {
        let at = |jobs: &[&str]| next(jobs.iter().copied());
        assert_eq!(at(&[]), 0);
        assert_eq!(at(&["find", "blocks", "render", "render"]), 2);
        assert_eq!(at(&["find", "fields", "blocks"]), 1);
        // What is asked about a file that has just been opened.
        assert_eq!(at(&["opening", "active", "render"]), 0);
        assert_eq!(at(&["active", "blocks", "render"]), 2);
        assert_eq!(at(&["find", "add_annot", "render"]), 0);
        assert_eq!(at(&["add_annot", "render"]), 0);
        assert_eq!(at(&["close", "find", "render"]), 0);
    }
}

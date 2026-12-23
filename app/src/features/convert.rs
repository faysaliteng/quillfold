//! Text recognition, and files of other kinds in and out.
use super::{Done, Made};
use crate::arg;
use anyhow::{bail, Context, Result};
use base64::{prelude::BASE64_STANDARD, Engine as _};
use engine::{export_write, ocr_languages, Doc, Engine, Helper, Leaf, Paper, Pattern, Reading, Source, SaveAs, Way, XmlJob};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Long jobs come as one command for each page or file. This is what they have so far.
#[derive(Default)]
struct Work {
    readings: Vec<Reading>,
    leaves: Vec<Leaf>,
    made: Option<Doc>,
    helper: Option<Helper>,
    xml: Option<XmlJob>,
}
thread_local! {
    static WORK: RefCell<Work> = RefCell::default();
}

/// Commands that work without an open document.
pub fn make(engine: &Engine, cmd: &str, a: &Value) -> Result<Option<Made>> {
    let path = || arg::<PathBuf>(a, "path");
    let told = |v: Value| Ok(Some(Made::Told(v)));
    match cmd {
        "ocr_languages" => told(json!(ocr_languages())),
        // Forgets what a job has so far.
        "work_drop" => {
            WORK.take();
            told(json!(null))
        }
        // Files of other kinds: start, wait until it says yes, add. At the end, done.
        "file_start" => {
            let path = path()?;
            let helper = match Way::of(&path).with_context(|| format!("Files like {} cannot be turned into a PDF.", name(&path)))? {
                Way::Office => Some(Helper::start(&path)?),
                _ => None,
            };
            let simple = helper.as_ref().is_some_and(|h| h.simple);
            WORK.with_borrow_mut(|w| w.helper = helper);
            told(json!({ "simple": simple }))
        }
        "file_wait" => told(json!(WORK.with_borrow_mut(|w| w.helper.as_mut().map_or(Ok(true), |h| h.poll().map(|p| p.is_some())))?)),
        "file_add" => {
            let path = path()?;
            let paper = arg::<Paper>(a, "paper")?;
            let password = arg::<Option<String>>(a, "password")?;
            WORK.with_borrow_mut(|w| {
                let from = match &mut w.helper {
                    Some(h) => h.poll()?.context("This file is not ready yet.")?,
                    None => path,
                };
                let d = engine.read_file(&from, password.as_deref(), &paper)?;
                w.helper = None;
                match &mut w.made {
                    Some(m) => drop(m.insert_doc(&d, m.page_count())?),
                    None => w.made = Some(d),
                }
                told(json!(null))
            })
        }
        "file_done" => {
            let d = WORK.take().made.context("There is nothing to show.")?;
            Ok(Some(Made::Doc(d.as_new(&arg::<String>(a, "name")?, true))))
        }
        "new_doc" => {
            let d = engine.new_doc(arg(a, "w")?, arg(a, "h")?, arg(a, "pages")?, arg::<Pattern>(a, "pattern")?)?;
            Ok(Some(Made::Doc(d.as_new(&arg::<String>(a, "name")?, false))))
        }
        "new_from_text" => {
            let kind = if arg::<bool>(a, "html")? { Source::Html } else { Source::Text };
            let d = engine.typeset(kind, &arg::<String>(a, "text")?, None, &arg::<Paper>(a, "paper")?)?;
            Ok(Some(Made::Doc(d.as_new("Pasted text.pdf", true))))
        }
        "new_from_picture" => {
            let d = engine.from_pictures(&[BASE64_STANDARD.decode(arg::<String>(a, "data")?)?], &arg::<Paper>(a, "paper")?)?;
            Ok(Some(Made::Doc(d.as_new("Pasted picture.pdf", true))))
        }
        _ => Ok(None),
    }
}

pub fn run(_engine: &Engine, d: &mut Doc, cmd: &str, a: &Value) -> Result<Option<Done>> {
    let page = || arg::<usize>(a, "page");
    let told = |v: Value| Ok(Some(Done::Told(v)));
    match cmd {
        "page_kind" => told(json!(d.page_kind(page()?)?)),
        "ocr_read" => {
            let r = d.read_page(page()?, &arg::<Vec<String>>(a, "languages")?)?;
            let facts = json!({ "words": r.words.len(), "unread": r.unread, "doubtful": r.words.iter().filter(|w| w.doubtful()).count() });
            WORK.with_borrow_mut(|w| w.readings.push(r));
            told(facts)
        }
        "ocr_add" => {
            let readings = WORK.take().readings;
            d.add_readings(&readings, arg(a, "straighten")?)?;
            Ok(Some(Done::Changed(json!(null))))
        }
        // The words that were hard to read, each with its number on the page.
        "ocr_doubts" => {
            let words = d.read_words(page()?)?;
            told(words.iter().enumerate().filter(|(_, w)| w.doubtful()).map(|(i, w)| json!({ "id": i, "text": w.text, "rect": w.rect() })).collect())
        }
        "ocr_fix" => {
            d.fix_words(&arg::<BTreeMap<usize, BTreeMap<usize, String>>>(a, "words")?)?;
            Ok(Some(Done::Changed(json!(null))))
        }
        "convert_page" => {
            let leaf = d.export_page(page()?, target(a)?)?;
            WORK.with_borrow_mut(|w| w.leaves.push(leaf));
            told(json!(null))
        }
        "convert_write" => {
            let path = arg::<PathBuf>(a, "path")?;
            let title = d.info().name;
            let title = title.strip_suffix(".pdf").unwrap_or(&title);
            told(json!(export_write(WORK.take().leaves, target(a)?, &path, title)?))
        }
        // The structure of the document as XML. `xml_step` says how much is done, of how much.
        "xml_start" => {
            let job = d.xml(&arg::<Vec<usize>>(a, "pages")?)?;
            WORK.with_borrow_mut(|w| *w = Work { xml: Some(job), ..Work::default() });
            told(json!(null))
        }
        "xml_step" => WORK.with_borrow_mut(|w| told(json!(w.xml.as_mut().context("This has been stopped.")?.step(d)?))),
        "xml_write" => {
            let path = arg::<PathBuf>(a, "path")?;
            let text = WORK.take().xml.context("This has been stopped.")?.finish(d)?;
            std::fs::write(&path, text).with_context(|| format!("Could not write {}", path.display()))?;
            told(json!({}))
        }
        // Text that was copied elsewhere, broken into lines of this width.
        "paste_text" => {
            d.add_text(page()?, arg(a, "x")?, arg(a, "y")?, Some(arg(a, "width")?), &arg::<String>(a, "text")?, &arg(a, "style")?)?;
            Ok(Some(Done::Changed(json!(null))))
        }
        "check_file" => told(json!(d.check_file()?)),
        "check_page" => told(json!(d.check_page(page()?)?)),
        _ => Ok(None),
    }
}
fn target(a: &Value) -> Result<SaveAs> {
    match SaveAs::from_ending(&arg::<String>(a, "to")?) {
        Some(t) => Ok(t),
        None => bail!("This kind of file cannot be written."),
    }
}
fn name(p: &Path) -> String {
    p.file_name().unwrap_or(p.as_os_str()).to_string_lossy().into()
}

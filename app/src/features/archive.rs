//! Copies for archiving, and the check against standards and for print.
use super::{pages::add_file, Done};
use crate::arg;
use anyhow::Result;
use engine::{Doc, Engine};
use serde_json::{json, Value};
use std::path::PathBuf;

pub fn run(_engine: &Engine, d: &mut Doc, cmd: &str, a: &Value) -> Result<Option<Done>> {
    let page = || arg::<usize>(a, "page");
    let pages = || arg::<Vec<usize>>(a, "pages");
    let told = |v: Value| Ok(Some(Done::Told(v)));
    match cmd {
        // A copy: start, then one command for each page that becomes a picture, build, and a look at every page. Then save.
        "archive_start" => told(json!(d.archive_start(arg(a, "level")?, &arg::<Vec<usize>>(a, "pictures")?)?)),
        "archive_picture" => told(json!(d.archive_picture(page()?)?)),
        "archive_build" => told(json!(d.archive_build()?)),
        "archive_look" => told(json!(d.archive_look(page()?)?)),
        "archive_save" => told(json!(d.archive_save(&arg::<PathBuf>(a, "path")?)?)),
        // Into a folder, where nothing is written over.
        "archive_into" => {
            let path = add_file(&arg::<PathBuf>(a, "folder")?, &arg::<String>(a, "name")?, "pdf", &d.archive_bytes()?)?;
            d.archive_stop();
            told(json!(path))
        }
        "archive_stop" => told(json!(d.archive_stop())),
        // A copy as OFD: start, one command for each page, what is different, then write.
        "ofd_start" => told(json!(d.ofd_start()?)),
        "ofd_page" => told(json!(d.ofd_page(page()?)?)),
        "ofd_notes" => told(json!(d.ofd_notes()?)),
        "ofd_write" => told(json!(d.ofd_write(&arg::<PathBuf>(a, "path")?)?)),
        "ofd_stop" => told(json!(d.ofd_stop())),
        "check_standard" => told(json!(d.check_standard(arg(a, "level")?)?)),
        "check_print" => told(json!(d.check_print(&pages()?, arg(a, "least")?)?)),
        "embed_fonts" => Ok(Some(Done::Changed(json!({ "left": d.embed_fonts()? })))),
        "set_trim" => {
            d.set_trim(&pages()?, arg(a, "bleed")?)?;
            Ok(Some(Done::Changed(json!(null))))
        }
        "thicken" => Ok(Some(Done::Changed(json!({ "count": d.thicken(&pages()?, arg(a, "least")?)? })))),
        _ => Ok(None),
    }
}

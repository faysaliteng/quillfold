//! Designing forms, their data, and the accessibility check.
use super::{Done, Made};
use crate::arg;
use anyhow::{bail, Context, Result};
use engine::{read_form_data, At, Barcode, Doc, Engine, DataKind, NewField, PagePlan, Rect, Row};
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// What concerns all documents.
pub fn make(cmd: &str, a: &Value) -> Result<Option<Made>> {
    if cmd != "field_tint" {
        return Ok(None);
    }
    engine::set_field_tint(arg(a, "color")?);
    Ok(Some(Made::Told(Value::Null)))
}
pub fn run(engine: &Engine, d: &mut Doc, cmd: &str, a: &Value) -> Result<Option<Done>> {
    let page = || arg::<usize>(a, "page");
    let id = || arg::<usize>(a, "id");
    let path = || arg::<PathBuf>(a, "path");
    let at = || arg::<Vec<At>>(a, "at");
    Ok(Some(match cmd {
        // ---- Designing
        "design" => told(d.design()?)?,
        "add_fields" => Done::Changed(json!({ "made": d.add_fields(&arg::<Vec<NewField>>(a, "fields")?)? })),
        "change_fields" => changed(d.change_fields(&at()?, a.get("set").and_then(Value::as_object).context("bad argument: set")?)?),
        "place_fields" => changed(d.place_fields(&arg::<Vec<(usize, usize, Rect)>>(a, "to")?)?),
        "delete_fields" => changed(d.delete_fields(&at()?)?),
        "copy_fields" => Done::Changed(json!({ "made": d.copy_fields(&at()?, &arg::<Vec<usize>>(a, "pages")?, arg(a, "same")?, arg(a, "dx")?, arg(a, "dy")?)? })),
        "order_fields" => changed(d.order_fields(page()?, &arg::<String>(a, "by")?, &arg::<Vec<usize>>(a, "ids")?)?),
        "guess_fields" => told(d.guess_fields(page()?, &arg::<String>(a, "date")?)?)?,
        "repeat_page" => changed(d.repeat_page(page()?, arg(a, "times")?)?),
        "set_picture" => {
            let data = arg::<Option<PathBuf>>(a, "path")?.map(|p| read(&p)).transpose()?;
            changed(d.set_picture(page()?, id()?, data.as_deref())?)
        }
        "add_barcode" => changed(d.add_barcode(page()?, arg(a, "rect")?, &arg::<Barcode>(a, "barcode")?, arg(a, "ink")?)?),
        "reset_fields" => changed(d.reset_fields(&arg::<Vec<String>>(a, "of")?, arg(a, "except")?)?),
        "show_fields" => changed(d.show_fields(&arg::<Vec<String>>(a, "of")?, arg(a, "hide")?)?),
        "letter" => {
            let l = letter(d, a)?;
            Done::Told(json!({ "names": l.names, "size": l.data.len() }))
        }
        "submit_form" => {
            // The window has shown the address and what is sent, and asked.
            let l = letter(d, a)?;
            Done::Told(json!(engine::send(&arg::<String>(a, "url")?, &l)?))
        }
        "unrun" => told(d.unrun()?)?,
        "open_web" => {
            open_web(&arg::<String>(a, "url")?)?;
            Done::Told(Value::Null)
        }
        // ---- 3D models
        "models" => told(d.models(page()?)?)?,
        "model" => Done::File(d.model(page()?, id()?)?),
        // ---- Data
        "form_data" => told(d.form_data()?)?,
        "export_form" => {
            let data = d.export_form(arg::<DataKind>(a, "kind")?)?;
            write(&path()?, &data)?
        }
        "read_form_data" => told(read_form_data(&read(&path()?)?)?)?,
        "import_form" => {
            let r = d.import_form(&arg::<Row>(a, "row")?)?;
            Done::Changed(json!({ "report": r }))
        }
        "reset_form" => changed(d.reset_form()?),
        "form_row_of" => told(engine.open(&path()?, arg::<Option<String>>(a, "password")?.as_deref())?.form_row()?)?,
        "form_table" => {
            let data = engine::form_table(&arg::<Vec<(String, Row)>>(a, "rows")?)?;
            write(&path()?, &data)?
        }
        // ---- Accessibility
        "access" => told(d.access()?)?,
        "access_page" => told(d.access_page(page()?)?)?,
        "set_access" => changed(d.set_access(arg::<Option<String>>(a, "title")?.as_deref(), arg::<Option<String>>(a, "lang")?.as_deref(), arg(a, "show")?)?),
        "tables" => told(d.tables(page()?)?)?,
        "set_table_heads" => changed(d.set_table_heads(arg(a, "id")?, arg(a, "top")?, arg(a, "side")?)?),
        "save_access" => {
            let groups = arg::<Vec<(String, Vec<(String, String)>)>>(a, "groups")?;
            let data = engine::access_report(engine, &d.info().name, &arg::<String>(a, "sum")?, &groups, arg(a, "format")?)?;
            write(&path()?, &data)?
        }
        "tips" => told(d.tips()?)?,
        "set_tips" => changed(d.set_tips(&arg::<Vec<(usize, usize, String)>>(a, "tips")?)?),
        "mend_tabs" => changed(d.mend_tabs()?),
        "tag_plan" => told(d.tag_plan(page()?)?)?,
        "tag_document" => {
            let sum = d.tag_document(&arg::<Vec<PagePlan>>(a, "plans")?, &arg::<String>(a, "lang")?)?;
            Done::Changed(json!({ "tagged": sum }))
        }
        "reading_order" => told(d.reading_order(page()?)?)?,
        "set_reading_order" => changed(d.set_reading_order(page()?, &arg::<Vec<u32>>(a, "ids")?)?),
        "set_reading_kind" => changed(d.set_reading_kind(arg(a, "id")?, &arg::<String>(a, "kind")?)?),
        "figures" => told(d.figures(page()?)?)?,
        "describe" => changed(d.describe(page()?, arg(a, "id")?, arg(a, "picture")?, &arg::<String>(a, "alt")?)?),
        "decorate" => changed(d.decorate(page()?, arg(a, "id")?, arg(a, "picture")?)?),
        _ => return Ok(None),
    }))
}
fn letter(d: &mut Doc, a: &Value) -> Result<engine::Letter> {
    d.letter(&arg::<String>(a, "format")?, &arg::<Vec<String>>(a, "of")?, arg(a, "except")?)
}
fn told(v: impl Serialize) -> Result<Done> {
    Ok(Done::Told(serde_json::to_value(v)?))
}
fn changed(_: ()) -> Done {
    Done::Changed(Value::Null)
}
fn read(p: &Path) -> Result<Vec<u8>> {
    std::fs::read(p).with_context(|| format!("Could not read {}", p.display()))
}
fn write(p: &Path, data: &[u8]) -> Result<Done> {
    std::fs::write(p, data).with_context(|| format!("Could not write {}", p.display()))?;
    Ok(Done::Told(Value::Null))
}

/// Opens an address from a button in the usual web or mail program. The window has asked before.
fn open_web(url: &str) -> Result<()> {
    let low = url.to_lowercase();
    // The address goes to the system as it is, so nothing but plain web and mail addresses gets through.
    if !["http://", "https://", "mailto:"].iter().any(|p| low.starts_with(p)) || !url.chars().all(|c| c.is_ascii_graphic() && !matches!(c, '"' | '<' | '>' | '\\' | '^' | '`' | '{' | '|' | '}')) {
        bail!("This address cannot be opened.");
    }
    let (program, args): (&str, &[&str]) = if cfg!(target_os = "macos") {
        ("open", &[])
    } else if cfg!(windows) {
        ("rundll32", &["url.dll,FileProtocolHandler"])
    } else {
        ("xdg-open", &[])
    };
    std::process::Command::new(program).args(args).arg(url).spawn().context("The web browser could not be opened.")?;
    Ok(())
}
#[cfg(test)]
mod tests {
    #[test]
    fn only_web_addresses_are_opened() {
        for bad in ["file:///etc/passwd", "/bin/ls", "-a Calculator", "https://a b", "https://a\"b", "javascript:x", ""] {
            assert!(super::open_web(bad).is_err(), "{bad}");
        }
    }
}

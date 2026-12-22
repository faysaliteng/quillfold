//! Editing paragraphs piece by piece, objects, shapes, finding and spelling.
use super::Done;
use crate::arg;
use anyhow::{Context, Result};
use base64::{prelude::BASE64_STANDARD, Engine as _};
use engine::{Copied, Doc, Engine, Lines, Moved, Query, Rect, Restyle, Shape};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::path::PathBuf;

thread_local! {
    /// What was copied last. The engine has only one thread.
    static COPIED: RefCell<Copied> = RefCell::default();
}

pub fn run(_engine: &Engine, d: &mut Doc, cmd: &str, a: &Value) -> Result<Option<Done>> {
    let page = || arg::<usize>(a, "page");
    let id = || arg::<usize>(a, "id");
    let ids = || arg::<Vec<usize>>(a, "ids");
    let texts = || Ok::<_, anyhow::Error>(arg::<Option<Vec<usize>>>(a, "texts")?.unwrap_or_default());
    let told = |v: Value| Ok(Some(Done::Told(v)));
    let mut extra = Value::Null;
    match cmd {
        "sheet" => return told(serde_json::to_value(d.sheet(page()?, &ids()?, &arg::<Vec<String>>(a, "have")?)?)?),
        "wide_font" => {
            let (name, data) = d.wide_font(page()?, arg(a, "from")?, &arg::<Restyle>(a, "style")?, arg(a, "wide")?)?;
            return told(json!([name, data]));
        }
        "find" => return told(serde_json::to_value(d.find(arg(a, "from")?..arg(a, "to")?, &arg::<Query>(a, "query")?)?)?),
        "object_picture" => {
            let (data, kind) = d.object_picture(page()?, id()?)?;
            if let Some(to) = arg::<Option<PathBuf>>(a, "path")? {
                std::fs::write(&to, data).with_context(|| format!("Could not write {}", to.display()))?;
            }
            return told(json!(kind));
        }
        "copy_objects" => {
            let c = d.copy_objects(page()?, &ids()?)?;
            COPIED.with(|x| *x.borrow_mut() = c);
            return told(Value::Null);
        }
        "check_spelling" => return told(serde_json::to_value(crate::spelling::check(&arg::<String>(a, "text")?)?)?),
        "learn_word" => {
            crate::spelling::learn(&arg::<String>(a, "word")?)?;
            return told(Value::Null);
        }

        "set_lines" => d.set_lines(page()?, &ids()?, &arg::<Lines>(a, "lines")?)?,
        "arrange" => {
            d.arrange(page()?, &arg::<Vec<Moved>>(a, "objects")?, &arg::<Vec<Moved>>(a, "moved_texts")?)?;
            // Part of the change before it, so that one undo takes back both.
            if arg::<Option<bool>>(a, "join")? == Some(true) {
                d.join_last();
            }
        }
        "set_alpha" => d.set_alpha(page()?, &ids()?, arg(a, "alpha")?)?,
        "order" => d.order(page()?, &ids()?, arg(a, "front")?)?,
        "crop_object" => d.crop_object(page()?, id()?, arg::<Rect>(a, "keep")?)?,
        "replace_picture" => {
            let data = match arg::<Option<String>>(a, "data")? {
                Some(b64) => BASE64_STANDARD.decode(b64)?,
                None => std::fs::read(arg::<PathBuf>(a, "path")?).context("Could not read the picture")?,
            };
            d.replace_picture(page()?, id()?, &data)?;
        }
        "delete_things" => d.delete_things(page()?, &ids()?, &texts()?)?,
        "paste" => {
            let c = COPIED.with(|x| x.borrow().clone());
            extra = json!({ "at": d.paste(page()?, &c, arg(a, "dx")?, arg(a, "dy")?)? });
        }
        "add_shape" => d.add_shape(page()?, &arg::<Shape>(a, "shape")?, arg(a, "alpha")?)?,
        "set_shape" => d.set_shape(page()?, id()?, &arg::<Shape>(a, "shape")?, arg(a, "alpha")?)?,
        "replace_found" => extra = json!({ "count": d.replace(&arg::<Query>(a, "query")?, &arg::<String>(a, "with")?, arg(a, "only")?)? }),
        _ => return Ok(None),
    }
    Ok(Some(Done::Changed(extra)))
}

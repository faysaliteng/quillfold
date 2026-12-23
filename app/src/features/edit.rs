//! Editing paragraphs piece by piece, objects, shapes, finding and spelling.
use super::Done;
use crate::{arg, outside};
use anyhow::{Context, Result};
use base64::{prelude::BASE64_STANDARD, Engine as _};
use engine::{Copied, Doc, Engine, Flow, Lines, Moved, Paint, Query, Rect, Restyle, Shape};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::path::PathBuf;
use std::time::Duration;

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
        // Stops after some milliseconds, and says where to go on.
        "find" if a.get("most").is_some() => {
            let (hits, next) = d.find_within(arg(a, "from")?..arg(a, "to")?, &arg::<Query>(a, "query")?, Some(Duration::from_millis(arg(a, "most")?)))?;
            return told(json!({ "hits": hits, "next": next }));
        }
        "flow_boxes" => return told(serde_json::to_value(d.flow_boxes(arg(a, "flow")?)?)?),
        "find" => return told(serde_json::to_value(d.find(arg(a, "from")?..arg(a, "to")?, &arg::<Query>(a, "query")?)?)?),
        "object_picture" => {
            let (data, kind) = d.object_picture(page()?, id()?)?;
            if let Some(to) = arg::<Option<PathBuf>>(a, "path")? {
                std::fs::write(&to, data).with_context(|| format!("Could not write {}", to.display()))?;
            }
            return told(json!(kind));
        }
        "copy_objects" => {
            let c = d.copy_objects(page()?, &ids()?, &texts()?)?;
            COPIED.with(|x| *x.borrow_mut() = c);
            return told(Value::Null);
        }
        "edit_outside" => {
            let (data, kind) = d.picture_source(page()?, id()?)?;
            let mark = d.picture_mark(page()?, id()?)?;
            let path = outside::start(data, kind, arg::<Option<PathBuf>>(a, "with")?.as_deref())?;
            return told(json!({ "path": path, "mark": mark }));
        }
        "look_outside" => return told(json!(outside::look(&arg::<PathBuf>(a, "copy")?))),
        "end_outside" => {
            outside::end(&arg::<PathBuf>(a, "copy")?);
            return told(Value::Null);
        }
        #[cfg(feature = "devserver")]
        "play_outside" => return told(json!(outside::play(arg::<Option<PathBuf>>(a, "with")?.as_deref())?)),
        "find_picture" => return told(json!(d.find_picture(page()?, &arg::<Vec<String>>(a, "marks")?, arg::<Rect>(a, "near")?)?)),
        "check_spelling" => return told(serde_json::to_value(crate::spelling::check(&arg::<String>(a, "text")?)?)?),
        "learn_word" => {
            crate::spelling::learn(&arg::<String>(a, "word")?)?;
            return told(Value::Null);
        }

        "set_lines" => d.set_lines(page()?, &ids()?, &arg::<Lines>(a, "lines")?)?,
        "set_paint" => d.set_paint(page()?, id()?, &arg::<Paint>(a, "paint")?)?,
        "flow_text" => d.flow_text(&arg::<Flow>(a, "flow")?)?,
        "arrange" => d.arrange(page()?, &arg::<Vec<Moved>>(a, "objects")?, &arg::<Vec<Moved>>(a, "moved_texts")?)?,
        "set_alpha" => d.set_alpha(page()?, &ids()?, arg(a, "alpha")?)?,
        "step_order" => extra = json!({ "ids": d.step_order(page()?, &ids()?, arg(a, "front")?)? }),
        "order" => d.order(page()?, &ids()?, arg(a, "front")?)?,
        "clip_objects" => d.clip_objects(page()?, &ids()?, &arg::<Shape>(a, "shape")?)?,
        "unclip_objects" => extra = json!({ "left": d.unclip_objects(page()?, &ids()?)? }),
        "crop_object" => d.crop_object(page()?, id()?, arg::<Rect>(a, "keep")?)?,
        "replace_picture" => {
            let copy = arg::<Option<PathBuf>>(a, "copy")?;
            let data = match (arg::<Option<String>>(a, "data")?, &copy) {
                (Some(b64), _) => BASE64_STANDARD.decode(b64)?,
                (_, Some(c)) => outside::data(c).context("The picture is no longer watched.")?,
                _ => std::fs::read(arg::<PathBuf>(a, "path")?).context("Could not read the picture")?,
            };
            d.replace_picture(page()?, id()?, &data)?;
            if copy.is_some() {
                extra = json!({ "mark": d.picture_mark(page()?, id()?)? });
            }
        }
        "delete_things" => d.delete_things(page()?, &ids()?, &texts()?)?,
        "move_clip" => d.move_clip(page()?, id()?, arg(a, "to")?)?,
        "paste" => {
            let c = COPIED.with(|x| x.borrow().clone());
            extra = json!({ "at": d.paste(page()?, &c, arg(a, "dx")?, arg(a, "dy")?)? });
        }
        // What was copied before stays as it is.
        "duplicate" => {
            let c = d.copy_objects(page()?, &ids()?, &texts()?)?;
            extra = json!({ "at": d.paste(page()?, &c, arg(a, "dx")?, arg(a, "dy")?)? });
        }
        "add_shape" => d.add_shape(page()?, &arg::<Shape>(a, "shape")?, arg(a, "alpha")?)?,
        "set_shape" => d.set_shape(page()?, id()?, &arg::<Shape>(a, "shape")?, arg(a, "alpha")?)?,
        "replace_found" => extra = json!({ "count": d.replace(&arg::<Query>(a, "query")?, &arg::<String>(a, "with")?, arg(a, "only")?)? }),
        _ => return Ok(None),
    }
    // Part of the change before it, so that one undo takes back both.
    if arg::<Option<bool>>(a, "join")? == Some(true) {
        d.join_last();
    }
    Ok(Some(Done::Changed(extra)))
}

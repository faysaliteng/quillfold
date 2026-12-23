//! The look of comments, several at once, groups and copies. And what links open and how they look.
use super::Done::{self, Changed, Told};
use crate::arg;
use anyhow::{Context, Result};
use engine::*;
use serde::Serialize;
use serde_json::{json, Value};
use std::cell::RefCell;

thread_local! {
    /// The comments that were copied last. The engine has only one thread.
    static COPIED: RefCell<CopiedNotes> = RefCell::default();
}

fn told(v: impl Serialize) -> Result<Option<Done>> {
    Ok(Some(Told(serde_json::to_value(v)?)))
}

pub fn run(_: &Engine, d: &mut Doc, cmd: &str, a: &Value) -> Result<Option<Done>> {
    let page = || arg::<usize>(a, "page");
    let id = || arg::<usize>(a, "id");
    let ids = || arg::<Vec<usize>>(a, "ids");
    let steps = || arg::<Vec<Target>>(a, "steps");
    let mut extra = Value::Null;
    match cmd {
        "looks" => return told(d.looks(page()?, &ids()?)?),
        "set_looks" => d.set_looks(page()?, &ids()?, &arg(a, "look")?)?,
        "add_line" => d.add_line(page()?, &arg::<Straight>(a, "line")?)?,
        "marked" => return told(d.covered(page()?, id()?)?),
        "set_marked" => d.set_marked(page()?, id()?, &arg::<Vec<Rect>>(a, "rects")?)?,
        "move_annots" => d.move_annots(page()?, &arg::<Vec<Shifted>>(a, "all")?, &arg::<String>(a, "label")?)?,
        "delete_annots" => d.delete_annots(page()?, &ids()?)?,
        "group_annots" => d.group_annots(page()?, &ids()?)?,
        "ungroup_annots" => d.ungroup_annots(page()?, id()?)?,
        "copy_annots" => {
            let c = d.copy_annots(page()?, &ids()?)?;
            let n = c.len();
            COPIED.with(|x| *x.borrow_mut() = c);
            return told(json!({ "count": n }));
        }
        "copied_annots" => return told(COPIED.with(|x| json!({ "count": x.borrow().len(), "area": x.borrow().area }))),
        "paste_annots" => {
            let c = COPIED.with(|x| x.borrow().clone());
            extra = json!({ "ids": d.paste_annots(page()?, &c, arg(a, "dx")?, arg(a, "dy")?)? });
        }

        "cross_refs" => return told(d.cross_refs(page()?)?),
        "tape_sums" => return told(arg::<Tape>(a, "tape")?.sums()),
        "tape" => return told(d.tape(page()?, id()?)?),
        "add_tape" => drop(d.add_tape(page()?, arg(a, "at")?, &arg(a, "tape")?)?),
        "set_tape" => drop(d.set_tape(page()?, id()?, &arg(a, "tape")?)?),

        "link_about" => return told(d.link_about(page()?, id()?)?),
        "add_link_with" => d.add_link_with(page()?, &arg::<Vec<Rect>>(a, "parts")?, &steps()?, arg::<Option<LinkFrame>>(a, "frame")?.as_ref())?,
        "set_link_steps" => d.set_link_steps(page()?, id()?, &steps()?)?,
        "set_link_frame" => d.set_link_frame(page()?, &ids()?, &arg(a, "frame")?)?,
        "linked_file" => {
            let p = d.linked_file(&arg::<String>(a, "file")?);
            return told(json!({ "path": p.to_str().context("This file name cannot be used.")?, "there": p.is_file() }));
        }
        "like_samples" => return told(like_samples(&arg::<Vec<Passage>>(a, "all")?, &arg::<Vec<TextSample>>(a, "samples")?, &arg::<Vec<String>>(a, "without")?)),
        _ => return Ok(None),
    }
    if arg::<Option<bool>>(a, "join")? == Some(true) {
        d.join_last();
    }
    Ok(Some(Changed(extra)))
}

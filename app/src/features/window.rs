//! What the panels and the view need: layers, named places, tags, how pages appear, and the files of a folder.
use super::Done::{self, Changed, Told};
use crate::arg;
use anyhow::{Context, Result};
use engine::*;
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn told(v: impl Serialize) -> Result<Option<Done>> {
    Ok(Some(Told(serde_json::to_value(v)?)))
}

/// The PDFs in a folder, and below it if `deep`. The answer also says whether there were too many.
fn pdfs(folder: &Path, deep: bool) -> Result<(Vec<PathBuf>, bool)> {
    const MOST: usize = 5000;
    std::fs::read_dir(folder).with_context(|| format!("The folder {} could not be read.", folder.display()))?;
    let (mut out, mut todo) = (vec![], vec![folder.to_owned()]);
    while let Some(next) = todo.pop() {
        // A folder below that nobody may read is left out.
        let Ok(list) = std::fs::read_dir(next) else { continue };
        for e in list.flatten() {
            // Links are not followed, so that no folder comes twice.
            let (Ok(kind), path) = (e.file_type(), e.path()) else { continue };
            if e.file_name().to_string_lossy().starts_with('.') {
                continue;
            }
            if kind.is_dir() && deep {
                todo.push(path);
            } else if kind.is_file() && path.extension().is_some_and(|x| x.eq_ignore_ascii_case("pdf")) {
                out.push(path);
            }
        }
        if out.len() > MOST {
            out.truncate(MOST);
            return Ok((out, true));
        }
    }
    out.sort_by_cached_key(|p| p.to_string_lossy().to_lowercase());
    Ok((out, false))
}
/// Commands that need no document.
pub fn alone(cmd: &str, a: &Value) -> Result<Option<Value>> {
    if cmd != "pdfs_in" {
        return Ok(None);
    }
    let (files, more) = pdfs(&arg::<PathBuf>(a, "folder")?, arg(a, "deep")?)?;
    Ok(Some(json!({ "files": files, "more": more })))
}

pub fn run(_: &Engine, d: &mut Doc, cmd: &str, a: &Value) -> Result<Option<Done>> {
    let layer = || arg::<u32>(a, "layer");
    let layers = || arg::<Vec<u32>>(a, "layers");
    let page = || arg::<usize>(a, "page");
    let id = || arg::<usize>(a, "id");
    let mut extra = Value::Null;
    match cmd {
        "layers" => {
            let odd = d.check_layers()?;
            return told(json!({ "layers": d.layers()?, "odd": odd }));
        }
        "show_layers" => return told(d.show_layers(&layers()?, arg(a, "on")?)?),
        "reset_layers" => return told(d.reset_layers()?),
        "add_layer" => extra = json!({ "layer": d.add_layer(&arg::<String>(a, "name")?)? }),
        "set_layer" => d.set_layer(layer()?, &arg(a, "change")?)?,
        "delete_layer" => drop(d.delete_layer(layer()?, arg(a, "content")?)?),
        "merge_layers" => d.merge_layers(&layers()?, arg(a, "into")?)?,
        "flatten_layers" => drop(d.flatten_layers()?),
        "put_on_layer" => d.put_on_layer(arg(a, "page")?, &arg::<Vec<usize>>(a, "ids")?, layer()?)?,

        "places" => return told(d.places()?),
        "add_place" => d.add_place(&arg::<String>(a, "name")?, arg(a, "to")?)?,
        "aim_place" => d.aim_place(id()?, arg(a, "to")?)?,
        "rename_place" => d.rename_place(id()?, &arg::<String>(a, "name")?)?,
        "delete_place" => d.delete_place(id()?)?,

        "tag_tree" => return told(json!({ "tags": d.tag_tree()?, "kinds": TAG_KINDS[..] })),
        "tag_page" => return told(d.tag_page(page()?)?),
        "set_tag" => d.set_tag(arg(a, "tag")?, &arg(a, "change")?)?,
        "move_tag" => d.move_tag(arg(a, "tag")?, arg(a, "up")?, arg(a, "at")?)?,

        "turns" => return told(d.turns()?),
        "set_turns" => d.set_turns(&arg::<Vec<usize>>(a, "pages")?, &arg(a, "turn")?)?,
        "opening" => return told(d.opening()?),
        "content_box" => return told(d.content_box(page()?)?),
        _ => return Ok(None),
    }
    Ok(Some(Changed(extra)))
}

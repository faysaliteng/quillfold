//! Watermarks, headers, page numbers, cropping, splitting, compressing and cleaning up.
use super::Done::{self, Changed, Told};
use crate::arg;
use anyhow::{bail, Context, Result};
use base64::{prelude::BASE64_STANDARD, Engine as _};
use engine::{count_text, Doc, Engine, Level, Limits};
use serde::Serialize;
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};

/// A name that every system accepts, made from a title or the name of a file.
fn safe_name(name: &str) -> String {
    let plain: String = name.chars().map(|c| if c.is_control() || r#"\/:*?"<>|"#.contains(c) { ' ' } else { c }).collect();
    let mut short = String::new();
    // Systems allow 255 bytes, and a number and an ending have to fit too.
    for c in plain.split_whitespace().collect::<Vec<_>>().join(" ").chars() {
        if short.len() + c.len_utf8() > 180 {
            break;
        }
        short.push(c);
    }
    let short = short.trim_matches(['.', ' ']);
    let first = short.split('.').next().unwrap_or("").trim_end().to_uppercase();
    // Names of devices on Windows.
    let device = ["CON", "PRN", "AUX", "NUL"].contains(&&*first) || (first.len() == 4 && (first.starts_with("COM") || first.starts_with("LPT")) && first.ends_with(|c: char| c.is_ascii_digit()));
    if short.is_empty() { "File".into() } else if device { format!("{short}_") } else { short.into() }
}
/// Writes a new file into a folder, and never over one that is there. Returns its path.
pub(super) fn add_file(folder: &Path, name: &str, ending: &str, data: &[u8]) -> Result<PathBuf> {
    if !folder.is_dir() {
        bail!("The folder {} is not there.", folder.display());
    }
    let name = safe_name(name);
    for n in 1..10_000 {
        let path = folder.join(if n == 1 { format!("{name}.{ending}") } else { format!("{name} ({n}).{ending}") });
        match std::fs::OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut f) => {
                if let Err(e) = f.write_all(data) {
                    drop(f);
                    // Half a file helps nobody.
                    let _ = std::fs::remove_file(&path);
                    return Err(e).with_context(|| format!("Could not write {}", path.display()));
                }
                return Ok(path);
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e).with_context(|| format!("Could not write {}", path.display())),
        }
    }
    bail!("There are too many files with the name {name}.")
}
fn told(v: impl Serialize) -> Result<Option<Done>> {
    Ok(Some(Told(serde_json::to_value(v)?)))
}
fn changed(v: impl Serialize) -> Result<Option<Done>> {
    Ok(Some(Changed(serde_json::to_value(v)?)))
}
fn png_url((w, h, px): (u32, u32, Vec<u8>)) -> Result<String> {
    let mut out = std::io::Cursor::new(vec![]);
    let i = image::RgbaImage::from_raw(w, h, px).context("The preview could not be made.")?;
    image::DynamicImage::ImageRgba8(i).into_rgb8().write_to(&mut out, image::ImageFormat::Png)?;
    Ok(format!("data:image/png;base64,{}", BASE64_STANDARD.encode(out.into_inner())))
}

pub fn run(engine: &Engine, d: &mut Doc, cmd: &str, a: &Value) -> Result<Option<Done>> {
    let pages = || arg::<Vec<usize>>(a, "pages");
    let page = || arg::<usize>(a, "page");
    let replace = || Ok::<_, anyhow::Error>(arg::<Option<bool>>(a, "replace")?.unwrap_or(true));
    let picture = || arg::<Option<PathBuf>>(a, "picture")?.map(|p| std::fs::read(&p).with_context(|| format!("Could not read {}", p.display()))).transpose();
    let other = || engine.open(&arg::<PathBuf>(a, "path")?, arg::<Option<String>>(a, "password")?.as_deref());
    let add = |ending: &str, data: &[u8]| add_file(&arg::<PathBuf>(a, "folder")?, &arg::<String>(a, "name")?, ending, data);
    match cmd {
        "stamp" => changed(d.stamp(&pages()?, &arg(a, "stamp")?, picture()?.as_deref(), replace()?)?),
        "unstamp" => {
            let kinds = arg::<Vec<String>>(a, "kinds")?;
            changed(json!({ "count": d.unstamp(&kinds.iter().map(|k| &**k).collect::<Vec<_>>())? }))
        }
        "stamps" => told(d.stamps()?),
        "preview_stamp" => told(png_url(d.preview_stamp(page()?, arg(a, "width")?, &arg(a, "stamp")?, picture()?.as_deref(), replace()?, arg(a, "place")?)?)?),

        "crop_pages" => changed(d.crop_pages(&pages()?, arg(a, "cut")?)?),
        "uncrop_pages" => changed(json!({ "count": d.uncrop_pages(&pages()?)? })),
        "resize_pages" => changed(d.resize_pages(&pages()?, arg(a, "size")?, arg(a, "scale")?, arg(a, "turn")?)?),
        "flatten" => changed(json!({ "count": d.flatten(arg(a, "comments")?, arg(a, "fields")?)? })),

        "order_pages" => changed(d.order_pages(&arg::<Vec<usize>>(a, "order")?)?),
        "number_pages" => changed(d.number_pages(&pages()?, arg(a, "style")?, &arg::<String>(a, "prefix")?, arg(a, "start")?)?),
        "duplicate_pages" => changed(json!({ "count": d.duplicate_pages(&pages()?, arg(a, "at")?)? })),
        "replace_pages" => changed(d.replace_pages(&pages()?, &mut other()?, arg(a, "from")?)?),
        "interleave" => changed(json!({ "count": d.interleave(&other()?, arg(a, "backwards")?)? })),

        "chapters" => told(d.chapters()?),
        "piece_that_fits" => told(d.piece_that_fits(arg(a, "from")?, arg(a, "limit")?)?),
        "save_piece" => told(add("pdf", &d.piece(&pages()?)?)?),
        "save_copy" => told(add("pdf", &d.to_bytes()?)?),
        "save_page_picture" => {
            let quality = arg::<Option<u8>>(a, "quality")?;
            told(add(if quality.is_some() { "jpg" } else { "png" }, &d.page_picture(page()?, arg(a, "dpi")?, quality)?)?)
        }
        "all_pictures" => told(d.all_pictures(arg(a, "least")?)?),
        "save_picture" => {
            let (ending, data) = d.picture_file(arg(a, "k")?)?;
            told(add(ending, &data)?)
        }

        // One of the levels, or own numbers for each kind of picture.
        "shrink_start" => {
            let fonts = arg::<Option<bool>>(a, "fonts")?.unwrap_or(false);
            told(match arg::<Option<Limits>>(a, "own")? {
                Some(l) => d.shrink_with(l, fonts)?,
                None => d.shrink_with(arg::<Level>(a, "level")?, fonts)?,
            })
        }
        "shrink_step" => told(d.shrink_step()?),
        "shrink_stop" => {
            d.shrink_stop();
            told(())
        }
        "shrink_end" => changed(d.shrink_end()?),

        "facts" => told(d.facts()?),
        "set_props" => changed(d.set_props(&arg(a, "props")?)?),
        "hidden" => told(d.hidden()?),
        "clean" => changed(d.clean(&arg::<Vec<String>>(a, "kinds")?)?),
        "count" => told(d.count(page()?)?),
        "count_text" => told(count_text(&arg::<String>(a, "text")?)),
        _ => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_fit_every_system() {
        assert_eq!(safe_name(" Part 1: a/b\\c? \n"), "Part 1 a b c");
        assert_eq!((safe_name("..."), safe_name("nul"), safe_name("COM3.old"), safe_name("Company")), ("File".into(), "nul_".into(), "COM3.old_".into(), "Company".into()));
        assert!(safe_name(&"বাংলা".repeat(60)).len() <= 180);
    }

    #[test]
    fn files_are_never_written_over() {
        let dir = std::env::temp_dir().join(format!("quillfold-names-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = add_file(&dir, "A", "pdf", b"1").unwrap();
        let b = add_file(&dir, "A", "pdf", b"2").unwrap();
        assert!(a.ends_with("A.pdf") && b.ends_with("A (2).pdf") && std::fs::read(&a).unwrap() == b"1");
        assert!(add_file(&dir.join("none"), "A", "pdf", b"").is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

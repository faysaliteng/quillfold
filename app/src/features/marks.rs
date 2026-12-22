//! Bookmarks, links, attachments, stamps, measuring and comparing.
use super::Done::{self, Changed, Told};
use crate::arg;
use anyhow::{bail, Context, Result};
use base64::{prelude::BASE64_STANDARD, Engine as _};
use engine::*;
use serde::Serialize;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

fn told(v: impl Serialize) -> Result<Option<Done>> {
    Ok(Some(Told(serde_json::to_value(v)?)))
}

pub fn run(engine: &Engine, d: &mut Doc, cmd: &str, a: &Value) -> Result<Option<Done>> {
    let page = || arg::<usize>(a, "page");
    let pages = || arg::<Vec<usize>>(a, "pages");
    let id = || arg::<usize>(a, "id");
    let text = || arg::<String>(a, "text");
    let at = || arg::<(f32, f32)>(a, "at");
    let color = || arg::<[u8; 3]>(a, "color");
    let path = || arg::<PathBuf>(a, "path");
    let marks = |key: &str| arg::<Vec<usize>>(a, key);
    let read = |p: PathBuf| std::fs::read(&p).with_context(|| format!("Could not read {}", p.display()));
    let write = |data: &[u8]| -> Result<()> {
        let p = path()?;
        std::fs::write(&p, data).with_context(|| format!("Could not write {}", p.display()))
    };
    let cover = || Ok::<_, anyhow::Error>(arg::<Option<String>>(a, "cover")?.map(|c| BASE64_STANDARD.decode(c)).transpose()?);
    let mut extra = Value::Null;
    match cmd {
        "set_author" => {
            d.author = arg::<String>(a, "name")?.trim().into();
            return told(());
        }

        "bookmarks" => return told(d.bookmarks()?),
        "bookmark_place" => return told(d.bookmark_place(&marks("path")?)?),
        "passages" => return told(d.passages(page()?)?),
        "headings" => return told(headings(&arg::<Vec<Passage>>(a, "all")?)),
        "add_bookmark" => d.add_bookmark(&marks("up")?, arg(a, "at")?, &text()?, arg(a, "to")?)?,
        "rename_bookmark" => d.rename_bookmark(&marks("path")?, &text()?)?,
        "aim_bookmark" => d.aim_bookmark(&marks("path")?, arg(a, "to")?)?,
        "delete_bookmark" => d.delete_bookmark(&marks("path")?, arg(a, "all")?)?,
        "move_bookmark" => d.move_bookmark(&marks("path")?, &marks("up")?, arg(a, "at")?)?,
        "make_bookmarks" => d.make_bookmarks(&arg::<Vec<Heading>>(a, "items")?, arg(a, "replace")?)?,

        "links" => return told(d.links(page()?)?),
        "link_place" => return told(d.link_place(page()?, id()?)?),
        "addresses" => return told(d.addresses_in_text(page()?)?),
        "web_address" => return told(web_address(&text()?)?),
        "add_link" => d.add_link(page()?, &arg::<Vec<Rect>>(a, "parts")?, &arg(a, "to")?)?,
        "set_link" => d.set_link(page()?, id()?, &arg(a, "to")?)?,
        "move_link" => d.move_link(page()?, id()?, arg(a, "to")?)?,
        "delete_link" => d.delete_link(page()?, id()?)?,
        "delete_web_links" => extra = json!({ "count": d.delete_web_links(&pages()?)? }),
        "link_addresses" => extra = json!({ "count": d.link_addresses(&arg::<Vec<(usize, Vec<Address>)>>(a, "found")?)? }),

        "attachments" => return told(d.attachments()?),
        "attachment_risk" => return told(d.attachment(id()?)?.1),
        "save_attachment" => {
            write(&d.attachment(id()?)?.0)?;
            return told(());
        }
        // The path is called `file` here, because the window asks for a password when a `path` needs one.
        "add_attachment" | "pin_attachment" => {
            let file = arg::<PathBuf>(a, "file")?;
            let name = file.file_name().context("Choose a file.")?.to_string_lossy().into_owned();
            let data = read(file)?;
            if cmd == "add_attachment" { d.add_attachment(&name, &data, &text()?)? } else { d.pin_attachment(page()?, at()?, &name, &data, &text()?)? }
        }
        "delete_attachment" => d.delete_attachment(id()?)?,

        "articles" => return told(d.articles()?),
        "add_article" => extra = json!({ "id": d.add_article(arg(a, "first")?, &arg(a, "words")?)? }),
        "set_article" => d.set_article(id()?, &arg(a, "words")?)?,
        "delete_article" => d.delete_article(id()?)?,
        "add_article_box" => d.add_article_box(id()?, arg(a, "at")?, arg(a, "box")?)?,
        "move_article_box" => d.move_article_box(id()?, arg(a, "n")?, arg(a, "to")?)?,
        "order_article_box" => d.order_article_box(id()?, arg(a, "n")?, arg(a, "to")?)?,
        "delete_article_box" => d.delete_article_box(id()?, arg(a, "n")?)?,

        "media" => return told(d.media(page()?)?),
        "media_file" => return Ok(Some(Done::File(d.media_file(page()?, id()?)?))),
        "save_media" => {
            write(&d.media_file(page()?, id()?)?)?;
            return told(());
        }
        // A sound or video that is not in the document yet, to show it before it is added.
        "media_look" => return told(playable(&arg::<PathBuf>(a, "file")?)?),
        "media_bytes" => {
            let file = arg::<PathBuf>(a, "file")?;
            playable(&file)?;
            return Ok(Some(Done::File(read(file)?)));
        }
        "add_media" => {
            let file = arg::<PathBuf>(a, "file")?;
            playable(&file)?;
            let name = file.file_name().context("Choose a file.")?.to_string_lossy().into_owned();
            d.add_media(page()?, arg(a, "at")?, &name, &read(file)?, cover()?.as_deref(), &arg(a, "play")?)?
        }
        "set_media" => d.set_media(page()?, id()?, arg(a, "how")?, cover()?.as_deref(), &arg(a, "play")?)?,
        "move_media" => d.move_media(page()?, id()?, arg(a, "to")?)?,
        "delete_media" => d.delete_media(page()?, id()?)?,

        "stamp_picture" => {
            let (png, w, h) = stamp_picture(&read(path()?)?)?;
            return told(json!({ "image": BASE64_STANDARD.encode(png), "w": w, "h": h }));
        }
        "add_stamp" => extra = json!({ "rect": d.add_stamp(page()?, at()?, &arg::<Seal>(a, "stamp")?)? }),
        "add_picture_stamp" => extra = json!({ "rect": d.add_picture_stamp(page()?, at()?, arg(a, "width")?, &BASE64_STANDARD.decode(arg::<String>(a, "data")?)?)? }),
        "add_tick" => extra = json!({ "rect": d.add_tick(page()?, at()?, arg(a, "tick")?, arg(a, "size")?, color()?)? }),

        "textbox" => return told(d.textbox(page()?, id()?)?),
        "add_textbox" => extra = json!({ "rect": d.add_textbox(page()?, &arg::<TextBox>(a, "box")?)? }),
        "set_textbox" => extra = json!({ "rect": d.set_textbox(page()?, id()?, &arg::<TextBox>(a, "box")?)? }),
        "add_mark_shape" => d.add_mark_shape(page()?, &arg::<MarkShape>(a, "shape")?)?,
        "suggest_insert" => d.suggest_insert(page()?, at()?, arg(a, "tall")?, &text()?, color()?)?,
        "suggest_replace" => d.suggest_replace(page()?, &arg::<Vec<Rect>>(a, "rects")?, &text()?, color()?)?,
        "erase_ink" => extra = json!({ "count": d.erase_ink(page()?, &arg::<Vec<(f32, f32)>>(a, "along")?, arg(a, "radius")?)? }),
        "page_unit" => return told(d.page_unit(page()?)?),
        "add_measurement" => extra = json!({ "said": d.add_measurement(page()?, &arg::<Measurement>(a, "measurement")?)? }),

        "add_reply" => d.add_reply(page()?, id()?, &text()?)?,
        "set_state" => d.set_state(page()?, id()?, &arg::<String>(a, "state")?)?,
        "remarks" => return told(d.remarks(page()?)?),
        "save_remarks" => {
            write(&remarks_report(engine, &d.info().name, &arg::<Vec<Remark>>(a, "all")?, arg(a, "format")?)?)?;
            return told(());
        }
        "export_comments" => {
            let name = d.info().name;
            let (data, n) = d.export_comments(arg(a, "xfdf")?, &name)?;
            write(&data)?;
            return told(n);
        }
        "import_comments" => extra = serde_json::to_value(d.import_comments(&read(arg(a, "file")?)?)?)?,

        "paragraphs" => return told(d.paragraphs(page()?)?),
        "compare_paragraphs" => return told(compare_paragraphs(&arg::<Vec<Paragraph>>(a, "old")?, &arg::<Vec<Paragraph>>(a, "new")?, arg(a, "sizes")?)),
        "save_comparison" => {
            let names = arg::<(String, String)>(a, "names")?;
            write(&comparison_report(engine, (&names.0, &names.1), &arg(a, "result")?, &arg::<Vec<(usize, usize)>>(a, "looks")?, arg(a, "format")?)?)?;
            return told(());
        }
        _ => return Ok(None),
    }
    Ok(Some(Changed(extra)))
}

/// The kind of a sound or video file. An error if it is another one, or too large.
fn playable(file: &Path) -> Result<&'static str> {
    let kind = media_type(&file.to_string_lossy()).context(UNKNOWN_MEDIA)?;
    let size = std::fs::metadata(file).with_context(|| format!("Could not read {}", file.display()))?.len();
    if size > LARGEST_MEDIA as u64 {
        bail!(TOO_LARGE_MEDIA);
    }
    Ok(kind)
}

/// Commands that look at two open documents at once. None if it is another command.
pub fn run_pair(a: &mut Doc, b: &mut Doc, cmd: &str, args: &Value) -> Result<Option<Value>> {
    if cmd != "compare_looks" {
        return Ok(None);
    }
    let (p, q) = (arg::<usize>(args, "page")?, arg::<usize>(args, "other_page")?);
    if p >= a.page_count() || q >= b.page_count() {
        bail!("That page is not there.");
    }
    Ok(Some(serde_json::to_value(compare_looks(a, p, b, q)?)?))
}

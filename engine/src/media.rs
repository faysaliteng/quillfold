//! Sound and video that plays at a place on a page.
use crate::{annot_dict, attach::{called, embed, is_program, plain_name, runs, stream}, drawn::*, file::*, links::drop_from_page, lock, objects::Picture, Doc, Rect, Restyle};
use anyhow::{bail, Context, Result};
use lopdf::{dictionary, text_string, Dictionary, Document, Object, ObjectId};
use serde::{Deserialize, Serialize};

/// How it is played.
#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct Play {
    /// Buttons to pause and to go to another moment.
    pub controls: bool,
    /// Starts again at the end, until it is stopped.
    pub repeat: bool,
    /// From 0 to 100.
    pub volume: i64,
    /// What it is about, for those who cannot see or hear it.
    pub about: String,
}

#[derive(Serialize, Debug, Clone)]
pub struct Media {
    /// Its place among all comments, links and fields of the page.
    pub id: usize,
    pub rect: Rect,
    pub name: String,
    pub mime: String,
    pub video: bool,
    pub size: Option<usize>,
    pub play: Play,
    /// Whether the way of playing can be changed here.
    pub ours: bool,
}

/// The picture shown until it is played.
#[derive(Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Cover {
    /// As it was.
    Keep,
    /// A dark area with the name of the file.
    Plain,
    /// The picture that comes along.
    Picture,
}

pub const LARGEST_MEDIA: usize = 200 << 20;
pub const TOO_LARGE_MEDIA: &str = "This file is too large. A sound or video can have up to 200 MB.";
pub const UNKNOWN_MEDIA: &str = "This is not a kind of sound or video file that is known here.";
const KINDS: &[(&str, &str)] = &[
    ("mp4", "video/mp4"), ("m4v", "video/mp4"), ("mov", "video/quicktime"), ("webm", "video/webm"), ("mpg", "video/mpeg"), ("mpeg", "video/mpeg"), ("avi", "video/x-msvideo"), ("wmv", "video/x-ms-wmv"), ("mkv", "video/x-matroska"),
    ("mp3", "audio/mpeg"), ("m4a", "audio/mp4"), ("aac", "audio/aac"), ("wav", "audio/wav"), ("aif", "audio/aiff"), ("aiff", "audio/aiff"), ("ogg", "audio/ogg"), ("oga", "audio/ogg"), ("opus", "audio/ogg"), ("flac", "audio/flac"), ("wma", "audio/x-ms-wma"),
];

/// What a file holds, by the end of its name.
pub fn media_type(name: &str) -> Option<&'static str> {
    let end = name.rsplit_once('.')?.1.to_lowercase();
    KINDS.iter().find(|k| k.0 == end).map(|k| k.1)
}

/// The first part of a rendition that names a file.
fn clip<'a>(f: &'a Document, r: &'a Dictionary, depth: usize) -> Option<(&'a Dictionary, &'a Dictionary)> {
    if name(f, r, "S") == "SR" && depth < 8 {
        let all = get(f, r, "R")?.as_array().ok()?;
        return all.iter().filter_map(|o| f.dereference(o).ok()?.1.as_dict().ok()).find_map(|r| clip(f, r, depth + 1));
    }
    let c = dict(f, r, "C")?;
    dict(f, c, "D").map(|_| (r, c))
}
/// The action that plays something, if the annotation has one.
fn rendition<'a>(f: &'a Document, x: &'a Dictionary) -> Option<&'a Dictionary> {
    dict(f, x, "A").filter(|a| name(f, a, "S") == "Rendition")
}
/// The description of the file that an annotation plays.
fn source(f: &Document, x: &Dictionary) -> Option<Dictionary> {
    if name(f, x, "Subtype") == "Screen" {
        let (_, c) = clip(f, dict(f, rendition(f, x)?, "R")?, 0)?;
        let said = string(f, c, "CT").to_lowercase();
        return dict(f, c, "D").filter(|s| said.starts_with("video/") || said.starts_with("audio/") || media_type(&called(f, s)).is_some()).cloned();
    }
    if name(f, x, "Subtype") != "RichMedia" {
        return None;
    }
    let content = dict(f, x, "RichMediaContent")?;
    let assets: Vec<Dictionary> = list(f, dict(f, content, "Assets")?, "Names").chunks_exact(2).filter_map(|p| f.dereference(&p[1]).ok()?.1.as_dict().ok().cloned()).collect();
    assets.into_iter().find(|s| media_type(&called(f, s)).is_some())
}

/// The circle and triangle in the middle that say that something plays here.
fn sign(w: f32, h: f32, up: f32) -> String {
    let r = (w.min(h) * 0.22).clamp(4.0, 26.0);
    let (x, y, k) = (w / 2.0, h / 2.0 + up, r * 0.5523);
    let (l, t) = (x - r, y + r);
    format!(
        "q 0.08 0.10 0.12 rg 1 1 1 RG {:.2} w {l:.2} {y:.2} m {l:.2} {:.2} {:.2} {t:.2} {x:.2} {t:.2} c {:.2} {t:.2} {:.2} {:.2} {:.2} {y:.2} c {:.2} {:.2} {:.2} {:.2} {x:.2} {:.2} c {:.2} {:.2} {l:.2} {:.2} {l:.2} {y:.2} c h B 1 1 1 rg {:.2} {:.2} m {:.2} {y:.2} l {:.2} {:.2} l h f Q ",
        (r * 0.09).max(0.6), y + k, x - k, x + k, x + r, y + k, x + r, x + r, y - k, x + k, y - r, y - r, x - k, y - r, y - k, x - r * 0.32, y + r * 0.5, x + r * 0.56, x - r * 0.32, y - r * 0.5
    )
}
/// Draws the annotation: the picture as large as it fits, or the name of the file, and the sign to play.
fn look(f: &mut Document, frame: &Frame, cover: Option<(ObjectId, [f32; 4], bool)>) -> Object {
    let Rect { w, h, .. } = frame.rect;
    let mut ops = format!("0.13 0.16 0.19 rg 0 0 {w:.2} {h:.2} re f ");
    let mut parts = Dictionary::new();
    let mut up = 0.0;
    if let Some((id, [l, b, r, t], words)) = cover {
        let (pw, ph) = (r - l, t - b);
        let k = if words { ((w - 8.0) / pw).min(1.0) } else { (w / pw).min(h / ph) };
        let (x, y) = ((w - pw * k) / 2.0, if words { h / 2.0 - (h * 0.22).clamp(4.0, 26.0) - ph * k } else { (h - ph * k) / 2.0 });
        // Without room below the sign the name is left out.
        if !words || (y > 2.0 && k > 0.3) {
            ops += &format!("q {k:.4} 0 0 {k:.4} {:.3} {:.3} cm /{} Do Q ", x - l * k, y - b * k, if words { "Words" } else { "Cover" });
            up = if words { ph * k / 2.0 } else { 0.0 };
        }
        parts.set(if words { "Words" } else { "Cover" }, id);
    }
    ops += &sign(w, h, up);
    frame.picture(f, ops, dictionary! { "XObject" => parts })
}
/// The picture or the name in a drawing that was made here.
fn cover_of(f: &Document, x: &Dictionary) -> Option<(ObjectId, [f32; 4], bool)> {
    let form = dict(f, dict(f, x, "AP")?, "N")?;
    let parts = dict(f, dict(f, form, "Resources")?, "XObject")?;
    let (key, words) = if parts.has(b"Cover") { ("Cover", false) } else { ("Words", true) };
    let id = parts.get(key.as_bytes()).ok()?.as_reference().ok()?;
    let area: [f32; 4] = floats(f, dict(f, parts, key)?, "BBox").try_into().ok()?;
    Some((id, area, words))
}
/// The part of an annotation that says how to play.
fn playing(play: &Play) -> Dictionary {
    dictionary! { "BE" => dictionary! { "C" => play.controls, "V" => play.volume.clamp(0, 100), "RC" => if play.repeat { 0 } else { 1 }, "F" => 0 } }
}
fn play_of(f: &Document, x: &Dictionary) -> Play {
    let about = string(f, x, "Contents");
    let mut out = Play { controls: true, repeat: false, volume: 100, about };
    let Some((r, _)) = rendition(f, x).and_then(|a| clip(f, dict(f, a, "R")?, 0)) else { return out };
    // What must be done counts more than what would be nice.
    for b in ["BE", "MH"].iter().filter_map(|k| dict(f, dict(f, r, "P")?, k)) {
        let num = |k: &str| get(f, b, k).and_then(|o| o.as_float().ok());
        out.controls = get(f, b, "C").and_then(|o| o.as_bool().ok()).unwrap_or(out.controls);
        out.repeat = num("RC").map_or(out.repeat, |n| n == 0.0);
        out.volume = num("V").map_or(out.volume, |n| (n as i64).clamp(0, 100));
    }
    out
}

impl Doc {
    /// What plays on a page.
    pub fn media(&mut self, page: usize) -> Result<Vec<Media>> {
        let geo = self.geo(page)?;
        let f = Document::load_mem(&self.bytes()?).context("This file is damaged.")?;
        let p = f.page_iter().nth(page).context("That page is not there.")?;
        let mut out = vec![];
        for (id, a) in list(&f, f.get_dictionary(p)?, "Annots").iter().enumerate() {
            let Some(x) = f.dereference(a).ok().and_then(|o| o.1.as_dict().ok()) else { continue };
            let Some(s) = source(&f, x) else { continue };
            let &[a, b, c, d] = &floats(&f, x, "Rect")[..] else { continue };
            let name = called(&f, &s);
            let screen = crate::file::name(&f, x, "Subtype") == "Screen";
            let said = if screen { clip(&f, dict(&f, rendition(&f, x).unwrap(), "R").unwrap(), 0).map(|c| string(&f, c.1, "CT")).unwrap_or_default() } else { String::new() };
            let mime = if said.contains('/') { said.to_lowercase() } else { media_type(&name).unwrap_or("").into() };
            let size = stream(&f, &s).and_then(|s| dict(&f, &s.dict, "Params")?.get(b"Size").ok()?.as_i64().ok()).and_then(|n| usize::try_from(n).ok());
            out.push(Media { id, rect: geo.view_rect(a, b, c, d), video: !mime.starts_with("audio"), mime, name, size, play: play_of(&f, x), ours: screen && cover_of(&f, x).is_some() });
        }
        Ok(out)
    }
    /// The sound or video itself.
    pub fn media_file(&mut self, page: usize, id: usize) -> Result<Vec<u8>> {
        let (f, x) = self.annot_copy(page, id)?;
        let spec = source(&f, &x).context("Nothing plays here any more.")?;
        let s = stream(&f, &spec).context("This page only names a file, and does not contain it.")?;
        let data = s.get_plain_content().context("This file is packed in a way that cannot be read.")?;
        if is_program(&called(&f, &spec)) || runs(&data) {
            bail!("This is a program that pretends to be a sound or video. It is left alone.");
        }
        Ok(data)
    }
    pub fn add_media(&mut self, page: usize, at: Rect, file: &str, data: &[u8], cover: Option<&[u8]>, play: &Play) -> Result<()> {
        let file = plain_name(file);
        let mime = media_type(&file).context(UNKNOWN_MEDIA)?;
        if data.is_empty() {
            bail!("This file is empty.");
        }
        if data.len() > LARGEST_MEDIA {
            bail!(TOO_LARGE_MEDIA);
        }
        let cover = self.cover(cover, &file)?;
        self.change("Add audio or video", lock::MODIFY, |d| {
            let geo = d.geo(page)?;
            let (pw, ph) = geo.size();
            if !(at.w >= 8.0 && at.h >= 8.0) {
                bail!("This area is too small.");
            }
            let (w, h) = (at.w.min(pw), at.h.min(ph));
            let frame = Frame { rect: Rect { x: at.x.clamp(0.0, pw - w), y: at.y.clamp(0.0, ph - h), w, h }, geo };
            d.surgery(|f| {
                let spec = embed(f, &file, data, &play.about);
                // Without leave to write a passing copy, other programs refuse to play it.
                let clip = dictionary! { "Type" => "MediaClip", "S" => "MCD", "N" => text_string(&file), "CT" => Object::string_literal(mime), "D" => spec, "P" => dictionary! { "TF" => Object::string_literal("TEMPACCESS") } };
                let shown = dictionary! { "Type" => "Rendition", "S" => "MR", "N" => text_string(&file), "C" => clip, "P" => playing(play) };
                let id = cover.put(f)?;
                let picture = look(f, &frame, Some(id));
                let x = dictionary! {
                    "Subtype" => "Screen", "Rect" => frame.place(), "T" => text_string(&file), "F" => 4, "AP" => picture,
                    "NM" => Object::string_literal(fresh_name()), "M" => Object::string_literal(now()), "Contents" => text_string(play.about.trim())
                };
                let r = hang(f, page, x)?;
                let shown = f.add_object(shown);
                f.get_dictionary_mut(r)?.set("A", dictionary! { "Type" => "Action", "S" => "Rendition", "OP" => 0, "AN" => r, "R" => shown });
                Ok(())
            })
        })
    }
    /// Changes how something is played and what is shown before.
    pub fn set_media(&mut self, page: usize, id: usize, how: Cover, cover: Option<&[u8]>, play: &Play) -> Result<()> {
        let (f, x) = self.annot_copy(page, id)?;
        let spec = source(&f, &x).context("Nothing plays here any more.")?;
        if cover_of(&f, &x).is_none() {
            bail!("This was made by another program in a way that cannot be changed here.");
        }
        let new = match how {
            Cover::Keep => None,
            Cover::Plain => Some(self.cover(None, &called(&f, &spec))?),
            Cover::Picture => Some(self.cover(Some(cover.context("Choose a picture.")?), "")?),
        };
        self.change("Change audio or video", lock::MODIFY, |d| {
            let geo = d.geo(page)?;
            d.surgery(|f| {
                let frame = framed(f, page, id, geo)?;
                let new = match new {
                    Some(c) => Some(c.put(f)?),
                    None => {
                        let x = annot_dict(f, page, id)?.clone();
                        cover_of(f, &x)
                    }
                };
                let picture = look(f, &frame, new);
                let x = annot_dict(f, page, id)?.clone();
                let mut act = rendition(f, &x).context("Nothing plays here any more.")?.clone();
                own(f, &mut act, "R").set("P", playing(play));
                let x = annot_dict(f, page, id)?;
                x.set("A", act);
                x.set("AP", picture);
                x.set("Contents", text_string(play.about.trim()));
                x.set("M", Object::string_literal(now()));
                Ok(())
            })
        })
    }
    pub fn move_media(&mut self, page: usize, id: usize, to: Rect) -> Result<()> {
        self.change("Move audio or video", lock::MODIFY, |d| {
            let geo = d.geo(page)?;
            d.surgery(|f| {
                let x = annot_dict(f, page, id)?.clone();
                source(f, &x).context("Nothing plays here any more.")?;
                let frame = Frame { rect: to, geo };
                // A drawing of another program stretches with its area.
                let picture = cover_of(f, &x).map(|c| look(f, &frame, Some(c)));
                let x = annot_dict(f, page, id)?;
                x.set("Rect", frame.place());
                if let Some(p) = picture {
                    x.set("AP", p);
                }
                Ok(())
            })
        })
    }
    pub fn delete_media(&mut self, page: usize, id: usize) -> Result<()> {
        self.change("Remove audio or video", lock::MODIFY, |d| {
            d.surgery(|f| {
                let x = annot_dict(f, page, id)?.clone();
                source(f, &x).context("Nothing plays here any more.")?;
                drop_from_page(f, page, id)
            })?;
            // Nothing of the file stays behind when the document is saved.
            d.scrub = true;
            Ok(())
        })
    }
    /// Draws the picture that is shown before playing, or the name of the file.
    fn cover(&mut self, picture: Option<&[u8]>, file: &str) -> Result<Shown> {
        let Some(data) = picture else {
            let style = Restyle { size: Some(9.0), color: Some([225, 230, 235]), ..Restyle::default() };
            let drawn = self.words(file, 2000.0, &style)?;
            return Ok(Shown { drawn, words: true });
        };
        let pic = Picture::read(data)?;
        let k = (720.0 / pic.w.max(pic.h)).min(1.0);
        let whole = Rect { x: 0.0, y: 0.0, w: pic.w * k, h: pic.h * k };
        let mut t = self.blank_sheet(whole.w, whole.h)?;
        t.place(0, &pic, whole)?;
        Ok(Shown { drawn: Drawn::of(&mut t, whole)?, words: false })
    }
}
/// Where an annotation is.
fn framed(f: &mut Document, page: usize, id: usize, geo: crate::Geo) -> Result<Frame> {
    let x = annot_dict(f, page, id)?.clone();
    let &[a, b, c, d] = &floats(f, &x, "Rect")[..] else { bail!("The area of this comment is damaged.") };
    Ok(Frame { rect: geo.view_rect(a, b, c, d), geo })
}

struct Shown {
    drawn: Drawn,
    words: bool,
}
impl Shown {
    fn put(self, f: &mut Document) -> Result<(ObjectId, [f32; 4], bool)> {
        let id = self.drawn.put(f)?;
        let area = floats(f, &f.get_object(id)?.as_stream()?.dict, "BBox").try_into().ok().context("The drawing could not be made.")?;
        Ok((id, area, self.words))
    }
}

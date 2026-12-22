//! Files that are attached to a document, or to a place on one of its pages.
use crate::{drawn::*, file::*, links::drop_from_page, lock, Doc, NewFile, Rect};
use anyhow::{Context, Result};
use lopdf::{dictionary, text_string, Dictionary, Document, Object, ObjectId, Stream};
use serde::Serialize;

#[derive(Serialize, Debug, Clone)]
pub struct Attachment {
    pub id: usize,
    /// Only the name, without a folder and without signs that could disguise it.
    pub name: String,
    pub size: Option<usize>,
    pub note: String,
    /// When the file was changed last, as PDF writes it.
    pub date: String,
    /// The page it is pinned to. The others belong to the whole document.
    pub page: Option<usize>,
    /// Its name says that it can run as a program.
    pub program: bool,
}

/// Where an attachment is in the file.
enum Seat {
    /// Number in the list of the document.
    Listed(usize),
    /// Page, and number of the annotation.
    Pinned(usize, usize),
}

struct Entry {
    seat: Seat,
    spec: Dictionary,
}

const PROGRAMS: &[&str] = &[
    "exe", "msi", "msix", "msp", "bat", "cmd", "com", "scr", "pif", "cpl", "dll", "sys", "lnk", "url", "reg", "inf", "hta", "chm", "msc", "gadget", "application", "appref-ms", "js", "jse", "vbs", "vbe", "wsf", "wsh", "ps1",
    "psm1", "jar", "jnlp", "app", "dmg", "pkg", "mpkg", "command", "tool", "workflow", "action", "scpt", "applescript", "terminal", "webloc", "inetloc", "sh", "bash", "zsh", "csh", "ksh", "fish", "py", "pyw", "pl", "rb", "php", "desktop",
    "appimage", "deb", "rpm", "run", "apk", "iso", "img", "vhd", "vhdx", "docm", "dotm", "xlsm", "xltm", "xlam", "pptm", "potm", "ppsm", "ppam", "sldm", "html", "htm", "xhtml", "svg", "swf", "xll", "slk", "iqy", "settingcontent-ms", "library-ms", "one",
];

/// Whether a file with this name can run as a program.
pub fn is_program(name: &str) -> bool {
    let end = name.trim_end_matches(['.', ' ']).rsplit('.').next().unwrap_or("").to_lowercase();
    name.contains('.') && PROGRAMS.contains(&end.as_str())
}
/// Whether the contents are those of a program, whatever the name says.
pub(crate) fn runs(data: &[u8]) -> bool {
    [&b"MZ"[..], b"\x7fELF", b"#!", b"\xfe\xed\xfa\xce", b"\xfe\xed\xfa\xcf", b"\xce\xfa\xed\xfe", b"\xcf\xfa\xed\xfe", b"\xca\xfe\xba\xbe", b"L\0\0\0\x01\x14\x02"].iter().any(|m| data.starts_with(m))
}
/// A name that is safe to show and to save under.
pub(crate) fn plain_name(name: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or("");
    // Signs that turn the direction of writing can make "exe.pdf" out of "fdp.exe".
    let hidden = |c: char| c.is_control() || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}');
    let t: String = last.chars().filter(|c| !hidden(*c)).map(|c| if "<>:\"|?*".contains(c) { '_' } else { c }).collect();
    let t = t.trim_matches([' ', '.']).to_owned();
    if t.is_empty() { "attachment".into() } else { t }
}

fn entries(f: &Document) -> Vec<Entry> {
    let spec = |o: &Object| f.dereference(o).ok()?.1.as_dict().ok().cloned();
    let mut out: Vec<Entry> = listed(f).iter().enumerate().filter_map(|(i, p)| Some(Entry { seat: Seat::Listed(i), spec: spec(&p.1)? })).collect();
    for (page, p) in f.page_iter().enumerate() {
        let Ok(p) = f.get_dictionary(p) else { continue };
        for (i, a) in list(f, p, "Annots").iter().enumerate() {
            let Some(a) = spec(a).filter(|a| name(f, a, "Subtype") == "FileAttachment") else { continue };
            if let Some(s) = dict(f, &a, "FS") {
                out.push(Entry { seat: Seat::Pinned(page, i), spec: s.clone() });
            }
        }
    }
    out
}
/// Which file in the list of the document this attachment is.
pub(crate) fn seat(f: &Document, id: usize) -> Option<usize> {
    match entries(f).get(id)?.seat {
        Seat::Listed(i) => Some(i),
        _ => None,
    }
}
/// The names and files in the list of the document.
pub(crate) fn listed(f: &Document) -> Vec<(Object, Object)> {
    fn walk(f: &Document, x: &Dictionary, seen: &mut Ids, out: &mut Vec<(Object, Object)>) {
        out.extend(list(f, x, "Names").chunks_exact(2).map(|p| (p[0].clone(), p[1].clone())));
        for k in refs(f, x, "Kids") {
            if seen.insert(k) {
                if let Ok(x) = f.get_dictionary(k) {
                    walk(f, x, seen, out);
                }
            }
        }
    }
    let mut out = vec![];
    if let Some(x) = f.catalog().ok().and_then(|c| dict(f, dict(f, c, "Names")?, "EmbeddedFiles")) {
        walk(f, x, &mut Ids::new(), &mut out);
    }
    out
}
pub(crate) fn set_listed(f: &mut Document, all: Vec<(Object, Object)>) -> Result<()> {
    let c = f.catalog()?.clone();
    let mut names = dict(f, &c, "Names").cloned().unwrap_or_default();
    if all.is_empty() {
        names.remove(b"EmbeddedFiles");
    } else {
        let id = f.add_object(dictionary! { "Names" => all.into_iter().flat_map(|(a, b)| [a, b]).collect::<Vec<_>>() });
        names.set("EmbeddedFiles", id);
    }
    let c = f.catalog_mut()?;
    if names.is_empty() { drop(c.remove(b"Names")) } else { c.set("Names", names) }
    Ok(())
}
pub(crate) fn stream<'a>(f: &'a Document, spec: &Dictionary) -> Option<&'a Stream> {
    let ef = dict(f, spec, "EF")?.clone();
    ["UF", "F", "Unix", "Mac", "DOS"].iter().find_map(|k| f.get_object(ef.get(k.as_bytes()).ok()?.as_reference().ok()?).ok()?.as_stream().ok())
}
pub(crate) fn called(f: &Document, spec: &Dictionary) -> String {
    let n = ["UF", "F", "Unix", "Mac", "DOS"].iter().map(|k| string(f, spec, k)).find(|n| !n.is_empty());
    plain_name(&n.unwrap_or_default())
}

impl Doc {
    pub fn attachments(&mut self) -> Result<Vec<Attachment>> {
        let f = Document::load_mem(&self.bytes()?).context("The attachments of this file could not be read.")?;
        Ok(entries(&f)
            .iter()
            .enumerate()
            .map(|(id, e)| {
                let name = called(&f, &e.spec);
                let size = stream(&f, &e.spec).and_then(|s| dict(&f, &s.dict, "Params")?.get(b"Size").ok()?.as_i64().ok()).and_then(|n| usize::try_from(n).ok());
                let date = stream(&f, &e.spec).and_then(|s| dict(&f, &s.dict, "Params")).map(|p| string(&f, p, "ModDate")).unwrap_or_default();
                Attachment { id, program: is_program(&name), name, size, date, note: string(&f, &e.spec, "Desc"), page: if let Seat::Pinned(p, _) = e.seat { Some(p) } else { None } }
            })
            .collect())
    }
    /// The contents of an attached file, and whether they are a program.
    pub fn attachment(&mut self, id: usize) -> Result<(Vec<u8>, bool)> {
        let f = Document::load_mem(&self.bytes()?).context("The attachments of this file could not be read.")?;
        let e = entries(&f).into_iter().nth(id).context("That attachment is no longer there.")?;
        let s = stream(&f, &e.spec).context("This attachment only names a file, and does not contain it.")?;
        let data = s.get_plain_content().context("This attachment is packed in a way that cannot be read.")?;
        let program = runs(&data) || is_program(&called(&f, &e.spec));
        Ok((data, program))
    }
    pub fn add_attachment(&mut self, name: &str, data: &[u8], note: &str) -> Result<()> {
        self.add_files(&[NewFile { name: name.into(), data: data.to_vec(), date: String::new(), note: note.into() }])
    }
    pub fn delete_attachment(&mut self, id: usize) -> Result<()> {
        self.change("Remove attachment", lock::MODIFY, |d| {
            d.surgery(|f| {
                let e = entries(f).into_iter().nth(id).context("That attachment is no longer there.")?;
                match e.seat {
                    Seat::Listed(i) => {
                        let mut all = listed(f);
                        let (_, gone) = all.remove(i);
                        set_listed(f, all)?;
                        if let Ok(r) = gone.as_reference() {
                            unlink(f, r)?;
                        }
                    }
                    Seat::Pinned(page, i) => drop_from_page(f, page, i)?,
                }
                Ok(())
            })?;
            // Nothing of the file stays behind when the document is saved.
            d.scrub = true;
            Ok(())
        })
    }
}

/// Puts a file into the list of the document.
pub(crate) fn attach(f: &mut Document, new: &NewFile) -> Result<()> {
    let name = plain_name(&new.name);
    let spec = embed_dated(f, &name, &new.data, &new.note, &new.date);
    let mut all = listed(f);
    let bytes = |o: &Object| f.dereference(o).ok().and_then(|o| o.1.as_str().ok()).map(<[u8]>::to_vec).unwrap_or_default();
    let used: Vec<Vec<u8>> = all.iter().map(|p| bytes(&p.0)).collect();
    // Names in the list have to differ. The file keeps its own one.
    let key = (1..).map(|n| if n == 1 { name.clone() } else { format!("{name} ({n})") }).map(|n| text_string(&n)).find(|k| !used.contains(&bytes(k))).unwrap();
    all.push((key, spec.into()));
    all.sort_by_key(|p| bytes(&p.0));
    set_listed(f, all)
}
/// Takes a file out of the list of files that belong to the document's contents.
fn unlink(f: &mut Document, spec: ObjectId) -> Result<()> {
    let c = f.catalog()?.clone();
    let left: Vec<Object> = list(f, &c, "AF").into_iter().filter(|o| o.as_reference().ok() != Some(spec)).collect();
    if c.has(b"AF") {
        let c = f.catalog_mut()?;
        if left.is_empty() { drop(c.remove(b"AF")) } else { c.set("AF", left) }
    }
    Ok(())
}

impl Doc {
    /// Pins a file to a place on a page. It shows there as a small paper clip.
    pub fn pin_attachment(&mut self, page: usize, at: (f32, f32), name: &str, data: &[u8], note: &str) -> Result<()> {
        let name = plain_name(name);
        self.change("Attach file", lock::COMMENT, |d| {
            let geo = d.geo(page)?;
            let (pw, ph) = geo.size();
            let (w, h) = (14.0, 20.0);
            let frame = Frame { rect: Rect { x: (at.0 - w / 2.0).clamp(0.0, (pw - w).max(0.0)), y: (at.1 - h / 2.0).clamp(0.0, (ph - h).max(0.0)), w, h }, geo };
            let clip = "0.10 0.35 0.45 RG 1.6 w 1 J 1 j 10.5 14 m 10.5 5.5 l 10.5 1 3.5 1 3.5 5.5 c 3.5 15.5 l 3.5 19.4 9 19.4 9 15.5 c 9 6.5 l 9 4.6 6 4.6 6 6.5 c 6 13.5 l S ";
            let said = if note.trim().is_empty() { name.clone() } else { note.trim().into() };
            let mut x = dictionary! { "Subtype" => "FileAttachment", "Name" => "Paperclip", "Rect" => frame.place(), "C" => color([25, 90, 115]), "Contents" => text_string(&said) };
            d.sign_off(&mut x, true);
            d.surgery(|f| {
                let spec = embed(f, &name, data, note);
                x.set("FS", spec);
                x.set("AP", frame.picture(f, clip.into(), Dictionary::new()));
                hang(f, page, x).map(|_| ())
            })
        })
    }
}

/// Puts a file into the document, and returns its description.
pub(crate) fn embed(f: &mut Document, name: &str, data: &[u8], note: &str) -> ObjectId {
    embed_dated(f, name, data, note, "")
}
fn embed_dated(f: &mut Document, name: &str, data: &[u8], note: &str, date: &str) -> ObjectId {
    let day = Object::string_literal(if date.is_empty() { now() } else { date.into() });
    let mut s = Stream::new(dictionary! { "Type" => "EmbeddedFile", "Params" => dictionary! { "Size" => data.len() as i64, "ModDate" => day } }, data.to_vec());
    let _ = s.compress();
    let s = f.add_object(s);
    let mut spec = dictionary! { "Type" => "Filespec", "F" => text_string(name), "UF" => text_string(name), "EF" => dictionary! { "F" => s, "UF" => s } };
    if !note.trim().is_empty() {
        spec.set("Desc", text_string(note.trim()));
    }
    f.add_object(spec)
}

//! Makes a copy of a file that keeps the rules of PDF/A. The document itself stays as it is.
use crate::append::sig_fields;
use crate::drawn::{now, reals, string};
use crate::file::*;
use crate::layers::Layers;
use crate::standard::{allowed_annot, filter_names, forbidden, good_profile, inline_dict, judge, known_op, spelled, Fault, Standard, BLENDS, FILTERS, INTENTS};
use crate::stamps::page_geo;
use crate::surgery::{num, page_bytes, resources, scan, sub};
use crate::usage::{lift_fonts, word, Follow, Seer};
use crate::walk::is_image;
use crate::{replace_file, typefaces, xmp, Doc, Engine, Rect, Word};
use anyhow::{bail, Context, Result};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream, Writer};
use serde::Serialize;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::Path;

/// Something that is different in the copy, in words for the person who saves it.
#[derive(Serialize, Clone, Debug)]
pub struct Note {
    pub text: String,
    pub pages: Vec<usize>,
}
#[derive(Serialize, Debug)]
pub struct Copy {
    /// What the copy leaves out or shows in another way.
    pub notes: Vec<Note>,
    /// Rules that the copy still breaks. It can only be saved if there are none.
    pub faults: Vec<Fault>,
}
/// The copy, while it is being made.
pub(crate) struct Work {
    rev: u64,
    level: Standard,
    pictures: HashMap<usize, Snapshot>,
    /// The finished file, and the document that it was made from.
    bytes: Vec<u8>,
    pair: Option<(Box<Doc>, Box<Doc>)>,
    sound: bool,
    /// Places where something was taken out, so that the pages differ there.
    bare: HashMap<usize, Vec<Rect>>,
    looked: BTreeSet<usize>,
    differ: BTreeSet<usize>,
}
/// A page as a picture, with its words.
struct Snapshot {
    size: (u32, u32),
    data: Vec<u8>,
    words: Vec<Word>,
}
/// Dots per inch of pages that become pictures: as sharp as print.
const DOTS: f32 = 300.0;
const CHANGED: &str = "The document has changed in the meantime. Start again.";

impl Doc {
    /// Begins a copy for archiving. The pages in `pictures` become pictures, which `archive_picture` takes one by one.
    pub fn archive_start(&mut self, level: Standard, pictures: &[usize]) -> Result<()> {
        self.may_copy()?;
        if !pictures.is_empty() {
            self.check(pictures)?;
        }
        self.work = Some(Work { rev: self.rev, level, pictures: HashMap::new(), bytes: vec![], pair: None, sound: false, bare: HashMap::new(), looked: BTreeSet::new(), differ: BTreeSet::new() });
        Ok(())
    }
    pub fn archive_stop(&mut self) {
        self.work = None;
    }
    fn at_work(&mut self) -> Result<&mut Work> {
        let rev = self.rev;
        self.work.as_mut().filter(|w| w.rev == rev).context(CHANGED)
    }
    pub fn archive_picture(&mut self, page: usize) -> Result<()> {
        self.at_work()?;
        self.check(&[page])?;
        let geo = self.geo(page)?;
        let (w, h) = geo.size();
        // Very large sheets get fewer dots, or their picture would fill the memory.
        let scale = (DOTS / 72.0).min((60_000_000.0 / (w * h)).sqrt());
        let (pw, ph, data) = self.render_untinted(page, scale)?;
        let mut words = vec![];
        for t in self.page_text(page)?.pieces() {
            let r = geo.view_rect(t.rect.0, t.rect.1, t.rect.2, t.rect.3);
            let text = t.text.trim();
            if text.is_empty() || r.w <= 0.0 || r.h <= 0.0 {
                continue;
            }
            let upright = r.h > 1.5 * r.w && text.chars().count() > 1;
            let (x, y, w, h, angle) = if upright { (r.x, r.y, r.h, r.w, 90.0) } else { (r.x, r.y + r.h, r.w, r.h, 0.0) };
            words.push(Word { text: text.into(), x, y, w, h, angle, sure: 100, blank: true });
        }
        self.at_work()?.pictures.insert(page, Snapshot { size: (pw, ph), data, words });
        Ok(())
    }
    /// Makes the copy and checks it.
    pub fn archive_build(&mut self) -> Result<Copy> {
        let level = self.at_work()?.level;
        let n = self.page_count();
        let engine = Engine { p: self.p, fonts: self.fonts.clone() };
        let mut before = engine.open_bytes(self.bytes()?.to_vec(), None)?;
        let mut f = before.parsed()?;
        let pages = flat_pages(&mut f, n)?;
        if let Some(form) = dict(&f, f.catalog()?, "AcroForm").filter(|a| a.has(b"XFA")) {
            if list(&f, form, "Fields").is_empty() {
                bail!("This is a form of a kind (XFA) that only its own program can show. It cannot be saved for archiving.");
            }
        }
        // Drawing a page makes PDFium add the pictures of comments and fields that have none.
        let bare: Vec<usize> = (0..n).filter(|&i| annots(&f, pages[i]).iter().any(|(_, a)| !a.has(b"AP") && !["Link", "Popup"].contains(&&*name(&f, a, "Subtype")))).collect();
        if !bare.is_empty() {
            for i in bare {
                before.render(i, 0.1, None)?;
            }
            before.raw.drop_pages();
            before.raw.clean = false;
            f = before.parsed()?;
        }
        let w = self.work.as_mut().context(CHANGED)?;
        let mut c = Convert { e: &engine, f, level, pages: vec![], notes: vec![], inks: HashMap::new(), print: None, screen: None, swaps: HashMap::new(), done: HashMap::new(), bare: HashMap::new() };
        c.pages = flat_pages(&mut c.f, n)?;
        c.all(&mut w.pictures)?;
        let bytes = write(&c.f, if level.first() { "1.4" } else { "1.7" })?;
        if let Some(p) = std::env::var_os("ARCH_DEBUG") { std::fs::write(p, &bytes)?; }
        let after = engine.open_bytes(bytes.clone(), None).context("The copy did not open again, so it was not made.")?;
        if after.page_count() != n {
            bail!("The copy did not open again with all of its pages, so it was not made.");
        }
        let faults = judge(&bytes, level)?;
        w.sound = faults.is_empty();
        w.bare = c.bare;
        w.bytes = bytes;
        w.pair = Some((Box::new(before), Box::new(after)));
        Ok(Copy { notes: c.notes, faults })
    }
    /// Compares a page of the copy with the document. False if it would look different.
    pub fn archive_look(&mut self, page: usize) -> Result<bool> {
        self.check(&[page])?;
        let w = self.at_work()?;
        let (before, after) = w.pair.as_mut().context(CHANGED)?;
        // A page that became a picture has its colours mixed at the edges, and was drawn by the same program.
        let same = w.pictures.contains_key(&page) || after.looks_like(before, page, w.bare.get(&page).map_or(&[], Vec::as_slice))?;
        w.looked.insert(page);
        if !same {
            w.differ.insert(page);
        }
        Ok(same)
    }
    /// Writes the copy. Only one that has passed the check, and of which every page looks as it did.
    pub fn archive_save(&mut self, path: &Path) -> Result<()> {
        if self.path.as_deref() == Some(path) {
            bail!("Choose another name, so that the document itself stays as it is.");
        }
        replace_file(path, &self.archive_bytes()?)?;
        self.work = None;
        Ok(())
    }
    /// The copy as bytes, if it has passed the check.
    pub fn archive_bytes(&mut self) -> Result<Vec<u8>> {
        let n = self.page_count();
        let w = self.at_work()?;
        if w.bytes.is_empty() || w.looked.len() < n {
            bail!("The copy is not finished.");
        }
        if !w.sound || !w.differ.is_empty() {
            bail!("The copy does not follow {} yet, so it was not saved.", w.level.name());
        }
        Ok(w.bytes.clone())
    }
    /// Puts the fonts into the file that it only names, where this computer has them with the same letters and widths.
    /// Returns the names of those that are still missing.
    pub fn embed_fonts(&mut self) -> Result<Vec<String>> {
        let n = self.page_count();
        let engine = Engine { p: self.p, fonts: self.fonts.clone() };
        let mut before = engine.open_bytes(self.bytes()?.to_vec(), None)?;
        self.change("Put fonts into the file", crate::lock::MODIFY, |d| {
            let (some, left) = d.surgery(|f| {
                let pages = flat_pages(f, n)?;
                lift_fonts(f);
                typefaces::embed_missing(&engine, f, &pages)
            })?;
            if !some {
                bail!("{}", if left.is_empty() { "All fonts are inside the file already.".to_owned() } else { format!("This computer does not have the same fonts: {}.", left.join(", ")) });
            }
            for i in 0..n {
                if !d.looks_like(&mut before, i, &[])? {
                    bail!("Page {} would look different with the fonts of this computer, so nothing was changed.", i + 1);
                }
            }
            Ok(left)
        })
    }
}

fn annots(f: &Document, page: ObjectId) -> Vec<(Option<ObjectId>, Dictionary)> {
    let Ok(p) = f.get_dictionary(page) else { return vec![] };
    list(f, p, "Annots").iter().map(|a| (a.as_reference().ok(), f.dereference(a).ok().and_then(|a| a.1.as_dict().ok()).cloned().unwrap_or_default())).collect()
}
fn packed(f: &mut Document, dict: Dictionary, data: Vec<u8>) -> ObjectId {
    let mut s = Stream::new(dict, data);
    let _ = s.compress();
    f.add_object(s)
}
/// Goes through all dictionaries, also those inside others.
fn each(o: &mut Object, change: &mut dyn FnMut(&mut Dictionary)) {
    match o {
        Object::Dictionary(x) => {
            change(x);
            x.iter_mut().for_each(|(_, o)| each(o, change));
        }
        Object::Stream(s) => {
            change(&mut s.dict);
            s.dict.iter_mut().for_each(|(_, o)| each(o, change));
        }
        Object::Array(a) => a.iter_mut().for_each(|o| each(o, change)),
        _ => {}
    }
}

struct Convert<'a> {
    e: &'a Engine,
    f: Document,
    level: Standard,
    pages: Vec<ObjectId>,
    notes: Vec<Note>,
    /// How each ink is described where it is met first.
    inks: HashMap<Vec<u8>, (Vec<u8>, Object)>,
    /// The profiles for print colours and for the whole file, once they are needed.
    print: Option<ObjectId>,
    screen: Option<ObjectId>,
    /// Colour spaces that were replaced already.
    swaps: HashMap<ObjectId, Object>,
    /// Streams whose content was tidied already, with the names that they use from outside.
    done: HashMap<ObjectId, ()>,
    bare: HashMap<usize, Vec<Rect>>,
}

impl Convert<'_> {
    fn note(&mut self, text: impl Into<String>, page: Option<usize>) {
        let text = text.into();
        match self.notes.iter_mut().find(|n| n.text == text) {
            Some(n) => {
                if let Some(p) = page.filter(|p| !n.pages.contains(p)) {
                    n.pages.push(p);
                }
            }
            None => self.notes.push(Note { text, pages: page.into_iter().collect() }),
        }
    }
    fn all(&mut self, pictures: &mut HashMap<usize, Snapshot>) -> Result<()> {
        self.actions();
        self.signatures()?;
        for i in 0..self.pages.len() {
            if let Some(p) = pictures.get_mut(&i) {
                self.picture_page(i, p)?;
            }
        }
        self.annotations()?;
        self.form()?;
        self.files()?;
        self.layers()?;
        self.catalog()?;
        lift_fonts(&mut self.f);
        for i in 0..self.pages.len() {
            self.page(i)?;
        }
        self.everywhere();
        let left = typefaces::settle(self.e, &mut self.f, &self.pages, self.level)?;
        for (text, pages) in left {
            for p in pages {
                self.note(text.clone(), Some(p));
            }
        }
        self.describe()?;
        self.f.prune_objects();
        self.f.renumber_objects();
        Ok(())
    }

    /// Takes out what runs by itself or starts something else.
    fn actions(&mut self) {
        let first = self.level.first();
        let bad: Ids = self.f.objects.iter().filter(|(_, o)| o.as_dict().is_ok_and(|x| forbidden(&self.f, x, first))).map(|(id, _)| *id).collect();
        let old = Document::new();
        let (mut scripts, mut others) = (0, 0);
        let mut count = |x: &Dictionary| if x.get(b"S").is_ok_and(|s| s.as_name().is_ok_and(|s| s == b"JavaScript")) { scripts += 1 } else { others += 1 };
        bad.iter().filter_map(|b| self.f.get_dictionary(*b).ok()).for_each(&mut count);
        for (id, o) in self.f.objects.iter_mut() {
            if bad.contains(id) {
                continue;
            }
            each(o, &mut |x| {
                let wrong = |o: &Object| match o {
                    Object::Reference(r) => bad.contains(r),
                    // Whatever stands inside has no references to its kind.
                    Object::Dictionary(x) => forbidden(&old, x, first),
                    _ => false,
                };
                let gone: Vec<Vec<u8>> = x.iter().filter(|(k, v)| !matches!(k.as_slice(), b"K" | b"P" | b"Parent") && wrong(v)).map(|(k, _)| k.clone()).collect();
                for k in gone {
                    if let Some(Object::Dictionary(x)) = x.remove(&k) {
                        count(&x);
                    }
                }
                if let Ok(Object::Array(next)) = x.get_mut(b"Next") {
                    next.retain(|o| !wrong(o));
                }
            });
        }
        // What is left of these only holds actions that are allowed, but they start by themselves.
        let fields: Ids = self.f.objects.iter().filter(|(_, o)| o.as_dict().is_ok_and(|x| x.has(b"AA"))).map(|(i, _)| *i).collect();
        for id in fields {
            if let Ok(x) = self.f.get_dictionary_mut(id) {
                x.remove(b"AA");
            }
        }
        if scripts > 0 {
            self.note("Scripts are left out. Fields that calculated something by script keep the values that they have now.", None);
        }
        if others > 0 {
            self.note("Links and buttons that start a program, a film, a sound or something in the form no longer do that.", None);
        }
    }

    fn signatures(&mut self) -> Result<()> {
        let mut some = false;
        for s in sig_fields(&self.f).into_iter().filter(|s| s.value.is_some()) {
            for id in s.widgets.into_iter().chain([s.id]) {
                some |= self.f.get_dictionary_mut(id)?.remove(b"V").is_some();
            }
        }
        if some {
            if let Some(mut form) = dict(&self.f, self.f.catalog()?, "AcroForm").cloned() {
                form.remove(b"SigFlags");
                self.f.catalog_mut()?.set("AcroForm", form);
            }
            self.note("The file is signed. The copy only shows how the signature looked, and is not signed itself. Keep the signed file too.", None);
        }
        self.f.catalog_mut()?.remove(b"Perms");
        Ok(())
    }

    /// Replaces a page by its picture, with its words behind it so that they can be found and copied.
    fn picture_page(&mut self, i: usize, p: &mut Snapshot) -> Result<()> {
        let id = self.pages[i];
        let g = page_geo(&self.f, id);
        let (w, h) = g.size();
        let image = crate::graphics::picture(&mut self.f, p.size.0, p.size.1, &std::mem::take(&mut p.data))?;
        let (o, x, y) = (g.page(0.0, h), g.page(w, h), g.page(0.0, 0.0));
        let m = [x.0 - o.0, x.1 - o.1, y.0 - o.0, y.1 - o.1, o.0, o.1].map(num).join(" ");
        let c = self.f.add_object(Stream::new(Dictionary::new(), format!("q {m} cm /Page Do Q\n").into_bytes()));
        let page = self.f.get_dictionary_mut(id)?;
        page.set("Contents", c);
        page.set("Resources", dictionary! { "XObject" => dictionary! { "Page" => image } });
        page.remove(b"Group");
        page.remove(b"StructParents");
        let font = crate::ocr::blank_font(&mut self.f)?;
        crate::ocr::lay_words(&mut self.f, id, &g, &p.words, font)?;
        // The picture shows the comments and the answers already. Links still work.
        let all = annots(&self.f, id);
        let links: Vec<bool> = all.iter().map(|a| name(&self.f, &a.1, "Subtype") == "Link").collect();
        let fields = all.iter().any(|a| name(&self.f, &a.1, "Subtype") == "Widget");
        let mut gone = Ids::new();
        drop_annots(&mut self.f, id, &|k| !links[k], &mut gone)?;
        self.forget(gone)?;
        self.note(if fields { "These pages become pictures. Their text can still be searched and copied, but their fields cannot be filled in any more." } else { "These pages become pictures. Their text can still be searched and copied." }, Some(i));
        Ok(())
    }
    fn forget(&mut self, mut gone: Ids) -> Result<()> {
        prune_fields(&mut self.f, &mut gone)?;
        prune_struct(&mut self.f, &mut gone, &Marks::new(), &HashMap::new())?;
        purge(&mut self.f, &gone);
        Ok(())
    }

    fn annotations(&mut self) -> Result<()> {
        let first = self.level.first();
        let three = self.level.part() == 3;
        let mut gone = Ids::new();
        for i in 0..self.pages.len() {
            let id = self.pages[i];
            // Those that stand in the list itself become objects, so that they can be changed one by one.
            let Ok(p) = self.f.get_dictionary(id) else { continue };
            let mut all = list(&self.f, p, "Annots");
            if all.is_empty() {
                self.f.get_dictionary_mut(id)?.remove(b"Annots");
                continue;
            }
            all.retain(|a| self.f.dereference(a).is_ok_and(|a| a.1.as_dict().is_ok()));
            for a in &mut all {
                if a.as_reference().is_err() {
                    *a = self.f.add_object(a.clone()).into();
                }
            }
            let ids: Vec<ObjectId> = all.iter().filter_map(|a| a.as_reference().ok()).collect();
            self.f.get_dictionary_mut(id)?.set("Annots", all);
            let mut out = vec![false; ids.len()];
            for (k, &a) in ids.iter().enumerate() {
                let x = self.f.get_dictionary(a)?.clone();
                let kind = name(&self.f, &x, "Subtype");
                let flags = get(&self.f, &x, "F").and_then(|f| f.as_i64().ok()).unwrap_or(0);
                if kind == "FileAttachment" && !three {
                    out[k] = true;
                    self.note(format!("Attached files are left out, because {} does not allow them. PDF/A-3b does.", self.level.name()), None);
                } else if !allowed_annot(&kind, first) {
                    out[k] = true;
                    self.note("Films, sounds, three-dimensional models and notes of kinds that are not allowed are left out.", Some(i));
                } else if flags & (2 | 32) != 0 && kind != "Popup" {
                    out[k] = true;
                    self.note("Notes and fields that are hidden are left out.", Some(i));
                } else {
                    self.annotation(i, a, x, &kind, flags)?;
                }
            }
            if out.contains(&true) {
                let g = page_geo(&self.f, id);
                for (_, &a) in out.iter().zip(&ids).filter(|o| *o.0) {
                    if let [l, b, r, t] = crate::drawn::floats(&self.f, self.f.get_dictionary(a)?, "Rect")[..] {
                        self.bare.entry(i).or_default().push(g.view_rect(l, b, r, t));
                    }
                }
                drop_annots(&mut self.f, id, &|k| out[k], &mut gone)?;
            }
        }
        if !gone.is_empty() {
            self.forget(gone)?;
        }
        Ok(())
    }
    fn annotation(&mut self, page: usize, id: ObjectId, mut x: Dictionary, kind: &str, flags: i64) -> Result<()> {
        let first = self.level.first();
        x.set("F", (flags | 4) & !(1 | 2 | 32 | 256));
        if first {
            // Its picture says how strong it is.
            x.remove(b"CA");
        }
        x.remove(b"AA");
        x.remove(b"PDFIUM_HasGeneratedAP");
        if kind == "Widget" && x.remove(b"A").is_some() {
            self.note("Buttons in the form no longer do anything when they are pressed.", None);
        }
        let mut up = x.clone();
        let mut sort = name(&self.f, &up, "FT");
        for _ in 0..32 {
            let Some(p) = dict(&self.f, &up, "Parent").filter(|_| sort.is_empty()).cloned() else { break };
            sort = name(&self.f, &p, "FT");
            up = p;
        }
        let ap = dict(&self.f, &x, "AP").cloned();
        let normal = ap.as_ref().and_then(|a| a.get(b"N").ok()).cloned();
        let button = kind == "Widget" && sort == "Btn";
        let is_stream = |f: &Document, o: &Object| f.dereference(o).is_ok_and(|o| o.1.as_stream().is_ok());
        let states = normal.as_ref().and_then(|n| self.f.dereference(n).ok()?.1.as_dict().ok()).cloned();
        let now = name(&self.f, &x, "AS");
        let new: Option<Object> = match (&normal, states) {
            (Some(n), _) if is_stream(&self.f, n) => Some(if button {
                x.set("AS", "Off");
                dictionary! { "Off" => n.clone() }.into()
            } else {
                n.clone()
            }),
            (_, Some(s)) if button => {
                let mut out = Dictionary::new();
                for (k, v) in s.iter() {
                    let v = if is_stream(&self.f, v) { v.clone() } else { self.nothing(&x).into() };
                    out.set(k.clone(), v);
                }
                if out.is_empty() {
                    out.set("Off", self.nothing(&x));
                }
                Some(out.into())
            }
            (_, Some(s)) => Some(s.get(now.as_bytes()).ok().filter(|o| is_stream(&self.f, o)).cloned().unwrap_or_else(|| self.nothing(&x).into())),
            _ if button => Some(dictionary! { "Off" => self.nothing(&x) }.into()),
            _ => None,
        };
        match new {
            Some(n) => x.set("AP", dictionary! { "N" => n }),
            None if kind == "Popup" || kind == "Link" => drop(x.remove(b"AP")),
            None => {
                if kind != "Widget" {
                    self.note("Notes without a picture of their own are not shown in the copy.", Some(page));
                }
                x.set("AP", dictionary! { "N" => self.nothing(&x) });
            }
        }
        self.f.objects.insert(id, x.into());
        Ok(())
    }
    /// An empty picture of the size of an annotation.
    fn nothing(&mut self, x: &Dictionary) -> ObjectId {
        let r = crate::drawn::floats(&self.f, x, "Rect");
        let (w, h) = if let [l, b, r, t] = r[..] { ((r - l).abs(), (t - b).abs()) } else { (0.0, 0.0) };
        self.f.add_object(Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => reals([0.0, 0.0, w.max(3.0), h.max(3.0)]), "Resources" => Dictionary::new() }, vec![]))
    }

    fn form(&mut self) -> Result<()> {
        let Some(mut form) = dict(&self.f, self.f.catalog()?, "AcroForm").cloned() else { return Ok(()) };
        form.remove(b"NeedAppearances");
        if form.remove(b"XFA").is_some() {
            self.note("The second version of the form (XFA) is left out. The usual fields stay.", None);
        }
        self.f.catalog_mut()?.set("AcroForm", form);
        Ok(())
    }

    fn files(&mut self) -> Result<()> {
        let three = self.level.part() == 3;
        let cat = self.f.catalog()?.clone();
        let mut names = dict(&self.f, &cat, "Names").cloned().unwrap_or_default();
        let specs: Vec<ObjectId> = self.f.objects.iter().filter(|(_, o)| o.as_dict().is_ok_and(|x| x.has(b"EF"))).map(|(i, _)| *i).collect();
        if !three {
            if names.remove(b"EmbeddedFiles").is_some() || !specs.is_empty() {
                self.note(format!("Attached files are left out, because {} does not allow them. PDF/A-3b does.", self.level.name()), None);
            }
            self.f.objects.values_mut().for_each(|o| each(o, &mut |x| {
                x.remove(b"EF");
                x.remove(b"RF");
                x.remove(b"AF");
            }));
        } else {
            for &id in &specs {
                let mut x = self.f.get_dictionary(id)?.clone();
                let called = Some(crate::attach::called(&self.f, &x)).filter(|n| !n.is_empty()).unwrap_or("file".into());
                x.set("Type", "Filespec");
                for k in ["F", "UF"] {
                    x.set(k, lopdf::text_string(&called));
                }
                if name(&self.f, &x, "AFRelationship").is_empty() {
                    x.set("AFRelationship", "Unspecified");
                }
                x.remove(b"RF");
                let held = dict(&self.f, &x, "EF").and_then(|e| e.get(b"F").or_else(|_| e.get(b"UF")).ok()?.as_reference().ok());
                if let Some(s) = held {
                    x.set("EF", dictionary! { "F" => s, "UF" => s });
                    if let Ok(Object::Stream(s)) = self.f.get_object_mut(s) {
                        let known = s.dict.get(b"Subtype").is_ok_and(|n| n.as_name().is_ok_and(|n| n.contains(&b'/')));
                        if !known {
                            s.dict.set("Subtype", Object::Name(mime(&called).into()));
                        }
                    }
                }
                self.f.objects.insert(id, x.into());
            }
            // Files without a place on a page belong to the whole document.
            if !specs.is_empty() {
                self.f.catalog_mut()?.set("AF", specs.iter().map(|&s| s.into()).collect::<Vec<Object>>());
            }
        }
        names.remove(b"JavaScript");
        names.remove(b"AlternatePresentations");
        names.remove(b"Renditions");
        let c = self.f.catalog_mut()?;
        if !three {
            c.remove(b"Collection");
        }
        if names.is_empty() { drop(c.remove(b"Names")) } else { c.set("Names", names) }
        Ok(())
    }

    fn layers(&mut self) -> Result<()> {
        let Some(mut oc) = dict(&self.f, self.f.catalog()?, "OCProperties").cloned() else { return Ok(()) };
        if self.level.first() {
            let l = Layers::of(&self.f);
            if !l.off.is_empty() {
                l.remove(&mut self.f, &self.pages)?;
                self.note("Layers that are switched off are left out. PDF/A-1b does not allow layers.", None);
            } else {
                self.note("The layers become one. PDF/A-1b does not allow layers.", None);
            }
            self.f.catalog_mut()?.remove(b"OCProperties");
            self.f.objects.values_mut().for_each(|o| each(o, &mut |x| drop(x.remove(b"OC"))));
            return Ok(());
        }
        let all = refs(&self.f, &oc, "OCGs");
        let mut used: HashSet<String> = HashSet::new();
        let mut tidy = |f: &Document, c: &mut Dictionary, usual: &str| {
            let had = Some(string(f, c, "Name")).filter(|n| !n.is_empty()).unwrap_or(usual.into());
            let title = (1..).map(|n| if n == 1 { had.clone() } else { format!("{had} {n}") }).find(|n| !used.contains(n)).unwrap();
            c.set("Name", lopdf::text_string(&title));
            used.insert(title);
            c.remove(b"AS");
            if let Some(Object::Array(order)) = get(f, c, "Order").cloned() {
                let mut seen = Ids::new();
                order.iter().for_each(|o| seen.extend(crate::append::reach(f, o)));
                let mut order = order;
                order.extend(all.iter().filter(|g| !seen.contains(g)).map(|&g| g.into()));
                c.set("Order", order);
            }
        };
        let mut d = dict(&self.f, &oc, "D").cloned().unwrap_or_default();
        tidy(&self.f, &mut d, "Layers");
        let mut configs = vec![];
        for c in list(&self.f, &oc, "Configs") {
            if let Some(mut c) = self.f.dereference(&c).ok().and_then(|c| c.1.as_dict().ok()).cloned() {
                tidy(&self.f, &mut c, "Layers");
                configs.push(c.into());
            }
        }
        oc.set("D", d);
        if !configs.is_empty() {
            oc.set("Configs", Object::Array(configs));
        }
        self.f.catalog_mut()?.set("OCProperties", oc);
        Ok(())
    }

    fn catalog(&mut self) -> Result<()> {
        let c = self.f.catalog_mut()?;
        for k in ["AA", "Requirements", "NeedsRendering", "Version", "Extensions", "Legal", "OutputIntents"] {
            c.remove(k.as_bytes());
        }
        let profile = self.screen()?;
        let intent = self.f.add_object(dictionary! {
            "Type" => "OutputIntent", "S" => "GTS_PDFA1", "OutputConditionIdentifier" => Object::string_literal("sRGB"), "Info" => Object::string_literal("sRGB colours (IEC 61966-2-1)"),
            "RegistryName" => Object::string_literal("http://www.color.org"), "DestOutputProfile" => profile
        });
        self.f.catalog_mut()?.set("OutputIntents", vec![intent.into()]);
        for i in 0..self.pages.len() {
            let p = self.f.get_dictionary_mut(self.pages[i])?;
            for k in ["AA", "PresSteps", "Thumb", "Trans", "Dur"] {
                p.remove(k.as_bytes());
            }
        }
        Ok(())
    }
    fn screen(&mut self) -> Result<ObjectId> {
        if self.screen.is_none() {
            self.screen = Some(packed(&mut self.f, dictionary! { "N" => 3, "Alternate" => "DeviceRGB" }, crate::icc::srgb()));
        }
        Ok(self.screen.unwrap())
    }
    fn print(&mut self) -> Result<Object> {
        if self.print.is_none() {
            let p = self.e.print_colours()?;
            self.print = Some(packed(&mut self.f, dictionary! { "N" => 4, "Alternate" => "DeviceCMYK" }, p));
        }
        Ok(vec!["ICCBased".into(), self.print.unwrap().into()].into())
    }

    /// The same colours, with a profile where they need one.
    fn space(&mut self, o: &Object, depth: usize) -> Result<Object> {
        let id = o.as_reference().ok();
        if let Some(s) = id.and_then(|i| self.swaps.get(&i)) {
            return Ok(s.clone());
        }
        let v = self.f.dereference(o)?.1.clone();
        let new = match &v {
            Object::Name(n) if matches!(n.as_slice(), b"DeviceCMYK" | b"CalCMYK" | b"CMYK") => self.print()?,
            Object::Array(a) if depth < 8 && !a.is_empty() => {
                let kind = self.f.dereference(&a[0])?.1.as_name().unwrap_or_default().to_vec();
                match kind.as_slice() {
                    b"DeviceCMYK" => self.print()?,
                    b"DeviceRGB" | b"DeviceGray" => Object::Name(kind),
                    b"ICCBased" => {
                        let s = a.get(1).and_then(|s| self.f.dereference(s).ok()?.1.as_stream().ok());
                        let n = s.and_then(|s| get(&self.f, &s.dict, "N")?.as_i64().ok()).unwrap_or(0);
                        if s.is_some_and(|s| good_profile(&s.get_plain_content().unwrap_or_else(|_| s.content.clone()), n, self.level.first(), false)) {
                            o.clone()
                        } else {
                            match n {
                                1 => "DeviceGray".into(),
                                3 => "DeviceRGB".into(),
                                4 => self.print()?,
                                _ => o.clone(),
                            }
                        }
                    }
                    b"Indexed" | b"I" | b"Pattern" if a.len() > 1 => {
                        let mut a = a.clone();
                        a[1] = self.space(&a[1], depth + 1)?;
                        a.into()
                    }
                    b"Separation" | b"DeviceN" if a.len() > 3 => {
                        let mut a = a.clone();
                        a[2] = self.space(&a[2], depth + 1)?;
                        if kind == b"DeviceN" {
                            if let Some(mut more) = a.get(4).and_then(|m| self.f.dereference(m).ok()?.1.as_dict().ok()).cloned() {
                                if let Some(all) = dict(&self.f, &more, "Colorants").cloned() {
                                    let mut out = Dictionary::new();
                                    for (k, v) in all.iter() {
                                        out.set(k.clone(), self.space(v, depth + 1)?);
                                    }
                                    more.set("Colorants", out);
                                }
                                a[4] = more.into();
                            }
                            a.into()
                        } else {
                            // One ink is described once, or programs would have to ask which description counts.
                            let ink = self.f.dereference(&a[1])?.1.as_name().unwrap_or_default().to_vec();
                            let mut how = vec![];
                            a[2..4].iter().for_each(|o| spelled(&self.f, o, &mut how, 0));
                            match self.inks.get(&ink) {
                                Some((h, o)) if *h == how => o.clone(),
                                Some(_) => a.into(),
                                None => {
                                    let o: Object = self.f.add_object(a).into();
                                    self.inks.insert(ink, (how, o.clone()));
                                    o
                                }
                            }
                        }
                    }
                    _ => o.clone(),
                }
            }
            _ => o.clone(),
        };
        // Large tables of colours stay objects of their own.
        let new = match (id, new) {
            (Some(_), Object::Array(a)) if a.len() > 2 => self.f.add_object(a).into(),
            (_, n) => n,
        };
        if let Some(i) = id {
            self.swaps.insert(i, new.clone());
        }
        Ok(new)
    }
    fn look(&mut self, g: &mut Dictionary) {
        for k in ["TR", "TR2", "HTP", "HT"] {
            g.remove(k.as_bytes());
        }
        let of = |f: &Document, g: &Dictionary, k: &str| get(f, g, k).map(|o| o.as_name().map(|n| String::from_utf8_lossy(n).into_owned()).unwrap_or_default());
        if of(&self.f, g, "RI").is_some_and(|n| !INTENTS.contains(&&*n)) {
            g.remove(b"RI");
        }
        if g.has(b"OPM") {
            g.set("OPM", 0);
        }
        if g.has(b"BM") {
            let all: Vec<String> = match get(&self.f, g, "BM") {
                Some(Object::Array(a)) => a.iter().filter_map(|n| Some(String::from_utf8_lossy(self.f.dereference(n).ok()?.1.as_name().ok()?).into_owned())).collect(),
                _ => of(&self.f, g, "BM").into_iter().collect(),
            };
            let one = all.iter().find(|b| BLENDS.contains(&&***b)).cloned().unwrap_or("Normal".into());
            g.set("BM", Object::Name(if self.level.first() { "Normal".into() } else { one.into_bytes() }));
        }
        if self.level.first() {
            for k in ["CA", "ca"] {
                if g.has(k.as_bytes()) {
                    g.set(k, 1);
                }
            }
            if g.has(b"SMask") {
                g.set("SMask", "None");
            }
        }
    }
    fn group(&mut self, x: &mut Dictionary) -> Result<()> {
        let Some(mut g) = dict(&self.f, x, "Group").cloned() else { return Ok(()) };
        if self.level.first() && name(&self.f, &g, "S") == "Transparency" {
            x.remove(b"Group");
        } else if g.has(b"CS") {
            let cs = g.get(b"CS")?.clone();
            let new = self.space(&cs, 0)?;
            // Colours are mixed as on a screen. A profile that only leads one way cannot mix.
            let print = matches!(&new, Object::Array(a) if a.get(1).is_some_and(|p| p.as_reference().ok() == self.print && self.print.is_some()));
            g.set("CS", if print { "DeviceRGB".into() } else { new });
            x.set("Group", g);
        }
        Ok(())
    }

    fn page(&mut self, i: usize) -> Result<()> {
        let id = self.pages[i];
        let mut p = self.f.get_dictionary(id)?.clone();
        self.group(&mut p)?;
        let (s, res) = (page_bytes(&self.f, id), resources(&self.f, id));
        let (new, res) = self.content(&s, &res, 0)?;
        if let Some(s) = new {
            let c = packed(&mut self.f, Dictionary::new(), s);
            p.set("Contents", c);
        } else if !p.has(b"Contents") {
            let c = self.f.add_object(Stream::new(Dictionary::new(), vec![]));
            p.set("Contents", c);
        }
        p.set("Resources", res);
        self.f.objects.insert(id, p.into());
        for (_, a) in annots(&self.f, id) {
            let Some(n) = dict(&self.f, &a, "AP").and_then(|a| a.get(b"N").ok()).cloned() else { continue };
            let all: Vec<Object> = match self.f.dereference(&n)?.1 {
                Object::Dictionary(x) => x.iter().map(|(_, o)| o.clone()).collect(),
                _ => vec![n],
            };
            for o in all {
                self.stream(&o, &Dictionary::new(), 0)?;
            }
        }
        Ok(())
    }
    /// Tidies a form, a pattern or a drawn letter in its place.
    fn stream(&mut self, o: &Object, up: &Dictionary, depth: usize) -> Result<()> {
        let Ok(id) = o.as_reference() else { return Ok(()) };
        let Ok(Object::Stream(s)) = self.f.get_object(id) else { return Ok(()) };
        if depth > 24 || self.done.insert(id, ()).is_some() {
            return Ok(());
        }
        let mut s = s.clone();
        for k in ["PS", "Ref", "OPI", "Subtype2"] {
            s.dict.remove(k.as_bytes());
        }
        self.group(&mut s.dict)?;
        let res = dict(&self.f, &s.dict, "Resources").cloned().unwrap_or_else(|| up.clone());
        if let Ok(data) = s.get_plain_content() {
            let (new, res) = self.content(&data, &res, depth + 1)?;
            s.dict.set("Resources", res);
            if let Some(new) = new {
                s.dict.remove(b"Filter");
                s.dict.remove(b"DecodeParms");
                s.set_content(new);
                let _ = s.compress();
            }
        }
        self.f.objects.insert(id, s.into());
        Ok(())
    }
    fn image(&mut self, id: ObjectId, depth: usize) -> Result<()> {
        if depth > 3 || self.done.insert(id, ()).is_some() {
            return Ok(());
        }
        let Ok(Object::Stream(s)) = self.f.get_object(id) else { return Ok(()) };
        let mut x = s.dict.clone();
        x.remove(b"Alternates");
        x.remove(b"OPI");
        x.remove(b"OC").filter(|_| !self.level.first()).into_iter().for_each(|o| x.set("OC", o));
        if x.has(b"Interpolate") {
            x.set("Interpolate", false);
        }
        if get(&self.f, &x, "Intent").is_some_and(|n| !n.as_name().is_ok_and(|n| INTENTS.iter().any(|i| i.as_bytes() == n))) {
            x.remove(b"Intent");
        }
        if self.level.first() {
            x.remove(b"SMask");
        }
        if let Ok(c) = x.get(b"ColorSpace").cloned() {
            let c = self.space(&c, 0)?;
            x.set("ColorSpace", c);
        }
        for k in ["SMask", "Mask"] {
            if let Ok(m) = x.get(k.as_bytes()).and_then(Object::as_reference) {
                self.image(m, depth + 1)?;
            }
        }
        if let Ok(Object::Stream(s)) = self.f.get_object_mut(id) {
            s.dict = x;
        }
        Ok(())
    }

    /// Tidies content. Returns it if it had to be changed, and a list of only the things that it uses.
    fn content(&mut self, s: &[u8], res: &Dictionary, depth: usize) -> Result<(Option<Vec<u8>>, Dictionary)> {
        const LISTS: [&str; 7] = ["XObject", "ExtGState", "Font", "Pattern", "Shading", "ColorSpace", "Properties"];
        let has: HashMap<&str, Dictionary> = LISTS.iter().map(|k| (*k, sub(&self.f, res, k.as_bytes()))).collect();
        let mut used: HashMap<&str, Dictionary> = LISTS.iter().map(|k| (*k, Dictionary::new())).collect();
        let first = self.level.first();
        let (mut out, mut at): (Vec<u8>, usize) = (vec![], 0);
        let mut print = false;
        let mut pictures = 0;
        let mut begun = None;
        for op in scan(s) {
            let mut with: Option<Vec<u8>> = None;
            let last = op.args.last().filter(|a| s[a.start] == b'/').map(|a| word(s, a));
            let (list, key) = match op.name.as_slice() {
                b"Do" => ("XObject", last),
                b"gs" => ("ExtGState", last),
                b"Tf" => ("Font", op.args.first().map(|a| word(s, a))),
                b"scn" | b"SCN" => ("Pattern", last),
                b"sh" => ("Shading", last),
                b"cs" | b"CS" => {
                    print |= last.as_deref() == Some(b"DeviceCMYK");
                    ("ColorSpace", last)
                }
                b"BDC" | b"DP" => ("Properties", last),
                b"k" | b"K" => {
                    print = true;
                    ("", None)
                }
                b"ri" if !last.as_ref().is_some_and(|n| INTENTS.iter().any(|i| i.as_bytes() == n)) => {
                    with = Some(vec![]);
                    ("", None)
                }
                b"BI" => {
                    begun = Some(op.all.start);
                    continue;
                }
                b"ID" => {
                    let from = begun.take().unwrap_or(op.all.start);
                    if let Some(o) = self.inline(s, &op, &has["ColorSpace"])? {
                        let n = (1..).map(|n| format!("Inline{n}")).find(|n| !has["XObject"].has(n.as_bytes()) && !used["XObject"].has(n.as_bytes())).unwrap();
                        used.get_mut("XObject").unwrap().set(n.clone(), o);
                        pictures += 1;
                        out.extend(&s[at..from]);
                        out.extend(format!("/{n} Do\n").bytes());
                        at = op.all.end;
                    } else {
                        let x = inline_dict(s, &op);
                        if let Some(Object::Name(n)) = get(&self.f, &x, "ColorSpace") {
                            print |= n == b"CMYK" || n == b"DeviceCMYK";
                            if let Ok(o) = has["ColorSpace"].get(n) {
                                let (n, o) = (n.clone(), o.clone());
                                let o = self.space(&o, 0)?;
                                used.get_mut("ColorSpace").unwrap().set(n, o);
                            }
                        }
                    }
                    continue;
                }
                n if !known_op(n) => {
                    with = Some(vec![]);
                    ("", None)
                }
                _ => ("", None),
            };
            if let Some(key) = key.filter(|_| !list.is_empty()) {
                match has[list].get(&key).ok().filter(|o| self.f.dereference(o).is_ok_and(|o| !o.1.is_null())).cloned() {
                    Some(o) if used[list].has(&key) => drop(o),
                    Some(o) => match self.thing(list, &o, res, depth)? {
                        Some(o) => used.get_mut(list).unwrap().set(key, o),
                        None => with = Some(vec![]),
                    },
                    // Nothing is drawn by a name that leads nowhere.
                    None if matches!(list, "XObject" | "ExtGState" | "Shading") => with = Some(vec![]),
                    None => {}
                }
            } else if with.is_none() {
                with = self.numbers(s, &op, first);
            }
            if let Some(w) = with {
                out.extend(&s[at..op.all.start]);
                out.extend(w);
                out.push(b' ');
                at = op.all.end;
            }
        }
        if print && !used["ColorSpace"].has(b"DefaultCMYK") {
            let p = self.print()?;
            used.get_mut("ColorSpace").unwrap().set("DefaultCMYK", p);
        }
        for k in ["DefaultGray", "DefaultRGB", "DefaultCMYK"] {
            if let (Ok(o), false) = (has["ColorSpace"].get(k.as_bytes()), used["ColorSpace"].has(k.as_bytes())) {
                let o = o.clone();
                let o = self.space(&o, 0)?;
                used.get_mut("ColorSpace").unwrap().set(k, o);
            }
        }
        let mut list = Dictionary::new();
        for k in LISTS {
            let u = used.remove(k).unwrap();
            if !u.is_empty() {
                list.set(k, u);
            }
        }
        if at == 0 && out.is_empty() && pictures == 0 {
            return Ok((None, list));
        }
        out.extend(&s[at..]);
        Ok((Some(out), list))
    }
    /// An instruction whose numbers or texts have to be written in another way.
    fn numbers(&self, s: &[u8], op: &crate::surgery::Op, first: bool) -> Option<Vec<u8>> {
        let mut out = vec![];
        let mut some = false;
        for a in &op.args {
            let t = &s[a.clone()];
            let mut new = None;
            if t[0] == b'<' && t.get(1) != Some(&b'<') && t.iter().filter(|c| c.is_ascii_hexdigit()).count() % 2 == 1 {
                new = Some([&t[..t.len() - 1], b"0>"].concat());
            } else if matches!(t[0], b'0'..=b'9' | b'-' | b'+' | b'.') {
                let v: f64 = std::str::from_utf8(t).ok().and_then(|t| t.parse().ok()).unwrap_or(0.0);
                let real = t.contains(&b'.');
                if first && real && v.abs() > 32767.0 || !real && v.abs() > 2147483647.0 {
                    new = Some(if v < 0.0 { b"-32767".to_vec() } else { b"32767".to_vec() });
                }
            }
            some |= new.is_some();
            out.extend(new.unwrap_or_else(|| t.to_vec()));
            out.push(b' ');
        }
        out.extend(&op.name);
        some.then_some(out)
    }
    /// A picture in the content becomes an object of its own if it is stored in a way that is not allowed there.
    fn inline(&mut self, s: &[u8], op: &crate::surgery::Op, spaces: &Dictionary) -> Result<Option<Object>> {
        let mut x = inline_dict(s, op);
        let on = |x: &Dictionary, k: &str| get(&self.f, x, k).and_then(|v| v.as_bool().ok()) == Some(true);
        let lzw = filter_names(&self.f, &x).iter().any(|f| !FILTERS.contains(&&**f));
        let bits = get(&self.f, &x, "BitsPerComponent").and_then(|v| v.as_i64().ok()) == Some(16);
        if !(lzw || on(&x, "Interpolate") || bits && self.level.first() || x.has(b"Intent")) {
            return Ok(None);
        }
        let full = |n: &[u8]| -> Vec<u8> {
            match n {
                b"AHx" => &b"ASCIIHexDecode"[..],
                b"A85" => b"ASCII85Decode",
                b"LZW" => b"LZWDecode",
                b"Fl" => b"FlateDecode",
                b"RL" => b"RunLengthDecode",
                b"CCF" => b"CCITTFaxDecode",
                b"DCT" => b"DCTDecode",
                n => n,
            }
            .to_vec()
        };
        match x.get_mut(b"Filter") {
            Ok(Object::Name(n)) => *n = full(n),
            Ok(Object::Array(a)) => a.iter_mut().for_each(|o| if let Object::Name(n) = o { *n = full(n) }),
            _ => {}
        }
        if let Ok(Object::Name(n)) = x.get(b"ColorSpace").cloned() {
            let o = match n.as_slice() {
                b"G" => "DeviceGray".into(),
                b"RGB" => "DeviceRGB".into(),
                b"CMYK" => "DeviceCMYK".into(),
                n => spaces.get(n).cloned().unwrap_or(Object::Name(n.to_vec())),
            };
            x.set("ColorSpace", o);
        }
        x.set("Type", "XObject");
        x.set("Subtype", "Image");
        // Between the word ID and the data is one blank, and one before the word EI.
        let all = &s[op.all.clone()];
        let from = op.args.last().map_or(0, |a| a.end - op.all.start);
        let Some(id) = all[from..].windows(2).position(|w| w == b"ID") else { return Ok(None) };
        let data = &all[from + id + 3..all.len().saturating_sub(3).max(from + id + 3)];
        let id = self.f.add_object(Stream::new(x, data.to_vec()));
        self.image(id, 0)?;
        Ok(Some(id.into()))
    }
    /// Something from a list of resources, tidied. None if it has to go.
    fn thing(&mut self, list: &str, o: &Object, res: &Dictionary, depth: usize) -> Result<Option<Object>> {
        let v = self.f.dereference(o)?.1.clone();
        Ok(Some(match list {
            "XObject" => {
                let Object::Stream(s) = &v else { return Ok(None) };
                if is_image(s) {
                    self.image(o.as_reference()?, 0)?;
                } else if name(&self.f, &s.dict, "Subtype") == "Form" {
                    self.stream(o, res, depth)?;
                } else {
                    return Ok(None);
                }
                o.clone()
            }
            "ExtGState" => {
                let Object::Dictionary(mut g) = v else { return Ok(None) };
                self.look(&mut g);
                if let Some(m) = dict(&self.f, &g, "SMask").and_then(|m| m.get(b"G").ok()).cloned() {
                    self.stream(&m, res, depth)?;
                }
                g.into()
            }
            "ColorSpace" => self.space(o, 0)?,
            "Shading" => self.shading(o)?,
            "Pattern" => match v {
                Object::Stream(_) => {
                    self.stream(o, res, depth)?;
                    o.clone()
                }
                Object::Dictionary(mut p) => {
                    if let Ok(s) = p.get(b"Shading").cloned() {
                        let s = self.shading(&s)?;
                        p.set("Shading", s);
                    }
                    if let Some(mut g) = dict(&self.f, &p, "ExtGState").cloned() {
                        self.look(&mut g);
                        p.set("ExtGState", g);
                    }
                    p.into()
                }
                _ => return Ok(None),
            },
            "Font" => {
                if let (Ok(id), Object::Dictionary(x)) = (o.as_reference(), &v) {
                    if name(&self.f, x, "Subtype") == "Type3" && self.done.insert(id, ()).is_none() {
                        let own = dict(&self.f, x, "Resources").cloned().unwrap_or_else(|| res.clone());
                        for (_, c) in dict(&self.f, x, "CharProcs").cloned().unwrap_or_default().iter() {
                            self.stream(c, &own, depth)?;
                        }
                    }
                }
                o.clone()
            }
            _ => o.clone(),
        }))
    }
    fn shading(&mut self, o: &Object) -> Result<Object> {
        let v = self.f.dereference(o)?.1.clone();
        let mut x = match &v {
            Object::Dictionary(x) => x.clone(),
            Object::Stream(s) => s.dict.clone(),
            _ => return Ok(o.clone()),
        };
        let Ok(c) = x.get(b"ColorSpace").cloned() else { return Ok(o.clone()) };
        x.set("ColorSpace", self.space(&c, 0)?);
        match (o.as_reference(), v) {
            (Ok(id), Object::Stream(mut s)) => {
                s.dict = x;
                self.f.objects.insert(id, s.into());
                Ok(o.clone())
            }
            (Ok(id), _) => {
                self.f.objects.insert(id, x.into());
                Ok(o.clone())
            }
            _ => Ok(x.into()),
        }
    }

    /// What can stand in any object.
    fn everywhere(&mut self) {
        let first = self.level.first();
        let old = Document::new();
        let whole = self.f.trailer.get(b"Root").and_then(Object::as_reference).ok();
        for (id, o) in self.f.objects.iter_mut() {
            // Descriptions of single things are not checked by anybody, and may be wrong.
            each(o, &mut |x| {
                if Some(*id) != whole && !x.has_type(b"Metadata") {
                    x.remove(b"Metadata");
                }
            });
            crate::standard::said(o, &mut |n| {
                if std::str::from_utf8(n).is_err() {
                    *n = n.iter().map(|c| *c as char).collect::<String>().into_bytes();
                }
            });
            if let Object::Stream(s) = o {
                let bad = s.dict.has(b"Filter") && filter_names(&old, &s.dict).iter().any(|f| !FILTERS[..8].contains(&&**f));
                if bad {
                    if let Ok(d) = s.get_plain_content() {
                        s.dict.remove(b"Filter");
                        s.dict.remove(b"DecodeParms");
                        s.set_content(d);
                        let _ = s.compress();
                    }
                }
            }
            if first {
                small(o);
            }
        }
    }

    fn describe(&mut self) -> Result<()> {
        let mut info = dict(&self.f, &self.f.trailer, "Info").cloned().unwrap_or_default();
        let old = dict(&self.f, &self.f.trailer, "Root").and_then(|c| crate::usage::stream_data(&self.f, c, "Metadata"));
        // What only one program understands is kept as it is, but never as a pointer to something else.
        let odd: Vec<Vec<u8>> = info.iter().filter(|(_, v)| !matches!(self.f.dereference(v).map(|v| v.1), Ok(Object::String(..) | Object::Name(_)))).map(|(k, _)| k.clone()).collect();
        odd.iter().for_each(|k| drop(info.remove(k)));
        let text = xmp::describe(&self.f, &mut info, old.as_deref(), self.level, &now());
        let id = self.f.add_object(info);
        self.f.trailer.set("Info", id);
        let mut s = Stream::new(dictionary! { "Type" => "Metadata", "Subtype" => "XML" }, text.into_bytes());
        s.allows_compression = false;
        let id = self.f.add_object(s);
        self.f.catalog_mut()?.set("Metadata", id);
        Ok(())
    }
}
/// PDF 1.4 has no numbers with a point beyond this size.
fn small(o: &mut Object) {
    match o {
        Object::Real(r) => *r = r.clamp(-32767.0, 32767.0),
        Object::Array(a) => a.iter_mut().for_each(small),
        Object::Dictionary(x) => x.iter_mut().for_each(|(_, o)| small(o)),
        Object::Stream(s) => s.dict.iter_mut().for_each(|(_, o)| small(o)),
        _ => {}
    }
}
fn mime(name: &str) -> &'static str {
    match name.rsplit('.').next().unwrap_or_default().to_lowercase().as_str() {
        "pdf" => "application/pdf",
        "xml" => "text/xml",
        "txt" => "text/plain",
        "csv" => "text/csv",
        "html" | "htm" => "text/html",
        "json" => "application/json",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "tif" | "tiff" => "image/tiff",
        "zip" => "application/zip",
        "docx" => "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
        "xlsx" => "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        "pptx" => "application/vnd.openxmlformats-officedocument.presentationml.presentation",
        _ => "application/octet-stream",
    }
}

/// Writes a file in the plainest way there is, as the standard asks for it byte by byte.
pub(crate) fn write(f: &Document, version: &str) -> Result<Vec<u8>> {
    let mut out = format!("%PDF-{version}\n%").into_bytes();
    out.extend([0xE2, 0xE3, 0xCF, 0xD3, b'\n']);
    let last = f.objects.keys().map(|k| k.0).max().unwrap_or(0) as usize;
    let mut at = vec![None; last + 1];
    for (&(n, g), o) in &f.objects {
        if g != 0 {
            bail!("The file could not be written.");
        }
        at[n as usize] = Some(out.len());
        out.extend(format!("{n} 0 obj\n").bytes());
        if let Object::Stream(s) = o {
            let mut x = s.dict.clone();
            x.set("Length", s.content.len() as i64);
            Writer::write_object(&mut out, &x.into())?;
            out.extend(b"\nstream\n");
            out.extend(&s.content);
            out.extend(b"\nendstream");
        } else {
            Writer::write_object(&mut out, o)?;
        }
        out.extend(b"\nendobj\n");
    }
    let table = out.len();
    out.extend(format!("xref\n0 {}\n0000000000 65535 f \n", last + 1).bytes());
    for a in &at[1..] {
        out.extend(a.map_or("0000000000 65535 f \n".to_owned(), |a| format!("{a:010} 00000 n \n")).bytes());
    }
    let new = crate::drawn::fresh_name().into_bytes()[..16].to_vec();
    let old = f.trailer.get(b"ID").ok().and_then(|i| i.as_array().ok()?.first()?.as_str().ok()).filter(|i| !i.is_empty()).map_or(new.clone(), <[u8]>::to_vec);
    let hex = |b: Vec<u8>| Object::String(b, lopdf::StringFormat::Hexadecimal);
    let mut t = dictionary! { "Size" => last as i64 + 1, "ID" => vec![hex(old), hex(new)] };
    for k in ["Root", "Info"] {
        if let Ok(v) = f.trailer.get(k.as_bytes()) {
            t.set(k, v.clone());
        }
    }
    out.extend(b"trailer\n");
    Writer::write_object(&mut out, &t.into())?;
    out.extend(format!("\nstartxref\n{table}\n%%EOF\n").bytes());
    Ok(out)
}

/// Nobody who wants to be told anything.
pub(crate) struct Quiet;
impl Seer for Quiet {}
/// The codes that the pages show with each font.
pub(crate) fn uses(f: &Document, pages: &[ObjectId]) -> (crate::usage::Uses, HashMap<ObjectId, std::rc::Rc<crate::usage::Font>>) {
    let mut q = Quiet;
    let mut w = Follow::new(f, &mut q);
    pages.iter().enumerate().for_each(|(i, p)| w.page(i, *p));
    (w.uses, w.fonts)
}

//! Signs a document with a digital ID. The signature goes behind the end of the file, so earlier ones stay valid.
use crate::append::{append, limit, load, sig_fields};
use crate::file::{self, dict, get};
use crate::ids::DigitalId;
use crate::objects::Picture;
use crate::{cms, lock, replace_file, whole, Doc, Engine, Raw, Rect, Restyle};
use anyhow::{anyhow, bail, Context, Result};
use lopdf::{dictionary, text_string, Dictionary, Document, Object, ObjectId, Stream, StringFormat};
use serde::{Deserialize, Serialize};
use std::path::Path;
use std::rc::Rc;

#[derive(Deserialize, Clone, Debug, Default)]
#[serde(default)]
pub struct Signing {
    pub reason: String,
    pub place: String,
    pub contact: String,
    /// The name of an empty signature field to use.
    pub field: Option<String>,
    /// Page and place of a new signature that shows. Without this and `field`, it does not show.
    pub at: Option<(usize, Rect)>,
    /// A PNG or JPEG to show.
    #[serde(skip)]
    pub picture: Option<Vec<u8>>,
    pub only_picture: bool,
    /// Certifies the document: 1 allows no changes, 2 filling in and signing, 3 also comments.
    pub certify: Option<u8>,
    /// The format that programs from before 2010 understand too.
    pub older: bool,
    /// The address of a time stamp server.
    pub stamp: Option<String>,
}

/// An empty field that waits for a signature.
#[derive(Serialize, Clone, Debug)]
pub struct EmptyField {
    pub name: String,
    /// Where it shows, if it does.
    pub at: Option<(usize, Rect)>,
}

/// Who signs: a person, or only a time stamp server.
enum By<'a> {
    Id(&'a DigitalId),
    Server(&'a str),
}
/// The place of a signature on a page, in the page's own coordinates.
pub(crate) struct Spot {
    pub page: usize,
    pub rect: [f32; 4],
    turn: i32,
}

const HOLE: i64 = 9_999_999_999;

/// Adds what is new in a document behind the signed file that it was made from.
pub(crate) fn behind(disk: &[u8], now: &[u8], password: &str) -> Result<Option<Vec<u8>>> {
    let now = whole(now)?;
    let new = append(disk, password, |d| {
        d.max_id = d.max_id.max(now.max_id);
        d.trailer.set("Root", now.trailer.get(b"Root")?.clone());
        d.objects.extend(now.objects.into_iter().filter(|(_, o)| !o.as_stream().is_ok_and(|s| s.dict.has_type(b"ObjStm") || s.dict.has_type(b"XRef"))));
        Ok(())
    });
    // A file that nothing can be added to is written anew, which breaks its signatures. The window warns about that.
    Ok(new.ok().map(|n| n.0))
}

impl Doc {
    fn password(&self) -> String {
        self.lock.as_ref().map(|l| l.password().to_owned()).unwrap_or_default()
    }
    /// The file to save if its signatures are to stay valid. None if there are none, or if a change has already broken them.
    pub(crate) fn behind_signatures(&self) -> Result<Option<Vec<u8>>> {
        let Some(disk) = &self.disk else { return Ok(None) };
        if self.rev == 0 {
            return Ok(Some(disk.to_vec()));
        }
        if self.rewrite || self.scrub {
            return Ok(None);
        }
        behind(disk, &self.bytes()?, &self.password())
    }

    /// Fields that wait for a signature.
    pub fn empty_fields(&mut self) -> Result<Vec<EmptyField>> {
        let d = self.parsed()?;
        let mut out = vec![];
        for f in sig_fields(&d).into_iter().filter(|f| f.value.is_none()) {
            let at = match spot(&d, f.widgets.first()) {
                Some(s) => {
                    let r = self.geo(s.page)?.view_rect(s.rect[0], s.rect[1], s.rect[2], s.rect[3]);
                    (r.w >= 1.0 && r.h >= 1.0).then_some((s.page, r))
                }
                None => None,
            };
            out.push(EmptyField { name: f.name, at });
        }
        Ok(out)
    }

    /// Signs the document and saves it at `path`. From then on, this document is the signed file, with nothing to undo.
    pub fn sign(&mut self, id: &DigitalId, o: &Signing, path: &Path) -> Result<()> {
        let p = id.person();
        let now = chrono::Utc::now().timestamp();
        if now < p.from || now > p.to {
            bail!("The certificate of this digital ID is not valid today, so signatures made with it would not be accepted.");
        }
        self.finish(By::Id(id), o, path)
    }
    /// Has a server confirm that the document exists now, without anybody signing it.
    pub fn time_stamp(&mut self, server: &str, path: &Path) -> Result<()> {
        self.finish(By::Server(server), &Signing::default(), path)
    }
    /// Refuses what cannot be signed as it is now. `field`: into a field that is there already.
    fn ready(&self, field: bool) -> Result<()> {
        let need = if field { lock::FILL } else { lock::MODIFY };
        if self.rights & (need | lock::MODIFY) == 0 {
            bail!(crate::RESTRICTED);
        }
        if self.lock.as_ref().is_some_and(|l| l.for_chosen()) {
            bail!("This document is encrypted for chosen people. Such files cannot be signed here.");
        }
        if self.disk.is_some() && self.rev != 0 && (self.rewrite || self.scrub) {
            bail!("This document was signed before, and the changes you made since would break that signature. Undo them, or save the document first and sign the saved file.");
        }
        Ok(())
    }
    /// Whether signatures may stand anywhere, and not only in the fields for them. An error says why nobody can sign.
    pub fn may_sign(&mut self) -> Result<bool> {
        let d = self.parsed()?;
        let empty = sig_fields(&d).iter().any(|f| f.value.is_none());
        let anywhere = self.ready(false).and_then(|_| self.allowed(&d, true, &Signing::default()));
        if !empty {
            return anywhere.map(|_| true);
        }
        self.ready(true)?;
        self.allowed(&d, true, &Signing { field: Some(String::new()), ..Default::default() })?;
        Ok(anywhere.is_ok())
    }
    fn finish(&mut self, by: By, o: &Signing, path: &Path) -> Result<()> {
        self.ready(o.field.is_some())?;
        let password = self.password();
        let base = self.to_bytes()?;
        let before = load(&base, &password)?;
        self.allowed(&before, matches!(by, By::Id(_)), o)?;

        let field = match &o.field {
            Some(n) => Some(sig_fields(&before).into_iter().find(|f| f.name == *n && f.value.is_none()).context("That field is no longer there, or it is signed already.")?),
            None => None,
        };
        let spot = match (&field, o.at) {
            (Some(f), _) => spot(&before, f.widgets.first()),
            (None, Some((page, r))) => {
                let g = self.geo(page)?;
                let (l, b, r, t) = g.page_rect(r);
                Some(Spot { page, rect: [l, b, r, t], turn: g.rot })
            }
            _ => None,
        };
        let look = match (&by, &spot) {
            (By::Id(id), Some(s)) => {
                let (w, h) = s.size();
                if w >= 1.0 && h >= 1.0 { Some((self.look(&id.person().name, o, w, h)?.to_bytes()?, w, h, s.turn)) } else { None }
            }
            _ => None,
        };

        let room = match &by {
            By::Id(id) => id.certs.iter().map(Vec::len).sum::<usize>() + 4096 + if o.stamp.is_some() { 24 << 10 } else { 0 },
            By::Server(_) => 24 << 10,
        };
        let when = chrono::Local::now();
        let sig = value(&by, o, room, when);
        let (mut out, _) = append(&base, &password, |d| enter(d, sig, field.as_ref(), spot.as_ref(), look, o.certify))?;

        // The signature covers everything but the place where it is written itself.
        let hole: Vec<u8> = [&b"<"[..], &vec![b'0'; room * 2], b">"].concat();
        let odd = "The signature could not be written.";
        let start = base.len() + find(&out[base.len()..], &hole).context(odd)?;
        let end = start + hole.len();
        let marker = HOLE.to_string();
        let range = base.len() + find(&out[base.len()..], marker.as_bytes()).context(odd)?;
        let close = range + find(&out[range..], b"]").context(odd)?;
        let text = format!("{start} {end} {}", out.len() - end);
        if text.len() > close - range {
            bail!("This file is too large to be signed.");
        }
        out[range..close].copy_from_slice(format!("{text:<0$}", close - range).as_bytes());
        let parts = [&out[..start], &out[end..]];
        let cms = match &by {
            By::Id(id) => cms::sign(id, &parts, o.older.then(|| when.timestamp()), o.stamp.as_deref())?,
            By::Server(url) => cms::ask_stamp(url, &parts)?,
        };
        if cms.len() > room {
            bail!("The signature is longer than expected, so nothing was signed.");
        }
        let hex: Vec<u8> = cms.iter().flat_map(|b| format!("{b:02x}").into_bytes()).collect();
        out[start + 1..start + 1 + hex.len()].copy_from_slice(&hex);

        // Trust only what a fresh look at the finished file finds.
        let e = Engine { p: self.p, fonts: self.fonts.clone() };
        Raw::load(self.p, Rc::new(out.clone()), Some(&password)).map_err(|e| anyhow!("The signed copy did not open again ({e}), so it was not saved."))?;
        let kind = if matches!(by, By::Id(_)) { cms::Kind::Apart } else { cms::Kind::Stamp };
        if cms::check(&cms, &[&out[..start], &out[end..]], kind).is_err() {
            bail!("The new signature did not pass its own check, so nothing was saved.");
        }
        replace_file(path, &out)?;
        let mut new = e.open_bytes(out, (!password.is_empty()).then_some(&password[..]))?;
        new.path = Some(path.to_owned());
        *self = new;
        Ok(())
    }
    fn allowed(&self, d: &Document, person: bool, o: &Signing) -> Result<()> {
        let signed: Vec<_> = sig_fields(d).into_iter().filter_map(|f| f.value).collect();
        if o.certify.is_some_and(|c| !(1..=3).contains(&c)) {
            bail!("That is not a kind of certification.");
        }
        if o.certify.is_some() && !signed.is_empty() {
            bail!("Only the first signature in a document can certify it. This document is signed already.");
        }
        if !person {
            return Ok(());
        }
        match signed.iter().filter_map(|s| limit(d, s)).min() {
            Some(1) => bail!("Whoever certified this document allows no more changes, not even signatures."),
            Some(2) if o.field.is_none() => bail!("Whoever certified this document allows signing only in the fields that are meant for it."),
            _ => Ok(()),
        }
    }

    /// How a signature will look, as a PNG.
    pub fn signature_png(&self, name: &str, o: &Signing, w: f32, h: f32) -> Result<Vec<u8>> {
        self.look(name, o, w.clamp(4.0, 4000.0), h.clamp(4.0, 4000.0))?.page_png(0, 144.0)
    }
    /// Draws a signature on a page of its own.
    fn look(&self, name: &str, o: &Signing, w: f32, h: f32) -> Result<Doc> {
        let e = Engine { p: self.p, fonts: self.fonts.clone() };
        let pad = (0.04 * w.min(h)).min(4.0);
        let picture = o.picture.as_deref().map(Picture::read).transpose()?;
        let mut left = pad;
        let at = picture.as_ref().map(|p| {
            let (most, high) = (if o.only_picture { w } else { 0.42 * w } - 2.0 * pad, h - 2.0 * pad);
            let k = (most / p.w).min(high / p.h).max(0.0);
            let r = Rect { x: if o.only_picture { (w - p.w * k) / 2.0 } else { pad }, y: (h - p.h * k) / 2.0, w: p.w * k, h: p.h * k };
            left = r.x + r.w + 2.0 * pad.max(1.0);
            r
        });
        let mut more = vec![chrono::Local::now().format("%Y-%m-%d %H:%M %:z").to_string()];
        more.extend((!o.reason.trim().is_empty()).then(|| format!("Reason: {}", o.reason.trim())));
        more.extend((!o.place.trim().is_empty()).then(|| format!("Place: {}", o.place.trim())));
        let mut size = (h / 3.2).clamp(3.0, 14.0);
        loop {
            let mut t = e.blank(w, h)?;
            if let (Some(p), Some(at)) = (&picture, at) {
                t.place(0, p, at)?;
            }
            if picture.is_some() && o.only_picture {
                return Ok(t);
            }
            let room = (w - left - pad).max(1.0);
            let mut y = pad;
            let mut wide = false;
            for (text, size, bold) in [(name.to_owned(), size, true), (more.join("\n"), size * 0.72, false)] {
                t.add_text(0, left, y, Some(room), &text, &Restyle { size: Some(size), bold: Some(bold), color: Some([25, 35, 60]), ..Default::default() })?;
                let used = t.blocks(0)?.iter().map(|b| b.rect).filter(|r| r.y + r.h > y).reduce(Rect::union).unwrap_or_default();
                y = used.y + used.h + size * 0.15;
                wide |= used.x + used.w > w;
            }
            if size <= 3.0 || y <= h && !wide {
                return Ok(t);
            }
            size = (size * 0.9).max(3.0);
        }
    }
}

impl Spot {
    /// Width and height as seen.
    fn size(&self) -> (f32, f32) {
        let (w, h) = ((self.rect[2] - self.rect[0]).abs(), (self.rect[3] - self.rect[1]).abs());
        if self.turn % 2 == 0 { (w, h) } else { (h, w) }
    }
}
/// Finds the page that a field shows on.
pub(crate) fn spot(d: &Document, widget: Option<&ObjectId>) -> Option<Spot> {
    let w = *widget?;
    let (page, id) = d.page_iter().enumerate().find(|(_, p)| d.get_dictionary(*p).is_ok_and(|p| file::refs(d, p, "Annots").contains(&w)))?;
    let r: Vec<f32> = file::list(d, d.get_dictionary(w).ok()?, "Rect").iter().filter_map(|n| d.dereference(n).ok()?.1.as_float().ok()).collect();
    let r = <[f32; 4]>::try_from(r).ok()?;
    let (mut at, mut turn) = (d.get_dictionary(id).ok(), 0);
    for _ in 0..32 {
        let Some(x) = at else { break };
        if let Some(t) = get(d, x, "Rotate").and_then(|r| r.as_i64().ok()) {
            turn = (t / 90).rem_euclid(4) as i32;
            break;
        }
        at = dict(d, x, "Parent");
    }
    Some(Spot { page, rect: [r[0].min(r[2]), r[1].min(r[3]), r[0].max(r[2]), r[1].max(r[3])], turn })
}
fn find(s: &[u8], what: &[u8]) -> Option<usize> {
    let mut from = 0;
    while let Some(i) = s[from..].iter().position(|b| *b == what[0]) {
        if s[from + i..].starts_with(what) {
            return Some(from + i);
        }
        from += i + 1;
    }
    None
}

/// The dictionary of the signature, with room for what is only known at the end.
fn value(by: &By, o: &Signing, room: usize, when: chrono::DateTime<chrono::Local>) -> Dictionary {
    let zone = when.format("%z").to_string();
    let mut s = dictionary! {
        "Type" => "Sig",
        "Filter" => "Adobe.PPKLite",
        "SubFilter" => if o.older { "adbe.pkcs7.detached" } else { "ETSI.CAdES.detached" },
        "ByteRange" => vec![Object::Integer(0), HOLE.into(), HOLE.into(), HOLE.into()],
        "Contents" => Object::String(vec![0; room], StringFormat::Hexadecimal),
    };
    let By::Id(id) = by else {
        s.set("Type", "DocTimeStamp");
        s.set("SubFilter", "ETSI.RFC3161");
        return s;
    };
    s.set("M", text_string(&format!("D:{}{}'{}'", when.format("%Y%m%d%H%M%S"), &zone[..3], &zone[3..])));
    for (k, v) in [("Name", &id.person().name), ("Reason", &o.reason), ("Location", &o.place), ("ContactInfo", &o.contact)] {
        if !v.trim().is_empty() {
            s.set(k, text_string(v.trim()));
        }
    }
    s
}
/// Puts the signature into the form, and on the page if it shows.
fn enter(d: &mut Document, mut sig: Dictionary, field: Option<&crate::append::SigField>, spot: Option<&Spot>, look: Option<(Vec<u8>, f32, f32, i32)>, certify: Option<u8>) -> Result<()> {
    let mut rules = vec![];
    let rule = |method: &str, params: Dictionary| Object::from(dictionary! { "Type" => "SigRef", "TransformMethod" => method, "TransformParams" => params });
    if let Some(p) = certify {
        rules.push(rule("DocMDP", dictionary! { "Type" => "TransformParams", "P" => p as i64, "V" => "1.2" }));
    }
    // The form can say that a signature locks other fields.
    if let Some(l) = field.and_then(|f| dict(d, d.get_dictionary(f.id).ok()?, "Lock")).cloned() {
        let mut p = dictionary! { "Type" => "TransformParams", "V" => "1.2" };
        for k in ["Action", "Fields"] {
            if let Some(v) = get(d, &l, k) {
                p.set(k, v.clone());
            }
        }
        rules.push(rule("FieldMDP", p));
    }
    if !rules.is_empty() {
        sig.set("Reference", rules);
    }
    let sig = d.add_object(sig);
    let ap = match look {
        Some((pdf, w, h, turn)) => Some(graft(d, &pdf, w, h, turn)?),
        None => None,
    };

    let mut form = match d.catalog()?.get(b"AcroForm") {
        Ok(Object::Reference(r)) => d.get_dictionary(*r)?.clone(),
        Ok(Object::Dictionary(x)) => x.clone(),
        _ => Dictionary::new(),
    };
    form.set("SigFlags", 3);
    // The second copy of a form in XFA would show in some programs instead of the signed one.
    if !sig_fields(d).iter().any(|f| f.value.is_some()) {
        form.remove(b"XFA");
    }
    if let Some(f) = field {
        d.get_dictionary_mut(f.id)?.set("V", sig);
        if let (Some(ap), Some(w)) = (ap, f.widgets.first()) {
            let w = d.get_dictionary_mut(*w)?;
            w.set("AP", dictionary! { "N" => ap });
            w.remove(b"AS");
            w.set("F", 132);
        }
    } else {
        let names: Vec<String> = { let mut n = vec![]; crate::append::each_field(d, &mut |f| n.push(f.name.clone())); n };
        let name = (1..).map(|i| format!("Signature{i}")).find(|n| !names.contains(n)).unwrap();
        let page = d.page_iter().nth(spot.map_or(0, |s| s.page)).context("That page is not there.")?;
        let rect = spot.map_or([0.0; 4], |s| s.rect).map(|v| Object::Real(v as f64)).to_vec();
        // Printed, and not to be moved.
        let mut w = dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Sig", "T" => text_string(&name), "V" => sig, "F" => 132, "P" => page, "Rect" => rect };
        if let Some(ap) = ap {
            w.set("AP", dictionary! { "N" => ap });
        }
        let w = d.add_object(w);
        push(d, &mut form, "Fields", w)?;
        let mut p = d.get_dictionary(page)?.clone();
        push(d, &mut p, "Annots", w)?;
        d.objects.insert(page, p.into());
    }
    match d.catalog()?.get(b"AcroForm").and_then(Object::as_reference) {
        Ok(r) => drop(d.objects.insert(r, form.into())),
        _ => d.catalog_mut()?.set("AcroForm", form),
    }
    let mut perms = dict(d, d.catalog()?, "Perms").cloned().unwrap_or_default();
    // Usage rights are a signature of another kind that any change breaks.
    let had = [&b"UR"[..], b"UR3"].map(|k| perms.remove(k).is_some()).contains(&true);
    if certify.is_some() {
        perms.set("DocMDP", sig);
    }
    if had || certify.is_some() {
        d.catalog_mut()?.set("Perms", perms);
    }
    Ok(())
}
/// Adds to a list that can be an object of its own.
fn push(d: &mut Document, x: &mut Dictionary, key: &str, item: ObjectId) -> Result<()> {
    match x.get(key.as_bytes()) {
        Ok(Object::Reference(r)) if d.get_object(*r).is_ok_and(|o| o.as_array().is_ok()) => d.get_object_mut(*r)?.as_array_mut()?.push(item.into()),
        Ok(Object::Array(a)) => {
            let a = [&a[..], &[item.into()]].concat();
            x.set(key, a);
        }
        _ => x.set(key, vec![Object::from(item)]),
    }
    Ok(())
}
/// Takes a one-page document over as a drawing, turned so that it is upright on a turned page.
fn graft(d: &mut Document, pdf: &[u8], w: f32, h: f32, turn: i32) -> Result<ObjectId> {
    let mut from = Document::load_mem(pdf)?;
    from.renumber_objects_with(d.max_id + 1);
    let src = from.page_iter().next().context("The look of the signature could not be made.")?;
    let content = from.get_page_content(src);
    let res = Object::Dictionary(crate::objects::page_resources(&from, src));
    let used = crate::append::reach(&from, &res);
    d.max_id = d.max_id.max(from.max_id);
    d.objects.extend(from.objects.into_iter().filter(|(id, _)| used.contains(id)));
    let m = match turn {
        1 => [0.0, 1.0, -1.0, 0.0, h, 0.0],
        2 => [-1.0, 0.0, 0.0, -1.0, w, h],
        3 => [0.0, -1.0, 1.0, 0.0, 0.0, w],
        _ => [1.0, 0.0, 0.0, 1.0, 0.0, 0.0],
    };
    let nums = |v: &[f32]| v.iter().map(|&n| Object::Real(n as f64)).collect::<Vec<_>>();
    let dict = dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => nums(&[0.0, 0.0, w, h]), "Matrix" => nums(&m), "Resources" => res };
    Ok(d.add_object(Stream::new(dict, content)))
}

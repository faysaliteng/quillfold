//! Comments on their own in a file, to be sent around without the document: FDF and XFDF.
//! FDF is written like a PDF and keeps everything. XFDF is XML, and has no place for the pictures of stamps.
use crate::annots::NewAnnot;
use crate::markshapes::{Extent, Outline, MarkShape};
use crate::textbox::three;
use crate::{annot_dict, drawn::*, file::*, lock, Doc, Rect};
use anyhow::{bail, Context, Result};
use lopdf::{dictionary, text_string, Dictionary, Document, Object, ObjectId, Stream};
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Serialize, Debug, Clone, Copy, Default, PartialEq)]
pub struct Exchanged {
    pub done: usize,
    /// Comments that the file format or the document has no place for.
    pub left_out: usize,
}

/// The name in XFDF and in PDF for each kind.
const KINDS: [(&str, &str); 15] = [
    ("text", "Text"),
    ("highlight", "Highlight"),
    ("underline", "Underline"),
    ("strikeout", "StrikeOut"),
    ("squiggly", "Squiggly"),
    ("square", "Square"),
    ("circle", "Circle"),
    ("line", "Line"),
    ("polygon", "Polygon"),
    ("polyline", "PolyLine"),
    ("ink", "Ink"),
    ("freetext", "FreeText"),
    ("caret", "Caret"),
    ("stamp", "Stamp"),
    ("fileattachment", "FileAttachment"),
];
/// Entries with text that have an attribute of their own in XFDF.
const TEXTS: [(&str, &str); 7] = [("title", "T"), ("subject", "Subj"), ("date", "M"), ("creationdate", "CreationDate"), ("name", "NM"), ("state", "State"), ("statemodel", "StateModel")];
const FLAGS: [&str; 10] = ["invisible", "hidden", "print", "nozoom", "norotate", "noview", "readonly", "locked", "togglenoview", "lockedcontents"];

impl Doc {
    /// The comments as a file. `name` is what the document is called.
    pub fn export_comments(&mut self, xfdf: bool, name: &str) -> Result<(Vec<u8>, Exchanged)> {
        let mut f = self.parsed()?;
        let mut all: Vec<(usize, ObjectId)> = vec![];
        for page in 0..self.page_count() {
            let p = f.page_iter().nth(page).context("That page is not there.")?;
            for i in 0..list(&f, f.get_dictionary(p)?, "Annots").len() {
                let kind = annot_dict(&mut f, page, i).ok().and_then(|x| x.get(b"Subtype").and_then(Object::as_name).ok().map(<[u8]>::to_vec)).unwrap_or_default();
                if KINDS.iter().any(|k| k.1.as_bytes() == kind) {
                    all.push((page, annot_id(&mut f, page, i)?));
                }
            }
        }
        if all.is_empty() {
            bail!("There are no comments in this document.");
        }
        if xfdf { to_xml(&f, &all, name) } else { to_fdf(f, &all, name) }
    }

    /// Adds the comments of an FDF or XFDF file. Those that are there already, by their name, are left alone.
    pub fn import_comments(&mut self, data: &[u8]) -> Result<Exchanged> {
        let start = &data[..data.len().min(1024)];
        let (from, found) = if start.windows(5).any(|w| w == b"%FDF-") { from_fdf(data)? } else { from_xml(data)? };
        let mut by: BTreeMap<usize, Vec<ObjectId>> = BTreeMap::new();
        let mut n = Exchanged::default();
        let f = self.parsed()?;
        let names: Vec<Vec<String>> = f.page_iter().map(|p| list(&f, f.get_dictionary(p).unwrap_or(&Dictionary::new()), "Annots").iter().filter_map(|a| f.dereference(a).ok()?.1.as_dict().ok()).map(|a| string(&f, a, "NM")).collect()).collect();
        for (page, id) in found {
            let name = string(&from, from.get_dictionary(id)?, "NM");
            if names.get(page).is_none_or(|had| !name.is_empty() && had.contains(&name)) {
                n.left_out += 1;
            } else {
                by.entry(page).or_default().push(id);
            }
        }
        let mut ready = vec![];
        for (page, ids) in by {
            let (file, k) = self.prepared(page, &from, &ids)?;
            n.left_out += ids.len() - k;
            n.done += k;
            ready.push((page, file));
        }
        if n.done == 0 {
            bail!("{}", if n.left_out > 0 { "Nothing was added. The comments are in this document already, or belong to pages that it does not have." } else { "There are no comments in this file." });
        }
        self.change("Import comments", lock::COMMENT, |d| {
            d.surgery(|f| {
                for (page, mut t) in ready {
                    t.renumber_objects_with(f.max_id + 1);
                    let from = t.page_iter().next().context("The comments could not be added.")?;
                    let new = refs(&t, t.get_dictionary(from)?, "Annots");
                    let p = f.page_iter().nth(page).context("That page is not there.")?;
                    for &a in &new {
                        t.get_dictionary_mut(a)?.set("P", p);
                    }
                    f.max_id = f.max_id.max(t.max_id);
                    f.objects.append(&mut t.objects);
                    let mut all = list(f, f.get_dictionary(p)?, "Annots");
                    all.extend(new.into_iter().map(Object::from));
                    f.get_dictionary_mut(p)?.set("Annots", all);
                }
                Ok(())
            })
        })?;
        Ok(n)
    }

    /// Puts comments on an empty page of the same shape, and draws those that come without a picture.
    /// Returns that page in a file of its own, and how many comments could be used.
    fn prepared(&mut self, page: usize, from: &Document, ids: &[ObjectId]) -> Result<(Document, usize)> {
        let geo = self.geo(page)?;
        let mut d = self.blank_sheet(100.0, 100.0)?;
        let (w, h) = geo.size();
        let (l, b, r, t) = geo.page_rect(Rect { x: 0.0, y: 0.0, w, h });
        let area = reals([l, b, r, t]);
        let (o, z) = (geo.page(0.0, 0.0), geo.page(1.0, 0.0));
        // A page that is turned clockwise has its first line running up in the file.
        let turn = (z.1 - o.1).atan2(z.0 - o.0).to_degrees().round().rem_euclid(360.0) as i64;
        d.surgery(|f| {
            let mut t = from.clone();
            t.renumber_objects_with(f.max_id + 1);
            // The new numbers follow the order of the old ones.
            let (old, new): (Vec<_>, Vec<_>) = (from.objects.keys().copied().collect(), t.objects.keys().copied().collect());
            f.max_id = f.max_id.max(t.max_id);
            f.objects.append(&mut t.objects);
            let p = f.page_iter().next().unwrap();
            let x = f.get_dictionary_mut(p)?;
            x.set("MediaBox", area);
            x.set("Rotate", turn);
            let all = ids.iter().map(|i| old.iter().position(|o| o == i).map(|k| Object::Reference(new[k])).context("The comments could not be read.")).collect::<Result<Vec<_>>>()?;
            f.get_dictionary_mut(p)?.set("Annots", all);
            Ok(())
        })?;
        // Looked up first, because PDFium gives simple pictures to all of them as soon as it draws the page.
        let bare = (0..ids.len()).map(|id| Ok(!d.annot_copy(0, id)?.1.has(b"AP"))).collect::<Result<Vec<_>>>()?;
        let mut bad = vec![];
        for id in (0..ids.len()).filter(|&id| bare[id]) {
            if d.give_look(id).is_err() {
                bad.push(id);
            }
        }
        d.draw_annots(0)?;
        d.surgery(|f| {
            let p = f.page_iter().next().unwrap();
            let mut gone = Ids::new();
            drop_annots(f, p, &|i| bad.contains(&i), &mut gone)?;
            purge(f, &gone);
            Ok(())
        })?;
        let f = d.parsed()?;
        let n = list(&f, f.get_dictionary(f.page_iter().next().unwrap())?, "Annots").len();
        Ok((f, n))
    }

    /// Draws a comment of the first page from what its entries say.
    fn give_look(&mut self, id: usize) -> Result<()> {
        let geo = self.geo(0)?;
        let (f, x) = self.annot_copy(0, id)?;
        let kind = name(&f, &x, "Subtype");
        let ink = three(&floats(&f, &x, "C")).unwrap_or([0; 3]);
        let width = line_width(&f, &x);
        let points = |v: &[f32]| v.chunks_exact(2).map(|c| geo.view(c[0], c[1])).collect::<Vec<Pt>>();
        let r = floats(&f, &x, "Rect");
        let &[l, b, r, t] = &r[..] else { bail!("no area") };
        let rect = geo.view_rect(l, b, r, t);
        let quads = || floats(&f, &x, "QuadPoints").chunks_exact(8).filter_map(|q| around(&points(q))).collect::<Vec<Rect>>();
        // Measured lines carry their value.
        let measured = match name(&f, &x, "IT").as_str() {
            "LineDimension" => Some((Extent::Distance, "L")),
            "PolyLineDimension" => Some((Extent::Path, "Vertices")),
            "PolygonDimension" => Some((Extent::Area, "Vertices")),
            _ => None,
        };
        let said = string(&f, &x, "Contents");
        if let (Some((extent, key)), false) = (measured, said.trim().is_empty()) {
            self.put_measured(0, extent, &points(&floats(&f, &x, key)), ink, width, said.lines().next().unwrap_or(""), None)?;
            return self.lend_look(id);
        }
        // Answers are read in the list, and do not show on the page.
        if x.has(b"IRT") && name(&f, &x, "RT") != "Group" {
            return self.surgery(|f| {
                let none = f.add_object(Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => reals([0.0; 4]), "Resources" => Dictionary::new() }, vec![]));
                annot_dict(f, 0, id)?.set("AP", dictionary! { "N" => none });
                Ok(())
            });
        }
        let made = match kind.as_str() {
            // PDFium draws these well by itself.
            "Square" | "Circle" => return Ok(()),
            "FreeText" => {
                let b = self.textbox(0, id)?;
                self.write_textbox(0, Some(id), &b)?;
                return self.surgery(|f| {
                    if let Ok(m) = x.get(b"M") {
                        annot_dict(f, 0, id)?.set("M", m.clone());
                    }
                    Ok(())
                });
            }
            "Highlight" => NewAnnot::Highlight { rects: quads(), color: ink },
            "Underline" => NewAnnot::Underline { rects: quads(), color: ink },
            "StrikeOut" => NewAnnot::Strikeout { rects: quads(), color: ink },
            "Squiggly" => NewAnnot::Squiggly { rects: quads(), color: ink },
            // Notes hang from their top left corner, also on turned pages.
            "Text" => NewAnnot::Note { x: geo.view(l, t).0, y: geo.view(l, t).1, text: String::new(), color: three(&floats(&f, &x, "C")).unwrap_or([255, 214, 64]) },
            "Ink" => NewAnnot::Ink { strokes: list(&f, &x, "InkList").iter().filter_map(|s| Some(points(&s.as_array().ok()?.iter().filter_map(|n| n.as_float().ok()).map(|n| n as f32).collect::<Vec<_>>()))).collect(), color: ink, width },
            "Line" => {
                let p = points(&floats(&f, &x, "L"));
                let &[a, b] = &p[..] else { bail!("no line") };
                let ends: Vec<String> = list(&f, &x, "LE").iter().filter_map(|o| o.as_name().ok()).map(|n| String::from_utf8_lossy(n).into()).collect();
                let mut strokes = vec![vec![a, b]];
                for (i, (tip, back)) in [(a, b), (b, a)].into_iter().enumerate() {
                    if ends.get(i).is_some_and(|e| e.ends_with("Arrow")) {
                        let turn = (tip.1 - back.1).atan2(tip.0 - back.0);
                        let side = |k: f32| (tip.0 - (6.0 + 3.0 * width) * (turn + k).cos(), tip.1 - (6.0 + 3.0 * width) * (turn + k).sin());
                        strokes.push(vec![side(0.5), tip, side(-0.5)]);
                    }
                }
                NewAnnot::Ink { strokes, color: ink, width }
            }
            "Polygon" | "PolyLine" => {
                let cloudy = dict(&f, &x, "BE").is_some_and(|b| name(&f, b, "S") == "C");
                let outline = if kind == "PolyLine" { Outline::Polyline } else if cloudy { Outline::Cloud } else { Outline::Polygon };
                self.put_shape(0, &MarkShape { outline, points: points(&floats(&f, &x, "Vertices")), color: ink, width, fill: three(&floats(&f, &x, "IC")) })?;
                return self.lend_look(id);
            }
            "Caret" => {
                self.caret(0, (rect.x + rect.w / 2.0, rect.y + rect.h * 0.6), rect.h.max(6.0) / 0.55, Way(0), "", ink, false)?;
                return self.lend_look(id);
            }
            _ => bail!("no picture"),
        };
        self.put_annot(0, &made)?;
        self.lend_look(id)
    }
    /// Gives a comment the picture of the last one on the first page, which goes away.
    fn lend_look(&mut self, id: usize) -> Result<()> {
        self.surgery(|f| {
            let p = f.page_iter().next().unwrap();
            let mut all = list(f, f.get_dictionary(p)?, "Annots");
            let last = all.len() - 1;
            let x = annot_dict(f, 0, last)?.clone();
            let to = annot_dict(f, 0, id)?;
            for k in ["AP", "Rect"] {
                if let Ok(v) = x.get(k.as_bytes()) {
                    to.set(k, v.clone());
                }
            }
            if x.get(b"Subtype").and_then(Object::as_name).is_ok_and(|k| k == b"Text") {
                to.set("F", 4 | 16);
            }
            all.pop();
            f.get_dictionary_mut(p)?.set("Annots", all);
            Ok(())
        })
    }
}

fn to_fdf(f: Document, all: &[(usize, ObjectId)], name: &str) -> Result<(Vec<u8>, Exchanged)> {
    let mut t = Document::with_version("1.7");
    t.objects = f.objects;
    t.max_id = f.max_id;
    for (page, id) in all {
        let x = t.get_dictionary_mut(*id)?;
        for k in ["P", "Popup", "StructParent", "Parent", "A", "AA", "OC"] {
            x.remove(k.as_bytes());
        }
        x.set("Page", *page as i64);
    }
    let refs: Vec<Object> = all.iter().map(|a| a.1.into()).collect();
    let root = t.add_object(dictionary! { "FDF" => dictionary! { "F" => text_string(name), "Annots" => refs } });
    t.trailer.set("Root", root);
    t.prune_objects();
    let mut out = save(&mut t)?;
    let head = out.get_mut(..8).filter(|h| h.starts_with(b"%PDF-")).context("The comments could not be written.")?;
    head.copy_from_slice(b"%FDF-1.2");
    Ok((out, Exchanged { done: all.len(), left_out: 0 }))
}
fn from_fdf(data: &[u8]) -> Result<(Document, Vec<(usize, ObjectId)>)> {
    const BAD: &str = "This file is damaged, or does not hold comments.";
    let at = data.windows(5).position(|w| w == b"%FDF-").context(BAD)?;
    let mut b = data[at..].to_vec();
    b[1] = b'P';
    b[2] = b'D';
    b[3] = b'F';
    let mut f = Document::load_mem(&b).context(BAD)?;
    let root = f.trailer.get(b"Root").and_then(Object::as_reference).context(BAD)?;
    let x = f.get_dictionary(root)?.clone();
    let all = dict(&f, &x, "FDF").map(|x| list(&f, x, "Annots")).unwrap_or_default();
    let mut out = vec![];
    for a in all {
        let Some(mut x) = f.dereference(&a).ok().and_then(|a| a.1.as_dict().ok()).cloned() else { continue };
        let page = x.get(b"Page").and_then(Object::as_i64).ok().and_then(|p| usize::try_from(p).ok());
        let (Some(page), true) = (page, KINDS.iter().any(|k| k.1 == name(&f, &x, "Subtype"))) else { continue };
        for k in ["Page", "P", "Popup", "Parent", "A", "AA", "OC", "StructParent"] {
            x.remove(k.as_bytes());
        }
        let id = match a.as_reference() {
            Ok(r) => {
                f.objects.insert(r, x.into());
                r
            }
            _ => f.add_object(x),
        };
        out.push((page, id));
    }
    // Only what the comments use is taken over, and no scripts or form values.
    let keep = f.add_object(dictionary! { "Keep" => out.iter().map(|o| o.1.into()).collect::<Vec<Object>>() });
    f.trailer = dictionary! { "Root" => keep };
    f.prune_objects();
    Ok((f, out))
}

fn esc(t: &str) -> String {
    let mut s = String::new();
    for c in t.chars() {
        match c {
            '&' => s += "&amp;",
            '<' => s += "&lt;",
            '>' => s += "&gt;",
            '"' => s += "&quot;",
            '\r' => s += "&#13;",
            '\n' | '\t' => s += &format!("&#{};", c as u32),
            c if c.is_control() || matches!(c, '\u{fffe}' | '\u{ffff}') => {}
            c => s.push(c),
        }
    }
    s
}
fn hex(v: &[f32]) -> Option<String> {
    three(v).map(|c| format!("#{}", c.map(|v| format!("{v:02X}")).concat()))
}
fn numbers(v: &[f32]) -> String {
    v.iter().map(|v| format!("{}", (v * 1000.0).round() / 1000.0)).collect::<Vec<_>>().join(",")
}
fn pairs(v: &[f32]) -> String {
    v.chunks_exact(2).map(numbers).collect::<Vec<_>>().join(";")
}

fn to_xml(f: &Document, all: &[(usize, ObjectId)], file: &str) -> Result<(Vec<u8>, Exchanged)> {
    let mut s = String::from("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<xfdf xmlns=\"http://ns.adobe.com/xfdf/\" xml:space=\"preserve\">\n<annots>\n");
    let mut n = Exchanged::default();
    for (page, id) in all {
        let x = f.get_dictionary(*id)?;
        let kind = name(f, x, "Subtype");
        if kind == "Stamp" || kind == "FileAttachment" {
            n.left_out += 1;
            continue;
        }
        let tag = KINDS.iter().find(|k| k.1 == kind).unwrap().0;
        let mut a: Vec<(&str, String)> = vec![("page", page.to_string()), ("rect", numbers(&floats(f, x, "Rect")))];
        a.extend(TEXTS.iter().map(|(k, key)| (*k, string(f, x, key))).filter(|(_, v)| !v.is_empty()));
        a.extend(hex(&floats(f, x, "C")).map(|c| ("color", c)));
        a.extend(hex(&floats(f, x, "IC")).map(|c| ("interior-color", c)));
        let flags = get(f, x, "F").and_then(|o| o.as_i64().ok()).unwrap_or(0);
        let flags: Vec<&str> = FLAGS.iter().enumerate().filter(|(i, _)| flags >> i & 1 == 1).map(|f| *f.1).collect();
        if !flags.is_empty() {
            a.push(("flags", flags.join(",")));
        }
        for (k, key) in [("IT", "IT"), ("icon", "Name"), ("symbol", "Sy")] {
            let v = name(f, x, key);
            if !v.is_empty() {
                a.push((k, v));
            }
        }
        a.extend(get(f, x, "CA").and_then(|o| o.as_float().ok()).map(|v| ("opacity", v.to_string())));
        a.push(("width", line_width(f, x).to_string()));
        a.extend(get(f, x, "Rotate").and_then(|o| o.as_i64().ok()).map(|v| ("rotation", v.to_string())));
        if dict(f, x, "BE").is_some_and(|b| name(f, b, "S") == "C") {
            a.push(("style", "cloudy".into()));
            a.push(("intensity", "1".into()));
        }
        for (k, key) in [("coords", "QuadPoints"), ("fringe", "RD"), ("callout", "CL")] {
            let v = floats(f, x, key);
            if !v.is_empty() {
                a.push((k, numbers(&v)));
            }
        }
        if let [x0, y0, x1, y1] = floats(f, x, "L")[..] {
            a.extend([("start", numbers(&[x0, y0])), ("end", numbers(&[x1, y1]))]);
            let ends: Vec<String> = list(f, x, "LE").iter().filter_map(|o| o.as_name().ok()).map(|n| String::from_utf8_lossy(n).into()).collect();
            a.extend(["head", "tail"].into_iter().zip(ends));
        }
        if let Some(to) = x.get(b"IRT").ok().and_then(|o| f.dereference(o).ok()?.1.as_dict().ok()) {
            a.push(("inreplyto", string(f, to, "NM")));
            a.push(("replyType", if name(f, x, "RT") == "Group" { "group" } else { "reply" }.into()));
        }
        s += &format!("<{tag}{}>", a.iter().map(|(k, v)| format!(" {k}=\"{}\"", esc(v))).collect::<String>());
        let said = string(f, x, "Contents");
        if !said.is_empty() {
            s += &format!("<contents>{}</contents>", esc(&said));
        }
        let v = floats(f, x, "Vertices");
        if !v.is_empty() {
            s += &format!("<vertices>{}</vertices>", pairs(&v));
        }
        let strokes = list(f, x, "InkList");
        if !strokes.is_empty() {
            let v = |o: &Object| f.dereference(o).ok().and_then(|o| o.1.as_array().ok()).map(|a| a.iter().filter_map(|n| n.as_float().ok()).map(|n| n as f32).collect::<Vec<_>>()).unwrap_or_default();
            s += &format!("<inklist>{}</inklist>", strokes.iter().map(|o| format!("<gesture>{}</gesture>", pairs(&v(o)))).collect::<String>());
        }
        for (k, key) in [("defaultappearance", "DA"), ("defaultstyle", "DS")] {
            let v = string(f, x, key);
            if !v.is_empty() {
                s += &format!("<{k}>{}</{k}>", esc(&v));
            }
        }
        s += &format!("</{tag}>\n");
        n.done += 1;
    }
    if n.done == 0 {
        bail!("This document only has stamps and attached files, which XFDF cannot hold. Choose FDF.");
    }
    s += &format!("</annots>\n<f href=\"{}\"/>\n</xfdf>\n", esc(file));
    Ok((s.into_bytes(), n))
}

fn from_xml(data: &[u8]) -> Result<(Document, Vec<(usize, ObjectId)>)> {
    const BAD: &str = "This is not an FDF or XFDF file.";
    let text = std::str::from_utf8(data.strip_prefix(b"\xef\xbb\xbf").unwrap_or(data)).context(BAD)?;
    let xml = roxmltree::Document::parse(text).context(BAD)?;
    if xml.root_element().tag_name().name() != "xfdf" {
        bail!(BAD);
    }
    let nums = |t: &str| t.split([',', ';', ' ', '\n']).filter(|p| !p.trim().is_empty()).map(|p| p.trim().parse::<f32>().ok().filter(|v| v.is_finite())).collect::<Option<Vec<_>>>().unwrap_or_default();
    let tint = |t: &str| {
        let n = u32::from_str_radix(t.trim_start_matches('#'), 16).ok()?;
        Some(color([(n >> 16) as u8, (n >> 8) as u8, n as u8]))
    };
    let mut f = Document::with_version("1.7");
    let mut out: Vec<(usize, ObjectId)> = vec![];
    let mut answers = vec![];
    let mut named = BTreeMap::new();
    for n in xml.descendants().filter(|n| n.parent().is_some_and(|p| p.tag_name().name() == "annots")) {
        let Some((_, kind)) = KINDS.iter().find(|k| k.0 == n.tag_name().name()) else { continue };
        let at = |k: &str| n.attribute(k).filter(|v| !v.is_empty());
        let child = |k: &str| n.children().find(|c| c.tag_name().name() == k);
        let Some(page) = at("page").and_then(|p| p.trim().parse().ok()) else { continue };
        let mut x = dictionary! { "Type" => "Annot", "Subtype" => *kind };
        for (k, key) in TEXTS {
            if let Some(v) = at(k) {
                x.set(key, text_string(v));
            }
        }
        for (k, key) in [("color", "C"), ("interior-color", "IC")] {
            if let Some(c) = at(k).and_then(tint) {
                x.set(key, c);
            }
        }
        for (k, key) in [("rect", "Rect"), ("coords", "QuadPoints"), ("fringe", "RD"), ("callout", "CL")] {
            if let Some(v) = at(k).map(nums).filter(|v| !v.is_empty()) {
                x.set(key, reals(v));
            }
        }
        for (k, key) in [("IT", "IT"), ("icon", "Name"), ("symbol", "Sy")] {
            if let Some(v) = at(k) {
                x.set(key, v);
            }
        }
        if let (Some(a), Some(b)) = (at("start").map(nums), at("end").map(nums)) {
            x.set("L", reals([a, b].concat()));
            x.set("LE", vec![Object::from(at("head").unwrap_or("None")), at("tail").unwrap_or("None").into()]);
        }
        let flags = at("flags").map_or(4, |v| v.split(',').filter_map(|w| FLAGS.iter().position(|f| *f == w.trim())).fold(0, |n, i| n | 1 << i));
        x.set("F", flags);
        if let Some(v) = at("opacity").and_then(|v| v.parse::<f32>().ok()) {
            x.set("CA", v.clamp(0.0, 1.0));
        }
        let width = at("width").and_then(|v| v.parse::<f32>().ok()).filter(|w| w.is_finite()).unwrap_or(1.0);
        x.set("BS", dictionary! { "W" => width.clamp(0.0, 100.0), "S" => "S" });
        if at("style") == Some("cloudy") {
            x.set("BE", dictionary! { "S" => "C", "I" => 1 });
        }
        let said = child("contents").or_else(|| child("contents-richtext"));
        let said = said.map(|c| c.descendants().filter(|t| t.is_text()).filter_map(|t| t.text()).collect::<String>()).unwrap_or_default();
        if !said.is_empty() {
            x.set("Contents", text_string(&said));
        }
        if let Some(v) = child("vertices").and_then(|c| c.text()).or(at("vertices")) {
            x.set("Vertices", reals(nums(v)));
        }
        if let Some(l) = child("inklist") {
            x.set("InkList", l.children().filter(|g| g.tag_name().name() == "gesture").map(|g| reals(nums(g.text().unwrap_or("")))).collect::<Vec<_>>());
        }
        for (k, key) in [("defaultappearance", "DA"), ("defaultstyle", "DS")] {
            if let Some(v) = child(k).and_then(|c| c.text()) {
                x.set(key, text_string(v));
            }
        }
        let id = f.add_object(x);
        if let Some(nm) = at("name") {
            named.insert(nm.to_owned(), id);
        }
        if let Some(to) = at("inreplyto") {
            answers.push((id, to.to_owned(), at("replyType") == Some("group")));
        }
        out.push((page, id));
    }
    for (id, to, group) in answers {
        // What an answer belongs to can be missing. Then it stands by itself.
        if let Some(&to) = named.get(&to).filter(|t| **t != id) {
            let x = f.get_dictionary_mut(id)?;
            x.set("IRT", to);
            x.set("RT", if group { "Group" } else { "R" });
        }
    }
    // References are only kept up to date in what hangs from the root.
    let keep = f.add_object(dictionary! { "Keep" => out.iter().map(|o| o.1.into()).collect::<Vec<Object>>() });
    f.trailer.set("Root", keep);
    Ok((f, out))
}

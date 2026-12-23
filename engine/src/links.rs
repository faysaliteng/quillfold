//! Links: what they open, adding, changing and removing them, and finding web addresses in the text.
use crate::bookmarks::xyz;
use crate::looks::{dash_of, dash_op, line_style, Dash};
use crate::textbox::three;
use crate::{annot_dict, drawn::*, ffi::*, file::*, lock, Doc, Geo, Place, Rect};
use anyhow::{bail, Context, Result};
use lopdf::{dictionary, text_string, Dictionary, Document, Object, ObjectId, Stream};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Target {
    Page(Place),
    Web { url: String },
    /// A part of a page in a certain size: 1 is the real one. `x` and `y` are the top left corner of what is seen.
    View { page: usize, x: f32, y: f32, zoom: f32 },
    /// Another file, seen from the folder of the document or in full.
    File { path: String },
    /// Something this program does not open, such as a script.
    Other,
}

#[derive(Serialize, Debug, Clone)]
pub struct LinkView {
    pub id: usize,
    pub rect: Rect,
    /// The lines of text it covers, or just its area.
    pub parts: Vec<Rect>,
    /// For a place in the document only the page is known here. `link_place` tells the rest.
    pub to: Target,
}

/// The frame around a link. Without width there is none.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
pub struct LinkFrame {
    pub color: [u8; 3],
    pub width: f32,
    #[serde(default)]
    pub dash: Dash,
    /// Only a line below it.
    #[serde(default)]
    pub under: bool,
}
/// All there is to know about a link: its frame, and what it opens, one after the other.
#[derive(Serialize, Debug, Clone, PartialEq)]
pub struct LinkAbout {
    pub frame: LinkFrame,
    pub steps: Vec<Target>,
}

/// Web addresses in the text of a page that are not links yet.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Address {
    pub url: String,
    pub rects: Vec<Rect>,
}

/// Checks that an address may be handed to a browser or mail program, and writes it in plain characters.
/// Without a beginning such as https:// it is taken for a web page, or for a mail address if it has an @.
pub fn web_address(text: &str) -> Result<String> {
    let t = text.trim();
    let low = t.to_ascii_lowercase();
    let known = ["http://", "https://", "mailto:"].iter().find(|s| low.starts_with(**s));
    let colon = t.find(':').filter(|&i| t[..i].chars().all(|c| c.is_ascii_alphanumeric() || "+-.".contains(c)));
    let full = match (known, colon) {
        (Some(s), _) => format!("{s}{}", &t[s.len()..]),
        // A number after the colon is a port, and what stands before it a computer.
        (None, Some(i)) if !t[i + 1..].starts_with(|c: char| c.is_ascii_digit()) => bail!("Only addresses that start with http, https or mailto can be opened."),
        (None, _) if t.contains('@') && !t.contains('/') => format!("mailto:{t}"),
        (None, _) => format!("https://{t}"),
    };
    let rest = &full[full.find(':').unwrap() + 1..];
    let host = rest.trim_start_matches('/');
    if host.is_empty() || host.starts_with(['?', '#', ':']) || full.chars().any(|c| c.is_whitespace() || c.is_control() || "\"<>\\^`{|}".contains(c)) {
        bail!("This is not a complete address.");
    }
    if full.len() > 4000 {
        bail!("This address is too long.");
    }
    Ok(full.bytes().map(|b| if b.is_ascii() { (b as char).to_string() } else { format!("%{b:02X}") }).collect())
}

impl Doc {
    pub fn links(&mut self, page: usize) -> Result<Vec<LinkView>> {
        let geo = self.geo(page)?;
        let h = self.raw.page(page)?;
        let p = self.p;
        let mut out = vec![];
        unsafe {
            for id in 0..p.FPDFPage_GetAnnotCount(h) {
                let a = p.FPDFPage_GetAnnot(h, id);
                if a.is_null() {
                    continue;
                }
                let link = if p.FPDFAnnot_GetSubtype(a) as u32 == FPDF_ANNOT_LINK { p.FPDFAnnot_GetLink(a) } else { std::ptr::null_mut() };
                let mut r = FS_RECTF { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 };
                p.FPDFAnnot_GetRect(a, &mut r);
                p.FPDFPage_CloseAnnot(a);
                if link.is_null() {
                    continue;
                }
                let rect = geo.view_rect(r.left, r.bottom, r.right, r.top);
                let mut parts = vec![];
                for k in 0..p.FPDFLink_CountQuadPoints(link) {
                    let mut q: FS_QUADPOINTSF = std::mem::zeroed();
                    if p.FPDFLink_GetQuadPoints(link, k, &mut q) != 0 {
                        parts.extend(around(&[geo.view(q.x1, q.y1), geo.view(q.x2, q.y2), geo.view(q.x3, q.y3), geo.view(q.x4, q.y4)]));
                    }
                }
                // Such parts count only if they lie inside the link.
                if parts.is_empty() || parts.iter().any(|q| q.w < 0.5 || q.h < 0.5 || rect.grow(1.0).union(*q) != rect.grow(1.0)) {
                    parts = vec![rect];
                }
                let to = match (self.address(p.FPDFLink_GetAction(link)), self.place_page(p.FPDFLink_GetDest(self.raw.doc, link)), self.other_file(p.FPDFLink_GetAction(link))) {
                    (Some(url), ..) => Target::Web { url },
                    // Before the page, which is one of the other file.
                    (.., Some(path)) => Target::File { path },
                    (_, Some(page), _) => Target::Page(Place { page, y: None }),
                    _ => Target::Other,
                };
                out.push(LinkView { id: id as usize, rect, parts, to });
            }
        }
        Ok(out)
    }
    /// The other file that an action opens.
    fn other_file(&self, act: FPDF_ACTION) -> Option<String> {
        // Names that PDFium's headers give to numbers: another PDF, or any file.
        if act.is_null() || !matches!(unsafe { self.p.FPDFAction_GetType(act) }, 2 | 4) {
            return None;
        }
        let n = unsafe { self.p.FPDFAction_GetFilePath(act, std::ptr::null_mut(), 0) } as usize;
        let mut b = vec![0u8; n];
        unsafe { self.p.FPDFAction_GetFilePath(act, b.as_mut_ptr() as _, n as _) };
        // PDFium writes it with the signs of this system. Here it is as in the file.
        let s = String::from_utf8_lossy(&b).trim_end_matches('\0').to_owned();
        let s = if cfg!(windows) { slashed(&s) } else if cfg!(target_os = "macos") { s.replace(':', "/") } else { s };
        Some(s).filter(|s| !s.is_empty())
    }
    /// Where a link inside the document goes.
    pub fn link_place(&mut self, page: usize, id: usize) -> Result<Option<Place>> {
        let h = self.raw.page(page)?;
        let dest = unsafe {
            let a = self.p.FPDFPage_GetAnnot(h, id as _);
            if a.is_null() {
                bail!("That link is no longer there.");
            }
            let link = self.p.FPDFAnnot_GetLink(a);
            self.p.FPDFPage_CloseAnnot(a);
            if link.is_null() { std::ptr::null_mut() } else { self.p.FPDFLink_GetDest(self.raw.doc, link) }
        };
        self.place_of(dest)
    }

    /// Makes a link of some areas of a page, such as the lines of a selected text.
    pub fn add_link(&mut self, page: usize, parts: &[Rect], to: &Target) -> Result<()> {
        self.add_link_with(page, parts, std::slice::from_ref(to), None)
    }
    /// The same for a link that does several things, one after the other, or has a frame.
    pub fn add_link_with(&mut self, page: usize, parts: &[Rect], steps: &[Target], frame: Option<&LinkFrame>) -> Result<()> {
        let goals = self.steps(steps)?;
        self.change("Add link", lock::MODIFY, |d| {
            d.hang_links(page, &[(parts.to_vec(), steps[0].clone())], &goals[..1])?;
            let geo = d.geo(page)?;
            d.surgery(|f| {
                let p = f.page_iter().nth(page).context("That page is not there.")?;
                let n = list(f, f.get_dictionary(p)?, "Annots").len();
                let id = annot_id(f, page, n - 1)?;
                chain(f, id, &goals)?;
                frame.map_or(Ok(()), |l| set_frame(f, id, l, &geo))
            })
        })
    }
    fn steps(&mut self, all: &[Target]) -> Result<Vec<Goal>> {
        if all.is_empty() || all.len() > 20 {
            bail!("A link does between one and twenty things.");
        }
        all.iter().map(|t| self.checked(t)).collect()
    }
    /// What a link opens and how it looks.
    pub fn link_about(&mut self, page: usize, id: usize) -> Result<LinkAbout> {
        let mut f = Document::load_mem(&self.bytes()?).context("This file is damaged.")?;
        let x = link(&mut f, page, id)?.clone();
        let width = if x.has(b"BS") || x.has(b"Border") { line_width(&f, &x) } else { 1.0 };
        let dash = Some(dash_of(&f, &x)).filter(|d| *d != Dash::Cloud).unwrap_or_default();
        let frame = LinkFrame { color: three(&floats(&f, &x, "C")).unwrap_or([0; 3]), width, dash, under: dict(&f, &x, "BS").is_some_and(|b| name(&f, b, "S") == "U") };
        let names = named_places(&f);
        let pages: Vec<ObjectId> = f.page_iter().collect();
        let mut steps = vec![];
        let mut act = |x: &Dictionary| -> Result<()> {
            // An action is looked at like the link that holds it.
            let holder = if x.has(b"S") { dictionary! { "A" => x.clone() } } else { x.clone() };
            if let Some(Object::Array(d)) = place(&f, &holder, &names) {
                let (page, zoom) = (d.first().and_then(|p| p.as_reference().ok()).and_then(|p| pages.iter().position(|q| *q == p)), d.get(4).and_then(|z| f.dereference(z).ok()?.1.as_float().ok()).unwrap_or(0.0) as f32);
                let n = |i: usize| d.get(i).and_then(|v| f.dereference(v).ok()?.1.as_float().ok()).map(|v| v as f32);
                let kind = d.get(1).and_then(|k| k.as_name().ok()).unwrap_or_default().to_vec();
                let Some(page) = page else {
                    steps.push(Target::Other);
                    return Ok(());
                };
                let geo = self.geo(page)?;
                let side = geo.page(0.0, 1.0).0 != geo.page(0.0, 0.0).0;
                let (x, y) = match &kind[..] {
                    b"XYZ" => (n(2), n(3)),
                    b"FitH" | b"FitBH" => (None, n(2)),
                    b"FitR" => (n(2), n(5)),
                    _ => (None, None),
                };
                let at = geo.view(x.unwrap_or(0.0), y.unwrap_or(0.0));
                let known = if side { x.is_some() } else { y.is_some() };
                steps.push(if zoom > 0.0 && kind == b"XYZ" {
                    Target::View { page, x: at.0.max(0.0), y: at.1.max(0.0), zoom }
                } else {
                    Target::Page(Place { page, y: known.then(|| at.1.clamp(0.0, geo.size().1)) })
                });
                return Ok(());
            }
            steps.push(match name(&f, x, "S").as_str() {
                "URI" => Target::Web { url: get(&f, x, "URI").and_then(|u| u.as_str().ok()).map(|u| String::from_utf8_lossy(u).into()).unwrap_or_default() },
                "Launch" | "GoToR" => file_name(&f, x).map_or(Target::Other, |path| Target::File { path }),
                _ => Target::Other,
            });
            Ok(())
        };
        if let Some(a) = dict(&f, &x, "A") {
            let mut left = vec![a.clone()];
            let mut n = 0;
            while let Some(a) = left.pop() {
                n += 1;
                // A damaged file can lead back into itself.
                if n > 50 {
                    break;
                }
                act(&a)?;
                let next: Vec<Dictionary> = match get(&f, &a, "Next") {
                    Some(Object::Dictionary(d)) => vec![d.clone()],
                    Some(Object::Array(v)) => v.iter().filter_map(|o| f.dereference(o).ok()?.1.as_dict().ok().cloned()).collect(),
                    _ => vec![],
                };
                left.extend(next.into_iter().rev());
            }
        } else if x.has(b"Dest") {
            act(&x)?;
        }
        Ok(LinkAbout { frame, steps })
    }
    /// Makes a link do something else, or several things one after the other.
    pub fn set_link_steps(&mut self, page: usize, id: usize, steps: &[Target]) -> Result<()> {
        let goals = self.steps(steps)?;
        self.change("Change link", lock::MODIFY, |d| {
            d.surgery(|f| {
                link(f, page, id)?;
                let id = annot_id(f, page, id)?;
                chain(f, id, &goals)
            })
        })
    }
    /// Gives links a visible frame, or takes it away.
    pub fn set_link_frame(&mut self, page: usize, ids: &[usize], look: &LinkFrame) -> Result<()> {
        self.change("Frame of the link", lock::MODIFY, |d| {
            let geo = d.geo(page)?;
            d.surgery(|f| {
                for &id in ids {
                    link(f, page, id)?;
                    let id = annot_id(f, page, id)?;
                    set_frame(f, id, look, &geo)?;
                }
                Ok(())
            })
        })
    }
    /// The full name of a file that a link opens.
    pub fn linked_file(&self, path: &str) -> PathBuf {
        let there = native(path);
        match self.path.as_ref().and_then(|p| p.parent()) {
            Some(d) if there.is_relative() => d.join(there),
            _ => there,
        }
    }
    fn hang_links(&mut self, page: usize, all: &[(Vec<Rect>, Target)], goals: &[Goal]) -> Result<()> {
        let geo = self.geo(page)?;
        self.surgery(|f| {
            for ((parts, _), goal) in all.iter().zip(goals) {
                let area = parts.iter().copied().reduce(Rect::union).context("Choose where the link should go first.")?;
                let (l, b, r, t) = geo.page_rect(area);
                let mut x = dictionary! { "Subtype" => "Link", "Rect" => reals([l, b, r, t]), "Border" => reals([0.0; 3]), "F" => 4 };
                if parts.len() > 1 {
                    let quads = parts.iter().flat_map(|q| [(q.x, q.y), (q.x + q.w, q.y), (q.x, q.y + q.h), (q.x + q.w, q.y + q.h)]).flat_map(|(x, y)| <[f32; 2]>::from(geo.page(x, y)));
                    x.set("QuadPoints", reals(quads));
                }
                goal.write(f, &mut x)?;
                hang(f, page, x)?;
            }
            Ok(())
        })
    }
    fn checked(&mut self, to: &Target) -> Result<Goal> {
        Ok(match to {
            Target::Page(p) => Goal::Spot(p.page, self.spot(*p)?),
            Target::Web { url } => Goal::Url(web_address(url)?),
            Target::View { page, x, y, zoom } => {
                self.spot(Place { page: *page, y: None })?;
                Goal::View(*page, self.geo(*page)?.page(x.max(0.0), y.max(0.0)), if zoom.is_finite() { zoom.clamp(0.05, 64.0) } else { 1.0 })
            }
            Target::File { path } => {
                if path.trim().is_empty() || path.contains("://") {
                    bail!("Choose a file first.");
                }
                Goal::File(portable(Path::new(path.trim()), self.path.as_deref()))
            }
            Target::Other => bail!("Choose what the link should open."),
        })
    }
    pub fn set_link(&mut self, page: usize, id: usize, to: &Target) -> Result<()> {
        let goal = self.checked(to)?;
        self.change("Change link", lock::MODIFY, |d| {
            d.surgery(|f| {
                let mut x = link(f, page, id)?.clone();
                ["A", "Dest", "PA"].iter().for_each(|k| drop(x.remove(k.as_bytes())));
                goal.write(f, &mut x)?;
                *link(f, page, id)? = x;
                Ok(())
            })
        })
    }
    pub fn move_link(&mut self, page: usize, id: usize, to: Rect) -> Result<()> {
        self.change("Move link", lock::MODIFY, |d| {
            let geo = d.geo(page)?;
            let (l, b, r, t) = geo.page_rect(to);
            d.surgery(|f| {
                let x = link(f, page, id)?;
                x.set("Rect", reals([l, b, r, t]));
                // From now on the whole area counts.
                x.remove(b"QuadPoints");
                let framed = x.has(b"AP");
                let id = annot_id(f, page, id)?;
                if framed { draw_frame(f, id, &geo) } else { Ok(()) }
            })
        })
    }
    pub fn delete_link(&mut self, page: usize, id: usize) -> Result<()> {
        self.change("Remove link", lock::MODIFY, |d| {
            d.surgery(|f| {
                link(f, page, id)?;
                drop_from_page(f, page, id)
            })
        })
    }

    /// Removes the links to web and mail addresses from some pages. The text under them stays. Returns how many.
    pub fn delete_web_links(&mut self, pages: &[usize]) -> Result<usize> {
        let mut all = vec![];
        for &page in pages {
            let ids: Vec<usize> = self.links(page)?.into_iter().filter(|l| matches!(l.to, Target::Web { .. })).map(|l| l.id).collect();
            all.push((page, ids));
        }
        let n = all.iter().map(|p| p.1.len()).sum();
        if n == 0 {
            bail!("There are no web links to remove.");
        }
        self.change("Remove web links", lock::MODIFY, |d| {
            d.surgery(|f| {
                let ids: Vec<_> = f.page_iter().collect();
                let mut gone = Ids::new();
                for (page, links) in all.iter().filter(|p| !p.1.is_empty()) {
                    let p = *ids.get(*page).context("That page is not there.")?;
                    drop_annots(f, p, &|i| links.contains(&i), &mut gone)?;
                }
                prune_struct(f, &mut gone, &Marks::new(), &HashMap::new())?;
                purge(f, &gone);
                Ok(n)
            })
        })
    }

    /// The web and mail addresses in the text of a page that are not links yet.
    pub fn addresses_in_text(&mut self, page: usize) -> Result<Vec<Address>> {
        let old: Vec<Rect> = self.links(page)?.into_iter().flat_map(|l| l.parts).collect();
        let geo = self.geo(page)?;
        let h = self.raw.page(page)?;
        let p = self.p;
        let mut out = vec![];
        unsafe {
            let tp = p.FPDFText_LoadPage(h);
            let all = p.FPDFLink_LoadWebLinks(tp);
            for i in 0..p.FPDFLink_CountWebLinks(all) {
                let n = p.FPDFLink_GetURL(all, i, std::ptr::null_mut(), 0).max(0) as usize;
                let mut b = vec![0u16; n];
                p.FPDFLink_GetURL(all, i, b.as_mut_ptr(), n as _);
                let Ok(url) = web_address(String::from_utf16_lossy(&b).trim_end_matches('\0')) else { continue };
                let rects: Vec<Rect> = (0..p.FPDFLink_CountRects(all, i))
                    .map(|k| {
                        let (mut l, mut t, mut r, mut b) = (0.0, 0.0, 0.0, 0.0);
                        p.FPDFLink_GetRect(all, i, k, &mut l, &mut t, &mut r, &mut b);
                        geo.view_rect(l as f32, b as f32, r as f32, t as f32)
                    })
                    .filter(|r| r.w > 0.5 && r.h > 0.5)
                    .collect();
                if !rects.is_empty() && !rects.iter().any(|r| old.iter().any(|o| o.overlaps(r.grow(-0.5)))) {
                    out.push(Address { url, rects });
                }
            }
            p.FPDFLink_CloseWebLinks(all);
            p.FPDFText_ClosePage(tp);
        }
        Ok(out)
    }
    /// Makes links of addresses, by page, as one step.
    pub fn link_addresses(&mut self, pages: &[(usize, Vec<Address>)]) -> Result<usize> {
        let n = pages.iter().map(|p| p.1.len()).sum();
        if n == 0 {
            bail!("No web addresses were found.");
        }
        self.change("Make links", lock::MODIFY, |d| {
            for (page, found) in pages.iter().filter(|p| !p.1.is_empty()) {
                let all: Vec<_> = found.iter().map(|a| (a.rects.clone(), Target::Web { url: a.url.clone() })).collect();
                let goals = all.iter().map(|(_, t)| d.checked(t)).collect::<Result<Vec<_>>>()?;
                d.hang_links(*page, &all, &goals)?;
            }
            Ok(n)
        })
    }
}

/// A checked target, ready to be written.
enum Goal {
    Spot(usize, (f32, f32)),
    Url(String),
    View(usize, (f32, f32), f32),
    File(String),
}
impl Goal {
    fn write(&self, f: &Document, x: &mut Dictionary) -> Result<()> {
        match self {
            Goal::Spot(page, at) => x.set("Dest", xyz(f.page_iter().nth(*page).context("That page is not there.")?, *at)),
            Goal::View(..) => x.set("Dest", self.dest(f)?),
            _ => x.set("A", self.action(f)?),
        }
        Ok(())
    }
    fn dest(&self, f: &Document) -> Result<Object> {
        let page = |p: usize| f.page_iter().nth(p).context("That page is not there.");
        Ok(match self {
            Goal::View(p, at, zoom) => {
                let mut d = xyz(page(*p)?, *at);
                d.as_array_mut()?[4] = Object::Real((*zoom).into());
                d
            }
            Goal::Spot(p, at) => xyz(page(*p)?, *at),
            _ => Object::Null,
        })
    }
    fn action(&self, f: &Document) -> Result<Dictionary> {
        Ok(match self {
            Goal::Url(u) => dictionary! { "Type" => "Action", "S" => "URI", "URI" => Object::string_literal(u.as_str()) },
            Goal::File(path) => {
                let spec = dictionary! { "Type" => "Filespec", "F" => text_string(path), "UF" => text_string(path) };
                // Other PDF files open in the same program, everything else with its own.
                if path.to_lowercase().ends_with(".pdf") {
                    dictionary! { "Type" => "Action", "S" => "GoToR", "F" => spec, "D" => vec![Object::from(0), "Fit".into()] }
                } else {
                    dictionary! { "Type" => "Action", "S" => "Launch", "F" => spec }
                }
            }
            _ => dictionary! { "Type" => "Action", "S" => "GoTo", "D" => self.dest(f)? },
        })
    }
}

/// Makes a link do these things, one after the other.
fn chain(f: &mut Document, id: ObjectId, goals: &[Goal]) -> Result<()> {
    let mut x = f.get_dictionary(id)?.clone();
    ["A", "Dest", "PA"].iter().for_each(|k| drop(x.remove(k.as_bytes())));
    if let [one] = goals {
        one.write(f, &mut x)?;
    } else {
        let mut next: Option<Dictionary> = None;
        for g in goals.iter().rev() {
            let mut a = g.action(f)?;
            if let Some(n) = next {
                a.set("Next", n);
            }
            next = Some(a);
        }
        x.set("A", next.context("Choose what the link should open.")?);
    }
    f.objects.insert(id, x.into());
    Ok(())
}
fn set_frame(f: &mut Document, id: ObjectId, look: &LinkFrame, geo: &Geo) -> Result<()> {
    let width = if look.width.is_finite() { look.width.clamp(0.0, 20.0) } else { 0.0 };
    let x = f.get_dictionary_mut(id)?;
    x.remove(b"AP");
    x.remove(b"BS");
    x.set("Border", reals([0.0, 0.0, width]));
    if width == 0.0 {
        x.remove(b"C");
        return Ok(());
    }
    let mut style = line_style(width, look.dash);
    if look.under {
        style.as_dict_mut()?.set("S", "U");
    }
    if let Ok(d) = style.as_dict()?.get(b"D") {
        x.set("Border", vec![Object::Real(0.0), Object::Real(0.0), Object::Real(width.into()), d.clone()]);
    }
    x.set("BS", style);
    x.set("C", color(look.color));
    draw_frame(f, id, geo)
}
/// Draws the frame as its entries say, for viewers that leave this to the file.
fn draw_frame(f: &mut Document, id: ObjectId, geo: &Geo) -> Result<()> {
    let x = f.get_dictionary(id)?.clone();
    let (r, w) = (floats(f, &x, "Rect"), line_width(f, &x));
    let &[a, b, c, d] = &r[..] else { bail!("That link is no longer there.") };
    let (l, b, r, t) = (a.min(c), b.min(d), a.max(c), b.max(d));
    let style = dict(f, &x, "BS");
    let dots = style.map(|s| floats(f, s, "D")).unwrap_or_default();
    let ink = three(&floats(f, &x, "C")).unwrap_or([0; 3]);
    let h = w / 2.0;
    let path = if style.is_some_and(|s| name(f, s, "S") == "U") {
        // Below it as the page is seen, which may be turned.
        let (p, q) = (geo.view(l, b), geo.view(r, t));
        let y = p.1.max(q.1) - h;
        let (p, q) = (geo.page(p.0, y), geo.page(q.0, y));
        format!("{:.2} {:.2} m {:.2} {:.2} l S", p.0, p.1, q.0, q.1)
    } else {
        format!("{:.2} {:.2} {:.2} {:.2} re S", l + h, b + h, (r - l - w).max(0.0), (t - b - w).max(0.0))
    };
    let mut s = Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "FormType" => 1, "BBox" => reals([l, b, r, t]), "Resources" => Dictionary::new() }, format!("{} RG {w:.2} w {}{path}", rgb(ink), dash_op(&dots)).into_bytes());
    let _ = s.compress();
    let pic = f.add_object(s);
    f.get_dictionary_mut(id)?.set("AP", dictionary! { "N" => pic });
    Ok(())
}
/// The name of the other file in an action.
fn file_name(f: &Document, x: &Dictionary) -> Option<String> {
    let say = |o: &Object| lopdf::decode_text_string(o).ok().filter(|s| !s.is_empty());
    match get(f, x, "F")? {
        Object::Dictionary(d) => ["UF", "F", "Unix", "DOS", "Mac"].iter().find_map(|k| say(get(f, d, k)?)),
        o => say(o),
    }
}
/// A file name as PDF files write it: with slashes, and from the folder of the document if the file is near it.
fn portable(path: &Path, from: Option<&Path>) -> String {
    let text = path.to_string_lossy();
    if let Some(dir) = from.and_then(|p| p.parent()).filter(|_| path.is_absolute()) {
        let (a, b): (Vec<Component>, Vec<Component>) = (dir.components().collect(), path.components().collect());
        let same = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
        let up = a.len() - same;
        // Only what lies close by, because the rest will hardly be moved along with the document.
        if same > 1 && up <= 2 && same < b.len() {
            let rest = b[same..].iter().map(|c| c.as_os_str().to_string_lossy().into_owned());
            return std::iter::repeat_n("..".to_owned(), up).chain(rest).collect::<Vec<_>>().join("/");
        }
    }
    slashed(&text)
}
/// `C:\dir\file` as `/C/dir/file`.
fn slashed(path: &str) -> String {
    let text = path.replace('\\', "/");
    match text.as_bytes() {
        [c, b':', b'/', ..] if c.is_ascii_alphabetic() => format!("/{}{}", &text[..1], &text[2..]),
        _ => text,
    }
}
/// And back again, as this system writes it.
fn native(path: &str) -> PathBuf {
    let b = path.as_bytes();
    if cfg!(windows) && b.len() > 2 && b[0] == b'/' && b[1].is_ascii_alphabetic() && b[2] == b'/' {
        return PathBuf::from(format!("{}:{}", &path[1..2], &path[2..]));
    }
    PathBuf::from(path)
}

fn link(f: &mut Document, page: usize, id: usize) -> Result<&mut Dictionary> {
    let x = annot_dict(f, page, id)?;
    if x.get(b"Subtype").and_then(Object::as_name).ok() != Some(b"Link") {
        bail!("That link is no longer there.");
    }
    Ok(x)
}
/// Takes an annotation off its page, and out of the description of the document's structure.
pub(crate) fn drop_from_page(f: &mut Document, page: usize, id: usize) -> Result<()> {
    let p = f.page_iter().nth(page).context("That page is not there.")?;
    let mut gone = Ids::new();
    drop_annots(f, p, &|i| i == id, &mut gone)?;
    prune_struct(f, &mut gone, &Marks::new(), &HashMap::new())?;
    purge(f, &gone);
    Ok(())
}

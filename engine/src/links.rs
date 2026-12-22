//! Links: what they open, adding, changing and removing them, and finding web addresses in the text.
use crate::bookmarks::xyz;
use crate::{annot_dict, drawn::*, ffi::*, file::*, lock, Doc, Place, Rect};
use anyhow::{bail, Context, Result};
use lopdf::{dictionary, Dictionary, Document, Object};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Target {
    Page(Place),
    Web { url: String },
    /// Something this program does not open, such as another file or a script.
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
                let to = match (self.address(p.FPDFLink_GetAction(link)), self.place_page(p.FPDFLink_GetDest(self.raw.doc, link))) {
                    (Some(url), _) => Target::Web { url },
                    (_, Some(page)) => Target::Page(Place { page, y: None }),
                    _ => Target::Other,
                };
                out.push(LinkView { id: id as usize, rect, parts, to });
            }
        }
        Ok(out)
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
        self.add_links(page, &[(parts.to_vec(), to.clone())])
    }
    fn add_links(&mut self, page: usize, all: &[(Vec<Rect>, Target)]) -> Result<()> {
        let goals = all.iter().map(|(_, t)| self.checked(t)).collect::<Result<Vec<_>>>()?;
        self.change(if all.len() > 1 { "Add links" } else { "Add link" }, lock::MODIFY, |d| d.hang_links(page, all, &goals))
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
            let (l, b, r, t) = d.geo(page)?.page_rect(to);
            d.surgery(|f| {
                let x = link(f, page, id)?;
                x.set("Rect", reals([l, b, r, t]));
                // From now on the whole area counts.
                x.remove(b"QuadPoints");
                Ok(())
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
}
impl Goal {
    fn write(&self, f: &Document, x: &mut Dictionary) -> Result<()> {
        match self {
            Goal::Spot(page, at) => x.set("Dest", xyz(f.page_iter().nth(*page).context("That page is not there.")?, *at)),
            Goal::Url(u) => x.set("A", dictionary! { "Type" => "Action", "S" => "URI", "URI" => Object::string_literal(u.as_str()) }),
        }
        Ok(())
    }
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

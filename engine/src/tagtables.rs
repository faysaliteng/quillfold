//! Tables in the structure that screen readers follow: which cells are headings. Also what is wrong with the structure.
use crate::fields::{self, int, node};
use crate::file::{get, list, name};
use crate::lock::MODIFY;
use crate::tags::{elements, Elem};
use crate::{Doc, Rect, Result};
use anyhow::{bail, Context};
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId};
use serde::Serialize;
use std::collections::HashSet;

#[derive(Serialize, Clone, Debug)]
pub struct TagCell {
    pub text: String,
    pub head: bool,
    /// How many columns it takes.
    pub wide: usize,
}
#[derive(Serialize, Clone, Debug)]
pub struct TagTable {
    pub page: usize,
    /// Number of the object in the file.
    pub id: u32,
    pub rect: Option<Rect>,
    pub rows: Vec<Vec<TagCell>>,
    /// All cells of the first row, or of the first column, are headings.
    pub top: bool,
    pub side: bool,
}
/// Things in the structure that do not fit together.
#[derive(Serialize, Clone, Debug, Default)]
pub struct Faults {
    /// Rows, cells and parts of lists that are not inside of a table or list.
    pub misplaced: usize,
    /// Tables whose rows have different numbers of cells.
    pub uneven: usize,
    /// Descriptions inside of something that has a description itself, which are never read out.
    pub alt_inside: usize,
    /// Descriptions of nothing.
    pub alt_empty: usize,
    /// Links, comments and other things on the pages that the structure leaves out.
    pub notes: usize,
    /// Pages with sound, video or 3D.
    pub media: Vec<usize>,
}

/// The attributes of an element that are about tables.
fn attrs(d: &Document, id: ObjectId) -> Vec<Dictionary> {
    let Some(x) = node(d, id) else { return vec![] };
    let all = match get(d, x, "A") {
        Some(Object::Dictionary(a)) => vec![a.clone()],
        Some(Object::Array(_)) => list(d, x, "A").iter().filter_map(|o| d.dereference(o).ok()?.1.as_dict().ok().cloned()).collect(),
        _ => vec![],
    };
    all.into_iter().filter(|a| name(d, a, "O") == "Table").collect()
}
pub(crate) fn span(d: &Document, id: ObjectId, key: &str) -> usize {
    attrs(d, id).iter().map(|a| int(d, a, key)).find(|n| *n > 0).unwrap_or(1).clamp(1, 1000) as usize
}
/// Whether `i` lies inside of `up`.
fn within(all: &[Elem], mut i: usize, up: usize) -> bool {
    while let Some(u) = all[i].up {
        if u == up {
            return true;
        }
        i = u;
    }
    false
}
/// The rows of a table with their cells. A table in a cell has rows of its own.
fn rows(all: &[Elem], table: usize) -> Vec<(usize, Vec<usize>)> {
    let mine = |mut i: usize| loop {
        match all[i].up {
            Some(u) if u == table => break true,
            Some(u) if all[u].kind == "Table" => break false,
            Some(u) => i = u,
            None => break false,
        }
    };
    let all_rows = (table + 1..all.len()).filter(|&i| all[i].kind == "TR" && mine(i));
    all_rows.map(|r| (r, (r + 1..all.len()).filter(|&c| all[c].up == Some(r) && matches!(all[c].kind.as_str(), "TH" | "TD")).collect())).collect()
}
/// The column in which each cell starts. Cells that reach down from rows above push the others to the right.
fn columns(d: &Document, all: &[Elem], rows: &[(usize, Vec<usize>)]) -> (Vec<Vec<usize>>, Vec<usize>) {
    let mut down: HashSet<(usize, usize)> = HashSet::new();
    let (mut starts, mut widths) = (vec![], vec![]);
    for (y, (_, cells)) in rows.iter().enumerate() {
        let mut x = 0;
        let mut at = vec![];
        for &c in cells {
            while down.contains(&(y, x)) {
                x += 1;
            }
            at.push(x);
            let (w, h) = (span(d, all[c].id, "ColSpan"), span(d, all[c].id, "RowSpan").min(rows.len() - y));
            for dy in 1..h {
                down.extend((x..x + w).map(|x| (y + dy, x)));
            }
            x += w;
        }
        while down.contains(&(y, x)) {
            x += 1;
        }
        starts.push(at);
        widths.push(x);
    }
    (starts, widths)
}

/// The words of a cell. One word can be made of several marks that touch each other.
fn join<'a>(marks: impl Iterator<Item = &'a (Rect, String)>) -> String {
    let mut out = String::new();
    let mut last: Option<Rect> = None;
    for (r, t) in marks.filter(|m| !m.1.trim().is_empty()) {
        let apart = last.is_some_and(|l| (r.y - l.y).abs() > l.h / 2.0 || r.x - l.x - l.w > 0.34 * r.h || r.x < l.x);
        out += if apart && !out.ends_with(char::is_whitespace) && !t.starts_with(char::is_whitespace) { " " } else { "" };
        out += t;
        last = Some(*r);
    }
    out.trim().chars().take(60).collect()
}

pub(crate) fn faults(d: &Document) -> Faults {
    let all = elements(d);
    let mut f = Faults::default();
    let tagged = !all.is_empty();
    let kind = |i: Option<usize>| i.map_or("", |u| all[u].kind.as_str());
    // Whether something with content lies in each element.
    let mut full = vec![false; all.len()];
    for i in (0..all.len()).rev() {
        full[i] |= !all[i].marks.is_empty() || !all[i].annots.is_empty();
        if let (true, Some(u)) = (full[i], all[i].up) {
            full[u] = true;
        }
    }
    for (i, e) in all.iter().enumerate() {
        let up = kind(e.up);
        let fits = match e.kind.as_str() {
            "TR" => matches!(up, "Table" | "THead" | "TBody" | "TFoot"),
            "THead" | "TBody" | "TFoot" => up == "Table",
            "TH" | "TD" => up == "TR",
            "LI" => up == "L",
            "LBody" => up == "LI",
            _ => true,
        };
        f.misplaced += !fits as usize;
        if e.kind == "Table" {
            let r = rows(&all, i);
            let w = columns(d, &all, &r).1;
            f.uneven += w.windows(2).any(|p| p[0] != p[1]) as usize;
        }
        if !e.alt.trim().is_empty() {
            f.alt_empty += !full[i] as usize;
            let mut u = e.up;
            while let Some(k) = u {
                if !all[k].alt.trim().is_empty() {
                    f.alt_inside += 1;
                    break;
                }
                u = all[k].up;
            }
        }
    }
    let known: HashSet<ObjectId> = all.iter().flat_map(|e| e.annots.iter().copied()).collect();
    for (i, p) in d.page_iter().enumerate() {
        let Some(x) = node(d, p) else { continue };
        for o in list(d, x, "Annots") {
            let Ok((id, Object::Dictionary(a))) = d.dereference(&o) else { continue };
            let what = name(d, a, "Subtype");
            if matches!(what.as_str(), "Screen" | "Movie" | "Sound" | "RichMedia" | "3D") && f.media.last() != Some(&i) {
                f.media.push(i);
            }
            // Fields are counted on their own, and what is hidden is not read out.
            let hidden = int(d, a, "F") & fields::HIDDEN != 0;
            f.notes += (tagged && !hidden && !matches!(what.as_str(), "Widget" | "Popup" | "PrinterMark" | "") && id.is_none_or(|i| !known.contains(&i))) as usize;
        }
    }
    f
}

impl Doc {
    /// The tables that begin on a page.
    pub fn tables(&mut self, page: usize) -> Result<Vec<TagTable>> {
        let d = self.parsed()?;
        let all = elements(&d);
        if !all.iter().any(|e| e.kind == "Table") {
            return Ok(vec![]);
        }
        let shown = self.shown(page)?;
        let mut out = vec![];
        for i in (0..all.len()).filter(|&i| all[i].kind == "Table") {
            let all = &all;
            let inside = |c: usize| (c..all.len()).filter(move |&j| j == c || within(all, j, c));
            let marks: Vec<(usize, i64)> = inside(i).flat_map(|j| all[j].marks.iter().copied()).collect();
            if marks.first().map(|m| m.0) != Some(page) {
                continue;
            }
            let r = rows(all, i);
            let (starts, _) = columns(&d, all, &r);
            let cell = |c: usize| TagCell {
                text: join(inside(c).flat_map(|j| &all[j].marks).filter(|m| m.0 == page).filter_map(|m| shown.marks.get(&m.1))),
                head: all[c].kind == "TH",
                wide: span(&d, all[c].id, "ColSpan"),
            };
            let mut heads = (r.first().is_some_and(|r| !r.1.is_empty()), !r.is_empty());
            for (y, (_, cells)) in r.iter().enumerate() {
                for (k, &c) in cells.iter().enumerate() {
                    let th = all[c].kind == "TH";
                    heads.0 &= y > 0 || th;
                    heads.1 &= starts[y][k] > 0 || th;
                }
            }
            out.push(TagTable {
                page,
                id: all[i].id.0,
                rect: marks.iter().filter(|m| m.0 == page).filter_map(|m| shown.marks.get(&m.1)).map(|m| m.0).reduce(Rect::union),
                rows: r.iter().map(|r| r.1.iter().copied().map(&cell).collect()).collect(),
                top: heads.0,
                side: heads.1,
            });
        }
        Ok(out)
    }

    /// Says whether the first row and the first column of a table are headings. All other cells are plain ones then.
    pub fn set_table_heads(&mut self, id: u32, top: bool, side: bool) -> Result<()> {
        self.change("Set table headings", MODIFY, |doc| {
            doc.surgery(|d| {
                let all = elements(d);
                let table = all.iter().position(|e| e.id.0 == id && e.kind == "Table").context("This table is no longer there.")?;
                let r = rows(&all, table);
                if r.iter().all(|r| r.1.is_empty()) {
                    bail!("This table has no cells.");
                }
                let (starts, _) = columns(d, &all, &r);
                for (y, (_, cells)) in r.iter().enumerate() {
                    for (k, &c) in cells.iter().enumerate() {
                        let scope = if top && y == 0 { Some("Column") } else if side && starts[y][k] == 0 { Some("Row") } else { None };
                        set_cell(d, all[c].id, scope)?;
                    }
                }
                Ok(())
            })
        })
    }
}
fn set_cell(d: &mut Document, id: ObjectId, scope: Option<&str>) -> Result<()> {
    let x = d.get_dictionary(id)?.clone();
    // What other attributes the cell has, such as how many columns it takes, stays.
    let mut own: Vec<Object> = match x.get(b"A") {
        Ok(Object::Array(a)) => a.clone(),
        Ok(Object::Reference(r)) => match d.get_object(*r) {
            Ok(Object::Array(a)) => a.clone(),
            _ => vec![Object::Reference(*r)],
        },
        Ok(o) => vec![o.clone()],
        Err(_) => vec![],
    };
    for o in own.iter_mut() {
        let Some(mut a) = d.dereference(o).ok().and_then(|v| v.1.as_dict().ok().cloned()).filter(|a| name(d, a, "O") == "Table" && (a.has(b"Scope") || a.has(b"Headers"))) else { continue };
        a.remove(b"Scope");
        // This names the headings of a cell one by one, and would still name the old ones.
        a.remove(b"Headers");
        *o = a.into();
    }
    own.retain(|o| o.as_dict().map_or(true, |a| a.len() > 1));
    if let Some(s) = scope {
        own.push(dictionary! { "O" => "Table", "Scope" => s }.into());
    }
    let x = d.get_dictionary_mut(id)?;
    x.set("S", if scope.is_some() { "TH" } else { "TD" });
    match own.len() {
        0 => drop(x.remove(b"A")),
        1 => x.set("A", own.remove(0)),
        _ => x.set("A", own),
    }
    Ok(())
}

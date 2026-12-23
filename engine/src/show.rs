//! How a document opens and is presented: the first view, the change from page to page, and how long each page stays.
use crate::{ffi::*, file::*, lock::MODIFY, props::opens, Doc, Props, Rect};
use anyhow::{bail, Result};
use lopdf::{dictionary, Dictionary, Document, Object};
use serde::{Deserialize, Serialize};

/// How a page appears in full screen.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(default)]
pub struct Turn {
    /// Empty for none, else one of `TURNS`, or `other` for one that is only known by its name in the file.
    pub effect: String,
    /// Seconds that the change takes.
    pub time: f32,
    /// Seconds until the next page comes by itself. None: it waits.
    pub stay: Option<f32>,
}
/// Our name, the name in the file.
const TURNS: [(&str, &str); 8] = [("fade", "Fade"), ("slide", "Push"), ("cover", "Cover"), ("wipe", "Wipe"), ("grow", "Box"), ("dissolve", "Dissolve"), ("blinds", "Blinds"), ("split", "Split")];
/// A file that is larger is not read as a whole only to see how it wants to open.
const BIG: usize = 40 << 20;

fn number(f: &Document, x: &Dictionary, key: &str) -> Option<f32> {
    get(f, x, key).and_then(|v| v.as_float().ok()).filter(|v| v.is_finite() && *v >= 0.0)
}

impl Doc {
    /// Draws, or does something else, while every line of a page is as thin as the screen can show. Only for looking: nothing of it gets into the file.
    pub fn with_thin_lines<T>(&mut self, page: usize, f: impl FnOnce(&mut Doc) -> Result<T>) -> Result<T> {
        let (h, p) = (self.raw.page(page)?, self.p);
        let mut wide = vec![];
        let set = |o: FPDF_PAGEOBJECT, w: f32| unsafe { p.FPDFPageObj_SetStrokeWidth(o, w) };
        unsafe {
            let mut todo: Vec<FPDF_PAGEOBJECT> = (0..p.FPDFPage_CountObjects(h)).map(|k| p.FPDFPage_GetObject(h, k)).collect();
            while let Some(o) = todo.pop() {
                match p.FPDFPageObj_GetType(o) as u32 {
                    FPDF_PAGEOBJ_FORM => todo.extend((0..p.FPDFFormObj_CountObjects(o)).map(|j| p.FPDFFormObj_GetObject(o, j as _))),
                    FPDF_PAGEOBJ_PATH => {
                        let mut w = 0.0;
                        if p.FPDFPageObj_GetStrokeWidth(o, &mut w) != 0 && w > 0.0 {
                            set(o, 0.0);
                            wide.push((o, w));
                        }
                    }
                    _ => {}
                }
            }
        }
        let round = self.raw.round;
        let r = f(self);
        if self.raw.round == round {
            for (o, w) in wide {
                set(o, w);
            }
        } else {
            // Its lines may be gone. If not, the page must not stay as it is.
            self.raw.drop_page(page);
        }
        r
    }
    /// How each page appears.
    pub fn turns(&mut self) -> Result<Vec<Turn>> {
        let f = self.parsed()?;
        let turns: Vec<Turn> = f
            .page_iter()
            .map(|p| {
                let Ok(x) = f.get_dictionary(p) else { return Turn::default() };
                let t = dict(&f, x, "Trans");
                let kind = t.map(|t| name(&f, t, "S")).unwrap_or_default();
                let effect = match &*kind {
                    "" | "R" => "",
                    "Uncover" | "Fly" => "slide",
                    "Glitter" => "dissolve",
                    k => TURNS.iter().find(|x| x.1 == k).map_or("other", |x| x.0),
                };
                Turn { effect: effect.into(), time: t.and_then(|t| number(&f, t, "D")).unwrap_or(1.0), stay: number(&f, x, "Dur") }
            })
            .collect();
        Ok(turns)
    }
    /// Sets how some pages appear.
    pub fn set_turns(&mut self, pages: &[usize], t: &Turn) -> Result<()> {
        self.check(pages)?;
        let kind = TURNS.iter().find(|x| x.0 == t.effect).map(|x| x.1);
        if kind.is_none() && !t.effect.is_empty() {
            bail!("This way of changing pages is not known.");
        }
        self.change("Page change", MODIFY, |d| {
            d.surgery(|f| {
                let ids: Vec<_> = f.page_iter().enumerate().filter(|(i, _)| pages.contains(i)).map(|(_, p)| p).collect();
                for id in ids {
                    let x = f.get_dictionary_mut(id)?;
                    match kind {
                        Some(k) => x.set("Trans", dictionary! { "Type" => "Trans", "S" => k, "D" => Object::Real(t.time.clamp(0.1, 30.0) as f64) }),
                        None => drop(x.remove(b"Trans")),
                    }
                    match t.stay {
                        Some(s) => x.set("Dur", Object::Real(s.clamp(0.0, 86400.0) as f64)),
                        None => drop(x.remove(b"Dur")),
                    }
                }
                Ok(())
            })
        })
    }
    /// How the file wants to be opened. None if it does not say, or if it is so large that looking would take long.
    pub fn opening(&mut self) -> Result<Option<Props>> {
        let look = |f: lopdf::Document| opens(&f, &f.page_iter().collect::<Vec<_>>());
        // The first page waits for this, so the file is not written for it, unless it can only be read that way.
        let p = match self.untouched() {
            Some(b) if b.len() > BIG => return Ok(None),
            Some(b) => crate::whole(b).and_then(look).ok(),
            None => None,
        };
        let p = match p {
            Some(p) => p,
            None if self.bytes()?.len() > BIG => return Ok(None),
            None => look(self.parsed()?)?,
        };
        Ok((p != Props { panel: "none".into(), ..Props::default() }).then_some(p))
    }
    /// The part of a page where there is something to see.
    pub fn content_box(&mut self, page: usize) -> Result<Rect> {
        self.check(&[page])?;
        let (w, h) = self.geo(page)?.size();
        let scale = (1200.0 / w.max(h)).min(2.0);
        let (pw, ph, px) = self.as_seen(|d| d.render(page, scale, None))?;
        let (pw, ph) = (pw as usize, ph as usize);
        let all = Rect { x: 0.0, y: 0.0, w, h };
        let at = |x: usize, y: usize| &px[(y * pw + x) * 4..(y * pw + x) * 4 + 3];
        let same = |a: &[u8], b: &[u8]| (0..3).all(|i| a[i].abs_diff(b[i]) < 12);
        if pw < 3 || ph < 3 {
            return Ok(all);
        }
        // The colour of the paper is that of the corners. If they differ, a picture fills the page.
        let paper = at(1, 1).to_vec();
        if ![(pw - 2, 1), (1, ph - 2), (pw - 2, ph - 2)].iter().all(|&(x, y)| same(at(x, y), &paper)) {
            return Ok(all);
        }
        let (mut x0, mut y0, mut x1, mut y1) = (pw, ph, 0, 0);
        for y in 0..ph {
            for x in 0..pw {
                if !same(at(x, y), &paper) {
                    (x0, x1, y0, y1) = (x0.min(x), x1.max(x + 1), y0.min(y), y1.max(y + 1));
                }
            }
        }
        if x1 <= x0 {
            return Ok(all);
        }
        Ok(Rect { x: x0 as f32 / scale, y: y0 as f32 / scale, w: (x1 - x0) as f32 / scale, h: (y1 - y0) as f32 / scale }.grow(1.0).meet(all))
    }
}

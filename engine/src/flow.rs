//! Text that runs on from one box into the next one, which may stand on another page.
//! The window decides where lines end. Each page keeps a note about the boxes on it, so that a box that has become empty is not forgotten.
use super::*;
use crate::file;
use lopdf::{text_string, Dictionary, Object, ObjectId};

/// A box that belongs to a flow.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(default)]
pub struct FlowBox {
    /// The number of the flow, of the box, and its place among the others.
    pub flow: u32,
    pub id: u32,
    pub nth: u32,
    pub page: usize,
    /// Where its first line begins, on the page as displayed.
    pub x: f32,
    pub y: f32,
    pub w: f32,
    /// How far below its first line the last one may be.
    pub h: f32,
    /// The paragraphs that are in it now.
    pub ids: Vec<usize>,
}
/// New lines for the box of one page.
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct FlowStep {
    pub page: usize,
    pub ids: Vec<usize>,
    pub lines: Lines,
    /// Boxes of other pages whose letters come here. Their lines are counted on from those of this box.
    pub from: Vec<(usize, Vec<usize>)>,
}
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct Flow {
    pub flow: u32,
    /// Puts so many empty pages in front of this one first, as large as the one before it. All numbers count them already.
    pub add: Option<(usize, usize)>,
    pub steps: Vec<FlowStep>,
    /// All boxes of the flow. With none, the boxes no longer belong together.
    pub boxes: Vec<FlowBox>,
}

const KEY: &str = "Flows";

fn owner<'a>(d: &'a lopdf::Document, page: &'a Dictionary) -> Option<&'a Dictionary> {
    file::dict(d, file::dict(d, file::dict(d, page, "PieceInfo")?, "Quillfold")?, "Private")
}
/// The boxes that a page tells about, in its own coordinates.
fn noted(d: &lopdf::Document, page: ObjectId) -> Vec<FlowBox> {
    let read = || serde_json::from_slice(file::get(d, owner(d, d.get_dictionary(page).ok()?)?, KEY)?.as_str().ok()?).ok();
    read().unwrap_or_default()
}
fn note(d: &mut lopdf::Document, page: ObjectId, list: &[FlowBox]) -> Result<()> {
    let mut p = d.get_dictionary(page)?.clone();
    let info = file::own(d, &mut p, "PieceInfo");
    let mine = file::own(d, info, "Quillfold");
    let private = file::own(d, mine, "Private");
    if list.is_empty() {
        private.remove(KEY.as_bytes());
        if private.is_empty() {
            info.remove(b"Quillfold");
        }
        if info.is_empty() {
            p.remove(b"PieceInfo");
        }
    } else {
        private.set(KEY, Object::string_literal(serde_json::to_string(list)?));
        let now = text_string(&crate::shapes::date());
        mine.set("LastModified", now.clone());
        p.set("LastModified", now);
    }
    d.objects.insert(page, p.into());
    Ok(())
}

impl Doc {
    /// The boxes of a flow, in order.
    pub fn flow_boxes(&mut self, flow: u32) -> Result<Vec<FlowBox>> {
        let d = self.parsed()?;
        let mut all: Vec<FlowBox> = d.page_iter().enumerate().flat_map(|(i, p)| noted(&d, p).into_iter().map(move |b| FlowBox { page: i, ..b })).filter(|b| b.flow == flow).collect();
        for b in &mut all {
            (b.x, b.y) = self.geo(b.page)?.view(b.x, b.y);
            let t = self.page_text(b.page)?;
            b.ids = (0..t.blocks.len()).filter(|&i| t.blocks[i].lines[0].box_id() == Some(b.id)).collect();
        }
        all.sort_by_key(|b| b.nth);
        // A copy of a page says the same as the page itself, which comes first.
        let mut seen = HashSet::new();
        all.retain(|b| seen.insert(b.id));
        Ok(all)
    }

    /// The numbers of the boxes that these paragraphs are, as far as they belong to a flow.
    pub(crate) fn flow_ids(&mut self, page: usize, ids: &[usize]) -> Result<Vec<u32>> {
        let t = self.page_text(page)?;
        let own: Vec<u32> = ids.iter().filter_map(|&i| t.blocks.get(i)?.lines[0].box_id()).collect();
        if own.is_empty() {
            return Ok(own);
        }
        let d = self.parsed()?;
        let Some(p) = d.page_iter().nth(page) else { return Ok(vec![]) };
        Ok(noted(&d, p).iter().map(|b| b.id).filter(|b| own.contains(b)).collect())
    }
    /// Text no longer runs through boxes that someone has deleted.
    pub(crate) fn leave_flows(&mut self, page: usize, gone: &[u32]) -> Result<()> {
        if gone.is_empty() {
            return Ok(());
        }
        self.surgery(|x| {
            let p = x.page_iter().nth(page).ok_or_else(|| anyhow::anyhow!("There is no page there."))?;
            let left: Vec<FlowBox> = noted(x, p).into_iter().filter(|b| !gone.contains(&b.id)).collect();
            note(x, p, &left)
        })
    }

    /// Writes the lines of several boxes that belong together, as one step.
    pub fn flow_text(&mut self, f: &Flow) -> Result<()> {
        self.change("Edit text", crate::lock::MODIFY, |d| {
            if let Some((at, count)) = f.add {
                if at == 0 || at > d.page_count() {
                    bail!("There is no page there.");
                }
                let (w, h) = d.geo(at - 1)?.size();
                for _ in 0..count.min(100) {
                    d.new_page(at, w, h)?;
                }
                d.start = None;
            }
            // A page gives its letters away only after those that need them were written.
            let mut left: Vec<&FlowStep> = f.steps.iter().collect();
            while !left.is_empty() {
                let next = (0..left.len()).find(|&i| !left.iter().enumerate().any(|(k, s)| k != i && s.from.iter().any(|x| x.0 == left[i].page)));
                let Some(next) = next else { bail!("These boxes need each other's text.") };
                let s = left.remove(next);
                d.careful(s.page, &|d| Ok(((), d.write_lines(s.page, &s.ids, &s.lines, &s.from)?)))?;
            }
            let mut boxes = f.boxes.clone();
            for b in &mut boxes {
                (b.x, b.y) = d.geo(b.page)?.page(b.x, b.y);
                b.flow = f.flow;
            }
            d.surgery(|x| {
                for (i, p) in x.page_iter().enumerate().collect::<Vec<_>>() {
                    let old = noted(x, p);
                    let mut new: Vec<FlowBox> = old.iter().filter(|b| b.flow != f.flow).cloned().collect();
                    new.extend(boxes.iter().filter(|b| b.page == i).map(|b| FlowBox { ids: vec![], page: 0, ..b.clone() }));
                    if new != old {
                        note(x, p, &new)?;
                    }
                }
                Ok(())
            })
        })
    }
}

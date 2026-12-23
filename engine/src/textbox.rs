//! Text boxes and callouts: comments whose words are written on the page and can be changed again.
use crate::looks::{dash_of, dash_op, fade, line_style, Dash};
use crate::{annot_dict, drawn::*, file::*, lock, Doc, Geo, Rect, Restyle};
use anyhow::{bail, Result};
use lopdf::{dictionary, text_string, Dictionary, Document, Object};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Clone, PartialEq)]
pub struct TextBox {
    /// The box itself, without the line of a callout.
    pub rect: Rect,
    pub text: String,
    pub size: f32,
    pub color: [u8; 3],
    #[serde(default)]
    pub family: Option<String>,
    #[serde(default)]
    pub bold: bool,
    /// Colour and width of the line around it.
    #[serde(default)]
    pub border: Option<[u8; 3]>,
    pub width: f32,
    #[serde(default)]
    pub fill: Option<[u8; 3]>,
    /// What the arrow of a callout points at.
    #[serde(default)]
    pub tip: Option<(f32, f32)>,
}

/// What other programs have no entry for is kept under this name.
pub(crate) const OWN: &str = "Quillfold";

/// The line of a callout: from the tip over a bend to the middle of the nearest side.
fn arm(b: Rect, tip: Pt) -> Option<[Pt; 3]> {
    let (cx, cy) = (b.x + b.w / 2.0, b.y + b.h / 2.0);
    let (dx, dy) = ((b.x - tip.0).max(tip.0 - b.x - b.w), (b.y - tip.1).max(tip.1 - b.y - b.h));
    if dx <= 0.0 && dy <= 0.0 {
        return None;
    }
    let bend = dx.max(dy).min(18.0);
    Some(if dx >= dy {
        let (x, out) = if tip.0 < b.x { (b.x, -bend) } else { (b.x + b.w, bend) };
        [tip, (x + out, cy), (x, cy)]
    } else {
        let (y, out) = if tip.1 < b.y { (b.y, -bend) } else { (b.y + b.h, bend) };
        [tip, (cx, y + out), (cx, y)]
    })
}

impl Doc {
    /// Adds a text box. It becomes taller if the text needs more room. Returns its place.
    pub fn add_textbox(&mut self, page: usize, new: &TextBox) -> Result<Rect> {
        self.change(if new.tip.is_some() { "Add callout" } else { "Add text box" }, lock::COMMENT, |d| d.write_textbox(page, None, new))
    }
    /// Gives a text box new words, another place or another look.
    pub fn set_textbox(&mut self, page: usize, id: usize, new: &TextBox) -> Result<Rect> {
        self.change("Change text box", lock::COMMENT, |d| d.write_textbox(page, Some(id), new))
    }
    pub(crate) fn write_textbox(&mut self, page: usize, id: Option<usize>, new: &TextBox) -> Result<Rect> {
        self.write_box(page, id, new, None)
    }
    /// Without `dash`, the frame keeps the kind of line that it has.
    pub(crate) fn write_box(&mut self, page: usize, id: Option<usize>, new: &TextBox, dash: Option<Dash>) -> Result<Rect> {
        if new.text.trim().is_empty() {
            bail!("Write something in the text box first.");
        }
        let dash = match (dash, id) {
            (Some(d), _) => d,
            (None, Some(id)) => self.annot_copy(page, id).map(|(f, x)| dash_of(&f, &x))?,
            _ => Dash::Solid,
        };
        let size = new.size.clamp(2.0, 400.0);
        let width = if new.border.is_some() { new.width.clamp(0.1, 30.0) } else { 0.0 };
        let room = 3.0 + width;
        let style = Restyle { family: new.family.clone(), size: Some(size), color: Some(new.color), bold: Some(new.bold), italic: None };
        let w = new.rect.w.max(size + 2.0 * room);
        let words = self.words(new.text.trim_end(), w - 2.0 * room, &style)?;
        let (_, tall) = words.size();
        let b = Rect { w, h: new.rect.h.max(tall + 2.0 * room), ..new.rect };
        let geo = self.geo(page)?;

        let arm = new.tip.and_then(|t| arm(b, t));
        let line = if width > 0.0 { width } else { 1.0 };
        let head = 6.0 + 2.0 * line;
        let rect = arm.map_or(b, |a| around(&a).unwrap().grow(head).union(b));
        let frame = Frame { rect, geo };
        let edge = new.border.unwrap_or(new.color);
        let mut ops = String::new();
        if let Some([tip, bend, end]) = arm {
            let far = (bend.0 - tip.0).hypot(bend.1 - tip.1).max(0.01);
            let (dx, dy) = ((bend.0 - tip.0) / far, (bend.1 - tip.1) / far);
            let back = (tip.0 + dx * head, tip.1 + dy * head);
            let side = |k: f32| (back.0 - dy * head * k, back.1 + dx * head * k);
            ops += &format!("{} RG {} rg {line:.2} w 1 j {}S {}f ", rgb(edge), rgb(edge), frame.path(&[back, bend, end], false), frame.path(&[tip, side(0.4), side(-0.4)], true));
        }
        let inner = b.grow(-width / 2.0);
        let (x, y) = frame.at((inner.x, inner.y + inner.h));
        let shape = format!("{x:.2} {y:.2} {:.2} {:.2} re ", inner.w, inner.h);
        let style = line_style(width, dash);
        let dots = style.as_dict().ok().and_then(|s| s.get(b"D").ok()?.as_array().ok()).map_or(String::new(), |d| dash_op(&d.iter().filter_map(|v| v.as_float().ok()).map(|v| v as f32).collect::<Vec<_>>()));
        ops += &match (new.fill, width > 0.0) {
            (Some(c), true) => format!("{} rg {} RG {width:.2} w 0 j {dots}{shape}B ", rgb(c), rgb(edge)),
            (Some(c), false) => format!("{} rg {shape}f ", rgb(c)),
            (None, true) => format!("{} RG {width:.2} w 0 j {dots}{shape}S ", rgb(edge)),
            _ => String::new(),
        };
        let (x, y) = frame.at((b.x + room, b.y + room + tall));
        ops += &words.show("T", (x, y));

        let (o, n) = (geo.page_rect(rect), geo.page_rect(b));
        let mut own = Dictionary::new();
        if let Some(c) = new.border {
            own.set("Border", color(c));
        }
        if let Some(t) = &new.family {
            own.set("Family", text_string(t));
        }
        own.set("Bold", new.bold);
        let mut set = dictionary! {
            "Rect" => frame.place(),
            "RD" => reals([n.0 - o.0, o.3 - n.3, o.2 - n.2, n.1 - o.1]),
            "Contents" => text_string(new.text.trim_end()),
            "DA" => Object::string_literal(format!("{} rg /Helv {size} Tf", rgb(new.color))),
            "DS" => text_string(&format!("font: {}{size}pt Helvetica,sans-serif; color:#{}", if new.bold { "bold " } else { "" }, new.color.map(|c| format!("{c:02x}")).concat())),
            "BS" => style,
            "IT" => if arm.is_some() { "FreeTextCallout" } else { "FreeText" },
            "Q" => 0,
            OWN => own
        };
        // On a turned page, others write the text the right way up only if they are told.
        let (a, z) = (geo.page(0.0, 0.0), geo.page(1.0, 0.0));
        let turned = (z.1 - a.1).atan2(z.0 - a.0).to_degrees().round().rem_euclid(360.0) as i64;
        if turned != 0 {
            set.set("Rotate", turned);
        }
        if let Some(c) = new.fill {
            set.set("C", color(c));
        }
        if let Some(a) = arm {
            set.set("CL", reals(a.iter().flat_map(|p| <[f32; 2]>::from(geo.page(p.0, p.1)))));
            set.set("LE", "ClosedArrow");
        }
        let mut x = Dictionary::new();
        self.sign_off(&mut x, id.is_none());
        self.surgery(|f| {
            let words = words.put(f)?;
            set.set("AP", frame.picture(f, ops, dictionary! { "XObject" => dictionary! { "T" => words } }));
            set.iter().for_each(|(k, v)| x.set(k.clone(), v.clone()));
            match id {
                None => {
                    x.set("Subtype", "FreeText");
                    hang(f, page, x)?;
                }
                Some(id) => {
                    let old = annot_dict(f, page, id)?;
                    if old.get(b"Subtype").and_then(Object::as_name).ok() != Some(b"FreeText") {
                        bail!("That text box is no longer there.");
                    }
                    // Whatever described the old look, and a second copy of the text with its style.
                    ["C", "CL", "LE", "RC", "BE", "Rotate", "Border", "AS"].iter().for_each(|k| drop(old.remove(k.as_bytes())));
                    x.iter().for_each(|(k, v)| old.set(k.clone(), v.clone()));
                    let id = annot_id(f, page, id)?;
                    fade(f, id)?;
                }
            }
            Ok(())
        })?;
        Ok(b)
    }

    /// Reads a text box, also one that another program made.
    pub fn textbox(&mut self, page: usize, id: usize) -> Result<TextBox> {
        let geo = self.geo(page)?;
        let (f, x) = self.annot_copy(page, id)?;
        if name(&f, &x, "Subtype") != "FreeText" {
            bail!("That text box is no longer there.");
        }
        Ok(read(&f, &x, &geo))
    }
}

pub(crate) fn three(v: &[f32]) -> Option<[u8; 3]> {
    let c = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    match *v {
        [g] => Some([c(g); 3]),
        [r, g, b] => Some([c(r), c(g), c(b)]),
        [cy, m, y, k] => Some([cy, m, y].map(|v| c((1.0 - v) * (1.0 - k)))),
        _ => None,
    }
}
pub(crate) fn read(f: &Document, x: &Dictionary, geo: &Geo) -> TextBox {
    let r = floats(f, x, "Rect");
    let (l, b, r, t) = if let &[a, b, c, d] = &r[..] { (a.min(c), b.min(d), a.max(c), b.max(d)) } else { (0.0, 0.0, 100.0, 20.0) };
    let inside = match floats(f, x, "RD")[..] {
        [a, u, c, d] if l + a < r - c && b + d < t - u => (l + a.max(0.0), b + d.max(0.0), r - c.max(0.0), t - u.max(0.0)),
        _ => (l, b, r, t),
    };
    // The instructions that set the font and the colour of the text.
    let da = get(f, x, "DA").and_then(|o| o.as_str().ok()).map(|s| String::from_utf8_lossy(s).into_owned()).unwrap_or_default();
    let words: Vec<&str> = da.split_whitespace().collect();
    let before = |op: &str, n: usize| {
        let i = words.iter().rposition(|w| *w == op)?;
        words.get(i.checked_sub(n)?..i)?.iter().map(|w| w.parse::<f32>().ok()).collect::<Option<Vec<_>>>()
    };
    let ink = before("rg", 3).or_else(|| before("g", 1)).or_else(|| before("k", 4)).and_then(|v| three(&v)).unwrap_or([0; 3]);
    let size = before("Tf", 1).map_or(12.0, |v| v[0]);
    let width = dict(f, x, "BS").and_then(|b| get(f, b, "W")?.as_float().ok()).map(|w| w as f32);
    let own = dict(f, x, OWN);
    let border = match own {
        Some(o) => three(&floats(f, o, "Border")),
        // Without an entry for it, the line has the colour of the text.
        None => (width.unwrap_or(1.0) > 0.0).then_some(ink),
    };
    let tip = floats(f, x, "CL");
    TextBox {
        rect: geo.view_rect(inside.0, inside.1, inside.2, inside.3),
        text: string(f, x, "Contents").replace("\r\n", "\n").replace('\r', "\n"),
        size: if size > 1.0 { size } else { 12.0 },
        color: ink,
        family: own.map(|o| string(f, o, "Family")).filter(|t| !t.is_empty()),
        bold: own.is_some_and(|o| get(f, o, "Bold").is_some_and(|b| b.as_bool().unwrap_or(false))),
        border,
        width: width.filter(|w| *w > 0.0).unwrap_or(1.0),
        fill: three(&floats(f, x, "C")),
        tip: (tip.len() >= 4).then(|| geo.view(tip[0], tip[1])),
    }
}

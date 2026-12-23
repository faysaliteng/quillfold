//! How comments look: reading and changing the colour, the lines, the letters and the opacity of those that are there.
//! Also the words that marks cover, moving and removing several at once, and comments that act as one.
use crate::annots::smooth;
use crate::outlines::{cloud, Extent};
use crate::textbox::{three, OWN};
use crate::{annot_dict, drawn::*, ffi::FS_POINTF, file::*, lock, Doc, Geo, Rect};
use anyhow::{bail, Context, Result};
use lopdf::content::Content;
use lopdf::{dictionary, Dictionary, Document, Object, ObjectId, Stream};
use serde::{Deserialize, Deserializer, Serialize};

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Default)]
#[serde(rename_all = "lowercase")]
pub enum Dash {
    #[default]
    Solid,
    Dashed,
    Long,
    Dotted,
    Mixed,
    /// Small arcs in a row, for closed shapes.
    Cloud,
}

/// What stands at the end of a line. The names are those of the file format.
#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq, Default)]
pub enum LineEnd {
    #[default]
    None,
    OpenArrow,
    ClosedArrow,
    ROpenArrow,
    RClosedArrow,
    Butt,
    Slash,
    Square,
    Circle,
    Diamond,
}
const TIPS: [(LineEnd, &str); 10] = [
    (LineEnd::None, "None"),
    (LineEnd::OpenArrow, "OpenArrow"),
    (LineEnd::ClosedArrow, "ClosedArrow"),
    (LineEnd::ROpenArrow, "ROpenArrow"),
    (LineEnd::RClosedArrow, "RClosedArrow"),
    (LineEnd::Butt, "Butt"),
    (LineEnd::Slash, "Slash"),
    (LineEnd::Square, "Square"),
    (LineEnd::Circle, "Circle"),
    (LineEnd::Diamond, "Diamond"),
];
impl LineEnd {
    fn name(self) -> &'static str {
        TIPS.iter().find(|t| t.0 == self).unwrap().1
    }
    fn of(name: &str) -> LineEnd {
        TIPS.iter().find(|t| t.1 == name).map_or(LineEnd::None, |t| t.0)
    }
    fn full(self) -> bool {
        matches!(self, LineEnd::ClosedArrow | LineEnd::RClosedArrow | LineEnd::Square | LineEnd::Circle | LineEnd::Diamond)
    }
}

/// The pictures for notes. The first seven are those that every viewer knows.
pub const NOTE_PICTURES: [&str; 10] = ["Note", "Comment", "Help", "Key", "Insert", "NewParagraph", "Paragraph", "Check", "Cross", "Star"];

/// How a comment looks. When reading, what a kind of comment does not have is left out. When changing, what is left out stays.
#[derive(Serialize, Deserialize, Debug, Clone, Default, PartialEq)]
#[serde(default)]
pub struct Look {
    /// The colour of its line, or of the letters of a text box.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub color: Option<[u8; 3]>,
    /// `Some(None)` is no fill.
    #[serde(deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    pub fill: Option<Option<[u8; 3]>>,
    /// The frame of a text box.
    #[serde(deserialize_with = "given", skip_serializing_if = "Option::is_none")]
    pub border: Option<Option<[u8; 3]>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dash: Option<Dash>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start: Option<LineEnd>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end: Option<LineEnd>,
    /// Empty for Helvetica.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub family: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub size: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    /// The picture of a note.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}
/// Tells a value that is null from one that is not there.
fn given<'a, D: Deserializer<'a>>(d: D) -> Result<Option<Option<[u8; 3]>>, D::Error> {
    Option::deserialize(d).map(Some)
}

const MARKS: [&str; 4] = ["Highlight", "Underline", "StrikeOut", "Squiggly"];
/// The kinds that `paint` can draw from their entries.
const PAINTED: [&str; 11] = ["Highlight", "Underline", "StrikeOut", "Squiggly", "Square", "Circle", "Polygon", "PolyLine", "Line", "Ink", "Text"];
/// The name of a picture inside another one that makes it see-through.
const FADED: &str = "QuillfoldFaded";

fn measured(f: &Document, x: &Dictionary) -> bool {
    name(f, x, "IT").ends_with("Dimension")
}
fn opacity(f: &Document, x: &Dictionary) -> f32 {
    get(f, x, "CA").and_then(|o| o.as_float().ok()).map_or(1.0, |v| (v as f32).clamp(0.0, 1.0))
}
fn cloudy(f: &Document, x: &Dictionary) -> bool {
    dict(f, x, "BE").is_some_and(|b| name(f, b, "S") == "C")
}
pub(crate) fn drawn_here(f: &Document, x: &Dictionary) -> bool {
    dict(f, x, OWN).is_some_and(|o| o.has(b"Drawn"))
}

/// The area in the file of the points that a drawing goes through: left, bottom, right and top.
pub(crate) fn core_of(f: &Document, x: &Dictionary) -> Option<(f32, f32, f32, f32)> {
    let mut v = [floats(f, x, "L"), floats(f, x, "Vertices")].concat();
    for s in list(f, x, "InkList") {
        v.extend(f.dereference(&s).ok()?.1.as_array().ok()?.iter().filter_map(|n| n.as_float().ok()).map(|n| n as f32));
    }
    let r = around(&v.chunks_exact(2).map(|c| (c[0], c[1])).collect::<Vec<_>>())?;
    Some((r.x, r.y, r.x + r.w, r.y + r.h))
}
/// The pattern of a line this wide.
fn pattern(d: Dash, width: f32) -> Vec<f32> {
    let k = width.max(1.0);
    match d {
        Dash::Dashed => vec![3.0 * k, 2.0 * k],
        Dash::Long => vec![6.0 * k, 3.0 * k],
        Dash::Dotted => vec![k, 1.5 * k],
        Dash::Mixed => vec![5.0 * k, 2.0 * k, k, 2.0 * k],
        _ => vec![],
    }
}
/// The numbers in the file for the dashes of a line. Empty for a solid one.
fn dashes(f: &Document, x: &Dictionary) -> Vec<f32> {
    let Some(b) = dict(f, x, "BS") else {
        return get(f, x, "Border").and_then(|b| b.as_array().ok()?.get(3)?.as_array().ok()).map(|a| a.iter().filter_map(|v| v.as_float().ok()).map(|v| v as f32).collect()).unwrap_or_default();
    };
    if name(f, b, "S") != "D" {
        return vec![];
    }
    let d = floats(f, b, "D");
    if d.is_empty() || d.iter().any(|v| *v < 0.0) || d.iter().sum::<f32>() <= 0.0 { vec![3.0] } else { d }
}
pub(crate) fn dash_of(f: &Document, x: &Dictionary) -> Dash {
    if cloudy(f, x) {
        return Dash::Cloud;
    }
    let d = dashes(f, x);
    let k = line_width(f, x).max(1.0);
    match d[..] {
        [] => Dash::Solid,
        [_, _, _, _, ..] => Dash::Mixed,
        [a, ..] if a <= 1.5 * k => Dash::Dotted,
        [a, ..] if a >= 5.0 * k => Dash::Long,
        _ => Dash::Dashed,
    }
}
/// The entry that says how a line is drawn.
pub(crate) fn line_style(width: f32, dash: Dash) -> Object {
    let mut b = dictionary! { "W" => width, "S" => "S" };
    let d = pattern(dash, width);
    if !d.is_empty() {
        b.set("S", "D");
        b.set("D", reals(d));
    }
    b.into()
}
/// The instruction for dashes.
pub(crate) fn dash_op(d: &[f32]) -> String {
    if d.is_empty() { String::new() } else { format!("[{}] 0 d ", d.iter().map(|v| format!("{v:.2}")).collect::<Vec<_>>().join(" ")) }
}

/// The colours that a picture is drawn with, if all of it is in the picture itself.
fn tints(f: &Document, pic: ObjectId) -> Option<Vec<[u8; 3]>> {
    let s = f.get_object(pic).ok()?.as_stream().ok()?;
    if dict(f, &s.dict, "Resources").and_then(|r| dict(f, r, "XObject")).is_some_and(|x| !x.is_empty()) {
        return None;
    }
    let mut out: Vec<[u8; 3]> = vec![];
    for o in Content::decode(&s.decompressed_content().unwrap_or_else(|_| s.content.clone())).ok()?.operations {
        match o.operator.as_str() {
            "rg" | "RG" | "g" | "G" | "k" | "K" => {
                let c = three(&o.operands.iter().filter_map(|v| v.as_float().ok()).map(|v| v as f32).collect::<Vec<_>>())?;
                if !out.contains(&c) {
                    out.push(c);
                }
            }
            "sc" | "scn" | "SC" | "SCN" | "sh" | "BI" | "Do" => return None,
            _ => {}
        }
    }
    Some(out)
}
/// The picture of a comment without what makes it see-through.
fn picture_of(f: &Document, x: &Dictionary) -> Option<ObjectId> {
    let pic = dict(f, x, "AP")?.get(b"N").ok()?.as_reference().ok()?;
    let s = f.get_object(pic).ok()?.as_stream().ok()?;
    let inner = dict(f, &s.dict, "Resources").and_then(|r| dict(f, r, "XObject")).and_then(|r| r.get(FADED.as_bytes()).ok()?.as_reference().ok());
    Some(inner.unwrap_or(pic))
}
fn is_faded(f: &Document, x: &Dictionary) -> bool {
    dict(f, x, "AP").and_then(|a| a.get(b"N").ok()?.as_reference().ok()).is_some_and(|n| picture_of(f, x) != Some(n))
}
/// Draws the picture again in one other colour.
fn tint(f: &mut Document, pic: ObjectId, ink: [u8; 3]) -> Result<ObjectId> {
    let mut s = f.get_object(pic)?.as_stream()?.clone();
    let mut c = Content::decode(&s.decompressed_content().unwrap_or_else(|_| s.content.clone()))?;
    let v = color(ink).as_array()?.clone();
    for o in &mut c.operations {
        let to = match o.operator.as_str() {
            "rg" | "g" | "k" => "rg",
            "RG" | "G" | "K" => "RG",
            _ => continue,
        };
        o.operator = to.into();
        o.operands = v.clone();
    }
    s.dict.remove(b"Filter");
    s.dict.remove(b"DecodeParms");
    s.set_content(c.encode()?);
    let _ = s.compress();
    Ok(f.add_object(s))
}
/// Shows the picture of a comment as see-through as its entries say. Pictures that hide nothing are left as they are.
pub(crate) fn fade(f: &mut Document, id: ObjectId) -> Result<()> {
    let x = f.get_dictionary(id)?.clone();
    let seen = opacity(f, &x);
    let Some(pic) = picture_of(f, &x) else { return Ok(()) };
    let now = if seen >= 1.0 {
        pic
    } else {
        let s = f.get_object_mut(pic)?.as_stream_mut()?;
        // All of it counts as one thing, so that lines do not show through where they cross.
        s.dict.set("Group", dictionary! { "Type" => "Group", "S" => "Transparency" });
        let s = f.get_object(pic)?.as_stream()?;
        let (b, m) = (floats(f, &s.dict, "BBox"), floats(f, &s.dict, "Matrix"));
        let m: [f32; 6] = m.try_into().unwrap_or([1.0, 0.0, 0.0, 1.0, 0.0, 0.0]);
        let &[l, d, r, t] = &b[..] else { bail!("The picture of this comment is damaged.") };
        let area = around(&[(l, d), (r, d), (l, t), (r, t)].map(|(x, y)| (m[0] * x + m[2] * y + m[4], m[1] * x + m[3] * y + m[5]))).unwrap();
        // The colour is only told here for programs that look for it. The picture inside sets its own.
        let ink = three(&floats(f, &x, "C")).map_or(String::new(), |c| rgb(c) + " RG ");
        let gs = dictionary! { "Type" => "ExtGState", "ca" => seen, "CA" => seen };
        let mut out = Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Form", "FormType" => 1, "BBox" => reals([area.x, area.y, area.x + area.w, area.y + area.h]),
                "Resources" => dictionary! { "ExtGState" => dictionary! { "G" => gs }, "XObject" => dictionary! { FADED => pic } }
            },
            format!("{ink}/G gs /{FADED} Do").into_bytes(),
        );
        let _ = out.compress();
        f.add_object(out)
    };
    let x = f.get_dictionary_mut(id)?;
    x.set("AP", dictionary! { "N" => now });
    x.remove(b"AS");
    x.remove(b"PDFIUM_HasGeneratedAP");
    Ok(())
}

/// The areas of a mark on text as displayed: their corners at the start and end of the top, then of the foot of the letters.
fn quads(f: &Document, x: &Dictionary, geo: &Geo) -> Vec<[Pt; 4]> {
    let v = floats(f, x, "QuadPoints");
    v.chunks_exact(8)
        .map(|q| {
            let p = [0, 2, 4, 6].map(|i| geo.view(q[i], q[i + 1]));
            // Some programs go around the area, as the standard says, and not in the way of all others.
            let around = (p[1].0 - p[0].0) * (p[3].0 - p[2].0) + (p[1].1 - p[0].1) * (p[3].1 - p[2].1) < 0.0;
            if around { [p[3], p[2], p[0], p[1]] } else { p }
        })
        .collect()
}
/// A point of such an area: `u` goes along the text, `v` from the top of its letters down.
fn on(q: &[Pt; 4], u: f32, v: f32) -> Pt {
    let mix = |a: Pt, b: Pt, t: f32| (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t);
    mix(mix(q[0], q[1], u), mix(q[2], q[3], u), v)
}
fn far(a: Pt, b: Pt) -> f32 {
    (b.0 - a.0).hypot(b.1 - a.1)
}

/// How far the arcs of a cloud stand out.
fn bulge(width: f32) -> f32 {
    (8.0 + 2.0 * width) * 0.52 + width / 2.0
}
/// How long the tip of a line is that is so long.
fn tip_size(width: f32, long: f32) -> f32 {
    (6.0 + 3.0 * width).min(long / 2.0)
}
/// Draws one end of a line that comes from `back`. Returns the instructions, and where the line itself has to stop.
fn tip(frame: &Frame, t: LineEnd, at: Pt, back: Pt, width: f32) -> (String, Pt) {
    let long = far(at, back).max(0.01);
    let s = tip_size(width, long);
    let (dx, dy) = ((back.0 - at.0) / long, (back.1 - at.1) / long);
    // `a` goes from the end into the line, `b` across.
    let p = |a: f32, b: f32| (at.0 + (dx * a - dy * b) * s, at.1 + (dy * a + dx * b) * s);
    let (open, shut) = (|v: &[Pt]| frame.path(v, false) + "S ", |v: &[Pt]| frame.path(v, true) + "B ");
    match t {
        LineEnd::None => (String::new(), at),
        LineEnd::OpenArrow => (open(&[p(0.88, 0.48), p(0.0, 0.0), p(0.88, -0.48)]), at),
        LineEnd::ClosedArrow => (shut(&[p(0.0, 0.0), p(1.0, 0.4), p(1.0, -0.4)]), p(1.0, 0.0)),
        LineEnd::ROpenArrow => (open(&[p(-0.88, 0.48), p(0.0, 0.0), p(-0.88, -0.48)]), at),
        LineEnd::RClosedArrow => (shut(&[p(0.0, 0.0), p(-1.0, 0.4), p(-1.0, -0.4)]), at),
        LineEnd::Butt => (open(&[p(0.0, 0.5), p(0.0, -0.5)]), at),
        LineEnd::Slash => (open(&[p(-0.27, 0.47), p(0.27, -0.47)]), at),
        LineEnd::Square => (shut(&[p(-0.35, -0.35), p(0.35, -0.35), p(0.35, 0.35), p(-0.35, 0.35)]), at),
        LineEnd::Diamond => (shut(&[p(-0.5, 0.0), p(0.0, -0.5), p(0.5, 0.0), p(0.0, 0.5)]), at),
        LineEnd::Circle => (oval(frame, Rect { x: at.0 - 0.38 * s, y: at.1 - 0.38 * s, w: 0.76 * s, h: 0.76 * s }) + "B ", at),
    }
}
fn oval(frame: &Frame, r: Rect) -> String {
    const K: f32 = 0.5523;
    let (cx, cy, a, b) = (r.x + r.w / 2.0, r.y + r.h / 2.0, r.w / 2.0, r.h / 2.0);
    let say = |p: Pt| {
        let (x, y) = frame.at(p);
        format!("{x:.2} {y:.2} ")
    };
    let mut s = say((cx + a, cy)) + "m ";
    for [p, q, e] in [
        [(cx + a, cy + b * K), (cx + a * K, cy + b), (cx, cy + b)],
        [(cx - a * K, cy + b), (cx - a, cy + b * K), (cx - a, cy)],
        [(cx - a, cy - b * K), (cx - a * K, cy - b), (cx, cy - b)],
        [(cx + a * K, cy - b), (cx + a, cy - b * K), (cx + a, cy)],
    ] {
        s += &format!("{}{}{}c ", say(p), say(q), say(e));
    }
    s + "h "
}

/// The picture of a note on a grid of 20 by 20 that starts at the bottom left.
fn note_picture(icon: &str, ink: [u8; 3]) -> String {
    let start = format!("{} rg 0.25 0.25 0.25 RG 0.8 w 1 j 1 J ", rgb(ink));
    let line = "1 w ";
    start
        + &match icon {
            "Comment" => format!("3 18 m 17 18 l 18.5 18 19 17 19 16 c 19 9 l 19 7.5 18 7 17 7 c 10 7 l 5 2 l 5.5 7 l 3 7 l 1.5 7 1 8 1 9 c 1 16 l 1 17.5 2 18 3 18 c b {line}5 14.5 m 15 14.5 l S 5 11 m 12 11 l S"),
            "Help" => "19 10 m 19 15 15 19 10 19 c 5 19 1 15 1 10 c 1 5 5 1 10 1 c 15 1 19 5 19 10 c b 1.8 w 7 12.5 m 7 16.8 13 16.8 13 12.8 c 13 10.5 10 10.5 10 7.8 c S 2.4 w 10 4.6 m 10 4.6 l S".into(),
            "Key" => "11 12 m 11 15 9 17 6 17 c 3 17 1 15 1 12 c 1 9 3 7 6 7 c 8 7 9.6 8 10.4 9.6 c 19 9.6 l 19 5.5 l 16.6 5.5 l 16.6 7.4 l 14.6 7.4 l 14.6 5.5 l 12.4 5.5 l 12.4 9.6 l 10.4 14.2 l 11 13.4 11 12.8 11 12 c b 1 1 1 rg 7.6 12 m 7.6 13 6.9 13.6 6 13.6 c 5.1 13.6 4.4 13 4.4 12 c 4.4 11 5.1 10.4 6 10.4 c 6.9 10.4 7.6 11 7.6 12 c b".into(),
            "Insert" => "10 17.5 m 18 3 l 10 6.8 l 2 3 l b".into(),
            "NewParagraph" => format!("10 19 m 17 9.5 l 3 9.5 l b {line}1.3 w 4 1.5 m 4 7 l 8 1.5 l 8 7 l S 12 1.5 m 12 7 l 14.5 7 l 16.6 7 16.6 4 14.5 4 c 12 4 l S"),
            "Paragraph" => "3 1 14 18 re B 1.3 w 13.6 15.6 m 9 15.6 l 5.6 15.6 5.6 10.4 9 10.4 c 9.6 10.4 l S 9.6 15.6 m 9.6 4 l S 12.2 15.6 m 12.2 4 l S".into(),
            "Check" => "1.5 9.5 m 4.5 12 l 8 7.6 l 15.5 17.5 l 18.5 15 l 8.2 2 l b".into(),
            "Cross" => "4.5 1.8 m 10 7.3 l 15.5 1.8 l 18.2 4.5 l 12.7 10 l 18.2 15.5 l 15.5 18.2 l 10 12.7 l 4.5 18.2 l 1.8 15.5 l 7.3 10 l 1.8 4.5 l b".into(),
            "Star" => "10 18.8 m 12.5 12.8 l 19 12.3 l 14 8.1 l 15.6 1.8 l 10 5.2 l 4.4 1.8 l 6 8.1 l 1 12.3 l 7.5 12.8 l b".into(),
            _ => format!("1 3 18 15 re B {line}4 7 m 16 7 l S 4 10.5 m 16 10.5 l S 4 14 m 16 14 l S"),
        }
}

/// Draws a comment from what its entries say, and gives it an area with enough room for that.
pub(crate) fn paint(f: &mut Document, id: ObjectId, geo: &Geo) -> Result<()> {
    const BAD: &str = "This comment is built in a way that cannot be drawn again.";
    let x = f.get_dictionary(id)?.clone();
    let kind = name(f, &x, "Subtype");
    let ink = three(&floats(f, &x, "C")).unwrap_or([0; 3]);
    let fill = three(&floats(f, &x, "IC"));
    let width = line_width(f, &x).clamp(0.0, 200.0);
    let dash = dashes(f, &x);
    let clouds = cloudy(f, &x);
    let points = |v: &[f32]| v.chunks_exact(2).map(|c| geo.view(c[0], c[1])).filter(|p| p.0.is_finite() && p.1.is_finite()).collect::<Vec<Pt>>();
    // Lines with nothing at the end of them have round ends, but dashes would grow together.
    let pen = format!("{} RG {width:.2} w {} J 1 j {}", rgb(ink), if dash.is_empty() { 1 } else { 0 }, dash_op(&dash));
    let end = match (fill.is_some(), width > 0.0) {
        (true, true) => "B ",
        (true, false) => "f ",
        (false, true) => "S ",
        _ => "n ",
    };
    let inside = fill.map_or(String::new(), |c| rgb(c) + " rg ");
    let mut set = Dictionary::new();
    let mut res = Dictionary::new();
    let (frame, ops) = match kind.as_str() {
        "Text" => {
            let mut s = Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "FormType" => 1, "BBox" => reals([0.0, 0.0, 20.0, 20.0]), "Resources" => Dictionary::new() }, note_picture(&name(f, &x, "Name"), ink).into_bytes());
            let _ = s.compress();
            let pic = f.add_object(s);
            return hold(f, id, dictionary! { "AP" => dictionary! { "N" => pic } });
        }
        k if MARKS.contains(&k) => {
            let q = quads(f, &x, geo);
            let rect = around(&q.concat()).context(BAD)?;
            let frame = Frame { rect, geo: *geo };
            let mut ops = format!("{} {} ", rgb(ink), if k == "Highlight" { "rg" } else { "RG" });
            for q in &q {
                let (long, tall) = (far(on(q, 0.0, 0.5), on(q, 1.0, 0.5)), far(on(q, 0.5, 0.0), on(q, 0.5, 1.0)));
                match k {
                    "Highlight" => ops += &frame.path(&[q[0], q[1], q[3], q[2]], true),
                    "Squiggly" => {
                        let up = (tall * 0.07).clamp(0.6, 3.0);
                        let n = ((long / (1.6 * up)).round() as usize).clamp(2, 4000);
                        let way: Vec<Pt> = (0..=n).map(|i| on(q, i as f32 / n as f32, 1.0 - up / tall.max(0.1) * if i % 2 == 0 { 0.6 } else { 1.8 })).collect();
                        ops += &format!("{:.2} w 1 j {}S ", up * 0.6, frame.path(&way, false));
                    }
                    _ => {
                        let v = if k == "Underline" { 0.93 } else { 0.55 };
                        ops += &format!("{:.2} w {}S ", (tall * 0.06).clamp(0.5, 3.0), frame.path(&[on(q, 0.0, v), on(q, 1.0, v)], false));
                    }
                }
            }
            if k == "Highlight" {
                // The letters stay as dark as they are.
                let seen = opacity(f, &x);
                res.set("ExtGState", dictionary! { "G" => dictionary! { "Type" => "ExtGState", "BM" => "Multiply", "ca" => seen, "CA" => seen } });
                ops = format!("/G gs {ops}f");
            }
            (frame, ops)
        }
        "Square" | "Circle" => {
            let r = floats(f, &x, "Rect");
            let &[a, b, c, d] = &r[..] else { bail!(BAD) };
            let (mut l, mut b, mut r, mut t) = (a.min(c), b.min(d), a.max(c), b.max(d));
            if let [dl, dt, dr, db] = floats(f, &x, "RD")[..] {
                if dl >= 0.0 && dt >= 0.0 && dr >= 0.0 && db >= 0.0 && l + dl < r - dr && b + db < t - dt {
                    (l, b, r, t) = (l + dl, b + db, r - dr, t - dt);
                }
            }
            let base = geo.view_rect(l, b, r, t);
            let inner = Rect { x: base.x + (width / 2.0).min(base.w / 2.0), y: base.y + (width / 2.0).min(base.h / 2.0), w: (base.w - width).max(0.0), h: (base.h - width).max(0.0) };
            let room = if clouds { bulge(width) } else { 0.0 };
            if clouds {
                set.set("RD", reals([room; 4]));
            }
            let frame = Frame { rect: base.grow(room), geo: *geo };
            let corners = [(inner.x, inner.y), (inner.x + inner.w, inner.y), (inner.x + inner.w, inner.y + inner.h), (inner.x, inner.y + inner.h)];
            let path = match (kind == "Circle", clouds) {
                (false, false) => frame.path(&corners, true),
                (false, true) => cloud(&frame, &corners, 8.0 + 2.0 * width),
                (true, false) => oval(&frame, inner),
                (true, true) => {
                    let (a, b) = (inner.w / 2.0, inner.h / 2.0);
                    let n = ((std::f32::consts::PI * (a + b) / (8.0 + 2.0 * width)).round() as usize).clamp(6, 2000);
                    let ring: Vec<Pt> = (0..n).map(|i| (i as f32 / n as f32 * std::f32::consts::TAU).sin_cos()).map(|(s, c)| (inner.x + a + a * c, inner.y + b + b * s)).collect();
                    cloud(&frame, &ring, 8.0 + 2.0 * width)
                }
            };
            (frame, format!("{pen}{inside}{path}{end}"))
        }
        "Polygon" => {
            let p = points(&floats(f, &x, "Vertices"));
            if p.len() < 2 {
                bail!(BAD);
            }
            let frame = Frame { rect: around(&p).unwrap().grow(width / 2.0 + 1.0 + if clouds { bulge(width) } else { 0.0 }), geo: *geo };
            let path = if clouds { cloud(&frame, &p, 8.0 + 2.0 * width) } else { frame.path(&p, true) };
            (frame, format!("{pen}{inside}{path}{end}"))
        }
        "Line" | "PolyLine" => {
            let mut p = points(&floats(f, &x, if kind == "Line" { "L" } else { "Vertices" }));
            if p.len() < 2 {
                bail!(BAD);
            }
            let ends = ends(f, &x);
            let longest = p.windows(2).map(|w| far(w[0], w[1])).fold(0.0, f32::max);
            let most = if ends == [LineEnd::None; 2] { 0.0 } else { tip_size(width, longest) };
            let frame = Frame { rect: around(&p).unwrap().grow(width / 2.0 + 1.0 + most), geo: *geo };
            let n = p.len();
            let (a, first) = tip(&frame, ends[0], p[0], p[1], width);
            let (b, last) = tip(&frame, ends[1], p[n - 1], p[n - 2], width);
            (p[0], p[n - 1]) = (first, last);
            // The ends themselves are never dashed.
            let ends = if dash.is_empty() { a + &b } else { format!("[] 0 d {a}{b}") };
            let way = frame.path(&p, false);
            (frame, format!("{pen}{} rg {way}S {ends}", rgb(fill.unwrap_or(ink))))
        }
        "Ink" => {
            let strokes: Vec<Vec<Pt>> = list(f, &x, "InkList").iter().filter_map(|s| Some(points(&f.dereference(s).ok()?.1.as_array().ok()?.iter().filter_map(|n| n.as_float().ok()).map(|n| n as f32).collect::<Vec<_>>()))).filter(|s| !s.is_empty()).collect();
            let frame = Frame { rect: around(&strokes.concat()).context(BAD)?.grow(width / 2.0 + 1.0), geo: *geo };
            let path: String = strokes.iter().map(|s| smooth(&s.iter().map(|p| frame.at(*p)).map(|(x, y)| FS_POINTF { x, y }).collect::<Vec<_>>())).collect();
            (frame, pen + &path)
        }
        _ => bail!(BAD),
    };
    set.set("Rect", frame.place());
    set.set("AP", frame.picture(f, ops, res));
    if !clouds {
        f.get_dictionary_mut(id)?.remove(b"RD");
    }
    hold(f, id, set)
}
/// Stores a new picture, and remembers that it can be drawn again from the entries.
fn hold(f: &mut Document, id: ObjectId, set: Dictionary) -> Result<()> {
    let mut mine = dict(f, f.get_dictionary(id)?, OWN).cloned().unwrap_or_default();
    mine.set("Drawn", true);
    let x = f.get_dictionary_mut(id)?;
    set.iter().for_each(|(k, v)| x.set(k.clone(), v.clone()));
    x.set(OWN, mine);
    x.remove(b"AS");
    x.remove(b"PDFIUM_HasGeneratedAP");
    if x.get(b"Subtype").and_then(Object::as_name).is_ok_and(|k| k == b"Highlight") { Ok(()) } else { fade(f, id) }
}
fn ends(f: &Document, x: &Dictionary) -> [LineEnd; 2] {
    let v = list(f, x, "LE");
    [0, 1].map(|i| v.get(i).and_then(|o| o.as_name().ok()).map_or(LineEnd::None, |n| LineEnd::of(&String::from_utf8_lossy(n))))
}

/// What can be told and changed about a comment.
fn read(f: &Document, x: &Dictionary, geo: &Geo) -> Look {
    let kind = name(f, x, "Subtype");
    let c = floats(f, x, "C");
    let color = Some(three(&c).unwrap_or([0; 3]));
    let seen = Some(opacity(f, x));
    let width = Some(line_width(f, x));
    let dash = Some(dash_of(f, x));
    let [start, end] = ends(f, x).map(Some);
    let line = Look { color, opacity: seen, width, ..Look::default() };
    match kind.as_str() {
        "Highlight" | "Underline" | "StrikeOut" | "Squiggly" => Look { color, opacity: seen, ..Look::default() },
        "Text" => Look { color: Some(three(&c).unwrap_or([255, 214, 64])), opacity: seen, icon: Some(Some(name(f, x, "Name")).filter(|n| !n.is_empty()).unwrap_or("Note".into())), ..Look::default() },
        "Line" | "PolyLine" | "Polygon" if measured(f, x) => line,
        "Square" | "Circle" | "Polygon" => Look { fill: Some(three(&floats(f, x, "IC"))), dash, ..line },
        "Line" | "PolyLine" => Look { dash, start, end, ..line },
        "Ink" => Look { dash, ..line },
        "FreeText" => {
            let b = crate::textbox::read(f, x, geo);
            Look { color: Some(b.color), fill: Some(b.fill), border: Some(b.border), opacity: seen, width: Some(b.width), dash, family: Some(b.family.unwrap_or_default()), size: Some(b.size), bold: Some(b.bold), ..Look::default() }
        }
        "Caret" | "Stamp" | "FileAttachment" => {
            let one = picture_of(f, x).and_then(|p| tints(f, p)).filter(|t| t.len() == 1).map(|t| t[0]);
            Look { color: one, opacity: seen, ..Look::default() }
        }
        _ => Look::default(),
    }
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy)]
pub struct Shifted {
    pub id: usize,
    pub to: Rect,
}

/// A straight line with something at its ends.
#[derive(Deserialize, Debug, Clone)]
pub struct Straight {
    pub from: (f32, f32),
    pub to: (f32, f32),
    pub look: Look,
}

/// A piece of text that a mark covers, as displayed, and which way that text runs, in quarter turns to the right.
#[derive(Serialize, Debug, Clone, Copy, PartialEq)]
pub struct Marked {
    pub rect: Rect,
    pub way: u8,
}

impl Doc {
    /// How comments of a page look now.
    pub fn looks(&mut self, page: usize, ids: &[usize]) -> Result<Vec<Look>> {
        let geo = self.geo(page)?;
        let mut f = Document::load_mem(&self.bytes()?).context("This file is damaged.")?;
        ids.iter()
            .map(|&id| {
                let x = annot_dict(&mut f, page, id)?.clone();
                Ok(read(&f, &x, &geo))
            })
            .collect()
    }
    /// Changes how comments look, as one step. What a comment does not have is passed over.
    pub fn set_looks(&mut self, page: usize, ids: &[usize], to: &Look) -> Result<()> {
        if ids.is_empty() {
            bail!("Choose a comment first.");
        }
        self.change("Change the look", lock::COMMENT, |d| d.clothe(page, ids, to))
    }
    /// The same as part of a larger change.
    pub(crate) fn clothe(&mut self, page: usize, ids: &[usize], to: &Look) -> Result<()> {
        if to.icon.as_ref().is_some_and(|i| !NOTE_PICTURES.contains(&i.as_str())) {
            bail!("This picture for notes is not known.");
        }
        let geo = self.geo(page)?;
        // Text boxes and measurements are set again with their words, one after the other.
        let mut worded = vec![];
        let day = now();
        self.surgery(|f| {
            for &id in ids {
                let id_ = annot_id(f, page, id)?;
                let mut x = f.get_dictionary(id_)?.clone();
                let has = read(f, &x, &geo);
                let kind = name(f, &x, "Subtype");
                let was = opacity(f, &x);
                if let (Some(v), Some(_)) = (to.opacity, has.opacity) {
                    let v = if v.is_finite() { v.clamp(0.05, 1.0) } else { 1.0 };
                    if v < 1.0 { x.set("CA", v) } else { drop(x.remove(b"CA")) }
                }
                x.set("M", Object::string_literal(day.clone()));
                if kind == "FreeText" || measured(f, &x) {
                    if kind != "FreeText" {
                        if let Some(c) = to.color {
                            x.set("C", color(c));
                        }
                        if let Some(w) = to.width {
                            x.set("BS", line_style(w.clamp(0.1, 20.0), Dash::Solid));
                        }
                    }
                    f.objects.insert(id_, x.into());
                    fade(f, id_)?;
                    let more = to.color.is_some() || to.width.is_some() || kind == "FreeText" && Look { opacity: None, icon: None, start: None, end: None, ..to.clone() } != Look::default();
                    if more {
                        worded.push((id, kind));
                    }
                    continue;
                }
                let tinted = to.color.filter(|_| has.color.is_some());
                if let Some(c) = tinted {
                    x.set("C", color(c));
                }
                if let (Some(c), Some(_)) = (to.fill, has.fill) {
                    match c {
                        Some(c) => x.set("IC", color(c)),
                        None => drop(x.remove(b"IC")),
                    }
                }
                if has.width.is_some() && (to.width.is_some() || to.dash.is_some()) {
                    let w = to.width.unwrap_or_else(|| line_width(f, &x)).clamp(0.0, 100.0);
                    let mut dash = to.dash.or(has.dash).unwrap_or_default();
                    // Only closed shapes can be clouds.
                    if dash == Dash::Cloud && has.fill.is_none() {
                        dash = has.dash.unwrap_or_default();
                    }
                    // A pattern of another program stays as it is as long as only the width changes.
                    let old = dashes(f, &x);
                    let foreign = to.dash.is_none() && !old.is_empty() && old != pattern(dash, line_width(f, &x));
                    x.set("BS", if foreign { dictionary! { "W" => w, "S" => "D", "D" => reals(old) }.into() } else { line_style(w, dash) });
                    x.remove(b"Border");
                    if dash == Dash::Cloud {
                        x.set("BE", dictionary! { "S" => "C", "I" => 1 });
                        if kind == "Polygon" {
                            x.set("IT", "PolygonCloud");
                        }
                    } else {
                        x.remove(b"BE");
                        if name(f, &x, "IT") == "PolygonCloud" {
                            x.remove(b"IT");
                        }
                    }
                }
                if let (Some(a), Some(b)) = (has.start, has.end) {
                    let now = [to.start.unwrap_or(a), to.end.unwrap_or(b)];
                    if to.start.is_some() || to.end.is_some() {
                        x.set("LE", now.map(|t| Object::from(t.name())).to_vec());
                    }
                    if now.iter().any(|t| t.full()) {
                        if to.start.is_some() || to.end.is_some() || to.color.is_some() {
                            x.set("IC", x.get(b"C").cloned().unwrap_or(color([0; 3])));
                        }
                    } else if to.start.is_some() || to.end.is_some() {
                        x.remove(b"IC");
                    }
                }
                if let (Some(i), Some(_)) = (&to.icon, &has.icon) {
                    x.set("Name", i.as_str());
                }
                let same = x.has(b"AP") && !x.has(b"PDFIUM_HasGeneratedAP") && !drawn_here(f, &x) && kind != "Highlight" && (was >= 1.0 || is_faded(f, &x));
                let only_opacity = Look { opacity: None, ..to.clone() } == Look::default();
                f.objects.insert(id_, x.into());
                if PAINTED.contains(&kind.as_str()) && !(only_opacity && same) {
                    paint(f, id_, &geo)?;
                } else {
                    if let (Some(c), false) = (tinted, PAINTED.contains(&kind.as_str())) {
                        let x = f.get_dictionary(id_)?;
                        let pic = picture_of(f, x).context("That comment has no picture.")?;
                        let new = tint(f, pic, c)?;
                        f.get_dictionary_mut(id_)?.set("AP", dictionary! { "N" => new });
                    }
                    fade(f, id_)?;
                }
            }
            Ok(())
        })?;
        for (id, kind) in worded {
            if kind == "FreeText" {
                let mut b = self.textbox(page, id)?;
                b.color = to.color.unwrap_or(b.color);
                b.fill = to.fill.unwrap_or(b.fill);
                b.border = to.border.unwrap_or(b.border);
                b.width = to.width.unwrap_or(b.width);
                b.size = to.size.unwrap_or(b.size);
                b.bold = to.bold.unwrap_or(b.bold);
                if let Some(t) = &to.family {
                    b.family = Some(t.clone()).filter(|t| !t.is_empty());
                }
                self.write_box(page, Some(id), &b, to.dash.filter(|d| *d != Dash::Cloud))?;
            } else {
                self.measure_again(page, id)?;
            }
        }
        self.draw_annots(page)
    }
    /// Draws a measurement from its entries.
    fn measure_again(&mut self, page: usize, id: usize) -> Result<()> {
        let geo = self.geo(page)?;
        let (f, x) = self.annot_copy(page, id)?;
        let (extent, key) = match name(&f, &x, "IT").as_str() {
            "LineDimension" => (Extent::Distance, "L"),
            "PolyLineDimension" => (Extent::Path, "Vertices"),
            _ => (Extent::Area, "Vertices"),
        };
        let p: Vec<Pt> = floats(&f, &x, key).chunks_exact(2).map(|c| geo.view(c[0], c[1])).collect();
        let ink = three(&floats(&f, &x, "C")).unwrap_or([0; 3]);
        self.put_measured(page, extent, &p, ink, line_width(&f, &x), string(&f, &x, "Contents").lines().next().unwrap_or(""), None)?;
        // The new one only lends its picture.
        self.surgery(|f| {
            let p = f.page_iter().nth(page).context("That page is not there.")?;
            let mut all = list(f, f.get_dictionary(p)?, "Annots");
            let last = annot_id(f, page, all.len() - 1)?;
            let from = f.get_dictionary(last)?.clone();
            let to = annot_id(f, page, id)?;
            let x = f.get_dictionary_mut(to)?;
            for k in ["AP", "Rect"] {
                x.set(k, from.get(k.as_bytes())?.clone());
            }
            all.pop();
            all[id] = to.into();
            f.get_dictionary_mut(p)?.set("Annots", all);
            fade(f, to)
        })
    }
    /// Changes how the comment looks that was added last to a page, as part of the step that added it.
    pub fn dress_last(&mut self, page: usize, to: &Look) -> Result<()> {
        let f = self.parsed()?;
        let p = f.page_iter().nth(page).context("That page is not there.")?;
        let n = list(&f, f.get_dictionary(p)?, "Annots").len();
        self.set_looks(page, &[n.checked_sub(1).context("That comment is no longer there.")?], to)?;
        self.join_last();
        Ok(())
    }

    pub fn add_line(&mut self, page: usize, new: &Straight) -> Result<()> {
        let (a, b) = (new.from, new.to);
        if ![a.0, a.1, b.0, b.1].iter().all(|v| v.is_finite()) || far(a, b) < 0.1 {
            bail!("Nothing was drawn.");
        }
        let arrow = [new.look.start, new.look.end].iter().flatten().any(|t| *t != LineEnd::None);
        self.change(if arrow { "Add arrow" } else { "Add line" }, lock::COMMENT, |d| {
            let geo = d.geo(page)?;
            let mut x = dictionary! {
                "Subtype" => "Line", "Rect" => reals([0.0; 4]), "L" => reals([a, b].iter().flat_map(|p| <[f32; 2]>::from(geo.page(p.0, p.1)))),
                "C" => color([0; 3]), "BS" => line_style(1.0, Dash::Solid), "LE" => vec![Object::from("None"), "None".into()]
            };
            if arrow {
                x.set("IT", "LineArrow");
            }
            d.sign_off(&mut x, true);
            let id = d.surgery(|f| {
                hang(f, page, x)?;
                Ok(list(f, f.get_dictionary(f.page_iter().nth(page).unwrap())?, "Annots").len() - 1)
            })?;
            d.clothe(page, &[id], &new.look)
        })
    }

    /// The words that a mark covers.
    pub fn covered(&mut self, page: usize, id: usize) -> Result<Vec<Marked>> {
        let geo = self.geo(page)?;
        let (f, x) = self.annot_copy(page, id)?;
        let all = quads(&f, &x, &geo);
        Ok(all
            .iter()
            .filter_map(|q| {
                let (dx, dy) = (q[1].0 - q[0].0, q[1].1 - q[0].1);
                let way = if dx.abs() >= dy.abs() { if dx >= 0.0 { 0 } else { 2 } } else if dy > 0.0 { 1 } else { 3 };
                Some(Marked { rect: around(q)?, way })
            })
            .collect())
    }
    /// Makes a mark cover other words.
    pub fn set_marked(&mut self, page: usize, id: usize, rects: &[Rect]) -> Result<()> {
        if rects.is_empty() {
            bail!("Select some text first.");
        }
        self.change("Change the marked words", lock::COMMENT, |d| {
            let geo = d.geo(page)?;
            let mut v = vec![];
            for r in rects {
                let way = d.way(page, *r)?;
                v.extend([(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].map(|(a, b)| way.at(r, a, b)).iter().flat_map(|p| <[f32; 2]>::from(geo.page(p.0, p.1))));
            }
            d.surgery(|f| {
                let id = annot_id(f, page, id)?;
                let x = f.get_dictionary_mut(id)?;
                if !x.get(b"Subtype").and_then(Object::as_name).is_ok_and(|k| MARKS.iter().any(|m| m.as_bytes() == k)) {
                    bail!("This comment does not mark any words.");
                }
                x.set("QuadPoints", reals(v));
                x.set("M", Object::string_literal(now()));
                paint(f, id, &geo)
            })
        })
    }

    /// Moves or resizes several comments as one step.
    pub fn move_annots(&mut self, page: usize, all: &[Shifted], label: &str) -> Result<()> {
        if all.is_empty() {
            bail!("Choose a comment first.");
        }
        self.change(label, lock::COMMENT, |d| {
            for s in all {
                d.shift_annot(page, s.id, s.to)?;
            }
            d.draw_annots(page)
        })
    }

    /// Makes comments act as one. The first of them speaks for all.
    pub fn group_annots(&mut self, page: usize, ids: &[usize]) -> Result<()> {
        if ids.len() < 2 {
            bail!("Choose at least two comments.");
        }
        self.change("Group comments", lock::COMMENT, |d| {
            d.surgery(|f| {
                let lead = annot_id(f, page, ids[0])?;
                for &i in ids {
                    let id = annot_id(f, page, i)?;
                    let x = f.get_dictionary(id)?;
                    if x.has(b"IRT") && name(f, x, "RT") != "Group" {
                        bail!("An answer cannot be part of a group.");
                    }
                    if matches!(name(f, x, "Subtype").as_str(), "Caret" | "Link" | "Widget" | "Popup") {
                        bail!("This kind of comment cannot be part of a group.");
                    }
                }
                for &i in ids {
                    let id = annot_id(f, page, i)?;
                    let x = f.get_dictionary_mut(id)?;
                    if id == lead {
                        x.remove(b"IRT");
                        x.remove(b"RT");
                    } else {
                        x.set("IRT", lead);
                        x.set("RT", "Group");
                    }
                }
                Ok(())
            })
        })
    }
    /// Lets the comments of a group stand for themselves again.
    pub fn ungroup_annots(&mut self, page: usize, id: usize) -> Result<()> {
        self.change("Ungroup comments", lock::COMMENT, |d| {
            d.surgery(|f| {
                let id = annot_id(f, page, id)?;
                let x = f.get_dictionary(id)?;
                let lead = if name(f, x, "RT") == "Group" { x.get(b"IRT").and_then(Object::as_reference).unwrap_or(id) } else { id };
                let all = refs(f, f.get_dictionary(f.page_iter().nth(page).context("That page is not there.")?)?, "Annots");
                let mut n = 0;
                for a in all {
                    let Ok(x) = f.get_dictionary(a) else { continue };
                    // The two parts of a suggestion to replace words stay together.
                    if name(f, x, "RT") == "Group" && x.get(b"IRT").and_then(Object::as_reference).ok() == Some(lead) && !x.get(b"IT").and_then(Object::as_name).is_ok_and(|i| i == b"StrikeOutTextEdit") {
                        let x = f.get_dictionary_mut(a)?;
                        x.remove(b"IRT");
                        x.remove(b"RT");
                        n += 1;
                    }
                }
                if n == 0 {
                    bail!("This is not a group.");
                }
                Ok(())
            })
        })
    }
}

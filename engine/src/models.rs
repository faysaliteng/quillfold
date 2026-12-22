//! 3D models on a page: finding them, and getting them ready to be drawn in the window.
use crate::{attach::{called, stream}, drawn::*, ffi, fields::{HIDDEN, NO_VIEW}, file::*, u3d::{self, Gap, Kind}, Doc, Rect};
use anyhow::{bail, Context, Result};
use lopdf::{Dictionary, Document, Object, Stream};
use serde::Serialize;
use serde_json::json;
use std::io::Read;

#[derive(Serialize, Debug, Clone)]
pub struct Model {
    /// Its place among all comments, links and fields of the page.
    pub id: usize,
    pub rect: Rect,
    pub about: String,
    /// Why it cannot be opened, if that is known without reading it.
    pub closed: Option<&'static str>,
}

pub const LARGEST_MODEL: usize = 200 << 20;
pub const PRC_MODEL: &str = "This 3D model is in the PRC format, which cannot be opened here. Its picture stays on the page.";
const OTHER_MODEL: &str = "This kind of 3D model is not known here. Its picture stays on the page.";
const PRIVATE_MODEL: &str = "This 3D model is stored in a way that only the program of its maker can read. Its picture stays on the page.";
const EMPTY_MODEL: &str = "This 3D file holds no shapes that can be shown. Its picture stays on the page.";
const FAR_MODEL: &str = "The shapes of this 3D model are in another file, which does not come with this PDF.";

/// One way to look at a model.
#[derive(Serialize, Debug, Default)]
struct View {
    name: String,
    /// Up, into the picture, and where the eye is. The side to the right follows from these. The one that a file names
    /// points to the left in most of them, against the standard, and shows the model mirrored if it is believed.
    from: Option<[f32; 9]>,
    /// How far away the middle is around which it turns.
    orbit: Option<f32>,
    /// Degrees that are seen, or how much is seen without perspective.
    angle: Option<f32>,
    span: Option<f32>,
    /// The side of the area that counts for them: min, max, w or h.
    fit: &'static str,
    back: Option<[f32; 3]>,
    /// solid, wire or both.
    mode: Option<&'static str>,
    /// Places that are not shown, and those that can be seen through.
    hidden: Vec<usize>,
    faint: Vec<(usize, f32)>,
    /// What it wants and does not get here.
    less: Vec<&'static str>,
}

/// The dictionary of the model, and what belongs to its place on the page.
struct Found<'a> {
    data: Option<&'a Stream>,
    kind: &'static str,
    views: Vec<Dictionary>,
    /// The view that is shown first.
    first: usize,
}
fn dicts(f: &Document, x: &Dictionary, key: &str) -> Vec<Dictionary> {
    list(f, x, key).iter().take(500).filter_map(|o| f.dereference(o).ok()?.1.as_dict().ok().cloned()).collect()
}
fn kind_of(name: &str) -> &'static str {
    match name.to_ascii_lowercase().as_str() {
        "u3d" => "u3d",
        "prc" => "prc",
        _ => "",
    }
}
fn find<'a>(f: &'a Document, x: &'a Dictionary) -> Option<Found<'a>> {
    let (data, kind, mut views, wish) = match name(f, x, "Subtype").as_str() {
        "3D" => {
            let mut o = get(f, x, "3DD")?;
            // Several places can share one model.
            if let Object::Dictionary(d) = o {
                o = get(f, d, "3DD")?;
            }
            let s = o.as_stream().ok()?;
            (Some(s), kind_of(&name(f, &s.dict, "Subtype")), dicts(f, &s.dict, "VA"), (get(f, x, "3DV").cloned(), get(f, &s.dict, "DV").cloned()))
        }
        "RichMedia" => {
            let content = dict(f, x, "RichMediaContent")?;
            let set = dicts(f, content, "Configurations").into_iter().next();
            let asset = set.as_ref().and_then(|c| dicts(f, c, "Instances").into_iter().next()).and_then(|i| dict(f, &i, "Asset").cloned());
            let all = list(f, dict(f, content, "Assets")?, "Names").chunks_exact(2).filter_map(|p| f.dereference(&p[1]).ok()?.1.as_dict().ok().cloned()).collect::<Vec<_>>();
            let end = |s: &Dictionary| kind_of(called(f, s).rsplit('.').next().unwrap_or(""));
            let spec = asset.into_iter().chain(all).find(|s| !end(s).is_empty())?;
            let shown = dict(f, x, "RichMediaSettings").and_then(|s| get(f, dict(f, s, "Activation")?, "View")).cloned();
            (stream(f, &spec), end(&spec), dicts(f, content, "Views"), (shown, None))
        }
        _ => return None,
    };
    let named = |views: &[Dictionary], o: &Object| -> Option<usize> {
        match o {
            Object::Integer(i) => usize::try_from(*i).ok().filter(|&i| i < views.len()),
            Object::Name(n) if n == b"F" => Some(0),
            Object::Name(n) if n == b"L" => views.len().checked_sub(1),
            Object::String(..) => {
                let want = lopdf::decode_text_string(o).ok()?;
                views.iter().position(|v| string(f, v, "IN") == want)
            }
            _ => None,
        }
        .filter(|&i| i < views.len())
    };
    let first = match wish {
        (Some(Object::Dictionary(v)), _) => {
            // It can be one of the list, under another name, or one of its own.
            let same = |w: &Dictionary| ["C2W", "NA", "SA"].iter().all(|k| get(f, w, k) == get(f, &v, k)) && look(f, w) == look(f, &v);
            views.iter().position(same).unwrap_or_else(|| {
                views.insert(0, v);
                0
            })
        }
        (a, b) => a.and_then(|o| named(&views, &o)).or_else(|| named(&views, &b?)).unwrap_or(0),
    };
    Some(Found { data, kind, views, first })
}
const STILL: [f32; 12] = [1., 0., 0., 0., 1., 0., 0., 0., 1., 0., 0., 0.];
fn look(f: &Document, v: &Dictionary) -> String {
    dict(f, v, "RM").map(|m| name(f, m, "Subtype")).unwrap_or_default()
}
fn view(f: &Document, v: &Dictionary, scene: &u3d::Scene) -> View {
    let said = [string(f, v, "XN"), string(f, v, "IN")].into_iter().find(|n| !n.trim().is_empty());
    let mut out = View { name: said.unwrap_or_default(), fit: "min", ..View::default() };
    let num = |x: &Dictionary, k: &str| get(f, x, k).and_then(|o| o.as_float().ok()).filter(|v| v.is_finite());
    match name(f, v, "MS").as_str() {
        "M" => out.from = floats(f, v, "C2W").get(3..12).and_then(|m| <[f32; 9]>::try_from(m).ok()).filter(|m| m.iter().all(|v| v.is_finite())),
        "U3D" => {
            let path = list(f, v, "U3DPath").last().cloned().or_else(|| get(f, v, "U3DPath").cloned());
            let path = path.and_then(|p| lopdf::decode_text_string(f.dereference(&p).ok()?.1).ok());
            if let Some(e) = scene.eyes.iter().find(|e| Some(&e.name) == path.as_ref()) {
                let v = eye(e);
                (out.from, out.angle, out.span) = (v.from, v.angle, v.span);
            }
        }
        _ => {}
    }
    out.orbit = num(v, "CO").filter(|&v| v > 0.);
    if let Some(p) = dict(f, v, "P") {
        let side = |k: &str| match name(f, p, k).as_str() { "Max" => "max", "W" => "w", "H" => "h", "Absolute" => "points", _ => "min" };
        if name(f, p, "Subtype") == "O" {
            out.span = Some(1. / num(p, "OS").filter(|&s| s > 0.).unwrap_or(1.));
            out.angle = None;
            out.fit = if p.has(b"OB") { side("OB") } else { "points" };
        } else {
            out.angle = num(p, "FOV").filter(|a| (0.1..179.).contains(a)).or(out.angle);
            out.fit = if p.has(b"PS") { side("PS") } else { "w" };
        }
    }
    out.back = dict(f, v, "BG").and_then(|b| <[f32; 3]>::try_from(floats(f, b, "C")).ok()).map(|c| c.map(|v| v.clamp(0., 1.)));
    out.mode = dict(f, v, "RM").map(|m| match name(f, m, "Subtype").as_str() {
        "SolidWireframe" | "TransparentWireframe" => "both",
        "Wireframe" | "ShadedWireframe" | "HiddenWireframe" => "wire",
        _ => "solid",
    });
    let changed = |n: &Object| f.dereference(n).ok().and_then(|n| n.1.as_dict().ok()).map(|n| floats(f, n, "M")).is_some_and(|m| m.len() == 12 && m != STILL);
    let nodes = list(f, v, "NA");
    for (is, what) in [(!list(f, v, "SA").is_empty(), "the cut through the model"), (!list(f, v, "MA").is_empty(), "labels"), (nodes.iter().any(changed), "parts that are moved apart")] {
        if is {
            out.less.push(what);
        }
    }
    let nodes: std::collections::HashMap<String, (Option<bool>, Option<f32>)> =
        nodes.iter().filter_map(|o| f.dereference(o).ok()?.1.as_dict().ok()).map(|n| (string(f, n, "N"), (get(f, n, "V").and_then(|o| o.as_bool().ok()), num(n, "O")))).collect();
    if !nodes.is_empty() {
        for (i, p) in scene.places.iter().enumerate() {
            let (mut seen, mut clear, mut at) = (None, None, Some(&p.name));
            for _ in 0..200 {
                let Some(n) = at else { break };
                if let Some(said) = nodes.get(n) {
                    seen = seen.or(said.0);
                    clear = clear.or(said.1);
                }
                at = scene.above.get(n);
            }
            if seen == Some(false) {
                out.hidden.push(i);
            } else if let Some(c) = clear.filter(|&c| c < 0.999) {
                out.faint.push((i, c.max(0.)));
            }
        }
    }
    out
}
/// A place to look from that is stored in the model: it looks backwards along its third direction.
fn eye(e: &u3d::Eye) -> View {
    let m = e.at;
    let from = [m[4], m[5], m[6], -m[8], -m[9], -m[10], m[12], m[13], m[14]];
    View { name: e.name.clone(), from: Some(from), angle: e.angle, span: e.height, fit: "h", ..View::default() }
}

/// The contents of a model. A small packed one can grow without end, so it is not unpacked further than the limit.
fn unpacked(s: &Stream) -> Result<Vec<u8>> {
    let filters = s.filters().unwrap_or_default();
    let mut out = vec![];
    if filters.first().is_some_and(|f| *f == b"FlateDecode") {
        // What comes before a damaged place is still good.
        let _ = flate2::read::ZlibDecoder::new(&s.content[..]).take(LARGEST_MODEL as u64 + 1).read_to_end(&mut out);
    }
    if s.content.len().max(out.len()) > LARGEST_MODEL {
        bail!(u3d::TOO_LARGE);
    }
    match filters.len() {
        0 => Ok(s.content.clone()),
        1 if !out.is_empty() && !s.dict.has(b"DecodeParms") => Ok(out),
        _ => s.get_plain_content().context("This 3D model is packed in a way that cannot be read."),
    }
}

/// The kind of a picture, if it is small enough to be shown.
fn picture(data: &[u8]) -> Option<&'static str> {
    use image::ImageFormat::*;
    let r = image::ImageReader::new(std::io::Cursor::new(data)).with_guessed_format().ok()?;
    let mime = match r.format()? { Png => "image/png", Jpeg => "image/jpeg", _ => return None };
    let (w, h) = r.into_dimensions().ok()?;
    (w > 0 && h > 0 && w <= 8192 && h <= 8192).then_some(mime)
}

/// All that the window needs: the length of a description, the description, and then the numbers it speaks of.
fn pack(scene: &u3d::Scene, views: Vec<View>, first: usize) -> Vec<u8> {
    let kinds: Vec<_> = scene.pictures.iter().map(|p| picture(p)).collect();
    let mut missing = vec![];
    for g in &scene.gaps {
        missing.push(match g {
            Gap::Private => "parts that only the program of its maker can read",
            Gap::Damaged => "damaged parts",
            Gap::Surface => "some pictures on its surfaces",
            Gap::Elsewhere => "parts that are in another file",
            Gap::Moving => "movements",
            Gap::Lettering => "lettering",
        });
    }
    if kinds.iter().any(|k| k.is_none()) && !scene.gaps.contains(&Gap::Surface) {
        missing.push("some pictures on its surfaces");
    }
    let looks: Vec<_> = scene.looks.iter().map(|l| json!({ "color": l.color, "glow": l.glow, "shine": l.shine, "gloss": l.gloss, "lit": l.lit, "own": l.own, "picture": l.picture.filter(|&p| kinds[p].is_some()) })).collect();
    let shapes: Vec<_> = scene.shapes.iter().map(|s| json!([match s.kind { Kind::Faces => 0, Kind::Lines => 1, Kind::Points => 2 }, s.first, s.count])).collect();
    let places: Vec<_> = scene.places.iter().map(|p| json!([p.shape, p.look, p.at])).collect();
    let pictures: Vec<_> = scene.pictures.iter().zip(&kinds).map(|(p, k)| json!([k, if k.is_some() { p.len() } else { 0 }])).collect();
    let on = scene.looks.iter().any(|l| l.picture.is_some());
    let head = json!({ "corners": scene.pos.len(), "indexes": scene.index.len(), "on": on, "looks": looks, "shapes": shapes, "places": places, "pictures": pictures, "views": views, "first": first, "missing": missing }).to_string();
    let mut out = Vec::with_capacity(8 + head.len() + scene.pos.len() * 28 + scene.index.len() * 4);
    out.extend((head.len() as u32).to_le_bytes());
    out.extend(head.as_bytes());
    out.resize(out.len().next_multiple_of(4), b' ');
    scene.pos.iter().flatten().for_each(|v| out.extend(v.to_le_bytes()));
    scene.normal.iter().flatten().for_each(|v| out.extend(v.to_le_bytes()));
    scene.color.iter().for_each(|v| out.extend(v));
    if on {
        scene.on.iter().flatten().for_each(|v| out.extend(v.to_le_bytes()));
    }
    scene.index.iter().for_each(|v| out.extend(v.to_le_bytes()));
    scene.pictures.iter().zip(&kinds).filter(|k| k.1.is_some()).for_each(|(p, _)| out.extend(p));
    out
}

impl Doc {
    /// The 3D models on a page.
    pub fn models(&mut self, page: usize) -> Result<Vec<Model>> {
        let geo = self.geo(page)?;
        // Nearly all pages have none, and then the file need not be read a second time.
        let h = self.raw.page(page)?;
        let count = unsafe { self.p.FPDFPage_GetAnnotCount(h) };
        let known = [ffi::FPDF_ANNOT_THREED, ffi::FPDF_ANNOT_RICHMEDIA];
        if !(0..count).any(|i| self.annot(page, i as usize).is_ok_and(|a| known.contains(&a.kind()))) {
            return Ok(vec![]);
        }
        let f = Document::load_mem(&self.bytes()?).context("This file is damaged.")?;
        let p = f.page_iter().nth(page).context("That page is not there.")?;
        let mut out = vec![];
        for (id, a) in list(&f, f.get_dictionary(p)?, "Annots").iter().enumerate() {
            let Some(x) = f.dereference(a).ok().and_then(|o| o.1.as_dict().ok()) else { continue };
            let hidden = get(&f, x, "F").and_then(|o| o.as_i64().ok()).is_some_and(|v| v & (HIDDEN | NO_VIEW) != 0);
            let Some(found) = find(&f, x).filter(|_| !hidden) else { continue };
            let &[a, b, c, d] = &floats(&f, x, "Rect")[..] else { continue };
            let closed = match (found.kind, found.data) {
                (_, None) => Some(FAR_MODEL),
                ("prc", _) => Some(PRC_MODEL),
                _ => None,
            };
            out.push(Model { id, rect: geo.view_rect(a, b, c, d), about: string(&f, x, "Contents"), closed });
        }
        Ok(out)
    }
    /// Reads a model, for the window to draw it.
    pub fn model(&mut self, page: usize, id: usize) -> Result<Vec<u8>> {
        let (f, x) = self.annot_copy(page, id)?;
        let found = find(&f, &x).context("There is no 3D model here any more.")?;
        let data = unpacked(found.data.context(FAR_MODEL)?)?;
        if data.starts_with(b"PRC") {
            bail!(PRC_MODEL);
        }
        if !u3d::is_u3d(&data) {
            bail!(OTHER_MODEL);
        }
        let scene = u3d::read(&data).map_err(anyhow::Error::msg)?;
        drop(data);
        if scene.places.is_empty() {
            bail!(if scene.gaps.contains(&Gap::Private) { PRIVATE_MODEL } else if scene.gaps.contains(&Gap::Elsewhere) { FAR_MODEL } else { EMPTY_MODEL });
        }
        let mut views: Vec<View> = found.views.iter().map(|v| view(&f, v, &scene)).collect();
        if views.is_empty() {
            views = scene.eyes.iter().take(100).map(eye).collect();
        }
        Ok(pack(&scene, views, found.first))
    }
}

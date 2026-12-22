//! Paragraphs as the window shows them while they are edited, and what it sends back: lines of styled pieces.
use super::*;
use crate::surgery::{mul, Mat};
use crate::webfont::{self, Outline, Seg};
use base64::{prelude::BASE64_STANDARD, Engine as _};

/// What the window keeps about a paragraph that it laid out itself, such as its alignment and the width of its box.
/// It is stored next to the text in the page. Only the number of the box matters to the engine.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Note {
    pub id: u32,
    pub mark: bool,
    /// Which line of its box it is in.
    pub line: Option<u32>,
    /// Its letters were set wide, so that not every gap is a space.
    pub wide: bool,
    /// Which way the paragraph runs, if that was chosen: from right to left or not.
    pub rtl: Option<bool>,
    pub text: String,
}

const TEXT_MARK: &std::ffi::CStr = c"QuillfoldText";
const BULLET_MARK: &std::ffi::CStr = c"QuillfoldMark";

impl Note {
    fn new(text: &str, mark: bool) -> Result<Note> {
        #[derive(Deserialize)]
        struct Id {
            b: u32,
            i: Option<u32>,
            #[serde(default)]
            t: u8,
            d: Option<char>,
        }
        if !text.is_ascii() || text.contains(['(', ')', '\\']) || text.len() > 2000 {
            bail!("The note about a paragraph is not valid.");
        }
        let Id { b, i, t, d } = serde_json::from_str(text)?;
        Ok(Note { id: b, mark, line: i, wide: t == 1, rtl: d.map(|d| d == 'r'), text: text.into() })
    }
    pub fn of(p: P, o: FPDF_PAGEOBJECT) -> Option<Note> {
        unsafe {
            for i in 0..p.FPDFPageObj_CountMarks(o).max(0) {
                let m = p.FPDFPageObj_GetMark(o, i as _);
                let get = |f: &dyn Fn(*mut u16, u64, *mut u64) -> i32| {
                    crate::read_wide(|b, n| {
                        let mut len = 0;
                        f(b, n, &mut len);
                        len
                    })
                };
                let name = get(&|b, n, len| p.FPDFPageObjMark_GetName(m, b as _, n as _, len as *mut _ as _));
                let mark = name.as_bytes() == BULLET_MARK.to_bytes();
                if mark || name.as_bytes() == TEXT_MARK.to_bytes() {
                    return Note::new(&get(&|b, n, len| p.FPDFPageObjMark_GetParamStringValue(m, c"N".as_ptr(), b as _, n as _, len as *mut _ as _)), mark).ok();
                }
            }
        }
        None
    }
    pub fn write(&self, p: P, doc: FPDF_DOCUMENT, o: FPDF_PAGEOBJECT) {
        let text = std::ffi::CString::new(self.text.as_str()).unwrap_or_default();
        unsafe {
            let m = p.FPDFPageObj_AddMark(o, if self.mark { BULLET_MARK } else { TEXT_MARK }.as_ptr());
            p.FPDFPageObjMark_SetStringParam(doc, o, m, c"N".as_ptr(), text.as_ptr());
        }
    }
}

/// A paragraph with everything that is needed to draw it again.
#[derive(Serialize, Debug, Clone)]
pub struct Sheet {
    pub id: usize,
    pub rect: Rect,
    pub angle: f32,
    /// Where the left edge meets the first baseline on the page.
    pub origin: (f32, f32),
    /// left, center, right or both
    pub align: String,
    /// Where lines end, and how far they could go on this page.
    pub right: f32,
    pub room: f32,
    /// Where lines that run from right to left could begin, if that is further out than the left edge.
    pub left: f32,
    pub lines: Vec<SheetLine>,
    /// TrueType fonts with the letters of the document's own fonts, by name, as Base64.
    pub fonts: Vec<(String, String)>,
}
#[derive(Serialize, Debug, Clone)]
pub struct SheetLine {
    /// From the origin, along the line and down.
    pub x: f32,
    pub y: f32,
    pub w: f32,
    /// The line only ends because the next word had no room.
    pub soft: bool,
    /// Runs from right to left.
    pub rtl: bool,
    pub note: Option<String>,
    pub runs: Vec<RunView>,
    /// The bullet or number in front of it.
    pub mark: Vec<RunView>,
}
/// Characters that look the same.
#[derive(Serialize, Debug, Clone)]
pub struct RunView {
    pub text: String,
    /// The line and place of its first character.
    pub at: (usize, usize),
    pub x: f32,
    pub w: f32,
    /// Room after every letter, and more for spaces.
    pub ls: f32,
    pub ws: f32,
    pub family: String,
    pub serif: bool,
    pub mono: bool,
    pub bold: bool,
    pub italic: bool,
    pub size: f32,
    pub color: [u32; 4],
    /// Above the baseline, in parts of the size.
    pub rise: f32,
    pub wide: f32,
    pub under: Option<Rule>,
    pub strike: Option<Rule>,
    /// Name of the font in `fonts`.
    pub font: Option<String>,
}

/// New lines for a paragraph.
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct Lines {
    /// Where new text starts. Existing text has its own place.
    pub origin: Option<(f32, f32)>,
    pub lines: Vec<NewLine>,
    /// Turns the text around the middle of `about`, clockwise in degrees, and moves it.
    pub turn: f32,
    pub about: Option<(f32, f32)>,
    pub shift: (f32, f32),
}
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct NewLine {
    pub x: f32,
    pub y: f32,
    /// Spaces are stretched so that the line gets this width.
    pub fill: Option<f32>,
    /// The line should not get longer than this.
    pub max: Option<f32>,
    /// The line ends here, instead of starting at `x`.
    pub end: Option<f32>,
    /// Runs from right to left. If this is not said, its letters decide.
    pub rtl: Option<bool>,
    pub note: Option<String>,
    pub pieces: Vec<Piece>,
    /// A bullet or number, and its place.
    pub mark: Vec<Piece>,
    pub mark_x: f32,
}
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct Piece {
    pub text: String,
    /// The line and place where these characters were before.
    pub at: Option<(usize, usize)>,
    /// A character whose look new characters take over.
    pub like: Option<(usize, usize)>,
    #[serde(flatten)]
    pub style: Dress,
}
/// What to change about the look of some characters.
#[derive(Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct Dress {
    #[serde(flatten)]
    pub basic: Restyle,
    pub under: Option<bool>,
    pub strike: Option<bool>,
    /// Above the baseline, in parts of the size.
    pub rise: Option<f32>,
    /// Width of the letters compared to their height.
    pub wide: Option<f32>,
    /// Points added after every letter, and to every space.
    pub track: Option<f32>,
    pub space: Option<f32>,
}
impl Dress {
    fn is_empty(&self) -> bool {
        self.basic.is_empty() && self.under.is_none() && self.strike.is_none() && self.rise.is_none() && self.wide.is_none() && self.track.is_none() && self.space.is_none()
    }
}

/// A line that the page draws under or through some characters of a paragraph.
struct Drawn {
    line: usize,
    chars: Range<usize>,
    under: bool,
    rule: Rule,
    /// Its box on the page, to find it in the page's data.
    area: crate::graphics::Area,
    h: FPDF_PAGEOBJECT,
}
type Rules = HashMap<(usize, usize), (Option<Rule>, Option<Rule>)>;

fn by_char(rules: &[Drawn]) -> Rules {
    let mut out = Rules::new();
    for r in rules {
        for k in r.chars.clone() {
            let e = out.entry((r.line, k)).or_default();
            *(if r.under { &mut e.0 } else { &mut e.1 }) = Some(r.rule);
        }
    }
    out
}

/// The letters that are most likely to be typed, in order.
fn latin() -> impl Iterator<Item = char> {
    (' '..='~').chain('\u{a1}'..='\u{ff}').chain("–—‘’“”•…€".chars())
}
fn name_of(font: &[u8]) -> String {
    use std::hash::{DefaultHasher, Hash, Hasher};
    let mut h = DefaultHasher::new();
    font.hash(&mut h);
    format!("qf{:x}", h.finish())
}

/// Letters that the window can show with a font made for it. Scripts whose letters join need the rules of a real font.
fn alone(c: char) -> bool {
    !(0x590..0x1D00).contains(&(c as u32))
}
/// Whether the font of a paragraph has this sign the way the window expects it. Where the file says what a bracket
/// means and not how it looks, its font holds the turned one, and the window would turn it once more.
fn upright(b: &Block, c: char) -> bool {
    crate::order::mirror(c) == c || !b.lines.iter().any(|l| l.turned)
}

impl Doc {
    /// Everything about one paragraph, or about several as if they were one. Fonts that the window already has are only named.
    pub fn sheet(&mut self, page: usize, ids: &[usize], have: &[String]) -> Result<Sheet> {
        let geo = self.geo(page)?;
        let t = self.page_text(page)?;
        let b = t.merged(ids)?;
        let rules = by_char(&self.rules(page, &t, &b)?);
        let (mut w, mut fonts) = (Setter::new(self, t.objs.clone(), b.dir), vec![]);
        w.blanks(&b);
        let mut names: HashMap<(usize, i32), String> = HashMap::new();
        // The letters that the engine would write with each font are the ones that the window gets.
        let mut seen = HashSet::new();
        for (i, l) in b.lines.iter().enumerate() {
            for &o in l.objs.iter().chain(&l.marks) {
                let ob = &t.objs[o];
                if ob.type3 || !seen.insert((ob.font as usize, (ob.wide() * 100.0).round() as i32)) {
                    continue;
                }
                let style = Style::of(o, ob);
                let mut chars: HashSet<char> = t.objs.iter().filter(|x| x.font == ob.font).flat_map(|x| x.chars.iter().map(|c| c.u)).collect();
                chars.extend(latin());
                let all: Vec<NewCh> = chars.into_iter().filter(|c| alone(*c) && upright(&b, *c)).map(|u| NewCh { u, old: Some((i, 0)), style: style.clone() }).collect();
                w.learn(self, &all)?;
                let made = w.web_font(ob, ob.wide());
                if let Some(data) = made {
                    let name = name_of(&data);
                    if !have.contains(&name) && !fonts.iter().any(|f: &(String, String)| f.0 == name) {
                        fonts.push((name.clone(), BASE64_STANDARD.encode(data)));
                    }
                    names.insert((ob.font as usize, (ob.wide() * 100.0).round() as i32), name);
                }
            }
        }
        let (left, base) = (b.left(), b.lines[0].base);
        let align = b.align();
        let right = if align == Align::Both { b.flush_right() } else { b.right() };
        let room = geo_right(&geo, &b).max(right);
        let rtl = b.lines[0].rtl;
        let edge = if b.lines.len() == 1 && !rtl { room } else { right };
        let first = if b.lines.len() == 1 && rtl { geo_left(&geo, &b).min(left) } else { left };
        let lines = b
            .lines
            .iter()
            .enumerate()
            .map(|(i, l)| SheetLine {
                x: l.left - left,
                y: base - l.base,
                w: l.right - l.left,
                soft: b.soft(i, right),
                rtl: l.rtl,
                note: l.note.as_ref().map(|n| n.text.clone()),
                runs: w.runs_of(i, l, &rules, &names, left),
                mark: l.mark(&t.objs).into_iter().flat_map(|m| w.runs_of(i, &m, &Rules::new(), &names, left)).collect(),
            })
            .collect();
        let v = b.view(ids[0], &t.objs, &geo);
        Ok(Sheet {
            id: ids[0],
            rect: v.rect,
            angle: v.angle,
            origin: geo.view(left * b.dir.0 - base * b.dir.1, left * b.dir.1 + base * b.dir.0),
            align: match align {
                Align::Left => "left",
                Align::Center => "center",
                Align::Right => "right",
                Align::Both => "both",
            }
            .into(),
            right: edge - left,
            room: room - left,
            left: first - left,
            lines,
            fonts,
        })
    }

    /// A font for the window with letters this wide: the one that draws a character of a paragraph, or one of this computer.
    /// Returns its name and data.
    pub fn wide_font(&mut self, page: usize, from: Option<(usize, usize, usize)>, style: &Restyle, wide: f32) -> Result<(String, String)> {
        let wide = wide.clamp(0.1, 10.0);
        let mut own = None;
        if let (Some((id, line, k)), true) = (from, style.family.is_none() && style.bold.is_none() && style.italic.is_none()) {
            let t = self.page_text(page)?;
            let b = t.merged(&[id])?;
            let o = b.lines.get(line).and_then(|l| l.chars.get(k.min(l.chars.len() - 1))).map(|c| c.obj).ok_or_else(|| anyhow::anyhow!("That text is no longer there."))?;
            let mut w = Setter::new(self, t.objs.clone(), b.dir);
            w.blanks(&b);
            let chars: HashSet<char> = t.objs.iter().filter(|x| x.font == t.objs[o].font).flat_map(|x| x.chars.iter().map(|c| c.u)).chain(latin()).collect();
            let all: Vec<NewCh> = chars.into_iter().filter(|c| alone(*c) && upright(&b, *c)).map(|u| NewCh { u, old: Some((line, 0)), style: Style::of(o, &t.objs[o]) }).collect();
            w.learn(self, &all)?;
            own = w.web_font(&t.objs[o], wide);
        }
        let data = match own {
            Some(d) => d,
            None => {
                let look = Look { family: style.family.clone().unwrap_or("Helvetica".into()), bold: style.bold == Some(true), italic: style.italic == Some(true), ..Look::default() };
                let face = self.fonts.pick(&look)?;
                let list: Vec<(char, Outline)> = self.fonts.outlines(face, &latin().collect::<Vec<_>>());
                webfont::build("Page", &list, wide)
            }
        };
        Ok((name_of(&data), BASE64_STANDARD.encode(data)))
    }

    /// A picture of a page without some of its paragraphs, to put under the text that is being edited.
    pub fn render_without(&mut self, page: usize, ids: &[usize], scale: f32, clip: Option<(i32, i32, i32, i32)>) -> Result<(u32, u32, Vec<u8>)> {
        let t = self.page_text(page)?;
        let mut off: Vec<FPDF_PAGEOBJECT> = vec![];
        for b in ids.iter().filter_map(|&i| t.blocks.get(i)) {
            let hs: Vec<_> = b.objs().map(|o| t.objs[o].h).collect();
            off.extend(self.silent(page, &t, &hs)?.iter().map(|s| s.0));
            off.extend(self.rules(page, &t, b)?.iter().map(|r| r.h));
            off.extend(hs);
        }
        let p = self.p;
        let set = |on: i32| {
            for &h in &off {
                unsafe { p.FPDFPageObj_SetIsActive(h, on) };
            }
        };
        set(0);
        let r = self.render(page, scale, clip);
        set(1);
        r
    }

    /// Replaces paragraphs by these lines, or adds new text. Lines that are as they were keep their bytes.
    pub fn set_lines(&mut self, page: usize, ids: &[usize], new: &Lines) -> Result<()> {
        let empty = new.lines.iter().all(|l| l.pieces.iter().all(|p| p.text.trim().is_empty()));
        if ids.is_empty() && empty {
            bail!("There is no text to add.");
        }
        self.guarded(if ids.is_empty() { "Add text" } else { "Edit text" }, page, |d| Ok(((), d.write_lines(page, ids, new, &[])?)))
    }

    /// `from` lists paragraphs of other pages. Letters that come from there keep their look and their fonts.
    pub(crate) fn write_lines(&mut self, page: usize, ids: &[usize], new: &Lines, from: &[(usize, Vec<usize>)]) -> Result<Rect> {
        if !from.is_empty() {
            if from.len() > 12 {
                bail!("This text comes from too many pages at once.");
            }
            // All of these pages have to stay open together.
            self.raw.drop_pages();
        }
        let geo = self.geo(page)?;
        let mut t = self.page_text(page)?;
        let mut b = if ids.is_empty() { None } else { Some(t.merged(ids)?) };
        if b.as_ref().is_some_and(|b| !b.editable(&t.objs)) {
            bail!("This text is drawn in a way that cannot be edited.");
        }
        let still = new.turn == 0.0 && new.shift == (0.0, 0.0);
        // Lines that are the same in every way stay as they are.
        let mut keep = vec![false; b.as_ref().map_or(0, |b| b.lines.len())];
        let mut same = vec![false; new.lines.len()];
        if let Some(b) = b.as_ref().filter(|_| still) {
            let (left, base) = (b.left(), b.lines[0].base);
            for (n, l) in new.lines.iter().enumerate() {
                let Some(row) = l.pieces.first().and_then(|p| p.at).map(|a| a.0).filter(|&r| r < b.lines.len()) else { continue };
                let old = &b.lines[row];
                let mut k = 0;
                let whole = l.pieces.iter().all(|p| {
                    let ok = p.at == Some((row, k)) && p.style.is_empty() && old.chars.iter().skip(k).map(|c| c.u).take(p.text.chars().count()).eq(p.text.chars());
                    k += p.text.chars().count();
                    ok
                }) && k == old.chars.len();
                let mark = old.mark(&t.objs).map_or(String::new(), |m| m.text());
                let place = (old.left - left - l.x).abs() < 0.02 && (base - old.base - l.y).abs() < 0.02 && l.fill.is_none_or(|f| (f - (old.right - old.left)).abs() < 0.6);
                if whole && place && l.rtl.is_none_or(|r| r == old.rtl) && old.note.as_ref().map(|n| &n.text) == l.note.as_ref() && mark == l.mark.iter().map(|p| p.text.as_str()).collect::<String>() {
                    (keep[row], same[n]) = (true, true);
                }
            }
        }
        let mut area: Option<Rect> = b.as_ref().map(|b| b.view(0, &t.objs, &geo).rect.grow(b.lines[0].size * 0.4));
        // Lines under text are drawings of their own. They go first, while the old text still shows where they are.
        let mut rules = Rules::new();
        if let Some(old) = b.clone() {
            let found = self.rules(page, &t, &old)?;
            let gone: Vec<_> = found.iter().filter(|r| !keep[r.line]).map(|r| r.area).collect();
            rules = by_char(&found);
            if !gone.is_empty() {
                self.drop_drawings(page, &gone)?;
                t = self.page_text(page)?;
                b = Some(t.merged(ids)?);
            }
        }
        let (dir, left, base) = match &b {
            Some(b) => (b.dir, b.left(), b.lines[0].base),
            None => {
                let (x, y) = new.origin.unwrap_or_default();
                let (o, e) = (geo.page(x, y), geo.page(x + 1.0, y));
                let dir = (e.0 - o.0, e.1 - o.1);
                (dir, o.0 * dir.0 + o.1 * dir.1, -o.0 * dir.1 + o.1 * dir.0)
            }
        };
        let mut objs = t.objs.clone();
        // Where letters take their look from: this paragraph, and then those of the other pages.
        let mut src = b.clone();
        for (other, ids) in from {
            let t = self.page_text(*other)?;
            let mut o = t.merged(ids)?;
            let first = src.as_ref().map_or(0, |b| b.lines.len());
            let found = self.rules(*other, &t, &o)?;
            rules.extend(by_char(&found).into_iter().map(|((l, k), r)| ((l + first, k), r)));
            let n = objs.len();
            // That page may be turned another way.
            let turn: Mat = [dir.0 * o.dir.0 + dir.1 * o.dir.1, dir.1 * o.dir.0 - dir.0 * o.dir.1, dir.0 * o.dir.1 - dir.1 * o.dir.0, dir.0 * o.dir.0 + dir.1 * o.dir.1, 0.0, 0.0];
            objs.extend(t.objs.iter().cloned().map(|x| {
                let m = mul([x.m[0], x.m[1], x.m[2], x.m[3], 0.0, 0.0], turn);
                Obj { m: [m[0], m[1], m[2], m[3]], ..x }
            }));
            for l in &mut o.lines {
                l.objs.iter_mut().chain(&mut l.marks).for_each(|i| *i += n);
                l.chars.iter_mut().for_each(|c| c.obj += n);
            }
            match &mut src {
                Some(b) => b.lines.extend(o.lines),
                None => src = Some(Block { dir, ..o }),
            }
        }
        objs.push(dummy_obj(Look { family: "Helvetica".into(), ..Look::default() }, 12.0, [0, 0, 0, 255], [dir.0, dir.1, -dir.1, dir.0]));
        let plain = objs.len() - 1;
        let mut w = Setter::new(self, objs, dir);
        w.after = (!still).then(|| {
            let c = new.about.unwrap_or_default();
            let (c, z, m) = (geo.page(c.0, c.1), geo.page(0.0, 0.0), geo.page(new.shift.0, new.shift.1));
            let (sin, cos) = (-new.turn).to_radians().sin_cos();
            let turn: Mat = mul(mul([1.0, 0.0, 0.0, 1.0, -c.0, -c.1], [cos, sin, -sin, cos, 0.0, 0.0]), [1.0, 0.0, 0.0, 1.0, c.0, c.1]);
            mul(turn, [1.0, 0.0, 0.0, 1.0, m.0 - z.0, m.1 - z.1])
        });
        let mut runs = vec![];
        if let Some(b) = &src {
            w.blanks(b);
            for (i, l) in b.lines.iter().enumerate() {
                w.gaps(i, l);
            }
            let all: Vec<NewCh> = b.lines.iter().enumerate().flat_map(|(i, l)| l.chars.iter().map(move |c| (i, c))).map(|(i, c)| NewCh { u: c.u, old: Some((i, 0)), style: Style::of(c.obj, &w.objs[c.obj]) }).collect();
            w.learn(self, &all)?;
            runs = b.lines.iter().enumerate().map(|(i, l)| w.runs_of(i, l, &rules, &HashMap::new(), left)).collect();
        }
        let look = |d: &Doc, w: &Setter, p: &Piece, bullet: bool| -> Result<Vec<NewCh>> {
            let text = p.text.replace(['\u{a0}', '\t'], " ");
            text.chars()
                .filter(|c| !c.is_control())
                .enumerate()
                .map(|(i, u)| {
                    let old = p.at.filter(|_| !bullet).map(|(l, k)| (l, k + i)).filter(|&(l, k)| src.as_ref().and_then(|b| b.lines.get(l)?.chars.get(k)).is_some_and(|c| c.u == u));
                    let from = old.or(p.at).or(p.like).and_then(|(l, k)| {
                        let line = src.as_ref()?.lines.get(l)?;
                        // A gap takes its look from the letter before it.
                        let c = line.chars.get(k.min(line.chars.len() - 1))?;
                        let run = runs[l].iter().rfind(|r: &&RunView| r.at.1 <= k)?;
                        let o = &w.objs[c.obj];
                        let r = c.t - line.base;
                        let mut s = Style { rise: if r.abs() > 0.02 * line.size { r } else { 0.0 }, loose: (run.ls, run.ws), ..Style::of(c.obj, o) };
                        (s.under, s.strike) = rules.get(&(l, k)).copied().unwrap_or_default();
                        Some(s)
                    });
                    let mut s = from.unwrap_or_else(|| Style::of(plain, &w.objs[plain]));
                    d.dress(&mut s, &p.style)?;
                    // The plain look stands for no font of the document.
                    if s.obj == plain && s.face.is_none() {
                        s.face = Some(d.fonts.pick(&s.look)?);
                    }
                    Ok(NewCh { u, old, style: s })
                })
                .collect()
        };
        let mut todo = vec![];
        for (n, l) in new.lines.iter().enumerate().filter(|(n, _)| !same[*n]) {
            let mut parts = [vec![], vec![]];
            for (part, pieces) in parts.iter_mut().zip([&l.pieces, &l.mark]) {
                for p in pieces {
                    part.extend(look(self, &w, p, std::ptr::eq(pieces, &l.mark))?);
                }
            }
            // Blanks at the end of a line are not drawn, and must not count when it is stretched or centred.
            while parts[0].last().is_some_and(|c| c.u == ' ') {
                parts[0].pop();
            }
            todo.push((n, parts));
        }
        let mut added: HashMap<char, i32> = HashMap::new();
        for (n, parts) in todo {
            let l = &new.lines[n];
            let [text, mark] = parts;
            w.right = l.rtl.unwrap_or_else(|| crate::order::most(text.iter().map(|c| c.u)) == Some(true));
            let base = base - l.y;
            for (part, bullet) in [(text, false), (mark, true)] {
                if part.is_empty() {
                    continue;
                }
                w.learn(self, &part)?;
                let mut part = w.resolve(self, part)?;
                // A number and its full stop come from one font.
                if let Some(face) = part.iter().find_map(|c| c.style.face).filter(|_| bullet) {
                    part.iter_mut().for_each(|c| c.style.face = Some(face));
                    part = w.resolve(self, part)?;
                }
                part.iter().for_each(|c| *added.entry(c.u).or_default() += 1);
                w.note = l.note.as_deref().map(|t| Note::new(t, bullet)).transpose()?;
                let s = left + if bullet { l.mark_x } else { l.x };
                let fill = l.fill.filter(|_| !bullet);
                w.even = fill.is_some();
                let mut wide = w.width(&part)?;
                if let (Some(max), None, false) = (l.max, fill, bullet) {
                    // The window measures with other fonts at times. A little too long is drawn a little tighter.
                    let over = wide - max;
                    let count = part.len() as f32;
                    if over > 0.3 && over < 0.03 * wide && part.iter().all(|c| alone(c.u)) {
                        for c in &mut part {
                            c.style.track = Some(c.style.track.unwrap_or(c.style.loose.0) - over / count);
                        }
                        wide = max;
                    }
                }
                let s = match l.end.filter(|_| !bullet) {
                    Some(e) => left + e - fill.unwrap_or(wide),
                    None => s,
                };
                w.place(&part, s, base, fill)?;
                w.even = false;
                let big = part.iter().map(|c| c.style.size + c.style.rise.abs()).fold(0.0, f32::max);
                let (s1, t0, t1) = (s + fill.unwrap_or(wide).max(wide), base - 0.4 * big, base + 1.1 * big);
                let at = |s: f32, t: f32| {
                    let m: Mat = [1.0, 0.0, 0.0, 1.0, s * dir.0 - t * dir.1, s * dir.1 + t * dir.0];
                    let m = w.after.map_or(m, |x| mul(m, x));
                    geo.view(m[4], m[5])
                };
                let c = [at(s, t0), at(s1, t0), at(s, t1), at(s1, t1)];
                let r = Rect::from_corners(c[0], c[3]).union(Rect::from_corners(c[1], c[2])).grow(0.15 * big);
                area = Some(area.map_or(r, |a| a.union(r)));
            }
        }
        let made = w.finish()?;
        let gone: Vec<usize> = b.iter().flat_map(|b| b.lines.iter().enumerate().filter(|(i, _)| !keep[*i]).flat_map(|(_, l)| l.objs.iter().chain(&l.marks).copied())).collect();
        let area = area.unwrap_or_default();
        if gone.is_empty() && made.is_empty() {
            return Ok(area);
        }
        // Afterwards every letter has to be there, and none more.
        let mut want = t.count();
        gone.iter().flat_map(|&o| &t.objs[o].chars).for_each(|c| *want.entry(c.u).or_default() -= 1);
        added.into_iter().for_each(|(c, n)| *want.entry(c).or_default() += n);
        let gone: Vec<_> = gone.into_iter().map(|o| t.objs[o].h).collect();
        self.exchange(page, &t, &gone, made)?;
        self.expect(page, want)?;
        Ok(area)
    }

    pub(crate) fn has_rules(&mut self, page: usize, t: &PageText, b: &Block) -> Result<bool> {
        Ok(!self.rules(page, t, b)?.is_empty())
    }

    /// Moves paragraphs, each by its own way on the page as displayed. Returns the area that may look different.
    pub(crate) fn shift_blocks(&mut self, page: usize, moves: &[(usize, f32, f32)]) -> Result<Rect> {
        let geo = self.geo(page)?;
        let t = self.page_text(page)?;
        let zero = geo.page(0.0, 0.0);
        let (mut acts, mut area, mut drawn) = (HashMap::new(), None::<Rect>, vec![]);
        let (addr, _) = self.addresses(page)?;
        for &(id, dx, dy) in moves {
            let b = t.merged(&[id])?;
            let v = b.view(id, &t.objs, &geo).rect.grow(b.lines[0].size * 0.4);
            let v = v.union(Rect { x: v.x + dx, y: v.y + dy, ..v });
            area = Some(area.map_or(v, |a| a.union(v)));
            let z = geo.page(dx, dy);
            let (x, y) = (z.0 - zero.0, z.1 - zero.1);
            drawn.extend(self.rules(page, &t, &b)?.into_iter().map(|r| (r.area, [1.0, 0.0, 0.0, 1.0, x, y])));
            let own: Vec<usize> = b.objs().collect();
            let hs: Vec<_> = own.iter().map(|&o| t.objs[o].h).collect();
            for (h, o) in self.silent(page, &t, &hs)?.into_iter().chain(own.iter().map(|&o| (t.objs[o].h, o))) {
                let Some(a) = addr.get(&(h as usize)) else { bail!("That text cannot be moved.") };
                let o = &t.objs[o];
                let dir = o.dir();
                let (along, across) = (x * dir.0 + y * dir.1, -x * dir.1 + y * dir.0);
                acts.insert(a.clone(), Act::Shift(along / (o.xscale() * o.size) * 1000.0, across / o.m[2].hypot(o.m[3])));
            }
        }
        self.operate(page, &acts, vec![])?;
        if !drawn.is_empty() {
            self.change_drawings(page, drawn)?;
        }
        area.ok_or_else(|| anyhow::anyhow!("Nothing was chosen."))
    }

    /// Applies chosen changes to a look.
    fn dress(&self, s: &mut Style, d: &Dress) -> Result<()> {
        let re = &d.basic;
        if let Some(f) = &re.family {
            s.look.family = f.clone();
        }
        s.look.bold = re.bold.unwrap_or(s.look.bold);
        s.look.italic = re.italic.unwrap_or(s.look.italic);
        if re.family.is_some() || re.bold.is_some() || re.italic.is_some() {
            s.face = Some(self.fonts.pick(&s.look)?);
            s.loose = (0.0, 0.0);
        }
        if let Some(z) = re.size {
            let z = z.clamp(1.0, 1000.0);
            let k = z / s.size;
            (s.rise, s.loose) = (s.rise * k, (s.loose.0 * k, s.loose.1 * k));
            s.size = z;
        }
        if let Some(c) = re.color {
            let was = s.color;
            s.color = [c[0] as u32, c[1] as u32, c[2] as u32, s.color[3]];
            for r in [&mut s.under, &mut s.strike].into_iter().flatten().filter(|r| r.color == was) {
                r.color = s.color;
            }
        }
        if let Some(on) = d.under {
            s.under = on.then(|| s.under.unwrap_or(Rule { off: -0.13, thick: 0.06, color: s.color }));
        }
        if let Some(on) = d.strike {
            s.strike = on.then(|| s.strike.unwrap_or(Rule { off: 0.26, thick: 0.055, color: s.color }));
        }
        if let Some(r) = d.rise {
            s.rise = r.clamp(-3.0, 3.0) * s.size;
        }
        if let Some(w) = d.wide {
            let w = w.clamp(0.1, 10.0);
            // Between very narrow letters a space would be too thin for other programs to tell the words apart.
            let least = |w: f32| ((0.11 - 0.25 * w) * s.size).max(0.0);
            s.loose.1 = (s.loose.1 - least(s.wide)).max(least(w));
            s.wide = w;
        }
        s.track = d.track.map(|v| v.clamp(-100.0, 500.0));
        s.space = d.space.map(|v| v.clamp(-100.0, 500.0));
        Ok(())
    }

    /// Finds the lines that are drawn under or through the characters of a paragraph.
    fn rules(&mut self, page: usize, t: &PageText, b: &Block) -> Result<Vec<Drawn>> {
        let h = self.raw.page(page)?;
        let p = self.p;
        let mut out = vec![];
        let top = unsafe { (0..p.FPDFPage_CountObjects(h)).map(|k| p.FPDFPage_GetObject(h, k)).collect() };
        let mut todo: Vec<(Mat, Vec<FPDF_PAGEOBJECT>)> = vec![([1.0, 0.0, 0.0, 1.0, 0.0, 0.0], top)];
        let matrix = |o: FPDF_PAGEOBJECT| unsafe {
            let mut m: FS_MATRIX = std::mem::zeroed();
            p.FPDFPageObj_GetMatrix(o, &mut m);
            [m.a, m.b, m.c, m.d, m.e, m.f]
        };
        while let Some((outer, list)) = todo.pop() {
            for o in list {
                match unsafe { p.FPDFPageObj_GetType(o) } as u32 {
                    FPDF_PAGEOBJ_FORM if todo.len() < 500 => {
                        let inner = unsafe { (0..p.FPDFFormObj_CountObjects(o)).map(|j| p.FPDFFormObj_GetObject(o, j as _)).collect() };
                        todo.push((mul(matrix(o), outer), inner));
                    }
                    FPDF_PAGEOBJ_PATH => {
                        let n = unsafe { p.FPDFPath_CountSegments(o) };
                        if !(2..=6).contains(&n) {
                            continue;
                        }
                        let m = mul(matrix(o), outer);
                        let (mut fill, mut stroke, mut width) = (0, 0, 0.0f32);
                        unsafe {
                            p.FPDFPath_GetDrawMode(o, &mut fill, &mut stroke);
                            p.FPDFPageObj_GetStrokeWidth(o, &mut width);
                        }
                        if fill == 0 && stroke == 0 {
                            continue;
                        }
                        let half = if stroke != 0 { width * (m[0] * m[3] - m[1] * m[2]).abs().sqrt() / 2.0 } else { 0.0 };
                        let points: Vec<(f32, f32)> = (0..n)
                            .map(|i| unsafe {
                                let (mut x, mut y) = (0.0, 0.0);
                                p.FPDFPathSegment_GetPoint(p.FPDFPath_GetPathSegment(o, i), &mut x, &mut y);
                                (x * m[0] + y * m[2] + m[4], x * m[1] + y * m[3] + m[5])
                            })
                            .collect();
                        let span = |f: &dyn Fn(&(f32, f32)) -> f32| points.iter().map(f).fold((f32::MAX, f32::MIN), |a, v| (a.0.min(v), a.1.max(v)));
                        let (s, v) = (span(&|q| q.0 * b.dir.0 + q.1 * b.dir.1), span(&|q| q.1 * b.dir.0 - q.0 * b.dir.1));
                        let (s, tall, mid) = (s, v.1 - v.0 + 2.0 * half, (v.0 + v.1) / 2.0);
                        let hit = b.lines.iter().enumerate().find_map(|(i, l)| {
                            let e = l.size;
                            let off = (mid - l.base) / e;
                            let under = (-0.35..=-0.03).contains(&off);
                            if !(tall < 0.14 * e && s.1 - s.0 > 0.25 * e && (under || (0.14..0.42).contains(&off)) && s.0 > l.left - 0.3 * e && s.1 < l.right + 0.3 * e) {
                                return None;
                            }
                            let inside = |c: &Ch| (s.0..=s.1).contains(&(c.s + c.adv / 2.0));
                            let from = l.chars.iter().position(inside)?;
                            let to = l.chars.iter().rposition(inside)? + 1;
                            let on = &l.chars[from..to];
                            if !on.iter().all(inside) {
                                return None;
                            }
                            let reach = on.iter().fold((f32::MAX, f32::MIN), |a, c| (a.0.min(c.s), a.1.max(c.s + c.adv)));
                            // The ends have to be the ends of letters. A line of a table seldom does that.
                            let ends = (reach.0 - s.0).abs() < 0.3 * e && (reach.1 - s.1).abs() < 0.3 * e;
                            ends.then_some((i, from..to, under, off, e))
                        });
                        let Some((line, chars, under, off, e)) = hit else { continue };
                        let mut c = [0u32, 0, 0, 255];
                        let [r, g, bl, a] = &mut c;
                        unsafe {
                            if fill != 0 {
                                p.FPDFPageObj_GetFillColor(o, r, g, bl, a);
                            } else {
                                p.FPDFPageObj_GetStrokeColor(o, r, g, bl, a);
                            }
                        }
                        let (x, y) = (span(&|q| q.0), span(&|q| q.1));
                        let size = t.objs[l_main(b, line, &chars)].eff().max(0.1);
                        let rule = Rule { off: off * e / size, thick: tall.max(0.01 * e) / size, color: c };
                        out.push(Drawn { line, chars, under, rule, area: (x.0 - half, y.0 - half, x.1 + half, y.1 + half), h: o });
                    }
                    _ => {}
                }
            }
        }
        Ok(out)
    }

    /// Takes thin drawings with these boxes out of the page.
    fn drop_drawings(&mut self, page: usize, areas: &[crate::graphics::Area]) -> Result<()> {
        self.change_drawings(page, areas.iter().map(|a| (*a, [0.0; 6])).collect())
    }
    /// Moves the drawings with these boxes. A matrix of zeros removes them.
    fn change_drawings(&mut self, page: usize, mut left: Vec<(crate::graphics::Area, Mat)>) -> Result<()> {
        use crate::graphics::{self, Change};
        let near = |a: f32, b: f32| (a - b).abs() < 0.6;
        let mut decide = |i: &graphics::Item| {
            let hit = left.iter().position(|(a, _)| !i.image && !i.shading && near(a.0, i.full.0) && near(a.1, i.full.1) && near(a.2, i.full.2) && near(a.3, i.full.3));
            Ok(match hit.map(|k| left.remove(k).1) {
                Some(m) if m == [0.0; 6] => Change::Drop,
                Some(m) => Change::Move(m),
                None => Change::Keep,
            })
        };
        let new = graphics::edit(&*self.bytes()?, page, None, &mut decide, |_, _, s, _| Ok(s))?;
        if !left.is_empty() {
            bail!("The line under this text is drawn in a way that cannot be changed, so nothing was changed.");
        }
        self.reload(new)?;
        self.raw.clean = true;
        Ok(())
    }
}

impl PageText {
    /// Several blocks as if they were one, in this order.
    pub(crate) fn merged(&self, ids: &[usize]) -> Result<Block> {
        let mut all = ids.iter().map(|&i| self.blocks.get(i).cloned());
        let Some(Some(mut b)) = all.next() else { bail!("That text is no longer there.") };
        for x in all {
            let Some(x) = x else { bail!("That text is no longer there.") };
            if (x.dir.0 - b.dir.0).hypot(x.dir.1 - b.dir.1) > 0.02 {
                bail!("Text that runs in different directions cannot be joined.");
            }
            b.lines.extend(x.lines);
        }
        Ok(b)
    }
}

/// The object that draws the first of some characters.
fn l_main(b: &Block, line: usize, chars: &Range<usize>) -> usize {
    b.lines[line].chars[chars.start].obj
}

impl Block {
    /// Every object of the paragraph, with its bullets.
    fn objs(&self) -> impl Iterator<Item = usize> + '_ {
        self.lines.iter().flat_map(|l| l.objs.iter().chain(&l.marks)).copied()
    }
}

impl Setter {
    /// Fonts without a space get the one that the page seems to use.
    fn blanks(&mut self, b: &Block) {
        let mut all: HashMap<usize, Vec<f32>> = HashMap::new();
        for l in &b.lines {
            // Letters that are set wide make the gaps wider too, once before and once after.
            let room: Vec<f32> = l.chars.windows(2).filter(|c| !l.mixed && !c[0].gap && !c[1].gap && c[0].u != ' ' && c[1].u != ' ').map(|c| c[1].s - c[0].s - c[0].adv).collect();
            let track = if room.is_empty() { 0.0 } else { median(room) };
            for c in l.chars.iter().filter(|c| c.gap) {
                let o = &self.objs[c.obj];
                all.entry(o.font as usize).or_default().push((c.adv - 2.0 * track) / (o.size * o.xscale()).max(0.01));
            }
        }
        self.blank.extend(all.into_iter().map(|(f, v)| (f, median(v).clamp(0.2, 0.4))));
    }
    /// The width of a character as this engine would write it, in points.
    fn natural(&self, c: &Ch) -> f32 {
        let o = &self.objs[c.obj];
        let f = o.font as usize;
        let one = o.size * o.xscale();
        match self.known.get(&(f, c.u)) {
            Some(w) => w * one,
            None if c.u == ' ' => self.blank.get(&f).copied().unwrap_or(0.25) * one,
            None => c.adv,
        }
    }

    /// Cuts a line into pieces that look the same and have even spaces.
    fn runs_of(&self, i: usize, l: &Line, rules: &Rules, names: &HashMap<(usize, i32), String>, left: f32) -> Vec<RunView> {
        let look = |k: usize| {
            let c = &l.chars[k];
            let o = &self.objs[c.obj];
            let r = c.t - l.base;
            let rise = if r.abs() > 0.02 * l.size { r / o.eff() } else { 0.0 };
            let (under, strike) = rules.get(&(i, k)).copied().unwrap_or_default();
            (o.font as usize, (o.eff() * 50.0).round(), (o.wide() * 100.0).round() as i32, o.color, (rise * 50.0).round(), under, strike)
        };
        // How much further than its own width each character reaches.
        let steps = l.steps();
        let over: Vec<f32> = l.chars.iter().zip(&steps).map(|(c, s)| s - self.natural(c)).collect();
        let mut out = vec![];
        let mut from = 0;
        while from < l.chars.len() {
            let first = look(from);
            let mut to = from + 1;
            let mut blank = None;
            let tol = 0.03 * l.size;
            if l.chars[from].u == ' ' {
                blank = Some(over[from]);
            }
            while to < l.chars.len() && look(to) == first {
                if l.chars[to].u == ' ' {
                    if blank.is_some_and(|b: f32| (b - over[to]).abs() > tol) {
                        break;
                    }
                    blank = Some(over[to]);
                }
                to += 1;
            }
            let part = &l.chars[from..to];
            let o = &self.objs[part[0].obj];
            // The last letter of a line has nothing after it.
            let n = (part.len() - usize::from(to == l.chars.len() && part.len() > 1)) as f32;
            let spaces = part.iter().filter(|c| c.u == ' ').count() as f32;
            let letters: Vec<f32> = (from..to).filter(|&k| l.chars[k].u != ' ' && k + 1 < to && l.chars[k + 1].u != ' ').map(|k| over[k]).collect();
            let joined = part.iter().any(|c| !alone(c.u));
            let mut ls = if joined || letters.is_empty() { 0.0 } else { median(letters) };
            let width = steps[from..to].iter().sum::<f32>();
            let rest = width - part.iter().map(|c| self.natural(c)).sum::<f32>() - n * ls;
            let ws = match spaces > 0.0 {
                true if l.mixed => median((from..to).filter(|&k| l.chars[k].u == ' ').map(|k| over[k]).collect()) - ls,
                true => rest / spaces,
                false => 0.0,
            };
            if spaces == 0.0 && !joined {
                ls += rest / n;
            }
            let r = part[0].t - l.base;
            out.push(RunView {
                text: part.iter().map(|c| c.u).collect(),
                at: (i, from),
                x: part.iter().map(|c| c.s).fold(f32::MAX, f32::min) - left,
                w: width,
                ls,
                ws,
                family: o.look.family.clone(),
                serif: o.look.serif,
                mono: o.look.mono,
                bold: o.look.bold,
                italic: o.look.italic,
                size: o.eff(),
                color: o.color,
                rise: if r.abs() > 0.02 * l.size { r / o.eff() } else { 0.0 },
                wide: o.wide(),
                under: first.5,
                strike: first.6,
                font: names.get(&(first.0, first.2)).cloned(),
            });
            from = to;
        }
        out
    }

    /// The letters of a font of the document that this engine can write, as a font for the window.
    fn web_font(&self, o: &Obj, wide: f32) -> Option<Vec<u8>> {
        let f = o.font as usize;
        let mut seen: HashMap<char, Ink> = HashMap::new();
        for c in self.objs.iter().filter(|x| x.font == o.font && (x.wide() - 1.0).abs() < 0.01).flat_map(|x| &x.chars) {
            let e = seen.entry(c.u).or_insert(c.ink);
            *e = e.or(c.ink);
        }
        let mut chars: Vec<(char, f32)> = self.known.iter().filter(|(k, _)| k.0 == f).map(|(k, w)| (k.1, *w)).collect();
        if !chars.iter().any(|c| c.0 == ' ') {
            chars.push((' ', self.blank.get(&f).copied().unwrap_or(0.25)));
        }
        chars.sort_by_key(|c| c.0);
        let list: Vec<(char, Outline)> = chars
            .into_iter()
            .filter_map(|(c, adv)| {
                let segs = if c == ' ' { vec![] } else { outline(self.p, o.font, c)? };
                let g = Outline { adv, segs };
                let fits = c == ' '
                    || g.bounds().is_some_and(|b| match seen.get(&c).copied().flatten() {
                        // Not the letter that the page shows, if its box is another one.
                        Some(was) if was[2] - was[0] > 0.001 => (b[0] - was[0]).abs() < 0.08 && (b[2] - was[2]).abs() < 0.08 && (b[3] - was[3]).abs() < 0.12,
                        _ => true,
                    });
                fits.then_some((c, g))
            })
            .collect();
        (list.len() > 1).then(|| webfont::build("Page", &list, wide))
    }

    /// A line under or through text, as an object of the page.
    pub(super) fn rule(&self, r: &(f32, f32, f32, Rule, f32)) -> FPDF_PAGEOBJECT {
        let (from, to, base, rule, size) = *r;
        let (mid, half) = (base + rule.off * size, rule.thick * size / 2.0);
        let at = |s: f32, t: f32| {
            let m = [1.0, 0.0, 0.0, 1.0, s * self.dir.0 - t * self.dir.1, s * self.dir.1 + t * self.dir.0];
            let m = self.after.map_or(m, |x| mul(m, x));
            (m[4], m[5])
        };
        let c = [at(from, mid - half), at(to, mid - half), at(to, mid + half), at(from, mid + half)];
        unsafe {
            let o = self.p.FPDFPageObj_CreateNewPath(c[0].0, c[0].1);
            for c in &c[1..] {
                self.p.FPDFPath_LineTo(o, c.0, c.1);
            }
            self.p.FPDFPath_Close(o);
            self.p.FPDFPath_SetDrawMode(o, FPDF_FILLMODE_WINDING as i32, 0);
            let [r, g, b, a] = rule.color;
            self.p.FPDFPageObj_SetFillColor(o, r, g, b, a);
            o
        }
    }
}

/// The shape of a letter as PDFium draws it, for font size 1.
fn outline(p: P, font: FPDF_FONT, c: char) -> Option<Vec<Seg>> {
    let mut out = vec![];
    unsafe {
        let g = p.FPDFFont_GetGlyphPath(font, c as u32, 1.0);
        if g.is_null() {
            return None;
        }
        let mut handles: Vec<(f32, f32)> = vec![];
        for i in 0..p.FPDFGlyphPath_CountGlyphSegments(g) {
            let s = p.FPDFGlyphPath_GetGlyphPathSegment(g, i);
            let (mut x, mut y) = (0.0, 0.0);
            p.FPDFPathSegment_GetPoint(s, &mut x, &mut y);
            match p.FPDFPathSegment_GetType(s) as u32 {
                FPDF_SEGMENT_MOVETO => out.push(Seg::Move(x, y)),
                FPDF_SEGMENT_LINETO => out.push(Seg::Line(x, y)),
                FPDF_SEGMENT_BEZIERTO => {
                    handles.push((x, y));
                    if let [a, b, e] = handles[..] {
                        out.push(Seg::Cubic(a.0, a.1, b.0, b.1, e.0, e.1));
                        handles.clear();
                    }
                }
                _ => {}
            }
        }
    }
    (!out.is_empty()).then_some(out)
}

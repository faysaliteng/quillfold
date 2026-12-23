//! Puts whole paragraphs into other words, such as another language, at the place and in the look that they have.
use super::*;
use crate::Engine;
use anyhow::anyhow;

/// A paragraph as it is read: without the line ends that are there only because the line was full.
#[derive(Serialize, Debug, Clone)]
pub struct Wording {
    pub id: usize,
    pub text: String,
    pub editable: bool,
}
/// Other words for the paragraph `id`, which has to be `old` still.
#[derive(Deserialize, Debug, Clone)]
pub struct NewWording {
    pub id: usize,
    pub old: String,
    pub new: String,
}
/// A paragraph that stayed as it was, and why.
#[derive(Serialize, Debug, Clone)]
pub struct Left {
    pub text: String,
    pub why: String,
}

/// How much smaller the letters may get so that longer words have room.
const SMALLER: [f32; 9] = [1.0, 0.95, 0.9, 0.85, 0.8, 0.75, 0.7, 0.65, 0.6];
/// Nobody can read text below this size.
const TINY: f32 = 5.0;

impl Doc {
    /// A second document with the same content and the same protection, called `name`. This one stays as it is.
    pub fn twin(&mut self, name: &str) -> Result<Doc> {
        let mut new = Engine { p: self.p, fonts: self.fonts.clone() }.open_bytes(self.bytes()?.to_vec(), None)?.as_new(name, true);
        (new.lock, new.rights, new.scrub, new.author) = (self.lock.clone(), self.rights, self.scrub, self.author.clone());
        // It is not the file that somebody signed, so nothing of that one has to stay in front.
        new.rewrite = true;
        Ok(new)
    }
    /// Says in which language the document is, such as "de". Programs that read it aloud go by that.
    pub fn set_language(&mut self, code: &str) -> Result<()> {
        self.change("Language", crate::lock::MODIFY, |d| d.surgery(|f| Ok(f.catalog_mut()?.set("Lang", lopdf::text_string(code)))))
    }

    /// The paragraphs of a page that hold words.
    pub fn wordings(&mut self, page: usize) -> Result<Vec<Wording>> {
        let t = self.page_text(page)?;
        let all = t.blocks.iter().enumerate().map(|(id, b)| Wording { id, text: b.flowing(), editable: b.editable(&t.objs) });
        Ok(all.filter(|p| p.text.chars().any(char::is_alphabetic)).collect())
    }

    /// Whether the author lets the text be changed.
    pub fn may_change_text(&self) -> bool {
        self.rights & crate::lock::MODIFY != 0
    }

    /// Puts new words in the place of paragraphs that `wordings` has told, as one step. Letters get smaller where
    /// the new words need more room than there is. What cannot be done stays as it is, and is returned.
    pub fn put_wordings(&mut self, page: usize, new: &[NewWording]) -> Result<Vec<Left>> {
        let t = self.page_text(page)?;
        // The numbers of paragraphs change when one of them is written anew. Their places do not.
        let (mut todo, mut left) = (vec![], vec![]);
        for n in new {
            let new = clean(&n.new);
            match t.blocks.get(n.id).filter(|b| b.flowing() == n.old) {
                None => left.push(Left { text: n.old.clone(), why: "This text has changed in the meantime.".into() }),
                Some(b) if !new.is_empty() && new != n.old => todo.push(Put { place: (b.lines[0].left, b.lines[0].base), old: n.old.clone(), new }),
                _ => {}
            }
        }
        if todo.is_empty() {
            return Ok(left);
        }
        let (n, before) = (todo.len(), left.len());
        let done = self.change("Translate", crate::lock::MODIFY, |d| {
            d.put_all(page, todo, &mut left)?;
            d.start = None;
            // Without any new words there is nothing to undo either.
            if left.len() - before == n { bail!("nothing") } else { Ok(()) }
        });
        match done {
            Err(e) if left.len() - before < n => Err(e),
            _ => Ok(left),
        }
    }

    /// Writes all of these at once, because each writing takes the whole file apart. What spoils the others is found by halves.
    fn put_all(&mut self, page: usize, mut todo: Vec<Put>, left: &mut Vec<Left>) -> Result<()> {
        if todo.is_empty() {
            return Ok(());
        }
        let start = self.bytes()?;
        self.start = Some(start.clone());
        let done = self.careful(page, &|d: &mut Doc| d.put_together(page, &todo));
        match done {
            // One by one, there may be room, or a font, for what did not fit at first.
            Ok(undone) => {
                for i in undone {
                    self.put_all(page, vec![todo[i].clone()], left)?;
                }
            }
            Err(e) => {
                self.reload(start)?;
                if todo.len() == 1 {
                    left.push(Left { text: todo.remove(0).old, why: e.to_string() });
                } else {
                    let rest = todo.split_off(todo.len() / 2);
                    self.put_all(page, todo, left)?;
                    self.put_all(page, rest, left)?;
                }
            }
        }
        Ok(())
    }

    /// Writes those that fit, and returns the places in the list of the others.
    fn put_together(&mut self, page: usize, all: &[Put]) -> Result<(Vec<usize>, Rect)> {
        let before = self.render(page, 1.0, None)?;
        let geo = self.geo(page)?;
        let t = self.page_text(page)?;
        let views: Vec<BlockView> = t.blocks.iter().enumerate().map(|(k, b)| b.view(k, &t.objs, &geo)).collect();
        let mut room = Room { blocks: views.iter().map(|v| v.rect).collect(), lines: views.iter().map(|v| v.lines.iter().map(|l| l.rect).collect()).collect(), things: self.objects(page)?.iter().map(|o| o.rect).collect() };
        let (mut undone, mut gone, mut made, mut areas) = (vec![], vec![], vec![], vec![]);
        let mut want = t.count();
        for (i, p) in all.iter().enumerate() {
            let far = |b: &Block| (b.lines[0].left - p.place.0).hypot(b.lines[0].base - p.place.1);
            let same = |(_, b): &(usize, &Block)| far(b) < 0.5 && b.flowing() == p.old;
            let fits = match t.blocks.iter().enumerate().filter(same).min_by(|a, b| far(a.1).total_cmp(&far(b.1))) {
                Some((id, _)) => self.fit(&geo, &t, id, &p.new, &mut room).map(|f| (id, f)),
                None => Err(anyhow!("This text could not be found again.")),
            };
            match fits {
                Ok((id, (new, area))) => {
                    let b = &t.blocks[id];
                    gone.extend(b.lines.iter().flat_map(|l| &l.objs).map(|&o| t.objs[o].h));
                    made.extend(new);
                    areas.push(area);
                    b.text().chars().for_each(|c| *want.entry(c).or_default() -= 1);
                    p.new.chars().for_each(|c| *want.entry(c).or_default() += 1);
                }
                Err(e) if all.len() == 1 => return Err(e),
                Err(_) => undone.push(i),
            }
        }
        let Some(area) = areas.iter().copied().reduce(Rect::union) else { return Ok((undone, Rect::default())) };
        self.exchange(page, &t, &gone, made)?;
        self.expect(page, want)?;
        self.raw.drop_pages();
        let bad = crate::damage(&before, &self.render(page, 1.0, None)?, &areas);
        if bad > 40 {
            bail!("This page is built in a way that would be damaged by this edit ({bad} points changed elsewhere), so nothing was changed.");
        }
        Ok((undone, area))
    }

    /// Sets new words into the room of a paragraph. Returns them as objects, and the area that will look different.
    fn fit(&self, geo: &Geo, t: &PageText, id: usize, text: &str, room: &mut Room) -> Result<(Vec<FPDF_PAGEOBJECT>, Rect)> {
        let b = &t.blocks[id];
        if !b.editable(&t.objs) {
            bail!("This text is drawn in a way that cannot be edited.");
        }
        let size = b.lines[0].size;
        let slack = 0.12 * size;
        let was = b.span();
        // Everything that new words must not run into: other text, pictures and lines.
        let not_me = |k: &usize| *k != id;
        let beside: Vec<Span> = (0..t.blocks.len()).filter(not_me).map(|k| Span::of(geo, b.dir, room.blocks[k])).collect();
        let mut others: Vec<Span> = (0..t.blocks.len()).filter(not_me).flat_map(|k| &room.lines[k]).chain(&room.things).map(|r| Span::of(geo, b.dir, *r)).collect();
        others.retain(|o| !o.meets(&was, slack));

        let level: Vec<&Span> = others.iter().filter(|o| o.t1 > was.t0 + slack && o.t0 < was.t1 - slack).collect();
        let end = level.iter().filter(|o| o.s0 >= was.s1 - slack).map(|o| o.s0 - 0.4 * size).fold(geo_right(geo, b), f32::min).max(was.s1);
        let begin = level.iter().filter(|o| o.s1 <= was.s0 + slack).map(|o| o.s1 + 0.4 * size).fold(geo_left(geo, b), f32::max).min(was.s0);
        let low = geo_low(geo, b).min(was.t0);
        let rtl = crate::order::most(text.chars()) == Some(true);
        let main = b.lines.iter().flat_map(|l| &l.objs).copied().max_by_key(|&o| t.objs[o].chars.len()).unwrap();
        // A heading or a name on a line of its own keeps its look, if the new words have the same lines.
        let mut looks = b.looks(&t.objs);
        if looks.len() != text.split('\n').count() {
            looks = vec![main; text.split('\n').count()];
        }
        // A bullet or a number at the start stays the one that it is, and with it the way the lines are set in.
        let same = |(k, c): &(usize, char)| !rtl && !c.is_alphabetic() && b.lines[0].chars.get(*k).is_some_and(|o| o.u == *c);
        let kept = text.chars().enumerate().take_while(same).count();
        let b = &b.turned(rtl, &beside, (begin, end));

        for part in SMALLER {
            if part < 1.0 && t.objs[main].eff() * part < TINY {
                break;
            }
            let mut line = 0;
            let new: Vec<NewCh> = text
                .chars()
                .enumerate()
                .map(|(k, u)| {
                    let old = (k < kept).then_some((0, k));
                    let main = looks[line];
                    line += (u == '\n') as usize;
                    let o = old.map_or(main, |(i, k)| b.lines[i].chars[k].obj);
                    let mut style = Style::of(o, &t.objs[o]);
                    style.size *= part;
                    NewCh { u, old, style }
                })
                .collect();
            let mut w = Setter::new(self, t.objs.clone(), b.dir);
            for (i, l) in b.lines.iter().enumerate() {
                w.gaps(i, l);
            }
            w.learn(self, &new)?;
            let new = w.resolve(self, new)?;
            let mut keep = vec![false; b.lines.len()];
            let mut now = b.reflow(&mut w, &new, &mut keep, part < 1.0, (begin, end))?;
            let seen = now.view(geo, b.dir);
            // As the boxes of other lines are measured.
            now.t0 += 0.1 * size;
            now.t1 -= 0.15 * size * part;
            if now.s1 > end + slack || now.s0 < begin - slack || now.t0 < low - slack || others.iter().any(|o| o.meets(&now, slack)) {
                continue;
            }
            room.lines[id] = vec![now.view(geo, b.dir)];
            return Ok((w.finish()?, was.view(geo, b.dir).union(seen).grow(size * 0.6)));
        }
        bail!("There is not enough room for the new words.")
    }
}

/// New words for the paragraph that begins at a place.
#[derive(Clone)]
struct Put {
    place: (f32, f32),
    old: String,
    new: String,
}
/// What stands on a page: paragraphs, their lines, and everything else.
struct Room {
    blocks: Vec<Rect>,
    lines: Vec<Vec<Rect>>,
    things: Vec<Rect>,
}

/// Text from outside, as it can be written on a page.
fn clean(text: &str) -> String {
    let t = text.replace("\r\n", "\n").replace(['\r', '\u{2028}', '\u{2029}'], "\n").replace(['\u{a0}', '\u{202f}', '\t'], " ");
    let t: String = t.chars().filter(|c| *c == '\n' || !c.is_control()).collect();
    t.trim().to_owned()
}

impl Block {
    /// For each line, whether the one after it goes on with the same sentence.
    fn soft_ends(&self) -> Vec<bool> {
        let right = if self.align() == Align::Both { self.flush_right() } else { self.right() };
        (0..self.lines.len()).map(|i| self.soft(i, right)).collect()
    }
    fn flowing(&self) -> String {
        let soft = self.soft_ends();
        let mut out = String::new();
        for (i, l) in self.lines.iter().enumerate() {
            let t = l.text();
            let t = t.trim();
            if i > 0 && soft[i - 1] {
                // A word that was divided at the end of a line. In "one-\nto-one" the hyphen belongs there.
                let word = t.split(' ').next().unwrap_or_default();
                if out.ends_with(['-', '\u{2010}']) && out.chars().rev().nth(1).is_some_and(char::is_lowercase) && t.starts_with(char::is_lowercase) {
                    if !word.contains('-') {
                        out.pop();
                    }
                } else if !out.is_empty() && !t.is_empty() {
                    out.push(' ');
                }
            } else if i > 0 {
                out.push('\n');
            }
            out += t;
        }
        out.trim().to_owned()
    }
    /// The look that most letters have, for each part that ends with a line end of its own.
    fn looks(&self, objs: &[Obj]) -> Vec<usize> {
        let mut parts: Vec<Vec<usize>> = vec![vec![]];
        for (l, soft) in self.lines.iter().zip(self.soft_ends()) {
            parts.last_mut().unwrap().extend(&l.objs);
            if !soft {
                parts.push(vec![]);
            }
        }
        parts.iter().filter_map(|p| p.iter().copied().max_by_key(|&o| objs[o].chars.len())).collect()
    }
    fn span(&self) -> Span {
        let (a, z) = (&self.lines[0], &self.lines[self.lines.len() - 1]);
        Span { s0: self.left(), s1: self.right(), t0: z.base - 0.25 * z.size, t1: a.base + 0.85 * a.size }
    }
    /// The same place for text that may run the other way: what began at the left edge of its column begins at the right one.
    fn turned(&self, rtl: bool, others: &[Span], room: (f32, f32)) -> Block {
        let mut b = self.clone();
        if b.lines[0].rtl == rtl {
            return b;
        }
        let near = 0.6 * b.lines[0].size;
        let (mut left, mut right) = (b.left(), b.right());
        if b.lines.len() == 1 {
            // A single line does not say how wide its column is, but the text above or below may.
            if rtl {
                right = others.iter().filter(|o| (o.s0 - left).abs() < near).map(|o| o.s1).fold(right, f32::max).min(room.1);
            } else {
                left = others.iter().filter(|o| (o.s1 - right).abs() < near).map(|o| o.s0).fold(left, f32::min).max(room.0);
            }
        }
        let centred = b.align() == Align::Center;
        for l in &mut b.lines {
            l.rtl = rtl;
            if !centred && rtl {
                l.right = right;
            } else if !centred {
                l.left = left;
            }
        }
        b
    }
}

/// The lowest place of a page that text may reach.
fn geo_low(g: &Geo, b: &Block) -> f32 {
    let (w, h) = g.size();
    let c = [g.page(0.0, 0.0), g.page(w, h)];
    c.iter().map(|c| c.1 * b.dir.0 - c.0 * b.dir.1).fold(f32::MAX, f32::min) + 9.0
}

impl Span {
    /// A box of the window along a writing direction.
    fn of(g: &Geo, d: (f32, f32), r: Rect) -> Span {
        let mut out = Span { s0: f32::MAX, s1: f32::MIN, t0: f32::MAX, t1: f32::MIN };
        for (x, y) in [(r.x, r.y), (r.x + r.w, r.y), (r.x, r.y + r.h), (r.x + r.w, r.y + r.h)] {
            let p = g.page(x, y);
            let (s, t) = (p.0 * d.0 + p.1 * d.1, p.1 * d.0 - p.0 * d.1);
            out = Span { s0: out.s0.min(s), s1: out.s1.max(s), t0: out.t0.min(t), t1: out.t1.max(t) };
        }
        out
    }
    fn meets(&self, o: &Span, slack: f32) -> bool {
        self.s0 < o.s1 - slack && o.s0 < self.s1 - slack && self.t0 < o.t1 - slack && o.t0 < self.t1 - slack
    }
}

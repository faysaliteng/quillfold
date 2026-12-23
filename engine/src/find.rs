//! Finding and replacing text, also where a match runs over the end of a line.
use super::*;
use regex::{Regex, RegexBuilder};
use std::time::{Duration, Instant};
use unicode_normalization::UnicodeNormalization;

#[derive(Deserialize, Debug, Clone, Default)]
#[serde(default)]
pub struct Query {
    pub text: String,
    /// Capital and small letters are different.
    pub case: bool,
    /// Only whole words.
    pub words: bool,
    /// `*` stands for any letters of a word, `?` for a single one.
    pub wild: bool,
    /// A regular expression.
    pub pattern: bool,
    /// Letters with and without accents are the same.
    pub accents: bool,
}
#[derive(Serialize, Debug, Clone)]
pub struct Found {
    pub page: usize,
    /// The paragraph, and which of its matches this is.
    pub block: usize,
    pub nth: usize,
    /// One for each line that it touches.
    pub rects: Vec<Rect>,
    /// The words around it: before, match, after.
    pub before: String,
    pub hit: String,
    pub after: String,
    pub editable: bool,
}

/// A paragraph as the search sees it: its lines, and whether it can be edited.
#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Passed(Vec<String>, bool);
/// The words of a page, to search them again without the file.
pub type Words = Vec<Passed>;

/// A text without accents, and for each of its bytes the place in the text as it was. The last entry is the end.
fn bare(text: &str) -> (String, Vec<usize>) {
    let (mut s, mut at) = (String::with_capacity(text.len()), Vec::with_capacity(text.len() + 1));
    let mark = |c: char| matches!(c as u32, 0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF);
    for (i, c) in text.char_indices() {
        // These have no parts to take off.
        let whole = match c {
            'ø' => 'o', 'Ø' => 'O', 'đ' => 'd', 'Đ' => 'D', 'ł' => 'l', 'Ł' => 'L', 'ħ' => 'h', 'Ħ' => 'H', 'ı' => 'i', 'ŧ' => 't', 'Ŧ' => 'T',
            c => c,
        };
        for b in std::iter::once(whole).nfd().filter(|b| !mark(*b)) {
            s.push(b);
            at.resize(s.len(), i);
        }
    }
    at.push(text.len());
    (s, at)
}

impl Query {
    fn regex(&self) -> Result<Regex> {
        let text = if self.accents { bare(&self.text).0 } else { self.text.clone() };
        let mut p = String::new();
        if self.pattern {
            p += &text;
        } else {
            let mut blank = false;
            for c in text.chars() {
                // Any blank in the search fits any number of them in the text, and a line end.
                if c.is_whitespace() {
                    p += if blank { "" } else { r"\s+" };
                    blank = true;
                    continue;
                }
                blank = false;
                match c {
                    '*' if self.wild => p += r"[^\s]*?",
                    '?' if self.wild => p += r"[^\s]",
                    '\'' | '‘' | '’' => p += "['‘’]",
                    '"' | '“' | '”' => p += "[\"“”]",
                    _ => p += &regex::escape(&c.to_string()),
                }
            }
        }
        if self.words {
            p = format!(r"\b(?:{p})\b");
        } else if self.wild && !self.pattern && self.text.trim_end().ends_with('*') {
            // Nothing after it asks for more, so it takes the rest of the word.
            p += r"(?:\b|$)";
        }
        match RegexBuilder::new(&p).case_insensitive(!self.case).size_limit(4 << 20).build() {
            Ok(r) => Ok(r),
            Err(_) => bail!("This pattern is not complete. Check its brackets, or switch patterns off."),
        }
    }
    /// The matches in a text, without empty ones.
    fn all(&self, r: &Regex, text: &str) -> Vec<Range<usize>> {
        if self.text.trim().is_empty() {
            return vec![];
        }
        if self.accents {
            let (plain, at) = bare(text);
            // Accents that stand behind their letter belong to it.
            return r.find_iter(&plain).filter(|m| !m.is_empty()).map(|m| at[m.start()]..at[m.end()]).filter(|m| !m.is_empty()).collect();
        }
        r.find_iter(text).map(|m| m.range()).filter(|m| !m.is_empty()).collect()
    }
}

/// What a search needs to know of a paragraph. Reading the text of a page takes long, so this is kept for the next search.
pub(crate) struct Known {
    text: String,
    lines: Vec<KnownLine>,
    dir: (f32, f32),
    editable: bool,
}
struct KnownLine {
    base: f32,
    size: f32,
    mixed: bool,
    /// Where each character begins and ends along the line.
    chars: Vec<(f32, f32)>,
}
/// The paragraphs of the pages that were searched, for one revision of the document.
#[derive(Default)]
pub(crate) struct Searched {
    rev: u64,
    pages: HashMap<usize, Vec<Known>>,
    chars: usize,
}
/// About 50 megabytes, or a book of 2,000 pages.
const MOST_CHARS: usize = 5_000_000;
impl Known {
    fn new(b: &Block, objs: &[Obj]) -> Known {
        let lines = b.lines.iter().map(|l| KnownLine { base: l.base, size: l.size, mixed: l.mixed, chars: l.chars.iter().map(|c| (c.s, c.s + c.adv)).collect() });
        Known { text: flat(b).0, lines: lines.collect(), dir: b.dir, editable: b.editable(objs) }
    }
    /// The boxes around a part of the text, one or more for each line.
    fn rects(&self, m: &Range<usize>, geo: &Geo) -> Vec<Rect> {
        let mut out = vec![];
        let mut chars = self.text.char_indices().map(|c| c.0);
        for (n, l) in self.lines.iter().enumerate() {
            if n > 0 {
                // The end of the line before.
                chars.next();
            }
            let mut on: Vec<_> = l.chars.iter().zip(&mut chars).filter(|(_, i)| m.contains(i)).map(|(c, _)| *c).collect();
            // Words of two scripts that are read one after the other may stand apart.
            on.sort_by(|a, b| a.0.total_cmp(&b.0));
            let mut parts: Vec<(f32, f32)> = vec![];
            for c in on {
                match parts.last_mut() {
                    Some(p) if !l.mixed || c.0 - p.1 < 0.2 * l.size => p.1 = if l.mixed { p.1.max(c.1) } else { c.1 },
                    _ => parts.push(c),
                }
            }
            let (t0, t1) = (l.base - 0.25 * l.size, l.base + 0.85 * l.size);
            let p = |s: f32, t: f32| geo.view(s * self.dir.0 - t * self.dir.1, s * self.dir.1 + t * self.dir.0);
            out.extend(parts.into_iter().map(|(s0, s1)| Rect::from_corners(p(s0, t0), p(s1, t1)).union(Rect::from_corners(p(s1, t0), p(s0, t1)))));
        }
        out
    }
}

/// A query that is ready to look through words that were taken from files before.
pub struct Seeker(Query, Regex);

impl Query {
    pub fn ready(&self) -> Result<Seeker> {
        Ok(Seeker(self.clone(), self.regex()?))
    }
}
impl Seeker {
    /// What `Doc::find` finds on this page, without the places on the page.
    /// Also says whether there is a place: a match of nothing but a line end has none.
    pub fn look(&self, page: usize, words: &Words) -> Vec<(Found, bool)> {
        let mut out = vec![];
        for (block, Passed(lines, editable)) in words.iter().enumerate() {
            let text = lines.join("\n");
            for (nth, m) in self.0.all(&self.1, &text).into_iter().enumerate() {
                let mut from = 0;
                let placed = lines.iter().any(|l| {
                    let own = from..from + l.len();
                    from = own.end + 1;
                    m.start.max(own.start) < m.end.min(own.end)
                });
                out.push((found(page, block, nth, &text, m, *editable), placed));
            }
        }
        out
    }
}
fn found(page: usize, block: usize, nth: usize, text: &str, m: Range<usize>, editable: bool) -> Found {
    Found { page, block, nth, rects: vec![], before: around(&text[..m.start], true), hit: text[m.clone()].replace('\n', " "), after: around(&text[m.end..], false), editable }
}

/// The text of a paragraph with one character for each line end, and the place of every character.
fn flat(b: &Block) -> (String, Vec<(usize, usize, usize)>) {
    let (mut s, mut at) = (String::new(), vec![]);
    for (i, l) in b.lines.iter().enumerate() {
        if i > 0 {
            at.push((s.len(), i - 1, usize::MAX));
            s.push('\n');
        }
        for (k, c) in l.chars.iter().enumerate() {
            at.push((s.len(), i, k));
            s.push(c.u);
        }
    }
    (s, at)
}
/// Some words before or after a place.
fn around(s: &str, back: bool) -> String {
    let s = s.replace('\n', " ");
    let n = s.chars().count();
    if n <= 32 {
        return s;
    }
    if back {
        let t: String = s.chars().skip(n - 32).collect();
        format!("…{}", t.split_once(' ').map_or(t.as_str(), |x| x.1))
    } else {
        s.chars().take(48).collect()
    }
}

impl Doc {
    /// Looks for text on some pages.
    pub fn find(&mut self, pages: Range<usize>, q: &Query) -> Result<Vec<Found>> {
        self.find_within(pages, q, None).map(|r| r.0)
    }
    /// Like `find`, but stops after `most`, so that pages can be drawn in between. Also says which page comes next.
    pub fn find_within(&mut self, pages: Range<usize>, q: &Query, most: Option<Duration>) -> Result<(Vec<Found>, usize)> {
        let r = q.regex()?;
        let began = Instant::now();
        let mut out = vec![];
        let end = pages.end.min(self.page_count());
        for page in pages.start..end {
            if page > pages.start && most.is_some_and(|m| began.elapsed() > m) {
                return Ok((out, page));
            }
            if self.searched.rev != self.rev || self.changing {
                self.searched = Searched { rev: self.rev, ..Searched::default() };
            }
            if !self.searched.pages.contains_key(&page) {
                let t = self.page_text(page)?;
                let known: Vec<Known> = t.blocks.iter().map(|b| Known::new(b, &t.objs)).collect();
                self.searched.chars += known.iter().map(|k| k.text.len()).sum::<usize>();
                if self.searched.chars > MOST_CHARS {
                    self.searched = Searched { rev: self.rev, ..Searched::default() };
                }
                self.searched.pages.insert(page, known);
            }
            let hits: Vec<Vec<Range<usize>>> = self.searched.pages[&page].iter().map(|b| q.all(&r, &b.text)).collect();
            if hits.iter().all(|h| h.is_empty()) {
                continue;
            }
            let geo = self.geo(page)?;
            for (block, (b, hits)) in self.searched.pages[&page].iter().zip(hits).enumerate() {
                for (nth, m) in hits.into_iter().enumerate() {
                    out.push(Found { rects: b.rects(&m, &geo), ..found(page, block, nth, &b.text, m, b.editable) });
                }
            }
        }
        Ok((out, end.max(pages.start)))
    }

    /// The words of a page, as `find` sees them.
    pub fn page_words(&mut self, page: usize) -> Result<Words> {
        let t = self.page_text(page)?;
        Ok(t.blocks.iter().map(|b| Passed(b.lines.iter().map(|l| l.chars.iter().map(|c| c.u).collect()).collect(), b.editable(&t.objs))).collect())
    }

    /// Replaces matches: all of them, or only one, given as page, paragraph and number. Returns how many.
    /// With a pattern, `$1` stands for what the first pair of brackets found.
    pub fn replace(&mut self, q: &Query, with: &str, only: Option<(usize, usize, usize)>) -> Result<usize> {
        if q.accents && q.pattern && with.contains('$') {
            bail!("With “Ignore accents”, $1 cannot stand for a part of what was found. Switch one of the two off.");
        }
        let r = q.regex()?;
        let pages: Vec<usize> = only.map_or((0..self.page_count()).collect(), |o| vec![o.0]);
        let mut todo = vec![];
        for page in pages {
            for (id, b) in self.page_text(page)?.blocks.iter().enumerate().rev() {
                if only.is_none_or(|o| o.1 == id) && !q.all(&r, &flat(b).0).is_empty() {
                    todo.push((page, id, (b.lines[0].left, b.lines[0].base)));
                }
            }
        }
        if todo.is_empty() {
            return Ok(0);
        }
        self.change(if only.is_some() { "Replace" } else { "Replace all" }, crate::lock::MODIFY, |d| {
            let mut n = 0;
            // Changed text is drawn last, which can give other numbers to the paragraphs that follow. Their places stay.
            for (page, id, place) in todo {
                let t = d.page_text(page)?;
                let far = |b: &Block| (b.lines[0].left - place.0).hypot(b.lines[0].base - place.1);
                let same = |(k, b): &(usize, &Block)| far(b) < 0.5 && (only.is_none() || *k == id) && !q.all(&r, &flat(b).0).is_empty();
                let Some((id, _)) = t.blocks.iter().enumerate().filter(same).min_by(|a, b| far(a.1).total_cmp(&far(b.1))) else { continue };
                let Some(b) = t.blocks.get(id) else { continue };
                if !b.editable(&t.objs) {
                    if only.is_some() {
                        bail!("This text cannot be edited.");
                    }
                    continue;
                }
                let (text, at) = flat(b);
                let hits: Vec<(Range<usize>, String)> = q
                    .all(&r, &text)
                    .into_iter()
                    .enumerate()
                    .filter(|(k, _)| only.is_none_or(|o| o.2 == *k))
                    .map(|(_, m)| {
                        let mut new = String::new();
                        match (q.pattern && !q.accents, r.captures_at(&text, m.start)) {
                            (true, Some(c)) => c.expand(with, &mut new),
                            _ => new += with,
                        }
                        (m, new)
                    })
                    .collect();
                if hits.is_empty() {
                    continue;
                }
                n += hits.len();
                d.start = None;
                d.careful(page, &|d: &mut Doc| {
                    let t = d.page_text(page)?;
                    let area = match d.by_line(page, &t, id, &at, &text, &hits)? {
                        // Lines that were laid out by the window keep their places.
                        Some(l) => d.write_lines(page, &[id], &l, &[])?,
                        None => {
                            let mut new = text.clone();
                            hits.iter().rev().for_each(|(m, w)| new.replace_range(m.clone(), w));
                            d.rewrite(page, t, id, &new, &Restyle::default())?
                        }
                    };
                    Ok(((), area))
                })?;
            }
            Ok(n)
        })
    }

    /// The lines of a paragraph after a replacement, if it has notes or lines under its words that must not get lost.
    fn by_line(&mut self, page: usize, t: &PageText, id: usize, at: &[(usize, usize, usize)], text: &str, hits: &[(Range<usize>, String)]) -> Result<Option<Lines>> {
        let b = &t.blocks[id];
        if b.lines.iter().all(|l| l.note.is_none()) && !self.has_rules(page, t, b)? {
            return Ok(None);
        }
        let s = self.sheet(page, &[id], &[])?;
        let mut lines: Vec<NewLine> = s
            .lines
            .iter()
            .map(|l| {
                let mark = l.mark.iter().map(|m| Piece { text: m.text.clone(), like: Some(m.at), ..Piece::default() }).collect();
                let end = l.rtl.then_some(l.x + l.w).filter(|_| s.align != "left" && s.align != "center");
                NewLine { x: l.x, y: l.y, end, rtl: Some(l.rtl), note: l.note.clone(), mark, mark_x: l.mark.first().map_or(0.0, |m| m.x), ..NewLine::default() }
            })
            .collect();
        for &(i, line, k) in at {
            if let Some((m, new)) = hits.iter().find(|h| h.0.contains(&i)) {
                if m.start == i && k != usize::MAX {
                    lines[line].pieces.push(Piece { text: new.clone(), like: Some((line, k)), ..Piece::default() });
                }
            } else if k != usize::MAX {
                let c = text[i..].chars().next().unwrap();
                match lines[line].pieces.last_mut() {
                    Some(p) if p.at.is_some_and(|a| a.1 + p.text.chars().count() == k) => p.text.push(c),
                    _ => lines[line].pieces.push(Piece { text: c.into(), at: Some((line, k)), ..Piece::default() }),
                }
            }
        }
        Ok(Some(Lines { lines, ..Lines::default() }))
    }
}

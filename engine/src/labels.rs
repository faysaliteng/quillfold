//! The own numbers of pages, such as i, ii, 1, 2 or A-1. The file keeps them by position, so every change to the
//! order of the pages has to write them anew. A page keeps its number then, as that is what is printed on it.
use crate::{file::*, lock, Doc};
use anyhow::{bail, Result};
use lopdf::{dictionary, text_string, Document, Object, ObjectId};
use std::collections::HashMap;

/// Where new pages carry their number until they are in the list of pages.
const CARRIED: &str = "QuillfoldLabel";

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Numerals {
    Digits,
    RomanSmall,
    RomanLarge,
    LettersSmall,
    LettersLarge,
    /// Only the words in front.
    Nothing,
}
impl Numerals {
    const ALL: [(&'static str, Numerals); 5] =
        [("D", Numerals::Digits), ("r", Numerals::RomanSmall), ("R", Numerals::RomanLarge), ("a", Numerals::LettersSmall), ("A", Numerals::LettersLarge)];
}

/// What one page is called.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Label {
    style: Numerals,
    /// As it stands in the file.
    prefix: Vec<u8>,
    number: i64,
}
impl Label {
    fn plain(i: usize) -> Label {
        Label { style: Numerals::Digits, prefix: vec![], number: i as i64 + 1 }
    }
    pub(crate) fn none() -> Label {
        Label { style: Numerals::Nothing, prefix: vec![], number: 1 }
    }
    fn after(&self, before: &Label) -> bool {
        self.style == before.style && self.prefix == before.prefix && (self.style == Numerals::Nothing || self.number == before.number + 1)
    }
    fn object(&self) -> Object {
        let mut x = dictionary! {};
        if let Some((s, _)) = Numerals::ALL.iter().find(|s| s.1 == self.style) {
            x.set("S", Object::Name(s.as_bytes().to_vec()));
            if self.number != 1 {
                x.set("St", self.number);
            }
        }
        if !self.prefix.is_empty() {
            x.set("P", Object::string_literal(self.prefix.clone()));
        }
        x.into()
    }
    fn read(f: &Document, o: &Object) -> Label {
        let Ok((_, Object::Dictionary(x))) = f.dereference(o) else { return Label::none() };
        let s = name(f, x, "S");
        Label {
            style: Numerals::ALL.iter().find(|n| n.0 == s).map_or(Numerals::Nothing, |n| n.1),
            prefix: get(f, x, "P").and_then(|p| p.as_str().ok()).unwrap_or_default().to_vec(),
            number: get(f, x, "St").and_then(|n| n.as_i64().ok()).filter(|n| (1..=1_000_000_000).contains(n)).unwrap_or(1),
        }
    }
}

/// The numbers of all `n` pages, or nothing if they say no more than the position does.
pub(crate) fn read(f: &Document, n: usize) -> Option<Vec<Label>> {
    let root = f.catalog().ok()?.get(b"PageLabels").ok()?;
    let mut found: Vec<(usize, Label)> = vec![];
    let (mut left, mut seen) = (vec![root.clone()], 0);
    while let Some(o) = left.pop() {
        seen += 1;
        let Ok((_, Object::Dictionary(x))) = f.dereference(&o) else { continue };
        // A damaged file can go in circles.
        if seen > 10_000 {
            break;
        }
        left.extend(list(f, x, "Kids"));
        for two in list(f, x, "Nums").chunks_exact(2) {
            let at = f.dereference(&two[0]).ok().and_then(|x| x.1.as_i64().ok());
            if let Some(at) = at.and_then(|a| usize::try_from(a).ok()).filter(|a| *a < n) {
                found.push((at, Label::read(f, &two[1])));
            }
        }
    }
    if found.is_empty() {
        return None;
    }
    found.sort_by_key(|x| x.0);
    let mut out: Vec<Label> = (0..n).map(Label::plain).collect();
    for (k, (at, l)) in found.iter().enumerate() {
        let end = found.get(k + 1).map_or(n, |x| x.0);
        for (i, o) in out[*at..end].iter_mut().enumerate() {
            *o = Label { number: l.number + i as i64, ..l.clone() };
        }
    }
    (!as_placed(&out)).then_some(out)
}
/// Whether every page is just called by its place, which stays so whatever happens to the pages.
fn as_placed(labels: &[Label]) -> bool {
    labels.iter().enumerate().all(|(i, l)| *l == Label::plain(i))
}
/// Writes the numbers of all pages. If they say no more than the position does, the file needs none.
pub(crate) fn write(f: &mut Document, labels: &[Label]) -> Result<()> {
    let c = f.catalog_mut()?;
    c.remove(b"PageLabels");
    if as_placed(labels) || labels.iter().all(|l| *l == Label::none()) {
        return Ok(());
    }
    let mut nums: Vec<Object> = vec![];
    for (i, l) in labels.iter().enumerate() {
        if i == 0 || !l.after(&labels[i - 1]) {
            nums.extend([Object::Integer(i as i64), l.object()]);
        }
    }
    c.set("PageLabels", dictionary! { "Nums" => nums });
    Ok(())
}

/// Lets the pages of another document bring their numbers along. Nothing to do if neither has any.
pub(crate) fn carry(f: &Document, n: usize, o: &mut Document, theirs: &[ObjectId]) {
    let own = read(o, theirs.len());
    if own.is_none() && read(f, n).is_none() {
        return;
    }
    for (i, &p) in theirs.iter().enumerate() {
        let l = own.as_ref().map_or_else(|| Label::plain(i), |v| v[i].clone());
        if let Ok(x) = o.get_dictionary_mut(p) {
            x.set(CARRIED, l.object());
        }
    }
}
/// Lets copies of this page be called like it.
pub(crate) fn lend(f: &mut Document, pages: &[ObjectId], page: usize) {
    if let Some(l) = read(f, pages.len()) {
        if let Ok(x) = f.get_dictionary_mut(pages[page]) {
            x.set(CARRIED, l[page].object());
        }
    }
}
/// Writes the numbers for another list of pages. `before` is the list as it was.
pub(crate) fn follow(f: &mut Document, before: &[ObjectId], now: &[ObjectId]) -> Result<()> {
    if before == now {
        return Ok(());
    }
    let mut new = HashMap::new();
    for &p in now {
        if let Some(l) = f.get_dictionary_mut(p)?.remove(CARRIED.as_bytes()) {
            new.insert(p, Label::read(f, &l));
        }
    }
    let had = read(f, before.len());
    if had.is_none() && new.is_empty() {
        return Ok(());
    }
    let old: HashMap<ObjectId, Label> = before.iter().copied().zip(had.unwrap_or_else(|| (0..before.len()).map(Label::plain).collect())).collect();
    let all: Vec<Label> = now.iter().map(|p| old.get(p).or_else(|| new.get(p)).cloned().unwrap_or_else(Label::none)).collect();
    write(f, &all)
}

impl Doc {
    /// What the pages are called, as text. Empty if they have no numbers of their own.
    pub fn labels(&self) -> Vec<String> {
        let one = |i: usize| -> Option<String> {
            unsafe {
                let size = self.p.FPDF_GetPageLabel(self.raw.doc, i as _, std::ptr::null_mut(), 0) as usize;
                if size < 2 {
                    return None;
                }
                let mut b = vec![0u16; size.div_ceil(2)];
                self.p.FPDF_GetPageLabel(self.raw.doc, i as _, b.as_mut_ptr() as _, size as _);
                b.pop();
                Some(String::from_utf16_lossy(&b))
            }
        };
        if one(0).is_none() {
            return vec![];
        }
        let all: Vec<String> = (0..self.page_count()).map(|i| one(i).unwrap_or_default()).collect();
        if all.iter().enumerate().all(|(i, l)| *l == (i + 1).to_string()) { vec![] } else { all }
    }
    /// The numbers of all pages, to be put back after a change that does not know them.
    pub(crate) fn labels_kept(&self) -> Result<Option<Vec<Label>>> {
        if self.labels().is_empty() { Ok(None) } else { Ok(read(&self.parsed()?, self.page_count())) }
    }
    pub(crate) fn put_labels(&mut self, labels: Option<Vec<Label>>) -> Result<()> {
        match labels {
            Some(l) => self.surgery(|f| write(f, &l)),
            None => Ok(()),
        }
    }
    /// Counts these pages up from `start`. The others keep what they are called.
    pub fn number_pages(&mut self, pages: &[usize], style: Numerals, prefix: &str, start: i64) -> Result<()> {
        self.check(pages)?;
        if !(1..=1_000_000).contains(&start) {
            bail!("The first number has to be between 1 and 1000000.");
        }
        if style == Numerals::Nothing && prefix.is_empty() {
            bail!("Type what stands in front, or choose a kind of number.");
        }
        let front = if prefix.is_empty() { vec![] } else { text_string(prefix).as_str()?.to_vec() };
        let mut pages = pages.to_vec();
        pages.sort();
        pages.dedup();
        let n = self.page_count();
        let mut all = self.labels_kept()?.unwrap_or_else(|| (0..n).map(Label::plain).collect());
        for (k, &p) in pages.iter().enumerate() {
            all[p] = Label { style, prefix: front.clone(), number: if style == Numerals::Nothing { 1 } else { start + k as i64 } };
        }
        self.change("Number pages", lock::ASSEMBLE, |d| d.put_labels(Some(all)))
    }
}

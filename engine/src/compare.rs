//! What is different between two documents: their paragraphs, and how their pages look.
use crate::{Doc, Rect};
use anyhow::{bail, Result};
use serde::{Deserialize, Serialize};
use similar::{capture_diff_slices_deadline, Algorithm, ChangeTag, DiffOp, TextDiff};
use std::collections::HashMap;
use std::time::{Duration, Instant};

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Paragraph {
    pub page: usize,
    pub rect: Rect,
    pub text: String,
}

#[derive(Serialize, Deserialize, Debug, Clone, Copy, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Added,
    Removed,
    Changed,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Difference {
    pub kind: Kind,
    pub old: Option<Paragraph>,
    pub new: Option<Paragraph>,
    /// The words of a changed paragraph: -1 only in the old one, 1 only in the new one, 0 in both.
    pub words: Vec<(i8, String)>,
}

#[derive(Serialize, Deserialize, Debug, Clone)]
pub struct Comparison {
    pub differences: Vec<Difference>,
    /// Which pages belong together. One side is missing where a page was added or removed.
    pub pages: Vec<(Option<usize>, Option<usize>)>,
}

impl Doc {
    pub fn paragraphs(&mut self, page: usize) -> Result<Vec<Paragraph>> {
        let one = |t: String| t.split_whitespace().collect::<Vec<_>>().join(" ");
        let all = self.blocks(page)?.into_iter().map(|b| Paragraph { page, rect: b.rect, text: one(b.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join(" ")) });
        Ok(all.filter(|p| !p.text.is_empty()).collect())
    }
}

/// How much two texts have in common, from 0 to 1.
fn alike(a: &str, b: &str) -> f32 {
    let (x, y) = (a.split(' ').count(), b.split(' ').count());
    if x.max(y) > 4 * x.min(y) + 4 {
        return 0.0;
    }
    if x.min(y) < 3 { TextDiff::from_chars(a, b).ratio() } else { TextDiff::from_words(a, b).ratio() }
}

/// Compares the paragraphs of two documents, which have `sizes.0` and `sizes.1` pages.
pub fn compare_paragraphs(a: &[Paragraph], b: &[Paragraph], sizes: (usize, usize)) -> Comparison {
    let (x, y): (Vec<&str>, Vec<&str>) = (a.iter().map(|p| p.text.as_str()).collect(), b.iter().map(|p| p.text.as_str()).collect());
    let ops = capture_diff_slices_deadline(Algorithm::Myers, &x, &y, Some(Instant::now() + Duration::from_secs(20)));
    let mut out = vec![];
    // How many letters each pair of pages shares.
    let mut shared: HashMap<(usize, usize), f64> = HashMap::new();
    let mut share = |p: &Paragraph, q: &Paragraph, k: f32| *shared.entry((p.page, q.page)).or_default() += p.text.len() as f64 * k as f64;
    let removed = |p: &Paragraph| Difference { kind: Kind::Removed, old: Some(p.clone()), new: None, words: vec![] };
    let added = |p: &Paragraph| Difference { kind: Kind::Added, old: None, new: Some(p.clone()), words: vec![] };
    for op in ops {
        match op {
            DiffOp::Equal { old_index, new_index, len } => (0..len).for_each(|i| share(&a[old_index + i], &b[new_index + i], 1.0)),
            DiffOp::Delete { old_index, old_len, .. } => out.extend(a[old_index..old_index + old_len].iter().map(removed)),
            DiffOp::Insert { new_index, new_len, .. } => out.extend(b[new_index..new_index + new_len].iter().map(added)),
            DiffOp::Replace { old_index, old_len, new_index, new_len } => {
                let (old, new) = (&a[old_index..old_index + old_len], &b[new_index..new_index + new_len]);
                let mut from = 0;
                for p in old {
                    // The next one that resembles it. In a long stretch only the near ones are looked at.
                    let near = new.iter().enumerate().skip(from).take(40).map(|(j, q)| (j, alike(&p.text, &q.text)));
                    let best = near.filter(|n| n.1 >= 0.5).max_by(|m, n| m.1.total_cmp(&n.1).then(n.0.cmp(&m.0)));
                    let Some((j, k)) = best else {
                        out.push(removed(p));
                        continue;
                    };
                    out.extend(new[from..j].iter().map(added));
                    share(p, &new[j], k);
                    let mut words: Vec<(i8, String)> = vec![];
                    for c in TextDiff::from_words(&p.text, &new[j].text).iter_all_changes() {
                        let tag = match c.tag() {
                            ChangeTag::Delete => -1,
                            ChangeTag::Insert => 1,
                            ChangeTag::Equal => 0,
                        };
                        match words.last_mut() {
                            Some(w) if w.0 == tag => w.1 += c.value(),
                            _ => words.push((tag, c.value().into())),
                        }
                    }
                    out.push(Difference { kind: Kind::Changed, old: Some(p.clone()), new: Some(new[j].clone()), words });
                    from = j + 1;
                }
                out.extend(new[from..].iter().map(added));
            }
        }
    }
    Comparison { differences: out, pages: pair_pages(&shared, sizes) }
}

/// Matches pages so that those with the most text in common are together and the order stays.
fn pair_pages(shared: &HashMap<(usize, usize), f64>, (m, n): (usize, usize)) -> Vec<(Option<usize>, Option<usize>)> {
    let mut fixed = vec![];
    if m * n <= 4_000_000 {
        let at = |i: usize, j: usize| i * (n + 1) + j;
        let mut best = vec![0f64; (m + 1) * (n + 1)];
        for i in (0..m).rev() {
            for j in (0..n).rev() {
                let s = shared.get(&(i, j)).copied().unwrap_or(0.0);
                best[at(i, j)] = (s + best[at(i + 1, j + 1)]).max(best[at(i + 1, j)]).max(best[at(i, j + 1)]);
            }
        }
        let (mut i, mut j) = (0, 0);
        while i < m && j < n {
            let s = shared.get(&(i, j)).copied().unwrap_or(0.0);
            if s > 0.0 && best[at(i, j)] <= s + best[at(i + 1, j + 1)] {
                fixed.push((i, j));
                (i, j) = (i + 1, j + 1);
            } else if best[at(i + 1, j)] >= best[at(i, j + 1)] {
                i += 1;
            } else {
                j += 1;
            }
        }
    }
    // Pages without text in common are matched in order between those that have some.
    let (mut out, mut i, mut j) = (vec![], 0, 0);
    for (x, y) in fixed.into_iter().chain([(m, n)]) {
        while i < x || j < y {
            out.push(((i < x).then_some(i), (j < y).then_some(j)));
            (i, j) = ((i + 1).min(x), (j + 1).min(y));
        }
        if x < m && y < n {
            out.push((Some(x), Some(y)));
        }
        (i, j) = (x + 1, y + 1);
    }
    out
}

/// The areas where two pages look different, in points from the top left.
pub fn compare_looks(a: &mut Doc, page_a: usize, b: &mut Doc, page_b: usize) -> Result<Vec<Rect>> {
    const SCALE: f32 = 1.25;
    const CELL: usize = 6;
    let (p, q) = (a.render(page_a, SCALE, None)?, b.render(page_b, SCALE, None)?);
    if p.0.max(q.0) > 20000 || p.1.max(q.1) > 20000 {
        bail!("These pages are too large to be compared.");
    }
    let (w, h) = (p.0.max(q.0) as usize, p.1.max(q.1) as usize);
    let get = |s: &(u32, u32, Vec<u8>), x: usize, y: usize| -> [u8; 3] {
        if x < s.0 as usize && y < s.1 as usize { let i = (y * s.0 as usize + x) * 4; [s.2[i], s.2[i + 1], s.2[i + 2]] } else { [255; 3] }
    };
    // A pixel counts if its colour is not found right around it on the other page.
    let new = |s: &(u32, u32, Vec<u8>), t: &(u32, u32, Vec<u8>), x: usize, y: usize| {
        let c = get(s, x, y);
        !(y.saturating_sub(1)..=y + 1).any(|v| (x.saturating_sub(1)..=x + 1).any(|u| get(t, u, v).iter().zip(c).all(|(a, b)| a.abs_diff(b) < 48)))
    };
    let (cw, ch) = (w.div_ceil(CELL), h.div_ceil(CELL));
    let mut cells = vec![false; cw * ch];
    for y in 0..h {
        for x in 0..w {
            let c = &mut cells[y / CELL * cw + x / CELL];
            if !*c && get(&p, x, y) != get(&q, x, y) && (new(&p, &q, x, y) || new(&q, &p, x, y)) {
                *c = true;
            }
        }
    }
    // Cells that are near each other become one area.
    const REACH: usize = 2;
    let mut out = vec![];
    for start in 0..cells.len() {
        if !std::mem::take(&mut cells[start]) {
            continue;
        }
        let (mut todo, mut l, mut t, mut r, mut b) = (vec![start], usize::MAX, usize::MAX, 0, 0);
        while let Some(c) = todo.pop() {
            let (x, y) = (c % cw, c / cw);
            (l, t, r, b) = (l.min(x), t.min(y), r.max(x + 1), b.max(y + 1));
            for v in y.saturating_sub(REACH)..=(y + REACH).min(ch - 1) {
                for u in x.saturating_sub(REACH)..=(x + REACH).min(cw - 1) {
                    if std::mem::take(&mut cells[v * cw + u]) {
                        todo.push(v * cw + u);
                    }
                }
            }
        }
        let k = CELL as f32 / SCALE;
        out.push(Rect { x: l as f32 * k, y: t as f32 * k, w: (r - l) as f32 * k, h: (b - t) as f32 * k });
    }
    Ok(out)
}

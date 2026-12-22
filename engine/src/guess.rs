//! Finds places on a page that look like fields to fill in: underscores, writing lines, empty boxes and small squares.
use crate::design::{NewField, Spec};
use crate::{ffi::*, Doc, FieldFormat, Geo, Rect};
use anyhow::{bail, Result};

/// Everything here is seen from the top left of the page, as on screen.
pub(crate) struct Look {
    chars: Vec<(char, Rect)>,
    /// Level lines: top, left, right. Upright lines: left, top, bottom.
    level: Vec<[f32; 3]>,
    upright: Vec<[f32; 3]>,
    /// Areas in a colour that nobody writes on.
    dark: Vec<Rect>,
}
type Mat = [f32; 6];
fn mul(a: Mat, b: Mat) -> Mat {
    [a[0] * b[0] + a[1] * b[2], a[0] * b[1] + a[1] * b[3], a[2] * b[0] + a[3] * b[2], a[2] * b[1] + a[3] * b[3], a[4] * b[0] + a[5] * b[2] + b[4], a[4] * b[1] + a[5] * b[3] + b[5]]
}
const NEAR: f32 = 1.2;

fn right(r: &Rect) -> f32 {
    r.x + r.w
}
fn bottom(r: &Rect) -> f32 {
    r.y + r.h
}
fn holds(r: &Rect, c: &Rect) -> bool {
    let (x, y) = (c.x + c.w / 2.0, c.y + c.h / 2.0);
    x > r.x && x < right(r) && y > r.y && y < bottom(r)
}
fn blank(c: char) -> bool {
    c.is_whitespace()
}
/// Signs that stand for an empty box. The last ones are from the usual symbol fonts.
fn box_sign(c: char) -> bool {
    matches!(c, '☐' | '□' | '▢' | '◻' | '❏' | '❐' | '❑' | '❒' | '○' | '◯' | '\u{f0a8}' | '\u{f06f}' | '\u{f071}' | '\u{f072}' | '\u{f0a1}')
}

impl Doc {
    pub(crate) fn page_look(&mut self, page: usize) -> Result<Look> {
        let geo = self.geo(page)?;
        let h = self.raw.page(page)?;
        let p = self.p;
        let mut l = Look { chars: vec![], level: vec![], upright: vec![], dark: vec![] };
        unsafe {
            let tp = p.FPDFText_LoadPage(h);
            if tp.is_null() {
                bail!("The text of page {} could not be read.", page + 1);
            }
            for k in 0..p.FPDFText_CountChars(tp) {
                let mut r = FS_RECTF { left: 0.0, top: 0.0, right: 0.0, bottom: 0.0 };
                if p.FPDFText_IsGenerated(tp, k) == 1 || p.FPDFText_GetLooseCharBox(tp, k, &mut r) == 0 {
                    continue;
                }
                if let Some(c) = char::from_u32(p.FPDFText_GetUnicode(tp, k)).filter(|c| *c >= ' ') {
                    l.chars.push((c, geo.view_rect(r.left, r.bottom, r.right, r.top)));
                }
            }
            p.FPDFText_ClosePage(tp);
            let top = (0..p.FPDFPage_CountObjects(h)).map(|i| p.FPDFPage_GetObject(h, i)).collect();
            let mut todo: Vec<(Vec<FPDF_PAGEOBJECT>, Mat, usize)> = vec![(top, [1.0, 0.0, 0.0, 1.0, 0.0, 0.0], 0)];
            while let Some((list, m, depth)) = todo.pop() {
                for o in list {
                    let mut f: FS_MATRIX = std::mem::zeroed();
                    p.FPDFPageObj_GetMatrix(o, &mut f);
                    let m = mul([f.a, f.b, f.c, f.d, f.e, f.f], m);
                    match p.FPDFPageObj_GetType(o) as u32 {
                        FPDF_PAGEOBJ_FORM if depth < 8 => todo.push(((0..p.FPDFFormObj_CountObjects(o)).map(|j| p.FPDFFormObj_GetObject(o, j as _)).collect(), m, depth + 1)),
                        FPDF_PAGEOBJ_PATH => l.path(p, o, m, &geo),
                        _ => {}
                    }
                }
            }
        }
        l.level = joined(l.level);
        l.upright = joined(l.upright);
        Ok(l)
    }

    /// Proposes fields for one page. Nothing is changed. `date` is the pattern that date fields get.
    pub fn guess_fields(&mut self, page: usize, date: &str) -> Result<Vec<NewField>> {
        let l = self.page_look(page)?;
        let (w, h) = self.geo(page)?.size();
        let there: Vec<Rect> = self.fields(page)?.into_iter().map(|f| f.rect).collect();
        Ok(l.guess(page, w, h, date, there))
    }
}

/// Puts the pieces of lines together that continue each other.
fn joined(mut v: Vec<[f32; 3]>) -> Vec<[f32; 3]> {
    v.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    let mut out: Vec<[f32; 3]> = vec![];
    for s in v {
        // Lines at nearly the same height are not always next to each other in the list.
        let same = out.iter_mut().rev().take_while(|o| s[0] - o[0] < NEAR).find(|o| s[1] <= o[2] + NEAR && s[2] >= o[1] - NEAR);
        match same {
            Some(o) => (o[1], o[2]) = (o[1].min(s[1]), o[2].max(s[2])),
            None => out.push(s),
        }
    }
    out
}

impl Look {
    unsafe fn path(&mut self, p: crate::P, o: FPDF_PAGEOBJECT, m: Mat, geo: &Geo) {
        let (mut fill, mut stroke) = (0, 0);
        p.FPDFPath_GetDrawMode(o, &mut fill, &mut stroke);
        if fill == 0 && stroke == 0 {
            return;
        }
        let mut c = [0u32, 0, 0, 255];
        let [r, g, b, a] = &mut c;
        p.FPDFPageObj_GetFillColor(o, r, g, b, a);
        let light = 0.3 * c[0] as f32 + 0.59 * c[1] as f32 + 0.11 * c[2] as f32;
        let mut parts: Vec<Vec<(f32, f32)>> = vec![];
        let mut round = false;
        for i in 0..p.FPDFPath_CountSegments(o) {
            let s = p.FPDFPath_GetPathSegment(o, i);
            let (mut x, mut y) = (0.0, 0.0);
            p.FPDFPathSegment_GetPoint(s, &mut x, &mut y);
            let (px, py) = (x * m[0] + y * m[2] + m[4], x * m[1] + y * m[3] + m[5]);
            let v = geo.view_rect(px, py, px, py);
            match p.FPDFPathSegment_GetType(s) as u32 {
                FPDF_SEGMENT_MOVETO => parts.push(vec![(v.x, v.y)]),
                t => {
                    // Small round corners are ignored, bigger curves are a drawing.
                    let last = parts.last().and_then(|p| p.last()).copied().unwrap_or((v.x, v.y));
                    round |= t == FPDF_SEGMENT_BEZIERTO && (v.x - last.0).hypot(v.y - last.1) > 12.0;
                    if let Some(p) = parts.last_mut() {
                        p.push((v.x, v.y));
                    }
                }
            }
            if p.FPDFPathSegment_GetClose(s) != 0 {
                if let Some(p) = parts.last_mut() {
                    p.push(p[0]);
                }
            }
        }
        if round {
            return;
        }
        for part in parts {
            let all = part.iter().fold([f32::MAX, f32::MAX, f32::MIN, f32::MIN], |a, q| [a[0].min(q.0), a[1].min(q.1), a[2].max(q.0), a[3].max(q.1)]);
            let (w, h) = (all[2] - all[0], all[3] - all[1]);
            if stroke == 0 && (w < 2.5 || h < 2.5) {
                // A line that is drawn as a thin area.
                if light < 200.0 {
                    if w >= h { self.level.push([(all[1] + all[3]) / 2.0, all[0], all[2]]) } else { self.upright.push([(all[0] + all[2]) / 2.0, all[1], all[3]]) }
                }
                continue;
            }
            if fill != 0 && light < 190.0 && c[3] > 128 {
                self.dark.push(Rect { x: all[0], y: all[1], w, h });
            }
            // The edge of a white area on a coloured page is a box to write in, too.
            if stroke == 0 && light < 250.0 {
                continue;
            }
            for q in part.windows(2) {
                let ((x0, y0), (x1, y1)) = (q[0], q[1]);
                if (y0 - y1).abs() < 0.4 && (x0 - x1).abs() > 1.0 {
                    self.level.push([(y0 + y1) / 2.0, x0.min(x1), x0.max(x1)]);
                } else if (x0 - x1).abs() < 0.4 && (y0 - y1).abs() > 1.0 {
                    self.upright.push([(x0 + x1) / 2.0, y0.min(y1), y0.max(y1)]);
                }
            }
        }
    }

    /// The smallest boxes that lines enclose.
    pub(crate) fn cells(&self) -> Vec<Rect> {
        // More than this is a drawing, not a form.
        if self.level.len() > 3000 || self.upright.len() > 3000 {
            return vec![];
        }
        let cross: Vec<Vec<usize>> = self.level.iter().map(|h| {
            let mut v: Vec<usize> = (0..self.upright.len()).filter(|&i| { let u = self.upright[i]; u[0] >= h[1] - NEAR && u[0] <= h[2] + NEAR && u[1] <= h[0] + NEAR && u[2] >= h[0] - NEAR }).collect();
            v.sort_by(|a, b| self.upright[*a][0].total_cmp(&self.upright[*b][0]));
            v
        }).collect();
        let mut out = vec![];
        for (i, top) in self.level.iter().enumerate() {
            for (k, &a) in cross[i].iter().enumerate() {
                'next: for (j, low) in self.level.iter().enumerate().skip(i + 1).filter(|(_, l)| l[0] > top[0] + 3.0) {
                    if self.upright[a][2] < low[0] - NEAR {
                        break;
                    }
                    if !cross[j].contains(&a) {
                        continue;
                    }
                    for &b in &cross[i][k + 1..] {
                        let (l, r) = (self.upright[a][0], self.upright[b][0]);
                        if r - l > 3.0 && self.upright[b][2] >= low[0] - NEAR {
                            if cross[j].contains(&b) {
                                out.push(Rect { x: l, y: top[0], w: r - l, h: low[0] - top[0] });
                                break 'next;
                            }
                        }
                    }
                }
            }
        }
        out
    }

    /// The words that most likely say what a field is for.
    pub(crate) fn words_for(&self, at: &Rect, tick: bool) -> String {
        let right = if tick { self.right_of(at) } else { String::new() };
        let mut t = if right.is_empty() { self.label(at.x, at.x + at.w, bottom(at)) } else { right };
        if t.is_empty() {
            t = self.near(at, &self.cells());
        }
        let mut s = Spec::default();
        name(&mut s, &t, "");
        s.tip
    }

    /// The words directly left of a place, on the same line.
    fn left_of(&self, x: f32, base: f32, far: f32) -> String {
        let mut row: Vec<&(char, Rect)> = self.chars.iter().filter(|(c, r)| !blank(*c) && right(r) <= x + 2.0 && r.y < base && bottom(r) > base - 4.0 && bottom(r) < base + 8.0).collect();
        row.sort_by(|a, b| b.1.x.total_cmp(&a.1.x));
        let mut end = x;
        let mut out: Vec<char> = vec![];
        for (c, r) in row {
            let gap = end - right(r);
            if gap > if out.is_empty() { far } else { (r.h * 0.9).max(8.0) } || *c == '_' || box_sign(*c) || self.upright.iter().any(|u| u[0] > right(r) - 0.5 && u[0] < end - 0.5 && u[1] < base - 4.0 && u[2] > base - 6.0) {
                break;
            }
            if gap > r.h * 0.15 && !out.is_empty() {
                out.push(' ');
            }
            out.push(*c);
            end = r.x;
        }
        out.iter().rev().collect()
    }
    /// The words further left on the same line, as in forms that have all labels in one column. Nothing else may be in between.
    fn column_of(&self, x: f32, base: f32) -> String {
        let t = self.left_of(x, base, 170.0);
        let end = self.chars.iter().filter(|(c, r)| !blank(*c) && right(r) <= x + 2.0 && r.y < base && bottom(r) > base - 4.0 && bottom(r) < base + 8.0).map(|c| right(&c.1)).fold(f32::MIN, f32::max);
        let other = self.level.iter().any(|l| l[0] > base - 20.0 && l[0] < base + 6.0 && l[1] < x - 2.0 && l[2] > end + 1.0);
        if other || t.chars().count() > 60 || !t.chars().any(char::is_alphabetic) { String::new() } else { t }
    }
    /// The words directly right of a place, on the same line.
    fn right_of(&self, at: &Rect) -> String {
        let mid = at.y + at.h / 2.0;
        let mut row: Vec<&(char, Rect)> = self.chars.iter().filter(|(c, r)| !blank(*c) && r.x >= right(at) - 1.0 && r.y < mid && bottom(r) > mid).collect();
        row.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
        let mut end = right(at) + 1.5;
        let mut out = String::new();
        for (c, r) in row {
            let gap = r.x - end;
            if gap > if out.is_empty() { 18.0 } else { (r.h * 0.9).max(8.0) } || matches!(c, '_' | '[') || box_sign(*c) || self.upright.iter().any(|u| u[0] > end - 0.5 && u[0] < r.x + 0.5 && u[1] < mid && u[2] > mid) {
                break;
            }
            if gap > r.h * 0.15 && !out.is_empty() {
                out.push(' ');
            }
            out.push(*c);
            end = right(r);
        }
        out
    }
    /// The words in an area, line by line.
    fn words_in(&self, a: &Rect) -> String {
        let mut inside: Vec<&(char, Rect)> = self.chars.iter().filter(|(c, r)| !blank(*c) && holds(a, r)).collect();
        inside.sort_by(|a, b| a.1.y.total_cmp(&b.1.y));
        let mut out = String::new();
        while !inside.is_empty() {
            let first = inside[0].1;
            let (mut row, rest): (Vec<&(char, Rect)>, Vec<_>) = inside.into_iter().partition(|(_, r)| r.y + r.h / 2.0 < bottom(&first));
            row.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
            let mut end = f32::MIN;
            for (c, r) in row {
                if !out.is_empty() && r.x - end > r.h * 0.15 {
                    out.push(' ');
                }
                out.push(*c);
                end = right(r);
            }
            inside = rest;
        }
        out
    }

    fn guess(&self, page: usize, w: f32, h: f32, date: &str, mut there: Vec<Rect>) -> Vec<NewField> {
        let mut out: Vec<NewField> = vec![];
        let mut add = |rect: Rect, kind: &str, label: &str, more: &dyn Fn(&mut Spec)| {
            let hit = |t: &Rect| {
                let m = t.meet(rect);
                m.w > 0.0 && m.h > 0.0 && m.w * m.h > 0.2 * (rect.w * rect.h).min(t.w * t.h)
            };
            if there.iter().any(hit) || rect.w < 5.0 || rect.h < 5.0 {
                return;
            }
            there.push(rect);
            let mut s = Spec { kind: kind.into(), ..Spec::default() };
            name(&mut s, label, date);
            s.multiline = s.kind == "text" && rect.h >= 36.0 && s.format == FieldFormat::None;
            if s.kind == "text" && !s.multiline {
                s.size = (rect.h * 0.7).clamp(6.0, 11.0).round();
            } else if s.multiline {
                s.size = 10.0;
            }
            more(&mut s);
            out.push(NewField { page, rect, spec: s });
        };
        let none: &dyn Fn(&mut Spec) = &|_| {};
        let cells = self.cells();
        let full = |r: &Rect| self.chars.iter().any(|(c, q)| !blank(*c) && holds(r, q));
        let dark = |r: &Rect| self.dark.iter().any(|d| d.x < r.x + r.w / 2.0 && right(d) > r.x + r.w / 2.0 && d.y < r.y + r.h / 2.0 && bottom(d) > r.y + r.h / 2.0);

        // ---- Boxes for one letter each, in a row
        let small: Vec<&Rect> = { let mut v: Vec<&Rect> = cells.iter().filter(|c| c.w >= 6.0 && c.w <= 26.0 && c.h >= 6.0 && c.h <= 30.0 && c.w < c.h * 1.4 && !full(c) && !dark(c)).collect(); v.sort_by(|a, b| (a.y.round(), a.x).partial_cmp(&(b.y.round(), b.x)).unwrap()); v };
        let mut used = vec![false; small.len()];
        for i in 0..small.len() {
            if used[i] {
                continue;
            }
            let mut run = vec![i];
            let mut step = None;
            loop {
                let a = small[*run.last().unwrap()];
                let next = (0..small.len()).find(|&j| {
                    let b = small[j];
                    let gap = b.x - right(a);
                    !used[j] && (b.y - a.y).abs() < 1.0 && (b.w - a.w).abs() < 1.5 && (b.h - a.h).abs() < 1.5 && gap > -1.0 && gap < a.w * 0.6 && step.is_none_or(|s: f32| (s - (b.x - a.x)).abs() < 1.2)
                        && self.right_of(a).is_empty() | (gap < NEAR)
                });
                let Some(j) = next.filter(|j| !run.contains(j)) else { break };
                step = Some(small[j].x - a.x);
                run.push(j);
            }
            // Two single squares are more likely a yes and a no.
            let touch = run.len() == 2 && small[run[1]].x - right(small[i]) < NEAR;
            if run.len() >= 3 || touch {
                let (a, b) = (small[run[0]], small[*run.last().unwrap()]);
                let half = (step.unwrap_or(a.w) - a.w).max(0.0) / 2.0;
                let at = Rect { x: a.x - half, y: a.y, w: right(b) - a.x + 2.0 * half, h: a.h };
                let n = run.len();
                let label = self.near(&at, &cells);
                add(at, "text", &label, &|s| {
                    // A date in single boxes has no signs between its parts, so it is taken as plain text.
                    s.format = FieldFormat::None;
                    s.comb = true;
                    s.max_len = Some(n);
                });
                run.iter().for_each(|&j| used[j] = true);
            }
        }
        // ---- Boxes to tick
        for (_, c) in small.iter().enumerate().filter(|(i, c)| !used[*i] && c.w <= 22.0 && c.h <= 22.0 && (c.w / c.h - 1.0).abs() < 0.25) {
            let right = self.right_of(c);
            let label = if right.is_empty() { self.left_of(c.x, bottom(c), 18.0) } else { right };
            if !label.is_empty() {
                add(**c, "check", &label, none);
            }
        }
        for (i, (c, r)) in self.chars.iter().enumerate() {
            let brackets = matches!(c, '[' | '(') && self.chars[i + 1..].iter().find(|n| !blank(n.0)).is_some_and(|n| n.0 == if *c == '[' { ']' } else { ')' } && (n.1.y - r.y).abs() < 1.0 && n.1.x - right(r) > r.h * 0.12 && n.1.x - right(r) < 16.0);
            if brackets {
                let e = self.chars[i + 1..].iter().find(|n| !blank(n.0)).unwrap().1;
                let label = self.right_of(&Rect { x: r.x, y: r.y, w: right(&e) - r.x, h: r.h });
                if !label.is_empty() {
                    let s = (e.x - right(r)).max(r.h * 0.6).min(r.h);
                    add(Rect { x: (right(r) + e.x - s) / 2.0, y: r.y + (r.h - s) / 2.0, w: s, h: s }, "check", &label, none);
                }
            } else if box_sign(*c) {
                let label = self.right_of(r);
                // A list can have squares as bullets, with nothing else on the line. That cannot be told apart, so it is offered.
                if !label.is_empty() {
                    let s = r.w.min(r.h).max(7.0);
                    add(Rect { x: r.x + (r.w - s) / 2.0, y: r.y + (r.h - s) / 2.0, w: s, h: s }, "check", &label, none);
                }
            }
        }
        // ---- Empty boxes, and boxes with a label in the corner
        for c in cells.iter().filter(|c| c.w >= 24.0 && c.h >= 10.0 && c.w * c.h < 0.45 * w * h && c.h < 0.6 * h && !dark(c)) {
            let text = self.words_in(c);
            let inner = Rect { x: c.x + 1.0, y: c.y + 1.0, w: c.w - 2.0, h: c.h - 2.0 };
            if text.is_empty() {
                let label = self.near(c, &cells);
                // Without any words nearby it is more likely a frame or a gap.
                if !label.is_empty() {
                    add(inner, "text", &label, none);
                }
                continue;
            }
            let ink: Vec<&Rect> = self.chars.iter().filter(|(k, r)| !blank(*k) && holds(c, r)).map(|k| &k.1).collect();
            let (low, end) = (ink.iter().map(|r| bottom(r)).fold(0.0, f32::max), ink.iter().map(|r| right(r)).fold(0.0, f32::max));
            let rest = bottom(c) - low;
            if text.chars().count() > 120 || text.contains("__") {
                continue;
            }
            if rest >= 11.0 && low - c.y <= 0.6 * c.h {
                add(Rect { y: low, h: rest - 1.0, ..inner }, "text", &text, none);
            } else if text.trim_end().ends_with(':') && right(c) - end >= 40.0 && c.h <= 34.0 {
                add(Rect { x: end + 3.0, w: right(c) - end - 4.0, ..inner }, "text", &text, none);
            }
        }
        // ---- Underscores and dots in the text
        let mut runs: Vec<(char, Rect, usize)> = vec![];
        for (c, r) in self.chars.iter().filter(|c| matches!(c.0, '_' | '.' | '…')) {
            match runs.last_mut() {
                Some((k, a, n)) if k == c && (a.y - r.y).abs() < 1.0 && r.x - right(a) < if *c == '_' { 1.5 } else { 5.0 } && r.x > a.x => {
                    a.w = right(r) - a.x;
                    *n += 1;
                }
                _ => runs.push((*c, *r, 1)),
            }
        }
        runs.retain(|(c, r, n)| match c { '_' => *n >= 2 && r.w >= 9.0, '…' => *n >= 4, _ => *n >= 10 });
        let mut i = 0;
        while i < runs.len() {
            let (c, mut r, _) = runs[i];
            i += 1;
            // A date is often written as __/__/____.
            let mut day = false;
            while let Some((_, b, _)) = runs.get(i).filter(|b| b.0 == c && (b.1.y - r.y).abs() < 1.0 && b.1.x - right(&r) < 12.0 && b.1.x > r.x) {
                let between = Rect { x: right(&r) - 1.0, w: b.x - right(&r) + 2.0, ..r };
                let sign = self.words_in(&between).replace([' ', '_'], "");
                if !matches!(sign.as_str(), "/" | "-" | "." | "") {
                    break;
                }
                day |= !sign.is_empty();
                r.w = right(b) - r.x;
                i += 1;
            }
            // Dots with a page number behind them belong to a table of contents.
            if c != '_' && self.right_of(&r).trim().chars().all(|c| c.is_ascii_digit() || c.is_whitespace()) && !self.right_of(&r).trim().is_empty() {
                continue;
            }
            if r.w < 14.0 {
                continue;
            }
            let base = bottom(&r);
            let label = self.label(r.x, right(&r), base);
            let tall = self.room(&Rect { y: base - 18.0, h: 18.0, ..r }, base - r.h * 0.9).clamp(r.h.min(16.0), 18.0);
            add(Rect { y: base - tall, h: tall, ..r }, "text", &label, &|s| if day { s.format = FieldFormat::Date { pattern: date.into() } });
        }
        // ---- Lines to write on
        let edge = |l: &[f32; 3]| cells.iter().any(|c| ((c.y - l[0]).abs() < NEAR || (bottom(c) - l[0]).abs() < NEAR) && c.x < l[2] && right(c) > l[1]);
        let mut before: Option<([f32; 3], String, usize)> = None;
        for l in self.level.iter().filter(|l| l[2] - l[1] >= 30.0 && !edge(l)) {
            // Words that stand on the line can be its label, or be underlined.
            let on: Vec<&Rect> = self.chars.iter().filter(|(c, r)| !blank(*c) && right(r) > l[1] + 1.0 && r.x < l[2] - 1.0 && bottom(r) > l[0] - 3.0 && r.y < l[0] - 2.0).map(|c| &c.1).collect();
            let from = on.iter().map(|r| right(r)).fold(l[1], f32::max);
            let own = if on.is_empty() { None } else { Some(self.left_of(from + 1.0, l[0], 6.0)) };
            if own.as_ref().is_some_and(|o| !o.trim_end().ends_with(':') || l[2] - from < 40.0) {
                continue;
            }
            let from = if own.is_some() { from + 3.0 } else { l[1] };
            let tall = self.room(&Rect { x: from, y: l[0] - 20.0, w: l[2] - from, h: 20.0 }, l[0] - 1.0);
            if tall < 10.0 || l[2] - l[1] < 30.0 {
                continue;
            }
            let label = own.unwrap_or_else(|| self.label(l[1], l[2], l[0]));
            let long = l[2] - l[1] > 0.75 * w;
            let left = self.left_of(l[1], l[0], 30.0);
            // The next one of several lines below each other.
            let more = before.as_ref().filter(|(b, _, _)| label.is_empty() && (b[2] - l[2]).abs() < 3.0 && l[0] - b[0] < 34.0).map(|(_, n, k)| (n.clone(), k + 1));
            let at = Rect { x: from, y: l[0] - tall.min(18.0), w: l[2] - from, h: tall.min(18.0) };
            if let Some((n, k)) = more {
                add(at, "text", &format!("{n} {k}"), none);
                before = Some((*l, n, k));
            } else if let Some(t) = self.band(l).filter(|_| label.is_empty() || long && left.is_empty() && from == l[1]) {
                add(at, "text", &t, none);
                before = None;
            } else if !label.is_empty() && !(long && left.is_empty() && from == l[1]) {
                add(at, "text", &label, none);
                before = Some((*l, label, 1));
            } else {
                before = None;
            }
        }
        out.sort_by(|a, b| a.rect.y.total_cmp(&b.rect.y));
        let order = crate::design::by_rows(&out.iter().enumerate().map(|(i, f)| (i, f.rect)).collect::<Vec<_>>());
        order.into_iter().map(|i| out[i].clone()).collect()
    }
    /// The words at the top of the strip between a line and one above it that is at least as long.
    fn band(&self, l: &[f32; 3]) -> Option<String> {
        let up = self.level.iter().filter(|u| u[1] < l[1] + 3.0 && u[2] > l[2] - 3.0 && l[0] - u[0] > 3.0).last().filter(|u| l[0] - u[0] > 18.0 && l[0] - u[0] < 60.0)?;
        Some(self.words_in(&Rect { x: l[1], y: up[0] - 1.0, w: l[2] - l[1], h: l[0] - up[0] })).filter(|t| !t.is_empty() && t.chars().count() < 200)
    }
    /// How much free height there is above a line.
    fn room(&self, a: &Rect, base: f32) -> f32 {
        let words = self.chars.iter().filter(|(c, r)| !blank(*c) && r.x < right(a) - 1.0 && right(r) > a.x + 1.0 && bottom(r) - r.h * 0.2 <= base && bottom(r) > a.y).map(|(_, r)| bottom(r) - r.h * 0.15);
        let lines = self.level.iter().filter(|l| l[1] < right(a) - 1.0 && l[2] > a.x + 1.0 && l[0] < base - 2.0 && l[0] > a.y).map(|l| l[0] + 1.0);
        bottom(a) - words.chain(lines).fold(a.y, f32::max)
    }
    /// The words that belong to a writing line: in front of it, or in small letters just below.
    fn label(&self, l: f32, r: f32, base: f32) -> String {
        let left = self.left_of(l, base, 30.0);
        if left.chars().any(char::is_alphanumeric) {
            return left;
        }
        let below = Rect { x: l - 3.0, y: base, w: r - l + 6.0, h: 15.0 };
        let mut row: Vec<&(char, Rect)> = self.chars.iter().filter(|(c, q)| !blank(*c) && q.y >= base - 3.0 && holds(&below, q) && q.h < 15.0).collect();
        row.sort_by(|a, b| a.1.x.total_cmp(&b.1.x));
        let Some((first, last)) = row.first().zip(row.last()) else { return self.column_of(l, base) };
        // Words that go on beside the line are a normal sentence, and a number in front means a footnote.
        let on = |x: f32| self.chars.iter().any(|(c, q)| !blank(*c) && (q.y - first.1.y).abs() < 2.0 && (q.x + q.w / 2.0 - x).abs() < 5.0);
        if first.0.is_ascii_digit() || on(below.x - 4.0) || on(right(&below) + 4.0) {
            return String::new();
        }
        let area = Rect { x: first.1.x - 1.0, y: first.1.y, w: right(&last.1) - first.1.x + 2.0, h: first.1.h };
        self.words_in(&area)
    }
    /// The words that belong to a box: left of it, in the box beside it, above it, or at the top of its column.
    fn near(&self, c: &Rect, cells: &[Rect]) -> String {
        let left = self.left_of(c.x, c.y + c.h / 2.0 + 5.0, 24.0);
        if left.chars().any(char::is_alphanumeric) {
            return left;
        }
        if let Some(l) = cells.iter().find(|o| (right(o) - c.x).abs() < 2.0 && o.y <= c.y + 1.0 && bottom(o) >= bottom(c) - 1.0) {
            let t = self.words_in(l);
            if !t.is_empty() && t.chars().count() < 80 {
                return t;
            }
        }
        let mut top = *c;
        for _ in 0..200 {
            let Some(up) = cells.iter().find(|o| (bottom(o) - top.y).abs() < 2.0 && o.x <= c.x + 1.0 && right(o) >= right(c) - 1.0) else { break };
            let t = self.words_in(up);
            if !t.is_empty() {
                return if t.chars().count() < 80 { t } else { String::new() };
            }
            top = *up;
        }
        let above: String = self.words_in(&Rect { x: c.x - 2.0, y: top.y - 16.0, w: c.w.max(200.0), h: 16.0 }).chars().take(80).collect();
        let beside = self.column_of(c.x, c.y + c.h / 2.0 + 5.0);
        if !beside.is_empty() && (above.is_empty() || beside.ends_with(':')) { beside } else { above }
    }
}

/// Sets the name, the tooltip and the kind from the words next to a place.
fn name(s: &mut Spec, label: &str, date: &str) {
    let t = label.replace(['_', '…'], " ").replace("..", "");
    let t = t.split_whitespace().collect::<Vec<_>>().join(" ");
    s.required = s.kind != "check" && t.contains('*');
    let t = t.trim_matches(|c: char| matches!(c, ':' | '*' | '.' | ',' | ';' | '-' | '–') || c.is_whitespace()).to_owned();
    s.tip = t.chars().take(150).collect();
    // The part in brackets is an explanation. A name has no dots, which would make groups.
    let short = t.split(['(', '[']).next().map(str::trim).filter(|x| !x.is_empty()).unwrap_or(&t).replace('.', " ");
    let mut n = String::new();
    for w in short.split_whitespace() {
        if !n.is_empty() && n.chars().count() + w.chars().count() >= 40 {
            break;
        }
        n += if n.is_empty() { "" } else { " " };
        n.extend(w.chars().take(40));
    }
    s.name = if n.is_empty() { if s.kind == "check" { "Box".into() } else { "Field".into() } } else { n };
    let low = t.to_lowercase();
    let word = |list: &[&str]| low.split(|c: char| !c.is_alphanumeric() && c != '\u{9cd}' && !('\u{980}'..='\u{9ff}').contains(&c)).any(|w| list.contains(&w));
    if s.kind == "text" {
        if word(&["signature", "signed", "unterschrift", "firma", "handtekening", "assinatura", "স্বাক্ষর"]) && !word(&["date", "datum", "fecha"]) {
            s.kind = "signature".into();
        } else if word(&["date", "dob", "datum", "geburtsdatum", "fecha", "data", "তারিখ"]) && !date.is_empty() {
            s.format = FieldFormat::Date { pattern: date.into() };
        }
    }
}

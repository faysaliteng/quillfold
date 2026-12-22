//! Lines of text in system fonts, written into the file without the help of PDFium.
use crate::fonts::{Look, Subset};
use crate::surgery::num;
use crate::FontStore;
use anyhow::{bail, Result};
use lopdf::{Dictionary, Document, ObjectId};
use std::collections::BTreeMap;

/// One line. Its measures are in units of the font size.
pub(crate) struct Line {
    runs: Vec<Run>,
    pub width: f32,
}
struct Run {
    face: fontdb::ID,
    x: f32,
    /// Code, distance from the start of the run, height above the line, and how far the code moves on by itself.
    items: Vec<(u32, f32, f32, f32)>,
}

/// Sets lines of one document. All of them share one part of each font.
pub(crate) struct Typeset<'a> {
    fonts: &'a FontStore,
    look: Look,
    used: BTreeMap<fontdb::ID, (Subset, ObjectId)>,
}

fn right_to_left(c: char) -> bool {
    matches!(c as u32, 0x590..=0x8FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFC)
}

impl<'a> Typeset<'a> {
    pub fn new(fonts: &'a FontStore, look: Look) -> Self {
        Typeset { fonts, look, used: BTreeMap::new() }
    }
    pub fn line(&mut self, f: &mut Document, text: &str) -> Result<Line> {
        let text: String = text.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| !c.is_control()).collect();
        let first = self.fonts.pick(&self.look)?;
        let whole = text.chars().any(right_to_left);
        // Pieces of one font. Words are shaped one by one, unless their order depends on the direction.
        let mut parts: Vec<(fontdb::ID, bool, String)> = vec![];
        for c in text.chars() {
            let joiner = matches!(c, '\u{200b}'..='\u{200d}' | '\u{fe00}'..='\u{fe0f}');
            let face = match parts.last() {
                Some(l) if joiner || whole && c == ' ' => l.0,
                _ => match self.fonts.for_char(first, c, &self.look) {
                    Some(f) => f,
                    None => bail!("No font on this computer has the character “{c}”."),
                },
            };
            let blank = !whole && c == ' ';
            match parts.last_mut() {
                Some(l) if l.0 == face && l.1 == blank => l.2.push(c),
                _ => parts.push((face, blank, c.into())),
            }
        }
        let (mut runs, mut at) = (vec![], 0.0);
        for (face, blank, part) in parts {
            let glyphs = self.fonts.shape(face, &part, None)?;
            let (subset, _) = self.used.entry(face).or_insert_with(|| (Subset::default(), f.new_object_id()));
            let mut run = Run { face, x: at, items: vec![] };
            let mut x = 0.0;
            for g in &glyphs {
                run.items.push((subset.cid(g), x + g.dx, g.dy, self.fonts.advance(face, g.gid)));
                x += g.adv;
            }
            // Blanks are written too, so that words stay apart when the text is copied.
            if !blank || !runs.is_empty() {
                runs.push(run);
            }
            at += x;
        }
        Ok(Line { runs, width: at })
    }
    /// The operators that draw a line, to go between BT and ET. Adds the fonts it needs to `fonts`.
    pub fn draw(&self, l: &Line, x: f32, base: f32, size: f32, fonts: &mut Dictionary) -> String {
        let mut out = String::new();
        for r in &l.runs {
            let (k, (_, (_, id))) = self.used.iter().enumerate().find(|(_, (f, _))| **f == r.face).unwrap();
            fonts.set(format!("F{k}"), *id);
            out += &format!("/F{k} {} Tf 1 0 0 1 {} {} Tm ", num(size), num(x + r.x * size), num(base));
            let (mut at, mut rise) = (0.0, 0.0);
            let mut open = false;
            for &(code, gx, gy, adv) in &r.items {
                if gy != rise {
                    out += if open { "] TJ " } else { "" };
                    out += &format!("{} Ts ", num(gy * size));
                    (rise, open) = (gy, false);
                }
                if !open {
                    out.push('[');
                    open = true;
                }
                let gap = (at - gx) * 1000.0;
                if gap.abs() > 0.05 {
                    out += &num(gap);
                }
                out += &format!("<{code:04X}>");
                at = gx + adv;
            }
            out += if open { "] TJ " } else { "" };
            out += if rise != 0.0 { "0 Ts " } else { "" };
        }
        out
    }
    /// Writes the fonts. Goes after the last line.
    pub fn finish(self, f: &mut Document) -> Result<()> {
        for (face, (subset, id)) in &self.used {
            subset.write(self.fonts, f, *face, *id)?;
        }
        Ok(())
    }
}

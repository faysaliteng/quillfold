//! Writes TrueType fonts anew so that they agree with the file they are in: the widths that the file gives, and
//! one plain table that leads from each code to its shape.
use ttf_parser::{RawFace, Tag};

/// A code, the shape that it shows now if there is one, and the width in thousandths that it should have.
pub(crate) struct Want {
    pub code: u32,
    pub shape: Option<u16>,
    pub width: f32,
}

fn short(b: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?))
}
/// Returns the font and the shape of each wanted code in it. Shapes that would need two widths are doubled, and codes
/// without a shape get an empty one. `table` puts in the table from codes to shapes.
pub(crate) fn retune(font: &[u8], want: &[Want], table: bool) -> Option<(Vec<u8>, Vec<u16>)> {
    let f = RawFace::parse(font, 0).ok()?;
    let part = |t: &[u8; 4]| f.table(Tag::from_bytes(t));
    let (mut head, mut hhea, mut maxp) = (part(b"head")?.to_vec(), part(b"hhea")?.to_vec(), part(b"maxp")?.to_vec());
    let (loca, glyf, hmtx) = (part(b"loca")?, part(b"glyf")?, part(b"hmtx")?);
    let em = short(&head, 18)? as f32;
    let count = short(&maxp, 4)? as usize;
    let long = short(&head, 50)? != 0;
    let place = |i: usize| if long { Some(u32::from_be_bytes(loca.get(4 * i..4 * i + 4)?.try_into().ok()?) as usize) } else { Some(short(loca, 2 * i)? as usize * 2) };
    let metrics = short(&hhea, 34)?.max(1) as usize;
    let mut shapes: Vec<&[u8]> = vec![];
    let mut sizes: Vec<(u16, u16)> = vec![];
    for i in 0..count {
        let (a, b) = (place(i)?, place(i + 1).unwrap_or(glyf.len()).min(glyf.len()));
        shapes.push(if a < b { &glyf[a..b] } else { &[] });
        let last = 4 * (metrics - 1);
        sizes.push(if i < metrics { (short(hmtx, 4 * i).or_else(|| short(hmtx, last)).unwrap_or(0), short(hmtx, 4 * i + 2).unwrap_or(0)) } else { (short(hmtx, last).unwrap_or(0), short(hmtx, 4 * metrics + 2 * (i - metrics)).unwrap_or(0)) });
    }
    let mut given = vec![false; count];
    let mut out: Vec<u16> = vec![];
    let mut empty: Vec<(u16, u16)> = vec![];
    for w in want {
        let own = (w.width * em / 1000.0).round().clamp(0.0, 65535.0) as u16;
        // As it is, if that is as exact as a font can be.
        let fits = |a: u16| (a as f32 * 1000.0 / em - w.width).abs() <= 0.5;
        out.push(match w.shape.map(usize::from).filter(|g| *g < count) {
            Some(g) if given[g] && !fits(sizes[g].0) && sizes[g].0 != own => {
                let side = sizes[g].1;
                shapes.push(shapes[g]);
                sizes.push((own, side));
                given.push(true);
                u16::try_from(shapes.len() - 1).ok()?
            }
            Some(g) => {
                if !given[g] && !fits(sizes[g].0) {
                    sizes[g].0 = own;
                }
                given[g] = true;
                g as u16
            }
            None => match empty.iter().find(|e| e.0 == own) {
                Some(e) => e.1,
                None => {
                    shapes.push(&[]);
                    sizes.push((own, 0));
                    given.push(true);
                    let g = u16::try_from(shapes.len() - 1).ok()?;
                    empty.push((own, g));
                    g
                }
            },
        });
    }
    let n = u16::try_from(shapes.len()).ok().filter(|n| *n < 65535)?;
    let (mut all, mut places) = (vec![], vec![]);
    for s in shapes {
        places.extend((all.len() as u32).to_be_bytes());
        all.extend(s);
        all.resize(all.len().next_multiple_of(4), 0);
    }
    places.extend((all.len() as u32).to_be_bytes());
    head.get_mut(50..52)?.copy_from_slice(&[0, 1]);
    hhea.get_mut(34..36)?.copy_from_slice(&n.to_be_bytes());
    hhea.get_mut(10..12)?.copy_from_slice(&sizes.iter().map(|s| s.0).max()?.to_be_bytes());
    maxp.get_mut(4..6)?.copy_from_slice(&n.to_be_bytes());
    let mut tables: Vec<([u8; 4], Vec<u8>)> = vec![(*b"head", head), (*b"hhea", hhea), (*b"maxp", maxp), (*b"loca", places), (*b"glyf", all), (*b"hmtx", sizes.iter().flat_map(|s| [s.0.to_be_bytes(), s.1.to_be_bytes()].concat()).collect())];
    for t in [b"cvt ", b"fpgm", b"prep", b"OS/2", b"name"] {
        tables.extend(part(t).map(|d| (*t, d.to_vec())));
    }
    // Names of shapes would have to be as many as the shapes. This table says that there are none.
    let mut post = part(b"post").and_then(|p| p.get(..32)).map_or(vec![0; 32], <[u8]>::to_vec);
    post[..4].copy_from_slice(&[0, 3, 0, 0]);
    tables.push((*b"post", post));
    if table {
        let codes: Vec<(u32, u16)> = want.iter().map(|w| w.code).zip(out.iter().copied()).collect();
        let (lo, hi) = (codes.iter().map(|c| c.0).min()?, codes.iter().map(|c| c.0).max()?);
        let size = (hi - lo + 1) as u16;
        let mut t: Vec<u8> = [0u16, 1, 1, 0, 0, 12, 6, 10 + 2 * size, 0, lo as u16, size].iter().flat_map(|v| v.to_be_bytes()).collect();
        t.extend((lo..=hi).flat_map(|c| codes.iter().find(|k| k.0 == c).map_or(0, |k| k.1).to_be_bytes()));
        tables.push((*b"cmap", t));
    } else {
        tables.extend(part(b"cmap").map(|d| (*b"cmap", d.to_vec())));
    }
    Some((crate::fonts::font_file(&[0, 1, 0, 0], tables)?, out))
}

//! The order of letters in lines with a script that runs from right to left. Paragraphs hold the order in which
//! they are read; the page needs the order in which they stand next to each other.
use unicode_bidi::{BidiInfo, Level};

/// Hebrew, Arabic and the like.
pub(crate) fn rtl(c: char) -> bool {
    matches!(c as u32, 0x590..=0x65F | 0x66A..=0x6EF | 0x6FA..=0x8FF | 0xFB1D..=0xFDFF | 0xFE70..=0xFEFC | 0x10800..=0x10FFF | 0x1E800..=0x1EFFF)
}
/// Letters whose shape depends on their neighbours. Only the rules of a real font can draw them.
pub(crate) fn joins(c: char) -> bool {
    matches!(c as u32, 0x610..=0x65F | 0x66E..=0x6EF | 0x6FA..=0x8FF)
}
/// Signs above, below and inside of letters, which take no room.
pub(crate) fn sign(c: char) -> bool {
    matches!(c as u32, 0x300..=0x36F | 0x591..=0x5BD | 0x5BF | 0x5C1 | 0x5C2 | 0x5C4 | 0x5C5 | 0x5C7 | 0x610..=0x61A | 0x64B..=0x65F | 0x670 | 0x6D6..=0x6DC | 0x6DF..=0x6E4 | 0x6E7 | 0x6E8 | 0x6EA..=0x6ED | 0x8D3..=0x8FF)
}
/// Which way most letters run. None if there are no letters.
pub(crate) fn most(text: impl Iterator<Item = char>) -> Option<bool> {
    let (r, l) = text.fold((0, 0), |n, c| if rtl(c) { (n.0 + 1, n.1) } else if c.is_alphabetic() { (n.0, n.1 + 1) } else { n });
    (r + l > 0).then_some(r > l)
}

/// How deep each character is nested: odd ones run from right to left. None if everything runs from left to right.
pub(crate) fn levels(text: &[char], right: bool) -> Option<Vec<Level>> {
    if !right && !text.iter().any(|&c| rtl(c)) {
        return None;
    }
    let s: String = text.iter().map(|&c| if c == '\n' { ' ' } else { c }).collect();
    let base = if right { Level::rtl() } else { Level::ltr() };
    let info = BidiInfo::new(&s, Some(base));
    let p = info.paragraphs.first()?;
    let all = info.reordered_levels(p, p.range.clone());
    Some(s.char_indices().map(|(i, _)| all[i]).collect())
}
/// The number of the character at each place, from left to right.
pub(crate) fn shown(levels: &[Level]) -> Vec<usize> {
    BidiInfo::reorder_visual(levels)
}
/// The places of characters that stand like this from left to right, in the order in which they are read.
pub(crate) fn read(seen: &[char], right: bool) -> Option<Vec<usize>> {
    let at = shown(&levels(seen, right)?);
    let text: Vec<char> = at.iter().map(|&i| seen[i]).collect();
    // Written in this order, they have to stand as they do.
    let again = |right: bool| levels(&text, right).map_or_else(|| (0..text.len()).collect(), |l| shown(&l)).iter().map(|&i| text[i]).eq(seen.iter().copied());
    if again(right) {
        return Some(at);
    }
    // Pieces with one direction, each turned on its own.
    let mut out = vec![];
    let mut i = 0;
    let own = |c: char| !rtl(c) && c.is_alphanumeric();
    while i < seen.len() {
        let kind = own(seen[i]);
        let mut j = i + 1;
        let mut end = j;
        while j < seen.len() && !(own(seen[j]) != kind && (own(seen[j]) || rtl(seen[j]))) {
            if own(seen[j]) == kind && (kind || rtl(seen[j])) {
                end = j + 1;
            }
            j += 1;
        }
        let end = if kind { end } else { j };
        out.push((kind, i..end));
        i = end;
    }
    if right {
        out.reverse();
    }
    Some(out.into_iter().flat_map(|(l, r)| if l || !right && !seen[r.clone()].iter().any(|&c| rtl(c)) { r.collect::<Vec<_>>() } else { r.rev().collect() }).collect())
}

/// The sign that stands for this one where text runs from right to left.
pub(crate) fn mirror(c: char) -> char {
    const PAIRS: [(char, char); 10] = [('(', ')'), ('[', ']'), ('{', '}'), ('<', '>'), ('«', '»'), ('‹', '›'), ('≤', '≥'), ('⟨', '⟩'), ('⟦', '⟧'), ('⁅', '⁆')];
    PAIRS.iter().find_map(|&(a, b)| if c == a { Some(b) } else if c == b { Some(a) } else { None }).unwrap_or(c)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(t: &str, right: bool) -> String {
        let t: Vec<char> = t.chars().collect();
        match levels(&t, right) {
            Some(l) => shown(&l).iter().map(|&i| t[i]).collect(),
            None => t.iter().collect(),
        }
    }

    #[test]
    fn what_is_written_is_read_again() {
        for (t, right) in [
            ("שלום עולם", true), ("שלום עולם", false), ("مرحبا بالعالم", true), ("abc", true), ("abc def.", false),
            ("שלום abc עולם", true), ("Hello שלום עולם, friend", false), ("מחיר: 1,250.50 ש״ח", true), ("(שלום) עולם", true),
            ("Quillfold 2 הוא טוב", true), ("בשנת 2026 היה", true), ("12.5%", true), ("", true),
        ] {
            let seen: Vec<char> = write(t, right).chars().collect();
            let back: Vec<char> = match read(&seen, right) {
                Some(at) => {
                    let mut all = at.clone();
                    all.sort();
                    assert!(all.iter().copied().eq(0..seen.len()), "{t}: every character once");
                    at.iter().map(|&i| seen[i]).collect()
                }
                None => seen.clone(),
            };
            let back: String = back.into_iter().collect();
            assert_eq!(write(&back, right), write(t, right), "{t} looks as before");
            assert_eq!(back, t, "{t} is read as it was written");
        }
        assert_eq!(write("שלום עולם", true), "םלוע םולש");
        assert_eq!(most("a שלום".chars()), Some(true));
        assert_eq!(most("12.".chars()), None);
    }
}

//! Finding and replacing, also over line ends.
mod kit;
use kit::*;

fn q(text: &str) -> Query {
    Query { text: text.into(), ..Query::default() }
}
fn hits(d: &mut Doc, q: &Query) -> Vec<String> {
    d.find(0..99, q).unwrap().into_iter().map(|f| f.hit).collect()
}
fn doc() -> Doc {
    open(&one("BT /F1 12 Tf 72 700 Td (The cat sat on the mat and then the) Tj 0 -14 Td (cat went to Catford. It cost $15 or $200) Tj 0 -14 Td (in all.) Tj ET", dictionary! {}))
}

#[test]
fn finds_in_every_way() {
    let mut d = doc();
    assert_eq!(hits(&mut d, &q("cat")), ["cat", "cat", "Cat"]);
    assert_eq!(hits(&mut d, &q(" cat")), [" cat", " cat", " Cat"]); // Blanks at the edges count, and a line end is one.
    assert_eq!(hits(&mut d, &Query { case: true, ..q("Cat") }), ["Cat"]);
    assert_eq!(hits(&mut d, &Query { words: true, ..q("cat") }), ["cat", "cat"]);
    assert_eq!(hits(&mut d, &Query { wild: true, ..q("c?t") }), ["cat", "cat", "Cat"]);
    assert_eq!(hits(&mut d, &Query { wild: true, ..q("cat*") }), ["cat", "cat", "Catford"]);
    assert_eq!(hits(&mut d, &Query { pattern: true, ..q(r"\$\d+") }), ["$15", "$200"]);
    assert!(hits(&mut d, &q(" ")).is_empty() && hits(&mut d, &q("dog")).is_empty());
    assert!(d.find(0..1, &Query { pattern: true, ..q("(") }).unwrap_err().to_string().contains("bracket"));
}

#[test]
fn finds_over_a_line_end() {
    let mut d = doc();
    let f = d.find(0..1, &q("the cat went")).unwrap();
    assert_eq!(f.len(), 1);
    assert_eq!(f[0].hit, "the cat went");
    assert!(f[0].before.ends_with("and then ") && f[0].after.starts_with(" to Catford"));
    let [a, b] = f[0].rects[..] else { panic!("{:?}", f[0].rects) };
    assert!((a.y + a.h - 95.0).abs() < 2.0 && (b.y + b.h - 109.0).abs() < 2.0 && b.x < 73.0 && a.x > 200.0, "{a:?} {b:?}");
}

#[test]
fn replaces_one_or_all() {
    let mut d = doc();
    assert_eq!(d.replace(&q("the cat"), "a dog", Some((0, 0, 1))).unwrap(), 1);
    let t = poppler_text(&d.to_bytes().unwrap()).split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(t.contains("The cat sat on the mat and then a dog went"), "{t}");
    d.undo().unwrap();
    assert_eq!(d.replace(&Query { pattern: true, ..q(r"\$(\d+)") }, "$1 euros", None).unwrap(), 2);
    assert!(d.text(0).unwrap().replace('\n', " ").contains("15 euros or 200 euros"));
    assert_eq!(d.replace(&q("nothing like it"), "x", None).unwrap(), 0);
}

#[test]
fn a_replacement_keeps_lines_under_words() {
    let mut d = sample("report.pdf");
    let id = find(&mut d, 0, "important").id;
    let s = d.sheet(0, &[id], &[]).unwrap();
    let mut lines: Vec<NewLine> = s.lines.iter().map(|l| NewLine { x: l.x, y: l.y, pieces: l.runs.iter().map(|r| Piece { text: r.text.clone(), at: Some(r.at), ..Piece::default() }).collect(), ..NewLine::default() }).collect();
    lines[0].pieces[1].style.under = Some(true);
    d.set_lines(0, &[id], &Lines { lines, ..Lines::default() }).unwrap();
    assert_eq!(d.replace(&q("paragraph"), "section", None).unwrap(), 1);
    let id = find(&mut d, 0, "important").id;
    let s = d.sheet(0, &[id], &[]).unwrap();
    let r = s.lines[0].runs.iter().find(|r| r.text.contains("important")).unwrap();
    assert!(r.under.is_some() && r.text.trim() == "important", "{r:?}");
    assert!(d.text(0).unwrap().contains("important section about"));
}

#[test]
fn replaces_in_every_column_of_a_table() {
    let mut d = sample("report.pdf");
    for b in d.blocks(0).unwrap() { eprintln!("{} {:?} {:?}", b.id, b.rect, b.lines.iter().map(|l| l.text.clone()).collect::<Vec<_>>()); }
    assert_eq!(d.replace(&Query { pattern: true, ..q(r"\$(\d+)\.(\d\d)") }, "$1,$2 euros", None).unwrap(), 4);
    let all: String = d.blocks(0).unwrap().iter().flat_map(|b| b.lines.iter().map(|l| l.text.clone() + "|")).collect();
    for t in ["12,50 euros", "125,00 euros", "40,00 euros", "80,00 euros"] {
        assert!(all.contains(t), "{t} in {all}");
    }
}
#[test]
fn a_replaced_word_keeps_the_look_of_the_old_one() {
    for new in ["crimson", "pink", "reddish", "infrared"] {
        let mut d = sample("report.pdf");
        assert_eq!(d.replace(&Query { words: true, ..q("red") }, new, None).unwrap(), 1);
        let b = d.blocks(0).unwrap().into_iter().find(|b| b.lines.iter().any(|l| l.text.contains(new))).unwrap();
        let s = d.sheet(0, &[b.id], &[]).unwrap();
        let red: String = s.lines.iter().flat_map(|l| &l.runs).filter(|r| r.color[0] > 180 && r.color[2] < 100).map(|r| r.text.as_str()).collect();
        assert_eq!(red.trim(), format!("{new} words"));
    }
}

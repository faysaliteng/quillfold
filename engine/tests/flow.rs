//! Text that runs on from the box of one page into the box of another.
mod kit;
use kit::*;

/// Two pages with a paragraph each. The second page is turned, if asked for.
fn two(turn: i64) -> Vec<u8> {
    let mut m = Mk::new();
    m.page(&(text_at(72, 700, "One stands here") + &text_at(72, 686, "Two stands below it")), helv(), dictionary! {});
    let content = if turn == 90 { "BT /F1 12 Tf 0 1 -1 0 92 72 Tm (Three is over there) Tj ET\n".into() } else { text_at(72, 700, "Three is over there") };
    m.page(&content, dictionary! { "Font" => dictionary! { "F1" => dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Times-Bold", "Encoding" => "WinAnsiEncoding" } } }, dictionary! { "Rotate" => turn });
    m.done()
}
fn words(b: &BlockView) -> String {
    b.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join(" ")
}
fn poppler_page(bytes: &[u8], page: usize) -> String {
    let n = (page + 1).to_string();
    String::from_utf8_lossy(&tool("pdftotext", &["-layout", "-f", &n, "-l", &n], bytes, &["-"])).into()
}
fn sheet(d: &mut Doc, page: usize, word: &str) -> Sheet {
    let id = find(d, page, word).id;
    d.sheet(page, &[id], &[]).unwrap()
}
fn note(b: u32, i: usize) -> Option<String> {
    Some(format!("{{\"b\":{b},\"p\":0,\"i\":{i},\"a\":\"left\",\"w\":300,\"c\":[5,{}]}}", b - 1))
}
fn line(b: u32, i: usize, at: (usize, usize), text: &str) -> NewLine {
    NewLine { y: 14.0 * i as f32, note: note(b, i), pieces: vec![Piece { text: text.into(), at: Some(at), ..Piece::default() }], ..NewLine::default() }
}
fn frame(id: u32, page: usize, s: &Sheet, h: f32) -> FlowBox {
    FlowBox { flow: 5, id, nth: id - 1, page, x: s.origin.0, y: s.origin.1, w: 300.0, h, ids: vec![] }
}
/// Both boxes linked, with "Two" moved over to the second page.
fn moved(d: &mut Doc) -> Flow {
    let (a, b) = (sheet(d, 0, "One"), sheet(d, 1, "Three"));
    let first = FlowStep { page: 0, ids: vec![a.id], lines: Lines { lines: vec![line(1, 0, (0, 0), "One stands here")], ..Lines::default() }, from: vec![] };
    let second = FlowStep { page: 1, ids: vec![b.id], lines: Lines { lines: vec![line(2, 0, (2, 0), "Two stands below it"), line(2, 1, (0, 0), "Three is over there")], ..Lines::default() }, from: vec![(0, vec![a.id])] };
    Flow { flow: 5, add: None, steps: vec![first, second], boxes: vec![frame(1, 0, &a, 14.0), frame(2, 1, &b, 600.0)] }
}

#[test]
fn lines_move_to_the_next_page_with_their_look() {
    for turn in [0, 90] {
        let mut d = open(&two(turn));
        let f = moved(&mut d);
        d.flow_text(&f).unwrap();
        let bytes = d.to_bytes().unwrap();
        let (one, two) = (poppler_page(&bytes, 0), poppler_page(&bytes, 1));
        assert!(one.contains("One stands") && !one.contains("Two"), "{turn}: {one}");
        assert!(two.contains("Two stands below it") && two.contains("Three is over there"), "{turn}: {two}");
        let s = sheet(&mut d, 1, "Two");
        let runs: Vec<_> = s.lines.iter().flat_map(|l| &l.runs).collect();
        assert!(!runs[0].bold && runs[1].bold, "each keeps its own look: {runs:?}");
        assert!((runs[0].size - 12.0).abs() < 0.1 && s.angle.abs() < 0.5, "{turn}: {s:?}");
        // One step back, and everything is as it was.
        d.undo().unwrap();
        let old = d.to_bytes().unwrap();
        assert!(poppler_page(&old, 0).contains("Two stands") && !poppler_page(&old, 1).contains("Two"));
        assert!(d.flow_boxes(5).unwrap().is_empty());
    }
}

#[test]
fn boxes_are_remembered_even_when_empty() {
    let mut d = open(&two(0));
    let f = moved(&mut d);
    d.flow_text(&f).unwrap();
    let mut d = open(&d.to_bytes().unwrap());
    let b = d.flow_boxes(5).unwrap();
    assert_eq!(b.iter().map(|b| (b.id, b.page, b.ids.len())).collect::<Vec<_>>(), [(1, 0, 1), (2, 1, 1)]);
    assert!((b[1].x - 72.0).abs() < 0.2 && (b[1].y - 92.0).abs() < 0.2, "{b:?}");
    // A box that is deleted is no longer part of it.
    d.delete_things(1, &[], &b[1].ids).unwrap();
    assert_eq!(d.flow_boxes(5).unwrap().iter().map(|b| b.id).collect::<Vec<_>>(), [1]);
    d.undo().unwrap();
    assert_eq!(d.flow_boxes(5).unwrap().len(), 2);
    // Everything comes back to the first page.
    let (one, two) = (d.sheet(0, &b[0].ids, &[]).unwrap(), d.sheet(1, &b[1].ids, &[]).unwrap());
    let lines = vec![line(1, 0, (0, 0), "One stands here"), line(1, 1, (1, 0), "Two stands below it"), line(1, 2, (2, 0), "Three is over there")];
    let steps = vec![FlowStep { page: 1, ids: vec![two.id], ..FlowStep::default() }, FlowStep { page: 0, ids: vec![one.id], lines: Lines { lines, ..Lines::default() }, from: vec![(1, vec![two.id])] }];
    d.flow_text(&Flow { flow: 5, add: None, steps, boxes: b }).unwrap();
    let b = d.flow_boxes(5).unwrap();
    assert!(b[1].ids.is_empty() && b[1].page == 1, "{b:?}");
    let bytes = d.to_bytes().unwrap();
    assert!(poppler_page(&bytes, 0).contains("Three is over there") && poppler_page(&bytes, 1).trim().is_empty());
    // Another page in between does not confuse them.
    d.insert_blank(1).unwrap();
    assert_eq!(d.flow_boxes(5).unwrap()[1].page, 2);
}

#[test]
fn text_runs_on_to_a_new_page() {
    let mut d = open(&two(0));
    d.number_pages(&[0, 1], Numerals::RomanSmall, "", 1).unwrap();
    let a = sheet(&mut d, 0, "One");
    let steps = vec![
        FlowStep { page: 0, ids: vec![a.id], lines: Lines { lines: vec![line(1, 0, (0, 0), "One stands here")], ..Lines::default() }, from: vec![] },
        FlowStep { page: 1, ids: vec![], lines: Lines { origin: Some((72.0, 60.0)), lines: vec![line(2, 0, (1, 0), "Two stands below it")], ..Lines::default() }, from: vec![(0, vec![a.id])] },
    ];
    let boxes = vec![frame(1, 0, &a, 14.0), FlowBox { id: 2, nth: 1, page: 1, x: 72.0, y: 60.0, w: 300.0, h: 600.0, ..FlowBox::default() }];
    d.flow_text(&Flow { flow: 5, add: Some((1, 1)), steps, boxes }).unwrap();
    assert_eq!(d.page_count(), 3);
    assert_eq!(d.labels(), ["i", "", "ii"], "the other pages keep what they are called");
    let bytes = d.to_bytes().unwrap();
    assert!(!poppler_page(&bytes, 0).contains("Two") && poppler_page(&bytes, 1).contains("Two stands") && poppler_page(&bytes, 2).contains("Three"));
    let s = sheet(&mut d, 1, "Two");
    assert!((s.origin.0 - 72.0).abs() < 0.2 && (s.origin.1 - 60.0).abs() < 0.2, "{:?}", s.origin);
    d.undo().unwrap();
    assert_eq!(d.page_count(), 2);
    assert_eq!(d.labels(), ["i", "ii"]);
}

#[test]
fn boxes_that_need_each_other_are_refused_and_nothing_changes() {
    let mut d = open(&two(0));
    let before = d.to_bytes().unwrap();
    let mut f = moved(&mut d);
    let b = f.steps[1].ids.clone();
    f.steps[0].from = vec![(1, b)];
    assert!(d.flow_text(&f).is_err());
    assert_eq!(poppler_text(&before), poppler_text(&d.to_bytes().unwrap()));
    f.add = Some((9, 1));
    assert!(d.flow_text(&f).is_err());
}

#[test]
fn a_paragraph_that_grows_over_the_next_one_stays_apart_from_it() {
    // Both have the same distance from line to line, so that the new lines lie exactly on those of the other one.
    let text = [(700, "Apples stand in the first row"), (686, "next to the wall"), (658, "Pears stand behind them and"), (644, "like more light")];
    let mut d = open(&one(&text.iter().map(|t| text_at(72, t.0, t.1)).collect::<String>(), dictionary! {}));
    let id = find(&mut d, 0, "Apples").id;
    let old = |i: usize, t: &str| NewLine { y: 14.0 * i as f32, pieces: vec![Piece { text: t.into(), at: Some((i, 0)), ..Piece::default() }], ..NewLine::default() };
    let new = |i: usize, t: &str| NewLine { y: 14.0 * i as f32, pieces: vec![Piece { text: t.into(), like: Some((1, 0)), ..Piece::default() }], ..NewLine::default() };
    let lines = vec![old(0, text[0].1), old(1, text[1].1), new(2, "that was built long ago"), new(3, "and keeps them warm at"), new(4, "night until the summer")];
    d.set_lines(0, &[id], &Lines { lines, ..Lines::default() }).unwrap();
    let all = d.blocks(0).unwrap();
    let seen: Vec<(usize, bool)> = all.iter().map(|b| (b.lines.len(), words(b).starts_with("Apples") && words(b).contains("summer") && !words(b).contains("Pears"))).collect();
    assert_eq!(seen, [(5, true), (2, false)], "{all:?}");
    assert!(words(&all[1]).contains("Pears stand behind them and") && words(&all[1]).contains("like more light"), "{all:?}");
}

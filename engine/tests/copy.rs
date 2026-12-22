//! Copying text boxes, on one page, to another page and into another document.
mod kit;
use kit::*;

const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];

/// The page as two programs draw it, after saving.
fn both(d: &mut Doc) -> [Pic; 2] {
    let b = d.to_bytes().unwrap();
    [poppler(&b, 0), engine_pic(&mut open(&b), 0)]
}

/// Where another program sees the words of the first page.
fn places(b: &[u8]) -> Vec<(f32, f32)> {
    let out = tool("pdftotext", &["-l", "1", "-bbox"], b, &["-"]);
    let of = |l: &str, k: &str| l.split_once(k)?.1.split('"').nth(1)?.parse::<f32>().ok();
    String::from_utf8_lossy(&out).lines().filter_map(|l| Some((of(l, "xMin")?, of(l, "yMin")?))).collect()
}
fn words(b: &BlockView) -> String {
    b.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join(" ")
}
fn sheet(d: &mut Doc, page: usize, word: &str) -> Sheet {
    let id = find(d, page, word).id;
    d.sheet(page, &[id], &[]).unwrap()
}
fn fonts(d: &mut Doc) -> usize {
    load(&d.to_bytes().unwrap()).objects.values().filter(|o| o.as_dict().is_ok_and(|x| x.has_type(b"Font"))).count()
}
fn runs(s: &Sheet) -> Vec<(String, f32, bool, [u32; 4])> {
    s.lines.iter().flat_map(|l| l.runs.iter().map(|r| (r.text.clone(), (r.size * 10.0).round() / 10.0, r.bold, r.color))).collect()
}
/// The same words with the same look, and lines in the same places, but for a shift. `places` says where the words are:
/// PDFium itself reads the blanks of a turned page a little wider than they are.
fn alike(a: &Sheet, b: &Sheet, dx: f32, dy: f32) {
    assert_eq!(runs(a), runs(b));
    assert!((a.origin.0 + dx - b.origin.0).abs() < 0.3 && (a.origin.1 + dy - b.origin.1).abs() < 0.3 && (a.angle - b.angle).abs() < 0.5, "{:?} {:?}", a.origin, b.origin);
    for (p, q) in a.lines.iter().zip(&b.lines) {
        assert!((p.x - q.x).abs() < 0.3 && (p.y - q.y).abs() < 0.3, "{p:?}\n{q:?}");
    }
}

#[test]
fn text_is_pasted_beside_the_original() {
    let mut d = sample("report.pdf");
    let pages = d.page_count();
    let before = fonts(&mut d);
    let old = d.blocks(0).unwrap();
    let b = old.iter().find(|b| words(b).contains("important")).unwrap().clone();
    let there = places(&d.to_bytes().unwrap());
    let s = d.sheet(0, &[b.id], &[]).unwrap();
    let c = d.copy_objects(0, &[], &[b.id]).unwrap();
    // So close that its lines lie between those of the original.
    let dy = 12.0;
    d.paste(0, &c, 9.0, dy).unwrap();
    let new = d.blocks(0).unwrap();
    assert_eq!((new.len(), d.page_count()), (old.len() + 1, pages));
    let made = new.iter().find(|x| words(x) == words(&b) && (x.rect.y - b.rect.y - dy).abs() < 1.0).unwrap().id;
    alike(&s, &d.sheet(0, &[made], &[]).unwrap(), 9.0, dy);
    assert_eq!(fonts(&mut d), before, "its fonts are not taken a second time");
    d.undo().unwrap();
    assert_eq!(d.blocks(0).unwrap().len(), old.len());
    // Where nothing is in the way another program finds each word just as far away.
    d.paste(0, &c, 9.0, 400.0).unwrap();
    let start = words(&b).split_whitespace().take(3).collect::<Vec<_>>().join(" ");
    assert_eq!(poppler_text(&d.to_bytes().unwrap()).matches(&start).count(), 2);
    let here = places(&d.to_bytes().unwrap());
    let inside: Vec<_> = there.iter().filter(|p| p.1 > b.rect.y - 3.0 && p.1 < b.rect.y + b.rect.h - 3.0).collect();
    assert!(inside.len() > 20);
    for p in inside {
        assert!(here.iter().any(|q| (q.0 - p.0 - 9.0).abs() < 0.1 && (q.1 - p.1 - 400.0).abs() < 0.1), "{p:?} {here:?}");
    }
}

#[test]
fn text_goes_into_another_document_with_its_fonts() {
    // Also from a page that is turned, onto one that is turned another way.
    for (from, to) in [(0, 0), (90, 0), (0, 270)] {
        let mut m = Mk::new();
        let content = if from == 90 { "BT 1 0 0 rg /F1 14 Tf 0 1 -1 0 100 72 Tm (Words to take along) Tj ET\n".to_string() } else { format!("1 0 0 rg {}", text_at(72, 692, "Words to take along")) };
        m.page(&content, dictionary! { "Font" => dictionary! { "F1" => dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Times-BoldItalic", "Encoding" => "WinAnsiEncoding" } } }, dictionary! { "Rotate" => from });
        let mut a = open(&m.done());
        let s = sheet(&mut a, 0, "Words");
        let there = places(&a.to_bytes().unwrap());
        let c = a.copy_objects(0, &[], &[s.id]).unwrap();
        // It is there even when the original is gone.
        a.delete_things(0, &[], &[s.id]).unwrap();
        let mut b = open(&one("0 0 1 rg 300 300 50 50 re f", dictionary! { "Rotate" => to }));
        b.paste(0, &c, 5.0, 40.0).unwrap();
        let mut b = open(&b.to_bytes().unwrap());
        assert_eq!(b.page_count(), 1);
        let here = places(&b.to_bytes().unwrap());
        assert!(here.len() == 4 && here.iter().zip(&there).all(|(p, q)| (p.0 - q.0 - 5.0).abs() < 0.05 && (p.1 - q.1 - 40.0).abs() < 0.05), "{here:?} {there:?}");
        alike(&s, &sheet(&mut b, 0, "Words"), 5.0, 40.0);
        let f = load(&b.to_bytes().unwrap());
        assert_eq!(f.objects.values().filter(|o| o.as_dict().is_ok_and(|x| x.has_type(b"Page"))).count(), 1, "nothing of the borrowed page stays");
        assert!(poppler_text(&b.to_bytes().unwrap()).contains("Words to take along"));
        assert!(both(&mut b).iter().all(|p| (0..p.w).any(|x| (0..p.h).any(|y| like(p.at(x as f32, y as f32), RED)))), "{from} {to}");
    }
}

#[test]
fn a_pasted_box_is_a_box_of_its_own() {
    let mut d = open(&one("", dictionary! {}));
    let note = |i: usize| Some(format!("{{\"b\":7,\"p\":{i},\"i\":{i},\"a\":\"left\",\"w\":200,\"m\":\"bullet\",\"l\":18,\"c\":[5,0]}}"));
    let line = |i: usize, t: &str| NewLine { x: 18.0, y: 16.0 * i as f32, note: note(i), pieces: vec![Piece { text: t.into(), ..Piece::default() }], mark: vec![Piece { text: "•".into(), ..Piece::default() }], mark_x: 0.0, ..NewLine::default() };
    d.set_lines(0, &[], &Lines { origin: Some((100.0, 100.0)), lines: vec![line(0, "Apples"), line(1, "Pears")], ..Lines::default() }).unwrap();
    let ids: Vec<usize> = d.blocks(0).unwrap().iter().map(|b| b.id).collect();
    let shape = Shape { kind: "rect".into(), points: vec![(90., 80.), (200., 80.), (90., 130.)], fill: None, border: Some(BLUE), width: 1.0, ..Shape::default() };
    d.add_shape(0, &shape, 1.0).unwrap();
    let c = d.copy_objects(0, &[0], &ids).unwrap();
    d.paste(0, &c, 0.0, 200.0).unwrap();
    let all = d.blocks(0).unwrap();
    let new: Vec<usize> = all.iter().filter(|b| b.rect.y > 250.0).map(|b| b.id).collect();
    assert_eq!(new.len(), ids.len(), "{all:?}");
    let s = d.sheet(0, &new, &[]).unwrap();
    let id = |n: &str| serde_json::from_str::<serde_json::Value>(n).unwrap()["b"].as_u64().unwrap();
    let boxes: Vec<u64> = s.lines.iter().map(|l| id(l.note.as_ref().unwrap())).collect();
    assert!(boxes.len() == 2 && boxes[0] == boxes[1] && boxes[0] != 7, "{boxes:?}");
    assert!(s.lines.iter().all(|l| !l.note.as_ref().unwrap().contains("\"c\"") && l.mark.iter().map(|m| m.text.as_str()).collect::<String>() == "•"), "{s:?}");
    assert_eq!(d.objects(0).unwrap().len(), 2);
    // The drawing and the words are one step.
    d.undo().unwrap();
    assert!(d.objects(0).unwrap().len() == 1 && d.blocks(0).unwrap().len() == ids.len());
}

mod common;
use common::*;
use engine::*;

fn images(d: &mut Doc) -> Vec<ObjView> {
    d.objects(0).unwrap().into_iter().filter(|o| o.kind == "image").collect()
}
/// Differing pixels outside the areas, at 2 pixels per point.
fn changed(a: &(u32, u32, Vec<u8>), b: &(u32, u32, Vec<u8>), not: &[Rect]) -> usize {
    assert_eq!((a.0, a.1), (b.0, b.1));
    (0..(a.0 * a.1) as usize)
        .filter(|&i| {
            let (x, y) = ((i as u32 % a.0) as f32 / 2.0, (i as u32 / a.0) as f32 / 2.0);
            !not.iter().any(|r| x > r.x - 2.0 && x < r.x + r.w + 2.0 && y > r.y - 2.0 && y < r.y + r.h + 2.0) && (0..3).any(|k| a.2[i * 4 + k].abs_diff(b.2[i * 4 + k]) > 24)
        })
        .count()
}
fn pic(d: &mut Doc) -> (u32, u32, Vec<u8>) {
    d.render(0, 2.0, None).unwrap()
}
fn at(p: &(u32, u32, Vec<u8>), x: f32, y: f32) -> [u8; 3] {
    let i = ((y * 2.0) as usize * p.0 as usize + (x * 2.0) as usize) * 4;
    [p.2[i], p.2[i + 1], p.2[i + 2]]
}
/// Everything in the file, unpacked.
fn raw(d: &mut Doc) -> Vec<u8> {
    let b = d.to_bytes().unwrap();
    let mut f = lopdf::Document::load_mem(&b).unwrap();
    f.decompress();
    let mut out = vec![];
    f.save_to(&mut out).unwrap();
    out.extend(b);
    out
}
fn has(b: &[u8], s: &str) -> bool {
    let wide: Vec<u8> = s.encode_utf16().flat_map(u16::to_be_bytes).collect();
    let hex = |b: &[u8]| b.iter().map(|x| format!("{x:02X}")).collect::<String>().into_bytes();
    [s.as_bytes().to_vec(), wide.clone(), hex(s.as_bytes()), hex(&wide)].iter().any(|n| b.windows(n.len()).any(|w| w.eq_ignore_ascii_case(n)))
}

#[test]
fn lists_what_can_be_seen() {
    let mut d = sample("pictures.pdf");
    let i = images(&mut d);
    assert_eq!(i.len(), 3, "{i:#?}");
    // The round one is cropped to a square.
    assert!((i[1].rect.w - i[1].rect.h).abs() < 1.0 || (i[2].rect.w - i[2].rect.h).abs() < 1.0, "{i:#?}");
}

#[test]
fn moves_and_deletes_every_object_without_harm() {
    let mut d = sample("pictures.pdf");
    let before = pic(&mut d);
    let all = d.objects(0).unwrap();
    assert!(all.len() >= 6, "{all:#?}");
    for o in &all {
        let to = Rect { x: o.rect.x + 30.0, y: o.rect.y + 40.0, ..o.rect };
        d.move_object(0, o.id, to).unwrap_or_else(|e| panic!("{o:?}: {e}"));
        let mut e = round(&mut d);
        assert_eq!(changed(&before, &pic(&mut e), &[o.rect, to]), 0, "{o:?}");
        let now = e.objects(0).unwrap().into_iter().find(|q| q.id == o.id).unwrap();
        assert!((now.rect.x - to.x).abs() < 0.5 && (now.rect.y - to.y).abs() < 0.5, "{now:?}");
        d.undo().unwrap();
        d.delete_object(0, o.id).unwrap_or_else(|e| panic!("{o:?}: {e}"));
        assert_eq!(changed(&before, &pic(&mut d), &[o.rect]), 0, "{o:?}");
        d.undo().unwrap();
    }
    assert_eq!(changed(&before, &pic(&mut d), &[]), 0);
}

#[test]
fn a_moved_picture_looks_the_same() {
    let mut d = sample("pictures.pdf");
    let photo = images(&mut d).into_iter().find(|i| i.rect.w > 200.0).unwrap();
    let a = pic(&mut d);
    d.move_object(0, photo.id, Rect { x: photo.rect.x, y: photo.rect.y + 380.0, ..photo.rect }).unwrap();
    let b = pic(&mut d);
    for (x, y) in [(10.0, 10.0), (100.0, 60.0), (30.0, 150.0)] {
        let (x, y) = (photo.rect.x + x, photo.rect.y + y);
        let (p, q) = (at(&a, x, y), at(&b, x, y + 380.0));
        assert!((0..3).all(|k| p[k].abs_diff(q[k]) < 12), "{p:?} {q:?}");
    }
}

#[test]
fn adds_a_picture_and_leaves_the_rest() {
    for name in ["pictures.pdf", "report.pdf", "form.pdf"] {
        let mut d = sample(name);
        let before = pic(&mut d);
        let png = d.page_png(0, 30.0).unwrap();
        let r = d.add_image(0, &png, Rect { x: 300.0, y: 500.0, w: 80.0, h: 0.0 }).unwrap();
        let mut d = round(&mut d);
        assert_eq!(changed(&before, &pic(&mut d), &[r]), 0, "{name}");
        assert!(changed(&before, &pic(&mut d), &[]) > 100);
    }
}

#[test]
fn redacts_words_and_keeps_their_neighbours() {
    let mut d = sample("pictures.pdf");
    let before = pic(&mut d);
    let hit = d.search("4711").unwrap()[0].clone();
    let area = hit.rects[0];
    d.redact(0, &[area]).unwrap();
    let mut e = round(&mut d);
    let t = e.text(0).unwrap();
    assert!(!t.contains("4711") && t.contains("Secret number") && t.contains("and public number 1234"), "{t}");
    // Letters behind the area may be rounded to the pixel beside, and nothing else may change.
    assert_eq!(changed(&before, &pic(&mut e), &[Rect { y: area.y - 4.0, w: 300.0, h: area.h + 8.0, ..area }]), 0);
    assert!(changed(&before, &pic(&mut e), &[area]) < 500);
    assert_eq!(at(&pic(&mut e), area.x + area.w / 2.0, area.y + area.h / 2.0), [0, 0, 0]);
    assert!(!has(&raw(&mut d), "4711"));
    d.undo().unwrap();
    assert!(d.text(0).unwrap().contains("4711"));
}

#[test]
fn redacts_bengali() {
    let mut d = sample("pictures.pdf");
    let before = pic(&mut d);
    let b = find(&mut d, 0, "একটি");
    let area = Rect { w: b.rect.w * 0.4, ..b.rect };
    d.redact(0, &[area]).unwrap();
    let mut e = round(&mut d);
    let t = e.text(0).unwrap();
    assert!(!t.contains("বাংলা") && t.contains("বাক্য"), "{t}");
    assert!(changed(&before, &pic(&mut e), &[Rect { w: area.w + 14.0, ..area }]) < 30);
    let r = raw(&mut d);
    assert!(!has(&r, "বাংলা ভাষায় লেখা একটি বাক্য।") && !has(&r, "বাংলা"));
}

#[test]
fn redacts_parts_of_pictures() {
    let mut d = sample("pictures.pdf");
    let before = pic(&mut d);
    let all = images(&mut d);
    // Covers the corner of the photo and part of the transparent picture over it.
    let photo = all.iter().find(|i| i.rect.w > 200.0).unwrap().rect;
    let area = Rect { x: photo.x + 100.0, y: photo.y + 60.0, w: 90.0, h: 60.0 };
    d.redact(0, &[area]).unwrap();
    let mut e = round(&mut d);
    let after = pic(&mut e);
    assert_eq!(changed(&before, &after, &[area]), 0);
    // Even without the black box on top, nothing is left below it.
    let mut n = 0;
    for o in e.objects(0).unwrap().iter().rev().filter(|o| o.kind == "path" && (o.rect.w - area.w).abs() < 1.0 && (o.rect.h - area.h).abs() < 1.0) {
        e.delete_object(0, o.id).unwrap();
        n += 1;
    }
    assert_eq!(n, 1);
    assert_eq!(at(&pic(&mut e), area.x + 45.0, area.y + 30.0), [0, 0, 0]);
    let r = raw(&mut d);
    assert!(!has(&r, "Hidden words"), "the description of the photo is still there");
}

#[test]
fn redacts_links_and_whole_pages() {
    let mut d = sample("pictures.pdf");
    assert!(has(&raw(&mut d), "private-link"));
    let (w, h) = d.info().pages[0];
    d.redact(0, &[Rect { x: 0.0, y: 0.0, w, h }]).unwrap();
    let mut e = round(&mut d);
    assert_eq!(e.text(0).unwrap().trim(), "");
    assert!(images(&mut e).is_empty());
    let r = raw(&mut d);
    for s in ["private-link", "Hidden words", "Secret number", "বাংলা"] {
        assert!(!has(&r, s), "{s}");
    }
    let mut f = lopdf::Document::load_mem(&d.to_bytes().unwrap()).unwrap();
    assert!(!f.objects.values_mut().any(|o| o.as_stream().is_ok_and(|s| s.dict.get(b"Subtype").is_ok_and(|n| n.as_name().unwrap() == b"Image"))));
}

#[test]
fn redacts_form_fields() {
    let mut d = sample("form.pdf");
    let f = d.fields(0).unwrap().into_iter().find(|f| f.kind == "text").unwrap();
    d.set_field(0, f.id, "Jane Secretperson").unwrap();
    assert!(has(&raw(&mut d), "Jane Secretperson"));
    let n = d.fields(0).unwrap().len();
    d.redact(0, &[f.rect]).unwrap();
    assert!(!has(&raw(&mut d), "Jane Secretperson"));
    let mut e = round(&mut d);
    assert_eq!(e.fields(0).unwrap().len(), n - 1);
}

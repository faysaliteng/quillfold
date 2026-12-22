//! Bookmarks, links, attachments, stamps, shapes, measuring, text boxes, proof marks, reports and comparing.
mod kit;
use kit::*;

const RED: [u8; 3] = [200, 30, 30];

/// Two pages of text. The second lies on its side and has a crop box that does not start at 0,0.
fn sample() -> Vec<u8> {
    let mut m = Mk::new();
    m.page(&(text_at(72, 700, "First page of the sample") + &text_at(72, 600, "See https://example.org/one and mail me@example.org today")), helv(), dictionary! {});
    m.page(&text_at(100, 400, "Second page"), helv(), dictionary! { "CropBox" => ints(&[50, 60, 550, 760]), "Rotate" => 90 });
    m.page(&text_at(72, 700, "Third page"), helv(), dictionary! {});
    m.done()
}
/// Saves, opens again, and lets poppler look for damage.
fn again(d: &mut Doc) -> (Vec<u8>, Doc) {
    let b = d.to_bytes().unwrap();
    tool("pdfinfo", &["-struct-text"], &b, &[]);
    let d = open(&b);
    (b, d)
}
/// The page looks the same as before outside of an area, for the engine and for poppler.
fn same_elsewhere(before: &[u8], after: &[u8], page: usize, but: Rect) {
    let (a, b) = (poppler(before, page), poppler(after, page));
    assert_eq!((a.w, a.h), (b.w, b.h));
    for y in 0..a.h {
        for x in 0..a.w {
            let (x, y) = (x as f32, y as f32);
            let inside = x >= but.x - 2.0 && y >= but.y - 2.0 && x <= but.x + but.w + 2.0 && y <= but.y + but.h + 2.0;
            assert!(inside || a.at(x, y) == b.at(x, y), "page {page} changed at {x}, {y}");
        }
    }
}
fn titles(b: &[Bookmark]) -> String {
    b.iter().map(|b| if b.kids.is_empty() { b.title.clone() } else { format!("{}({})", b.title, titles(&b.kids)) }).collect::<Vec<_>>().join(" ")
}

#[test]
fn bookmarks_are_added_moved_and_removed() {
    let mut d = open(&sample());
    assert!(d.bookmarks().unwrap().is_empty());
    d.add_bookmark(&[], 0, "One", Place { page: 0, y: Some(92.0) }).unwrap();
    d.add_bookmark(&[], 1, "Two  \n Ünï", Place { page: 1, y: Some(120.0) }).unwrap();
    d.add_bookmark(&[1], 0, "Below", Place { page: 2, y: None }).unwrap();
    assert!(d.add_bookmark(&[], 0, "  ", Place { page: 0, y: None }).is_err());
    assert!(d.add_bookmark(&[], 0, "x", Place { page: 9, y: None }).is_err());
    let (b, mut e) = again(&mut d);
    let all = e.bookmarks().unwrap();
    assert_eq!(titles(&all), "One Two Ünï(Below)");
    assert_eq!((all[0].page, all[1].page, all[1].kids[0].page, all[1].open), (Some(0), Some(1), Some(2), true));
    assert!((e.bookmark_place(&[0]).unwrap().unwrap().y.unwrap() - 92.0).abs() < 0.5);
    // Also on the page that is turned.
    assert!((e.bookmark_place(&[1]).unwrap().unwrap().y.unwrap() - 120.0).abs() < 0.5);
    let f = load(&b);
    let toc = f.get_toc().unwrap().toc;
    assert_eq!(toc.iter().map(|t| (t.level, t.page)).collect::<Vec<_>>(), [(1, 1), (1, 2), (2, 3)]);

    e.move_bookmark(&[1, 0], &[], 0).unwrap();
    assert_eq!(titles(&e.bookmarks().unwrap()), "Below One Two Ünï");
    e.move_bookmark(&[0], &[2], 0).unwrap();
    e.rename_bookmark(&[1], "Zwei").unwrap();
    assert_eq!(titles(&e.bookmarks().unwrap()), "One Zwei(Below)");
    assert!(e.move_bookmark(&[1], &[1, 0], 0).is_err());
    e.aim_bookmark(&[1, 0], Place { page: 0, y: Some(10.0) }).unwrap();
    assert_eq!(e.bookmarks().unwrap()[1].kids[0].page, Some(0));
    e.delete_bookmark(&[1], false).unwrap();
    assert_eq!(titles(&e.bookmarks().unwrap()), "One Below");
    e.undo().unwrap();
    assert_eq!(titles(&e.bookmarks().unwrap()), "One Zwei(Below)");
    e.delete_bookmark(&[1], true).unwrap();
    e.delete_bookmark(&[0], true).unwrap();
    let (b, mut e) = again(&mut e);
    assert!(e.bookmarks().unwrap().is_empty() && !load(&b).catalog().unwrap().has(b"Outlines"));
}

#[test]
fn headings_become_bookmarks() {
    let mut m = Mk::new();
    let line = |size: i32, y: i32, s: &str| format!("BT /F1 {size} Tf 72 {y} Td ({s}) Tj ET\n");
    let body = |y: i32| (0..4).map(|i| line(11, y - 14 * i, "Plain words that fill the page with ordinary text for a while")).collect::<String>();
    m.page(&(line(24, 720, "Chapter one") + &body(680) + &line(16, 560, "A part of it") + &body(530)), helv(), dictionary! {});
    m.page(&(line(16, 720, "Another part") + &body(680) + &line(24, 560, "Chapter two") + &body(530)), helv(), dictionary! {});
    let mut d = open(&m.done());
    let all: Vec<Passage> = (0..2).flat_map(|i| d.passages(i).unwrap()).collect();
    let found = headings(&all);
    assert_eq!(found.iter().map(|h| (h.title.as_str(), h.level, h.page)).collect::<Vec<_>>(), [("Chapter one", 0, 0), ("A part of it", 1, 0), ("Another part", 1, 1), ("Chapter two", 0, 1)]);
    d.add_bookmark(&[], 0, "Old", Place { page: 0, y: None }).unwrap();
    d.make_bookmarks(&found, false).unwrap();
    let (_, mut e) = again(&mut d);
    assert_eq!(titles(&e.bookmarks().unwrap()), "Old Chapter one(A part of it Another part) Chapter two");
    e.make_bookmarks(&found, true).unwrap();
    assert_eq!(titles(&e.bookmarks().unwrap()), "Chapter one(A part of it Another part) Chapter two");
}

#[test]
fn links_are_added_changed_and_removed() {
    let before = sample();
    let mut d = open(&before);
    let area = r(72.0, 80.0, 140.0, 14.0);
    d.add_link(0, &[area], &Target::Web { url: "example.org/a b".replace(' ', "%20") }).unwrap();
    d.add_link(1, &[r(30.0, 40.0, 50.0, 10.0), r(30.0, 52.0, 20.0, 10.0)], &Target::Page(Place { page: 2, y: Some(80.0) })).unwrap();
    let (b, mut e) = again(&mut d);
    let l = e.links(0).unwrap();
    assert_eq!((l.len(), &l[0].to), (1, &Target::Web { url: "https://example.org/a%20b".into() }));
    assert!(close(l[0].rect, area, 0.1));
    let l = e.links(1).unwrap();
    assert!(close(l[0].rect, r(30.0, 40.0, 50.0, 22.0), 0.1) && l[0].parts.len() == 2 && close(l[0].parts[1], r(30.0, 52.0, 20.0, 10.0), 0.1), "{l:?}");
    assert!((e.link_place(1, 0).unwrap().unwrap().y.unwrap() - 80.0).abs() < 0.5);
    // Links are not drawn.
    for p in 0..2 {
        same_elsewhere(&before, &b, p, Rect::default());
    }
    e.set_link(1, 0, &Target::Web { url: "me@example.org".into() }).unwrap();
    assert_eq!(e.links(1).unwrap()[0].to, Target::Web { url: "mailto:me@example.org".into() });
    e.move_link(1, 0, r(5.0, 6.0, 70.0, 80.0)).unwrap();
    assert!(close(e.links(1).unwrap()[0].rect, r(5.0, 6.0, 70.0, 80.0), 0.1) && e.links(1).unwrap()[0].parts.len() == 1);
    e.delete_link(1, 0).unwrap();
    assert!(e.links(1).unwrap().is_empty());
    assert_eq!(e.delete_web_links(&[0, 1, 2]).unwrap(), 1);
    assert!(e.links(0).unwrap().is_empty() && e.delete_web_links(&[0]).is_err());
    e.undo().unwrap();
    assert_eq!(e.links(0).unwrap().len(), 1);
}

#[test]
fn web_addresses_are_found_and_checked() {
    let mut d = open(&sample());
    let found: Vec<_> = (0..3).map(|i| (i, d.addresses_in_text(i).unwrap())).collect();
    assert_eq!(found[0].1.iter().map(|a| a.url.as_str()).collect::<Vec<_>>(), ["https://example.org/one", "mailto:me@example.org"]);
    assert_eq!(d.link_addresses(&found).unwrap(), 2);
    let (_, mut e) = again(&mut d);
    assert_eq!(e.links(0).unwrap().len(), 2);
    assert!(e.links(0).unwrap()[0].rect.y > 170.0 && e.links(0).unwrap()[0].rect.y < 200.0);
    assert!(e.addresses_in_text(0).unwrap().is_empty());
    for (typed, full) in [("example.org", "https://example.org"), ("HTTP://a.b/c?d=1", "http://a.b/c?d=1"), ("localhost:80/x", "https://localhost:80/x"), ("a@b.c", "mailto:a@b.c"), ("https://ä.de", "https://%C3%A4.de")] {
        assert_eq!(web_address(typed).unwrap(), full);
    }
    for bad in ["", "javascript:alert(1)", "file:///etc/passwd", "https://", "vbscript:x", "http://a b", "data:text/html,x", "smb://x/y", "https://a\"b", "ms-word:x"] {
        assert!(web_address(bad).is_err(), "{bad}");
    }
}

#[test]
fn files_are_attached() {
    let before = sample();
    let mut d = open(&before);
    d.add_attachment("b.txt", b"second", "A note").unwrap();
    d.add_attachment("a run.exe", &[1, 2, 3], "").unwrap();
    d.pin_attachment(1, (100.0, 120.0), "plan.csv", b"1,2", "See this").unwrap();
    let (b, mut e) = again(&mut d);
    let all = e.attachments().unwrap();
    assert_eq!(all.len(), 3);
    let of = |n: &str| all.iter().find(|a| a.name == n).unwrap().clone();
    assert_eq!((of("b.txt").note.as_str(), of("b.txt").size, of("b.txt").program), ("A note", Some(6), false));
    assert!(of("a run.exe").program && of("plan.csv").page == Some(1));
    assert_eq!(e.attachment(of("plan.csv").id).unwrap().0, b"1,2");
    assert_eq!(e.attachment(of("a run.exe").id).unwrap(), (vec![1, 2, 3], true));
    let pdf = String::from_utf8(tool("pdfdetach", &["-list"], &b, &[])).unwrap();
    assert!(pdf.contains("b.txt") && pdf.contains("a run.exe") && pdf.contains("plan.csv"), "{pdf}");
    let clip = r(93.0, 110.0, 14.0, 20.0);
    same_elsewhere(&before, &b, 1, clip);
    for pic in [poppler(&b, 1), engine_pic(&mut e, 1)] {
        assert!(pic.count(clip, [25, 90, 115]) > 10);
    }
    let a = &e.annots(1).unwrap()[0];
    assert!(a.kind == "file" && close(a.rect, clip, 0.6), "{a:?}");
    e.delete_attachment(of("b.txt").id).unwrap();
    let left = e.attachments().unwrap();
    assert_eq!(left.len(), 2);
    let pinned = left.iter().find(|a| a.page.is_some()).unwrap().id;
    e.delete_attachment(pinned).unwrap();
    assert!(e.annots(1).unwrap().is_empty());
    let (b, mut e) = again(&mut e);
    assert_eq!(e.attachments().unwrap().len(), 1);
    assert!(leaks(&b, "plan.csv").is_empty());
}

#[test]
fn stamps_and_ticks_stand_upright_where_they_were_put() {
    let before = sample();
    for page in 0..2 {
        let mut d = open(&before);
        let s = Seal { title: "Approved".into(), line: "By A. Person, 22 Dec 2026".into(), color: [30, 130, 60], look: SealLook::Frame };
        let at = d.add_stamp(page, (200.0, 200.0), &s).unwrap();
        assert!((at.x + at.w / 2.0 - 200.0).abs() < 1.0 && at.w > at.h);
        let (b, mut e) = again(&mut d);
        same_elsewhere(&before, &b, page, at);
        let a = e.annots(page).unwrap();
        assert!(a[0].kind == "stamp" && close(a[0].rect, at, 0.6) && a[0].movable, "{a:?} {at:?}");
        for pic in [poppler(&b, page), engine_pic(&mut e, page)] {
            // The frame runs along the top and the bottom.
            assert!(pic.count(r(at.x, at.y, at.w, 4.0), [30, 130, 60]) as f32 > at.w * 0.8);
            assert!(pic.count(r(at.x, at.y + at.h - 4.0, at.w, 4.0), [30, 130, 60]) as f32 > at.w * 0.8);
        }
        assert!(poppler_text(&b).contains("Second page"));
        e.move_annot(page, 0, r(at.x + 50.0, at.y + 10.0, at.w / 2.0, at.h / 2.0)).unwrap();
        let (b, mut e) = again(&mut e);
        let to = r(at.x + 50.0, at.y + 10.0, at.w / 2.0, at.h / 2.0);
        same_elsewhere(&before, &b, page, to);
        assert!(close(e.annots(page).unwrap()[0].rect, to, 0.6));
        e.delete_annot(page, 0).unwrap();
        let (b, mut e) = again(&mut e);
        same_elsewhere(&before, &b, page, Rect::default());
        for t in ["check", "checks", "cross", "dot", "ring", "dash", "plus", "triangle", "star", "question"] {
            let tick: Tick = serde_json::from_value(t.into()).unwrap();
            let at = e.add_tick(page, (300.0, 300.0), tick, 30.0, RED).unwrap();
            let (b, mut f) = again(&mut e);
            same_elsewhere(&before, &b, page, at);
            assert!(poppler(&b, page).count(at, RED) > 20 && engine_pic(&mut f, page).count(at, RED) > 20, "{t}");
            e.undo().unwrap();
        }
    }
}

#[test]
fn picture_stamps_keep_their_shape() {
    let before = sample();
    let mut png = std::io::Cursor::new(vec![]);
    // Red on the left, blue on the right.
    image::RgbaImage::from_fn(40, 20, |x, _| image::Rgba(if x < 20 { [220, 20, 20, 255] } else { [20, 20, 220, 255] })).write_to(&mut png, image::ImageFormat::Png).unwrap();
    let (small, w, h) = stamp_picture(png.get_ref()).unwrap();
    assert_eq!((w, h), (40, 20));
    for page in 0..2 {
        let mut d = open(&before);
        let at = d.add_picture_stamp(page, (200.0, 200.0), 100.0, &small).unwrap();
        assert!(close(at, r(150.0, 175.0, 100.0, 50.0), 0.1));
        let (b, mut e) = again(&mut d);
        same_elsewhere(&before, &b, page, at);
        for pic in [poppler(&b, page), engine_pic(&mut e, page)] {
            assert!(pic.count(r(152.0, 177.0, 46.0, 46.0), [220, 20, 20]) > 1900 && pic.count(r(202.0, 177.0, 46.0, 46.0), [20, 20, 220]) > 1900);
        }
    }
}

fn scale(paper: f32, pu: &str, real: f32, ru: &str) -> Scale {
    Scale { paper, paper_unit: pu.into(), real, real_unit: ru.into() }
}

#[test]
fn measurements_say_the_right_value() {
    let before = sample();
    for page in 0..2 {
        let mut d = open(&before);
        let new = |extent, points: &[(f32, f32)], scale| Measurement { extent, points: points.to_vec(), color: RED, width: 2.0, scale };
        // Two inches at 1 cm for 1 m are 5.08 m.
        assert_eq!(d.add_measurement(page, &new(Extent::Distance, &[(100.0, 100.0), (244.0, 100.0)], scale(1.0, "cm", 1.0, "m"))).unwrap(), "5.08 m");
        assert_eq!(d.add_measurement(page, &new(Extent::Path, &[(100.0, 150.0), (172.0, 150.0), (172.0, 222.0)], scale(1.0, "in", 1.0, "in"))).unwrap(), "2.00 in");
        assert_eq!(d.add_measurement(page, &new(Extent::Area, &[(200.0, 200.0), (344.0, 200.0), (344.0, 272.0), (200.0, 272.0)], scale(1.0, "in", 10.0, "ft"))).unwrap(), "200.00 ft\u{b2}");
        assert!(d.add_measurement(page, &new(Extent::Distance, &[(1.0, 1.0), (50.0, 50.0)], scale(0.0, "in", 1.0, "m"))).is_err());
        let (b, mut e) = again(&mut d);
        let a = e.annots(page).unwrap();
        assert_eq!(a.iter().map(|a| (a.variant.as_str(), a.contents.as_str())).collect::<Vec<_>>(), [("distance", "5.08 m"), ("path", "2.00 in"), ("area", "200.00 ft\u{b2}")]);
        for pic in [poppler(&b, page), engine_pic(&mut e, page)] {
            assert!(pic.count(r(100.0, 96.0, 144.0, 8.0), RED) > 60, "the line is drawn");
        }
        let f = load(&b);
        let p = f.page_iter().nth(page).unwrap();
        let ids = f.get_dictionary(p).unwrap().get(b"Annots").unwrap().as_array().unwrap().clone();
        let m = f.get_dictionary(ids[0].as_reference().unwrap()).unwrap();
        assert!(m.get(b"Measure").is_ok() && m.get(b"Subtype").unwrap().as_name().unwrap() == b"Line");
    }
}

#[test]
fn shapes_with_corners() {
    let before = sample();
    let points = vec![(100.0, 100.0), (260.0, 110.0), (220.0, 220.0), (120.0, 200.0)];
    for page in 0..2 {
        for (outline, name) in [(Outline::Polygon, ""), (Outline::Cloud, "cloud"), (Outline::Polyline, "polyline")] {
            let mut d = open(&before);
            d.add_mark_shape(page, &MarkShape { outline, points: points.clone(), color: RED, width: 2.0, fill: (outline != Outline::Polyline).then_some([250, 240, 160]) }).unwrap();
            let (b, mut e) = again(&mut d);
            let a = e.annots(page).unwrap()[0].clone();
            assert_eq!((a.kind.as_str(), a.variant.as_str()), ("polygon", name));
            assert!(a.rect.grow(1.0).union(r(100.0, 100.0, 160.0, 120.0)) == a.rect.grow(1.0) && a.rect.w < 200.0, "{:?}", a.rect);
            same_elsewhere(&before, &b, page, a.rect);
            for pic in [poppler(&b, page), engine_pic(&mut e, page)] {
                assert!(pic.count(a.rect, RED) > 300);
                assert_eq!(pic.count(a.rect, [250, 240, 160]) > 2000, outline != Outline::Polyline);
            }
            e.move_annot(page, 0, Rect { x: a.rect.x + 30.0, ..a.rect }).unwrap();
            let (b, _) = again(&mut e);
            same_elsewhere(&before, &b, page, Rect { x: a.rect.x + 30.0, ..a.rect });
        }
    }
}

#[test]
fn text_boxes_can_be_changed_later() {
    let before = sample();
    let new = TextBox { rect: r(100.0, 100.0, 160.0, 40.0), text: "Hello there\nsecond line".into(), size: 12.0, color: [20, 20, 160], family: None, bold: false, border: Some(RED), width: 1.0, fill: Some([255, 250, 200]), tip: None };
    for page in 0..2 {
        let mut d = open(&before);
        let at = d.add_textbox(page, &new).unwrap();
        let (b, mut e) = again(&mut d);
        let a = e.annots(page).unwrap()[0].clone();
        assert!(a.kind == "freetext" && a.contents.replace('\r', "\n") == new.text && close(a.rect, at, 1.0), "{a:?} {at:?}");
        same_elsewhere(&before, &b, page, a.rect);
        for pic in [poppler(&b, page), engine_pic(&mut e, page)] {
            assert!(pic.count(at, [255, 250, 200]) > 3000 && pic.count(at, [20, 20, 160]) > 40 && pic.count(at, RED) > 200);
        }
        let mut t = e.textbox(page, 0).unwrap();
        assert!(t.text == new.text && t.size == 12.0 && t.color == new.color && t.border == new.border && t.fill == new.fill && close(t.rect, at, 0.5), "{t:?}");
        t.text = "Now a callout".into();
        t.tip = Some((60.0, 220.0));
        e.set_textbox(page, 0, &t).unwrap();
        let (b, mut e) = again(&mut e);
        let a = e.annots(page).unwrap();
        assert_eq!((a.len(), a[0].variant.as_str(), a[0].contents.as_str()), (1, "callout", "Now a callout"));
        assert!(a[0].rect.x < 61.0 && a[0].rect.y + a[0].rect.h > 219.0);
        same_elsewhere(&before, &b, page, a[0].rect);
        let back = e.textbox(page, 0).unwrap();
        let tip = back.tip.unwrap();
        assert!((tip.0 - 60.0).abs() < 1.0 && (tip.1 - 220.0).abs() < 1.0 && close(back.rect, t.rect, 1.0), "{back:?}");
    }
}

#[test]
fn proof_marks_belong_together() {
    let before = sample();
    let mut d = open(&before);
    d.author = "Reader".into();
    d.suggest_insert(0, (120.0, 95.0), 12.0, "new words", [20, 90, 200]).unwrap();
    d.suggest_replace(0, &[r(72.0, 82.0, 30.0, 12.0)], "Front", RED).unwrap();
    d.add_annot(0, &NewAnnot::Squiggly { rects: vec![r(72.0, 182.0, 100.0, 12.0)], color: RED }).unwrap();
    let (b, mut e) = again(&mut d);
    let a = e.annots(0).unwrap();
    assert_eq!(a.iter().map(|a| (a.kind.as_str(), a.variant.as_str())).collect::<Vec<_>>(), [("caret", ""), ("strikeout", "part"), ("caret", "replace"), ("squiggly", "")]);
    assert!(a.iter().all(|a| a.author == "Reader" && a.date.starts_with("D:20")));
    for pic in [poppler(&b, 0), engine_pic(&mut e, 0)] {
        // The line is thin, so its colour is mixed with that of the paper.
        let pink = (72..172).filter(|&x| (188..196).any(|y| { let c = pic.at(x as f32, y as f32); c[0] > 180 && c[1] < 200 })).count();
        assert!(pink > 60, "squiggly: {pink}");
        assert!(pic.count(r(110.0, 85.0, 20.0, 16.0), [20, 90, 200]) > 4, "caret");
    }
    let rows = e.remarks(0).unwrap();
    assert_eq!(rows.len(), 3);
    let row = rows.iter().find(|r| r.kind == "Replace").unwrap();
    assert!(row.text == "Front" && row.marked.starts_with("Firs"), "{row:?}");
    // The line goes with its caret.
    e.delete_annot(0, 2).unwrap();
    assert_eq!(e.annots(0).unwrap().len(), 2);
}

#[test]
fn lines_go_along_turned_text() {
    // The text of the second page runs down the page as displayed.
    let mut d = open(&sample());
    let line = d.blocks(1).unwrap()[0].lines[0].rect;
    assert!(line.h > 3.0 * line.w);
    type Make = fn(Vec<Rect>) -> NewAnnot;
    // Where the line lies between the foot of the letters, which is on the left, and their top.
    let kinds: [(Make, f32); 3] = [(|rects| NewAnnot::Underline { rects, color: RED }, 0.07), (|rects| NewAnnot::Strikeout { rects, color: RED }, 0.45), (|rects| NewAnnot::Squiggly { rects, color: RED }, 0.08)];
    for (make, at) in kinds {
        let mut d = open(&sample());
        d.add_annot(1, &make(vec![line])).unwrap();
        let (b, mut e) = again(&mut d);
        for pic in [poppler(&b, 1), engine_pic(&mut e, 1)] {
            let x = line.x + line.w * at;
            let red = (0..line.h as i32).filter(|&y| (-2..=2).any(|k| { let c = pic.at(x + k as f32, line.y + y as f32); c[0] as i32 - c[1] as i32 > 40 })).count();
            assert!(red as f32 > 0.9 * line.h, "{red} of {}", line.h);
        }
    }
    d.suggest_replace(1, &[line], "Other", RED).unwrap();
    let caret = d.annots(1).unwrap().into_iter().find(|a| a.kind == "caret").unwrap().rect;
    assert!(caret.h > caret.w && (caret.y + caret.h / 2.0 - line.y - line.h).abs() < 1.0 && caret.x < line.x && caret.x + caret.w > line.x, "{caret:?} {line:?}");
}

#[test]
fn the_eraser_cuts_strokes() {
    for page in 0..2 {
        let mut d = open(&sample());
        d.add_annot(page, &NewAnnot::Ink { strokes: vec![vec![(100.0, 300.0), (300.0, 300.0)], vec![(100.0, 340.0), (300.0, 340.0)]], color: RED, width: 3.0 }).unwrap();
        d.add_annot(page, &NewAnnot::Ink { strokes: vec![vec![(200.0, 296.0), (200.0, 303.0)]], color: [0, 0, 220], width: 2.0 }).unwrap();
        assert_eq!(d.erase_ink(page, &[(50.0, 50.0), (60.0, 50.0)], 8.0).unwrap(), 0);
        assert_eq!(d.erase_ink(page, &[(200.0, 290.0), (200.0, 310.0)], 10.0).unwrap(), 2);
        let (b, mut e) = again(&mut d);
        assert_eq!(e.annots(page).unwrap().len(), 1, "the small one is gone");
        for pic in [poppler(&b, page), engine_pic(&mut e, page)] {
            assert_eq!(pic.count(r(193.0, 290.0, 14.0, 20.0), RED), 0);
            assert!(pic.count(r(100.0, 297.0, 85.0, 6.0), RED) > 150 && pic.count(r(215.0, 297.0, 80.0, 6.0), RED) > 150 && pic.count(r(100.0, 337.0, 200.0, 6.0), RED) > 390);
        }
        d.undo().unwrap();
        assert_eq!(d.annots(page).unwrap().len(), 2);
    }
}

#[test]
fn the_eraser_takes_no_more_than_it_covers() {
    // Straight lines have only two points, so what is left has to end between them.
    for (rub, left) in [((300.0, 250.0), vec![(100.0, 250.0)]), ((200.0, 0.0), vec![(100.0, 150.0), (250.0, 300.0)]), ((100.0, 250.0), vec![(150.0, 300.0)])] {
        let mut d = open(&sample());
        d.add_annot(0, &NewAnnot::Ink { strokes: vec![vec![(100.0, 300.0), (300.0, 300.0)]], color: RED, width: 4.0 }).unwrap();
        assert_eq!(d.erase_ink(0, &[(rub.0, 200.0), (rub.0, 400.0)], 50.0).unwrap(), 1);
        let pic = poppler(&d.to_bytes().unwrap(), 0);
        for x in (100..300).step_by(5) {
            let x = x as f32 + 0.5;
            let stays = left.iter().any(|l| x > l.0 && x < l.1);
            // Not at the very ends, which are round.
            if left.iter().all(|l| (x - l.0).abs() > 4.0 && (x - l.1).abs() > 4.0) {
                assert_eq!(like(pic.at(x, 300.0), RED), stays, "rubbed at {rub:?}, looked at {x}");
            }
        }
    }
}

#[test]
fn embedded_fonts_carry_their_name() {
    let mut d = open(&sample());
    d.add_textbox(0, &TextBox { rect: r(100.0, 300.0, 200.0, 40.0), text: "Named".into(), size: 12.0, color: RED, family: None, bold: false, border: None, width: 1.0, fill: None, tip: None }).unwrap();
    let f = load(&d.to_bytes().unwrap());
    let names: Vec<String> = f.objects.values().filter_map(|o| Some(String::from_utf8_lossy(o.as_dict().ok()?.get(b"BaseFont").ok()?.as_name().ok()?).into_owned())).collect();
    assert!(!names.is_empty() && !names.iter().any(|n| n.contains("Untitled")), "{names:?}");
}

#[test]
fn answers_and_decisions() {
    let mut d = open(&sample());
    d.author = "Ann".into();
    d.add_annot(0, &NewAnnot::Note { x: 100.0, y: 100.0, text: "Is this right?".into(), color: [255, 214, 64] }).unwrap();
    d.author = "Bob".into();
    d.add_reply(0, 0, "Yes, it is").unwrap();
    d.set_state(0, 0, "Accepted").unwrap();
    d.set_state(0, 0, "Completed").unwrap();
    assert!(d.set_state(0, 0, "Silly").is_err());
    let (b, mut e) = again(&mut d);
    let a = e.annots(0).unwrap();
    assert_eq!(a.iter().map(|a| (a.reply_to, a.state.as_str())).collect::<Vec<_>>(), [(None, ""), (Some(0), ""), (Some(0), "Completed")]);
    let rows = e.remarks(0).unwrap();
    assert!(rows.len() == 1 && rows[0].status == "Completed" && rows[0].answers.len() == 1 && rows[0].answers[0].author == "Bob", "{rows:?}");
    // Answers do not show on the page.
    assert_eq!(poppler(&b, 0).count(r(130.0, 90.0, 300.0, 60.0), [255, 214, 64]), 0);
    for (f, want) in [(Format::Text, "Is this right?"), (Format::Markdown, "**Note**"), (Format::Csv, "\"Is this right?\"")] {
        let t = String::from_utf8(remarks_report(eng(), "a.pdf", &rows, f).unwrap()).unwrap();
        assert!(t.contains(want) && t.contains("Bob") && t.contains("Completed"), "{t}");
    }
    let pdf = remarks_report(eng(), "a.pdf", &rows, Format::Pdf).unwrap();
    let t = poppler_text(&pdf);
    assert!(t.contains("Comments in a.pdf") && t.contains("Yes, it is"), "{t}");
    // Formulas do not run in spreadsheets.
    let bad = [Remark { text: "=1+1".into(), ..Remark::default() }];
    assert!(String::from_utf8(remarks_report(eng(), "a", &bad, Format::Csv).unwrap()).unwrap().contains("\"'=1+1\""));
    e.set_state(0, 0, "None").unwrap();
    e.delete_annot(0, 0).unwrap();
    assert!(e.annots(0).unwrap().is_empty(), "answers go with their comment");
}

#[test]
fn long_reports_have_more_pages() {
    let rows: Vec<Remark> = (0..90).map(|i| Remark { page: i, kind: "Note".into(), author: "Ann".into(), text: format!("Remark number {i} says something that takes up more than one line of the page, because it goes on and on until the end of it, 漢字 included."), ..Remark::default() }).collect();
    let pdf = remarks_report(eng(), "long.pdf", &rows, Format::Pdf).unwrap();
    let t = poppler_text(&pdf);
    assert!((0..90).all(|i| t.contains(&format!("Remark number {i} "))));
    assert!(open(&pdf).page_count() > 3);
}

/// Every kind of comment that can go into an XFDF file.
fn marked() -> (Vec<u8>, Vec<AnnotView>) {
    let mut d = open(&sample());
    d.author = "Ann & <Co>".into();
    for page in 0..2 {
        let c = RED;
        d.add_annot(page, &NewAnnot::Highlight { rects: vec![r(72.0, 82.0, 80.0, 12.0)], color: [255, 226, 110] }).unwrap();
        d.add_annot(page, &NewAnnot::Note { x: 20.0, y: 20.0, text: "Line one\nLine \"two\" & <three>".into(), color: [255, 214, 64] }).unwrap();
        d.add_annot(page, &NewAnnot::Ink { strokes: vec![vec![(100.0, 300.0), (150.0, 330.0), (200.0, 300.0)]], color: c, width: 2.0 }).unwrap();
        d.add_annot(page, &NewAnnot::Square { rect: r(300.0, 300.0, 50.0, 30.0), color: c, width: 2.0 }).unwrap();
        d.add_annot(page, &NewAnnot::Squiggly { rects: vec![r(72.0, 182.0, 80.0, 12.0)], color: c }).unwrap();
        d.add_mark_shape(page, &MarkShape { outline: Outline::Cloud, points: vec![(300.0, 200.0), (400.0, 200.0), (350.0, 260.0)], color: c, width: 1.0, fill: None }).unwrap();
        d.add_textbox(page, &TextBox { rect: r(200.0, 400.0, 100.0, 40.0), text: "In a box".into(), size: 11.0, color: c, family: None, bold: false, border: Some(c), width: 1.0, fill: None, tip: Some((150.0, 380.0)) }).unwrap();
        d.add_measurement(page, &Measurement { extent: Extent::Distance, points: vec![(100.0, 450.0), (172.0, 450.0)], color: c, width: 1.0, scale: scale(1.0, "in", 1.0, "in") }).unwrap();
        d.suggest_replace(page, &[r(72.0, 82.0, 30.0, 12.0)], "Other", c).unwrap();
        d.add_reply(page, 1, "An answer").unwrap();
    }
    let b = d.to_bytes().unwrap();
    let all = open(&b).annots(1).unwrap();
    (b, all)
}

#[test]
fn comments_travel_in_files_of_their_own() {
    let (b, old) = marked();
    for xfdf in [false, true] {
        let mut d = open(&b);
        let (file, n) = d.export_comments(xfdf, "sample.pdf").unwrap();
        assert_eq!((n.done, n.left_out), (22, 0));
        let mut e = open(&sample());
        assert_eq!(e.import_comments(&file).unwrap(), Exchanged { done: 22, left_out: 0 }, "{}", String::from_utf8_lossy(&file));
        let (out, mut e) = again(&mut e);
        let new = e.annots(1).unwrap();
        for (a, b) in old.iter().zip(&new) {
            assert_eq!((&a.kind, &a.variant, &a.contents, &a.author, &a.date, a.reply_to), (&b.kind, &b.variant, &b.contents, &b.author, &b.date, b.reply_to));
            assert!(close(a.rect, b.rect, 2.5), "{a:?} {b:?}");
        }
        assert_eq!(old.len(), new.len());
        // They look about the same: hardly any pixel differs by much.
        for page in 0..2 {
            let (p, q) = (poppler(&b, page), poppler(&out, page));
            let off = p.px.chunks(3).zip(q.px.chunks(3)).filter(|(a, b)| !like([a[0], a[1], a[2]], [b[0], b[1], b[2]])).count();
            assert!(off < 700, "xfdf {xfdf}, page {page}: {off} pixels differ");
        }
        // A second time there is nothing new.
        assert!(e.import_comments(&file).is_err());
    }
    let mut e = open(&sample());
    assert!(e.import_comments(b"%PDF-1.4 nonsense").is_err() && e.import_comments(b"<a/>").is_err() && e.import_comments(b"%FDF-1.2\ntrash").is_err());
    assert!(e.export_comments(true, "x").is_err());
}

#[test]
fn fdf_files_written_by_hand() {
    let fdf = b"%FDF-1.2\n1 0 obj\n<< /FDF << /Annots [2 0 R << /Type /Annot /Subtype /Square /Rect [100 100 200 150] /C [1 0 0] /Page 0 /T (Hand) >>] >> >>\nendobj\n2 0 obj\n<< /Type /Annot /Subtype /Text /Page 9 /Rect [1 1 20 20] >>\nendobj\ntrailer\n<< /Root 1 0 R >>\n%%EOF\n";
    let mut d = open(&sample());
    assert_eq!(d.import_comments(fdf).unwrap(), Exchanged { done: 1, left_out: 1 });
    let (b, mut e) = again(&mut d);
    let a = e.annots(0).unwrap();
    assert!(a.len() == 1 && a[0].kind == "square" && a[0].author == "Hand");
    assert!(poppler(&b, 0).count(r(98.0, 640.0, 104.0, 54.0), [255, 0, 0]) > 150);
}

fn book(pages: &[&[&str]]) -> Doc {
    let mut m = Mk::new();
    for p in pages {
        m.page(&p.iter().enumerate().map(|(i, t)| text_at(72, 700 - 60 * i as i32, t)).collect::<String>(), helv(), dictionary! {});
    }
    open(&m.done())
}

#[test]
fn two_documents_are_compared() {
    let mut a = book(&[&["The first paragraph stays as it was", "The price is ten euros per piece today", "This one goes away for good"], &["On the second page all is the same", "And here as well, word for word"]]);
    let mut b = book(&[&["The first paragraph stays as it was", "The price is twelve euros per piece today"], &["A page that is entirely new in here", "with two paragraphs of its own"], &["On the second page all is the same", "And here as well, word for word"]]);
    let read = |d: &mut Doc| (0..d.page_count()).flat_map(|i| d.paragraphs(i).unwrap()).collect::<Vec<_>>();
    let (x, y) = (read(&mut a), read(&mut b));
    let c = compare_paragraphs(&x, &y, (2, 3));
    assert_eq!(c.pages, [(Some(0), Some(0)), (None, Some(1)), (Some(1), Some(2))]);
    let kinds: Vec<_> = c.differences.iter().map(|d| (d.kind, d.old.as_ref().or(d.new.as_ref()).unwrap().text.split(' ').next().unwrap().to_owned())).collect();
    assert_eq!(kinds, [(Kind::Changed, "The".into()), (Kind::Removed, "This".into()), (Kind::Added, "A".into()), (Kind::Added, "with".into())]);
    let w = &c.differences[0].words;
    assert!(w.contains(&(-1, "ten".into())) && w.contains(&(1, "twelve".into())), "{w:?}");
    let looks = compare_looks(&mut a, 1, &mut b, 2).unwrap();
    assert!(looks.is_empty(), "{looks:?}");
    let looks = compare_looks(&mut a, 0, &mut b, 0).unwrap();
    assert!(!looks.is_empty() && looks.iter().all(|r| r.y > 130.0 && r.y < 230.0), "{looks:?}");
    for (f, want) in [(Format::Text, "[removed: ten] [added: twelve]"), (Format::Markdown, "~~ten~~ **twelve**")] {
        let t = String::from_utf8(comparison_report(eng(), ("a.pdf", "b.pdf"), &c, &[(0, 2)], f).unwrap()).unwrap();
        assert!(t.contains(want) && t.contains("Pages only in the second document: 2."), "{t}");
    }
    let t = poppler_text(&comparison_report(eng(), ("a.pdf", "b.pdf"), &c, &[], Format::Pdf).unwrap());
    assert!(t.contains("Differences between a.pdf and b.pdf") && t.contains("[added: twelve]"), "{t}");
}

#[test]
fn damaged_and_restricted_files_only_say_so() {
    let locked = std::fs::read(root().join("tests-pdf/restricted.pdf")).unwrap();
    let mut d = open(&locked);
    for (what, e) in [
        ("bookmark", d.add_bookmark(&[], 0, "x", Place { page: 0, y: None }).err()),
        ("link", d.add_link(0, &[r(1.0, 1.0, 20.0, 20.0)], &Target::Page(Place { page: 0, y: None })).err()),
        ("attachment", d.add_attachment("a", b"x", "").err()),
    ] {
        assert!(e.is_some(), "{what} is not allowed there");
    }
    // Bookmarks and comments that point into themselves.
    let mut m = Mk::new();
    let p = m.page(&text_at(72, 700, "Loops"), helv(), dictionary! {});
    let (o, a) = (m.d.new_object_id(), m.d.new_object_id());
    m.d.objects.insert(o, dictionary! { "Title" => Object::string_literal("Round"), "Next" => o, "First" => o, "Parent" => o }.into());
    m.d.objects.insert(a, dictionary! { "Type" => "Annot", "Subtype" => "Text", "Rect" => ints(&[10, 10, 30, 30]), "IRT" => a, "Contents" => Object::string_literal("me") }.into());
    m.d.get_dictionary_mut(p).unwrap().set("Annots", vec![a.into(), Object::Null, 7.into()]);
    let mut d = open(&m.done_with(dictionary! { "Outlines" => dictionary! { "First" => o, "Last" => o } }, dictionary! {}));
    d.bookmarks().unwrap();
    d.annots(0).unwrap();
    d.remarks(0).unwrap();
    let _ = d.add_bookmark(&[], 0, "New", Place { page: 0, y: None });
    let _ = d.export_comments(true, "x");
    let _ = d.export_comments(false, "x");
    d.links(0).unwrap();
    d.attachments().unwrap();
}

/// What another reader finds: for each article its title and the pages of its boxes, going forwards; every link back is checked.
fn rounds(b: &[u8]) -> Vec<(String, Vec<usize>)> {
    let f = load(b);
    let pages: Vec<_> = f.page_iter().collect();
    let of = |id: lopdf::ObjectId, k: &[u8]| f.get_dictionary(id).unwrap().get(k).unwrap().as_reference().unwrap();
    let Ok(all) = f.catalog().unwrap().get(b"Threads").and_then(|t| t.as_array()) else { return vec![] };
    all.iter()
        .map(|t| {
            let t = t.as_reference().unwrap();
            let first = of(t, b"F");
            let (mut at, mut on) = (first, vec![]);
            loop {
                assert_eq!((of(at, b"T"), of(of(at, b"N"), b"V")), (t, at));
                let p = of(at, b"P");
                let known = f.get_dictionary(p).unwrap().get(b"B").unwrap().as_array().unwrap();
                assert_eq!(known.iter().filter(|o| o.as_reference().unwrap() == at).count(), 1);
                on.push(pages.iter().position(|q| *q == p).unwrap());
                at = of(at, b"N");
                if at == first {
                    break;
                }
            }
            let title = f.get_dictionary(t).unwrap().get(b"I").and_then(|i| i.as_dict()).and_then(|i| i.get(b"Title")).ok().map(|t| lopdf::decode_text_string(t).unwrap());
            (title.unwrap_or_default(), on)
        })
        .collect()
}

#[test]
fn articles_lead_from_box_to_box() {
    let mut d = open(&sample());
    let at = |page, x, y| ArticleBox { page, rect: r(x, y, 150.0, 80.0) };
    let words = ArticleWords { title: "Über Gärten".into(), author: "Kim".into(), ..Default::default() };
    assert_eq!(d.add_article(at(0, 50.0, 60.0), &words).unwrap(), 0);
    d.add_article_box(0, 1, at(1, 100.0, 40.0)).unwrap();
    d.add_article_box(0, 1, at(2, 20.0, 30.0)).unwrap();
    assert_eq!(d.add_article(at(0, 300.0, 60.0), &ArticleWords::default()).unwrap(), 1);
    let (b, mut e) = again(&mut d);
    assert_eq!(rounds(&b), [("Über Gärten".into(), vec![0, 2, 1]), (String::new(), vec![0])]);
    let all = e.articles().unwrap();
    assert_eq!(all[0].words, words);
    // Also on the page that is turned and cut.
    let q = all[0].boxes[2].rect;
    assert!((q.x - 100.0).abs() < 0.1 && (q.y - 40.0).abs() < 0.1 && (q.w - 150.0).abs() < 0.1 && (q.h - 80.0).abs() < 0.1, "{q:?}");

    e.order_article_box(0, 2, 0).unwrap();
    e.move_article_box(0, 1, at(2, 200.0, 200.0)).unwrap();
    assert_eq!(rounds(&e.to_bytes().unwrap())[0].1, [1, 2, 2]);
    e.undo().unwrap();
    assert_eq!(rounds(&e.to_bytes().unwrap())[0].1, [1, 0, 2]);
    // A page that goes takes its boxes along.
    e.delete_pages(&[0]).unwrap();
    assert_eq!(rounds(&e.to_bytes().unwrap()), [("Über Gärten".into(), vec![0, 1])]);
    e.undo().unwrap();
    assert_eq!(rounds(&e.extract(&[2, 1]).unwrap()), [("Über Gärten".into(), vec![1, 0])]);
    e.delete_article_box(1, 0).unwrap();
    e.set_article(0, &ArticleWords { title: "New".into(), ..Default::default() }).unwrap();
    assert_eq!(rounds(&e.to_bytes().unwrap()), [("New".into(), vec![1, 0, 2])]);
    e.delete_article(0).unwrap();
    let (b, mut e) = again(&mut e);
    assert!(rounds(&b).is_empty() && e.articles().unwrap().is_empty());
    assert!(!String::from_utf8_lossy(&b).contains("/Bead"));

    assert!(e.add_article(ArticleBox { page: 0, rect: r(10.0, 10.0, 1.0, 50.0) }, &words).is_err());
    assert!(e.add_article(ArticleBox { page: 0, rect: r(9000.0, 10.0, 100.0, 50.0) }, &words).is_err());
    assert!(e.add_article(ArticleBox { page: 0, rect: r(f32::NAN, 10.0, 100.0, 50.0) }, &words).is_err());
    assert!(e.add_article(at(9, 1.0, 1.0), &words).is_err());
    assert!(e.delete_article(0).is_err() && e.add_article_box(3, 0, at(0, 1.0, 1.0)).is_err());
}

#[test]
fn sound_and_video_travel_in_the_file() {
    let mut d = open(&sample());
    let before = d.to_bytes().unwrap();
    let clip = std::fs::read(root().join("ui-test/clip.mp4")).unwrap();
    let play = Play { controls: false, repeat: true, volume: 40, about: "A red and a blue moment".into() };
    let mut red = std::io::Cursor::new(vec![]);
    image::RgbImage::from_pixel(160, 90, image::Rgb([220, 20, 20])).write_to(&mut red, image::ImageFormat::Png).unwrap();
    let red = red.into_inner();
    let at = r(80.0, 200.0, 160.0, 90.0);
    d.add_media(0, at, "clip.mp4", &clip, Some(&red), &play).unwrap();
    d.add_media(1, r(100.0, 100.0, 220.0, 60.0), "../tone.wav", b"RIFF....WAVE", None, &play).unwrap();
    let (b, mut e) = again(&mut d);
    same_elsewhere(&before, &b, 0, at);
    let shot = poppler(&b, 0);
    assert_eq!((shot.at(90.0, 210.0)[0] > 200, shot.at(90.0, 210.0)[2] < 40), (true, true), "the picture is not there");
    let m = &e.media(0).unwrap()[0];
    assert_eq!((&*m.name, &*m.mime, m.video, m.size, &m.play, m.ours), ("clip.mp4", "video/mp4", true, Some(clip.len()), &play, true));
    assert_eq!(e.media_file(0, m.id).unwrap(), clip);
    let (id, s) = (m.id, &e.media(1).unwrap()[0]);
    assert_eq!((&*s.name, s.video), ("tone.wav", false));
    assert!((s.rect.x - 100.0).abs() < 0.1 && (s.rect.w - 220.0).abs() < 0.1, "{:?}", s.rect);
    let f = load(&b);
    let a = f.get_dictionary(f.page_iter().next().unwrap()).unwrap().get(b"Annots").unwrap().as_array().unwrap()[0].as_reference().unwrap();
    let act = f.get_dictionary(a).unwrap().get(b"A").unwrap().as_dict().unwrap();
    assert_eq!(act.get(b"AN").unwrap().as_reference().unwrap(), a);

    let louder = Play { controls: true, repeat: false, volume: 900, about: String::new() };
    e.set_media(0, id, Cover::Keep, None, &louder).unwrap();
    assert_eq!(e.media(0).unwrap()[0].play, Play { volume: 100, ..louder.clone() });
    assert!(poppler(&e.to_bytes().unwrap(), 0).at(90.0, 210.0)[0] > 200);
    e.set_media(0, id, Cover::Plain, None, &louder).unwrap();
    assert!(poppler(&e.to_bytes().unwrap(), 0).at(90.0, 210.0)[0] < 60);
    e.move_media(0, id, r(300.0, 300.0, 100.0, 100.0)).unwrap();
    assert!((e.media(0).unwrap()[0].rect.x - 300.0).abs() < 0.1);
    e.undo().unwrap();
    assert!((e.media(0).unwrap()[0].rect.x - 80.0).abs() < 0.1);
    e.delete_media(0, id).unwrap();
    let (b, mut e) = again(&mut e);
    assert!(e.media(0).unwrap().is_empty() && e.media_file(0, 0).is_err());
    assert!(!b.windows(8).any(|w| w == b"clip.mp4"), "the name of the video stays behind");
    same_elsewhere(&before, &b, 0, r(0.0, 0.0, 0.0, 0.0));

    for (file, data) in [("notes.txt", &b"x"[..]), ("empty.mp3", b""), ("noend", b"x")] {
        assert!(e.add_media(0, at, file, data, None, &play).is_err(), "{file}");
    }
    assert!(e.add_media(0, r(1.0, 1.0, 2.0, 50.0), "a.mp3", b"x", None, &play).is_err());
    e.add_media(0, at, "trick.mp3", b"MZ\x90\0", None, &play).unwrap();
    let id = e.media(0).unwrap()[0].id;
    assert!(e.media_file(0, id).unwrap_err().to_string().contains("program"));
}

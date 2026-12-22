//! Recognising text on pages that are pictures. The pictures are drawn here, so what they say is known.
mod kit;
use kit::*;

const LINES: [&str; 5] = [
    "The invoice was sent on 14 March 2026 to the office in Leeds.",
    "Please pay 1284.50 pounds before the end of the month,",
    "or call us between nine and five if anything is unclear.",
    "Quarterly results improved in every region but the north,",
    "where the new warehouse opened later than we had planned.",
];

/// A page that shows the lines as a picture, leaning by some degrees and then turned clockwise by quarters.
fn scan(lean: f32, turns: i32) -> Doc {
    let (s, c) = (-lean).to_radians().sin_cos();
    let body: String = LINES.iter().enumerate().map(|(i, l)| text_at(90, 650 - 26 * i as i32, l)).collect();
    let mut d = open(&one(&format!("{c} {s} {} {c} {} {} cm\n{body}", -s, 306.0 - 306.0 * c + 396.0 * s, 396.0 - 306.0 * s - 396.0 * c), dictionary! {}));
    if turns != 0 {
        d.rotate_pages(&[0], turns).unwrap();
    }
    let p = d.page_png(0, 200.0).unwrap();
    eng().from_images(&[p]).unwrap()
}
fn can_read() -> bool {
    !ocr_languages().is_empty()
}
fn en() -> Vec<String> {
    vec!["en-US".into()]
}
fn read(d: &mut Doc, straighten: bool) -> Reading {
    let r = d.read_page(0, &en()).unwrap();
    d.add_readings(std::slice::from_ref(&r), straighten).unwrap();
    r
}
fn words(s: &str) -> Vec<&str> {
    s.split_whitespace().collect()
}
fn all_lines() -> Vec<&'static str> {
    LINES.iter().flat_map(|l| l.split(' ')).collect()
}

/// The words are all there and in order. The readers of older systems take a comma for a full stop now and then,
/// so two of the words may be spelled otherwise.
fn same_words(got: &str, about: &str) {
    let (got, want) = (words(got), all_lines());
    let wrong: Vec<_> = got.iter().zip(&want).filter(|(a, b)| a != b).collect();
    assert!(got.len() == want.len() && wrong.len() <= 2, "{about}: {wrong:?} in {got:?}");
}

#[test]
fn a_scan_can_be_searched_and_copied() {
    if !can_read() {
        return;
    }
    let mut d = scan(0.0, 0);
    assert_eq!(d.page_kind(0).unwrap(), PageKind::Scan);
    let before = poppler(&d.to_bytes().unwrap(), 0);
    read(&mut d, true);
    assert_eq!(d.page_kind(0).unwrap(), PageKind::Read);
    let b = d.to_bytes().unwrap();
    same_words(&poppler_text(&b), "");
    // The page looks the same.
    let after = poppler(&b, 0);
    assert_eq!(before.px, after.px);
    // The hit lies over the word in the picture. The picture's text starts at x = 90 and has its baseline at y = 792 - 624.
    let mut again = round(&mut d);
    let hits = again.search("pounds before").unwrap();
    assert_eq!(hits.len(), 1);
    let q = hits[0].rects.iter().copied().reduce(Rect::union).unwrap();
    let mut real = open(&one(&text_at(90, 624, LINES[1]), dictionary! {}));
    let want = real.search("pounds before").unwrap()[0].rects.iter().copied().reduce(Rect::union).unwrap();
    assert!((q.x - want.x).abs() < 3.0 && (q.x + q.w - want.x - want.w).abs() < 3.0 && (q.y + q.h - want.y - want.h).abs() < 5.0, "{q:?} {want:?}");
    assert!(q.h > 8.0, "{q:?}");
    // One step back, and forth again.
    assert!(d.undo().unwrap());
    assert_eq!(d.page_kind(0).unwrap(), PageKind::Scan);
    assert!(d.redo().unwrap());
    assert_eq!(d.search("warehouse").unwrap().len(), 1);
}

#[test]
fn reading_twice_does_not_double_the_text() {
    if !can_read() {
        return;
    }
    let mut d = scan(0.0, 0);
    read(&mut d, true);
    let first = poppler_text(&d.to_bytes().unwrap());
    let mut d = round(&mut d);
    read(&mut d, true);
    assert_eq!(poppler_text(&d.to_bytes().unwrap()), first);
    assert_eq!(d.search("invoice").unwrap().len(), 1);
}

#[test]
fn text_that_is_there_already_is_not_added_again() {
    if !can_read() {
        return;
    }
    // The first line is real text, the rest a picture.
    let mut d = scan(0.0, 0);
    let mut real = d.blocks(0).unwrap();
    assert!(real.is_empty());
    d.add_text(0, 90.0, 40.0, None, "Received by the front desk", &Restyle::default()).unwrap();
    read(&mut d, true);
    real = d.blocks(0).unwrap();
    assert_eq!(real.iter().filter(|b| joined(b).contains("Received")).count(), 1);
    assert_eq!(d.search("front desk").unwrap().len(), 1);
    assert_eq!(d.search("Quarterly").unwrap().len(), 1);
    // A page of real text needs nothing.
    let mut t = open(&one(&LINES.iter().enumerate().map(|(i, l)| text_at(90, 650 - 26 * i as i32, l)).collect::<String>(), dictionary! {}));
    assert_eq!(t.page_kind(0).unwrap(), PageKind::Text);
    assert!(t.read_page(0, &en()).unwrap().words.is_empty());
    let mut e = open(&one("", dictionary! {}));
    assert_eq!(e.page_kind(0).unwrap(), PageKind::Blank);
}

#[test]
fn a_crooked_scan_becomes_straight() {
    if !can_read() {
        return;
    }
    for lean in [2.0, -3.0] {
        let mut d = scan(lean, 0);
        let r = read(&mut d, true);
        assert!((r.tilt - lean).abs() < 0.4, "{} for {lean}", r.tilt);
        assert_eq!(words(&poppler_text(&d.to_bytes().unwrap())), all_lines());
        // The picture is straight now, and the words are over it: a second look agrees.
        let again = d.read_page(0, &en()).unwrap();
        assert!(again.tilt.abs() < 0.4, "{}", again.tilt);
        let old = d.read_words(0).unwrap();
        let gone: Vec<_> = old.iter().filter(|q| !again.words.iter().any(|w| w.text == q.text && close(w.rect(), q.rect(), 4.0))).collect();
        assert!(gone.len() <= 2, "{gone:?}");
        // Without permission it stays crooked, and the words lean with it.
        let mut d = scan(lean, 0);
        read(&mut d, false);
        assert!(d.read_words(0).unwrap().iter().all(|w| (w.angle - lean).abs() < 1.0));
        // Poppler itself tears words apart that lean, so PDFium is asked.
        same_words(&round(&mut d).text(0).unwrap(), "");
    }
}

#[test]
fn a_page_on_its_side_is_turned_up() {
    if !can_read() {
        return;
    }
    for turns in 1..4 {
        let mut d = scan(0.0, turns);
        let r = read(&mut d, true);
        assert_eq!((r.turns + turns) % 4, 0);
        let b = d.to_bytes().unwrap();
        same_words(&poppler_text(&b), &format!("{turns}"));
        assert!(d.read_words(0).unwrap().iter().all(|w| w.angle.abs() < 1.0));
        assert!(d.blocks(0).unwrap().iter().all(|b| b.angle.abs() < 1.0));
    }
}

#[test]
fn odd_page_frames_keep_the_words_in_place() {
    if !can_read() {
        return;
    }
    // The page box does not start at 0, it is cropped, and the page is shown on its side.
    let mut d = scan(0.0, 0);
    let mut f = load(&d.to_bytes().unwrap());
    let id = f.page_iter().next().unwrap();
    let p = f.get_dictionary_mut(id).unwrap();
    p.set("CropBox", ints(&[40, 300, 600, 780]));
    p.set("Rotate", 90);
    let mut b = vec![];
    f.save_to(&mut b).unwrap();
    d = open(&b);
    let r = d.read_page(0, &en()).unwrap();
    d.add_readings(&[r], false).unwrap();
    let hits = d.search("invoice").unwrap();
    assert_eq!(hits.len(), 1, "{:?}", d.text(0).unwrap());
    let hit = hits[0].rects[0];
    // In the file the word stands at x = 113 to 151, y = 650. Shown sideways, x comes from the height.
    let mid = (hit.x + hit.w / 2.0, hit.y + hit.h / 2.0);
    assert!((mid.0 - (650.0 + 4.0 - 300.0)).abs() < 5.0 && (mid.1 - (132.0 - 40.0)).abs() < 6.0, "{hit:?}");
}

#[test]
fn recognised_words_can_be_corrected() {
    if !can_read() {
        return;
    }
    let mut d = scan(0.0, 0);
    read(&mut d, true);
    let all = d.read_words(0).unwrap();
    let n = all.iter().position(|w| w.text == "Leeds.").unwrap();
    let k = all.iter().position(|w| w.text == "nine").unwrap();
    d.fix_words(&[(0, [(n, "Łódź.".to_string()), (k, String::new())].into())].into()).unwrap();
    let mut d = round(&mut d);
    let new = d.read_words(0).unwrap();
    assert_eq!(new.len(), all.len() - 1);
    let q = new.iter().find(|w| w.text == "Łódź.").unwrap();
    assert!(close(q.rect(), all[n].rect(), 0.1));
    assert_eq!(q.sure, 100);
    let t = poppler_text(&d.to_bytes().unwrap());
    assert!(words(&t).join(" ").contains("office in Łódź. Please") && !t.contains("Leeds") && words(&t).join(" ").contains("between and five"), "{t}");
}

#[test]
fn redaction_takes_recognised_words_along() {
    if !can_read() {
        return;
    }
    let mut d = scan(0.0, 0);
    read(&mut d, true);
    let hit = d.search("invoice").unwrap()[0].rects[0];
    d.redact(0, &[hit]).unwrap();
    let b = d.to_bytes().unwrap();
    assert!(leaks(&b, "invoice").is_empty());
    let mut rest = all_lines();
    rest.remove(1);
    assert_eq!(words(&poppler_text(&b)), rest);
    // The rest can still be read back, and nothing hidden came into sight.
    assert_eq!(d.read_words(0).unwrap().iter().map(|w| w.text.as_str()).collect::<Vec<_>>(), rest);
    let p = poppler(&b, 0);
    let mut plain = scan(0.0, 0);
    let q = poppler(&plain.to_bytes().unwrap(), 0);
    let area = r(hit.x - 4.0, hit.y - 4.0, hit.w + 8.0, hit.h + 8.0);
    let other = (0..p.w * p.h).filter(|i| p.px[i * 3].abs_diff(q.px[i * 3]) > 60).filter(|i| !r((i % p.w) as f32, (i / p.w) as f32, 1.0, 1.0).overlaps(area)).count();
    assert!(other < 40, "{other}");
}

#[test]
fn other_languages() {
    let known = ocr_languages();
    for (tag, family, text) in [
        ("de-DE", "Arial", "Die Straße über den Fluss ist für Fußgänger gesperrt."),
        ("fr-FR", "Arial", "Nous avons visité un château près de la forêt."),
        ("es-ES", "Arial", "El niño comió piñas y volvió a España."),
        ("ru-RU", "Arial", "Сегодня хорошая погода и мы идём гулять."),
        ("ja-JP", "Arial Unicode MS", "本日は東京で会議があります"),
    ] {
        if !known.iter().any(|k| k == tag) || !eng().fonts().families().iter().any(|f| f == family) {
            continue;
        }
        let mut t = eng().blank(612.0, 300.0).unwrap();
        t.add_text(0, 50.0, 80.0, None, text, &Restyle { family: Some(family.into()), size: Some(16.0), ..Restyle::default() }).unwrap();
        let mut d = eng().from_images(&[t.page_png(0, 200.0).unwrap()]).unwrap();
        let r = d.read_page(0, &[tag.into()]).unwrap();
        d.add_readings(&[r], true).unwrap();
        assert_eq!(poppler_text(&d.to_bytes().unwrap()).trim(), text, "{tag}");
        assert_eq!(d.search(text.split(' ').next_back().unwrap()).unwrap().len(), 1, "{tag}");
    }
}

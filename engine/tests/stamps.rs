//! Watermarks, headers and footers, Bates numbers and page colours.
mod kit;
use kit::*;

fn mark(text: &str) -> Stamp {
    Stamp::Watermark { text: text.into(), family: String::new(), bold: true, italic: false, size: Some(40.0), color: [255, 0, 0], opacity: 1.0, angle: 0.0, place: "mc".into(), below: false }
}
fn header(top: [&str; 3], bottom: [&str; 3]) -> Stamp {
    Stamp::Header { top: top.map(String::from), bottom: bottom.map(String::from), date: "22 Dec 2026".into(), file: "a {page}.pdf".into(), family: String::new(), size: 10.0, color: [0, 0, 0], side: 36.0, edge: 30.0, first: 1 }
}
const RED: [u8; 3] = [255, 0, 0];
const WHITE: [u8; 3] = [255; 3];

/// Four pages: plain, turned with a crop box away from the origin, with settings left open, and with shared content and resources.
fn odd() -> Vec<u8> {
    let mut m = Mk::new();
    let res = m.d.add_object(helv());
    m.page(&text_at(72, 700, "Plain page"), helv(), dictionary! {});
    m.page(&text_at(150, 300, "Turned page"), helv(), dictionary! { "Rotate" => 90, "CropBox" => ints(&[100, 200, 500, 700]) });
    m.page(&format!("q q 0.5 0 0 0.5 100 100 cm 0 0 1 rg {} q", text_at(72, 700, "Open page")), helv(), dictionary! { "Rotate" => -180 });
    let id = m.page(&text_at(72, 700, "Shared page"), dictionary! {}, dictionary! { "Resources" => res });
    let again = m.d.get_dictionary(id).unwrap().clone();
    let again = m.d.add_object(again);
    m.pages.push(again);
    m.done()
}
/// Where pixels of a colour are.
fn place(p: &Pic, c: [u8; 3]) -> Option<(f32, f32, f32, f32)> {
    let mut b: Option<(usize, usize, usize, usize)> = None;
    for y in 0..p.h {
        for x in 0..p.w {
            if like(p.at(x as f32, y as f32), c) {
                let o = b.unwrap_or((x, y, x, y));
                b = Some((o.0.min(x), o.1.min(y), o.2.max(x), o.3.max(y)));
            }
        }
    }
    b.map(|b| (b.0 as f32, b.1 as f32, b.2 as f32, b.3 as f32))
}
fn same(a: &Pic, b: &Pic) -> bool {
    (a.w, a.h) == (b.w, b.h) && a.px == b.px
}
fn pics(b: &[u8], n: usize) -> Vec<Pic> {
    (0..n).map(|i| poppler(b, i)).collect()
}

#[test]
fn a_watermark_is_upright_and_centred_on_every_kind_of_page() {
    let mut d = open(&odd());
    let before = pics(&d.to_bytes().unwrap(), 5);
    d.stamp(&[0, 1, 2, 3], &mark("DRAFT"), None, true).unwrap();
    let out = d.to_bytes().unwrap();
    let mut again = open(&out);
    for (i, was) in before.iter().enumerate() {
        for (who, p) in [("poppler", poppler(&out, i)), ("pdfium", engine_pic(&mut again, i))] {
            let b = place(&p, RED);
            if i == 4 {
                assert!(b.is_none(), "page 5 shares its content with page 4, but was not chosen");
                continue;
            }
            let b = b.unwrap_or_else(|| panic!("{who}: no watermark on page {i}"));
            let (x, y) = ((b.0 + b.2) / 2.0, (b.1 + b.3) / 2.0);
            assert!((x - p.w as f32 / 2.0).abs() < 4.0 && (y - p.h as f32 / 2.0).abs() < 4.0, "{who}: page {i} {b:?} of {}x{}", p.w, p.h);
            assert!(b.2 - b.0 > 3.0 * (b.3 - b.1), "{who}: page {i} is not upright: {b:?}");
        }
        // Everything else is as it was.
        let p = poppler(&out, i);
        let red = place(&p, RED).unwrap_or_default();
        let outside = |k: usize| { let (x, y) = ((k % p.w) as f32, (k / p.w) as f32); x < red.0 - 3.0 || x > red.2 + 3.0 || y < red.1 - 3.0 || y > red.3 + 3.0 };
        let changed = p.px.chunks(3).zip(was.px.chunks(3)).enumerate().filter(|(k, (a, b))| a != b && outside(*k)).count();
        assert_eq!(changed, 0, "page {i}");
    }
    let t = poppler_text(&out);
    assert_eq!(t.matches("DRAFT").count(), 4, "{t}");
    for w in ["Plain page", "Turned page", "Open page", "Shared page"] {
        assert!(t.contains(w));
    }
}

#[test]
fn it_can_be_taken_out_after_saving_and_leaves_nothing_behind() {
    let mut d = open(&odd());
    let clean = d.to_bytes().unwrap();
    let before = pics(&clean, 5);
    d.stamp(&[0, 1, 2, 3, 4], &mark("SECRET"), None, true).unwrap();
    d.stamp(&[0, 1, 2, 3, 4], &header(["", "Top text", ""], ["", "", "{page} of {pages}"]), None, true).unwrap();
    d.stamp(&[1, 2], &Stamp::Background { color: [255, 255, 0], fit: String::new(), opacity: 1.0 }, None, true).unwrap();
    let mut e = round(&mut d);
    let found = e.stamps().unwrap();
    let kinds: Vec<(&str, usize)> = found.iter().map(|f| (&*f.kind, f.pages.len())).collect();
    assert_eq!(kinds.len(), 3);
    assert!(kinds.contains(&("watermark", 5)) && kinds.contains(&("header", 5)) && kinds.contains(&("background", 2)), "{kinds:?}");
    assert_eq!(found.iter().find(|f| f.kind == "watermark").unwrap().settings.as_ref().unwrap()["text"], "SECRET");

    assert_eq!(e.unstamp(&["watermark"]).unwrap(), 5);
    let t = poppler_text(&e.to_bytes().unwrap());
    assert!(!t.contains("SECRET") && t.contains("3 of 5") && t.contains("Top text"), "{t}");
    assert!(leaks(&e.to_bytes().unwrap(), "SECRET").is_empty());
    assert_eq!(e.unstamp(&["header", "background"]).unwrap(), 5);
    let out = e.to_bytes().unwrap();
    for (a, b) in before.iter().zip(pics(&out, 5)) {
        assert!(same(a, &b));
    }
    assert!(out.len() < clean.len() + 1500, "{} from {}", out.len(), clean.len());
    assert!(e.stamps().unwrap().is_empty() && e.unstamp(&["watermark"]).is_err());
    e.undo().unwrap();
    assert_eq!(e.stamps().unwrap().len(), 2);
    e.redo().unwrap();
    assert!(e.stamps().unwrap().is_empty());
}

#[test]
fn it_is_still_found_after_the_page_was_edited() {
    let mut d = open(&one(&text_at(72, 700, "Some words"), dictionary! {}));
    d.stamp(&[0], &mark("OLD"), None, true).unwrap();
    let b = find(&mut d, 0, "Some words");
    d.edit_block(0, b.id, "Other words", &Restyle::default()).unwrap();
    d.rotate_pages(&[0], 1).unwrap();
    d.add_text(0, 50.0, 50.0, None, "Added", &Restyle::default()).unwrap();
    let mut d = round(&mut d);
    d.stamp(&[0], &mark("NEW"), None, true).unwrap();
    let t = poppler_text(&d.to_bytes().unwrap());
    assert!(t.contains("NEW") && !t.contains("OLD") && t.contains("Other words") && t.contains("Added"), "{t}");
    d.stamp(&[0], &mark("TWO"), None, false).unwrap();
    let t = poppler_text(&d.to_bytes().unwrap());
    assert!(t.contains("NEW") && t.contains("TWO"));
    d.unstamp(&["watermark"]).unwrap();
    let t = poppler_text(&d.to_bytes().unwrap());
    assert!(!t.contains("NEW") && !t.contains("TWO") && t.contains("Other words"));
}

#[test]
fn behind_the_page_opacity_angle_size_and_place() {
    let page = "0 0 1 rg 200 300 200 200 re f";
    let set = |f: &dyn Fn(&mut Stamp)| {
        let mut s = mark("MMMM");
        f(&mut s);
        let mut d = open(&one(page, dictionary! {}));
        d.stamp(&[0], &s, None, true).unwrap();
        let out = d.to_bytes().unwrap();
        let (a, b) = (poppler(&out, 0), engine_pic(&mut d, 0));
        assert!((a.count(r(0., 0., 612., 792.), RED) as i32 - b.count(r(0., 0., 612., 792.), RED) as i32).abs() < 300);
        a
    };
    let middle = r(200., 292., 200., 200.);
    let over = set(&|_| {}).count(middle, RED);
    let under = set(&|s| if let Stamp::Watermark { below, .. } = s { *below = true }).count(middle, RED);
    assert!(over > 1000 && under == 0, "{over} {under}");
    let faint = set(&|s| if let Stamp::Watermark { opacity, .. } = s { *opacity = 0.5 });
    assert!(faint.count(middle, RED) == 0 && faint.count(middle, [128, 0, 128]) > 1000);
    let up = place(&set(&|s| if let Stamp::Watermark { angle, .. } = s { *angle = 90.0 }), RED).unwrap();
    assert!(up.3 - up.1 > 3.0 * (up.2 - up.0));
    let whole = place(&set(&|s| if let Stamp::Watermark { angle, size, .. } = s { (*angle, *size) = (45.0, None) }), RED).unwrap();
    assert!(whole.0 > 5.0 && whole.2 < 607.0 && whole.2 - whole.0 > 450.0, "{whole:?}");
    let corner = place(&set(&|s| if let Stamp::Watermark { place, .. } = s { *place = "br".into() }), RED).unwrap();
    assert!(corner.2 > 560.0 && corner.2 < 612.0 && corner.3 > 740.0 && corner.3 < 792.0, "{corner:?}");
}

#[test]
fn a_picture_as_watermark() {
    let mut png = std::io::Cursor::new(vec![]);
    image::RgbaImage::from_fn(200, 100, |x, _| image::Rgba([255, 0, 0, if x < 100 { 255 } else { 0 }])).write_to(&mut png, image::ImageFormat::Png).unwrap();
    let png = png.into_inner();
    let mut s = mark("");
    if let Stamp::Watermark { size, .. } = &mut s {
        *size = Some(50.0);
    }
    let mut d = open(&odd());
    assert!(d.stamp(&[0], &s, None, true).is_err(), "neither text nor picture");
    d.stamp(&[0, 1], &s, Some(&png), true).unwrap();
    let out = d.to_bytes().unwrap();
    for i in 0..2 {
        let p = poppler(&out, i);
        let b = place(&p, RED).unwrap();
        let w = p.w as f32;
        // Only the left half of the picture can be seen.
        assert!((b.0 - w * 0.25).abs() < 2.0 && (b.2 - w * 0.5).abs() < 2.0 && ((b.3 - b.1) - w * 0.25).abs() < 2.0, "page {i}: {b:?} of {w}");
    }
    let small = out.len();
    d.stamp(&[0, 1, 2, 3, 4], &s, Some(&png), true).unwrap();
    assert!(d.to_bytes().unwrap().len() < small + 3000, "the picture is stored once");
}

#[test]
fn headers_footers_and_numbers() {
    let mut d = open(&odd());
    let mut h = header(["Left", "Report {date}", "Right"], ["{file}", "", "Page {page} / {pages}"]);
    if let Stamp::Header { first, .. } = &mut h {
        *first = 5;
    }
    assert!(d.stamp(&[1, 2, 3], &h, None, true).unwrap().tight.is_empty());
    let out = d.to_bytes().unwrap();
    let text = |i: usize| {
        let n = (i + 1).to_string();
        String::from_utf8(tool("pdftotext", &["-layout", "-f", &n, "-l", &n], &out, &["-"])).unwrap()
    };
    assert!(!text(0).contains("Report") && !text(4).contains("Report"));
    for (i, n) in [(1, 5), (2, 6), (3, 7)] {
        let t = text(i);
        assert!(t.contains("Report 22 Dec 2026") && t.contains("a {page}.pdf") && t.contains(&format!("Page {n} / 7")), "{t}");
    }
    // At the right places, on a turned page too.
    let mut e = open(&out);
    for i in 1..4 {
        let (w, h) = e.info().pages[i];
        let (l, c, n) = (find(&mut e, i, "Left").rect, find(&mut e, i, "Report").rect, find(&mut e, i, "Page ").rect);
        assert!((l.x - 36.0).abs() < 2.0 && l.y > 25.0 && l.y < 45.0, "{l:?}");
        assert!((c.x + c.w / 2.0 - w / 2.0).abs() < 2.0, "{c:?}");
        assert!((n.x + n.w - (w - 36.0)).abs() < 2.0 && (n.y + n.h - (h - 30.0)).abs() < 5.0, "{n:?} on {w}x{h}");
    }
    if let Stamp::Header { size, .. } = &mut h {
        *size = 60.0;
    }
    assert_eq!(d.stamp(&[1, 2, 3], &h, None, true).unwrap().tight, [1, 2, 3], "texts that run into each other are reported");
    assert!(d.stamp(&[0], &header(["", " ", ""], ["", "", ""]), None, true).is_err());
    assert!(d.stamp(&[9], &h, None, true).is_err());
}

#[test]
fn bates_numbers_go_on_in_the_next_file() {
    let bates = |start| Stamp::Bates { prefix: "ABC-".into(), digits: 6, start, suffix: "-X".into(), place: "br".into(), family: String::new(), size: 9.0, color: [0; 3], side: 30.0, edge: 20.0 };
    let mut d = open(&odd());
    let next = d.stamp(&[0, 1, 2, 3, 4], &bates(98), None, true).unwrap().next;
    assert_eq!(next, 103);
    let t = poppler_text(&d.to_bytes().unwrap());
    assert!((98..103).all(|n| t.contains(&format!("ABC-{n:06}-X"))), "{t}");
    let mut e = open(&odd());
    e.stamp(&[0], &bates(next), None, true).unwrap();
    assert!(poppler_text(&e.to_bytes().unwrap()).contains("ABC-000103-X"));
    // A header beside it is left alone.
    d.stamp(&[0], &header(["Header", "", ""], ["", "", ""]), None, true).unwrap();
    d.unstamp(&["bates"]).unwrap();
    let t = poppler_text(&d.to_bytes().unwrap());
    assert!(!t.contains("ABC-") && t.contains("Header"));
}

#[test]
fn scripts_with_joined_letters_stay_searchable() {
    let mut m = Mk::new();
    m.page("", dictionary! {}, dictionary! {});
    let mut d = open(&m.done());
    let mut s = mark("গোপনীয় খসড়া");
    if let Stamp::Watermark { opacity, .. } = &mut s {
        *opacity = 0.3;
    }
    d.stamp(&[0], &s, None, true).unwrap();
    let out = d.to_bytes().unwrap();
    let t: String = poppler_text(&out);
    assert!(t.contains("খসড়া") || t.contains("খসড়া"), "{t}");
    assert!(tool("pdffonts", &[], &out, &[]).windows(3).any(|w| w == b"yes"));
    assert!(place(&poppler(&out, 0), WHITE).is_some() && poppler(&out, 0).px.iter().any(|&v| v < 200));
    let e = d.stamp(&[0], &mark("\u{10FFFD}"), None, true).unwrap_err().to_string();
    assert!(e.contains("No font"), "{e}");
}

#[test]
fn a_page_colour_goes_behind_everything() {
    let mut d = open(&odd());
    d.stamp(&[0, 1], &mark("X"), None, true).unwrap();
    d.stamp(&[0, 1], &Stamp::Background { color: [255, 255, 0], fit: String::new(), opacity: 1.0 }, None, true).unwrap();
    let out = d.to_bytes().unwrap();
    for i in 0..2 {
        let p = poppler(&out, i);
        assert!(like(p.at(1., 1.), [255, 255, 0]) && like(p.at(p.w as f32 - 2., p.h as f32 - 2.), [255, 255, 0]));
        assert!(place(&p, RED).is_some());
    }
    assert!(like(poppler(&out, 2).at(1., 1.), WHITE));
    d.stamp(&[0], &Stamp::Background { color: [0, 255, 0], fit: String::new(), opacity: 1.0 }, None, true).unwrap();
    let out = d.to_bytes().unwrap();
    assert!(like(poppler(&out, 0).at(1., 1.), [0, 255, 0]) && like(poppler(&out, 1).at(1., 1.), WHITE));
}

#[test]
fn a_preview_shows_the_result_and_changes_nothing() {
    let mut d = open(&odd());
    d.stamp(&[0], &mark("OLD"), None, true).unwrap();
    let rev = d.info().rev;
    let (w, h, px) = d.preview_stamp(1, 300.0, &mark("NEW"), None, true, (0, 1)).unwrap();
    assert_eq!((w, h), (300, 240));
    assert!(px.chunks(4).any(|c| like([c[0], c[1], c[2]], RED)));
    let red = |px: &[u8]| px.chunks(4).filter(|c| like([c[0], c[1], c[2]], RED)).count();
    let both = red(&d.preview_stamp(0, 612.0, &mark("OLD"), None, false, (0, 1)).unwrap().2);
    let new = red(&d.preview_stamp(0, 612.0, &mark("I"), None, true, (0, 1)).unwrap().2);
    assert!(new > 0 && new < both, "{new} {both}");
    assert_eq!(d.info().rev, rev);
    assert!(!poppler_text(&d.to_bytes().unwrap()).contains("NEW"));
}

#[test]
fn protected_files() {
    let path = |n: &str| root().join("tests-pdf").join(n);
    let mut d = eng().open(&path("restricted.pdf"), None).unwrap();
    assert_eq!(d.stamp(&[0], &mark("NO"), None, true).unwrap_err().to_string(), RESTRICTED);
    let mut d = eng().open(&path("locked-aes256.pdf"), Some("author")).unwrap();
    d.stamp(&[0], &mark("YES"), None, true).unwrap();
    let out = d.to_bytes().unwrap();
    let mut d = eng().open_bytes(out, Some("reader")).unwrap();
    assert_eq!(d.stamps().unwrap().len(), 1);
}

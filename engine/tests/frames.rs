//! Cropping, resizing and splitting.
mod kit;
use kit::*;

fn pages_info(b: &[u8], n: usize) -> Vec<String> {
    let n = n.to_string();
    String::from_utf8(tool("pdfinfo", &["-f", "1", "-l", &n, "-box"], b, &[])).unwrap().lines().map(|l| l.split_whitespace().collect::<Vec<_>>().join(" ")).collect()
}
/// A coloured page with a mark near each corner of what is seen.
fn page(m: &mut Mk, more: Dictionary) -> ObjectId {
    m.page(&format!("1 0 0 rg 110 610 30 30 re f 0 0 1 rg 360 210 30 30 re f {}", text_at(150, 400, "Middle words")), helv(), more)
}
fn odd() -> Vec<u8> {
    let mut m = Mk::new();
    page(&mut m, dictionary! {});
    page(&mut m, dictionary! { "CropBox" => ints(&[100, 200, 400, 650]), "Rotate" => 90 });
    m.done()
}

#[test]
fn crop_and_reset() {
    let mut d = open(&odd());
    let before: Vec<Pic> = (0..2).map(|i| poppler(&d.to_bytes().unwrap(), i)).collect();
    d.crop_pages(&[0, 1], [20.0, 30.0, 40.0, 50.0]).unwrap();
    let out = d.to_bytes().unwrap();
    for (i, was) in before.iter().enumerate() {
        let now = poppler(&out, i);
        assert_eq!((now.w, now.h), (was.w - 60, was.h - 80), "page {i}");
        for (x, y) in [(0, 0), (now.w - 1, now.h - 1), (now.w / 2, now.h / 2), (91, 90)] {
            assert_eq!(now.at(x as f32, y as f32), was.at(x as f32 + 20.0, y as f32 + 30.0));
        }
        let all = (0..now.h * now.w).filter(|k| now.at((k % now.w) as f32, (k / now.w) as f32) != was.at((k % now.w) as f32 + 20.0, (k / now.w) as f32 + 30.0)).count();
        assert_eq!(all, 0);
    }
    assert!(pages_info(&out, 1).iter().any(|l| l == "Page 1 CropBox: 20.00 50.00 572.00 762.00"));
    let mut e = open(&out);
    // A second time it goes on from what is seen.
    e.crop_pages(&[0], [10.0, 0.0, 0.0, 0.0]).unwrap();
    assert_eq!(e.info().pages[0].0, 542.0);
    assert_eq!(e.uncrop_pages(&[0, 1]).unwrap(), 2);
    assert_eq!(e.info().pages, [(612.0, 792.0), (792.0, 612.0)]);
    assert!(e.uncrop_pages(&[0]).is_err());
    e.undo().unwrap();
    assert_eq!(e.info().pages[0].0, 542.0);
    let rev = e.info().rev;
    assert!(e.crop_pages(&[0], [300.0, 0.0, 300.0, 0.0]).is_err() && e.crop_pages(&[0], [0.0; 4]).is_err() && e.crop_pages(&[0], [-5.0, 9.0, 0.0, 0.0]).is_err());
    assert_eq!(e.info().rev, rev);
}

/// Pages with everything that is not simply part of the content.
fn rich() -> Vec<u8> {
    let mut m = Mk::new();
    let shade = dictionary! { "ShadingType" => 2, "ColorSpace" => "DeviceRGB", "Coords" => ints(&[100, 0, 500, 0]), "Extend" => vec![true.into(), true.into()],
        "Function" => dictionary! { "FunctionType" => 2, "Domain" => ints(&[0, 1]), "C0" => ints(&[1, 0, 0]), "C1" => ints(&[0, 0, 1]), "N" => 1 } };
    let tile = m.stream(dictionary! { "PatternType" => 1, "PaintType" => 1, "TilingType" => 1, "BBox" => ints(&[0, 0, 40, 40]), "XStep" => 40, "YStep" => 40, "Resources" => dictionary! {}, "Matrix" => ints(&[1, 0, 0, 1, 7, 9]) }, b"0 0.6 0 rg 0 0 20 20 re f");
    let mut res = helv();
    res.set("Pattern", dictionary! { "Shade" => dictionary! { "PatternType" => 2, "Shading" => shade }, "Tile" => tile });
    let p = m.d.new_object_id();
    let look = m.form(dictionary! { "BBox" => ints(&[0, 0, 100, 20]) }, "1 0 1 rg 0 0 100 20 re f");
    let stamp = dictionary! { "Type" => "Annot", "Subtype" => "Stamp", "F" => 4, "Rect" => ints(&[300, 600, 400, 620]), "AP" => dictionary! { "N" => look } };
    let field = m.d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "T" => Object::string_literal("name"), "F" => 4, "DA" => Object::string_literal("/F1 12 Tf 0 g"), "Rect" => ints(&[72, 500, 272, 520]) });
    let link = dictionary! { "Type" => "Annot", "Subtype" => "Link", "Border" => ints(&[0, 0, 0]), "Rect" => ints(&[72, 560, 200, 580]), "Dest" => vec![p.into(), "XYZ".into(), 72.into(), 700.into(), Object::Null] };
    let content = format!("/Pattern cs /Shade scn 100 100 400 100 re f /Tile scn 100 250 200 200 re f {}", text_at(72, 700, "Heading"));
    let c = m.stream(dictionary! {}, content.as_bytes());
    m.d.set_object(p, dictionary! { "Type" => "Page", "Parent" => m.root, "MediaBox" => ints(&[0, 0, 612, 792]), "Contents" => c, "Resources" => res, "Annots" => vec![stamp.into(), field.into(), link.into()] });
    m.pages.push(p);
    let form = dictionary! { "Fields" => vec![field.into()], "DR" => helv(), "DA" => Object::string_literal("/F1 12 Tf 0 g") };
    m.done_with(dictionary! { "AcroForm" => form }, dictionary! {})
}
fn half(b: &[u8], page: usize, dpi: &str) -> Pic {
    let n = (page + 1).to_string();
    let o = tool("pdftoppm", &["-r", dpi, "-png", "-cropbox", "-f", &n, "-l", &n], b, &[]);
    let i = image::load_from_memory(&o).unwrap().to_rgb8();
    Pic { w: i.width() as _, h: i.height() as _, px: i.into_raw() }
}

#[test]
fn a_resized_page_looks_the_same_at_another_scale() {
    let b = rich();
    let mut d = open(&b);
    d.set_field(0, 1, "typed").unwrap();
    let was = poppler(&d.to_bytes().unwrap(), 0);
    let mine = engine_pic(&mut d, 0);
    d.resize_pages(&[0], (306.0, 396.0), true, true).unwrap();
    let out = d.to_bytes().unwrap();
    assert_eq!(d.info().pages[0], (306.0, 396.0));
    let now = half(&out, 0, "144");
    let mut e = open(&out);
    let (w, h, px) = e.render(0, 2.0, None).unwrap();
    let seen = Pic { w: w as _, h: h as _, px: px.chunks_exact(4).flat_map(|c| [c[0], c[1], c[2]]).collect() };
    for (who, a, b) in [("poppler", &was, &now), ("pdfium", &mine, &seen)] {
        assert_eq!((a.w, a.h), (b.w, b.h));
        let bad = a.px.chunks(3).zip(b.px.chunks(3)).filter(|(a, b)| (0..3).any(|i| a[i].abs_diff(b[i]) > 90)).count();
        assert!(bad < 900, "{who}: {bad} pixels differ");
    }
    // The field is written with smaller letters from now on, and the link goes to the same heading.
    e.set_field(0, 1, "again").unwrap();
    let f = load(&e.to_bytes().unwrap());
    let all: Vec<&Dictionary> = f.objects.values().filter_map(|o| o.as_dict().ok()).collect();
    let da = all.iter().find(|x| x.has(b"DA") && x.has(b"Rect")).unwrap().get(b"DA").unwrap().as_str().unwrap();
    assert_eq!(da, b"/F1 6 Tf 0 g");
    let dest = all.iter().find_map(|x| x.get(b"Dest").ok()).unwrap().as_array().unwrap();
    assert_eq!((dest[2].as_float().unwrap(), dest[3].as_float().unwrap()), (36.0, 350.0));
}

#[test]
fn resized_pages_keep_their_way_up_and_what_was_cropped_stays_hidden() {
    let mut d = open(&odd());
    let was = poppler(&d.to_bytes().unwrap(), 1);
    assert_eq!((was.w, was.h), (450, 300));
    d.resize_pages(&[0, 1], (595.0, 842.0), true, true).unwrap();
    assert_eq!(d.info().pages, [(595.0, 842.0), (842.0, 595.0)]);
    let out = d.to_bytes().unwrap();
    let p = poppler(&out, 1);
    // 450 x 300 becomes 842 x 561, with a white strip above and below.
    let k = 842.0 / 450.0;
    let spots = |p: &Pic, c: [u8; 3], a: Rect| p.count(a, c) as f32;
    for (c, a) in [([0, 0, 255], r(0., 0., 225., 300.)), ([255, 0, 0], r(225., 0., 225., 300.))] {
        let (one, two) = (spots(&was, c, a), spots(&p, c, r(a.x * k, 17.0, a.w * k, 561.0)));
        assert!(one > 100.0 && (two / one / k / k - 1.0).abs() < 0.05, "{one} {two}");
    }
    assert!(poppler_text(&out).matches("Middle words").count() == 2);
    // Without fitting, the content keeps its size and sits in the middle.
    let mut d = open(&odd());
    d.resize_pages(&[1], (600.0, 600.0), false, true).unwrap();
    let p = poppler(&d.to_bytes().unwrap(), 1);
    for (x, y) in [(425.0, 25.0), (25.0, 275.0), (225.0, 150.0)] {
        assert_eq!(p.at(x + 75.0, y + 150.0), was.at(x, y));
    }
    let edges = [r(0., 0., 600., 149.), r(0., 451., 600., 149.)];
    assert!(edges.iter().all(|a| p.count(*a, [255; 3]) == 600 * 149));
    assert!(d.resize_pages(&[0], (0.0, 100.0), true, true).is_err());
    d.undo().unwrap();
    assert_eq!(d.info().pages[1], (450.0, 300.0));
}

#[test]
fn a_stamp_can_go_on_a_resized_page() {
    let mut d = open(&odd());
    let s = Stamp::Background { color: [255, 255, 0], fit: String::new(), opacity: 1.0 };
    d.stamp(&[0, 1], &s, None, true).unwrap();
    d.resize_pages(&[0, 1], (842.0, 1191.0), true, true).unwrap();
    d.stamp(&[0, 1], &s, None, true).unwrap();
    let out = d.to_bytes().unwrap();
    for i in 0..2 {
        let p = poppler(&out, i);
        assert!(like(p.at(2., 2.), [255, 255, 0]) && like(p.at(p.w as f32 / 2., p.h as f32 - 3.), [255, 255, 0]));
    }
}

fn book(n: usize) -> Vec<u8> {
    let mut m = Mk::new();
    for i in 0..n {
        // Noise, so that each page has its own weight.
        let mut x = 12345u32 + i as u32;
        let data: Vec<u8> = (0..6000).map(|_| { x = x.wrapping_mul(1664525).wrapping_add(1013904223); (x >> 24) as u8 }).collect();
        let pic = m.stream(dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 100, "Height" => 60, "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8 }, &data);
        let mut res = helv();
        res.set("XObject", dictionary! { "I" => pic });
        m.page(&format!("{} q 100 0 0 60 72 500 cm /I Do Q", text_at(72, 700, &format!("Sheet {i}"))), res, dictionary! {});
    }
    let root = m.d.new_object_id();
    let marks: Vec<ObjectId> = (0..3).map(|_| m.d.new_object_id()).collect();
    for (k, page) in [(0, 0), (1, 2), (2, 5)] {
        let mut x = dictionary! { "Title" => text(&format!("Part {k}: ক")), "Parent" => root };
        match k {
            0 => x.set("Dest", vec![m.pages[page].into(), "Fit".into()]),
            1 => x.set("A", dictionary! { "S" => "GoTo", "D" => vec![m.pages[page].into(), "Fit".into()] }),
            _ => x.set("Dest", Object::string_literal("third")),
        }
        if k > 0 { x.set("Prev", marks[k - 1]) }
        if k < 2 { x.set("Next", marks[k + 1]) }
        m.d.set_object(marks[k], x);
    }
    m.d.set_object(root, dictionary! { "Type" => "Outlines", "First" => marks[0], "Last" => marks[2], "Count" => 3 });
    let names = dictionary! { "Dests" => dictionary! { "Names" => vec![Object::string_literal("third"), Object::Array(vec![m.pages[5].into(), "Fit".into()])] } };
    m.done_with(dictionary! { "Outlines" => root, "Names" => names }, dictionary! {})
}
fn text(t: &str) -> Object {
    lopdf::text_string(t)
}

#[test]
fn split_by_bookmarks_and_by_size() {
    let mut d = open(&book(8));
    let c = d.chapters().unwrap();
    assert_eq!(c.iter().map(|c| (&*c.title, c.page)).collect::<Vec<_>>(), [("Part 0: ক", 0), ("Part 1: ক", 2), ("Part 2: ক", 5)]);
    assert!(open(&odd()).chapters().unwrap().is_empty());

    let limit = 21_000;
    let (mut from, mut parts) = (0, vec![]);
    while from < 8 {
        let n = d.piece_that_fits(from, limit).unwrap();
        let b = d.piece(&(from..from + n).collect::<Vec<_>>()).unwrap();
        assert!(b.len() <= limit);
        if from + n < 8 {
            assert!(d.piece(&(from..from + n + 1).collect::<Vec<_>>()).unwrap().len() > limit, "one more page would have fitted");
        }
        let t = poppler_text(&b);
        assert!((0..8).all(|i| t.contains(&format!("Sheet {i}")) == (from..from + n).contains(&i)), "{t}");
        assert_eq!(open(&b).page_count(), n);
        parts.push(n);
        from += n;
    }
    assert_eq!(parts.iter().sum::<usize>(), 8);
    assert!(parts[0] > 1);
    assert_eq!(d.piece_that_fits(3, 10).unwrap(), 1, "a page that is too large goes on its own");
    assert!(!d.dirty() && d.piece_that_fits(8, 10).is_err());
    // Packing pays off.
    assert!(d.piece(&[0, 1, 2]).unwrap().len() < d.extract(&[0, 1, 2]).unwrap().len());
}

#[test]
fn parts_of_a_protected_file_are_protected() {
    let mut d = eng().open(&root().join("tests-pdf/locked-aes256.pdf"), Some("reader")).unwrap();
    let b = d.piece(&[0]).unwrap();
    assert!(eng().open_bytes(b.clone(), None).is_err());
    assert_eq!(eng().open_bytes(b, Some("reader")).unwrap().page_count(), 1);
}

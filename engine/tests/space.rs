//! Own numbers for making pictures smaller, what takes the space, and pages as TIFF and BMP.
mod kit;
use kit::*;
use std::io::Cursor;

fn photo(w: usize, h: usize, n: usize) -> Vec<u8> {
    let mut seed = 7u32;
    (0..w * h * n).map(|i| {
        seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
        let (x, y) = ((i / n % w) as f32 / w as f32, (i / n / w) as f32 / h as f32);
        (128.0 + 90.0 * ((x * 6.0 + (i % n) as f32).sin() * (y * 5.0).cos()) + (seed >> 16 & 7) as f32) as u8
    }).collect()
}
fn image(w: i64, h: i64, space: &str) -> Dictionary {
    dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => w, "Height" => h, "ColorSpace" => space, "BitsPerComponent" => 8 }
}
/// A colour picture and a gray one, both at 300 dots per inch.
fn two() -> Vec<u8> {
    let mut m = Mk::new();
    let (c, g) = (m.stream(image(600, 400, "DeviceRGB"), &photo(600, 400, 3)), m.stream(image(600, 400, "DeviceGray"), &photo(600, 400, 1)));
    let mut r = helv();
    r.set("XObject", dictionary! { "C" => c, "G" => g });
    m.page(&format!("q 144 0 0 96 72 500 cm /C Do Q q 144 0 0 96 72 300 cm /G Do Q {}", text_at(72, 700, "Two pictures")), r, dictionary! {});
    m.done()
}
fn wide(b: &[u8]) -> Vec<(String, u32, String)> {
    let t = String::from_utf8(tool("pdfimages", &["-list"], b, &[])).unwrap();
    t.lines().skip(2).map(|l| l.split_whitespace().collect::<Vec<_>>()).map(|c| (c[5].to_owned(), c[3].parse().unwrap(), c[8].to_owned())).collect()
}
fn shrink(b: &[u8], how: Limits) -> Vec<u8> {
    let mut d = open(b);
    let n = d.shrink_start(how).unwrap();
    while d.shrink_step().unwrap() < n {}
    d.shrink_end().unwrap();
    d.to_bytes().unwrap()
}

#[test]
fn each_kind_of_picture_has_its_own_numbers() {
    let b = two();
    let f = |dpi, quality| Some(Fine { dpi, quality });
    let out = shrink(&b, Limits { color: f(150.0, 80), gray: f(75.0, 40) });
    assert_eq!(wide(&out), [("rgb".into(), 300, "jpeg".into()), ("gray".into(), 150, "jpeg".into())]);
    let out = shrink(&b, Limits { color: None, gray: f(100.0, 60) });
    assert_eq!(wide(&out), [("rgb".into(), 600, "image".into()), ("gray".into(), 200, "jpeg".into())]);
    let out = shrink(&b, Limits { color: f(100.0, 60), gray: None });
    assert_eq!(wide(&out), [("rgb".into(), 200, "jpeg".into()), ("gray".into(), 600, "image".into())]);
    // A better quality takes more room.
    let size = |q| shrink(&b, Limits { color: f(150.0, q), gray: f(150.0, q) }).len();
    assert!(size(30) < size(60) && size(60) < size(90));
    for bad in [f(0.0, 50), f(f32::NAN, 50), f(100.0, 0), f(100.0, 101)] {
        assert!(open(&b).shrink_start(Limits { color: bad, gray: None }).is_err());
    }
}

#[test]
fn what_takes_the_space_adds_up() {
    let mut m = Mk::new();
    let c = m.stream(image(300, 200, "DeviceRGB"), &photo(300, 200, 3));
    let font = m.stream(dictionary! {}, &photo(100, 50, 1));
    let about = m.d.add_object(dictionary! { "Type" => "FontDescriptor", "FontName" => "ABCDEF+Garden", "Flags" => 32, "FontFile2" => font });
    let f = m.d.add_object(dictionary! { "Type" => "Font", "Subtype" => "TrueType", "BaseFont" => "ABCDEF+Garden", "FontDescriptor" => about });
    let ap = m.form(dictionary! { "BBox" => ints(&[0, 0, 40, 40]) }, "1 0 0 rg 0 0 40 40 re f");
    let stamp = dictionary! { "Type" => "Annot", "Subtype" => "Stamp", "Rect" => ints(&[100, 600, 140, 640]), "F" => 4, "AP" => dictionary! { "N" => ap } };
    m.page(&text_at(72, 700, "First"), helv(), dictionary! {});
    let mut r = helv();
    r.set("XObject", dictionary! { "C" => c });
    r.set("Font", dictionary! { "F1" => f });
    m.page("q 144 0 0 96 72 500 cm /C Do Q", r, dictionary! { "Annots" => vec![stamp.into()] });
    let mut d = open(&m.done());
    d.add_attachment("data.bin", &photo(80, 50, 1), "").unwrap();
    let s = d.space().unwrap();
    assert_eq!(s.total, d.to_bytes().unwrap().len());
    assert_eq!(s.parts.iter().map(|p| p.bytes).sum::<usize>(), s.total);
    let v = serde_json::to_value(&s).unwrap();
    let of = |k: &str| v["parts"].as_array().unwrap().iter().find(|p| p["kind"] == k).map(|p| (p["bytes"].as_u64().unwrap(), p["count"].as_u64().unwrap())).unwrap_or_default();
    // As many bytes as the saved file really has for them, found by what they are when unpacked.
    let f = load(&d.to_bytes().unwrap());
    let stored = |plain: &[u8]| {
        let all: Vec<u64> = f.objects.values().filter_map(|o| o.as_stream().ok()).filter(|s| s.get_plain_content().is_ok_and(|c| c == plain)).map(|s| s.content.len() as u64).collect();
        assert_eq!(all.len(), 1);
        all[0]
    };
    assert_eq!((of("pictures"), of("fonts")), ((stored(&photo(300, 200, 3)), 1), (stored(&photo(100, 50, 1)), 1)));
    assert!(of("files").1 == 1 && (500..=4100).contains(&of("files").0), "{v}");
    assert!(of("pages").1 == 2 && of("pages").0 < 300 && of("comments").1 == 1 && of("structure").0 > 300, "{v}");
    let large = v["large"].as_array().unwrap();
    assert_eq!((&large[0]["page"], &large[0]["size"], &large[1]["name"]), (&1.into(), &serde_json::json!([300, 200]), &"Garden".into()));
    // Nothing is changed by looking.
    assert_eq!(d.info().undo.as_deref(), Some("Attach file"));
}

#[test]
fn pages_as_tiff_and_bmp() {
    let mut m = Mk::new();
    m.page("1 0 0 rg 0 0 72 72 re f", helv(), dictionary! { "MediaBox" => ints(&[0, 0, 144, 72]) });
    m.page("0 0 1 rg 36 0 36 144 re f", helv(), dictionary! { "MediaBox" => ints(&[0, 0, 72, 144]) });
    let mut d = open(&m.done());
    let mut to = Cursor::new(vec![]);
    let mut t = Tiff::new(&mut to).unwrap();
    for i in 0..2 {
        t.add(&mut d, i, 150.0).unwrap();
    }
    t.finish().unwrap();
    to.set_position(0);
    let mut r = tiff::decoder::Decoder::new(to).unwrap();
    for (i, (size, dots)) in [((300, 150), [[255, 0, 0], [255, 255, 255]]), ((150, 300), [[255, 255, 255], [0, 0, 255]])].into_iter().enumerate() {
        assert_eq!(r.dimensions().unwrap(), size);
        assert_eq!(r.get_tag(tiff::tags::Tag::XResolution).unwrap(), tiff::decoder::ifd::Value::Rational(15000, 100));
        let tiff::decoder::DecodingResult::U8(px) = r.read_image().unwrap() else { panic!("not bytes") };
        // Two dots of the middle row: near the left edge, and near the right one.
        let at = |x: usize| { let k = (size.1 as usize / 2 * size.0 as usize + x) * 3; [px[k], px[k + 1], px[k + 2]] };
        assert_eq!([at(10), at(size.0 as usize - 10)], dots, "page {i}");
        assert_eq!(r.more_images(), i == 0);
        if i == 0 {
            r.next_image().unwrap();
        }
    }
    let b = d.page_bitmap(0, 150.0).unwrap();
    let i = image::load_from_memory_with_format(&b, image::ImageFormat::Bmp).unwrap().into_rgb8();
    assert_eq!((i.dimensions(), i.get_pixel(10, 75).0, i.get_pixel(290, 75).0), ((300, 150), [255, 0, 0], [255, 255, 255]));
    // 150 dots per inch are 5906 per metre.
    assert_eq!((&b[38..42], &b[42..46]), (&5906u32.to_le_bytes()[..], &5906u32.to_le_bytes()[..]));
    assert!(d.page_bitmap(0, 5.0).is_err() && d.page_bitmap(2, 100.0).is_err());
}

/// A font that every Mac and every Windows computer has, as a whole.
fn whole_font() -> Vec<u8> {
    let places = ["/System/Library/Fonts/Supplemental/Arial.ttf", "C:/Windows/Fonts/arial.ttf"];
    places.iter().find_map(|p| std::fs::read(p).ok()).expect("Arial is needed for this test")
}
/// Three pages with the font: by single bytes, by the numbers of its letters, and in a form that is drawn turned.
fn lettered(typed: bool, xmp: &str, more: &str) -> Vec<u8> {
    lettered_with(whole_font(), typed, xmp, more)
}
fn lettered_with(data: Vec<u8>, typed: bool, xmp: &str, more: &str) -> Vec<u8> {
    let face = ttf_parser::Face::parse(&data, 0).unwrap();
    let mut m = Mk::new();
    let n = data.len() as i64;
    let file = m.stream(dictionary! { "Length1" => n }, &data);
    let about = m.d.add_object(dictionary! { "Type" => "FontDescriptor", "FontName" => "ArialMT", "Flags" => 32, "FontFile2" => file, "Ascent" => 905, "Descent" => -212, "CapHeight" => 716, "ItalicAngle" => 0, "StemV" => 80, "FontBBox" => ints(&[-665, -325, 2000, 1006]) });
    let wide = |c: char| face.glyph_hor_advance(face.glyph_index(c).unwrap()).unwrap() as i64 * 1000 / face.units_per_em() as i64;
    let widths: Vec<i64> = (32..127u8).map(|c| wide(c as char)).collect();
    let enc = dictionary! { "Type" => "Encoding", "BaseEncoding" => "WinAnsiEncoding", "Differences" => vec![1.into(), "eacute".into(), "uni00DF".into(), "fi".into()] };
    let f1 = m.d.add_object(dictionary! { "Type" => "Font", "Subtype" => "TrueType", "BaseFont" => "ArialMT", "Encoding" => enc, "FirstChar" => 32, "LastChar" => 126, "Widths" => ints(&widths), "FontDescriptor" => about });
    let kid = m.d.add_object(dictionary! { "Type" => "Font", "Subtype" => "CIDFontType2", "BaseFont" => "ArialMT", "CIDSystemInfo" => dictionary! { "Registry" => Object::string_literal("Adobe"), "Ordering" => Object::string_literal("Identity"), "Supplement" => 0 }, "DW" => 600, "CIDToGIDMap" => "Identity", "FontDescriptor" => about });
    let f2 = m.d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "ArialMT", "Encoding" => "Identity-H", "DescendantFonts" => vec![kid.into()] });
    let fonts = || dictionary! { "Font" => dictionary! { "F1" => f1, "F2" => f2 } };
    let hex: String = "\u{c5}\u{17e}ur".chars().map(|c| format!("{:04X}", face.glyph_index(c).unwrap().0)).collect();
    m.page(&format!("BT /F1 24 Tf 72 700 Td (Garden \\001\\002\\003 \\(tea\\)) Tj ET {more}"), fonts(), dictionary! {});
    m.page(&format!("BT /F2 24 Tf 72 700 Td [<{hex}> -200 <{hex}>] TJ ET"), fonts(), dictionary! { "Rotate" => 90 });
    // Without resources of its own, the form uses those of the page.
    let form = m.form(dictionary! { "BBox" => ints(&[0, 0, 300, 60]), "Matrix" => ints(&[0, 1, -1, 0, 200, 200]) }, "BT /F1 20 Tf 5 20 Td (Hinge) Tj ET");
    let mut r = fonts();
    r.set("XObject", dictionary! { "X" => form });
    m.page("q /X Do Q", r, dictionary! {});
    let mut cat = dictionary! {};
    if typed {
        cat.set("AcroForm", dictionary! { "Fields" => Vec::<Object>::new(), "DR" => dictionary! { "Font" => dictionary! { "Helv" => f1 } } });
    }
    if !xmp.is_empty() {
        let x = m.stream(dictionary! { "Type" => "Metadata", "Subtype" => "XML" }, xmp.as_bytes());
        cat.set("Metadata", x);
    }
    m.done_with(cat, dictionary! {})
}
fn thinned(b: &[u8]) -> (Shrunk, Doc) {
    let mut d = open(b);
    let n = d.shrink_with(Level::Lossless, true).unwrap();
    while d.shrink_step().unwrap() < n {}
    let s = d.shrink_end().unwrap();
    (s, d)
}
/// The same font without the names of its letters, as Windows has it.
fn nameless_font() -> Vec<u8> {
    let mut data = whole_font();
    let post = (12..).step_by(16).find(|&i| &data[i..i + 4] == b"post").unwrap();
    let at = u32::from_be_bytes(data[post + 8..post + 12].try_into().unwrap()) as usize;
    data[at..at + 4].copy_from_slice(&[0, 3, 0, 0]);
    assert!(ttf_parser::Face::parse(&data, 0).unwrap().glyph_index_by_name("eacute").is_none());
    data
}
#[test]
fn letters_that_only_the_document_names_are_found() {
    let b = lettered_with(nameless_font(), false, "", "");
    let (s, mut d) = thinned(&b);
    assert_eq!(s.fonts, 1);
    let mut o = open(&b);
    for i in 0..3 {
        assert_eq!(d.render(i, 1.0, None).unwrap(), o.render(i, 1.0, None).unwrap(), "page {i}");
    }
}
#[test]
fn unused_letters_go_out_of_fonts() {
    let b = lettered(false, "", "");
    let (s, mut d) = thinned(&b);
    let out = d.to_bytes().unwrap();
    assert_eq!(s.fonts, 1);
    assert!(out.len() * 4 < d_lossless(&b), "{} of {}", out.len(), d_lossless(&b));
    // Poppler draws every page as before, and reads the same words.
    for i in 0..3 {
        assert!(poppler(&b, i).px == poppler(&out, i).px, "page {i}");
        assert!(open(&b).render(i, 2.0, None).unwrap() == d.render(i, 2.0, None).unwrap());
    }
    assert_eq!(poppler_text(&b), poppler_text(&out));
    assert!(poppler_text(&out).contains("Garden \u{e9}\u{df}"), "{}", poppler_text(&out));
    // The name says that it is a part, everywhere the same.
    let list = String::from_utf8(tool("pdffonts", &[], &out, &[])).unwrap();
    let names: Vec<&str> = list.lines().skip(2).filter_map(|l| l.split_whitespace().next()).collect();
    assert!(names.len() == 2 && names[0] == names[1] && names[0].ends_with("+ArialMT") && list.lines().skip(2).all(|l| l.contains("yes yes")), "{list}");
    // Letters that are shown have their shape, others have none, and none has another number.
    let f = load(&out);
    let data = f.objects.values().filter_map(|o| o.as_stream().ok()).find(|s| s.dict.has(b"Length1")).unwrap().get_plain_content().unwrap();
    let (old, whole) = (ttf_parser::Face::parse(&data, 0).unwrap(), whole_font());
    let whole = ttf_parser::Face::parse(&whole, 0).unwrap();
    assert_eq!((old.number_of_glyphs(), old.glyph_index('Q')), (whole.number_of_glyphs(), whole.glyph_index('Q')));
    for c in "GardenteaHig\u{e9}\u{df}\u{c5}\u{17e}ur()".chars() {
        let g = whole.glyph_index(c).unwrap();
        assert_eq!(old.glyph_bounding_box(g), whole.glyph_bounding_box(g), "{c}");
    }
    assert!("QXZh".chars().all(|c| old.glyph_bounding_box(old.glyph_index(c).unwrap()).is_none()));
    // Taken back in one step.
    assert!(d.undo().unwrap() && !d.undo().unwrap());
}
fn d_lossless(b: &[u8]) -> usize {
    let mut d = open(b);
    let n = d.shrink_start(Level::Lossless).unwrap();
    while d.shrink_step().unwrap() < n {}
    d.shrink_end().unwrap().after
}
#[test]
fn fonts_that_are_not_sure_stay_whole() {
    let kept = |b: &[u8], why: &str| {
        let (s, mut d) = thinned(b);
        assert_eq!(s.fonts, 0, "{why}");
        let out = d.to_bytes().unwrap();
        assert!(open(b).render(0, 2.0, None).unwrap() == open(&out).render(0, 2.0, None).unwrap(), "{why}");
        // Poppler does not draw pages that name a font which is not there.
        assert!(why.contains("not known") || poppler(b, 0).px == poppler(&out, 0).px, "{why}");
    };
    kept(&lettered(true, "", ""), "a form types with it");
    kept(&lettered(false, "<x:xmpmeta><rdf:RDF><rdf:Description pdfaid:part=\"2\"/></rdf:RDF></x:xmpmeta>", ""), "a file for archives");
    kept(&lettered(false, "", "BT /None 12 Tf 72 600 Td (no font) Tj ET"), "text in a font that is not known");
    kept(&lettered(false, "", "BT /F2 12 Tf 72 600 Td <001> Tj <00> Tj ET"), "half a letter");
    kept(&lettered(false, "", "BT /F1 12 Tf 72 600 Td (\\005) Tj ET"), "a letter that leads nowhere");
}
#[test]
fn new_letters_come_from_another_font() {
    let (_, mut d) = thinned(&lettered(false, "", ""));
    let ink = |d: &mut Doc| engine_pic(d, 0).count(r(60.0, 60.0, 200.0, 40.0), [0, 0, 0]);
    let before = ink(&mut d);
    let id = find(&mut d, 0, "Garden").id;
    d.edit_block(0, id, "QXZ QXZ", &Restyle::default()).unwrap();
    let mut d = open(&d.to_bytes().unwrap());
    assert!(d.text(0).unwrap().contains("QXZ QXZ"));
    // Seven letters full of ink, and not seven gaps.
    assert!(ink(&mut d) * 3 > before, "{} {before}", ink(&mut d));
}

#[test]
fn pages_as_jpeg_2000() {
    let mut d = open(&two());
    let png = image::load_from_memory(&d.page_picture(0, 72.0, None).unwrap()).unwrap().to_rgb8();
    let (w, h) = png.dimensions();
    // Poppler unpacks the picture out of a page.
    let drawn = |jp2: &[u8]| {
        let mut m = Mk::new();
        let i = m.stream(dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => w as i64, "Height" => h as i64, "Filter" => "JPXDecode" }, jp2);
        m.page(&format!("{w} 0 0 {h} 0 0 cm /I Do"), dictionary! { "XObject" => dictionary! { "I" => i } }, dictionary! {});
        let to = file(b"", "out");
        tool("pdfimages", &["-png"], &m.done(), &[to.to_str().unwrap()]);
        let made = std::path::PathBuf::from(format!("{}-000.png", to.display()));
        let data = image::open(&made).unwrap().to_rgb8();
        for f in [to, made] {
            std::fs::remove_file(f).unwrap();
        }
        data.into_raw()
    };
    let exact = d.page_jp2(0, 72.0, None).unwrap();
    assert!(drawn(&exact) == png.as_raw()[..], "every dot stays");
    let sizes: Vec<usize> = [30, 60, 100].iter().map(|&q| {
        let b = d.page_jp2(0, 72.0, Some(q)).unwrap();
        // Decibels are what the quality stands for. At 40 thin letters get smudges around them.
        let off: f64 = drawn(&b).iter().zip(png.as_raw()).map(|(a, b)| (*a as f64 - *b as f64).powi(2)).sum::<f64>() / png.as_raw().len() as f64;
        let near = 10.0 * (255.0f64.powi(2) / off).log10();
        assert!(near > 40.0 + q as f64 * 0.15 - 0.5, "{q}: {near}");
        b.len()
    }).collect();
    assert!(sizes[0] < sizes[1] && sizes[1] < sizes[2] && sizes[2] < exact.len(), "{sizes:?} {}", exact.len());
    // 72 dots per inch are 2835 dots per metre.
    let at = exact.windows(4).position(|x| x == b"resc").unwrap();
    assert_eq!(exact[at + 4..at + 14], [0x0b, 0x13, 0, 1, 0x0b, 0x13, 0, 1, 0, 0]);
    // Very small and very large pages.
    let small = |w: i64, h: i64| {
        let mut m = Mk::new();
        m.page("0 0 4 4 re f", dictionary! {}, dictionary! { "MediaBox" => ints(&[0, 0, w, h]) });
        open(&m.done())
    };
    for (w, h) in [(3, 3), (4, 700), (700, 4)] {
        assert!(small(w, h).page_jp2(0, 20.0, None).is_ok() && small(w, h).page_jp2(0, 20.0, Some(80)).is_ok(), "{w} {h}");
    }
    assert!(small(2400, 2400).page_jp2(0, 1200.0, None).is_err());
}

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

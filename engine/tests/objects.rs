mod kit;
use image::{codecs::jpeg::JpegEncoder, ImageFormat, Rgb, RgbImage, Rgba, RgbaImage};
use kit::*;

/// Red top left, green top right, blue bottom left, white bottom right.
fn quarters(w: u32, h: u32) -> RgbImage {
    RgbImage::from_fn(w, h, |x, y| Rgb(match (x < w / 2, y < h / 2) {
        (true, true) => [255, 0, 0],
        (false, true) => [0, 200, 0],
        (true, false) => [0, 0, 255],
        _ => [255, 255, 255],
    }))
}
fn photo(w: u32, h: u32) -> RgbImage {
    RgbImage::from_fn(w, h, |x, y| {
        let f = |k: f32| (((x as f32 * k).sin() + (y as f32 * k * 0.7).cos()) * 60.0 + 128.0) as u8;
        Rgb([f(0.011), f(0.017).wrapping_add((x * y % 7) as u8), f(0.023)])
    })
}
fn jpeg(i: &RgbImage) -> Vec<u8> {
    let mut b = vec![];
    JpegEncoder::new_with_quality(&mut b, 85).encode_image(i).unwrap();
    b
}
fn png(i: &RgbaImage) -> Vec<u8> {
    let mut b = std::io::Cursor::new(vec![]);
    i.write_to(&mut b, ImageFormat::Png).unwrap();
    b.into_inner()
}
/// Adds an EXIF block with an orientation and some secret text.
fn exif(jpeg: &[u8], orientation: u8) -> Vec<u8> {
    let mut t = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0".to_vec();
    t.extend([orientation, 0, 0, 0, 0, 0, 0]);
    t.extend(b"GPS 23.8103N 90.4125E");
    let n = (t.len() + 2) as u16;
    [&jpeg[..2], &[0xFF, 0xE1], &n.to_be_bytes(), &t, &jpeg[2..]].concat()
}
/// The colours of the four corners as displayed: top left, top right, bottom left, bottom right.
fn corners(p: &Pic, a: Rect) -> [[u8; 3]; 4] {
    let (l, r, t, b) = (a.x + a.w * 0.2, a.x + a.w * 0.8, a.y + a.h * 0.2, a.y + a.h * 0.8);
    [p.at(l, t), p.at(r, t), p.at(l, b), p.at(r, b)]
}
fn same(p: &Pic, a: Rect, want: [[u8; 3]; 4], what: &str) {
    let got = corners(p, a);
    assert!(got.iter().zip(want).all(|(a, b)| like(*a, b)), "{what}: {got:?}, expected {want:?}");
}
const UPRIGHT: [[u8; 3]; 4] = [[255, 0, 0], [0, 200, 0], [0, 0, 255], [255, 255, 255]];

#[test]
fn pictures_are_upright_on_every_page() {
    for rot in [0, 90, 180, 270] {
        let page = one(&text_at(72, 700, "Words stay"), dictionary! { "Rotate" => rot, "MediaBox" => ints(&[-20, -30, 700, 900]), "CropBox" => ints(&[10, 20, 610, 720]) });
        for data in [jpeg(&quarters(300, 200)), png(&image::DynamicImage::from(quarters(300, 200)).to_rgba8())] {
            let mut d = open(&page);
            let at = d.add_image(0, &data, r(100., 150., 150., 0.)).unwrap();
            assert_eq!(at, r(100., 150., 150., 100.));
            let out = d.to_bytes().unwrap();
            same(&poppler(&out, 0), at, UPRIGHT, "poppler");
            same(&engine_pic(&mut open(&out), 0), at, UPRIGHT, "engine");
            // Move and resize.
            let o = d.objects(0).unwrap().into_iter().find(|o| o.kind == "image").unwrap();
            assert!(close(o.rect, at, 0.2), "{o:?}");
            let to = r(300., 300., 90., 180.);
            d.move_object(0, o.id, to).unwrap();
            let out = d.to_bytes().unwrap();
            same(&poppler(&out, 0), to, UPRIGHT, "moved");
            assert!(like(poppler(&out, 0).at(120., 170.), [255; 3]));
            assert!(poppler_text(&out).contains("Words stay"));
            let o = d.objects(0).unwrap().into_iter().find(|o| o.kind == "image").unwrap();
            d.delete_object(0, o.id).unwrap();
            let out = d.to_bytes().unwrap();
            assert!(open(&out).objects(0).unwrap().is_empty());
            assert!(!load(&out).objects.values().any(|o| o.as_stream().is_ok_and(|s| s.dict.has(b"Width"))), "the deleted picture is still in the file");
            d.undo().unwrap();
            assert_eq!(d.objects(0).unwrap().len(), 1);
        }
    }
}

#[test]
fn transparency() {
    let mut i = RgbaImage::from_pixel(100, 100, Rgba([255, 0, 0, 255]));
    for (x, y, p) in i.enumerate_pixels_mut() {
        if x < 50 { p.0[3] = 0 } else if y < 50 { p.0[3] = 128 }
    }
    let mut d = open(&one("0 0 1 rg 0 0 612 792 re f", dictionary! {}));
    d.add_image(0, &png(&i), r(100., 100., 100., 0.)).unwrap();
    let out = d.to_bytes().unwrap();
    for p in [poppler(&out, 0), engine_pic(&mut open(&out), 0)] {
        assert!(like(p.at(120., 150.), [0, 0, 255]) && like(p.at(180., 120.), [128, 0, 127]) && like(p.at(180., 180.), [255, 0, 0]));
    }
}

#[test]
fn photos_stay_small_and_turn_the_right_way() {
    let j = jpeg(&photo(2400, 1600));
    let mut d = open(&one("", dictionary! {}));
    d.add_image(0, &j, r(0., 0., 600., 0.)).unwrap();
    let out = d.to_bytes().unwrap();
    println!("photo of {} KB makes a PDF of {} KB", j.len() / 1024, out.len() / 1024);
    assert!(out.len() < j.len() + 5000);
    assert!(String::from_utf8(tool("pdfimages", &["-list"], &out, &[])).unwrap().contains("jpeg"));

    // What a camera stores for each way of holding it, and how that has to look.
    let up = quarters(300, 200);
    use image::imageops::*;
    let stored: [(u8, RgbImage); 8] = [
        (1, up.clone()),
        (2, flip_horizontal(&up)),
        (3, rotate180(&up)),
        (4, flip_vertical(&up)),
        (5, flip_horizontal(&rotate90(&up))),
        (6, rotate270(&up)),
        (7, flip_horizontal(&rotate270(&up))),
        (8, rotate90(&up)),
    ];
    for (n, i) in stored {
        let mut d = open(&one("", dictionary! {}));
        let at = d.add_image(0, &exif(&jpeg(&i), n), r(100., 100., 150., 0.)).unwrap();
        assert!(close(at, r(100., 100., 150., 100.), 0.1), "orientation {n}: {at:?}");
        let out = d.to_bytes().unwrap();
        same(&poppler(&out, 0), at, UPRIGHT, &format!("orientation {n}"));
        assert!(leaks(&out, "GPS 23.8103N").is_empty(), "where the photo was taken goes into the PDF");
        let mut e = eng().from_images(&[exif(&jpeg(&i), n)]).unwrap();
        same(&poppler(&e.to_bytes().unwrap(), 0), r(0., 192., 612., 408.), UPRIGHT, &format!("as a page, orientation {n}"));
    }
}

#[test]
fn large_grey_and_broken_pictures() {
    let mut d = open(&one("", dictionary! {}));
    let big = image::GrayImage::from_fn(9000, 7000, |x, y| image::Luma([((x / 40 + y / 40) % 2 * 255) as u8]));
    let mut b = std::io::Cursor::new(vec![]);
    big.write_to(&mut b, ImageFormat::Png).unwrap();
    let t = std::time::Instant::now();
    d.add_image(0, &b.into_inner(), r(0., 0., 500., 0.)).unwrap();
    let out = d.to_bytes().unwrap();
    println!("63 megapixels: {:?}, PDF of {} KB", t.elapsed(), out.len() / 1024);
    assert!(out.len() < 3_000_000);
    let mut grey = vec![];
    JpegEncoder::new(&mut grey).encode(&[200; 64 * 64], 64, 64, image::ExtendedColorType::L8).unwrap();
    d.add_image(0, &grey, r(0., 600., 50., 50.)).unwrap();
    assert!(like(poppler(&d.to_bytes().unwrap(), 0).at(25., 625.), [200; 3]));
    let n = d.info().undo;
    let j = jpeg(&quarters(64, 64));
    for bad in [&b"text"[..], &[], &j[..40]] {
        assert!(d.add_image(0, bad, r(0., 0., 50., 0.)).is_err());
    }
    assert_eq!(d.info().undo, n);
    assert!(d.move_object(0, 99, r(0., 0., 5., 5.)).is_err() && d.delete_object(0, 99).is_err());
}

#[test]
fn paths_move_too() {
    for rot in [0, 90] {
        let mut d = open(&one(&format!("1 0 0 rg 100 100 50 40 re f {}", text_at(72, 700, "Words stay")), dictionary! { "Rotate" => rot }));
        let o = d.objects(0).unwrap()[0].clone();
        assert_eq!(o.kind, "path");
        let to = r(o.rect.x + 100., o.rect.y - 40., o.rect.w * 2., o.rect.h);
        d.move_object(0, o.id, to).unwrap();
        let out = d.to_bytes().unwrap();
        let p = poppler(&out, 0);
        assert!(like(p.at(to.x + 3., to.y + 3.), [255, 0, 0]) && like(p.at(to.x + to.w - 3., to.y + to.h - 3.), [255, 0, 0]));
        assert!(p.count(r(0., 0., p.w as f32, p.h as f32), [255, 0, 0]).abs_diff(4000) < 200);
    }
}

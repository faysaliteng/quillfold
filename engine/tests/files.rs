//! Making files smaller, saving pictures, properties, hidden information, flattening, and arranging pages.
mod kit;
use kit::*;

/// A picture that looks like a photo: soft shapes with a little noise. Always the same.
fn photo(w: usize, h: usize, n: usize) -> Vec<u8> {
    let mut seed = 7u32;
    let mut out = vec![];
    for y in 0..h {
        for x in 0..w {
            for c in 0..n {
                seed = seed.wrapping_mul(1103515245).wrapping_add(12345);
                let v = 128.0 + 90.0 * ((x as f32 / w as f32 * 6.0 + c as f32).sin() * (y as f32 / h as f32 * 5.0).cos());
                out.push((v + (seed >> 16 & 7) as f32) as u8);
            }
        }
    }
    out
}
fn image(w: usize, h: usize, space: &str) -> Dictionary {
    dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => w as i64, "Height" => h as i64, "ColorSpace" => space, "BitsPerComponent" => 8 }
}
fn with_x(x: Dictionary) -> Dictionary {
    let mut r = helv();
    r.set("XObject", x);
    r
}
fn jpg(raw: &[u8], w: usize, h: usize, quality: u8) -> Vec<u8> {
    let mut out = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode(raw, w as u32, h as u32, image::ExtendedColorType::Rgb8).unwrap();
    out
}
/// How far two pictures are apart on average.
fn off(a: &Pic, b: &Pic) -> f32 {
    assert_eq!((a.w, a.h), (b.w, b.h));
    a.px.iter().zip(&b.px).map(|(a, b)| a.abs_diff(*b) as f32).sum::<f32>() / a.px.len() as f32
}
fn same(a: &Pic, b: &Pic) -> bool {
    (a.w, a.h) == (b.w, b.h) && a.px == b.px
}
fn shrink(d: &mut Doc, level: Level) -> Shrunk {
    let n = d.shrink_start(level).unwrap();
    while d.shrink_step().unwrap() < n {}
    d.shrink_end().unwrap()
}
fn info(b: &[u8]) -> String {
    String::from_utf8_lossy(&tool("pdfinfo", &[], b, &[])).split_whitespace().collect::<Vec<_>>().join(" ")
}
/// Page, width, height, colours, coding and object number of each picture (without masks).
fn listed(b: &[u8]) -> Vec<(String, u32, String, String, String)> {
    let t = String::from_utf8(tool("pdfimages", &["-list"], b, &[])).unwrap();
    t.lines().skip(2).map(|l| l.split_whitespace().map(str::to_owned).collect::<Vec<_>>()).filter(|c| c[2] == "image").map(|c| (c[0].clone(), c[3].parse().unwrap(), c[5].clone(), c[8].clone(), c[10].clone())).collect()
}

/// Two pages: a large photo with a soft mask, a JPEG, a drawing with few colours, a picture in ink colours, the same
/// photo stored a second time, and something that nothing uses.
fn heavy() -> Vec<u8> {
    let mut m = Mk::new();
    let raw = photo(900, 600, 3);
    let soft: Vec<u8> = (0..900 * 600).map(|i| if i % 900 < 450 { 255 } else { 90 }).collect();
    let mask = m.stream(image(900, 600, "DeviceGray"), &soft);
    let mut x = image(900, 600, "DeviceRGB");
    x.set("SMask", mask);
    let big = m.stream(x.clone(), &raw);
    let twin = m.stream(x, &raw);
    let mut j = image(900, 600, "DeviceRGB");
    j.set("Filter", "DCTDecode");
    let jpeg = m.stream(j, &jpg(&raw, 900, 600, 96));
    let flat: Vec<u8> = (0..400 * 400).flat_map(|i| if (i / 400 / 50 + i % 400 / 50) % 2 == 0 { [200, 30, 30] } else { [255; 3] }).collect();
    let drawing = m.stream(image(400, 400, "DeviceRGB"), &flat);
    let ink = m.stream(image(300, 300, "DeviceCMYK"), &photo(300, 300, 4));
    let part = m.form(dictionary! { "Matrix" => ints(&[2, 0, 0, 2, 0, 0]), "Resources" => dictionary! { "XObject" => dictionary! { "J" => jpeg } } }, "q 75 0 0 50 150 100 cm /J Do Q");
    let content = format!("{} q 216 0 0 144 72 500 cm /A Do Q /F Do q 100 0 0 100 72 300 cm /D Do Q q 72 0 0 72 200 300 cm /K Do Q", text_at(72, 720, "Heavy page"));
    m.page(&content, with_x(dictionary! { "A" => big, "F" => part, "D" => drawing, "K" => ink }), dictionary! {});
    m.page("q 108 0 0 72 72 500 cm /B Do Q", with_x(dictionary! { "B" => twin }), dictionary! {});
    m.stream(dictionary! {}, &photo(100, 100, 3));
    m.done()
}

#[test]
fn smaller_files_still_show_the_same() {
    let bytes = heavy();
    let mut last = usize::MAX;
    for level in [Level::Lossless, Level::Print, Level::Screen, Level::Email] {
        let mut d = open(&bytes);
        let whole = d.to_bytes().unwrap();
        let r = shrink(&mut d, level);
        let out = d.to_bytes().unwrap();
        assert_eq!(r.after, out.len());
        assert!(r.after < r.before && r.after < last, "{level:?}: {r:?} {last}");
        last = r.after;
        for i in 0..2 {
            let far = off(&poppler(&whole, i), &poppler(&out, i));
            assert!(far <= if level == Level::Lossless { 0.0 } else { 3.0 }, "{level:?} page {i}: {far}");
        }
        assert!(poppler_text(&out).contains("Heavy page") && info(&out).contains("Pages: 2"));
        let list = listed(&out);
        // The photo is there once, although it was stored twice.
        let objects: std::collections::HashSet<_> = list.iter().map(|l| &l.4).collect();
        assert_eq!((list.len(), objects.len()), (5, 4), "{list:?}");
        // Nobody can tell what ink colours should become, so those stay.
        assert!(list.iter().any(|l| l.2 == "cmyk" && l.1 == 300), "{list:?}");
        let wide = list.iter().map(|l| l.1).max().unwrap();
        match level {
            Level::Lossless => assert_eq!((r.pictures, wide), (0, 900)),
            // The photo is 216 points wide.
            Level::Print => assert_eq!(wide, 660),
            Level::Screen => assert_eq!(wide, 450),
            Level::Email => assert_eq!(wide, 300),
        }
        // A drawing with few colours does not become a JPEG, which would blur it.
        assert!(list.iter().filter(|l| l.2 != "cmyk" && l.3 != "jpeg").count() == if level == Level::Lossless { 3 } else { 1 }, "{list:?}");
        d.undo().unwrap();
        assert!(d.to_bytes().unwrap().len() > r.after);
        d.redo().unwrap();
        assert_eq!(open(&out).info().pages.len(), 2);
    }
}

#[test]
fn a_picture_keeps_what_its_largest_place_needs() {
    let mut m = Mk::new();
    let p = m.stream(image(600, 400, "DeviceRGB"), &photo(600, 400, 3));
    // Shown at 100 dots per inch on the second page, although it is tiny on the first.
    m.page("q 36 0 0 24 72 500 cm /A Do Q", with_x(dictionary! { "A" => p }), dictionary! {});
    m.page("q 432 0 0 288 72 300 cm /A Do Q", with_x(dictionary! { "A" => p }), dictionary! {});
    let mut d = open(&m.done());
    shrink(&mut d, Level::Email);
    assert!(listed(&d.to_bytes().unwrap()).iter().all(|l| l.1 == 600));
}

#[test]
fn a_file_that_cannot_get_smaller_is_left_alone() {
    let mut d = open(&heavy());
    shrink(&mut d, Level::Screen);
    let path = tmp("small.pdf");
    d.save(&path).unwrap();
    let mut e = eng().open(&path, None).unwrap();
    let rev = e.info().rev;
    let r = shrink(&mut e, Level::Screen);
    assert_eq!((r.before, r.pictures), (r.after, 0));
    assert!(e.info().rev == rev && !e.dirty());
    // Changing the document in between stops the work.
    let n = e.shrink_start(Level::Email).unwrap();
    while e.shrink_step().unwrap() < n {}
    e.rotate_pages(&[0], 1).unwrap();
    assert!(e.shrink_end().is_err() && e.shrink_step().is_err());
    std::fs::remove_file(path).unwrap();
}

#[test]
fn protected_files_stay_protected_when_they_get_smaller() {
    let mut d = open(&heavy());
    d.set_password(Some("open")).unwrap();
    shrink(&mut d, Level::Lossless);
    let out = d.to_bytes().unwrap();
    assert_eq!(eng().open_bytes(out.clone(), None).err().unwrap().to_string(), NEED_PASSWORD);
    assert!(eng().open_bytes(out, Some("open")).is_ok());
}

#[test]
fn pages_become_pictures() {
    let mut m = Mk::new();
    m.page("1 0 0 rg 36 36 72 72 re f", helv(), dictionary! { "MediaBox" => ints(&[0, 0, 144, 216]), "Rotate" => 90 });
    let mut d = open(&m.done());
    let png = d.page_picture(0, 144.0, None).unwrap();
    let i = image::load_from_memory(&png).unwrap().into_rgb8();
    assert_eq!(i.dimensions(), (432, 288));
    assert_eq!((i.get_pixel(144, 144).0, i.get_pixel(5, 5).0), ([255, 0, 0], [255; 3]));
    // 144 dots per inch are 5669 per metre.
    let at = png.windows(4).position(|w| w == b"pHYs").unwrap();
    assert_eq!(png[at + 4..at + 13], [0, 0, 22, 37, 0, 0, 22, 37, 1]);
    let jpg = d.page_picture(0, 144.0, Some(90)).unwrap();
    assert!(jpg[6..11] == *b"JFIF\0" && jpg[13..18] == [1, 0, 144, 0, 144], "{:?}", &jpg[..20]);
    assert_eq!(image::load_from_memory(&jpg).unwrap().to_rgb8().dimensions(), (432, 288));
    assert!(d.page_picture(3, 100.0, None).is_err() && d.page_picture(0, 5000.0, None).is_err());
}

#[test]
fn a_letter_page_fits_at_the_finest_setting() {
    let mut m = Mk::new();
    m.page("1 0 0 rg 0 0 306 100 re f", helv(), dictionary! { "MediaBox" => ints(&[0, 0, 612, 792]) });
    let mut d = open(&m.done());
    let jpg = d.page_picture(0, 1200.0, Some(60)).unwrap();
    let mut r = image::ImageReader::new(std::io::Cursor::new(&jpg)).with_guessed_format().unwrap();
    r.no_limits();
    assert_eq!(r.into_dimensions().unwrap(), (10200, 13200));
}

#[test]
fn fields_are_not_tinted_in_pictures() {
    let field = dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "T" => Object::string_literal("name"), "F" => 4, "DA" => Object::string_literal("/F1 12 Tf 0 g"), "Rect" => ints(&[72, 500, 272, 520]) };
    let mut m = Mk::new();
    let f = m.d.add_object(field);
    m.page("", helv(), dictionary! { "Annots" => vec![f.into()] });
    let mut d = open(&m.done_with(dictionary! { "AcroForm" => dictionary! { "Fields" => vec![f.into()], "DR" => helv() } }, dictionary! {}));
    let i = image::load_from_memory(&d.page_picture(0, 72.0, None).unwrap()).unwrap().into_rgb8();
    assert!(i.pixels().all(|p| p.0 == [255; 3]));
    // On the screen they still are.
    assert!(engine_pic(&mut d, 0).px.iter().any(|v| *v != 255));
}

#[test]
fn pictures_come_out_as_they_are() {
    let mut m = Mk::new();
    let raw = photo(60, 40, 3);
    let soft: Vec<u8> = (0..60 * 40).map(|i| if i % 60 < 30 { 255 } else { 0 }).collect();
    let mask = m.stream(image(60, 40, "DeviceGray"), &soft);
    let mut x = image(60, 40, "DeviceRGB");
    x.set("SMask", mask);
    let a = m.stream(x, &raw);
    let file = jpg(&raw, 60, 40, 90);
    let mut j = image(60, 40, "DeviceRGB");
    j.set("Filter", "DCTDecode");
    let b = m.stream(j, &file);
    let dot = m.stream(image(2, 2, "DeviceGray"), &[0, 9, 9, 0]);
    let part = m.form(dictionary! { "Resources" => dictionary! { "XObject" => dictionary! { "B" => b } } }, "q 60 0 0 40 9 9 cm /B Do Q");
    m.page("q 60 0 0 40 72 500 cm /A Do Q q 9 0 0 9 9 9 cm /D Do Q", with_x(dictionary! { "A" => a, "D" => dot }), dictionary! {});
    m.page("/F Do q 60 0 0 40 72 500 cm /A Do Q", with_x(dictionary! { "F" => part, "A" => a }), dictionary! {});
    let mut d = open(&m.done());
    assert_eq!(d.all_pictures(1).unwrap().len(), 3);
    assert_eq!(d.all_pictures(16).unwrap(), [PictureInfo { page: 0, w: 60, h: 40 }, PictureInfo { page: 1, w: 60, h: 40 }]);
    let (ext, png) = d.picture_file(0).unwrap();
    let i = image::load_from_memory(&png).unwrap().into_rgba8();
    assert_eq!((ext, i.dimensions()), ("png", (60, 40)));
    assert_eq!(i.get_pixel(50, 5).0[3], 0);
    for (x, y) in [(3, 3), (20, 30), (28, 39)] {
        let at = (y * 60 + x) as usize * 3;
        let p = i.get_pixel(x, y).0;
        assert!(p[3] == 255 && (0..3).all(|k| p[k].abs_diff(raw[at + k]) <= 1), "{p:?} {:?}", &raw[at..at + 3]);
    }
    let (ext, again) = d.picture_file(1).unwrap();
    assert!(ext == "jpg" && again == file);
    assert!(d.picture_file(0).is_err(), "the list is gone after the last one");
}

const XMP: &str = r#"<?xpacket begin="" id="W5M0MpCehiHzreSzNTczkc9d"?><x:xmpmeta xmlns:x="adobe:ns:meta/"><rdf:RDF xmlns:rdf="http://www.w3.org/1999/02/22-rdf-syntax-ns#"><rdf:Description rdf:about="" xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title><rdf:Alt><rdf:li xml:lang="x-default">Old title</rdf:li></rdf:Alt></dc:title></rdf:Description></rdf:RDF></x:xmpmeta><?xpacket end="w"?>"#;

#[test]
fn properties_can_be_read_and_changed() {
    let mut m = Mk::new();
    let x = m.stream(dictionary! { "Type" => "Metadata", "Subtype" => "XML" }, XMP.as_bytes());
    m.page(&text_at(72, 700, "First"), helv(), dictionary! {});
    m.page(&text_at(72, 700, "Second"), helv(), dictionary! { "Rotate" => 90 });
    let to: Object = vec![m.pages[1].into(), "XYZ".into(), 0.into(), 0.into(), Object::Real(1.5)].into();
    let b = m.done_with(dictionary! { "Metadata" => x, "PageMode" => "UseOutlines", "OpenAction" => to }, dictionary! { "Title" => Object::string_literal("Old title"), "Producer" => Object::string_literal("Test"), "CreationDate" => Object::string_literal("D:20261222101500Z") });
    let mut d = open(&b);
    let f = d.facts().unwrap();
    assert_eq!((&*f.props.title, &*f.props.panel, &*f.props.zoom, f.props.page), ("Old title", "bookmarks", "150", 1));
    assert_eq!((&*f.producer, &*f.created, &*f.version), ("Test", "2026-12-22 10:15", "1.7"));
    assert_eq!(f.sizes, [(612.0, 792.0, 1), (792.0, 612.0, 1)]);
    assert_eq!(f.fonts, [FontUse { name: "Helvetica".into(), kind: "Type 1".into(), embedded: false }]);
    let p = Props { title: "Nieuw – নতুন".into(), author: "A & B".into(), subject: "S".into(), keywords: "one, two".into(), language: "bn".into(), panel: "none".into(), layout: "facing".into(), page: 0, zoom: "width".into(), show_title: true, ..Props::default() };
    d.set_props(&p).unwrap();
    let out = d.to_bytes().unwrap();
    assert_eq!(open(&out).facts().unwrap().props, p);
    let i = info(&out);
    assert!(i.contains("Title: Nieuw – নতুন") && i.contains("Author: A & B") && i.contains("Keywords: one, two"), "{i}");
    let meta = String::from_utf8(tool("pdfinfo", &["-meta"], &out, &[])).unwrap();
    assert!(meta.contains("Nieuw – নতুন") && meta.contains("A &amp; B") && !meta.contains("Old title"), "{meta}");
    d.undo().unwrap();
    assert_eq!(d.facts().unwrap().props.title, "Old title");
    // Empty fields are taken out.
    d.set_props(&Props::default()).unwrap();
    assert!(!info(&d.to_bytes().unwrap()).contains("Old title"));
    let real = sample("report.pdf").facts().unwrap();
    assert!(real.fonts.iter().any(|f| f.embedded) && real.bytes.is_some());
}

fn secret() -> Vec<u8> {
    let mut m = Mk::new();
    let x = m.stream(dictionary! { "Type" => "Metadata", "Subtype" => "XML" }, XMP.as_bytes());
    let file = m.stream(dictionary! { "Type" => "EmbeddedFile" }, b"SECRETFILE");
    let spec = m.d.add_object(dictionary! { "Type" => "Filespec", "F" => Object::string_literal("notes.txt"), "EF" => dictionary! { "F" => file } });
    let js = m.d.add_object(dictionary! { "S" => "JavaScript", "JS" => Object::string_literal("SECRETSCRIPT()") });
    let off = m.d.add_object(dictionary! { "Type" => "OCG", "Name" => Object::string_literal("Draft notes") });
    let on = m.d.add_object(dictionary! { "Type" => "OCG", "Name" => Object::string_literal("Visible") });
    let hidden = m.form(dictionary! { "OC" => off, "Resources" => helv() }, &text_at(72, 400, "SECRETFORM"));
    let thumb = m.stream(image(4, 4, "DeviceGray"), &[9; 16]);
    let other = m.stream(dictionary! {}, b"SECRETPROGRAM");
    let look = m.form(dictionary! { "BBox" => ints(&[0, 0, 100, 20]) }, "1 0 1 rg 0 0 100 20 re f");
    let annots: Vec<Object> = vec![
        dictionary! { "Type" => "Annot", "Subtype" => "Square", "F" => 4, "Contents" => Object::string_literal("SECRETNOTE"), "Rect" => ints(&[300, 600, 400, 620]), "AP" => dictionary! { "N" => look } }.into(),
        dictionary! { "Type" => "Annot", "Subtype" => "Link", "Border" => ints(&[0, 0, 0]), "Rect" => ints(&[72, 560, 200, 580]), "A" => dictionary! { "S" => "URI", "URI" => Object::string_literal("https://example.org") } }.into(),
        dictionary! { "Type" => "Annot", "Subtype" => "Link", "Border" => ints(&[0, 0, 0]), "Rect" => ints(&[72, 500, 200, 520]), "A" => js }.into(),
    ];
    let mut res = helv();
    res.set("Properties", dictionary! { "Off" => off, "On" => on });
    res.set("XObject", dictionary! { "H" => hidden });
    let content = format!("{} /OC /Off BDC 1 0 0 rg 72 100 50 50 re f {} EMC /H Do /OC /On BDC 0 0 1 rg 200 100 50 50 re f {} EMC", text_at(72, 700, "Shown words"), text_at(72, 300, "SECRETLAYER"), text_at(200, 300, "Open layer"));
    m.page(&content, res, dictionary! { "Annots" => annots, "Thumb" => thumb, "PieceInfo" => dictionary! { "Other" => dictionary! { "Private" => other } }, "AA" => dictionary! { "O" => js } });
    m.done_with(
        dictionary! { "Metadata" => x, "OpenAction" => js,
            "OCProperties" => dictionary! { "OCGs" => vec![off.into(), on.into()], "D" => dictionary! { "Order" => vec![off.into(), on.into()], "OFF" => vec![off.into()] } },
            "Names" => dictionary! { "EmbeddedFiles" => dictionary! { "Names" => vec![Object::string_literal("notes"), spec.into()] }, "JavaScript" => dictionary! { "Names" => vec![Object::string_literal("a"), js.into()] } } },
        dictionary! { "Author" => Object::string_literal("SECRETAUTHOR") },
    )
}
/// Everything in a file, unpacked.
fn all_of(b: &[u8]) -> String {
    let mut d = Document::load_mem(b).unwrap();
    d.decompress();
    let mut out = b.to_vec();
    for o in d.objects.values() {
        if let Object::Stream(s) = o {
            out.extend(&s.content);
        }
        out.extend(format!("{o:?}").bytes());
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[test]
fn hidden_things_are_listed_and_really_go() {
    let b = secret();
    let mut d = open(&b);
    let found = d.hidden().unwrap();
    let ids: Vec<&str> = found.iter().map(|h| h.id).collect();
    assert_eq!(ids, ["properties", "metadata", "files", "scripts", "comments", "layers", "thumbnails", "programs"]);
    let of = |k: &str| found.iter().find(|h| h.id == k).unwrap().details.join("|");
    assert!(of("files") == "notes.txt" && of("layers") == "Draft notes" && of("comments").contains("SECRETNOTE") && of("properties").contains("SECRETAUTHOR"));
    let before = poppler(&d.to_bytes().unwrap(), 0);
    // One kind at a time leaves the others.
    for (kind, word) in [("properties", "SECRETAUTHOR"), ("metadata", "Old title"), ("files", "SECRETFILE"), ("scripts", "SECRETSCRIPT"), ("comments", "SECRETNOTE"), ("layers", "SECRETLAYER"), ("programs", "SECRETPROGRAM")] {
        let mut e = open(&b);
        assert!(all_of(&e.to_bytes().unwrap()).contains(word), "{word}");
        e.clean(&[kind.into()]).unwrap();
        let out = e.to_bytes().unwrap();
        assert!(!all_of(&out).contains(word), "{kind}");
        let left: Vec<&str> = open(&out).hidden().unwrap().iter().map(|h| h.id).collect();
        assert_eq!(left, ids.iter().copied().filter(|i| *i != kind).collect::<Vec<_>>());
        assert!(kind == "comments" || same(&poppler(&out, 0), &before), "{kind}");
    }
    d.clean(&ids.iter().map(|i| i.to_string()).collect::<Vec<_>>()).unwrap();
    let out = d.to_bytes().unwrap();
    let text = all_of(&out);
    assert!(!text.contains("SECRET") && text.contains("example.org") && text.contains("Visible") && !text.contains("Draft notes"));
    let now = poppler(&out, 0);
    assert_eq!((now.count(r(200.0, 642.0, 50.0, 50.0), [0, 0, 255]), now.count(r(300.0, 172.0, 100.0, 20.0), [255, 0, 255])), (2500, 0));
    assert!(poppler_text(&out).contains("Shown words") && poppler_text(&out).contains("Open layer"));
    assert!(open(&out).hidden().unwrap().is_empty());
    d.undo().unwrap();
    assert!(all_of(&d.to_bytes().unwrap()).contains("SECRETLAYER"));
}

fn tmp(name: &str) -> std::path::PathBuf {
    let dir = root().join("tmp/t");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(format!("{}-{name}", std::process::id()))
}

#[test]
fn older_versions_are_found_and_go_with_saving() {
    let mut b = one(&text_at(72, 700, "New"), dictionary! {});
    let d = Document::load_mem(&b).unwrap();
    // A second part at the end, as other programs write when they save quickly.
    let at = b.windows(9).rposition(|w| w == b"startxref").unwrap();
    let old: usize = String::from_utf8_lossy(&b[at + 9..]).split_whitespace().next().unwrap().parse().unwrap();
    let (new, top) = (b.len() + 1, d.trailer.get(b"Root").unwrap().as_reference().unwrap().0);
    b.extend(format!("\nxref\n0 1\n0000000000 65535 f \ntrailer\n<</Size {}/Root {top} 0 R/Prev {old}>>\nstartxref\n{new}\n%%EOF\n", d.max_id + 1).bytes());
    let path = tmp("versions.pdf");
    std::fs::write(&path, &b).unwrap();
    let mut d = eng().open(&path, None).unwrap();
    assert_eq!(d.hidden().unwrap().iter().find(|h| h.id == "versions").unwrap().count, 1);
    d.clean(&["versions".into()]).unwrap();
    d.save(&path).unwrap();
    assert!(d.hidden().unwrap().iter().all(|h| h.id != "versions"));
    std::fs::remove_file(&path).unwrap();
}

#[test]
fn comments_and_fields_become_part_of_the_page() {
    for turn in [0, 90, 180, 270] {
        let mut m = Mk::new();
        let square = |c: &str| format!("{c} rg 0 0 20 20 re f");
        let small = || dictionary! { "BBox" => ints(&[0, 0, 20, 20]) };
        let look = m.form(dictionary! { "BBox" => ints(&[10, 10, 60, 20]), "Matrix" => ints(&[0, 1, -1, 0, 5, 5]) }, "1 0 1 rg 10 10 50 10 re f 0 0 1 rg 10 10 5 10 re f");
        let note = m.form(small(), &(square("0 0.6 0") + " 1 0 0 rg 0 0 20 5 re f"));
        let (hidden, yes, no) = (m.form(small(), &square("0 0 0")), m.form(small(), &square("0 1 1")), m.form(small(), &square("1 1 0")));
        let tick = m.d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Btn", "T" => Object::string_literal("tick"), "F" => 4, "AS" => "Yes", "V" => "Yes", "Rect" => ints(&[300, 300, 320, 320]), "AP" => dictionary! { "N" => dictionary! { "Yes" => yes, "Off" => no } } });
        let text = m.d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "T" => Object::string_literal("name"), "V" => Object::string_literal("Typed answer"), "F" => 4, "DA" => Object::string_literal("/F1 12 Tf 0 g"), "Rect" => ints(&[72, 500, 272, 520]) });
        let annots: Vec<Object> = vec![
            dictionary! { "Type" => "Annot", "Subtype" => "Stamp", "F" => 4, "Rect" => ints(&[100, 600, 140, 700]), "AP" => dictionary! { "N" => look } }.into(),
            dictionary! { "Type" => "Annot", "Subtype" => "Text", "F" => 28, "Contents" => Object::string_literal("Words"), "Rect" => ints(&[400, 600, 420, 620]), "AP" => dictionary! { "N" => note } }.into(),
            dictionary! { "Type" => "Annot", "Subtype" => "Square", "F" => 2, "Rect" => ints(&[400, 100, 420, 120]), "AP" => dictionary! { "N" => hidden } }.into(),
            dictionary! { "Type" => "Annot", "Subtype" => "Link", "Border" => ints(&[0, 0, 0]), "Rect" => ints(&[72, 560, 200, 580]), "A" => dictionary! { "S" => "URI", "URI" => Object::string_literal("https://example.org") } }.into(),
            tick.into(),
            text.into(),
        ];
        // The page leaves its scale changed, which must not reach what is added.
        m.page(&format!("0.5 0 0 0.5 0 0 cm {}", text_at(72, 700, "Own words")), helv(), dictionary! { "Annots" => annots, "Rotate" => turn });
        let form = dictionary! { "Fields" => vec![tick.into(), text.into()], "DR" => helv(), "DA" => Object::string_literal("/F1 12 Tf 0 g") };
        let mut d = open(&m.done_with(dictionary! { "AcroForm" => form }, dictionary! {}));
        assert_eq!(d.flatten(true, false).unwrap(), 3);
        assert_eq!((d.annots(0).unwrap().len(), d.fields(0).unwrap().len()), (0, 2));
        assert_eq!(d.flatten(false, true).unwrap(), 2);
        let out = d.to_bytes().unwrap();
        let mut e = open(&out);
        assert!(e.fields(0).unwrap().is_empty() && e.flatten(true, true).is_err());
        let text = tool("pdftotext", &["-raw"], &out, &["-"]);
        let text = String::from_utf8_lossy(&text);
        assert!(text.contains("Typed answer") && text.contains("Own words"), "{text}");
        for p in [poppler(&out, 0), engine_pic(&mut e, 0)] {
            let all = |c| p.count(r(0.0, 0.0, 900.0, 900.0), c);
            assert_eq!((all([0, 255, 255]), all([255, 255, 0])), (400, 0), "only the state that is ticked");
            assert!((3500..=3700).contains(&all([255, 0, 255])) && all([0, 153, 0]) == 300, "{turn}: {} {}", all([255, 0, 255]), all([0, 153, 0]));
            // The note does not turn with the page: its red foot is below its green part.
            let y = |c| (0..p.h).filter(|&y| (0..p.w).any(|x| p.at(x as f32, y as f32) == c)).max().unwrap();
            assert!(y([255, 0, 0]) > (0..p.h).filter(|&y| (0..p.w).any(|x| like(p.at(x as f32, y as f32), [0, 153, 0]))).max().unwrap(), "{turn}");
        }
        assert!(all_of(&out).contains("example.org"));
        d.undo().unwrap();
        assert_eq!(d.fields(0).unwrap().len(), 2);
    }
}

fn named(names: &[&str]) -> Vec<u8> {
    let mut m = Mk::new();
    let ids: Vec<ObjectId> = names.iter().map(|n| m.page(&text_at(72, 700, n), helv(), dictionary! {})).collect();
    let item = m.d.add_object(dictionary! { "Title" => Object::string_literal("Second"), "Dest" => vec![ids[1 % ids.len()].into(), "Fit".into()] });
    let top = m.d.add_object(dictionary! { "Type" => "Outlines", "First" => item, "Last" => item, "Count" => 1 });
    m.d.get_dictionary_mut(item).unwrap().set("Parent", top);
    m.done_with(dictionary! { "Outlines" => top }, dictionary! {})
}
fn words(d: &mut Doc) -> Vec<String> {
    let out = d.to_bytes().unwrap();
    poppler_text(&out).split('\u{c}').map(|t| t.trim().to_owned()).filter(|t| !t.is_empty()).collect()
}

#[test]
fn pages_can_be_arranged() {
    let (b, o) = (named(&["A", "B", "C", "D"]), named(&["1", "2", "3"]));
    let mut d = open(&b);
    d.order_pages(&[3, 2, 1, 0]).unwrap();
    assert_eq!(words(&mut d), ["D", "C", "B", "A"]);
    assert!(d.order_pages(&[0, 1, 2]).is_err() && d.order_pages(&[0, 0, 1, 2]).is_err());
    d.undo().unwrap();

    d.duplicate_pages(&[1, 2], 3).unwrap();
    assert_eq!(words(&mut d), ["A", "B", "C", "B", "C", "D"]);
    // A copy can be changed without changing the original.
    let block = find(&mut d, 3, "B").id;
    d.delete_block(3, block).unwrap();
    assert_eq!(words(&mut d), ["A", "B", "C", "C", "D"]);
    d.undo().unwrap();
    d.undo().unwrap();

    d.replace_pages(&[1, 2], &mut open(&o), 1).unwrap();
    assert_eq!(words(&mut d), ["A", "2", "3", "D"]);
    // The bookmark still leads to the second page, and there is only the one of this document.
    let c = round(&mut d).chapters().unwrap();
    assert_eq!(c.iter().map(|c| (&*c.title, c.page)).collect::<Vec<_>>(), [("Second", 1)]);
    assert!(!all_of(&d.to_bytes().unwrap()).contains("(B) Tj"));
    assert!(d.replace_pages(&[1, 2], &mut open(&o), 2).is_err());
    d.undo().unwrap();
    assert_eq!(words(&mut d), ["A", "B", "C", "D"]);

    d.interleave(&open(&o), false).unwrap();
    assert_eq!(words(&mut d), ["A", "1", "B", "2", "C", "3", "D"]);
    d.undo().unwrap();
    d.interleave(&open(&o), true).unwrap();
    assert_eq!(words(&mut d), ["A", "3", "B", "2", "C", "1", "D"]);
}

#[test]
fn copies_share_what_is_large() {
    let mut m = Mk::new();
    let p = m.stream(image(600, 400, "DeviceRGB"), &photo(600, 400, 3));
    m.page("q 432 0 0 288 72 300 cm /A Do Q", with_x(dictionary! { "A" => p }), dictionary! {});
    let mut d = open(&m.done());
    let one = d.to_bytes().unwrap().len();
    d.duplicate_pages(&[0], 1).unwrap();
    d.duplicate_pages(&[0, 1], 2).unwrap();
    assert_eq!(d.info().pages.len(), 4);
    assert!(d.to_bytes().unwrap().len() < one + 20_000);
}

#[test]
fn a_page_can_have_a_picture_behind_it() {
    let mut png = std::io::Cursor::new(vec![]);
    image::RgbImage::from_fn(20, 10, |x, _| image::Rgb(if x < 10 { [255, 0, 0] } else { [0, 0, 255] })).write_to(&mut png, image::ImageFormat::Png).unwrap();
    let png = png.into_inner();
    let clean = poppler(&one(&text_at(280, 400, "Words"), dictionary! {}), 0);
    for (fit, corner) in [("cover", [255, 0, 0]), ("whole", [0, 255, 0]), ("stretch", [255, 0, 0])] {
        let mut d = open(&one(&text_at(280, 400, "Words"), dictionary! {}));
        d.stamp(&[0], &Stamp::Background { color: [0, 255, 0], fit: fit.into(), opacity: 1.0 }, Some(&png), true).unwrap();
        let out = d.to_bytes().unwrap();
        let p = poppler(&out, 0);
        assert!(like(p.at(5.0, 396.0), [255, 0, 0]) && like(p.at(5.0, 5.0), corner) && like(p.at(606.0, 396.0), [0, 0, 255]), "{fit}");
        assert!(poppler_text(&out).contains("Words"));
        let mut e = open(&out);
        assert_eq!(e.unstamp(&["background"]).unwrap(), 1);
        assert!(same(&poppler(&e.to_bytes().unwrap(), 0), &clean));
    }
}

#[test]
fn a_real_form_can_be_flattened() {
    let mut d = sample("form.pdf");
    let f = d.fields(0).unwrap();
    let text = f.iter().find(|f| format!("{f:?}").to_lowercase().contains("text")).unwrap().id;
    d.set_field(0, text, "Example Company").unwrap();
    let before = poppler(&d.to_bytes().unwrap(), 0);
    // A picture of the page has the answer, and the black frames of the tick boxes.
    let i = image::load_from_memory(&d.page_picture(0, 72.0, None).unwrap()).unwrap().into_rgb8();
    let pic = Pic { w: i.width() as _, h: i.height() as _, px: i.into_raw() };
    assert!(pic.at(76.0, 180.0)[0] < 90, "{:?}", pic.at(76.0, 180.0));
    let words = |p: &Pic| p.count(r(60.0, 100.0, 150.0, 30.0), [0, 0, 0]);
    assert!(words(&pic) > words(&engine_pic(&mut sample("form.pdf"), 0)));
    d.flatten(false, true).unwrap();
    let out = d.to_bytes().unwrap();
    assert!(open(&out).fields(0).unwrap().is_empty());
    assert!(poppler_text(&out).contains("Example Company"));
    assert!(off(&before, &poppler(&out, 0)) < 0.5);
}

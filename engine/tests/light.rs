//! Files with large pictures that are not compressed. PDFium packs them anew each time it writes the file, so they are packed once before that.
mod kit;
use kit::*;

/// Three pages with a picture each. The first is bare, the second has a mask, the third is packed already.
fn pictures(info: &str) -> Vec<u8> {
    let (w, h) = (1100usize, 900usize);
    // White paper with dark bars and the grain of a scanner.
    let data = |k: usize| -> Vec<u8> {
        let mut n = k as u32 + 1;
        let mut grain = || { n = n.wrapping_mul(1_664_525).wrapping_add(1_013_904_223); (n >> 29) as u8 };
        (0..w * h).flat_map(|i| { let v = if i / w % 40 < 8 && i % w / 60 % 5 != k { 30 } else { 245 }; [v + grain(), v + grain(), v + grain()] }).collect()
    };
    let look = |more: Dictionary| {
        let mut d = dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => w as i64, "Height" => h as i64, "BitsPerComponent" => 8, "ColorSpace" => "DeviceRGB" };
        d.extend(&more);
        d
    };
    let mut m = Mk::new();
    let mask = (0..w * h).map(|i| if i % w < w / 2 { 255 } else { 0 }).collect::<Vec<u8>>();
    let mask = m.stream(dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => w as i64, "Height" => h as i64, "BitsPerComponent" => 8, "ColorSpace" => "DeviceGray" }, &mask);
    let mut packed = Stream::new(look(dictionary! {}), data(2));
    packed.compress().unwrap();
    let all = [m.stream(look(dictionary! {}), &data(0)), m.stream(look(dictionary! { "SMask" => mask }), &data(1)), m.d.add_object(packed)];
    for (i, p) in all.into_iter().enumerate() {
        let mut res = helv();
        res.set("XObject", dictionary! { "I" => p });
        m.page(&format!("{} q 400 0 0 330 100 200 cm /I Do Q", text_at(72, 700, &format!("Page {}", i + 1))), res, dictionary! {});
    }
    let about = m.stream(dictionary! { "Type" => "Metadata", "Subtype" => "XML" }, info.as_bytes());
    m.done_with(dictionary! { "Metadata" => about }, dictionary! {})
}
/// How the data of each large picture begins: `Some(true)` as we pack it, `Some(false)` as PDFium does, None if it is not packed.
fn packed(b: &[u8]) -> Vec<Option<bool>> {
    let d = load(b);
    let all = d.objects.values().filter_map(|o| o.as_stream().ok()).filter(|s| s.dict.get(b"Width").is_ok());
    all.map(|s| s.dict.has(b"Filter").then(|| s.content[..2] == [0x78, 0x01])).collect()
}

#[test]
fn large_bare_pictures_are_packed_once_and_look_the_same() {
    let b = pictures("<x:xmpmeta>about</x:xmpmeta>");
    assert_eq!(packed(&b).iter().filter(|p| p.is_none()).count(), 3);
    let before: Vec<_> = (0..3).map(|i| poppler(&b, i).px).collect();
    let mut d = open(&b);
    assert!(!d.info().dirty);
    d.add_text(0, 72.0, 50.0, None, "Hello", &Restyle::default()).unwrap();
    let out = d.to_bytes().unwrap();
    let how = packed(&out);
    assert!(how.len() == 4 && how.iter().filter(|p| **p == Some(true)).count() >= 3 && !how.contains(&None), "PDFium packed them: {how:?}");
    // They are about as small as with the usual effort.
    let mut usual = load(&b);
    usual.compress();
    let mut all = vec![];
    usual.save_to(&mut all).unwrap();
    assert!(out.len() < all.len() * 11 / 10, "{} instead of {}", out.len(), all.len());
    for i in 1..3 {
        assert!(poppler(&out, i).px == before[i], "page {}", i + 1);
    }
    assert!(poppler_text(&out).contains("Hello"));
    // One step back is the file as it was.
    d.undo().unwrap();
    assert!(!d.info().dirty);
    let back = d.to_bytes().unwrap();
    for i in 0..3 {
        assert!(poppler(&back, i).px == before[i], "page {} after undoing", i + 1);
    }
    assert!(!poppler_text(&back).contains("Hello"));
}

/// Reading the parts of a file writes it as well, and so does saving it unchanged.
#[test]
fn reading_and_saving_do_not_pack_twice() {
    let b = pictures("<x:xmpmeta>about</x:xmpmeta>");
    let mut d = open(&b);
    assert!(d.objects(0).unwrap().iter().any(|o| o.rect.w > 390.0));
    assert!(d.attachments().unwrap().is_empty() && d.places().unwrap().is_empty());
    assert_eq!(d.info().rev, 0);
    let out = d.to_bytes().unwrap();
    assert_eq!(packed(&out).iter().filter(|p| **p == Some(true)).count(), 3);
    assert!(poppler(&out, 1).px == poppler(&b, 1).px);
}

/// The packed pictures are no change of a signed file: it stays as it was, and only the comment comes behind it.
#[test]
fn a_signed_file_grows_only_by_the_change() {
    let id = DigitalId::create(&NewId { name: "Rita Sample".into(), organisation: String::new(), email: String::new(), years: 2, curve: true }).unwrap();
    let at = std::env::temp_dir().join(format!("quillfold-light-{}.pdf", std::process::id()));
    open(&one(&text_at(72, 700, "Signed"), dictionary! {})).sign(&id, &Signing::default(), &at).unwrap();
    let signed = std::fs::read(&at).unwrap();
    std::fs::remove_file(&at).unwrap();
    // Another program has put a bare picture behind the signature.
    let old = Document::load_mem(&signed).unwrap();
    let page = old.page_iter().next().unwrap();
    let mut inc = lopdf::IncrementalDocument::create_from(signed.clone(), old.clone());
    let new = &mut inc.new_document;
    let data: Vec<u8> = (0..1100 * 900 * 3).map(|i| (i % 251) as u8).collect();
    let pic = new.add_object(Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 1100, "Height" => 900, "BitsPerComponent" => 8, "ColorSpace" => "DeviceRGB" }, data));
    let mut p = old.get_dictionary(page).unwrap().clone();
    p.set("Thumb", pic);
    new.objects.insert(page, p.into());
    let mut signed = vec![];
    inc.save_to(&mut signed).unwrap();
    assert_eq!(packed(&signed), [None]);

    let mut d = open(&signed);
    d.add_annot(0, &NewAnnot::Square { rect: r(50.0, 50.0, 100.0, 12.0), color: [255, 0, 0], width: 1. }).unwrap();
    let out = d.to_bytes().unwrap();
    assert!(out.starts_with(&signed) && out.len() < signed.len() + 20_000, "{} and {}", signed.len(), out.len());
    assert_eq!(open(&out).annots(0).unwrap().len(), 1);
}

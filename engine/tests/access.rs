//! The accessibility check, tags, reading order and descriptions of pictures.
mod kit;
use kit::*;

fn fonts() -> Dictionary {
    let f = |n: &str| dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => n, "Encoding" => "WinAnsiEncoding" };
    dictionary! { "F1" => f("Helvetica"), "F2" => f("Helvetica-Bold") }
}
fn lines(x: i32, y: i32, step: i32, words: &[&str]) -> String {
    words.iter().enumerate().map(|(i, w)| format!("BT /F1 11 Tf {x} {} Td ({w}) Tj ET\n", y - i as i32 * step)).collect()
}
/// Three pages: a title over two columns, a list, a table with lines, a picture, a link, and a footer.
fn paper() -> Vec<u8> {
    let mut m = Mk::new();
    let pic = m.stream(dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 2, "Height" => 2, "BitsPerComponent" => 8, "ColorSpace" => "DeviceGray" }, &[0, 90, 180, 255]);
    let foot = |n: i32| format!("BT /F1 9 Tf 280 30 Td (Page {n} of 3) Tj ET\n");
    // The right column comes first in the file, so the order has to be found from the page.
    let mut c = lines(320, 640, 13, &["Right column starts here and it", "goes on for a second line."]);
    c += &lines(50, 640, 13, &["Left column starts here and it", "also has a second line."]);
    c += &lines(50, 590, 13, &["Second paragraph on the left."]);
    c += "BT /F1 22 Tf 50 700 Td (Garden report) Tj ET\n";
    c += "BT /F2 14 Tf 50 540 Td (What we grew) Tj ET\n";
    c += &lines(50, 515, 14, &["\\225 Tomatoes", "\\225 Beans and", "\\225 Peas"]);
    c += &foot(1);
    m.page(&c, dictionary! { "Font" => fonts() }, dictionary! {});
    let mut c = String::from("BT /F2 14 Tf 50 700 Td (Numbers) Tj ET\n0.5 w\n");
    for y in [660, 640, 620, 600] {
        c += &format!("50 {y} m 350 {y} l S\n");
    }
    for x in [50, 200, 350] {
        c += &format!("{x} 600 m {x} 660 l S\n");
    }
    for (i, (a, b)) in [("Plant", "Kilos"), ("Tomatoes", "12"), ("Beans", "7")].iter().enumerate() {
        c += &lines(55, 646 - 20 * i as i32, 0, &[a]);
        c += &lines(205, 646 - 20 * i as i32, 0, &[b]);
    }
    c += "q 100 0 0 80 50 480 cm /Im Do Q\n";
    c += &lines(50, 460, 13, &["Read more on our site."]);
    c += &foot(2);
    let link = m.d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Link", "Rect" => ints(&[48, 456, 170, 472]), "Border" => ints(&[0, 0, 0]), "A" => dictionary! { "S" => "URI", "URI" => Object::string_literal("https://example.com") } });
    m.page(&c, dictionary! { "Font" => fonts(), "XObject" => dictionary! { "Im" => pic } }, dictionary! { "Annots" => vec![link.into()] });
    // A mark from a structure that is gone.
    let c = format!("/P <</MCID 0>> BDC\n{}EMC\n0.8 g\n{}0 g\n{}", lines(50, 700, 13, &["The last page."]), lines(50, 660, 13, &["Pale words"]), foot(3));
    m.page(&c, dictionary! { "Font" => fonts() }, dictionary! {});
    m.done()
}
fn structure(b: &[u8]) -> String {
    String::from_utf8_lossy(&tool("pdfinfo", &["-struct-text"], b, &[])).into()
}
fn tag(d: &mut Doc) -> Tagged {
    let plans: Vec<PagePlan> = (0..d.page_count()).map(|i| d.tag_plan(i).unwrap()).collect();
    // The window hands the plans back as JSON.
    let plans: Vec<PagePlan> = serde_json::from_str(&serde_json::to_string(&plans).unwrap()).unwrap();
    d.tag_document(&plans, "en").unwrap()
}

#[test]
fn tags_an_untagged_document() {
    let b = paper();
    let mut d = open(&b);
    assert!(!d.access().unwrap().tagged);
    let sum = tag(&mut d);
    assert_eq!((sum.headings, sum.lists, sum.tables, sum.pictures, sum.repeated), (3, 1, 1, 1, 3), "{sum:?}");
    let out = d.to_bytes().unwrap();
    let t = structure(&out);
    // Every text in the order in which a person reads it.
    let mut at = 0;
    for w in ["H1", "Garden report", "Left column starts", "also has a second line", "Second paragraph", "H2", "What we grew", "Tomatoes", "Beans and", "Peas", "Right column starts", "second line.", "Numbers", "Table", "Plant", "Kilos", "Tomatoes", "12", "Beans", "7", "Figure", "Read more on our site", "The last page", "Pale words"] {
        at += t[at..].find(w).unwrap_or_else(|| panic!("{w} is missing after {}", &t[at.saturating_sub(80)..at])) + w.len();
    }
    assert!(!t.contains("Page 2"), "footers are not read");
    assert_eq!(t.matches("TH:").count(), 2, "{t}");
    // Nothing looks different, and the text is all there.
    for p in 0..3 {
        assert!(poppler(&b, p).px == poppler(&out, p).px, "page {p}");
    }
    assert_eq!(poppler_text(&b), poppler_text(&out));
    let mut e = open(&out);
    let a = e.access().unwrap();
    assert!(a.tagged && a.lang == "en" && a.headings == [1, 2, 2] && a.tables == 1 && a.tables_without_head == 0, "{a:?}");
    for p in 0..3 {
        assert_eq!(e.access_page(p).unwrap().loose, 0);
    }
    let v = String::from_utf8_lossy(&tool("pdfinfo", &[], &out, &[])).into_owned();
    assert!(v.lines().any(|l| l.starts_with("Tagged:") && l.ends_with("yes")));
    let plans = vec![e.tag_plan(0).unwrap(), e.tag_plan(1).unwrap(), e.tag_plan(2).unwrap()];
    assert!(e.tag_document(&plans, "").is_err(), "it has tags already");
    d.undo().unwrap();
    assert!(!d.is_tagged().unwrap());
}

/// Real files, whose structure is taken away first.
#[test]
fn tags_files_from_other_programs() {
    for name in ["quartz.pdf", "report.pdf", "pictures.pdf"] {
        let mut l = load(&sample(name).to_bytes().unwrap());
        let c = l.catalog_mut().unwrap();
        c.remove(b"StructTreeRoot");
        c.remove(b"MarkInfo");
        let mut b = vec![];
        l.save_to(&mut b).unwrap();
        let mut d = open(&b);
        let sum = tag(&mut d);
        let out = d.to_bytes().unwrap();
        for p in 0..d.page_count() {
            assert!(poppler(&b, p).px == poppler(&out, p).px, "{name}, page {p}");
            let a = d.access_page(p).unwrap();
            assert_eq!(a.loose, 0, "{name}, page {p}");
            // Copying and searching find the same words, also where the file says what the letters mean.
            assert_eq!(d.text(p).unwrap(), open(&b).text(p).unwrap(), "{name}, page {p}");
        }
        let t = structure(&out);
        match name {
            "quartz.pdf" => assert!(sum.lists == 1 && t.matches("LI (").count() == 2 && t.find("First thing").unwrap() < t.find("Second thing").unwrap(), "{t}"),
            "report.pdf" => assert!(sum.tables == 1 && t.contains("H1") && t.find("Quarterly").unwrap() < t.find("$125.00").unwrap(), "{t}"),
            _ => {
                assert!(sum.pictures == 3 && t.contains("Link"), "{t}");
                assert!(d.reading_order(0).unwrap().iter().any(|u| u.text.replace('\u{9df}', "\u{9af}\u{9bc}") == "\u{9ac}\u{9be}\u{982}\u{9b2}\u{9be} \u{9ad}\u{9be}\u{9b7}\u{9be}\u{9af}\u{9bc} \u{9b2}\u{9c7}\u{996}\u{9be} \u{98f}\u{995}\u{99f}\u{9bf} \u{9ac}\u{9be}\u{995}\u{9cd}\u{9af}\u{964}"));
                // The picture beside the others is read before the text that is further down.
                assert!(t.rfind("Figure").unwrap() < t.find("A link to").unwrap(), "{t}");
            }
        }
    }
}

#[test]
fn reading_order_and_pictures() {
    let mut d = open(&paper());
    assert!(d.reading_order(0).is_err());
    tag(&mut d);
    let v = d.reading_order(0).unwrap();
    let texts = |v: &[Unit]| v.iter().map(|u| format!("{} {}", u.kind, u.text.split(' ').next().unwrap_or(""))).collect::<Vec<_>>();
    assert_eq!(texts(&v), ["H1 Garden", "P Left", "P Second", "H2 What", "L \u{2022}", "P Right"]);
    assert!(close(v[0].rect.unwrap(), r(51., 76., 136., 20.), 3.), "{:?}", v[0].rect);
    let mut ids: Vec<u32> = v.iter().map(|u| u.id).collect();
    ids.swap(1, 5);
    d.set_reading_order(0, &ids).unwrap();
    assert_eq!(texts(&round(&mut d).reading_order(0).unwrap()), ["H1 Garden", "P Right", "P Second", "H2 What", "L \u{2022}", "P Left"]);
    let t = structure(&d.to_bytes().unwrap());
    assert!(t.find("Right column").unwrap() < t.find("Left column").unwrap() && t.find("Peas").unwrap() < t.find("Numbers").unwrap());
    assert!(d.set_reading_order(0, &ids[1..]).is_err());
    d.set_reading_kind(ids[1], "H3").unwrap();
    assert!(d.set_reading_kind(ids[4], "P").is_err() && d.set_reading_kind(ids[1], "Table").is_err());
    assert_eq!(d.reading_order(0).unwrap()[1].kind, "H3");
    // Pictures
    let f = d.figures(1).unwrap();
    assert!(f.len() == 1 && f[0].alt.is_empty() && close(f[0].rect, r(50., 232., 100., 80.), 1.), "{f:?}");
    assert_eq!(d.access_page(1).unwrap().pictures, 1);
    d.describe(1, f[0].id, None, "A grey square").unwrap();
    let mut e = round(&mut d);
    assert!(e.figures(1).unwrap()[0].alt == "A grey square" && e.access_page(1).unwrap().pictures == 0);
    assert!(structure(&d.to_bytes().unwrap()).contains("A grey square"));
    let before = poppler(&d.to_bytes().unwrap(), 1).px;
    d.decorate(1, f[0].id, None).unwrap();
    let out = d.to_bytes().unwrap();
    assert!(d.figures(1).unwrap().is_empty() && !structure(&out).contains("Figure") && poppler(&out, 1).px == before);
    // A picture that comes later is not in the structure yet.
    let png = { let mut b = std::io::Cursor::new(vec![]); image::RgbImage::from_pixel(4, 4, image::Rgb([0, 0, 200])).write_to(&mut b, image::ImageFormat::Png).unwrap(); b.into_inner() };
    d.add_image(1, &png, r(300., 500., 60., 60.)).unwrap();
    let f = d.figures(1).unwrap();
    assert!(f.len() == 1 && f[0].id.is_none(), "{f:?}");
    d.describe(1, None, f[0].picture, "Blue").unwrap();
    let mut e = round(&mut d);
    let f = e.figures(1).unwrap();
    assert!(f.len() == 1 && f[0].id.is_some() && f[0].alt == "Blue" && close(f[0].rect, r(300., 500., 60., 60.), 1.), "{f:?}");
    let t = structure(&d.to_bytes().unwrap());
    assert!(t.contains("Blue") && t.find("Read more").unwrap() < t.find("Blue").unwrap(), "{t}");
}

#[test]
fn the_check_finds_what_is_wrong_and_mends_it() {
    let mut d = open(&paper());
    let f = |x: f32, y: f32, n: &str| serde_json::json!({ "page": 2, "rect": r(x, y, 60., 18.), "name": n });
    d.add_fields(&serde_json::from_value::<Vec<NewField>>(serde_json::json!([f(200., 300., "two"), f(200., 200., "one")])).unwrap()).unwrap();
    d.add_text(2, 135., 202., None, "Your town:", &Restyle { size: Some(12.), ..Restyle::default() }).unwrap();
    let a = d.access().unwrap();
    assert!(a.title.is_empty() && !a.shows_title && a.lang.is_empty() && !a.tagged && a.fields == 2 && a.fields_without_tip == 2 && a.tab_pages == [2] && a.readable && a.bookmarks == 0, "{a:?}");
    let p = d.access_page(2).unwrap();
    assert!(p.pale.len() == 1 && p.pale[0].text == "Pale words" && p.pale[0].ratio < 2.0 && p.pale[0].need == 4.5, "{:?}", p.pale);
    assert!(d.access_page(0).unwrap().pale.is_empty());
    assert!((contrast([0; 3], [255; 3]) - 21.0).abs() < 0.01 && (contrast([119; 3], [255; 3]) - 4.48).abs() < 0.01);
    for bad in ["english", "e", "", "en_US", "en-"] {
        assert!(d.set_access(None, Some(bad), false).is_err(), "{bad}");
    }
    assert!(d.set_access(Some(" "), None, false).is_err());
    d.set_access(Some("Gärten & Höfe"), Some("bn-BD"), true).unwrap();
    d.mend_tabs().unwrap();
    let tips = d.tips().unwrap();
    assert_eq!(tips.iter().map(|t| (&*t.name, &*t.idea)).collect::<Vec<_>>(), [("one", "Your town"), ("two", "")]);
    d.set_tips(&[(2, tips[0].id, "Your town".into()), (2, tips[1].id, "Second".into())]).unwrap();
    let a = round(&mut d).access().unwrap();
    assert!(a.title == "Gärten & Höfe" && a.shows_title && a.lang == "bn-BD" && a.fields_without_tip == 0 && a.tab_pages.is_empty(), "{a:?}");
    let v = String::from_utf8_lossy(&tool("pdfinfo", &[], &d.to_bytes().unwrap(), &[])).into_owned();
    assert!(v.contains("Gärten & Höfe"), "{v}");
    // With tags, fields are in the structure and the Tab key follows it.
    tag(&mut d);
    let a = d.access().unwrap();
    assert!(a.fields_untagged == 0 && a.tab_pages.is_empty(), "{a:?}");
    d.add_fields(&serde_json::from_value::<Vec<NewField>>(serde_json::json!([f(200., 400., "three")])).unwrap()).unwrap();
    assert_eq!(d.access().unwrap().fields_untagged, 1);
}
#[test]
fn a_page_that_is_only_a_picture() {
    let mut m = Mk::new();
    let pic = m.stream(dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 2, "Height" => 2, "BitsPerComponent" => 8, "ColorSpace" => "DeviceGray" }, &[0, 90, 180, 255]);
    m.page("q 612 0 0 792 0 0 cm /Im Do Q", dictionary! { "XObject" => dictionary! { "Im" => pic } }, dictionary! {});
    let mut d = open(&m.done());
    assert!(d.access_page(0).unwrap().scanned);
}

/// Words are often only set apart, without a space between them in the file.
#[test]
fn words_in_the_reading_order_have_spaces() {
    let v = sample("report.pdf").reading_order(0).unwrap();
    assert_eq!(v[0].text, "Quarterly Report");
    assert!(v[1].text.starts_with("This is an important paragraph about our results."), "{}", v[1].text);
}

/// Pictures that are not part of the tags yet are described one after the other.
#[test]
fn describes_pictures_outside_of_the_tags() {
    let mut d = open(&paper());
    tag(&mut d);
    let n = d.figures(1).unwrap().len();
    let png = { let mut b = std::io::Cursor::new(vec![]); image::RgbImage::from_pixel(8, 8, image::Rgb([200, 0, 0])).write_to(&mut b, image::ImageFormat::Png).unwrap(); b.into_inner() };
    d.add_image(1, &png, r(300., 400., 60., 60.)).unwrap();
    d.add_image(1, &png, r(300., 500., 60., 60.)).unwrap();
    for (k, words) in ["First red square", "Second red square"].iter().enumerate() {
        let v = d.figures(1).unwrap();
        assert_eq!(v.len(), n + 2, "{v:?}");
        let f = v.iter().find(|f| f.id.is_none()).unwrap();
        assert!(close(f.rect, r(300., 400. + 100. * k as f32, 60., 60.), 1.));
        d.describe(1, f.id, f.picture, words).unwrap();
    }
    let t = structure(&d.to_bytes().unwrap());
    assert!(t.contains("First red square") && t.contains("Second red square"), "{t}");
    assert_eq!(d.access_page(1).unwrap().loose, 0);
}
#[test]
fn counts_pictures_with_marks_but_without_a_structure() {
    let png = { let mut b = std::io::Cursor::new(vec![]); image::RgbImage::from_pixel(8, 8, image::Rgb([200, 0, 0])).write_to(&mut b, image::ImageFormat::Png).unwrap(); b.into_inner() };
    let mut m = Mk::new();
    m.page(&text_at(50, 700, "Words"), helv(), dictionary! {});
    let mut d = open(&m.done());
    d.add_image(0, &png, r(100., 100., 60., 60.)).unwrap();
    let mut file = lopdf::Document::load_mem(&d.to_bytes().unwrap()).unwrap();
    // As programs do that mark their pages, but leave the structure out.
    let p = file.page_iter().next().unwrap();
    let old = file.get_page_content(p);
    file.change_page_content(p, [b"/P <</MCID 0>> BDC\n".as_slice(), &old, b"\nEMC\n"].concat()).unwrap();
    let mut out = vec![];
    file.save_to(&mut out).unwrap();
    assert_eq!(open(&out).access_page(0).unwrap().pictures, 1);
}
/// A form as people draw it: a title that is on every sheet, labels, and tick boxes in one row.
#[test]
fn tags_a_form_in_the_order_in_which_it_is_filled_in() {
    let mut m = Mk::new();
    for n in 1..=3 {
        let mut c = format!("BT /F1 20 Tf 50 740 Td (Membership) Tj ET\n{}", lines(50, 660, 30, &["First name:", "Last name:"]));
        for (i, w) in ["Adult", "Student", "Family"].iter().enumerate() {
            c += &lines(70 + 120 * i as i32, 600, 0, &[w]);
        }
        c += &lines(50, 560, 30, &["Quantity", "Price"]);
        c += &lines(50, 30, 0, &[&format!("Page {n}")]);
        m.page(&c, dictionary! { "Font" => fonts() }, dictionary! {});
    }
    let mut d = open(&m.done());
    let at = |y: f32| 792.0 - y - 14.0;
    let text = |x: f32, y: f32, n: &str| serde_json::json!({ "page": 0, "kind": "text", "rect": r(x, at(y), 120., 16.), "name": n, "tip": n });
    let tick = |x: f32, n: &str| serde_json::json!({ "page": 0, "kind": "check", "rect": r(x, at(600.), 12., 12.), "name": n, "tip": n });
    let v = serde_json::json!([text(130., 660., "first"), text(130., 630., "last"), tick(52., "adult"), tick(172., "student"), tick(292., "family"), text(130., 560., "quantity"), text(130., 530., "price")]);
    d.add_fields(&serde_json::from_value::<Vec<_>>(v).unwrap()).unwrap();
    let sum = tag(&mut d);
    assert_eq!(sum.repeated, 5, "the title is read once");
    let named: Vec<String> = d.reading_order(0).unwrap().into_iter().filter(|u| u.kind == "Form").map(|u| u.text).collect();
    assert_eq!(named, ["first", "last", "adult", "student", "family", "quantity", "price"]);
    let t = structure(&d.to_bytes().unwrap());
    let short: Vec<&str> = t.lines().map(str::trim).filter(|l| l.starts_with('"') || l.starts_with("Object")).map(|l| if l.starts_with('"') { l } else { "field" }).take(15).collect();
    assert_eq!(short, ["\"Membership\"", "\"First name:\"", "field", "\"Last name:\"", "field", "field", "\"Adult\"", "field", "\"Student\"", "field", "\"Family\"", "\"Quantity\"", "field", "\"Price\"", "field"], "{t}");
}

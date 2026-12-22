//! Barcodes as fields and on pages. Poppler draws the page, and rxing, which shares no code with the engine, reads it.
mod kit;
use kit::*;
use rxing::BarcodeFormat as B;
use serde_json::{json, Value};

const KINDS: [(&str, B); 6] = [("qr", B::QR_CODE), ("pdf417", B::PDF_417), ("datamatrix", B::DATA_MATRIX), ("code128", B::CODE_128), ("code39", B::CODE_39), ("ean13", B::EAN_13)];

fn new(v: Value) -> Vec<NewField> {
    serde_json::from_value(v).unwrap()
}
/// What a scanner reads in an area of a page, given in points from the top left as the page is seen.
fn scan(bytes: &[u8], page: usize, at: Rect, want: B) -> Result<String, String> {
    let n = (page + 1).to_string();
    let o = tool("pdftoppm", &["-r", "300", "-gray", "-cropbox", "-f", &n, "-l", &n], bytes, &[]);
    let mut head = o.splitn(4, |b| b.is_ascii_whitespace());
    let mut word = || String::from_utf8_lossy(head.next().unwrap()).into_owned();
    assert_eq!(word(), "P5");
    let (w, _h): (usize, usize) = (word().parse().unwrap(), word().parse().unwrap());
    let body = &head.next().unwrap()[4..];
    let k = 300.0 / 72.0;
    let (x0, y0, x1, y1) = ((at.x * k) as usize, (at.y * k) as usize, ((at.x + at.w) * k) as usize, ((at.y + at.h) * k) as usize);
    let part: Vec<u8> = (y0..y1).flat_map(|y| body[y * w + x0..y * w + x1].to_vec()).collect();
    rxing::helpers::detect_in_luma(part, (x1 - x0) as u32, (y1 - y0) as u32, Some(want)).map(|r| r.getText().to_owned()).map_err(|e| e.to_string())
}
fn at(d: &mut Doc, name: &str) -> At {
    d.design().unwrap().iter().find(|f| f.spec.name == name).map(|f| (f.page, f.id)).unwrap_or_else(|| panic!("no field {name}"))
}
fn fill(d: &mut Doc, name: &str, value: &str) {
    let (p, i) = at(d, name);
    d.set_field(p, i, value).unwrap();
}
fn one_of(code: &str, text: &str, at: Rect) -> Value {
    json!({ "page": 0, "rect": at, "kind": "barcode", "name": code, "fill": [255, 255, 255], "barcode": { "code": code, "from": "text", "text": text } })
}
/// The entries of a field, read without the engine.
fn entry(bytes: &[u8], name: &str) -> Dictionary {
    let d = Document::load_mem(bytes).unwrap();
    let found = d.objects.values().filter_map(|o| o.as_dict().ok()).find(|x| x.get(b"T").is_ok_and(|t| lopdf::decode_text_string(t).unwrap() == name));
    found.unwrap_or_else(|| panic!("no field {name}")).clone()
}

#[test]
fn every_kind_is_read_on_every_page() {
    let text = [("qr", "Quillfold 12345"), ("pdf417", "Quillfold: 12,345.67 (a/b)"), ("datamatrix", "Quillfold 12345"), ("code128", "Quill-1234567"), ("code39", "QUILL-42 $/+%."), ("ean13", "400638133393")];
    for rot in [0, 90, 180, 270] {
        for crop in [false, true] {
            let mut p = dictionary! { "Rotate" => rot };
            if crop {
                p.set("MediaBox", ints(&[-50, -20, 700, 900]));
                p.set("CropBox", ints(&[30, 40, 530, 740]));
            }
            let mut d = open(&one(&text_at(200, 400, "Some words"), p));
            for ((code, t), (_, format)) in text.iter().zip(KINDS) {
                let place = r(60., 60., 220., 90.);
                d.add_fields(&new(json!([one_of(code, t, place)]))).unwrap();
                let bytes = d.to_bytes().unwrap();
                let want = if *code == "ean13" { "4006381333931" } else { t };
                assert_eq!(scan(&bytes, 0, place, format).as_deref(), Ok(want), "field {code}, turned {rot}, cropped {crop}");
                d.undo().unwrap();
                d.add_barcode(0, place, &Barcode { code: code.to_string(), text: t.to_string(), ..Barcode::default() }, [0; 3]).unwrap();
                let bytes = d.to_bytes().unwrap();
                assert_eq!(scan(&bytes, 0, place, format).as_deref(), Ok(want), "drawn {code}, turned {rot}, cropped {crop}");
                assert!(poppler_text(&bytes).contains("Some words"));
                d.undo().unwrap();
            }
        }
    }
}

#[test]
fn all_that_each_kind_can_hold() {
    let ascii: String = (' '..='~').collect();
    let deep = "Größe 12 €, বাংলা ভাষা, 你好, 😀";
    let long: String = (0..300).map(|i| char::from(b'a' + (i * 7 % 26) as u8)).collect();
    let digits = "31415926535897932384626433832795028841971693993751";
    let table = "First name\tDate\tAmount\nAda\t24/12/2026\t1,234.50";
    let code39: String = ('0'..='9').chain('A'..='Z').chain("-. $/+%".chars()).collect();
    let mut cases: Vec<(usize, String)> = vec![];
    for k in 0..3 {
        cases.extend([ascii.as_str(), deep, &long, digits, table, "x", "UPPER lower UPPER 1a2B3c;d", "ÄÖÜäöüß é", "aé€b?"].map(|t| (k, t.to_owned())));
    }
    cases.extend([ascii.as_str(), digits, "x", "12", "123", "1234567", "AB1234567890cd12", "a\tb\nC\r\n1234 z", "\n\n"].map(|t| (3, t.to_owned())));
    cases.push((4, code39));
    // All the ways in which the first digit of an EAN-13 number is written.
    cases.extend((0..10).map(|i| (5, format!("{i}12345678901"))));
    let place = r(10., 20., 590., 400.);
    for (k, t) in cases {
        let (code, format) = KINDS[k];
        let mut d = open(&one("", dictionary! {}));
        d.add_barcode(0, place, &Barcode { code: code.into(), text: t.clone(), ..Barcode::default() }, [0; 3]).unwrap_or_else(|e| panic!("{code} {t:?}: {e}"));
        let got = scan(&d.to_bytes().unwrap(), 0, place, format).unwrap_or_else(|e| panic!("{code} {t:?}: {e}"));
        if k == 5 { assert_eq!(got[..12], t) } else { assert_eq!(got, t, "{code}") }
    }
}

#[test]
fn error_correction_of_every_level() {
    let place = r(20., 20., 300., 200.);
    for (k, most) in [(0, 3), (1, 8)] {
        for e in 0..=most {
            let mut d = open(&one("", dictionary! {}));
            let mut f = one_of(KINDS[k].0, "Level of correction", place);
            f["barcode"]["ecc"] = json!(e);
            d.add_fields(&new(json!([f]))).unwrap();
            let bytes = d.to_bytes().unwrap();
            assert_eq!(scan(&bytes, 0, place, KINDS[k].1).as_deref(), Ok("Level of correction"), "{k} {e}");
            assert_eq!(entry(&bytes, KINDS[k].0).get(b"PMD").unwrap().as_dict().unwrap().get(b"ECC").unwrap().as_i64().unwrap(), e);
            assert_eq!(d.design().unwrap()[0].spec.barcode.as_ref().unwrap().ecc, Some(e as u8));
        }
    }
}

/// A form with one field of each kind that a barcode can follow.
fn form() -> Doc {
    let mut d = open(&{
        let mut m = Mk::new();
        for _ in 0..2 {
            m.page("", helv(), dictionary! {});
        }
        m.done()
    });
    d.add_fields(&new(json!([
        { "page": 0, "rect": r(300., 40., 200., 200.), "kind": "barcode", "name": "code", "fill": [255, 255, 255], "barcode": { "code": "qr", "from": "fields", "of": ["name", "agree", "colour", "amount"], "layout": "named" } },
        { "page": 0, "rect": r(40., 40., 150., 20.), "kind": "text", "name": "name" },
        { "page": 0, "rect": r(40., 70., 16., 16.), "kind": "check", "name": "agree", "export": "Agreed" },
        { "page": 0, "rect": r(40., 100., 150., 20.), "kind": "combo", "name": "colour", "options": ["r | Red", "g | Green"] },
        { "page": 0, "rect": r(40., 130., 150., 20.), "kind": "text", "name": "amount", "format": { "kind": "number", "decimals": 2, "style": 0, "symbol": "$", "before": true } },
        { "page": 0, "rect": r(40., 160., 150., 20.), "kind": "text", "name": "secret", "password": true },
    ]))).unwrap();
    d
}
const SPOT: Rect = Rect { x: 300., y: 40., w: 200., h: 200. };

#[test]
fn a_barcode_follows_its_fields() {
    let mut d = form();
    let empty = d.to_bytes().unwrap();
    assert!(scan(&empty, 0, SPOT, B::QR_CODE).is_err(), "nothing is filled in yet");
    fill(&mut d, "name", "Ada Größe");
    fill(&mut d, "agree", "true");
    fill(&mut d, "colour", "Green");
    fill(&mut d, "amount", "1234.5");
    let want = "name: Ada Größe\nagree: Agreed\ncolour: Green\namount: $1,234.50";
    let bytes = d.to_bytes().unwrap();
    assert_eq!(scan(&bytes, 0, SPOT, B::QR_CODE).as_deref(), Ok(want));
    assert_eq!(lopdf::decode_text_string(entry(&bytes, "code").get(b"V").unwrap()).unwrap(), want);
    // It is still so after opening the file again, and one step back takes back the value and the barcode together.
    let mut again = open(&bytes);
    fill(&mut again, "name", "Bob");
    assert!(scan(&again.to_bytes().unwrap(), 0, SPOT, B::QR_CODE).unwrap().starts_with("name: Bob\n"));
    again.undo().unwrap();
    assert_eq!(scan(&again.to_bytes().unwrap(), 0, SPOT, B::QR_CODE).as_deref(), Ok(want));
    // Data that comes in counts, and so does starting again. The barcode itself is no data.
    let row = d.form_row().unwrap();
    assert!(row.iter().all(|r| r.0 != "code") && row.len() == 4, "{row:?}");
    d.import_form(&vec![("name".into(), vec!["Eve".into()]), ("code".into(), vec!["no".into()])]).unwrap();
    assert!(scan(&d.to_bytes().unwrap(), 0, SPOT, B::QR_CODE).unwrap().starts_with("name: Eve\n"));
    d.reset_form().unwrap();
    assert!(scan(&d.to_bytes().unwrap(), 0, SPOT, B::QR_CODE).is_err());
}

#[test]
fn layouts_names_and_copies() {
    let mut d = form();
    // Nobody can type a tab here, but it can be there from another program.
    let a = at(&mut d, "name");
    d.change_fields(&[a], json!({ "value": "Ada\tB" }).as_object().unwrap()).unwrap();
    fill(&mut d, "amount", "2");
    let set = |d: &mut Doc, v: Value| {
        let a = at(d, "code");
        d.change_fields(&[a], v.as_object().unwrap())
    };
    let base = json!({ "code": "qr", "from": "fields", "of": ["name", "amount"] });
    let with = |k: &str, v: Value| { let mut b = base.clone(); b[k] = v; json!({ "barcode": b }) };
    for (layout, want) in [("lines", "Ada\tB\n$2.00"), ("table", "name\tamount\nAda B\t$2.00")] {
        set(&mut d, with("layout", json!(layout))).unwrap();
        assert_eq!(scan(&d.to_bytes().unwrap(), 0, SPOT, B::QR_CODE).as_deref(), Ok(want));
    }
    // It follows a new name, and leaves out a field that is gone.
    let a = at(&mut d, "name");
    d.change_fields(&[a], json!({ "name": "person" }).as_object().unwrap()).unwrap();
    assert_eq!(scan(&d.to_bytes().unwrap(), 0, SPOT, B::QR_CODE).as_deref(), Ok("person\tamount\nAda B\t$2.00"));
    // A copied page has fields and a barcode of its own.
    d.repeat_page(0, 1).unwrap();
    let (p, i) = at(&mut d, "person 2");
    d.set_field(p, i, "Zoe").unwrap();
    let bytes = d.to_bytes().unwrap();
    assert_eq!(scan(&bytes, 1, SPOT, B::QR_CODE).as_deref(), Ok("person 2\tamount 2\nZoe\t"));
    assert_eq!(scan(&bytes, 0, SPOT, B::QR_CODE).as_deref(), Ok("person\tamount\nAda B\t$2.00"));
    let a = at(&mut d, "amount");
    d.delete_fields(&[a]).unwrap();
    assert_eq!(scan(&d.to_bytes().unwrap(), 0, SPOT, B::QR_CODE).as_deref(), Ok("person\nAda B"));
    for bad in [json!(["secret"]), json!(["code"]), json!(["gone"])] {
        assert!(set(&mut d, with("of", bad)).is_err());
    }
    for (k, v) in [("code", json!("other")), ("from", json!("x")), ("layout", json!("x")), ("ecc", json!(4))] {
        assert!(set(&mut d, with(k, v)).is_err(), "{k}");
    }
}

#[test]
fn described_for_other_programs() {
    let mut d = open(&one("", dictionary! {}));
    for ((code, _), name) in KINDS.into_iter().zip(["QRCode", "PDF417", "DataMatrix", "", "", ""]) {
        let place = r(72., 72., 144., 72.);
        d.add_fields(&new(json!([one_of(code, "400638133393", place)]))).unwrap();
        let bytes = d.to_bytes().unwrap();
        let f = entry(&bytes, code);
        assert_eq!(f.get(b"FT").unwrap().as_name().unwrap(), b"Tx");
        assert_eq!(f.get(b"Ff").unwrap().as_i64().unwrap() & 1, 1, "nobody types into it");
        let Ok(p) = f.get(b"PMD") else { assert_eq!(name, "", "{code}"); continue };
        let p = p.as_dict().unwrap();
        assert_eq!(p.get(b"Symbology").unwrap().as_name().unwrap(), name.as_bytes());
        assert_eq!(p.get(b"Type").unwrap().as_name().unwrap(), b"PaperMetaData");
        let n = |k: &str| p.get(k.as_bytes()).unwrap().as_float().unwrap();
        assert_eq!((n("Width"), n("Height"), n("Version")), (2.0, 1.0, 1.0));
        assert!(n("XSymWidth") >= 4.0 && n("XSymHeight") >= n("XSymWidth") && n("Resolution") == 600.0);
        if code == "pdf417" {
            assert!(n("nCodeWordCol") >= 1.0 && n("nCodeWordRow") >= 3.0);
        }
        // Moved to a wider place, it is drawn and described again.
        let v = d.design().unwrap();
        let me = v.iter().find(|f| f.spec.name == code).unwrap();
        d.place_fields(&[(0, me.id, r(72., 72., 216., 72.))]).unwrap();
        let p = entry(&d.to_bytes().unwrap(), code);
        assert_eq!(p.get(b"PMD").unwrap().as_dict().unwrap().get(b"Width").unwrap().as_float().unwrap(), 3.0);
    }
}

#[test]
fn what_does_not_fit_is_told() {
    let mut d = open(&one("", dictionary! {}));
    let place = r(50., 50., 120., 40.);
    d.add_fields(&new(json!([one_of("ean13", "12345", place), one_of("code39", "abc", r(50., 100., 120., 40.)), one_of("qr", &"long ".repeat(100), r(50., 150., 40., 40.))]))).unwrap();
    let all = d.design().unwrap();
    let why: Vec<&str> = all.iter().map(|f| f.spec.barcode.as_ref().unwrap().problem.as_str()).collect();
    assert!(why[0].contains("12 digits") && why[1].contains("capital letters") && why[2].contains("larger"), "{why:?}");
    let t = poppler_text(&d.to_bytes().unwrap()).split_whitespace().collect::<Vec<_>>().join(" ");
    assert!(t.contains("EAN-13 holds"), "the field says so itself: {t}");
    // Light bars on a dark ground are not read by many scanners.
    let mut f = one_of("qr", "x", place);
    f["name"] = json!("pale");
    f["color"] = json!([250, 250, 0]);
    d.add_fields(&new(json!([f]))).unwrap();
    assert!(d.design().unwrap().last().unwrap().spec.barcode.as_ref().unwrap().problem.contains("dark bars"));
    assert!(d.add_barcode(0, place, &Barcode { text: String::new(), ..Barcode::default() }, [0; 3]).is_err());
    assert!(d.add_barcode(0, place, &Barcode { code: "ean13".into(), text: "1".into(), ..Barcode::default() }, [0; 3]).is_err());
}

#[test]
fn a_barcode_of_another_program_stays_as_it_is() {
    let mut m = Mk::new();
    let look = m.form(dictionary! { "BBox" => ints(&[0, 0, 100, 100]) }, "1 0 0 rg 0 0 100 100 re f");
    let w = m.d.add_object(dictionary! {
        "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "T" => Object::string_literal("theirs"), "Ff" => 1, "F" => 4, "Rect" => ints(&[100, 600, 200, 700]), "V" => Object::string_literal("old"),
        "AP" => dictionary! { "N" => look }, "PMD" => dictionary! { "Type" => "PaperMetaData", "Version" => 1, "Symbology" => "QRCode", "Width" => 1, "Height" => 1, "XSymWidth" => 4, "XSymHeight" => 4, "ECC" => 2 },
    });
    m.page("", helv(), dictionary! { "Annots" => vec![w.into()] });
    let mut d = open(&m.done_with(dictionary! { "AcroForm" => dictionary! { "Fields" => vec![w.into()] } }, dictionary! {}));
    d.add_fields(&new(json!([{ "page": 0, "rect": r(20., 20., 100., 20.), "kind": "text", "name": "mine" }]))).unwrap();
    fill(&mut d, "mine", "x");
    let v = d.design().unwrap();
    let b = v.iter().find(|f| f.spec.name == "theirs").unwrap();
    assert_eq!((b.spec.kind.as_str(), b.spec.barcode.as_ref().unwrap().from.as_str(), b.spec.barcode.as_ref().unwrap().ecc), ("barcode", "other", Some(2)));
    let bytes = d.to_bytes().unwrap();
    assert!(poppler(&bytes, 0).count(r(100., 92., 100., 100.), [255, 0, 0]) > 9000, "its picture is still there");
    // Given a content here, it is one of ours.
    d.change_fields(&[(b.page, b.id)], json!({ "barcode": { "code": "qr", "from": "fields", "of": ["mine"] }, "fill": [255, 255, 255] }).as_object().unwrap()).unwrap();
    assert_eq!(scan(&d.to_bytes().unwrap(), 0, r(100., 92., 100., 100.), B::QR_CODE).as_deref(), Ok("x"));
}

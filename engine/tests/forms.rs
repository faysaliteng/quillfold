mod kit;
use kit::*;

fn field<'a>(v: &'a [Field], name: &str) -> &'a Field {
    v.iter().find(|f| f.name.ends_with(name)).unwrap_or_else(|| panic!("no field {name}"))
}
fn set(d: &mut Doc, name: &str, value: &str) -> anyhow::Result<()> {
    let id = field(&d.fields(0)?, name).id;
    d.set_field(0, id, value)
}

/// Text, comb, multi-line, read-only, check boxes, radio buttons, combo boxes and lists, with /F1 and export values.
fn synthetic(rot: i64) -> Vec<u8> {
    let mut m = Mk::new();
    let font = m.d.add_object(helv().get(b"Font").unwrap().as_dict().unwrap().get(b"F1").unwrap().clone());
    let t = |s: &str| Object::string_literal(s);
    let states = |m: &mut Mk, on: &str| {
        let b = |m: &mut Mk, c: &str| m.form(dictionary! { "BBox" => ints(&[0, 0, 20, 20]) }, c);
        let (y, n) = (b(m, "0 0.5 0 rg 4 4 12 12 re f"), b(m, "0 G 1 1 18 18 re S"));
        let mut s = dictionary! { "Off" => n };
        s.set(on, y);
        dictionary! { "N" => s }
    };
    let mut kids: Vec<Object> = vec![];
    let mut fields: Vec<Object> = vec![];
    let mut add = |m: &mut Mk, name: &str, ft: &str, y: i64, ff: i64, more: Dictionary| {
        let mut w = dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => ft, "T" => t(name), "Ff" => ff, "F" => 4, "Rect" => ints(&[100, y, 300, y + 20]), "DA" => t("/F1 12 Tf 0 g") };
        more.iter().for_each(|(k, v)| w.set(k.clone(), v.clone()));
        let id = m.d.add_object(w);
        kids.push(id.into());
        fields.push(id.into());
        id
    };
    add(&mut m, "plain", "Tx", 700, 0, dictionary! {});
    add(&mut m, "short", "Tx", 670, 0, dictionary! { "MaxLen" => 5 });
    add(&mut m, "comb", "Tx", 640, 1 << 24, dictionary! { "MaxLen" => 4 });
    add(&mut m, "lines", "Tx", 580, 1 << 12, dictionary! { "Rect" => ints(&[100, 580, 300, 630]) });
    add(&mut m, "fixed", "Tx", 550, 1, dictionary! { "V" => t("stays") });
    let pairs = |v: &[(&str, &str)]| Object::Array(v.iter().map(|(a, b)| if a == b { t(a) } else { vec![t(a), t(b)].into() }).collect());
    add(&mut m, "combo", "Ch", 520, 1 << 17, dictionary! { "Opt" => pairs(&[("us", "United States"), ("bd", "Bangladesh"), ("Other", "Other")]) });
    add(&mut m, "free", "Ch", 490, 1 << 17 | 1 << 18, dictionary! { "Opt" => pairs(&[("A", "A"), ("B", "B")]) });
    add(&mut m, "list", "Ch", 420, 0, dictionary! { "Opt" => pairs(&[("One", "One"), ("Two", "Two"), ("Three", "Three")]), "Rect" => ints(&[100, 420, 300, 480]) });
    add(&mut m, "many", "Ch", 350, 1 << 21, dictionary! { "Opt" => pairs(&[("One", "One"), ("Two", "Two"), ("Three", "Three")]), "Rect" => ints(&[100, 350, 300, 410]), "V" => vec![t("One"), t("Three")] });
    let ap = states(&mut m, "Ja");
    add(&mut m, "check", "Btn", 320, 0, dictionary! { "AP" => ap, "AS" => "Off", "Rect" => ints(&[100, 320, 120, 340]) });
    let group = m.d.new_object_id();
    let mut buttons: Vec<Object> = vec![];
    for (i, on) in ["red", "green", "blue"].iter().enumerate() {
        let (x, ap) = (100 + 40 * i as i64, states(&mut m, on));
        let id = m.d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "Parent" => group, "F" => 4, "AP" => ap, "AS" => "Off", "Rect" => ints(&[x, 290, x + 20, 310]) });
        kids.push(id.into());
        buttons.push(id.into());
    }
    m.d.objects.insert(group, dictionary! { "FT" => "Btn", "Ff" => 1 << 15 | 1 << 14, "T" => t("color"), "Kids" => buttons }.into());
    fields.push(group.into());
    m.page("", helv(), dictionary! { "Annots" => kids, "Rotate" => rot });
    m.done_with(dictionary! { "AcroForm" => dictionary! { "Fields" => fields, "DA" => t("/F1 12 Tf 0 g"), "DR" => dictionary! { "Font" => dictionary! { "F1" => font } } } }, dictionary! {})
}

#[test]
fn fills_the_w9() {
    let mut d = sample("form.pdf");
    set(&mut d, "f1_01[0]", "Jane Q. Example").unwrap();
    set(&mut d, "f1_02[0]", "জেনের দোকান 你好 Zoë").unwrap();
    for (f, v) in [("f1_11[0]", "123"), ("f1_12[0]", "45"), ("f1_13[0]", "6789")] {
        set(&mut d, f, v).unwrap();
    }
    set(&mut d, "c1_1[2]", "true").unwrap();
    let e = set(&mut d, "f1_11[0]", "1234").unwrap_err().to_string();
    assert!(e.contains("3 characters"), "{e}");
    let out = d.to_bytes().unwrap();
    let v = open(&out).fields(0).unwrap();
    for (f, x) in [("f1_01[0]", "Jane Q. Example"), ("f1_02[0]", "জেনের দোকান 你好 Zoë"), ("f1_11[0]", "123"), ("f1_13[0]", "6789")] {
        assert_eq!(field(&v, f).value, x);
    }
    assert!(field(&v, "c1_1[2]").checked && !field(&v, "c1_1[1]").checked);
    assert_eq!(field(&v, "f1_11[0]").max_len, Some(3));
    // Poppler shows it: the name, each digit in its own box, the tick, and the Bengali and Chinese words.
    let t = String::from_utf8(tool("pdftotext", &["-bbox", "-l", "1"], &out, &["-"])).unwrap();
    assert!(t.contains(">Jane</word>"));
    let x = |s: &str| t.lines().filter(|l| l.contains(&format!(">{s}</word>"))).filter_map(|l| l.split('"').nth(1)?.parse::<f32>().ok()).collect::<Vec<_>>();
    for (i, s) in ["1", "2", "3"].iter().enumerate() {
        assert!(x(s).iter().any(|x| (x - (417.6 + 14.4 * i as f32 + 4.0)).abs() < 4.0), "{s} at {:?}", x(s));
    }
    let (old, new) = (poppler(&std::fs::read(root().join("tests-pdf/form.pdf")).unwrap(), 0), poppler(&out, 0));
    let dark = |p: &Pic, a: Rect| (a.x as usize..(a.x + a.w) as usize).filter(|&x| (0..a.h as usize).any(|y| p.at(x as f32, a.y + y as f32)[1] < 140)).count();
    assert_eq!(dark(&old, r(60., 143., 100., 11.)), 0);
    assert!(dark(&new, r(60., 143., 60., 11.)) > 25 && dark(&new, r(110., 143., 70., 11.)) > 15);
    let tick = field(&v, "c1_1[2]").rect;
    // Poppler for Windows has no font for the tick.
    assert!(cfg!(windows) || new.count(tick, [255; 3]) + 5 < old.count(tick, [255; 3]));
    // Adobe programs prefer the XFA copy of the form, and refuse files whose usage rights are broken.
    let f = load(&out);
    let form = f.dereference(f.catalog().unwrap().get(b"AcroForm").unwrap()).unwrap().1.as_dict().unwrap();
    assert!(!form.has(b"XFA") && !f.catalog().unwrap().has(b"Perms"));
    // All fonts used for typed words are inside the file.
    let fonts = String::from_utf8(tool("pdffonts", &["-l", "1"], &out, &[])).unwrap();
    println!("{fonts}");
    // Clear it again.
    let mut d = open(&out);
    set(&mut d, "f1_02[0]", "").unwrap();
    set(&mut d, "c1_1[2]", "false").unwrap();
    let mut e = round(&mut d);
    let v = e.fields(0).unwrap();
    assert!(field(&v, "f1_02[0]").value.is_empty() && !field(&v, "c1_1[2]").checked);
    assert_eq!(dark(&poppler(&d.to_bytes().unwrap(), 0), r(60., 143., 100., 11.)), 0);
}

#[test]
fn every_kind_of_field() {
    for rot in [0, 90, 180, 270] {
        let mut d = open(&synthetic(rot));
        assert_eq!(d.fields(0).unwrap().len(), 13);
        set(&mut d, "plain", "Hello (world) \\ ok").unwrap();
        set(&mut d, "short", "abcde").unwrap();
        assert!(set(&mut d, "short", "abcdef").is_err());
        set(&mut d, "comb", "WXYZ").unwrap();
        set(&mut d, "lines", "first line\nsecond line").unwrap();
        assert!(set(&mut d, "fixed", "x").unwrap_err().to_string().contains("read-only"));
        set(&mut d, "combo", "Bangladesh").unwrap();
        assert!(set(&mut d, "combo", "Atlantis").is_err());
        set(&mut d, "free", "my own").unwrap();
        set(&mut d, "list", "Two").unwrap();
        set(&mut d, "many", "Two").unwrap();
        set(&mut d, "check", "true").unwrap();
        let radios: Vec<usize> = d.fields(0).unwrap().iter().filter(|f| f.kind == "radio").map(|f| f.id).collect();
        d.set_field(0, radios[0], "true").unwrap();
        d.set_field(0, radios[2], "true").unwrap();
        let out = d.to_bytes().unwrap();
        let v = open(&out).fields(0).unwrap();
        for (f, x) in [("plain", "Hello (world) \\ ok"), ("short", "abcde"), ("comb", "WXYZ"), ("fixed", "stays"), ("combo", "Bangladesh"), ("free", "my own"), ("list", "Two"), ("many", "Two")] {
            assert_eq!(field(&v, f).value, x, "{f}, rotation {rot}");
        }
        assert_eq!(field(&v, "lines").value.replace("\r\n", "\n").replace('\r', "\n"), "first line\nsecond line");
        assert!(field(&v, "check").checked);
        assert_eq!(v.iter().filter(|f| f.kind == "radio").map(|f| f.checked).collect::<Vec<_>>(), [false, false, true]);
        // The file has the export value, as the program that reads the form expects.
        let f = load(&out);
        let has = |name: &str, key: &[u8], want: &str| {
            f.objects.values().filter_map(|o| o.as_dict().ok()).any(|o| o.get(b"T").and_then(|t| t.as_str()).is_ok_and(|t| t == name.as_bytes()) && o.get(key).is_ok_and(|v| v.as_str().or(v.as_name()).is_ok_and(|v| v == want.as_bytes())))
        };
        assert!(has("combo", b"V", "bd"), "combo V");
        assert!(has("check", b"V", "Ja") && has("check", b"AS", "Ja") && has("color", b"V", "blue"));
        let t = poppler_text(&out);
        for w in ["Hello (world)", "abcde", "first line", "second line", "Bangladesh", "my own", "Two"] {
            assert!(rot != 0 || t.contains(w), "{w} is not visible: {t}");
        }
        let pic = poppler(&out, 0);
        for (f, on) in v.iter().filter(|f| f.kind == "radio" || f.kind == "checkbox").map(|f| (f, f.checked)) {
            assert_eq!(like(pic.at(f.rect.x + 10., f.rect.y + 10.), [0, 128, 0]), on, "{} rotation {rot}", f.name);
        }
        set(&mut d, "check", "false").unwrap();
        set(&mut d, "plain", "").unwrap();
        let v = round(&mut d).fields(0).unwrap();
        assert!(!field(&v, "check").checked && field(&v, "plain").value.is_empty());
        for _ in 0..2 {
            d.undo().unwrap();
        }
        assert_eq!(field(&d.fields(0).unwrap(), "plain").value, "Hello (world) \\ ok");
    }
}

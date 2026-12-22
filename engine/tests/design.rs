//! Making and changing form fields.
mod kit;
use kit::*;
use serde_json::{json, Value};

const PAPER: [u8; 3] = [255; 3];
const RED: [u8; 3] = [255, 0, 0];

fn new(v: Value) -> Vec<NewField> {
    serde_json::from_value(v).unwrap()
}
fn set(d: &mut Doc, at: &[At], v: Value) -> anyhow::Result<()> {
    d.change_fields(at, v.as_object().unwrap())
}
fn by<'a>(v: &'a [Designed], name: &str) -> &'a Designed {
    v.iter().find(|f| f.spec.name == name).unwrap_or_else(|| panic!("no field {name} in {:?}", v.iter().map(|f| &f.spec.name).collect::<Vec<_>>()))
}
fn at(d: &mut Doc, name: &str) -> At {
    let v = d.design().unwrap();
    let f = by(&v, name);
    (f.page, f.id)
}
fn fill(d: &mut Doc, name: &str, value: &str) -> anyhow::Result<()> {
    let (p, i) = at(d, name);
    d.set_field(p, i, value)
}
fn value(d: &mut Doc, name: &str) -> String {
    let (p, i) = at(d, name);
    d.fields(p).unwrap().into_iter().find(|f| f.id == i).unwrap().value
}
/// The colour of the signs, also under the tint that PDFium lays over fields.
fn green(c: [u8; 3]) -> bool {
    c[1] as i32 > c[0] as i32 + 50 && c[1] as i32 > c[2] as i32 + 50
}
/// Pages turned each way, plain and with a crop box that does not start at zero.
fn pages() -> Vec<(i64, bool, Vec<u8>)> {
    let mut v = vec![];
    for rot in [0, 90, 180, 270] {
        for crop in [false, true] {
            let mut p = dictionary! { "Rotate" => rot };
            if crop {
                p.set("MediaBox", ints(&[-50, -20, 700, 900]));
                p.set("CropBox", ints(&[30, 40, 530, 740]));
            }
            v.push((rot, crop, one(&text_at(200, 400, "Some words"), p)));
        }
    }
    v
}
/// One of each kind, in fixed places.
fn all() -> Value {
    let red = json!([255, 0, 0]);
    json!([
        { "page": 0, "rect": r(50., 50., 150., 20.), "kind": "text", "name": "one line", "tip": "Your name", "border": red, "size": 11, "value": "Start" },
        { "page": 0, "rect": r(50., 80., 150., 50.), "kind": "text", "name": "lines", "multiline": true, "border": red, "size": 10 },
        { "page": 0, "rect": r(50., 140., 160., 20.), "kind": "text", "name": "comb", "comb": true, "max_len": 8, "border": red, "size": 11 },
        { "page": 0, "rect": r(50., 170., 150., 20.), "kind": "text", "name": "secret", "password": true, "border": red },
        { "page": 0, "rect": r(50., 200., 16., 16.), "kind": "check", "name": "tick", "border": red, "color": [0, 128, 0], "mark": "square" },
        { "page": 0, "rect": r(80., 200., 16., 16.), "kind": "radio", "name": "size", "export": "small", "border": red, "color": [0, 128, 0] },
        { "page": 0, "rect": r(110., 200., 16., 16.), "kind": "radio", "name": "size", "export": "large", "border": red, "color": [0, 128, 0], "value": "true" },
        { "page": 0, "rect": r(50., 230., 150., 20.), "kind": "combo", "name": "land", "options": ["us | United States", "Bangladesh"], "border": red, "size": 11 },
        { "page": 0, "rect": r(50., 260., 150., 60.), "kind": "list", "name": "list", "options": ["One", "Two", "Three"], "several": true, "border": red, "size": 11, "value": "Two" },
        { "page": 0, "rect": r(50., 330., 100., 24.), "kind": "button", "name": "clear", "caption": "Clear all", "action": { "kind": "reset" }, "fill": [230, 230, 230], "border": red, "size": 11 },
        { "page": 0, "rect": r(170., 330., 100., 24.), "kind": "button", "name": "web", "caption": "Site", "action": { "kind": "web", "url": "https://example.com/a?b=1" }, "border": red, "size": 11 },
        { "page": 0, "rect": r(50., 370., 200., 40.), "kind": "signature", "name": "sign", "border": red },
    ])
}

#[test]
fn every_kind_on_every_page() {
    for (rot, crop, b) in pages() {
        let what = format!("rotation {rot}, crop {crop}");
        let mut d = open(&b);
        let before = poppler(&b, 0);
        assert!(!d.info().has_form);
        let made = d.add_fields(&new(all())).unwrap();
        assert_eq!(made, (0..12).map(|i| (0, i)).collect::<Vec<_>>());
        assert!(d.info().has_form);
        let out = d.to_bytes().unwrap();
        let mut e = open(&out);
        let v = e.design().unwrap();
        for (f, j) in v.iter().zip(all().as_array().unwrap()) {
            let want: Rect = serde_json::from_value(j["rect"].clone()).unwrap();
            assert!(close(f.rect, want, 0.05), "{what}: {f:?}");
            let got = serde_json::to_value(f).unwrap();
            for (k, x) in j.as_object().unwrap().iter().filter(|(k, _)| *k != "rect") {
                assert!(got[k] == *x || got[k].as_f64().is_some() && got[k].as_f64() == x.as_f64(), "{what}: {k} of {} is {}, not {x}", f.spec.name, got[k]);
            }
        }
        let kinds: Vec<String> = e.fields(0).unwrap().into_iter().map(|f| f.kind).collect();
        assert_eq!(kinds, ["text", "text", "text", "text", "checkbox", "radio", "radio", "combo", "list", "button", "button", "signature"], "{what}");
        // Frames, signs and the rest of the page, in two programs.
        for (who, pic) in [("poppler", poppler(&out, 0)), ("engine", engine_pic(&mut e, 0))] {
            let what = format!("{who}, {what}");
            for f in &v {
                let (x, y) = (f.rect.x + f.rect.w / 2., f.rect.y);
                if f.spec.kind == "radio" {
                    continue;
                }
                assert!((0..2).any(|k| like(pic.at(x, y + k as f32), RED) || pic.at(x, y + k as f32)[1] < 170), "top edge of {}, {what}: {:?}", f.spec.name, pic.at(x, y));
            }
            assert!(green(pic.at(118., 208.)), "radio, {what}: {:?}", pic.at(118., 208.));
            assert!(!green(pic.at(88., 208.)) && !green(pic.at(58., 208.)), "off, {what}");
            // Upright letters: the word is wider than it is high.
            let dark = |a: Rect| -> Vec<(usize, usize)> { (a.y as usize..(a.y + a.h) as usize).flat_map(|y| (a.x as usize..(a.x + a.w) as usize).map(move |x| (x, y))).filter(|&(x, y)| { let c = pic.at(x as f32, y as f32); c.iter().all(|v| *v < 130) }).collect() };
            let ink = dark(r(52., 52., 146., 16.));
            let span = |i: fn(&(usize, usize)) -> usize| ink.iter().map(i).max().unwrap_or(0) - ink.iter().map(i).min().unwrap_or(0);
            assert!(span(|p| p.0) > 18 && span(|p| p.0) < 40 && span(|p| p.1) < 12, "text, {what}: {ink:?}");
            assert!(ink.iter().map(|p| p.0).min().unwrap() < 60, "left, {what}");
            if who == "poppler" {
                // Nothing else on the page has changed.
                let area = r(45., 45., 235., 370.);
                let mut bad = 0;
                for y in 0..pic.h {
                    for x in 0..pic.w {
                        let (fx, fy) = (x as f32, y as f32);
                        let inside = fx >= area.x && fy >= area.y && fx <= area.x + area.w && fy <= area.y + area.h;
                        bad += (!inside && pic.at(fx, fy) != before.at(fx, fy)) as usize;
                    }
                }
                assert_eq!(bad, 0, "{what}");
            }
        }
        // The usual filling works on them.
        fill(&mut e, "one line", "Jane Example").unwrap();
        fill(&mut e, "lines", "first\nsecond").unwrap();
        fill(&mut e, "comb", "ABCD1234").unwrap();
        assert!(fill(&mut e, "comb", "ABCD12345").is_err());
        fill(&mut e, "secret", "abc").unwrap();
        fill(&mut e, "tick", "true").unwrap();
        fill(&mut e, "land", "Bangladesh").unwrap();
        e.set_field(0, 5, "true").unwrap();
        let out = e.to_bytes().unwrap();
        let mut e = open(&out);
        assert_eq!([value(&mut e, "one line"), value(&mut e, "comb"), value(&mut e, "land")], ["Jane Example", "ABCD1234", "Bangladesh"]);
        let pic = poppler(&out, 0);
        assert!(like(pic.at(58., 208.), [0, 128, 0]) && like(pic.at(88., 208.), [0, 128, 0]) && !like(pic.at(118., 208.), [0, 128, 0]), "{what}");
        if rot == 0 {
            let t = poppler_text(&out);
            assert!(t.contains("Jane Example") && t.contains("first") && t.contains("Bangladesh") && t.contains("Clear all") && !t.contains("abc"), "{t}");
        }
        if (rot, crop) == (90, true) || (rot, crop) == (0, false) {
            shot(&mut e, 0, &format!("design-{rot}.png"));
            std::fs::write(root().join(format!("tmp/design-{rot}.pdf")), &out).unwrap();
        }
        d.undo().unwrap();
        assert!(d.design().unwrap().is_empty() && !d.info().has_form);
        d.redo().unwrap();
        assert_eq!(d.design().unwrap().len(), 12);
    }
}

#[test]
fn change_every_setting() {
    let mut d = open(&one("", dictionary! {}));
    d.add_fields(&new(all())).unwrap();
    let a = at(&mut d, "one line");
    set(&mut d, &[a], json!({ "name": "person.first", "tip": "নাম", "required": true, "readonly": true, "align": 2, "font": "Times", "size": 14, "color": [255, 0, 0], "fill": [255, 255, 0], "border": null, "width": 2, "line": "dashed", "max_len": 30, "value": "Zoë" })).unwrap();
    let a = at(&mut d, "lines");
    set(&mut d, &[a], json!({ "name": "person.last" })).unwrap();
    let mut e = round(&mut d);
    let v = e.design().unwrap();
    let f = &by(&v, "person.first").spec;
    assert!(f.tip == "নাম" && f.required && f.readonly && f.align == 2 && f.font == "Times" && f.size == 14.0 && f.color == RED && f.fill == Some([255, 255, 0]) && f.border.is_none() && f.line == "dashed" && f.max_len == Some(30) && f.value == "Zoë", "{f:?}");
    assert!(by(&v, "person.last").spec.multiline);
    assert_eq!(value(&mut e, "person.first"), "Zoë");
    let out = d.to_bytes().unwrap();
    let pic = poppler(&out, 0);
    assert!(like(pic.at(60., 60.), [255, 255, 0]) && pic.count(r(165., 50., 35., 20.), RED) > 5 && pic.count(r(50., 50., 80., 20.), RED) == 0, "right, red on yellow");
    // Both are in one group now.
    let f = load(&out);
    let groups = f.objects.values().filter_map(|o| o.as_dict().ok()).filter(|o| o.get(b"T").and_then(|t| t.as_str()).is_ok_and(|t| t == b"person")).count();
    assert_eq!(groups, 1);
    // Names that cannot be.
    let a = at(&mut d, "comb");
    for bad in ["", "a..b", ".a", "person", "person.first", "person.first.x", "tick"] {
        assert!(set(&mut d, &[a], json!({ "name": bad })).is_err(), "{bad}");
    }
    for bad in [json!({ "max_len": null }), json!({ "multiline": true }), json!({ "font": "Wingdings" }), json!({ "size": -4 }), json!({ "value": "far too long for this" }), json!({ "align": "x" })] {
        assert!(set(&mut d, &[a], bad.clone()).is_err(), "{bad}");
    }
    let a = at(&mut d, "land");
    assert!(set(&mut d, &[a], json!({ "options": [] })).is_err() && set(&mut d, &[a], json!({ "options": ["a", "a"] })).is_err() && set(&mut d, &[a], json!({ "value": "Atlantis" })).is_err());
    set(&mut d, &[a], json!({ "options": ["x | Eins", "Zwei"], "value": "Eins", "custom": true })).unwrap();
    assert_eq!(value(&mut d, "land"), "Eins");
    let a = at(&mut d, "web");
    for bad in ["javascript:alert(1)", "file:///etc/passwd", "https://", "", "https://a b"] {
        assert!(set(&mut d, &[a], json!({ "action": { "kind": "web", "url": bad } })).is_err(), "{bad}");
    }
    // A new name for the value of a tick box follows into the value.
    fill(&mut d, "tick", "true").unwrap();
    let a = at(&mut d, "tick");
    set(&mut d, &[a], json!({ "export": "Ja", "mark": "cross" })).unwrap();
    let mut e = round(&mut d);
    assert!(e.fields(0).unwrap()[4].checked && e.design().unwrap()[4].spec.export == "Ja");
    assert!(green(poppler(&d.to_bytes().unwrap(), 0).at(58., 208.)));
}

#[test]
fn radio_groups() {
    let mut d = open(&one("", dictionary! {}));
    let b = |x: f32, name: &str| json!({ "page": 0, "rect": r(x, 100., 16., 16.), "kind": "radio", "name": name });
    d.add_fields(&new(json!([b(50., "one"), b(80., "one"), b(110., "one"), b(150., "two")]))).unwrap();
    let v = d.design().unwrap();
    assert_eq!(v.iter().map(|f| (&*f.spec.name, &*f.spec.export, f.places)).collect::<Vec<_>>(), [("one", "Yes", 3), ("one", "Yes 2", 3), ("one", "Yes 3", 3), ("two", "Yes", 1)]);
    d.set_field(0, 1, "true").unwrap();
    d.set_field(0, 3, "true").unwrap();
    let on = |d: &mut Doc| d.fields(0).unwrap().iter().map(|f| f.checked).collect::<Vec<_>>();
    assert_eq!(on(&mut round(&mut d)), [false, true, false, true]);
    // One moves over into the other group, and one starts a group of its own.
    set(&mut d, &[(0, 1)], json!({ "name": "two" })).unwrap();
    set(&mut d, &[(0, 2)], json!({ "name": "three" })).unwrap();
    let v = d.design().unwrap();
    assert_eq!(v.iter().map(|f| (&*f.spec.name, f.places)).collect::<Vec<_>>(), [("one", 1), ("two", 2), ("three", 1), ("two", 2)]);
    assert_eq!(on(&mut round(&mut d)), [false, false, false, true]);
    d.set_field(0, 1, "true").unwrap();
    assert_eq!(on(&mut round(&mut d)), [false, true, false, false]);
    // The whole group gets a new name if all of it is chosen.
    set(&mut d, &[(0, 1), (0, 3)], json!({ "name": "both" })).unwrap();
    assert_eq!(d.design().unwrap().iter().filter(|f| f.spec.name == "both").count(), 2);
}

#[test]
fn move_copy_delete() {
    let mut m = Mk::new();
    m.page("", helv(), dictionary! {});
    m.page("", helv(), dictionary! { "Rotate" => 90 });
    m.page("", helv(), dictionary! { "MediaBox" => ints(&[0, 0, 200, 200]) });
    let mut d = open(&m.done());
    d.add_fields(&new(all())).unwrap();
    fill(&mut d, "one line", "Hello there").unwrap();
    let a = at(&mut d, "one line");
    d.place_fields(&[(a.0, a.1, r(300., 500., 250., 40.))]).unwrap();
    let out = d.to_bytes().unwrap();
    assert!(close(by(&open(&out).design().unwrap(), "one line").rect, r(300., 500., 250., 40.), 0.05));
    let pic = poppler(&out, 0);
    let dark = |a: Rect| (a.x as usize..(a.x + a.w) as usize).filter(|&x| (0..a.h as usize).any(|y| pic.at(x as f32, a.y + y as f32).iter().all(|v| *v < 120))).count();
    assert!(dark(r(302., 502., 60., 36.)) > 25 && dark(r(302., 502., 120., 36.)) < 65, "not stretched");
    assert!(pic.count(r(48., 48., 154., 24.), PAPER) == 154 * 24);
    // The same field on other pages, and copies with a life of their own.
    let same = d.copy_fields(&[a], &[1, 2], true, 0., 0.).unwrap();
    assert_eq!(same.iter().map(|s| s.0).collect::<Vec<_>>(), [1, 2]);
    let a = at(&mut d, "one line");
    d.set_field(a.0, a.1, "Everywhere").unwrap();
    let mut e = round(&mut d);
    for (p, i) in [a].iter().chain(&same) {
        assert_eq!(e.fields(*p).unwrap().into_iter().find(|f| f.id == *i).unwrap().value, "Everywhere");
    }
    let out = d.to_bytes().unwrap();
    for p in ["1", "2", "3"] {
        assert!(String::from_utf8_lossy(&tool("pdftotext", &["-f", p, "-l", p], &out, &["-"])).contains("Everywhere"), "page {p}");
    }
    assert!(by(&open(&out).design().unwrap().into_iter().filter(|f| f.page == 2).collect::<Vec<_>>(), "one line").rect.x + 200. <= 200.5, "stays on the small page");
    let v = d.design().unwrap();
    let ids: Vec<At> = v.iter().filter(|f| f.page == 0 && ["tick", "size", "land"].contains(&&*f.spec.name)).map(|f| (0, f.id)).collect();
    let own = d.copy_fields(&ids, &[1], false, 10., 0.).unwrap();
    let v = d.design().unwrap();
    let names: Vec<&str> = own.iter().map(|o| &*v.iter().find(|f| (f.page, f.id) == *o).unwrap().spec.name).collect();
    assert_eq!(names, ["tick 2", "size 2", "size 2", "land 2"]);
    fill(&mut d, "tick 2", "true").unwrap();
    d.set_field(own[1].0, own[1].1, "true").unwrap();
    let f = d.fields(0).unwrap();
    assert!(!f.iter().find(|f| f.name == "tick").unwrap().checked && f.iter().filter(|f| f.name == "size").nth(1).unwrap().checked);
    // Deleting one place keeps the others; deleting all takes the field out of the form.
    d.delete_fields(&[same[0]]).unwrap();
    assert_eq!(by(&d.design().unwrap(), "one line").places, 2);
    let every: Vec<At> = d.design().unwrap().iter().map(|f| (f.page, f.id)).collect();
    d.delete_fields(&every).unwrap();
    let out = d.to_bytes().unwrap();
    assert!(open(&out).design().unwrap().is_empty() && leaks(&out, "one line").is_empty() && leaks(&out, "Everywhere").is_empty());
    assert_eq!(poppler(&out, 0).count(r(0., 0., 612., 792.), PAPER), 612 * 792);
    d.undo().unwrap();
    assert!(!d.design().unwrap().is_empty());
}

#[test]
fn tab_order() {
    let mut d = open(&one(&text_at(50, 50, "x"), dictionary! { "Tabs" => "C" }));
    d.add_annot(0, &NewAnnot::Note { x: 5., y: 5., text: "note".into(), color: RED }).unwrap();
    let f = |x: f32, y: f32, n: &str| json!({ "page": 0, "rect": r(x, y, 60., 18.), "name": n });
    d.add_fields(&new(json!([f(200., 100., "b"), f(50., 200., "c"), f(200., 204., "d"), f(50., 103., "a")]))).unwrap();
    let names = |d: &mut Doc| round(d).design().unwrap().iter().map(|f| f.spec.name.clone()).collect::<String>();
    assert_eq!(names(&mut d), "bcda");
    d.order_fields(0, "rows", &[]).unwrap();
    assert_eq!(names(&mut d), "abcd");
    d.order_fields(0, "columns", &[]).unwrap();
    assert_eq!(names(&mut d), "acbd");
    let id = at(&mut d, "d").1;
    d.order_fields(0, "given", &[id]).unwrap();
    assert_eq!(names(&mut d), "dacb");
    assert_eq!(d.annots(0).unwrap()[0].id, 0, "other comments keep their place");
    assert!(!load(&d.to_bytes().unwrap()).get_dictionary(load(&d.to_bytes().unwrap()).page_iter().next().unwrap()).unwrap().has(b"Tabs"));
}

#[test]
fn calculations() {
    let f = |y: f32, n: &str, more: Value| { let mut v = json!({ "page": 0, "rect": r(50., y, 100., 18.), "name": n, "size": 11 }); v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone()); v };
    let money = json!({ "kind": "number", "decimals": 2, "style": 0, "symbol": "$", "before": true });
    let mut d = open(&one("", dictionary! {}));
    d.add_fields(&new(json!([
        f(50., "total", json!({ "format": money, "calc": { "op": "sum", "of": ["row 1", "row 2"] }, "readonly": true })),
        f(80., "row 1", json!({ "format": money, "calc": { "op": "product", "of": ["count", "price"] } })),
        f(110., "row 2", json!({ "format": money })),
        f(140., "count", json!({})),
        f(170., "price", json!({ "format": { "kind": "number", "decimals": 2, "style": 2 } })),
        f(200., "left", json!({ "format": money, "calc": { "op": "difference", "of": ["total", "row 2", "count"] } })),
        f(230., "mean", json!({ "calc": { "op": "average", "of": ["count", "price"] } })),
        f(260., "day", json!({ "format": { "kind": "date", "pattern": "dd/mm/yyyy" } })),
    ]))).unwrap();
    assert_eq!(d.design().unwrap().len(), 8, "helpers stay hidden");
    fill(&mut d, "count", "3").unwrap();
    fill(&mut d, "price", "1.250,50").unwrap();
    fill(&mut d, "row 2", "$1,000").unwrap();
    fill(&mut d, "day", "3.4.26").unwrap();
    assert!(fill(&mut d, "row 2", "many").unwrap_err().to_string().contains("number"));
    assert!(fill(&mut d, "day", "31/2/2026").unwrap_err().to_string().contains("31/12/2026"));
    let out = d.to_bytes().unwrap();
    let mut e = open(&out);
    for (n, v) in [("price", "1250.5"), ("row 1", "3751.5"), ("total", "4751.5"), ("left", "3748.5"), ("mean", "626.75"), ("day", "03/04/2026")] {
        assert_eq!(value(&mut e, n), v, "{n}");
    }
    let t = poppler_text(&out);
    for w in ["$4,751.50", "$3,751.50", "$1,000.00", "1.250,50", "$3,748.50", "626.75", "03/04/2026"] {
        assert!(t.contains(w), "{w} in {t}");
    }
    let v = e.design().unwrap();
    assert_eq!(serde_json::to_value(&by(&v, "left").spec.calc).unwrap(), json!({ "op": "difference", "of": ["total", "row 2", "count"] }));
    assert_eq!(serde_json::to_value(&by(&v, "total").spec.format).unwrap(), money);
    // Only known calls are in the file, and each comes after what it needs.
    let f = load(&out);
    let calls: Vec<String> = f.objects.values().filter_map(|o| o.as_dict().ok()).flat_map(|o| o.get(b"AA").ok().and_then(|a| a.as_dict().ok()).into_iter().flat_map(|a| a.iter().map(|(_, v)| String::from_utf8_lossy(v.as_dict().unwrap().get(b"JS").unwrap().as_str().unwrap()).into_owned()))).collect();
    assert!(calls.len() >= 12 && calls.iter().all(|c| ["AFSimple_Calculate(", "AFNumber_Format(", "AFNumber_Keystroke(", "AFDate_FormatEx(", "AFDate_KeystrokeEx("].iter().any(|k| c.starts_with(k)) && c.ends_with(");") && c.matches(';').count() == 1), "{calls:#?}");
    // Names are followed; a field that is gone leaves the sum.
    let a = at(&mut d, "row 2");
    set(&mut d, &[a], json!({ "name": "extra \"x\"" })).unwrap();
    fill(&mut d, "extra \"x\"", "1").unwrap();
    assert_eq!([value(&mut d, "total"), value(&mut d, "left")], ["3752.5", "3748.5"]);
    let a = at(&mut d, "extra \"x\"");
    d.delete_fields(&[a]).unwrap();
    assert_eq!([value(&mut d, "total"), value(&mut d, "left")], ["3751.5", "3748.5"]);
    // No circles, and nothing that is not there.
    let a = at(&mut d, "count");
    for bad in [json!(["total"]), json!(["count"]), json!(["nothing"]), json!([])] {
        assert!(set(&mut d, &[a], json!({ "calc": { "op": "sum", "of": bad } })).is_err(), "{bad}");
    }
    let a = at(&mut d, "left");
    set(&mut d, &[a], json!({ "calc": null })).unwrap();
    let f = load(&d.to_bytes().unwrap());
    assert!(!f.objects.values().filter_map(|o| o.as_dict().ok()).any(|o| o.has(b"QuillfoldPartOf")), "helpers are gone");
    // A copy of the whole calculation uses the copied fields.
    let ids: Vec<At> = d.design().unwrap().iter().filter(|f| ["row 1", "count", "price"].contains(&&*f.spec.name)).map(|f| (0, f.id)).collect();
    d.copy_fields(&ids, &[0], false, 200., 0.).unwrap();
    fill(&mut d, "count 2", "2").unwrap();
    assert_eq!([value(&mut d, "row 1"), value(&mut d, "row 2")], ["3751.5", "2501"]);
}

#[test]
fn pictures_in_fields() {
    let png = { let mut b = std::io::Cursor::new(vec![]); image::RgbImage::from_pixel(40, 20, image::Rgb([0, 0, 200])).write_to(&mut b, image::ImageFormat::Png).unwrap(); b.into_inner() };
    for (rot, crop, b) in pages() {
        let what = format!("rotation {rot}, crop {crop}");
        let mut d = open(&b);
        let a = d.add_fields(&new(json!([{ "page": 0, "rect": r(50., 50., 100., 100.), "kind": "picture", "name": "photo", "tip": "Your photo" }]))).unwrap()[0];
        d.set_picture(a.0, a.1, Some(&png)).unwrap();
        let out = d.to_bytes().unwrap();
        let mut e = open(&out);
        assert_eq!(e.design().unwrap()[0].spec.kind, "picture");
        for (who, pic) in [("poppler", poppler(&out, 0)), ("engine", engine_pic(&mut e, 0))] {
            let blue = [0, 0, 200];
            assert!(like(pic.at(100., 100.), blue) && like(pic.at(54., 100.), blue) && like(pic.at(146., 80.), blue) && !like(pic.at(100., 60.), blue) && !like(pic.at(100., 140.), blue), "{who}, {what}: {:?}", pic.at(100., 100.));
        }
        d.place_fields(&[(a.0, a.1, r(50., 50., 60., 60.))]).unwrap();
        let p = poppler(&d.to_bytes().unwrap(), 0);
        assert!(like(p.at(80., 80.), [0, 0, 200]) && !like(p.at(80., 58.), [0, 0, 200]) && !like(p.at(130., 80.), [0, 0, 200]), "{what}");
        d.set_picture(a.0, a.1, None).unwrap();
        assert!(!like(poppler(&d.to_bytes().unwrap(), 0).at(80., 80.), [0, 0, 200]));
        assert!(d.set_picture(a.0, a.1, Some(b"no picture")).is_err());
    }
}

#[test]
fn a_page_again_with_new_fields() {
    let mut m = Mk::new();
    m.page(&text_at(50, 700, "First"), helv(), dictionary! {});
    m.page(&text_at(50, 700, "Last"), helv(), dictionary! {});
    let mut d = open(&m.done());
    d.add_fields(&new(all())).unwrap();
    let a = at(&mut d, "one line");
    d.add_fields(&new(json!([{ "page": 0, "rect": r(300., 50., 80., 18.), "name": "n" }, { "page": 0, "rect": r(300., 80., 80., 18.), "name": "twice", "calc": { "op": "sum", "of": ["n", "n"] } }]))).unwrap();
    // What is filled in stays on the first page.
    d.set_field(a.0, a.1, "only on the first").unwrap();
    d.repeat_page(0, 2).unwrap();
    let out = d.to_bytes().unwrap();
    let mut e = open(&out);
    assert_eq!(e.page_count(), 4);
    assert_eq!([value(&mut e, "one line"), value(&mut e, "one line 2"), value(&mut e, "one line 3")], ["only on the first", "Start", "Start"]);
    let v = e.design().unwrap();
    assert_eq!((0..4).map(|p| v.iter().filter(|f| f.page == p).count()).collect::<Vec<_>>(), [14, 14, 14, 0]);
    let on = |p: usize| v.iter().filter(|f| f.page == p).map(|f| f.spec.name.clone()).collect::<Vec<_>>();
    assert!(on(1).contains(&"one line 2".into()) && on(2).contains(&"one line 3".into()) && on(1).iter().filter(|n| *n == "size 2").count() == 2, "{:?}", on(1));
    fill(&mut e, "n 2", "21").unwrap();
    assert_eq!([value(&mut e, "twice"), value(&mut e, "twice 2"), value(&mut e, "twice 3")], ["0", "42", "0"]);
    e.set_field(a.0, a.1, "only here").unwrap();
    let out = e.to_bytes().unwrap();
    let text = |p: &str| String::from_utf8_lossy(&tool("pdftotext", &["-f", p, "-l", p], &out, &["-"])).into_owned();
    assert!(text("1").contains("only here") && text("2").contains("First") && !text("2").contains("only here") && text("4").contains("Last"));
    assert!(d.repeat_page(0, 0).is_err());
    d.undo().unwrap();
    assert_eq!(d.page_count(), 2);
}

/// Settings that do not go together are refused in plain words, and change nothing.
#[test]
fn settings_that_do_not_fit() {
    let mut d = open(&one("", dictionary! {}));
    d.add_fields(&new(json!([{ "page": 0, "rect": r(50., 50., 150., 20.), "kind": "text", "name": "a", "value": "Hello" }, { "page": 0, "rect": r(50., 80., 150., 20.), "kind": "text", "name": "b" }]))).unwrap();
    let (a, b) = (at(&mut d, "a"), at(&mut d, "b"));
    for (v, why) in [(json!({ "max_len": 3 }), "more than 3"), (json!({ "max_len": -5 }), "cannot be used"), (json!({ "max_len": 1.5 }), "cannot be used"), (json!({ "max_len": 32001 }), "out of range"), (json!({ "size": 301 }), "out of range"), (json!({ "size": -4 }), "out of range"), (json!({ "width": 13 }), "out of range"), (json!({ "comb": true }), "number of characters first")] {
        let e = format!("{:#}", set(&mut d, &[a], v.clone()).unwrap_err());
        assert!(e.contains(why) && !e.contains("usize"), "{v}: {e}");
    }
    set(&mut d, &[a], json!({ "max_len": 5 })).unwrap();
    // Everybody could read a password that is in the file.
    set(&mut d, &[a], json!({ "password": true })).unwrap();
    assert!(set(&mut d, &[a], json!({ "value": "again" })).is_err());
    let bytes = d.to_bytes().unwrap();
    assert!(!lopdf::Document::load_mem(&bytes).unwrap().objects.values().any(|o| o.as_dict().is_ok_and(|x| x.has(b"V") || x.has(b"DV"))));
    // Words do not stay in a field for numbers, and long numbers stay as they are.
    set(&mut d, &[b], json!({ "value": "abc" })).unwrap();
    set(&mut d, &[b], json!({ "format": { "kind": "number", "decimals": 2, "style": 0, "symbol": "", "before": true } })).unwrap();
    assert_eq!(value(&mut d, "b"), "");
    fill(&mut d, "b", "1,234,567.891").unwrap();
    assert_eq!(value(&mut d, "b"), "1234567.891");
}

/// The first field of a difference can be chosen before the ones to take away.
#[test]
fn a_difference_step_by_step() {
    let mut d = open(&one("", dictionary! {}));
    d.add_fields(&new(json!([{ "page": 0, "rect": r(50., 50., 150., 20.), "kind": "text", "name": "a", "value": "10" }, { "page": 0, "rect": r(50., 80., 150., 20.), "kind": "text", "name": "b", "value": "4" }, { "page": 0, "rect": r(50., 110., 150., 20.), "kind": "text", "name": "c" }]))).unwrap();
    let c = at(&mut d, "c");
    for (of, want) in [(json!(["a"]), "10"), (json!(["a", "b"]), "6"), (json!(["b"]), "4")] {
        let calc = json!({ "op": "difference", "of": of });
        set(&mut d, &[c], json!({ "calc": calc })).unwrap();
        assert_eq!(value(&mut d, "c"), want);
        assert_eq!(serde_json::to_value(&by(&d.design().unwrap(), "c").spec.calc).unwrap(), calc);
    }
}

/// A long list shows the choice, also when it is far down.
#[test]
fn a_list_scrolls_to_its_choice() {
    for words in [["One", "Two", "Three", "Four", "Five", "Six"], ["এক", "দুই", "তিন", "চার", "পাঁচ", "ছয়"]] {
        let mut d = open(&one("", dictionary! {}));
        d.add_fields(&new(json!([{ "page": 0, "rect": r(50., 50., 150., 45.), "kind": "list", "name": "l", "options": words, "value": words[5], "size": 11 }]))).unwrap();
        let bytes = d.to_bytes().unwrap();
        // The dark bar is in the last line that has room.
        let pic = poppler(&bytes, 0);
        let (c, top) = (pic.at(190., 85.), pic.at(190., 60.));
        assert!(c[2] as i32 > c[0] as i32 + 60, "{words:?} {c:?}");
        assert!(like(top, PAPER), "{words:?} {top:?}");
    }
}
#[test]
fn several_choices_in_a_list() {
    let mut d = open(&one("", dictionary! {}));
    d.add_fields(&new(all())).unwrap();
    let list = |d: &mut Doc| { let (p, i) = at(d, "list"); d.fields(p).unwrap().into_iter().find(|f| f.id == i).unwrap() };
    assert!(list(&mut d).several && list(&mut d).value == "Two");
    fill(&mut d, "list", "One\nThree").unwrap();
    assert!(fill(&mut d, "list", "One\nFour").is_err());
    let mut e = open(&d.to_bytes().unwrap());
    assert_eq!(list(&mut e).value, "One\nThree");
    assert_eq!(e.form_data().unwrap().into_iter().find(|f| f.name == "list").unwrap().values, ["One", "Three"]);
    fill(&mut e, "list", "Two").unwrap();
    assert_eq!(value(&mut e, "list"), "Two");
    fill(&mut e, "list", "").unwrap();
    assert_eq!(value(&mut e, "list"), "");
}
#[test]
fn protected_files() {
    let path = |n: &str| root().join("tests-pdf").join(n);
    let mut d = eng().open(&path("restricted.pdf"), None).unwrap();
    assert_eq!(d.add_fields(&new(all())).unwrap_err().to_string(), RESTRICTED);
    assert_eq!(d.repeat_page(0, 1).unwrap_err().to_string(), RESTRICTED);
    for n in ["locked-rc4.pdf", "locked-aes128.pdf", "locked-aes256.pdf"] {
        let mut d = eng().open(&path(n), Some("author")).unwrap();
        d.add_fields(&new(all())).unwrap();
        fill(&mut d, "one line", "Zoë").unwrap();
        let out = d.to_bytes().unwrap();
        assert!(eng().open_bytes(out.clone(), None).is_err(), "{n}");
        let mut e = eng().open_bytes(out.clone(), Some("reader")).unwrap();
        assert_eq!(value(&mut e, "one line"), "Zoë", "{n}");
        // Another program reads the same words with the password.
        let t = String::from_utf8_lossy(&tool("pdftotext", &["-upw", "reader"], &out, &["-"])).into_owned();
        assert!(t.contains("Zoë") && t.contains("Clear all"), "{n}: {t}");
    }
}
#[test]
#[cfg(target_os = "macos")]
fn apple_shows_them_too() {
    let mut d = open(&one("", dictionary! {}));
    d.add_fields(&new(all())).unwrap();
    fill(&mut d, "land", "United States").unwrap();
    let dir = root().join("tmp/apple");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("fields.pdf"), d.to_bytes().unwrap()).unwrap();
    let code = r#"
import PDFKit
let d = PDFDocument(url: URL(fileURLWithPath: CommandLine.arguments[1]))!, p = d.page(at: 0)!
let rep = NSBitmapImageRep(data: p.thumbnail(of: NSSize(width: 612, height: 792), for: .cropBox).tiffRepresentation!)!
let s = Double(rep.pixelsWide) / 612
// How many dark, red and green points a box has.
for (x, y, w, h) in [(50, 50, 150, 20), (80, 200, 16, 16), (110, 200, 16, 16), (50, 230, 150, 20), (50, 260, 150, 60), (50, 330, 100, 24), (50, 370, 200, 40)] {
    var dark = 0, red = 0, green = 0
    for i in Int(Double(x) * s)...Int(Double(x + w) * s) {
        for j in Int(Double(y) * s)...Int(Double(y + h) * s) {
            let c = rep.colorAt(x: i, y: j)!, (r, g, b) = (c.redComponent, c.greenComponent, c.blueComponent)
            if r < 0.4 && g < 0.4 && b < 0.4 { dark += 1 }
            if r > 0.8 && g < 0.5 && b < 0.5 { red += 1 }
            if g > r + 0.2 && g > b + 0.2 { green += 1 }
        }
    }
    print("INK", dark, red, green)
}
for a in p.annotations {
    let state = a.widgetFieldType == .button && a.widgetControlType != .pushButtonControl ? String(a.buttonWidgetState.rawValue) : "-"
    print("FIELD", a.fieldName ?? "?", a.widgetFieldType.rawValue, a.widgetStringValue ?? "", state, a.isPasswordField, a.hasComb, a.maximumLength, a.choices?.count ?? 0, separator: "|")
}
"#;
    std::fs::write(dir.join("fields.swift"), code).unwrap();
    let o = std::process::Command::new("/usr/bin/swift").arg(dir.join("fields.swift")).arg(dir.join("fields.pdf")).output().unwrap();
    let t = String::from_utf8_lossy(&o.stdout).into_owned();
    println!("{t}{}", String::from_utf8_lossy(&o.stderr));
    let ink: Vec<Vec<i32>> = t.lines().filter_map(|l| l.strip_prefix("INK ")).map(|l| l.split(' ').map(|n| n.parse().unwrap()).collect()).collect();
    assert_eq!(ink.len(), 7);
    assert!(ink.iter().all(|c| c[1] > 20), "frames");
    assert!([0, 3, 4, 5].iter().all(|&i| ink[i][0] > 20), "words");
    assert!(ink[1][2] == 0 && ink[2][2] > 5, "the chosen button");
    for want in ["FIELD|one line|/Tx|Start|-|false|false|0|0", "FIELD|comb|/Tx||-|false|true|8|0", "FIELD|secret|/Tx||-|true|", "FIELD|land|/Ch|", "FIELD|sign|/Sig|"] {
        assert!(t.contains(want), "{want}");
    }
}

//! Rules, formulas and buttons of forms, also as other programs write them, and what is said about scripts that do not run.
mod kit;
use kit::*;
use serde_json::{json, Value};
use std::io::{Read, Write};

fn new(v: Value) -> Vec<NewField> {
    serde_json::from_value(v).unwrap()
}
fn at(d: &mut Doc, name: &str) -> At {
    d.design().unwrap().iter().find(|f| f.spec.name == name).map(|f| (f.page, f.id)).unwrap_or_else(|| panic!("no field {name}"))
}
fn spec(d: &mut Doc, name: &str) -> Spec {
    d.design().unwrap().into_iter().find(|f| f.spec.name == name).unwrap_or_else(|| panic!("no field {name}")).spec
}
fn set(d: &mut Doc, name: &str, v: Value) -> anyhow::Result<()> {
    let a = at(d, name);
    d.change_fields(&[a], v.as_object().unwrap())
}
fn fill(d: &mut Doc, name: &str, value: &str) -> anyhow::Result<()> {
    let (p, i) = at(d, name);
    d.set_field(p, i, value)
}
fn value(d: &mut Doc, name: &str) -> String {
    let (p, i) = at(d, name);
    d.fields(p).unwrap().into_iter().find(|f| f.id == i).unwrap().value
}
fn text(y: f32, name: &str, more: Value) -> Value {
    let mut v = json!({ "page": 0, "rect": r(50., y, 200., 20.), "kind": "text", "name": name, "size": 11 });
    v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    v
}
fn with(fields: Value) -> Doc {
    let mut d = open(&one("", dictionary! {}));
    d.add_fields(&new(fields)).unwrap();
    d
}
/// A form as another program writes it: text fields with scripts of their own, one below the other.
fn foreign(fields: &[(&str, &[(&str, &str)])]) -> Vec<u8> {
    let mut m = Mk::new();
    let page = m.page("", dictionary! {}, dictionary! {});
    let ids: Vec<Object> = fields.iter().enumerate().map(|(i, (name, scripts))| {
        let y = 740 - 30 * i as i64;
        let mut x = dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "T" => Object::string_literal(*name), "F" => 4, "P" => page, "Rect" => ints(&[50, y, 250, y + 20]), "DA" => Object::string_literal("/Helv 11 Tf 0 g") };
        let aa: Dictionary = scripts.iter().map(|(k, js)| (*k, Object::from(dictionary! { "S" => "JavaScript", "JS" => Object::string_literal(*js) }))).collect();
        if !aa.is_empty() {
            x.set("AA", aa);
        }
        m.d.add_object(x).into()
    }).collect();
    m.d.get_dictionary_mut(page).unwrap().set("Annots", ids.clone());
    let sums: Vec<Object> = ids.iter().zip(fields).filter(|(_, f)| f.1.iter().any(|s| s.0 == "C")).map(|(i, _)| i.clone()).collect();
    let font = m.d.add_object(helv());
    let form = dictionary! { "Fields" => ids, "CO" => sums, "DA" => Object::string_literal("/Helv 11 Tf 0 g"), "DR" => dictionary! { "Font" => dictionary! { "Helv" => font } } };
    m.done_with(dictionary! { "AcroForm" => form }, dictionary! {})
}

#[test]
fn every_format() {
    // The setting, what is typed, what is stored, what is shown, and what does not fit.
    let cases = [
        (json!({ "kind": "percent", "decimals": 1, "style": 0 }), "12.5%", "0.125", "12.5%", "many"),
        (json!({ "kind": "percent", "decimals": 0, "style": 0 }), "0.5", "0.5", "50%", "x"),
        (json!({ "kind": "time", "pattern": "HH:MM" }), "5:07 pm", "17:07", "17:07", "25:00"),
        (json!({ "kind": "time", "pattern": "h:MM:ss tt" }), "17:07:09", "5:07:09 pm", "5:07:09 pm", "noon"),
        (json!({ "kind": "time", "pattern": "H.MM" }), "07:05", "7.05", "7.05", "12"),
        (json!({ "kind": "date", "pattern": "dd/mm/yyyy HH:MM" }), "9/3/2026 5:07 pm", "09/03/2026 17:07", "09/03/2026 17:07", "17:07"),
        (json!({ "kind": "special", "what": "zip" }), "12345", "12345", "12345", "1234"),
        (json!({ "kind": "special", "what": "zip4" }), "123456789", "123456789", "12345-6789", "12345"),
        (json!({ "kind": "special", "what": "phone" }), "555 123 4567", "5551234567", "(555) 123-4567", "555"),
        (json!({ "kind": "special", "what": "ssn" }), "000-00-0000", "000000000", "000-00-0000", "0000"),
        (json!({ "kind": "mask", "pattern": "AA-999" }), "ab123", "ab-123", "ab-123", "abc12"),
        (json!({ "kind": "number", "decimals": 2, "style": 0, "symbol": "$", "before": true, "below": 2 }), "-1234.5", "-1234.5", "($1,234.50)", "x"),
    ];
    for (format, typed, stored, shown, bad) in cases {
        let mut d = with(json!([text(50., "a", json!({ "format": format }))]));
        fill(&mut d, "a", typed).unwrap_or_else(|e| panic!("{format}: {e}"));
        assert!(fill(&mut d, "a", bad).is_err(), "{format} takes {bad}");
        let mut e = round(&mut d);
        assert_eq!(value(&mut e, "a"), stored, "{format}");
        assert_eq!(poppler_text(&d.to_bytes().unwrap()).trim(), shown, "{format}");
        assert_eq!(serde_json::to_value(spec(&mut e, "a").format).unwrap()["kind"], format["kind"]);
        // Empty is always possible.
        fill(&mut e, "a", "").unwrap();
        assert_eq!(value(&mut e, "a"), "");
        d.undo().unwrap();
        assert_eq!(value(&mut d, "a"), "");
    }
    let mut d = with(json!([text(50., "a", json!({}))]));
    for bad in [json!({ "kind": "time", "pattern": "HH" }), json!({ "kind": "time", "pattern": "h:MM" }), json!({ "kind": "mask", "pattern": "--" }), json!({ "kind": "special", "what": "iban" }), json!({ "kind": "percent", "decimals": 11, "style": 0 })] {
        assert!(set(&mut d, "a", json!({ "format": bad })).is_err(), "{bad}");
    }
}

#[test]
fn below_zero_in_red() {
    for (below, shown) in [(1, "5.00"), (3, "(5.00)")] {
        let mut d = with(json!([text(50., "a", json!({ "format": { "kind": "number", "decimals": 2, "style": 0, "symbol": "", "before": true, "below": below } }))]));
        for (v, red) in [("-5", true), ("5", false)] {
            fill(&mut d, "a", v).unwrap();
            let b = d.to_bytes().unwrap();
            assert_eq!(poppler_text(&b).trim(), if red { shown } else { "5.00" });
            let pic = poppler(&b, 0);
            let n = pic.count(r(50., 50., 60., 20.), [204, 0, 0]);
            assert_eq!(n > 5, red, "{v}: {n} red points");
        }
    }
}

#[test]
fn ranges() {
    let mut d = with(json!([text(50., "a", json!({ "allowed": { "least": 1, "most": 10.5 } })), text(80., "part", json!({ "format": { "kind": "percent", "decimals": 0, "style": 0 }, "allowed": { "least": null, "most": 0.5 } }))]));
    for (v, ok) in [("1", true), ("10.5", true), ("0.99", false), ("11", false), ("abc", false), ("", true)] {
        assert_eq!(fill(&mut d, "a", v).is_ok(), ok, "{v}");
    }
    let why = fill(&mut d, "a", "11").unwrap_err().to_string();
    assert!(why.contains("from 1 to 10.5"), "{why}");
    let why = fill(&mut d, "part", "60%").unwrap_err().to_string();
    assert!(why.contains("50%"), "{why}");
    let mut e = round(&mut d);
    assert_eq!(spec(&mut e, "a").allowed, Some(Allowed { least: Some(1.0), most: Some(10.5) }));
    assert!(set(&mut e, "a", json!({ "allowed": { "least": 5, "most": 1 } })).is_err());
    set(&mut e, "a", json!({ "allowed": null })).unwrap();
    fill(&mut e, "a", "99").unwrap();
}

#[test]
fn formulas() {
    let mut d = with(json!([
        text(50., "price", json!({ "value": "10" })), text(80., "Number of people", json!({ "value": "3" })),
        text(110., "total", json!({ "calc": { "op": "formula", "of": [], "formula": "price * [Number of people] * 1.2" }, "format": { "kind": "number", "decimals": 2, "style": 0, "symbol": "", "before": true } })),
        text(140., "half", json!({ "calc": { "op": "formula", "of": [], "formula": "round(total / 2)" } })),
    ]));
    assert_eq!((value(&mut d, "total"), value(&mut d, "half")), ("36".into(), "18".into()));
    fill(&mut d, "price", "20").unwrap();
    assert_eq!((value(&mut d, "total"), value(&mut d, "half")), ("72".into(), "36".into()));
    // A field with a new name is still the same one.
    set(&mut d, "Number of people", json!({ "name": "guests" })).unwrap();
    let mut e = round(&mut d);
    assert_eq!(spec(&mut e, "total").calc.unwrap().formula, "price * guests * 1.2");
    fill(&mut e, "guests", "1").unwrap();
    assert_eq!(value(&mut e, "total"), "24");
    assert!(poppler_text(&e.to_bytes().unwrap()).contains("24.00"));
    // Wrong ones, and a circle.
    for bad in ["price *", "nothing + 1", "total + 1", "half", "price; 1", ""] {
        assert!(set(&mut e, "total", json!({ "calc": { "op": "formula", "of": [], "formula": bad } })).is_err(), "{bad}");
    }
    // Without its field a formula has no meaning.
    let a = at(&mut e, "guests");
    e.delete_fields(&[a]).unwrap();
    assert!(spec(&mut e, "total").calc.is_none());
}

#[test]
fn scripts_of_other_programs() {
    let b = foreign(&[
        ("a", &[("K", "AFNumber_Keystroke(2, 0, 0, 0, \"\", true);"), ("F", "AFNumber_Format(2, 0, 0, 0, \"\", true);"), ("V", "AFRange_Validate(true, 0, true, 100);")]),
        ("b", &[]),
        ("total", &[("C", "event.value = this.getField(\"a\").value * this.getField(\"b\").value;")]),
        ("when", &[("K", "AFTime_Keystroke(1);"), ("F", "AFTime_Format(1);")]),
        ("code", &[("K", "AFSpecial_KeystrokeEx(\"99-A\");")]),
        ("odd", &[("V", "if (event.value < 5) event.rc = false;")]),
        ("odder", &[("C", "event.value = 1; app.alert('hello');"), ("Fo", "app.beep();")]),
    ]);
    let mut d = open(&b);
    fill(&mut d, "a", "12").unwrap();
    fill(&mut d, "b", "3").unwrap();
    fill(&mut d, "when", "17:05").unwrap();
    fill(&mut d, "code", "42x").unwrap();
    assert_eq!((value(&mut d, "total"), value(&mut d, "when"), value(&mut d, "code")), ("36".into(), "5:05 pm".into(), "42-x".into()));
    assert!(fill(&mut d, "a", "101").is_err() && fill(&mut d, "code", "x").is_err());
    // What is not known does nothing, stays as it is, and is told.
    fill(&mut d, "odd", "1").unwrap();
    let told: Vec<(String, String)> = d.unrun().unwrap().into_iter().map(|s| (s.field, s.job)).collect();
    let names: Vec<&str> = told.iter().map(|t| t.0.as_str()).collect();
    assert_eq!(names, ["odd", "odder", "odder"], "{told:?}");
    assert_eq!(value(&mut d, "odder"), "");
    let out = load(&d.to_bytes().unwrap());
    let kept = |t: &str| out.objects.values().any(|o| o.as_dict().is_ok_and(|x| x.iter().any(|(_, v)| format!("{v:?}").contains(t))));
    assert!(kept("app.alert") && kept("event.rc") && kept("app.beep"));
}

#[test]
fn actions_there_and_back() {
    let list = [
        json!({ "kind": "reset" }), json!({ "kind": "reset", "of": ["a", "g"] }), json!({ "kind": "reset", "of": ["b"], "except": true }),
        json!({ "kind": "go", "to": "first" }), json!({ "kind": "go", "to": "previous" }), json!({ "kind": "go", "to": "next" }), json!({ "kind": "go", "to": "last" }), json!({ "kind": "go", "to": "2" }),
        json!({ "kind": "print" }), json!({ "kind": "show", "of": ["a"], "hide": true }), json!({ "kind": "show", "of": ["a", "b"], "hide": false }), json!({ "kind": "web", "url": "https://example.com/x" }),
        json!({ "kind": "submit", "url": "https://example.com/f", "format": "fdf" }), json!({ "kind": "submit", "url": "http://example.com/f", "format": "xfdf", "of": ["a"] }),
        json!({ "kind": "submit", "url": "https://example.com/f", "format": "html", "of": ["b"], "except": true }), json!({ "kind": "submit", "url": "https://example.com/f", "format": "pdf" }),
        json!({ "kind": "several", "list": [{ "kind": "show", "of": ["a"], "hide": true }, { "kind": "go", "to": "2" }, { "kind": "print" }] }),
    ];
    for kind in ["button", "check", "radio"] {
        let mut m = Mk::new();
        for _ in 0..2 {
            m.page("", dictionary! {}, dictionary! {});
        }
        let mut d = open(&m.done());
        d.add_fields(&new(json!([text(50., "a", json!({})), text(80., "b", json!({})), text(110., "g.x", json!({})), { "page": 0, "rect": r(50., 200., 60., 20.), "kind": kind, "name": "go", "caption": "Go" }]))).unwrap();
        for a in &list {
            set(&mut d, "go", json!({ "action": a })).unwrap_or_else(|e| panic!("{a}: {e}"));
            let mut e = round(&mut d);
            assert_eq!(&serde_json::to_value(spec(&mut e, "go").action).unwrap(), a, "{kind}");
        }
        set(&mut d, "go", json!({ "action": { "kind": "none" } })).unwrap();
        assert_eq!(spec(&mut d, "go").action, Action::None);
        for bad in [json!({ "kind": "go", "to": "3" }), json!({ "kind": "go", "to": "0" }), json!({ "kind": "show", "of": [], "hide": true }), json!({ "kind": "show", "of": ["nobody"], "hide": true }), json!({ "kind": "submit", "url": "ftp://example.com", "format": "fdf" }), json!({ "kind": "submit", "url": "https://example.com", "format": "doc" })] {
            assert!(set(&mut d, "go", json!({ "action": bad })).is_err(), "{bad}");
        }
    }
}

#[test]
fn actions_follow_their_fields() {
    let mut d = with(json!([
        text(50., "a", json!({ "value": "A" })), text(80., "b", json!({ "value": "B" })),
        { "page": 0, "rect": r(50., 200., 60., 20.), "kind": "button", "name": "wipe", "caption": "x", "action": { "kind": "reset", "of": ["a"] } },
        { "page": 0, "rect": r(150., 200., 60., 20.), "kind": "button", "name": "both", "caption": "x", "action": { "kind": "several", "list": [{ "kind": "show", "of": ["a"], "hide": true }, { "kind": "print" }] } },
    ]));
    set(&mut d, "a", json!({ "name": "first" })).unwrap();
    let of = |a: Action| match a { Action::Reset { of, .. } => of, a => panic!("{a:?}") };
    assert_eq!(of(spec(&mut d, "wipe").action), ["first"]);
    // Copies go with the copies of their fields.
    let (f, w) = (at(&mut d, "first"), at(&mut d, "wipe"));
    let made = d.copy_fields(&[f, w], &[0], false, 0.0, 300.0).unwrap();
    let v = d.design().unwrap();
    let copied: Vec<_> = made.iter().map(|m| v.iter().find(|f| (f.page, f.id) == *m).unwrap().spec.clone()).collect();
    assert_eq!(of(copied[1].action.clone()), [copied[0].name.clone()]);
    d.undo().unwrap();
    // A button that reset only a field that is gone must not reset all others now.
    let a = at(&mut d, "first");
    d.delete_fields(&[a]).unwrap();
    let mut e = round(&mut d);
    assert_eq!(spec(&mut e, "wipe").action, Action::None);
    assert_eq!(spec(&mut e, "both").action, Action::Print);
}

#[test]
fn reset_and_hide_only_some() {
    let mut d = with(json!([text(50., "a", json!({ "value": "A" })), text(80., "b", json!({ "value": "B" })), text(110., "g.x", json!({ "value": "X" }))]));
    let fill_all = |d: &mut Doc| for n in ["a", "b", "g.x"] { fill(d, n, "new").unwrap() };
    fill_all(&mut d);
    d.reset_fields(&["a".into(), "g".into()], false).unwrap();
    assert_eq!([value(&mut d, "a"), value(&mut d, "b"), value(&mut d, "g.x")], ["A", "new", "X"]);
    fill_all(&mut d);
    d.reset_fields(&["a".into()], true).unwrap();
    assert_eq!([value(&mut d, "a"), value(&mut d, "b"), value(&mut d, "g.x")], ["new", "B", "X"]);
    d.show_fields(&["a".into(), "g".into()], true).unwrap();
    let mut e = round(&mut d);
    assert_eq!(e.fields(0).unwrap().iter().map(|f| f.name.clone()).collect::<Vec<_>>(), ["b"]);
    let t = poppler_text(&e.to_bytes().unwrap());
    assert!(t.contains('B') && !t.contains("new") && !t.contains('X'), "{t}");
    e.show_fields(&["a".into()], false).unwrap();
    assert!(poppler_text(&e.to_bytes().unwrap()).contains("new"));
}

#[test]
fn where_a_field_is_seen() {
    let mut d = with(json!([text(50., "a", json!({ "value": "Alpha", "border": [255, 0, 0] }))]));
    for (seen, here, paper) in [("visible", true, true), ("screen", true, false), ("print", false, true), ("hidden", false, false)] {
        set(&mut d, "a", json!({ "seen": seen })).unwrap();
        let mut e = round(&mut d);
        assert_eq!(spec(&mut e, "a").seen, seen);
        assert_eq!(e.fields(0).unwrap().len(), here as usize, "{seen}: can be filled in");
        // The red frame, under the colour that shows where fields are.
        let red = engine_pic(&mut e, 0).count(r(48., 48., 204., 24.), [242, 81, 90]);
        assert_eq!(red > 20, here, "{seen}: {red} points on the screen");
        let b = d.to_bytes().unwrap();
        // pdftops draws what a printer gets, pdftotext what is on the screen.
        let ps = tool("pdftocairo", &["-pdf"], &b, &["-"]);
        assert_eq!(poppler_text(&ps).contains("Alpha"), paper, "{seen}: on paper");
    }
}

#[test]
fn locked_fields() {
    let mut d = with(json!([text(50., "a", json!({}))]));
    set(&mut d, "a", json!({ "locked": true })).unwrap();
    let mut d = round(&mut d);
    let a = at(&mut d, "a");
    let why = d.delete_fields(&[a]).unwrap_err().to_string();
    assert!(why.contains("locked"), "{why}");
    assert!(d.place_fields(&[(a.0, a.1, r(10., 10., 50., 20.))]).is_err() && set(&mut d, "a", json!({ "tip": "x" })).is_err());
    fill(&mut d, "a", "still possible").unwrap();
    set(&mut d, "a", json!({ "locked": false })).unwrap();
    set(&mut d, "a", json!({ "tip": "x" })).unwrap();
    let a = at(&mut d, "a");
    d.delete_fields(&[a]).unwrap();
}

#[test]
fn turned_fields() {
    let red = json!([255, 0, 0]);
    for rot in [0, 90, 180, 270] {
        let mut d = open(&one("", dictionary! { "Rotate" => rot }));
        // The word stands at the start of its line, so its place shows how the field is turned.
        d.add_fields(&new(json!([{ "page": 0, "rect": r(100., 100., 100., 100.), "kind": "text", "name": "a", "value": "MMM", "size": 14, "color": red, "border": null, "multiline": true }]))).unwrap();
        for (turn, part) in [(0, r(100., 100., 50., 25.)), (90, r(100., 150., 25., 50.)), (180, r(150., 175., 50., 25.)), (270, r(175., 100., 25., 50.))] {
            set(&mut d, "a", json!({ "turn": turn })).unwrap();
            let mut e = round(&mut d);
            assert_eq!(spec(&mut e, "a").turn, turn);
            let pic = poppler(&d.to_bytes().unwrap(), 0);
            let (all, here) = (pic.count(r(100., 100., 100., 100.), [255, 0, 0]), pic.count(part, [255, 0, 0]));
            assert!(all > 20 && here * 10 >= all * 9, "page {rot}, field {turn}: {here} of {all}");
        }
        // A copy on the same page is turned the same way.
        let a = at(&mut d, "a");
        let m = d.copy_fields(&[a], &[0], false, 0.0, 150.0).unwrap()[0];
        assert_eq!(d.design().unwrap().iter().find(|f| (f.page, f.id) == m).unwrap().spec.turn, 270);
    }
    let mut d = with(json!([text(50., "a", json!({}))]));
    assert!(set(&mut d, "a", json!({ "turn": 45 })).is_err());
}

#[test]
fn frames() {
    for (line, top, bottom) in [("solid", [200; 3], [200; 3]), ("raised", [255; 3], [120; 3]), ("sunken", [128; 3], [191; 3])] {
        let mut d = with(json!([text(50., "a", json!({ "border": [255, 0, 0], "width": 4, "fill": [200, 200, 200], "line": line, "value": "W" }))]));
        let mut e = round(&mut d);
        assert_eq!(spec(&mut e, "a").line, line);
        let pic = poppler(&d.to_bytes().unwrap(), 0);
        // Inside of the line, on the upper and on the lower edge.
        assert!(like(pic.at(150., 56.), top) && like(pic.at(150., 64.), bottom) && like(pic.at(150., 51.5), [255, 0, 0]), "{line}: {:?} {:?}", pic.at(150., 56.), pic.at(150., 64.));
    }
    let mut d = with(json!([text(50., "a", json!({ "border": [255, 0, 0], "width": 2, "line": "underline" }))]));
    let pic = poppler(&d.to_bytes().unwrap(), 0);
    assert!(pic.count(r(50., 66., 200., 4.), [255, 0, 0]) > 100 && pic.count(r(50., 50., 200., 15.), [255, 0, 0]) == 0);
}

/// A server for one request, which gives back all that it was sent.
fn server(answer: &'static str) -> (String, std::thread::JoinHandle<(String, Vec<u8>)>) {
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/form", l.local_addr().unwrap());
    let t = std::thread::spawn(move || {
        let (mut s, _) = l.accept().unwrap();
        let mut all = vec![];
        let mut b = [0; 4096];
        loop {
            let n = s.read(&mut b).unwrap();
            all.extend_from_slice(&b[..n]);
            if let Some(i) = all.windows(4).position(|w| w == b"\r\n\r\n") {
                let head = String::from_utf8_lossy(&all[..i]).into_owned();
                let long: usize = head.lines().find_map(|l| l.to_lowercase().strip_prefix("content-length:").map(|v| v.trim().parse().unwrap())).unwrap_or(0);
                if all.len() >= i + 4 + long {
                    s.write_all(answer.as_bytes()).unwrap();
                    return (head, all[i + 4..].to_vec());
                }
            }
        }
    });
    (url, t)
}

#[test]
fn sending() {
    let mut d = with(json!([text(50., "a", json!({})), text(80., "b & c", json!({})), text(110., "pin", json!({ "password": true }))]));
    fill(&mut d, "a", "Zoë 1+1").unwrap();
    fill(&mut d, "b & c", "x").unwrap();
    fill(&mut d, "pin", "hidden word").unwrap();
    const OK: &str = "HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
    for (format, mime) in [("fdf", "application/vnd.fdf"), ("xfdf", "application/vnd.adobe.xfdf"), ("html", "application/x-www-form-urlencoded")] {
        let l = d.letter(format, &[], false).unwrap();
        assert_eq!(l.names, ["a", "b & c"]);
        let (url, t) = server(OK);
        assert!(send(&url, &l).unwrap().contains("was sent"));
        let (head, body) = t.join().unwrap();
        assert!(head.starts_with("POST /form ") && head.to_lowercase().contains(mime), "{head}");
        assert!(!String::from_utf8_lossy(&body).contains("hidden word"));
        if format == "html" {
            assert_eq!(String::from_utf8(body).unwrap(), "a=Zo%C3%AB+1%2B1&b+%26+c=x");
        } else {
            let row = read_form_data(&body).unwrap().remove(0);
            assert!(row.contains(&("a".into(), vec!["Zoë 1+1".into()])), "{row:?}");
        }
    }
    let l = d.letter("html", &["a".into()], true).unwrap();
    assert_eq!(String::from_utf8(l.data).unwrap(), "b+%26+c=x");
    let l = d.letter("pdf", &[], false).unwrap();
    assert!(l.data.starts_with(b"%PDF"));
    // It is not handed on to another address, and a refusal is told.
    let l = d.letter("fdf", &[], false).unwrap();
    let (url, t) = server("HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:1/other\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    assert!(send(&url, &l).unwrap().contains("not opened"));
    t.join().unwrap();
    let (url, t) = server("HTTP/1.1 500 Oops\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
    assert!(send(&url, &l).unwrap_err().to_string().contains("500"));
    t.join().unwrap();
    for bad in ["ftp://example.com", "file:///etc/passwd", "mailto:a@example.com", "http://"] {
        assert!(send(bad, &l).is_err(), "{bad}");
    }
}

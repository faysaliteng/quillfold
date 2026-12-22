//! Form data in and out.
mod kit;
use kit::*;
use serde_json::{json, Value};

fn form() -> Doc {
    let mut d = open(&one("", dictionary! {}));
    let f = |y: f32, kind: &str, name: &str, more: Value| {
        let mut v = json!({ "page": 0, "rect": r(50., y, 150., 20.), "kind": kind, "name": name, "size": 11 });
        v.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        v
    };
    let fields: Vec<NewField> = serde_json::from_value(json!([
        f(50., "text", "person.first", json!({ "required": true, "tip": "First name" })),
        f(80., "text", "person.last", json!({ "required": true, "value": "Doe" })),
        f(110., "text", "notes", json!({ "multiline": true })),
        f(140., "check", "agree", json!({ "export": "Ja", "required": true })),
        f(170., "radio", "size", json!({ "export": "S" })),
        f(200., "radio", "size", json!({ "export": "L & X" })),
        f(230., "combo", "land", json!({ "options": ["bd | Bangladesh", "Other"] })),
        f(260., "list", "many", json!({ "options": ["One", "Two", "Three"], "several": true })),
        f(290., "text", "cost", json!({ "format": { "kind": "number", "decimals": 2, "style": 2, "symbol": " €", "before": false } })),
        f(320., "text", "double", json!({ "calc": { "op": "sum", "of": ["cost", "cost"] } })),
        f(350., "text", "pin", json!({ "password": true })),
        f(380., "button", "go", json!({ "caption": "x" })),
        f(410., "text", "short", json!({ "max_len": 3 })),
    ])).unwrap();
    d.add_fields(&fields).unwrap();
    d
}
fn filled() -> Row {
    [("person.first", vec!["Zoë <\"&;, 你好"]), ("person.last", vec!["Roe"]), ("notes", vec!["one\n\"two\", three;"]), ("agree", vec!["Ja"]), ("size", vec!["L & X"]), ("land", vec!["bd"]), ("many", vec!["One", "Three"]), ("cost", vec!["1234.5"]), ("double", vec!["2469"]), ("short", vec![])]
        .into_iter().map(|(n, v)| (n.into(), v.into_iter().map(String::from).collect())).collect()
}

#[test]
fn every_format_there_and_back() {
    let mut a = form();
    let report = a.import_form(&filled()).unwrap();
    assert!(report.unknown.is_empty() && report.refused.is_empty() && report.set == 10, "{report:?}");
    assert_eq!(a.form_row().unwrap(), filled());
    for kind in [DataKind::Fdf, DataKind::Xfdf, DataKind::Csv, DataKind::Json] {
        let data = a.export_form(kind).unwrap();
        let rows = read_form_data(&data).unwrap();
        assert_eq!(rows.len(), 1, "{kind:?}");
        let mut b = form();
        let report = b.import_form(&rows[0]).unwrap();
        assert!(report.unknown.is_empty() && report.refused.is_empty(), "{kind:?}: {report:?}\n{}", String::from_utf8_lossy(&data));
        let mut b = round(&mut b);
        assert_eq!(b.form_row().unwrap(), filled(), "{kind:?}\n{}", String::from_utf8_lossy(&data));
        // The usual reader agrees, and the values can be seen.
        let v = b.fields(0).unwrap();
        assert!(v.iter().any(|f| f.kind == "checkbox" && f.checked) && v.iter().filter(|f| f.kind == "radio").map(|f| f.checked).eq([false, true]), "{kind:?}");
        let t = poppler_text(&b.to_bytes().unwrap());
        for w in ["Roe", "\"two\", three;", "Bangladesh", "1.234,50 €", "2469", "你好"] {
            assert!(t.contains(w), "{kind:?}: {w} in {t}");
        }
    }
    assert!(!String::from_utf8_lossy(&a.export_form(DataKind::Json).unwrap()).contains("pin"));
}

#[test]
fn what_does_not_fit_is_reported() {
    let mut d = form();
    let row = |v: Value| read_form_data(v.to_string().as_bytes()).unwrap().remove(0);
    let r = d.import_form(&row(json!({ "short": "abcd", "land": "Atlantis", "cost": "dear", "size": "XXL", "nobody": 1, "person": { "last": "Poe" }, "agree": true, "many": ["One", "Nine"] }))).unwrap();
    assert_eq!((r.set, r.unknown), (2, vec!["nobody".to_owned()]));
    let mut names: Vec<_> = r.refused.iter().map(|r| &*r.0).collect();
    names.sort();
    assert_eq!(names, ["cost", "land", "many", "short", "size"]);
    assert!(d.import_form(&row(json!({ "nobody": 1 }))).is_err());
    d.undo().unwrap();
    assert_eq!(d.form_row().unwrap()[1].1, ["Doe"]);
    for bad in ["", "{", "[]", "{}", "<xfdf/>", "<a", "just one line", "a,b\n\"x", "%FDF-1.2\n", "%FDF-1.2\n1 0 obj\n<</FDF", "<!DOCTYPE a [<!ENTITY x SYSTEM \"file:///etc/passwd\">]><xfdf><fields><field name='a'><value>&x;</value></field></fields></xfdf>"] {
        assert!(read_form_data(bad.as_bytes()).is_err(), "{bad}");
    }
}

#[test]
fn tables() {
    let rows = read_form_data("name;\"a;b\";cost\r\nx;\"q\"\"q\";1,5\r\n\r\ny;;2\r\n".as_bytes()).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0][1], ("a;b".into(), vec!["q\"q".into()]));
    assert_eq!(read_form_data(b"name\tb\nZo\xEB\t\x80").unwrap()[0], [("name".into(), vec!["Zoë".into()]), ("b".into(), vec!["€".into()])]);
    let one = |n: &str, v: &str| (n.to_owned(), vec![v.to_owned()]);
    let t = String::from_utf8(form_table(&[("a.pdf".into(), vec![one("x", "1"), one("y", "2, 3")]), ("b.pdf".into(), vec![one("y", "4"), one("z", "5")])]).unwrap()).unwrap();
    assert_eq!(t, "\u{feff}File name,x,y,z\r\na.pdf,1,\"2, 3\",\r\nb.pdf,,4,5\r\n");
    assert_eq!(read_form_data(t.as_bytes()).unwrap()[1][1], one("y", "4"));
}

#[test]
fn reset_and_required() {
    let mut d = form();
    let empty = |d: &mut Doc| d.form_data().unwrap().into_iter().filter(|f| f.required && f.empty).map(|f| f.name).collect::<Vec<_>>();
    assert_eq!(empty(&mut d), ["person.first", "agree"]);
    d.import_form(&filled()).unwrap();
    assert!(empty(&mut d).is_empty());
    d.reset_form().unwrap();
    let mut e = round(&mut d);
    let left: Vec<_> = e.form_row().unwrap().into_iter().filter(|r| !r.1.is_empty()).collect();
    assert_eq!(left, [("person.last".to_owned(), vec!["Doe".to_owned()]), ("double".to_owned(), vec!["0".to_owned()])]);
    assert!(e.fields(0).unwrap().iter().all(|f| !f.checked));
    let t = poppler_text(&d.to_bytes().unwrap());
    assert!(t.contains("Doe") && !t.contains("Roe") && !t.contains("Bangladesh"));
    d.undo().unwrap();
    assert_eq!(d.form_row().unwrap(), filled());
}

/// A form that another program made, with its own fonts and a second copy of the values.
#[test]
fn a_real_form() {
    let mut d = sample("form.pdf");
    let names: Vec<String> = d.form_row().unwrap().into_iter().map(|r| r.0).collect();
    let name = names.iter().find(|n| n.ends_with("f1_01[0]")).unwrap().clone();
    let tick = names.iter().find(|n| n.contains("c1_1")).unwrap().clone();
    let on = d.design().unwrap().iter().filter(|f| f.spec.name == tick).map(|f| f.spec.export.clone()).last().unwrap();
    d.import_form(&vec![(name.clone(), vec!["Jane Q. Example".into()]), (tick.clone(), vec![on.clone()])]).unwrap();
    let out = d.to_bytes().unwrap();
    assert!(poppler_text(&out).contains("Jane Q. Example"));
    let mut e = open(&out);
    let v = e.form_row().unwrap();
    assert!(v.contains(&(name, vec!["Jane Q. Example".into()])) && v.contains(&(tick, vec![on])));
    assert_eq!(e.fields(0).unwrap().iter().filter(|f| f.checked).count(), 1);
    e.reset_form().unwrap();
    assert!(e.form_row().unwrap().iter().all(|r| r.1.is_empty()));
}

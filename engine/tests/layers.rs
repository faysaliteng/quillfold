//! Layers: listing, switching for looking, and changing them. What a page looks like is compared with poppler.
mod kit;
use kit::*;

const COLORS: [[u8; 3]; 5] = [[220, 0, 0], [0, 160, 0], [0, 0, 220], [230, 140, 0], [150, 0, 150]];
/// Where the square of each layer is, from the top left.
fn spot(i: usize) -> Rect {
    r(60.0 + 100.0 * i as f32, 100.0, 60.0, 60.0)
}
fn paint(i: usize) -> String {
    let c = COLORS[i].map(|v| format!("{:.3}", v as f32 / 255.0)).join(" ");
    format!("q {c} rg {} 632 60 60 re f Q\n", 60 + 100 * i)
}
/// Which squares can be seen.
fn squares(p: &Pic) -> Vec<bool> {
    (0..5).map(|i| p.count(spot(i), COLORS[i]) > 3000).collect()
}
/// Five layers: A, then B under it, C and D as alternatives under a heading, and E, which the list leaves out.
/// D and B are off. A mark in the page puts a square on each, but C sits on a form and E in one.
fn file(more: Dictionary, own: &dyn Fn(usize) -> Dictionary) -> Vec<u8> {
    let mut m = Mk::new();
    let g: Vec<ObjectId> = (0..5).map(|i| {
        let mut x = dictionary! { "Type" => "OCG", "Name" => Object::string_literal(["A", "B", "C", "D", "E"][i]) };
        own(i).iter().for_each(|(k, v)| x.set(k.clone(), v.clone()));
        m.d.add_object(x)
    }).collect();
    let c = m.form(dictionary! { "OC" => g[2] }, &paint(2));
    let inner = dictionary! { "Properties" => dictionary! { "P" => g[4] } };
    let e = m.form(dictionary! { "Resources" => inner }, &format!("/OC /P BDC {} EMC", paint(4)));
    let marked = |n: &str, i: usize| format!("/OC /{n} BDC {}EMC\n", paint(i));
    let page = format!("{}{}{}/C Do /E Do\n{}", marked("A", 0), marked("B", 1), marked("D", 3), text_at(60, 300, "On no layer"));
    let mut res = helv();
    res.set("Properties", dictionary! { "A" => g[0], "B" => g[1], "D" => g[3] });
    res.set("XObject", dictionary! { "C" => c, "E" => e });
    m.page(&page, res, dictionary! {});
    let all = |v: &[usize]| Object::Array(v.iter().map(|&i| g[i].into()).collect());
    let head = Object::Array(vec![Object::string_literal("Choice"), g[2].into(), g[3].into()]);
    let mut d = dictionary! { "Order" => vec![g[0].into(), all(&[1]), head], "OFF" => all(&[1, 3]), "RBGroups" => vec![all(&[2, 3])], "Locked" => all(&[0]) };
    more.iter().for_each(|(k, v)| d.set(k.clone(), if *v == Object::Null { all(&[0, 1, 2, 3, 4]) } else { v.clone() }));
    m.done_with(dictionary! { "OCProperties" => dictionary! { "OCGs" => all(&[0, 1, 2, 3, 4]), "D" => d } }, dictionary! {})
}
fn plain() -> Vec<u8> {
    file(dictionary! {}, &|_| dictionary! {})
}
fn names(l: &[Layer]) -> String {
    l.iter().map(|x| format!("{}{}{}", x.name, if x.on { "+" } else { "-" }, if x.kids.is_empty() { String::new() } else { format!("({})", names(&x.kids)) })).collect::<Vec<_>>().join(" ")
}
fn id(l: &[Layer], name: &str) -> u32 {
    fn seek(l: &[Layer], name: &str) -> Option<u32> {
        l.iter().find_map(|x| x.id.filter(|_| x.name == name).or_else(|| seek(&x.kids, name)))
    }
    seek(l, name).unwrap()
}
fn seen(d: &mut Doc) -> Vec<bool> {
    d.check_layers().unwrap();
    squares(&d.as_seen(|d| Ok(engine_pic(d, 0))).unwrap())
}
/// What is saved looks the same in poppler and here, and other programs can read it.
fn saved(d: &mut Doc, want: [bool; 5]) -> Vec<u8> {
    let b = d.to_bytes().unwrap();
    assert_eq!(squares(&poppler(&b, 0)), want, "poppler");
    assert_eq!(seen(&mut open(&b)), want, "opened again");
    assert!(poppler_text(&b).contains("On no layer"));
    b
}
const T: bool = true;
const F: bool = false;

#[test]
fn the_list_has_groups_and_states() {
    let mut d = open(&plain());
    let l = d.layers().unwrap();
    assert_eq!(names(&l), "A+(B-) Choice-(C+ D-) E+");
    assert!(l[0].locked && !l[0].kids[0].locked && l[1].id.is_none() && l[1].kids[1].print.is_none());
    assert_eq!(seen(&mut d), [T, F, T, F, T]);
    saved(&mut d, [T, F, T, F, T]);
    assert!(open(&one(&text_at(50, 50, "x"), dictionary! {})).layers().unwrap().is_empty());
}

#[test]
fn switching_changes_what_is_seen_and_not_the_file() {
    let mut d = open(&plain());
    let l = d.layers().unwrap();
    d.show_layers(&[id(&l, "B")], true).unwrap();
    d.show_layers(&[id(&l, "A"), id(&l, "E")], false).unwrap();
    assert_eq!(seen(&mut d), [F, T, T, F, F]);
    // Of two alternatives, only one shows.
    let l = d.show_layers(&[id(&l, "D")], true).unwrap();
    assert_eq!(names(&l), "A-(B+) Choice-(C- D+) E-");
    assert_eq!(seen(&mut d), [F, T, F, T, F]);
    assert!(!d.dirty());
    saved(&mut d, [T, F, T, F, T]);
    // It stays that way while the document is edited, and the edit shows.
    d.add_text(0, 60.0, 400.0, None, "Fresh words", &Restyle::default()).unwrap();
    assert_eq!(seen(&mut d), [F, T, F, T, F]);
    let p = d.as_seen(|d| Ok(engine_pic(d, 0))).unwrap();
    let q = engine_pic(&mut d, 0);
    let ink = |p: &Pic| p.count(r(50.0, 380.0, 120.0, 50.0), [0, 0, 0]);
    assert!(ink(&p) > 0 && ink(&p) == ink(&q), "{} {}", ink(&p), ink(&q));
    d.reset_layers().unwrap();
    assert_eq!(seen(&mut d), [T, F, T, F, T]);
}

#[test]
fn what_layers_say_about_themselves_counts_only_when_the_file_asks_for_it() {
    // B says that it shows, against the list. Without an order to go by that, the list counts.
    let says = |i: usize| if i == 1 { dictionary! { "Usage" => dictionary! { "View" => dictionary! { "ViewState" => "ON" } } } } else { dictionary! {} };
    let b = file(dictionary! {}, &says);
    assert_eq!(squares(&poppler(&b, 0)), [T, F, T, F, T]);
    let mut d = open(&b);
    assert!(d.check_layers().unwrap());
    assert_eq!(seen(&mut d), [T, F, T, F, T]);
    // Switched on for good, everybody agrees.
    let l = d.layers().unwrap();
    d.set_layer(id(&l, "B"), &LayerChange { opens: Some(true), ..Default::default() }).unwrap();
    saved(&mut d, [T, T, T, F, T]);
}

#[test]
fn a_layer_can_be_changed() {
    let mut d = open(&plain());
    let l = d.layers().unwrap();
    let (b, e) = (id(&l, "B"), id(&l, "E"));
    d.set_layer(b, &LayerChange { name: Some("Größe ক".into()), opens: Some(true), locked: Some(true), print: Some("no".into()), export: Some("yes".into()) }).unwrap();
    d.set_layer(e, &LayerChange { opens: Some(false), print: Some("no".into()), ..Default::default() }).unwrap();
    let bytes = saved(&mut d, [T, T, T, F, F]);
    let l = open(&bytes).layers().unwrap();
    let x = &l[0].kids[0];
    assert!(x.name == "Größe ক" && x.opens && x.locked && x.print == Some(false) && x.export == Some(true), "{x:?}");
    let f = load(&bytes);
    let c = f.catalog().unwrap().get(b"OCProperties").unwrap().as_dict().unwrap().get(b"D").unwrap().as_dict().unwrap();
    let auto = c.get(b"AS").unwrap().as_array().unwrap();
    let print = auto.iter().map(|a| a.as_dict().unwrap()).find(|a| a.get(b"Event").unwrap().as_name().unwrap() == b"Print").unwrap();
    assert_eq!(print.get(b"OCGs").unwrap().as_array().unwrap().len(), 2);
    // And back.
    let mut d = open(&bytes);
    d.set_layer(b, &LayerChange { print: Some("shown".into()), export: Some("shown".into()), locked: Some(false), ..Default::default() }).unwrap();
    let x = d.layers().unwrap()[0].kids[0].clone();
    assert!(x.print.is_none() && x.export.is_none() && !x.locked);
    assert!(d.set_layer(b, &LayerChange { name: Some("  ".into()), ..Default::default() }).is_err());
}

#[test]
fn a_layer_can_be_added_and_get_objects() {
    // In a file without layers, and in one that has some.
    // E is not in the order of the file, so it stays last.
    for (bytes, list) in [(one(&(paint(0) + &paint(1) + &text_at(60, 300, "On no layer")), dictionary! {}), "Mine+"), (plain(), "A+(B-) Choice-(C+ D-) Mine+ E+")] {
        let mut d = open(&bytes);
        let g = d.add_layer("Mine").unwrap();
        assert_eq!(names(&d.layers().unwrap()), list);
        let o = d.objects(0).unwrap().into_iter().find(|o| (o.rect.x - 60.0).abs() < 2.0).unwrap();
        d.put_on_layer(0, &[o.id], g).unwrap();
        let before = squares(&engine_pic(&mut d, 0));
        assert!(before[0]);
        d.show_layers(&[g], false).unwrap();
        assert!(!seen(&mut d)[0], "it goes with its new layer");
        d.set_layer(g, &LayerChange { opens: Some(false), ..Default::default() }).unwrap();
        let mut want = before.clone();
        want[0] = false;
        saved(&mut d, want.try_into().unwrap());
        d.undo().unwrap();
        d.undo().unwrap();
        d.undo().unwrap();
        assert!(!d.dirty());
    }
}

#[test]
fn a_layer_can_be_deleted_with_or_without_what_is_on_it() {
    for (name, i) in [("A", 0), ("B", 1), ("C", 2), ("D", 3), ("E", 4)] {
        for content in [false, true] {
            let mut d = open(&plain());
            let l = d.layers().unwrap();
            d.delete_layer(id(&l, name), content).unwrap();
            let mut want = [T, F, T, F, T];
            want[i] = !content;
            let b = saved(&mut d, want);
            let left = names(&open(&b).layers().unwrap()).replace("Choice", "");
            assert!(!left.contains(name) && left.contains(if i == 1 { "A" } else { "B" }), "{name}: {left}");
            assert!(!load(&b).objects.values().any(|o| o.as_dict().is_ok_and(|x| x.get(b"Name").is_ok_and(|n| *n == Object::string_literal(name)))), "{name} is still in the file");
            d.undo().unwrap();
            saved(&mut d, [T, F, T, F, T]);
        }
    }
}

#[test]
fn layers_can_be_merged() {
    let mut d = open(&plain());
    let l = d.layers().unwrap();
    let (a, b, e) = (id(&l, "A"), id(&l, "B"), id(&l, "E"));
    d.merge_layers(&[a, b, e], b).unwrap();
    assert_eq!(names(&d.layers().unwrap()), "B- Choice-(C+ D-)");
    saved(&mut d, [F, F, T, F, F]);
    d.show_layers(&[b], true).unwrap();
    assert_eq!(seen(&mut d), [T, T, T, F, T]);
    assert!(d.merge_layers(&[b], b).is_err());
}

#[test]
fn flattening_keeps_what_shows() {
    let mut d = open(&plain());
    let l = d.layers().unwrap();
    d.show_layers(&[id(&l, "B")], true).unwrap();
    d.show_layers(&[id(&l, "C")], false).unwrap();
    d.flatten_layers().unwrap();
    let b = saved(&mut d, [T, T, F, F, T]);
    let f = load(&b);
    assert!(!f.catalog().unwrap().has(b"OCProperties") && !f.objects.values().any(|o| o.as_dict().is_ok_and(|x| x.has_type(b"OCG"))));
    assert!(d.layers().unwrap().is_empty() && d.flatten_layers().is_err());
}

#[test]
fn rules_over_several_layers_go_on() {
    // A square that shows while A or B does, and one that needs both.
    let mut m = Mk::new();
    let g: Vec<ObjectId> = ["A", "B"].iter().map(|n| m.d.add_object(dictionary! { "Type" => "OCG", "Name" => Object::string_literal(*n) })).collect();
    let all: Vec<Object> = g.iter().map(|&g| g.into()).collect();
    let any = m.d.add_object(dictionary! { "Type" => "OCMD", "OCGs" => all.clone(), "P" => "AnyOn" });
    let both = m.d.add_object(dictionary! { "Type" => "OCMD", "OCGs" => all.clone(), "P" => "AllOn" });
    let mut res = helv();
    res.set("Properties", dictionary! { "X" => any, "Y" => both });
    m.page(&format!("/OC /X BDC {}EMC /OC /Y BDC {}EMC {}", paint(0), paint(1), text_at(60, 300, "On no layer")), res, dictionary! {});
    let b = m.done_with(dictionary! { "OCProperties" => dictionary! { "OCGs" => all, "D" => dictionary! { "OFF" => vec![g[1].into()] } } }, dictionary! {});
    let mut d = open(&b);
    saved(&mut d, [T, F, F, F, F]);
    let l = d.layers().unwrap();
    d.delete_layer(id(&l, "B"), false).unwrap();
    saved(&mut d, [T, T, F, F, F]);
    let l = d.layers().unwrap();
    d.show_layers(&[id(&l, "A")], false).unwrap();
    assert_eq!(seen(&mut d), [F, F, F, F, F]);
    d.delete_layer(id(&l, "A"), false).unwrap();
    saved(&mut d, [T, T, F, F, F]);
}

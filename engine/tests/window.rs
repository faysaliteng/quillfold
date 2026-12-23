//! What the panels and the view go by: named places, the tree of tags, how pages appear, how a file opens, and search without accents.
mod kit;
use kit::*;

fn pages(n: usize, more: impl Fn(&mut Mk) -> Dictionary) -> Vec<u8> {
    let mut m = Mk::new();
    for i in 0..n {
        m.page(&text_at(72, 700, &format!("Page {}", i + 1)), helv(), dictionary! {});
    }
    let cat = more(&mut m);
    m.done_with(cat, dictionary! {})
}
fn s(t: &str) -> Object {
    Object::string_literal(t)
}

/// Two names in the newer list, one in the older one, and links and a bookmark that go by them.
fn named() -> Vec<u8> {
    pages(3, |m| {
        let to = |p: ObjectId, y: i64| Object::Array(vec![p.into(), "XYZ".into(), Object::Null, y.into(), Object::Null]);
        let kid = m.d.add_object(dictionary! { "Limits" => vec![s("beta"), s("gamma")], "Names" => vec![s("beta"), to(m.pages[1], 692), s("gamma"), dictionary! { "D" => vec![m.pages[2].into(), "Fit".into()] }.into()] });
        let link = |d: Object| dictionary! { "Type" => "Annot", "Subtype" => "Link", "Rect" => ints(&[72, 600, 172, 620]), "Dest" => d };
        let act = dictionary! { "Type" => "Annot", "Subtype" => "Link", "Rect" => ints(&[72, 500, 172, 520]), "A" => dictionary! { "S" => "GoTo", "D" => s("beta") } };
        let annots: Vec<Object> = vec![link(s("beta")).into(), act.into(), link("alpha".into()).into()];
        let first = m.pages[0];
        m.d.get_dictionary_mut(first).unwrap().set("Annots", annots);
        dictionary! { "Names" => dictionary! { "Dests" => dictionary! { "Kids" => vec![kid.into()] } }, "Dests" => dictionary! { "alpha" => to(m.pages[0], 392) } }
    })
}
fn list(d: &mut Doc) -> Vec<(String, Option<usize>, Option<f32>)> {
    d.places().unwrap().into_iter().map(|p| (p.name, p.page, p.y)).collect()
}
/// Where the links of the first page lead, as PDFium follows them.
fn links(d: &mut Doc) -> Vec<Option<Place>> {
    (0..3).map(|i| d.link_place(0, i).unwrap()).collect()
}
fn at(page: usize, y: f32) -> Option<Place> {
    Some(Place { page, y: Some(y) })
}

#[test]
fn named_places_are_listed() {
    let mut d = open(&named());
    assert_eq!(list(&mut d), [("alpha".into(), Some(0), Some(400.0)), ("beta".into(), Some(1), Some(100.0)), ("gamma".into(), Some(2), None)]);
    assert_eq!(links(&mut d), [at(1, 100.0), at(1, 100.0), at(0, 400.0)]);
    assert!(list(&mut open(&pages(1, |_| dictionary! {}))).is_empty());
}

#[test]
fn a_place_keeps_its_links_when_it_changes() {
    let mut d = open(&named());
    d.rename_place(1, "Zwölf আ").unwrap();
    d.rename_place(0, "first").unwrap();
    let mut d = open(&d.to_bytes().unwrap());
    assert_eq!(list(&mut d).iter().map(|p| p.0.as_str()).collect::<Vec<_>>(), ["first", "gamma", "Zwölf আ"]);
    assert_eq!(links(&mut d), [at(1, 100.0), at(1, 100.0), at(0, 400.0)]);
    // Another place under the same name.
    d.aim_place(2, Place { page: 2, y: Some(50.0) }).unwrap();
    d.aim_place(0, Place { page: 2, y: Some(60.0) }).unwrap();
    assert_eq!(links(&mut d), [at(2, 50.0), at(2, 50.0), at(2, 60.0)]);
    // Without the name, the links still lead there.
    d.delete_place(2).unwrap();
    d.delete_place(0).unwrap();
    let mut d = open(&d.to_bytes().unwrap());
    assert_eq!(list(&mut d).len(), 1);
    assert_eq!(links(&mut d), [at(2, 50.0), at(2, 50.0), at(2, 60.0)]);
}

#[test]
fn a_place_can_be_added() {
    for b in [named(), pages(3, |_| dictionary! {})] {
        let mut d = open(&b);
        d.add_place(" A  new one ", Place { page: 2, y: Some(200.0) }).unwrap();
        assert!(d.add_place("A new one", Place { page: 0, y: None }).is_err(), "a name counts once");
        assert!(d.add_place("  ", Place { page: 0, y: None }).is_err() && d.add_place("x", Place { page: 9, y: None }).is_err());
        let b = d.to_bytes().unwrap();
        // Another program finds it, too.
        let said = String::from_utf8_lossy(&tool("pdfinfo", &["-dests"], &b, &[])).into_owned();
        assert!(said.contains("A new one"), "{said}");
        assert!(list(&mut open(&b)).contains(&("A new one".into(), Some(2), Some(200.0))));
        d.undo().unwrap();
        assert!(!d.dirty());
    }
}

/// A document with tags: Document > Sect > (H1, P, P), and a Figure after it. One kind has a name of its own.
fn tagged() -> Vec<u8> {
    let mut m = Mk::new();
    let line = |tag: &str, n: i32, y: i32, t: &str| format!("/{tag} <</MCID {n}>> BDC {}EMC\n", text_at(72, y, t));
    m.page(&[line("H1", 0, 700, "A heading"), line("P", 1, 660, "First words"), line("P", 2, 620, "Second words")].concat(), helv(), dictionary! { "StructParents" => 0 });
    m.page(&line("P", 0, 700, "On the next page"), helv(), dictionary! { "StructParents" => 1 });
    let ids: Vec<ObjectId> = (0..7).map(|_| m.d.new_object_id()).collect();
    let [root, doc, sect, head, one, two, last] = ids[..] else { panic!() };
    let mut put = |id: ObjectId, up: ObjectId, kind: &str, k: Object, page: Option<ObjectId>| {
        let mut x = dictionary! { "Type" => "StructElem", "S" => kind, "P" => up, "K" => k };
        if let Some(p) = page {
            x.set("Pg", p);
        }
        m.d.objects.insert(id, x.into());
    };
    let (p0, p1) = (m.pages[0], m.pages[1]);
    put(doc, root, "Document", Object::Array(vec![sect.into(), last.into()]), None);
    // The page is only named here, and holds for what is inside.
    put(sect, doc, "Chapter", Object::Array(vec![head.into(), one.into(), two.into()]), Some(p0));
    put(head, sect, "H1", 0.into(), None);
    put(one, sect, "P", Object::Array(vec![1.into()]), None);
    put(two, sect, "P", 2.into(), None);
    put(last, doc, "P", 0.into(), Some(p1));
    let nums = m.d.add_object(dictionary! { "Nums" => vec![0.into(), Object::Array(vec![head.into(), one.into(), two.into()]), 1.into(), Object::Array(vec![last.into()])] });
    m.d.objects.insert(root, dictionary! { "Type" => "StructTreeRoot", "K" => doc, "ParentTree" => nums, "RoleMap" => dictionary! { "Chapter" => "Sect" } }.into());
    m.done_with(dictionary! { "StructTreeRoot" => root, "MarkInfo" => dictionary! { "Marked" => true } }, dictionary! {})
}
fn outline(d: &mut Doc) -> Vec<String> {
    let t = d.tag_tree().unwrap();
    let deep = |mut i: usize| { let mut n = 0; while let Some(u) = t[i].up { i = u; n += 1; } n };
    (0..t.len()).map(|i| format!("{}{}", " ".repeat(deep(i)), t[i].kind)).collect()
}
/// The words in the order in which another program reads the tags.
fn read_out(b: &[u8]) -> String {
    String::from_utf8_lossy(&tool("pdfinfo", &["-struct-text"], b, &[])).split_whitespace().collect::<Vec<_>>().join(" ")
}

#[test]
fn tags_are_a_tree() {
    let mut d = open(&tagged());
    assert_eq!(outline(&mut d), ["Document", " Sect", "  H1", "  P", "  P", " P"]);
    let t = d.tag_tree().unwrap();
    assert_eq!(t[1].own_kind.as_deref(), Some("Chapter"));
    assert_eq!(t.iter().map(|t| t.page).collect::<Vec<_>>(), [Some(0), Some(0), Some(0), Some(0), Some(0), Some(1)]);
    let on = d.tag_page(0).unwrap();
    assert_eq!(on.iter().map(|x| (x.id, x.text.as_str())).collect::<Vec<_>>(), [(t[2].id, "A heading"), (t[3].id, "First words"), (t[4].id, "Second words")]);
    assert!((on[0].rect.x - 72.0).abs() < 2.0 && on[0].rect.y > 75.0 && on[0].rect.y < 95.0, "{:?}", on[0].rect);
    assert_eq!(d.tag_page(1).unwrap()[0].text, "On the next page");
    assert!(open(&pages(1, |_| dictionary! {})).tag_tree().unwrap().is_empty());
}

#[test]
fn tags_can_be_changed_and_moved() {
    let mut d = open(&tagged());
    let t = d.tag_tree().unwrap();
    let id = |i: usize| t[i].id;
    d.set_tag(id(3), &TagChange { kind: Some("H2".into()), title: Some("Ö title".into()), alt: Some("Read this".into()) }).unwrap();
    assert!(d.set_tag(id(3), &TagChange { kind: Some("Nonsense".into()), ..Default::default() }).is_err());
    // The second paragraph comes first, and the heading goes to the end of the document.
    d.move_tag(id(4), Some(id(1)), 0).unwrap();
    d.move_tag(id(2), Some(id(0)), 2).unwrap();
    let b = d.to_bytes().unwrap();
    let mut d = open(&b);
    assert_eq!(outline(&mut d), ["Document", " Sect", "  P", "  H2", " P", " H1"]);
    let now = d.tag_tree().unwrap();
    assert_eq!((now[3].title.as_str(), now[3].alt.as_str()), ("Ö title", "Read this"));
    assert_eq!(d.tag_page(0).unwrap().len(), 3, "everything is still on its page");
    let words = read_out(&b);
    let place = |w: &str| words.find(w).unwrap_or_else(|| panic!("{w} in {words}"));
    assert!(place("Second words") < place("First words") && place("First words") < place("On the next page") && place("On the next page") < place("A heading"), "{words}");
    // Not into itself.
    assert!(d.move_tag(now[1].id, Some(now[2].id), 0).is_err() && d.move_tag(now[1].id, Some(now[1].id), 0).is_err());
}

#[test]
fn pages_can_appear_in_other_ways() {
    let mut d = open(&pages(4, |_| dictionary! {}));
    assert!(d.turns().unwrap().iter().all(|t| t.effect.is_empty() && t.stay.is_none()));
    d.set_turns(&[1, 2], &Turn { effect: "wipe".into(), time: 0.5, stay: Some(3.0) }).unwrap();
    let mut d = open(&d.to_bytes().unwrap());
    let t = d.turns().unwrap();
    assert_eq!((t[0].effect.as_str(), &t[1], &t[2]), ("", &Turn { effect: "wipe".into(), time: 0.5, stay: Some(3.0) }, &t[1]));
    d.set_turns(&[1], &Turn::default()).unwrap();
    let b = d.to_bytes().unwrap();
    let t = open(&b).turns().unwrap();
    assert!(t[1].effect.is_empty() && t[1].stay.is_none() && t[2].stay == Some(3.0));
    let f = load(&b);
    let p = f.get_dictionary(f.page_iter().nth(2).unwrap()).unwrap();
    assert_eq!(p.get(b"Trans").unwrap().as_dict().unwrap().get(b"S").unwrap().as_name().unwrap(), b"Wipe");
    assert!(d.set_turns(&[0], &Turn { effect: "boom".into(), ..Turn::default() }).is_err());
}

#[test]
fn a_file_says_how_it_opens() {
    let mut d = open(&pages(3, |_| dictionary! {}));
    assert!(d.opening().unwrap().is_none());
    let p = Props { page: 1, zoom: "page".into(), panel: "layers".into(), full_screen: true, hide_tools: true, fit_window: true, custom: vec![("Order number".into(), "A-17 – ক".into()), ("Größe".into(), "L".into())], ..Props::default() };
    d.set_props(&p).unwrap();
    let b = d.to_bytes().unwrap();
    let mut d = open(&b);
    let f = d.facts().unwrap().props;
    let sorted = |mut c: Vec<(String, String)>| { c.sort(); c };
    assert_eq!(sorted(f.custom.clone()), sorted(p.custom.clone()));
    assert_eq!(Props { custom: vec![], ..f }, Props { custom: vec![], ..p.clone() });
    let o = d.opening().unwrap().unwrap();
    assert!(o.full_screen && o.page == 1 && o.zoom == "page" && o.panel == "layers");
    let said = String::from_utf8_lossy(&tool("pdfinfo", &["-custom"], &b, &[])).into_owned();
    assert!(said.contains("A-17"), "{said}");
    // One goes, and a name that is taken is refused.
    d.set_props(&Props { custom: vec![("Order number".into(), "B".into())], full_screen: false, ..p.clone() }).unwrap();
    let f = open(&d.to_bytes().unwrap()).facts().unwrap().props;
    assert!(f.custom == [("Order number".to_owned(), "B".to_owned())] && !f.full_screen && f.panel == "layers");
    for bad in ["Title", " ", "Order number"] {
        assert!(d.set_props(&Props { custom: vec![("Order number".into(), "B".into()), (bad.into(), "x".into())], ..p.clone() }).is_err(), "{bad}");
    }
}

/// What a file says about its opening is read before it is written for the first time.
#[test]
fn a_locked_or_damaged_file_says_how_it_opens() {
    let mut d = open(&pages(3, |_| dictionary! {}));
    d.set_props(&Props { page: 2, zoom: "width".into(), panel: "bookmarks".into(), ..Props::default() }).unwrap();
    let plain = d.to_bytes().unwrap();
    d.protect(Some("open 1"), "owner 1", Default::default()).unwrap();
    let locked = d.to_bytes().unwrap();
    // The table of objects is lost, cut off, or wrong because something was put in front.
    let at = plain.windows(9).rposition(|w| w == b"startxref").unwrap();
    let lost = [&plain[..at], b"startxref\n7\n%%EOF\n"].concat();
    let cut = plain[..at].to_vec();
    let moved = [b"%PDF-1.7\n% more\n", &plain[..]].concat();
    for (name, b, password) in [("plain", &plain, None), ("locked", &locked, Some("owner 1")), ("lost", &lost, None), ("cut", &cut, None), ("moved", &moved, None)] {
        let mut d = eng().open_bytes(b.clone(), password).unwrap();
        let o = d.opening().unwrap().expect(name);
        assert!(o.page == 2 && o.zoom == "width" && o.panel == "bookmarks", "{name}: {o:?}");
        // The same is said once the file has been changed.
        d.rotate_pages(&[0], 1).unwrap();
        assert_eq!(d.opening().unwrap().expect(name), o, "{name}");
    }
}

#[test]
fn the_part_with_something_to_see() {
    let b = one("0 0 1 rg 100 500 200 92 re f", dictionary! {});
    let r0 = open(&b).content_box(0).unwrap();
    assert!(close(r0, r(100.0, 200.0, 200.0, 92.0), 3.0), "{r0:?}");
    // Turned, and with another corner.
    let b = one("0 0 1 rg 100 500 200 92 re f", dictionary! { "Rotate" => 90, "CropBox" => ints(&[50, 50, 500, 700]) });
    let r1 = open(&b).content_box(0).unwrap();
    assert!(close(r1, r(450.0, 50.0, 92.0, 200.0), 3.0), "{r1:?}");
    // Coloured paper is not something to see, and an empty page is shown as a whole.
    let b = one("1 0.9 0.7 rg 0 0 612 792 re f 0 g 300 300 10 10 re f", dictionary! {});
    assert!(close(open(&b).content_box(0).unwrap(), r(300.0, 482.0, 10.0, 10.0), 3.0));
    assert!(close(open(&one("", dictionary! {})).content_box(0).unwrap(), r(0.0, 0.0, 612.0, 792.0), 0.5));
}

#[test]
fn search_can_ignore_accents() {
    let b = one(&[text_at(72, 700, "Caf\\351 cr\\350me and cafe"), text_at(72, 600, "S\\370ren sang")].concat(), dictionary! {});
    let mut d = open(&b);
    let mut hits = |text: &str, accents: bool, pattern: bool| d.find(0..1, &Query { text: text.into(), accents, pattern, ..Query::default() }).unwrap().into_iter().map(|f| f.hit).collect::<Vec<_>>();
    assert_eq!(hits("cafe", false, false), ["cafe"]);
    assert_eq!(hits("cafe", true, false), ["Café", "cafe"]);
    assert_eq!(hits("CAFÉ", true, false), ["Café", "cafe"]);
    assert_eq!(hits("cr.me|soren", true, true), ["crème", "Søren"]);
    let q = Query { text: "creme".into(), accents: true, ..Query::default() };
    let f = d.find(0..1, &q).unwrap();
    assert!(f[0].before.ends_with("Café ") && f[0].after.starts_with(" and") && f[0].rects[0].x > 95.0, "{f:?}");
    assert_eq!(d.replace(&q, "milk", None).unwrap(), 1);
    assert!(d.text(0).unwrap().contains("Café milk and cafe"));
    assert!(d.replace(&Query { pattern: true, text: "(s)oren".into(), ..q }, "$1", None).is_err());
}

/// What is kept of a file for later searches gives the same answers as the file, for every kind of search.
#[test]
fn words_that_were_kept_are_found_like_in_the_file() {
    let samples = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../tests-pdf");
    let mut files = vec![one(&[text_at(72, 700, "Caf\\351 cr\\350me and cafe"), text_at(72, 686, "that goes on in the next line")].concat(), dictionary! {})];
    files.extend(["report.pdf", "quartz.pdf", "rtl.pdf", "rtl-web.pdf"].iter().map(|n| std::fs::read(samples.join(n)).unwrap()));
    let q = |text: &str| Query { text: text.into(), ..Query::default() };
    let asked = [
        q("e"),
        q("cafe that"),
        q("  "),
        Query { accents: true, ..q("CAFE") },
        Query { case: true, ..q("T") },
        Query { words: true, ..q("the") },
        Query { wild: true, ..q("t*e") },
        Query { pattern: true, ..q(r"\s") },
        Query { pattern: true, ..q(r"\w+\s+\w+$") },
        Query { pattern: true, accents: true, ..q(r"^.") },
    ];
    let mut some = 0;
    for b in files {
        let mut d = open(&b);
        for page in 0..d.page_count() {
            let words: Words = serde_json::from_slice(&serde_json::to_vec(&d.page_words(page).unwrap()).unwrap()).unwrap();
            for q in &asked {
                let live: Vec<_> = d.find(page..page + 1, q).unwrap().into_iter().map(|f| (!f.rects.is_empty(), Found { rects: vec![], ..f })).map(|(placed, f)| format!("{f:?} {placed}")).collect();
                let kept: Vec<_> = q.ready().unwrap().look(page, &words).into_iter().map(|(f, placed)| format!("{f:?} {placed}")).collect();
                assert_eq!(live, kept, "{q:?}");
                some += live.len();
            }
        }
    }
    assert!(some > 200, "{some}");
    assert!(Query { pattern: true, ..q("(") }.ready().is_err());
}

/// Wide lines on the page and in a form are drawn thin on demand. Filled areas, text and the file itself stay as they are.
#[test]
fn lines_are_thin_on_demand_and_wide_again() {
    let mut m = Mk::new();
    let form = m.form(dictionary! {}, "20 w 1 0 0 RG 100 300 m 500 300 l S");
    let mut res = helv();
    res.set("XObject", dictionary! { "F" => form });
    m.page("20 w 0 0 1 RG 100 500 m 500 500 l S 0 1 0 rg 100 100 200 50 re f /F Do", res, dictionary! {});
    let mut d = open(&m.done());
    let pic = |d: &mut Doc, thin: bool, k: f32| {
        let (w, h, px) = if thin { d.with_thin_lines(0, |d| d.render(0, k, None)).unwrap() } else { d.render(0, k, None).unwrap() };
        Pic { w: w as usize, h: h as usize, px: px.chunks_exact(4).flat_map(|c| [c[0], c[1], c[2]]).collect() }
    };
    let high = |p: &Pic, y: f32, k: f32| (0..60).filter(|i| { let c = p.at(300. * k, y * k - 30. + *i as f32); c != [255; 3] }).count();
    let was = pic(&mut d, false, 1.);
    assert_eq!((high(&was, 292., 1.), high(&was, 492., 1.)), (20, 20));
    // Also when the page is shown large.
    for k in [1., 4.] {
        let thin = pic(&mut d, true, k);
        assert!((1..=2).contains(&high(&thin, 292., k)) && (1..=2).contains(&high(&thin, 492., k)), "{} {}", high(&thin, 292., k), high(&thin, 492., k));
        assert_eq!(thin.at(200. * k, 667. * k), [0, 255, 0]);
    }
    assert!(pic(&mut d, false, 1.).px == was.px, "the widths are back");
    // Whatever happens while they are thin.
    assert!(d.with_thin_lines(0, |_| -> anyhow::Result<()> { anyhow::bail!("no") }).is_err());
    assert!(pic(&mut d, false, 1.).px == was.px);
    d.with_thin_lines(0, |d| d.add_text(0, 72.0, 730.0, None, "Now", &Restyle::default())).unwrap();
    d.undo().unwrap();
    assert!(pic(&mut d, false, 1.).px == was.px);
    d.with_thin_lines(0, |d| d.render(0, 1., None)).unwrap();
    d.add_text(0, 72.0, 700.0, None, "Hello", &Restyle::default()).unwrap();
    let out = d.to_bytes().unwrap();
    assert_eq!((high(&poppler(&out, 0), 292., 1.), high(&poppler(&out, 0), 492., 1.)), (20, 20));
}

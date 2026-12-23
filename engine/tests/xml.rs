//! The structure of a document as XML. xmllint judges whether it is XML, and pdfinfo what the structure is.
mod kit;
use kit::*;

fn xml(d: &mut Doc, pages: &[usize]) -> String {
    let mut j = d.xml(pages).unwrap();
    while { let (at, all) = j.step(d).unwrap(); at < all } {}
    let s = j.finish(d).unwrap();
    let f = file(s.as_bytes(), "xml");
    let o = std::process::Command::new("xmllint").args(["--noout"]).arg(&f).output();
    std::fs::remove_file(&f).unwrap();
    // Windows computers do not have it.
    if let Ok(o) = o {
        assert!(o.status.success(), "{}\n{s}", String::from_utf8_lossy(&o.stderr));
    }
    s
}
/// Two pages with tags: a heading, a sentence with a link in it, a table with a wide cell, a picture, and a paragraph that
/// goes on over the page. A name of its own for a kind, and signs that XML does not allow as they are.
fn tagged() -> Vec<u8> {
    let mut m = Mk::new();
    let t = |tag: &str, n: i32, x: i32, y: i32, s: &str| format!("/{tag} <</MCID {n}>> BDC BT /F1 12 Tf {x} {y} Td ({s}) Tj ET EMC\n");
    let one = t("H1", 0, 72, 700, "Tea & <cake>") + &t("P", 1, 72, 660, "See the") + &t("Link", 2, 118, 660, "garden") + &t("P", 3, 160, 660, "of tea")
        + &t("TH", 4, 72, 600, "Both") + &t("TD", 5, 72, 580, "Left") + &t("TD", 6, 172, 580, "Right") + &t("P", 7, 72, 100, "This goes on")
        + "/Artifact BMC BT /F1 8 Tf 300 30 Td (page 1) Tj ET EMC\nBT /F1 12 Tf 72 60 Td (Nobody marked this) Tj ET\n";
    let a = m.page(&one, helv(), dictionary! {});
    let b = m.page(&t("P", 0, 72, 700, "over the page."), helv(), dictionary! {});
    let link = m.d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Link", "P" => a, "Rect" => ints(&[118, 655, 158, 672]), "A" => dictionary! { "S" => "URI", "URI" => Object::string_literal("https://example.com/?a=1&b=2") } });
    let field = m.d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "P" => b, "FT" => "Tx", "T" => Object::string_literal("name"), "V" => Object::string_literal("Ann \"A\""), "Rect" => ints(&[72, 600, 200, 620]) });
    m.d.get_dictionary_mut(a).unwrap().set("Annots", vec![link.into()]);
    m.d.get_dictionary_mut(b).unwrap().set("Annots", vec![field.into()]);
    let mut el = |kind: &str, page: ObjectId, kids: Vec<Object>, more: Dictionary| {
        let mut x = dictionary! { "Type" => "StructElem", "S" => kind, "Pg" => page, "K" => kids };
        more.iter().for_each(|(k, v)| x.set(k.clone(), v.clone()));
        Object::from(m.d.add_object(x))
    };
    let h = el("Headline", a, vec![0.into()], dictionary! {});
    let to = el("Link", a, vec![2.into(), dictionary! { "Type" => "OBJR", "Obj" => link }.into()], dictionary! {});
    let p = el("P", a, vec![1.into(), to, 3.into()], dictionary! { "Lang" => Object::string_literal("en-GB") });
    let th = el("TH", a, vec![4.into()], dictionary! { "A" => dictionary! { "O" => "Table", "ColSpan" => 2 } });
    let cells = [el("TD", a, vec![5.into()], dictionary! {}), el("TD", a, vec![6.into()], dictionary! {})];
    let rows = [el("TR", a, vec![th], dictionary! {}), el("TR", a, cells.to_vec(), dictionary! {})];
    let table = el("Table", a, rows.to_vec(), dictionary! {});
    let figure = el("Figure", a, vec![], dictionary! { "Alt" => Object::string_literal("A \"cup\"") });
    let long = el("P", a, vec![7.into(), dictionary! { "Type" => "MCR", "Pg" => b, "MCID" => 0 }.into()], dictionary! {});
    let form = el("Form", b, vec![dictionary! { "Type" => "OBJR", "Obj" => field }.into()], dictionary! {});
    let all = el("Document", a, vec![h, p, table, figure, long, form], dictionary! {});
    let root = m.d.add_object(dictionary! { "Type" => "StructTreeRoot", "K" => all, "RoleMap" => dictionary! { "Headline" => "H1" } });
    m.done_with(dictionary! { "StructTreeRoot" => root, "MarkInfo" => dictionary! { "Marked" => true }, "Lang" => Object::string_literal("en") }, dictionary! { "Title" => Object::string_literal("Tea \"time\"") })
}

#[test]
fn tags_become_elements() {
    let mut d = open(&tagged());
    let s = xml(&mut d, &[0, 1]);
    for want in [
        "structure=\"tags\" xml:lang=\"en\"",
        "<title>Tea &quot;time&quot;</title>",
        "<H1 page=\"1\" own-kind=\"Headline\">Tea &amp; &lt;cake&gt;</H1>",
        // The words around a link keep their blanks, and no others are made.
        "<P page=\"1\" xml:lang=\"en-GB\">See the <Link address=\"https://example.com/?a=1&amp;b=2\">garden</Link> of tea</P>",
        "<TH columns=\"2\">Both</TH>",
        "<TD>Left</TD>\n",
        "<Figure alt=\"A &quot;cup&quot;\"/>",
        "<P page=\"1\" to=\"2\">This goes on over the page.</P>",
        "<field name=\"name\" value=\"Ann &quot;A&quot;\"/>",
        "<text page=\"1\">Nobody marked this</text>",
    ] {
        assert!(s.contains(want), "{want}\n{s}");
    }
    // What is only decoration is left out, as it is for those who listen.
    assert!(!s.contains("page 1<"), "{s}");
    let at = |t: &str| s.find(t).unwrap();
    assert!(at("<H1") < at("See the") && at("Both") < at("Left") && at("Left") < at("Right") && at("Right") < at("<Figure") && at("<Figure") < at("This goes on"));
    assert!(!d.info().dirty);
}
#[test]
fn only_some_pages() {
    let mut d = open(&tagged());
    let s = xml(&mut d, &[1]);
    assert!(s.contains("over the page.") && s.contains("<field"), "{s}");
    for not in ["This goes on", "Tea &amp;", "<Table", "Nobody"] {
        assert!(!s.contains(not), "{not}\n{s}");
    }
    assert!(d.xml(&[]).is_err() && d.xml(&[2]).is_err());
}
#[test]
fn files_without_tags_get_them_on_a_copy() {
    let mut m = Mk::new();
    let big = |y: i32, s: &str| format!("BT /F1 24 Tf 72 {y} Td ({s}) Tj ET\n");
    let para = |y: i32| (0..4).map(|i| text_at(72, y - 14 * i, "These words fill a line of a paragraph with something to read.")).collect::<String>();
    m.page(&(big(720, "Chapter one") + &para(680)), helv(), dictionary! {});
    m.page(&(big(720, "Chapter two") + &para(680)), helv(), dictionary! {});
    m.page(&(big(720, "Chapter three") + &para(680)), helv(), dictionary! {});
    let mut d = open(&m.done());
    let s = xml(&mut d, &[1, 2]);
    assert!(s.contains("structure=\"guessed\"") && s.contains("pages=\"2\""), "{s}");
    // The pages keep the numbers that they have in the document.
    assert!(s.contains("<H1 page=\"2\">Chapter two</H1>") && s.contains("<H1 page=\"3\">Chapter three</H1>") && !s.contains("Chapter one"), "{s}");
    assert_eq!(s.matches("<P ").count(), 2, "{s}");
    assert!(!d.is_tagged().unwrap() && !d.info().dirty, "the document itself stays as it is");
}
#[test]
fn damaged_structures_do_no_harm() {
    // An element inside of itself, a kind that is no name, marks that are not there, and nothing at all.
    let mut m = Mk::new();
    let p = m.page("/P <</MCID 0>> BDC BT /F1 12 Tf 72 700 Td (Here) Tj ET EMC", helv(), dictionary! {});
    let me = m.d.new_object_id();
    m.d.set_object(me, dictionary! { "S" => "1 odd <kind>", "Pg" => p, "K" => vec![0.into(), me.into(), 99.into(), Object::Null, dictionary! { "Type" => "MCR" }.into()] });
    let root = m.d.add_object(dictionary! { "Type" => "StructTreeRoot", "K" => me });
    let s = xml(&mut open(&m.done_with(dictionary! { "StructTreeRoot" => root }, dictionary! {})), &[0]);
    assert!(s.contains("<Element kind=\"1 odd &lt;kind&gt;\" page=\"1\">Here</Element>"), "{s}");
    let mut d = open(&one("", dictionary! {}));
    let mut j = d.xml(&[0]).unwrap();
    while { let (at, all) = j.step(&mut d).unwrap(); at < all } {}
    assert!(j.finish(&mut d).unwrap_err().to_string().contains("nothing on these pages"));
}

/// Files that other programs made.
#[test]
fn files_of_other_programs() {
    let get = |f: &str| { let mut d = sample(f); let n = d.page_count(); xml(&mut d, &(0..n).collect::<Vec<_>>()) };
    // A browser cuts each paragraph into pieces. They are one text here.
    let s = get("report.pdf");
    assert!(s.contains("<P>This is an important paragraph about our results. It contains"), "{s}");
    assert!(s.contains("<TR>\n          <TH>Item</TH>\n          <TH>Price</TH>") && !s.contains("NonStruct"), "{s}");
    // Words that run from right to left stand as they are read.
    let s = get("rtl.pdf");
    let t = open(&std::fs::read(root().join("tests-pdf/rtl.pdf")).unwrap()).text(0).unwrap();
    for l in t.lines().filter(|l| !l.trim().is_empty()) {
        assert!(s.contains(&l.trim().replace('"', "&quot;")), "{l}\n{s}");
    }
}

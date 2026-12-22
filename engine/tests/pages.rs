mod kit;
use kit::*;

fn plain(names: &[&str]) -> Vec<u8> {
    let mut m = Mk::new();
    for n in names {
        m.page(&text_at(72, 700, n), helv(), dictionary! {});
    }
    m.done()
}
fn order(d: &mut Doc) -> Vec<String> {
    let mut d = round(d);
    (0..d.page_count()).map(|i| d.text(i).unwrap()).collect()
}
fn s(t: &str) -> Object {
    Object::string_literal(t)
}

/// Three pages with links between them, named places, bookmarks, form fields, a layer that is off, and a structure tree.
fn rich(tag: &str) -> Vec<u8> {
    let mut m = Mk::new();
    let font = m.d.add_object(helv().get(b"Font").unwrap().as_dict().unwrap().get(b"F1").unwrap().clone());
    let off = m.d.add_object(dictionary! { "Type" => "OCG", "Name" => s(tag) });
    let root = m.d.new_object_id();
    let mut fields: Vec<Object> = vec![];
    let mut elems: Vec<Object> = vec![];
    let pages: Vec<ObjectId> = (0..3).map(|_| m.d.new_object_id()).collect();
    for i in 0..3 {
        let link = dictionary! { "Type" => "Annot", "Subtype" => "Link", "Rect" => ints(&[72, 600, 200, 620]), "Dest" => vec![pages[(i + 1) % 3].into(), "Fit".into()] };
        let named = dictionary! { "Type" => "Annot", "Subtype" => "Link", "Rect" => ints(&[72, 560, 200, 580]), "A" => dictionary! { "S" => "GoTo", "D" => s("last") } };
        let field = m.d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "T" => s(&format!("field{i}")), "V" => s(&format!("value {tag}{i}")), "F" => 4, "Rect" => ints(&[72, 500, 300, 520]) });
        fields.push(field.into());
        let mut res = helv();
        res.set("Properties", dictionary! { "Off" => off });
        let c = format!("/P <</MCID 0>> BDC {} EMC /OC /Off BDC {} EMC", text_at(72, 700, &format!("{tag} page {i}")), text_at(72, 400, "HIDDEN LAYER"));
        let c = m.stream(dictionary! {}, c.as_bytes());
        let mut p = dictionary! { "Type" => "Page", "Parent" => m.root, "Contents" => c, "Annots" => vec![m.d.add_object(link).into(), m.d.add_object(named).into(), field.into()], "MediaBox" => ints(&[0, 0, 612, 792]), "Resources" => res };
        if i == 1 {
            p.set("Rotate", 90);
        }
        m.d.objects.insert(pages[i], p.into());
        elems.push(m.d.add_object(dictionary! { "Type" => "StructElem", "S" => "P", "P" => root, "Pg" => pages[i], "K" => 0, "Alt" => s(&format!("alt {tag}{i}")) }).into());
    }
    m.pages = pages.clone();
    m.d.objects.insert(root, dictionary! { "Type" => "StructTreeRoot", "K" => elems }.into());
    let marks: Vec<ObjectId> = (0..4).map(|_| m.d.new_object_id()).collect();
    for i in 0..3 {
        let mut b = dictionary! { "Title" => s(&format!("mark {tag}{i}")), "Parent" => marks[3], "Dest" => vec![pages[i].into(), "Fit".into()] };
        if i > 0 { b.set("Prev", marks[i - 1]); }
        if i < 2 { b.set("Next", marks[i + 1]); }
        m.d.objects.insert(marks[i], b.into());
    }
    m.d.objects.insert(marks[3], dictionary! { "First" => marks[0], "Last" => marks[2], "Count" => 3 }.into());
    m.done_with(
        dictionary! {
            "Outlines" => marks[3], "StructTreeRoot" => root,
            "Names" => dictionary! { "Dests" => dictionary! { "Names" => vec![s("last"), vec![pages[2].into(), "Fit".into()].into()] } },
            "OCProperties" => dictionary! { "OCGs" => vec![off.into()], "D" => dictionary! { "OFF" => vec![off.into()] } },
            "AcroForm" => dictionary! { "Fields" => fields, "DA" => s("/F1 11 Tf 0 g"), "DR" => dictionary! { "Font" => dictionary! { "F1" => font } } }
        },
        dictionary! { "Title" => s(tag) },
    )
}
/// Where the links of a page go, as page numbers.
fn links(f: &Document, page: usize) -> Vec<Option<usize>> {
    let pages: Vec<ObjectId> = f.page_iter().collect();
    f.get_page_annotations(pages[page]).unwrap().iter().filter(|a| a.get(b"Subtype").unwrap().as_name().unwrap() == b"Link").map(|a| {
        let to = a.get(b"Dest").ok()?.as_array().ok()?[0].as_reference().ok()?;
        pages.iter().position(|p| *p == to)
    }).collect()
}
fn bookmarks(b: &[u8]) -> Vec<String> {
    let f = load(b);
    let Ok(o) = f.catalog().unwrap().get(b"Outlines") else { return vec![] };
    let mut out = vec![];
    let mut at = f.dereference(o).unwrap().1.as_dict().unwrap().get(b"First").ok().cloned();
    while let Some(x) = at {
        let x = f.dereference(&x).unwrap().1.as_dict().unwrap();
        out.push(String::from_utf8_lossy(x.get(b"Title").unwrap().as_str().unwrap()).into());
        at = x.get(b"Next").ok().cloned();
    }
    out
}

#[test]
fn rotate_delete_move_insert() {
    let mut d = open(&plain(&["A", "B", "C", "D", "E"]));
    d.rotate_pages(&[1, 3], 1).unwrap();
    d.rotate_pages(&[3], -2).unwrap();
    let out = d.to_bytes().unwrap();
    let i = String::from_utf8(tool("pdfinfo", &["-f", "1", "-l", "5"], &out, &[])).unwrap();
    let rots: Vec<&str> = i.lines().filter(|l| l.contains(" rot:")).map(|l| l.split_whitespace().last().unwrap()).collect();
    assert_eq!(rots, ["0", "90", "0", "270", "0"]);
    assert_eq!(poppler(&out, 1).w, 792);

    d.move_pages(&[0], 4).unwrap();
    assert_eq!(order(&mut d), ["B", "C", "D", "E", "A"]);
    d.move_pages(&[4], 0).unwrap();
    d.move_pages(&[1, 3], 0).unwrap();
    assert_eq!(order(&mut d), ["B", "D", "A", "C", "E"]);
    d.move_pages(&[4, 0], 2).unwrap();
    assert_eq!(order(&mut d), ["D", "A", "E", "B", "C"]);
    let was = d.info().undo;
    let rev = d.info().rev;
    d.move_pages(&[1], 1).unwrap();
    assert_eq!((d.info().undo, d.info().rev), (was, rev), "a move to the same place is not a change");
    d.move_pages(&[0], 99).unwrap();
    assert_eq!(order(&mut d), ["A", "E", "B", "C", "D"]);
    // Pages keep how they are turned.
    assert_eq!(d.info().pages.iter().map(|p| p.0).collect::<Vec<_>>(), [612., 612., 792., 612., 792.]);

    d.insert_blank(0).unwrap();
    d.insert_blank(6).unwrap();
    d.insert_blank(3).unwrap();
    assert_eq!(order(&mut d), ["", "A", "E", "", "B", "C", "D", ""]);
    assert_eq!(d.info().pages[7], (792., 612.));
    d.delete_pages(&[7, 0, 3, 0]).unwrap();
    assert_eq!(order(&mut d), ["A", "E", "B", "C", "D"]);
    assert!(d.delete_pages(&[0, 1, 2, 3, 4]).is_err() && d.delete_pages(&[]).is_err() && d.rotate_pages(&[5], 1).is_err() && d.move_pages(&[9], 0).is_err());
    for _ in 0..4 {
        d.undo().unwrap();
    }
    assert_eq!(order(&mut d), ["A", "E", "B", "C", "D"]);
}

#[test]
fn deleted_pages_are_gone_from_the_file() {
    let mut d = open(&rich("Alpha"));
    d.delete_pages(&[1]).unwrap();
    let out = d.to_bytes().unwrap();
    for t in ["Alpha page 1", "value Alpha1", "alt Alpha1", "mark Alpha1"] {
        assert_eq!(leaks(&out, t), Vec::<String>::new(), "{t}");
    }
    for t in ["Alpha page 2", "value Alpha2", "alt Alpha2", "mark Alpha2"] {
        assert!(!leaks(&out, t).is_empty(), "{t}");
    }
    let f = load(&out);
    assert_eq!(links(&f, 0), [None, None]); // the first went to the deleted page, the second goes by name
    assert_eq!(links(&f, 1), [Some(0), None]);
    assert_eq!(bookmarks(&out), ["mark Alpha0", "mark Alpha2"]);
    let mut e = open(&out);
    assert_eq!(e.fields(1).unwrap()[0].value, "value Alpha2");
    e.set_field(1, 2, "new").unwrap();
    assert!(poppler_text(&e.to_bytes().unwrap()).contains("new"));
}

#[test]
fn insert_another_document() {
    let mut d = open(&rich("Alpha"));
    let other = open(&rich("Beta"));
    assert_eq!(d.insert_doc(&other, 1).unwrap(), 3);
    let out = d.to_bytes().unwrap();
    let mut e = open(&out);
    let t: Vec<String> = (0..6).map(|i| e.text(i).unwrap()).collect();
    for (t, w) in t.iter().zip(["Alpha page 0", "Beta page 0", "Beta page 1", "Beta page 2", "Alpha page 1", "Alpha page 2"]) {
        assert!(t.contains(w), "{t:?}");
    }
    let f = load(&out);
    assert_eq!(links(&f, 1), [Some(2), Some(3)], "links of the inserted pages");
    assert_eq!(links(&f, 3), [Some(1), Some(3)]);
    assert_eq!(links(&f, 0)[0], Some(4));
    assert_eq!(bookmarks(&out), ["mark Alpha0", "mark Alpha1", "mark Alpha2", "mark Beta0", "mark Beta1", "mark Beta2"]);
    // Each field keeps its own value, and can be filled in alone.
    assert_eq!(e.fields(1).unwrap()[0].value, "value Beta0");
    e.set_field(1, 2, "typed here").unwrap();
    let out = e.to_bytes().unwrap();
    let mut e = open(&out);
    assert_eq!((&*e.fields(1).unwrap()[0].value, &*e.fields(0).unwrap()[0].value), ("typed here", "value Alpha0"));
    let p = poppler_text(&out);
    assert!(p.contains("typed here") && !p.contains("HIDDEN LAYER"), "{p}");
    let info = String::from_utf8(tool("pdfinfo", &[], &out, &[])).unwrap();
    assert!(info.contains("Alpha") && info.contains("AcroForm"));
    assert_eq!(e.info().pages[2], (792., 612.));

    // Into a document without any of this, and at the end.
    let mut d = open(&plain(&["A"]));
    d.insert_doc(&other, 1).unwrap();
    let out = d.to_bytes().unwrap();
    let mut e = open(&out);
    assert_eq!((e.page_count(), &*e.fields(3).unwrap()[0].value, bookmarks(&out).len()), (4, "value Beta2", 3));
    assert_eq!(links(&load(&out), 2), [Some(3), Some(3)]);
    assert!(!poppler_text(&out).contains("HIDDEN"));
    d.undo().unwrap();
    assert_eq!(order(&mut d), ["A"]);
}

#[test]
fn extract_takes_only_the_chosen_pages() {
    let mut d = open(&rich("Alpha"));
    let out = d.extract(&[2, 0]).unwrap();
    assert!(!d.dirty() && d.info().undo.is_none());
    let mut e = open(&out);
    assert_eq!(e.page_count(), 2);
    assert!(e.text(0).unwrap().contains("Alpha page 2") && e.text(1).unwrap().contains("Alpha page 0"));
    assert_eq!(leaks(&out, "Alpha page 1"), Vec::<String>::new());
    assert_eq!(leaks(&out, "value Alpha1"), Vec::<String>::new());
    assert_eq!(e.fields(0).unwrap()[0].value, "value Alpha2");
    assert_eq!(links(&load(&out), 0)[0], Some(1));
    assert!(poppler_text(&out).contains("Alpha page 0"));
    let w9 = sample("form.pdf").extract(&[3]).unwrap();
    assert!(w9.len() < 90_000, "{} bytes for one page", w9.len());
    assert!(d.extract(&[7]).is_err());
}

#[test]
fn pages_as_pictures_and_back() {
    let mut d = open(&plain(&["A", "B"]));
    let png = d.page_png(1, 144.0).unwrap();
    let img = image::load_from_memory(&png).unwrap();
    assert_eq!((img.width(), img.height()), (1224, 1584));
    let wide = { let mut b = std::io::Cursor::new(vec![]); image::RgbImage::from_pixel(400, 100, image::Rgb([0, 0, 255])).write_to(&mut b, image::ImageFormat::Jpeg).unwrap(); b.into_inner() };
    let mut e = eng().from_images(&[png, wide]).unwrap();
    assert!(!e.info().pages.is_empty() && e.info().undo.is_none());
    let out = e.to_bytes().unwrap();
    assert_eq!(e.page_count(), 2);
    let p = poppler(&out, 1);
    assert!(like(p.at(306., 396.), [0, 0, 255]) && like(p.at(306., 300.), [255; 3]) && like(p.at(4., 396.), [0, 0, 255]));
    assert!(eng().from_images(&[b"nope".to_vec()]).is_err() && eng().from_images(&[]).is_err());
}

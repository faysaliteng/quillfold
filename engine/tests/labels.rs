//! The own numbers of pages stay with their pages. They are read back with PDFium, which had no part in writing them.
mod kit;
use kit::*;

/// Pages that say "Sheet 1" and so on, with these ranges of numbers.
fn sheets(n: usize, ranges: &[(i64, Dictionary)]) -> Vec<u8> {
    let mut f = Document::with_version("1.7");
    let root = f.new_object_id();
    let font = f.add_object(helv());
    let kids: Vec<Object> = (1..=n)
        .map(|i| {
            let c = f.add_object(Stream::new(dictionary! {}, text_at(72, 700, &format!("Sheet {i}")).into_bytes()));
            f.add_object(dictionary! { "Type" => "Page", "Parent" => root, "MediaBox" => ints(&[0, 0, 612, 792]), "Contents" => c, "Resources" => dictionary! { "Font" => dictionary! { "F1" => font, "F" => font, "Helv" => font } } }).into()
        })
        .collect();
    f.objects.insert(root, dictionary! { "Type" => "Pages", "Count" => n as i64, "Kids" => kids }.into());
    let mut c = dictionary! { "Type" => "Catalog", "Pages" => root };
    if !ranges.is_empty() {
        // In two parts below each other, as large files have it.
        let half = ranges.len().div_ceil(2);
        let parts: Vec<Object> = ranges.chunks(half).map(|r| f.add_object(dictionary! { "Nums" => r.iter().flat_map(|(at, x)| [Object::Integer(*at), x.clone().into()]).collect::<Vec<_>>() }).into()).collect();
        let all = f.add_object(dictionary! { "Kids" => parts });
        c.set("PageLabels", all);
    }
    let c = f.add_object(c);
    f.trailer.set("Root", c);
    let mut out = vec![];
    f.save_to(&mut out).unwrap();
    out
}
fn style(s: &str) -> Dictionary {
    dictionary! { "S" => s }
}
/// i, ii, 1, 2, 3, A-1
fn book() -> Vec<u8> {
    let last = dictionary! { "S" => "D", "P" => Object::string_literal("A-") };
    sheets(6, &[(0, style("r")), (2, style("D")), (5, last)])
}
/// After saving: what each page is called, and what stands on it.
fn read(d: &mut Doc) -> Vec<(String, String)> {
    let mut d = open(&d.to_bytes().unwrap());
    let l = d.labels();
    (0..d.page_count()).map(|i| (l.get(i).cloned().unwrap_or("?".into()), d.text(i).unwrap().replace("Sheet", "").trim().to_owned())).collect()
}
fn is(d: &mut Doc, want: &str) {
    let got = read(d).iter().map(|(l, t)| format!("{l}={t}")).collect::<Vec<_>>().join(" ");
    assert_eq!(got, want);
}
const BOOK: &str = "i=1 ii=2 1=3 2=4 3=5 A-1=6";

#[test]
fn a_page_keeps_its_number() {
    let mut d = open(&book());
    is(&mut d, BOOK);
    d.delete_pages(&[1, 3]).unwrap();
    is(&mut d, "i=1 1=3 3=5 A-1=6");
    assert!(d.undo().unwrap() && !d.undo().unwrap());
    is(&mut d, BOOK);
    d.move_pages(&[5, 0], 1).unwrap();
    is(&mut d, "ii=2 A-1=6 i=1 1=3 2=4 3=5");
    assert!(d.undo().unwrap() && !d.undo().unwrap());
    is(&mut d, BOOK);
    d.order_pages(&[5, 4, 3, 2, 1, 0]).unwrap();
    is(&mut d, "A-1=6 3=5 2=4 1=3 ii=2 i=1");
    d.undo().unwrap();
    d.duplicate_pages(&[2], 6).unwrap();
    is(&mut d, "i=1 ii=2 1=3 2=4 3=5 A-1=6 1=3");
    d.undo().unwrap();
    d.insert_blank(3).unwrap();
    is(&mut d, "i=1 ii=2 1=3 = 2=4 3=5 A-1=6");
    assert!(d.undo().unwrap() && !d.undo().unwrap());
    let part = d.extract(&[4, 0]).unwrap();
    is(&mut open(&part), "3=5 i=1");
}

#[test]
fn pages_of_other_files() {
    let plain = || open(&sheets(2, &[]));
    let mut d = open(&book());
    d.insert_doc(&plain(), 1).unwrap();
    is(&mut d, "i=1 1=1 2=2 ii=2 1=3 2=4 3=5 A-1=6");
    let mut d = plain();
    d.insert_doc(&open(&book()), 2).unwrap();
    is(&mut d, "1=1 2=2 i=1 ii=2 1=3 2=4 3=5 A-1=6");
    assert!(d.undo().unwrap() && !d.undo().unwrap());
    assert!(d.labels().is_empty());
    // An exchanged page stands where the old one stood, and is called like it.
    let mut d = open(&book());
    d.replace_pages(&[1], &mut plain(), 1).unwrap();
    is(&mut d, "i=1 ii=2 1=3 2=4 3=5 A-1=6");
    let mut d = plain();
    d.interleave(&open(&book()), false).unwrap();
    is(&mut d, "1=1 i=1 2=2 ii=2 1=3 2=4 3=5 A-1=6");
    let b = d.to_bytes().unwrap();
    assert!(!b.windows(14).any(|w| w == b"QuillfoldLabel"));
}

#[test]
fn files_without_numbers_stay_so() {
    let mut d = open(&sheets(4, &[]));
    d.insert_doc(&open(&sheets(2, &[])), 1).unwrap();
    d.delete_pages(&[0]).unwrap();
    d.move_pages(&[0], 2).unwrap();
    assert!(d.labels().is_empty());
    assert!(!load(&d.to_bytes().unwrap()).catalog().unwrap().has(b"PageLabels"));
    // Many files say only that all pages count from one.
    let mut d = open(&sheets(4, &[(0, style("D"))]));
    assert!(d.labels().is_empty());
    d.delete_pages(&[0]).unwrap();
    assert!(d.labels().is_empty() && open(&d.to_bytes().unwrap()).labels().is_empty());
}

#[test]
fn numbers_pages() {
    let mut d = open(&sheets(8, &[]));
    d.number_pages(&[0, 1, 2], Numerals::RomanSmall, "", 1).unwrap();
    is(&mut d, "i=1 ii=2 iii=3 4=4 5=5 6=6 7=7 8=8");
    d.number_pages(&[3, 4, 5], Numerals::Digits, "", 1).unwrap();
    d.number_pages(&[6], Numerals::LettersLarge, "Über ", 27).unwrap();
    d.number_pages(&[7], Numerals::Nothing, "Cover", 1).unwrap();
    is(&mut d, "i=1 ii=2 iii=3 1=4 2=5 3=6 Über AA=7 Cover=8");
    // As few ranges as it takes.
    let f = load(&d.to_bytes().unwrap());
    let l = f.catalog().unwrap().get(b"PageLabels").and_then(|x| f.dereference(x)).unwrap().1.as_dict().unwrap();
    assert_eq!(l.get(b"Nums").unwrap().as_array().unwrap().len(), 8);
    for _ in 0..4 {
        assert!(d.undo().unwrap());
    }
    assert!(!d.undo().unwrap() && d.labels().is_empty());
    d.number_pages(&[1, 3], Numerals::RomanLarge, "", 9).unwrap();
    is(&mut d, "1=1 IX=2 3=3 X=4 5=5 6=6 7=7 8=8");
    // Counting from one again is the same as having no numbers.
    d.number_pages(&(0..8).collect::<Vec<_>>(), Numerals::Digits, "", 1).unwrap();
    assert!(!load(&d.to_bytes().unwrap()).catalog().unwrap().has(b"PageLabels"));
    for (style, front, start) in [(Numerals::Digits, "", 0), (Numerals::Digits, "", -4), (Numerals::Nothing, "", 1)] {
        assert!(d.number_pages(&[0], style, front, start).is_err());
    }
    assert!(d.number_pages(&[8], Numerals::Digits, "", 1).is_err() && d.number_pages(&[], Numerals::Digits, "", 1).is_err());
}

#[test]
fn damaged_numbers_do_no_harm() {
    let nonsense = [
        (0, dictionary! { "S" => "Q", "St" => -5 }),
        (-3, style("D")),
        (99, style("r")),
        (2, dictionary! { "S" => 4, "P" => 7, "St" => i64::MAX }),
    ];
    let mut d = open(&sheets(4, &nonsense));
    d.labels();
    d.delete_pages(&[0]).unwrap();
    d.move_pages(&[0], 2).unwrap();
    assert_eq!(open(&d.to_bytes().unwrap()).page_count(), 3);
    // A tree that goes in circles.
    let mut f = load(&book());
    let root = f.catalog().unwrap().get(b"PageLabels").unwrap().as_reference().unwrap();
    f.get_dictionary_mut(root).unwrap().set("Kids", vec![Object::from(root), root.into()]);
    let mut b = vec![];
    f.save_to(&mut b).unwrap();
    let mut d = open(&b);
    d.delete_pages(&[0]).unwrap();
    assert_eq!(d.page_count(), 5);
}

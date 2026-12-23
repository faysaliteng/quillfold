//! Whole paragraphs in other words, at the place that they have.
mod kit;
use kit::*;

fn id(d: &mut Doc, start: &str) -> usize {
    let all = d.wordings(0).unwrap();
    all.iter().find(|p| p.text.starts_with(start)).unwrap_or_else(|| panic!("{start} in {all:#?}")).id
}
fn put(d: &mut Doc, new: &[(usize, String)]) -> Result<Vec<Left>, String> {
    let all = d.wordings(0).unwrap();
    let new: Vec<NewWording> = new.iter().map(|(id, t)| NewWording { id: *id, old: all.iter().find(|p| p.id == *id).unwrap().text.clone(), new: t.clone() }).collect();
    d.put_wordings(0, &new).map_err(|e| e.to_string())
}
fn words(bytes: &[u8]) -> String {
    poppler_text(bytes).split_whitespace().collect::<Vec<_>>().join(" ")
}
fn saved(d: &mut Doc) -> Vec<u8> {
    let b = d.to_bytes().unwrap();
    open(&b);
    b
}
/// No paragraph stands on another one, and none leaves the page.
fn tidy(d: &mut Doc) {
    let all = d.blocks(0).unwrap();
    for (i, a) in all.iter().enumerate() {
        assert!(a.rect.x > 0.0 && a.rect.y > 0.0, "{a:?}");
        for b in &all[i + 1..] {
            let (w, h) = ((a.rect.x + a.rect.w).min(b.rect.x + b.rect.w) - a.rect.x.max(b.rect.x), (a.rect.y + a.rect.h).min(b.rect.y + b.rect.h) - a.rect.y.max(b.rect.y));
            assert!(w < 1.0 || h < 2.0, "{} stands on {}", joined(a), joined(b));
        }
    }
}
const GERMAN: &str = "Blocksatz ist in Büchern und förmlichen Briefen üblich. Der Editor muss nach einer Änderung beide Ränder gerade halten, was bedeutet, dass die Abstände zwischen den Wörtern neu gestreckt werden müssen, sobald sich der Inhalt einer Zeile ändert.";

#[test]
fn a_paragraph_is_read_as_one_text() {
    let mut d = sample("report.pdf");
    let all = d.wordings(0).unwrap();
    let long = all.iter().find(|p| p.text.starts_with("Justified")).unwrap();
    assert_eq!(long.text, "Justified text is common in books and formal letters. The editor has to keep both edges straight after an edit, which means that the spaces between the words must be stretched again whenever a line changes its content.");
    assert!(long.editable);
    // Prices are the same in every language.
    assert!(all.iter().all(|p| !p.text.starts_with('$')), "{all:#?}");
    // A word that was divided at the end of a line is whole again, and a double name stays one.
    let lines = ["This line is long enough to be a full one, and it goes to the har-", "bour, where the boats are waiting for the wind of the north and the", "south.", ""];
    let text: String = lines.iter().enumerate().map(|(i, l)| text_at(72, 700 - 14 * i as i32, l)).collect();
    let mut d = open(&one(&text, lopdf::dictionary! {}));
    assert!(d.wordings(0).unwrap()[0].text.contains("goes to the harbour, where"), "{:#?}", d.wordings(0).unwrap());
    let lines = ["This line is long enough to be a full one, and it tells about the one-", "to-one talks between the people at the harbour and those who came", "later."];
    let text: String = lines.iter().enumerate().map(|(i, l)| text_at(72, 700 - 14 * i as i32, l)).collect();
    let mut d = open(&one(&text, lopdf::dictionary! {}));
    assert!(d.wordings(0).unwrap()[0].text.contains("the one-to-one talks"), "{:#?}", d.wordings(0).unwrap());
}

#[test]
fn longer_words_keep_to_their_place() {
    let mut d = sample("report.pdf");
    let before = saved(&mut d);
    let i = id(&mut d, "Justified");
    let was = find(&mut d, 0, "Justified").rect;
    let left = put(&mut d, &[(i, GERMAN.into())]).unwrap();
    assert!(left.is_empty(), "{left:#?}");
    tidy(&mut d);
    let now = find(&mut d, 0, "Blocksatz").rect;
    assert!((now.x - was.x).abs() < 1.0 && (now.y - was.y).abs() < 4.0 && now.w < was.w + 2.0, "{was:?} {now:?}");
    let bytes = saved(&mut d);
    let text = words(&bytes);
    assert!(text.contains("Blocksatz ist in Büchern") && !text.contains("Justified"), "{text}");
    for same in ["Quarterly Report", "This is an important paragraph", "Item Price Total", "Paper $12.50 $125.00"] {
        assert!(text.contains(same), "{same} in {text}");
    }
    // It was one step.
    assert!(d.undo().unwrap());
    assert_eq!(words(&saved(&mut d)), words(&before));
    assert!(!d.undo().unwrap());
    assert!(d.redo().unwrap());
    assert_eq!(words(&saved(&mut d)), text);
}

#[test]
fn several_paragraphs_are_one_step() {
    let mut d = sample("report.pdf");
    let all = [("Quarterly", "Quartalsbericht"), ("This is", "Dies ist ein wichtiger Absatz über unsere Ergebnisse."), ("Justified", GERMAN), ("Item", "Artikel"), ("Paper", "Papier")];
    let new: Vec<(usize, String)> = all.iter().map(|(s, t)| (id(&mut d, s), t.to_string())).collect();
    let left = put(&mut d, &new).unwrap();
    assert!(left.is_empty(), "{left:#?}");
    tidy(&mut d);
    let text = words(&saved(&mut d));
    for (old, new) in all {
        let start: String = new.chars().take(20).collect();
        assert!(text.contains(&start) && !text.contains(old), "{old} {new} in {text}");
    }
    assert!(d.undo().unwrap() && !d.undo().unwrap());
}

#[test]
fn what_does_not_fit_stays_and_is_named() {
    let mut d = sample("report.pdf");
    let (a, b) = (id(&mut d, "Paper"), id(&mut d, "Quarterly"));
    let left = put(&mut d, &[(a, "Ein sehr langer Name für etwas, das in diesem Feld nie im Leben Platz finden kann, wie klein man es auch schreibt. ".repeat(6)), (b, "Bericht".into())]).unwrap();
    assert_eq!(left.len(), 1);
    assert!(left[0].text == "Paper" && left[0].why.contains("room"), "{left:#?}");
    let text = words(&saved(&mut d));
    assert!(text.contains("Paper $12.50") && text.contains("Bericht") && !text.contains("Quarterly"), "{text}");
}

#[test]
fn text_may_turn_from_one_direction_to_the_other() {
    let arabic = "مرحبا بالعالم. هذه فقرة قصيرة باللغة العربية تمتد على أكثر من سطر واحد حتى نرى كيف تنكسر الأسطر عند الحافة اليسرى من الصفحة.";
    let mut d = sample("report.pdf");
    let was = find(&mut d, 0, "Justified").rect;
    let i = id(&mut d, "Justified");
    let left = put(&mut d, &[(i, arabic.into())]).unwrap();
    assert!(left.is_empty(), "{left:#?}");
    tidy(&mut d);
    let b = find(&mut d, 0, "مرحبا");
    let s = d.sheet(0, &[b.id], &[]).unwrap();
    assert!(b.lines.len() > 1 && s.lines.iter().all(|l| l.rtl));
    // Every line begins at the right edge of the column.
    for l in &b.lines {
        assert!((l.rect.x + l.rect.w - was.x - was.w).abs() < 3.0, "{:?} {was:?}", l.rect);
    }
    assert!(d.wordings(0).unwrap().iter().any(|p| p.text == arabic), "{:#?}", d.wordings(0).unwrap());

    let mut d = sample("rtl.pdf");
    let i = id(&mut d, "שלום עולם,");
    let left = put(&mut d, &[(i, "Hello world, this is a first sentence (a test) with the number 1,250 and the word Quillfold in the line. The second sentence is longer.".into())]).unwrap();
    assert!(left.is_empty(), "{left:#?}");
    let b = find(&mut d, 0, "Hello world");
    let s = d.sheet(0, &[b.id], &[]).unwrap();
    assert!(s.lines.iter().all(|l| !l.rtl));
    assert!(words(&saved(&mut d)).contains("Hello world, this is a first sentence (a test) with the number 1,250"));
}

#[test]
fn a_bullet_stays_in_front() {
    let text = text_at(72, 700, "1. The first of the points is this one") + &text_at(72, 670, "2. The second of the points is that one");
    let mut d = open(&one(&text, lopdf::dictionary! {}));
    let all = d.wordings(0).unwrap();
    let new: Vec<_> = all.iter().map(|p| (p.id, p.text.replace("The first of the points is this one", "Dies ist der erste Punkt").replace("The second of the points is that one", "Dies ist der zweite Punkt"))).collect();
    assert!(put(&mut d, &new).unwrap().is_empty());
    let text = words(&saved(&mut d));
    assert!(text.contains("1. Dies ist der erste Punkt") && text.contains("2. Dies ist der zweite Punkt"), "{text}");
}

#[test]
fn a_document_that_may_not_be_changed_stays() {
    let mut d = sample("restricted.pdf");
    let Some(p) = d.wordings(0).unwrap().into_iter().next() else { panic!("no text") };
    assert!(put(&mut d, &[(p.id, "Other words".into())]).is_err());
    assert!(!d.undo().unwrap());
}

#[test]
fn text_that_has_changed_stays() {
    let mut d = sample("report.pdf");
    let i = id(&mut d, "Quarterly");
    let left = d.put_wordings(0, &[NewWording { id: i, old: "Yearly Report".into(), new: "Jahresbericht".into() }]).unwrap();
    assert!(left.len() == 1 && left[0].why.contains("changed"), "{left:#?}");
    assert!(!d.undo().unwrap());
}

#[test]
fn a_twin_leaves_the_original_alone() {
    let mut d = sample("report.pdf");
    let before = words(&saved(&mut d));
    let mut t = d.twin("report, German.pdf").unwrap();
    let i = id(&mut t, "Quarterly");
    assert!(put(&mut t, &[(i, "Quartalsbericht".into())]).unwrap().is_empty());
    t.set_language("de").unwrap();
    let mut t = t.twin("report, German.pdf").unwrap();
    let info = t.info();
    assert!(info.name == "report, German.pdf" && info.dirty && info.path.is_none() && info.undo.is_none());
    let bytes = saved(&mut t);
    assert!(words(&bytes).contains("Quartalsbericht"));
    assert_eq!(load(&bytes).catalog().unwrap().get(b"Lang").unwrap().as_str().unwrap(), b"de");
    assert_eq!(words(&saved(&mut d)), before);
    // The protection goes along, so that a copy is no way around it.
    let mut d = sample("restricted.pdf");
    let mut t = d.twin("copy.pdf").unwrap();
    assert!(!t.may_change_text() && t.info().restricted && t.set_language("de").is_err());
    assert!(load(&t.to_bytes().unwrap()).is_encrypted() || t.to_bytes().unwrap().windows(8).any(|w| w == b"/Encrypt"));
}

#[test]
fn neighbours_that_grow_share_the_room() {
    // Two columns with two paragraphs each, and a picture under the left one.
    let lines = ["The harbour is quiet in the morning", "and the boats lie at the long pier", "until the wind turns to the east."];
    let mut c = String::from("0.2 0.4 0.8 rg 72 560 220 60 re f 0 g ");
    for (x, y) in [(72, 720), (72, 664), (320, 720), (320, 664)] {
        for (i, l) in lines.iter().enumerate() {
            c += &text_at(x, y - 14 * i as i32, l);
        }
    }
    let mut d = open(&one(&c, lopdf::dictionary! {}));
    let before = d.render(0, 1.0, None).unwrap();
    let all = d.wordings(0).unwrap();
    assert_eq!(all.len(), 4, "{all:#?}");
    let longer = "Der Hafen ist am Morgen noch ganz ruhig, und die Boote liegen fest an der langen Mole, bis der Wind sich dreht und endlich von Osten her weht, was manchmal bis in den späten Abend dauern kann.";
    let left = put(&mut d, &all.iter().map(|w| (w.id, longer.to_string())).collect::<Vec<_>>()).unwrap();
    assert!(left.is_empty(), "{left:#?}");
    tidy(&mut d);
    let text = words(&saved(&mut d));
    assert!(text.matches("Der Hafen").count() == 4 && !text.contains("harbour"), "{text}");
    // Nothing has come over the picture.
    let after = d.render(0, 1.0, None).unwrap();
    let blue = |p: &(u32, u32, Vec<u8>)| p.2.chunks(4).filter(|c| like([c[0], c[1], c[2]], [51, 102, 204]) || like([c[2], c[1], c[0]], [51, 102, 204])).count();
    assert!(blue(&before) > 10000 && blue(&after) == blue(&before), "{} {}", blue(&before), blue(&after));
}

#[test]
fn lines_of_their_own_keep_their_look() {
    // A name, a place and an address in one paragraph, each in its own look.
    let mut m = Mk::new();
    let mut c = String::new();
    for (i, (f, color, t)) in [("F1", "0.8 0 0", "Harbour master"), ("F1", "0 0 0", "Pier"), ("F2", "0 0 0", "room 7 on the second floor of the office")].into_iter().enumerate() {
        c += &format!("BT {color} rg /{f} 12 Tf 72 {} Td ({t}) Tj ET ", 700 - 14 * i);
    }
    let mono = lopdf::dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Courier", "Encoding" => "WinAnsiEncoding" };
    m.page(&c, lopdf::dictionary! { "Font" => lopdf::dictionary! { "F1" => helv(), "F2" => mono } }, lopdf::dictionary! {});
    let mut d = open(&m.done());
    let all = d.wordings(0).unwrap();
    assert!(all.len() == 1 && all[0].text.lines().count() == 3, "{all:#?}");
    assert!(put(&mut d, &[(all[0].id, all[0].text.replace("Harbour master", "Hafenmeister").replace("Pier", "Mole"))]).unwrap().is_empty());
    let b = find(&mut d, 0, "Hafenmeister");
    let look: Vec<_> = b.lines.iter().map(|l| (l.text.as_str(), l.mono)).collect();
    assert_eq!(look, [("Hafenmeister", false), ("Mole", false), ("room 7 on the second floor of the office", true)]);
    let pic = d.render(0, 1.0, None).unwrap();
    let red = |l: usize| {
        let r = b.lines[l].rect;
        (r.y as usize..(r.y + r.h) as usize).flat_map(|y| (r.x as usize..(r.x + r.w) as usize).map(move |x| (y * 612 + x) * 4)).filter(|&i| pic.2[i].abs_diff(pic.2[i + 2]) > 90).count()
    };
    assert!(red(0) > 20 && red(1) == 0 && red(2) == 0, "{} {} {}", red(0), red(1), red(2));
}

#[test]
fn a_twin_keeps_the_password_and_no_signature() {
    let locked = std::fs::read(root().join("tests-pdf/locked-aes256.pdf")).unwrap();
    let mut t = eng().open_bytes(locked, Some("reader")).unwrap().twin("copy.pdf").unwrap();
    let b = t.to_bytes().unwrap();
    assert!(eng().open_bytes(b.clone(), None).is_err());
    let mut d = eng().open_bytes(b, Some("reader")).unwrap();
    find(&mut d, 0, "Invoice 2041");

    let who = DigitalId::create(&NewId { name: "Rita Sample".into(), organisation: "Test Office".into(), email: "test@example.org".into(), years: 2, curve: true }).unwrap();
    let f = root().join("tmp").join(format!("twin-{}.pdf", std::process::id()));
    sample("report.pdf").sign(&who, &Signing::default(), &f).unwrap();
    let signed = std::fs::read(&f).unwrap();
    std::fs::remove_file(&f).unwrap();
    let valid = |b: &[u8]| open(b).check_signatures(&[]).unwrap().iter().filter(|s| s.state == State::Whole).count();
    assert_eq!(valid(&signed), 1);
    let mut t = open(&signed).twin("report, German.pdf").unwrap();
    let i = id(&mut t, "Quarterly");
    assert!(put(&mut t, &[(i, "Quartalsbericht".into())]).unwrap().is_empty());
    let b = t.to_bytes().unwrap();
    // The signed file does not stand in front any more, and the signature says that it does not hold.
    assert!(!b.starts_with(&signed) && valid(&b) == 0);
    assert!(words(&b).contains("Quartalsbericht"));
}

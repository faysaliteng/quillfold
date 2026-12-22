//! Permissions, finding private data, and the safety check. All numbers are invented or published for tests.
mod kit;
use kit::*;
use std::collections::BTreeSet;

fn info(b: &[u8], password: &str) -> String {
    String::from_utf8_lossy(&tool("pdfinfo", &["-upw", password], b, &[])).into()
}

// ---- Permissions

#[test]
fn others_may_do_only_what_the_owner_allows() {
    let b = one(&text_at(72, 700, "Limited."), dictionary! {});
    let mut d = open(&b);
    assert_eq!(d.protection().method, "");
    let rights = Rights { print: true, print_well: true, fill: true, access: true, ..Default::default() };
    d.protect(None, "owner 1", rights).unwrap();
    let s = d.to_bytes().unwrap();
    // Everybody can open it, and other programs see the limits.
    let i = info(&s, "");
    assert!(i.contains("print:yes copy:no change:no addNotes:no") && i.contains("AES-256"), "{i}");
    let mut e = open(&s);
    let p = e.protection();
    assert!(!p.owner && !p.password && p.rights == rights && p.method.contains("256"), "{p:?}");
    assert!(e.info().restricted && !e.info().password);
    // Without the owner's password, the limits cannot be lifted.
    assert!(e.set_password(None).is_err() && e.protect(None, "mine", Rights::default()).is_err());
    let mut e = eng().open_bytes(s, Some("owner 1")).unwrap();
    assert!(e.protection().owner && !e.info().restricted && !e.info().password);
    // Lifted by the owner, undone, and done again.
    e.set_password(None).unwrap();
    assert!(info(&e.to_bytes().unwrap(), "").contains("Encrypted:       no"));
    e.undo().unwrap();
    assert_eq!(e.protection().rights, rights);
    e.redo().unwrap();
    assert_eq!(e.protection().method, "");
    assert!(poppler_text(&e.to_bytes().unwrap()).contains("Limited."));
}

#[test]
fn a_password_for_opening_goes_together_with_limits() {
    let mut d = open(&one(&text_at(72, 700, "Both."), dictionary! {}));
    assert!(d.protect(Some("same"), "same", Rights::default()).is_err());
    assert!(d.protect(Some("read"), "", Rights::default()).is_err());
    d.protect(Some("read"), "own", Rights { copy: true, ..Default::default() }).unwrap();
    assert!(d.info().password);
    let s = d.to_bytes().unwrap();
    assert!(eng().open_bytes(s.clone(), None).is_err() && eng().open_bytes(s.clone(), Some("wrong")).is_err());
    let i = info(&s, "read");
    assert!(i.contains("print:no copy:yes change:no addNotes:no"), "{i}");
    let e = eng().open_bytes(s.clone(), Some("read")).unwrap();
    // Copying includes reading aloud.
    assert!(!e.protection().owner && e.protection().password && e.protection().rights == Rights { copy: true, access: true, ..Default::default() });
    // A new password for opening keeps the limits and the owner's password.
    let mut e = eng().open_bytes(s, Some("own")).unwrap();
    assert!(e.set_password(Some("own")).is_err());
    e.set_password(Some("other")).unwrap();
    let s = e.to_bytes().unwrap();
    assert!(info(&s, "other").contains("copy:yes change:no"));
    assert!(eng().open_bytes(s.clone(), Some("read")).is_err());
    assert!(eng().open_bytes(s, Some("own")).unwrap().protection().owner);
}

#[test]
fn somebody_with_some_rights_cannot_take_the_protection_off() {
    let mut d = open(&one(&text_at(72, 700, "Change me."), dictionary! {}));
    d.protect(None, "own", Rights { change: true, ..Default::default() }).unwrap();
    let mut e = open(&d.to_bytes().unwrap());
    assert!(!e.info().restricted);
    e.rotate_pages(&[0], 1).unwrap();
    assert!(e.set_password(None).unwrap_err().to_string().contains("owner"));
    assert!(info(&e.to_bytes().unwrap(), "").contains("change:yes"));
}

// ---- Private data

const ALL: [PrivateKind; 7] = [PrivateKind::Email, PrivateKind::Web, PrivateKind::Iban, PrivateKind::Card, PrivateKind::Id, PrivateKind::Date, PrivateKind::Phone];
fn lines(all: &[&str]) -> Vec<u8> {
    let s: String = all.iter().enumerate().map(|(i, t)| text_at(50, 760 - 14 * i as i32, &t.replace('(', "\\(").replace(')', "\\)"))).collect();
    one(&s, dictionary! {})
}
fn found(all: &[&str]) -> Vec<(PrivateKind, String, String)> {
    open(&lines(all)).find_private(0, &Wanted { kinds: ALL.to_vec(), ..Default::default() }).unwrap().into_iter().map(|f| (f.kind, f.text, f.about)).collect()
}

#[test]
fn addresses_and_numbers_are_found() {
    use PrivateKind::*;
    let want: Vec<(&str, PrivateKind, &str, &str)> = vec![
        ("Write to jo.sample+x@mail.example.org, please.", Email, "jo.sample+x@mail.example.org", ""),
        ("See https://example.org/a?b=1.", Web, "https://example.org/a?b=1", ""),
        ("Pay to DE89 3704 0044 0532 0130 00 TODAY", Iban, "DE89 3704 0044 0532 0130 00", ""),
        ("Pay to GB82WEST12345698765432.", Iban, "GB82WEST12345698765432", ""),
        ("Card 4111 1111 1111 1111 ok", Card, "4111 1111 1111 1111", ""),
        ("Card 378282246310005 ok", Card, "378282246310005", ""),
        ("Card 4111-1111-1111-1111 12/29 123", Card, "4111-1111-1111-1111", ""),
        ("Call +44 20 7946 0958 now", Phone, "+44 20 7946 0958", ""),
        ("Call (555) 010-9999 now", Phone, "(555) 010-9999", ""),
        ("Call 030 12345678 now", Phone, "030 12345678", ""),
        ("Born 24.12.1980 there", Date, "24.12.1980", ""),
        ("Born 1980-12-24 there", Date, "1980-12-24", ""),
        ("Born 3 March 1980 there", Date, "3 March 1980", ""),
        ("Born March 3, 1980 there", Date, "March 3, 1980", ""),
        ("SSN 123-45-6789 x", Id, "123-45-6789", "US social security number"),
        ("NI AB 12 34 56 C x", Id, "AB 12 34 56 C", "UK national insurance number"),
        ("UID 2341 2341 2346 x", Id, "2341 2341 2346", "Indian Aadhaar number"),
        ("PAN ABCPE1234F x", Id, "ABCPE1234F", "Indian PAN"),
        ("DNI 12345678Z x", Id, "12345678Z", "Spanish DNI or NIE"),
        ("NIR 2 55 08 14 168 025 38 x", Id, "2 55 08 14 168 025 38", "French social security number"),
        ("CF RSSMRA85T10A562S x", Id, "RSSMRA85T10A562S", "Italian tax code"),
        ("IdNr 36 574 261 809 x", Id, "36 574 261 809", "German tax number of a person"),
        ("CPF 529.982.247-25 x", Id, "529.982.247-25", "Brazilian CPF"),
        ("SIN 123-456-782 x", Id, "123-456-782", "Canadian social insurance number"),
        ("RN 85.07.30-033.28 x", Id, "85.07.30-033.28", "Belgian national number"),
        ("PESEL 44051401359 x", Id, "44051401359", "Polish PESEL"),
        ("ID 11010519491231002X x", Id, "11010519491231002X", "Chinese resident number"),
        ("Passport no: C01X0006H x", Id, "C01X0006H", "Stands behind a word for such a number"),
        ("NID 1234567890 x", Id, "1234567890", "Stands behind a word for such a number"),
    ];
    for (line, kind, text, about) in want {
        assert_eq!(found(&[line]), [(kind, text.to_owned(), about.to_owned())], "{line}");
    }
}

#[test]
fn numbers_that_only_look_similar_are_left_alone() {
    for line in ["Order 4111 1111 1111 1112", "Account DE89 3704 0044 0532 0130 01", "Total 1,234,567.89 EUR", "Version 10.2.3.4", "Item 12345678A", "Part 000-12-3456", "Ratio 45.67.89", "Serial 99999999999", "Pages 100-200", "Room 0123"] {
        assert_eq!(found(&[line]), [], "{line}");
    }
}

#[test]
fn chosen_kinds_own_words_and_patterns() {
    let b = lines(&["Anna Maria", "SAMPLE met anna maria sample on 1.2.2020.", "Case AB-1234 and case AB-99."]);
    let mut d = open(&b);
    let w = Wanted { kinds: vec![], words: vec!["Anna Maria Sample".into(), " ".into()], pattern: r"\bAB-\d{4}\b".into() };
    let f = d.find_private(0, &w).unwrap();
    // Once over two lines, once on one.
    assert_eq!(f.iter().map(|f| (&f.text[..], f.rects.len())).collect::<Vec<_>>(), [("Anna Maria SAMPLE", 2), ("anna maria sample", 1), ("AB-1234", 1)]);
    assert_eq!((&f[1].before[..], &f[1].after[..]), ("Anna Maria SAMPLE met ", " on 1.2.2020. Case AB-1234 and case AB-99."));
    // Long lines are cut between words.
    let long = "one two three four five six seven eight nine ten eleven twelve AB-1234 one two three four five six seven eight nine ten eleven twelve";
    let l = open(&lines(&[long])).find_private(0, &w).unwrap();
    assert_eq!((&l[0].before[..], &l[0].after[..]), ("… five six seven eight nine ten eleven twelve ", " one two three four five six seven eight nine …"));
    assert!(d.find_private(0, &Wanted { pattern: "(".into(), ..Default::default() }).is_err());
    assert!(d.find_private(0, &Wanted::default()).is_err());
    assert!(!d.dirty());
}

#[test]
fn what_was_found_can_be_redacted_and_its_neighbours_stay() {
    for more in [dictionary! {}, dictionary! { "Rotate" => 90, "CropBox" => ints(&[10, 20, 600, 780]) }] {
        let s = text_at(72, 700, "Mail jo@example.org or call +44 20 7946 0958 today.") + &text_at(72, 686, "The line below stays.") + &text_at(72, 714, "The line above stays.");
        let mut d = open(&one(&s, more));
        let f = d.find_private(0, &Wanted { kinds: ALL.to_vec(), ..Default::default() }).unwrap();
        assert_eq!(f.len(), 2);
        let rects: Vec<Rect> = f.iter().flat_map(|f| f.rects.clone()).collect();
        d.redact(0, &rects).unwrap();
        let out = d.to_bytes().unwrap();
        let t = poppler_text(&out);
        assert!(!t.contains("jo@") && !t.contains("7946"), "{t}");
        for w in ["Mail", "or call", "today.", "The line below stays.", "The line above stays."] {
            assert!(t.contains(w), "{w}: {t}");
        }
        assert!(d.find_private(0, &Wanted { kinds: ALL.to_vec(), ..Default::default() }).unwrap().is_empty());
    }
}

#[test]
fn form_entries_and_comments_are_searched_too() {
    let mut d = sample("form.pdf");
    let f = d.fields(0).unwrap().into_iter().find(|f| f.kind == "text" && !f.readonly && f.max_len.is_none()).unwrap();
    d.set_field(0, f.id, "jo@example.org").unwrap();
    d.add_annot(0, &NewAnnot::Note { x: 10.0, y: 10.0, text: "Ask eve@example.org".into(), color: [255, 200, 0] }).unwrap();
    let found = d.find_private(0, &Wanted { kinds: vec![PrivateKind::Email], ..Default::default() }).unwrap();
    let all: BTreeSet<_> = found.iter().map(|f| (f.place, &f.text[..])).collect();
    assert!(all.contains(&("field", "jo@example.org")) && all.contains(&("comment", "eve@example.org")), "{all:?}");
    let rects: Vec<Rect> = found.iter().flat_map(|f| f.rects.clone()).collect();
    d.redact(0, &rects).unwrap();
    assert!(leaks(&d.to_bytes().unwrap(), "example.org").is_empty());
}

// ---- Safety check

fn active() -> Vec<u8> {
    let mut m = Mk::new();
    let js = |s: &str| dictionary! { "S" => "JavaScript", "JS" => Object::string_literal(s) };
    let data = m.stream(dictionary! { "Type" => "EmbeddedFile", "Params" => dictionary! { "Size" => 11 } }, b"SECRETBYTES");
    let spec = m.d.add_object(dictionary! { "Type" => "Filespec", "F" => Object::string_literal("setup.exe"), "EF" => dictionary! { "F" => data } });
    let long = m.stream(dictionary! {}, b"app.alert('from a stream');");
    let link = m.d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Link", "Rect" => ints(&[70, 690, 200, 710]), "A" => dictionary! { "S" => "URI", "URI" => Object::string_literal("https://example.org/x") } });
    let start = dictionary! { "Type" => "Annot", "Subtype" => "Link", "Rect" => ints(&[70, 600, 200, 620]), "A" => dictionary! { "S" => "Launch", "F" => Object::string_literal("calc.exe"), "Next" => js("app.beep();") } };
    let button = m.d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Btn", "Ff" => 65536, "T" => Object::string_literal("Go"), "Rect" => ints(&[70, 500, 200, 520]), "A" => dictionary! { "S" => "SubmitForm", "F" => dictionary! { "FS" => "URL", "F" => Object::string_literal("https://example.org/collect") } } });
    let sum = m.d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "T" => Object::string_literal("Sum"), "Rect" => ints(&[70, 450, 200, 470]), "AA" => dictionary! { "F" => js("AFNumber_Format(2, 0, 0, 0, \"\", true);"), "K" => js("spy(event);") } });
    let pin = m.d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "FileAttachment", "Rect" => ints(&[300, 690, 320, 710]), "FS" => spec });
    let more = dictionary! { "Annots" => vec![Object::from(link), start.into(), button.into(), sum.into(), pin.into()], "AA" => dictionary! { "O" => js("pageOpened();") } };
    m.page(&text_at(72, 700, "Looks harmless."), helv(), more);
    let c = dictionary! {
        "OpenAction" => js("app.alert('hello');"),
        "Names" => dictionary! {
            "JavaScript" => dictionary! { "Names" => vec![Object::string_literal("a"), js("first();").into(), Object::string_literal("b"), dictionary! { "S" => "JavaScript", "JS" => long }.into()] },
            "EmbeddedFiles" => dictionary! { "Names" => vec![Object::string_literal("setup"), spec.into()] },
        },
        "AF" => vec![Object::from(spec)],
        "AcroForm" => dictionary! { "Fields" => vec![Object::from(button), sum.into()], "XFA" => Object::string_literal("<xdp/>") },
    };
    m.done_with(c, dictionary! {})
}

#[test]
fn active_content_is_listed_in_plain_words() {
    let d = open(&active());
    let all = d.risks().unwrap();
    let has = |k: RiskKind, place: &str, detail: &str| all.iter().filter(|r| r.kind == k && r.place.contains(place) && r.detail.contains(detail)).count() == 1;
    assert!(has(RiskKind::Launch, "Page 1, link", "calc.exe") && has(RiskKind::Launch, "Page 1, link", "app.beep();"), "{all:#?}");
    assert!(has(RiskKind::Script, "The document, when it is opened", "app.alert('hello');"));
    assert!(has(RiskKind::Script, "script “a”", "first();") && has(RiskKind::Script, "script “b”", "from a stream"));
    assert!(has(RiskKind::Script, "Page 1, when it is opened", "pageOpened"));
    assert!(has(RiskKind::Script, "form field “Sum”, at each key", "spy"));
    assert!(all.iter().any(|r| r.what.contains("common script") && r.detail.contains("AFNumber")));
    assert!(has(RiskKind::Send, "form field “Go”", "https://example.org/collect"));
    assert!(has(RiskKind::File, "Page 1", "setup.exe (11 bytes)") && all.iter().any(|r| r.what.contains("run as a program")));
    assert!(has(RiskKind::Link, "Page 1, link", "https://example.org/x"));
    assert!(has(RiskKind::Script, "The form", ""));
    assert_eq!(all.len(), 11, "{all:#?}");
    assert_eq!(all.iter().map(|r| &r.id).collect::<BTreeSet<_>>().len(), all.len());
    // The most serious ones come first.
    assert_eq!((all[0].kind, all.last().unwrap().kind), (RiskKind::Launch, RiskKind::Link));
    for n in ["quartz.pdf", "pictures.pdf"] {
        assert!(sample(n).risks().unwrap().iter().all(|r| r.kind == RiskKind::Link), "{n}");
    }
}

#[test]
fn chosen_active_content_goes_and_the_rest_stays() {
    let b = active();
    let mut d = open(&b);
    let all = d.risks().unwrap();
    let some: Vec<String> = all.iter().filter(|r| r.detail.contains("first();") || r.detail.contains("setup.exe") || r.kind == RiskKind::Launch).map(|r| r.id.clone()).collect();
    assert_eq!(some.len(), 3);
    d.remove_risks(&some).unwrap();
    let left = d.risks().unwrap();
    assert_eq!(left.len(), all.len() - 3, "{left:#?}");
    assert!(left.iter().any(|r| r.detail.contains("from a stream")));
    let out = d.to_bytes().unwrap();
    for gone in ["SECRETBYTES", "setup.exe", "calc.exe", "first();"] {
        assert!(leaks(&out, gone).is_empty(), "{gone}");
    }
    assert!(!leaks(&out, "https://example.org/collect").is_empty());
    // The list is of an older state now.
    assert!(d.remove_risks(&some).is_err());
    d.undo().unwrap();
    assert_eq!(d.risks().unwrap().len(), all.len());

    let every: Vec<String> = d.risks().unwrap().iter().map(|r| r.id.clone()).collect();
    d.remove_risks(&every).unwrap();
    assert!(d.risks().unwrap().is_empty());
    let out = d.to_bytes().unwrap();
    for gone in ["JavaScript", "EmbeddedFile", "example.org", "XFA", "spy("] {
        assert!(leaks(&out, gone).is_empty(), "{gone}");
    }
    // The page looks the same, and the form still has its fields.
    let (x, y) = (poppler(&b, 0), poppler(&out, 0));
    for (px, py) in (0..612).flat_map(|x| (0..792).map(move |y| (x as f32, y as f32))) {
        if !(295.0..325.0).contains(&px) || !(75.0..105.0).contains(&py) {
            assert_eq!(x.at(px, py), y.at(px, py), "{px} {py}");
        }
    }
    assert_eq!(open(&out).fields(0).unwrap().len(), 2);
}

#[test]
fn odd_structures_do_not_stop_the_check() {
    // A name tree and an action that lead back to themselves.
    let mut m = Mk::new();
    m.page(&text_at(72, 700, "Loop."), helv(), dictionary! {});
    let (t, a) = (m.d.new_object_id(), m.d.new_object_id());
    m.d.objects.insert(t, dictionary! { "Kids" => vec![Object::from(t)], "Names" => vec![Object::string_literal("only")] }.into());
    m.d.objects.insert(a, dictionary! { "S" => "JavaScript", "JS" => Object::string_literal("x()"), "Next" => a }.into());
    let b = m.done_with(dictionary! { "OpenAction" => a, "Names" => dictionary! { "JavaScript" => t } }, dictionary! {});
    let mut d = open(&b);
    let r = d.risks().unwrap();
    assert_eq!(r.len(), 1);
    d.remove_risks(&[r[0].id.clone()]).unwrap();
    assert!(d.risks().unwrap().is_empty());
}

#[test]
fn passwords_with_any_letters_open_the_file_again() {
    // The second word is stored as "fi", without the joined letter and the hidden hyphen.
    for (open_with, owner) in [("Pässwörd-পাস", "ﬁ\u{ad}x"), (&"y".repeat(127), "Ⅸ")] {
        let mut m = Mk::new();
        m.page(&text_at(72, 700, "Locked."), helv(), dictionary! {});
        let mut d = open(&m.done());
        d.protect(Some(open_with), owner, Rights::default()).unwrap();
        let b = d.to_bytes().unwrap();
        let try_with = |word: Option<&str>| eng().open_bytes(b.clone(), word);
        for (word, may) in [(open_with, false), (owner, true)] {
            assert_eq!(try_with(Some(word)).unwrap_or_else(|e| panic!("{word}: {e:#}")).protection().owner, may, "{word}");
        }
        assert!(try_with(Some("wrong")).is_err());
        assert!(try_with(None).is_err());
    }
    // Readers cut longer ones, so nobody could open such a file.
    let mut m = Mk::new();
    m.page(&text_at(72, 700, "Locked."), helv(), dictionary! {});
    let mut d = open(&m.done());
    for word in ["y".repeat(128), "ü".repeat(64), "\u{ad}".into(), "a\u{7}b".into()] {
        assert!(d.protect(None, &word, Rights::default()).is_err() && d.set_password(Some(&word)).is_err());
    }
}

//! Finding places to fill in on a page without fields.
mod kit;
use kit::*;

/// A form as people make it, with all the usual ways to show where to write.
fn paper(turned: bool) -> Vec<u8> {
    let mut c = String::from(if turned { "0 1 -1 0 792 0 cm\n" } else { "" });
    c += "BT /F1 18 Tf 50 740 Td (Membership form) Tj ET\n0.5 w\n";
    let t = |x: i32, y: i32, s: &str| text_at(x, y, s);
    // Underscores, and a date in parts.
    c += &t(50, 700, "Full name: ______________________________");
    c += &t(320, 700, "Date of birth: ___/___/______");
    // A line behind a label, and lines with small words below.
    c += &(t(50, 660, "E-mail *") + "110 658 m 300 658 l S\n");
    c += "50 600 m 250 600 l S 320 600 m 540 600 l S\n";
    c += "BT /F1 8 Tf 50 590 Td (Signature of member) Tj ET BT /F1 8 Tf 320 590 Td (Place) Tj ET\n";
    // Squares to tick, one drawn and one written.
    c += &("50 550 10 10 re S\n".to_owned() + &t(66, 551, "I agree to the rules") + "250 550 10 10 re S\n" + &t(266, 551, "Send me news") + &t(400, 551, "[  ] Student"));
    // Single boxes for letters.
    c += &t(50, 511, "Postcode");
    for i in 0..5 {
        c += &format!("{} 507 16 18 re S\n", 120 + i * 16);
    }
    // Boxes with a label inside, and a table.
    c += "50 440 200 40 re S 250 440 200 40 re S\nBT /F1 8 Tf 54 470 Td (Street) Tj ET BT /F1 8 Tf 254 470 Td (City) Tj ET\n";
    c += "0.2 g 50 400 400 20 re f 0 g\n";
    for y in [400, 380, 360] {
        c += &format!("50 {y} m 450 {y} l S\n");
    }
    c += "50 360 m 50 420 l S 200 360 m 200 420 l S 450 360 m 450 420 l S\n";
    c += &format!("1 g {} {} 0 g {}{}", t(54, 405, "Item"), t(204, 405, "Quantity"), t(54, 385, "Shirt"), t(54, 365, "Cap"));
    // Things that are not fields: a rule under the title, underlined words, a contents line, a frame around text, a footnote.
    c += "50 732 m 560 732 l S\n";
    c += &(t(50, 300, "Read this first") + "50 298 m 130 298 l S\n");
    c += &t(50, 280, "Rules .............................................. 12");
    c += &("50 200 300 60 re S\n".to_owned() + &t(60, 240, "The club keeps these data for as long as you are a member. They") + &t(60, 225, "are not given to anybody else."));
    c += "50 100 m 200 100 l S\nBT /F1 7 Tf 50 90 Td (1 Only for members) Tj ET\n";
    one(&c, if turned { dictionary! { "MediaBox" => ints(&[0, 0, 792, 612]), "Rotate" => 90 } } else { dictionary! {} })
}

#[test]
fn finds_places_and_nothing_else() {
    for turned in [false, true] {
        let mut d = open(&paper(turned));
        let v = d.guess_fields(0, "dd/mm/yyyy").unwrap();
        let got: Vec<(&str, &str)> = v.iter().map(|f| (&*f.spec.kind, &*f.spec.name)).collect();
        assert_eq!(got, [
            ("text", "Full name"), ("text", "Date of birth"), ("text", "E-mail"), ("signature", "Signature of member"), ("text", "Place"), ("check", "I agree to the rules"), ("check", "Send me news"), ("check", "Student"),
            ("text", "Postcode"), ("text", "Street"), ("text", "City"), ("text", "Shirt"), ("text", "Cap"),
        ]);
        let f = |n: &str| v.iter().find(|f| f.spec.name == n).unwrap();
        assert_eq!(f("Date of birth").spec.format, FieldFormat::Date { pattern: "dd/mm/yyyy".into() });
        assert!(f("E-mail").spec.required && !f("Place").spec.required);
        assert!(f("Postcode").spec.comb && f("Postcode").spec.max_len == Some(5) && close(f("Postcode").rect, r(120., 267., 80., 18.), 1.));
        assert!(close(f("I agree to the rules").rect, r(50., 232., 10., 10.), 1.));
        let line = f("E-mail").rect;
        assert!((line.y + line.h - 134.).abs() < 1.5 && line.h > 12. && (line.x - 110.).abs() < 2. && (line.w - 190.).abs() < 3., "{line:?}");
        assert!(f("Street").rect.h > 25. && f("Street").rect.y > 318.);
        assert!(close(f("Cap").rect, r(200., 412., 250., 20.), 1.5), "{:?}", f("Cap").rect);
        // Adding them works, and then there is nothing left to find.
        let made = d.add_fields(&v).unwrap();
        assert_eq!(made.len(), v.len());
        assert!(d.guess_fields(0, "").unwrap().is_empty());
        d.set_field(0, made[0].1, "Jane Example").unwrap();
        assert!(poppler_text(&d.to_bytes().unwrap()).contains("Jane Example"));
    }
}

/// Many forms have all labels in one column, and the places to write in another.
#[test]
fn finds_labels_in_a_column_of_their_own() {
    let mut c = String::from("0.5 w\n");
    c += &(text_at(60, 715, "First name:") + "170 712 m 330 712 l S\n" + &text_at(60, 685, "Last name:") + "170 682 m 330 682 l S 380 682 m 500 682 l S\n");
    for (i, t) in ["Quantity", "Price", "Total"].iter().enumerate() {
        let y = 530 - 25 * i as i32;
        c += &(text_at(60, y, t) + &format!("170 {} 80 18 re S\n", y - 6));
    }
    c += &(text_at(60, 440, "This sentence is much too long to say what belongs on the line beside it, is it not?") + "560 438 m 600 438 l S\n");
    let v = open(&one(&c, dictionary! {})).guess_fields(0, "").unwrap();
    // The second line of the same row has a place in between, so its label is not known.
    assert_eq!(v.iter().map(|f| &*f.spec.name).collect::<Vec<_>>(), ["First name", "Last name", "Quantity", "Price", "Total"]);
}

/// The fields of a real form are taken out, and most of them are found again.
#[test]
fn finds_the_fields_of_a_real_form() {
    let mut d = sample("form.pdf");
    let was: Vec<Designed> = d.design().unwrap().into_iter().filter(|f| f.page == 0).collect();
    let ids: Vec<At> = was.iter().map(|f| (f.page, f.id)).collect();
    d.delete_fields(&ids).unwrap();
    assert!(d.fields(0).unwrap().is_empty());
    let v = d.guess_fields(0, "").unwrap();
    let hit = |a: Rect, b: Rect| { let m = a.meet(b); m.w > 0.0 && m.h > 0.0 && m.w * m.h > 0.4 * (a.w * a.h).min(b.w * b.h) };
    let found = was.iter().filter(|f| v.iter().any(|g| hit(f.rect, g.rect))).count();
    let wrong: Vec<_> = v.iter().filter(|g| !was.iter().any(|f| hit(f.rect, g.rect))).map(|g| (&g.spec.kind, &g.spec.name, g.rect)).collect();
    d.add_fields(&v).unwrap();
    assert!(found * 10 >= was.len() * 8 && wrong.is_empty(), "{found} of {}, wrong: {wrong:?}", was.len());
}

//! The adding machine: exact sums, and tapes on pages.
mod kit;
use kit::*;
use TapeKey::*;

fn line(key: TapeKey, value: &str) -> TapeLine {
    TapeLine { key, value: value.into(), note: String::new() }
}
fn tape(lines: &[(TapeKey, &str)]) -> Tape {
    Tape { decimals: 2, lines: lines.iter().map(|l| line(l.0, l.1)).collect(), ..Tape::default() }
}
fn last(t: &Tape) -> String {
    let s = t.sums();
    assert!(s.iter().all(|s| s.fault.is_none()), "{s:?}");
    s.last().unwrap().sum.clone()
}

#[test]
fn sums_are_exact() {
    let t = |d: usize, l: &[(TapeKey, &str)]| last(&Tape { decimals: d, ..tape(l) });
    assert_eq!(t(8, &[(Plus, "0.1"), (Plus, "0.2")]), "0.30000000");
    assert_eq!(t(2, &[(Plus, "0.1"), (Plus, "0.2"), (Minus, "0.3"), (Times, "1000000000000")]), "0.00");
    assert_eq!(t(2, &[(Plus, "1.005")]), "1.01"); // binary numbers make 1.00 of it
    assert_eq!(t(2, &[(Minus, "1.005")]), "-1.01");
    assert_eq!(t(2, &[(Minus, "0.004")]), "0.00");
    assert_eq!(t(2, &[(Plus, "10"), (Divide, "3"), (Times, "3")]), "10.00");
    assert_eq!(t(0, &[(Plus, "2"), (Divide, "3")]), "1");
    assert_eq!(t(2, &[(Plus, "99999999999999999999.99"), (Plus, "0.01")]), "100,000,000,000,000,000,000.00");
    // A cent a thousand times over.
    let many: Vec<_> = (0..500).map(|_| (Plus, "0.01")).collect();
    assert_eq!(t(2, &many), "5.00");
}

#[test]
fn percent_subtotal_and_total() {
    let t = tape(&[(Plus, "1200"), (Plus, "10%"), (Subtotal, ""), (Minus, "5 %"), (Total, ""), (Plus, "50"), (Times, "20%"), (Divide, "50%"), (Total, "")]);
    let s = t.sums();
    assert_eq!(s.iter().map(|s| s.sum.as_str()).collect::<Vec<_>>(), ["1,200.00", "1,320.00", "1,320.00", "1,254.00", "1,254.00", "50.00", "10.00", "20.00", "20.00"]);
    assert_eq!(s.iter().map(|s| s.value.as_str()).collect::<Vec<_>>(), ["1,200.00", "10%", "1,320.00", "5%", "1,254.00", "50.00", "20%", "50%", "20.00"]);
    // An earlier line is corrected, and all that follows with it.
    let mut u = t.clone();
    u.lines[0].value = "1000".into();
    assert_eq!(u.sums()[4].sum, "1,045.00");
}

#[test]
fn numbers_are_read_as_people_write_them() {
    let read = |v: &str, comma: bool| Tape { comma, ..tape(&[(Plus, v)]) }.sums()[0].clone();
    for (v, comma, want) in [("1,234.5", false, "1,234.50"), ("1.234,5", true, "1.234,50"), ("1 234,567", true, "1.234,567"), ("1'234.50", false, "1,234.50"), (" 7 ", false, "7.00"), (".5", false, "0.50"), ("-3", false, "-3.00"), ("5.", false, "5.00"), ("1\u{a0}000", true, "1.000,00")] {
        assert_eq!((read(v, comma).value.as_str(), read(v, comma).fault), (want, None), "{v}");
    }
    // What could mean two numbers is asked about, and not guessed.
    for (v, comma) in [("1,5", false), ("1.5", true), ("1,23,456", false), ("1.2.3", false), ("abc", false), ("1e5", false), ("", false), ("%", false), (".", false), ("--1", false), (&"9".repeat(31), false), ("٣", false)] {
        assert!(read(v, comma).fault.is_some(), "{v}: {:?}", read(v, comma));
    }
    let s = tape(&[(Plus, "1"), (Divide, "0"), (Plus, "2")]).sums();
    assert!(s[1].fault.as_ref().unwrap().contains("divided by zero") && s[2] == TapeSum::default());
}

fn full() -> Tape {
    let mut t = tape(&[(Plus, "1200"), (Plus, "80.5"), (Subtotal, ""), (Plus, "10%"), (Total, "")]);
    t.title = "Costs of the shed".into();
    t.lines[0].note = "Wood – Größe 4".into();
    t.lines[1].note = "Nails".into();
    t
}

#[test]
fn a_tape_is_a_comment_on_every_page_shape() {
    for turn in [0, 90, 180, 270] {
        for crop in [false, true] {
            let what = format!("rotation {turn}, crop {crop}");
            let mut more = dictionary! { "Rotate" => turn };
            if crop {
                more.set("CropBox", ints(&[50, 60, 562, 700]));
            }
            let b = one(&text_at(100, 400, "Untouched words"), more);
            let mut d = open(&b);
            let at = d.add_tape(0, (120.0, 150.0), &full()).unwrap();
            assert!((at.x - 120.0).abs() < 0.01 && (at.y - 150.0).abs() < 0.01, "{what}: {at:?}");
            let made = d.to_bytes().unwrap();
            let mut e = open(&made);
            let all = e.annots(0).unwrap();
            assert!(all.len() == 1 && all[0].kind == "stamp" && all[0].variant == "tape" && close(all[0].rect, at, 0.1), "{what}: {all:?}");
            assert_eq!(all[0].contents.replace('\r', "\n"), "Costs of the shed\n+ 1,200.00  Wood – Größe 4\n+ 80.50  Nails\n= 1,280.50  Subtotal\n+ 10%\n= 1,408.55  Total");
            assert_eq!(e.tape(0, 0).unwrap(), full(), "{what}");
            // Both programs draw paper and ink there, and nothing around it.
            for (who, p) in [("engine", engine_pic(&mut e, 0)), ("poppler", poppler(&made, 0))] {
                // At one point per pixel, thin letters are rarely quite black.
                let ink = (0..at.w as usize * at.h as usize).filter(|i| p.at(at.x + (i % at.w as usize) as f32, at.y + (i / at.w as usize) as f32).iter().all(|v| *v < 140)).count();
                assert!((250..1500).contains(&ink), "{what}, {who}: {ink}");
                assert_eq!(p.at(at.x + 3.0, at.y + 3.0)[2] < 250, true, "{what}, {who}");
                assert_eq!(p.at(at.x - 4.0, at.y - 4.0), [255; 3], "{what}, {who}");
            }
            assert!(poppler_text(&made).contains("Untouched words"));
            // One step back, and one forward.
            d.undo().unwrap();
            assert!(d.annots(0).unwrap().is_empty(), "{what}");
            d.redo().unwrap();
            assert_eq!(d.tape(0, 0).unwrap(), full(), "{what}");
        }
    }
}

#[test]
fn a_tape_is_changed_after_reopening() {
    let mut d = open(&one("", dictionary! {}));
    d.author = "Kim Reader".into();
    let at = d.add_tape(0, (100.0, 100.0), &full()).unwrap();
    let mut e = open(&d.to_bytes().unwrap());
    // Twice as large, see-through, and then with another line.
    e.move_annot(0, 0, r(100.0, 100.0, at.w * 2.0, at.h * 2.0)).unwrap();
    e.set_looks(0, &[0], &Look { opacity: Some(0.5), ..Look::default() }).unwrap();
    let mut t = e.tape(0, 0).unwrap();
    t.lines[1].value = "100.50".into();
    t.lines.insert(2, line(Minus, "0.50"));
    let to = e.set_tape(0, 0, &t).unwrap();
    assert!(close(to, r(100.0, 100.0, at.w * 2.0, at.h * 2.0 + 28.0), 0.2), "{to:?} after {at:?}");
    let made = e.to_bytes().unwrap();
    let mut g = open(&made);
    let a = &g.annots(0).unwrap()[0];
    assert!(a.contents.contains("= 1,300.00  Subtotal") && a.contents.contains("= 1,430.00  Total") && a.author == "Kim Reader", "{a:?}");
    assert_eq!(g.tape(0, 0).unwrap(), t);
    let (p, q) = (engine_pic(&mut g, 0), poppler(&made, 0));
    for p in [p, q] {
        assert!(p.count(to, [128, 128, 128]) > 100 && p.count(to, [0, 0, 0]) == 0);
    }
    e.undo().unwrap();
    assert_eq!(e.tape(0, 0).unwrap(), full());
}

#[test]
fn tapes_that_cannot_be_made() {
    let mut d = open(&one("", dictionary! {}));
    let refuse = |d: &mut Doc, t: &Tape, why: &str| {
        let e = d.add_tape(0, (10.0, 10.0), t).unwrap_err().to_string();
        assert!(e.contains(why), "{e}");
        assert!(d.annots(0).unwrap().is_empty());
    };
    refuse(&mut d, &tape(&[]), "empty");
    refuse(&mut d, &tape(&[(Plus, "1"), (Times, "x")]), "Line 2");
    refuse(&mut d, &tape(&vec![(Plus, "1"); 501]), "500");
    refuse(&mut d, &tape(&vec![(Plus, "1"); 400]), "too long");
    // One that is a little too long gets smaller, one at the edge is moved in.
    let at = d.add_tape(0, (590.0, 700.0), &tape(&vec![(Plus, "1"); 80])).unwrap();
    assert!(at.x + at.w <= 612.0 && at.y >= 0.0 && at.y + at.h <= 792.0, "{at:?}");
    // Not a tape, and one whose lines were damaged.
    d.add_annot(0, &NewAnnot::Note { x: 10.0, y: 10.0, text: "x".into(), color: [255, 0, 0] }).unwrap();
    assert!(d.tape(0, 1).is_err() && d.set_tape(0, 1, &full()).is_err());
}

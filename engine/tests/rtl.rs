//! Paragraphs in Hebrew and Arabic: read in the right order, edited, and turned from one direction to the other.
mod kit;
use kit::*;

const FILES: [&str; 3] = ["rtl", "rtl-web", "rtl-quartz"];

fn file(name: &str) -> Doc {
    open(&std::fs::read(format!("{}/../tests-pdf/{name}.pdf", env!("CARGO_MANIFEST_DIR"))).unwrap())
}
fn texts(d: &mut Doc) -> Vec<String> {
    d.blocks(0).unwrap().into_iter().map(|b| b.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join(" ")).collect()
}
fn id(d: &mut Doc, start: &str) -> usize {
    let all = texts(d);
    all.iter().position(|t| t.starts_with(start)).unwrap_or_else(|| panic!("{start} in {all:#?}"))
}
/// The lines as the window sends them back, with one text changed.
fn lines(s: &Sheet, change: impl Fn(&str) -> String) -> Lines {
    let lines = s.lines.iter().map(|l| {
        let pieces = l.runs.iter().map(|r| {
            let new = change(&r.text);
            let same = new == r.text;
            Piece { text: new, at: same.then_some(r.at), like: Some(r.at), ..Piece::default() }
        });
        NewLine { x: l.x, y: l.y, rtl: Some(l.rtl), end: Some(l.x + l.w), pieces: pieces.collect(), ..NewLine::default() }
    });
    Lines { lines: lines.collect(), ..Lines::default() }
}

#[test]
fn reads_in_the_right_order() {
    for f in FILES {
        let mut d = file(f);
        let all = texts(&mut d);
        let has = |t: &str| assert!(all.iter().any(|a| a.contains(t)), "{f}: {t} in {all:#?}");
        has("שלום עולם, זהו משפט ראשון (בדיקה) עם מספר 1,250 ועם מילה Quillfold בתוך השורה. המשפט השני ארוך יותר וממשיך אל השורה הבאה");
        has("مرحبا بالعالم. هذه فقرة قصيرة باللغة العربية تمتد على أكثر من سطر واحد حتى نرى كيف تنكسر الأسطر");
        let i = id(&mut d, "שלום עולם,");
        let s = d.sheet(0, &[i], &[]).unwrap();
        assert!(s.lines.iter().all(|l| l.rtl) && s.align == "right", "{f}: {}", s.align);
        assert!(s.lines[..s.lines.len() - 1].iter().all(|l| l.soft), "{f}: its lines are one paragraph");
        assert_eq!(d.find(0..1, &Query { text: "ראשון (בדיקה)".into(), ..Query::default() }).unwrap().len(), 1, "{f}");
    }
    let mut d = file("rtl");
    let i = id(&mut d, "An English");
    assert_eq!(texts(&mut d)[i], "An English line with שלום עולם inside it.");
    assert!(!d.sheet(0, &[i], &[]).unwrap().lines[0].rtl);
    let mut d = file("rtl-web");
    let i = id(&mut d, "מה שכתוב");
    assert_eq!(d.sheet(0, &[i], &[]).unwrap().align, "both");
}

#[test]
fn edits_stay_in_place() {
    for f in FILES {
        for (start, from, to) in [("שלום עולם,", "זהו משפט", "זהו עוד משפט"), ("مرحبا", "هذه فقرة", "هذه هي فقرة")] {
            let mut d = file(f);
            let i = id(&mut d, start);
            let was = d.blocks(0).unwrap();
            let before = d.render(0, 2.0, None).unwrap();
            let s = d.sheet(0, &[i], &[]).unwrap();
            d.set_lines(0, &[i], &lines(&s, |t| t.replace(from, to))).unwrap();
            let all = texts(&mut d);
            assert!(all.iter().any(|t| t.contains(to)), "{f}: {all:#?}");
            assert_eq!(all.len(), was.len(), "{f}");
            let now = d.blocks(0).unwrap();
            let j = id(&mut d, start);
            let (a, b) = (&was[i].lines[0].rect, &now[j].lines[0].rect);
            assert!((a.x + a.w - b.x - b.w).abs() < 1.5 && (a.y - b.y).abs() < 1.5, "{f}: the line keeps its right edge: {a:?} {b:?}");
            // Nothing outside of its first line has changed.
            let after = d.render(0, 2.0, None).unwrap();
            let wide = after.0 as usize * 4;
            for (y, (p, q)) in after.2.chunks(wide).zip(before.2.chunks(wide)).enumerate() {
                let row = y as f32 / 2.0;
                assert!(p == q || row > a.y - 3.0 && row < a.y + a.h + 3.0, "{f}: something moved at {row}");
            }
            let poppler = read_with_poppler(&mut d);
            for w in to.split(' ') {
                assert!(poppler.contains(w), "{f}: {w} in {poppler}");
            }
            d.undo().unwrap();
            assert_eq!(texts(&mut d), was.iter().map(|b| b.lines.iter().map(|l| l.text.as_str()).collect::<Vec<_>>().join(" ")).collect::<Vec<_>>());
        }
    }
}
fn read_with_poppler(d: &mut Doc) -> String {
    poppler_text(&d.to_bytes().unwrap()).chars().filter(|c| !('\u{200e}'..='\u{202e}').contains(c)).collect()
}

#[test]
fn turns_the_direction_around() {
    let text = "Price: 12 euros (net).";
    let mut d = open(&one(&format!("BT /F1 12 Tf 72 700 Td ({}) Tj ET", text.replace('(', "\\(").replace(')', "\\)")), dictionary! {}));
    let s = d.sheet(0, &[0], &[]).unwrap();
    let mut l = lines(&s, |t| t.into());
    l.lines[0].rtl = Some(true);
    l.lines[0].note = Some(r#"{"b":7,"p":0,"i":0,"a":"right","d":"r","o":0,"l":0,"f":0,"k":1.2,"s":0}"#.into());
    d.set_lines(0, &[0], &l).unwrap();
    // The full stop now stands at the left end, and the text still reads the same.
    let s = d.sheet(0, &[0], &[]).unwrap();
    assert!(s.lines[0].rtl);
    assert_eq!(texts(&mut d), [text]);
    // Also in the saved file, opened again.
    let mut again = open(&d.to_bytes().unwrap());
    let r = again.sheet(0, &[0], &[]).unwrap();
    assert!(r.lines[0].rtl && r.lines[0].note == l.lines[0].note, "{:?}", r.lines[0].note);
    assert_eq!(texts(&mut again), [text]);
    let seen = read_with_poppler(&mut d);
    assert!(seen.trim_start().starts_with(['.', ')', '(']) || seen.contains(".("), "{seen}");
    let mut l = lines(&s, |t| t.into());
    l.lines[0].rtl = Some(false);
    d.set_lines(0, &[0], &l).unwrap();
    assert_eq!(texts(&mut d), [text]);
    assert!(read_with_poppler(&mut d).contains(text));
}

#[test]
fn new_text_and_signs() {
    for t in ["שלום עולם (כן) 12.5%", "بِسْمِ ٱللَّهِ الرحمن", "הַשָּׁלוֹם", "Hello שלום, friend", "مُحَمَّد", "سعر الكتاب 1,250 ريال (صافي)", "אָמַר לוֹ: \"כֵּן\""] {
        let mut d = open(&one("", dictionary! {}));
        d.add_text(0, 100.0, 100.0, None, t, &Restyle::default()).unwrap();
        assert_eq!(texts(&mut d), [t]);
        let s = d.sheet(0, &[0], &[]).unwrap();
        d.set_lines(0, &[0], &lines(&s, |t| t.replace(['ם', 'ن'], "ת"))).unwrap();
        assert_eq!(texts(&mut d), [t.replace(['ם', 'ن'], "ת")]);
    }
}

#[test]
fn replaces_words() {
    for f in FILES {
        let mut d = file(f);
        let n = d.replace(&Query { text: "ראשון".into(), ..Query::default() }, "שלישי", None).unwrap();
        assert_eq!(n, 1, "{f}");
        assert!(texts(&mut d).iter().any(|t| t.contains("זהו משפט שלישי (בדיקה) עם מספר 1,250")), "{f}: {:#?}", texts(&mut d));
    }
}

#[test]
fn the_window_gets_no_brackets_that_are_turned_already() {
    use base64::Engine as _;
    // The window turns brackets by itself. In the first two files the font has them turned, in the last one not.
    for (f, has) in [("rtl", false), ("rtl-web", false), ("rtl-quartz", true)] {
        let mut d = file(f);
        let i = id(&mut d, "שלום עולם,");
        let s = d.sheet(0, &[i], &[]).unwrap();
        assert!(!s.fonts.is_empty(), "{f}");
        let any = |c: char| {
            s.fonts.iter().any(|(_, data)| {
                let data = base64::prelude::BASE64_STANDARD.decode(data).unwrap();
                ttf_parser::Face::parse(&data, 0).unwrap().glyph_index(c).is_some()
            })
        };
        assert!(any('Q'), "{f}: other letters stay");
        assert_eq!(any('('), has, "{f}");
    }
}

/// Which letter a sign stands on, and where a word ends, is told from places that every font chooses in its own way.
#[test]
fn every_font_is_read_as_it_was_written() {
    // Letters of these stand on top of each other.
    let ornate = ["Al Tarikh", "Diwan", "Farah", "Farisi", "Mishafi", "Nastaliq", "Sana", "Waseem"];
    let (plain, signs) = (["السلام عليكم ورحمة الله", "لا إله، الكتاب 1,250", "שלום עולם (כן) 12.5%"], ["הַשָּׁלוֹם", "אָמַר לוֹ: \"כֵּן\"", "مُحَمَّد"]);
    let (mut n, mut bad) = (0, vec![]);
    for font in eng().fonts().families().into_iter().filter(|f| !ornate.iter().any(|o| f.contains(o))) {
        let common = ["Arial", "Times New Roman", "Tahoma", "Microsoft Sans Serif", "Segoe UI"].contains(&font.as_str());
        for t in plain.iter().chain(signs.iter().filter(|_| common)) {
            let mut d = open(&one("", dictionary! {}));
            d.add_text(0, 100.0, 100.0, None, t, &Restyle { family: Some(font.clone()), ..Default::default() }).unwrap();
            let got = texts(&mut d);
            if got != [*t] {
                bad.push(format!("{font}: {got:?} in place of {t:?}"));
            }
            n += common as usize;
        }
    }
    assert!(n >= 6, "none of the common fonts is here");
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

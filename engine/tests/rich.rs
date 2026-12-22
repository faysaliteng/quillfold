//! Paragraphs as styled pieces: what the window is told about them, and what it sends back.
mod kit;
use kit::*;

/// The paragraph as the window would send it back unchanged.
fn back(s: &Sheet) -> Lines {
    let piece = |r: &RunView| Piece { text: r.text.clone(), at: Some(r.at), ..Piece::default() };
    let lines = s.lines.iter().map(|l| NewLine { x: l.x, y: l.y, note: l.note.clone(), pieces: l.runs.iter().map(piece).collect(), ..NewLine::default() });
    Lines { lines: lines.collect(), ..Lines::default() }
}
fn sheet(d: &mut Doc, word: &str) -> Sheet {
    let id = find(d, 0, word).id;
    d.sheet(0, &[id], &[]).unwrap()
}
/// Splits the piece that holds `word`, and gives the word a new look.
fn restyle(l: &mut Lines, word: &str, style: Dress) {
    for line in &mut l.lines {
        let Some(i) = line.pieces.iter().position(|p| p.text.contains(word)) else { continue };
        let p = line.pieces.remove(i);
        let from = p.text.find(word).unwrap();
        let n = p.text[..from].chars().count();
        let at = p.at.unwrap();
        let cut = |text: &str, k: usize, style: Dress| Piece { text: text.into(), at: Some((at.0, at.1 + k)), style, like: None };
        let new = [cut(&p.text[..from], 0, p.style.clone()), cut(word, n, style), cut(&p.text[from + word.len()..], n + word.chars().count(), p.style.clone())];
        line.pieces.splice(i..i, new.into_iter().filter(|p| !p.text.is_empty()));
        return;
    }
    panic!("{word} is not on one line");
}
fn run<'a>(s: &'a Sheet, word: &str) -> &'a RunView {
    s.lines.iter().flat_map(|l| &l.runs).find(|r| r.text.contains(word)).unwrap_or_else(|| panic!("no {word} in {s:?}"))
}
fn text(s: &Sheet) -> String {
    s.lines.iter().map(|l| l.runs.iter().map(|r| r.text.as_str()).collect::<String>()).collect::<Vec<_>>().join("\n")
}
fn dress(f: impl FnOnce(&mut Dress)) -> Dress {
    let mut d = Dress::default();
    f(&mut d);
    d
}

#[test]
fn every_run_keeps_its_look() {
    let mut d = sample("report.pdf");
    let b = find(&mut d, 0, "important");
    let s = sheet(&mut d, "important");
    assert_eq!(text(&s), joined(&b));
    assert!(run(&s, "important").bold && !run(&s, "sentences").bold);
    let red = run(&s, "red words");
    assert!(red.color[0] > 180 && red.color[2] < 100, "{red:?}");
    for l in &s.lines {
        let end = l.runs.last().map(|r| r.x + r.w).unwrap();
        assert!((end - l.x - l.w).abs() < 0.05);
    }
    // The fonts for the window hold the letters of the paragraph, with the widths that the page uses.
    let r = run(&s, "important");
    let (_, data) = s.fonts.iter().find(|f| Some(&f.0) == r.font.as_ref()).unwrap();
    let data = base64::Engine::decode(&base64::prelude::BASE64_STANDARD, data).unwrap();
    let f = ttf_parser::Face::parse(&data, 0).unwrap();
    let wide: f32 = r.text.chars().map(|c| f.glyph_hor_advance(f.glyph_index(c).unwrap()).unwrap() as f32 / 2048.0 * r.size + r.ls + if c == ' ' { r.ws } else { 0.0 }).sum();
    assert!((wide - r.w).abs() < 0.3, "{wide} {}", r.w);
    // Fonts are sent once.
    let have: Vec<String> = s.fonts.iter().map(|f| f.0.clone()).collect();
    assert!(d.sheet(0, &[b.id], &have).unwrap().fonts.is_empty());
}

#[test]
fn sent_back_unchanged_nothing_changes() {
    for (file, word) in [("report.pdf", "important"), ("report.pdf", "একটি"), ("form.pdf", "Cat. No.")] {
        let mut d = sample(file);
        let before = d.render(0, 2.0, None).unwrap();
        let s = sheet(&mut d, word);
        d.set_lines(0, &[s.id], &back(&s)).unwrap();
        assert!(before == d.render(0, 2.0, None).unwrap(), "{file} {word}");
    }
}

#[test]
fn one_word_becomes_bold_and_blue() {
    let mut d = sample("report.pdf");
    let s = sheet(&mut d, "important");
    let mut l = back(&s);
    restyle(&mut l, "several", dress(|d| {
        d.basic.bold = Some(true);
        d.basic.color = Some([0, 0, 255]);
    }));
    d.set_lines(0, &[s.id], &l).unwrap();
    let mut d = round(&mut d);
    let n = sheet(&mut d, "important");
    assert_eq!(text(&n), text(&s));
    let w = run(&n, "several");
    assert!(w.text.trim() == "several" && w.bold && w.color == [0, 0, 255, 255], "{w:?}");
    assert!(run(&n, "important").bold && run(&n, "red words").color == run(&s, "red words").color && !run(&n, "sentences").bold);
    assert!(poppler_text(&d.to_bytes().unwrap()).contains("several sentences"));
    // Words before it have not moved.
    let (a, b) = (run(&s, "important"), run(&n, "important"));
    assert!((a.x - b.x).abs() < 0.02 && a.font.is_some() && a.family == b.family);
}

#[test]
fn typed_letters_take_the_look_of_their_neighbours() {
    let mut d = sample("report.pdf");
    let s = sheet(&mut d, "important");
    let mut l = back(&s);
    let r = run(&s, "red words").clone();
    let i = l.lines[r.at.0].pieces.iter().position(|p| p.at == Some(r.at)).unwrap();
    l.lines[r.at.0].pieces.insert(i, Piece { text: "worse ".into(), like: Some(r.at), ..Piece::default() });
    l.lines[r.at.0].x = 5.0;
    d.set_lines(0, &[s.id], &l).unwrap();
    let n = sheet(&mut round(&mut d), "worse");
    assert_eq!(run(&n, "worse").color, r.color);
    assert!((n.lines[r.at.0].x - 5.0).abs() < 0.1);
}

#[test]
fn lines_under_and_through_words() {
    let mut d = sample("report.pdf");
    let s = sheet(&mut d, "important");
    let mut l = back(&s);
    restyle(&mut l, "several", dress(|d| d.under = Some(true)));
    restyle(&mut l, "sentences", dress(|d| {
        d.strike = Some(true);
        d.basic.color = Some([200, 0, 0]);
    }));
    d.set_lines(0, &[s.id], &l).unwrap();
    let mut d = round(&mut d);
    let n = sheet(&mut d, "important");
    let (a, b) = (run(&n, "several"), run(&n, "sentences"));
    assert!(a.text.trim() == "several" && a.under.is_some() && a.strike.is_none(), "{a:?}");
    assert!(b.strike.unwrap().color == [200, 0, 0, 255] && b.under.is_none());
    // Another edit on the same line takes the lines along, and does not leave old ones behind.
    let mut l = back(&n);
    let at = a.at;
    l.lines[at.0].pieces.insert(0, Piece { text: "Now ".into(), like: Some((at.0, 0)), ..Piece::default() });
    let count = |d: &mut Doc| d.objects(0).unwrap().iter().filter(|o| o.kind == "path").count();
    let had = count(&mut d);
    d.set_lines(0, &[n.id], &l).unwrap();
    assert_eq!(count(&mut d), had);
    let m = sheet(&mut d, "important");
    let c = run(&m, "several");
    assert!(c.under.is_some() && c.text.trim() == "several" && c.x > a.x + 5.0);
    // Taken off again.
    let mut l = back(&m);
    for p in l.lines.iter_mut().flat_map(|l| &mut l.pieces).filter(|p| p.text.contains("several")) {
        p.style.under = Some(false);
    }
    d.set_lines(0, &[m.id], &l).unwrap();
    assert!(run(&sheet(&mut d, "important"), "several").under.is_none());
    assert_eq!(count(&mut d), had - 1);
}

#[test]
fn raised_wide_and_spaced_letters() {
    let mut d = sample("report.pdf");
    let s = sheet(&mut d, "important");
    let mut l = back(&s);
    restyle(&mut l, "several", dress(|d| {
        d.rise = Some(0.33);
        d.basic.size = Some(6.0);
    }));
    restyle(&mut l, "important", dress(|d| d.wide = Some(1.5)));
    restyle(&mut l, "paragraph", dress(|d| d.track = Some(2.0)));
    d.set_lines(0, &[s.id], &l).unwrap();
    let n = sheet(&mut round(&mut d), "important");
    let r = run(&n, "several");
    assert!((r.rise - 0.33).abs() < 0.02 && (r.size - 6.0).abs() < 0.05, "{r:?}");
    let w = run(&n, "important");
    assert!((w.wide - 1.5).abs() < 0.01, "{w:?}");
    let t = n.lines.iter().flat_map(|l| &l.runs).find(|r| r.text.contains("paragraph")).unwrap();
    assert!(t.ls > 1.5, "{t:?}");
    assert_eq!(text(&n), text(&s));
}

#[test]
fn a_box_with_notes_stays_together() {
    let mut d = sample("report.pdf");
    let note = |p: u32| Some(format!("{{\"b\":77,\"p\":{p},\"a\":\"center\"}}"));
    let like = Dress { basic: Restyle { family: Some("Arial".into()), size: Some(11.0), ..Restyle::default() }, ..Dress::default() };
    let word = |t: &str| Piece { text: t.into(), style: like.clone(), ..Piece::default() };
    let line = |x: f32, y: f32, p: u32, t: &str| NewLine { x, y, note: note(p), pieces: vec![word(t)], ..NewLine::default() };
    let mut lines = vec![line(20.0, 0.0, 0, "First thing"), line(35.0, 60.0, 1, "Second one"), line(20.0, 74.0, 1, "goes on")];
    lines[0].mark = vec![word("•")];
    lines[0].mark_x = 2.0;
    d.set_lines(0, &[], &Lines { origin: Some((100.0, 500.0)), lines, ..Lines::default() }).unwrap();
    let mut d = round(&mut d);
    let s = sheet(&mut d, "First thing");
    assert_eq!(text(&s), "First thing\nSecond one\ngoes on");
    assert_eq!(s.lines[0].mark[0].text, "•");
    assert!((s.lines[0].mark[0].x + 18.0).abs() < 0.1, "{:?}", s.lines[0]);
    assert_eq!(s.lines[2].note, note(1));
    assert!((s.origin.0 - 120.0).abs() < 0.1 && (s.origin.1 - 500.0).abs() < 0.1, "{:?}", s.origin);
    // Gone with its bullet.
    d.set_lines(0, &[s.id], &Lines::default()).unwrap();
    let t = d.text(0).unwrap();
    assert!(!t.contains("First") && !poppler_text(&d.to_bytes().unwrap()).contains('•'));
}

#[test]
fn a_paragraph_can_be_turned_and_turned_back() {
    let mut d = sample("report.pdf");
    let s = sheet(&mut d, "important");
    let mid = (s.rect.x + s.rect.w / 2.0, s.rect.y + s.rect.h / 2.0);
    let turn = |d: &mut Doc, s: &Sheet, a: f32| d.set_lines(0, &[s.id], &Lines { turn: a, about: Some(mid), ..back(s) }).unwrap();
    turn(&mut d, &s, 30.0);
    let mut d = round(&mut d);
    let n = sheet(&mut d, "important");
    assert!((n.angle - 30.0).abs() < 0.2, "{}", n.angle);
    assert_eq!(text(&n), text(&s));
    turn(&mut d, &n, -30.0);
    let e = sheet(&mut d, "important");
    assert!(e.angle.abs() < 0.2 && close(e.rect, s.rect, 1.5), "{:?} {:?}", e.rect, s.rect);
}

#[test]
fn the_page_can_be_drawn_without_a_paragraph() {
    let mut d = sample("report.pdf");
    let before = d.render(0, 1.0, None).unwrap();
    let b = find(&mut d, 0, "important");
    let (w, h, px) = d.render_without(0, &[b.id], 1.0, None).unwrap();
    let p = Pic { w: w as _, h: h as _, px: px.chunks_exact(4).flat_map(|c| [c[0], c[1], c[2]]).collect() };
    assert_eq!(p.count(b.rect, [255; 3]), engine_pic(&mut open(&one("", dictionary! {})), 0).count(b.rect, [255; 3]));
    assert!(before == d.render(0, 1.0, None).unwrap());
}

#[test]
fn fonts_can_be_made_wider_for_the_window() {
    let mut d = sample("report.pdf");
    let id = find(&mut d, 0, "important").id;
    let width = |data: &str| {
        let b = base64::Engine::decode(&base64::prelude::BASE64_STANDARD, data).unwrap();
        let f = ttf_parser::Face::parse(&b, 0).unwrap();
        f.glyph_hor_advance(f.glyph_index('a').unwrap()).unwrap() as f32
    };
    let own = [1.0, 2.0].map(|w| width(&d.wide_font(0, Some((id, 0, 0)), &Restyle::default(), w).unwrap().1));
    let other = [1.0, 0.5].map(|w| width(&d.wide_font(0, None, &Restyle { family: Some("Arial".into()), ..Restyle::default() }, w).unwrap().1));
    assert!((own[1] / own[0] - 2.0).abs() < 0.01 && (other[1] / other[0] - 0.5).abs() < 0.01, "{own:?} {other:?}");
}

#[test]
fn a_ragged_paragraph_is_not_taken_for_a_justified_one() {
    let mut d = sample("report.pdf");
    assert_eq!(sheet(&mut d, "important").align, "left");
    assert_eq!(sheet(&mut d, "Justified").align, "both");
}

#[test]
fn letters_set_wide_or_tight_stay_words() {
    for (track, space, wide) in [(1.5, None, false), (12.0, None, true), (-1.2, None, false), (0.0, Some(-20.0), false)] {
        let mut d = sample("report.pdf");
        let s = sheet(&mut d, "important");
        let mut l = back(&s);
        for line in &mut l.lines {
            line.note = Some(format!(r#"{{"b":7,"p":0{}}}"#, if wide { r#","t":1"# } else { "" }));
            for p in &mut line.pieces {
                (p.style.track, p.style.space) = (Some(track), space);
            }
        }
        d.set_lines(0, &[s.id], &l).unwrap();
        let mut d = round(&mut d);
        let n = sheet(&mut d, "important");
        assert_eq!(text(&n), text(&s), "{track} {space:?}");
        let r = run(&n, "sentences");
        assert!((r.ls - track).abs() < 0.1, "{track}: {r:?}");
        if space.is_none() && track > 0.0 {
            assert!(r.ws.abs() < 1.5, "{track}: {r:?}");
        }
    }
}

#[test]
fn lines_written_close_together_stay_apart() {
    let mut d = sample("form.pdf");
    let s = sheet(&mut d, "entity/individual. An");
    let mut l = back(&s);
    restyle(&mut l, "entry", dress(|d| d.basic.size = Some(30.0)));
    for (i, line) in l.lines.iter_mut().enumerate() {
        line.note = Some(format!(r#"{{"b":7,"p":0,"i":{i}}}"#));
    }
    d.set_lines(0, &[s.id], &l).unwrap();
    let mut d = round(&mut d);
    let n = sheet(&mut d, "entity/individual. An");
    assert_eq!(text(&n), text(&s));
}

#[test]
fn new_fonts_have_their_name_and_say_that_they_are_a_part() {
    for family in ["Helvetica", "Arial", "Courier New"] {
        let mut d = sample("report.pdf");
        let s = sheet(&mut d, "important");
        let mut l = back(&s);
        restyle(&mut l, "several", dress(|d| d.basic.family = Some(family.into())));
        d.set_lines(0, &[s.id], &l).unwrap();
        let file = load(&d.to_bytes().unwrap());
        let names: Vec<String> = file.objects.values().filter_map(|o| o.as_dict().ok()?.get(b"BaseFont").ok()?.as_name().ok()).map(|n| String::from_utf8_lossy(n).into_owned()).collect();
        let want = family.replace(' ', "");
        assert!(names.iter().any(|n| n.get(6..7) == Some("+") && n.contains(&want)) && !names.iter().any(|n| n.contains("Untitled")), "{family}: {names:?}");
        assert!(run(&sheet(&mut round(&mut d), "several"), "several").text.trim() == "several");
    }
}

#[test]
fn letters_as_tall_as_the_page_do_not_hide_the_others() {
    let mut d = sample("report.pdf");
    let id = find(&mut d, 0, "about our").id;
    let s = d.sheet(0, &[id], &[]).unwrap();
    // One huge letter for each line, as there is no room for more.
    let mut l = back(&s);
    let line = l.lines.remove(0);
    let (mut pieces, mut y) = (vec![], 390.4);
    let mut lines = vec![];
    for p in line.pieces {
        let at = p.at.unwrap();
        for (k, c) in p.text.chars().enumerate() {
            let i = at.1 + k;
            let big = (31..40).contains(&i);
            if big && i > 31 && c != ' ' {
                lines.push(NewLine { y, pieces: std::mem::take(&mut pieces), ..NewLine::default() });
                y += 593.75;
            }
            pieces.push(Piece { text: c.into(), at: Some((at.0, i)), style: dress(|d| d.basic.size = big.then_some(500.0)), ..Piece::default() });
        }
    }
    lines.push(NewLine { y, pieces, ..NewLine::default() });
    lines.extend(l.lines.into_iter().map(|l| NewLine { y: l.y + y, ..l }));
    let before = d.text(0).unwrap();
    d.set_lines(0, &[id], &Lines { lines, ..Lines::default() }).unwrap();
    let count = |t: &str| t.chars().filter(|c| c.is_alphabetic()).count();
    assert_eq!(count(&d.text(0).unwrap()), count(&before));
}

#[test]
fn letters_that_lean_over_the_next_one_keep_their_width() {
    let mut d = sample("garden.pdf");
    let s = sheet(&mut d, "northern beds");
    let r = run(&s, "middle");
    assert!(r.text == "the middle of May" && r.ls.abs() < 0.01 && r.ws.abs() < 0.05, "{:?} {} {}", r.text, r.ls, r.ws);
    // New words are as wide as the font says: 3407.7 thousandths of the size for " of May".
    let mut l = back(&s);
    let p = l.lines.iter_mut().flat_map(|l| &mut l.pieces).find(|p| p.text.contains("middle")).unwrap();
    p.text = "the middle of May of May".into();
    let id = find(&mut d, 0, "northern beds").id;
    d.set_lines(0, &[id], &l).unwrap();
    let s = sheet(&mut d, "northern beds");
    let r = run(&s, "middle");
    assert!((r.w - (8114.4 + 3407.7) * 0.01125).abs() < 0.3, "{:?} {}", r.text, r.w);
}

#[test]
fn other_programs_read_words_whose_letters_have_several_parts() {
    for t in ["Total মোট 25 টাকা", "বাংলা ভাষায় লেখা", "কৌশল", "हिन्दी में"] {
        let mut d = open(&one("", dictionary! {}));
        d.add_text(0, 100.0, 100.0, None, t, &Restyle::default()).unwrap();
        let seen = poppler_text(&d.to_bytes().unwrap());
        // This tool widens blanks to keep the layout, so the words are compared.
        assert_eq!(seen.split_whitespace().collect::<Vec<_>>().join(" "), t);
        // Line by line too: every word has its height.
        let raw = tool("pdftotext", &["-raw"], &d.to_bytes().unwrap(), &["-"]);
        assert_eq!(String::from_utf8_lossy(&raw).trim(), t);
        // And it can be changed again.
        let b = d.blocks(0).unwrap();
        assert_eq!(b[0].lines[0].text, t);
        let r = b[0].lines[0].rect;
        assert!(r.w > 20.0 && r.w < 200.0, "{r:?}");
        let first = t.split(' ').next().unwrap();
        d.replace(&Query { text: first.into(), ..Query::default() }, "abc", None).unwrap();
        assert_eq!(d.blocks(0).unwrap()[0].lines[0].text, t.replacen(first, "abc", 1));
    }
}

#[test]
fn a_report_says_its_words_as_a_whole() {
    let t = "Total মোট 25 টাকা";
    let pdf = remarks_report(eng(), t, &[], Format::Pdf).unwrap();
    let raw = String::from_utf8(tool("pdftotext", &["-raw"], &pdf, &["-"])).unwrap();
    assert!(raw.lines().next().is_some_and(|l| l.contains(t)), "{raw}");
}

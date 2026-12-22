mod common;
use common::*;
use engine::*;

fn plain() -> Restyle {
    Restyle::default()
}
/// Edits the block that holds `find`, and returns the reopened document.
fn edit(d: &mut Doc, page: usize, find_: &str, with: &str) -> Doc {
    let b = find(d, page, find_);
    d.edit_block(page, b.id, &joined(&b).replacen(find_, with, 1), &plain()).unwrap();
    round(d)
}
fn other_text(d: &mut Doc, page: usize, not: &[&str]) -> Vec<String> {
    d.blocks(page).unwrap().iter().map(joined).filter(|t| !not.iter().any(|n| t.contains(n))).collect()
}

#[test]
fn reads_paragraphs_and_cells() {
    let mut d = sample("report.pdf");
    let b = find(&mut d, 0, "important");
    assert_eq!(b.lines.len(), 3);
    assert_eq!(joined(&find(&mut d, 0, "$12.50")), "$12.50");
    assert_eq!(joined(&find(&mut d, 0, "একটি")), "বাংলা ভাষায় লেখা একটি বাক্য।");
}

#[test]
fn an_edit_wraps_the_paragraph_and_leaves_the_rest() {
    let mut d = sample("report.pdf");
    let rest = other_text(&mut d, 0, &["important"]);
    let mut d = edit(&mut d, 0, "several sentences", "many short and QUIZZICAL sentences");
    let b = find(&mut d, 0, "QUIZZICAL");
    assert_eq!(joined(&b).replace('\n', " "), "This is an important paragraph about our results. It contains many short and QUIZZICAL sentences so that the text wraps onto more than one line, and it includes italic words and red words to check that styles survive an edit.");
    assert_eq!(b.lines.len(), 3);
    assert_eq!(other_text(&mut d, 0, &["important"]), rest);
}

#[test]
fn an_unchanged_edit_changes_nothing() {
    let mut d = sample("report.pdf");
    let before = d.render(0, 2.0, None).unwrap();
    let b = find(&mut d, 0, "important");
    d.edit_block(0, b.id, &joined(&b), &plain()).unwrap();
    assert!(before == d.render(0, 2.0, None).unwrap());
}

#[test]
fn many_edits_in_a_row_stay_clean() {
    let mut d = sample("report.pdf");
    let words = ["one", "two words", "x", "seventeen", "a much longer piece of text than there was before", "end"];
    let mut now = "several".to_owned();
    for w in words {
        let b = find(&mut d, 0, "important");
        let t = joined(&b).replace('\n', " ").replacen(&now, w, 1);
        d.edit_block(0, b.id, &t, &plain()).unwrap();
        now = w.into();
    }
    let mut d = round(&mut d);
    let t = joined(&find(&mut d, 0, "important")).replace('\n', " ");
    assert!(t.contains("It contains end sentences so that"), "{t}");
    for _ in words {
        assert!(d.info().undo.is_none());
    }
}

#[test]
fn bengali_can_be_edited() {
    let mut d = sample("report.pdf");
    let mut d = edit(&mut d, 0, "একটি", "আরেকটি সুন্দর");
    assert_eq!(joined(&find(&mut d, 0, "সুন্দর")), "বাংলা ভাষায় লেখা আরেকটি সুন্দর বাক্য।");
    let mut d = edit(&mut d, 0, "সুন্দর", "ছোট");
    assert_eq!(joined(&find(&mut d, 0, "ছোট")), "বাংলা ভাষায় লেখা আরেকটি ছোট বাক্য।");
}

/// Other programs find what was typed: no filler characters between the letters of a word.
#[test]
fn typed_bengali_can_be_searched_elsewhere() {
    let mut d = sample("report.pdf");
    d.add_text(0, 72.0, 500.0, None, "আমার বাংলা ভাষা", &plain()).unwrap();
    let f = root().join("tmp/typed-bengali.pdf");
    std::fs::create_dir_all(root().join("tmp")).unwrap();
    std::fs::write(&f, d.to_bytes().unwrap()).unwrap();
    let o = std::process::Command::new("pdftotext").arg(&f).arg("-").output().unwrap();
    let t = String::from_utf8_lossy(&o.stdout).into_owned();
    assert!(t.contains("আমার বাংলা ভাষা"), "{t:?}");
}

#[test]
fn many_scripts_can_be_typed() {
    for t in ["Ünïcödé Привет Ελλάδα", "日本語のテキスト", "한국어 텍스트", "नमस्ते दुनिया", "Tiếng Việt €50 – “ok”"] {
        let mut d = sample("report.pdf");
        d.add_text(0, 100.0, 400.0, None, t, &plain()).unwrap();
        let mut d = round(&mut d);
        let got: String = d.text(0).unwrap().chars().filter(|c| !c.is_whitespace()).collect();
        let want: String = t.chars().filter(|c| !c.is_whitespace()).collect();
        assert!(got.contains(&want), "{t}: {got}");
    }
}

#[test]
fn restyles_and_deletes() {
    let mut d = sample("report.pdf");
    let b = find(&mut d, 0, "Quarterly");
    let s = Restyle { size: Some(18.0), color: Some([0, 90, 200]), bold: Some(false), italic: Some(true), family: Some("Times New Roman".into()) };
    d.edit_block(0, b.id, "Yearly Report", &s).unwrap();
    let mut d = round(&mut d);
    let b = find(&mut d, 0, "Yearly");
    assert_eq!((b.size.round(), b.color, b.bold, b.italic, b.family.as_str()), (18.0, [0, 90, 200], false, true, "Times New Roman"));
    d.delete_block(0, b.id).unwrap();
    let mut d = round(&mut d);
    assert!(!d.text(0).unwrap().contains("Yearly"));
    assert!(d.text(0).unwrap().contains("important"));
}

#[test]
fn moves_text_exactly() {
    for (file, word) in [("report.pdf", "important"), ("report.pdf", "একটি"), ("form.pdf", "Cat. No.")] {
        let mut d = sample(file);
        let a = find(&mut d, 0, word);
        d.move_block(0, a.id, 13.0, 21.0).unwrap();
        let mut d = round(&mut d);
        let b = find(&mut d, 0, word);
        assert_eq!(joined(&a), joined(&b));
        assert!((b.rect.x - a.rect.x - 13.0).abs() < 0.1 && (b.rect.y - a.rect.y - 21.0).abs() < 0.1, "{:?} {:?}", a.rect, b.rect);
    }
}

#[test]
fn undo_and_redo() {
    let mut d = sample("report.pdf");
    let first = d.render(0, 1.0, None).unwrap();
    let b = find(&mut d, 0, "Quarterly");
    d.edit_block(0, b.id, "Changed", &plain()).unwrap();
    let second = d.render(0, 1.0, None).unwrap();
    assert!(first != second && d.dirty());
    assert!(d.undo().unwrap() && first == d.render(0, 1.0, None).unwrap() && !d.dirty());
    assert!(d.redo().unwrap() && second == d.render(0, 1.0, None).unwrap() && d.dirty());
    assert!(!d.redo().unwrap());
}

#[test]
fn replaces_everywhere() {
    let mut d = sample("report.pdf");
    assert_eq!(d.replace_all("edit", "change").unwrap(), 3);
    let mut d = round(&mut d);
    let t = d.text(0).unwrap();
    assert!(!t.contains("edit") && t.contains("The changeor"), "{t}");
}

#[test]
fn replaces_capital_and_small_letters_alike() {
    let mut d = sample("report.pdf");
    let word = d.text(0).unwrap().split_whitespace().find(|w| w.len() > 5 && w.is_ascii()).unwrap().to_owned();
    assert_eq!(d.replace_all("no such words here", "x").unwrap(), 0);
    assert!(d.info().undo.is_none(), "nothing to undo if nothing changed");
    assert!(d.replace_all(&word.to_uppercase(), "Swapped").unwrap() > 0);
    assert!(round(&mut d).text(0).unwrap().contains("Swapped"));
}

#[test]
fn works_on_rotated_pages() {
    for turn in 1..4 {
        let mut d = sample("report.pdf");
        d.rotate_pages(&[0], turn).unwrap();
        let mut d = edit(&mut d, 0, "Quarterly", "Very Quarterly");
        d.add_text(0, 200.0, 300.0, None, "Upright words", &plain()).unwrap();
        let mut d = round(&mut d);
        assert_eq!(joined(&find(&mut d, 0, "Quarterly")), "Very Quarterly Report");
        let b = find(&mut d, 0, "Upright");
        assert!(b.angle.abs() < 0.5 && (b.rect.x - 200.0).abs() < 1.0 && (b.rect.y - 300.0).abs() < 5.0, "{b:?}");
    }
}

/// Edits every paragraph on the form's first page, one by one. None may be damaged or refused.
#[test]
fn every_paragraph_of_a_form_can_be_edited() {
    let mut d = sample("form.pdf");
    let n = d.blocks(0).unwrap().len();
    assert!(n > 40);
    let mut bad = vec![];
    for id in 0..n {
        let b = d.blocks(0).unwrap()[id].clone();
        let t = joined(&b);
        // A longer first word makes every line wrap again.
        let new = t.replacen(' ', "zz ", 1) + "z";
        match d.edit_block(0, id, &new, &plain()) {
            Ok(()) => {
                d.undo().unwrap();
            }
            Err(e) => bad.push(format!("{t:?}: {e}")),
        }
    }
    assert!(bad.is_empty(), "{} of {n} refused:\n{}", bad.len(), bad.join("\n"));
}

/// Some fonts have several codes for one character, of which only one draws it. Needs a LaTeX file with this
/// problem, which cannot be shipped with the tests: put any paper with "state-of-the-art" on page 1 there.
#[test]
fn edited_latex_text_keeps_its_hyphens() {
    let path = root().join("tmp/latex.pdf");
    if !path.exists() {
        return eprintln!("skipped: {} is missing", path.display());
    }
    let mut d = eng().open(&path, None).unwrap();
    let mut d = edit(&mut d, 0, "dominant", "very dominant");
    let hit = d.search("state-of-the-art").unwrap()[0].clone();
    let (_, r) = (hit.page, hit.rects[0]);
    // The middle of the letters' height: a hyphen is dark over its whole width there.
    let (w, h, px) = d.render(0, 4.0, Some(((r.x * 4.0) as i32, (r.y * 4.0) as i32, (r.w * 4.0) as i32, (r.h * 4.0) as i32))).unwrap();
    let dark = |x: u32, y: u32| px[((y * w + x) * 4) as usize] < 140;
    let columns: Vec<Vec<u32>> = (0..w).map(|x| (0..h).filter(|&y| dark(x, y)).collect()).collect();
    // A hyphen is a run of columns with a few dark points at the same low height and nothing else.
    let bar = |c: &Vec<u32>| !c.is_empty() && c.len() <= 5 && c[0] as f32 > h as f32 * 0.4 && (c[c.len() - 1] as f32) < h as f32 * 0.85;
    let runs = columns.chunk_by(|a, b| bar(a) == bar(b)).filter(|r| bar(&r[0]) && r.len() >= 5).count();
    assert!(runs >= 3, "{runs} hyphens are drawn");
}

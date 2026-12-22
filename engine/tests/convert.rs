//! Pages into other kinds of files, files of other kinds into pages, new documents, and the check of a file.
mod kit;
use kit::*;
use std::collections::HashMap;
use std::io::{Cursor, Read};
use std::path::PathBuf;

const MD: &str = "# Garden handbook\n\nThis is **bold** and *slanted* text with a [link](https://example.com/a).\n\n\
## Tools\n\n- Fork\n- Spade\n  - Small spade\n\n1. First step\n2. Second step\n\n\
| Tool | Price |\n|---|---:|\n| Fork | 18.50 |\n| Can | 9.99 |\n| Rake | 1204 |\n\n```\nlet a = 1;\n    let b = 2;\n```\n\n> Water early.\n";

fn paper() -> Paper {
    Paper::default()
}
fn set(kind: Source, text: &str) -> Doc {
    eng().typeset(kind, text, None, &paper()).unwrap()
}
/// A folder of its own for a test.
struct Tmp(PathBuf);
impl Tmp {
    fn new(name: &str) -> Tmp {
        let p = root().join("tmp/t").join(format!("{name}-{}", std::process::id()));
        std::fs::create_dir_all(&p).unwrap();
        Tmp(p)
    }
}
impl Drop for Tmp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
fn export(d: &mut Doc, ending: &str) -> anyhow::Result<(Vec<u8>, Written)> {
    let t = Tmp::new(ending);
    let path = t.0.join(format!("out.{ending}"));
    let to = SaveAs::from_ending(ending).unwrap();
    let leaves = (0..d.page_count()).map(|i| d.export_page(i, to)).collect::<anyhow::Result<Vec<_>>>()?;
    let w = export_write(leaves, to, &path, "Test")?;
    Ok((std::fs::read(&path)?, w))
}
fn text(d: &mut Doc, ending: &str) -> String {
    String::from_utf8(export(d, ending).unwrap().0).unwrap()
}
/// The parts of an Office file.
fn parts(b: Vec<u8>) -> HashMap<String, String> {
    let mut z = zip::ZipArchive::new(Cursor::new(b)).unwrap();
    (0..z.len())
        .map(|i| {
            let mut f = z.by_index(i).unwrap();
            let mut b = vec![];
            f.read_to_end(&mut b).unwrap();
            (f.name().unwrap().into_owned(), String::from_utf8_lossy(&b).into_owned())
        })
        .collect()
}
fn words(s: &str) -> Vec<&str> {
    s.split_whitespace().collect()
}

#[test]
fn markdown_becomes_pages_with_links_and_bookmarks() {
    let mut d = set(Source::Markdown, MD);
    let b = d.to_bytes().unwrap();
    let t = poppler_text(&b);
    for part in ["Garden handbook", "This is bold and slanted text with a link.", "• Fork", "– Small spade", "2. Second step", "1204", "let b = 2;", "Water early."] {
        assert!(words(&t).join(" ").contains(part), "{part} is missing in {t}");
    }
    let f = Document::load_mem(&b).unwrap();
    let uris: Vec<_> = f.objects.values().filter_map(|o| o.as_dict().ok()?.get(b"A").ok()?.as_dict().ok()?.get(b"URI").ok()?.as_str().ok()).collect();
    assert_eq!(uris, [b"https://example.com/a"]);
    let titles = f.objects.values().filter(|o| o.as_dict().is_ok_and(|d| d.has(b"Dest") && d.has(b"Title"))).count();
    assert_eq!(titles, 2);
    let info = String::from_utf8(tool("pdfinfo", &[], &b, &[])).unwrap();
    assert!(info.contains("Garden handbook") && info.contains("A4"), "{info}");
}

#[test]
fn text_keeps_its_lines_and_signs() {
    let s = "First line\n    indented\n\nPrice: 5 € – “ok”\nবাংলা ভাষা, Кириллица, 日本語";
    let mut d = set(Source::Text, s);
    let t = d.text(0).unwrap();
    for l in ["First line", "indented", "Price: 5 € – “ok”", "Кириллица", "日本語", "বাংলা"] {
        assert!(t.contains(l), "{l} is missing in {t}");
    }
    // Four blanks stand in front of the second line.
    let x = |d: &mut Doc, w: &str| d.search(w).unwrap()[0].rects[0].x;
    assert!(x(&mut d, "indented") > x(&mut d, "First") + 8.0);
}

#[test]
fn long_texts_are_broken_and_numbered() {
    let line = "words that fill a line of the page until it is full and has to go on in the next one ";
    let mut d = set(Source::Text, &format!("{}\n{}", (0..90).map(|i| format!("{i} {line}\n")).collect::<String>(), "q".repeat(3000)));
    let n = d.page_count();
    assert!(n >= 3, "{n}");
    for i in 0..n {
        let (w, h) = d.info().pages[i];
        for b in d.blocks(i).unwrap() {
            for l in &b.lines {
                assert!(l.rect.x > 50.0 && l.rect.x + l.rect.w < w - 50.0 && l.rect.y > 50.0 && l.rect.y + l.rect.h < h - 20.0, "{:?} on page {i}", l.rect);
            }
        }
        assert!(d.text(i).unwrap().trim().ends_with(&(i + 1).to_string()));
    }
    let all: String = (0..n).map(|i| d.text(i).unwrap()).collect();
    assert_eq!(all.matches('q').count(), 3000);
    let mut plain = eng().typeset(Source::Text, &line.repeat(200), None, &Paper { numbers: false, ..paper() }).unwrap();
    assert!(!plain.text(0).unwrap().trim().ends_with('1'));
}

#[test]
fn values_become_a_table() {
    for sign in [',', ';', '\t'] {
        let s = format!("Name{sign}Amount\n\"Lamp{sign} small\"{sign}12.50\nTable{sign}3\n");
        let mut d = set(Source::Values, &s);
        let t = poppler_text(&d.to_bytes().unwrap());
        // The sign between quotes belongs to the value. A tab inside of a value shows as a blank.
        let first = if sign == '\t' { "Lamp small 12.50".to_string() } else { format!("Lamp{sign} small 12.50") };
        assert!(words(&t).join(" ").contains(&first), "{t}");
        // Numbers stand at the right edge of their column.
        let r = |d: &mut Doc, w: &str| { let r = d.search(w).unwrap()[0].rects[0]; r.x + r.w };
        assert!((r(&mut d, "12.50") - r(&mut d, "3")).abs() < 0.6);
    }
    // The first row stands on every page.
    let mut d = set(Source::Values, &format!("Name,Amount\n{}", (0..120).map(|i| format!("Row {i},{i}\n")).collect::<String>()));
    assert!(d.page_count() > 2);
    for i in 0..d.page_count() {
        assert!(d.text(i).unwrap().starts_with("Name"));
    }
    assert!(eng().typeset(Source::Values, "\n\n", None, &paper()).is_err());
}

#[test]
fn web_pages_get_nothing_from_outside() {
    let t = Tmp::new("web");
    std::fs::create_dir_all(t.0.join("page")).unwrap();
    let pic = one_pixel();
    std::fs::write(t.0.join("secret.png"), &pic).unwrap();
    std::fs::write(t.0.join("page/ok.png"), &pic).unwrap();
    let html = |src: &str| format!("<p>Before</p><script>alert(1)</script><img src=\"{src}\" alt=\"missing\"><a href=\"javascript:x\">After</a>");
    let get = |src: &str| {
        let mut d = eng().typeset(Source::Html, &html(src), Some(&t.0.join("page")), &paper()).unwrap();
        let text = d.text(0).unwrap();
        assert!(!text.contains("alert") && !String::from_utf8_lossy(&d.to_bytes().unwrap()).contains("javascript"));
        (d.objects(0).unwrap().iter().filter(|o| o.kind == "image").count(), text.contains("missing"))
    };
    assert_eq!(get("ok.png"), (1, false));
    assert_eq!(get("../secret.png"), (0, true));
    assert_eq!(get("https://example.com/x.png"), (0, true));
}
fn one_pixel() -> Vec<u8> {
    let mut b = Cursor::new(vec![]);
    image::RgbImage::from_pixel(40, 20, image::Rgb([200, 30, 30])).write_to(&mut b, image::ImageFormat::Png).unwrap();
    b.into_inner()
}

#[test]
fn every_page_of_a_tiff_counts() {
    // Two uncompressed grey pages, written by hand.
    let mut b = b"II\x2a\0".to_vec();
    b.extend(8u32.to_le_bytes());
    for (k, shade) in [(0u32, 40u8), (1, 200)] {
        let start = b.len() as u32;
        let entries: [(u16, u32); 8] = [(256, 30), (257, 20), (258, 8), (259, 1), (262, 1), (273, start + 2 + 8 * 12 + 4), (278, 20), (279, 600)];
        b.extend(8u16.to_le_bytes());
        for (tag, v) in entries {
            b.extend(tag.to_le_bytes());
            b.extend(4u16.to_le_bytes());
            b.extend(1u32.to_le_bytes());
            b.extend(v.to_le_bytes());
        }
        let next = if k == 0 { start + 2 + 8 * 12 + 4 + 600 } else { 0 };
        b.extend(next.to_le_bytes());
        b.extend(vec![shade; 600]);
    }
    let t = Tmp::new("tiff");
    let path = t.0.join("two.tif");
    std::fs::write(&path, &b).unwrap();
    let mut d = eng().read_file(&path, None, &paper()).unwrap();
    assert_eq!(d.page_count(), 2);
    let b = d.to_bytes().unwrap();
    // Wider than high, so the paper lies on its side.
    assert!(d.info().pages.iter().all(|p| p.0 > p.1));
    for (i, shade) in [(0, 40), (1, 200)] {
        assert!(like(poppler(&b, i).at(420.0, 300.0), [shade; 3]));
    }
}

#[test]
fn patterns_and_empty_pages() {
    for (p, marks) in [(Pattern::Empty, false), (Pattern::Lined, true), (Pattern::Grid, true), (Pattern::Dots, true)] {
        let mut d = eng().new_doc(400.0, 500.0, 3, p).unwrap();
        let b = d.to_bytes().unwrap();
        assert_eq!(d.info().pages, vec![(400.0, 500.0); 3]);
        for i in 0..3 {
            let px = poppler(&b, i).px;
            assert_eq!(px.iter().any(|v| *v < 250), marks);
        }
    }
    let mut d = eng().new_doc(595.0, 842.0, 1, Pattern::Invoice).unwrap();
    assert!(d.text(0).unwrap().contains("Total"));
    assert!(eng().new_doc(10.0, 500.0, 1, Pattern::Empty).is_err());
    let mut d = eng().new_doc(400.0, 500.0, 1, Pattern::Empty).unwrap().as_new("Plan.pdf", true);
    let i = d.info();
    assert_eq!((i.name.as_str(), i.dirty, i.undo, i.path), ("Plan.pdf", true, None, None));
}

#[test]
fn a_page_becomes_a_word_document() {
    let mut d = set(Source::Markdown, MD);
    let p = parts(export(&mut d, "docx").unwrap().0);
    let links = &p["word/_rels/document.xml.rels"];
    assert!(links.matches(" Target=\"").count() == links.matches("<Relationship ").count() && links.contains("<Relationship "), "{links}");
    let x = &p["word/document.xml"];
    assert!(x.contains("w:val=\"Heading1\"") && x.contains("w:val=\"Heading2\""), "{x}");
    assert!(x.contains("<w:b/>") && x.contains("<w:i/>") && x.contains("<w:tbl>") && x.contains("<w:numPr>") && x.contains("<w:hyperlink"));
    assert_eq!(x.matches("<w:tr>").count() + x.matches("<w:tr ").count(), 4);
    for w in ["Garden handbook", "Small spade", "18.50", "Water early."] {
        assert!(x.contains(w), "{w} is missing");
    }
    // The signs of a list are made by Word, not typed.
    assert!(!x.contains('•'));
}

#[test]
fn tables_become_sheets_with_numbers() {
    let mut d = set(Source::Markdown, MD);
    let (b, w) = export(&mut d, "xlsx").unwrap();
    assert_eq!(w.tables, 1);
    let p = parts(b);
    let x = &p["xl/worksheets/sheet1.xml"];
    for v in ["<v>18.5</v>", "<v>9.99</v>", "<v>1204</v>"] {
        assert!(x.contains(v), "{v} is missing in {x}");
    }
    assert!(p.values().any(|x| x.contains("Rake")));
    let e = export(&mut set(Source::Text, "No table here."), "xlsx").unwrap_err();
    assert!(e.to_string().contains("No table was found"));
}

#[test]
fn numbers_between_lines_stay_at_the_right() {
    let mut c = String::from("0.5 w ");
    for i in 0..5 {
        c += &format!("72 {y} m 372 {y} l S ", y = 700 - 24 * i);
    }
    for x in [72, 222, 372] {
        c += &format!("{x} 604 m {x} 700 l S ");
    }
    // In Courier every letter is 6 points wide at size 10.
    for (i, (a, b)) in [("Tool", "Price"), ("Fork", "18.50"), ("Can", "9.99"), ("Rake", "1204")].iter().enumerate() {
        let y = 684 - 24 * i as i32;
        c += &format!("BT /F2 10 Tf 76 {y} Td ({a}) Tj ET BT /F2 10 Tf {} {y} Td ({b}) Tj ET ", 368 - 6 * b.len());
    }
    let mut m = Mk::new();
    m.page(&c, dictionary! { "Font" => dictionary! { "F2" => dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Courier" } } }, dictionary! {});
    let mut d = open(&m.done());
    let x = parts(export(&mut d, "docx").unwrap().0)["word/document.xml"].clone();
    assert_eq!(x.matches("<w:jc w:val=\"right\"/>").count(), 4, "{x}");
    assert!(text(&mut d, "md").contains("| --- | ---: |"));
}

#[test]
fn pages_become_slides_with_text() {
    let mut d = set(Source::Text, "Page one\u{c}Page two");
    let p = parts(export(&mut d, "pptx").unwrap().0);
    let slides: Vec<_> = (1..=2).map(|n| &p[&format!("ppt/slides/slide{n}.xml")]).collect();
    assert!(slides[0].contains("Page one") && slides[1].contains("Page two"));
    assert!(!p.contains_key("ppt/slides/slide3.xml"));
}

#[test]
fn pages_become_html_markdown_rtf_and_text() {
    let mut d = set(Source::Markdown, MD);
    let h = text(&mut d, "html");
    assert!(h.contains("<h1") && h.contains("<td") && h.contains("<li") && h.contains("https://example.com/a"), "{h}");
    let m = text(&mut d, "md");
    for l in ["# Garden handbook", "## Tools", "**bold**", "- Fork", "| Rake | 1204 |"] {
        assert!(m.contains(l), "{l:?} is missing in {m}");
    }
    assert!(text(&mut d, "rtf").starts_with("{\\rtf1"));
    let t = text(&mut d, "txt");
    let row = t.lines().find(|l| l.contains("Rake")).unwrap();
    // The number stands where it stands on the page, clear of the word.
    assert!(row.contains("Rake  ") && row.trim_end().ends_with("1204"), "{t}");
}

#[test]
fn what_may_not_be_copied_is_not_converted() {
    let mut d = eng().open(&root().join("tests-pdf/restricted.pdf"), None).unwrap();
    let r = export(&mut d, "docx");
    assert!(r.is_err_and(|e| e.to_string().contains("owner's password")));
}

#[test]
fn the_check_finds_trouble() {
    let mut d = open(&one(&text_at(72, 700, "Hello"), dictionary! {}));
    let has = |f: &[FileFinding], g: Grade, part: &str| f.iter().any(|f| f.grade == g && f.text.contains(part));
    let f = d.check_file().unwrap();
    assert!(has(&f, Grade::Problem, "Helvetica") && has(&f, Grade::Good, "no scripts") && has(&f, Grade::Note, "no title"), "{f:#?}");
    assert_eq!(f.iter().find(|f| f.text.contains("Helvetica")).unwrap().pages, [0]);
    // Our own pages carry their fonts and a title.
    let f = set(Source::Markdown, MD).check_file().unwrap();
    assert!(has(&f, Grade::Good, "fonts") && !has(&f, Grade::Note, "no title"), "{f:#?}");
    let mut m = Mk::new();
    m.page("", dictionary! {}, dictionary! {});
    m.page("", dictionary! {}, dictionary! { "MediaBox" => ints(&[0, 0, 200, 200]) });
    m.page("", dictionary! {}, dictionary! {});
    let js = m.d.add_object(dictionary! { "S" => "JavaScript", "JS" => Object::string_literal("app.alert(1)") });
    let f = open(&m.done_with(dictionary! { "OpenAction" => js }, dictionary! {})).check_file().unwrap();
    assert!(has(&f, Grade::Problem, "scripts"));
    assert_eq!(f.iter().find(|f| f.text.contains("same size")).unwrap().pages, [1]);
    // A picture of 40 by 20 dots on a whole page.
    let mut d = eng().from_pictures(&[one_pixel()], &paper()).unwrap();
    let p = d.check_page(0).unwrap();
    assert!(p.scan && !p.blank && (p.dots.unwrap() - 40.0 / (841.89 / 72.0)).abs() < 0.1, "{p:?}");
}

#[test]
fn a_document_of_several_files_can_be_undone_and_saved() {
    let mut d = set(Source::Text, "One");
    d.insert_doc(&set(Source::Markdown, "# Two"), 1).unwrap();
    d.insert_doc(&eng().from_pictures(&[one_pixel()], &paper()).unwrap(), 2).unwrap();
    let mut d = d.as_new("All.pdf", true);
    assert_eq!(d.info().undo, None);
    d.delete_pages(&[0]).unwrap();
    d.undo().unwrap();
    let mut again = round(&mut d);
    assert_eq!(again.page_count(), 3);
    assert!(again.text(0).unwrap().contains("One") && again.text(1).unwrap().contains("Two"));
}

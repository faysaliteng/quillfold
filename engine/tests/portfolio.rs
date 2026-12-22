//! Portfolios, read back with poppler.
mod kit;
use kit::*;

fn file(name: &str, data: &[u8], date: &str, note: &str) -> NewFile {
    NewFile { name: name.into(), data: data.to_vec(), date: date.into(), note: note.into() }
}
fn listed(b: &[u8]) -> Vec<String> {
    let t = String::from_utf8(tool("pdfdetach", &["-list"], b, &[])).unwrap();
    t.lines().skip(1).map(|l| l.split_once(": ").unwrap().1.to_owned()).collect()
}
fn three() -> Doc {
    let inner = one(&text_at(100, 700, "Inner page"), dictionary! {});
    eng().portfolio("Plans & <drafts>", &[file("notes.txt", b"some notes", "D:20240305101500Z", "First thoughts"), file("Ünicode 報告.pdf", &inner, "", ""), file("data.bin", &[0, 1, 2, 255], "", "")]).unwrap()
}

/// One of the files, as poppler saves it. It goes through a real file, because Windows has no /dev/stdout.
fn detached(b: &[u8], n: usize) -> Vec<u8> {
    let to = std::env::temp_dir().join(format!("quillfold-detached-{}-{n}", std::process::id()));
    tool("pdfdetach", &["-save", &n.to_string(), "-o", to.to_str().unwrap()], b, &[]);
    let out = std::fs::read(&to).unwrap();
    std::fs::remove_file(&to).unwrap();
    out
}

#[test]
fn a_portfolio_holds_its_files() {
    let mut d = three();
    let b = d.to_bytes().unwrap();
    // In the order of their names.
    assert_eq!(listed(&b), ["data.bin", "notes.txt", "Ünicode 報告.pdf"]);
    assert_eq!(detached(&b, 1), [0, 1, 2, 255]);
    let t = poppler_text(&b);
    assert!(t.contains("Plans & <drafts>") && t.contains("list of attachments"), "{t}");
    let f = load(&b);
    let c = f.catalog().unwrap();
    let x = f.get_dict_in_dict(c, b"Collection").unwrap();
    // The columns stand in the order of their numbers.
    let mut fields: Vec<(i64, &[u8])> = x.get(b"Schema").unwrap().as_dict().unwrap().iter().filter_map(|(_, o)| { let c = o.as_dict().ok()?; Some((c.get(b"O").ok()?.as_i64().ok()?, c.get(b"Subtype").ok()?.as_name().ok()?)) }).collect();
    fields.sort();
    assert_eq!(fields.iter().map(|f| f.1).collect::<Vec<_>>(), [&b"F"[..], b"Desc", b"ModDate", b"Size"]);
    let mut e = open(&b);
    assert!(e.is_portfolio().unwrap());
    assert_eq!((e.info().files, e.page_count()), (3, 1));
    let all = e.attachments().unwrap();
    let notes = all.iter().find(|a| a.name == "notes.txt").unwrap();
    assert_eq!((notes.size, &*notes.date, &*notes.note), (Some(10), "D:20240305101500Z", "First thoughts"));
    assert!(eng().portfolio("Empty", &[]).is_err());
}

#[test]
fn files_come_and_go() {
    let mut d = three();
    let rev = d.info().rev;
    // Two at once are one step, and two with the same name both stay.
    d.add_files(&[file("notes.txt", b"other notes", "", ""), file("a.csv", b"1,2", "", "")]).unwrap();
    assert_eq!((d.info().rev, d.info().files), (rev + 1, 5));
    let all = d.attachments().unwrap();
    let same: Vec<usize> = all.iter().filter(|a| a.name == "notes.txt").map(|a| a.id).collect();
    assert_eq!(same.len(), 2);
    let mut texts: Vec<Vec<u8>> = same.iter().map(|&i| d.attachment(i).unwrap().0).collect();
    texts.sort();
    assert_eq!(texts, [b"other notes".to_vec(), b"some notes".to_vec()]);
    d.describe_attachment(all[0].id, " What it is ").unwrap();
    assert_eq!(d.attachments().unwrap()[0].note, "What it is");
    d.describe_attachment(all[0].id, "").unwrap();
    assert_eq!(d.attachments().unwrap()[0].note, "");
    assert!(d.describe_attachment(99, "x").is_err());
    d.delete_attachment(all[0].id).unwrap();
    assert_eq!(d.info().files, 4);
    let b = d.to_bytes().unwrap();
    assert_eq!(listed(&b).len(), 4);
    assert!(open(&b).is_portfolio().unwrap(), "it is still a portfolio");
    d.undo().unwrap();
    assert_eq!(d.info().files, 5);
}

#[test]
fn an_ordinary_pdf_and_back() {
    let mut d = open(&one(&text_at(100, 700, "Page"), dictionary! {}));
    assert_eq!((d.is_portfolio().unwrap(), d.info().files), (false, 0));
    d.add_files(&[file("a.txt", b"a", "", "")]).unwrap();
    d.set_portfolio(true).unwrap();
    let mut e = open(&d.to_bytes().unwrap());
    assert!(e.is_portfolio().unwrap());
    e.set_portfolio(false).unwrap();
    let b = e.to_bytes().unwrap();
    let c = load(&b);
    assert!(!c.catalog().unwrap().has(b"Collection") && !c.catalog().unwrap().has(b"PageMode"));
    assert_eq!(listed(&b), ["a.txt"]);
    assert!(poppler_text(&b).contains("Page"));
}

#[test]
fn what_others_made() {
    // Written by hand: a tree of names in two parts, one description inside of it, one file that is only named.
    let mut m = Mk::new();
    m.page("", helv(), dictionary! {});
    let s = m.d.add_object(Stream::new(dictionary! { "Type" => "EmbeddedFile" }, b"hello".to_vec()));
    let first = m.d.add_object(dictionary! { "Names" => vec![Object::string_literal("x"), dictionary! { "Type" => "Filespec", "F" => Object::string_literal("dir/one.txt"), "EF" => dictionary! { "F" => s } }.into()] });
    let second = m.d.add_object(dictionary! { "Names" => vec![Object::string_literal("y"), dictionary! { "Type" => "Filespec", "F" => Object::string_literal("gone.txt") }.into()] });
    let b = m.done_with(dictionary! { "Collection" => dictionary! {}, "Names" => dictionary! { "EmbeddedFiles" => dictionary! { "Kids" => vec![Object::from(first), second.into()] } } }, dictionary! {});
    let mut d = open(&b);
    assert!(d.is_portfolio().unwrap());
    let all = d.attachments().unwrap();
    assert_eq!(all.iter().map(|a| (&*a.name, a.size, &*a.date)).collect::<Vec<_>>(), [("one.txt", None, ""), ("gone.txt", None, "")]);
    assert_eq!(d.attachment(0).unwrap().0, b"hello");
    assert!(d.attachment(1).unwrap_err().to_string().contains("only names a file"));
    d.describe_attachment(0, "Greeting").unwrap();
    assert_eq!(d.attachments().unwrap()[0].note, "Greeting");
}

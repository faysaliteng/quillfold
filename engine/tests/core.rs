mod kit;
use kit::*;
use std::time::Instant;

fn long(n: usize) -> Vec<u8> {
    let mut m = Mk::new();
    for i in 0..n {
        let c: String = (0..45).map(|l| text_at(50, 740 - l * 15, &format!("Page {i} line {l} with some ordinary words to read"))).collect();
        m.page(&c, helv(), dictionary! {});
    }
    m.done()
}
fn lock(bytes: &[u8], user: &str, owner: &str) -> Vec<u8> {
    use lopdf::{encryption::crypt_filters::{Aes256CryptFilter, CryptFilter}, EncryptionState, EncryptionVersion, Permissions};
    let mut d = load(bytes);
    d.trailer.set("ID", vec![Object::string_literal("0123456789abcdef"), Object::string_literal("0123456789abcdef")]);
    let f: std::sync::Arc<dyn CryptFilter> = std::sync::Arc::new(Aes256CryptFilter);
    let v = EncryptionVersion::V5 {
        encrypt_metadata: true,
        crypt_filters: [(b"StdCF".to_vec(), f)].into(),
        file_encryption_key: &[7u8; 32],
        stream_filter: b"StdCF".to_vec(),
        string_filter: b"StdCF".to_vec(),
        owner_password: owner,
        user_password: user,
        permissions: Permissions::all(),
    };
    let s = EncryptionState::try_from(v).unwrap();
    d.encrypt(&s).unwrap();
    let mut out = vec![];
    d.save_to(&mut out).unwrap();
    out
}

#[test]
fn save_is_atomic_and_keeps_permissions() {
    #[cfg(unix)]
    use std::os::unix::fs::PermissionsExt;
    let dir = root().join("tmp/save");
    std::fs::create_dir_all(&dir).unwrap();
    let f = dir.join("a file.pdf");
    std::fs::write(&f, one(&text_at(72, 700, "Hello"), dictionary! {})).unwrap();
    #[cfg(unix)]
    std::fs::set_permissions(&f, std::fs::Permissions::from_mode(0o640)).unwrap();
    let mut d = eng().open(&f, None).unwrap();
    assert!(!d.dirty());
    d.insert_blank(1).unwrap();
    assert!(d.dirty());
    d.save(&f).unwrap();
    assert!(!d.dirty());
    #[cfg(unix)]
    assert_eq!(std::fs::metadata(&f).unwrap().permissions().mode() & 0o777, 0o640);
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "a temporary file was left");
    let mut again = eng().open(&f, None).unwrap();
    assert_eq!(again.page_count(), 2);
    assert_eq!(again.info().name, "a file.pdf");
    // Going back past the saved state is a change; coming forward again is not.
    d.undo().unwrap();
    assert!(d.dirty());
    d.redo().unwrap();
    assert!(!d.dirty());
    // A folder that is not there: a clean error, and the document stays dirty.
    d.undo().unwrap();
    assert!(d.save(&dir.join("none/x.pdf")).is_err());
    assert!(d.dirty());
    assert_eq!(d.path.as_deref(), Some(&*f));
}

#[test]
fn undo_and_redo_chains() {
    let mut d = open(&one(&text_at(72, 700, "Hello"), dictionary! {}));
    assert!(!d.undo().unwrap() && !d.redo().unwrap());
    d.insert_blank(1).unwrap();
    d.rotate_pages(&[0], 1).unwrap();
    d.delete_pages(&[1]).unwrap();
    let i = d.info();
    assert_eq!((i.undo.as_deref(), i.redo, i.pages.len()), (Some("Delete pages"), None, 1));
    assert!(d.undo().unwrap());
    let i = d.info();
    assert_eq!((i.undo.as_deref(), i.redo.as_deref(), i.pages.len()), (Some("Rotate pages"), Some("Delete pages"), 2));
    assert_eq!(i.pages[0], (792.0, 612.0));
    d.undo().unwrap();
    d.undo().unwrap();
    let i = d.info();
    assert_eq!((i.undo, i.redo.as_deref(), i.dirty), (None, Some("Insert page"), false));
    assert_eq!(i.pages, [(612.0, 792.0)]);
    d.redo().unwrap();
    d.redo().unwrap();
    d.redo().unwrap();
    assert_eq!(d.info().pages, [(792.0, 612.0)]);
    assert!(!d.redo().unwrap());
    // A new change after an undo drops what could be redone; a failed change does not count.
    d.undo().unwrap();
    assert!(d.delete_pages(&[0, 1]).is_err());
    assert_eq!(d.info().redo.as_deref(), Some("Delete pages"));
    d.insert_blank(0).unwrap();
    assert!(d.info().redo.is_none());
}

#[test]
fn passwords() {
    let b = lock(&one(&text_at(72, 700, "Locked words"), dictionary! {}), "open", "boss");
    assert_eq!(eng().open_bytes(b.clone(), None).err().unwrap().to_string(), NEED_PASSWORD);
    assert_eq!(eng().open_bytes(b.clone(), Some("nope")).err().unwrap().to_string(), NEED_PASSWORD);
    for pw in ["open", "boss"] {
        let mut d = eng().open_bytes(b.clone(), Some(pw)).unwrap();
        assert!(d.text(0).unwrap().contains("Locked words"));
        d.insert_blank(1).unwrap();
        d.add_annot(0, &NewAnnot::Note { x: 50.0, y: 50.0, text: "Zoë".into(), color: [255, 200, 0] }).unwrap();
        d.undo().unwrap();
        d.redo().unwrap();
        // Still protected after saving, and other programs can read it.
        let out = d.to_bytes().unwrap();
        assert_eq!(eng().open_bytes(out.clone(), None).err().unwrap().to_string(), NEED_PASSWORD);
        let mut e = eng().open_bytes(out.clone(), Some("open")).unwrap();
        assert!(e.text(0).unwrap().contains("Locked words"));
        assert_eq!(e.annots(0).unwrap()[0].contents, "Zoë");
        let t = tool("pdftotext", &["-upw", "open"], &out, &["-"]);
        assert!(String::from_utf8_lossy(&t).contains("Locked words"));
    }
}

#[test]
fn changes_to_the_file_itself_keep_the_password() {
    let b = lock(&one(&text_at(72, 700, "Locked words"), dictionary! {}), "open", "boss");
    let mut d = eng().open_bytes(b, Some("open")).unwrap();
    let mut png = std::io::Cursor::new(vec![]);
    image::RgbImage::from_pixel(8, 8, image::Rgb([255, 0, 0])).write_to(&mut png, image::ImageFormat::Png).unwrap();
    d.add_image(0, &png.into_inner(), r(100., 200., 50., 50.)).unwrap();
    d.add_annot(0, &NewAnnot::Square { rect: r(50.0, 50.0, 100.0, 12.0), color: [255, 0, 0], width: 1. }).unwrap();
    d.move_annot(0, 0, r(60., 60., 100., 12.)).unwrap();
    d.insert_doc(&open(&one(&text_at(72, 700, "Other words"), dictionary! {})), 1).unwrap();
    let copy = d.to_bytes().unwrap();
    d.insert_doc(&eng().open_bytes(copy, Some("open")).unwrap(), 2).unwrap();
    d.delete_pages(&[2]).unwrap();
    let out = d.to_bytes().unwrap();
    assert_eq!(eng().open_bytes(out.clone(), None).err().unwrap().to_string(), NEED_PASSWORD);
    for pw in ["open", "boss"] {
        let t = String::from_utf8(tool("pdftotext", &[if pw == "open" { "-upw" } else { "-opw" }, pw], &out, &["-"])).unwrap();
        assert!(t.contains("Locked words") && t.matches("Other words").count() == 2, "{t}");
    }
    let mut e = eng().open_bytes(out, Some("boss")).unwrap();
    assert!(like(engine_pic(&mut e, 0).at(125., 225.), [255, 0, 0]) && e.page_count() == 3);
}

#[test]
fn broken_usage_rights_are_left_out() {
    let mut d = sample("form.pdf");
    let has = |b: &[u8]| load(b).catalog().unwrap().has(b"Perms");
    assert!(has(&d.to_bytes().unwrap()));
    d.rotate_pages(&[1], 1).unwrap();
    assert!(!has(&d.to_bytes().unwrap()));
    assert!((round(&mut d).info().pages[1].0 - 792.).abs() < 0.1);
    d.undo().unwrap();
    assert!(has(&d.to_bytes().unwrap()) && !d.dirty());
}

#[test]
fn damaged_files_give_clean_errors() {
    let good = std::fs::read(root().join("tests-pdf/form.pdf")).unwrap();
    for b in [vec![], b"hello".to_vec(), b"%PDF-1.7\n".to_vec(), vec![0; 5000]] {
        assert!(eng().open_bytes(b, None).is_err());
    }
    // Cut short or with flipped bytes: an error or a usable document, never a crash.
    let mut seed = 7u32;
    for k in 0..24 {
        let mut b = good.clone();
        if k < 6 {
            b.truncate(b.len() * (k + 1) / 7);
        } else {
            for _ in 0..200 {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                let i = seed as usize % b.len();
                b[i] = (seed >> 11) as u8;
            }
        }
        if let Ok(mut d) = eng().open_bytes(b, None) {
            d.info();
            for p in 0..d.page_count().min(2) {
                let _ = d.render(p, 0.5, None);
                let _ = d.text(p);
                let _ = d.fields(p);
                let _ = d.annots(p);
                let _ = d.objects(p);
                let _ = d.rotate_pages(&[p], 1);
                let _ = d.set_field(p, 0, "x");
                let _ = d.add_annot(p, &NewAnnot::Square { rect: r(9., 9., 9., 9.), color: [0; 3], width: 1. });
                let _ = d.move_annot(p, 1, r(20., 20., 20., 20.));
                let _ = d.extract(&[p]);
                let _ = d.delete_pages(&[p]);
            }
            let _ = d.to_bytes();
        }
    }
    assert!(eng().open(&root().join("nothing.pdf"), None).err().unwrap().to_string().contains("nothing.pdf"));
}

#[test]
fn long_documents_are_quick() {
    let b = long(400);
    // Waits for the tests that run at the same time.
    eng();
    let mut last = Instant::now();
    let mut t = |what: &str, max: u128| {
        let ms = last.elapsed().as_millis();
        println!("400 pages: {what:<14} {ms:>5} ms");
        assert!(ms < max, "{what} took {ms} ms");
        last = Instant::now();
    };
    let mut d = open(&b);
    t("open", 500);
    assert_eq!(d.info().pages.len(), 400);
    t("info", 500);
    for i in (0..400).step_by(40) {
        d.render(i, 1.5, None).unwrap();
    }
    t("render 10", 1500);
    d.rotate_pages(&[200], 1).unwrap();
    t("rotate one", 700);
    d.add_annot(300, &NewAnnot::Highlight { rects: vec![r(50.0, 50.0, 100.0, 12.0)], color: [255, 220, 0] }).unwrap();
    t("highlight", 1000);
    d.undo().unwrap();
    t("undo", 700);
    let b = d.to_bytes().unwrap();
    t("save", 700);
    d.redact(100, &[r(50.0, 40.0, 100.0, 12.0)]).unwrap();
    t("redact", 4000);
    let all: Vec<usize> = (0..400).collect();
    d.rotate_pages(&all, 1).unwrap();
    t("rotate all", 1500);
    d.move_pages(&[0, 1, 2], 397).unwrap();
    t("move 3", 1000);
    d.delete_pages(&[5, 6, 7]).unwrap();
    t("delete 3", 2500);
    assert_eq!(load(&d.extract(&[1, 100]).unwrap()).get_pages().len(), 2);
    t("extract 2", 2500);
    let other = open(&b);
    d.insert_doc(&other, 10).unwrap();
    t("insert 400", 5000);
    d.move_annot(0, 0, r(9., 9., 9., 9.)).unwrap_err();
    d.add_annot(0, &NewAnnot::Square { rect: r(50.0, 50.0, 100.0, 12.0), color: [255, 0, 0], width: 1. }).unwrap();
    d.move_annot(0, 0, r(9., 9., 9., 9.)).unwrap();
    t("add and move", 3000);
    d.text(700).unwrap();
    assert_eq!(d.search("Page 399 line 44").unwrap().len(), 2);
    t("search", 4000);
    assert_eq!(d.page_count(), 797);
    assert_eq!(open(&b).page_count(), 400);
}

/// The distance to the next text can be written in front of it, or on its own.
#[test]
fn text_after_an_edit_stays_when_distances_are_written_apart() {
    for (i, gap) in ["[-9000 (Right)] TJ", "[-4000] TJ [-5000 (Right)] TJ", "[-4000] TJ /F1 24 Tf [-2500 (Right)] TJ", "[()-9000 () (Right)] TJ", "[-9000] TJ (Right) Tj"].iter().enumerate() {
        let b = one(&format!("BT /F1 12 Tf 72 700 Td (first) Tj 0 -40 Td [500 (Left)] TJ {gap} ET"), dictionary! {});
        let at = |d: &mut Doc| d.search("Right").unwrap()[0].rects[0];
        let mut d = open(&b);
        let old = at(&mut d);
        let id = d.blocks(0).unwrap().iter().position(|b| b.lines[0].text == "Left").unwrap();
        d.edit_block(0, id, "Loft", &Restyle::default()).unwrap_or_else(|e| panic!("{i}: {e}"));
        let mut d = open(&d.to_bytes().unwrap());
        assert!(close(at(&mut d), old, 0.1), "{i}: {:?} was {old:?}", at(&mut d));
        assert!(d.text(0).unwrap().contains("Loft"));
    }
}

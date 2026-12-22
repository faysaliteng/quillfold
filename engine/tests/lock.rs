mod common;
use common::*;
use engine::*;

fn path(n: &str) -> std::path::PathBuf {
    root().join("tests-pdf").join(n)
}
fn error<T>(r: anyhow::Result<T>) -> String {
    r.err().expect("this should have failed").to_string()
}
fn edit(d: &mut Doc) -> anyhow::Result<()> {
    let b = find(d, 0, "last week");
    d.edit_block(0, b.id, &joined(&b).replace("last week", "last month"), &Restyle::default()).map(|_| ())
}

#[test]
fn an_edited_file_keeps_its_protection_and_both_passwords() {
    for n in ["locked-rc4.pdf", "locked-aes128.pdf", "locked-aes256.pdf"] {
        for pw in ["reader", "author"] {
            assert_eq!(error(eng().open(&path(n), None)), NEED_PASSWORD);
            assert_eq!(error(eng().open(&path(n), Some("wrong"))), NEED_PASSWORD);
            let mut d = eng().open(&path(n), Some(pw)).unwrap();
            assert!(d.info().password && !d.dirty());
            edit(&mut d).unwrap();
            let out = root().join("tmp").join(format!("{pw}-{n}"));
            std::fs::create_dir_all(out.parent().unwrap()).unwrap();
            d.save(&out).unwrap();
            let saved = std::fs::read(&out).unwrap();
            assert_eq!(error(eng().open_bytes(saved.clone(), None)), NEED_PASSWORD);
            for pw in ["reader", "author"] {
                let mut d = eng().open_bytes(saved.clone(), Some(pw)).unwrap();
                find(&mut d, 0, "last month");
            }
        }
    }
}

#[test]
fn the_authors_limits_are_respected() {
    let mut d = eng().open(&path("restricted.pdf"), None).unwrap();
    assert!(d.info().restricted && !d.info().password);
    assert_eq!(error(edit(&mut d)), RESTRICTED);
    assert_eq!(error(d.set_password(None)), RESTRICTED);
    let ink = NewAnnot::Ink { strokes: vec![vec![(50.0, 50.0), (90.0, 90.0)]], color: [0; 3], width: 1.0 };
    d.add_annot(0, &ink).unwrap();
    assert_eq!(error(d.rotate_pages(&[0], 1)), RESTRICTED);
    let mut d = eng().open(&path("restricted.pdf"), Some("author")).unwrap();
    assert!(!d.info().restricted);
    edit(&mut d).unwrap();
    // The saved file still limits everyone else.
    let mut d = eng().open_bytes(d.to_bytes().unwrap(), None).unwrap();
    assert!(d.info().restricted);
}

#[test]
fn a_password_can_be_set_and_removed() {
    let mut d = sample("quartz.pdf");
    d.set_password(Some("পাস word 1")).unwrap();
    assert!(d.info().password && d.dirty());
    let b = d.to_bytes().unwrap();
    assert_eq!(error(eng().open_bytes(b.clone(), None)), NEED_PASSWORD);
    let mut e = eng().open_bytes(b, Some("পাস word 1")).unwrap();
    find(&mut e, 0, "last week");
    e.set_password(None).unwrap();
    assert!(eng().open_bytes(e.to_bytes().unwrap(), None).is_ok());
    e.undo().unwrap();
    assert!(e.info().password);
    d.undo().unwrap();
    assert!(!d.info().password);
    assert!(eng().open_bytes(d.to_bytes().unwrap(), None).is_ok());
    assert!(d.set_password(Some("")).is_err());
}

#[test]
fn extracted_pages_stay_protected() {
    let d = eng().open(&path("restricted.pdf"), None).unwrap().piece(&[0]).unwrap();
    assert!(eng().open_bytes(d, None).unwrap().info().restricted);
    let d = eng().open(&path("locked-aes256.pdf"), Some("reader")).unwrap().piece(&[0]).unwrap();
    assert_eq!(error(eng().open_bytes(d, None)), NEED_PASSWORD);
}

mod kit;
use kit::*;

const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 60, 220];
const PAPER: [u8; 3] = [255; 3];

/// Apple's own PDF code, which Preview and Safari use, shows the right colours and finds the notes.
#[test]
#[cfg(target_os = "macos")]
fn apple_shows_them_too() {
    let mut d = open(&one("", dictionary! {}));
    for a in all() {
        d.add_annot(0, &a).unwrap();
    }
    let dir = root().join("tmp/apple");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("a.pdf"), d.to_bytes().unwrap()).unwrap();
    let code = r#"
import PDFKit
let d = PDFDocument(url: URL(fileURLWithPath: CommandLine.arguments[1]))!, p = d.page(at: 0)!
let rep = NSBitmapImageRep(data: p.thumbnail(of: NSSize(width: 612, height: 792), for: .cropBox).tiffRepresentation!)!
let s = Double(rep.pixelsWide) / 612
for (x, y) in [(100, 87), (340, 220), (140, 202), (240, 202), (303, 153)] {
    let c = rep.colorAt(x: Int(Double(x) * s), y: Int(Double(y) * s))!
    print(Int(c.redComponent * 255), Int(c.greenComponent * 255), Int(c.blueComponent * 255))
}
print(p.annotations.compactMap { $0.contents }.joined())
"#;
    std::fs::write(dir.join("a.swift"), code).unwrap();
    let o = std::process::Command::new("/usr/bin/swift").arg(dir.join("a.swift")).arg(dir.join("a.pdf")).output().unwrap();
    let t = String::from_utf8_lossy(&o.stdout).into_owned();
    let c: Vec<Vec<i32>> = t.lines().take(5).map(|l| l.split(' ').map(|n| n.parse().unwrap()).collect()).collect();
    println!("{t}{}", String::from_utf8_lossy(&o.stderr));
    let red = |c: &[i32]| c[0] > 200 && c[1] < 90 && c[2] < 90;
    assert!(c[0][0] > 200 && c[0][1] > 200 && c[0][2] < 120, "highlight");
    assert!(red(&c[1]) && red(&c[2]) && c[3][2] > 170 && c[3][0] < 100, "ink, square, circle");
    assert!(c[4][0] > 200 && c[4][1] > 150 && c[4][2] < 100, "note");
    assert!(t.contains("হ্যালো 你好 Zoë 😀"));
}

/// Pages turned each way, plain and with a crop box that does not start at zero.
fn pages() -> Vec<(i64, bool, Vec<u8>)> {
    let mut v = vec![];
    for rot in [0, 90, 180, 270] {
        for crop in [false, true] {
            let mut p = dictionary! { "Rotate" => rot };
            if crop {
                p.set("MediaBox", ints(&[-50, -20, 700, 900]));
                p.set("CropBox", ints(&[30, 40, 530, 740]));
            }
            v.push((rot, crop, one(&text_at(200, 400, "Some words"), p)));
        }
    }
    v
}
fn all() -> Vec<NewAnnot> {
    vec![
        NewAnnot::Highlight { rects: vec![r(70., 80., 60., 14.), r(70., 100., 30., 14.)], color: [255, 230, 0] },
        NewAnnot::Underline { rects: vec![r(170., 80., 60., 20.)], color: BLUE },
        NewAnnot::Strikeout { rects: vec![r(270., 80., 60., 20.)], color: RED },
        NewAnnot::Note { x: 300., y: 150., text: "হ্যালো 你好 Zoë 😀\nsecond".into(), color: [255, 200, 0] },
        NewAnnot::Square { rect: r(100., 200., 80., 40.), color: RED, width: 4. },
        NewAnnot::Circle { rect: r(200., 200., 80., 40.), color: BLUE, width: 4. },
        NewAnnot::Ink { strokes: vec![vec![(300., 200.), (380., 240.)], vec![(300., 240.), (320., 240.), (340., 240.), (360., 240.), (380., 240.)]], color: RED, width: 4. },
    ]
}

#[test]
fn every_kind_on_every_page_shape() {
    for (rot, crop, b) in pages() {
        let what = format!("rotation {rot}, crop {crop}");
        let mut d = open(&b);
        for a in all() {
            d.add_annot(0, &a).unwrap();
        }
        let out = d.to_bytes().unwrap();
        let v = open(&out).annots(0).unwrap();
        let want = [
            ("highlight", r(70., 80., 60., 34.), [255, 230, 0]),
            ("underline", r(170., 80., 60., 20.), BLUE),
            ("strikeout", r(270., 80., 60., 20.), RED),
            ("note", r(300., 150., 20., 20.), [255, 200, 0]),
            ("square", r(100., 200., 80., 40.), RED),
            ("circle", r(200., 200., 80., 40.), BLUE),
            ("ink", r(297., 197., 86., 46.), RED),
        ];
        assert_eq!(v.len(), want.len());
        for (a, (kind, rect, color)) in v.iter().zip(want) {
            assert_eq!((&*a.kind, a.color), (kind, color), "{what}");
            assert!(close(a.rect, rect, 0.1), "{what}: {a:?}");
        }
        assert_eq!(v[3].contents, "হ্যালো 你好 Zoë 😀\nsecond");
        // Both PDFium and poppler paint them in the same places.
        for (who, pic) in [("poppler", poppler(&out, 0)), ("engine", engine_pic(&mut open(&out), 0))] {
            let what = format!("{who}, {what}");
            assert!(like(pic.at(100., 87.), [255, 230, 0]) && like(pic.at(85., 107.), [255, 230, 0]) && like(pic.at(120., 107.), PAPER), "highlight, {what}");
            assert!(pic.count(r(170., 95., 60., 6.), [100, 130, 230]) + pic.count(r(170., 95., 60., 6.), BLUE) >= 50, "underline, {what}");
            assert_eq!(pic.count(r(170., 80., 60., 14.), PAPER), 60 * 14, "underline, {what}");
            assert!(pic.count(r(270., 88., 60., 6.), RED) + pic.count(r(270., 88., 60., 6.), [255, 110, 110]) >= 50, "strikeout, {what}");
            assert!(like(pic.at(305., 153.), [255, 200, 0]) || like(pic.at(303., 153.), [255, 200, 0]), "note, {what}");
            assert!(like(pic.at(140., 202.), RED) && like(pic.at(102., 220.), RED) && like(pic.at(140., 220.), PAPER), "square, {what}");
            assert!(like(pic.at(240., 202.), BLUE) && like(pic.at(202., 202.), PAPER), "circle, {what}");
            assert!(like(pic.at(340., 220.), RED) && like(pic.at(340., 240.), RED) && like(pic.at(370., 205.), PAPER), "ink, {what}");
        }
        // Each one has its picture in the file, for viewers that do not draw their own.
        let f = load(&out);
        let list = f.get_page_annotations(f.page_iter().next().unwrap()).unwrap();
        // Apple's viewers show pictures without resources in black.
        let ap = |a: &Dictionary| f.dereference(a.get(b"AP").unwrap().as_dict().unwrap().get(b"N").unwrap()).unwrap().1.as_stream().unwrap().dict.clone();
        assert!(list.iter().all(|a| ap(a).has(b"Resources")));
        assert!(list.iter().all(|a| a.get(b"F").unwrap().as_i64().unwrap() & 4 != 0));
    }
}

#[test]
fn a_new_comment_has_its_picture_at_once() {
    for a in all() {
        let mut d = open(&one("", dictionary! {}));
        d.add_annot(0, &a).unwrap();
        let f = load(&d.to_bytes().unwrap());
        assert!(f.get_page_annotations(f.page_iter().next().unwrap()).unwrap()[0].has(b"AP"), "{a:?}");
    }
}

#[test]
fn move_and_resize() {
    for (rot, crop, b) in pages() {
        let what = format!("rotation {rot}, crop {crop}");
        let mut d = open(&b);
        for a in &all()[3..] {
            d.add_annot(0, a).unwrap();
        }
        d.move_annot(0, 0, r(100., 400., 20., 20.)).unwrap();
        d.move_annot(0, 1, r(90., 190., 160., 100.)).unwrap();
        d.move_annot(0, 2, r(300., 300., 80., 40.)).unwrap();
        d.move_annot(0, 3, r(290., 390., 172., 92.)).unwrap();
        let out = d.to_bytes().unwrap();
        for (who, pic) in [("poppler", poppler(&out, 0)), ("engine", engine_pic(&mut open(&out), 0))] {
            let what = format!("{who}, {what}");
            assert!(like(pic.at(103., 403.), [255, 200, 0]) && like(pic.at(303., 153.), PAPER), "note, {what}");
            assert!(like(pic.at(170., 192.), RED) && like(pic.at(92., 240.), RED) && like(pic.at(140., 202.), PAPER), "square, {what}");
            assert!(like(pic.at(340., 302.), BLUE) && like(pic.at(240., 202.), PAPER), "circle, {what}");
            assert!(like(pic.at(376., 436.), RED) && like(pic.at(376., 476.), RED) && like(pic.at(340., 220.), PAPER), "ink, {what}");
        }
        // The strokes themselves moved too, not only their picture.
        let f = load(&out);
        let ink = f.get_page_annotations(f.page_iter().next().unwrap()).unwrap()[3].clone();
        let (rect, pts) = (ink.get(b"Rect").unwrap().as_array().unwrap(), ink.get(b"InkList").unwrap().as_array().unwrap()[0].as_array().unwrap());
        let n = |o: &Object| o.as_float().unwrap();
        assert!(n(&pts[0]) >= n(&rect[0]) && n(&pts[0]) <= n(&rect[2]) && n(&pts[1]) >= n(&rect[1]) && n(&pts[1]) <= n(&rect[3]), "{what}");
        d.undo().unwrap();
        assert!(close(d.annots(0).unwrap()[3].rect, r(297., 197., 86., 46.), 0.1));
    }
}

#[test]
fn edit_and_delete() {
    let mut m = Mk::new();
    let p = m.page("", helv(), dictionary! {});
    let note = m.d.new_object_id();
    let text = |s: &str| Object::string_literal(s);
    let popup = m.d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Popup", "Parent" => note, "Rect" => ints(&[300, 300, 400, 400]) });
    let reply = m.d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Text", "IRT" => note, "Contents" => text("a reply"), "Rect" => ints(&[10, 10, 30, 30]) });
    let other = m.d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Text", "Contents" => text("other"), "Rect" => ints(&[50, 10, 70, 30]) });
    m.d.objects.insert(note, dictionary! { "Type" => "Annot", "Subtype" => "Text", "Contents" => text("old words"), "RC" => text("<body>old words</body>"), "Popup" => popup, "Rect" => ints(&[100, 100, 120, 120]) }.into());
    m.d.get_dictionary_mut(p).unwrap().set("Annots", vec![note.into(), popup.into(), reply.into(), other.into()]);
    let mut d = open(&m.done());
    d.set_note(0, 0, "নতুন words").unwrap();
    let out = d.to_bytes().unwrap();
    assert_eq!(open(&out).annots(0).unwrap()[0].contents, "নতুন words");
    assert!(leaks(&out, "old words").is_empty(), "the formatted copy is stale");
    d.delete_annot(0, 0).unwrap();
    let out = d.to_bytes().unwrap();
    let left = open(&out).annots(0).unwrap();
    assert_eq!(left.iter().map(|a| &*a.contents).collect::<Vec<_>>(), ["other"]);
    assert_eq!(load(&out).get_page_annotations(load(&out).page_iter().next().unwrap()).unwrap().len(), 1);
    assert!(d.delete_annot(0, 9).is_err() && d.set_note(0, 9, "x").is_err() && d.move_annot(0, 9, r(0., 0., 9., 9.)).is_err());
    d.undo().unwrap();
    assert_eq!(d.annots(0).unwrap().len(), 3);
    assert!(d.add_annot(0, &NewAnnot::Highlight { rects: vec![], color: RED }).is_err());
    assert!(d.add_annot(0, &NewAnnot::Ink { strokes: vec![vec![]], color: RED, width: 1. }).is_err());
    assert_eq!(d.annots(0).unwrap().len(), 3);
}

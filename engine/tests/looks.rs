//! The look of comments that are there, the words that marks cover, several at once, groups, copies, and links with frames.
mod kit;
use kit::*;

const RED: [u8; 3] = [220, 0, 0];
const BLUE: [u8; 3] = [0, 0, 220];
const GREEN: [u8; 3] = [0, 160, 0];
const PAPER: [u8; 3] = [255, 255, 255];

/// Pages turned each way, plain and with a crop box that does not start at zero.
fn pages() -> Vec<(String, Vec<u8>)> {
    let mut v = vec![];
    for rot in [0, 90, 180, 270] {
        for crop in [false, true] {
            let mut p = dictionary! { "Rotate" => rot };
            if crop {
                p.set("MediaBox", ints(&[-50, -20, 700, 900]));
                p.set("CropBox", ints(&[30, 40, 530, 740]));
            }
            v.push((format!("rotation {rot}, crop {crop}"), one(&text_at(200, 400, "Some words"), p)));
        }
    }
    v
}
fn look() -> Look {
    Look::default()
}
/// The pictures of poppler and of the engine, of the saved file.
fn both(d: &mut Doc) -> (Vec<u8>, [(&'static str, Pic); 2]) {
    let b = d.to_bytes().unwrap();
    tool("pdfinfo", &[], &b, &[]);
    let p = [("poppler", poppler(&b, 0)), ("engine", engine_pic(&mut open(&b), 0))];
    (b, p)
}
fn dicts(b: &[u8]) -> Vec<Dictionary> {
    let f = load(b);
    let p = f.page_iter().next().unwrap();
    f.get_page_annotations(p).unwrap().into_iter().cloned().collect()
}
fn half(c: [u8; 3]) -> [u8; 3] {
    c.map(|v| 255 - (255 - v) / 2)
}

#[test]
fn shapes_get_another_look_on_every_page_shape() {
    for (what, b) in pages() {
        let mut d = open(&b);
        d.add_annot(0, &NewAnnot::Square { rect: r(100., 100., 100., 60.), color: RED, width: 2. }).unwrap();
        d.add_annot(0, &NewAnnot::Circle { rect: r(240., 100., 100., 60.), color: RED, width: 2. }).unwrap();
        d.add_figure(0, &Figure { outline: Outline::Polygon, points: vec![(100., 220.), (200., 220.), (200., 280.), (100., 280.)], color: RED, width: 2., fill: None }).unwrap();
        d.add_annot(0, &NewAnnot::Ink { strokes: vec![vec![(240., 250.), (340., 250.)]], color: RED, width: 2. }).unwrap();
        let before = d.to_bytes().unwrap();
        d.set_looks(0, &[0, 1, 2, 3], &Look { color: Some(BLUE), fill: Some(Some(GREEN)), width: Some(8.), ..look() }).unwrap();
        let (out, pics) = both(&mut d);
        for (who, p) in &pics {
            let what = format!("{who}, {what}");
            assert!(like(p.at(150., 104.), BLUE) && like(p.at(150., 130.), GREEN) && like(p.at(104., 130.), BLUE), "square, {what}");
            assert!(like(p.at(290., 104.), BLUE) && like(p.at(290., 130.), GREEN) && like(p.at(242., 102.), PAPER), "circle, {what}");
            assert!(like(p.at(150., 222.), BLUE) && like(p.at(150., 250.), GREEN), "polygon, {what}");
            assert!(like(p.at(290., 247.), BLUE) && like(p.at(290., 253.), BLUE) && like(p.at(290., 240.), PAPER), "ink, {what}");
        }
        let l = open(&out).looks(0, &[0, 1, 2, 3]).unwrap();
        assert!(l.iter().all(|l| l.color == Some(BLUE) && l.width == Some(8.) && l.opacity == Some(1.) && l.dash == Some(Dash::Solid)), "{l:?}");
        assert!(l[..3].iter().all(|l| l.fill == Some(Some(GREEN))) && l[3].fill.is_none());
        // The area of a rectangle stays, one step takes all of it back.
        assert!(close(open(&out).annots(0).unwrap()[0].rect, r(100., 100., 100., 60.), 0.1));
        assert!(d.undo().unwrap());
        assert_eq!(poppler(&d.to_bytes().unwrap(), 0).px, poppler(&before, 0).px, "{what}");
        assert!(d.redo().unwrap());
        assert_eq!(poppler(&d.to_bytes().unwrap(), 0).px, pics[0].1.px, "{what}");
    }
}

#[test]
fn every_kind_becomes_see_through() {
    for (what, b) in pages() {
        let mut d = open(&b);
        d.add_annot(0, &NewAnnot::Highlight { rects: vec![r(70., 80., 60., 14.)], color: BLUE }).unwrap();
        d.add_annot(0, &NewAnnot::Underline { rects: vec![r(170., 80., 60., 60.)], color: BLUE }).unwrap();
        d.add_annot(0, &NewAnnot::Note { x: 300., y: 80., text: "n".into(), color: BLUE }).unwrap();
        d.add_annot(0, &NewAnnot::Ink { strokes: vec![vec![(100., 200.), (180., 200.)], vec![(140., 180.), (140., 220.)]], color: BLUE, width: 10. }).unwrap();
        d.add_tick(0, (240., 200.), Tick::Dot, 60., BLUE).unwrap();
        d.add_textbox(0, &TextBox { rect: r(300., 180., 100., 50.), text: "x".into(), size: 10., color: RED, family: None, bold: false, border: None, width: 1., fill: Some(BLUE), tip: None }).unwrap();
        d.add_figure(0, &Figure { outline: Outline::Cloud, points: vec![(100., 260.), (180., 260.), (180., 320.), (100., 320.)], color: BLUE, width: 1., fill: Some(BLUE) }).unwrap();
        let spots = [(100., 87.), (200., 136.), (302.5, 91.), (120., 200.), (240., 200.), (380., 215.), (140., 290.)];
        let (_, solid) = both(&mut d);
        for (who, p) in &solid {
            for (n, s) in spots.iter().enumerate() {
                assert!(like(p.at(s.0, s.1), BLUE), "solid {n}, {who}, {what}: {:?}", p.at(s.0, s.1));
            }
        }
        let all: Vec<usize> = (0..7).collect();
        d.set_looks(0, &all, &Look { opacity: Some(0.5), ..look() }).unwrap();
        let (out, pics) = both(&mut d);
        for (who, p) in &pics {
            for (n, s) in spots.iter().enumerate() {
                assert!(like(p.at(s.0, s.1), half(BLUE)), "half {n}, {who}, {what}: {:?}", p.at(s.0, s.1));
            }
            // Where lines cross it is not darker.
            assert!(like(p.at(140., 200.), half(BLUE)), "crossing, {who}, {what}");
        }
        assert!(dicts(&out).iter().all(|x| (x.get(b"CA").unwrap().as_float().unwrap() - 0.5).abs() < 0.01));
        let mut e = open(&out);
        assert!(e.looks(0, &all).unwrap().iter().all(|l| l.opacity == Some(0.5)));
        // Moving keeps it, and so does writing other words.
        e.move_annot(0, 3, r(100. - 6., 380. - 6., 92., 52.)).unwrap();
        let mut t = e.textbox(0, 5).unwrap();
        t.text = "y".into();
        e.set_textbox(0, 5, &t).unwrap();
        let (_, pics) = both(&mut e);
        for (who, p) in &pics {
            assert!(like(p.at(110., 400.), half(BLUE)) || like(p.at(140., 385.), half(BLUE)), "moved, {who}, {what}");
            assert!(like(p.at(380., 215.), half(BLUE)), "written again, {who}, {what}");
        }
        // And it can be taken back to solid.
        e.set_looks(0, &all, &Look { opacity: Some(1.), ..look() }).unwrap();
        let (out, pics) = both(&mut e);
        assert!(pics.iter().all(|(_, p)| like(p.at(240., 200.), BLUE) && like(p.at(100., 87.), BLUE)));
        assert!(dicts(&out).iter().all(|x| !x.has(b"CA")));
    }
}

#[test]
fn words_stay_dark_under_a_changed_highlight() {
    let mut d = open(&one(&text_at(100, 700, "HHHHHHHH"), dictionary! {}));
    d.add_annot(0, &NewAnnot::Highlight { rects: vec![r(98., 80., 80., 16.)], color: [255, 230, 0] }).unwrap();
    d.set_looks(0, &[0], &Look { color: Some([120, 255, 120]), ..look() }).unwrap();
    let (_, pics) = both(&mut d);
    for (who, p) in pics {
        assert!(like(p.at(172., 82.), [120, 255, 120]), "{who}");
        let dark = (98..178).flat_map(|x| (80..96).map(move |y| (x, y))).filter(|(x, y)| p.at(*x as f32, *y as f32).iter().all(|c| *c < 70)).count();
        assert!(dark > 20, "{who}: {dark}");
    }
}

#[test]
fn dashes_and_clouds() {
    let mut d = open(&one("", dictionary! {}));
    let sq = |y: f32| NewAnnot::Square { rect: r(100., y, 200., 60.), color: RED, width: 2. };
    for y in [100., 200., 300., 400.] {
        d.add_annot(0, &sq(y)).unwrap();
    }
    for (i, dash) in [Dash::Solid, Dash::Dashed, Dash::Dotted, Dash::Cloud].into_iter().enumerate() {
        d.set_looks(0, &[i], &Look { dash: Some(dash), width: Some(4.), ..look() }).unwrap();
    }
    let (out, pics) = both(&mut d);
    for (who, p) in &pics {
        // How much of the upper line is drawn.
        let on = |y: f32| (110..290).filter(|x| like(p.at(*x as f32, y + 2.), RED)).count();
        let (a, b, c) = (on(100.), on(200.), on(300.));
        assert!(a == 180 && (90..125).contains(&b) && (55..100).contains(&c), "{who}: {a} {b} {c}");
        assert!(p.count(r(110., 388., 180., 12.), RED) > 100, "cloud, {who}");
    }
    let mut e = open(&out);
    let l = e.looks(0, &[0, 1, 2, 3]).unwrap();
    assert_eq!(l.iter().map(|l| l.dash.unwrap()).collect::<Vec<_>>(), [Dash::Solid, Dash::Dashed, Dash::Dotted, Dash::Cloud]);
    let x = dicts(&out);
    assert!(x[1].get(b"BS").unwrap().as_dict().unwrap().get(b"S").unwrap().as_name().unwrap() == b"D" && x[3].has(b"BE") && x[3].has(b"RD"));
    // Back to a plain line, the rectangle is where it was.
    e.set_looks(0, &[3], &Look { dash: Some(Dash::Solid), ..look() }).unwrap();
    assert!(close(e.annots(0).unwrap()[3].rect, r(100., 400., 200., 60.), 0.2));
    // A new width scales the dashes, a new size does not scale the line.
    e.set_looks(0, &[1], &Look { width: Some(8.), ..look() }).unwrap();
    assert_eq!(e.looks(0, &[1]).unwrap()[0].dash, Some(Dash::Dashed));
    e.move_annot(0, 0, r(100., 100., 400., 20.)).unwrap();
    let (_, pics) = both(&mut e);
    for (who, p) in &pics {
        assert!(like(p.at(300., 102.), RED) && like(p.at(300., 107.), PAPER) && like(p.at(102., 110.), RED) && like(p.at(107., 110.), PAPER), "{who}");
    }
}

#[test]
fn lines_have_ends() {
    for (what, b) in pages() {
        let mut d = open(&b);
        let line = |y: f32, l: Look| Straight { from: (100., y + 0.5), to: (300., y + 0.5), look: Look { color: Some(RED), width: Some(3.), ..l } };
        d.add_line(0, &line(100., look())).unwrap();
        d.add_line(0, &line(150., Look { end: Some(LineEnd::ClosedArrow), ..look() })).unwrap();
        d.add_line(0, &line(200., Look { start: Some(LineEnd::Square), end: Some(LineEnd::OpenArrow), ..look() })).unwrap();
        d.add_line(0, &line(250., Look { opacity: Some(0.5), dash: Some(Dash::Dashed), ..look() })).unwrap();
        let (out, pics) = both(&mut d);
        for (who, p) in &pics {
            let what = format!("{who}, {what}");
            let tall = |x: f32, y: f32| (0..40).filter(|k| like(p.at(x, y - 20. + *k as f32), RED)).count();
            assert!(tall(200., 100.) == 3 && tall(295., 100.) == 3 && tall(103., 100.) == 3, "plain, {what}");
            assert!(tall(288., 150.) >= 8 && tall(288., 150.) > tall(296., 150.) && tall(103., 150.) == 3, "closed arrow, {what}");
            assert!(tall(100., 200.) >= 10 && tall(292., 200.) >= 6, "square and open arrow, {what}");
            let on = (110..290).filter(|x| like(p.at(*x as f32, 250.5), half(RED))).count();
            assert!((90..130).contains(&on), "dashed, {what}: {on}");
        }
        let x = dicts(&out);
        assert!(x.iter().all(|x| x.get(b"Subtype").unwrap().as_name().unwrap() == b"Line" && x.has(b"L")));
        let mut e = open(&out);
        assert_eq!(e.annots(0).unwrap().iter().map(|a| a.color).collect::<Vec<_>>(), [RED; 4]);
        let l = e.looks(0, &[2]).unwrap().remove(0);
        assert_eq!((l.start, l.end, l.fill), (Some(LineEnd::Square), Some(LineEnd::OpenArrow), None));
        for tip in [LineEnd::None, LineEnd::OpenArrow, LineEnd::ClosedArrow, LineEnd::ROpenArrow, LineEnd::RClosedArrow, LineEnd::Butt, LineEnd::Slash, LineEnd::Square, LineEnd::Circle, LineEnd::Diamond] {
            e.set_looks(0, &[0], &Look { end: Some(tip), ..look() }).unwrap();
            let (out, pics) = both(&mut e);
            let mut e = open(&out);
            assert_eq!(e.looks(0, &[0]).unwrap()[0].end, Some(tip));
            let thick = pics[0].1.count(r(275., 80., 50., 40.), RED);
            assert!(if tip == LineEnd::None { thick < 90 } else { thick > 90 }, "{tip:?} {thick}");
        }
        // Stretched, the line gets longer and not thicker.
        let a = e.annots(0).unwrap()[3].rect;
        e.move_annot(0, 3, Rect { w: a.w + 100., ..a }).unwrap();
        let now = e.annots(0).unwrap()[3].rect;
        assert!(close(now, Rect { w: a.w + 100., ..a }, 0.6), "{now:?} {a:?}");
    }
}

#[test]
fn text_boxes_notes_measurements_and_marks_of_proofreaders() {
    let mut d = open(&one(&text_at(100, 700, "Some words to mark here"), dictionary! {}));
    d.add_textbox(0, &TextBox { rect: r(100., 200., 160., 40.), text: "Hello".into(), size: 12., color: RED, family: None, bold: false, border: Some(RED), width: 1., fill: None, tip: Some((60., 180.)) }).unwrap();
    d.add_annot(0, &NewAnnot::Note { x: 300., y: 200., text: "n".into(), color: [255, 200, 0] }).unwrap();
    let scale = Scale { paper: 1., paper_unit: "in".into(), real: 1., real_unit: "m".into() };
    d.add_measurement(0, &Measurement { extent: Extent::Distance, points: vec![(100., 300.5), (244., 300.5)], color: RED, width: 1., scale }).unwrap();
    d.suggest_replace(0, &[r(100., 80., 60., 16.)], "other", RED).unwrap();
    let was = d.annots(0).unwrap();
    // Everything at once, each takes what it has.
    d.set_looks(0, &[0, 1, 2, 3, 4], &Look { color: Some(BLUE), border: Some(Some(GREEN)), fill: Some(Some([255, 255, 160])), size: Some(20.), width: Some(3.), dash: Some(Dash::Dashed), family: Some("Times New Roman".into()), bold: Some(true), icon: Some("Star".into()), ..look() }).unwrap();
    let (out, pics) = both(&mut d);
    let mut e = open(&out);
    let l = e.looks(0, &[0, 1, 2, 3, 4]).unwrap();
    assert!(l.iter().all(|l| l.color == Some(BLUE)), "{l:?}");
    assert_eq!((l[0].border, l[0].fill, l[0].size, l[0].bold, l[0].dash, l[0].family.as_deref()), (Some(Some(GREEN)), Some(Some([255, 255, 160])), Some(20.), Some(true), Some(Dash::Dashed), Some("Times New Roman")));
    assert_eq!((l[1].icon.as_deref(), l[1].width, l[2].width, l[2].dash), (Some("Star"), None, Some(3.), None));
    let now = e.annots(0).unwrap();
    assert_eq!(now.iter().map(|a| (&a.contents, &a.variant)).collect::<Vec<_>>(), was.iter().map(|a| (&a.contents, &a.variant)).collect::<Vec<_>>());
    assert!(e.textbox(0, 0).unwrap().tip.is_some());
    for (who, p) in &pics {
        assert!(p.count(r(100., 190., 170., 60.), GREEN) > 200 && p.count(r(105., 205., 100., 30.), BLUE) > 30, "text box, {who}");
        assert!(like(p.at(310., 210.), BLUE) && like(p.at(301., 202.), PAPER), "star, {who}");
        assert!(p.count(r(100., 298., 144., 5.), BLUE) > 300, "distance, {who}");
        assert!(p.count(r(100., 80., 80., 24.), BLUE) > 30 && p.count(r(100., 80., 80., 24.), RED) == 0, "replace, {who}");
    }
    // Pictures for notes that nobody knows, and nothing chosen.
    assert!(e.set_looks(0, &[1], &Look { icon: Some("Skull".into()), ..look() }).is_err() && e.set_looks(0, &[], &look()).is_err());
    for icon in NOTE_PICTURES {
        e.set_looks(0, &[1], &Look { icon: Some(icon.into()), ..look() }).unwrap();
        let (_, pics) = both(&mut e);
        assert!(pics.iter().all(|(_, p)| p.count(r(300., 200., 20., 20.), BLUE) > 25), "{icon}");
    }
}

#[test]
fn a_look_of_another_program_is_kept_when_only_the_opacity_changes() {
    let mut m = Mk::new();
    let own = m.stream(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => ints(&[0, 0, 50, 50]), "Matrix" => ints(&[2, 0, 0, 1, 7, 9]) }, b"0 0.6 0 rg 0 0 25 50 re f 0.8 0 0 rg 25 0 25 50 re f");
    m.page("", helv(), dictionary! { "Annots" => vec![dictionary! { "Type" => "Annot", "Subtype" => "Square", "Rect" => ints(&[100, 600, 200, 650]), "C" => ints(&[0, 0, 1]), "AP" => dictionary! { "N" => own }, "F" => 4 }.into()] });
    let mut d = open(&m.done());
    d.set_looks(0, &[0], &Look { opacity: Some(0.5), ..look() }).unwrap();
    d.set_looks(0, &[0], &Look { opacity: Some(0.5), ..look() }).unwrap();
    let (_, pics) = both(&mut d);
    for (who, p) in &pics {
        assert!(like(p.at(120., 170.), half([0, 153, 0])) && like(p.at(180., 170.), half([204, 0, 0])), "{who}: {:?} {:?}", p.at(120., 170.), p.at(180., 170.));
    }
}

#[test]
fn marks_cover_other_words() {
    for (what, b) in pages() {
        for (n, new) in [
            NewAnnot::Highlight { rects: vec![r(100., 100., 60., 14.)], color: RED },
            NewAnnot::Underline { rects: vec![r(100., 100., 60., 14.)], color: RED },
            NewAnnot::Strikeout { rects: vec![r(100., 100., 60., 14.)], color: RED },
            NewAnnot::Squiggly { rects: vec![r(100., 100., 60., 14.)], color: RED },
        ].into_iter().enumerate() {
            let mut d = open(&b);
            d.add_annot(0, &new).unwrap();
            d.set_note(0, 0, "kept").unwrap();
            assert!(close(d.covered(0, 0).unwrap()[0].rect, r(100., 100., 60., 14.), 0.1) && d.covered(0, 0).unwrap()[0].way == 0, "{what}");
            d.set_marked(0, 0, &[r(120., 100., 100., 14.), r(100., 118., 50., 14.)]).unwrap();
            let (out, pics) = both(&mut d);
            let a = open(&out).annots(0).unwrap().remove(0);
            assert!(close(a.rect, r(100., 100., 120., 32.), 0.1) && a.contents == "kept" && a.color == RED, "{what} {a:?}");
            assert_eq!(open(&out).covered(0, 0).unwrap().len(), 2);
            for (who, p) in &pics {
                let red = |a: Rect| (0..a.h as usize).flat_map(|y| (0..a.w as usize).map(move |x| (x, y))).filter(|(x, y)| { let c = p.at(a.x + *x as f32, a.y + *y as f32); c[0] > 180 && c[1] < 200 }).count();
                assert!(red(r(190., 100., 28., 14.)) > 20 && red(r(104., 118., 40., 14.)) > 30 && red(r(100., 100., 18., 14.)) == 0, "{n}, {who}, {what}");
            }
        }
    }
    let mut d = open(&one("", dictionary! {}));
    d.add_annot(0, &NewAnnot::Square { rect: r(1., 1., 9., 9.), color: RED, width: 1. }).unwrap();
    assert!(d.set_marked(0, 0, &[r(1., 1., 9., 9.)]).is_err());
}

#[test]
fn several_are_moved_removed_and_grouped_in_one_step() {
    let mut d = open(&one("", dictionary! {}));
    for x in [100., 200., 300.] {
        d.add_annot(0, &NewAnnot::Square { rect: r(x, x, 50., 30.), color: RED, width: 2. }).unwrap();
        d.set_note(0, ((x - 100.) / 100.) as usize, &format!("note {x}")).unwrap();
    }
    let all: Vec<Shifted> = d.annots(0).unwrap().iter().map(|a| Shifted { id: a.id, to: Rect { y: 100., ..a.rect } }).collect();
    d.move_annots(0, &all, "Align comments").unwrap();
    assert!(d.annots(0).unwrap().iter().all(|a| (a.rect.y - 100.).abs() < 0.1));
    d.undo().unwrap();
    assert!((d.annots(0).unwrap()[2].rect.y - 300.).abs() < 0.1);

    d.group_annots(0, &[1, 0, 2]).unwrap();
    let (out, _) = both(&mut d);
    let x = dicts(&out);
    assert!(!x[1].has(b"IRT") && [0, 2].iter().all(|&i| x[i].get(b"RT").unwrap().as_name().unwrap() == b"Group" && x[i].has(b"IRT")));
    let mut e = open(&out);
    let a = e.annots(0).unwrap();
    assert_eq!(a.iter().map(|a| (a.variant.as_str(), a.reply_to)).collect::<Vec<_>>(), [("part", Some(1)), ("", None), ("part", Some(1))]);
    e.ungroup_annots(0, 2).unwrap();
    let a = e.annots(0).unwrap();
    assert!(a.iter().all(|a| a.reply_to.is_none()) && a[0].contents == "note 100" && a[2].contents == "note 300");
    assert!(e.ungroup_annots(0, 0).is_err() && e.group_annots(0, &[1]).is_err());
    e.delete_annots(0, &[2, 0]).unwrap();
    assert_eq!(e.annots(0).unwrap().iter().map(|a| a.contents.clone()).collect::<Vec<_>>(), ["note 200"]);
    e.undo().unwrap();
    assert_eq!(e.annots(0).unwrap().len(), 3);
}

#[test]
fn comments_are_pasted_onto_every_page_shape() {
    for (from, a) in pages() {
        let mut d = open(&a);
        d.author = "Tester".into();
        d.add_annot(0, &NewAnnot::Square { rect: r(100., 200., 80., 40.), color: RED, width: 4. }).unwrap();
        d.add_line(0, &Straight { from: (200., 200.), to: (280., 240.), look: Look { color: Some(BLUE), width: Some(3.), end: Some(LineEnd::ClosedArrow), ..look() } }).unwrap();
        d.add_textbox(0, &TextBox { rect: r(100., 260., 100., 30.), text: "Boxed".into(), size: 12., color: RED, family: None, bold: false, border: Some(GREEN), width: 2., fill: None, tip: Some((80., 250.)) }).unwrap();
        d.add_annot(0, &NewAnnot::Note { x: 250., y: 260., text: "n".into(), color: BLUE }).unwrap();
        d.add_annot(0, &NewAnnot::Highlight { rects: vec![r(300., 260., 40., 14.)], color: GREEN }).unwrap();
        let c = d.copy_annots(0, &[0, 1, 2, 3, 4]).unwrap();
        for (to, b) in pages() {
            let what = format!("{from} to {to}");
            let mut e = open(&b);
            assert_eq!(e.paste_annots(0, &c, 0., 0.).unwrap(), [0, 1, 2, 3, 4]);
            let (out, pics) = both(&mut e);
            let mut e = open(&out);
            for (x, y) in d.annots(0).unwrap().iter().zip(e.annots(0).unwrap()) {
                assert!(close(x.rect, y.rect, 0.2) && x.kind == y.kind && x.contents == y.contents, "{what}: {x:?} {y:?}");
            }
            assert!(close(e.textbox(0, 2).unwrap().rect, d.textbox(0, 2).unwrap().rect, 0.2), "{what}");
            for (who, p) in &pics {
                let what = format!("{who}, {what}");
                assert!(like(p.at(140., 202.), RED) && like(p.at(102., 220.), RED), "square, {what}");
                assert!(like(p.at(230., 215.), BLUE) && like(p.at(230., 240.), PAPER), "line, {what}");
                assert!(like(p.at(150., 261.), GREEN) && p.count(r(103., 263., 50., 24.), RED) > 15, "box, {what}");
                assert!(like(p.at(303., 262.), GREEN), "highlight, {what}");
                assert!(like(p.at(252.5, 271.), BLUE), "note, {what}");
            }
        }
        // Moved, twice, and never off the page.
        let ids = d.paste_annots(0, &c, 10., 20.).unwrap();
        assert!(close(d.annots(0).unwrap()[ids[0]].rect, r(110., 220., 80., 40.), 0.1), "{from}");
        let ids = d.paste_annots(0, &c, 5000., 5000.).unwrap();
        let (w, h) = d.info().pages[0];
        let last = d.annots(0).unwrap()[ids[4]].rect;
        assert!(last.x + last.w <= w + 0.5 && last.y + last.h <= h + 0.5, "{from} {last:?}");
        let names: Vec<_> = dicts(&d.to_bytes().unwrap()).iter().map(|x| x.get(b"NM").unwrap().as_str().unwrap().to_vec()).collect();
        assert_eq!(names.iter().collect::<std::collections::HashSet<_>>().len(), 15);
        d.undo().unwrap();
        assert_eq!(d.annots(0).unwrap().len(), 10);
    }
    let mut d = open(&one("", dictionary! {}));
    assert!(d.paste_annots(0, &CopiedNotes::default(), 0., 0.).is_err() && d.copy_annots(0, &[]).is_err());
}

#[test]
fn groups_are_copied_whole_and_answers_are_not() {
    let mut d = open(&one("", dictionary! {}));
    for x in [100., 200.] {
        d.add_annot(0, &NewAnnot::Square { rect: r(x, x, 50., 30.), color: RED, width: 2. }).unwrap();
    }
    d.add_reply(0, 0, "an answer").unwrap();
    d.group_annots(0, &[0, 1]).unwrap();
    let c = d.copy_annots(0, &[0, 1]).unwrap();
    let mut e = open(&one("", dictionary! {}));
    e.paste_annots(0, &c, 0., 0.).unwrap();
    let a = e.annots(0).unwrap();
    assert_eq!(a.iter().map(|a| (a.variant.as_str(), a.reply_to)).collect::<Vec<_>>(), [("", None), ("part", Some(0))]);
    assert!(leaks(&e.to_bytes().unwrap(), "an answer").is_empty());
}

#[test]
fn comments_can_be_left_out_of_the_picture() {
    let b = one(&text_at(100, 700, "Words"), dictionary! {});
    let mut d = open(&b);
    let plain = d.render(0, 1., None).unwrap();
    for a in [NewAnnot::Square { rect: r(100., 200., 80., 40.), color: RED, width: 4. }, NewAnnot::Highlight { rects: vec![r(98., 80., 60., 16.)], color: GREEN }] {
        d.add_annot(0, &a).unwrap();
    }
    let with = d.render(0, 1., None).unwrap();
    assert!(with != plain && d.render_bare(0, 1., None).unwrap() == plain);
    assert!(d.render(0, 1., None).unwrap() == with, "they come back");
    assert_eq!(dicts(&d.to_bytes().unwrap()).iter().map(|x| x.get(b"F").unwrap().as_i64().unwrap()).collect::<Vec<_>>(), [4, 4]);
}

#[test]
fn erasing_keeps_the_look() {
    let mut d = open(&one("", dictionary! {}));
    d.add_annot(0, &NewAnnot::Ink { strokes: vec![vec![(100., 200.), (300., 200.)]], color: RED, width: 4. }).unwrap();
    d.set_looks(0, &[0], &Look { dash: Some(Dash::Dashed), opacity: Some(0.5), ..look() }).unwrap();
    assert_eq!(d.erase_ink(0, &[(200., 190.), (200., 210.)], 10.).unwrap(), 1);
    let (_, pics) = both(&mut d);
    for (who, p) in &pics {
        let on = |a: i32, b: i32| (a..b).filter(|x| like(p.at(*x as f32, 200.), half(RED))).count();
        assert!(on(192, 208) == 0 && (40..75).contains(&on(102, 188)), "{who} {}", on(102, 188));
    }
}

#[test]
fn links_have_frames_and_open_more() {
    for (what, b) in pages() {
        let mut d = open(&b);
        let frame = LinkFrame { color: BLUE, width: 3., dash: Dash::Solid, under: false };
        let steps = [Target::View { page: 0, x: 50., y: 120., zoom: 2. }, Target::Web { url: "https://example.org/".into() }, Target::File { path: "other/plan b.pdf".into() }, Target::File { path: "list.csv".into() }];
        d.add_link_with(0, &[r(100., 100., 120., 40.)], &steps, Some(&frame)).unwrap();
        d.add_link(0, &[r(100., 200., 120., 40.)], &Target::Page(Place { page: 0, y: Some(33.) })).unwrap();
        let (out, pics) = both(&mut d);
        for (who, p) in &pics {
            assert!(like(p.at(160., 101.), BLUE) && like(p.at(101., 120.), BLUE) && like(p.at(160., 106.), PAPER) && like(p.at(160., 201.), PAPER), "{who}, {what}");
        }
        let mut e = open(&out);
        let l = e.link_about(0, 0).unwrap();
        assert_eq!(l.frame, frame);
        assert_eq!(l.steps[1..], steps[1..]);
        assert!(matches!(l.steps[0], Target::View { page: 0, x, y, zoom } if (x - 50.).abs() < 0.5 && (y - 120.).abs() < 0.5 && zoom == 2.), "{what} {:?}", l.steps[0]);
        let l = e.link_about(0, 1).unwrap();
        assert!(l.frame.width == 0. && matches!(l.steps[..], [Target::Page(Place { page: 0, y: Some(y) })] if (y - 33.).abs() < 0.5), "{l:?}");
        // Dashed, a line below, moved, and gone.
        e.set_link_frame(0, &[1], &LinkFrame { color: RED, width: 2., dash: Dash::Dashed, under: false }).unwrap();
        e.set_link_frame(0, &[0], &LinkFrame { color: RED, width: 2., dash: Dash::Solid, under: true }).unwrap();
        e.move_link(0, 0, r(100., 100., 200., 60.)).unwrap();
        let (out, pics) = both(&mut e);
        assert!(open(&out).link_about(0, 0).unwrap().frame.under && open(&out).link_about(0, 1).unwrap().frame.dash == Dash::Dashed);
        for (who, p) in &pics {
            let on = (102..218).filter(|x| like(p.at(*x as f32, 201.), RED)).count();
            assert!((50..90).contains(&on), "dashes, {who}, {what}: {on}");
        }
        e.set_link_frame(0, &[0, 1], &LinkFrame { width: 0., ..frame }).unwrap();
        e.set_link_steps(0, 0, &[Target::Web { url: "example.org".into() }]).unwrap();
        let (out, pics) = both(&mut e);
        assert!(pics.iter().all(|(_, p)| p.count(r(95., 95., 220., 160.), RED) == 0));
        assert_eq!(open(&out).link_about(0, 0).unwrap().steps, [Target::Web { url: "https://example.org".into() }]);
        assert!(e.set_link_steps(0, 0, &[]).is_err() && e.set_link_steps(0, 0, &[Target::File { path: "https://x.y".into() }]).is_err());
    }
}

#[test]
fn files_of_links_are_named_from_the_folder_of_the_document() {
    let dir = root().join("tmp/t").join(format!("links-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("in/more")).unwrap();
    let at = dir.join("in/doc.pdf");
    std::fs::write(&at, one("", dictionary! {})).unwrap();
    let mut d = eng().open(&at, None).unwrap();
    for (file, says) in [(dir.join("in/more/a.txt"), "more/a.txt"), (dir.join("b.pdf"), "../b.pdf")] {
        d.add_link(0, &[r(1., 1., 20., 20.)], &Target::File { path: file.to_str().unwrap().into() }).unwrap();
        let last = d.links(0).unwrap().len() - 1;
        assert_eq!(d.links(0).unwrap()[last].to, Target::File { path: says.into() });
        assert_eq!(d.link_about(0, last).unwrap().steps, [Target::File { path: says.into() }]);
    }
    assert_eq!(d.linked_file("more/a.txt"), dir.join("in").join("more/a.txt"));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn bookmarks_from_samples() {
    let mut m = Mk::new();
    let line = |size: i32, y: i32, s: &str| format!("BT /F1 {size} Tf 72 {y} Td ({s}) Tj ET\n");
    m.page(&(line(24, 720, "First part") + &line(16, 660, "A step") + &line(11, 600, "Plain words here") + &line(16, 560, "Draft: leave me out")), helv(), dictionary! {});
    m.page(&(line(16, 720, "Another step") + &line(24, 560, "Second part") + &line(18, 460, "Not like them")), helv(), dictionary! {});
    let mut d = open(&m.done());
    let all: Vec<Passage> = (0..2).flat_map(|i| d.passages(i).unwrap()).collect();
    let like = |t: &str, level: usize| { let p = all.iter().find(|p| p.text == t).unwrap(); TextSample { size: p.size, bold: p.bold, family: p.family.clone(), color: p.color, level } };
    let said = |v: Vec<Heading>| v.iter().map(|h| format!("{}{}", h.level, h.title)).collect::<Vec<_>>();
    let samples = [like("First part", 0), like("A step", 1)];
    assert_eq!(said(like_samples(&all, &samples, &["draft".into(), " ".into()])), ["0First part", "1A step", "1Another step", "0Second part"]);
    assert_eq!(said(like_samples(&all, &samples[1..], &["raft".into()])), ["0A step", "0Draft: leave me out", "0Another step"]);
}

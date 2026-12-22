//! Several objects at once, opacity, order, cropping, copies, and shapes.
mod kit;
use kit::*;

const RED: [u8; 3] = [255, 0, 0];
const GREEN: [u8; 3] = [0, 200, 0];
const BLUE: [u8; 3] = [0, 0, 255];
const WHITE: [u8; 3] = [255; 3];

/// A red and a green square that overlap, each clipped, and a line of text.
fn squares(more: Dictionary) -> Vec<u8> {
    let s = "q 90 590 120 120 re W n 1 0 0 rg 100 600 100 100 re f Q\nq 0 0.784 0 rg 150 550 100 100 re f Q\n";
    one(&format!("{s}{}", text_at(300, 500, "Words stay")), more)
}
fn slide(id: usize, dx: f32, dy: f32) -> Moved {
    Moved { id, m: [1.0, 0.0, 0.0, 1.0, dx, dy] }
}
/// The page as two programs draw it, after saving.
fn both(d: &mut Doc) -> [Pic; 2] {
    let b = d.to_bytes().unwrap();
    [poppler(&b, 0), engine_pic(&mut open(&b), 0)]
}

#[test]
fn moves_objects_and_text_in_one_step() {
    let mut d = open(&squares(dictionary! {}));
    let words = find(&mut d, 0, "Words").id;
    // Red is at 100,92 and green at 150,142 from the top left, 100 wide and high.
    d.arrange(0, &[slide(0, 200.0, 0.0), slide(1, 0.0, 300.0)], &[slide(words, 20.0, 40.0)]).unwrap();
    for p in both(&mut d) {
        assert!(like(p.at(350.0, 140.0), RED) && like(p.at(200.0, 480.0), GREEN) && like(p.at(120.0, 110.0), WHITE));
    }
    let t = find(&mut d, 0, "Words");
    assert!((t.rect.x - 320.0).abs() < 1.5, "{:?}", t.rect);
    assert!(d.undo().unwrap() && !d.undo().unwrap());
    assert!(like(engine_pic(&mut d, 0).at(120.0, 110.0), RED));
}

#[test]
fn turns_and_mirrors_on_turned_pages() {
    for rot in [0, 90, 180, 270] {
        let mut d = open(&squares(dictionary! { "Rotate" => rot, "MediaBox" => ints(&[-20, -30, 700, 900]), "CropBox" => ints(&[10, 20, 610, 720]) }));
        let o = d.objects(0).unwrap();
        let (red, green) = (o[0].rect, o[1].rect);
        // A quarter turn around the middle leaves a square where it was; doubled in width it is twice as wide as displayed.
        let mid = (red.x + red.w / 2.0, red.y + red.h / 2.0);
        d.arrange(0, &[Moved { id: 0, m: [0.0, 1.0, -1.0, 0.0, mid.0 + mid.1, mid.1 - mid.0] }], &[]).unwrap();
        assert!(close(d.objects(0).unwrap()[0].rect, red, 0.6), "{rot}");
        d.arrange(0, &[Moved { id: 1, m: [0.5, 0.0, 0.0, 1.0, green.x * 0.5, 0.0] }], &[]).unwrap();
        let now = d.objects(0).unwrap()[1].rect;
        assert!(close(now, r(green.x, green.y, green.w / 2.0, green.h), 0.6), "{rot}: {now:?} {green:?}");
        assert!(poppler_text(&d.to_bytes().unwrap()).contains("Words stay"));
    }
}

#[test]
fn opacity_can_be_set_again() {
    let mut d = open(&squares(dictionary! {}));
    d.set_alpha(0, &[1], 0.5).unwrap();
    assert!((d.objects(0).unwrap()[1].alpha - 0.5).abs() < 0.01);
    for p in both(&mut d) {
        assert!(like(p.at(230.0, 220.0), [127, 228, 127]), "{:?}", p.at(230.0, 220.0));
        // Red shines through where both are.
        assert!(like(p.at(175.0, 170.0), [127, 100, 0]), "{:?}", p.at(175.0, 170.0));
    }
    d.set_alpha(0, &[1], 1.0).unwrap();
    assert!(both(&mut d).iter().all(|p| like(p.at(175.0, 170.0), GREEN)));
}

#[test]
fn front_and_back() {
    let mut d = open(&squares(dictionary! {}));
    assert!(like(engine_pic(&mut d, 0).at(175.0, 170.0), GREEN));
    d.order(0, &[0], true).unwrap();
    assert!(both(&mut d).iter().all(|p| like(p.at(175.0, 170.0), RED) && like(p.at(230.0, 220.0), GREEN)));
    let red = d.objects(0).unwrap().into_iter().last().unwrap().id;
    d.order(0, &[red], false).unwrap();
    assert!(both(&mut d).iter().all(|p| like(p.at(175.0, 170.0), GREEN) && like(p.at(110.0, 100.0), RED)));
    // On a coloured page the back is in front of the colour.
    let mut d = open(&one("0 0 1 rg 0 0 612 792 re f 1 0 0 rg 100 600 100 100 re f 0 0.784 0 rg 150 550 100 100 re f", dictionary! {}));
    d.order(0, &[2], false).unwrap();
    for p in both(&mut d) {
        assert!(like(p.at(175.0, 170.0), RED) && like(p.at(230.0, 220.0), GREEN) && like(p.at(20.0, 20.0), BLUE), "{:?} {:?} {:?}", p.at(175.0, 170.0), p.at(230.0, 220.0), p.at(20.0, 20.0));
    }
}

/// Squares of 100, each 30 further to the right and up, so that each covers a part of those before it.
fn stairs(n: usize) -> String {
    ["1 0 0", "0 0.784 0", "0 0 1", "1 0 1"][..n].iter().enumerate().map(|(i, c)| format!("q {c} rg {} {} 100 100 re f Q\n", 100 + i * 30, 500 + i * 30)).collect()
}
const PINK: [u8; 3] = [255, 0, 255];
/// The colours where all three squares, the first two, and the last two are.
fn seen(p: &Pic) -> [[u8; 3]; 3] {
    [p.at(180., 212.), p.at(140., 240.), p.at(220., 175.)].map(|c| [RED, GREEN, BLUE, PINK, WHITE].into_iter().find(|w| like(c, *w)).unwrap_or(c))
}
fn all_see(d: &mut Doc, want: [[u8; 3]; 3]) {
    for p in both(d) {
        assert_eq!(seen(&p), want);
    }
}

#[test]
fn one_step_forward_and_back() {
    for more in [dictionary! {}, dictionary! { "MediaBox" => ints(&[0, 0, 700, 900]), "CropBox" => ints(&[0, 0, 612, 792]) }] {
        let mut d = open(&one(&format!("{}{}", stairs(3), text_at(300, 300, "Words stay")), more));
        all_see(&mut d, [BLUE, GREEN, BLUE]);
        assert_eq!(d.step_order(0, &[0], true).unwrap(), [1]);
        all_see(&mut d, [BLUE, RED, BLUE]);
        assert_eq!(d.step_order(0, &[1], true).unwrap(), [2]);
        all_see(&mut d, [RED, RED, BLUE]);
        // There is nothing left to pass, and that is no change.
        assert!(d.step_order(0, &[2], true).unwrap_err().to_string().contains("Nothing lies over"));
        assert_eq!(d.step_order(0, &[2], false).unwrap(), [1]);
        all_see(&mut d, [BLUE, RED, BLUE]);
        assert!(poppler_text(&d.to_bytes().unwrap()).contains("Words stay"));
        for want in [[RED, RED, BLUE], [BLUE, RED, BLUE], [BLUE, GREEN, BLUE]] {
            assert!(d.undo().unwrap());
            all_see(&mut d, want);
        }
        assert!(!d.undo().unwrap());
    }
}
#[test]
fn a_step_passes_only_what_overlaps() {
    // The second square is far away from the others.
    let mut d = open(&one("1 0 0 rg 100 500 100 100 re f 0 0 0 rg 400 100 50 50 re f 0 0.784 0 rg 130 530 100 100 re f", dictionary! {}));
    assert_eq!(d.step_order(0, &[0], true).unwrap(), [2]);
    assert!(both(&mut d).iter().all(|p| like(p.at(180., 212.), RED) && like(p.at(425., 667.), [0; 3])));
    assert!(d.step_order(0, &[1], false).unwrap_err().to_string().contains("under"), "nothing lies under it");
    // The colour of the page is no thing to lie under.
    let mut d = open(&one("0 0 1 rg 0 0 612 792 re f 1 0 0 rg 100 600 100 100 re f", dictionary! {}));
    assert!(d.step_order(0, &[1], false).is_err() && !d.undo().unwrap());
}
#[test]
fn several_objects_step_together() {
    let mut d = open(&one(&stairs(4), dictionary! {}));
    // Red and green pass blue, and green stays over red.
    assert_eq!(d.step_order(0, &[1, 0], true).unwrap(), [2, 1]);
    all_see(&mut d, [GREEN, GREEN, PINK]);
    assert_eq!(d.step_order(0, &[1, 2], false).unwrap(), [0, 1]);
    all_see(&mut d, [BLUE, GREEN, PINK]);
    // Red comes to the pink one, which is chosen too. They never pass each other.
    assert_eq!(d.step_order(0, &[0, 3], true).unwrap(), [1, 3]);
    assert_eq!(d.step_order(0, &[1, 3], true).unwrap(), [2, 3]);
    assert!(d.step_order(0, &[2, 3], true).is_err());
    all_see(&mut d, [RED, RED, PINK]);
}
#[test]
fn a_step_past_a_clipped_drawing_cuts_nothing() {
    // Green can only be seen in a small part. What passes it keeps all of itself.
    let mut d = open(&one("1 0 0 rg 100 500 100 100 re f q 140 540 40 40 re W n 0 0.784 0 rg 130 530 100 100 re f Q", dictionary! {}));
    assert_eq!(d.step_order(0, &[0], true).unwrap(), [1]);
    for p in both(&mut d) {
        assert!(like(p.at(110., 285.), RED) && like(p.at(160., 232.), RED) && like(p.at(190., 200.), RED));
    }
    // Green also limits everything after it, and goes on doing so.
    let mut d = open(&one("1 0 0 rg 100 500 100 100 re f 0 0.784 0 rg 130 530 100 100 re W f 0 0 1 rg 0 540 612 20 re f", dictionary! {}));
    assert_eq!(d.step_order(0, &[0], true).unwrap(), [1]);
    for p in both(&mut d) {
        assert!(like(p.at(180., 200.), RED) && like(p.at(220., 200.), GREEN) && like(p.at(220., 242.), BLUE) && like(p.at(400., 242.), WHITE) && like(p.at(110., 242.), RED));
    }
}

/// A page with a group of squares that is drawn as it is and once more at half the size, between other things.
fn grouped(before: &str, group: &str, after: &str, more: Dictionary) -> Vec<u8> {
    let mut f = lopdf::Document::load_mem(&one(&format!("{before}\nq /G Do Q\nq 0.5 0 0 0.5 300 0 cm /G Do Q\n{after}"), dictionary! {})).unwrap();
    let mut form = dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => ints(&[0, 0, 612, 792]) };
    more.into_iter().for_each(|(k, v)| form.set(k, v));
    let id = f.add_object(lopdf::Stream::new(form, group.as_bytes().to_vec()));
    let page = f.page_iter().next().unwrap();
    f.get_dictionary_mut(page).unwrap().set("Resources", dictionary! { "XObject" => dictionary! { "G" => id }, "ExtGState" => dictionary! { "Half" => dictionary! { "ca" => 0.5 } } });
    let mut out = vec![];
    f.save_to(&mut out).unwrap();
    out
}
/// The same places in the smaller copy of the group.
fn small(p: &Pic) -> [[u8; 3]; 3] {
    [(180., 212.), (140., 240.), (220., 175.)].map(|(x, y)| p.at(300. + x / 2., 396. + y / 2.)).map(|c| [RED, GREEN, BLUE, PINK, WHITE].into_iter().find(|w| like(c, *w)).unwrap_or(c))
}
#[test]
fn steps_inside_of_a_group() {
    let mut d = open(&grouped("", &stairs(3), "", dictionary! {}));
    assert_eq!(d.objects(0).unwrap().len(), 6);
    assert_eq!(d.step_order(0, &[0], true).unwrap(), [1]);
    for p in both(&mut d) {
        assert_eq!((seen(&p), small(&p)), ([BLUE, RED, BLUE], [BLUE, GREEN, BLUE]), "only the one that was chosen");
    }
    assert_eq!(d.step_order(0, &[5], false).unwrap(), [4]);
    for p in both(&mut d) {
        assert_eq!((seen(&p), small(&p)), ([BLUE, RED, BLUE], [GREEN, GREEN, GREEN]));
    }
    assert!(d.undo().unwrap() && d.undo().unwrap() && !d.undo().unwrap());
    // What is see-through as a whole would become fainter twice.
    let see = dictionary! { "Group" => dictionary! { "S" => "Transparency" } };
    let mut d = open(&grouped("/Half gs", &stairs(3), "", see));
    let was = both(&mut d);
    match d.step_order(0, &[0], true) {
        Ok(_) => both(&mut d).iter().zip(&was).for_each(|(p, w)| assert_eq!(p.at(110., 285.), w.at(110., 285.))),
        Err(e) => assert!(e.to_string().contains("see-through") && !d.undo().unwrap(), "{e}"),
    }
}
#[test]
fn steps_past_a_whole_group() {
    let pink = "1 0 1 rg 100 500 160 160 re f";
    // From under the group to over all of it, and back.
    let mut d = open(&grouped(pink, &stairs(3), "", dictionary! {}));
    assert_eq!(d.step_order(0, &[0], true).unwrap(), [3]);
    all_see(&mut d, [PINK; 3]);
    assert_eq!(d.step_order(0, &[3], false).unwrap(), [0]);
    all_see(&mut d, [BLUE, GREEN, BLUE]);
    // Something of the group leaves it when it passes something that is outside.
    let mut d = open(&grouped("", &stairs(3), pink, dictionary! {}));
    let n = d.objects(0).unwrap().len();
    assert_eq!(d.step_order(0, &[2], true).unwrap(), [n - 1]);
    for p in both(&mut d) {
        assert_eq!((seen(&p), small(&p)), ([BLUE, PINK, BLUE], [BLUE, GREEN, BLUE]));
    }
}

#[test]
fn crops_and_replaces_pictures() {
    let mut d = sample("pictures.pdf");
    let o = d.objects(0).unwrap().into_iter().find(|o| o.kind == "image").unwrap();
    let half = Rect { w: o.rect.w / 2.0, ..o.rect };
    d.crop_object(0, o.id, half).unwrap();
    let mut d = round(&mut d);
    let now = d.objects(0).unwrap();
    assert!(close(now.iter().find(|x| x.id == o.id).unwrap().rect, half, 1.0), "{now:?}");
    d.undo().unwrap();
    // A tall green picture ends up in the middle, as high as the old one.
    let mut d = sample("pictures.pdf");
    let green = image::RgbImage::from_pixel(10, 100, image::Rgb(GREEN));
    let mut png = std::io::Cursor::new(vec![]);
    green.write_to(&mut png, image::ImageFormat::Png).unwrap();
    d.replace_picture(0, o.id, png.get_ref()).unwrap();
    let r = o.rect;
    for p in both(&mut d) {
        assert!(like(p.at(r.x + r.w / 2.0, r.y + r.h / 2.0), GREEN));
        assert!(!like(p.at(r.x + r.w / 2.0 - r.h * 0.3, r.y + r.h / 2.0), GREEN));
    }
}

#[test]
fn copies_to_another_document() {
    let mut a = sample("pictures.pdf");
    let o = a.objects(0).unwrap().into_iter().find(|o| o.kind == "image").unwrap();
    let c = a.copy_objects(0, &[o.id], &[]).unwrap();
    let mut b = open(&squares(dictionary! { "Rotate" => 90 }));
    let at = b.paste(0, &c, 5.0, 7.0).unwrap();
    assert!(close(at, Rect { x: o.rect.x + 5.0, y: o.rect.y + 7.0, ..o.rect }, 0.5));
    let (src, new) = (engine_pic(&mut a, 0), both(&mut b));
    for (fx, fy) in [(0.2, 0.3), (0.7, 0.4), (0.5, 0.8)] {
        let (x, y) = (o.rect.x + o.rect.w * fx, o.rect.y + o.rect.h * fy);
        for p in &new {
            assert!(like(src.at(x, y), p.at(x + 5.0, y + 7.0)), "{:?} {:?}", src.at(x, y), p.at(x + 5.0, y + 7.0));
        }
    }
    // It is one object there, and can be moved on its own.
    let id = b.objects(0).unwrap().last().unwrap().id;
    b.arrange(0, &[slide(id, 30.0, 0.0)], &[]).unwrap();
}

#[test]
fn saves_a_picture_out() {
    let mut d = sample("pictures.pdf");
    let mut kinds = vec![];
    for o in d.objects(0).unwrap().into_iter().filter(|o| o.kind == "image") {
        let (data, kind) = d.object_picture(0, o.id).unwrap();
        let i = image::load_from_memory(&data).unwrap();
        assert!(i.width() > 10 && i.height() > 10);
        kinds.push(kind);
    }
    assert!(!kinds.is_empty());
    let (data, kind) = open(&squares(dictionary! {})).object_picture(0, 1).unwrap();
    let i = image::load_from_memory(&data).unwrap().to_rgb8();
    assert!(kind == "png" && like(i.get_pixel(i.width() / 2, i.height() / 2).0, GREEN));
}

fn shape(kind: &str, points: &[(f32, f32)]) -> Shape {
    Shape { kind: kind.into(), points: points.to_vec(), fill: Some(GREEN), border: Some(BLUE), width: 6.0, ..Shape::default() }
}

#[test]
fn shapes_can_be_changed_after_saving() {
    for rot in [0, 90] {
        let mut d = open(&one(&text_at(72, 700, "Words stay"), dictionary! { "Rotate" => rot, "CropBox" => ints(&[10, 20, 610, 780]) }));
        let s = shape("rect", &[(200., 300.), (300., 300.), (200., 350.)]);
        d.add_shape(0, &s, 1.0).unwrap();
        let mut d = round(&mut d);
        for p in both(&mut d) {
            assert!(like(p.at(250.0, 325.0), GREEN) && like(p.at(200.0, 325.0), BLUE) && like(p.at(250.0, 349.0), BLUE), "{rot}");
        }
        // Moved and doubled, its description follows.
        let o = d.objects(0).unwrap().pop().unwrap();
        d.arrange(0, &[Moved { id: o.id, m: [2.0, 0.0, 0.0, 2.0, -200.0, -300.0] }], &[]).unwrap();
        let mut d = round(&mut d);
        let o = d.objects(0).unwrap().pop().unwrap();
        let mut now = o.shape.unwrap();
        assert!((now.points[1].0 - 400.0).abs() < 0.1 && (now.points[2].1 - 400.0).abs() < 0.1 && (now.width - 12.0).abs() < 0.1, "{now:?}");
        now.fill = Some(RED);
        now.kind = "ellipse".into();
        d.set_shape(0, o.id, &now, 0.5).unwrap();
        let mut d = round(&mut d);
        assert!((d.objects(0).unwrap().pop().unwrap().alpha - 0.5).abs() < 0.01);
        for p in both(&mut d) {
            assert!(like(p.at(300.0, 350.0), [255, 127, 127]) && like(p.at(205.0, 303.0), WHITE), "{:?}", p.at(300.0, 350.0));
        }
        assert!(poppler_text(&d.to_bytes().unwrap()).contains("Words stay"));
    }
}

#[test]
fn every_kind_of_shape_is_drawn() {
    let line = [(100., 100.), (200., 180.), (300., 100.)];
    for (kind, points, inside) in [("line", &line[..2], None), ("polyline", &line, None), ("curve", &line, None), ("polygon", &line, Some((200., 120.))), ("rounded", &[(100., 100.), (300., 100.), (100., 200.)], Some((200., 150.))), ("ellipse", &[(100., 100.), (300., 100.), (100., 200.)], Some((200., 150.)))] {
        for dash in ["solid", "dashed", "dotted"] {
            let mut d = open(&one("", dictionary! {}));
            d.add_shape(0, &Shape { dash: dash.into(), radius: 20.0, end: true, ..shape(kind, points) }, 1.0).unwrap();
            for p in both(&mut d) {
                assert!(p.count(r(80., 80., 250., 150.), BLUE) > 200, "{kind} {dash}");
                if let Some((x, y)) = inside {
                    assert!(like(p.at(x, y), GREEN), "{kind}");
                }
            }
        }
    }
    assert!(open(&one("", dictionary! {})).add_shape(0, &shape("star", &line), 1.0).is_err());
}

#[test]
fn two_colours_run_into_each_other() {
    let mut d = open(&one("", dictionary! { "Rotate" => 90 }));
    let s = Shape { fill: Some(RED), fill2: Some(BLUE), angle: 90.0, border: None, ..shape("rect", &[(100., 100.), (300., 100.), (100., 300.)]) };
    d.add_shape(0, &s, 1.0).unwrap();
    for p in both(&mut d) {
        assert!(like(p.at(200.0, 105.0), RED) && like(p.at(200.0, 295.0), BLUE) && like(p.at(200.0, 200.0), [127, 0, 127]));
    }
}

#[test]
fn redaction_forgets_the_description_of_a_shape() {
    let mut d = open(&one("", dictionary! {}));
    d.add_shape(0, &shape("polygon", &[(100., 100.), (300., 100.), (200., 300.)]), 1.0).unwrap();
    d.redact(0, &[r(150., 90., 300., 100.)]).unwrap();
    let b = d.to_bytes().unwrap();
    let f = load(&b);
    assert!(!f.objects.values().any(|o| matches!(o, Object::Stream(s) if s.dict.has(b"PieceInfo"))));
}

#[test]
fn what_lies_above_all_text_says_so() {
    let mut d = sample("report.pdf");
    // The lines of its table are drawn before the end of the text.
    assert!(d.objects(0).unwrap().iter().all(|o| !o.over));
    let white = Shape { cover: true, fill: Some([255; 3]), border: None, width: 0.0, ..shape("rect", &[(57.0, 105.0), (300.0, 105.0), (57.0, 140.0)]) };
    d.add_shape(0, &white, 1.0).unwrap();
    let last = |d: &mut Doc| d.objects(0).unwrap().into_iter().next_back().unwrap();
    assert!(last(&mut d).over && last(&mut d).shape.is_some_and(|s| s.cover));
    // New text goes above it again.
    d.add_text(0, 60.0, 110.0, None, "above", &Restyle::default()).unwrap();
    assert!(d.objects(0).unwrap().iter().filter(|o| o.shape.is_some()).all(|o| !o.over));
}

#[test]
fn colours_run_over_others_and_from_the_middle() {
    for turn in [0, 90] {
        let mut d = open(&one("", dictionary! { "Rotate" => turn }));
        let base = Shape { fill: Some(RED), fill2: Some(BLUE), border: None, ..Shape::default() };
        let line = Shape { angle: 0.0, more: vec![(0.5, GREEN)], ..Shape { kind: "rect".into(), points: vec![(50., 50.), (250., 50.), (50., 150.)], ..base.clone() } };
        let round = Shape { radial: true, more: vec![(0.5, GREEN)], ..Shape { kind: "ellipse".into(), points: vec![(50., 200.), (250., 200.), (50., 300.)], ..base.clone() } };
        d.add_shape(0, &line, 1.0).unwrap();
        d.add_shape(0, &round, 1.0).unwrap();
        for p in both(&mut d) {
            assert!(like(p.at(53., 100.), RED) && like(p.at(150., 100.), GREEN) && like(p.at(247., 100.), BLUE), "{turn}: {:?}", [p.at(53., 100.), p.at(150., 100.), p.at(247., 100.)]);
            assert!(like(p.at(150., 250.), RED) && like(p.at(200., 250.), GREEN) && like(p.at(150., 226.), GREEN) && like(p.at(246., 250.), BLUE) && like(p.at(150., 298.), BLUE), "{turn}");
            assert!(like(p.at(60., 210.), [255; 3]), "outside of it is nothing");
        }
        let o = d.objects(0).unwrap();
        assert_eq!((o[0].shape.as_ref().unwrap().more.len(), o[1].shape.as_ref().unwrap().radial), (1, true));
    }
}

#[test]
fn a_turned_shape_keeps_its_way_when_a_colour_changes() {
    let mut d = open(&one("", dictionary! {}));
    d.add_shape(0, &Shape { fill: Some(RED), fill2: Some(BLUE), angle: 0.0, border: None, ..shape("rect", &[(100., 100.), (300., 100.), (100., 300.)]) }, 1.0).unwrap();
    d.arrange(0, &[Moved { id: 0, m: [0.0, 1.0, -1.0, 0.0, 400.0, 0.0] }], &[]).unwrap();
    let s = d.objects(0).unwrap()[0].shape.clone().unwrap();
    assert!((s.angle - 90.0).abs() < 0.1, "{s:?}");
    d.set_shape(0, 0, &Shape { fill: Some(GREEN), ..s }, 1.0).unwrap();
    for p in both(&mut d) {
        assert!(like(p.at(200., 105.), GREEN) && like(p.at(200., 295.), BLUE), "{:?}", [p.at(200., 105.), p.at(200., 295.)]);
    }
}

/// A page with a drawing or a shading of another program.
fn foreign(content: &str, more: Dictionary, shading: Option<Dictionary>) -> Doc {
    let mut m = Mk::new();
    let mut res = helv();
    if let Some(s) = shading {
        res.set("Shading", dictionary! { "S1" => s });
    }
    m.page(&format!("{content}\n{}", text_at(100, 100, "Text after it")), res, more);
    open(&m.done())
}
fn blend(kind: i64, coords: &[i64], extend: bool) -> Dictionary {
    let half = |a: [i64; 3], b: [i64; 3]| Object::from(dictionary! { "FunctionType" => 2, "Domain" => ints(&[0, 1]), "C0" => ints(&a), "C1" => ints(&b), "N" => 1 });
    let f = dictionary! { "FunctionType" => 3, "Domain" => ints(&[0, 1]), "Functions" => vec![half([1, 0, 0], [1, 1, 0]), half([1, 1, 0], [0, 0, 1])], "Bounds" => vec![0.25.into()], "Encode" => ints(&[0, 1, 0, 1]) };
    dictionary! { "ShadingType" => kind, "ColorSpace" => "DeviceRGB", "Coords" => ints(coords), "Function" => f, "Extend" => vec![extend.into(), extend.into()] }
}

fn paint(more: &[(f32, [u8; 3])]) -> Paint {
    Paint { fill: GREEN, fill2: Some(BLUE), more: more.to_vec(), ..Paint::default() }
}

#[test]
fn drawings_of_others_get_colours_that_run() {
    // In a scale of their own, with an outline, and as part of a group.
    for turn in [0, 90, 180] {
        for (content, stroked) in [("0.5 g 100 400 200 100 re f", false), ("q 2 0 0 0.5 0 0 cm 1 0 0 RG 0.5 g 1 w 50 800 100 200 re B Q", true), ("0.5 g 100 400 m 300 400 l 300 500 l 100 500 l b*", true)] {
            let mut d = foreign(content, dictionary! { "Rotate" => turn }, None);
            let o = d.objects(0).unwrap().remove(0);
            assert!(o.filled && o.kind == "path" && o.paint.as_ref().is_some_and(|p| p.fill == [128; 3] && p.fill2.is_none()), "{o:?}");
            let r = o.rect;
            d.set_paint(0, 0, &paint(&[])).unwrap();
            let (y, x0, x1) = (r.y + r.h / 2.0, r.x + 10.0, r.x + r.w - 10.0);
            for p in both(&mut d) {
                assert!(like(p.at(x0, y), GREEN) && like(p.at(x1, y), BLUE), "{turn} {content}: {:?} {:?}", p.at(x0, y), p.at(x1, y));
                assert!(like(p.at(r.x - 5.0, y), [255; 3]) && like(p.at(r.x + r.w + 5.0, y), [255; 3]));
            }
            let now = d.objects(0).unwrap();
            assert_eq!((now[0].kind.as_str(), now.len()), ("shading", 1 + stroked as usize));
            let g = now[0].paint.clone().unwrap();
            assert!(g.fill == GREEN && g.fill2 == Some(BLUE) && g.angle.abs() < 0.1 && g.more.is_empty(), "{g:?}");
            // And once more, now from the middle and over another colour.
            d.set_paint(0, 0, &Paint { radial: true, ..paint(&[(0.5, RED)]) }).unwrap();
            for p in both(&mut d) {
                assert!(like(p.at(r.x + r.w / 2.0, y), GREEN) && like(p.at(r.x + 4.0, r.y + 4.0), BLUE), "{turn} {content}");
            }
            assert!(poppler_text(&d.to_bytes().unwrap()).contains("Text after it"));
        }
    }
}

#[test]
fn one_colour_for_a_drawing_and_none_for_lines() {
    let mut d = foreign("q 0.5 g 100 400 200 100 re f Q 0 0 m 50 50 l S", dictionary! {}, None);
    d.set_paint(0, 0, &Paint { fill: BLUE, ..Paint::default() }).unwrap();
    let o = d.objects(0).unwrap();
    assert!(o[0].kind == "path" && o[0].paint.as_ref().unwrap().fill == BLUE && !o[1].filled, "{o:?}");
    assert!(both(&mut d).iter().all(|p| like(p.at(200., 340.), BLUE)));
    assert!(d.set_paint(0, 1, &paint(&[])).is_err());
}

#[test]
fn shadings_of_others_get_other_colours() {
    // One of our own colours, straight and round. What does not change stays: where it runs, and that it ends there.
    for (kind, coords, extend) in [(2, vec![100, 400, 300, 400], false), (3, vec![200, 450, 0, 200, 450, 100], true)] {
        let mut d = foreign("q 100 400 200 100 re W n /S1 sh Q", dictionary! {}, Some(blend(kind, &coords, extend)));
        let o = d.objects(0).unwrap().remove(0);
        let was = o.paint.clone().unwrap();
        assert!(was.fill == RED && was.fill2 == Some(BLUE) && was.radial == (kind == 3) && was.more.len() == 1, "{was:?}");
        assert!((was.more[0].0 - 0.25).abs() < 0.02 && like(was.more[0].1, [255, 255, 0]), "{was:?}");
        d.set_paint(0, 0, &Paint { fill: GREEN, ..was.clone() }).unwrap();
        for p in both(&mut d) {
            let start = if kind == 2 { (102., 340.) } else { (200., 342.) };
            assert!(like(p.at(start.0, start.1), GREEN) && like(p.at(297., 342.), BLUE), "{kind}");
        }
        let f = load(&d.to_bytes().unwrap());
        let has = |o: &Object| matches!(o, Object::Dictionary(_)) && format!("{o:?}").contains("Blend1");
        assert!(f.objects.values().any(has));
        // A colour between two others that is the one that was there anyway is known again.
        let half = Paint { fill: GREEN, fill2: Some(BLUE), more: vec![(0.5, [GREEN, BLUE].map(|c| c.map(|v| v / 2)).into_iter().reduce(|a, b| [a[0] + b[0], a[1] + b[1], a[2] + b[2]]).unwrap())], ..was.clone() };
        d.set_paint(0, 0, &half).unwrap();
        assert_eq!(d.objects(0).unwrap()[0].paint.as_ref().unwrap().more.len(), 1);
        // One colour in all of it, and then two again on the same way.
        d.set_paint(0, 0, &Paint { fill: BLUE, ..Paint::default() }).unwrap();
        let one = d.objects(0).unwrap()[0].paint.clone().unwrap();
        assert!(one.fill == BLUE && one.fill2.is_none() && one.radial == was.radial, "{one:?}");
        assert!(both(&mut d).iter().all(|p| like(p.at(120., 342.), BLUE) && like(p.at(297., 342.), BLUE)));
        d.set_paint(0, 0, &Paint { fill2: Some(GREEN), ..one }).unwrap();
        assert!(both(&mut d).iter().all(|p| like(p.at(297., 342.), GREEN)));
        // The other way round is only possible for one that fills all of its area.
        let other = Paint { radial: !was.radial, ..was };
        assert_eq!(d.set_paint(0, 0, &other).is_ok(), extend, "{kind}");
    }
}

#[test]
fn shadings_that_cannot_be_told_are_left_alone() {
    let odd = dictionary! { "ShadingType" => 1, "ColorSpace" => "DeviceRGB", "Function" => dictionary! { "FunctionType" => 2, "Domain" => ints(&[0, 1]), "N" => 1 } };
    let mut d = foreign("q 100 400 200 100 re W n /S1 sh Q", dictionary! {}, Some(odd));
    let o = d.objects(0).unwrap().remove(0);
    assert!(!o.filled && o.paint.is_none());
    let before = both(&mut d);
    assert!(d.set_paint(0, 0, &paint(&[])).is_err());
    assert!(before.iter().zip(both(&mut d)).all(|(a, b)| a.px == b.px) && !d.undo().unwrap());
}

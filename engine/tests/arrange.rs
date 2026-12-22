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
    let c = a.copy_objects(0, &[o.id]).unwrap();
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

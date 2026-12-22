//! Showing only a part of an object, showing all of it again, shadings, and pictures that are changed in another program.
mod kit;
use kit::*;

const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];
const WHITE: [u8; 3] = [255; 3];
const CIRCLE: &str = "200 150 m 200 177.6 177.6 200 150 200 c 122.4 200 100 177.6 100 150 c 100 122.4 122.4 100 150 100 c 177.6 100 200 122.4 200 150 c h W n";

fn saved(d: &mut Doc) -> Pic {
    poppler(&d.to_bytes().unwrap(), 0)
}
fn same(a: &Pic, b: &Pic) -> usize {
    a.px.chunks_exact(3).zip(b.px.chunks_exact(3)).filter(|(a, b)| !like([a[0], a[1], a[2]], [b[0], b[1], b[2]])).count()
}
fn only(d: &mut Doc, kind: &str) -> ObjView {
    let all: Vec<_> = d.objects(0).unwrap().into_iter().filter(|o| o.kind == kind).collect();
    assert_eq!(all.len(), 1, "{all:?}");
    all[0].clone()
}
/// A red picture of 100 by 100 points in the middle of a page with text, drawn inside `before` and `after`.
fn picture(before: &str, after: &str, more: Dictionary) -> Vec<u8> {
    let mut m = Mk::new();
    let px = m.stream(dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 4, "Height" => 4, "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8 }, &[255, 0, 0].repeat(16));
    let mut res = helv();
    res.set("XObject", dictionary! { "Im1" => px });
    m.page(&format!("{before} q 100 0 0 100 100 100 cm /Im1 Do Q {after}\n{}", text_at(72, 700, "Some text")), res, more);
    m.done()
}
fn shape(kind: &str, points: &[(f32, f32)]) -> Shape {
    Shape { kind: kind.into(), points: points.to_vec(), ..Shape::default() }
}

#[test]
fn every_shape_clips_and_can_be_taken_away_again() {
    // The picture is at 100, 592 to 200, 692 from the top.
    let shapes = [
        shape("ellipse", &[(100.0, 592.0), (200.0, 592.0), (100.0, 692.0)]),
        shape("rect", &[(130.0, 620.0), (170.0, 620.0), (130.0, 660.0)]),
        shape("rounded", &[(110.0, 600.0), (190.0, 600.0), (110.0, 680.0)]),
        shape("polygon", &[(150.0, 592.0), (200.0, 692.0), (100.0, 692.0)]),
        shape("polyline", &[(150.0, 592.0), (200.0, 692.0), (100.0, 692.0)]),
        shape("curve", &[(150.0, 600.0), (190.0, 640.0), (150.0, 685.0), (110.0, 640.0)]),
    ];
    for turn in [0, 90, 180, 270] {
        for s in &shapes {
            let file = picture("", "", dictionary! { "Rotate" => turn });
            let mut d = open(&file);
            let o = only(&mut d, "image");
            assert_eq!(o.clip, "");
            // The same place on the picture, however the page is turned.
            let (dx, dy) = (o.rect.x - 100.0, o.rect.y - 592.0);
            let s = Shape { points: s.points.iter().map(|p| (p.0 + dx, p.1 + dy)).collect(), ..s.clone() };
            let was = saved(&mut d);
            d.clip_objects(0, &[o.id], &s).unwrap();
            let now = saved(&mut d);
            assert_eq!(now.at(o.rect.x + 3.0, o.rect.y + 3.0), WHITE, "{turn} {}", s.kind);
            assert!(like(now.at(o.rect.x + 50.0, o.rect.y + 50.0), RED));
            assert!(poppler_text(&d.to_bytes().unwrap()).contains("Some text"));
            let mut d = open(&d.to_bytes().unwrap());
            assert_eq!(only(&mut d, "image").clip, "loose");
            assert_eq!(d.unclip_objects(0, &[o.id]).unwrap(), 0);
            assert_eq!(same(&saved(&mut d), &was), 0);
            assert_eq!(only(&mut d, "image").clip, "");
            d.undo().unwrap();
            assert_eq!(same(&saved(&mut d), &now), 0);
        }
    }
    let mut d = open(&picture("", "", dictionary! {}));
    assert!(d.clip_objects(0, &[0], &shape("rect", &[(300.0, 300.0), (340.0, 300.0), (300.0, 340.0)])).is_err());
    assert!(d.clip_objects(0, &[0], &shape("line", &[(300.0, 300.0), (340.0, 300.0)])).is_err());
    assert!(d.unclip_objects(0, &[0]).is_err());
}

#[test]
fn clippings_of_other_programs_go_where_that_is_safe() {
    let whole = saved(&mut open(&picture("", "", dictionary! {})));
    for (name, before, after) in [
        ("in a level", format!("q {CIRCLE}"), "Q"),
        ("in two levels", format!("q 90 90 60 200 re W n q {CIRCLE}"), "Q Q"),
        ("without a level", CIRCLE.to_string(), ""),
        ("a level that is never closed", format!("q {CIRCLE}"), ""),
    ] {
        let mut d = open(&picture(&before, after, dictionary! {}));
        let o = only(&mut d, "image");
        assert_eq!(o.clip, "loose", "{name}");
        d.unclip_objects(0, &[o.id]).unwrap();
        let now = saved(&mut d);
        assert!((0..100).step_by(9).all(|i| like(now.at(101.0 + i as f32, 595.0), RED)), "{name}");
        // Where the clipping has always hidden the text too, it still does.
        let text = |p: &Pic| p.count(r(70.0, 80.0, 80.0, 16.0), [0; 3]);
        assert_eq!(text(&now) == text(&whole), after == "Q" || after == "Q Q", "{name}");
    }
    // A clipping around the picture that is no smaller than it is none.
    assert_eq!(only(&mut open(&picture("q 100 100 100 100 re W n", "Q", dictionary! {})), "image").clip, "");
}

#[test]
fn a_clipping_around_a_group_stays() {
    let mut m = Mk::new();
    let two = m.form(dictionary! { "Resources" => dictionary! {}, "BBox" => ints(&[100, 100, 150, 200]) }, "1 0 0 rg 90 100 60 60 re f 0 0 1 rg 90 170 60 20 re f");
    let one = m.form(dictionary! { "Resources" => dictionary! {}, "BBox" => ints(&[300, 100, 350, 200]) }, &format!("q 1 0 0 1 200 0 cm {CIRCLE} 1 0 0 rg 100 100 100 100 re f Q"));
    m.page("/A Do /B Do", dictionary! { "XObject" => dictionary! { "A" => two, "B" => one } }, dictionary! {});
    let mut d = open(&m.done());
    let all = d.objects(0).unwrap();
    assert_eq!(all.iter().map(|o| o.clip.as_str()).collect::<Vec<_>>(), ["fixed", "fixed", "loose"]);
    assert!(d.unclip_objects(0, &[0]).unwrap_err().to_string().contains("group"));
    // The only thing in a form can be shown as a whole, even past the edge of the form.
    d.unclip_objects(0, &[2]).unwrap();
    let p = saved(&mut d);
    assert!(like(p.at(302.0, 594.0), RED) && like(p.at(398.0, 690.0), RED));
    assert!(like(p.at(120.0, 680.0), RED) && p.at(95.0, 680.0) == WHITE);
}

#[test]
fn shadings_are_objects() {
    let f = dictionary! { "FunctionType" => 2, "Domain" => ints(&[0, 1]), "C0" => ints(&[1, 0, 0]), "C1" => ints(&[0, 0, 1]), "N" => 1 };
    let sh = dictionary! { "ShadingType" => 2, "ColorSpace" => "DeviceRGB", "Coords" => ints(&[100, 0, 200, 0]), "Function" => f };
    let mut m = Mk::new();
    let mut res = helv();
    res.set("Shading", dictionary! { "S1" => sh });
    m.page(&format!("q 100 100 100 100 re W n /S1 sh Q {}", text_at(72, 700, "Some text")), res, dictionary! {});
    let file = m.done();
    let mut d = open(&file);
    let o = only(&mut d, "shading");
    assert!(close(o.rect, r(100.0, 592.0, 100.0, 100.0), 0.5), "{:?}", o.rect);
    assert!(d.unclip_objects(0, &[o.id]).is_err());
    d.arrange(0, &[Moved { id: o.id, m: [1.0, 0.0, 0.0, 1.0, 200.0, -100.0] }], &[]).unwrap();
    let p = saved(&mut d);
    assert!(like(p.at(303.0, 540.0), RED) && like(p.at(396.0, 540.0), BLUE) && p.at(150.0, 640.0) == WHITE);
    d.set_alpha(0, &[o.id], 0.0).unwrap();
    assert_eq!(saved(&mut d).at(303.0, 540.0), WHITE);
    d.undo().unwrap();
    d.clip_objects(0, &[o.id], &shape("ellipse", &[(300.0, 492.0), (400.0, 492.0), (300.0, 592.0)])).unwrap();
    let p = saved(&mut d);
    assert!(p.at(303.0, 495.0) == WHITE && like(p.at(303.0, 542.0), RED));
    d.delete_things(0, &[o.id], &[]).unwrap();
    assert_eq!(saved(&mut d).count(r(0.0, 200.0, 612.0, 500.0), WHITE), 612 * 500);
}

#[test]
fn a_clipped_shape_stays_clipped_when_its_look_changes() {
    let mut d = open(&one(&text_at(72, 700, "Some text"), dictionary! {}));
    let s = Shape { fill: Some(RED), ..shape("rect", &[(100.0, 300.0), (200.0, 300.0), (100.0, 400.0)]) };
    d.add_shape(0, &s, 1.0).unwrap();
    let id = only(&mut d, "path").id;
    d.clip_objects(0, &[id], &shape("ellipse", &[(100.0, 300.0), (200.0, 300.0), (100.0, 400.0)])).unwrap();
    d.set_shape(0, id, &Shape { fill: Some(BLUE), ..s }, 1.0).unwrap();
    let mut d = open(&d.to_bytes().unwrap());
    let p = saved(&mut d);
    assert!(p.at(103.0, 303.0) == WHITE && like(p.at(150.0, 350.0), BLUE));
    // The clipping goes along when it moves, and a copy has it too.
    d.arrange(0, &[Moved { id, m: [1.0, 0.0, 0.0, 1.0, 200.0, 0.0] }], &[]).unwrap();
    let c = d.copy_objects(0, &[id], &[]).unwrap();
    d.paste(0, &c, 0.0, 200.0).unwrap();
    let p = saved(&mut d);
    for y in [300.0, 500.0] {
        assert!(p.at(303.0, y + 3.0) == WHITE && like(p.at(350.0, y + 50.0), BLUE), "{y}");
    }
    assert_eq!(d.unclip_objects(0, &[id, id + 1]).unwrap(), 0);
    let p = saved(&mut d);
    assert!(like(p.at(303.0, 303.0), BLUE) && like(p.at(303.0, 503.0), BLUE));
}

#[test]
fn a_picture_goes_to_another_program_and_back() {
    // Red on the left and blue on the right, half of it see-through, turned by a quarter and drawn half solid.
    let mut m = Mk::new();
    let rgb: Vec<u8> = (0..20 * 10).flat_map(|i| if i % 20 < 10 { RED } else { BLUE }).collect();
    let mask: Vec<u8> = (0..20 * 10).map(|i| if i < 100 { 255 } else { 0 }).collect();
    let mask = m.stream(dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 20, "Height" => 10, "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8 }, &mask);
    let px = m.stream(dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 20, "Height" => 10, "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8, "SMask" => mask }, &rgb);
    let res = dictionary! { "XObject" => dictionary! { "Im1" => px }, "ExtGState" => dictionary! { "G" => dictionary! { "ca" => Object::Real(0.5) } } };
    m.page(&format!("q {CIRCLE} /G gs 0 100 -50 0 160 100 cm /Im1 Do Q"), res, dictionary! {});
    let mut d = open(&m.done());
    let o = only(&mut d, "image");
    let (data, kind) = d.picture_source(0, o.id).unwrap();
    assert_eq!(kind, "png");
    let i = image::load_from_memory(&data).unwrap().to_rgba8();
    assert_eq!(i.dimensions(), (20, 10));
    let at = |x, y| i.get_pixel(x, y).0;
    let near = |a: [u8; 4], b: [u8; 4]| a.iter().zip(b).all(|(a, b)| a.abs_diff(b) < 8);
    assert!(near(at(2, 2), [255, 0, 0, 255]) && near(at(17, 2), [0, 0, 255, 255]) && at(2, 8)[3] < 8, "{:?} {:?} {:?}", at(2, 2), at(17, 2), at(2, 8));
    // Moved in the meantime, it is still found by what it is.
    let mark = d.picture_mark(0, o.id).unwrap();
    d.arrange(0, &[Moved { id: o.id, m: [1.0, 0.0, 0.0, 1.0, 200.0, 0.0] }], &[]).unwrap();
    assert_eq!(d.find_picture(0, &[mark.clone()], o.rect).unwrap(), [o.id]);
    let mut new = vec![];
    image::RgbImage::from_pixel(20, 10, image::Rgb([0, 160, 0])).write_to(&mut std::io::Cursor::new(&mut new), image::ImageFormat::Png).unwrap();
    d.replace_picture(0, o.id, &new).unwrap();
    assert_eq!(d.find_picture(0, &[mark.clone()], o.rect).unwrap(), [0usize; 0]);
    assert_ne!(d.picture_mark(0, o.id).unwrap(), mark);
    let p = saved(&mut d);
    // Still half solid, in the same place and inside the same circle.
    assert!(like(p.at(340.0, 640.0), [127, 208, 127]) && p.at(305.0, 595.0) == WHITE, "{:?}", p.at(340.0, 640.0));
}

#[test]
fn what_lies_beside_the_page_can_be_brought_back() {
    let file = picture("", "", dictionary! {});
    let mut d = open(&file);
    let before = saved(&mut d);
    let shift = |d: &mut Doc, x: f32| {
        let o = only(d, "image");
        d.arrange(0, &[Moved { id: o.id, m: [1.0, 0.0, 0.0, 1.0, x, 0.0] }], &[]).unwrap();
        only(d, "image")
    };
    // Half of it on the page: its size is still that of all of it.
    let half = shift(&mut d, -150.0);
    assert!((half.rect.x + 50.0).abs() < 0.1 && (half.rect.w - 100.0).abs() < 0.1 && !half.away, "{half:?}");
    let gone = shift(&mut d, -3000.0);
    assert!((gone.rect.x + 3050.0).abs() < 0.1 && (gone.rect.w - 100.0).abs() < 0.1 && gone.away, "{gone:?}");
    let back = shift(&mut d, 3150.0);
    assert!((back.rect.x - 100.0).abs() < 0.1 && !back.away, "{back:?}");
    assert_eq!(same(&before, &saved(&mut d)), 0);
}

#[test]
fn a_clipping_is_moved_and_sized_and_the_picture_stays() {
    for turn in [0, 90, 180, 270] {
        // Clipped to a circle of the size of the picture, by another program.
        let file = picture(&format!("q {CIRCLE}"), "Q", dictionary! { "Rotate" => turn });
        let mut d = open(&file);
        let o = only(&mut d, "image");
        let part = o.part.expect("its clipping is known");
        assert!((part.x - o.rect.x).abs() < 1.0 && (part.w - 100.0).abs() < 1.0, "{turn} {part:?} {:?}", o.rect);
        let was = saved(&mut d);
        let to = Rect { x: part.x + 40.0, y: part.y + 20.0, w: 50.0, h: 60.0 };
        d.move_clip(0, o.id, to).unwrap();
        let now = saved(&mut d);
        // Only what is inside the smaller oval is left, and its corners are empty: it is still round.
        for (u, v, c) in [(0.5, 0.5, RED), (0.05, 0.5, RED), (0.95, 0.5, RED), (0.5, 0.05, RED), (0.04, 0.04, WHITE), (0.96, 0.96, WHITE), (-0.1, 0.5, WHITE), (0.5, 1.1, WHITE)] {
            assert!(like(now.at(to.x + u * to.w, to.y + v * to.h), c), "{turn} {u} {v} {:?}", now.at(to.x + u * to.w, to.y + v * to.h));
        }
        assert!(poppler_text(&d.to_bytes().unwrap()).contains("Some text"));
        // Saved and read again it can still be changed, back to what it was.
        let mut e = open(&d.to_bytes().unwrap());
        let again = only(&mut e, "image");
        let p = again.part.unwrap();
        assert!((p.x - to.x).abs() < 1.0 && (p.y - to.y).abs() < 1.0 && (p.w - to.w).abs() < 1.0 && (p.h - to.h).abs() < 1.0, "{turn} {p:?} {to:?}");
        e.move_clip(0, again.id, part).unwrap();
        assert!(same(&saved(&mut e), &was) < 60, "{turn} {}", same(&saved(&mut e), &was));
        d.undo().unwrap();
        assert_eq!(same(&saved(&mut d), &was), 0);
    }
}

#[test]
fn a_clipping_that_cannot_be_changed_is_left_alone() {
    // Nothing would be left, or there is no clipping at all.
    let mut d = open(&picture(&format!("q {CIRCLE}"), "Q", dictionary! {}));
    let before = saved(&mut d);
    let id = only(&mut d, "image").id;
    for to in [Rect { x: 300.0, y: 300.0, w: 40.0, h: 40.0 }, Rect { x: 110.0, y: 600.0, w: 0.0, h: 40.0 }, Rect { x: f32::NAN, y: 600.0, w: 40.0, h: 40.0 }] {
        assert!(d.move_clip(0, id, to).is_err(), "{to:?}");
    }
    assert_eq!(same(&saved(&mut d), &before), 0);
    assert!(d.move_clip(0, 999, Rect { x: 110.0, y: 600.0, w: 40.0, h: 40.0 }).is_err());
    let mut d = open(&picture("", "", dictionary! {}));
    let id = only(&mut d, "image").id;
    assert!(d.move_clip(0, id, Rect { x: 110.0, y: 600.0, w: 40.0, h: 40.0 }).is_err());
    // Text that the same clipping hides comes with the page, and keeps its own.
    let mut d = open(&picture(CIRCLE, "", dictionary! {}));
    let was = saved(&mut d);
    let o = only(&mut d, "image");
    if d.move_clip(0, o.id, Rect { x: 120.0, y: 612.0, w: 60.0, h: 60.0 }).is_ok() {
        let now = saved(&mut d);
        assert!(like(now.at(150.0, 642.0), RED) && now.at(105.0, 642.0) == WHITE);
        assert!((60..300).step_by(3).all(|x| now.at(x as f32, 90.0) == was.at(x as f32, 90.0)));
    }
}

//! Edits must leave the rest of a page exactly as it was. The Bengali lines of report.pdf use Type 3 fonts, which PDFium drops when it writes a page again.
mod kit;
use kit::*;

fn white_png() -> Vec<u8> {
    let mut b = std::io::Cursor::new(vec![]);
    image::RgbImage::from_pixel(40, 40, image::Rgb([200, 0, 0])).write_to(&mut b, image::ImageFormat::Png).unwrap();
    b.into_inner()
}
/// Points outside the areas that differ clearly between two pictures. `slack` also looks this many points around for the same colour.
fn changed(a: &Pic, b: &Pic, areas: &[Rect], slack: i32) -> usize {
    assert_eq!((a.w, a.h), (b.w, b.h));
    let mut n = 0;
    for y in 0..a.h {
        for x in 0..a.w {
            let (fx, fy) = (x as f32, y as f32);
            let inside = areas.iter().any(|r| fx >= r.x - 3. && fy >= r.y - 3. && fx <= r.x + r.w + 3. && fy <= r.y + r.h + 3.);
            let near = |dx: i32, dy: i32| {
                let (u, v) = ((x as i32 + dx).clamp(0, a.w as i32 - 1) as f32, (y as i32 + dy).clamp(0, a.h as i32 - 1) as f32);
                (0..3).all(|i| a.at(fx, fy)[i].abs_diff(b.at(u, v)[i]) <= 24 + 40 * slack as u8)
            };
            n += (!inside && !(-slack..=slack).any(|dx| (-slack..=slack).any(|dy| near(dx, dy)))) as usize;
        }
    }
    n
}
/// Runs an edit that returns the areas it may change, and reports what else changed after saving.
fn check(file: &str, name: &str, page: usize, bad: &mut Vec<String>, f: &dyn Fn(&mut Doc) -> anyhow::Result<Vec<Rect>>) {
    let mut d = sample(file);
    let start = d.to_bytes().unwrap();
    let (e0, p0) = (engine_pic(&mut open(&start), page), poppler(&start, page));
    let areas = match f(&mut d) {
        Ok(a) => a,
        Err(e) => {
            println!("{name}: refused: {e}");
            // PDFium adds empty pictures to form fields when it opens a page, so not all objects are the same.
            let out = d.to_bytes().unwrap();
            let content = |b: &[u8]| { let f = load(b); let p = f.page_iter().nth(page).unwrap(); f.get_page_content(p) };
            if d.dirty() || content(&out) != content(&start) || changed(&p0, &poppler(&out, page), &[], 0) > 0 {
                bad.push(format!("{name}: refused, but changed"));
            }
            return;
        }
    };
    let out = d.to_bytes().unwrap();
    let after = poppler(&out, page);
    let (e, exact) = (changed(&e0, &engine_pic(&mut open(&out), page), &areas, 0), changed(&p0, &after, &areas, 0));
    // PDFium rounds positions when it writes a page again, which moves some letters by less than a point.
    let rewritten = name.contains(" object ");
    let p = if rewritten { changed(&p0, &after, &areas, 1) } else { exact };
    let (t0, t1) = (poppler_text(&start), poppler_text(&out));
    let bn = |t: &str| t.chars().filter(|c| ('\u{980}'..='\u{9ff}').contains(c)).count();
    println!("{name}: {e} points changed in PDFium, {p} in poppler ({exact} counting tiny shifts); Bengali letters {} -> {}; {} -> {} KB", bn(&t0), bn(&t1), start.len() / 1024, out.len() / 1024);
    if e > 0 || p > 0 || bn(&t1) < bn(&t0) {
        bad.push(format!("{name}: {e} points in PDFium, {p} in poppler, Bengali letters {} -> {}", bn(&t0), bn(&t1)));
    }
}

#[test]
fn other_content_survives() {
    let mut bad = vec![];
    let mut d = sample("report.pdf");
    println!("{} pages; objects: {:?}", d.page_count(), d.objects(0).unwrap().iter().map(|o| (o.id, &*o.kind, o.rect)).take(6).collect::<Vec<_>>());
    let spot = r(20., 20., 40., 40.);
    check("report.pdf", "save only", 0, &mut bad, &|_| Ok(vec![]));
    check("report.pdf", "add picture", 0, &mut bad, &|d| d.add_image(0, &white_png(), spot).map(|a| vec![a]));
    check("report.pdf", "add note", 0, &mut bad, &|d| d.add_annot(0, &NewAnnot::Note { x: 20., y: 20., text: "x".into(), color: [255, 0, 0] }).map(|_| vec![spot]));
    check("report.pdf", "add highlight", 0, &mut bad, &|d| d.add_annot(0, &NewAnnot::Highlight { rects: vec![spot], color: [255, 0, 0] }).map(|_| vec![spot]));
    check("report.pdf", "move a comment", 0, &mut bad, &|d| {
        d.add_annot(0, &NewAnnot::Square { rect: spot, color: [255, 0, 0], width: 2. })?;
        let id = d.annots(0)?.last().unwrap().id;
        d.move_annot(0, id, r(70., 20., 40., 40.))?;
        Ok(vec![r(70., 20., 40., 40.)])
    });
    check("report.pdf", "rotate and back", 0, &mut bad, &|d| {
        d.rotate_pages(&[0], 1)?;
        d.rotate_pages(&[0], -1).map(|_| vec![])
    });
    check("report.pdf", "insert a page after", 0, &mut bad, &|d| d.insert_blank(1).map(|_| vec![]));
    check("report.pdf", "insert into another document", 0, &mut bad, &|d| {
        let mut n = eng().blank(100., 100.)?;
        n.insert_doc(d, 0)?;
        *d = n;
        Ok(vec![])
    });
    check("report.pdf", "extract", 0, &mut bad, &|d| {
        *d = open(&d.extract(&[0])?);
        Ok(vec![])
    });
    for file in ["report.pdf", "form.pdf"] {
        for i in [0, 3] {
            check(file, &format!("{file}: delete object {i}"), 0, &mut bad, &|d| {
                let o = d.objects(0)?[i].clone();
                d.delete_object(0, o.id).map(|_| vec![o.rect])
            });
            check(file, &format!("{file}: move object {i}"), 0, &mut bad, &|d| {
                let o = d.objects(0)?[i].clone();
                let to = Rect { y: o.rect.y + 5., ..o.rect };
                d.move_object(0, o.id, to).map(|_| vec![o.rect.union(to)])
            });
        }
    }
    assert!(bad.is_empty(), "{}", bad.join("\n"));
}

#[test]
fn objects_of_the_w9_can_be_moved() {
    let mut d = sample("form.pdf");
    let o = d.objects(0).unwrap()[0].clone();
    d.move_object(0, o.id, Rect { y: o.rect.y + 5., ..o.rect }).unwrap();
}

/// PDFium draws the look of a form field that has none when its page is opened. The copy that was written before does not count then.
#[test]
fn a_copy_made_in_advance_has_what_opening_a_page_adds() {
    let mut m = Mk::new();
    m.page(&text_at(50, 700, "First"), helv(), dictionary! {});
    let field = m.d.add_object(dictionary! {
        "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "T" => Object::string_literal("name"), "V" => Object::string_literal("Filled"),
        "DA" => Object::string_literal("/F1 12 Tf 0 g"), "Rect" => ints(&[50, 600, 250, 620]), "F" => 4,
    });
    m.page(&text_at(50, 700, "Second"), helv(), dictionary! { "Annots" => vec![field.into()] });
    let b = m.done_with(dictionary! { "AcroForm" => dictionary! { "Fields" => vec![field.into()], "DR" => helv() } }, dictionary! {});
    let looks = |early: bool| {
        let mut d = open(&b);
        d.add_annot(0, &NewAnnot::Square { rect: r(50.0, 50.0, 100.0, 12.0), color: [255, 0, 0], width: 1. }).unwrap();
        if early {
            assert!(d.prepare(&|| false));
        }
        d.render(1, 1.0, None).unwrap();
        let l = load(&d.to_bytes().unwrap());
        l.objects.values().filter_map(|o| o.as_dict().ok()).any(|d| d.has(b"FT") && d.has(b"AP"))
    };
    assert!(looks(false), "the field gets its look when the page is opened");
    assert!(looks(true), "the copy made in advance does not have it");
}

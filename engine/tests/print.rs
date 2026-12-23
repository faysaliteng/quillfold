//! Pages on sheets of paper. Everything is read back with poppler.
mod kit;
use kit::*;

const A4: (f32, f32) = (595.28, 841.89);

/// Where words stand on a page, in points from the top left of the page as it is seen.
fn words(b: &[u8], page: usize) -> Vec<(String, Rect)> {
    let n = (page + 1).to_string();
    let t = String::from_utf8(tool("pdftotext", &["-bbox", "-cropbox", "-f", &n, "-l", &n], b, &["-"])).unwrap();
    t.lines().filter_map(|l| l.trim().strip_prefix("<word ")).map(|l| {
        let v: Vec<f32> = l.split('"').skip(1).step_by(2).take(4).map(|v| v.parse().unwrap()).collect();
        (l.split('>').nth(1).unwrap().split('<').next().unwrap().to_owned(), r(v[0], v[1], v[2] - v[0], v[3] - v[1]))
    }).collect()
}
fn count(b: &[u8]) -> usize {
    String::from_utf8(tool("pdfinfo", &[], b, &[])).unwrap().lines().find_map(|l| l.strip_prefix("Pages:")).unwrap().trim().parse().unwrap()
}
/// Pages called P1, P2 and so on, each with a red block at its top left and a blue one at its bottom right.
fn book(sizes: &[(i64, i64)]) -> Vec<u8> {
    let mut m = Mk::new();
    for (i, (w, h)) in sizes.iter().enumerate() {
        m.page(&format!("1 0 0 rg 0 {} 20 20 re f 0 0 1 rg {} 0 20 20 re f 0 g {}", h - 20, w - 20, text_at((*w / 2) as i32, (*h / 2) as i32, &format!("P{}", i + 1))), helv(), dictionary! { "MediaBox" => ints(&[0, 0, *w, *h]) });
    }
    m.done()
}
fn plan(pages: usize) -> PrintPlan {
    PrintPlan { pages: (0..pages).collect(), paper: A4, ..PrintPlan::default() }
}
fn print(b: &[u8], p: &PrintPlan) -> Vec<u8> {
    let press = open(b).print_ready().unwrap();
    press.print(p, &p.sheets(&press.sizes).unwrap(), false).unwrap()
}
/// The same, with sheets that are read sideways shown that way.
fn read(b: &[u8], p: &PrintPlan) -> Vec<u8> {
    let press = open(b).print_ready().unwrap();
    press.print(p, &p.sheets(&press.sizes).unwrap(), true).unwrap()
}
const RED: [u8; 3] = [255, 0, 0];
const BLUE: [u8; 3] = [0, 0, 255];
/// The box around everything of a colour.
fn area(p: &Pic, c: [u8; 3]) -> Option<Rect> {
    let at: Vec<(usize, usize)> = (0..p.w * p.h).map(|k| (k % p.w, k / p.w)).filter(|&(x, y)| like(p.at(x as f32, y as f32), c)).collect();
    let (l, t) = (at.iter().map(|a| a.0).min()?, at.iter().map(|a| a.1).min()?);
    Some(r(l as f32, t as f32, (at.iter().map(|a| a.0).max()? + 1 - l) as f32, (at.iter().map(|a| a.1).max()? + 1 - t) as f32))
}
/// The page on the paper, from the outer corners of its two blocks.
fn on_paper(b: &[u8], page: usize) -> Rect {
    let p = poppler(b, page);
    let (a, z) = (area(&p, RED).unwrap(), area(&p, BLUE).unwrap());
    r(a.x, a.y, z.x + z.w - a.x, z.y + z.h - a.y)
}

#[test]
fn sizes_and_places() {
    let b = book(&[(300, 400)]);
    let way = |size| PrintPlan { way: PrintWay::Pages { size }, ..plan(1) };
    // 841.89 - 24 high is too wide, so the width counts: 571.28 / 300.
    let fit = print(&b, &way(PageSize::Fit));
    assert!(close(on_paper(&fit, 0), r(12.0, 40.0, 571.3, 761.7), 1.6), "{:?}", on_paper(&fit, 0));
    for (size, k) in [(PageSize::Shrink, 1.0), (PageSize::Scale(1.0), 1.0), (PageSize::Scale(0.5), 0.5), (PageSize::Scale(1.5), 1.5)] {
        let at = on_paper(&print(&b, &way(size)), 0);
        let (w, h) = (300.0 * k, 400.0 * k);
        assert!(close(at, r((A4.0 - w) / 2.0, (A4.1 - h) / 2.0, w, h), 1.6), "{size:?}: {at:?}");
        let at = on_paper(&print(&b, &PrintPlan { centre: false, ..way(size) }), 0);
        assert!(close(at, r(12.0, 12.0, w, h), 1.6), "{size:?} in the corner: {at:?}");
    }
    // Too large for the paper: shrinking makes it fit, its real size is cut off at the edges.
    let big = book(&[(900, 1200)]);
    assert!(close(on_paper(&print(&big, &way(PageSize::Shrink)), 0), r(12.0, 40.0, 571.3, 761.7), 1.6));
    assert!(area(&poppler(&print(&big, &way(PageSize::Scale(1.0))), 0), RED).is_none());
    assert!(close(area(&poppler(&print(&big, &PrintPlan { centre: false, ..way(PageSize::Scale(1.0)) }), 0), RED).unwrap(), r(0.0, 0.0, 20.0, 20.0), 1.1));
    // The words are still words.
    assert_eq!(words(&fit, 0)[0].0, "P1");
}

#[test]
fn wide_pages_turn_the_paper() {
    let b = book(&[(400, 300), (300, 400)]);
    let out = print(&b, &plan(2));
    // The paper never changes. The top of a wide page is at its left edge.
    let info = String::from_utf8(tool("pdfinfo", &["-l", "2"], &out, &[])).unwrap();
    assert!(info.contains("Page    1 size:  595.28 x 841.89") && info.contains("Page    2 size:  595.28 x 841.89") && !info.contains("rot:  90"), "{info}");
    let p = poppler(&out, 0);
    let (a, z) = (area(&p, RED).unwrap(), area(&p, BLUE).unwrap());
    assert!(a.x < z.x && a.y > z.y, "{a:?} {z:?}");
    let seen = read(&b, &plan(2));
    let q = poppler(&seen, 0);
    assert_eq!((q.w, q.h), (842, 596));
    let (a, z) = (area(&q, RED).unwrap(), area(&q, BLUE).unwrap());
    assert!(a.x < z.x && a.y < z.y);
    assert!(close(on_paper(&seen, 0), r(40.0, 12.0, 761.7, 571.3), 1.6));
    // Kept upright, the page gets smaller.
    let up = print(&b, &PrintPlan { direction: Direction::Upright, ..plan(2) });
    assert!(close(on_paper(&up, 0), r(12.0, 206.7, 571.3, 428.5), 1.6), "{:?}", on_paper(&up, 0));
    let side = read(&b, &PrintPlan { direction: Direction::Sideways, ..plan(2) });
    assert_eq!((poppler(&side, 0).w, poppler(&side, 1).w), (842, 842));
}

#[test]
fn pages_that_are_cropped_turned_or_count_in_other_units() {
    for turn in [0, 90, 180, 270] {
        // Only the part from 100,200 to 400,600 is seen. Around it is green, which must not be printed.
        let more = dictionary! { "CropBox" => ints(&[100, 200, 400, 600]), "Rotate" => turn };
        // It also closes more than it has opened, about which poppler complains, so that is looked at without it.
        let file = |end: &str| {
            let mut m = Mk::new();
            m.page(&format!("0 1 0 rg 0 0 612 792 re f 1 g 100 200 300 400 re f 1 0 0 rg 100 580 20 20 re f 0 0 1 rg 380 200 20 20 re f{end}"), helv(), more.clone());
            m.done()
        };
        let (b, was) = (file(" Q Q"), poppler(&file(""), 0));
        // On this paper the page begins at a whole point. Elsewhere poppler shows one point more at the edge of what is seen.
        let out = read(&b, &PrintPlan { paper: (600.0, 842.0), way: PrintWay::Pages { size: PageSize::Scale(1.0) }, ..plan(1) });
        let now = poppler(&out, 0);
        assert_eq!(now.count(r(0.0, 0.0, 9999.0, 9999.0), [0, 255, 0]), 0, "turned {turn}");
        let (dx, dy) = ((now.w as f32 - was.w as f32) / 2.0, (now.h as f32 - was.h as f32) / 2.0);
        for c in [RED, BLUE] {
            let (a, z) = (area(&was, c).unwrap(), area(&now, c).unwrap());
            assert!(close(r(a.x + dx, a.y + dy, a.w, a.h), z, 1.6), "turned {turn}: {a:?} {z:?}");
        }
    }
    let mut m = Mk::new();
    m.page("1 0 0 rg 0 80 20 20 re f 0 0 1 rg 130 0 20 20 re f", helv(), dictionary! { "MediaBox" => ints(&[0, 0, 150, 100]), "UserUnit" => 2 });
    let out = read(&m.done(), &PrintPlan { way: PrintWay::Pages { size: PageSize::Scale(1.0) }, ..plan(1) });
    let at = on_paper(&out, 0);
    assert!((at.w - 300.0).abs() < 1.6 && (at.h - 200.0).abs() < 1.6, "{at:?}");
}

/// Which page is in which place, read in rows from the top.
fn grid(b: &[u8], page: usize) -> Vec<Vec<String>> {
    let mut w = words(b, page);
    w.sort_by(|a, b| (a.1.y.round() as i32, a.1.x.round() as i32).cmp(&(b.1.y.round() as i32, b.1.x.round() as i32)));
    let mut out: Vec<(f32, Vec<String>)> = vec![];
    for (t, at) in w {
        match out.last_mut() {
            Some(l) if (l.0 - at.y).abs() < 3.0 => l.1.push(t),
            _ => out.push((at.y, vec![t])),
        }
    }
    out.into_iter().map(|l| l.1).collect()
}

#[test]
fn several_on_a_sheet() {
    let b = book(&[(300, 420); 7]);
    let way = |cols, rows, down, right| PrintPlan { way: PrintWay::Several { cols, rows, down, right, lines: false, best: false }, direction: Direction::Upright, ..plan(7) };
    let g = |p: &PrintPlan| { let out = read(&b, p); (0..count(&out)).map(|i| grid(&out, i)).collect::<Vec<_>>() };
    assert_eq!(g(&way(2, 2, false, false)), [vec![vec!["P1", "P2"], vec!["P3", "P4"]], vec![vec!["P5", "P6"], vec!["P7"]]]);
    assert_eq!(g(&way(2, 2, true, false))[0], [["P1", "P3"], ["P2", "P4"]]);
    assert_eq!(g(&way(2, 2, false, true))[0], [["P2", "P1"], ["P4", "P3"]]);
    assert_eq!(g(&way(2, 2, true, true))[0], [["P3", "P1"], ["P4", "P2"]]);
    assert_eq!(g(&way(3, 2, false, false))[0], [["P1", "P2", "P3"], ["P4", "P5", "P6"]]);
    // Two upright pages are largest beside each other on paper that lies on its side.
    let best = PrintPlan { way: PrintWay::Several { cols: 2, rows: 1, down: false, right: false, lines: true, best: true }, ..plan(7) };
    let out = read(&b, &best);
    assert_eq!((count(&out), grid(&out, 0)), (4, vec![vec!["P1".into(), "P2".into()]]));
    let p = poppler(&out, 0);
    assert!(p.w > p.h);
    // The frame lines are where the pages end: the middle of the left edge of the first page is dark.
    let half = (842.0 - 24.0 - 9.0) / 2.0;
    let k = (half / 300.0f32).min((595.28 - 24.0) / 420.0);
    let left = 12.0 + (half - 300.0 * k) / 2.0;
    assert!((-2..=2).any(|d| p.at(left + d as f32, 300.0)[0] < 200), "no line at {left}");
    // Wide pages go below each other on paper that stands.
    let w = read(&book(&[(420, 300); 2]), &PrintPlan { pages: vec![0, 1], ..best.clone() });
    assert_eq!(grid(&w, 0), [["P1"], ["P2"]]);
    assert!(poppler(&w, 0).w < poppler(&w, 0).h);
    // A page of another shape turns in its place.
    let mixed = print(&book(&[(300, 420), (420, 300)]), &PrintPlan { pages: vec![0, 1], way: PrintWay::Several { cols: 2, rows: 2, down: false, right: false, lines: false, best: false }, ..plan(2) });
    let p = poppler(&mixed, 0);
    let half = r(300.0, 0.0, 296.0, 420.0);
    assert!(p.count(half, RED) > 100 && area(&p, BLUE).unwrap().y < 420.0);
}

#[test]
fn booklets() {
    let b = book(&[(300, 420); 6]);
    let way = |side, right| PrintPlan { way: PrintWay::Booklet { right, side }, ..plan(6) };
    let g = |p: &PrintPlan| { let out = read(&b, p); (0..count(&out)).map(|i| grid(&out, i).concat()).collect::<Vec<_>>() };
    // Eight places: 7 and 8 stay empty.
    assert_eq!(g(&way(Side::Both, false)), [vec!["P1"], vec!["P2"], vec!["P6", "P3"], vec!["P4", "P5"]]);
    assert_eq!(g(&way(Side::Front, false)), [vec!["P1"], vec!["P6", "P3"]]);
    assert_eq!(g(&way(Side::Back, false)), [vec!["P2"], vec!["P4", "P5"]]);
    assert_eq!(g(&way(Side::Both, true)), [vec!["P1"], vec!["P2"], vec!["P3", "P6"], vec!["P5", "P4"]]);
    let out = read(&b, &way(Side::Both, false));
    // The first page is the right half of the front, the second the left half of the back.
    assert!(words(&out, 0)[0].1.x > 421.0 && words(&out, 1)[0].1.x < 421.0);
    assert_eq!(way(Side::Both, false).turn(&[]), Flip::Short);
    assert_eq!(way(Side::Front, false).turn(&[]), Flip::One);
}

#[test]
fn a_poster_can_be_put_together_again() {
    // A page with something different everywhere.
    let mut s = String::new();
    for i in 0..20 {
        for j in 0..30 {
            s += &format!("{} {} {} rg {} {} 28 24 re f ", (i % 5) as f32 / 4.0, (j % 7) as f32 / 6.0, ((i + j) % 3) as f32 / 2.0, i * 30, j * 26);
        }
    }
    let b = one(&s, dictionary! {});
    for (direction, overlap, centre) in [(Direction::Upright, 0.0, false), (Direction::Sideways, 20.0, false), (Direction::Auto, 14.0, true)] {
        let p = PrintPlan { direction, centre, way: PrintWay::Poster { scale: 2.0, overlap, marks: true, names: true, whole: true }, ..plan(1) };
        let press = open(&b).print_ready().unwrap();
        let sheets = p.sheets(&press.sizes).unwrap();
        let out = press.print(&p, &sheets, true).unwrap();
        assert_eq!(count(&out), sheets.len());
        // The page, drawn twice as large by poppler.
        let big = tool("pdftoppm", &["-r", "144"], &b, &[]);
        let big = &big[big.len() - 1224 * 1584 * 3..];
        let mut seen = vec![false; 1224 * 1584];
        let mut bad = 0;
        for i in 0..sheets.len() {
            let pic = poppler(&out, i);
            let w = words(&out, i);
            let said: Vec<&str> = w.iter().map(|w| &*w.0).collect();
            let [_, _, _, row, _, _, _, col, _, cols] = said[..] else { panic!("{said:?}") };
            let (row, col, cols): (f32, f32, f32) = (row.parse().unwrap(), col.parse().unwrap(), cols.parse().unwrap());
            let rows = sheets.len() as f32 / cols;
            let (pw, ph) = (pic.w as f32, pic.h as f32);
            let (pw, ph) = if pw > ph { (A4.1, A4.0) } else { (A4.0, A4.1) };
            let edge = 12.0 + 16.0;
            let (tw, th) = (pw - 2.0 * edge, ph - 2.0 * edge);
            let spare = |n: f32, t: f32, all: f32| if centre { (n * (t - overlap) + overlap - all) / 2.0 } else { 0.0 };
            // Where this sheet lies on the large page.
            let (x0, y0) = ((col - 1.0) * (tw - overlap) - spare(cols, tw, 1224.0) - edge, (row - 1.0) * (th - overlap) - spare(rows, th, 1584.0) - edge);
            for y in (edge as usize + 2)..(ph - edge) as usize - 2 {
                for x in (edge as usize + 2)..(pw - edge) as usize - 2 {
                    let (u, v) = ((x as f32 + x0).round(), (y as f32 + y0).round());
                    if u < 2.0 || v < 2.0 || u > 1221.0 || v > 1581.0 {
                        continue;
                    }
                    let near = (-1i32..=1).any(|dy| (-1i32..=1).any(|dx| {
                        let k = ((v as i32 + dy) as usize * 1224 + (u as i32 + dx) as usize) * 3;
                        like(pic.at(x as f32, y as f32), big[k..k + 3].try_into().unwrap())
                    }));
                    bad += !near as usize;
                    seen[v as usize * 1224 + u as usize] = true;
                }
            }
            // The marks are outside of the picture: a dark line runs away from its corner.
            let [l, _, _, t] = sheets[i].parts[0].at;
            assert!((-1..=1).any(|d| pic.at(l - 8.0, ph - t + d as f32)[0] < 200), "no mark at the corner of sheet {}", i + 1);
        }
        assert!(bad < 200, "{direction:?}: {bad} points are wrong");
        let missing = seen.iter().filter(|s| !**s).count();
        // Two points at each cut were not looked at, because their colour is mixed.
        assert!(missing < 1224 * 1584 / 40, "{direction:?}: {missing} points are on no sheet");
    }
    // What fits on the paper stays in one piece. Otherwise the paper lies so that the fewest sheets are needed.
    let small = PrintPlan { way: PrintWay::Poster { scale: 1.0, overlap: 0.0, marks: true, names: true, whole: true }, ..plan(1) };
    assert_eq!(small.sheets(&[A4]).unwrap().len(), 1);
    assert_eq!(PrintPlan { way: PrintWay::Poster { scale: 1.0, overlap: 0.0, marks: true, names: true, whole: false }, ..plan(1) }.sheets(&[A4]).unwrap().len(), 2);
    assert_eq!(PrintPlan { direction: Direction::Upright, way: PrintWay::Poster { scale: 1.0, overlap: 0.0, marks: true, names: true, whole: false }, ..plan(1) }.sheets(&[A4]).unwrap().len(), 4);
}

#[test]
fn order_copies_and_both_sides() {
    let b = book(&[(300, 420); 3]);
    let g = |p: &PrintPlan| { let out = print(&b, p); (0..count(&out)).map(|i| grid(&out, i).concat().concat()).collect::<Vec<_>>() };
    assert_eq!(g(&plan(3)), ["P1", "P2", "P3"]);
    assert_eq!(g(&PrintPlan { pages: vec![2, 0], ..plan(3) }), ["P3", "P1"]);
    assert_eq!(g(&PrintPlan { reverse: true, ..plan(3) }), ["P3", "P2", "P1"]);
    // Printed on both sides, the front stays in front of the back.
    let both = PrintPlan { reverse: true, sides: Sides::Book, ..plan(3) };
    assert_eq!(g(&both), ["P3", "", "P1", "P2"]);
    let (tall, broad) = (both.sheets(&[(300.0, 400.0); 3]).unwrap(), both.sheets(&[(400.0, 300.0); 3]).unwrap());
    assert_eq!((both.turn(&tall), both.turn(&broad)), (Flip::Long, Flip::Short));
    // One wide page among others does not change how the paper is turned over.
    let mixed = both.sheets(&[(300.0, 400.0), (300.0, 400.0), (400.0, 300.0)]).unwrap();
    assert_eq!(both.turn(&mixed), Flip::Long);
    let pad = PrintPlan { sides: Sides::Pad, ..both };
    assert_eq!((pad.turn(&tall), pad.turn(&broad)), (Flip::Short, Flip::Long));
    let c = |n, copies, collate, turn| with_copies(n, copies, collate, turn).into_iter().map(|s| s.map_or(0, |s| s + 1)).collect::<Vec<_>>();
    assert_eq!(c(3, 2, true, Flip::One), [1, 2, 3, 1, 2, 3]);
    assert_eq!(c(3, 2, false, Flip::One), [1, 1, 2, 2, 3, 3]);
    assert_eq!(c(3, 2, true, Flip::Long), [1, 2, 3, 0, 1, 2, 3, 0]);
    assert_eq!(c(3, 2, false, Flip::Short), [1, 2, 1, 2, 3, 0, 3, 0]);
}

#[test]
fn black_and_white() {
    let mut m = Mk::new();
    let group = dictionary! { "Group" => dictionary! { "Type" => "Group", "S" => "Transparency", "CS" => "DeviceCMYK" } };
    m.page(&format!("1 0 0 rg 100 600 100 100 re f 0 0 1 rg 200 600 100 100 re f 1 1 0 rg 300 600 100 100 re f 0 1 1 0 k 400 600 100 100 re f 0 g {}", text_at(100, 400, "Black words")), helv(), group);
    let b = m.done();
    let p = PrintPlan { gray: true, way: PrintWay::Pages { size: PageSize::Scale(0.8) }, ..plan(1) };
    let out = print(&b, &p);
    let mut d = open(&out);
    for pic in [poppler(&out, 0), engine_pic(&mut d, 0)] {
        assert!(pic.px.chunks_exact(3).all(|c| c[0].abs_diff(c[1]) < 4 && c[1].abs_diff(c[2]) < 4), "there is colour left");
        // The page is 612 x 792, at 80 percent in the middle.
        let at = |x: f32, y: f32| pic.at((595.28 - 489.6) / 2.0 + x * 0.8, (841.89 - 633.6) / 2.0 + (792.0 - y) * 0.8)[0];
        assert!(at(50.0, 50.0) > 250 && pic.at(3.0, 3.0)[0] > 250, "the paper is not white");
        let v = [at(150.0, 650.0), at(250.0, 650.0), at(350.0, 650.0)];
        assert!((60..95).contains(&v[0]) && (10..45).contains(&v[1]) && (205..245).contains(&v[2]), "{v:?}");
    }
    assert!(poppler_text(&out).contains("Black words"));
}

/// A page with a stamp that is printed, one only for the screen, one hidden, a note without a picture, and a form.
fn marked() -> Vec<u8> {
    let mut m = Mk::new();
    let look = |m: &mut Mk, c: &str| m.form(dictionary! { "BBox" => ints(&[0, 0, 40, 40]) }, &format!("{c} rg 0 0 40 40 re f"));
    let (red, blue, green, pink) = (look(&mut m, "1 0 0"), look(&mut m, "0 0 1"), look(&mut m, "0 1 0"), look(&mut m, "1 0 1"));
    let field = m.d.new_object_id();
    let stamp = |x: i64, look: ObjectId, f: i64, kind: &str| Object::from(dictionary! { "Type" => "Annot", "Subtype" => kind, "Rect" => ints(&[x, 600, x + 40, 640]), "F" => f, "AP" => dictionary! { "N" => look } });
    let square = dictionary! { "Type" => "Annot", "Subtype" => "Square", "Rect" => ints(&[300, 500, 400, 560]), "F" => 4, "IC" => ints(&[0, 1, 1]), "C" => ints(&[0, 1, 1]) };
    let annots = vec![stamp(100, red, 4, "Stamp"), stamp(150, blue, 0, "Stamp"), stamp(200, green, 6, "Stamp"), stamp(250, pink, 4 | 32, "Stamp"), square.into(), field.into()];
    m.page(&text_at(100, 700, "Page words"), helv(), dictionary! { "Annots" => annots });
    let ap = m.form(dictionary! { "BBox" => ints(&[0, 0, 200, 20]), "Resources" => helv() }, "/Tx BMC q BT 0 g /F1 12 Tf 2 5 Td (Filled in) Tj ET Q EMC");
    m.d.objects.insert(field, dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "T" => Object::string_literal("Name"), "V" => Object::string_literal("Filled in"), "DA" => Object::string_literal("/F1 12 Tf 0 g"), "Rect" => ints(&[100, 300, 300, 320]), "F" => 4, "AP" => dictionary! { "N" => ap } }.into());
    m.done_with(dictionary! { "AcroForm" => dictionary! { "Fields" => vec![field.into()], "DR" => helv() } }, dictionary! {})
}
#[test]
fn comments_and_forms_are_chosen() {
    let b = marked();
    let p = |comments, fields, only_fields| PrintPlan { comments, fields, only_fields, way: PrintWay::Pages { size: PageSize::Scale(0.9) }, ..plan(1) };
    let all = r(0.0, 0.0, 9999.0, 9999.0);
    let look = |p: &PrintPlan| {
        let out = print(&b, p);
        let pic = poppler(&out, 0);
        let t = poppler_text(&out);
        ([RED, BLUE, [0, 255, 0], [255, 0, 255], [0, 255, 255]].map(|c| pic.count(all, c) > 300), t.contains("Page words"), t.contains("Filled in"))
    };
    // Blue is not meant for paper, green is hidden. Pink is only kept off the screen. The square had no picture of its own.
    assert_eq!(look(&p(true, true, false)), ([true, false, false, true, true], true, true));
    assert_eq!(look(&p(false, true, false)), ([false; 5], true, true));
    assert_eq!(look(&p(true, false, false)), ([true, false, false, true, true], true, false));
    assert_eq!(look(&p(false, false, false)), ([false; 5], true, false));
    assert_eq!(look(&p(true, true, true)), ([false; 5], false, true));
    // Nothing of it changes the document, and the sheets hold nothing that can be filled in.
    let mut d = open(&b);
    // Every file gets an identifier of its own at its end, all before that is the same.
    let bytes = |d: &mut Doc| { let b = d.to_bytes().unwrap(); let end = b.windows(3).rposition(|w| w == b"/ID").unwrap(); b[..end].to_vec() };
    let was = bytes(&mut d);
    let press = d.print_ready().unwrap();
    let out = press.print(&p(true, true, false), &p(true, true, false).sheets(&press.sizes).unwrap(), false).unwrap();
    assert_eq!((bytes(&mut d) == was, d.info().rev), (true, 0));
    assert!(!load(&out).catalog().unwrap().has(b"AcroForm") && load(&out).objects.values().all(|o| o.as_dict().map_or(true, |x| !x.has(b"Annots"))));
}

#[test]
fn layers_for_paper_only() {
    let mut m = Mk::new();
    let layer = |m: &mut Mk, name: &str, print: &str| m.d.add_object(dictionary! { "Type" => "OCG", "Name" => Object::string_literal(name), "Usage" => dictionary! { "Print" => dictionary! { "PrintState" => print } } });
    let (on, off) = (layer(&mut m, "Paper", "ON"), layer(&mut m, "Screen", "OFF"));
    let mut res = helv();
    res.set("Properties", dictionary! { "A" => on, "B" => off });
    m.page("/OC /A BDC 1 0 0 rg 100 600 40 40 re f EMC /OC /B BDC 0 0 1 rg 200 600 40 40 re f EMC", res, dictionary! {});
    let all = vec![Object::from(on), off.into()];
    let d = dictionary! { "OFF" => vec![Object::from(on)], "AS" => vec![dictionary! { "Event" => "Print", "Category" => vec!["Print".into()], "OCGs" => all.clone() }.into()] };
    let b = m.done_with(dictionary! { "OCProperties" => dictionary! { "OCGs" => all, "D" => d } }, dictionary! {});
    let there = |b: &[u8]| { let p = poppler(b, 0); (area(&p, RED).is_some(), area(&p, BLUE).is_some()) };
    assert_eq!(there(&b), (false, true));
    let out = print(&b, &plan(1));
    assert_eq!(there(&out), (true, false));
}

#[test]
fn what_the_author_allows() {
    let lock = |print, print_well| {
        let mut d = open(&book(&[(300, 400)]));
        d.protect(None, "owner", Rights { print, print_well, copy: true, ..Rights::default() }).unwrap();
        d.to_bytes().unwrap()
    };
    let e = open(&lock(false, false)).print_ready().err().unwrap();
    assert!(e.to_string().contains("does not allow printing"), "{e}");
    assert!(open(&lock(true, false)).print_ready().unwrap().coarse);
    assert!(!open(&lock(true, true)).print_ready().unwrap().coarse);
    // The owner may do everything.
    assert!(!eng().open_bytes(lock(false, false), Some("owner")).unwrap().print_ready().unwrap().coarse);
    // A file of sheets is protected like the document.
    let d = open(&lock(true, true));
    let sheets = d.locked(book(&[(300, 400)])).unwrap();
    assert!(open(&sheets).print_ready().is_ok() && Document::load_mem(&sheets).unwrap().was_encrypted());
    let mut plain = open(&book(&[(300, 400)]));
    assert_eq!(plain.locked(vec![1, 2]).unwrap(), [1, 2]);
    assert!(plain.print_ready().is_ok());
}

#[test]
fn sheets_as_pictures() {
    let b = book(&[(300, 420), (420, 300)]);
    for gray in [false, true] {
        let p = PrintPlan { gray, ..plan(2) };
        let press = open(&b).print_ready().unwrap();
        let sheets = p.sheets(&press.sizes).unwrap();
        let mut made = Pictured::default();
        for s in &sheets {
            made.add(press.picture(eng(), &p, s, 150.0, false).unwrap(), gray, s.sideways).unwrap();
        }
        let out = made.done(&p, gray, false).unwrap();
        assert_eq!((count(&out), poppler_text(&out).trim()), (2, ""));
        let list = String::from_utf8(tool("pdfimages", &["-list"], &out, &[])).unwrap();
        assert!(list.contains(if gray { "gray" } else { "rgb" }) && list.contains("1240  1754"), "{list}");
        let plain = press.print(&p, &sheets, false).unwrap();
        for i in 0..2 {
            let (a, z) = (poppler(&plain, i), poppler(&out, i));
            assert_eq!((a.w, a.h), (z.w, z.h));
            let far = a.px.iter().zip(&z.px).filter(|(a, z)| a.abs_diff(**z) > 90).count();
            assert!(far < 900, "sheet {i}: {far} points differ");
        }
    }
}

#[test]
fn what_cannot_be_printed_is_said() {
    let press = open(&book(&[(300, 400)])).print_ready().unwrap();
    let no = |p: PrintPlan, why: &str| { let e = p.sheets(&press.sizes).unwrap_err().to_string(); assert!(e.contains(why), "{e}") };
    no(plan(0), "Those pages");
    no(plan(2), "Those pages");
    no(PrintPlan { paper: (10.0, 10.0), ..plan(1) }, "The paper has to be");
    no(PrintPlan { edge: 290.0, ..plan(1) }, "no room");
    no(PrintPlan { edge: f32::NAN, ..plan(1) }, "no room");
    no(PrintPlan { way: PrintWay::Pages { size: PageSize::Scale(0.0) }, ..plan(1) }, "percent");
    no(PrintPlan { way: PrintWay::Several { cols: 0, rows: 1, down: false, right: false, lines: false, best: false }, ..plan(1) }, "Up to 20");
    no(PrintPlan { way: PrintWay::Poster { scale: 100.0, overlap: 0.0, marks: false, names: false, whole: true }, paper: (100.0, 100.0), ..plan(1) }, "more than");
    no(PrintPlan { way: PrintWay::Poster { scale: 3.0, overlap: 560.0, marks: false, names: false, whole: true }, ..plan(1) }, "no room");
}

/// The settings that a file asks for, as they stand in it.
fn wishes_of(b: &[u8]) -> String {
    let f = load(b);
    let v = f.catalog().unwrap().get(b"ViewerPreferences").and_then(|v| f.dereference(v)).map(|v| v.1.clone()).unwrap_or(lopdf::Object::Null);
    let Ok(v) = v.as_dict() else { return String::new() };
    let mut all: Vec<String> = v.iter().map(|(k, o)| format!("{} {}", String::from_utf8_lossy(k), format!("{o:?}").replace(['/', ','], ""))).collect();
    all.sort();
    all.join("; ")
}
#[test]
fn a_file_asks_how_to_be_printed() {
    let mut m = Mk::new();
    for i in 1..=6 {
        m.page(&text_at(72, 700, &format!("Leaf {i}")), helv(), dictionary! {});
    }
    // Something that this app does not know stays.
    let b = m.done_with(dictionary! { "ViewerPreferences" => dictionary! { "PickTrayByPDFSize" => true } }, dictionary! {});
    let mut d = open(&b);
    assert_eq!(d.print_wish().unwrap(), (PrintWish::default(), false));
    let wish = PrintWish { actual: true, sides: "pad".into(), copies: 3, pages: vec![0, 1, 2, 4] };
    let p = Props { print: wish.clone(), right_to_left: true, panel: "none".into(), ..Props::default() };
    d.set_props(&p).unwrap();
    let out = d.to_bytes().unwrap();
    let said = wishes_of(&out);
    for w in ["Direction R2L", "Duplex DuplexFlipShortEdge", "NumCopies 3", "PickTrayByPDFSize true", "PrintPageRange [1 3 5 5]", "PrintScaling None"] {
        assert!(said.contains(w), "{w}: {said}");
    }
    let mut e = open(&out);
    assert_eq!((e.print_wish().unwrap(), e.facts().unwrap().props), ((wish.clone(), true), p.clone()));
    // The pages that are asked for are followed: 1, 2, 3 and 5 of the old ones.
    let after = |f: &dyn Fn(&mut Doc)| {
        let mut e = open(&out);
        f(&mut e);
        let e = &mut open(&e.to_bytes().unwrap());
        let on = e.print_wish().unwrap().0.pages;
        (on.iter().map(|i| e.text(*i).unwrap().trim().to_owned()).collect::<Vec<_>>().join(", "), on)
    };
    assert_eq!(after(&|e| e.delete_pages(&[1]).unwrap()), ("Leaf 1, Leaf 3, Leaf 5".into(), vec![0, 1, 3]));
    assert_eq!(after(&|e| e.move_pages(&[4], 0).unwrap()), ("Leaf 5, Leaf 1, Leaf 2, Leaf 3".into(), vec![0, 1, 2, 3]));
    assert_eq!(after(&|e| e.insert_blank(2).unwrap()), ("Leaf 1, Leaf 2, Leaf 3, Leaf 5".into(), vec![0, 1, 3, 5]));
    assert_eq!(after(&|e| e.delete_pages(&[0, 1, 2, 4]).unwrap()), (String::new(), vec![]));
    // Taken back by one undo, and taken out by hand.
    d.undo().unwrap();
    assert_eq!(d.print_wish().unwrap(), (PrintWish::default(), false));
    e.set_props(&Props { print: PrintWish::default(), right_to_left: false, ..p.clone() }).unwrap();
    assert_eq!(wishes_of(&e.to_bytes().unwrap()), "DisplayDocTitle false; PickTrayByPDFSize true".replace("DisplayDocTitle false; ", ""));
    for bad in [PrintWish { copies: 1000, ..wish.clone() }, PrintWish { sides: "both".into(), ..wish.clone() }, PrintWish { pages: vec![6], ..wish.clone() }, PrintWish { pages: vec![2, 1], ..wish.clone() }] {
        assert!(e.set_props(&Props { print: bad, ..p.clone() }).is_err());
    }
    // Nonsense in a file is no wish.
    let odd = |v: lopdf::Dictionary| {
        let mut m = Mk::new();
        m.page(&text_at(72, 700, "One"), helv(), dictionary! {});
        open(&m.done_with(dictionary! { "ViewerPreferences" => v }, dictionary! {})).print_wish().unwrap().0
    };
    assert_eq!(odd(dictionary! { "NumCopies" => -4, "Duplex" => 7, "PrintScaling" => "AppDefault", "PrintPageRange" => ints(&[3, 1, -9, 0, 5]) }), PrintWish::default());
    assert_eq!(odd(dictionary! { "NumCopies" => 1_000_000, "PrintPageRange" => ints(&[-5, 99_999]) }), PrintWish { copies: 999, pages: vec![0], ..PrintWish::default() });
}

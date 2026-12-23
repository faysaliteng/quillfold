//! Copies as OFD, judged by two readers that share no code with the engine or with each other: ofd-core and sofd.
//! Only sofd knows how to cut a drawing by a path. It is not there on Linux.
#[path = "../../engine/tests/kit/mod.rs"]
mod kit;
use kit::*;
use ofd_core::model::graphics::PageBlock;
use std::io::Cursor;

struct Copied {
    bytes: Vec<u8>,
    notes: Vec<ArchiveNote>,
}
fn copy(d: &mut Doc) -> Copied {
    let path = root().join(format!("tmp/t/{}-{:p}.ofd", std::process::id(), d));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    d.ofd_start().unwrap();
    for i in 0..d.page_count() {
        d.ofd_page(i).unwrap();
    }
    let notes = d.ofd_notes().unwrap();
    d.ofd_write(&path).unwrap();
    let bytes = std::fs::read(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    if let Ok(dir) = std::env::var("OFD_SHOW") {
        std::fs::write(format!("{dir}/{}.ofd", bytes.len()), &bytes).unwrap();
    }
    Copied { bytes, notes }
}
impl Copied {
    fn part(&self, name: &str) -> String {
        let mut z = zip::ZipArchive::new(Cursor::new(&self.bytes)).unwrap();
        let mut s = String::new();
        std::io::Read::read_to_string(&mut z.by_name(name).unwrap(), &mut s).unwrap();
        s
    }
    fn page(&self, i: usize) -> String {
        self.part(&format!("Doc_0/Pages/Page_{i}/Content.xml"))
    }
    /// The text of a page as ofd-core finds it, one line for each piece.
    fn text(&self, i: usize) -> Vec<String> {
        fn walk(all: &[PageBlock], out: &mut Vec<String>) {
            for b in all {
                match b {
                    PageBlock::Text(t) => out.push(t.text_codes.iter().filter_map(|c| c.text.clone()).collect()),
                    PageBlock::Block(g) => walk(&g.objects, out),
                    _ => {}
                }
            }
        }
        let mut r = ofd_core::OfdReader::new(ofd_core::OfdPackage::new(Cursor::new(&self.bytes[..])).unwrap()).unwrap();
        let body = r.ofd().doc_bodies[0].clone();
        let d = r.load_document(&body).unwrap();
        let p = r.load_page(&d, &d.pages()[i]).unwrap();
        let mut out = vec![];
        p.content.iter().flat_map(|c| &c.layers).for_each(|l| walk(&l.objects, &mut out));
        out
    }
    fn says(&self, words: &str) -> Option<&ArchiveNote> {
        self.notes.iter().find(|n| n.text.contains(words))
    }
}
/// Two dots of these are a quarter of a millimetre.
const DPI: f64 = 192.0;
/// A page as sofd draws it. It has to know every font, letter and picture.
#[cfg(any(target_os = "macos", windows))]
fn sofd_page(c: &Copied, i: usize) -> Pic {
    let d = sofd::Document::open_bytes(&c.bytes).unwrap();
    let o = d.render_page(i, &sofd::RenderOptions { dpi: DPI as _, ..Default::default() }).unwrap();
    assert!(o.is_complete(), "page {i}: {} letters, {} pieces of text and {} pictures are missing", o.missing_glyphs, o.skipped_font_runs, o.skipped_image_ops);
    Pic { w: o.width as _, h: o.height as _, px: o.rgba_bytes().chunks_exact(4).flat_map(|c| [c[0], c[1], c[2]]).collect() }
}
/// A page as ofd-core draws it.
fn core_page(c: &Copied, i: usize) -> Pic {
    let mut r = ofd_core::OfdReader::new(ofd_core::OfdPackage::new(Cursor::new(&c.bytes[..])).unwrap()).unwrap();
    let body = r.ofd().doc_bodies[0].clone();
    let d = r.load_document(&body).unwrap();
    let o = r.render_page_to_image(&d, i, &ofd_core::render::RenderOptions::with_dpi(DPI as _)).unwrap();
    Pic { w: o.width() as _, h: o.height() as _, px: o.pixels().flat_map(|c| [c[0], c[1], c[2]]).collect() }
}
fn ours(d: &mut Doc, i: usize) -> Pic {
    let (w, h, px) = d.render(i, DPI as f32 / 72.0, None).unwrap();
    Pic { w: w as _, h: h as _, px: px.chunks_exact(4).flat_map(|c| [c[0], c[1], c[2]]).collect() }
}
/// The same for pages full of text. PDFium puts small letters on whole dots, which smears thin lines in another way than
/// the other two do, so it draws here with twice as many. Fields are shown without the tint that says where they are.
fn finely(d: &mut Doc, i: usize) -> Pic {
    let p = image::load_from_memory(&d.page_picture(i, 2.0 * DPI as f32, None).unwrap()).unwrap().to_rgb8();
    let (w, h) = (p.width() / 2, p.height() / 2);
    let px = (0..h).flat_map(|y| (0..w).map(move |x| (x, y))).flat_map(|(x, y)| {
        let four = [(0, 0), (1, 0), (0, 1), (1, 1)].map(|(u, v)| p.get_pixel(2 * x + u, 2 * y + v).0);
        [0, 1, 2].map(|k| (four.iter().map(|c| c[k] as u32).sum::<u32>() / 4) as u8)
    });
    Pic { w: w as _, h: h as _, px: px.collect() }
}
/// How many dots of a picture have a colour that does not lie between those of the other one within a quarter of a
/// millimetre. Programs smooth edges in their own ways, and what they put there lies between the colours on both sides.
/// Next to edges 80 of 255 are allowed, as letters on whole dots can be off by a quarter of a dot. Where both pictures are
/// even, the colours have to be the same.
fn off(a: &Pic, b: &Pic) -> usize {
    assert!(a.w.abs_diff(b.w) <= 1 && a.h.abs_diff(b.h) <= 1, "{} x {} and {} x {}", a.w, a.h, b.w, b.h);
    let (w, h) = (a.w.min(b.w), a.h.min(b.h));
    let around = |p: &Pic, x: usize, y: usize| {
        let (mut lo, mut hi) = ([255u8; 3], [0u8; 3]);
        for (u, v) in (y.saturating_sub(2)..(y + 3).min(h)).flat_map(|v| (x.saturating_sub(2)..(x + 3).min(w)).map(move |u| (u, v))) {
            let c = p.at(u as f32, v as f32);
            (0..3).for_each(|k| (lo[k], hi[k]) = (lo[k].min(c[k]), hi[k].max(c[k])));
        }
        (lo, hi)
    };
    let mut n = 0;
    for (x, y) in (0..h).flat_map(|y| (0..w).map(move |x| (x, y))) {
        let (p, q) = (a.at(x as f32, y as f32), b.at(x as f32, y as f32));
        let (r, s) = (around(a, x, y), around(b, x, y));
        n += (0..3).any(|k| {
            let even = r.1[k] - r.0[k] <= 8 && s.1[k] - s.0[k] <= 8;
            let least = if even { 12 } else { 80 };
            let out = |c: u8, (lo, hi): ([u8; 3], [u8; 3])| c < lo[k].saturating_sub(least) || c > hi[k].saturating_add(least);
            out(p[k], s) || out(q[k], r)
        }) as usize;
    }
    n
}
/// The measure finds a line that is missing and a tint that is another one.
#[test]
fn small_differences_are_seen() {
    let paper = |c: [u8; 3]| Pic { w: 60, h: 60, px: c.repeat(3600) };
    let mut line = paper([255; 3]);
    line.px[30 * 180..31 * 180].fill(100);
    assert_eq!(off(&paper([255; 3]), &line), 60);
    assert_eq!(off(&paper([255; 3]), &paper([240, 245, 255])), 3600);
    assert_eq!(off(&line, &line), 0);
}
/// For a look at what went wrong: `OFD_SHOW` names a folder for the pictures.
fn show(name: &str, p: &Pic) {
    if let Ok(dir) = std::env::var("OFD_SHOW") {
        image::save_buffer(format!("{dir}/{name}.png"), &p.px, p.w as u32, p.h as u32, image::ColorType::Rgb8).unwrap();
    }
}
type Draw = fn(&mut Doc, usize) -> Pic;
type Reader = (&'static str, fn(&Copied, usize) -> Pic);
#[cfg(any(target_os = "macos", windows))]
const CUTS: &[Reader] = &[("sofd", sofd_page)];
#[cfg(any(target_os = "macos", windows))]
const BOTH: &[Reader] = &[("sofd", sofd_page), ("ofd-core", core_page)];
#[cfg(not(any(target_os = "macos", windows)))]
const CUTS: &[Reader] = &[];
#[cfg(not(any(target_os = "macos", windows)))]
const BOTH: &[Reader] = &[("ofd-core", core_page)];
/// For drawings with closed lines, whose last corner sofd leaves open, and for signs like &, after which it loses blanks.
const CORE: &[Reader] = &[("ofd-core", core_page)];
/// Where these pages do not look as before: the file, the page, the reader and how many dots.
fn differ(name: &str, d: &mut Doc, c: &Copied, pages: std::ops::Range<usize>, draw_ours: Draw, readers: &[Reader]) -> Vec<String> {
    let mut bad = vec![];
    for i in pages {
        let a = draw_ours(d, i);
        show(&format!("{name}-{i}-ours"), &a);
        for (who, draw) in readers {
            let b = draw(c, i);
            show(&format!("{name}-{i}-{who}"), &b);
            let n = off(&a, &b);
            println!("{name} page {} {who}: {n}", i + 1);
            if n > 0 {
                bad.push(format!("{name} page {} in {who}: {n} dots", i + 1));
            }
        }
    }
    bad
}
fn same(name: &str, d: &mut Doc, c: &Copied, pages: std::ops::Range<usize>, readers: &[Reader]) {
    let bad = differ(name, d, c, pages, ours, readers);
    assert!(bad.is_empty(), "{bad:?}");
}

#[test]
fn whole_files_look_the_same() {
    let mut bad = vec![];
    for name in ["report", "garden", "pictures", "quartz", "form", "rtl", "rtl-quartz", "rtl-web"] {
        let mut d = open(&std::fs::read(root().join(format!("tests-pdf/{name}.pdf"))).unwrap());
        let c = copy(&mut d);
        println!("{name}: {} bytes, {:?}", c.bytes.len(), c.notes);
        let pages = 0..d.page_count();
        bad.extend(differ(name, &mut d, &c, pages, finely, if name == "pictures" { CORE } else { BOTH }));
    }
    assert!(bad.is_empty(), "{bad:?}");
}

/// Lines of all kinds, holes, a page on its side, four inks and a see-through colour.
#[test]
fn drawings_keep_their_shapes_and_colours() {
    let mut m = Mk::new();
    let none = || dictionary! {};
    m.page(
        "4 w 1 J 1 j [20 10] 5 d 1 0 0 RG 60 700 m 300 700 l 300 600 l S [] 0 d 0 J 0 j 0 0.5 0 RG 100 500 m 200 580 l 300 500 l s
         0 0 1 rg 60 300 200 150 re 110 340 100 70 re f* 0.5 g 320 300 200 150 re 370 340 100 70 re f 0 G 1 w 350 500 200 60 re B
         q 8 0 0 0.5 0 0 cm 2 w 10 300 m 40 300 l 40 400 l S Q 0 w 60 100 m 500 100 l S 60 80 300 0 re f 100 200 m 150 280 250 280 300 200 c 200 150 l h b",
        none(),
        none(),
    );
    m.page("1 0 0 rg 100 200 50 80 re f 0 0 1 RG 3 w 60 60 m 460 60 l 460 660 l S 0 g 300 500 m 400 500 l 350 600 l f", none(), dictionary! { "Rotate" => 90, "CropBox" => ints(&[50, 40, 500, 700]) });
    m.page("0 1 1 0 k 60 600 100 100 re f 1 0 0 0 K 8 w 200 600 100 100 re S /Half gs 0 0 1 rg 100 500 200 150 re f", dictionary! { "ExtGState" => dictionary! { "Half" => dictionary! { "ca" => Object::Real(0.4) } } }, none());
    let mut d = open(&m.done());
    let c = copy(&mut d);
    same("drawings", &mut d, &c, 0..3, CORE);
    same("drawings", &mut d, &c, 1..2, BOTH);
    // The line that is wider in one direction than in the other.
    assert!(c.notes.len() == 1 && c.says("unusual outline").unwrap().pages == [0], "{:?}", c.notes);
    assert_eq!([0, 1, 2].map(|i| c.page(i).matches("<ofd:ImageObject").count()), [1, 0, 0], "nothing else has to be a picture");
    assert!(c.page(2).contains("Alpha=\"102\""), "{}", c.page(2));
    assert!(c.page(1).contains("PhysicalBox>0 0 232.8333 158.75<"), "{}", &c.page(1)[..400]);
}

/// Cut by a circle, by a rectangle, and by both, with text and a picture inside.
#[test]
fn what_is_cut_stays_cut() {
    let mut m = Mk::new();
    let round = "300 400 m 300 455 255 500 200 500 c 145 500 100 455 100 400 c 100 345 145 300 200 300 c 255 300 300 345 300 400 c h W n ";
    m.page(
        &format!("q {round} 1 0 0 rg 0 0 180 792 re f 0 0 1 rg 180 0 250 792 re f 1 g BT /F1 60 Tf 90 380 Td (Rounded) Tj ET Q q 50 50 100 100 re W n 0 g 0 0 100 612 re f 1 0 0 rg BT /F1 40 Tf 60 90 Td (Straight) Tj ET Q
                  q 350 350 100 100 re W n 1 0 0 1 200 0 cm {round} 0 0.5 0 rg 0 0 600 600 re f Q q 300 100 m 500 100 l 400 250 l h 350 130 m 450 130 l 400 200 l h W* n 0.5 g 250 50 300 300 re f Q"),
        helv(),
        dictionary! {},
    );
    let mut d = open(&m.done());
    let c = copy(&mut d);
    assert!(c.page(0).contains("<ofd:Clips>") && !c.page(0).contains("ImageObject"), "a cut is a cut: {}", c.page(0));
    assert_eq!(c.text(0), ["Rounded", "Straight"]);
    // ofd-core does not know cuts at all.
    same("cuts", &mut d, &c, 0..1, CUTS);
}

/// What the format cannot say, or this program does not say, becomes a picture.
#[test]
fn gradients_and_blends_look_the_same() {
    let mut m = Mk::new();
    let round = "300 400 m 300 455 255 500 200 500 c 145 500 100 455 100 400 c 100 345 145 300 200 300 c 255 300 300 345 300 400 c h W n ";
    let f = m.d.add_object(dictionary! { "FunctionType" => 2, "Domain" => ints(&[0, 1]), "C0" => ints(&[1, 0, 0]), "C1" => ints(&[0, 0, 1]), "N" => 1 });
    let sh = m.d.add_object(dictionary! { "ShadingType" => 2, "ColorSpace" => "DeviceRGB", "Coords" => ints(&[100, 0, 500, 0]), "Function" => f, "Extend" => vec![true.into(), true.into()] });
    m.page(&format!("q {round} /Sh sh Q 0 g 400 400 100 100 re f"), dictionary! { "Shading" => dictionary! { "Sh" => sh } }, dictionary! {});
    // PDFium puts tiles on whole dots. These have a whole number of them in every resolution that is used here.
    let tile = m.stream(dictionary! { "Type" => "Pattern", "PatternType" => 1, "PaintType" => 1, "TilingType" => 1, "BBox" => ints(&[0, 0, 24, 24]), "XStep" => 24, "YStep" => 24, "Resources" => dictionary! {} }, b"0 0.6 0 rg 0 0 12 12 re f");
    let res = dictionary! { "Pattern" => dictionary! { "P" => tile }, "ExtGState" => dictionary! { "M" => dictionary! { "BM" => "Multiply" } } };
    m.page("/Pattern cs /P scn 100 100 300 200 re f 1 1 0 rg 100 400 200 200 re f q /M gs 0 1 1 rg 200 500 200 200 re f Q 0 g 450 700 50 50 re f", res, dictionary! {});
    let group = m.form(dictionary! { "Group" => dictionary! { "S" => "Transparency" }, "Resources" => helv() }, "1 0 0 rg 100 400 100 100 re f 0 0 1 rg 150 450 100 100 re f BT /F1 24 Tf 100 600 Td (Words in glass) Tj ET");
    m.page("0 1 0 rg 0 380 180 80 re f /Half gs /G Do", dictionary! { "XObject" => dictionary! { "G" => group }, "ExtGState" => dictionary! { "Half" => dictionary! { "ca" => Object::Real(0.5) } } }, dictionary! {});
    let mut d = open(&m.done());
    let c = copy(&mut d);
    same("blends", &mut d, &c, 0..3, BOTH);
    assert_eq!(c.says("gradients and patterns").unwrap().pages, [0, 1]);
    assert_eq!(c.says("See-through").unwrap().pages, [1, 2]);
    assert!(c.text(2).concat().contains("Words in glass"), "{:?}", c.text(2));
}

#[test]
fn text_stays_text() {
    let mut m = Mk::new();
    m.page(
        "BT /F1 24 Tf 72 700 Td (Plain words, 12.50) Tj 0 -40 Td 3 Tc 10 Tw 80 Tz (Spread words) Tj 0 Tc 0 Tw 100 Tz 0 -40 Td [(Gr) -200 (\\374n) 100 (e)] TJ
         0 -40 Td 1 Tr 1 0 0 RG (Outline) Tj 0 Tr 0 -40 Td (H) Tj 5 Ts (up) Tj 0 Ts ( down) Tj ET
         BT /F1 18 Tf 0.866 0.5 -0.5 0.866 300 300 Tm (Turned text) Tj ET BT /F1 12 Tf 3 Tr 72 100 Td (Only to be found) Tj ET",
        helv(),
        dictionary! {},
    );
    m.page("BT /F1 30 Tf 100 100 Td (On its side) Tj ET", helv(), dictionary! { "Rotate" => 270 });
    let mut d = open(&m.done());
    let c = copy(&mut d);
    same("text", &mut d, &c, 0..2, BOTH);
    let t = c.text(0);
    for w in ["Plain words, 12.50", "Spread words", "Grüne", "Outline", "Turned text", "Only to be found"] {
        assert!(t.iter().any(|x| x == w), "{w} in {t:?}");
    }
    assert_eq!(c.text(1), ["On its side"]);
    assert!(!c.page(0).contains("ImageObject"));
    assert!(c.part("Doc_0/PublicRes.xml").contains("<ofd:FontFile>"), "the font comes along");
}

/// Two letters that both claim to be an A.
#[test]
fn a_font_that_does_not_tell_the_truth_still_looks_right() {
    let mut m = Mk::new();
    let map = m.stream(dictionary! {}, b"/CIDInit /ProcSet findresource begin begincmap 1 begincodespacerange <00> <FF> endcodespacerange 2 beginbfchar <41> <0041> <42> <0041> endbfchar endcmap end");
    let f = dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica", "Encoding" => "WinAnsiEncoding", "ToUnicode" => map };
    m.page("BT /F1 60 Tf 72 600 Td (ABBA) Tj ET", dictionary! { "Font" => dictionary! { "F1" => f } }, dictionary! {});
    let mut d = open(&m.done());
    let c = copy(&mut d);
    same("lies", &mut d, &c, 0..1, BOTH);
    assert_eq!(c.text(0), ["AAAA"], "what is copied is what the file says");
    assert!(c.page(0).contains("CGTransform"));
}

#[test]
fn letters_that_are_drawings_can_still_be_found() {
    let mut m = Mk::new();
    let a = m.stream(dictionary! {}, b"1000 0 0 0 750 750 d1 0 0 750 750 re f");
    let font = m.d.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type3", "FontBBox" => ints(&[0, 0, 750, 750]), "FontMatrix" => vec![Object::Real(0.001), 0.into(), 0.into(), Object::Real(0.001), 0.into(), 0.into()], "CharProcs" => dictionary! { "a" => a }, "Encoding" => dictionary! { "Type" => "Encoding", "Differences" => vec![97.into(), "a".into()] }, "FirstChar" => 97, "LastChar" => 97, "Widths" => ints(&[1000]), "Resources" => dictionary! {} });
    m.page("1 0 0 rg BT /F1 40 Tf 72 600 Td (aaa) Tj ET", dictionary! { "Font" => dictionary! { "F1" => font } }, dictionary! {});
    let mut d = open(&m.done());
    let c = copy(&mut d);
    same("drawn", &mut d, &c, 0..1, BOTH);
    assert_eq!(c.text(0), ["aaa"]);
    assert_eq!(c.says("Some text is shown as a picture").unwrap().pages, [0]);
}

#[test]
fn pictures_keep_their_dots() {
    let mut m = Mk::new();
    let px: Vec<u8> = (0..40 * 30).flat_map(|i| [(i % 40 * 6) as u8, (i / 40 * 8) as u8, 90]).collect();
    let look = || dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 40, "Height" => 30, "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8 };
    let mask = m.stream(dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 40, "Height" => 30, "ColorSpace" => "DeviceGray", "BitsPerComponent" => 8 }, &(0..1200).map(|i| if i % 40 < 20 { 255 } else { 60 }).collect::<Vec<u8>>());
    let plain = m.stream(look(), &px);
    let (mut soft, mut photo) = (look(), look());
    soft.set("SMask", mask);
    let soft = m.stream(soft, &px);
    let mut jpeg = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 95).encode(&px, 40, 30, image::ExtendedColorType::Rgb8).unwrap();
    photo.set("Filter", "DCTDecode");
    let photo = m.stream(photo, &jpeg);
    let stencil = m.stream(dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 8, "Height" => 8, "ImageMask" => true, "BitsPerComponent" => 1 }, &[0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55, 0xAA, 0x55]);
    m.page(
        "0 1 0 rg 0 0 612 100 re f q 200 0 0 150 50 600 cm /P Do Q q 200 0 0 150 300 600 cm /P Do Q q 0 200 -150 0 250 350 cm /J Do Q q 200 0 0 150 50 30 cm /S Do Q q 0 0 1 rg 160 0 0 160 320 350 cm /T Do Q",
        dictionary! { "XObject" => dictionary! { "P" => plain, "J" => photo, "S" => soft, "T" => stencil } },
        dictionary! {},
    );
    let mut d = open(&m.done());
    let c = copy(&mut d);
    let mut z = zip::ZipArchive::new(Cursor::new(&c.bytes)).unwrap();
    let mut files: Vec<(String, Vec<u8>)> = vec![];
    for i in 0..z.len() {
        let (mut f, mut b) = (z.by_index(i).unwrap(), vec![]);
        std::io::Read::read_to_end(&mut f, &mut b).unwrap();
        files.push((f.name().unwrap().into_owned(), b));
    }
    let of = |e: &str| files.iter().filter(|f| f.0.ends_with(e)).collect::<Vec<_>>();
    assert!(of(".jpg").len() == 1 && of(".jpg")[0].1 == jpeg, "the photo is taken over as it is");
    assert_eq!(of(".png").len(), 3, "a picture that is used twice is there once");
    assert!(of(".png").iter().any(|f| image::load_from_memory(&f.1).unwrap().to_rgb8().as_raw() == &px), "every dot is the same");
    same("dots", &mut d, &c, 0..1, BOTH);
}

#[test]
fn the_rest_of_the_file_comes_along_or_is_named() {
    let mut m = Mk::new();
    let layer = m.d.add_object(dictionary! { "Type" => "OCG", "Name" => Object::string_literal("Secret layer") });
    let mut res = helv();
    res.set("Properties", dictionary! { "L" => layer });
    let link = dictionary! { "Type" => "Annot", "Subtype" => "Link", "Rect" => ints(&[10, 10, 60, 60]) };
    let square = dictionary! { "Type" => "Annot", "Subtype" => "Square", "Rect" => ints(&[300, 300, 400, 400]), "C" => ints(&[1, 0, 0]), "F" => 4 };
    m.page(&(text_at(72, 700, "Seen & <kept>") + "/OC /L BDC " + &text_at(72, 600, "Hidden words") + "EMC"), res, dictionary! { "Annots" => vec![link.into()] });
    m.page(&text_at(72, 700, "Second page"), helv(), dictionary! { "Annots" => vec![square.into()] });
    let (one, two) = (m.pages[0], m.pages[1]);
    let (all, top, kid) = (m.d.new_object_id(), m.d.new_object_id(), m.d.new_object_id());
    m.d.set_object(all, dictionary! { "Type" => "Outlines", "First" => top, "Last" => top, "Count" => 2 });
    m.d.set_object(top, dictionary! { "Title" => Object::string_literal("Start"), "Parent" => all, "First" => kid, "Last" => kid, "Count" => 1, "Dest" => vec![one.into(), "Fit".into()] });
    m.d.set_object(kid, dictionary! { "Title" => Object::string_literal("Part <1>"), "Parent" => top, "Dest" => vec![two.into(), "Fit".into()] });
    let catalog = dictionary! { "Outlines" => all, "OCProperties" => dictionary! { "OCGs" => vec![layer.into()], "D" => dictionary! { "OFF" => vec![layer.into()] } } };
    let info = dictionary! { "Title" => Object::string_literal("A & B"), "Author" => Object::string_literal("Test"), "Keywords" => Object::string_literal("red, green"), "CreationDate" => Object::string_literal("D:20250203101112Z") };
    let mut d = open(&m.done_with(catalog, info));
    let before = d.info();
    let c = copy(&mut d);
    let after = d.info();
    assert!(after.undo.is_none() && !after.dirty && after.rev == before.rev, "a copy is no change");
    same("rest", &mut d, &c, 0..1, CORE);
    same("rest", &mut d, &c, 1..2, BOTH);
    assert_eq!(c.text(0), ["Seen & <kept>"]);
    assert!(!c.page(0).contains("Hidden"));
    assert!(c.says("Layers that are switched off").is_some());
    assert_eq!(c.says("Links do not work").unwrap().pages, [0]);
    assert_eq!(c.says("Comments and drawings are part").unwrap().pages, [1]);
    let mut r = ofd_core::OfdReader::new(ofd_core::OfdPackage::new(Cursor::new(&c.bytes[..])).unwrap()).unwrap();
    let body = r.ofd().doc_bodies[0].clone();
    let doc = r.load_document(&body).unwrap();
    let marks = doc.document.outlines.as_ref().unwrap();
    assert_eq!((&*marks.outline_elems[0].title, &*marks.outline_elems[0].children[0].title), ("Start", "Part <1>"));
    let text = c.part("Doc_0/Document.xml");
    let id = text.split("\" BaseLoc=\"Pages/Page_1/").next().unwrap().rsplit("ID=\"").next().unwrap();
    assert!(text.split("Part &lt;1&gt;").nth(1).unwrap().contains(&format!("PageID=\"{id}\"")), "{text}");
    let about = c.part("OFD.xml");
    for w in ["<ofd:Title>A &amp; B</ofd:Title>", "<ofd:Author>Test</ofd:Author>", "<ofd:Keyword>green</ofd:Keyword>", "<ofd:CreationDate>2025-02-03<"] {
        assert!(about.contains(w), "{w} in {about}");
    }
}

#[test]
fn it_says_no_when_it_has_to() {
    let mut d = open(&one(&text_at(72, 700, "Words"), dictionary! {}));
    assert!(d.ofd_page(0).is_err(), "nothing was started");
    d.ofd_start().unwrap();
    assert!(d.ofd_notes().is_err() && d.ofd_page(1).is_err(), "a page is missing, and there is no second one");
    d.ofd_page(0).unwrap();
    d.rotate_pages(&[0], 1).unwrap();
    assert!(d.ofd_notes().unwrap_err().to_string().contains("changed"));
    let mut d = open(&std::fs::read(root().join("tests-pdf/restricted.pdf")).unwrap());
    assert!(d.ofd_start().unwrap_err().to_string().contains("protected"));
    // Damaged content is no reason to give up.
    let mut d = open(&one("q q BT /Nope 12 Tf (x) Tj /None Do 1 0 0 rg 10 10 50 50 re f [ ( Q Q Q", dictionary! {}));
    copy(&mut d);
}
/// Files with wrong bytes in all places either give a copy or a message.
#[test]
fn damaged_files_do_no_harm() {
    let mut m = Mk::new();
    m.page("q 1 0 0 rg 10 10 100 100 re W n BT /F1 20 Tf 12 14 Td [(Cut) -200 (words)] TJ ET Q 2 w [3 1] 0 d 50 50 m 90 90 200 10 300 300 c b* /F1 9 Tf", helv(), dictionary! {});
    let mut files = vec![m.done()];
    files.extend(["quartz", "report", "rtl"].map(|n| std::fs::read(root().join(format!("tests-pdf/{n}.pdf"))).unwrap()));
    let (mut seed, mut made) = (7u64, 0);
    let mut some = |n: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) as usize % n
    };
    for (i, whole) in files.iter().enumerate() {
        for _ in 0..if i == 0 { 300 } else { 40 } {
            let mut b = whole.clone();
            for _ in 0..1 + some(6) {
                let at = some(b.len());
                b[at] = some(256) as u8;
            }
            let Ok(mut d) = eng().open_bytes(b, None) else { continue };
            made += (d.ofd_start().is_ok() && (0..d.page_count()).all(|p| d.ofd_page(p).is_ok()) && d.ofd_notes().is_ok()) as usize;
        }
    }
    assert!(made > 200, "only {made} copies were made");
}

//! Copies for archiving, the check against PDF/A, and the check for print.
//! With ARCHIVE_SAMPLES set, `samples` also writes all copies into that folder, for veraPDF to judge.
mod kit;
use kit::*;
use std::collections::BTreeSet;
use std::path::Path;

/// Makes a copy. Pages that cannot be kept become pictures if `pictures` says so.
fn archive(d: &mut Doc, level: Standard, pictures: bool) -> Result<(Vec<u8>, ArchiveCopy, Vec<usize>), String> {
    let mut turned: Vec<usize> = vec![];
    loop {
        d.archive_start(level, &turned).map_err(|e| e.to_string())?;
        for &p in &turned {
            d.archive_picture(p).map_err(|e| e.to_string())?;
        }
        let c = d.archive_build().map_err(|e| format!("{e:#}"))?;
        let differ: Vec<usize> = (0..d.page_count()).filter(|p| !d.archive_look(*p).unwrap()).collect();
        if c.faults.is_empty() && differ.is_empty() {
            return Ok((d.archive_bytes().unwrap(), c, turned));
        }
        let more: BTreeSet<usize> = c.faults.iter().filter(|f| f.help == Help::Picture).flat_map(|f| f.pages.clone()).chain(differ.clone()).filter(|p| !turned.contains(p)).collect();
        if !pictures || more.is_empty() {
            return Err(format!("different: {differ:?}, broken: {:#?}", c.faults));
        }
        println!("{more:?} become pictures: different {differ:?}, broken {:?}", c.faults.iter().filter(|f| f.help == Help::Picture).map(|f| (f.rule, &f.text, &f.pages)).collect::<Vec<_>>());
        turned.extend(more);
    }
}
fn kept(b: &[u8], level: Standard) -> (Vec<u8>, ArchiveCopy) {
    let (out, c, turned) = archive(&mut open(b), level, false).unwrap_or_else(|e| panic!("{e}"));
    assert!(turned.is_empty());
    (out, c)
}
fn rules(b: &[u8], level: Standard) -> BTreeSet<&'static str> {
    open(b).check_standard(level).unwrap().iter().map(|f| f.rule).collect()
}
/// What programs that share no code with the engine say about a copy: it opens, all fonts are inside, and it looks the same.
fn sound(before: Option<&[u8]>, after: &[u8], what: &str) {
    // PDFium rounds numbers after six digits whenever it writes a file, which can move an edge by one dot in poppler. So
    // the original is written by it too before the two are compared.
    look_alike(before.map(|b| open(b).to_bytes().unwrap()).map(|b| (0..load(&b).get_pages().len()).map(|i| poppler(&b, i)).collect()), after, what)
}
/// The same for a file that only names its fonts: every program shows such a file with other fonts, so what we show counts.
fn sound_here(before: &[u8], after: &[u8], what: &str, turned: &[usize]) {
    look_alike(None, after, what);
    let (mut a, mut b) = (open(before), open(after));
    for i in 0..a.page_count() {
        let (large_a, large_b) = (mean_pic(&mut a, i), mean_pic(&mut b, i));
        let (b, other) = (engine_pic(&mut b, i), poppler(after, i));
        // The thinnest lines are one dot wide, whatever a dot is. So they are lighter or darker in a picture of the page,
        // but they are there, and nothing else is.
        let off = if turned.contains(&i) { apart(&large_a, &large_b) } else { other_dots(&large_a, &large_b) };
        println!("{what}: page {} has {off} other dots, {} are allowed", i + 1, b.w * b.h / 5000);
        assert!(off * 5000 <= b.w * b.h, "{what}: page {} differs in {off} dots", i + 1);
        // The other program draws the letters of the copy where we draw them.
        let off = apart(&b, &other);
        assert!(off <= 100, "{what}: another program shows page {} with {off} other dots", i + 1);
    }
}
/// A page drawn four times as large and made small again, so that it does not matter how thin lines are smoothed.
fn mean_pic(d: &mut Doc, page: usize) -> Pic {
    let (w, h, px) = d.render(page, 4.0, None).unwrap();
    let (full, w, h) = (w as usize, w as usize / 4, h as usize / 4);
    let mean = |x: usize, y: usize, k: usize| ((0..16).map(|i| px[((y * 4 + i / 4) * full + x * 4 + i % 4) * 4 + k] as u32).sum::<u32>() / 16) as u8;
    Pic { w, h, px: (0..w * h * 3).map(|i| mean(i / 3 % w, i / 3 / w, i % 3)).collect() }
}
/// The dots that have ink in one picture and none within one dot of that place in the other.
fn apart(a: &Pic, b: &Pic) -> usize {
    assert_eq!((a.w, a.h), (b.w, b.h));
    let dark = |p: &Pic, x: usize, y: usize, most: u16| p.px[(y * p.w + x) * 3..][..3].iter().map(|v| *v as u16).sum::<u16>() / 3 < most;
    let lost = |a: &Pic, b: &Pic| (1..a.h - 1).flat_map(|y| (1..a.w - 1).map(move |x| (x, y))).filter(|&(x, y)| dark(a, x, y, 140) && !(0..9).any(|i| dark(b, x + i % 3 - 1, y + i / 3 - 1, 215))).count();
    lost(a, b) + lost(b, a)
}
/// The dots of either picture that are lighter or darker, in any colour, than all dots around that place in the other.
/// Edges are smoothed in different ways, but nothing may be missing or stand somewhere else.
fn other_dots(a: &Pic, b: &Pic) -> usize {
    assert_eq!((a.w, a.h), (b.w, b.h));
    let lost = |a: &Pic, b: &Pic| {
        let far = |x: usize, y: usize| (0..3).any(|k| {
            let around = (0..9).map(|i| b.px[((y + i / 3 - 1) * b.w + x + i % 3 - 1) * 3 + k]);
            let (lo, hi) = around.fold((255, 0), |(lo, hi), v| (v.min(lo), v.max(hi)));
            let v = a.px[(y * a.w + x) * 3 + k];
            lo.saturating_sub(v) >= 40 || v.saturating_sub(hi) >= 40
        });
        (1..a.h - 1).flat_map(|y| (1..a.w - 1).map(move |x| (x, y))).filter(|&(x, y)| far(x, y)).count()
    };
    lost(a, b) + lost(b, a)
}
fn look_alike(before: Option<Vec<Pic>>, after: &[u8], what: &str) {
    assert!(after.starts_with(b"%PDF-1."), "{what}");
    let fonts = String::from_utf8_lossy(&tool("pdffonts", &[], after, &[])).into_owned();
    // The columns behind the name and the kind: encoding, inside, part, text, object.
    let out: Vec<&str> = fonts.lines().skip(2).filter(|l| !l.contains("Type 3") && l.split_whitespace().rev().nth(4) != Some("yes")).collect();
    assert!(out.is_empty(), "{what}: not inside: {out:#?}");
    let info = String::from_utf8_lossy(&tool("pdfinfo", &[], after, &[])).into_owned();
    assert!(info.contains("Encrypted:       no") && info.contains("JavaScript:      no"), "{what}: {info}");
    let Some(before) = before else { return };
    for (i, a) in before.iter().enumerate() {
        let b = poppler(after, i);
        assert_eq!((a.w, a.h), (b.w, b.h), "{what}: page {}", i + 1);
        let off = other_dots(a, &b);
        assert!(off * 2000 <= a.w * a.h, "{what}: page {} differs in {off} of {} dots", i + 1, a.w * a.h);
    }
}

// ---- Files that break the rules, each in its own way

fn font(kind: &str, name: &str) -> Dictionary {
    dictionary! { "Type" => "Font", "Subtype" => kind, "BaseFont" => name, "Encoding" => "WinAnsiEncoding" }
}
fn fonts(list: &[(&str, Dictionary)]) -> Dictionary {
    let mut f = Dictionary::new();
    list.iter().for_each(|(k, d)| f.set(*k, d.clone()));
    dictionary! { "Font" => f }
}
fn rect(x: i64, y: i64, w: i64, h: i64) -> Object {
    ints(&[x, y, x + w, y + h])
}
/// All the usual fonts, none of them inside.
fn usual_fonts() -> Vec<u8> {
    let names = ["Helvetica", "Helvetica-Bold", "Helvetica-Oblique", "Times-Roman", "Times-BoldItalic", "Courier", "Courier-Bold"];
    let list: Vec<(String, Dictionary)> = names.iter().enumerate().map(|(i, n)| (format!("F{i}"), font("Type1", n))).collect();
    let mut res = fonts(&list.iter().map(|(k, d)| (&**k, d.clone())).collect::<Vec<_>>());
    if let Ok(Object::Dictionary(f)) = res.get_mut(b"Font") {
        f.set("S", dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Symbol" });
        f.set("Z", dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "ZapfDingbats" });
    }
    let mut s: String = (0..names.len()).map(|i| format!("BT /F{i} 14 Tf 72 {} Td (Lantern quay, 12.50 \\(net\\) \\344\\366\\374 \\200) Tj ET\n", 700 - 30 * i)).collect();
    s += "BT /S 14 Tf 72 400 Td (abc \\245) Tj ET BT /Z 14 Tf 72 370 Td (abc4) Tj ET\n";
    let mut m = Mk::new();
    m.page(&s, res, dictionary! {});
    m.done()
}
fn colours() -> Vec<u8> {
    let mut m = Mk::new();
    let tint = |a: &[f64], b: &[f64]| dictionary! { "FunctionType" => 2, "Domain" => ints(&[0, 1]), "N" => 1, "C0" => a.iter().map(|&v| Object::Real(v)).collect::<Vec<_>>(), "C1" => b.iter().map(|&v| Object::Real(v)).collect::<Vec<_>>() };
    let spot: Object = vec!["Separation".into(), "Harbour Blue".into(), "DeviceCMYK".into(), tint(&[0.0; 4], &[1.0, 0.6, 0.0, 0.1]).into()].into();
    let axial = dictionary! { "ShadingType" => 2, "ColorSpace" => "DeviceCMYK", "Coords" => ints(&[72, 0, 540, 0]), "Function" => tint(&[1.0, 0.0, 0.0, 0.0], &[0.0, 1.0, 1.0, 0.0]) };
    let four: Vec<u8> = (0..64u32).flat_map(|i| [(i * 4) as u8, 0, (255 - i * 4) as u8, 0]).collect();
    let image = m.stream(dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 8, "Height" => 8, "BitsPerComponent" => 8, "ColorSpace" => "DeviceCMYK", "Interpolate" => true, "Alternates" => Object::Array(vec![]) }, &four);
    let res = dictionary! { "ColorSpace" => dictionary! { "Spot" => spot }, "Shading" => dictionary! { "Sh" => axial }, "XObject" => dictionary! { "Im" => image } };
    let s = "0 1 1 0 k 72 650 100 60 re f 1 0 0 0 K 4 w 200 650 100 60 re S 0.2 0.5 0.9 rg 330 650 100 60 re f 0.5 g 450 650 60 60 re f\n/Spot cs 1 scn 72 560 100 60 re f 0.4 scn 200 560 100 60 re f\n/DeviceCMYK cs 0 0 1 0 scn 330 560 100 60 re f\nq 72 460 468 60 re W n /Sh sh Q q 150 0 0 100 72 330 cm /Im Do Q\n";
    m.page(s, res, dictionary! {});
    m.done()
}
/// See-through drawings, a soft mask and a picture with a soft mask, in a page that is mixed as for print.
fn see_through() -> Vec<u8> {
    let mut m = Mk::new();
    let ramp: Vec<u8> = (0..=255).collect();
    let mask = m.stream(dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 256, "Height" => 1, "BitsPerComponent" => 8, "ColorSpace" => "DeviceGray" }, &ramp);
    let image = m.stream(dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 1, "Height" => 1, "BitsPerComponent" => 8, "ColorSpace" => "DeviceRGB", "SMask" => mask }, &[200, 30, 30]);
    let gs = |v: Dictionary| Object::Dictionary(v);
    let res = dictionary! {
        "ExtGState" => dictionary! { "Half" => gs(dictionary! { "Type" => "ExtGState", "ca" => 0.5, "CA" => 0.5 }), "Mul" => gs(dictionary! { "BM" => "Multiply", "TR" => "Identity", "HTP" => ints(&[0, 0]) }), "Odd" => gs(dictionary! { "BM" => "Sparkle", "OPM" => 1, "OP" => true }) },
        "XObject" => dictionary! { "Im" => image }
    };
    let s = "0.1 0.4 0.8 rg 72 600 200 100 re f q /Half gs 0.9 0.2 0.1 rg 150 550 200 100 re f Q q /Mul gs 1 1 0 rg 72 450 120 100 re f 0 1 1 rg 130 420 120 100 re f Q q /Odd gs 0 0.5 0 rg 400 600 80 80 re f Q q 300 0 0 80 72 300 cm /Im Do Q\n";
    m.page(s, res, dictionary! { "Group" => dictionary! { "S" => "Transparency", "CS" => "DeviceCMYK" } });
    m.done()
}
fn glass() -> Vec<u8> {
    let mut m = Mk::new();
    m.page("/Half gs 1 0 0 rg 72 680 200 40 re f\n", dictionary! { "ExtGState" => dictionary! { "Half" => dictionary! { "ca" => 0.4 } } }, dictionary! {});
    m.done()
}
fn actions() -> Vec<u8> {
    let mut m = Mk::new();
    let js = |s: &str| dictionary! { "S" => "JavaScript", "JS" => Object::string_literal(s) };
    let link = |a: Dictionary, y: i64| dictionary! { "Type" => "Annot", "Subtype" => "Link", "Rect" => rect(72, y, 100, 20), "Border" => ints(&[0, 0, 0]), "A" => a };
    let launch = m.d.add_object(dictionary! { "S" => "Launch", "F" => Object::string_literal("tool.exe") });
    let web = dictionary! { "S" => "URI", "URI" => Object::string_literal("https://example.com/"), "Next" => vec![launch.into(), Object::Dictionary(js("app.alert(1)"))] };
    let annots = vec![link(web, 700).into(), link(js("app.alert(2)"), 660).into(), dictionary! { "Type" => "Annot", "Subtype" => "Link", "Rect" => rect(72, 620, 100, 20), "A" => launch }.into()];
    m.page(&(text_at(72, 705, "A link to a page") + &text_at(72, 665, "Two that go")), helv(), dictionary! { "Annots" => Object::Array(annots), "AA" => dictionary! { "O" => js("x()") } });
    let first = m.pages[0];
    let names = dictionary! { "JavaScript" => dictionary! { "Names" => vec![Object::string_literal("a"), js("y()").into()] }, "Dests" => dictionary! { "Names" => vec![Object::string_literal("top"), Object::Array(vec![first.into(), "Fit".into()])] } };
    m.done_with(dictionary! { "OpenAction" => js("z()"), "AA" => dictionary! { "WC" => js("w()") }, "Names" => names }, dictionary! {})
}
/// Comments of many kinds, some of them hidden or without a picture of their own, and an attached file.
fn comments() -> Vec<u8> {
    let mut m = Mk::new();
    let held = m.stream(dictionary! { "Type" => "EmbeddedFile" }, b"Lantern,12\n");
    let spec = m.d.add_object(dictionary! { "Type" => "Filespec", "F" => Object::string_literal("prices.csv"), "EF" => dictionary! { "F" => held } });
    let look = m.form(dictionary! { "BBox" => ints(&[0, 0, 60, 20]) }, "0.8 0 0 RG 2 w 1 1 58 18 re S");
    let a = |kind: &str, y: i64, more: Dictionary| {
        let mut x = dictionary! { "Type" => "Annot", "Subtype" => kind, "Rect" => rect(300, y, 60, 20), "C" => ints(&[1, 0, 0]), "Contents" => Object::string_literal("Said") };
        more.iter().for_each(|(k, v)| x.set(k.clone(), v.clone()));
        Object::Dictionary(x)
    };
    let annots = vec![
        a("Highlight", 700, dictionary! { "QuadPoints" => ints(&[300, 720, 360, 720, 300, 700, 360, 700]) }),
        a("Square", 660, dictionary! { "AP" => dictionary! { "N" => look, "D" => look }, "F" => 4 }),
        a("Text", 620, dictionary! { "Name" => "Note" }),
        a("Underline", 580, dictionary! { "QuadPoints" => ints(&[300, 600, 360, 600, 300, 580, 360, 580]) }),
        a("Square", 540, dictionary! { "F" => 2, "AP" => dictionary! { "N" => look } }),
        a("FileAttachment", 500, dictionary! { "FS" => spec, "AP" => dictionary! { "N" => look } }),
        a("Movie", 460, dictionary! {}),
    ];
    m.page(&text_at(72, 700, "Marked words"), helv(), dictionary! { "Annots" => Object::Array(annots) });
    m.done_with(dictionary! { "Names" => dictionary! { "EmbeddedFiles" => dictionary! { "Names" => vec![Object::string_literal("prices"), spec.into()] } } }, dictionary! {})
}
fn fields() -> Vec<u8> {
    let mut m = Mk::new();
    let on = m.form(dictionary! { "BBox" => ints(&[0, 0, 20, 20]) }, "0 g 4 4 12 12 re f");
    let press = m.form(dictionary! { "BBox" => ints(&[0, 0, 60, 20]) }, "0.7 g 0 0 60 20 re f");
    let w = |more: Dictionary| {
        let mut x = dictionary! { "Type" => "Annot", "Subtype" => "Widget", "F" => 4 };
        more.iter().for_each(|(k, v)| x.set(k.clone(), v.clone()));
        x
    };
    let list: Vec<ObjectId> = [
        w(dictionary! { "FT" => "Tx", "T" => Object::string_literal("name"), "V" => Object::string_literal("Ada"), "DA" => Object::string_literal("/F1 12 Tf 0 g"), "Rect" => rect(72, 700, 200, 20) }),
        w(dictionary! { "FT" => "Btn", "T" => Object::string_literal("agree"), "V" => "Yes", "AS" => "Yes", "Rect" => rect(72, 660, 20, 20), "AP" => dictionary! { "N" => dictionary! { "Yes" => on } } }),
        w(dictionary! { "FT" => "Btn", "Ff" => 65536, "T" => Object::string_literal("go"), "Rect" => rect(72, 620, 60, 20), "AP" => dictionary! { "N" => press }, "A" => dictionary! { "S" => "ResetForm" }, "AA" => dictionary! { "D" => dictionary! { "S" => "JavaScript", "JS" => Object::string_literal("q()") } } }),
        w(dictionary! { "FT" => "Tx", "T" => Object::string_literal("secret"), "F" => 2, "DA" => Object::string_literal("/F1 12 Tf 0 g"), "Rect" => rect(72, 580, 60, 20) }),
    ]
    .map(|x| m.d.add_object(x))
    .into();
    let refs: Vec<Object> = list.iter().map(|&i| i.into()).collect();
    m.page(&text_at(72, 730, "Please fill in"), helv(), dictionary! { "Annots" => refs.clone() });
    m.done_with(dictionary! { "AcroForm" => dictionary! { "Fields" => refs, "NeedAppearances" => true, "DA" => Object::string_literal("/F1 12 Tf 0 g"), "DR" => helv(), "XFA" => Object::string_literal("<xdp/>") } }, dictionary! {})
}
fn layers() -> Vec<u8> {
    let mut m = Mk::new();
    let g: Vec<ObjectId> = ["Plan", "Notes"].iter().map(|n| m.d.add_object(dictionary! { "Type" => "OCG", "Name" => Object::string_literal(*n) })).collect();
    let mut res = helv();
    res.set("Properties", dictionary! { "A" => g[0], "B" => g[1] });
    m.page("/OC /A BDC 0 0.4 0.8 rg 72 600 100 100 re f EMC /OC /B BDC 0.9 0 0 rg 200 600 100 100 re f EMC\n", res, dictionary! {});
    let all: Vec<Object> = g.iter().map(|&g| g.into()).collect();
    m.done_with(dictionary! { "OCProperties" => dictionary! { "OCGs" => all, "D" => dictionary! { "OFF" => vec![g[1].into()], "Order" => vec![g[0].into()], "AS" => Object::Array(vec![dictionary! { "Event" => "View" }.into()]) } } }, dictionary! {})
}
/// The packing method that the standard forbids, written by hand: every byte as a code of nine bits.
fn lzw(data: &[u8]) -> Vec<u8> {
    let (mut out, mut hold, mut bits) = (vec![], 0u32, 0);
    let mut code = |c: u32| {
        hold = hold << 9 | c;
        bits += 9;
        while bits >= 8 {
            bits -= 8;
            out.push((hold >> bits) as u8);
        }
    };
    for part in data.chunks(200) {
        code(256);
        part.iter().for_each(|&b| code(b as u32));
    }
    code(257);
    code(0);
    out
}
fn packings() -> Vec<u8> {
    let mut m = Mk::new();
    let px: Vec<u8> = (0..48u32).map(|i| (i * 5) as u8).collect();
    let image = m.stream(dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 4, "Height" => 4, "BitsPerComponent" => 8, "ColorSpace" => "DeviceRGB", "Filter" => "LZWDecode", "Intent" => "Bright" }, &lzw(&px));
    let mut res = helv();
    res.set("XObject", dictionary! { "Im" => image });
    let hex: String = lzw(&px).iter().map(|b| format!("{b:02x}")).collect();
    let s = format!("/Bright ri q 100 0 0 100 72 600 cm /Im Do Q q 100 0 0 100 200 600 cm BI /W 4 /H 4 /BPC 8 /CS /RGB /F [/AHx /LZW] /I true ID {hex}> EI Q\nBX 12 oddword EX BT /F1 12 Tf 72 500 Td <4C616E7465726E2> Tj ET /Gone Do\n");
    m.page(&s, res, dictionary! {});
    // Content in the forbidden packing too.
    let packed = lzw(text_at(72, 700, "Packed words").as_bytes());
    let c = m.stream(dictionary! { "Filter" => "LZWDecode" }, &packed);
    m.page("", helv(), dictionary! { "Contents" => c, "Rotate" => 90 });
    m.done()
}
/// Letters that are drawings, a page that is turned and does not begin at 0, and lists of resources that belong to the pages above.
fn odd_pages() -> Vec<u8> {
    let mut m = Mk::new();
    let c = m.stream(dictionary! {}, b"600 0 0 0 500 500 d1 0 0 500 500 re f");
    let t3 = dictionary! { "Type" => "Font", "Subtype" => "Type3", "FontBBox" => ints(&[0, 0, 500, 500]), "FontMatrix" => vec![Object::Real(0.001), 0.into(), 0.into(), Object::Real(0.001), 0.into(), 0.into()], "CharProcs" => dictionary! { "sq" => c }, "Encoding" => dictionary! { "Type" => "Encoding", "Differences" => vec![97.into(), "sq".into()] }, "FirstChar" => 97, "LastChar" => 97, "Widths" => ints(&[600]) };
    let mut res = fonts(&[("F1", font("Type1", "Helvetica")), ("T3", t3)]);
    let inner = m.form(dictionary! {}, "BT /F1 12 Tf 200 500 Td (From above) Tj ET");
    res.set("XObject", dictionary! { "Fm" => inner });
    m.page(&(text_at(150, 400, "Turned and cropped") + "BT /T3 20 Tf 150 350 Td (aaa) Tj ET /Fm Do\n"), res, dictionary! { "MediaBox" => ints(&[-50, 20, 562, 812]), "CropBox" => ints(&[100, 100, 500, 700]), "Rotate" => 270 });
    m.done()
}
fn signed() -> Vec<u8> {
    let mut m = Mk::new();
    let look = m.form(dictionary! { "BBox" => ints(&[0, 0, 120, 30]) }, "0 0 0.6 RG 2 w 4 4 m 60 26 l 116 6 l S");
    let sig = m.d.add_object(dictionary! { "Type" => "Sig", "Filter" => "Adobe.PPKLite", "SubFilter" => "adbe.pkcs7.detached", "ByteRange" => ints(&[0, 10, 20, 10]), "Contents" => Object::String(vec![0; 64], lopdf::StringFormat::Hexadecimal) });
    let w = m.d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Sig", "T" => Object::string_literal("sig"), "V" => sig, "F" => 132, "Rect" => rect(72, 600, 120, 30), "AP" => dictionary! { "N" => look } });
    m.page(&text_at(72, 700, "Agreed"), helv(), dictionary! { "Annots" => vec![w.into()] });
    m.done_with(dictionary! { "AcroForm" => dictionary! { "Fields" => vec![w.into()], "SigFlags" => 3 } }, dictionary! {})
}
fn described() -> Vec<u8> {
    let info = dictionary! { "Title" => lopdf::text_string("Größe <&> “Quay”"), "Author" => Object::string_literal("Ada; Grace"), "Keywords" => Object::string_literal("a, b"), "CreationDate" => Object::string_literal("D:20240229101112+01'30'"), "ModDate" => Object::string_literal("yesterday"), "Trapped" => "True", "Own" => Object::string_literal("Kept"), "Odd" => 5 };
    let mut m = Mk::new();
    let x = m.stream(dictionary! { "Type" => "Metadata", "Subtype" => "XML" }, b"<x:xmpmeta xmlns:x='adobe:ns:meta/'><broken>");
    m.page(&text_at(72, 700, "Described"), helv(), dictionary! {});
    m.done_with(dictionary! { "Metadata" => x, "Lang" => Object::string_literal("en") }, info)
}
/// What the program itself writes: new documents, stamps, boxes with text, comments, fields and recognised words.
fn own_work() -> Vec<u8> {
    let page = Paper { w: 420.0, h: 595.0, ..Paper::default() };
    let mut d = eng().typeset(Source::Html, "<h1>Quay</h1><p>Some <b>bold</b> and <i>slanted</i> words, fi ﬂ é ß – “said”.</p><ul><li>One</li></ul><table><tr><td>A</td><td>12</td></tr></table>", None, &page).unwrap();
    d.add_annot(0, &NewAnnot::Highlight { rects: vec![r(40.0, 40.0, 100.0, 20.0)], color: [255, 220, 0] }).unwrap();
    d.add_annot(0, &NewAnnot::Note { x: 300.0, y: 40.0, text: "Look".into(), color: [255, 200, 0] }).unwrap();
    d.add_annot(0, &NewAnnot::Ink { strokes: vec![vec![(50.0, 400.0), (90.0, 420.0), (130.0, 400.0)]], color: [200, 0, 0], width: 2.0 }).unwrap();
    d.to_bytes().unwrap().to_vec()
}

/// Names of a font and of an ink in the letters of an old system, which are not valid today.
fn old_names() -> Vec<u8> {
    let mut l = load(&std::fs::read(root().join("tests-pdf/quartz.pdf")).unwrap());
    let name = Object::Name(b"Gr\xfcn".to_vec());
    for o in l.objects.values_mut() {
        let Ok(x) = o.as_dict_mut() else { continue };
        for k in ["BaseFont", "FontName"] {
            if x.has(k.as_bytes()) {
                x.set(k, Object::Name(b"ABCDEF+Gr\xfcn".to_vec()));
            }
        }
    }
    let page = *l.get_pages().values().next().unwrap();
    let tint = dictionary! { "FunctionType" => 2, "Domain" => ints(&[0, 1]), "N" => 1, "C0" => ints(&[0, 0, 0, 0]), "C1" => ints(&[1, 0, 1, 0]) };
    let c = l.add_object(Object::Array(vec!["Separation".into(), name, "DeviceCMYK".into(), tint.into()]));
    let mut res = l.get_dictionary(page).unwrap().get(b"Resources").unwrap().clone();
    if let Object::Reference(r) = res {
        res = l.get_object(r).unwrap().clone();
    }
    let x = res.as_dict_mut().unwrap();
    x.set("ColorSpace", { let mut s = x.get(b"ColorSpace").ok().and_then(|s| s.as_dict().ok()).cloned().unwrap_or_default(); s.set("OldInk", c); s });
    l.get_dictionary_mut(page).unwrap().set("Resources", res);
    let more = l.add_object(Stream::new(Dictionary::new(), b" q /OldInk cs 1 scn 500 20 40 40 re f Q".to_vec()));
    let mut all = match l.get_dictionary(page).unwrap().get(b"Contents").unwrap().clone() { Object::Array(a) => a, o => vec![o] };
    all.push(more.into());
    l.get_dictionary_mut(page).unwrap().set("Contents", all);
    let mut b = vec![];
    l.save_to(&mut b).unwrap();
    b
}

fn made() -> Vec<(&'static str, Vec<u8>)> {
    vec![
        ("usual-fonts", usual_fonts()),
        ("colours", colours()),
        ("see-through", see_through()),
        ("glass", glass()),
        ("actions", actions()),
        ("comments", comments()),
        ("fields", fields()),
        ("layers", layers()),
        ("packings", packings()),
        ("odd-pages", odd_pages()),
        ("signed", signed()),
        ("old-names", old_names()),
        ("described", described()),
        ("own-work", own_work()),
    ]
}

/// Every file, at every level. Each copy has to pass our own check when it is read again, and has to look the same to poppler.
#[test]
fn samples() {
    let out = std::env::var_os("ARCHIVE_SAMPLES").map(std::path::PathBuf::from);
    let mut files: Vec<(String, Vec<u8>, bool)> = made().into_iter().map(|(n, b)| (n.to_owned(), b, true)).collect();
    for n in ["form", "garden", "pictures", "quartz", "report", "rtl", "rtl-quartz", "rtl-web"] {
        files.push((n.into(), std::fs::read(root().join("tests-pdf").join(format!("{n}.pdf"))).unwrap(), false));
    }
    let mut wrong = vec![];
    for level in Standard::ALL {
        let short = format!("{level:?}").to_lowercase();
        for (name, bytes, small) in &files {
            let mut d = open(bytes);
            let (b, _, turned) = match archive(&mut d, level, true) {
                Ok(x) => x,
                Err(e) => {
                    wrong.push(format!("{name} {short}: {e}"));
                    continue;
                }
            };
            println!("{name} {short}: {} of {} pages became pictures", turned.len(), d.page_count());
            let left = open(&b).check_standard(level).unwrap();
            if !left.is_empty() {
                wrong.push(format!("{name} {short}: {left:#?}"));
            }
            // Comparing long files at every level would take minutes and show nothing new.
            let what = format!("{name} {short}");
            match name.as_str() {
                "comments" => sound(None, &b, &what),
                // A page that became a picture shows the letters as we draw them.
                _ if !turned.is_empty() => sound_here(bytes, &b, &what, &turned),
                // Print colours without a profile look different in every program, and the other files are broken in
                // ways that poppler complains about. So what we show counts.
                "usual-fonts" | "colours" | "see-through" | "fields" | "packings" => sound_here(bytes, &b, &what, &turned),
                _ => sound((*small || level == Standard::A2b).then_some(bytes), &b, &what),
            }
            if let Some(dir) = &out {
                let dir = dir.join(&short);
                std::fs::create_dir_all(&dir).unwrap();
                std::fs::write(dir.join(format!("{name}.pdf")), &b).unwrap();
            }
        }
    }
    if let Some(dir) = &out {
        // The judge has to refuse these, or his word is worth nothing.
        std::fs::create_dir_all(dir.join("not-a2b")).unwrap();
        for (name, bytes, _) in files.iter().filter(|f| f.2) {
            std::fs::write(dir.join("not-a2b").join(format!("{name}.pdf")), bytes).unwrap();
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[test]
fn faults_are_found() {
    let want: [(&str, Vec<u8>, &[&str], &[&str]); 3] = [
        ("fonts", usual_fonts(), &["font missing"], &[]),
        ("see-through", glass(), &[], &["transparency"]),
        ("packing", packings(), &["packing"], &[]),
    ];
    assert!(rules(&old_names(), Standard::A2b).contains("name"));
    let (out, _) = kept(&old_names(), Standard::A2b);
    // veraPDF refuses letters like ü in the name of a font, although the standard allows them.
    assert!(String::from_utf8_lossy(&tool("pdffonts", &[], &out, &[])).contains("ABCDEF+Grun "));
    // At this level a list names what the font holds, and the blank between two words belongs to it.
    let (out, _) = kept(&std::fs::read(root().join("tests-pdf/rtl.pdf")).unwrap(), Standard::A1b);
    let mut l = load(&out);
    let bold = |o: &Object| o.as_dict().is_ok_and(|x| x.has(b"CIDSet") && x.get(b"FontName").is_ok_and(|n| n.as_name().unwrap().ends_with(b"Arial-BoldMT")));
    let list = l.objects.values().find(|o| bold(o)).unwrap().as_dict().unwrap().get(b"CIDSet").unwrap().as_reference().unwrap();
    let bits = l.get_object(list).unwrap().as_stream().unwrap().get_plain_content().unwrap();
    // The fourth shape of this font is the blank.
    let blank = 4;
    assert_eq!(bits[0] >> (7 - blank) & 1, 1, "{bits:?}");
    let mut less = bits.clone();
    less[0] &= !(0x80 >> blank);
    l.objects.insert(list, Stream::new(Dictionary::new(), less).into());
    let mut b = vec![];
    l.save_to(&mut b).unwrap();
    assert!(rules(&b, Standard::A1b).contains("font list"));
    for (name, b, both, first) in want {
        let (one, two) = (rules(&b, Standard::A1b), rules(&b, Standard::A2b));
        assert!(both.iter().all(|r| one.contains(r) && two.contains(r)), "{name}: {one:?} {two:?}");
        assert!(first.iter().all(|r| one.contains(r) && !two.contains(r)), "{name}: {one:?} {two:?}");
    }
    for (name, b) in made() {
        assert!(!rules(&b, Standard::A2b).is_empty(), "{name} was never made for archiving");
    }
}

#[test]
fn the_document_stays_as_it_is() {
    let b = colours();
    let mut d = open(&b);
    let before = d.info();
    archive(&mut d, Standard::A2b, false).unwrap();
    let after = d.info();
    assert!(after.undo.is_none() && !after.dirty && after.rev == before.rev, "a copy is no change");
    assert_eq!(poppler(&b, 0).px, poppler(&d.to_bytes().unwrap(), 0).px);
}

#[test]
fn a_broken_copy_is_not_saved() {
    let mut d = open(&see_through());
    let to = root().join("tmp/t/refused.pdf");
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    std::fs::remove_file(&to).ok();
    d.archive_start(Standard::A1b, &[]).unwrap();
    assert!(d.archive_save(&to).is_err(), "nothing is made yet");
    d.archive_build().unwrap();
    assert!(d.archive_save(&to).is_err(), "nobody has compared the pages");
    assert!(!d.archive_look(0).unwrap(), "without its transparency the page looks different");
    assert!(d.archive_save(&to).unwrap_err().to_string().contains("PDF/A-1b"));
    assert!(!to.exists());
    // A change in the meantime makes the copy worthless.
    let mut d = open(&colours());
    d.archive_start(Standard::A2b, &[]).unwrap();
    d.archive_build().unwrap();
    d.archive_look(0).unwrap();
    d.rotate_pages(&[0], 1).unwrap();
    assert!(d.archive_save(&to).is_err());
    assert!(!to.exists());
}

#[test]
fn text_stays_text() {
    let b = usual_fonts();
    let (out, c) = kept(&b, Standard::A2b);
    let words = |b: &[u8]| poppler_text(b).split_whitespace().map(str::to_owned).collect::<Vec<_>>();
    assert_eq!(words(&b), words(&out));
    assert!(c.notes.iter().any(|n| n.text.contains("Helvetica-Bold") && n.pages == [0]), "{:?}", c.notes);
}

#[test]
fn a_page_becomes_a_picture_with_words() {
    let mut m = Mk::new();
    m.page(&(text_at(72, 700, "Lantern on the quay") + "/Half gs 1 0 0 rg 72 680 200 40 re f\n"), { let mut r = helv(); r.set("ExtGState", dictionary! { "Half" => dictionary! { "ca" => 0.4 } }); r }, dictionary! { "Rotate" => 90, "CropBox" => ints(&[20, 30, 600, 780]) });
    m.page(&text_at(72, 700, "Second page"), helv(), dictionary! {});
    let b = m.done();
    let (out, _, turned) = archive(&mut open(&b), Standard::A1b, true).unwrap();
    assert_eq!(turned, [0], "only the page that needs it");
    sound(Some(&b), &out, "picture page");
    let t = poppler_text(&out);
    assert!(t.contains("Lantern on the quay") && t.contains("Second page"), "{t}");
    let pics = String::from_utf8_lossy(&tool("pdfimages", &["-list"], &out, &[])).into_owned();
    assert!(pics.lines().skip(2).filter(|l| l.contains(" 300 ")).count() == 1, "{pics}");
}

#[test]
fn scripts_and_programs_are_gone_but_links_stay() {
    let (out, c) = kept(&actions(), Standard::A2b);
    for bad in ["JavaScript", "Launch", "app.alert", "tool.exe"] {
        assert!(!out.windows(bad.len()).any(|w| w == bad.as_bytes()), "{bad} is still there");
    }
    let links = open(&out).links(0).unwrap();
    assert_eq!(links.len(), 3, "the areas stay, even if two of them lead nowhere");
    assert!(out.windows(20).any(|w| w == b"https://example.com/"));
    assert!(c.notes.iter().any(|n| n.text.contains("Scripts")));
}

#[test]
fn attached_files() {
    let b = comments();
    let (two, c) = kept(&b, Standard::A2b);
    assert!(open(&two).attachments().unwrap().is_empty());
    assert!(c.notes.iter().any(|n| n.text.contains("Attached files")), "{:?}", c.notes);
    let (three, _) = kept(&b, Standard::A3b);
    let mut d = open(&three);
    let all = d.attachments().unwrap();
    assert!(!all.is_empty());
    assert_eq!(d.attachment(0).unwrap().0, b"Lantern,12\n");
    let l = load(&three);
    let spec = l.objects.values().find_map(|o| o.as_dict().ok().filter(|x| x.has(b"EF"))).unwrap();
    assert!(["F", "UF", "AFRelationship"].iter().all(|k| spec.has(k.as_bytes())), "{spec:?}");
}

#[test]
fn comments_and_fields() {
    let (out, c) = kept(&comments(), Standard::A2b);
    let l = load(&out);
    let kinds: Vec<String> = l.objects.values().filter_map(|o| o.as_dict().ok()).filter(|x| x.has(b"Rect") && x.has(b"Subtype")).map(|x| String::from_utf8_lossy(x.get(b"Subtype").unwrap().as_name().unwrap()).into_owned()).collect();
    for (k, n) in [("Highlight", 1), ("Square", 1), ("Text", 1), ("Underline", 1), ("Movie", 0), ("FileAttachment", 0)] {
        assert_eq!(kinds.iter().filter(|x| *x == k).count(), n, "{k}: {kinds:?}");
    }
    assert!(c.notes.iter().any(|n| n.text.contains("hidden") && n.pages == [0]));
    let (out, _) = kept(&fields(), Standard::A2b);
    let mut d = open(&out);
    let f = d.fields(0).unwrap();
    assert_eq!(f.len(), 3, "the hidden field is gone: {f:?}");
    assert!(poppler_text(&out).contains("Ada"));
}

#[test]
fn layers_keep_what_is_seen() {
    let b = layers();
    for level in [Standard::A1b, Standard::A2b] {
        let (out, _) = kept(&b, level);
        let p = poppler(&out, 0);
        assert!(like(p.at(120.0, 140.0), [0, 102, 204]) && like(p.at(250.0, 140.0), [255, 255, 255]), "{level:?}");
        assert_eq!(load(&out).catalog().unwrap().has(b"OCProperties"), level != Standard::A1b);
    }
}

/// Inks get a profile. They must not change by more than the eye could notice.
#[test]
fn colours_stay_the_same() {
    let b = colours();
    let (out, _) = kept(&b, Standard::A2b);
    let l = load(&out);
    assert!(!l.objects.values().any(|o| o.as_stream().is_ok_and(|s| s.dict.get(b"ColorSpace").is_ok_and(|c| c.as_name().is_ok_and(|c| c == b"DeviceCMYK")))));
    let (a, z) = (engine_pic(&mut open(&b), 0), engine_pic(&mut open(&out), 0));
    for (x, y) in [(120.0, 120.0), (380.0, 120.0), (480.0, 120.0), (120.0, 205.0), (250.0, 205.0), (380.0, 205.0), (80.0, 300.0), (300.0, 300.0), (530.0, 300.0), (81.0, 456.0), (138.0, 406.0), (212.0, 368.0)] {
        let (p, q) = (a.at(x, y), z.at(x, y));
        assert!((0..3).all(|i| p[i].abs_diff(q[i]) <= 6), "at {x}, {y}: {p:?} became {q:?}");
    }
    // Mixtures from all over the range, not only those that stand in the table of the profile.
    let mut m = Mk::new();
    let part = |i: usize, by: usize| (i * by % 97) as f64 / 96.0;
    let s: String = (0..96).map(|i| format!("{:.3} {:.3} {:.3} {:.3} k {} {} 40 40 re f\n", part(i, 31), part(i, 57), part(i, 73), part(i, 11) * 0.6, i % 12 * 40, i / 12 * 40)).collect();
    m.page(&s, dictionary! {}, dictionary! {});
    let b = m.done();
    let (out, _) = kept(&b, Standard::A2b);
    let (a, z) = (engine_pic(&mut open(&b), 0), engine_pic(&mut open(&out), 0));
    for i in 0..96 {
        let (x, y) = ((i % 12 * 40 + 20) as f32, (792 - i / 12 * 40 - 20) as f32);
        let (p, q) = (a.at(x, y), z.at(x, y));
        assert!((0..3).all(|i| p[i].abs_diff(q[i]) <= 4), "mixture {i}: {p:?} became {q:?}");
    }
}

/// Every font of a file says that its letters are wider than they are.
#[test]
fn wrong_widths_are_put_right() {
    let mut l = load(&std::fs::read(root().join("tests-pdf/quartz.pdf")).unwrap());
    let mut n = 0;
    for o in l.objects.values_mut() {
        let Ok(x) = o.as_dict_mut() else { continue };
        if !x.get(b"Subtype").is_ok_and(|s| s.as_name().is_ok_and(|s| s == b"TrueType")) {
            continue;
        }
        if let Ok(Object::Array(w)) = x.get_mut(b"Widths") {
            w.iter_mut().for_each(|w| *w = Object::Real(w.as_float().unwrap() as f64 + 9.0));
            n += 1;
        }
    }
    assert!(n > 1);
    let mut b = vec![];
    l.save_to(&mut b).unwrap();
    assert!(rules(&b, Standard::A2b).contains("letter width"));
    let (out, _) = kept(&b, Standard::A2b);
    sound(Some(&b), &out, "wrong widths");
    let words = |b: &[u8]| poppler_text(b).split_whitespace().map(str::to_owned).collect::<Vec<_>>();
    assert_eq!(words(&b), words(&out));
}

#[test]
fn both_descriptions_agree() {
    let (out, _) = kept(&described(), Standard::A2b);
    let l = load(&out);
    let info = l.get_dictionary(l.trailer.get(b"Info").unwrap().as_reference().unwrap()).unwrap();
    assert!(!info.has(b"Odd"));
    let xmp = l.catalog().unwrap().get(b"Metadata").unwrap().as_reference().unwrap();
    let s = l.get_object(xmp).unwrap().as_stream().unwrap();
    assert!(!s.dict.has(b"Filter"), "the description can be read without unpacking");
    let t = String::from_utf8(s.content.clone()).unwrap();
    for want in ["Größe &lt;&amp;&gt; “Quay”", "Ada; Grace", "2024-02-29T10:11:12+01:30", "<pdfaid:part>2</pdfaid:part>", "<pdfaid:conformance>B</pdfaid:conformance>"] {
        assert!(t.contains(want), "{want} is missing in {t}");
    }
    let read = String::from_utf8_lossy(&tool("pdfinfo", &[], &out, &[])).into_owned();
    assert!(read.contains("Größe <&> “Quay”") && read.contains("Ada; Grace"), "{read}");
}

#[test]
fn what_cannot_be_kept_is_refused() {
    // No computer has this font.
    let mut m = Mk::new();
    m.page("BT /F1 12 Tf 72 700 Td (Words) Tj ET", fonts(&[("F1", { let mut f = font("TrueType", "NoSuchFace-Regular"); f.set("FirstChar", 87); f.set("LastChar", 87); f.set("Widths", ints(&[1234])); f })]), dictionary! {});
    let b = m.done();
    let e = archive(&mut open(&b), Standard::A2b, false).unwrap_err();
    assert!(e.contains("NoSuchFace-Regular"), "{e}");
    assert_eq!(archive(&mut open(&b), Standard::A2b, true).unwrap().2, [0]);
    // A form that only its own program can show.
    let mut m = Mk::new();
    m.page(&text_at(72, 700, "Please wait"), helv(), dictionary! {});
    let b = m.done_with(dictionary! { "AcroForm" => dictionary! { "Fields" => Object::Array(vec![]), "XFA" => Object::string_literal("<xdp/>") } }, dictionary! {});
    assert!(archive(&mut open(&b), Standard::A2b, true).unwrap_err().contains("XFA"));
    // Its author has forbidden copying.
    assert!(sample("restricted.pdf").archive_start(Standard::A2b, &[]).is_err());
}

// ---- Fonts put into the document itself

#[test]
fn fonts_are_put_inside() {
    let b = usual_fonts();
    let mut d = open(&b);
    assert_eq!(d.embed_fonts().unwrap(), Vec::<String>::new());
    let out = d.to_bytes().unwrap();
    sound_here(&b, &out, "fonts inside", &[]);
    assert!(d.check_print(&[0], 150.0).unwrap().iter().all(|r| r.rule != "font"));
    assert!(d.embed_fonts().is_err(), "there is nothing left to do");
    d.undo().unwrap();
    assert!(d.check_print(&[0], 150.0).unwrap().iter().any(|r| r.rule == "font"));
    d.redo().unwrap();
    assert!(d.check_print(&[0], 150.0).unwrap().iter().all(|r| r.rule != "font"));
}

// ---- Print

fn print(d: &mut Doc) -> Vec<PressRemark> {
    let all: Vec<usize> = (0..d.page_count()).collect();
    d.check_print(&all, 150.0).unwrap()
}
fn places<'a>(all: &'a [PressRemark], rule: &str) -> Vec<&'a PressPlace> {
    all.iter().filter(|r| r.rule == rule).flat_map(|r| &r.places).collect()
}

#[test]
fn print_shop() {
    let mut m = Mk::new();
    let image = m.stream(dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 100, "Height" => 100, "BitsPerComponent" => 8, "ColorSpace" => "DeviceGray" }, &[90; 10000]);
    let form = m.form(dictionary! { "Matrix" => vec![Object::Real(0.1), 0.into(), 0.into(), Object::Real(0.1), 0.into(), 0.into()] }, "1 w 0 0 m 1000 0 l S");
    let res = dictionary! { "XObject" => dictionary! { "Im" => image, "Fm" => form } };
    // 100 dots on one inch, then on half of one; the turned page shows the first at another place.
    m.page("q 72 0 0 72 100 600 cm /Im Do Q q 40 0 0 40 300 600 cm /Im Do Q 0 0 0 1 k 72 500 100 20 re f\n", res.clone(), dictionary! { "Rotate" => 90 });
    m.page("0.1 w 72 400 m 272 400 l S 2 w 72 300 m 272 300 l S /Fm Do 1 0 0 rg 300 300 50 50 re f\n", res, dictionary! { "TrimBox" => ints(&[10, 10, 602, 782]) });
    let mut d = open(&m.done());
    let all = print(&mut d);
    let dots = places(&all, "sharpness");
    assert_eq!(dots.len(), 1, "{all:#?}");
    assert_eq!((dots[0].page, &*dots[0].note), (0, "100 dots per inch"));
    assert!(close(dots[0].rect.unwrap(), r(600.0, 100.0, 72.0, 72.0), 0.1), "{:?}", dots[0].rect);
    let thin = places(&all, "hairline");
    assert_eq!(thin.len(), 1);
    assert_eq!((thin[0].page, &*thin[0].note), (1, "2 lines"));
    assert_eq!(places(&all, "rgb").iter().map(|p| p.page).collect::<Vec<_>>(), [1]);
    assert!(places(&all, "font").is_empty() && places(&all, "transparency").is_empty());
    assert_eq!(places(&all, "trim").iter().map(|p| p.page).collect::<Vec<_>>(), [0]);
    let mut d = open(&see_through());
    assert_eq!(places(&print(&mut d), "transparency").len(), 1);
    let mut d = open(&colours());
    let all = print(&mut d);
    assert!(all.iter().any(|r| r.rule == "ink" && r.text.contains("Harbour Blue")), "{all:#?}");
}

#[test]
fn thin_lines_get_wider_and_nothing_else_moves() {
    let mut m = Mk::new();
    let form = m.form(dictionary! { "BBox" => ints(&[0, 0, 6120, 7920]), "Matrix" => vec![Object::Real(0.1), 0.into(), 0.into(), Object::Real(0.1), 0.into(), 0.into()] }, "1 w 720 2000 m 2720 2000 l S");
    m.page(&("0 w 72 400 m 272 400 l S 72 350 m 272 350 l S 6 w 72 300 m 272 300 l S /Fm Do\n".to_owned() + &text_at(72, 700, "Words")), { let mut r = helv(); r.set("XObject", dictionary! { "Fm" => form }); r }, dictionary! {});
    let b = m.done();
    let mut d = open(&b);
    let before = d.to_bytes().unwrap();
    assert_eq!(d.thicken(&[0], 4.0).unwrap(), 3);
    let out = d.to_bytes().unwrap();
    let (old, new) = (poppler(&b, 0), poppler(&out, 0));
    let dark = |p: &Pic, y: f32| (0..12).filter(|i| p.at(172.0, y - 6.0 + *i as f32)[0] < 120).count();
    for y in [400.0, 350.0, 200.0] {
        assert!(dark(&new, 792.0 - y) >= 3 && dark(&old, 792.0 - y) <= 1, "the line at {y}: {} to {}", dark(&old, 792.0 - y), dark(&new, 792.0 - y));
    }
    assert_eq!(dark(&new, 492.0), dark(&old, 492.0), "a thick line stays as it is");
    assert_eq!(poppler_text(&b), poppler_text(&out));
    assert!(d.thicken(&[0], 4.0).is_err(), "nothing is left to do");
    d.undo().unwrap();
    assert_eq!(poppler(&d.to_bytes().unwrap(), 0).px, poppler(&before, 0).px);
    d.redo().unwrap();
    assert_eq!(poppler(&d.to_bytes().unwrap(), 0).px, new.px);
}

#[test]
fn where_the_paper_is_cut() {
    let mut m = Mk::new();
    m.page(&text_at(172, 400, "Words"), helv(), dictionary! { "CropBox" => ints(&[100, 100, 500, 700]), "Rotate" => 90 });
    let mut d = open(&m.done());
    d.set_trim(&[0], 8.5).unwrap();
    let l = load(&d.to_bytes().unwrap());
    let p = l.get_dictionary(*l.get_pages().get(&1).unwrap()).unwrap();
    let of = |k: &[u8]| p.get(k).unwrap().as_array().unwrap().iter().map(|v| v.as_float().unwrap()).collect::<Vec<_>>();
    assert_eq!(of(b"TrimBox"), [108.5, 108.5, 491.5, 691.5]);
    assert_eq!(of(b"BleedBox"), [100.0, 100.0, 500.0, 700.0]);
    let all = print(&mut d);
    assert!(places(&all, "trim").is_empty() && places(&all, "bleed").is_empty(), "{all:#?}");
    d.set_trim(&[0], 0.0).unwrap();
    assert_eq!(places(&print(&mut d), "bleed").len(), 1);
    assert!(d.set_trim(&[0], 300.0).is_err());
    d.undo().unwrap();
    d.undo().unwrap();
    assert_eq!(places(&print(&mut d), "trim").len(), 1);
}

#[test]
fn damaged_files_do_not_stop_the_program() {
    let whole = std::fs::read(Path::new(&root()).join("tests-pdf/quartz.pdf")).unwrap();
    for cut in [whole.len() / 3, whole.len() / 2, whole.len() * 9 / 10] {
        let mut b = whole.clone();
        // Some bytes in the middle are gone or wrong.
        b[cut..cut + 200].iter_mut().for_each(|x| *x = b' ');
        let Ok(mut d) = eng().open_bytes(b, None) else { continue };
        let _ = d.check_standard(Standard::A2b);
        let _ = d.check_print(&[0], 150.0);
        let _ = archive(&mut d, Standard::A2b, false);
    }
}

/// Windows once made a picture of a page of this form, which no other test does.
#[test]
fn a_form_becomes_a_picture() {
    let b = std::fs::read(root().join("tests-pdf/form.pdf")).unwrap();
    let mut d = open(&b);
    d.archive_start(Standard::A1b, &[0]).unwrap();
    d.archive_picture(0).unwrap();
    assert!(d.archive_build().unwrap().faults.is_empty());
    assert!((0..d.page_count()).all(|i| d.archive_look(i).unwrap()));
    sound_here(&b, &d.archive_bytes().unwrap(), "form", &[0]);
}

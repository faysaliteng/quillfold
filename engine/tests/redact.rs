//! Redaction has to take things out of the file, and leave everything else where it was. Public API only.
mod kit;
use kit::*;

const SECRET: &str = "Zebulon";

/// Every word in the file with its place, as poppler sees it.
fn words(b: &[u8]) -> Vec<(usize, String, [f32; 4])> {
    let t = String::from_utf8(tool("pdftotext", &["-bbox"], b, &["-"])).unwrap();
    let mut page = 0;
    let mut out = vec![];
    for l in t.lines() {
        page += l.contains("<page ") as usize;
        if l.contains("<word ") {
            let v: Vec<f32> = l.split('"').skip(1).step_by(2).take(4).map(|n| n.parse().unwrap()).collect();
            let w = l.split('>').nth(1).unwrap().split('<').next().unwrap();
            out.push((page - 1, w.to_string(), v.try_into().unwrap()));
        }
    }
    out
}
/// The area of a word as displayed.
fn at(b: &[u8], page: usize, word: &str) -> Rect {
    let w = words(b).into_iter().find(|w| w.0 == page && w.1 == word).unwrap_or_else(|| panic!("no {word} on page {page}")).2;
    r(w[0], w[1], w[2] - w[0], w[3] - w[1])
}
fn redact(b: &[u8], page: usize, areas: &[Rect]) -> Vec<u8> {
    let mut d = open(b);
    d.redact(page, areas).unwrap();
    d.to_bytes().unwrap()
}
/// The word is in the file before, and nowhere in it after.
fn gone(before: &[u8], after: &[u8], secret: &str) {
    assert!(!leaks(before, secret).is_empty() || poppler_text(before).contains(secret), "the test itself has no {secret}");
    assert_eq!(leaks(after, secret), Vec::<String>::new(), "{secret} is still in the file");
    assert!(!poppler_text(after).contains(secret), "poppler still reads {secret}");
    let mut d = open(after);
    for p in 0..d.page_count() {
        assert!(!d.text(p).unwrap().contains(secret), "the engine still reads {secret}");
    }
}
/// All words but these are still there, at the same place.
fn rest_stays(before: &[u8], after: &[u8], removed: &[&str]) {
    let new = words(after);
    for (p, w, a) in words(before) {
        if !removed.contains(&&*w) {
            let ok = new.iter().any(|(q, v, b)| *q == p && *v == w && (0..4).all(|i| (a[i] - b[i]).abs() < 0.3));
            assert!(ok, "{w:?} was at {a:?}, now {:?}", new.iter().filter(|n| n.1 == w).collect::<Vec<_>>());
        }
    }
}
fn black(b: &[u8], page: usize, a: Rect) {
    let p = poppler(b, page);
    let inner = r(a.x.ceil() + 1., a.y.ceil() + 1., a.w.floor() - 2., a.h.floor() - 2.);
    assert_eq!(p.count(inner, [0; 3]), inner.w as usize * inner.h as usize, "the area is not black");
}
/// Redacts one word on the first page, and checks everything about it.
fn word(b: &[u8], secret: &str) -> Vec<u8> {
    let a = at(b, 0, secret);
    let out = redact(b, 0, &[a]);
    gone(b, &out, secret);
    rest_stays(b, &out, &[secret]);
    black(&out, 0, a);
    out
}
fn line(s: &str) -> String {
    text_at(72, 700, s)
}
fn page_with(f: impl FnOnce(&mut Mk) -> (String, Dictionary, Dictionary)) -> Vec<u8> {
    let mut m = Mk::new();
    let (c, res, more) = f(&mut m);
    m.page(&c, res, more);
    m.done()
}

#[test]
fn neighbours_stay_in_place() {
    let all: [String; 8] = [
        line("Paid to Zebulon on Monday (today)"),
        "BT /F1 12 Tf 3 Tw 0.7 Tc 85 Tz 72 700 Td (Paid to Zebulon on Monday) Tj 0 -20 Td (next line) Tj ET".into(),
        "BT /F1 12 Tf 72 700 Td [(Paid to ) -30 (Zeb) 40 (ulon) -200 (on) 15 ( Monday)] TJ ( and more) Tj ET".into(),
        "BT /F1 12 Tf 14 TL 72 700 Td (first) Tj (Paid to Zebulon on) ' 1 0.5 (Monday it is) \" T* (last) Tj ET".into(),
        "BT /F1 6 Tf 2 0 0 2 72 700 Tm (Paid to Zebulon on Monday) Tj 1 0 0 1 72 600 Tm (far) Tj ET".into(),
        "q 0.5 0 0 0.5 30 40 cm BT /F1 24 Tf 72 1300 Td (Paid to ) Tj (Zebulon) Tj ( on Monday) Tj ET Q BT /F1 12 Tf 72 500 Td (after) Tj ET".into(),
        "BT /F1 12 Tf 72 700 Td (Paid to \\132eb\\\nul\\157n on Monday) Tj ET".into(),
        "BT /F1 12 Tf 72 700 Td <5061696420746F205A6562756C6F6E206F6E204D6F6E646179> Tj ET".into(),
    ];
    for c in &all {
        at(&one(c, dictionary! {}), 0, SECRET);
    }
    for c in all {
        word(&one(&c, dictionary! {}), SECRET);
    }
}

#[test]
fn fonts_with_other_codes() {
    // The engine's own text uses two-byte glyph numbers.
    let mut d = open(&one("", dictionary! {}));
    d.add_text(0, 72., 80., None, "Paid to Zebulon on Monday", &Restyle::default()).unwrap();
    let b = d.to_bytes().unwrap();
    let out = word(&b, SECRET);
    // Shown by the page itself, or by forms on it.
    let count = |b: &[u8]| -> usize {
        let f = load(b);
        let forms = f.objects.values().filter_map(|o| o.as_stream().ok()).filter(|s| s.dict.get(b"Subtype").and_then(Object::as_name).is_ok_and(|n| n == b"Form"));
        let p = f.page_iter().next().unwrap();
        let own = shown(&f.get_page_content(p)).len();
        own + forms.map(|s| shown(&s.get_plain_content().unwrap()).len()).sum::<usize>()
    };
    // Two bytes per letter. The spaces may stay or go.
    let left = 2 * "PaidtoonMonday".len()..=count(&b) - 2 * SECRET.len();
    assert!(left.contains(&count(&out)), "{} of {} glyph bytes are left, expected {left:?}", count(&out), count(&b));

    // Codes that no program can turn into letters. They still draw the word.
    let codes: Vec<Object> = [Object::Integer(1)].into_iter().chain("Zebulon".chars().map(|c| Object::Name(c.to_string().into_bytes()))).collect();
    let font = dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "ABCDEF+Odd", "FirstChar" => 1, "LastChar" => 7, "Widths" => ints(&[611, 556, 556, 556, 222, 556, 556]), "Encoding" => dictionary! { "Differences" => codes } };
    let mut res = helv();
    res.get_mut(b"Font").unwrap().as_dict_mut().unwrap().set("F2", font);
    let c = format!("{} BT /F2 12 Tf 200 700 Td <01020304050607> Tj ET", line("Visible"));
    let b = page_with(|_| (c, res, dictionary! {}));
    let out = redact(&b, 0, &[r(198., 78., 60., 18.)]);
    let left = load(&out);
    assert!(!left.objects.values().filter_map(|o| o.as_stream().ok()).any(|s| shown(&s.get_plain_content().unwrap_or_default()).windows(4).any(|w| w == [1, 2, 3, 4])));
    assert!(poppler_text(&out).contains("Visible"));
}

#[test]
fn partly_covered_words() {
    let b = one(&line("Paid to Zebulon on Monday"), dictionary! {});
    let a = at(&b, 0, SECRET);
    // From the middle of the b to the middle of the o: those letters go too, Z and e and n stay.
    let out = redact(&b, 0, &[r(a.x + 17., a.y, 20., a.h)]);
    for t in [SECRET, "ebul", "bul", "ulo"] {
        gone(&b, &out, t);
    }
    rest_stays(&b, &out, &[SECRET]);
    assert!(leaks(&out, "Paid to Ze").len() + poppler_text(&out).contains("Ze") as usize > 0);
    // A box that is a little too low or high still takes the word, and does not take the lines next to it.
    let b = one(&format!("{}{}{}", text_at(72, 712, "above"), line("Paid to Zebulon"), text_at(72, 688, "below")), dictionary! {});
    let a = at(&b, 0, SECRET);
    for dy in [-3., 3.] {
        let out = redact(&b, 0, &[r(a.x, a.y + dy, a.w, a.h)]);
        gone(&b, &out, SECRET);
        rest_stays(&b, &out, &[SECRET]);
    }
}

#[test]
fn turned_pages_and_turned_text() {
    for rot in [0, 90, 180, 270] {
        for crop in [false, true] {
            let mut more = dictionary! { "Rotate" => rot };
            if crop {
                more.set("MediaBox", ints(&[-50, -20, 700, 900]));
                more.set("CropBox", ints(&[30, 40, 530, 760]));
            }
            let up = "BT /F1 12 Tf 0 1 -1 0 300 200 Tm (Upward Zebulon words) Tj ET BT /F1 12 Tf 0.8 0.6 -0.6 0.8 150 300 Tm (Slanted Hezekiah words) Tj ET";
            let b = one(&format!("{}{up}", line("Paid to Nehemiah on Monday")), more);
            let mut d = open(&b);
            let hits: Vec<Rect> = [SECRET, "Hezekiah", "Nehemiah"].iter().map(|w| d.search(w).unwrap()[0].rects.iter().copied().reduce(Rect::union).unwrap()).collect();
            let out = redact(&b, 0, &hits);
            for w in [SECRET, "Hezekiah", "Nehemiah"] {
                gone(&b, &out, w);
            }
            let t = open(&out).text(0).unwrap();
            for w in ["Paid", "Monday", "Upward", "words"] {
                assert!(t.contains(w), "{w} is lost on a page turned by {rot}: {t}");
            }
            black(&out, 0, hits[0]);
        }
    }
}

#[test]
fn text_inside_forms() {
    let mut m = Mk::new();
    let mut res = helv();
    let inner = m.form(dictionary! { "Resources" => helv(), "Matrix" => ints(&[1, 0, 0, 1, 10, 0]) }, &text_at(0, 0, "Paid to Zebulon on Monday"));
    let outer = m.form(dictionary! { "Resources" => dictionary! { "XObject" => dictionary! { "In" => inner } } }, "q 2 0 0 2 0 0 cm /In Do Q");
    res.set("XObject", dictionary! { "Fm" => outer });
    let c = format!("{} q 1 0 0 1 50 500 cm /Fm Do Q q 1 0 0 1 50 200 cm /Fm Do Q", line("on the page"));
    m.page(&c, res.clone(), dictionary! {});
    m.page("q 1 0 0 1 50 500 cm /Fm Do Q", res, dictionary! {});
    let b = m.done();
    let first = words(&b).into_iter().filter(|w| w.0 == 0 && w.1 == SECRET).min_by(|a, b| a.2[1].total_cmp(&b.2[1])).unwrap().2;
    let a = r(first[0], first[1], first[2] - first[0], first[3] - first[1]);
    // The form is drawn three times. Only the covered one changes.
    let out = redact(&b, 0, &[a]);
    let left: Vec<_> = words(&out).into_iter().filter(|w| w.1 == SECRET).collect();
    assert_eq!((left.len(), left.iter().filter(|w| w.0 == 1).count()), (2, 1), "{left:?}");
    rest_stays(&b, &out, &[SECRET]);
    // With all of them covered, the word is gone from the file.
    let mut d = open(&b);
    let all: Vec<_> = words(&b).into_iter().filter(|w| w.1 == SECRET).collect();
    for p in 0..2 {
        let areas: Vec<Rect> = all.iter().filter(|w| w.0 == p).map(|w| r(w.2[0], w.2[1], w.2[2] - w.2[0], w.2[3] - w.2[1])).collect();
        d.redact(p, &areas).unwrap();
    }
    let out = d.to_bytes().unwrap();
    gone(&b, &out, SECRET);
    rest_stays(&b, &out, &[SECRET]);
    // A form without resources uses those of the page. Poppler does not read such text.
    let mut m = Mk::new();
    let bare = m.form(dictionary! {}, &text_at(300, 300, "bare Hezekiah form"));
    let mut res = helv();
    res.set("XObject", dictionary! { "Bare" => bare });
    m.page("/Bare Do", res, dictionary! {});
    let mut d = open(&m.done());
    let a = d.search("Hezekiah").unwrap()[0].rects[0];
    d.redact(0, &[a]).unwrap();
    assert!(leaks(&d.to_bytes().unwrap(), "Hezekiah").is_empty());
    let t = round(&mut d).text(0).unwrap();
    assert!(t.contains("bare") && t.contains("form"));
}

#[test]
fn invisible_repeated_and_clipped_text() {
    // Hidden text of a scanned page.
    word(&one(&format!("BT 3 Tr /F1 12 Tf 72 700 Td (Paid to Zebulon on Monday) Tj ET {}", text_at(72, 600, "end")), dictionary! {}), SECRET);
    // Drawn twice for a bold look, and in white below something else.
    let c = format!("{}{}1 g {} 0 g", line("Paid to Zebulon on"), "BT /F1 12 Tf 72.3 700 Td (Paid to Zebulon on) Tj ET\n", line("Paid to Zebulon on"));
    let b = one(&c, dictionary! {});
    let out = redact(&b, 0, &[at(&b, 0, SECRET)]);
    gone(&b, &out, SECRET);
    // Hidden by a clip, and on a layer that is off.
    let mut m = Mk::new();
    let off = m.d.add_object(dictionary! { "Type" => "OCG", "Name" => Object::string_literal("L") });
    let mut res = helv();
    res.set("Properties", dictionary! { "L" => off });
    m.page(&format!("{} q 0 0 10 10 re W n {} Q /OC /L BDC {} EMC", line("Visible words"), text_at(200, 700, SECRET), text_at(300, 700, "Hezekiah")), res, dictionary! {});
    let b = m.done_with(dictionary! { "OCProperties" => dictionary! { "OCGs" => vec![off.into()], "D" => dictionary! { "OFF" => vec![off.into()] } } }, dictionary! {});
    let out = redact(&b, 0, &[r(190., 75., 200., 25.)]);
    gone(&b, &out, SECRET);
    gone(&b, &out, "Hezekiah");
    rest_stays(&b, &out, &[SECRET, "Hezekiah"]);
    // Next to the page, reached by an area that hangs over the edge.
    let b = one(&format!("{}{}", line("inside"), text_at(615, 700, SECRET)), dictionary! {});
    let mut d = open(&b);
    d.redact(0, &[r(500., 70., 300., 40.)]).unwrap();
    assert!(leaks(&d.to_bytes().unwrap(), SECRET).is_empty());
}

#[test]
fn descriptions_and_structure() {
    let s = |t: &str| Object::string_literal(t);
    let wide = Object::string_literal([0xFE, 0xFF].into_iter().chain(SECRET.encode_utf16().flat_map(|u| u.to_be_bytes())).collect::<Vec<u8>>());
    let mut m = Mk::new();
    let (root, page) = (m.d.new_object_id(), m.d.new_object_id());
    let props = m.d.add_object(dictionary! { "MCID" => 1, "ActualText" => wide.clone() });
    let elem = |m: &mut Mk, k: Object, more: Dictionary| {
        let mut e = dictionary! { "Type" => "StructElem", "S" => "Span", "P" => root, "Pg" => page, "K" => k };
        more.iter().for_each(|(k, v)| e.set(k.clone(), v.clone()));
        m.d.add_object(e)
    };
    let a = elem(&mut m, 0.into(), dictionary! { "ActualText" => s(SECRET), "Alt" => wide.clone(), "E" => s("Zebulon expanded") });
    let b = elem(&mut m, dictionary! { "Type" => "MCR", "MCID" => 1, "Pg" => page }.into(), dictionary! { "Alt" => s(SECRET) });
    let c = elem(&mut m, 2.into(), dictionary! { "Alt" => s("harmless words") });
    let up = elem(&mut m, vec![a.into(), b.into()].into(), dictionary! { "T" => s("About Zebulon"), "Alt" => s("Zebulon again") });
    m.d.objects.insert(root, dictionary! { "Type" => "StructTreeRoot", "K" => vec![up.into(), c.into()], "ParentTree" => dictionary! { "Nums" => vec![0.into(), vec![a.into(), b.into(), c.into()].into()] } }.into());
    let mut res = helv();
    res.set("Properties", dictionary! { "P1" => props });
    let text = "/Span <</MCID 0 /ActualText (Zebulon)>> BDC BT /F1 12 Tf 72 700 Td (Zebulon) Tj ET EMC /Span /P1 BDC BT /F1 12 Tf 130 700 Td (Zebulon) Tj ET EMC /P <</MCID 2 /ActualText (harmless)>> BDC BT /F1 12 Tf 72 600 Td (harmless) Tj ET EMC";
    let made = m.page(text, res, dictionary! { "StructParents" => 0 });
    let p = m.d.objects.remove(&made).unwrap();
    m.d.objects.insert(page, p);
    m.pages = vec![page];
    let before = m.done_with(dictionary! { "StructTreeRoot" => root, "MarkInfo" => dictionary! { "Marked" => true } }, dictionary! {});
    let out = redact(&before, 0, &[r(70., 78., 110., 18.)]);
    gone(&before, &out, SECRET);
    assert!(!leaks(&out, "harmless words").is_empty() && poppler_text(&out).contains("harmless"));
}

#[test]
fn comments_links_and_fields() {
    let s = |t: &str| Object::string_literal(t);
    let mut m = Mk::new();
    let ap = m.form(dictionary! { "Resources" => helv(), "BBox" => ints(&[0, 0, 200, 20]) }, "BT /F1 12 Tf 2 5 Td (Zebulon) Tj ET");
    let note = m.d.new_object_id();
    let popup = m.d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Popup", "Parent" => note, "Rect" => ints(&[400, 100, 500, 200]), "Contents" => s(SECRET) });
    let reply = m.d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Text", "IRT" => note, "Contents" => s("I know Zebulon"), "Rect" => ints(&[500, 300, 520, 320]) });
    m.d.objects.insert(note, dictionary! { "Type" => "Annot", "Subtype" => "Text", "Contents" => s(SECRET), "RC" => s("<p>Zebulon</p>"), "T" => s("Zebulon T."), "Popup" => popup, "Rect" => ints(&[100, 690, 120, 710]) }.into());
    let link = m.d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Link", "A" => dictionary! { "S" => "URI", "URI" => s("mailto:zebulon@example.com") }, "Rect" => ints(&[130, 690, 180, 710]) });
    let parent = m.d.new_object_id();
    let widget = |x: i64, name: &str, v: &str| dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "T" => s(name), "V" => s(v), "DV" => s(v), "F" => 4, "Rect" => ints(&[x, 690, x + 100, 710]), "AP" => dictionary! { "N" => ap }, "DA" => s("/F1 12 Tf 0 g") };
    let mut w = widget(200, "name", SECRET);
    w.set("Parent", parent);
    let field = m.d.add_object(w);
    m.d.objects.insert(parent, dictionary! { "T" => s("group"), "Kids" => vec![field.into()] }.into());
    let mut kept = widget(350, "other", "harmless");
    kept.remove(b"AP");
    let kept = m.d.add_object(kept);
    let far = m.d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Text", "Contents" => s("far away"), "Rect" => ints(&[500, 400, 520, 420]) });
    let xfa = m.stream(dictionary! {}, b"<data><name>Zebulon</name></data>");
    m.page(&line("text"), helv(), dictionary! { "Annots" => vec![note.into(), popup.into(), reply.into(), link.into(), field.into(), kept.into(), far.into()] });
    let before = m.done_with(dictionary! { "AcroForm" => dictionary! { "Fields" => vec![parent.into(), kept.into()], "XFA" => xfa, "DA" => s("/F1 12 Tf 0 g"), "CO" => vec![field.into()] } }, dictionary! {});
    let out = redact(&before, 0, &[r(95., 80., 210., 24.)]);
    for w in [SECRET, "zebulon@example.com"] {
        assert_eq!(leaks(&out, w), Vec::<String>::new(), "{w}");
    }
    let mut d = open(&out);
    assert_eq!(d.annots(0).unwrap().iter().map(|a| &*a.contents).collect::<Vec<_>>(), ["far away"]);
    let f = d.fields(0).unwrap();
    assert_eq!(f.iter().map(|f| (&*f.name, &*f.value)).collect::<Vec<_>>(), [("other", "harmless")]);
    d.set_field(0, f[0].id, "still works").unwrap();
    assert!(poppler_text(&d.to_bytes().unwrap()).contains("still works"));
}

/// A picture that is grey, with a patch in a colour that is used nowhere else. The patch is at a quarter to half of the width and height.
const PATCH: [u8; 3] = [13, 201, 77];
fn raw_picture(w: usize, h: usize) -> Vec<u8> {
    (0..w * h).flat_map(|i| if (w / 4..w / 2).contains(&(i % w)) && (h / 4..h / 2).contains(&(i / w)) { PATCH } else { [150, 150, 150] }).collect()
}
/// The patch is not in any picture of the file, whether it is used or not.
fn patch_gone(what: &str, before: &[u8], after: &[u8]) {
    let find = |b: &[u8]| -> usize {
        let f = load(b);
        f.objects.values().filter_map(|o| o.as_stream().ok()).map(|s| {
            let data = s.get_plain_content().unwrap_or_else(|_| s.content.clone());
            let jpeg = s.filters().unwrap_or_default().contains(&&b"DCTDecode"[..]);
            let px = if jpeg { image::load_from_memory(&data).unwrap().to_rgb8().into_raw() } else { data };
            px.windows(3).filter(|p| p.iter().zip(PATCH).all(|(a, b)| a.abs_diff(b) < if jpeg { 25 } else { 1 })).count()
        }).sum()
    };
    assert!(find(before) > 50, "{what}: the test itself has no patch");
    assert_eq!(find(after), 0, "{what}: hidden picture points are still in the file");
}

#[test]
fn partly_covered_pictures() {
    let (w, h) = (80usize, 60usize);
    let base = |f: Dictionary| {
        let mut d = dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => w as i64, "Height" => h as i64, "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8 };
        f.iter().for_each(|(k, v)| d.set(k.clone(), v.clone()));
        d
    };
    let raw = raw_picture(w, h);
    let mut jpeg = vec![];
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 95).encode(&raw, w as u32, h as u32, image::ExtendedColorType::Rgb8).unwrap();
    // The picture is 320 x 240 points at (100, 200) from the top, so the patch is at (180, 260) with 80 x 60 points.
    let place = "q 320 0 0 240 100 352 cm /Im Do Q";
    let area = r(170., 250., 100., 80.);
    let mut all = vec![];
    for (what, content) in [("plain", place), ("in a form", "/Fm Do"), ("turned", "q 0 240 -320 0 420 352 cm /Im Do Q"), ("with another", "q 320 0 0 240 100 352 cm /Im Do Q q 32 0 0 24 100 50 cm /Tiny Do Q")] {
        for coded in [false, true] {
            let mut m = Mk::new();
            let im = if coded { m.stream(base(dictionary! { "Filter" => "DCTDecode" }), &jpeg) } else { m.stream(base(dictionary! {}), &raw) };
            let tiny = m.stream(base(dictionary! { "Width" => 1, "Height" => 1 }), &[9, 9, 9]);
            let fm = m.form(dictionary! { "Resources" => dictionary! { "XObject" => dictionary! { "Im" => im } } }, place);
            let mut res = helv();
            res.set("XObject", dictionary! { "Im" => im, "Fm" => fm, "Tiny" => tiny });
            // Another page has the picture in its resources, but does not draw it.
            m.page(&format!("{} {content}", line("caption")), res.clone(), dictionary! {});
            m.page(&line("other"), res, dictionary! {});
            let b = m.done();
            // The place of the patch when the picture is turned: up is to the left.
            let area = if what == "turned" { let p = poppler(&b, 0); let hit = |x: usize, y: usize| like(p.at(x as f32, y as f32), PATCH); let xs: Vec<usize> = (0..p.w).filter(|&x| (0..p.h).any(|y| hit(x, y))).collect(); let ys: Vec<usize> = (0..p.h).filter(|&y| (0..p.w).any(|x| hit(x, y))).collect(); r(xs[0] as f32 - 8., ys[0] as f32 - 8., (xs[xs.len() - 1] - xs[0]) as f32 + 16., (ys[ys.len() - 1] - ys[0]) as f32 + 16.) } else { area };
            let p = poppler(&b, 0);
            assert!(rest_of_picture(&p) && p.count(area, PATCH) > 4000, "{what}: the test itself");
            all.push((format!("{what}, jpeg {coded}"), b, area));
        }
    }
    for (what, b, area) in all {
        let out = redact(&b, 0, &[area]);
        patch_gone(&what, &b, &out);
        black(&out, 0, area);
        assert!(rest_of_picture(&poppler(&out, 0)), "{what}: the rest of the picture has to stay");
        rest_stays(&b, &out, &[]);
    }
}
fn rest_of_picture(p: &Pic) -> bool {
    like(p.at(405., 425.), [150; 3]) && like(p.at(115., 215.), [150; 3])
}

#[test]
fn copies_and_masks_of_pictures() {
    let (w, h) = (80usize, 60usize);
    let mut m = Mk::new();
    let im = |more: Dictionary| {
        let mut d = dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => w as i64, "Height" => h as i64, "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8 };
        more.iter().for_each(|(k, v)| d.set(k.clone(), v.clone()));
        d
    };
    let raw = raw_picture(w, h);
    // The mask has the secret as text in its grey values.
    let mut mask = vec![255u8; w * h];
    let at = (h / 3) * w + w / 4 + 2;
    mask[at..at + SECRET.len()].copy_from_slice(SECRET.as_bytes());
    let mask = m.stream(im(dictionary! { "ColorSpace" => "DeviceGray" }), &mask);
    let alt = m.stream(im(dictionary! {}), &raw);
    let thumb = m.stream(im(dictionary! {}), &raw);
    let meta = m.stream(dictionary! { "Type" => "Metadata", "Subtype" => "XML" }, b"<x>Zebulon</x>");
    let pic = m.stream(im(dictionary! { "SMask" => mask, "Alternates" => vec![dictionary! { "Image" => alt, "DefaultForPrinting" => false }.into()], "Metadata" => meta }), &raw);
    let mut res = helv();
    res.set("XObject", dictionary! { "Im" => pic });
    m.page("q 320 0 0 240 100 352 cm /Im Do Q", res, dictionary! { "Thumb" => thumb, "PieceInfo" => dictionary! { "App" => dictionary! { "Private" => Object::string_literal(SECRET) } } });
    let b = m.done();
    assert_eq!(leaks(&b, SECRET).iter().filter(|l| l.contains("stream")).count(), 2);
    let out = redact(&b, 0, &[r(170., 250., 100., 80.)]);
    patch_gone("copies", &b, &out);
    assert_eq!(leaks(&out, SECRET), Vec::<String>::new());
    let p = poppler(&out, 0);
    assert!(like(p.at(405., 425.), [150; 3]));
}

#[test]
fn inline_and_one_bit_pictures() {
    // Inline: 8 x 8 grey points, of which the covered ones spell the secret.
    let mut px = vec![b'@'; 64];
    px[16..23].copy_from_slice(SECRET.as_bytes());
    let hex: String = px.iter().map(|b| format!("{b:02x}")).collect();
    let b = one(&format!("{} q 80 0 0 80 100 600 cm BI /W 8 /H 8 /CS /G /BPC 8 /F /AHx ID {hex}> EI Q", line("caption")), dictionary! {});
    let out = redact(&b, 0, &[r(95., 130., 80., 12.)]);
    assert!(!leaks(&b, SECRET).is_empty());
    assert_eq!(leaks(&out, SECRET), Vec::<String>::new());
    assert!(poppler(&out, 0).at(150., 185.)[0] < 90, "the rest of the picture has to stay");
    // A stencil: one bit per point, painted in the fill colour.
    let mut m = Mk::new();
    let mut px = [0u8; 80];
    px[8..15].copy_from_slice(SECRET.as_bytes());
    let im = m.stream(dictionary! { "Type" => "XObject", "Subtype" => "Image", "Width" => 80, "Height" => 8, "ImageMask" => true, "BitsPerComponent" => 1 }, &px);
    let mut res = helv();
    res.set("XObject", dictionary! { "Im" => im });
    m.page("1 0 0 rg q 160 0 0 80 100 600 cm /Im Do Q", res, dictionary! {});
    let b = m.done();
    let red = |b: &[u8]| like(poppler(b, 0).at(150., 180.), [255, 0, 0]) && like(poppler(b, 0).at(300., 180.), [255; 3]);
    assert!(red(&b) && !leaks(&b, SECRET).is_empty());
    // The secret is not at a multiple of the row length, so cover the rows it is in.
    let out = redact(&b, 0, &[r(90., 110., 180., 30.)]);
    assert_eq!(leaks(&out, SECRET), Vec::<String>::new());
    assert!(red(&out), "the rest of the stencil has to stay");
}

#[test]
fn drawings() {
    // Letters as outlines: inside the area, and across its edge. Frames, backgrounds and lines elsewhere stay.
    let c = format!("0.9 g 60 640 400 80 re f 0 0 1 RG 60 640 400 80 re S 0 g 201.25 690.5 m 207.75 711.25 l 213.5 690.5 l h f 293.5 690.5 m 305.25 711.75 l 331.5 690.5 l h f {}", line("caption"));
    let b = one(&c, dictionary! {});
    let frame = |b: &[u8]| {
        let p = poppler(b, 0);
        like(p.at(100., 140.), [230; 3]) && p.count(r(58., 80., 5., 60.), [115, 115, 242]) + p.count(r(58., 80., 5., 60.), [0, 0, 255]) > 30
    };
    assert!(frame(&b));
    let mut d = open(&b);
    let area = r(195., 75., 115., 35.);
    match d.redact(0, &[area]) {
        Ok(()) => {
            let out = d.to_bytes().unwrap();
            for n in ["207.75", "711.25", "305.25", "711.75"] {
                assert!(leaks(&out, n).is_empty(), "the hidden corner {n} of a drawing is still in the file");
            }
            assert!(frame(&out), "the frame and background have to stay");
            rest_stays(&b, &out, &[]);
        }
        // Refusing is safe too, if nothing changed.
        Err(e) => {
            println!("drawings are refused: {e}");
            assert!(!d.dirty() && d.info().undo.is_none());
            assert_eq!(words(&d.to_bytes().unwrap()), words(&b));
        }
    }
}

#[test]
fn undo_brings_everything_back() {
    let mut d = open(&one(&line("Paid to Zebulon on Monday"), dictionary! {}));
    let before = d.to_bytes().unwrap();
    let a = at(&before, 0, SECRET);
    d.redact(0, &[a]).unwrap();
    assert_eq!(d.info().undo.as_deref(), Some("Redact"));
    let hidden = d.to_bytes().unwrap();
    gone(&before, &hidden, SECRET);
    d.undo().unwrap();
    assert!(!d.dirty());
    let back = d.to_bytes().unwrap();
    assert_eq!(words(&back), words(&before));
    // The same objects, byte for byte. Only the file identifier differs between saves.
    let all = |b: &[u8]| load(b).objects.into_iter().filter(|(_, o)| !o.as_stream().is_ok_and(|s| s.dict.has_type(b"XRef"))).collect::<Vec<_>>();
    assert!(all(&back) == all(&before), "saving after undo is as if nothing had happened");
    d.redo().unwrap();
    gone(&before, &d.to_bytes().unwrap(), SECRET);
    // Later edits, other saves and copies do not bring it back.
    d.add_annot(0, &NewAnnot::Note { x: 20., y: 20., text: "note".into(), color: [255, 200, 0] }).unwrap();
    d.insert_blank(1).unwrap();
    gone(&before, &d.to_bytes().unwrap(), SECRET);
    gone(&before, &d.extract(&[0]).unwrap(), SECRET);
    let mut other = eng().blank(100., 100.).unwrap();
    other.insert_doc(&d, 1).unwrap();
    gone(&before, &other.to_bytes().unwrap(), SECRET);
    // Undone in part, the page is still redacted.
    d.undo().unwrap();
    d.undo().unwrap();
    gone(&before, &d.to_bytes().unwrap(), SECRET);
}

#[test]
fn content_in_several_streams_and_shared_pages() {
    let mut m = Mk::new();
    let parts: Vec<Object> = ["BT /F1 12 Tf 72 700 Td (Paid to ) Tj", "(Zebulon) Tj", "( on Monday) Tj ET"].iter().map(|c| m.stream(dictionary! {}, c.as_bytes()).into()).collect();
    m.page("", helv(), dictionary! { "Contents" => parts.clone() });
    m.page("", helv(), dictionary! { "Contents" => parts });
    let b = m.done();
    let out = redact(&b, 0, &[at(&b, 0, SECRET)]);
    // The other page shows the same content, and was not redacted.
    assert_eq!(words(&out).iter().filter(|w| w.1 == SECRET).map(|w| w.0).collect::<Vec<_>>(), [1]);
    let mut d = open(&out);
    d.redact(1, &[at(&b, 1, SECRET)]).unwrap();
    let out = d.to_bytes().unwrap();
    gone(&b, &out, SECRET);
    rest_stays(&b, &out, &[SECRET]);
}

#[test]
fn real_files() {
    // The Bengali line uses Type 3 fonts. It has to survive, and it can be redacted itself.
    let b = std::fs::read(root().join("tests-pdf/report.pdf")).unwrap();
    let bn = |b: &[u8]| poppler_text(b).chars().filter(|c| ('\u{980}'..='\u{9ff}').contains(c)).count();
    let a = at(&b, 0, "important");
    let out = redact(&b, 0, &[a]);
    gone(&b, &out, "important");
    rest_stays(&b, &out, &["important"]);
    assert_eq!(bn(&out), bn(&b));
    let (p, q) = (poppler(&b, 0), poppler(&out, 0));
    let bad = (0..p.h).flat_map(|y| (0..p.w).map(move |x| (x as f32, y as f32))).filter(|&(x, y)| !(x > a.x - 3. && y > a.y - 3. && x < a.x + a.w + 3. && y < a.y + a.h + 3.) && !like(p.at(x, y), q.at(x, y))).count();
    assert_eq!(bad, 0, "points changed outside the area");
    let line = words(&b).into_iter().filter(|w| w.1.chars().any(|c| ('\u{980}'..='\u{9ff}').contains(&c))).map(|w| r(w.2[0], w.2[1], w.2[2] - w.2[0], w.2[3] - w.2[1])).reduce(Rect::union).unwrap();
    let out = redact(&b, 0, &[line]);
    assert_eq!(bn(&out), 0);
    assert!(poppler_text(&out).contains("important"));

    // A filled in form.
    let mut d = sample("form.pdf");
    d.set_field(0, 0, SECRET).unwrap();
    let f = d.fields(0).unwrap()[0].rect;
    let b = d.to_bytes().unwrap();
    d.redact(0, &[f]).unwrap();
    let out = d.to_bytes().unwrap();
    gone(&b, &out, SECRET);
    assert!(d.fields(0).unwrap().len() == 22 && poppler_text(&out).contains("Social security number"));
}

/// An area over the ends of some lines and the starts of others, with several fonts in a line.
#[test]
fn text_beside_a_large_area_stays() {
    let b = std::fs::read(root().join("tests-pdf/form.pdf")).unwrap();
    let area = r(61.2, 95., 140.8, 71.3);
    let out = redact(&b, 2, &[area]);
    let hit = |a: &[f32; 4]| a[0] < area.x + area.w + 1. && a[2] > area.x - 1. && a[1] < area.y + area.h && a[3] > area.y;
    let new = words(&out);
    let mut n = 0;
    for (p, w, a) in words(&b).iter().filter(|(p, _, a)| *p == 2 && !hit(a)) {
        assert!(new.iter().any(|(q, v, c)| q == p && v == w && (0..4).all(|i| (a[i] - c[i]).abs() < 0.3)), "{w} moved");
        n += 1;
    }
    assert!(n > 500 && !new.iter().any(|(p, w, _)| *p == 2 && w == "Exemption"));
}

#[test]
fn a_whole_page_goes_with_what_is_cropped_away() {
    for turn in [0, 90] {
        let content = text_at(150, 400, "Visible") + &text_at(20, 20, SECRET);
        let b = one(&content, dictionary! { "CropBox" => ints(&[100, 100, 500, 700]), "Rotate" => turn });
        let mut d = open(&b);
        let (w, h) = d.info().pages[0];
        let all = r(0., 0., w, h);
        d.redact(0, &[all]).unwrap();
        let out = d.to_bytes().unwrap();
        for w in ["Visible", SECRET] {
            assert_eq!(leaks(&out, w), Vec::<String>::new());
        }
        assert!(!poppler_text(&out).contains("ible"));
        let pic = poppler(&out, 0);
        assert_eq!(pic.at(5., 5.), [0; 3]);
    }
}

#[test]
fn odd_requests() {
    let b = one(&line("Paid to Zebulon"), dictionary! {});
    let mut d = open(&b);
    assert!(d.redact(0, &[]).is_err() && d.redact(5, &[r(0., 0., 9., 9.)]).is_err());
    assert!(!d.dirty());
    // An empty spot, several areas at once, and everything.
    d.redact(0, &[r(300., 300., 50., 20.), r(400., 500., 20., 20.)]).unwrap();
    let out = d.to_bytes().unwrap();
    rest_stays(&b, &out, &[]);
    black(&out, 0, r(300., 300., 50., 20.));
    black(&out, 0, r(400., 500., 20., 20.));
    let out = redact(&b, 0, &[r(-50., -50., 900., 900.)]);
    gone(&b, &out, SECRET);
    assert!(words(&out).is_empty());
    // A state that the page leaves behind must not move or colour the black area.
    let out = redact(&one(&format!("{} q 2 0 0 2 9 9 cm 1 0 0 rg 0 0 5 5 re W n", line("x")), dictionary! {}), 0, &[r(300., 300., 50., 20.)]);
    black(&out, 0, r(300., 300., 50., 20.));
}

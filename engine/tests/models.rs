//! 3D models: what is read from them, their views, and that damaged ones do no harm.
mod kit;
use kit::*;
use serde_json::Value;

fn file(name: &str) -> Vec<u8> {
    std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../tests-pdf/3d/").to_string() + name).unwrap()
}
/// A page with a model on it. `more` goes to its place, `own` to the model.
fn page_with(data: &[u8], own: Dictionary, more: Dictionary) -> Vec<u8> {
    let mut m = Mk::new();
    let p = m.page("", dictionary! {}, dictionary! {});
    let mut d = dictionary! { "Type" => "3D", "Subtype" => "U3D" };
    own.iter().for_each(|(k, v)| d.set(k.clone(), v.clone()));
    let s = m.stream(d, data);
    let mut a = dictionary! { "Type" => "Annot", "Subtype" => "3D", "Rect" => ints(&[100, 500, 300, 650]), "Contents" => Object::string_literal("A box"), "3DD" => s };
    more.iter().for_each(|(k, v)| a.set(k.clone(), v.clone()));
    let a = m.d.add_object(a);
    m.d.get_dictionary_mut(p).unwrap().set("Annots", vec![a.into()]);
    m.done()
}
/// What the window gets, taken apart.
struct Got {
    head: Value,
    pos: Vec<[f32; 3]>,
    color: Vec<[u8; 4]>,
    index: Vec<u32>,
}
fn taken(b: &[u8]) -> Got {
    let n = u32::from_le_bytes(b[..4].try_into().unwrap()) as usize;
    let head: Value = serde_json::from_slice(&b[4..4 + n]).unwrap();
    let (corners, indexes) = (head["corners"].as_u64().unwrap() as usize, head["indexes"].as_u64().unwrap() as usize);
    let word = |at: usize| <[u8; 4]>::try_from(&b[at..at + 4]).unwrap();
    let start = (4 + n).next_multiple_of(4);
    let (colors, end) = (start + corners * 16, start + corners * 20 + if head["on"] == true { corners * 8 } else { 0 });
    let index: Vec<u32> = (0..indexes).map(|i| u32::from_le_bytes(word(end + i * 4))).collect();
    let pictures: usize = head["pictures"].as_array().unwrap().iter().map(|p| p[1].as_u64().unwrap() as usize).sum();
    assert_eq!(b.len(), end + indexes * 4 + pictures);
    assert!(index.iter().all(|&i| (i as usize) < corners));
    for s in head["shapes"].as_array().unwrap() {
        assert!(s[1].as_u64().unwrap() + s[2].as_u64().unwrap() <= indexes as u64);
    }
    Got { pos: (0..corners).map(|i| [0, 1, 2].map(|k| f32::from_le_bytes(word(start + i * 12 + k * 4)))).collect(), color: (0..corners).map(|i| word(colors + i * 4)).collect(), index, head }
}
fn shown(pdf: &[u8]) -> anyhow::Result<Got> {
    open(pdf).model(0, 0).map(|b| taken(&b))
}
/// The rows of a list in the text of a scene.
fn rows(text: &str, list: &str) -> Vec<Vec<f32>> {
    let from = &text[text.find(&format!("{list} {{")).unwrap()..];
    from[..from.find('}').unwrap()].lines().skip(1).map(|l| l.split_whitespace().map(|v| v.parse().unwrap()).collect::<Vec<_>>()).filter(|l| !l.is_empty()).collect()
}
fn real(v: &[f32]) -> Object {
    v.iter().map(|&x| Object::Real(x.into())).collect::<Vec<_>>().into()
}

#[test]
fn a_scene_is_read_as_its_text_says() {
    for (name, list, n) in [("box", "MESH_FACE_POSITION_LIST", 3), ("box_vertex_color", "MESH_FACE_POSITION_LIST", 3), ("lineset", "LINE_POSITION_LIST", 2), ("pointset", "POINT_POSITION_LIST", 1)] {
        let text = String::from_utf8(file(&format!("{name}.idtf"))).unwrap().replace('\r', "");
        let places = rows(&text, "MODEL_POSITION_LIST");
        // The same shapes, whichever corner is named first and in which order they come.
        let tidy = |mut all: Vec<Vec<[i64; 3]>>| {
            all.iter_mut().for_each(|t| (0..t.len()).min_by_key(|&i| t[i]).into_iter().for_each(|i| if n == 3 { t.rotate_left(i) } else { t.sort() }));
            all.sort();
            all
        };
        let near = |v: [f32; 3]| v.map(|x| (x * 50.).round() as i64);
        let want = tidy(rows(&text, list).iter().map(|f| f.iter().map(|&i| near(places[i as usize][..].try_into().unwrap())).collect()).collect());
        let got = shown(&page_with(&file(&format!("{name}.u3d")), dictionary! {}, dictionary! {})).unwrap();
        assert_eq!(tidy(got.index.chunks(n).map(|t| t.iter().map(|&i| near(got.pos[i as usize])).collect()).collect()), want, "{name}");
        assert_eq!(got.head["missing"], serde_json::json!([]), "{name}");
        let p = &got.head["places"][0][2];
        assert!((p[12].as_f64().unwrap() + 3.336568).abs() < 1e-4 && (p[13].as_f64().unwrap() + 63.002571).abs() < 1e-4, "{name}: {p}");
    }
}
#[test]
fn colours_of_the_corners_count_where_there_are_any() {
    let got = shown(&page_with(&file("box_vertex_color.u3d"), dictionary! {}, dictionary! {})).unwrap();
    assert_eq!(got.head["looks"][0]["own"], true);
    let text = String::from_utf8(file("box_vertex_color.idtf")).unwrap();
    let (colors, faces) = (rows(&text, "MODEL_DIFFUSE_COLOR_LIST"), rows(&text, "MESH_FACE_DIFFUSE_COLOR_LIST"));
    // The converter that made the file has put red and blue the other way round than its text. The standard says red,
    // green, blue, and that is how files of other makers look like the still pictures that come with them.
    let mut want: Vec<_> = faces.iter().flatten().map(|&i| [2, 1, 0].map(|k| (colors[i as usize][k] * 255.).round() as u8)).collect();
    let mut have: Vec<_> = got.index.iter().map(|&i| [0, 1, 2].map(|k| got.color[i as usize][k])).collect();
    (want.sort(), have.sort());
    assert_eq!(have, want);
    // Here only the surface has a colour.
    let got = shown(&page_with(&file("box.u3d"), dictionary! {}, dictionary! {})).unwrap();
    assert_eq!(got.head["looks"][0]["own"], false);
    assert!((got.head["looks"][0]["color"][0].as_f64().unwrap() - 0.878431).abs() < 1e-3);
}
#[test]
fn a_bigger_mesh_is_whole() {
    let got = shown(&page_with(&file("VertexColor.u3d"), dictionary! {}, dictionary! {})).unwrap();
    // Its text names 2158 faces, of which 32 have no area at all.
    let area = |t: &[u32]| {
        let [a, b, c] = [0, 1, 2].map(|k| got.pos[t[k] as usize]);
        let (u, v) = ([0, 1, 2].map(|k| b[k] - a[k]), [0, 1, 2].map(|k| c[k] - a[k]));
        (u[1] * v[2] - u[2] * v[1]).hypot(u[2] * v[0] - u[0] * v[2]).hypot(u[0] * v[1] - u[1] * v[0])
    };
    assert_eq!(got.index.chunks(3).filter(|t| area(t) > 0.).count(), 2126);
}
#[test]
fn places_of_all_kinds_are_found() {
    let data = file("box.u3d");
    let mut m = Mk::new();
    let p = m.page("", dictionary! {}, dictionary! {});
    m.page("", dictionary! {}, dictionary! {});
    let s = m.stream(dictionary! { "Subtype" => "U3D" }, &data);
    let shared = m.d.add_object(dictionary! { "Type" => "3DRef", "3DD" => s });
    let prc = m.stream(dictionary! { "Subtype" => "PRC" }, b"PRC");
    let e = m.stream(dictionary! {}, &data);
    let rect = || ints(&[10, 20, 110, 220]);
    let rich = |spec: Dictionary| dictionary! { "Subtype" => "RichMedia", "Rect" => ints(&[10, 20, 110, 220]), "RichMediaContent" => dictionary! { "Assets" => dictionary! { "Names" => vec![Object::string_literal("a"), spec.into()] } } };
    let named = |n: &str| dictionary! { "Type" => "Filespec", "F" => Object::string_literal(n) };
    let with = |n: &str| { let mut s = named(n); s.set("EF", dictionary! { "F" => e }); s };
    let all: Vec<Object> = [
        dictionary! { "Subtype" => "Square", "Rect" => rect() },
        dictionary! { "Subtype" => "3D", "Rect" => rect(), "3DD" => s },
        dictionary! { "Subtype" => "3D", "Rect" => rect(), "3DD" => shared },
        rich(with("box.U3D")),
        dictionary! { "Subtype" => "3D", "Rect" => rect(), "3DD" => s, "F" => 2 },
        dictionary! { "Subtype" => "3D", "Rect" => rect(), "3DD" => prc },
        rich(named("far.u3d")),
        rich(with("film.mp4")),
    ].into_iter().map(|d| d.into()).collect();
    m.d.get_dictionary_mut(p).unwrap().set("Annots", all);
    let mut d = open(&m.done());
    let found = d.models(0).unwrap();
    assert_eq!(found.iter().map(|m| (m.id, m.closed.is_some())).collect::<Vec<_>>(), [(1, false), (2, false), (3, false), (5, true), (6, true)]);
    assert!(close(found[0].rect, r(10., 572., 100., 200.), 0.01));
    assert_eq!(found[3].closed, Some(PRC_MODEL));
    assert!(d.models(1).unwrap().is_empty());
    for id in [1, 2, 3] {
        assert_eq!(taken(&d.model(0, id).unwrap()).index.len(), 36);
    }
    for id in [0, 5, 6, 7, 99] {
        assert!(d.model(0, id).is_err(), "{id}");
    }
    assert_eq!(d.model(0, 5).unwrap_err().to_string(), PRC_MODEL);
}
#[test]
fn views_keep_their_names_places_and_wishes() {
    let c2w = [1., 0., 0., 0., 0., 1., 0., 1., 0., 5., -210., 7.];
    let side = |x: f32| real(&[0., -1., 0., 0., 0., 1., 1., 0., 0., x, 0., 0.]);
    let views: Vec<Object> = vec![
        dictionary! { "XN" => Object::string_literal("Front"), "IN" => Object::string_literal("a"), "MS" => "M", "C2W" => real(&c2w), "CO" => 210, "P" => dictionary! { "Subtype" => "P", "FOV" => 30, "PS" => "Min" }, "BG" => dictionary! { "C" => real(&[1., 0.5, 0.]) } }.into(),
        dictionary! { "XN" => Object::string_literal("Side"), "IN" => Object::string_literal("b"), "MS" => "M", "C2W" => side(-9.), "P" => dictionary! { "Subtype" => "O", "OS" => Object::Real(0.1), "OB" => "Max" }, "RM" => dictionary! { "Subtype" => "SolidWireframe" }, "NA" => vec![dictionary! { "N" => Object::string_literal("Box01"), "V" => false }.into()] }.into(),
        dictionary! { "IN" => Object::string_literal("c"), "MS" => "M", "C2W" => side(-8.), "RM" => dictionary! { "Subtype" => "Wireframe" }, "SA" => vec![dictionary! {}.into()], "NA" => vec![dictionary! { "N" => Object::string_literal("Box01"), "O" => Object::Real(0.5) }.into()] }.into(),
    ];
    let seen = |more: Dictionary, own: Dictionary| {
        let mut all = dictionary! { "VA" => views.clone() };
        own.iter().for_each(|(k, v)| all.set(k.clone(), v.clone()));
        shown(&page_with(&file("box.u3d"), all, more)).unwrap().head
    };
    let h = seen(dictionary! {}, dictionary! {});
    let v = &h["views"];
    assert_eq!((v[0]["name"].as_str(), v[1]["name"].as_str(), v[2]["name"].as_str()), (Some("Front"), Some("Side"), Some("c")));
    assert_eq!(v[0]["from"], serde_json::json!([0., 0., 1., 0., 1., 0., 5., -210., 7.]));
    assert_eq!((&v[0]["angle"], &v[0]["fit"], &v[0]["orbit"], &v[0]["back"]), (&30.0.into(), &"min".into(), &210.0.into(), &serde_json::json!([1.0, 0.5, 0.0])));
    assert_eq!((&v[1]["span"], &v[1]["fit"], &v[1]["mode"], &v[1]["hidden"], &v[1]["angle"]), (&10.0.into(), &"max".into(), &"both".into(), &serde_json::json!([0]), &Value::Null));
    assert_eq!((&v[2]["mode"], &v[2]["faint"], &v[2]["less"]), (&"wire".into(), &serde_json::json!([[0, 0.5]]), &serde_json::json!(["the cut through the model"])));
    assert_eq!(h["first"], 0);
    // The one to begin with: by number, by name, the last one, or written out.
    assert_eq!(seen(dictionary! { "3DV" => 1 }, dictionary! {})["first"], 1);
    assert_eq!(seen(dictionary! { "3DV" => Object::string_literal("c") }, dictionary! {})["first"], 2);
    assert_eq!(seen(dictionary! {}, dictionary! { "DV" => "L" })["first"], 2);
    assert_eq!(seen(dictionary! { "3DV" => 77 }, dictionary! {})["first"], 0);
    let same = seen(dictionary! { "3DV" => dictionary! { "XN" => Object::string_literal("Unnamed"), "MS" => "M", "C2W" => real(&c2w) } }, dictionary! {});
    assert_eq!((same["first"].as_u64(), same["views"].as_array().unwrap().len()), (Some(0), 3));
    let own = seen(dictionary! { "3DV" => dictionary! { "XN" => Object::string_literal("Mine"), "MS" => "M", "C2W" => side(-7.) } }, dictionary! {});
    assert_eq!((own["first"].as_u64(), own["views"].as_array().unwrap().len(), &own["views"][0]["name"]), (Some(0), 4, &"Mine".into()));
}
#[test]
fn a_model_without_views_uses_its_own_eyes() {
    let h = shown(&page_with(&file("views.u3d"), dictionary! {}, dictionary! {})).unwrap().head;
    let v = h["views"].as_array().unwrap();
    assert!(v.len() >= 4, "{v:?}");
    assert_eq!(v[0]["name"], "DefaultView");
    // It stands at (0, -241, 65), looks at the middle, and has its head up.
    let want = [0., 0.258819, 0.965926, 0., 0.965926, -0.258819, 0., -241.481461, 64.704765];
    v[0]["from"].as_array().unwrap().iter().zip(want).for_each(|(a, b)| assert!((a.as_f64().unwrap() - b).abs() < 1e-3, "{}", v[0]["from"]));
    assert!((v[0]["angle"].as_f64().unwrap() - 34.515877).abs() < 1e-3);
}
#[test]
fn damaged_models_end_with_an_answer() {
    let mut seed = 7u64;
    let mut next = move |n: usize| { seed ^= seed << 13; seed ^= seed >> 7; seed ^= seed << 17; (seed % n.max(1) as u64) as usize };
    let mut ends = [0; 2];
    for name in ["box.u3d", "box_vertex_color.u3d", "lineset.u3d", "pointset.u3d", "views.u3d", "VertexColor.u3d"] {
        let good = file(name);
        for round in 0..150 {
            let mut b = good.clone();
            match round % 4 {
                0 => b.truncate(next(b.len())),
                1 => (0..1 + next(8)).for_each(|_| { let i = next(b.len()); b[i] = next(256) as u8 }),
                // A number that is far too large.
                2 => { let i = next(b.len() / 4) * 4; b[i..i + 4].copy_from_slice(&[0xffffffffu32, 0x7fffffff, 0x00ffffff][next(3)].to_le_bytes()) }
                _ => { let (i, n) = (next(b.len()), next(64)); b.splice(i..(i + n).min(good.len()), vec![next(256) as u8; next(64)]); }
            }
            let start = std::time::Instant::now();
            ends[shown(&page_with(&b, dictionary! {}, dictionary! {})).is_ok() as usize] += 1;
            assert!(start.elapsed().as_secs() < 20, "{name} {round}");
        }
    }
    assert!(ends[0] > 0 && ends[1] > 0, "{ends:?}");
}
#[test]
fn a_model_that_grows_without_end_is_refused() {
    let mut e = flate2::write::ZlibEncoder::new(vec![], flate2::Compression::fast());
    let block = vec![0; 1 << 20];
    std::io::Write::write_all(&mut e, &file("box.u3d")).unwrap();
    (0..(LARGEST_MODEL >> 20) + 1).for_each(|_| std::io::Write::write_all(&mut e, &block).unwrap());
    let small = e.finish().unwrap();
    assert!(small.len() < 4 << 20);
    let said = shown(&page_with(&small, dictionary! { "Filter" => "FlateDecode" }, dictionary! {})).err().unwrap().to_string();
    assert_eq!(said, "This 3D model is too large to be shown.");
    assert!(shown(&page_with(b"nothing of the kind", dictionary! {}, dictionary! {})).is_err());
    assert!(shown(&page_with(b"", dictionary! {}, dictionary! {})).is_err());
}

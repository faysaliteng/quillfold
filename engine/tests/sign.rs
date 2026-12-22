//! Signing and checking, with keys made here. OpenSSL and poppler look at the results as well.
mod kit;
use kit::*;
use std::io::{Read, Write};
use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

fn new_id(name: &str, curve: bool) -> DigitalId {
    DigitalId::create(&NewId { name: name.into(), organisation: "Test Office".into(), email: "test@example.org".into(), years: 2, curve }).unwrap()
}
/// RSA keys take long to make.
fn rsa() -> DigitalId {
    static P12: OnceLock<Vec<u8>> = OnceLock::new();
    let p = P12.get_or_init(|| new_id("Rita Sample", false).to_p12("secret1").unwrap());
    DigitalId::open(p, "secret1").unwrap()
}
fn dir() -> PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static N: AtomicUsize = AtomicUsize::new(0);
    let d = root().join("tmp/t").join(format!("s{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    d
}
fn run(cmd: &str, args: &[&str], at: &std::path::Path) -> (bool, String) {
    let o = Command::new(cmd).args(args).current_dir(at).output().unwrap_or_else(|e| panic!("{cmd} is needed for the tests: {e}"));
    (o.status.success(), String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr))
}
fn sign(d: &mut Doc, id: &DigitalId, o: &Signing) -> Vec<u8> {
    let f = dir().join("signed.pdf");
    d.sign(id, o, &f).unwrap();
    let b = std::fs::read(&f).unwrap();
    std::fs::remove_dir_all(f.parent().unwrap()).unwrap();
    b
}
fn plain() -> Vec<u8> {
    let mut m = Mk::new();
    m.page(&text_at(72, 700, "The price is 100 euros."), helv(), dictionary! {});
    m.page(&text_at(72, 700, "Second page."), helv(), dictionary! {});
    m.done()
}
fn views(b: &[u8]) -> Vec<SignatureView> {
    open(b).check_signatures(&[]).unwrap()
}
fn states(b: &[u8]) -> Vec<State> {
    views(b).iter().map(|v| v.state).collect()
}
/// Has OpenSSL check each signature over the bytes that it covers.
fn openssl(b: &[u8]) -> usize {
    openssl_with(b, b"")
}
/// The same for time stamps too, given the certificate of their server.
fn openssl_with(b: &[u8], clock: &[u8]) -> usize {
    let d = Document::load_mem(b).unwrap();
    let mut n = 0;
    for o in d.objects.values() {
        let Ok(s) = o.as_dict() else { continue };
        let Ok(r) = s.get(b"ByteRange").and_then(|r| r.as_array()) else { continue };
        let r: Vec<usize> = r.iter().map(|v| v.as_i64().unwrap() as usize).collect();
        let t = dir();
        std::fs::write(t.join("data"), [&b[..r[1]], &b[r[2]..r[2] + r[3]]].concat()).unwrap();
        let hex = &b[r[1] + 1..r[2] - 1];
        let cms: Vec<u8> = hex.chunks(2).map(|c| u8::from_str_radix(std::str::from_utf8(c).unwrap(), 16).unwrap()).collect();
        std::fs::write(t.join("sig"), cms).unwrap();
        if s.has_type(b"DocTimeStamp") {
            std::fs::write(t.join("tsa.crt"), clock).unwrap();
            let (ok, out) = run("openssl", &["ts", "-verify", "-data", "data", "-in", "sig", "-token_in", "-CAfile", "tsa.crt"], &t);
            assert!(ok && out.contains("Verification: OK"), "{out}");
            std::fs::remove_dir_all(t).unwrap();
            n += 1;
            continue;
        }
        let (ok, out) = run("openssl", &["cms", "-verify", "-inform", "DER", "-in", "sig", "-content", "data", "-binary", "-noverify", "-out", if cfg!(windows) { "NUL" } else { "/dev/null" }], &t);
        assert!(ok, "{out}");
        std::fs::remove_dir_all(t).unwrap();
        n += 1;
    }
    n
}
/// Whether poppler finds this many valid signatures, and says all of this about them.
fn pdfsig(b: &[u8], valid: usize, says: &[&str]) {
    pdfsig_with(&["-nocert"], b, valid, says)
}
fn pdfsig_with(args: &[&str], b: &[u8], valid: usize, says: &[&str]) {
    // Poppler for Windows comes without this program. There, openssl alone checks the signatures.
    if cfg!(windows) {
        return;
    }
    // Several at once disturb each other's list of certificates.
    static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    let p: String = String::from_utf8_lossy(&tool("pdfsig", args, b, &[])).into();
    assert!(p.matches("Signature is Valid").count() == valid && says.iter().all(|w| p.contains(w)), "{p}");
}
const BOX: Rect = Rect { x: 60.0, y: 400.0, w: 200.0, h: 60.0 };

#[test]
fn a_digital_id_is_a_file_that_openssl_reads() {
    for id in [rsa(), new_id("পরীক্ষা Śample", true)] {
        let p12 = id.to_p12("secret1").unwrap();
        let t = dir();
        std::fs::write(t.join("id.p12"), &p12).unwrap();
        let (ok, out) = run("openssl", &["pkcs12", "-in", "id.p12", "-passin", "pass:secret1", "-nodes"], &t);
        assert!(ok && out.contains("BEGIN CERTIFICATE") && out.contains("PRIVATE KEY"), "{out}");
        assert!(!run("openssl", &["pkcs12", "-in", "id.p12", "-passin", "pass:other", "-nodes"], &t).0);
        let again = DigitalId::open(&p12, "secret1").unwrap();
        assert_eq!(again.person(), id.person());
        assert!(again.person().self_signed && again.person().email == "test@example.org");
        let e = DigitalId::open(&p12, "other").err().unwrap().to_string();
        assert!(e.contains("password"), "{e}");
        assert!(id.to_p12("short").is_err());
        std::fs::remove_dir_all(t).unwrap();
    }
    assert!(DigitalId::open(b"%PDF-1.7 nonsense", "x").is_err());
}

#[test]
fn a_certificate_is_read_from_both_kinds_of_file() {
    let t = dir();
    std::fs::write(t.join("id.p12"), rsa().to_p12("secret1").unwrap()).unwrap();
    let make = |args: &str| { let (ok, out) = run("openssl", &args.split(' ').collect::<Vec<_>>(), &t); assert!(ok, "{out}") };
    make("pkcs12 -in id.p12 -passin pass:secret1 -nodes -out all.pem");
    make("x509 -in all.pem -out c.pem");
    make("x509 -in all.pem -outform DER -out c.cer");
    let file = |n: &str| std::fs::read(t.join(n)).unwrap();
    let (a, b) = (read_certificate(&file("c.pem")).unwrap(), read_certificate(&file("c.cer")).unwrap());
    assert!(a.0 == b.0 && a.0 == file("c.cer") && a.1 == rsa().person());
    let print = run("openssl", &["x509", "-in", "c.pem", "-noout", "-fingerprint", "-sha256"], &t).1;
    assert!(print.replace(':', " ").contains(&fingerprint(&a.0)), "{print}");
    // A file with the key in it does not belong on a list of certificates.
    assert!(read_certificate(&file("all.pem")).unwrap_err().to_string().contains("private key"));
    assert!(read_certificate(b"-----BEGIN CERTIFICATE-----\nAAAA").is_err() && read_certificate(b"").is_err());
    std::fs::remove_dir_all(t).unwrap();
}

#[test]
fn ids_made_by_openssl_sign_and_their_chain_goes_along() {
    let t = dir();
    for (alg, n) in [("rsa:2048", "r"), ("ec", "p")] {
        let curve = if n == "p" { vec!["-pkeyopt", "ec_paramgen_curve:P-384", "-pkeyopt", "ec_param_enc:named_curve"] } else { vec![] };
        let steps: Vec<Vec<&str>> = vec![
            [vec!["req", "-x509", "-newkey", alg], curve.clone(), vec!["-nodes", "-keyout", "ca.key", "-out", "ca.crt", "-subj", "/CN=Test Root", "-days", "30"]].concat(),
            [vec!["req", "-newkey", alg], curve, vec!["-nodes", "-keyout", "u.key", "-out", "u.csr", "-subj", "/CN=Ursula Sample"]].concat(),
            vec!["x509", "-req", "-in", "u.csr", "-CA", "ca.crt", "-CAkey", "ca.key", "-set_serial", "77", "-out", "u.crt", "-days", "20"],
            vec!["pkcs12", "-export", "-inkey", "u.key", "-in", "u.crt", "-certfile", "ca.crt", "-out", "u.p12", "-passout", "pass:abc"],
        ];
        for s in steps {
            let (ok, out) = run("openssl", &s, &t);
            assert!(ok, "{out}");
        }
        let id = DigitalId::open(&std::fs::read(t.join("u.p12")).unwrap(), "abc").unwrap();
        let p = id.person();
        assert_eq!((&p.name[..], &p.issuer[..], p.self_signed), ("Ursula Sample", "Test Root", false));
        let b = sign(&mut open(&plain()), &id, &Signing::default());
        assert_eq!(openssl(&b), 1);
        let v = &views(&b)[0];
        assert_eq!(v.state, State::Whole);
        assert_ne!(v.trust, Trust::System);
        assert_eq!(v.trust, if cfg!(any(target_os = "macos", windows)) { Trust::No } else { Trust::Unknown });
        assert!(v.facts.iter().any(|f| f.contains("Test Root")), "{:?}", v.facts);
    }
    std::fs::remove_dir_all(t).unwrap();
}

#[test]
fn a_signature_shows_and_other_programs_accept_it() {
    let before = plain();
    let look = poppler(&before, 0);
    for (id, older) in [(rsa(), false), (rsa(), true), (new_id("Rita Sample", true), false)] {
        let mut d = open(&before);
        let o = Signing { reason: "Approved".into(), place: "Test Town".into(), at: Some((0, BOX)), older, ..Default::default() };
        let b = sign(&mut d, &id, &o);
        assert_eq!(openssl(&b), 1);
        pdfsig(&b, 1, &["Total document signed", "Rita Sample", if older { "adbe.pkcs7.detached" } else { "ETSI.CAdES.detached" }]);
        let text = poppler_text(&b);
        for w in ["Rita Sample", "Approved", "Test Town", "The price is 100"] {
            assert!(text.contains(w), "{w}: {text}");
        }
        // The rest of the page is as before.
        let after = poppler(&b, 0);
        assert!(after.count(BOX, [25, 35, 60]) > 60);
        for y in 0..792 {
            for x in 0..612 {
                let (px, py) = (x as f32, y as f32);
                if !(px >= BOX.x - 1.0 && px <= BOX.x + BOX.w + 1.0 && py >= BOX.y - 1.0 && py <= BOX.y + BOX.h + 1.0) {
                    assert_eq!(look.at(px, py), after.at(px, py), "{x} {y}");
                }
            }
        }
        // The document that was signed is the file now.
        assert!(!d.dirty() && d.undo().is_ok_and(|u| !u));
        let v = &d.check_signatures(&[]).unwrap()[0];
        assert_eq!((v.state, v.trust), (State::Whole, Trust::No));
        assert!(close(v.at.unwrap().1, BOX, 0.5) && v.person.as_ref().unwrap().name == "Rita Sample");
        assert!(v.facts.iter().any(|f| f.contains("self-signed")));
        // The person can decide to trust it.
        let own = v.certificate.clone().unwrap();
        assert_eq!(d.check_signatures(&[Own { cert: own, issues: false }]).unwrap()[0].trust, Trust::Own);
    }
}

#[test]
fn a_signature_stands_upright_on_turned_and_cropped_pages() {
    for turn in [0, 90, 180, 270] {
        let b = one(&text_at(172, 500, "Turned."), dictionary! { "Rotate" => turn, "MediaBox" => ints(&[-50, 20, 562, 812]), "CropBox" => ints(&[0, 100, 500, 700]) });
        let s = sign(&mut open(&b), &rsa(), &Signing { at: Some((0, r(40.0, 60.0, 180.0, 50.0))), ..Default::default() });
        let v = &views(&s)[0];
        assert!(close(v.at.unwrap().1, r(40.0, 60.0, 180.0, 50.0), 0.5), "{turn}: {:?}", v.at);
        // Poppler reads the words from left to right where they were put.
        let words = String::from_utf8_lossy(&tool("pdftotext", &["-bbox", "-cropbox"], &s, &["-"])).into_owned();
        let line = words.lines().find(|l| l.contains(">Rita<")).unwrap_or_else(|| panic!("{turn}: {words}")).to_owned();
        let num = |k: &str| line.split(&format!("{k}=\"")).nth(1).unwrap().split('"').next().unwrap().parse::<f32>().unwrap();
        assert!(num("xMin") >= 39.0 && num("xMax") < 221.0 && num("yMin") >= 55.0 && num("yMax") < 111.0 && num("xMax") - num("xMin") > num("yMax") - num("yMin"), "{turn}: {line}");
        assert!(poppler(&s, 0).count(r(40.0, 60.0, 180.0, 50.0), [25, 35, 60]) > 60, "{turn}");
    }
}

#[test]
fn a_picture_can_stand_beside_the_name_or_alone() {
    let mut png = std::io::Cursor::new(vec![]);
    image::RgbImage::from_pixel(40, 40, image::Rgb([220, 20, 20])).write_to(&mut png, image::ImageFormat::Png).unwrap();
    for only_picture in [false, true] {
        let o = Signing { at: Some((0, BOX)), picture: Some(png.get_ref().clone()), show: if only_picture { Caption { name: false, date: false, reason: false, place: false } } else { Caption::default() }, ..Default::default() };
        let s = sign(&mut open(&plain()), &rsa(), &o);
        let p = poppler(&s, 0);
        assert!(p.count(BOX, [220, 20, 20]) > 1500);
        assert_eq!(poppler_text(&s).contains("Rita"), !only_picture);
        assert_eq!(states(&s), [State::Whole]);
    }
}

#[test]
fn several_people_sign_and_every_signature_stays_valid() {
    let (anna, ben) = (rsa(), new_id("Ben Sample", true));
    let mut d = open(&plain());
    let first = sign(&mut d, &anna, &Signing { at: Some((0, BOX)), ..Default::default() });
    let second = sign(&mut d, &ben, &Signing::default());
    assert!(second.starts_with(&first));
    let third = sign(&mut open(&second), &anna, &Signing { at: Some((1, BOX)), ..Default::default() });
    assert!(third.starts_with(&second));
    assert_eq!(openssl(&third), 3);
    pdfsig(&third, 3, &[]);
    assert_eq!(states(&third), [State::Later, State::Later, State::Whole]);
    let v = views(&third);
    assert!(v[0].facts.iter().any(|f| f.contains("2 signatures")), "{:?}", v[0].facts);
    assert_eq!(open(&third).signed_version(&v[0].field).unwrap(), first);
    // The names of the fields differ.
    assert_eq!(v.iter().map(|v| &v.field).collect::<std::collections::HashSet<_>>().len(), 3);
}

#[test]
fn a_signed_file_stays_byte_for_byte_the_same() {
    let s = sign(&mut open(&plain()), &rsa(), &Signing { at: Some((0, BOX)), ..Default::default() });
    let mut d = open(&s);
    assert_eq!(d.to_bytes().unwrap(), s);
    // Looking at it changes nothing.
    d.render(0, 1.0, None).unwrap();
    d.blocks(0).unwrap();
    let f = dir().join("copy.pdf");
    d.save(&f).unwrap();
    assert_eq!(std::fs::read(&f).unwrap(), s);
    // A change that was undone is no change.
    d.rotate_pages(&[0], 1).unwrap();
    assert_ne!(d.to_bytes().unwrap(), s);
    d.undo().unwrap();
    assert_eq!(d.to_bytes().unwrap(), s);
    d.redo().unwrap();
    assert_ne!(states(&d.to_bytes().unwrap()), [State::Whole]);
    std::fs::remove_dir_all(f.parent().unwrap()).unwrap();
}

#[test]
fn comments_and_form_entries_go_behind_the_signature_and_other_changes_break_it() {
    let ink = NewAnnot::Ink { strokes: vec![vec![(50.0, 50.0), (90.0, 90.0)]], color: [0; 3], width: 1.0 };
    let s = sign(&mut open(&plain()), &rsa(), &Signing { at: Some((0, BOX)), ..Default::default() });
    let mut d = open(&s);
    d.add_annot(1, &ink).unwrap();
    let c = d.to_bytes().unwrap();
    assert!(c.starts_with(&s));
    let v = &views(&c)[0];
    assert_eq!(v.state, State::Later, "{:?}", v.facts);
    assert!(v.facts.iter().any(|f| f.contains("page 2")), "{:?}", v.facts);
    pdfsig(&c, 1, &[]);
    assert_eq!(open(&c).annots(1).unwrap().len(), 1);
    // Signing is possible after that, and the first signature stays good.
    let two = sign(&mut d, &new_id("Ben Sample", true), &Signing::default());
    assert_eq!(states(&two), [State::Later, State::Whole]);

    let mut d = open(&s);
    d.rotate_pages(&[1], 1).unwrap();
    let b = d.to_bytes().unwrap();
    assert!(!b.starts_with(&s));
    assert_eq!(states(&b), [State::Bad]);
    let e = d.sign(&rsa(), &Signing::default(), &dir().join("x.pdf")).unwrap_err().to_string();
    assert!(e.contains("signed before"), "{e}");
    d.undo().unwrap();
    assert_eq!(states(&d.to_bytes().unwrap()), [State::Whole]);
}

#[test]
fn a_filled_field_is_reported_and_the_form_still_works() {
    let form = std::fs::read(root().join("tests-pdf/form.pdf")).unwrap();
    let s = sign(&mut open(&form), &rsa(), &Signing { certify: Some(2), ..Default::default() });
    pdfsig(&s, 1, &[]);
    assert_eq!(states(&s), [State::Whole]);
    // Another program fills in a field behind the signature.
    let f = field_id(&s, |k| k == "Tx");
    let t = later(&s, |d| d.get_dictionary_mut(f).unwrap().set("V", Object::string_literal("Filled later")));
    let v = &views(&t)[0];
    assert_eq!(v.state, State::Later, "{:?}", v.facts);
    assert!(v.facts.iter().any(|f| f.contains("Form entries")));
    // So does the form tool here, and everything that was signed is still there.
    let mut d = open(&s);
    let at = d.fields(0).unwrap().into_iter().find(|f| f.kind == "text" && !f.readonly).unwrap().id;
    d.set_field(0, at, "Filled here").unwrap();
    let u = d.to_bytes().unwrap();
    assert!(u.starts_with(&s));
    let v = &views(&u)[0];
    assert_eq!(v.state, State::Later, "{:?}", v.facts);
    pdfsig(&u, 1, &[]);
    // A comment is more than this certification allows.
    let mut d = open(&s);
    d.add_annot(0, &NewAnnot::Note { x: 20.0, y: 20.0, text: "Hm".into(), color: [255, 200, 0] }).unwrap();
    let v = &views(&d.to_bytes().unwrap())[0];
    assert_eq!(v.state, State::Changed, "{:?}", v.facts);
}
fn field_id(b: &[u8], want: impl Fn(&str) -> bool) -> ObjectId {
    let d = Document::load_mem(b).unwrap();
    let id = d.objects.iter().find(|(_, o)| o.as_dict().is_ok_and(|x| x.get(b"FT").and_then(|f| f.as_name()).is_ok_and(|f| want(std::str::from_utf8(f).unwrap()))));
    *id.unwrap().0
}
/// Changes a file the way other programs do, by adding the changed objects at the end.
fn later(b: &[u8], f: impl FnOnce(&mut Document)) -> Vec<u8> {
    let old = Document::load_mem(b).unwrap();
    let mut new = old.clone();
    f(&mut new);
    let mut inc = lopdf::IncrementalDocument::create_from(b.to_vec(), old.clone());
    inc.new_document.objects = new.objects.into_iter().filter(|(id, o)| old.objects.get(id) != Some(o)).collect();
    inc.new_document.max_id = new.max_id;
    inc.new_document.trailer.set("Root", new.trailer.get(b"Root").unwrap().clone());
    let mut out = vec![];
    inc.save_to(&mut out).unwrap();
    out
}

#[test]
fn an_empty_field_is_used_and_its_neighbours_stay() {
    let mut m = Mk::new();
    let w = m.d.new_object_id();
    let p = m.page(&text_at(72, 700, "Contract"), helv(), dictionary! { "Annots" => vec![Object::from(w)] });
    m.d.objects.insert(w, dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Sig", "T" => Object::string_literal("Buyer"), "Rect" => ints(&[100, 300, 300, 360]), "P" => p, "F" => 4 }.into());
    let b = m.done_with(dictionary! { "AcroForm" => dictionary! { "Fields" => vec![Object::from(w)] } }, dictionary! {});
    let mut d = open(&b);
    let f = d.empty_fields().unwrap();
    assert_eq!(f.len(), 1);
    assert!(f[0].name == "Buyer" && close(f[0].at.unwrap().1, r(100.0, 432.0, 200.0, 60.0), 0.1));
    let s = sign(&mut d, &rsa(), &Signing { field: Some("Buyer".into()), ..Default::default() });
    assert!(d.empty_fields().unwrap().is_empty());
    assert_eq!(views(&s)[0].field, "Buyer");
    pdfsig(&s, 1, &["Buyer"]);
    assert!(poppler_text(&s).contains("Rita Sample"));
    let e = d.sign(&rsa(), &Signing { field: Some("Buyer".into()), ..Default::default() }, &dir().join("x.pdf"));
    assert!(e.is_err());
}

/// A form with two text fields in a group, one outside, and a field for a signature.
fn contract(lock: Option<Dictionary>) -> Vec<u8> {
    let mut m = Mk::new();
    let ids: Vec<ObjectId> = (0..5).map(|_| m.d.new_object_id()).collect();
    let on: Vec<Object> = [ids[1], ids[2], ids[3], ids[4]].into_iter().map(Object::from).collect();
    let p = m.page(&text_at(72, 700, "Contract"), helv(), dictionary! { "Annots" => on });
    let text = |y: i64, name: &str| dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Tx", "T" => Object::string_literal(name), "Rect" => ints(&[100, y, 300, y + 20]), "P" => p, "F" => 4, "DA" => Object::string_literal("/F1 12 Tf 0 g") };
    m.d.objects.insert(ids[0], dictionary! { "T" => Object::string_literal("deal"), "Kids" => vec![Object::from(ids[1]), ids[2].into()] }.into());
    for (i, name, y) in [(1, "price", 500), (2, "date", 460), (3, "note", 420)] {
        let mut t = text(y, name);
        if i < 3 { t.set("Parent", ids[0]) }
        // One that is required already keeps that.
        if i == 1 { t.set("Ff", 2) }
        m.d.objects.insert(ids[i], t.into());
    }
    let mut w = dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Sig", "T" => Object::string_literal("Buyer"), "Rect" => ints(&[100, 300, 300, 360]), "P" => p, "F" => 4 };
    if let Some(l) = lock { w.set("Lock", l) }
    m.d.objects.insert(ids[4], w.into());
    m.done_with(dictionary! { "AcroForm" => dictionary! { "Fields" => vec![Object::from(ids[0]), ids[3].into(), ids[4].into()], "DR" => helv(), "DA" => Object::string_literal("/F1 12 Tf 0 g") } }, dictionary! {})
}
#[test]
fn a_signature_can_lock_fields() {
    let locks = |s: &[u8]| -> Vec<String> { open(s).fields(0).unwrap().into_iter().filter(|f| f.readonly).map(|f| f.name).collect() };
    for (lock, want) in [(Locks::All, vec!["deal.price", "deal.date", "note"]), (Locks::Only(vec!["deal.price".into()]), vec!["deal.price"]), (Locks::Only(vec!["deal".into(), "note".into()]), vec!["deal.price", "deal.date", "note"])] {
        let mut d = open(&contract(None));
        assert!(!d.empty_fields().unwrap()[0].locks);
        let s = sign(&mut d, &rsa(), &Signing { field: Some("Buyer".into()), lock: Some(lock.clone()), ..Default::default() });
        pdfsig(&s, 1, &["Buyer"]);
        assert_eq!((states(&s), locks(&s)), (vec![State::Whole], want.iter().map(|w| w.to_string()).collect()), "{lock:?}");
        // Other programs see it too, and what the flags said before is kept.
        let x = Document::load_mem(&s).unwrap();
        let ff = |name: &str| x.objects.values().filter_map(|o| o.as_dict().ok()).find(|o| o.get(b"T").and_then(|t| t.as_str()).is_ok_and(|t| t == name.as_bytes())).unwrap().get(b"Ff").and_then(|f| f.as_i64()).unwrap_or(0);
        assert_eq!((ff("price"), ff("note") == 1), (3, want.contains(&"note")));
        // Our own form tools leave the locked ones alone, and only those.
        let mut d = open(&s);
        for f in d.fields(0).unwrap().into_iter().filter(|f| f.kind == "text") {
            assert_eq!(d.set_field(0, f.id, "new").is_err(), want.contains(&&f.name[..]), "{}", f.name);
        }
        let mut d = open(&s);
        let row: Row = ["deal.price", "deal.date", "note"].map(|n| (n.to_owned(), vec!["filled".to_owned()])).to_vec();
        let got = d.import_form(&row);
        assert_eq!(got.as_ref().map_or(3, |g| g.refused.len()), want.len(), "{got:?}");
        assert_ne!(states(&d.to_bytes().unwrap()), [State::Changed]);
        // Another program does not care, and that is noticed.
        let v = &views(&later(&s, |d| { let id = *d.objects.iter().find(|(_, o)| o.as_dict().is_ok_and(|o| o.get(b"T").and_then(|t| t.as_str()).is_ok_and(|t| t == b"price"))).unwrap().0; d.get_dictionary_mut(id).unwrap().set("V", Object::string_literal("999")); }))[0];
        assert!(v.state == State::Changed && v.facts.iter().any(|f| f.contains("meant to lock")), "{:?}", v.facts);
    }
    // Behind another signature the flags stay as they are, so that this one stays valid. The rule counts all the same.
    let first = sign(&mut open(&contract(None)), &rsa(), &Signing::default());
    let s = sign(&mut open(&first), &new_id("Ben Sample", true), &Signing { field: Some("Buyer".into()), lock: Some(Locks::All), ..Default::default() });
    assert!(s.starts_with(&first));
    assert_eq!(states(&s), [State::Later, State::Whole]);
    pdfsig(&s, 2, &[]);
    assert_eq!(locks(&s).len(), 3);
}
#[test]
fn what_the_maker_of_a_form_locks_goes_first() {
    let b = contract(Some(dictionary! { "Type" => "SigFieldLock", "Action" => "Exclude", "Fields" => vec![Object::string_literal("note")] }));
    let mut d = open(&b);
    assert!(d.empty_fields().unwrap()[0].locks);
    let e = d.sign(&rsa(), &Signing { field: Some("Buyer".into()), lock: Some(Locks::All), ..Default::default() }, &dir().join("x.pdf")).unwrap_err().to_string();
    assert!(e.contains("set already"), "{e}");
    let s = sign(&mut d, &rsa(), &Signing { field: Some("Buyer".into()), ..Default::default() });
    assert_eq!(open(&s).fields(0).unwrap().into_iter().filter(|f| f.readonly).map(|f| f.name).collect::<Vec<_>>(), ["deal.price", "deal.date"]);
}

#[test]
fn a_look_shows_the_chosen_words_and_a_faint_logo() {
    let mut png = std::io::Cursor::new(vec![]);
    image::RgbImage::from_pixel(120, 40, image::Rgb([20, 120, 40])).write_to(&mut png, image::ImageFormat::Png).unwrap();
    let o = |show| Signing { at: Some((0, BOX)), reason: "Agreed".into(), place: "Test Town".into(), logo: Some(png.get_ref().clone()), show, ..Default::default() };
    for (show, words) in [(Caption::default(), [true, true, true]), (Caption { name: false, ..Caption::default() }, [false, true, true]), (Caption { name: true, date: false, reason: false, place: false }, [true, false, false])] {
        let s = sign(&mut open(&plain()), &rsa(), &o(show));
        let text = poppler_text(&s);
        assert_eq!(["Rita Sample", "Reason: Agreed", "Place: Test Town"].map(|w| text.contains(w)), words, "{text}");
        assert_eq!(text.contains(&chrono::Local::now().format("%Y-").to_string()), show.date);
        // The logo is there, but light: 22 parts of 100 of its colour on white.
        let p = poppler(&s, 0);
        assert!(p.count(BOX, [203, 225, 208]) > 2000 && p.count(BOX, [20, 120, 40]) == 0);
        assert_eq!(states(&s), [State::Whole]);
    }
    let e = open(&plain()).sign(&rsa(), &Signing { logo: Some(b"nonsense".to_vec()), at: Some((0, BOX)), ..Default::default() }, &dir().join("x.pdf")).unwrap_err().to_string();
    assert!(e.contains("PNG"), "{e}");
}

#[test]
fn comments_after_signing_still_carry_the_name_of_who_writes() {
    let mut d = open(&plain());
    d.author = "Ada Writer".into();
    sign(&mut d, &rsa(), &Signing::default());
    d.add_annot(0, &NewAnnot::Note { x: 20.0, y: 20.0, text: "Hm".into(), color: [255, 200, 0] }).unwrap();
    assert_eq!(d.annots(0).unwrap().into_iter().map(|a| a.author).collect::<Vec<_>>(), ["Ada Writer"]);
}

#[test]
fn certification_limits_what_comes_later() {
    let mut d = open(&plain());
    let s = sign(&mut d, &rsa(), &Signing { certify: Some(1), ..Default::default() });
    assert_eq!(views(&s)[0].certifies, Some(1));
    assert_eq!(states(&s), [State::Whole]);
    assert!(d.sign(&rsa(), &Signing::default(), &dir().join("x.pdf")).is_err());
    let mut d = open(&sign(&mut open(&plain()), &rsa(), &Signing::default()));
    let e = d.sign(&rsa(), &Signing { certify: Some(2), ..Default::default() }, &dir().join("x.pdf")).unwrap_err().to_string();
    assert!(e.contains("first signature"), "{e}");
    let mut d = open(&sign(&mut open(&plain()), &rsa(), &Signing { certify: Some(3), ..Default::default() }));
    d.add_annot(0, &NewAnnot::Note { x: 20.0, y: 20.0, text: "Hm".into(), color: [255, 200, 0] }).unwrap();
    assert_eq!(states(&d.to_bytes().unwrap()), [State::Later]);
}

#[test]
fn it_is_known_beforehand_whether_signing_is_possible() {
    let certified = |b: &[u8], c| sign(&mut open(b), &rsa(), &Signing { certify: Some(c), ..Default::default() });
    let mut m = Mk::new();
    let w = m.d.new_object_id();
    m.page("", helv(), dictionary! { "Annots" => vec![Object::from(w)] });
    m.d.objects.insert(w, dictionary! { "Type" => "Annot", "Subtype" => "Widget", "FT" => "Sig", "T" => Object::string_literal("Buyer"), "Rect" => ints(&[100, 300, 300, 360]) }.into());
    let field = m.done_with(dictionary! { "AcroForm" => dictionary! { "Fields" => vec![Object::from(w)] } }, dictionary! {});
    assert!(open(&plain()).may_sign().unwrap() && open(&field).may_sign().unwrap());
    assert!(open(&certified(&plain(), 1)).may_sign().is_err() && open(&certified(&field, 1)).may_sign().is_err());
    assert!(open(&certified(&plain(), 2)).may_sign().is_err());
    // Only into the field that is there.
    let mut d = open(&certified(&field, 2));
    assert!(!d.may_sign().unwrap());
    let to = dir().join("x.pdf");
    assert!(d.sign(&rsa(), &Signing::default(), &to).is_err());
    d.sign(&rsa(), &Signing { field: Some("Buyer".into()), ..Default::default() }, &to).unwrap();
    assert_eq!(states(&std::fs::read(&to).unwrap()), [State::Later, State::Whole]);
    assert!(open(&certified(&plain(), 3)).may_sign().unwrap());
    // Changes that break a signature come first.
    let mut d = open(&certified(&plain(), 3));
    d.rotate_pages(&[0], 1).unwrap();
    assert!(d.may_sign().unwrap_err().to_string().contains("signed before"));
}

#[test]
fn protected_files_are_signed_and_stay_protected() {
    for (n, pw) in [("locked-rc4.pdf", "author"), ("locked-aes128.pdf", "author"), ("locked-aes256.pdf", "author"), ("locked-aes256.pdf", "reader")] {
        let mut d = eng().open(&root().join("tests-pdf").join(n), Some(pw)).unwrap();
        let s = sign(&mut d, &rsa(), &Signing { reason: "Read".into(), at: Some((0, BOX)), ..Default::default() });
        assert!(eng().open_bytes(s.clone(), None).is_err(), "{n}");
        for pw in ["reader", "author"] {
            let mut e = eng().open_bytes(s.clone(), Some(pw)).unwrap();
            let v = e.check_signatures(&[]).unwrap();
            assert_eq!(v[0].state, State::Whole, "{n} {:?}", v[0].facts);
            assert!(v[0].facts.iter().any(|f| f.contains("Read")));
        }
        pdfsig_with(&["-nocert", "-upw", "reader"], &s, 1, &[]);
        assert!(String::from_utf8_lossy(&tool("pdftotext", &["-upw", "reader"], &s, &["-"])).contains("Rita Sample"), "{n}");
    }
}

#[test]
fn files_with_compressed_lists_can_be_signed_twice() {
    for n in ["quartz.pdf", "report.pdf", "pictures.pdf"] {
        let mut d = sample(n);
        sign(&mut d, &rsa(), &Signing::default());
        let s = sign(&mut d, &new_id("Ben Sample", true), &Signing { at: Some((0, BOX)), ..Default::default() });
        pdfsig(&s, 2, &[]);
        assert_eq!(states(&s), [State::Later, State::Whole], "{n}");
    }
}

/// Some programs leave the list of contents itself out of that list. Its number must not be given away again.
#[test]
fn numbers_that_the_file_does_not_list_stay_free() {
    let mut b = sign(&mut open(&plain()), &rsa(), &Signing::default());
    let old = Document::load_mem(&b).unwrap();
    let (start, own, root) = (b.len(), old.max_id + 1, old.trailer.get(b"Root").unwrap().as_reference().unwrap().0);
    b.extend(format!("{own} 0 obj\n<</Type/XRef/Size {}/Root {root} 0 R/Index[0 1]/W[1 4 2]/Prev {}/Length 7>>\nstream\n", own + 1, old.xref_start).bytes());
    b.extend([0, 0, 0, 0, 0, 255, 255]);
    b.extend(format!("\nendstream\nendobj\nstartxref\n{start}\n%%EOF\n").bytes());
    let s = sign(&mut open(&b), &new_id("Ben Sample", true), &Signing::default());
    assert!(s.starts_with(&b));
    let d = Document::load_mem(&s).unwrap();
    assert!(d.max_id > own && !d.objects.contains_key(&(own, 0)));
    assert_eq!(openssl(&s), 2);
}

// ---- Known tricks

#[test]
fn a_changed_byte_is_noticed() {
    let s = sign(&mut open(&plain()), &rsa(), &Signing::default());
    let at = s.windows(7).position(|w| w == b"612 792").unwrap();
    let mut t = s.clone();
    t[at] = b'9';
    let v = &views(&t)[0];
    assert_eq!(v.state, State::Bad);
    assert!(v.facts[0].contains("not what was signed"), "{:?}", v.facts);
}
#[test]
fn new_content_behind_the_signature_is_noticed() {
    let s = sign(&mut open(&plain()), &rsa(), &Signing::default());
    // The price changes in an added version. The signed bytes stay as they are, so the bare mathematics still fits.
    let t = later(&s, |d| {
        let page = d.page_iter().next().unwrap();
        let c = d.get_dictionary(page).unwrap().get(b"Contents").unwrap().as_reference().unwrap();
        d.objects.insert(c, Stream::new(dictionary! {}, text_at(72, 700, "The price is 900 euros.").into_bytes()).into());
    });
    assert_eq!(openssl(&t), 1);
    let v = &views(&t)[0];
    assert_eq!(v.state, State::Changed, "{:?}", v.facts);
    assert!(v.facts.iter().any(|f| f.contains("Page 1")));
    // Pages that are put in, and a new picture for the signature itself.
    let t = later(&s, |d| {
        let root = d.catalog().unwrap().get(b"Pages").unwrap().as_reference().unwrap();
        let p = d.page_iter().next().unwrap();
        let kids = d.get_dictionary_mut(root).unwrap();
        kids.get_mut(b"Kids").unwrap().as_array_mut().unwrap().push(p.into());
        kids.set("Count", 3);
    });
    assert_eq!(states(&t), [State::Changed]);
    let s = sign(&mut open(&plain()), &rsa(), &Signing { at: Some((0, BOX)), ..Default::default() });
    let w = field_id(&s, |k| k == "Sig");
    let t = later(&s, |d| {
        let look = d.add_object(Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => ints(&[0, 0, 200, 60]) }, b"1 0 0 rg 0 0 200 60 re f".to_vec()));
        d.get_dictionary_mut(w).unwrap().set("AP", dictionary! { "N" => look });
    });
    assert_eq!(states(&t), [State::Changed]);
}
#[test]
fn a_signature_that_leaves_out_parts_or_was_copied_is_noticed() {
    let s = sign(&mut open(&plain()), &rsa(), &Signing::default());
    let at = s.windows(11).position(|w| w == b"/ByteRange[").or_else(|| s.windows(12).position(|w| w == b"/ByteRange [")).unwrap();
    let end = at + s[at..].iter().position(|&b| b == b']').unwrap();
    let inner = String::from_utf8_lossy(&s[at..end]).into_owned();
    let nums: Vec<usize> = inner.split(|c: char| !c.is_ascii_digit()).filter_map(|n| n.parse().ok()).collect();
    let open_at = at + inner.find('[').unwrap() + 1;
    for new in [vec![0, nums[1], nums[2] + 1, nums[3] - 1], vec![0, nums[1], nums[2], nums[3] - 40], vec![1, nums[1] - 1, nums[2], nums[3]], vec![0, nums[1], nums[2], nums[3] + 500], vec![0, 0, 0, 0]] {
        let text = new.iter().map(usize::to_string).collect::<Vec<_>>().join(" ");
        let mut t = s.clone();
        t[open_at..end].copy_from_slice(format!("{text:<0$}", end - open_at).as_bytes());
        assert_eq!(states(&t), [State::Bad], "{text}");
    }
    // The signature of one document in another one.
    let mut other = open(&one(&text_at(72, 700, "I owe you everything."), dictionary! {}));
    let o = sign(&mut other, &new_id("Eve Sample", true), &Signing::default());
    let hole = |b: &[u8]| { let a = b.windows(9).position(|w| w == b"/Contents" ).unwrap(); let i = b.windows(10).position(|w| w[0] == b'<' && w[1..].iter().all(u8::is_ascii_hexdigit)).unwrap(); let _ = a; (i, i + b[i..].iter().position(|&c| c == b'>').unwrap()) };
    let ((a, b), (c, d)) = (hole(&s), hole(&o));
    let mut t = o.clone();
    let body: Vec<u8> = s[a..b].iter().copied().chain(std::iter::repeat(b'0')).take(d - c).collect();
    t[c..d].copy_from_slice(&body);
    assert_eq!(states(&t), [State::Bad]);
}

// ---- Time stamps

/// A time stamp server for one question, run by OpenSSL. It can also answer with nonsense.
fn server(good: bool) -> (String, Vec<u8>) {
    let t = dir();
    std::fs::write(t.join("tsa.cnf"), "[tsa]\ndefault_tsa=t\n[t]\ndir=.\nserial=./serial\nsigner_cert=./tsa.crt\nsigner_key=./tsa.key\nsigner_digest=sha256\ndefault_policy=1.2.3.4.1\ndigests=sha256\nordering=no\ntsa_name=no\ness_cert_id_chain=no\naccuracy=secs:1,millisecs:500\n[req]\ndistinguished_name=dn\nx509_extensions=ext\n[dn]\n[ext]\nextendedKeyUsage=critical,timeStamping\n").unwrap();
    std::fs::write(t.join("serial"), "01\n").unwrap();
    let (ok, out) = run("openssl", &["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-keyout", "tsa.key", "-out", "tsa.crt", "-subj", "/CN=Test Clock", "-days", "9", "-config", "tsa.cnf"], &t);
    assert!(ok, "{out}");
    let crt = std::fs::read(t.join("tsa.crt")).unwrap();
    let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", l.local_addr().unwrap());
    std::thread::spawn(move || {
        let (mut c, _) = l.accept().unwrap();
        let (mut b, mut buf) = (vec![], [0; 4096]);
        let body = loop {
            let n = c.read(&mut buf).unwrap();
            b.extend(&buf[..n]);
            let head = b.windows(4).position(|w| w == b"\r\n\r\n");
            if let Some(h) = head {
                let len: usize = String::from_utf8_lossy(&b[..h]).to_lowercase().split("content-length:").nth(1).unwrap().lines().next().unwrap().trim().parse().unwrap();
                if b.len() >= h + 4 + len {
                    break b[h + 4..].to_vec();
                }
            }
        };
        std::fs::write(t.join("q"), body).unwrap();
        let (ok, out) = run("openssl", &["ts", "-reply", "-config", "tsa.cnf", "-queryfile", "q", "-out", "r"], &t);
        assert!(ok, "{out}");
        let mut r = std::fs::read(t.join("r")).unwrap();
        if !good {
            let n = r.len();
            r[n - 30] ^= 1;
        }
        write!(c, "HTTP/1.1 200 OK\r\nContent-Type: application/timestamp-reply\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", r.len()).unwrap();
        c.write_all(&r).unwrap();
        std::fs::remove_dir_all(t).unwrap();
    });
    (url, crt)
}

#[test]
fn a_time_stamp_comes_with_the_signature_or_alone() {
    let s = sign(&mut open(&plain()), &rsa(), &Signing { stamp: Some(server(true).0), ..Default::default() });
    assert_eq!(openssl(&s), 1);
    pdfsig(&s, 1, &[]);
    let v = &views(&s)[0];
    assert_eq!(v.state, State::Whole);
    assert!(v.facts.iter().any(|f| f.contains("Test Clock") && f.contains("does not vouch")), "{:?}", v.facts);

    let mut d = open(&s);
    let f = dir().join("s.pdf");
    let (url, clock) = server(true);
    d.time_stamp(&url, &f).unwrap();
    let t = std::fs::read(&f).unwrap();
    assert!(t.starts_with(&s));
    let v = views(&t);
    assert_eq!((v.len(), v[0].state, v[1].state, v[1].stamp), (2, State::Later, State::Whole, true), "{v:?}");
    assert!(v[1].facts[0].contains("existed on"), "{:?}", v[1].facts);
    // Poppler does not know this kind, but OpenSSL does.
    assert_eq!(openssl_with(&t, &clock), 2);

    // A wrong answer, no answer, and an address that is none: nothing is written.
    let f = dir().join("n.pdf");
    let mut d = open(&plain());
    for url in [server(false).0, "http://127.0.0.1:9/".into(), "file:///etc/hosts".into()] {
        let e = d.sign(&rsa(), &Signing { stamp: Some(url), ..Default::default() }, &f).unwrap_err().to_string();
        assert!(e.contains("server") && !f.exists(), "{e}");
        assert!(d.time_stamp("http://127.0.0.1:9/", &f).is_err());
    }
}

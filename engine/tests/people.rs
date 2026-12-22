//! Encrypting for chosen people. OpenSSL opens what is made here, and seals what is opened here.
mod kit;
use kit::*;
use lopdf::encryption::{crypt_filters::Aes256CryptFilter, encrypt_object};
use lopdf::{EncryptionState, EncryptionVersion, Permissions};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, OnceLock};

fn id(n: usize) -> DigitalId {
    static ALL: OnceLock<Vec<Vec<u8>>> = OnceLock::new();
    let make = |name: &str, curve| DigitalId::create(&NewId { name: name.into(), years: 2, curve, ..Default::default() }).unwrap().to_p12("secret1").unwrap();
    let all = ALL.get_or_init(|| vec![make("Rita Sample", false), make("Omar Sample", false), make("Stranger", false), make("Curve", true)]);
    DigitalId::open(&all[n], "secret1").unwrap()
}
fn cert(n: usize) -> Vec<u8> {
    id(n).certificate().to_vec()
}
fn dir(name: &str) -> PathBuf {
    let d = root().join("tmp/t").join(format!("p{}-{name}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    // The key and the certificate of the first person, as OpenSSL wants them.
    std::fs::write(d.join("id.p12"), id(0).to_p12("secret1").unwrap()).unwrap();
    ssl("pkcs12 -in id.p12 -passin pass:secret1 -nodes -out id.pem", &d);
    ssl("x509 -in id.pem -out c.pem", &d);
    d
}
fn ssl(args: &str, at: &Path) -> Vec<u8> {
    let o = Command::new("openssl").args(args.split(' ')).current_dir(at).output().unwrap();
    assert!(o.status.success(), "{args}: {}", String::from_utf8_lossy(&o.stderr));
    o.stdout
}
fn hex(b: &[u8]) -> String {
    b.iter().map(|b| format!("{b:02x}")).collect()
}
fn plain() -> Vec<u8> {
    let mut m = Mk::new();
    m.page(&text_at(72, 700, "The price is 100 euros."), helv(), dictionary! {});
    m.page(&text_at(72, 700, "Second page."), helv(), dictionary! {});
    m.done_with(dictionary! {}, dictionary! { "Title" => Object::string_literal("Offer for Rita") })
}
fn encryption(d: &Document) -> &Dictionary {
    d.dereference(d.trailer.get(b"Encrypt").unwrap()).unwrap().1.as_dict().unwrap()
}
fn error<T>(r: anyhow::Result<T>) -> String {
    r.err().unwrap().to_string()
}

#[test]
fn only_the_chosen_people_can_open_it() {
    let b = plain();
    let mut d = open(&b);
    d.encrypt_for(&[cert(0), cert(1)]).unwrap();
    assert!(d.protection().people && d.protection().method == "AES, 256 bits" && d.info().dirty);
    let f = dir("chosen").join("a.pdf");
    d.save(&f).unwrap();
    let s = std::fs::read(&f).unwrap();
    for w in ["price", "Second", "Offer", "Rita", "Helvetica) Tj"] {
        assert!(!s.windows(w.len()).any(|x| x == w.as_bytes()), "{w} is readable");
    }
    assert_eq!(error(eng().open_bytes(s.clone(), None)), NEED_ID);
    assert_eq!(error(eng().open_bytes(s.clone(), Some("guess"))), NEED_ID);
    assert!(error(eng().open_bytes_for(s.clone(), &id(2))).contains("not meant for \u{201c}Stranger\u{201d}"));
    assert!(error(eng().open_bytes_for(s.clone(), &id(3))).contains("not meant for"));
    for n in [0, 1] {
        let mut e = eng().open_for(&f, &id(n)).unwrap();
        assert!(e.text(0).unwrap().contains("The price is 100 euros.") && !e.dirty());
        assert_eq!(engine_pic(&mut e, 0).px, engine_pic(&mut open(&b), 0).px);
        // Whoever opens it can change it, and it stays closed for others.
        e.rotate_pages(&[1], 1).unwrap();
        e.save(&f.with_file_name("b.pdf")).unwrap();
        let t = std::fs::read(f.with_file_name("b.pdf")).unwrap();
        assert_eq!(error(eng().open_bytes(t.clone(), None)), NEED_ID);
        let mut again = eng().open_bytes_for(t, &id(1 - n)).unwrap();
        assert!(again.info().pages[1].0 > again.info().pages[1].1);
    }
    std::fs::remove_dir_all(f.parent().unwrap()).unwrap();
}

#[test]
fn it_can_be_taken_off_undone_and_refused() {
    let mut d = open(&plain());
    assert!(error(d.encrypt_for(&[])).contains("at least one"));
    assert!(error(d.encrypt_for(&[cert(3)])).contains("elliptic curve"));
    assert!(d.encrypt_for(&[b"nonsense".to_vec()]).is_err() && !d.info().dirty);
    // That can also be asked before.
    assert!(cannot_receive(&cert(0)).is_none() && cannot_receive(&cert(3)).unwrap().contains("elliptic curve") && cannot_receive(b"nonsense").is_some());
    d.encrypt_for(&[cert(0)]).unwrap();
    d.undo().unwrap();
    assert!(poppler_text(&d.to_bytes().unwrap()).contains("100 euros"));
    d.redo().unwrap();
    let s = d.to_bytes().unwrap();
    let mut e = eng().open_bytes_for(s.clone(), &id(0)).unwrap();
    e.set_password(None).unwrap();
    assert!(poppler_text(&e.to_bytes().unwrap()).contains("100 euros"));
    // Signing would need everybody to see through the encryption, which is not done here.
    let to = root().join("tmp/t/never.pdf");
    assert!(error(eng().open_bytes_for(s.clone(), &id(0)).unwrap().sign(&id(0), &Signing::default(), &to)).contains("chosen people") && !to.exists());
    // Damaged files are refused and nothing worse.
    for i in (0..s.len()).step_by(s.len() / 60) {
        let mut t = s.clone();
        t[i] ^= 0x55;
        let _ = eng().open_bytes_for(t, &id(0));
        let _ = eng().open_bytes_for(s[..i].to_vec(), &id(0));
    }
}

#[test]
fn openssl_can_open_what_is_made_here() {
    let mut d = open(&plain());
    d.encrypt_for(&[cert(1), cert(0)]).unwrap();
    let s = d.to_bytes().unwrap();
    let raw = Document::load_mem(&s).unwrap();
    let filter = encryption(&raw).get(b"CF").unwrap().as_dict().unwrap().get(b"DefaultCryptFilter").unwrap().as_dict().unwrap();
    let list = filter.get(b"Recipients").unwrap().as_array().unwrap()[0].as_str().unwrap().to_vec();
    let t = dir("out");
    std::fs::write(t.join("list"), &list).unwrap();
    let secret = ssl("cms -decrypt -binary -inform DER -in list -recip c.pem -inkey id.pem", &t);
    assert_eq!((secret.len(), &secret[20..]), (24, &[0xFF; 4][..]));
    // The key of the file, and with it the text of the page.
    std::fs::write(t.join("k"), [&secret[..20], &list].concat()).unwrap();
    let key = hex(&ssl("dgst -sha256 -binary k", &t));
    let find = |from: usize, w: &[u8]| s[from..].windows(w.len()).position(|x| x == w).map(|i| from + i);
    let (mut seen, mut i) = (vec![], 0);
    while let Some(a) = find(i, b"stream\n") {
        i = find(a, b"endstream").unwrap();
        // A start value, then whole blocks, then the end of the line.
        let data = &s[a + 7..a + 7 + (i - a - 7) / 16 * 16];
        std::fs::write(t.join("s"), &data[16..]).unwrap();
        let open = ssl(&format!("enc -d -aes-256-cbc -K {key} -iv {} -in s", hex(&data[..16])), &t);
        let unpacked = Stream::new(dictionary! { "Filter" => "FlateDecode" }, open.clone()).decompressed_content();
        seen.extend(unpacked.unwrap_or(open));
        i += 9;
    }
    let seen = String::from_utf8_lossy(&seen);
    assert!(seen.contains("(The price is 100 euros.) Tj"), "{seen}");
    std::fs::remove_dir_all(t).unwrap();
}

/// A file as other programs write it: its objects are packed together, and OpenSSL sealed the key.
fn foreign(t: &Path, how: &str, bits: [u8; 4]) -> Vec<u8> {
    let seed = [7u8; 20];
    std::fs::write(t.join("seed"), [&seed[..], &bits].concat()).unwrap();
    let list = ssl(&format!("cms -encrypt -binary -in seed -outform DER {how} c.pem"), t);
    std::fs::write(t.join("k"), [&seed[..], &list].concat()).unwrap();
    let key = ssl("dgst -sha256 -binary k", t);
    let state = EncryptionState::try_from(EncryptionVersion::V5 {
        encrypt_metadata: true,
        crypt_filters: [(b"StdCF".to_vec(), Arc::new(Aes256CryptFilter) as _)].into(),
        file_encryption_key: &key,
        stream_filter: b"StdCF".to_vec(),
        string_filter: b"StdCF".to_vec(),
        owner_password: "x",
        user_password: "x",
        permissions: Permissions::all(),
    })
    .unwrap();
    let mut out = b"%PDF-1.7\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut at = [0usize; 7];
    let mut put = |out: &mut Vec<u8>, n: usize, dict: &str, data: &[u8]| {
        let mut o = Object::Stream(Stream::new(dictionary! {}, data.to_vec()));
        if n != 6 {
            encrypt_object(&state, (n as u32, 0), &mut o).unwrap();
        }
        let data = &o.as_stream().unwrap().content;
        at[n] = out.len();
        out.extend(format!("{n} 0 obj\n<<{dict}/Length {}>>\nstream\n", data.len()).as_bytes());
        out.extend(data);
        out.extend(b"\nendstream\nendobj\n");
        at
    };
    let packed = ["<</Type/Catalog/Pages 2 0 R>>", "<</Type/Pages/Kids[3 0 R]/Count 1>>", "<</Type/Page/Parent 2 0 R/MediaBox[0 0 612 792]/Contents 4 0 R/Resources<</Font<</F1<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>>>>>>>"];
    let mut heads = String::new();
    let mut n = 0;
    for (i, p) in packed.iter().enumerate() {
        heads += &format!("{} {n} ", i + 1);
        n += p.len() + 1;
    }
    put(&mut out, 4, "", b"BT /F1 12 Tf 72 700 Td (From elsewhere) Tj ET");
    let places = put(&mut out, 5, &format!("/Type/ObjStm/N 3/First {}", heads.len()), (heads.clone() + &packed.join(" ")).as_bytes());
    let start = out.len();
    let mut table = vec![0, 0, 0, 0];
    (0..3).for_each(|i| table.extend([2, 0, 5, i]));
    for p in [places[4], places[5], start] {
        table.extend([1, (p >> 8) as u8, p as u8, 0]);
    }
    let about = format!("<</Filter/Adobe.PubSec/SubFilter/adbe.pkcs7.s5/V 5/Length 256/CF<</DefaultCryptFilter<</CFM/AESV3/Length 256/Recipients[<{}>]>>>>/StmF/DefaultCryptFilter/StrF/DefaultCryptFilter>>", hex(&list));
    put(&mut out, 6, &format!("/Type/XRef/Size 7/W[1 2 1]/Root 1 0 R/ID[<00><00>]/Encrypt {about}"), &table);
    out.extend(format!("startxref\n{start}\n%%EOF\n").as_bytes());
    out
}

#[test]
fn files_from_other_programs_open_with_their_limits() {
    let t = dir("in");
    // Openssl for Windows cannot write the last one.
    for how in ["-aes256", "-aes128", "-des3", "-aes256 -keyid", "-rc2-128"].into_iter().take(if cfg!(windows) { 4 } else { 5 }) {
        let b = foreign(&t, how, [0xFF; 4]);
        assert_eq!(error(eng().open_bytes(b.clone(), None)), NEED_ID);
        let mut d = eng().open_bytes_for(b, &id(0)).unwrap_or_else(|e| panic!("{how}: {e}"));
        assert!(d.text(0).unwrap().contains("From elsewhere"), "{how}");
        assert!(d.protection().owner);
        d.rotate_pages(&[0], 1).unwrap();
        let mut again = eng().open_bytes_for(d.to_bytes().unwrap(), &id(0)).unwrap();
        assert!(again.info().pages[0].0 > again.info().pages[0].1);
    }
    // Only printing is allowed here.
    let mut d = eng().open_bytes_for(foreign(&t, "-aes256", [0xFF, 0xFF, 0xF0, 0xC4]), &id(0)).unwrap();
    let p = d.protection();
    assert!(!p.owner && p.people && p.rights == Rights { print: true, ..Default::default() }, "{p:?}");
    assert!(d.info().restricted && d.rotate_pages(&[0], 1).is_err() && d.encrypt_for(&[cert(1)]).is_err() && d.set_password(None).is_err());
    std::fs::remove_dir_all(t).unwrap();
}

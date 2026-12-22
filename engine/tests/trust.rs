//! Trusted issuers, withdrawn certificates and proof that lasts. OpenSSL plays all issuers and servers, on this computer only.
mod kit;
use kit::*;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};

fn dir() -> PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static N: AtomicUsize = AtomicUsize::new(0);
    let d = root().join("tmp/t").join(format!("w{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&d).unwrap();
    d
}
/// Apple's own openssl signs answers about certificates with SHA-1 only, which does not count here.
fn program() -> &'static str {
    const NEW: &str = "/opt/homebrew/opt/openssl@3/bin/openssl";
    if Path::new(NEW).exists() { NEW } else { "openssl" }
}
/// Runs OpenSSL with these words, and says whether that went well and what it wrote.
fn try_ssl(at: &Path, words: &str) -> (bool, String) {
    let o = Command::new(program()).args(words.split(' ')).current_dir(at).output().expect("openssl is needed for the tests");
    (o.status.success(), String::from_utf8_lossy(&o.stdout).into_owned() + &String::from_utf8_lossy(&o.stderr))
}
fn ssl(at: &Path, words: &str) -> String {
    let (ok, out) = try_ssl(at, words);
    assert!(ok, "openssl {words}: {out}");
    out
}
fn plain() -> Vec<u8> {
    one(&text_at(72, 700, "The price is 100 euros."), dictionary! {})
}

/// How the server answers.
#[derive(Clone, Copy, PartialEq, Debug)]
enum How {
    Issuer,
    /// Somebody whom the issuer appointed.
    Helper,
    /// The same, but the certificate of the helper does not say so.
    Impostor,
    /// Another issuer with the same name.
    Double,
    Damaged,
    /// An answer about another certificate.
    Other,
    Refuses,
    /// Knows only a list that is for other certificates.
    Partly,
    /// Sends us somewhere else.
    Elsewhere,
}
/// A root, an issuer below it, and somebody with a certificate; and a server that knows which were withdrawn.
struct House {
    at: PathBuf,
    url: String,
    how: Arc<Mutex<How>>,
    /// What was asked: the first line, and the length of the rest.
    log: Arc<Mutex<Vec<(String, usize)>>>,
}
const EC: &str = "-newkey ec -pkeyopt ec_paramgen_curve:prime256v1 -pkeyopt ec_param_enc:named_curve -nodes";
impl House {
    fn new() -> House {
        let at = dir();
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", l.local_addr().unwrap());
        let (how, log) = (Arc::new(Mutex::new(How::Issuer)), Arc::new(Mutex::new(vec![])));
        let write = |n: &str, t: &str| std::fs::write(at.join(n), t).unwrap();
        write("c.cnf", "[req]\ndistinguished_name=dn\n[dn]\n");
        for by in ["root", "mid"] {
            write(&format!("{by}.ca"), &format!("[ca]\ndefault_ca=c\n[c]\ndatabase={by}.idx\nserial=serial\nnew_certs_dir=.\ndefault_md=sha256\ndefault_crl_days=20\npolicy=p\nunique_subject=no\n{}[p]\ncommonName=supplied\n[x]\nissuingDistributionPoint=critical,@i\n[i]\nfullname=URI:{url}/mid.crl\n", if by == "mid" { "crl_extensions=x\n" } else { "" }));
        }
        write("serial", "7001\n");
        write("tsa.cnf", "[tsa]\ndefault_tsa=t\n[t]\ndir=.\nserial=./tserial\nsigner_cert=./tsa.crt\nsigner_key=./tsa.key\nsigner_digest=sha256\ndefault_policy=1.2.3.4.1\ndigests=sha256\nordering=no\ntsa_name=no\ness_cert_id_chain=no\naccuracy=secs:1\n");
        write("tserial", "01\n");
        let asks = |list: &str| format!("crlDistributionPoints=URI:{url}/{list}.crl\n");
        let h = House { at, url: url.clone(), how, log };
        h.top("root", "Test Root");
        h.cert("mid", "Test Office", "root", "2", &format!("basicConstraints=critical,CA:TRUE,pathlen:0\nkeyUsage=critical,keyCertSign,cRLSign,digitalSignature\n{}", asks("root")));
        // A serial number whose first bit is set gets a zero in front.
        h.cert("u", "Ursula Sample", "mid", "0x9A", &format!("basicConstraints=CA:FALSE\nkeyUsage=critical,digitalSignature\nauthorityInfoAccess=OCSP;URI:{url}/ocsp\n{}", asks("mid")));
        h.cert("tsa", "Test Clock", "root", "3", &format!("basicConstraints=CA:FALSE\nextendedKeyUsage=critical,timeStamping\n{}", asks("root")));
        h.cert("helper", "Test Helper", "mid", "5", "extendedKeyUsage=OCSPSigning\n");
        h.cert("impostor", "Test Impostor", "mid", "6", "extendedKeyUsage=emailProtection\n");
        h.index("root", &[("02", None), ("03", None)]);
        h.index("mid", &[("9A", None), ("05", None)]);
        h.p12("u", &["mid", "root"]);
        h.serve(l);
        h
    }
    fn top(&self, n: &str, name: &str) {
        std::fs::write(self.at.join(format!("{n}.cnf")), "[req]\ndistinguished_name=dn\nx509_extensions=x\n[dn]\n[x]\nbasicConstraints=critical,CA:TRUE\nkeyUsage=critical,keyCertSign,cRLSign\n").unwrap();
        self.ssl_named(&format!("req -x509 {EC} -keyout {n}.key -out {n}.crt -days 30 -config {n}.cnf"), name);
        self.der(n);
    }
    /// The name can have a space in it, so it does not go with the other words.
    fn ssl_named(&self, words: &str, name: &str) {
        let o = Command::new(program()).args(words.split(' ')).args(["-subj", &format!("/CN={name}")]).current_dir(&self.at).output().unwrap();
        assert!(o.status.success(), "{words}: {}", String::from_utf8_lossy(&o.stderr));
    }
    fn der(&self, n: &str) {
        ssl(&self.at, &format!("x509 -in {n}.crt -outform DER -out {n}.cer"));
    }
    fn cert(&self, n: &str, name: &str, by: &str, serial: &str, ext: &str) {
        std::fs::write(self.at.join(format!("{n}.ext")), ext).unwrap();
        self.ssl_named(&format!("req {EC} -keyout {n}.key -out {n}.csr -config c.cnf"), name);
        ssl(&self.at, &format!("x509 -req -in {n}.csr -CA {by}.crt -CAkey {by}.key -set_serial {serial} -days 20 -sha256 -extfile {n}.ext -out {n}.crt"));
        self.der(n);
    }
    fn p12(&self, n: &str, with: &[&str]) {
        let all: String = with.iter().map(|w| std::fs::read_to_string(self.at.join(format!("{w}.crt"))).unwrap()).collect();
        std::fs::write(self.at.join("with.pem"), all).unwrap();
        let more = if with.is_empty() { "" } else { " -certfile with.pem" };
        ssl(&self.at, &format!("pkcs12 -export -inkey {n}.key -in {n}.crt{more} -out {n}.p12 -passout pass:abc"));
    }
    /// What an issuer knows about the certificates that it made: the number, and since when one is withdrawn.
    fn index(&self, by: &str, all: &[(&str, Option<chrono::DateTime<chrono::Utc>>)]) {
        let end = (chrono::Utc::now() + chrono::Duration::days(20)).format("%y%m%d%H%M%SZ");
        let lines: String = all.iter().map(|(n, gone)| format!("{}\t{end}\t{}\t{n}\tunknown\t/CN=x{n}\n", if gone.is_some() { "R" } else { "V" }, gone.map(|t| t.format("%y%m%d%H%M%SZ").to_string()).unwrap_or_default())).collect();
        std::fs::write(self.at.join(format!("{by}.idx")), lines).unwrap();
        std::fs::write(self.at.join(format!("{by}.idx.attr")), "unique_subject = no\n").unwrap();
    }
    fn serve(&self, l: std::net::TcpListener) {
        let (at, how, log) = (self.at.clone(), self.how.clone(), self.log.clone());
        std::thread::spawn(move || {
            for c in l.incoming() {
                let _ = answer(c.unwrap(), &at, *how.lock().unwrap(), &log);
            }
        });
    }
    fn file(&self, n: &str) -> Vec<u8> {
        std::fs::read(self.at.join(n)).unwrap()
    }
    fn own(&self, n: &str, issues: bool) -> Own {
        Own { cert: self.file(&format!("{n}.cer")), issues }
    }
    fn id(&self, n: &str) -> DigitalId {
        DigitalId::open(&self.file(&format!("{n}.p12")), "abc").unwrap()
    }
    fn sign(&self, n: &str, pdf: &[u8], o: Signing) -> Vec<u8> {
        self.save(&mut open(pdf), |d, f| d.sign(&self.id(n), &o, f))
    }
    fn stamped(&self) -> Vec<u8> {
        self.sign("u", &plain(), Signing { stamp: Some(format!("{}/tsa", self.url)), ..Default::default() })
    }
    fn save(&self, d: &mut Doc, f: impl FnOnce(&mut Doc, &Path) -> anyhow::Result<()>) -> Vec<u8> {
        let to = self.at.join("out.pdf");
        f(d, &to).unwrap();
        std::fs::read(&to).unwrap()
    }
    fn set(&self, how: How) {
        *self.how.lock().unwrap() = how;
    }
    fn asked(&self) -> Vec<(String, usize)> {
        std::mem::take(&mut self.log.lock().unwrap())
    }
}
fn answer(mut c: std::net::TcpStream, at: &Path, how: How, log: &Mutex<Vec<(String, usize)>>) -> std::io::Result<()> {
    let (mut b, mut buf) = (vec![], [0; 4096]);
    let (head, body) = loop {
        let n = c.read(&mut buf)?;
        if n == 0 { return Ok(()) }
        b.extend(&buf[..n]);
        if let Some(h) = b.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&b[..h]).into_owned();
            let len = head.to_lowercase().split("content-length:").nth(1).map_or(0, |l| l.lines().next().unwrap().trim().parse().unwrap());
            if b.len() >= h + 4 + len {
                break (head, b[h + 4..].to_vec());
            }
        }
    };
    let line = head.lines().next().unwrap().trim_end_matches(" HTTP/1.1").to_owned();
    log.lock().unwrap().push((line.clone(), body.len()));
    let out = match &line[..] {
        "POST /tsa" => {
            std::fs::write(at.join("tq"), body)?;
            ssl(at, "ts -reply -config tsa.cnf -queryfile tq -out tr");
            std::fs::read(at.join("tr"))?
        }
        _ if how == How::Refuses => {
            return c.write_all(b"HTTP/1.1 503 Busy\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
        _ if how == How::Elsewhere => {
            return c.write_all(b"HTTP/1.1 302 Found\r\nLocation: /elsewhere\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        }
        "POST /ocsp" if how == How::Partly => return c.write_all(b"HTTP/1.1 404 Nothing\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
        "POST /ocsp" => {
            std::fs::write(at.join("q"), body)?;
            let by = match how { How::Helper => "helper", How::Impostor => "impostor", How::Double => "double", _ => "mid" };
            if how == How::Other {
                ssl(at, "ocsp -issuer mid.crt -serial 5 -reqout q");
            }
            // Without the certificate behind it, the signature is what stands at the end.
            let bare = if how == How::Damaged { " -resp_no_certs" } else { "" };
            ssl(at, &format!("ocsp -index mid.idx -CA mid.crt -rsigner {by}.crt -rkey {by}.key -reqin q -respout r -ndays 1 -rmd sha256{bare}"));
            std::fs::read(at.join("r"))?
        }
        "GET /root.crl" | "GET /mid.crl" => list(at, if line.contains("root") { "root" } else { "mid" }, how),
        _ => return c.write_all(b"HTTP/1.1 404 Nothing\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
    };
    let mut out = out;
    if how == How::Damaged {
        // Within the signature at the end, or near it.
        let n = out.len();
        out[n - 20] ^= 1;
    }
    write!(c, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", out.len())?;
    c.write_all(&out)
}
fn list(at: &Path, by: &str, how: How) -> Vec<u8> {
    let conf = std::fs::read_to_string(at.join(format!("{by}.ca"))).unwrap();
    std::fs::write(at.join("now.ca"), if how == How::Partly { conf.replace("/mid.crl", "/else.crl") } else { conf }).unwrap();
    let signer = if how == How::Double && by == "mid" { "double" } else { by };
    let o = Command::new(program()).current_dir(at).args(format!("ca -gencrl -config now.ca -cert {signer}.crt -keyfile {signer}.key -out {by}.pem").split(' ')).output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    ssl(at, &format!("crl -in {by}.pem -outform DER -out {by}.crl"));
    std::fs::read(at.join(format!("{by}.crl"))).unwrap()
}
impl Drop for House {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.at);
    }
}
fn check(b: &[u8], own: &[Own]) -> SignatureView {
    open(b).check_signatures(own).unwrap().remove(0)
}
/// Asks about everything that is open, and says what went wrong.
fn ask(d: &mut Doc, own: &[Own]) -> Vec<String> {
    let all = d.questions(own).unwrap();
    all.iter().filter(|q| q.why.is_empty()).filter_map(|q| d.ask_withdrawn(own, &q.id).err().map(|e| e.to_string())).collect()
}

#[test]
fn a_trusted_issuer_vouches_for_those_below_it() {
    let h = House::new();
    let b = h.sign("u", &plain(), Signing::default());
    let v = check(&b, &[]);
    assert_eq!((v.state, v.chain.len()), (State::Whole, 3));
    assert_eq!(v.chain, ["u", "mid", "root"].map(|n| h.file(&format!("{n}.cer"))));
    assert_ne!(v.trust, Trust::System);
    // Only whoever is allowed to vouch for others does.
    for (own, trust) in [(h.own("root", true), true), (h.own("mid", true), true), (h.own("u", false), true), (h.own("root", false), false), (h.own("mid", false), false)] {
        let v = check(&b, std::slice::from_ref(&own));
        assert_eq!(v.trust == Trust::Own, trust, "{:?}", v.facts);
        assert_eq!(v.facts.iter().any(|f| f.contains("your own list")), trust, "{:?}", v.facts);
    }
    assert!(check(&b, &[h.own("root", true)]).facts.iter().any(|f| f == "Issued by Test Office. Above that stands Test Root, which is on your own list of trusted issuers."));
    // Without the one in between nobody knows the way up, until it comes from the list.
    h.p12("u", &[]);
    let b = h.sign("u", &plain(), Signing::default());
    assert_ne!(check(&b, &[h.own("root", true)]).trust, Trust::Own);
    assert_eq!(check(&b, &[h.own("root", true), h.own("mid", false)]).trust, Trust::Own);
    // Nothing of this asked anybody.
    assert_eq!(h.asked(), []);
}

#[test]
fn an_issuer_that_breaks_the_rules_vouches_for_nobody() {
    let h = House::new();
    let ca = "basicConstraints=critical,CA:TRUE\nkeyUsage=critical,keyCertSign,cRLSign\n";
    // Somebody with an ordinary certificate issues one. An issuer that may have none below it has one.
    h.cert("eve", "Eve Sample", "u", "11", "basicConstraints=CA:FALSE\n");
    h.cert("deep", "Deep Office", "mid", "12", ca);
    h.cert("deeper", "Dora Sample", "deep", "13", "basicConstraints=CA:FALSE\n");
    // An issuer whose certificate is only for signing, and one with a rule that nobody knows.
    h.cert("weak", "Weak Office", "root", "14", "basicConstraints=critical,CA:TRUE\nkeyUsage=critical,digitalSignature\n");
    h.cert("w", "Wanda Sample", "weak", "15", "basicConstraints=CA:FALSE\n");
    h.cert("odd", "Odd Office", "root", "16", &format!("{ca}1.2.3.4.5=critical,ASN1:UTF8String:rule\n"));
    h.cert("o", "Olga Sample", "odd", "17", "basicConstraints=CA:FALSE\n");
    // The same with nothing wrong.
    h.cert("right", "Right Office", "root", "18", ca);
    h.cert("r", "Rosa Sample", "right", "19", "basicConstraints=CA:FALSE\n");
    let own = [h.own("root", true)];
    for (n, by, good, word) in [("r", &["right"][..], true, "own list"), ("eve", &["u", "mid"], false, "not one that may issue"), ("deeper", &["deep", "mid"], false, "this many issuers"), ("w", &["weak"], false, "not one that may issue"), ("o", &["odd"], false, "cannot be checked")] {
        h.p12(n, &[by, &["root"]].concat());
        let v = check(&h.sign(n, &plain(), Signing::default()), &own);
        assert_eq!((v.state, v.trust == Trust::Own), (State::Whole, good), "{n}: {:?}", v.facts);
        assert!(v.facts.iter().any(|f| f.contains(word)), "{n}: {:?}", v.facts);
        // OpenSSL sees it the same way.
        let (_, out) = try_ssl(&h.at, &format!("verify -CAfile root.crt -untrusted with.pem {n}.crt"));
        assert_eq!(out.contains(&format!("{n}.crt: OK")), good, "{out}");
    }
    // Another issuer with the same name does not count.
    h.top("double", "Test Root");
    h.p12("u", &["mid"]);
    let b = h.sign("u", &plain(), Signing::default());
    assert_ne!(check(&b, &[h.own("double", true)]).trust, Trust::Own);
    assert_eq!(check(&b, &[h.own("double", true), h.own("root", true)]).trust, Trust::Own);
}

#[test]
fn a_certificate_tells_its_details() {
    let h = House::new();
    let d = certificate_details(&h.file("u.cer")).unwrap();
    assert_eq!((&d.person.name[..], &d.person.issuer[..], d.issues), ("Ursula Sample", "Test Office", false));
    assert_eq!(d.servers, [format!("{}/ocsp", h.url), format!("{}/mid.crl", h.url)]);
    assert_eq!(d.uses, ["Signing"]);
    let serial = ssl(&h.at, "x509 -in u.crt -noout -serial");
    assert!(serial.trim().ends_with(d.serial.replace(' ', "").trim_start_matches("00")), "{serial} {}", d.serial);
    let d = certificate_details(&h.file("mid.cer")).unwrap();
    assert!(d.issues && d.uses.contains(&"Issuing certificates".to_owned()));
    assert!(certificate_details(b"nonsense").is_err());
}

#[test]
fn issuers_are_asked_only_on_request_and_only_what_is_needed() {
    let h = House::new();
    let own = [h.own("root", true)];
    let mut d = open(&h.sign("u", &plain(), Signing::default()));
    let v = &d.check_signatures(&own).unwrap()[0];
    assert_eq!((v.trust, v.standing, v.lasting), (Trust::Own, Standing::Unasked, false));
    let q = d.questions(&own).unwrap();
    assert_eq!(q.iter().map(|q| (&q.about[..], q.trusted, &q.why[..])).collect::<Vec<_>>(), [("Ursula Sample", true, ""), ("Test Office", true, "")]);
    assert_eq!(q[0].servers, [format!("{}/ocsp", h.url), format!("{}/mid.crl", h.url)]);
    assert_eq!(h.asked(), []);
    assert_eq!(ask(&mut d, &own), [""; 0]);
    let log = h.asked();
    assert_eq!(log.iter().map(|l| &l.0[..]).collect::<Vec<_>>(), ["POST /ocsp", "GET /root.crl"]);
    // The question is a certificate number, not a document.
    assert!(log[0].1 < 200, "{log:?}");
    let v = &d.check_signatures(&own).unwrap()[0];
    assert_eq!((v.trust, v.standing, v.lasting), (Trust::Own, Standing::Good, false), "{:?}", v.facts);
    assert!(v.facts.iter().any(|f| f.contains("Test Office said that the certificate was not withdrawn.")), "{:?}", v.facts);
    assert!(d.questions(&own).unwrap().is_empty() && h.asked().is_empty());
    // Without a list of trusted issuers the question can be asked just as well, but the answer makes nobody trusted.
    let mut d = open(&h.sign("u", &plain(), Signing::default()));
    assert!(d.questions(&[]).unwrap().iter().all(|q| !q.trusted));
    assert_eq!(ask(&mut d, &[]), [""; 0]);
    let v = &d.check_signatures(&[]).unwrap()[0];
    assert_eq!((v.trust == Trust::Own, v.standing), (false, Standing::Good));
}

#[test]
fn a_withdrawn_certificate_is_noticed() {
    let h = House::new();
    let own = [h.own("root", true)];
    let b = h.sign("u", &plain(), Signing::default());
    let hour = chrono::Utc::now() - chrono::Duration::hours(1);
    // By the answer to a question, by the list, and further up.
    for (how, mid, root) in [(How::Issuer, Some(hour), None), (How::Issuer, None, Some(hour))] {
        h.set(how);
        h.index("mid", &[("9A", mid)]);
        h.index("root", &[("02", root)]);
        let mut d = open(&b);
        assert_eq!(ask(&mut d, &own), [""; 0]);
        let v = &d.check_signatures(&own).unwrap()[0];
        assert_eq!((v.state, v.trust, v.standing), (State::Whole, Trust::No, Standing::Withdrawn), "{:?}", v.facts);
        assert!(v.facts.iter().any(|f| f.contains("withdrew the certificate") && f.contains("Nothing proves")), "{:?}", v.facts);
    }
    // The list alone, with the number that has a zero in front.
    h.index("mid", &[("9A", Some(hour))]);
    h.index("root", &[("02", None)]);
    h.cert("u", "Ursula Sample", "mid", "0x9A", &format!("crlDistributionPoints=URI:{}/mid.crl\n", h.url));
    h.p12("u", &["mid", "root"]);
    let mut d = open(&h.sign("u", &plain(), Signing::default()));
    assert_eq!(ask(&mut d, &own), [""; 0]);
    assert_eq!(d.check_signatures(&own).unwrap()[0].standing, Standing::Withdrawn);
    assert!(h.asked().iter().any(|l| l.0 == "GET /mid.crl"));
}

#[test]
fn a_time_stamp_from_before_the_withdrawal_saves_the_signature() {
    let h = House::new();
    let own = [h.own("root", true)];
    let b = h.stamped();
    let after = chrono::Utc::now() + chrono::Duration::seconds(90);
    h.index("mid", &[("9A", Some(after))]);
    let mut d = open(&b);
    assert_eq!(ask(&mut d, &own), [""; 0]);
    let v = &d.check_signatures(&own).unwrap()[0];
    assert_eq!((v.trust, v.standing), (Trust::Own, Standing::Good), "{:?}", v.facts);
    assert!(v.facts.iter().any(|f| f.contains("shows that the signature is older than that")), "{:?}", v.facts);
    // If nobody vouches for the clock, it proves nothing.
    let only = [h.own("mid", true)];
    assert_eq!(d.check_signatures(&only).unwrap()[0].standing, Standing::Withdrawn);
}

#[test]
fn only_a_proper_answer_counts() {
    let h = House::new();
    h.top("double", "Test Office");
    let own = [h.own("mid", true)];
    let b = h.sign("u", &plain(), Signing::default());
    for (how, good) in [(How::Issuer, true), (How::Helper, true), (How::Impostor, false), (How::Double, false), (How::Damaged, false), (How::Other, false), (How::Refuses, false), (How::Partly, false), (How::Elsewhere, false)] {
        h.set(how);
        // Without the list, so that this is about the answer alone.
        let mut d = open(&b);
        let wrong = ask(&mut d, &own);
        let log = h.asked();
        let standing = d.check_signatures(&own).unwrap()[0].standing;
        // The impostor and the wrong number concern only the answer. Then the list helps.
        let list = matches!(how, How::Impostor | How::Other);
        assert_eq!((standing == Standing::Good, wrong.is_empty()), (good || list, good || list), "{how:?} {wrong:?}");
        assert_eq!(log.len(), if good { 1 } else { 2 }, "{how:?} {log:?}");
        assert!(log.iter().all(|l| !l.0.contains("elsewhere")), "{log:?}");
        if !good && !list {
            assert!(wrong[0].contains("/ocsp: ") && wrong[0].contains("/mid.crl: "), "{wrong:?}");
            let status = match how { How::Refuses => "(status 503)", How::Elsewhere => "(status 302)", _ => "answer" };
            assert!(wrong[0].contains(status), "{how:?} {wrong:?}");
        }
    }
    // Old lists do not count, however good they are.
    h.set(How::Refuses);
    let mut d = open(&b);
    assert_eq!(ask(&mut d, &own).len(), 1);
    assert_eq!(d.check_signatures(&own).unwrap()[0].standing, Standing::Unasked);
}

/// The store in the file, as lopdf sees it: certificates, lists and answers.
fn store(b: &[u8]) -> [Vec<Vec<u8>>; 3] {
    let d = Document::load_mem(b).unwrap();
    let x = d.catalog().unwrap().get(b"DSS").unwrap();
    let x = d.dereference(x).unwrap().1.as_dict().unwrap().clone();
    ["Certs", "CRLs", "OCSPs"].map(|k| match x.get(k.as_bytes()) {
        Ok(l) => d.dereference(l).unwrap().1.as_array().unwrap().iter().map(|o| { let s = d.dereference(o).unwrap().1.as_stream().unwrap(); s.decompressed_content().unwrap_or(s.content.clone()) }).collect(),
        Err(_) => vec![],
    })
}
fn pdfsig(b: &[u8], n: usize) {
    // Poppler for Windows comes without this program.
    if cfg!(windows) {
        return;
    }
    let f = dir().join("s.pdf");
    std::fs::write(&f, b).unwrap();
    let o = Command::new("pdfsig").arg("-nocert").arg(&f).output().expect("pdfsig is needed for the tests");
    std::fs::remove_dir_all(f.parent().unwrap()).unwrap();
    let p = String::from_utf8_lossy(&o.stdout).into_owned();
    assert_eq!(p.matches("Signature is Valid").count(), n, "{} {p} {}", o.status, String::from_utf8_lossy(&o.stderr));
    // It ends with an error if there is a kind that it does not know, which goes for time stamps around the whole document.
    assert!(o.status.success() || p.contains("Signature Type: unknown"), "{} {p} {}", o.status, String::from_utf8_lossy(&o.stderr));
}

/// Has OpenSSL check the time stamps around the whole document, up to the root. Returns how many there are.
fn clocks(h: &House, b: &[u8]) -> usize {
    let d = Document::load_mem(b).unwrap();
    let all: Vec<&Dictionary> = d.objects.values().filter_map(|o| o.as_dict().ok()).filter(|o| o.has_type(b"DocTimeStamp")).collect();
    for s in &all {
        let r: Vec<usize> = s.get(b"ByteRange").unwrap().as_array().unwrap().iter().map(|v| v.as_i64().unwrap() as usize).collect();
        std::fs::write(h.at.join("data"), [&b[..r[1]], &b[r[2]..r[2] + r[3]]].concat()).unwrap();
        std::fs::write(h.at.join("token"), s.get(b"Contents").unwrap().as_str().unwrap()).unwrap();
        let out = ssl(&h.at, "ts -verify -data data -in token -token_in -CAfile root.crt");
        assert!(out.contains("Verification: OK"), "{out}");
        assert_eq!(r[2] + r[3], b.len(), "it does not cover the whole file");
    }
    all.len()
}

#[test]
fn the_file_can_hold_all_proof_itself() {
    let h = House::new();
    let own = [h.own("root", true)];
    let b = h.stamped();
    let mut d = open(&b);
    let p = d.proof(&own).unwrap();
    assert_eq!((p.signatures, &p.missing[..], p.untimed.len()), (1, &["Test Clock".to_owned(), "Ursula Sample".into(), "Test Office".into()][..], 0));
    assert_eq!(ask(&mut d, &own), [""; 0]);
    let p = d.proof(&own).unwrap();
    // Four certificates, the list of the root, and one answer.
    assert_eq!((p.new, p.missing.len()), (6, 0));
    let made = h.save(&mut d, |d, f| d.add_proof(&own, f));
    assert!(made.starts_with(&b));
    pdfsig(&made, 1);
    let [certs, lists, answers] = store(&made);
    assert_eq!((certs.len(), lists.len(), answers.len()), (4, 1, 1));
    for n in ["u", "mid", "root", "tsa"] {
        assert!(certs.contains(&h.file(&format!("{n}.cer"))), "{n}");
    }
    // OpenSSL accepts what lies there.
    std::fs::write(h.at.join("l"), &lists[0]).unwrap();
    std::fs::write(h.at.join("a"), &answers[0]).unwrap();
    let out = ssl(&h.at, "crl -in l -inform DER -CAfile root.crt -noout -issuer");
    assert!(out.contains("verify OK") && out.contains("Test Root"), "{out}");
    let out = ssl(&h.at, "ocsp -issuer mid.crt -cert u.crt -respin a -CAfile root.crt -no_nonce");
    assert!(out.contains("Response verify OK") && out.contains("u.crt: good"), "{out}");
    // The entry for the signature has the digest of its contents as its name.
    {
        use sha1::Digest;
        let x = Document::load_mem(&made).unwrap();
        let sig = x.objects.values().filter_map(|o| o.as_dict().ok()).find(|o| o.has(b"ByteRange")).unwrap();
        let name: String = sha1::Sha1::digest(sig.get(b"Contents").unwrap().as_str().unwrap()).iter().map(|b| format!("{b:02X}")).collect();
        let dss = x.dereference(x.catalog().unwrap().get(b"DSS").unwrap()).unwrap().1.as_dict().unwrap();
        let vri = x.dereference(dss.get(b"VRI").unwrap()).unwrap().1.as_dict().unwrap();
        assert!(vri.has(name.as_bytes()) && vri.len() == 1, "{vri:?}");
    }
    // It is known again without anybody being asked, and nothing counts as changed.
    h.asked();
    h.set(How::Refuses);
    let mut again = open(&made);
    let v = &again.check_signatures(&own).unwrap()[0];
    assert_eq!((v.state, v.trust, v.standing, v.lasting), (State::Whole, Trust::Own, Standing::Good, true), "{:?}", v.facts);
    assert!(v.facts.iter().any(|f| f.contains("The file holds the proof")));
    assert!(again.questions(&own).unwrap().is_empty() && again.proof(&own).unwrap().new == 0);
    // A time stamp around everything.
    h.set(How::Issuer);
    let all = h.save(&mut again, |d, f| d.time_stamp(&format!("{}/tsa", h.url), f));
    assert!(all.starts_with(&made));
    h.asked();
    let mut last = open(&all);
    let v = last.check_signatures(&own).unwrap();
    assert_eq!((v.len(), v[1].stamp, v[1].state, v[1].trust, v[0].lasting, v[1].lasting), (2, true, State::Whole, Trust::Own, true, true), "{v:?}");
    assert_eq!(h.asked(), []);
    // Poppler does not know time stamps around the whole document, so OpenSSL looks at that one.
    pdfsig(&all, 1);
    assert_eq!(clocks(&h, &all), 1);
}

#[test]
fn proof_goes_into_protected_files_and_keeps_what_is_there() {
    let h = House::new();
    let own = [h.own("root", true)];
    let mut d = open(&plain());
    d.set_password(Some("read me")).unwrap();
    let locked = h.save(&mut d, |d, f| d.sign(&h.id("u"), &Signing::default(), f));
    let mut d = eng().open_bytes(locked.clone(), Some("read me")).unwrap();
    // Two rounds: first only one of the two answers.
    let q = d.questions(&own).unwrap();
    d.ask_withdrawn(&own, &q[1].id).unwrap();
    let p = d.proof(&own).unwrap();
    assert_eq!((&p.missing[..], &p.untimed[..]), (&["Ursula Sample".to_owned()][..], &["Ursula Sample".to_owned()][..]));
    let first = h.save(&mut d, |d, f| d.add_proof(&own, f));
    assert!(first.starts_with(&locked));
    assert_eq!(ask(&mut d, &own), [""; 0]);
    let second = h.save(&mut d, |d, f| d.add_proof(&own, f));
    assert!(second.starts_with(&first));
    assert!(eng().open_bytes(second.clone(), None).is_err());
    let mut d = eng().open_bytes(second, Some("read me")).unwrap();
    let v = &d.check_signatures(&own).unwrap()[0];
    assert_eq!((v.state, v.standing, v.lasting), (State::Whole, Standing::Good, false), "{:?}", v.facts);
    assert_eq!(d.questions(&own).unwrap().len(), 0);
}

#[test]
fn forged_proof_in_a_file_does_not_count() {
    let h = House::new();
    let own = [h.own("root", true)];
    let mut d = open(&h.stamped());
    assert_eq!(ask(&mut d, &own), [""; 0]);
    let made = h.save(&mut d, |d, f| d.add_proof(&own, f));
    // One bit of the answer changed, in the store of a file that is otherwise the same.
    let mut x = Document::load_mem(&made).unwrap();
    let dss = x.catalog().unwrap().get(b"DSS").unwrap().as_reference().unwrap();
    let id = x.get_dictionary(dss).unwrap().get(b"OCSPs").unwrap().as_array().unwrap()[0].as_reference().unwrap();
    let s = x.get_object_mut(id).unwrap().as_stream_mut().unwrap();
    let mut data = s.decompressed_content().unwrap_or(s.content.clone());
    let n = data.windows(10).position(|w| w == b"\x30\x0a\x06\x08\x2a\x86\x48\xce\x3d\x04").unwrap();
    data[n - 30] ^= 1;
    let (cat, at) = (x.trailer.get(b"Root").unwrap().as_reference().unwrap(), made.len());
    let mut out = made.clone();
    out.extend(format!("\n{} 0 obj\n<</Length {}>>stream\n", id.0, data.len()).bytes());
    out.extend(&data);
    let old = made.windows(9).rposition(|w| w == b"startxref").unwrap();
    let prev: usize = String::from_utf8_lossy(&made[old + 9..]).split_whitespace().next().unwrap().parse().unwrap();
    out.extend(b"\nendstream\nendobj\n");
    let xref = out.len();
    out.extend(format!("xref\n{} 1\n{:010} 00000 n \ntrailer\n<</Size {}/Root {} 0 R/Prev {prev}>>\nstartxref\n{xref}\n%%EOF\n", id.0, at + 1, x.max_id + 1, cat.0).bytes());
    let mut d = open(&out);
    let v = &d.check_signatures(&own).unwrap()[0];
    assert_eq!((v.standing, v.lasting), (Standing::Unasked, false), "{:?}", v.facts);
    assert_eq!(d.questions(&own).unwrap().iter().map(|q| &q.about[..]).collect::<Vec<_>>(), ["Ursula Sample"]);
}

#[test]
fn a_signature_with_proof_outlives_its_certificate() {
    let mut life = 15;
    loop {
        let h = House::new();
        let own = [h.own("root", true)];
        std::fs::write(h.at.join("u.ext"), format!("basicConstraints=CA:FALSE\ncrlDistributionPoints=URI:{}/mid.crl\n", h.url)).unwrap();
        let end = chrono::Utc::now().timestamp() + life;
        let to = chrono::DateTime::from_timestamp(end, 0).unwrap().format("%y%m%d%H%M%SZ");
        let o = Command::new(program()).current_dir(&h.at).args(format!("ca -batch -notext -config mid.ca -in u.csr -cert mid.crt -keyfile mid.key -extfile u.ext -enddate {to} -out u.crt").split(' ')).output().unwrap();
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        h.der("u");
        h.p12("u", &["mid", "root"]);
        let made = (|| -> anyhow::Result<_> {
            let f = h.at.join("short.pdf");
            open(&plain()).sign(&h.id("u"), &Signing::default(), &f)?;
            let bare = std::fs::read(&f)?;
            let mut d = open(&plain());
            d.sign(&h.id("u"), &Signing { stamp: Some(format!("{}/tsa", h.url)), ..Default::default() }, &f)?;
            let wrong = ask(&mut d, &own);
            anyhow::ensure!(wrong.is_empty(), "{wrong:?}");
            d.add_proof(&own, &f)?;
            Ok((bare, std::fs::read(&f)?))
        })();
        // On a busy computer the certificate can expire before all this is done.
        if chrono::Utc::now().timestamp() >= end - 1 {
            assert!(life < 200, "{:?}", made.err());
            life *= 2;
            continue;
        }
        let (bare, full) = made.unwrap();
        while chrono::Utc::now().timestamp() <= end + 1 {
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        let v = check(&bare, &own);
        assert_eq!((v.state, v.trust, v.lasting), (State::Whole, Trust::No, false), "{:?}", v.facts);
        assert!(v.facts.iter().any(|f| f.contains("Nothing proves that the signature is older")), "{:?}", v.facts);
        assert!(open(&bare).questions(&own).unwrap().iter().any(|q| q.why.contains("expired")));
        let v = check(&full, &own);
        assert_eq!((v.state, v.trust, v.standing, v.lasting), (State::Whole, Trust::Own, Standing::Good, true), "{:?}", v.facts);
        return;
    }
}

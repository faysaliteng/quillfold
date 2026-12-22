//! All services are played by a small server on this computer. No real one is ever asked.
use super::net::{fields, host, Ask};
use super::*;
use base64::{prelude::BASE64_URL_SAFE_NO_PAD, Engine as _};
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};

#[derive(Clone, Debug, Default)]
pub struct Req {
    pub method: String,
    /// The host and the path that would have been asked.
    pub path: String,
    pub query: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}
impl Req {
    pub fn header(&self, k: &str) -> &str {
        self.headers.iter().find(|h| h.0 == k).map_or("", |h| &h.1)
    }
    pub fn field(&self, k: &str) -> String {
        fields(&self.query).into_iter().chain(fields(&String::from_utf8_lossy(&self.body))).find(|f| f.0 == k).map(|f| f.1).unwrap_or_default()
    }
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_default()
    }
    /// The part of the file that this request brings, and its place: from, to, all.
    pub fn range(&self) -> (usize, usize, usize) {
        let n = self.header("content-range").trim_start_matches("bytes ").split(['-', '/']).map(|n| n.parse().unwrap()).collect::<Vec<_>>();
        (n[0], n[1], n[2])
    }
}
#[derive(Default)]
pub struct Resp {
    pub status: u16,
    pub headers: Vec<(&'static str, String)>,
    pub body: Vec<u8>,
    /// The connection breaks after so many bytes of the body.
    pub cut: Option<usize>,
    pub wait: u64,
}
pub fn say(status: u16, v: Value) -> Resp {
    Resp { status, body: v.to_string().into_bytes(), ..Default::default() }
}
pub fn head(mut r: Resp, k: &'static str, v: impl ToString) -> Resp {
    r.headers.push((k, v.to_string()));
    r
}

pub struct Fake {
    pub base: String,
    pub seen: Arc<Mutex<Vec<Req>>>,
}
impl Fake {
    pub fn new(f: impl Fn(&Req) -> Resp + Send + Sync + 'static) -> Fake {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://127.0.0.1:{}", l.local_addr().unwrap().port());
        let (seen, f) = (Arc::<Mutex<Vec<Req>>>::default(), Arc::new(f));
        let log = seen.clone();
        std::thread::spawn(move || {
            for s in l.incoming().flatten() {
                let (f, log) = (f.clone(), log.clone());
                std::thread::spawn(move || drop(one(s, &*f, &log)));
            }
        });
        Fake { base, seen }
    }
    pub fn cloud(&self) -> Cloud {
        let mut net = Net::default();
        net.test = Some(self.base.clone());
        let base = self.base.clone();
        let browser = move |url: &str| {
            let at = format!("{base}/{}", url.strip_prefix("https://").unwrap());
            std::thread::spawn(move || visit(&at));
            Ok(())
        };
        Cloud { net, browser: Box::new(browser), ..Default::default() }
    }
    pub fn paths(&self) -> Vec<String> {
        self.seen.lock().unwrap().iter().map(|r| format!("{} {}", r.method, r.path)).collect()
    }
}
/// Plays the browser: goes to a page and follows it back to the listener.
fn visit(at: &str) -> Option<String> {
    let agent: ureq::Agent = ureq::Agent::config_builder().max_redirects(0).max_redirects_will_error(false).http_status_as_error(false).build().into();
    let r = agent.get(at).call().ok()?;
    let to = r.headers().get("Location")?.to_str().ok()?.replace("//localhost:", "//127.0.0.1:");
    agent.get(&to).call().ok()?.body_mut().read_to_string().ok()
}
fn one(mut s: TcpStream, f: &dyn Fn(&Req) -> Resp, log: &Mutex<Vec<Req>>) -> std::io::Result<()> {
    let (mut all, mut buf) = (vec![], vec![0; 1 << 16]);
    let end = loop {
        if let Some(i) = all.windows(4).position(|w| w == b"\r\n\r\n") {
            break i + 4;
        }
        let n = s.read(&mut buf)?;
        if n == 0 {
            return Ok(());
        }
        all.extend_from_slice(&buf[..n]);
    };
    let text = String::from_utf8_lossy(&all[..end]).to_string();
    let mut lines = text.split("\r\n");
    let mut first = lines.next().unwrap().split(' ');
    let (method, target) = (first.next().unwrap().to_string(), first.next().unwrap());
    let headers = lines.filter_map(|l| l.split_once(':')).map(|(k, v)| (k.to_lowercase(), v.trim().to_string())).collect::<Vec<_>>();
    let (path, query) = target.split_once('?').unwrap_or((target, ""));
    let mut r = Req { method, path: path[1..].into(), query: query.into(), headers, body: all[end..].to_vec() };
    let len = r.header("content-length").parse().unwrap_or(0);
    while r.body.len() < len {
        let n = s.read(&mut buf)?;
        if n == 0 {
            return Ok(());
        }
        r.body.extend_from_slice(&buf[..n]);
    }
    log.lock().unwrap().push(r.clone());
    let a = f(&r);
    std::thread::sleep(Duration::from_millis(a.wait));
    let mut h = format!("HTTP/1.1 {} X\r\nContent-Length: {}\r\nConnection: close\r\n", a.status, a.body.len());
    a.headers.iter().for_each(|(k, v)| h += &format!("{k}: {v}\r\n"));
    s.write_all(format!("{h}\r\n").as_bytes())?;
    s.write_all(&a.body[..a.cut.unwrap_or(a.body.len())])?;
    s.flush()
}

pub fn job() -> Arc<Job> {
    Arc::default()
}
/// An identity token, as Microsoft sends it.
fn card(v: Value) -> String {
    format!("e30.{}.x", BASE64_URL_SAFE_NO_PAD.encode(v.to_string()))
}
/// A service that lets everybody in.
fn login(r: &Req) -> Option<Resp> {
    if r.path.ends_with("/authorize") {
        return Some(head(say(302, json!(null)), "Location", format!("{}/?code=CODE-1&state={}", r.field("redirect_uri"), r.field("state"))));
    }
    r.path.ends_with("/token").then(|| {
        let n = if r.field("grant_type") == "refresh_token" { r.field("refresh_token").trim_start_matches("REFRESH-").parse::<u32>().unwrap() + 1 } else { 1 };
        say(200, json!({ "access_token": format!("ACCESS-{n}"), "refresh_token": format!("REFRESH-{n}"), "expires_in": 3600, "scope": "openid Files.ReadWrite", "id_token": card(json!({ "oid": "1", "tid": "2", "preferred_username": "omar@example.org" })) }))
    })
}
/// Connects one account and returns its id.
fn connected(c: &Cloud, name: &str) -> String {
    let s = service(name).unwrap();
    c.set_up(s.app, "test-client", s.drive.door().secret.then_some("from-the-form")).unwrap();
    c.connect(s, &job(), &[]).unwrap()["account"].as_str().unwrap().into()
}
fn client<'a>(cloud: &'a Cloud, account: &'a str, job: &'a Arc<Job>) -> Client<'a> {
    let s = service(&cloud.account(account).unwrap().service).unwrap();
    Client { cloud, account, hosts: s.drive.hosts(), job }
}

// ---- Signing in

#[test]
fn signing_in_proves_who_asked() {
    let f = Fake::new(|r| login(r).unwrap());
    let c = f.cloud();
    let id = connected(&c, "onedrive");
    let seen = f.seen.lock().unwrap().clone();
    let (page, token) = (&seen[0], &seen[1]);
    assert_eq!(page.path, "login.microsoftonline.com/common/oauth2/v2.0/authorize");
    assert_eq!((page.field("response_type"), page.field("code_challenge_method")), ("code".into(), "S256".into()));
    assert_eq!(BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(token.field("code_verifier"))), page.field("code_challenge"));
    assert!(token.field("code_verifier").len() >= 43 && page.field("state").len() >= 43);
    assert!(!page.query.contains(&token.field("code_verifier")));
    assert_eq!((token.field("redirect_uri"), token.field("code"), token.field("client_secret")), (page.field("redirect_uri"), "CODE-1".into(), String::new()));
    assert!(page.field("redirect_uri").starts_with("http://localhost:"));
    let s = c.state().unwrap();
    assert_eq!((s["accounts"][0]["name"].as_str(), s["accounts"][0]["asleep"].as_bool()), (Some("omar@example.org"), Some(false)));
    // The same person again does not make a second connection.
    assert_eq!(connected(&c, "onedrive"), id);
    assert_eq!(c.state().unwrap()["accounts"].as_array().unwrap().len(), 1);
    assert!(c.disconnect(&id).is_ok() && c.state().unwrap()["accounts"].as_array().unwrap().is_empty());
}
#[test]
fn a_refused_or_forged_answer_connects_nothing() {
    for (answer, says) in [
        ("error=access_denied&state=STATE", "permission was not given"),
        ("code=CODE-9&state=somebody-elses", "does not belong to this sign-in"),
        ("code=CODE-9", "does not belong to this sign-in"),
        ("error=access_denied&state=x", "does not belong to this sign-in"),
        ("state=STATE", "sent no permission"),
    ] {
        let f = Fake::new(move |r| match r.path.ends_with("/authorize") {
            true => head(say(302, json!(null)), "Location", format!("{}/?{}", r.field("redirect_uri"), answer.replace("STATE", &r.field("state")))),
            false => login(r).unwrap(),
        });
        let c = f.cloud();
        c.set_up("microsoft", "test-client", None).unwrap();
        let e = c.connect(service("onedrive").unwrap(), &job(), &[]).unwrap_err().to_string();
        assert!(e.contains(says), "{answer}: {e}");
        assert_eq!(f.seen.lock().unwrap().len(), 1, "{answer}: no token may be asked for");
        assert!(c.state().unwrap()["accounts"].as_array().unwrap().is_empty());
    }
}
#[test]
fn the_listener_takes_one_answer_and_closes() {
    let f = Fake::new(|r| login(r).unwrap());
    let mut c = f.cloud();
    let (tx, rx) = std::sync::mpsc::channel();
    c.browser = Box::new(move |url| {
        let q = fields(url.split_once('?').unwrap().1);
        let get = |k: &str| q.iter().find(|f| f.0 == k).unwrap().1.clone();
        let (back, state) = (get("redirect_uri").replace("localhost", "127.0.0.1"), get("state"));
        let tx = tx.clone();
        std::thread::spawn(move || {
            let agent: ureq::Agent = ureq::Agent::config_builder().http_status_as_error(false).build().into();
            // A connection that says nothing, a request for something else, and one under another name.
            let _quiet = TcpStream::connect(back.trim_start_matches("http://")).unwrap();
            assert_eq!(agent.get(&format!("{back}/favicon.ico")).call().unwrap().status(), 404);
            assert_eq!(agent.get(&format!("{back}/?code=x&state={state}")).header("Host", "evil.example").call().unwrap().status(), 403);
            let first = agent.get(&format!("{back}/?code=CODE-1&state={state}")).call().unwrap();
            assert_eq!(first.status(), 200);
            std::thread::sleep(Duration::from_millis(100));
            tx.send(agent.get(&format!("{back}/?code=CODE-2&state={state}")).call().is_err()).unwrap();
        });
        Ok(())
    });
    connected(&c, "onedrive");
    assert!(rx.recv_timeout(Duration::from_secs(5)).unwrap(), "a second answer must find nobody");
    assert_eq!(f.seen.lock().unwrap()[0].field("code"), "CODE-1");
}
#[test]
fn waiting_for_the_browser_can_be_stopped_and_ends_by_itself() {
    let f = Fake::new(|r| login(r).unwrap());
    let mut c = f.cloud();
    c.browser = Box::new(|_| Ok(()));
    c.set_up("microsoft", "test-client", None).unwrap();
    let j = job();
    let stop = j.clone();
    std::thread::spawn(move || (std::thread::sleep(Duration::from_millis(100)), stop.stop()));
    let t = Instant::now();
    assert_eq!(c.connect(service("onedrive").unwrap(), &j, &[]).unwrap_err().to_string(), "Stopped.");
    assert!(t.elapsed() < Duration::from_secs(1));
    assert!(c.connect(service("onedrive").unwrap(), &job(), &[]).unwrap_err().to_string().contains("stopped waiting"));
}
#[test]
fn without_a_client_id_nothing_goes_online() {
    let f = Fake::new(|r| login(r).unwrap());
    let c = f.cloud();
    assert!(c.connect(service("onedrive").unwrap(), &job(), &[]).unwrap_err().to_string().contains("needs setting up"));
    assert!(c.set_up("microsoft", "two words", None).is_err());
    c.state().unwrap();
    assert!(f.paths().is_empty());
}

// ---- Permissions

#[test]
fn a_permission_that_ran_out_is_renewed_and_the_new_token_is_kept() {
    let f = Fake::new(|r| login(r).unwrap_or_else(|| match r.header("authorization") {
        "Bearer ACCESS-1" => say(401, json!({})),
        _ => say(200, json!({ "id": "D" })),
    }));
    let c = f.cloud();
    let id = connected(&c, "onedrive");
    let j = job();
    assert!(client(&c, &id, &j).ask(|| Ask::get("https://graph.microsoft.com/v1.0/me/drive")).unwrap().ok());
    assert_eq!(c.account(&id).unwrap().refresh.as_deref(), Some("REFRESH-2"));
    assert!(client(&c, &id, &j).ask(|| Ask::get("https://graph.microsoft.com/v1.0/me/drive")).unwrap().ok());
    assert_eq!(f.paths().iter().filter(|p| p.ends_with("/token")).count(), 2);
}
#[test]
fn a_withdrawn_permission_asks_to_sign_in_again() {
    let f = Fake::new(|r| match r.field("grant_type") == "refresh_token" {
        true => say(400, json!({ "error": "invalid_grant", "error_description": "about REFRESH-1" })),
        false => login(r).unwrap_or_else(|| say(401, json!({}))),
    });
    let c = f.cloud();
    let id = connected(&c, "onedrive");
    let j = job();
    let e = service("onedrive").unwrap().drive.list(&client(&c, &id, &j), None, None).err().unwrap();
    assert_eq!(e, Trouble::SignIn);
    assert_eq!(c.state().unwrap()["accounts"][0]["asleep"], true);
    // Signing in again wakes the same connection.
    assert_eq!(connected(&c, "onedrive"), id);
    assert_eq!(c.state().unwrap()["accounts"][0]["asleep"], false);
}
#[test]
fn no_connection_keeps_the_sign_in() {
    let f = Fake::new(|r| login(r).unwrap());
    let mut c = f.cloud();
    let id = connected(&c, "onedrive");
    // Nobody listens there.
    c.net.test = Some("http://127.0.0.1:9".into());
    c.passes.lock().unwrap().clear();
    let j = job();
    assert_eq!(service("onedrive").unwrap().drive.list(&client(&c, &id, &j), None, None).err().unwrap(), Trouble::Offline);
    assert_eq!(c.account(&id).unwrap().refresh.as_deref(), Some("REFRESH-1"));
}
#[test]
fn a_permission_never_goes_to_another_host() {
    let f = Fake::new(|r| {
        login(r).unwrap_or_else(|| match r.path.as_str() {
            "graph.microsoft.com/v1.0/x" => head(say(302, json!(null)), "Location", "https://files.example/x"),
            "graph.microsoft.com/v1.0/y" => head(say(302, json!(null)), "Location", "http://files.example/x"),
            _ => say(200, json!({})),
        })
    });
    let c = f.cloud();
    let id = connected(&c, "onedrive");
    let j = job();
    let c = client(&c, &id, &j);
    assert!(c.ask(|| Ask::get("https://graph.microsoft.com/v1.0/x")).unwrap().ok());
    assert!(c.ask(|| Ask::get("https://graph.microsoft.com/v1.0/y")).is_err(), "a way without https is not taken");
    let seen = f.seen.lock().unwrap().clone();
    assert!(seen.iter().any(|r| r.path == "files.example/x" && r.header("authorization").is_empty()));
    assert_eq!(seen.iter().filter(|r| r.path == "files.example/x").count(), 1);
    // An address for the next page that somebody has slipped in.
    let n = seen.len();
    for url in ["https://evil.example/next", "https://graph.microsoft.com.evil.example/", "https://graph.microsoft.com@evil.example/", "http://graph.microsoft.com/v1.0/"] {
        assert!(c.ask(|| Ask::get(url)).is_err(), "{url}");
        assert!(service("onedrive").unwrap().drive.list(&c, Some("D|1"), Some(url)).is_err());
    }
    assert_eq!(f.seen.lock().unwrap().len(), n);
    assert_eq!(host("https://a.example:1/x"), Some("a.example:1"));
}

// ---- Requests

#[test]
fn a_busy_service_is_given_time() {
    let n = Arc::new(Mutex::new(0));
    let f = Fake::new(move |r| {
        let mut n = n.lock().unwrap();
        *n += 1;
        match (r.path.as_str(), *n) {
            ("a.example/long", _) => head(say(429, json!({})), "Retry-After", 600),
            (_, 1) => head(say(429, json!({})), "Retry-After", 1),
            (_, 2) => say(503, json!({})),
            _ => say(200, json!({ "ok": 1 })),
        }
    });
    let c = f.cloud();
    let t = Instant::now();
    assert_eq!(c.net.ask(Ask::get("https://a.example/x"), &job()).unwrap().json()["ok"], 1);
    assert!(t.elapsed() >= Duration::from_secs(1));
    assert_eq!(c.net.ask(Ask::get("https://a.example/long"), &job()).err().unwrap(), Trouble::Busy(10));
    // Something that must not happen twice is not asked for twice after a fault.
    let f = Fake::new(|_| say(503, json!({})));
    assert_eq!(f.cloud().net.ask(Ask::post("https://a.example/x"), &job()).unwrap().status, 503);
    assert_eq!(f.paths().len(), 1);
}
#[test]
fn a_download_goes_on_where_it_broke() {
    let data = Arc::new((0..300_000u32).map(|i| (i * 7) as u8).collect::<Vec<_>>());
    let d = data.clone();
    let f = Fake::new(move |r| {
        let from = r.header("range").trim_start_matches("bytes=").trim_end_matches('-').parse::<usize>().unwrap_or(0);
        let status = if from > 0 { 206 } else { 200 };
        let a = Resp { status, body: d[from..].to_vec(), cut: (from < 200_000).then_some(100_000), ..Default::default() };
        head(a, "Content-Range", format!("bytes {from}-{}/{}", d.len() - 1, d.len()))
    });
    let c = f.cloud();
    let j = job();
    assert_eq!(c.net.file(&j, || Ok(Ask::get("https://a.example/f"))).unwrap(), *data);
    assert!(f.paths().len() >= 3);
    assert_eq!(j.done.load(SeqCst), data.len() as u64);
    // Nothing more ever comes: it gives up.
    let f = Fake::new(|_| Resp { status: 200, body: vec![1; 100], cut: Some(0), ..Default::default() });
    assert_eq!(f.cloud().net.file(&job(), || Ok(Ask::get("https://a.example/f"))).unwrap_err(), Trouble::Offline);
}
#[test]
fn stopping_does_not_wait_for_a_slow_server() {
    let f = Fake::new(|_| Resp { status: 200, wait: 4000, ..Default::default() });
    let j = job();
    let stop = j.clone();
    std::thread::spawn(move || (std::thread::sleep(Duration::from_millis(100)), stop.stop()));
    let t = Instant::now();
    assert_eq!(f.cloud().net.ask(Ask::get("https://a.example/x"), &j).err().unwrap(), Trouble::Stopped);
    assert!(t.elapsed() < Duration::from_secs(1));
}
#[test]
fn names_fit_every_system() {
    for (from, to) in [
        ("Rechnung.pdf", "Rechnung.pdf"),
        ("চুক্তি ২০২৬.pdf", "চুক্তি ২০২৬.pdf"),
        ("a/b\\c:d*e?.pdf", "a_b_c_d_e_.pdf"),
        ("CON.pdf", "_CON.pdf"),
        ("com1.x.PDF", "_com1.x.PDF"),
        ("console.pdf", "console.pdf"),
        ("trailing. .pdf", "trailing. .pdf"),
        ("dots...", "dots.pdf"),
        ("../../etc/passwd", ".._.._etc_passwd.pdf"),
        ("..", "_.pdf"),
        ("", "_.pdf"),
        ("a\u{0}b\n.pdf", "a_b_.pdf"),
        ("é", "é.pdf"),
    ] {
        assert_eq!(tidy(from), to, "{from:?}");
    }
    assert!(tidy(&"ক".repeat(500)).len() < 210);
    assert_eq!((numbered("a.pdf", 1), numbered("a.pdf", 3)), ("a.pdf".into(), "a 3.pdf".into()));
}

// ---- Microsoft

/// A drive with one file, as Microsoft Graph answers for it.
struct Store {
    data: Vec<u8>,
    version: u32,
    by: &'static str,
    /// What has arrived of the file that is being sent.
    part: Vec<u8>,
    open: bool,
    made: Option<(String, Vec<u8>)>,
    /// What goes wrong: the name of the fault, and how often.
    fault: (&'static str, u32),
}
impl Store {
    fn new(fault: &'static str, times: u32) -> Arc<Mutex<Store>> {
        Arc::new(Mutex::new(Store { data: b"%PDF old".to_vec(), version: 1, by: "Omar Sample", part: vec![], open: false, made: None, fault: (fault, times) }))
    }
    fn trips(&mut self, name: &str) -> bool {
        let yes = self.fault.0 == name && self.fault.1 > 0;
        self.fault.1 -= yes as u32;
        yes
    }
    fn item(&self) -> Value {
        json!({ "id": "F!1", "name": "Contract.pdf", "size": self.data.len(), "file": { "hashes": { "quickXorHash": graph::hash(&self.data) } }, "cTag": format!("c{}", self.version), "lastModifiedDateTime": "2026-12-22T10:00:00Z", "lastModifiedBy": { "user": { "displayName": self.by } }, "parentReference": { "driveId": "D 1", "id": "P" } })
    }
    fn put(&mut self, by: &'static str, data: Vec<u8>) {
        (self.data, self.by) = (data, by);
        self.version += 1;
    }
}
fn graph_error(status: u16, code: &str) -> Resp {
    say(status, json!({ "error": { "code": code, "message": "about it" } }))
}
fn graph_fake(s: Arc<Mutex<Store>>) -> Fake {
    Fake::new(move |r| {
        if let Some(a) = login(r) {
            return a;
        }
        let mut s = s.lock().unwrap();
        let (m, p) = (r.method.as_str(), r.path.trim_start_matches("graph.microsoft.com/v1.0/"));
        if p.starts_with("up.example/") {
            assert!(r.header("authorization").is_empty(), "the address is the permission");
            if !s.open {
                return graph_error(404, "itemNotFound");
            }
            return match m {
                "GET" => say(200, json!({ "nextExpectedRanges": [format!("{}-", s.part.len())] })),
                "DELETE" => {
                    s.open = false;
                    say(204, json!(null))
                }
                _ => {
                    let (from, to, all) = r.range();
                    if s.trips("break") {
                        // Half of it arrives, and then there is nothing but a fault.
                        s.part.truncate(from);
                        let half = r.body.len() / 2;
                        s.part.extend(&r.body[..half]);
                        return say(502, json!({}));
                    }
                    if s.trips("full") {
                        return graph_error(507, "quotaLimitReached");
                    }
                    if s.trips("gone") {
                        s.open = false;
                        return graph_error(404, "itemNotFound");
                    }
                    if from != s.part.len() || to - from + 1 != r.body.len() || (to + 1 != all && r.body.len() % 327_680 != 0) {
                        return graph_error(416, "invalidRange");
                    }
                    s.part.extend(&r.body);
                    if s.trips("meanwhile") {
                        s.put("Rita Sample", b"%PDF hers".to_vec());
                    }
                    if s.part.len() < all {
                        return say(202, json!({ "nextExpectedRanges": [format!("{}-", s.part.len())] }));
                    }
                    s.open = false;
                    let data = std::mem::take(&mut s.part);
                    let v = match &s.made {
                        Some((name, _)) => {
                            let v = json!({ "id": "F!2", "name": name, "size": data.len(), "cTag": "n1", "parentReference": { "driveId": "D 1", "id": "P" } });
                            s.made = Some((name.clone(), data));
                            v
                        }
                        None => {
                            s.put("Omar Sample", data);
                            s.item()
                        }
                    };
                    let a = say(if s.made.is_some() { 201 } else { 200 }, v);
                    // The file is there, but the answer never comes back.
                    Resp { cut: s.trips("answer").then_some(0), status: if s.fault.0 == "answer" { 502 } else { a.status }, ..a }
                }
            };
        }
        assert!(p == "down.example/f" || r.header("authorization").starts_with("Bearer ACCESS-"), "{m} {p}");
        match (m, p) {
            ("GET", "me/drive") => say(200, json!({ "id": "D 1" })),
            ("GET", "drives/D%201/root") => say(200, json!({ "id": "ROOT" })),
            ("GET", "drives/D%201/items/ROOT/children") => match r.field("page").as_str() {
                "2" => say(200, json!({ "value": [{ "id": "4", "name": "a:b?.pdf", "file": {}, "parentReference": { "driveId": "D 1" } }] })),
                _ => say(200, json!({ "@odata.nextLink": "https://graph.microsoft.com/v1.0/drives/D%201/items/ROOT/children?page=2", "value": [
                    { "id": "1", "name": "চুক্তি", "folder": {}, "parentReference": { "driveId": "D 1" } },
                    { "id": "2", "name": "Same.pdf", "file": {}, "parentReference": { "driveId": "D 1" } },
                    { "id": "3", "name": "Same.pdf", "file": {}, "parentReference": { "driveId": "D 1" } },
                    { "id": "5", "name": "Photo.jpg", "file": {}, "parentReference": { "driveId": "D 1" } },
                    { "id": "6", "name": "Notebook", "package": { "type": "oneNote" }, "folder": {} },
                    { "id": "x", "name": "Shared.pdf", "remoteItem": { "id": "R!9", "file": {}, "size": 5, "parentReference": { "driveId": "OTHER" } } } ] })),
            },
            ("GET", "drives/D%201/items/F%211") => say(200, s.item()),
            ("GET", "drives/D%201/items/F%211/content") => head(say(302, json!(null)), "Location", "https://down.example/f?tempauth=SIGNED"),
            ("POST", "drives/D%201/items/F%211/createUploadSession") => {
                if s.trips("denied") {
                    return graph_error(403, "accessDenied");
                }
                if s.trips("locked") {
                    return graph_error(423, "resourceLocked");
                }
                if r.header("if-match") != format!("c{}", s.version) {
                    return graph_error(412, "preconditionFailed");
                }
                (s.open, s.part) = (true, vec![]);
                say(200, json!({ "uploadUrl": "https://up.example/1?tempauth=SIGNED" }))
            }
            ("POST", p) if p.starts_with("drives/D%201/items/P:/") => {
                assert_eq!(r.json()["item"]["@microsoft.graph.conflictBehavior"], "fail");
                let name = fields(p.trim_start_matches("drives/D%201/items/P:/").trim_end_matches(":/createUploadSession"))[0].0.clone();
                if name == "Contract.pdf" {
                    return graph_error(409, "nameAlreadyExists");
                }
                (s.open, s.part, s.made) = (true, vec![], Some((name, vec![])));
                say(200, json!({ "uploadUrl": "https://up.example/1?tempauth=SIGNED" }))
            }
            _ => match r.path.as_str() {
                "down.example/f" => {
                    assert!(r.header("authorization").is_empty());
                    Resp { status: 200, body: s.data.clone(), ..Default::default() }
                }
                _ => panic!("nobody asks for {m} {p}"),
            },
        }
    })
}
/// Longer than one piece.
fn big(n: u8) -> Arc<Vec<u8>> {
    Arc::new((0..6_000_000u32).map(|i| (i / 3) as u8 ^ n).collect())
}
const FILE: &str = "D 1|F!1";

#[test]
fn onedrive_lists_every_page_and_only_what_can_be_opened() {
    let f = graph_fake(Store::new("", 0));
    let (c, j) = (f.cloud(), job());
    let id = connected(&c, "onedrive");
    let (c, d) = (client(&c, &id, &j), service("onedrive").unwrap().drive);
    let one = d.list(&c, None, None).unwrap();
    let names = |l: &drive::Listing| l.items.iter().map(|i| i.name.clone()).collect::<Vec<_>>();
    assert_eq!(names(&one), ["চুক্তি", "Same.pdf", "Same.pdf", "Shared.pdf"]);
    assert_eq!((one.others, one.here.as_deref()), (1, Some("D 1|ROOT")));
    assert!(one.items[0].folder && one.items[1].id != one.items[2].id);
    assert_eq!(one.items[3].id, "OTHER|R!9");
    let two = d.list(&c, one.here.as_deref(), one.next.as_deref()).unwrap();
    assert_eq!((names(&two), two.next), (vec!["a:b?.pdf".to_string()], None));
}
#[test]
fn onedrive_saves_back_in_pieces_and_survives_breaks() {
    for (fault, times) in [("", 0), ("break", 1), ("break", 3), ("gone", 1), ("answer", 1)] {
        let s = Store::new(fault, times);
        let f = graph_fake(s.clone());
        let (c, j) = (f.cloud(), job());
        let id = connected(&c, "onedrive");
        let (c, d) = (client(&c, &id, &j), service("onedrive").unwrap().drive);
        let i = d.look(&c, FILE).unwrap();
        assert_eq!(d.fetch(&c, &i).unwrap(), b"%PDF old");
        let (now, _) = d.replace(&c, FILE, &i.version, &big(1)).unwrap_or_else(|e| panic!("{fault}: {e:?}"));
        assert_eq!((now.version.as_str(), s.lock().unwrap().data == *big(1)), ("c2", true), "{fault}");
        // With the new version it goes on.
        assert!(d.replace(&c, FILE, &now.version, &Arc::new(b"%PDF small".to_vec())).is_ok(), "{fault}");
        assert_eq!(s.lock().unwrap().data, b"%PDF small");
    }
}
#[test]
fn onedrive_never_replaces_what_somebody_else_has_saved() {
    // Changed before, and changed while the pieces were on their way.
    for fault in ["", "meanwhile"] {
        let s = Store::new(fault, 1);
        let f = graph_fake(s.clone());
        let (c, j) = (f.cloud(), job());
        let id = connected(&c, "onedrive");
        let (c, d) = (client(&c, &id, &j), service("onedrive").unwrap().drive);
        if fault.is_empty() {
            s.lock().unwrap().put("Rita Sample", b"%PDF hers".to_vec());
        }
        let e = d.replace(&c, FILE, "c1", &big(2)).unwrap_err();
        assert_eq!(e, Trouble::Changed { by: "Rita Sample".into(), when: "2026-12-22T10:00:00Z".into(), version: "c2".into() }, "{fault}");
        assert_eq!(s.lock().unwrap().data, b"%PDF hers");
        assert!(!s.lock().unwrap().open, "nothing is left lying about");
        // Only once the person has said so.
        assert!(d.replace(&c, FILE, "c2", &big(2)).is_ok());
    }
}
#[test]
fn onedrive_says_why_it_cannot_save() {
    for (fault, want) in [("full", Trouble::Full), ("denied", Trouble::Denied), ("locked", Trouble::Locked(String::new())), ("break", Trouble::Offline)] {
        let s = Store::new(fault, 99);
        let f = graph_fake(s.clone());
        let (c, j) = (f.cloud(), job());
        let id = connected(&c, "onedrive");
        let (c, d) = (client(&c, &id, &j), service("onedrive").unwrap().drive);
        assert_eq!(d.replace(&c, FILE, "c1", &big(3)).unwrap_err(), want);
        assert_eq!(s.lock().unwrap().data, b"%PDF old");
    }
}
#[test]
fn onedrive_makes_a_new_file_and_never_takes_a_used_name() {
    let s = Store::new("", 0);
    let f = graph_fake(s.clone());
    let (cloud, j) = (f.cloud(), job());
    let id = connected(&cloud, "onedrive");
    let (c, d) = (client(&cloud, &id, &j), service("onedrive").unwrap().drive);
    let data = Arc::new(b"%PDF new".to_vec());
    assert_eq!(d.create(&c, "D 1|P", "Contract.pdf", &data).unwrap_err(), Trouble::Taken);
    assert_eq!(d.create(&c, "D 1|P", "চুক্তি #1 & 100%.pdf", &data).unwrap().id, "D 1|F!2");
    assert_eq!(s.lock().unwrap().made.clone().unwrap(), ("চুক্তি #1 & 100%.pdf".to_string(), data.to_vec()));
    assert_eq!(cloud.new_file(d, &c, "D 1|P", "Contract.pdf", &data, true).unwrap().name, "Contract 2.pdf");
}
#[test]
fn stopping_leaves_the_old_file() {
    let s = Store::new("", 0);
    let f = graph_fake(s.clone());
    let (c, j) = (f.cloud(), job());
    let id = connected(&c, "onedrive");
    let (c, d) = (client(&c, &id, &j), service("onedrive").unwrap().drive);
    let watch = j.clone();
    std::thread::spawn(move || {
        while watch.done.load(SeqCst) < 1_000_000 {
            std::thread::sleep(Duration::from_millis(1));
        }
        watch.stop();
    });
    assert_eq!(d.replace(&c, FILE, "c1", &Arc::new(vec![7; 60_000_000])).unwrap_err(), Trouble::Stopped);
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(s.lock().unwrap().data, b"%PDF old");
}
#[test]
fn the_checksum_of_microsoft() {
    // One byte lands at the start, the length goes into the last eight bytes.
    let of = |d: &[u8]| base64::prelude::BASE64_STANDARD.decode(graph::hash(d)).unwrap();
    assert_eq!(of(b""), [0; 20]);
    let mut one = [0u8; 20];
    (one[0], one[12]) = (0x61, 1);
    assert_eq!(of(b"a"), one);
    // The second byte begins at bit 11.
    let mut two = [0u8; 20];
    (two[0], two[1], two[2], two[12]) = (0x61, (0x62u16 << 3) as u8, (0x62u16 << 3 >> 8) as u8, 2);
    assert_eq!(of(b"ab"), two);
}

// ---- The whole way, with a document that is open in the editor

fn told(w: &Worker, cmd: &str, a: Value) -> Result<Value, String> {
    let (tx, rx) = std::sync::mpsc::channel();
    w.send(cmd.into(), a, move |r| drop(tx.send(r)));
    match rx.recv().unwrap()? {
        Reply::Json(v) => Ok(v),
        Reply::Bytes(_) => Ok(Value::Null),
    }
}
#[test]
fn a_document_from_the_cloud_stays_open_and_unsaved_until_it_has_arrived() {
    let pdf = b"%PDF-1.4\n1 0 obj<</Type/Catalog/Pages 2 0 R>>endobj 2 0 obj<</Type/Pages/Kids[3 0 R]/Count 1>>endobj 3 0 obj<</Type/Page/Parent 2 0 R/MediaBox[0 0 300 300]>>endobj\ntrailer<</Root 1 0 R>>\n%%EOF".to_vec();
    let s = Store::new("", 0);
    s.lock().unwrap().data = pdf;
    let f = graph_fake(s.clone());
    let w = Worker::with(crate::pdfium_path(), Arc::new(f.cloud()));
    told(&w, "cloud_setup", json!({ "app": "microsoft", "client": "test-client" })).unwrap();
    let account = told(&w, "cloud_connect", json!({ "service": "onedrive", "job": "a" })).unwrap()["account"].clone();
    let got = told(&w, "cloud_fetch", json!({ "account": account, "id": FILE, "job": "b" })).unwrap();
    let open = told(&w, "cloud_open", json!({ "ticket": got["ticket"] })).unwrap();
    assert_eq!((open["name"].as_str(), open["path"].clone(), open["dirty"].as_bool()), (Some("Contract.pdf"), Value::Null, Some(false)));
    assert_eq!((open["cloud"]["where"].as_str(), open["cloud"]["folder"].as_str()), (Some("OneDrive"), Some("D 1|P")));
    let doc = open["id"].clone();
    assert_eq!(told(&w, "insert_blank", json!({ "doc": doc, "at": 1 })).unwrap()["dirty"], true);

    // It does not arrive: the document is still unsaved.
    s.lock().unwrap().fault = ("full", 1);
    let e = told(&w, "cloud_save", json!({ "doc": doc, "job": "c" })).unwrap_err();
    assert!(e.contains("not enough room"), "{e}");
    assert_eq!(told(&w, "document_stored", json!({ "doc": doc, "rev": 0, "name": null })).unwrap()["dirty"], true);
    // Somebody else was faster: it asks.
    s.lock().unwrap().put("Rita Sample", b"%PDF hers".to_vec());
    let r = told(&w, "cloud_save", json!({ "doc": doc, "job": "d" })).unwrap();
    assert_eq!((r["changed"]["by"].as_str(), s.lock().unwrap().data.clone()), (Some("Rita Sample"), b"%PDF hers".to_vec()));
    // Keep both: the document lives in the new file from now on.
    let r = told(&w, "cloud_copy", json!({ "doc": doc, "account": account, "folder": "D 1|P", "name": "Contract (my changes).pdf", "free": true, "adopt": true, "job": "e" })).unwrap();
    assert_eq!((r["cloud"]["name"].as_str(), r["cloud"]["id"].as_str()), (Some("Contract (my changes).pdf"), Some("D 1|F!2")));
    assert_eq!(told(&w, "document_stored", json!({ "doc": doc, "rev": r["rev"], "name": "Contract (my changes).pdf" })).unwrap()["dirty"], false);
    assert!(s.lock().unwrap().made.as_ref().unwrap().1.starts_with(b"%PDF"));

    // Nothing secret reaches the window.
    let all = [told(&w, "cloud_state", json!({})).unwrap(), got, open, r].map(|v| v.to_string()).join("");
    assert!(!all.contains("ACCESS-") && !all.contains("REFRESH-") && !all.contains("SIGNED") && !e.contains("SIGNED"));
    // Nor an address, where others could read it.
    assert!(f.seen.lock().unwrap().iter().all(|r| !format!("{}{}", r.path, r.query).contains("ACCESS-") && !r.query.contains("REFRESH-")));
    told(&w, "close", json!({ "doc": doc })).unwrap();
    assert!(told(&w, "cloud_save", json!({ "doc": doc, "job": "f" })).unwrap_err().contains("does not come from the cloud"));
}
#[test]
fn a_connection_outlives_the_app_however_long_its_token_is() {
    // Microsoft's tokens can be longer than one entry of the key store.
    let long = |n: u32| format!("REFRESH-{n}{}", "x".repeat(7000));
    let f = Fake::new(move |r| match r.path.ends_with("/token") {
        true => {
            let first = r.field("grant_type") == "authorization_code";
            assert!(first || r.field("refresh_token") == long(1), "the token was cut");
            say(200, json!({ "access_token": if first { "ACCESS-1" } else { "ACCESS-2" }, "refresh_token": long(if first { 1 } else { 2 }), "expires_in": 3600, "id_token": card(json!({ "oid": "1", "tid": "2", "email": "omar@example.org" })) }))
        }
        false => login(r).unwrap_or_else(|| say(200, json!({ "id": "D" }))),
    });
    let c = f.cloud();
    let id = connected(&c, "onedrive");
    let again = |old: &Cloud| {
        let mut c = f.cloud();
        (c.people, c.programs) = (chest::Store(old.people.0.clone()), chest::Store(old.programs.0.clone()));
        c
    };
    let c = again(&c);
    let s = c.state().unwrap();
    assert_eq!((s["accounts"][0]["name"].as_str(), s["accounts"][0]["asleep"].as_bool(), s["services"][0]["ready"].as_bool()), (Some("omar@example.org"), Some(false), Some(true)));
    assert_eq!(c.pass(&id, &job(), None).unwrap().show(), "ACCESS-2");
    assert!(again(&c).account(&id).unwrap().refresh.unwrap() == long(2));
    c.disconnect(&id).unwrap();
    assert!(again(&c).state().unwrap()["accounts"].as_array().unwrap().is_empty());
    assert!(crate::keys::list(&c.people.0).unwrap().is_empty(), "nothing is left behind");
}
#[test]
fn sharepoint_shows_sites_and_libraries_and_checks_files_out() {
    let held = Arc::new(Mutex::new(false));
    let h = held.clone();
    let f = Fake::new(move |r| {
        if r.path.ends_with("/token") {
            return say(200, json!({ "access_token": "ACCESS-1", "refresh_token": "REFRESH-1", "expires_in": 3600, "scope": "Files.ReadWrite.All Sites.Read.All", "id_token": card(json!({ "oid": "1", "tid": "2", "email": "omar@example.org" })) }));
        }
        if let Some(a) = login(r) {
            return a;
        }
        let mut held = h.lock().unwrap();
        match (r.method.as_str(), r.path.trim_start_matches("graph.microsoft.com/v1.0/")) {
            ("GET", "me/followedSites") => say(200, json!({ "value": [{ "id": "example.org,1,2", "displayName": "Office" }] })),
            ("GET", "sites") if r.field("search") == "Sales & more" => say(200, json!({ "value": [{ "id": "example.org,3,4", "displayName": "Sales & more" }] })),
            ("GET", "sites/example.org%2C1%2C2/drives") => say(200, json!({ "value": [{ "id": "D 1", "name": "Documents" }, { "id": "D 2", "name": "Contracts" }] })),
            ("GET", "drives/D%201/root") => say(200, json!({ "id": "ROOT" })),
            ("GET", "drives/D%201/items/ROOT/children") => say(200, json!({ "value": [{ "id": "F", "name": "Plan.pdf", "file": {}, "parentReference": { "driveId": "D 1", "id": "ROOT" } }] })),
            ("GET", "drives/D%201/items/F") => {
                let mut v = json!({ "id": "F", "name": "Plan.pdf", "file": {}, "cTag": "c1", "parentReference": { "driveId": "D 1", "id": "ROOT" } });
                if *held {
                    v["publication"] = json!({ "level": "checkout", "checkedOutBy": { "user": { "displayName": "Omar Sample" } } });
                }
                say(200, v)
            }
            ("POST", "drives/D%201/items/F/checkout") if *held => graph_error(423, "resourceLocked"),
            ("POST", "drives/D%201/items/F/checkout") => {
                *held = true;
                say(204, json!(null))
            }
            ("POST", "drives/D%201/items/F/checkin") => {
                assert_eq!(r.json()["comment"], "New prices");
                *held = false;
                say(204, json!(null))
            }
            ("POST", "drives/D%201/items/F/discardCheckout") => {
                *held = false;
                say(204, json!(null))
            }
            (m, p) => panic!("nobody asks for {m} {p}"),
        }
    });
    let (c, j) = (f.cloud(), job());
    let id = connected(&c, "sharepoint");
    let (c, d) = (client(&c, &id, &j), service("sharepoint").unwrap().drive);
    let names = |l: &drive::Listing| l.items.iter().map(|i| i.name.clone()).collect::<Vec<_>>();
    let sites = d.list(&c, None, None).unwrap();
    assert_eq!((names(&sites), sites.here.clone()), (vec!["Office".to_string()], None));
    assert_eq!(names(&d.search(&c, None, "Sales & more", None).unwrap()), ["Sales & more"]);
    let libraries = d.list(&c, Some(&sites.items[0].id), None).unwrap();
    assert_eq!((names(&libraries), libraries.here.clone()), (vec!["Documents".to_string(), "Contracts".to_string()], None));
    let files = d.list(&c, Some(&libraries.items[0].id), None).unwrap();
    assert_eq!((names(&files), files.here.as_deref()), (vec!["Plan.pdf".to_string()], Some("D 1|ROOT")));
    let file = &files.items[0].id;
    assert_eq!(graph::check(&c, file, "out", "").unwrap().locked.as_deref(), Some("Omar Sample"));
    assert!(matches!(graph::check(&c, file, "out", "").unwrap_err(), Trouble::Locked(_)));
    assert_eq!(graph::check(&c, file, "in", "New prices").unwrap().locked, None);
    graph::check(&c, file, "out", "").unwrap();
    assert_eq!(graph::check(&c, file, "undo", "").unwrap().locked, None);
}

// ---- Google Drive

/// Google Drive with one file and all its versions.
#[derive(Default)]
struct Shelf {
    /// Who saved it, and what.
    versions: Vec<(&'static str, Vec<u8>)>,
    part: Vec<u8>,
    open: bool,
    made: Vec<(String, Vec<u8>)>,
    fault: (&'static str, u32),
}
impl Shelf {
    fn trips(&mut self, name: &str) -> bool {
        let yes = self.fault.0 == name && self.fault.1 > 0;
        self.fault.1 -= yes as u32;
        yes
    }
    fn item(&self) -> Value {
        let (by, data) = self.versions.last().unwrap();
        json!({ "id": "G1", "name": "Contract", "mimeType": "application/pdf", "size": data.len().to_string(), "modifiedTime": self.time(self.versions.len()), "lastModifyingUser": { "displayName": by }, "headRevisionId": format!("r{}", self.versions.len()), "parents": ["P"], "md5Checksum": google::hash(data) })
    }
    fn time(&self, n: usize) -> String {
        format!("2026-12-22T10:00:{n:02}.000Z")
    }
}
fn google_error(status: u16, why: &str) -> Resp {
    say(status, json!({ "error": { "code": status, "errors": [{ "reason": why }], "message": "about it" } }))
}
fn google_fake(fault: &'static str, times: u32) -> (Fake, Arc<Mutex<Shelf>>) {
    let s = Arc::new(Mutex::new(Shelf { versions: vec![("Omar Sample", b"%PDF old".to_vec())], fault: (fault, times), ..Default::default() }));
    let shared = s.clone();
    let f = Fake::new(move |r| {
        if r.path == "oauth2.googleapis.com/token" {
            assert_eq!(r.field("client_secret"), "from-the-form");
            return say(200, json!({ "access_token": "ACCESS-1", "refresh_token": "REFRESH-1", "expires_in": 3600, "scope": "https://www.googleapis.com/auth/drive.file" }));
        }
        if r.path == "accounts.google.com/o/oauth2/v2/auth" {
            assert_eq!((r.field("scope"), r.field("access_type")), ("https://www.googleapis.com/auth/drive.file".into(), "offline".into()));
            let more = if r.field("trigger_onepick") == "true" { "&picked_file_ids=G1,G2" } else { "" };
            return head(say(302, json!(null)), "Location", format!("{}/?code=CODE-1&state={}{more}", r.field("redirect_uri"), r.field("state")));
        }
        let mut s = shared.lock().unwrap();
        if r.path == "www.googleapis.com/upload/session" {
            assert!(r.header("authorization").is_empty(), "the address is the permission");
            if !s.open {
                return google_error(404, "notFound");
            }
            if r.method == "DELETE" {
                s.open = false;
                return say(499, json!(null));
            }
            let so_far = |s: &Shelf| match s.part.len() {
                0 => say(308, json!(null)),
                n => head(say(308, json!(null)), "Range", format!("bytes=0-{}", n - 1)),
            };
            if r.header("content-range").starts_with("bytes */") {
                return so_far(&s);
            }
            let (from, to, all) = r.range();
            if s.trips("break") {
                s.part.extend(&r.body[..262_144.min(r.body.len() / 2)]);
                return say(503, json!({}));
            }
            if s.trips("gone") {
                s.open = false;
                return google_error(404, "notFound");
            }
            assert!(from == s.part.len() && to - from + 1 == r.body.len() && (to + 1 == all || r.body.len() % 262_144 == 0));
            s.part.extend(&r.body);
            if s.trips("meanwhile") {
                s.versions.push(("Rita Sample", b"%PDF hers".to_vec()));
            }
            if s.part.len() < all {
                return so_far(&s);
            }
            // Between the last look and the end, where nothing can keep it from happening.
            if s.trips("same moment") {
                s.versions.push(("Rita Sample", b"%PDF hers".to_vec()));
            }
            s.open = false;
            let data = std::mem::take(&mut s.part);
            if let Some(m) = s.made.last_mut().filter(|m| m.1.is_empty()) {
                m.1 = data;
                return say(200, json!({ "id": "G2", "name": m.0, "headRevisionId": "n1", "parents": ["P"] }));
            }
            s.versions.push(("Omar Sample", data));
            return say(if s.trips("answer") { 502 } else { 200 }, s.item());
        }
        if r.path == "oauth2.googleapis.com/revoke" {
            assert_eq!(r.field("token"), "REFRESH-1");
            assert!(r.query.is_empty());
            return say(200, json!({}));
        }
        assert_eq!(r.header("authorization"), "Bearer ACCESS-1");
        match (r.method.as_str(), r.path.trim_start_matches("www.googleapis.com/")) {
            ("GET", "drive/v3/about") => say(200, json!({ "user": { "permissionId": "77", "emailAddress": "omar@example.org" } })),
            ("GET", "drive/v3/files") => {
                let q = r.field("q");
                assert!(q.starts_with("trashed = false and (mimeType = 'application/pdf' or mimeType = 'application/vnd.google-apps.folder')"), "{q}");
                match r.field("pageToken").as_str() {
                    _ if q.contains("name contains") => {
                        assert!(q.ends_with(r"name contains 'o\'clock \\'"), "{q}");
                        say(200, json!({ "files": [] }))
                    }
                    _ if q.contains("name = ") => say(200, json!({ "files": if q.contains("name = 'Taken.pdf'") { vec![s.item()] } else { vec![] } })),
                    "" => say(200, json!({ "nextPageToken": "two", "files": [{ "id": "F", "name": "চুক্তি", "mimeType": "application/vnd.google-apps.folder" }, s.item()] })),
                    "two" => say(200, json!({ "files": [s.item()] })),
                    t => panic!("{t}"),
                }
            }
            ("GET", "drive/v3/files/G1") if r.field("alt") == "media" => panic!("the version has to be named"),
            ("GET", "drive/v3/files/G1") => say(200, s.item()),
            ("GET", "drive/v3/files/G1/revisions") => {
                let all = s.versions.iter().enumerate().map(|(i, v)| json!({ "id": format!("r{}", i + 1), "modifiedTime": s.time(i + 1), "lastModifyingUser": { "displayName": v.0 } }));
                say(200, json!({ "revisions": all.skip(if s.fault.0 == "put away" { 1 } else { 0 }).collect::<Vec<_>>() }))
            }
            ("GET", p) if p.starts_with("drive/v3/files/G1/revisions/r") => Resp { status: 200, body: s.versions[p.rsplit('r').next().unwrap().parse::<usize>().unwrap() - 1].1.clone(), ..Default::default() },
            ("PATCH", "upload/drive/v3/files/G1") | ("POST", "upload/drive/v3/files") => {
                if s.trips("full") {
                    return google_error(403, "storageQuotaExceeded");
                }
                if s.trips("denied") {
                    return google_error(403, "insufficientFilePermissions");
                }
                if s.trips("not chosen") {
                    return google_error(403, "appNotAuthorizedToFile");
                }
                if r.method == "POST" {
                    assert_eq!(r.json()["parents"], json!(["P"]));
                    s.made.push((r.json()["name"].as_str().unwrap().into(), vec![]));
                }
                (s.open, s.part) = (true, vec![]);
                head(say(200, json!({})), "Location", "https://www.googleapis.com/upload/session?upload_id=SIGNED")
            }
            (m, p) => panic!("nobody asks for {m} {p}"),
        }
    });
    (f, s)
}
fn google_account(c: &Cloud) -> String {
    c.set_up("google", "test-client", Some("from-the-form")).unwrap();
    c.connect(service("google").unwrap(), &job(), &[]).unwrap()["account"].as_str().unwrap().into()
}
#[test]
fn google_shows_what_was_chosen_and_names_the_choice() {
    let (f, _) = google_fake("", 0);
    let (cloud, j) = (f.cloud(), job());
    let id = google_account(&cloud);
    let again = cloud.connect(service("google").unwrap(), &j, google::CHOOSE).unwrap();
    assert_eq!((again["account"].as_str(), again["chosen"].clone()), (Some(&id[..]), json!(["G1", "G2"])));
    assert_eq!(cloud.state().unwrap()["accounts"][0]["name"], "omar@example.org");
    let (c, d) = (client(&cloud, &id, &j), service("google").unwrap().drive);
    let one = d.list(&c, None, None).unwrap();
    assert_eq!(one.items.iter().map(|i| (i.name.as_str(), i.folder)).collect::<Vec<_>>(), [("চুক্তি", true), ("Contract", false)]);
    assert_eq!(d.list(&c, None, one.next.as_deref()).unwrap().items.len(), 1);
    assert!(d.search(&c, None, r"o'clock \", None).unwrap().items.is_empty());
    assert_eq!(d.fetch(&c, &d.look(&c, "G1").unwrap()).unwrap(), b"%PDF old");
    // The secret is never told to the window, and disconnecting withdraws the permission.
    assert!(!cloud.state().unwrap().to_string().contains("from-the-form"));
    assert_eq!(cloud.disconnect(&id).unwrap()["told"], true);
}
#[test]
fn google_saves_back_in_pieces_and_survives_breaks() {
    for (fault, times) in [("", 0), ("break", 1), ("break", 3), ("gone", 1), ("answer", 1)] {
        let (f, s) = google_fake(fault, times);
        let (cloud, j) = (f.cloud(), job());
        let id = google_account(&cloud);
        let (c, d) = (client(&cloud, &id, &j), service("google").unwrap().drive);
        let (now, between) = d.replace(&c, "G1", "r1", &big(1)).unwrap_or_else(|e| panic!("{fault}: {e:?}"));
        assert_eq!((now.version.as_str(), between.is_none()), ("r2", true), "{fault}");
        let s = s.lock().unwrap();
        assert!(s.versions.len() == 2 && s.versions[1].1 == *big(1), "{fault}");
    }
}
#[test]
fn google_never_replaces_what_somebody_else_has_saved() {
    for fault in ["", "meanwhile"] {
        let (f, s) = google_fake(fault, 1);
        let (cloud, j) = (f.cloud(), job());
        let id = google_account(&cloud);
        let (c, d) = (client(&cloud, &id, &j), service("google").unwrap().drive);
        if fault.is_empty() {
            s.lock().unwrap().versions.push(("Rita Sample", b"%PDF hers".to_vec()));
        }
        let e = d.replace(&c, "G1", "r1", &big(2)).unwrap_err();
        assert_eq!(e, Trouble::Changed { by: "Rita Sample".into(), when: "2026-12-22T10:00:02.000Z".into(), version: "r2".into() }, "{fault}");
        assert_eq!(s.lock().unwrap().versions.last().unwrap().1, b"%PDF hers");
        assert!(d.replace(&c, "G1", "r2", &big(2)).unwrap().1.is_none());
    }
}
#[test]
fn google_tells_when_somebody_saved_at_the_same_moment() {
    let (f, s) = google_fake("same moment", 1);
    let (cloud, j) = (f.cloud(), job());
    let id = google_account(&cloud);
    let (c, d) = (client(&cloud, &id, &j), service("google").unwrap().drive);
    let (now, b) = d.replace(&c, "G1", "r1", &big(1)).unwrap();
    let b = b.unwrap();
    assert_eq!((now.version.as_str(), b.by.as_str(), b.version.as_str()), ("r3", "Rita Sample", "r2"));
    // Theirs is not lost: it can be put next to the file.
    let hers = Arc::new(d.fetch_version(&c, "G1", &b.version).unwrap());
    assert_eq!(*hers, b"%PDF hers");
    assert_eq!(d.create(&c, "P", "Contract (Rita Sample).pdf", &hers).unwrap().id, "G2");
    assert_eq!(s.lock().unwrap().made[0].1, b"%PDF hers");
    // Also if Google has put the version away that was opened.
    let (f, s) = google_fake("put away", 0);
    let cloud = f.cloud();
    let id = google_account(&cloud);
    let c = client(&cloud, &id, &j);
    assert!(d.replace(&c, "G1", "r1", &big(1)).unwrap().1.is_none());
    assert_eq!(s.lock().unwrap().versions.len(), 2);
}
#[test]
fn google_says_why_it_cannot_save_and_asks_about_a_taken_name() {
    for (fault, want) in [("full", "not enough room"), ("denied", "not allow"), ("not chosen", "choose it in Google Drive"), ("break", "")] {
        let (f, s) = google_fake(fault, 99);
        let (cloud, j) = (f.cloud(), job());
        let id = google_account(&cloud);
        let (c, d) = (client(&cloud, &id, &j), service("google").unwrap().drive);
        let e = d.replace(&c, "G1", "r1", &big(3)).unwrap_err().say("Google Drive");
        assert!(e.contains(want), "{fault}: {e}");
        assert_eq!(s.lock().unwrap().versions.len(), 1, "{fault}");
        assert_eq!(d.create(&c, "P", "Taken.pdf", &big(1)).unwrap_err(), Trouble::Taken);
    }
}

// ---- Dropbox

/// A Dropbox with one file.
#[derive(Default)]
struct Box1 {
    data: Vec<u8>,
    version: u32,
    part: Option<Vec<u8>>,
    made: Vec<(String, Vec<u8>)>,
    fault: (&'static str, u32),
}
impl Box1 {
    fn trips(&mut self, name: &str) -> bool {
        let yes = self.fault.0 == name && self.fault.1 > 0;
        self.fault.1 -= yes as u32;
        yes
    }
    fn item(&self) -> Value {
        json!({ ".tag": "file", "id": "id:one", "name": "Contract.pdf", "path_lower": "/work/contract.pdf", "path_display": "/Work/Contract.pdf", "rev": format!("rev{}", self.version), "size": self.data.len(), "server_modified": "2026-12-22T10:00:00Z", "content_hash": dropbox::hash(&self.data) })
    }
    /// Takes a whole file, as the last step of any way to send it.
    fn commit(&mut self, how: &Value, data: Vec<u8>) -> Resp {
        assert_eq!((how["autorename"].as_bool(), how["strict_conflict"].as_bool()), (Some(false), Some(true)));
        for (fault, status, says) in [("full", 409, "path/insufficient_space/."), ("denied", 409, "path/no_write_permission/."), ("name", 409, "path/disallowed_name/.")] {
            if self.trips(fault) {
                return dropbox_error(status, says);
            }
        }
        if self.trips("meanwhile") {
            (self.data, self.version) = (b"%PDF hers".to_vec(), self.version + 1);
        }
        let v = if how["mode"][".tag"] == "add" {
            let path = how["path"].as_str().unwrap().to_string();
            if self.made.iter().any(|m| m.0 == path) || path == "/Work/Contract.pdf" {
                return dropbox_error(409, "path/conflict/file/.");
            }
            self.made.push((path.clone(), data));
            json!({ "id": "id:two", "name": path.rsplit('/').next(), "path_display": path, "rev": "n1" })
        } else {
            assert_eq!(how["path"], "/work/contract.pdf");
            if how["mode"]["update"] != format!("rev{}", self.version) {
                return dropbox_error(409, "path/conflict/file/..");
            }
            (self.data, self.version) = (data, self.version + 1);
            let mut v = self.item();
            v.as_object_mut().unwrap().remove(".tag");
            v
        };
        if self.trips("answer") { say(502, json!({})) } else { say(200, v) }
    }
}
fn dropbox_error(status: u16, summary: &str) -> Resp {
    say(status, json!({ "error_summary": summary, "error": { ".tag": "path" } }))
}
fn dropbox_fake(fault: &'static str, times: u32) -> (Fake, Arc<Mutex<Box1>>) {
    let s = Arc::new(Mutex::new(Box1 { data: b"%PDF old".to_vec(), version: 1, fault: (fault, times), ..Default::default() }));
    let shared = s.clone();
    let f = Fake::new(move |r| {
        if r.path == "api.dropboxapi.com/oauth2/token" {
            assert!(r.field("client_secret").is_empty());
            return say(200, json!({ "access_token": "ACCESS-1", "refresh_token": "REFRESH-1", "expires_in": 14400 }));
        }
        if r.path == "www.dropbox.com/oauth2/authorize" {
            assert_eq!(r.field("token_access_type"), "offline");
            assert!(["http://localhost:47814/", "http://localhost:47815/"].contains(&&*r.field("redirect_uri")));
            return head(say(302, json!(null)), "Location", format!("{}?code=CODE-1&state={}", r.field("redirect_uri"), r.field("state")));
        }
        assert_eq!(r.header("authorization"), "Bearer ACCESS-1");
        let mut s = shared.lock().unwrap();
        let arg = serde_json::from_str::<Value>(r.header("dropbox-api-arg")).unwrap_or_default();
        assert!(r.header("dropbox-api-arg").is_ascii());
        if r.path != "api.dropboxapi.com/2/users/get_current_account" {
            assert_eq!(r.header("dropbox-api-path-root"), r#"{".tag":"root","root":"9"}"#, "the folders of the team");
        }
        match r.path.trim_start_matches("api.dropboxapi.com/2/").trim_start_matches("content.dropboxapi.com/2/files/") {
            "users/get_current_account" => say(200, json!({ "account_id": "dbid:1", "email": "omar@example.org", "root_info": { "root_namespace_id": "9", "home_namespace_id": "3" } })),
            "auth/token/revoke" => say(200, json!(null)),
            "files/list_folder" => {
                assert_eq!(r.json()["path"], "");
                say(200, json!({ "cursor": "two", "has_more": true, "entries": [s.item(), { ".tag": "file", "id": "id:n", "name": "notes.txt" }, { ".tag": "folder", "id": "id:w", "name": "চুক্তি", "path_lower": "/চুক্তি", "path_display": "/চুক্তি" }, { ".tag": "deleted", "name": "gone.pdf" }] }))
            }
            "files/list_folder/continue" => {
                assert_eq!(r.json()["cursor"], "two");
                say(200, json!({ "cursor": "three", "has_more": false, "entries": [s.item()] }))
            }
            "files/search_v2" => say(200, json!({ "has_more": false, "matches": [{ "metadata": { ".tag": "metadata", "metadata": s.item() } }] })),
            "files/get_metadata" => match r.json()["path"].as_str().unwrap() {
                "id:one" => say(200, s.item()),
                p => match s.made.iter().find(|m| m.0 == p) {
                    Some(m) => say(200, json!({ ".tag": "file", "id": "id:two", "name": "x.pdf", "rev": "n1", "content_hash": dropbox::hash(&m.1) })),
                    None => dropbox_error(409, "path/not_found/."),
                },
            },
            "download" => {
                assert_eq!(arg["path"], format!("rev:rev{}", s.version));
                Resp { status: 200, body: s.data.clone(), ..Default::default() }
            }
            "upload" => {
                assert_eq!(arg["content_hash"], dropbox::hash(&r.body));
                s.commit(&arg, r.body.clone())
            }
            "upload_session/start" => {
                s.part = Some(r.body.clone());
                say(200, json!({ "session_id": "S" }))
            }
            what @ ("upload_session/append_v2" | "upload_session/finish") => {
                let last = what.ends_with("finish");
                if s.trips("gone") {
                    s.part = None;
                }
                let Some(part) = &mut s.part else { return say(409, json!({ "error_summary": if last { "lookup_failed/not_found/." } else { "not_found/." }, "error": {} })) };
                let from = arg["cursor"]["offset"].as_u64().unwrap() as usize;
                if from != part.len() {
                    let e = json!({ ".tag": "incorrect_offset", "correct_offset": part.len() });
                    return say(409, json!({ "error_summary": "incorrect_offset/..", "error": if last { json!({ ".tag": "lookup_failed", "lookup_failed": e }) } else { e } }));
                }
                part.extend(&r.body);
                if !last {
                    // The piece is there, but the answer is lost.
                    return if s.trips("break") { say(503, json!({})) } else { say(200, json!(null)) };
                }
                let data = s.part.take().unwrap();
                s.commit(&arg["commit"], data)
            }
            p => panic!("nobody asks for {p}"),
        }
    });
    (f, s)
}
/// The way back has one of two fixed ports, so that these tests take turns.
static TURN: Mutex<()> = Mutex::new(());
fn dropbox_account(c: &Cloud) -> String {
    let _turn = TURN.lock().unwrap_or_else(|e| e.into_inner());
    connected(c, "dropbox")
}
#[test]
fn dropbox_lists_searches_and_opens() {
    let (f, _) = dropbox_fake("", 0);
    let (cloud, j) = (f.cloud(), job());
    let id = dropbox_account(&cloud);
    let (c, d) = (client(&cloud, &id, &j), service("dropbox").unwrap().drive);
    let one = d.list(&c, None, None).unwrap();
    assert_eq!(one.items.iter().map(|i| (i.name.as_str(), i.folder)).collect::<Vec<_>>(), [("চুক্তি", true), ("Contract.pdf", false)]);
    assert_eq!((one.others, one.here.as_deref(), one.items[1].parent.as_deref()), (1, Some("/"), Some("/Work")));
    let two = d.list(&c, Some("/"), one.next.as_deref()).unwrap();
    assert_eq!((two.items.len(), two.next), (1, None));
    assert_eq!(d.search(&c, None, "contract", None).unwrap().items[0].id, "id:one");
    assert_eq!(d.fetch(&c, &d.look(&c, "id:one").unwrap()).unwrap(), b"%PDF old");
    assert_eq!(cloud.disconnect(&id).unwrap()["told"], true);
}
#[test]
fn dropbox_saves_back_at_once_or_in_pieces_and_survives_breaks() {
    for (fault, times) in [("", 0), ("break", 1), ("break", 3), ("gone", 1), ("answer", 1)] {
        for data in [big(1), Arc::new(b"%PDF small".to_vec())] {
            let (f, s) = dropbox_fake(fault, times);
            let (cloud, j) = (f.cloud(), job());
            let id = dropbox_account(&cloud);
            let (c, d) = (client(&cloud, &id, &j), service("dropbox").unwrap().drive);
            let (now, _) = d.replace(&c, "id:one", "rev1", &data).unwrap_or_else(|e| panic!("{fault}: {e:?}"));
            assert_eq!((now.version.as_str(), s.lock().unwrap().data == *data), ("rev2", true), "{fault}");
        }
    }
}
#[test]
fn dropbox_never_replaces_what_somebody_else_has_saved() {
    for fault in ["", "meanwhile"] {
        let (f, s) = dropbox_fake(fault, 1);
        let (cloud, j) = (f.cloud(), job());
        let id = dropbox_account(&cloud);
        let (c, d) = (client(&cloud, &id, &j), service("dropbox").unwrap().drive);
        if fault.is_empty() {
            let mut s = s.lock().unwrap();
            (s.data, s.version) = (b"%PDF hers".to_vec(), 2);
        }
        let e = d.replace(&c, "id:one", "rev1", &big(2)).unwrap_err();
        assert_eq!(e, Trouble::Changed { by: "".into(), when: "2026-12-22T10:00:00Z".into(), version: "rev2".into() }, "{fault}");
        assert_eq!(s.lock().unwrap().data, b"%PDF hers");
        assert!(d.replace(&c, "id:one", "rev2", &big(2)).is_ok());
    }
}
#[test]
fn dropbox_says_why_and_never_takes_a_used_name() {
    for (fault, want) in [("full", Trouble::Full), ("denied", Trouble::Denied), ("name", Trouble::BadName)] {
        let (f, s) = dropbox_fake(fault, 99);
        let (cloud, j) = (f.cloud(), job());
        let id = dropbox_account(&cloud);
        let (c, d) = (client(&cloud, &id, &j), service("dropbox").unwrap().drive);
        assert_eq!(d.replace(&c, "id:one", "rev1", &big(3)).unwrap_err(), want);
        assert_eq!(s.lock().unwrap().data, b"%PDF old");
    }
    // The first answer is lost: the file that is there now is our own.
    let (f, s) = dropbox_fake("answer", 1);
    let (cloud, j) = (f.cloud(), job());
    let id = dropbox_account(&cloud);
    let (c, d) = (client(&cloud, &id, &j), service("dropbox").unwrap().drive);
    let data = Arc::new(b"%PDF new".to_vec());
    assert_eq!(d.create(&c, "/Work", "Contract.pdf", &data).unwrap_err(), Trouble::Taken);
    assert_eq!(d.create(&c, "/", "চুক্তি \u{1F4C4}.pdf", &data).unwrap().id, "id:two");
    assert_eq!(s.lock().unwrap().made, [("/চুক্তি \u{1F4C4}.pdf".to_string(), data.to_vec())]);
}
#[test]
fn the_checksum_of_dropbox() {
    // Of nothing at all, and of a little more than one block, both worked out by hand with sha256.
    assert_eq!(dropbox::hash(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    let hex = |b: &[u8]| b.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let data = vec![7u8; (4 << 20) + 3];
    let two = [Sha256::digest(&data[..4 << 20]).to_vec(), Sha256::digest(&data[4 << 20..]).to_vec()].concat();
    assert_eq!(dropbox::hash(&data), hex(&Sha256::digest(two)));
}

// ---- Box

/// A Box with one file. Pieces go to a host of its own, as Box says it may be.
#[derive(Default)]
struct Crate {
    data: Vec<u8>,
    version: u32,
    parts: Vec<Vec<u8>>,
    made: Vec<(String, Vec<u8>)>,
    token: u32,
    fault: (&'static str, u32),
}
impl Crate {
    fn trips(&mut self, name: &str) -> bool {
        let yes = self.fault.0 == name && self.fault.1 > 0;
        self.fault.1 -= yes as u32;
        yes
    }
    fn item(&self) -> Value {
        json!({ "type": "file", "id": "11", "name": "Contract.pdf", "etag": self.version.to_string(), "size": self.data.len(), "sha1": sha1::Sha1::digest(&self.data).iter().map(|b| format!("{b:02x}")).collect::<String>(), "modified_at": "2026-12-22T10:00:00-08:00", "modified_by": { "name": if self.data == b"%PDF hers" { "Rita Sample" } else { "Omar Sample" } }, "parent": { "id": "5" } })
    }
    fn commit(&mut self, new: Option<String>, version: &str, data: Vec<u8>) -> Resp {
        if self.trips("full") {
            return box_error(403, "storage_limit_exceeded");
        }
        if self.trips("denied") {
            return box_error(403, "access_denied_insufficient_permissions");
        }
        if self.trips("locked") {
            return box_error(403, "access_denied_item_locked");
        }
        if self.trips("meanwhile") {
            (self.data, self.version) = (b"%PDF hers".to_vec(), self.version + 1);
        }
        let v = match new {
            Some(name) => {
                if name == "Contract.pdf" || self.made.iter().any(|m| m.0 == name) {
                    return box_error(409, "item_name_in_use");
                }
                self.made.push((name.clone(), data));
                json!({ "type": "file", "id": "12", "name": name, "etag": "0", "parent": { "id": "5" } })
            }
            None => {
                if version != self.version.to_string() {
                    return box_error(412, "precondition_failed");
                }
                (self.data, self.version) = (data, self.version + 1);
                self.item()
            }
        };
        if self.trips("answer") { say(502, json!({})) } else { say(201, json!({ "total_count": 1, "entries": [v] })) }
    }
}
fn box_error(status: u16, code: &str) -> Resp {
    say(status, json!({ "type": "error", "status": status, "code": code, "message": "about it" }))
}
fn box_fake(fault: &'static str, times: u32) -> (Fake, Arc<Mutex<Crate>>) {
    let s = Arc::new(Mutex::new(Crate { data: b"%PDF old".to_vec(), version: 1, fault: (fault, times), ..Default::default() }));
    let shared = s.clone();
    let f = Fake::new(move |r| {
        let mut s = shared.lock().unwrap();
        if r.path == "account.box.com/api/oauth2/authorize" {
            assert!(r.field("redirect_uri").ends_with("/box") && r.field("code_challenge").is_empty());
            return head(say(302, json!(null)), "Location", format!("{}?code=CODE-1&state={}", r.field("redirect_uri"), r.field("state")));
        }
        if r.path == "api.box.com/oauth2/token" {
            assert_eq!(r.field("client_secret"), "from-the-form");
            // Each of them can be used once.
            if r.field("grant_type") == "refresh_token" && r.field("refresh_token") != format!("REFRESH-{}", s.token) {
                return say(400, json!({ "error": "invalid_grant" }));
            }
            s.token += 1;
            return say(200, json!({ "access_token": format!("ACCESS-{}", s.token), "refresh_token": format!("REFRESH-{}", s.token), "expires_in": 3600 }));
        }
        if r.path == "api.box.com/oauth2/revoke" {
            assert_eq!((r.field("token"), r.field("client_secret")), (format!("REFRESH-{}", s.token), "from-the-form".into()));
            return say(200, json!({}));
        }
        if r.path == "dl.boxcloud.com/f" {
            assert!(r.header("authorization").is_empty());
            return Resp { status: 200, body: s.data.clone(), ..Default::default() };
        }
        if r.header("authorization") != format!("Bearer ACCESS-{}", s.token) || s.trips("ran out") {
            return say(401, json!({}));
        }
        let whole = |r: &Req| format!("sha={}", base64::prelude::BASE64_STANDARD.encode(sha1::Sha1::digest(&r.body)));
        match (r.method.as_str(), r.path.as_str()) {
            ("GET", "api.box.com/2.0/users/me") => say(200, json!({ "id": "1", "login": "omar@example.org" })),
            ("GET", "api.box.com/2.0/folders/0/items") => match r.field("offset").as_str() {
                "0" => say(200, json!({ "total_count": 201, "entries": [{ "type": "folder", "id": "5", "name": "চুক্তি" }, { "type": "web_link", "id": "6", "name": "link.pdf" }, { "type": "file", "id": "7", "name": "notes.txt" }, s.item()] })),
                _ => say(200, json!({ "total_count": 201, "entries": [s.item()] })),
            },
            ("GET", "api.box.com/2.0/search") => {
                assert_eq!((r.field("query"), r.field("ancestor_folder_ids")), ("a & b".into(), "5".into()));
                say(200, json!({ "total_count": 1, "entries": [s.item()] }))
            }
            ("GET", "api.box.com/2.0/files/11") => say(200, s.item()),
            ("GET", "api.box.com/2.0/files/11/content") => head(say(302, json!(null)), "Location", "https://dl.boxcloud.com/f?token=SIGNED"),
            ("POST", p @ ("upload.box.com/api/2.0/files/11/content" | "upload.box.com/api/2.0/files/content")) => {
                let line = r.header("content-type").split_once("boundary=").unwrap().1.to_string();
                let find = |b: &[u8], w: &str| b.windows(w.len()).position(|x| x == w.as_bytes()).unwrap();
                let start = find(&r.body, "application/pdf\r\n\r\n") + 19;
                let data = r.body[start..r.body.len() - format!("\r\n--{line}--\r\n").len()].to_vec();
                let about = &r.body[find(&r.body, "\r\n\r\n") + 4..];
                let about: Value = serde_json::from_slice(&about[..find(about, "\r\n--")]).unwrap();
                s.commit(p.ends_with("files/content").then(|| about["name"].as_str().unwrap().into()), r.header("if-match"), data)
            }
            ("POST", "upload.box.com/api/2.0/files/11/upload_sessions") => {
                s.parts.clear();
                let at = |w: &str| format!("https://upload.eu.box.com/session{w}");
                say(201, json!({ "id": "S", "part_size": 8 << 20, "session_endpoints": { "upload_part": at(""), "commit": at("/commit"), "abort": at("") } }))
            }
            ("PUT", "upload.eu.box.com/session") => {
                assert_eq!(r.header("digest"), whole(r));
                if s.trips("break") {
                    return say(500, json!({}));
                }
                let part = json!({ "part_id": s.parts.len().to_string(), "offset": r.range().0, "size": r.body.len() });
                s.parts.push(r.body.clone());
                say(200, json!({ "part": part }))
            }
            ("DELETE", "upload.eu.box.com/session") => {
                s.parts.clear();
                say(204, json!(null))
            }
            ("POST", "upload.eu.box.com/session/commit") => {
                if s.trips("wait") {
                    return head(say(202, json!(null)), "Retry-After", 1);
                }
                let data = s.parts.concat();
                assert_eq!(r.json()["parts"].as_array().unwrap().len(), s.parts.len());
                assert_eq!(r.header("digest"), format!("sha={}", base64::prelude::BASE64_STANDARD.encode(sha1::Sha1::digest(&data))));
                s.commit(None, r.header("if-match"), data)
            }
            (m, p) => panic!("nobody asks for {m} {p}"),
        }
    });
    (f, s)
}
fn box_account(c: &Cloud) -> String {
    connected(c, "box")
}
/// Large enough for Box to take it in pieces.
fn huge() -> Arc<Vec<u8>> {
    Arc::new((0..21u32 << 20).map(|i| (i / 7) as u8).collect())
}
#[test]
fn box_lists_searches_and_opens() {
    let (f, s) = box_fake("", 0);
    let (cloud, j) = (f.cloud(), job());
    // Without its secret, Box does not even start.
    cloud.set_up("box", "test-client", None).unwrap();
    assert!(cloud.connect(service("box").unwrap(), &j, &[]).unwrap_err().to_string().contains("secret"));
    assert!(f.paths().is_empty());
    let id = box_account(&cloud);
    let (c, d) = (client(&cloud, &id, &j), service("box").unwrap().drive);
    s.lock().unwrap().fault = ("ran out", 1);
    let one = d.list(&c, None, None).unwrap();
    assert_eq!(one.items.iter().map(|i| (i.name.as_str(), i.folder)).collect::<Vec<_>>(), [("চুক্তি", true), ("Contract.pdf", false)]);
    assert_eq!((one.others, one.here.as_deref(), one.next.as_deref()), (1, Some("0"), Some("200")));
    assert_eq!(d.list(&c, None, one.next.as_deref()).unwrap().next, None);
    assert_eq!(d.search(&c, Some("5"), "a & b", None).unwrap().items.len(), 1);
    assert_eq!(d.fetch(&c, &d.look(&c, "11").unwrap()).unwrap(), b"%PDF old");
    // The new token, which can be used once, was kept: the next renewal works as well.
    assert_eq!(cloud.pass(&id, &j, Some(&Secret::new("ACCESS-2"))).unwrap().show(), "ACCESS-3");
    assert_eq!(cloud.disconnect(&id).unwrap()["told"], true);
}
#[test]
fn box_saves_back_at_once_or_in_pieces_and_survives_breaks() {
    for (fault, times) in [("", 0), ("break", 3), ("wait", 2), ("answer", 1)] {
        for data in [huge(), Arc::new(b"%PDF small".to_vec())] {
            let (f, s) = box_fake(fault, times);
            let (cloud, j) = (f.cloud(), job());
            let id = box_account(&cloud);
            let (c, d) = (client(&cloud, &id, &j), service("box").unwrap().drive);
            let (now, _) = d.replace(&c, "11", "1", &data).unwrap_or_else(|e| panic!("{fault}: {e:?}"));
            assert_eq!((now.version.as_str(), s.lock().unwrap().data == *data), ("2", true), "{fault}");
        }
    }
}
#[test]
fn box_never_replaces_what_somebody_else_has_saved() {
    for (fault, data) in [("", huge()), ("meanwhile", huge()), ("meanwhile", big(1))] {
        let (f, s) = box_fake(fault, 1);
        let (cloud, j) = (f.cloud(), job());
        let id = box_account(&cloud);
        let (c, d) = (client(&cloud, &id, &j), service("box").unwrap().drive);
        if fault.is_empty() {
            let mut s = s.lock().unwrap();
            (s.data, s.version) = (b"%PDF hers".to_vec(), 2);
        }
        let e = d.replace(&c, "11", "1", &data).unwrap_err();
        assert_eq!(e, Trouble::Changed { by: "Rita Sample".into(), when: "2026-12-22T10:00:00-08:00".into(), version: "2".into() }, "{fault}");
        assert_eq!(s.lock().unwrap().data, b"%PDF hers");
    }
}
#[test]
fn box_says_why_and_never_takes_a_used_name() {
    for (fault, want) in [("full", Trouble::Full), ("denied", Trouble::Denied), ("locked", Trouble::Locked(String::new()))] {
        let (f, s) = box_fake(fault, 99);
        let (cloud, j) = (f.cloud(), job());
        let id = box_account(&cloud);
        let (c, d) = (client(&cloud, &id, &j), service("box").unwrap().drive);
        assert_eq!(d.replace(&c, "11", "1", &big(3)).unwrap_err(), want);
        assert_eq!(s.lock().unwrap().data, b"%PDF old");
    }
    let (f, s) = box_fake("", 0);
    let (cloud, j) = (f.cloud(), job());
    let id = box_account(&cloud);
    let (c, d) = (client(&cloud, &id, &j), service("box").unwrap().drive);
    let data = Arc::new(b"%PDF new".to_vec());
    assert_eq!(d.create(&c, "5", "Contract.pdf", &data).unwrap_err(), Trouble::Taken);
    assert_eq!(d.create(&c, "5", "\u{1F4C4}.pdf", &data).unwrap_err(), Trouble::BadName);
    assert_eq!(d.create(&c, "5", "চুক্তি.pdf", &data).unwrap().id, "12");
    assert_eq!(s.lock().unwrap().made, [("চুক্তি.pdf".to_string(), data.to_vec())]);
}

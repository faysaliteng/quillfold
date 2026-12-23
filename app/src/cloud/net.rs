//! Requests to the services. Every one of them can be stopped, only https is used, and what is secret never reaches a message.
use crate::keys::Secret;
use serde_json::Value;
use std::io::Read;
use std::ops::Range;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::SeqCst};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};
use ureq::http;

/// What went wrong, as far as the window has to tell it apart.
#[derive(Clone, Debug, PartialEq)]
pub enum Trouble {
    Stopped,
    /// No connection, or it broke off.
    Offline,
    /// The service does not know the person any more.
    SignIn,
    /// Somebody else has changed the file: who, when, and which version it is now.
    Changed { by: String, when: String, version: String },
    /// There is a file with this name already.
    Taken,
    Full,
    Denied,
    Gone,
    BadName,
    /// Somebody has it checked out or open. Who, if it is known.
    Locked(String),
    /// Too many requests. How many minutes to wait, if it is known.
    Busy(u64),
    /// Anything else, as a whole sentence.
    Other(String),
}
impl Trouble {
    pub fn other(s: impl Into<String>) -> Trouble {
        Trouble::Other(s.into())
    }
    /// The sentence for the window.
    pub fn say(&self, service: &str) -> String {
        match self {
            Trouble::Stopped => "Stopped.".into(),
            Trouble::Offline => format!("There is no connection to {service}. Check the internet connection and try again."),
            Trouble::SignIn => format!("{service} asks you to sign in again. Open Cloud and choose Sign In Again."),
            Trouble::Changed { .. } => "Somebody else has changed this file in the meantime.".into(),
            Trouble::Taken => "There is a file with this name already.".into(),
            Trouble::Full => format!("There is not enough room left in {service}."),
            Trouble::Denied => format!("You are not allowed to do this in {service}."),
            Trouble::Gone => format!("This is no longer in {service}, or you may not see it any more."),
            Trouble::BadName => format!("{service} does not take this name. Leave out signs such as / \\ : * ? \" < > |"),
            Trouble::Locked(who) if who.is_empty() => "Somebody else is working on this file, so it is locked.".into(),
            Trouble::Locked(who) => format!("{who} is working on this file, so it is locked."),
            Trouble::Busy(0) => format!("{service} is busy. Try again in a while."),
            Trouble::Busy(n) => format!("{service} is busy. Try again in {n} {}.", if *n == 1 { "minute" } else { "minutes" }),
            Trouble::Other(s) => s.clone(),
        }
    }
}
pub type Res<T> = Result<T, Trouble>;

/// Something that takes a while. The window asks how far it is, and may stop it.
#[derive(Default)]
pub struct Job {
    stop: AtomicBool,
    pub done: AtomicU64,
    pub total: AtomicU64,
    say: Mutex<String>,
}
impl Job {
    pub fn stop(&self) {
        self.stop.store(true, SeqCst);
    }
    pub fn stopped(&self) -> bool {
        self.stop.load(SeqCst)
    }
    pub fn check(&self) -> Res<()> {
        if self.stopped() { Err(Trouble::Stopped) } else { Ok(()) }
    }
    pub fn tell(&self, s: impl Into<String>) {
        *self.say.lock().unwrap() = s.into();
    }
    pub fn told(&self) -> String {
        self.say.lock().unwrap().clone()
    }
    /// Waits, unless the person stops it.
    pub fn sleep(&self, time: Duration) -> Res<()> {
        let end = Instant::now() + time;
        while Instant::now() < end {
            self.check()?;
            std::thread::sleep(Duration::from_millis(30).min(end.saturating_duration_since(Instant::now())));
        }
        self.check()
    }
}

/// A piece of something that is sent, without copying it.
pub type Piece = (Arc<Vec<u8>>, Range<usize>);
pub fn piece(b: Vec<u8>) -> Piece {
    let n = b.len();
    (Arc::new(b), 0..n)
}

/// One request.
pub struct Ask {
    method: http::Method,
    url: String,
    headers: Vec<(&'static str, String)>,
    body: Option<Vec<Piece>>,
    /// Goes only to the host of `url`.
    bearer: Option<Secret>,
    /// Asking twice does no harm.
    again: bool,
    /// Stopping in the middle would leave it open whether it was done.
    commits: bool,
    /// Counts what is sent or received as progress.
    counts: bool,
}
impl Ask {
    fn new(method: http::Method, url: impl Into<String>, again: bool) -> Ask {
        Ask { method, url: url.into(), headers: vec![], body: None, bearer: None, again, commits: false, counts: false }
    }
    pub fn get(url: impl Into<String>) -> Ask {
        Ask::new(http::Method::GET, url, true)
    }
    pub fn post(url: impl Into<String>) -> Ask {
        Ask::new(http::Method::POST, url, false)
    }
    pub fn put(url: impl Into<String>) -> Ask {
        Ask::new(http::Method::PUT, url, false)
    }
    pub fn patch(url: impl Into<String>) -> Ask {
        Ask::new(http::Method::PATCH, url, false)
    }
    pub fn delete(url: impl Into<String>) -> Ask {
        Ask::new(http::Method::DELETE, url, true)
    }
    pub fn head(mut self, name: &'static str, value: impl Into<String>) -> Ask {
        self.headers.push((name, value.into()));
        self
    }
    pub fn json(self, v: &Value) -> Ask {
        self.head("Content-Type", "application/json").bytes(v.to_string().into_bytes())
    }
    pub fn form(self, fields: &[(&str, &str)]) -> Ask {
        let all = fields.iter().map(|(k, v)| format!("{}={}", enc(k), enc(v))).collect::<Vec<_>>().join("&");
        self.head("Content-Type", "application/x-www-form-urlencoded").bytes(all.into_bytes())
    }
    pub fn bytes(self, b: Vec<u8>) -> Ask {
        self.pieces(vec![piece(b)])
    }
    pub fn pieces(mut self, p: Vec<Piece>) -> Ask {
        self.body = Some(p);
        self
    }
    pub fn bearer(mut self, s: &Secret) -> Ask {
        self.bearer = Some(s.clone());
        self
    }
    /// It may be asked twice.
    pub fn again(mut self) -> Ask {
        self.again = true;
        self
    }
    /// It is not stopped once it is on its way, and not asked a second time by itself.
    pub fn commits(mut self) -> Ask {
        (self.commits, self.again) = (true, false);
        self
    }
    pub fn counts(mut self) -> Ask {
        self.counts = true;
        self
    }
    pub fn host(&self) -> Option<&str> {
        host(&self.url)
    }
}

pub struct Answer {
    pub status: u16,
    headers: http::HeaderMap,
    pub body: Vec<u8>,
    /// The connection held to the end.
    pub whole: bool,
}
impl Answer {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name)?.to_str().ok()
    }
    pub fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body).unwrap_or_default()
    }
}

/// An answer that is read as text is never longer than this.
const MOST_TEXT: u64 = 32 << 20;
/// Nor a file longer than this. The whole file has to fit into memory to be opened.
const MOST_FILE: u64 = 2 << 30;

pub struct Net {
    agent: ureq::Agent,
    /// In tests, the server on this computer that plays all services. Without one, nothing can be asked.
    #[cfg(any(test, feature = "devserver"))]
    pub test: Option<String>,
}
impl Default for Net {
    fn default() -> Net {
        let tls = ureq::tls::TlsConfig::builder().provider(ureq::tls::TlsProvider::NativeTls).root_certs(ureq::tls::RootCerts::PlatformVerifier).build();
        let s = |n| Some(Duration::from_secs(n));
        let agent = ureq::Agent::config_builder()
            .tls_config(tls)
            .https_only(cfg!(not(any(test, feature = "devserver"))))
            .http_status_as_error(false)
            // Redirects are followed by hand, so that nothing secret goes along.
            .max_redirects(0)
            .max_redirects_will_error(false)
            .user_agent(concat!("Quillfold/", env!("CARGO_PKG_VERSION")))
            .timeout_resolve(s(20))
            .timeout_connect(s(20))
            .timeout_send_body(s(600))
            .timeout_recv_response(s(120))
            .timeout_per_read(s(45))
            .timeout_per_write(s(45))
            .build()
            .into();
        Net {
            agent,
            #[cfg(any(test, feature = "devserver"))]
            test: std::env::var("QUILLFOLD_CLOUD_TEST").ok().filter(|t| t.starts_with("http://127.0.0.1:")),
        }
    }
}

/// Sends pieces one after the other, and stops in between.
struct Sending {
    pieces: Vec<Piece>,
    at: usize,
    job: Arc<Job>,
    stops: bool,
    counts: bool,
}
impl Read for Sending {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.stops && self.job.stopped() {
            return Err(std::io::Error::other("stopped"));
        }
        while let Some((data, r)) = self.pieces.get_mut(self.at) {
            let n = r.len().min(buf.len()).min(64 << 10);
            if n == 0 {
                self.at += 1;
                continue;
            }
            buf[..n].copy_from_slice(&data[r.start..r.start + n]);
            r.start += n;
            if self.counts {
                self.job.done.fetch_add(n as u64, SeqCst);
            }
            return Ok(n);
        }
        Ok(0)
    }
}

impl Net {
    /// The real address, or that of the test server which plays it.
    pub fn place(&self, url: &str) -> Res<String> {
        let rest = url.strip_prefix("https://").ok_or_else(|| Trouble::other("The service gave an address that is not safe, so nothing was sent there."))?;
        #[cfg(any(test, feature = "devserver"))]
        return self.test.as_ref().map(|t| format!("{t}/{rest}")).ok_or(Trouble::Offline);
        #[cfg(not(any(test, feature = "devserver")))]
        return Ok(format!("https://{rest}"));
    }

    /// One request, once.
    fn once(&self, ask: &Ask, job: &Arc<Job>) -> Res<Answer> {
        if !ask.commits {
            job.check()?;
        }
        let mut b = http::Request::builder().method(ask.method.clone()).uri(self.place(&ask.url)?);
        for (k, v) in &ask.headers {
            b = b.header(*k, v);
        }
        if let Some(s) = &ask.bearer {
            let mut v = http::HeaderValue::from_str(&format!("Bearer {}", s.show())).map_err(|_| Trouble::SignIn)?;
            v.set_sensitive(true);
            b = b.header("Authorization", v);
        }
        let (agent, counts, stops) = (self.agent.clone(), ask.counts, !ask.commits);
        let (tx, rx) = mpsc::channel();
        let inner = job.clone();
        // Some servers want a length also where nothing is sent.
        let empty = matches!(ask.method, http::Method::POST | http::Method::PUT | http::Method::PATCH).then(Vec::new);
        let body = ask.body.clone().or(empty).map(|pieces| Sending { pieces, at: 0, job: job.clone(), stops, counts });
        let send = move || match body {
            Some(s) => {
                let len = s.pieces.iter().map(|p| p.1.len()).sum::<usize>();
                agent.run(b.header("Content-Length", len).body(ureq::SendBody::from_owned_reader(s))?)
            }
            None => agent.run(b.body(())?),
        };
        let incoming = counts && ask.body.is_none();
        // On a thread of its own, so that stopping never waits for a slow server.
        std::thread::spawn(move || {
            let answer = send().map(|r| {
                let (head, body) = r.into_parts();
                let mut from = body.into_with_config().limit(if incoming { MOST_FILE } else { MOST_TEXT }).reader();
                let (mut all, mut buf, mut whole) = (vec![], vec![0; 64 << 10], true);
                let ok = head.status.is_success();
                loop {
                    if stops && inner.stopped() {
                        break;
                    }
                    match from.read(&mut buf) {
                        Ok(0) => break,
                        Ok(n) => {
                            all.extend_from_slice(&buf[..n]);
                            if incoming && ok {
                                inner.done.fetch_add(n as u64, SeqCst);
                            }
                        }
                        Err(_) => {
                            whole = false;
                            break;
                        }
                    }
                }
                Answer { status: head.status.as_u16(), headers: head.headers, body: all, whole }
            });
            let _ = tx.send(answer);
        });
        loop {
            match rx.recv_timeout(Duration::from_millis(40)) {
                Ok(Ok(a)) => return Ok(a),
                // The text of the error may hold the whole address, so it is not passed on.
                Ok(Err(e)) => return Err(if stops && job.stopped() { Trouble::Stopped } else { fault(&e) }),
                Err(mpsc::RecvTimeoutError::Timeout) if stops => job.check()?,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => return Err(Trouble::Offline),
            }
        }
    }

    /// Asks, follows the way to another address, waits if the service is busy, and tries again if the connection broke.
    pub fn ask(&self, mut ask: Ask, job: &Arc<Job>) -> Res<Answer> {
        let (mut broke, mut busy, mut hops) = (0, 0, 0);
        loop {
            let before = job.done.load(SeqCst);
            let r = self.once(&ask, job);
            let redo = |job: &Job| if ask.counts { job.done.store(before, SeqCst) };
            match r {
                Err(Trouble::Offline) if ask.again && broke < 2 => {
                    broke += 1;
                    redo(job);
                    job.sleep(pause(broke))?;
                }
                Ok(a) if a.status == 429 || (ask.again && matches!(a.status, 500 | 502 | 503 | 504)) => {
                    busy += 1;
                    let wait = a.header("Retry-After").and_then(|v| v.trim().parse::<u64>().ok());
                    if busy > 4 || wait.is_some_and(|w| w > 90) {
                        return Err(Trouble::Busy(wait.unwrap_or(0).div_ceil(60)));
                    }
                    redo(job);
                    let was = job.told();
                    if a.status == 429 {
                        job.tell("The service is busy. Waiting…");
                    }
                    job.sleep(wait.map_or_else(|| pause(busy), Duration::from_secs))?;
                    job.tell(was);
                }
                Ok(a) if ask.method == http::Method::GET && matches!(a.status, 301 | 302 | 303 | 307 | 308) => {
                    hops += 1;
                    let to = a.header("Location").unwrap_or_default().to_string();
                    if hops > 5 {
                        return Err(Trouble::other("The service sent the request round in circles."));
                    }
                    if host(&to) != host(&ask.url) {
                        ask.bearer = None;
                    }
                    ask.url = to;
                }
                r => return r,
            }
        }
    }

    /// Fetches a file. Where the connection breaks off, it goes on from there. `ask` makes the request anew each time.
    pub fn file(&self, job: &Arc<Job>, mut ask: impl FnMut() -> Res<Ask>) -> Res<Vec<u8>> {
        let mut all: Vec<u8> = vec![];
        let mut vain = 0;
        loop {
            job.done.store(all.len() as u64, SeqCst);
            let mut a = ask()?.counts();
            if !all.is_empty() {
                a = a.head("Range", format!("bytes={}-", all.len()));
            }
            let had = all.len();
            match self.ask(a, job) {
                Ok(a) if a.status == 200 || a.status == 206 => {
                    let from = a.header("Content-Range").and_then(|r| r.strip_prefix("bytes ")?.split('-').next()?.parse::<usize>().ok());
                    match (a.status, from) {
                        // The whole file, whatever was asked for.
                        (200, _) => all = a.body,
                        (_, Some(at)) if at == all.len() => all.extend(a.body),
                        _ => return Err(Trouble::other("The service sent another part of the file than was asked for.")),
                    }
                    if a.whole {
                        job.check()?;
                        return Ok(all);
                    }
                }
                // Nothing comes after the end: the connection broke right there.
                Ok(a) if a.status == 416 && !all.is_empty() => return Ok(all),
                Ok(a) => return Err(plain(&a)),
                Err(Trouble::Offline) => {}
                Err(e) => return Err(e),
            }
            job.check()?;
            vain = if all.len() > had { 0 } else { vain + 1 };
            if vain > 3 {
                return Err(Trouble::Offline);
            }
            job.sleep(pause(vain.max(1)))?;
        }
    }
}

fn pause(n: u32) -> Duration {
    Duration::from_millis(if cfg!(test) { 5 } else { 400 } << n.min(6))
}
fn fault(e: &ureq::Error) -> Trouble {
    match e {
        ureq::Error::Tls(_) | ureq::Error::NativeTls(_) | ureq::Error::TlsRequired => Trouble::other("The connection to the service is not safe, so nothing was sent. The clock of this computer may be wrong, or something in the network reads along."),
        ureq::Error::BadUri(_) | ureq::Error::RequireHttpsOnly(_) | ureq::Error::Http(_) => Trouble::other("The service gave an address that cannot be used."),
        _ => Trouble::Offline,
    }
}
/// What an answer means if the service has not said anything more exact.
pub fn plain(a: &Answer) -> Trouble {
    match a.status {
        401 => Trouble::SignIn,
        403 => Trouble::Denied,
        404 | 410 => Trouble::Gone,
        423 => Trouble::Locked(String::new()),
        429 | 503 => Trouble::Busy(0),
        507 => Trouble::Full,
        s => Trouble::Other(format!("The service gave an answer that Quillfold does not understand (number {s}).")),
    }
}

/// The host of an https address.
pub fn host(url: &str) -> Option<&str> {
    let h = url.strip_prefix("https://")?.split(['/', '?', '#']).next()?;
    // A name in front of an @ would only look like the host.
    (!h.is_empty() && !h.contains(['@', '\\', ' '])).then_some(h)
}

/// Writes any text so that it can stand in an address.
pub fn enc(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() || b"-._~".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}
/// Reads what stands after the question mark of an address.
pub fn fields(query: &str) -> Vec<(String, String)> {
    let dec = |s: &str| {
        let b = s.as_bytes();
        let (mut out, mut i) = (vec![], 0);
        while i < b.len() {
            let code = (b[i] == b'%').then(|| s.get(i + 1..i + 3)).flatten().and_then(|h| u8::from_str_radix(h, 16).ok());
            out.push(code.unwrap_or(if b[i] == b'+' { b' ' } else { b[i] }));
            i += if code.is_some() { 3 } else { 1 };
        }
        String::from_utf8_lossy(&out).into_owned()
    };
    query.split('&').filter(|p| !p.is_empty()).map(|p| p.split_once('=').map_or((dec(p), String::new()), |(k, v)| (dec(k), dec(v)))).collect()
}

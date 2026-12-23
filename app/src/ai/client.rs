//! Talks to a provider. The key goes to its own address and nowhere else, and is in no message that comes from here.
use super::formats::{Bit, Model, Pieces, Provider, Request, Why};
use crate::keys::Secret;
use anyhow::{bail, Result};
use serde::Serialize;
use serde_json::Value;
use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use ureq::http::{header::HeaderValue, response, Uri};
use ureq::{Agent, Error, Timeout};

/// What went wrong, in plain words.
#[derive(Serialize, Clone, Debug)]
pub struct Fault {
    pub kind: Kind,
    pub text: String,
    /// The provider asks to wait so many seconds.
    pub wait: Option<u64>,
    /// What the provider said, in small letters.
    #[serde(skip)]
    raw: String,
}
#[derive(Serialize, Clone, Copy, PartialEq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum Kind {
    Key,
    Money,
    Allowed,
    Model,
    Long,
    Many,
    Trouble,
    Network,
    Slow,
    Moved,
    Broken,
    Stopped,
    Other,
}
impl Fault {
    pub fn new(kind: Kind, text: impl Into<String>) -> Fault {
        Fault { kind, text: text.into(), wait: None, raw: String::new() }
    }
    pub fn stopped() -> Fault {
        Fault::new(Kind::Stopped, "Stopped.")
    }
}

/// How long to wait.
#[derive(Clone, Copy)]
pub struct Times {
    pub connect: Duration,
    /// While nothing at all comes.
    pub quiet: Duration,
    pub total: Duration,
}
impl Default for Times {
    fn default() -> Times {
        let s = Duration::from_secs;
        Times { connect: s(15), quiet: s(300), total: s(1800) }
    }
}

/// For tests: connections that go on although they were told to end, as it happens on Windows.
#[cfg(test)]
pub static DEAF: AtomicBool = AtomicBool::new(false);

/// Ends a request from another thread, also while it waits. Whoever asked is free at once. The connection is told to
/// end as well, but not every system does that while it waits for the other side.
#[derive(Clone, Default)]
pub struct Stop(Arc<(AtomicBool, Mutex<Option<Agent>>)>);
impl Stop {
    pub fn stop(&self) {
        self.0 .0.store(true, SeqCst);
        if let Some(a) = self.agent().take() {
            #[cfg(test)]
            if DEAF.load(SeqCst) {
                return;
            }
            std::thread::spawn(move || a.shutdown());
        }
    }
    pub fn stopped(&self) -> bool {
        self.0 .0.load(SeqCst)
    }
    fn agent(&self) -> std::sync::MutexGuard<'_, Option<Agent>> {
        self.0 .1.lock().unwrap_or_else(|e| e.into_inner())
    }
    fn watch(&self, a: &Agent) -> Result<(), Fault> {
        let mut now = self.agent();
        if self.stopped() {
            return Err(Fault::stopped());
        }
        *now = Some(a.clone());
        Ok(())
    }
    /// Waits, unless it is stopped.
    pub fn pause(&self, time: Duration) -> Result<(), Fault> {
        let end = Instant::now() + time;
        while Instant::now() < end {
            if self.stopped() {
                return Err(Fault::stopped());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Ok(())
    }
}

/// What comes from a server.
enum News {
    Head(Box<response::Parts>),
    Bytes(Vec<u8>),
    End,
}
/// The other end of a request, which runs on a thread of its own.
struct Line<'a> {
    news: Receiver<Result<News, Error>>,
    place: &'a Place,
    stop: &'a Stop,
}
impl Line<'_> {
    /// Waits for the next thing, but never longer than until it is stopped. What comes after that is lost.
    fn next(&self, reading: bool) -> Result<News, Fault> {
        loop {
            let news = self.news.recv_timeout(Duration::from_millis(40));
            if self.stop.stopped() {
                return Err(Fault::stopped());
            }
            match news {
                Ok(Ok(n)) => return Ok(n),
                Ok(Err(e)) => return Err(self.place.trouble(&e, self.stop, reading)),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(Fault::new(Kind::Other, "Something went wrong inside the assistant.")),
            }
        }
    }
    /// The next bytes of the answer, or nothing at its end.
    fn read(&self) -> Result<Option<Vec<u8>>, Fault> {
        match self.next(true)? {
            News::Bytes(b) => Ok(Some(b)),
            _ => Ok(None),
        }
    }
    fn all(&self) -> Result<Vec<u8>, Fault> {
        let mut all = vec![];
        while let Some(b) = self.read()? {
            all.extend(b);
        }
        Ok(all)
    }
}

/// Where a question goes.
pub struct Place {
    pub provider: Provider,
    /// The address, always written the same way, so that the key of one is never taken for another.
    pub base: String,
    pub host: String,
    /// Whether that is this computer.
    pub here: bool,
    pub key: Option<Secret>,
}

const ONLY_HERE: bool = cfg!(any(test, feature = "devserver"));

impl Place {
    /// `url` is what the user has typed. Providers with an address of their own keep that one, except in tests.
    pub fn new(provider: Provider, url: &str) -> Result<Place> {
        let own = provider.address().filter(|_| !ONLY_HERE || url.trim().is_empty());
        let usual = match provider {
            Provider::Ollama => "http://localhost:11434",
            Provider::LmStudio => "http://localhost:1234/v1",
            _ => "",
        };
        let typed = own.unwrap_or(if url.trim().is_empty() { usual } else { url.trim() });
        if typed.is_empty() {
            bail!("Enter the address of the provider first.");
        }
        if typed.contains(['?', '#', '@']) || typed.contains(char::is_whitespace) || typed.chars().any(char::is_control) {
            bail!("This address cannot be used. It may only hold a server and a path, such as https://example.com/v1.");
        }
        let whole = if typed.contains("://") { typed.to_owned() } else { format!("https://{typed}") };
        let parsed = whole.parse::<Uri>().ok().and_then(|u| Some((u.scheme_str()?.to_owned(), u.host()?.to_ascii_lowercase(), u.port_u16(), u.path().to_owned())));
        let Some((mut scheme, host, port, path)) = parsed.filter(|p| !p.1.is_empty() && !p.3.contains("..")) else { bail!("This is not an address. It should look like https://example.com/v1.") };
        let bare = host.trim_start_matches('[').trim_end_matches(']');
        let here = bare == "localhost" || bare.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback());
        if here && !typed.contains("://") {
            scheme = "http".into();
        }
        if scheme != "https" && !(scheme == "http" && here) {
            bail!("The address has to begin with https://, so that nobody on the way can read what is sent. Only this computer itself may be reached without.");
        }
        if ONLY_HERE && !here && own.is_none() {
            bail!("The test server only talks to this computer.");
        }
        let mut path = path.trim_end_matches('/');
        for end in ["/chat/completions", "/api/chat", "/api"] {
            path = path.strip_suffix(end).unwrap_or(path).trim_end_matches('/');
        }
        let port = port.filter(|p| *p != if scheme == "https" { 443 } else { 80 }).map(|p| format!(":{p}")).unwrap_or_default();
        Ok(Place { provider, base: format!("{scheme}://{host}{port}{path}"), host: format!("{host}{port}"), here, key: None })
    }
    /// How people call it.
    pub fn name(&self) -> &str {
        match self.provider {
            Provider::Anthropic => "Anthropic",
            Provider::OpenAi => "OpenAI",
            Provider::Gemini => "Google Gemini",
            Provider::OpenRouter => "OpenRouter",
            Provider::Ollama => "Ollama",
            Provider::LmStudio => "LM Studio",
            Provider::Other => &self.host,
        }
    }

    fn send<'a>(&'a self, path: &str, body: Option<&Value>, times: Times, stop: &'a Stop) -> Result<(response::Parts, Line<'a>), Fault> {
        if ONLY_HERE && !self.here {
            return Err(Fault::new(Kind::Other, "The test server only talks to this computer."));
        }
        let mut c = Agent::config_builder()
            .http_status_as_error(false)
            // The key and the text must not follow to another place.
            .max_redirects(0)
            .max_redirects_will_error(false)
            .https_only(!self.here)
            .user_agent(concat!("Quillfold/", env!("CARGO_PKG_VERSION")))
            .timeout_connect(Some(times.connect))
            .timeout_per_read(Some(times.quiet))
            .timeout_global(Some(times.total));
        if self.here {
            c = c.proxy(None);
        }
        let agent = c.build().new_agent();
        stop.watch(&agent)?;
        let url = format!("{}{path}", self.base);
        let mut headers = vec![];
        if let Some(k) = &self.key {
            let (name, value) = self.provider.key_header(k.show());
            let mut value = HeaderValue::from_str(&value).map_err(|_| Fault::new(Kind::Key, "The key holds letters that no key has. Enter it again."))?;
            value.set_sensitive(true);
            headers.push((name, value));
        }
        headers.extend(self.provider.headers().iter().map(|(k, v)| (*k, HeaderValue::from_static(v))));
        let body = body.map(Value::to_string);
        // A few pieces may wait here. When nobody listens any more, the thread ends with the next one.
        let (tx, news) = mpsc::sync_channel(16);
        std::thread::spawn(move || {
            let work = || -> Result<(), Error> {
                let r = match body {
                    Some(b) => headers.into_iter().fold(agent.post(&url).content_type("application/json"), |r, (k, v)| r.header(k, v)).send(b),
                    None => headers.into_iter().fold(agent.get(&url), |r, (k, v)| r.header(k, v)).call(),
                }?;
                let (head, body) = r.into_parts();
                let mut open = tx.send(Ok(News::Head(Box::new(head)))).is_ok();
                let (mut from, mut buf) = (body.into_with_config().limit(256 << 20).reader(), vec![0; 16 << 10]);
                while open {
                    let n = from.read(&mut buf)?;
                    open = tx.send(Ok(if n == 0 { News::End } else { News::Bytes(buf[..n].to_vec()) })).is_ok() && n > 0;
                }
                Ok(())
            };
            if let Err(e) = work() {
                let _ = tx.send(Err(e));
            }
        });
        let line = Line { news, place: self, stop };
        let News::Head(head) = line.next(false)? else { return Err(Fault::new(Kind::Other, "Something went wrong inside the assistant.")) };
        let status = head.status.as_u16();
        if (200..300).contains(&status) {
            return Ok((*head, line));
        }
        let header = |k: &str| head.headers.get(k).and_then(|v| v.to_str().ok()).map(str::to_owned);
        let (wait, to) = (header("retry-after").and_then(|w| w.trim().parse().ok()), header("location"));
        if (300..400).contains(&status) {
            let to = to.and_then(|t| t.parse::<Uri>().ok()?.host().map(str::to_owned)).map(|h| self.clean(&h, 100));
            return Err(Fault::new(Kind::Moved, match to {
                Some(h) => format!("{} sends requests on to another address ({h}). Quillfold does not follow, so that your key and your text stay with the provider that you chose.", self.name()),
                None => format!("{} sends requests on to another address. Quillfold does not follow. Check the address in the settings.", self.name()),
            }));
        }
        let mut text = vec![];
        while text.len() < 64 << 10 {
            match line.read() {
                Ok(Some(b)) => text.extend(b),
                Err(f) if f.kind == Kind::Stopped => return Err(f),
                _ => break,
            }
        }
        let v = serde_json::from_slice::<Value>(&text).unwrap_or(Value::Null);
        // Gemini may put its error into a list.
        let v = if v[0].is_object() { &v[0] } else { &v };
        Err(self.refusal(Some(status), if v["error"].is_null() { v } else { &v["error"] }, wait))
    }

    /// What a provider means by an error.
    fn refusal(&self, status: Option<u16>, e: &Value, wait: Option<u64>) -> Fault {
        let message = e.as_str().or(e["message"].as_str()).unwrap_or_default();
        let codes = [&e["type"], &e["code"], &e["status"], &e["details"]["error_code"]].map(|c| c.as_str().map(str::to_owned).unwrap_or(c.to_string()).to_lowercase()).join(" ");
        let status = status.or(e["code"].as_u64().map(|c| c as u16)).unwrap_or(0);
        let raw = message.to_lowercase();
        let code = |list: &[&str]| list.iter().any(|c| codes.contains(c));
        let said = |list: &[&str]| list.iter().any(|c| raw.contains(c));
        let name = self.name();
        let (kind, text) = if status == 402 || code(&["insufficient_quota", "credit_balance", "spend_limit", "usage_limit", "billing", "payment_required"]) || said(&["credit balance", "insufficient credits"]) {
            (Kind::Money, format!("There is no money left on your account with {name}, or a limit that was set there is reached. Look at the billing page of {name}."))
        } else if status == 401 || code(&["authentication", "unauthenticated", "invalid_api_key"]) || (matches!(status, 400 | 403) && said(&["api key", "api_key"])) {
            (Kind::Key, if self.key.is_some() { format!("{name} did not accept the key. Check that it was copied whole, and that it still exists.") } else { format!("{name} asks for a key. Enter one in the settings.") })
        } else if status == 413 || code(&["request_too_large", "context_length_exceeded"]) || said(&["context length", "context window", "prompt is too long", "maximum context", "input token count", "exceeds the available context"]) {
            (Kind::Long, "This is too much text for the model. Choose fewer pages, or another model.".into())
        } else if status == 404 || code(&["model_not_found", "not_found"]) || (said(&["model"]) && said(&["not found", "does not exist", "not a valid model"])) {
            (Kind::Model, if self.provider == Provider::Other { format!("{name} does not know this model, or the address is not right.") } else { format!("{name} does not know this model, or your account may not use it. Choose another one.") })
        } else if status == 403 || code(&["permission"]) {
            (Kind::Allowed, format!("{name} does not allow this. Your account or your country may not have the right to use it."))
        } else if status == 429 || code(&["rate_limit", "too_many_requests", "quota_exceeded", "resource_exhausted"]) {
            (Kind::Many, match wait {
                Some(s) if s > 90 => format!("Too many requests. {name} asks to wait {} minutes.", s.div_ceil(60)),
                Some(s) => format!("Too many requests. {name} asks to wait {s} seconds."),
                None => format!("Too many requests, or too much text in a short time. Wait a little and try again. {name} may also have a limit for each day."),
            })
        } else if status >= 500 || status == 408 || code(&["overloaded", "server_error", "api_error", "timeout", "unavailable", "internal"]) {
            (Kind::Trouble, format!("{name} has trouble at the moment. This is not your fault. Try again later."))
        } else {
            (Kind::Other, format!("{name} did not accept the request."))
        };
        // What is said about a key may hold a part of it.
        let says = self.clean(message, 300);
        let text = if says.is_empty() || kind == Kind::Key { text } else { format!("{text} It says: “{says}”") };
        Fault { kind, text, wait, raw }
    }

    /// Text from the provider, as it may be shown: short, on one line, and never with the key.
    fn clean(&self, s: &str, most: usize) -> String {
        let s = match &self.key {
            Some(k) => s.replace(k.show(), "(key)"),
            None => s.to_owned(),
        };
        let s = s.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
        if s.chars().count() > most { s.chars().take(most).chain(['…']).collect() } else { s }
    }

    fn trouble(&self, e: &Error, stop: &Stop, reading: bool) -> Fault {
        if stop.stopped() {
            return Fault::stopped();
        }
        let (name, host) = (self.name(), &self.host);
        let away = || {
            let text = match self.provider {
                _ if !self.here => format!("{host} could not be reached. Check the address and the connection to the internet."),
                Provider::Ollama | Provider::LmStudio => format!("{name} does not answer at {host}. Start it on this computer, with its server switched on, and try again."),
                _ => format!("Nothing answers at {host} on this computer."),
            };
            Fault::new(Kind::Network, text)
        };
        match e {
            Error::Timeout(Timeout::Connect | Timeout::Resolve) => away(),
            Error::Timeout(Timeout::Global) => Fault::new(Kind::Slow, format!("The answer from {name} took too long and was stopped.")),
            Error::Timeout(_) => Fault::new(Kind::Slow, format!("Nothing came from {name} for a long time, so the wait was ended.")),
            Error::Tls(_) | Error::NativeTls(_) => Fault::new(Kind::Network, format!("There is no safe connection to {host}, so nothing was sent.")),
            _ if reading => Fault::new(Kind::Network, format!("The connection to {name} broke off before the answer was complete.")),
            Error::Io(e) if matches!(e.kind(), std::io::ErrorKind::ConnectionReset | std::io::ErrorKind::BrokenPipe | std::io::ErrorKind::UnexpectedEof) => Fault::new(Kind::Network, format!("The connection to {name} broke off before an answer came.")),
            Error::Protocol(_) => Fault::new(Kind::Broken, format!("What {host} answered could not be read. Check the address.")),
            _ => away(),
        }
    }

    /// Asks, and hands on the answer as it comes. Tells why it ended.
    pub fn talk(&self, ask: &Request, times: Times, stop: &Stop, hear: &mut dyn FnMut(Bit)) -> Result<Why, Fault> {
        match self.talk_once(ask, times, stop, hear) {
            // Not every server that speaks this format knows how to count.
            Err(f) if f.raw.contains("stream_options") && ask.body.get("stream_options").is_some() => {
                let mut body = ask.body.clone();
                body.as_object_mut().unwrap().remove("stream_options");
                self.talk_once(&Request { path: ask.path.clone(), body }, times, stop, hear)
            }
            r => r,
        }
    }
    fn talk_once(&self, ask: &Request, times: Times, stop: &Stop, hear: &mut dyn FnMut(Bit)) -> Result<Why, Fault> {
        let (head, line) = self.send(&ask.path, Some(&ask.body), times, stop)?;
        let whole = self.provider.events() && head.headers.get("content-type").and_then(|t| t.to_str().ok()).is_some_and(|t| t.starts_with("application/json"));
        let (mut why, mut end, mut heard) = (None, false, false);
        let mut take = |piece: &[u8]| -> Result<bool, Fault> {
            heard = true;
            for b in self.provider.read(piece)? {
                match b {
                    Bit::Fault(e) => return Err(self.refusal(None, &e, None)),
                    Bit::End => end = true,
                    Bit::Why(w) => why = Some(w),
                    b => hear(b),
                }
            }
            Ok(end)
        };
        if whole {
            take(&line.all()?)?;
        } else {
            let mut pieces = Pieces::new(self.provider.events());
            let mut out = vec![];
            'all: loop {
                let more = line.read()?;
                match &more {
                    Some(b) => pieces.push(b, &mut out)?,
                    None => pieces.finish(&mut out),
                }
                for p in out.drain(..) {
                    if stop.stopped() {
                        return Err(Fault::stopped());
                    }
                    if take(&p)? {
                        break 'all;
                    }
                }
                if more.is_none() {
                    break;
                }
            }
        }
        if stop.stopped() {
            return Err(Fault::stopped());
        }
        if !heard {
            return Err(Fault::new(Kind::Broken, format!("What {} answered is not the answer of a model. Check the address and the model.", self.name())));
        }
        // Without its end an answer may lack the most important part.
        let complete = end || (why.is_some() && !matches!(self.provider, Provider::Anthropic | Provider::Ollama));
        if !complete {
            return Err(Fault::new(Kind::Network, format!("The connection to {} broke off before the answer was complete.", self.name())));
        }
        Ok(why.map_or(Why::Done, |w| if let Why::Other(o) = w { Why::Other(self.clean(&o, 40)) } else { w }))
    }

    pub fn models(&self, times: Times, stop: &Stop) -> Result<Vec<Model>, Fault> {
        let mut all: Vec<Model> = vec![];
        let mut after = None;
        for _ in 0..20 {
            let text = self.send(&self.provider.models_path(after.as_deref()), None, times, stop)?.1.all()?;
            let list = serde_json::from_slice(&text).ok().and_then(|v| self.provider.read_models(&v));
            let Some((models, next)) = list else { return Err(Fault::new(Kind::Broken, format!("The list of models from {} could not be read. Check the address, or type the name of the model.", self.name()))) };
            all.extend(models);
            if next.is_none() || next == after {
                break;
            }
            after = next;
        }
        Ok(all)
    }
}

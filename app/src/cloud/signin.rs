//! Signing in with the browser of the system (OAuth 2, authorization code with PKCE). The browser brings the answer to a
//! small listener on this computer, which takes one answer and closes.
use crate::keys::Secret;
use super::net::{enc, fields, Ask, Job, Net, Res, Trouble};
use base64::{prelude::BASE64_URL_SAFE_NO_PAD, Engine as _};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};

/// Where the browser brings the answer.
#[derive(Clone, Copy)]
pub enum Back {
    /// Any free port. The service does not look at it.
    Any { host: &'static str, path: &'static str },
    /// One of these ports. The service wants the exact address.
    Fixed { ports: &'static [u16], host: &'static str, path: &'static str },
}
/// How a service lets people sign in.
pub struct Door {
    pub authorize: &'static str,
    pub token: &'static str,
    pub back: Back,
    pub scope: &'static str,
    pub extra: &'static [(&'static str, &'static str)],
    /// The name that the service has for the method of the check, which is SHA-256 everywhere.
    pub pkce: Option<&'static str>,
    /// The service lets no program in without a secret of its own.
    pub secret: bool,
    /// People sign in with the browser. Otherwise the key and the secret of the account are all there is.
    pub browser: bool,
}
/// The program as the service knows it.
#[derive(Clone, Debug, Default)]
pub struct Program {
    pub client: String,
    pub secret: Option<Secret>,
    /// Stands for `{place}` in the addresses.
    pub place: String,
}

pub struct Tokens {
    pub access: Secret,
    pub refresh: Option<Secret>,
    /// How long the first one lasts.
    pub lasts: Duration,
    pub scope: Option<String>,
    /// What the service says about the person, if it does so here.
    pub person: Value,
    /// What else came with the answer of the browser.
    pub more: Vec<(String, String)>,
}

fn random() -> Res<String> {
    let mut b = [0u8; 32];
    getrandom::fill(&mut b).map_err(|_| Trouble::other("This computer gave no random numbers, so signing in is not safe."))?;
    Ok(BASE64_URL_SAFE_NO_PAD.encode(b))
}
/// Compares without telling by the time where the first difference is.
fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0, |n, (x, y)| n | (x ^ y)) == 0
}

/// Lets the person sign in. `open` shows an address in the browser.
pub fn sign_in(net: &Net, job: &Arc<Job>, door: &Door, program: &Program, extra: &[(&str, &str)], open: &dyn Fn(&str) -> Res<()>) -> Res<Tokens> {
    let (state, verifier) = (random()?, random()?);
    let (host, path, ports) = match door.back {
        Back::Any { host, path } => (host, path, &[0][..]),
        Back::Fixed { ports, host, path } => (host, path, ports),
    };
    let listener = ports.iter().find_map(|p| TcpListener::bind(("127.0.0.1", *p)).ok()).ok_or_else(|| Trouble::other("Another program uses the way back from the browser. Close it, or restart the computer, and try again."))?;
    let port = listener.local_addr().map_err(|_| Trouble::Offline)?.port();
    let back = format!("http://{host}:{port}{path}");
    let challenge = BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let mut ask = vec![("response_type", "code"), ("client_id", &program.client), ("redirect_uri", &back), ("state", &state)];
    if !door.scope.is_empty() {
        ask.push(("scope", door.scope));
    }
    if let Some(method) = door.pkce {
        ask.extend([("code_challenge", challenge.as_str()), ("code_challenge_method", method)]);
    }
    ask.extend(door.extra.iter().chain(extra));
    job.tell("Sign in with your browser. Quillfold waits for you.");
    open(&format!("{}?{}", door.authorize.replace("{place}", &program.place), ask.iter().map(|(k, v)| format!("{k}={}", enc(v))).collect::<Vec<_>>().join("&")))?;

    let mut answer = wait(listener, job, port, path)?;
    let mut take = |name: &str| answer.iter().position(|(k, _)| k == name).map(|i| answer.swap_remove(i).1);
    if !take("state").is_some_and(|s| same(&s, &state)) {
        return Err(Trouble::other("The answer from the browser does not belong to this sign-in, so nothing was connected. Try again, and use only the page that Quillfold opens."));
    }
    if let Some(e) = take("error") {
        return Err(refused(&e));
    }
    let code = take("code").map(Secret::new).ok_or_else(|| Trouble::other("The service sent no permission, so nothing was connected."))?;
    job.tell("Connecting…");
    let mut form = vec![("grant_type", "authorization_code"), ("code", code.show()), ("redirect_uri", &back)];
    if door.pkce.is_some() {
        form.push(("code_verifier", &verifier));
    }
    let mut t = tokens(net, job, door, program, form)?;
    t.more = answer;
    Ok(t)
}

/// Gets a token for the key of an account, without a person who signs in.
pub fn by_key(net: &Net, job: &Arc<Job>, door: &Door, program: &Program) -> Res<Tokens> {
    tokens(net, job, door, program, vec![("grant_type", "client_credentials"), ("scope", door.scope)])
}

/// Gets a new token when the old one has run out.
pub fn renew(net: &Net, job: &Arc<Job>, door: &Door, program: &Program, refresh: &Secret) -> Res<Tokens> {
    tokens(net, job, door, program, vec![("grant_type", "refresh_token"), ("refresh_token", refresh.show())])
}

fn tokens<'a>(net: &Net, job: &Arc<Job>, door: &Door, program: &'a Program, mut form: Vec<(&'a str, &'a str)>) -> Res<Tokens> {
    form.push(("client_id", &program.client));
    if let Some(s) = &program.secret {
        form.push(("client_secret", s.show()));
    }
    // The old token may be good for one use only, so that getting a new one is neither stopped nor asked twice.
    let last = form[0].1 == "refresh_token";
    let ask = Ask::post(door.token.replace("{place}", &program.place)).head("Accept", "application/json").form(&form);
    let a = net.ask(if last { ask.commits() } else { ask }, job)?;
    let v = a.json();
    let text = |k: &str| v[k].as_str().filter(|s| !s.is_empty());
    if !a.ok() || text("error").is_some() {
        return Err(match (text("error"), a.status) {
            (Some("invalid_grant" | "interaction_required" | "consent_required" | "login_required"), _) => Trouble::SignIn,
            (Some("invalid_client" | "unauthorized_client"), _) => Trouble::other("The service does not know the client ID, or the secret is wrong. Look at them in Set Up."),
            (_, 429 | 500..) => Trouble::Busy(0),
            _ => Trouble::other("The service did not finish the sign-in. Look at the client ID and the return address in Set Up."),
        });
    }
    let access = text("access_token").ok_or_else(|| Trouble::other("The service sent no permission, so nothing was connected."))?;
    let person = text("id_token").and_then(|t| BASE64_URL_SAFE_NO_PAD.decode(t.split('.').nth(1)?).ok()).and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let lasts = v["expires_in"].as_u64().or_else(|| text("expires_in")?.parse().ok()).unwrap_or(3000);
    Ok(Tokens { access: Secret::new(access), refresh: text("refresh_token").map(Secret::new), lasts: Duration::from_secs(lasts), scope: text("scope").map(Into::into), person, more: vec![] })
}

fn refused(e: &str) -> Trouble {
    Trouble::other(match e {
        "access_denied" | "consent_required" | "user_cancelled" => "The permission was not given, so nothing was connected. In a firm, an administrator may have to allow Quillfold first.",
        "temporarily_unavailable" | "server_error" => "The service has a fault at the moment. Try again in a while.",
        "invalid_scope" => "The service does not give Quillfold the rights that it needs. Look at the rights in Set Up.",
        "unauthorized_client" | "invalid_client" => "The service does not know the client ID. Look at it in Set Up.",
        _ => "The service refused the sign-in, so nothing was connected.",
    })
}

/// How long the listener stays open.
const PATIENCE: Duration = Duration::from_secs(if cfg!(test) { 3 } else { 600 });

/// Waits for the first answer on the way back. Anything else that knocks is sent away.
fn wait(listener: TcpListener, job: &Arc<Job>, port: u16, path: &str) -> Res<Vec<(String, String)>> {
    let broken = |_| Trouble::other("The way back from the browser is broken. Try again.");
    listener.set_nonblocking(true).map_err(broken)?;
    let end = Instant::now() + PATIENCE;
    let (tx, rx) = mpsc::channel::<(String, TcpStream)>();
    let path = if path.is_empty() { "/" } else { path };
    loop {
        job.check()?;
        if Instant::now() > end {
            return Err(Trouble::other("Nobody signed in for ten minutes, so Quillfold stopped waiting. Try again."));
        }
        // Browsers open connections ahead and say nothing on them, so that each one is read on its own.
        while let Ok((s, _)) = listener.accept() {
            let tx = tx.clone();
            std::thread::spawn(move || drop(knock(s, port).map(|x| tx.send(x))));
        }
        let Ok((target, stream)) = rx.recv_timeout(Duration::from_millis(30)) else { continue };
        let (at, query) = target.split_once('?').unwrap_or((&target, ""));
        let answer = fields(query);
        if at != path || !answer.iter().any(|(k, _)| k == "state" || k == "code" || k == "error") {
            page(stream, "404 Not Found", "Nothing here", "This page belongs to Quillfold.");
            continue;
        }
        let good = answer.iter().any(|(k, _)| k == "code");
        page(stream, "200 OK", if good { "Quillfold has the answer" } else { "Nothing was connected" }, "You can close this page and go back to Quillfold.");
        return Ok(answer);
    }
}

/// Reads the first line of a request and checks that it was meant for this listener.
fn knock(mut s: TcpStream, port: u16) -> Option<(String, TcpStream)> {
    s.set_nonblocking(false).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(5))).ok()?;
    let (mut all, mut buf) = (vec![], [0; 2048]);
    while !all.windows(4).any(|w| w == b"\r\n\r\n") {
        let n = s.read(&mut buf).ok()?;
        if n == 0 || all.len() > 16 << 10 {
            return None;
        }
        all.extend_from_slice(&buf[..n]);
    }
    let text = String::from_utf8_lossy(&all);
    let mut lines = text.split("\r\n");
    let mut first = lines.next()?.split(' ');
    let (method, target) = (first.next()?, first.next()?);
    let host = lines.find_map(|l| l.split_once(':').filter(|(k, _)| k.eq_ignore_ascii_case("host")).map(|(_, v)| v.trim().to_string()))?;
    // A page that gives itself this address by a trick has another name here.
    if method != "GET" || (host != format!("127.0.0.1:{port}") && host != format!("localhost:{port}")) {
        page(s, "403 Forbidden", "Nothing here", "This page belongs to Quillfold.");
        return None;
    }
    let target = target.to_string();
    Some((target, s))
}
fn page(mut s: TcpStream, status: &str, title: &str, text: &str) {
    let body = format!("<!doctype html><html lang=en><meta charset=utf-8><meta name=viewport content='width=device-width'><title>{title}</title><style>:root{{color-scheme:light dark}}body{{font:17px system-ui,sans-serif;max-width:28em;margin:20vh auto;padding:0 1em}}h1{{font-size:1.4em}}</style><h1>{title}</h1><p>{text}</p></html>");
    let _ = write!(s, "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nContent-Security-Policy: default-src 'none'; style-src 'unsafe-inline'\r\nReferrer-Policy: no-referrer\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n{body}", body.len());
    let _ = s.flush();
}

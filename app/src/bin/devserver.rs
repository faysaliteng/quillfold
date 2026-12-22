//! Serves the user interface to a browser on this computer, for testing only. Never shipped.
//! Usage: devserver [PORT] [FOLDER FOR ITS DATA]
use editor::{pdfium_path, webpage, Reply, Worker};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::mpsc;

const CSP: &str = "default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data: blob:; media-src blob:; connect-src 'self'; form-action 'none'; base-uri 'none'";

fn main() -> std::io::Result<()> {
    if let [_, what, ask] = &std::env::args().collect::<Vec<_>>()[..] {
        if what == "web" {
            webpage::alone::main(ask);
            return Ok(());
        }
    }
    let port: u16 = std::env::args().nth(1).and_then(|p| p.parse().ok()).unwrap_or(4817);
    let data = std::env::args_os().nth(2).map_or_else(|| std::env::temp_dir().join(format!("quillfold-devserver-{port}")), PathBuf::from);
    let _ = editor::recovery::DATA.set(data);
    let worker = Worker::start(pdfium_path());
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    println!("http://127.0.0.1:{port}");
    for stream in listener.incoming().flatten() {
        let worker = worker.clone();
        std::thread::spawn(move || {
            // One connection serves many requests. Thousands of short ones are more than Windows likes.
            let Ok(copy) = stream.try_clone() else { return };
            let _ = stream.set_nodelay(true);
            let mut r = BufReader::new(copy);
            while matches!(serve(&stream, &mut r, &worker, port), Ok(true)) {}
        });
    }
    Ok(())
}

/// The checks that click through the window. See ui-test/README.md.
fn tests() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../ui-test")
}

/// Whether there may be another request.
fn serve(stream: &TcpStream, r: &mut BufReader<TcpStream>, worker: &Worker, port: u16) -> std::io::Result<bool> {
    let mut first = String::new();
    if r.read_line(&mut first)? == 0 {
        return Ok(false);
    }
    let (mut host, mut json, mut len) = (String::new(), false, 0usize);
    loop {
        let mut line = String::new();
        if r.read_line(&mut line)? == 0 || line.trim().is_empty() {
            break;
        }
        let Some((k, v)) = line.split_once(':') else { continue };
        match k.to_ascii_lowercase().as_str() {
            "host" => host = v.trim().into(),
            "content-type" => json = v.trim().starts_with("application/json"),
            "content-length" => len = v.trim().parse().unwrap_or(0),
            _ => {}
        }
    }
    // Another web page must not be able to reach files through this server.
    if host != format!("127.0.0.1:{port}") && host != format!("localhost:{port}") {
        answer(stream, "403 Forbidden", "text/plain", b"wrong host")?;
        return Ok(false);
    }
    let mut words = first.split_whitespace();
    let (method, url) = (words.next().unwrap_or(""), words.next().unwrap_or("/"));
    let url = url.split('?').next().unwrap_or("/");
    if let ("POST", Some(cmd), true) = (method, url.strip_prefix("/api/"), json) {
        let mut body = vec![0; len.min(100 << 20)];
        r.read_exact(&mut body)?;
        if let Some(name) = cmd.strip_prefix("test-results-").filter(|n| n.chars().all(|c| c.is_ascii_alphanumeric() || c == '-')) {
            std::fs::write(tests().join(format!("out/results-{name}.json")), &body)?;
            return answer(stream, "200 OK", "application/json", b"null");
        }
        // What the window asks of the app itself, not of the engine.
        let text = |s: &str| serde_json::from_slice::<serde_json::Value>(&body).ok().and_then(|v| v.get(s).cloned()).unwrap_or_default();
        let web = match cmd {
            "web_place" => Some(webpage::place(text("url").as_str().unwrap_or("")).map(|p| serde_json::json!(p))),
            "web_page" => Some(webpage::alone::start(&text("ask").to_string())),
            "web_stop" => {
                webpage::alone::stop();
                Some(Ok(serde_json::Value::Null))
            }
            _ => None,
        };
        if let Some(r) = web {
            return match r {
                Ok(v) => answer(stream, "200 OK", "application/json", v.to_string().as_bytes()),
                Err(e) => answer(stream, "400 Bad Request", "text/plain; charset=utf-8", format!("{e:#}").as_bytes()),
            };
        }
        let (tx, rx) = mpsc::channel();
        worker.send(cmd.into(), serde_json::from_slice(&body).unwrap_or_default(), move |v| drop(tx.send(v)));
        return match rx.recv() {
            Ok(Ok(Reply::Bytes(b))) => answer(stream, "200 OK", "application/octet-stream", &b),
            Ok(Ok(Reply::Json(v))) => answer(stream, "200 OK", "application/json", v.to_string().as_bytes()),
            Ok(Err(e)) => answer(stream, "400 Bad Request", "text/plain; charset=utf-8", e.as_bytes()),
            Err(_) => answer(stream, "500 Internal Server Error", "text/plain", b"no reply"),
        };
    }
    let name = if url == "/" { "index.html" } else { &url[1..] };
    let file = match name.strip_prefix("test/") {
        Some(name) => tests().join(name),
        None => Path::new(env!("CARGO_MANIFEST_DIR")).join("ui").join(name),
    };
    let kind = match file.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("js") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("json") => "application/json",
        _ => "application/octet-stream",
    };
    match std::fs::read(&file) {
        Ok(b) if method == "GET" && !name.contains("..") => answer(stream, "200 OK", kind, &b),
        _ => answer(stream, "404 Not Found", "text/plain", b"not found"),
    }
}

fn answer(mut s: &TcpStream, status: &str, kind: &str, body: &[u8]) -> std::io::Result<bool> {
    let mut all = format!("HTTP/1.1 {status}\r\nContent-Type: {kind}\r\nContent-Length: {}\r\nContent-Security-Policy: {CSP}\r\nCache-Control: no-store\r\n\r\n", body.len()).into_bytes();
    all.extend_from_slice(body);
    s.write_all(&all)?;
    Ok(true)
}

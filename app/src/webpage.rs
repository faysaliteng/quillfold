//! Turns a page of the web into a PDF, with the web view that the app is made of. The page is shown in a hidden window
//! of its own, which may not call any command of the editor, and leaves no cookies behind.
use anyhow::{anyhow, bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::net::{IpAddr, TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tauri::utils::config::BackgroundThrottlingPolicy;
use tauri::webview::{NewWindowResponse, PageLoadEvent, PlatformWebview};
use tauri::{AppHandle, Url, WebviewUrl, WebviewWindow, WebviewWindowBuilder};

/// What the person asked for. Lengths are in points.
#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct Ask {
    pub url: String,
    pub w: f64,
    pub h: f64,
    pub margin: f64,
    /// Colours and pictures behind the text.
    pub background: bool,
    /// The person knows that the address is on this computer or in their own network.
    pub own: bool,
}
#[derive(Deserialize, Serialize, Clone, Debug)]
pub struct Page {
    pub path: PathBuf,
    pub title: String,
}
/// What an address leads to, before anything is loaded from it.
#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Place {
    pub url: String,
    pub host: String,
    pub own: bool,
}

/// The finished pages. Removed when the app quits.
pub fn dir() -> PathBuf {
    std::env::temp_dir().join(format!("quillfold-web-{}", std::process::id()))
}

/// Reads an address as people type it. Only pages of the web are taken: no files, and no other programs.
fn read(text: &str) -> Result<Url> {
    let text = text.trim();
    let full = if text.contains("://") || text.to_ascii_lowercase().starts_with("data:") || text.to_ascii_lowercase().starts_with("javascript:") { text.to_owned() } else { format!("https://{text}") };
    const WRONG: &str = "That is not an address of a web page. It looks for example like https://example.com/page";
    let url = Url::parse(&full).ok().context(WRONG)?;
    if !matches!(url.scheme(), "http" | "https") {
        bail!("Only addresses that begin with http or https can be opened.");
    }
    if url.host_str().unwrap_or("").is_empty() {
        bail!(WRONG);
    }
    if !url.username().is_empty() || url.password().is_some() {
        bail!("Addresses with a name or password in them are not opened.");
    }
    Ok(url)
}
fn own_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let [a, b, ..] = v.octets();
            v.is_loopback() || v.is_private() || v.is_link_local() || v.is_unspecified() || a == 0 || (a == 100 && (64..128).contains(&b))
        }
        IpAddr::V6(v) => match v.to_ipv4_mapped() {
            Some(v) => own_ip(v.into()),
            None => v.is_loopback() || v.is_unspecified() || v.segments()[0] & 0xfe00 == 0xfc00 || v.segments()[0] & 0xffc0 == 0xfe80,
        },
    }
}
/// Whether the address itself says that it is on this computer or in the network around it.
fn own_name(url: &Url) -> bool {
    let host = url.host_str().unwrap_or("").trim_matches(['[', ']']).trim_end_matches('.').to_ascii_lowercase();
    match host.parse::<IpAddr>() {
        Ok(ip) => own_ip(ip),
        Err(_) => !host.contains('.') || [".localhost", ".local", ".internal", ".lan", ".home.arpa"].iter().any(|e| host.ends_with(e)),
    }
}
/// The computers behind an address.
fn found(url: &Url) -> Vec<std::net::SocketAddr> {
    let host = url.host_str().unwrap_or("").trim_matches(['[', ']']).to_owned();
    (host, url.port_or_known_default().unwrap_or(443)).to_socket_addrs().map(|a| a.collect()).unwrap_or_default()
}
fn own(url: &Url) -> bool {
    own_name(url) || found(url).iter().any(|a| own_ip(a.ip()))
}
pub fn place(text: &str) -> Result<Place> {
    let url = read(text)?;
    Ok(Place { host: url.host_str().unwrap_or("").into(), own: own(&url), url: url.into() })
}

static STOP: AtomicBool = AtomicBool::new(false);
pub fn stop() {
    STOP.store(true, Ordering::Relaxed);
}

#[derive(Default)]
struct Seen {
    loaded: bool,
    refused: Option<String>,
    title: String,
}

/// Loads the page and prints it into a file. Takes a while, so it must not run on the thread of the windows.
pub fn capture(app: &AppHandle, ask: &Ask) -> Result<Page> {
    STOP.store(false, Ordering::Relaxed);
    let url = read(&ask.url)?;
    if ![ask.w, ask.h].iter().all(|v| (72.0..=14400.0).contains(v)) || !(ask.margin >= 0.0 && ask.w.min(ask.h) - 2.0 * ask.margin >= 72.0) {
        bail!("The margins leave no room on the paper.");
    }
    if !ask.own && own(&url) {
        bail!("This address is in your own network.");
    }
    // The web view would wait long for a computer that is not there, and not say why.
    let at = found(&url);
    if at.is_empty() {
        bail!("There is no {} on the internet, or this computer is not connected.", url.host_str().unwrap_or(""));
    }
    if !at.iter().any(|a| TcpStream::connect_timeout(a, Duration::from_secs(8)).is_ok()) {
        bail!("{} does not answer.", url.host_str().unwrap_or(""));
    }

    let folder = dir();
    std::fs::create_dir_all(&folder).context("The page could not be written.")?;
    #[cfg(unix)]
    std::fs::set_permissions(&folder, std::os::unix::fs::PermissionsExt::from_mode(0o700))?;
    let to = (1..).map(|n| folder.join(format!("page-{n}.pdf"))).find(|p| !p.exists()).unwrap();

    #[cfg(target_os = "macos")]
    let _awake = awake::Awake::new();
    let seen = Arc::new(Mutex::new(Seen::default()));
    let label = format!("web-{}", to.file_stem().unwrap_or_default().to_string_lossy());
    let (moved, ended, named, trusted) = (seen.clone(), seen.clone(), seen.clone(), ask.own);
    let window = WebviewWindowBuilder::new(app, label, WebviewUrl::External(url))
        .visible(false)
        .focused(false)
        .skip_taskbar(true)
        .incognito(true)
        // The system would put a page to sleep that nobody sees, and then it is never printed.
        .background_throttling(BackgroundThrottlingPolicy::Disabled)
        // As wide as the text on the paper, so that the page arranges itself for it.
        .inner_size(((ask.w - 2.0 * ask.margin) * 96.0 / 72.0).clamp(320.0, 2000.0), 1000.0)
        .on_navigation(move |u| {
            let fine = u.as_str() == "about:blank" || matches!(u.scheme(), "http" | "https") && (trusted || !own_name(u));
            if !fine {
                moved.lock().unwrap().refused.get_or_insert(u.to_string());
            }
            fine
        })
        .on_new_window(|_, _| NewWindowResponse::Deny)
        .on_download(|_, _| false)
        .on_document_title_changed(move |_, t| named.lock().unwrap().title = t)
        .on_page_load(move |_, p| {
            if p.event() == PageLoadEvent::Finished {
                ended.lock().unwrap().loaded = true;
            }
        })
        .build()
        .context("The page could not be opened.")?;
    let result = (|| {
        wait(&window, Duration::from_secs(60), "The page took too long to load.", || {
            let s = seen.lock().unwrap();
            match &s.refused {
                Some(u) if !s.loaded => Err(anyhow!("The page leads on to {u}, which is not opened.")),
                _ => Ok(s.loaded),
            }
        })?;
        // Pictures further down may be meant to load only when somebody gets there.
        let _ = window.eval("document.querySelectorAll('[loading=lazy]').forEach((e) => { e.loading = 'eager'; })");
        let until = Instant::now() + Duration::from_millis(1500);
        wait(&window, Duration::from_secs(5), "", || Ok(Instant::now() > until))?;
        // Names can lead into the own network as well.
        let now = window.url().context("The page is gone.")?;
        if !ask.own && own(&now) {
            bail!("The page leads on to {now}, which is in your own network.");
        }
        let done = Arc::new(Mutex::new(None::<Result<(), String>>));
        let (ready, ask, file) = (done.clone(), ask.clone(), to.clone());
        window.with_webview(move |w| print(w, &ask, &file, ready)).context("The page could not be printed.")?;
        wait(&window, Duration::from_secs(90), "The page could not be printed.", || match &*done.lock().unwrap() {
            Some(Err(e)) => Err(anyhow!("{e}")),
            Some(Ok(())) => Ok(whole(&to)),
            None => Ok(false),
        })?;
        Ok(Page { path: to.clone(), title: seen.lock().unwrap().title.clone() })
    })();
    let _ = window.destroy();
    if result.is_err() {
        let _ = std::fs::remove_file(&to);
    }
    result
}
/// Waits until something is so. Gives up when the time is over or the person stops it.
fn wait(window: &WebviewWindow, most: Duration, late: &str, mut ready: impl FnMut() -> Result<bool>) -> Result<()> {
    let end = Instant::now() + most;
    while !ready()? {
        if STOP.load(Ordering::Relaxed) {
            bail!("Stopped.");
        }
        if Instant::now() > end {
            bail!("{late}");
        }
        // macOS gives a page that nobody sees next to no time: on a busy Mac it did not even answer how many sheets it
        // has. While it is asked for something it counts as being in use.
        #[cfg(target_os = "macos")]
        let _ = window.eval("0");
        #[cfg(not(target_os = "macos"))]
        let _ = window;
        std::thread::sleep(Duration::from_millis(40));
    }
    Ok(())
}
fn whole(p: &Path) -> bool {
    std::fs::read(p).is_ok_and(|b| b[b.len().saturating_sub(32)..].windows(5).any(|w| w == b"%%EOF"))
}

#[cfg(target_os = "macos")]
mod awake {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{class, msg_send};
    /// Keeps macOS from slowing the app down while it works for somebody who has gone to another window.
    pub struct Awake(Option<Retained<AnyObject>>);
    impl Awake {
        pub fn new() -> Awake {
            // `NSActivityUserInitiatedAllowingIdleSystemSleep`.
            const WORK: u64 = 0x00FF_FFFF & !(1 << 20);
            unsafe {
                let me: Retained<AnyObject> = msg_send![class!(NSProcessInfo), processInfo];
                let why: Option<Retained<AnyObject>> = msg_send![class!(NSString), stringWithUTF8String: c"Making a PDF of a web page".as_ptr()];
                Awake(why.and_then(|why| msg_send![&me, beginActivityWithOptions: WORK, reason: &*why]))
            }
        }
    }
    impl Drop for Awake {
        fn drop(&mut self) {
            if let Some(a) = &self.0 {
                unsafe {
                    let me: Retained<AnyObject> = msg_send![class!(NSProcessInfo), processInfo];
                    let _: () = msg_send![&me, endActivity: &**a];
                }
            }
        }
    }
}

type Done = Arc<Mutex<Option<Result<(), String>>>>;

#[cfg(target_os = "macos")]
fn print(w: PlatformWebview, ask: &Ask, to: &Path, done: Done) {
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, Bool, Sel};
    use objc2::{class, msg_send, sel};
    use objc2_foundation::{NSPoint, NSRect, NSSize};
    use std::ffi::CString;
    let go = || -> Option<()> {
        unsafe {
            let web = w.inner().cast::<AnyObject>().as_ref()?;
            let window = w.ns_window().cast::<AnyObject>().as_ref()?;
            let text = |s: &str| -> Option<Retained<AnyObject>> { msg_send![class!(NSString), stringWithUTF8String: CString::new(s).ok()?.as_ptr()] };
            let config: Retained<AnyObject> = msg_send![web, configuration];
            let prefs: Retained<AnyObject> = msg_send![&config, preferences];
            // Not known to the oldest systems that the app runs on.
            let knows: Bool = msg_send![&prefs, respondsToSelector: sel!(setShouldPrintBackgrounds:)];
            if knows.as_bool() {
                let _: () = msg_send![&prefs, setShouldPrintBackgrounds: Bool::new(ask.background)];
            }
            let info: Retained<AnyObject> = msg_send![class!(NSPrintInfo), new];
            let _: () = msg_send![&info, setPaperSize: NSSize::new(ask.w, ask.h)];
            let _: () = msg_send![&info, setTopMargin: ask.margin];
            let _: () = msg_send![&info, setBottomMargin: ask.margin];
            let _: () = msg_send![&info, setLeftMargin: ask.margin];
            let _: () = msg_send![&info, setRightMargin: ask.margin];
            let _: () = msg_send![&info, setHorizontallyCentered: Bool::NO];
            let _: () = msg_send![&info, setVerticallyCentered: Bool::NO];
            let _: () = msg_send![&info, setJobDisposition: &*text("NSPrintSaveJob")?];
            let file: Retained<AnyObject> = msg_send![class!(NSURL), fileURLWithPath: &*text(to.to_str()?)?];
            let all: Retained<AnyObject> = msg_send![&info, dictionary];
            let _: () = msg_send![&all, setObject: &*file, forKey: &*text("NSJobSavingURL")?];
            let op: Retained<AnyObject> = msg_send![web, printOperationWithPrintInfo: &*info];
            let _: () = msg_send![&op, setShowsPrintPanel: Bool::NO];
            let _: () = msg_send![&op, setShowsProgressPanel: Bool::NO];
            // Without a size this view stays empty.
            let view: Option<Retained<AnyObject>> = msg_send![&op, view];
            let _: () = msg_send![&view?, setFrame: NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(ask.w, ask.h))];
            let none: *const AnyObject = std::ptr::null();
            let no: Option<Sel> = None;
            let _: () = msg_send![&op, runOperationModalForWindow: window, delegate: none, didRunSelector: no, contextInfo: std::ptr::null_mut::<std::ffi::c_void>()];
        }
        Some(())
    };
    // It goes on by itself. The file is there when it is done.
    *done.lock().unwrap() = Some(go().ok_or("The page could not be printed.".into()));
}

#[cfg(windows)]
fn print(w: PlatformWebview, ask: &Ask, to: &Path, done: Done) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{ICoreWebView2Environment6, ICoreWebView2_2, ICoreWebView2_7};
    use webview2_com::PrintToPdfCompletedHandler;
    use windows::core::{Interface, HSTRING};
    let ready = done.clone();
    let go = || -> windows::core::Result<()> {
        unsafe {
            let web: ICoreWebView2_7 = w.controller().CoreWebView2()?.cast()?;
            let made: ICoreWebView2Environment6 = web.cast::<ICoreWebView2_2>()?.Environment()?.cast()?;
            let s = made.CreatePrintSettings()?;
            // Lengths are in inches here.
            s.SetPageWidth(ask.w / 72.0)?;
            s.SetPageHeight(ask.h / 72.0)?;
            s.SetMarginTop(ask.margin / 72.0)?;
            s.SetMarginBottom(ask.margin / 72.0)?;
            s.SetMarginLeft(ask.margin / 72.0)?;
            s.SetMarginRight(ask.margin / 72.0)?;
            s.SetShouldPrintBackgrounds(ask.background)?;
            s.SetShouldPrintHeaderAndFooter(false)?;
            let end = PrintToPdfCompletedHandler::create(Box::new(move |e, ok| {
                *ready.lock().unwrap() = Some(if e.is_ok() && ok { Ok(()) } else { Err("The page could not be printed.".into()) });
                Ok(())
            }));
            web.PrintToPdf(&HSTRING::from(to), &s, &end)
        }
    };
    if let Err(e) = go() {
        *done.lock().unwrap() = Some(Err(format!("The page could not be printed: {e}")));
    }
}

#[cfg(all(not(target_os = "macos"), not(windows)))]
fn print(_: PlatformWebview, _: &Ask, _: &Path, done: Done) {
    *done.lock().unwrap() = Some(Err("Pages of the web cannot be printed on this system.".into()));
}

/// For the test server, which has no windows: loads one page in a small app of its own, and says what came of it.
/// The app has a command called `call` like the real one, and tells whether the page got through to it.
#[cfg(feature = "devserver")]
pub mod alone {
    use super::*;
    use std::process::{Command, Stdio};
    static REACHED: AtomicBool = AtomicBool::new(false);
    static CHILD: Mutex<Option<std::process::Child>> = Mutex::new(None);

    #[tauri::command]
    fn call() {
        REACHED.store(true, Ordering::Relaxed);
    }
    pub fn main(ask: &str) {
        let ask: Ask = serde_json::from_str(ask).expect("what to load");
        let mut context = tauri::generate_context!();
        context.config_mut().app.windows.clear();
        let app = tauri::Builder::default().invoke_handler(tauri::generate_handler![call]).build(context).expect("the app could not start");
        #[cfg(target_os = "macos")]
        let app = {
            let mut app = app;
            app.set_activation_policy(tauri::ActivationPolicy::Accessory);
            app
        };
        let handle = app.handle().clone();
        std::thread::spawn(move || {
            let r = capture(&handle, &ask);
            let said = match &r {
                Ok(p) => serde_json::json!({ "path": p.path, "title": p.title, "reached": REACHED.load(Ordering::Relaxed) }),
                Err(e) => serde_json::json!({ "error": format!("{e:#}") }),
            };
            println!("{said}");
            std::process::exit(0);
        });
        // The page is loaded before the first window is there and after the last one is gone.
        app.run(|_, e| {
            if let tauri::RunEvent::ExitRequested { api, .. } = e {
                api.prevent_exit();
            }
        });
    }
    pub fn start(ask: &str) -> Result<serde_json::Value> {
        let mut child = Command::new(std::env::current_exe()?).args(["web", ask]).stdin(Stdio::null()).stdout(Stdio::piped()).spawn()?;
        let mut out = child.stdout.take().unwrap();
        *CHILD.lock().unwrap() = Some(child);
        let mut said = String::new();
        std::io::Read::read_to_string(&mut out, &mut said)?;
        if let Some(mut c) = CHILD.lock().unwrap().take() {
            let _ = c.wait();
        }
        let v: serde_json::Value = said.lines().rev().find_map(|l| serde_json::from_str(l).ok()).context("Stopped.")?;
        match v["error"].as_str() {
            Some(e) => bail!("{e}"),
            None => Ok(v),
        }
    }
    pub fn stop() {
        if let Some(c) = CHILD.lock().unwrap().as_mut() {
            let _ = c.kill();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn addresses() {
        assert_eq!(read(" example.com/a b ").unwrap().as_str(), "https://example.com/a%20b");
        assert_eq!(read("http://example.com").unwrap().as_str(), "http://example.com/");
        for bad in ["", "file:///etc/passwd", "ftp://example.com/", "javascript:alert(1)", "data:text/html,x", "tauri://localhost/", "https://", "https://name:word@example.com/"] {
            assert!(read(bad).is_err(), "{bad}");
        }
    }
    #[test]
    fn the_own_network() {
        let own = |s: &str| own_name(&read(s).unwrap());
        for s in ["http://127.0.0.1:8080/", "http://localhost/", "http://a.localhost", "http://192.168.1.1", "http://10.0.0.8", "http://172.20.0.1", "http://169.254.169.254/", "http://[::1]/", "http://[fd00::1]/", "http://[fe80::1]/", "http://[::ffff:10.0.0.1]/", "http://printer/", "http://nas.local", "http://0.0.0.0", "http://100.64.1.1", "http://2130706433/", "http://0x7f.1/"] {
            assert!(own(s), "{s}");
        }
        for s in ["https://example.com", "http://8.8.8.8/", "http://172.32.0.1/", "http://[2606:4700::1111]/", "https://localhost.example.com/"] {
            assert!(!own(s), "{s}");
        }
    }
}

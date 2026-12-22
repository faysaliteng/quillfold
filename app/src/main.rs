#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use editor::{passing, pdfium_path, webpage, Reply, Worker};
use serde_json::Value;
use std::path::PathBuf;
use std::sync::Mutex;
use tauri::ipc::Response;
use tauri::menu::{Menu, MenuBuilder, MenuItemBuilder, SubmenuBuilder};
use tauri::{AppHandle, Emitter, Manager, RunEvent, State, WindowEvent, Wry};

/// Files that the desktop or the command line asked for and the window has not opened yet.
#[derive(Default)]
struct Pending(Mutex<Vec<PathBuf>>);

#[tauri::command]
async fn call(worker: State<'_, Worker>, cmd: String, args: Value) -> Result<Response, String> {
    let (tx, mut rx) = tauri::async_runtime::channel(1);
    worker.send(cmd, args, move |v| drop(tx.try_send(v)));
    match rx.recv().await.ok_or("The editor is closing.")?? {
        Reply::Json(v) => Ok(Response::new(v.to_string())),
        Reply::Bytes(b) => Ok(Response::new(b)),
    }
}

#[tauri::command]
fn pending(files: State<Pending>) -> Vec<PathBuf> {
    std::mem::take(&mut files.0.lock().unwrap())
}

/// Opens a web page or a new mail in the program that the system uses for it. The window asks the person first.
#[tauri::command]
fn open_link(url: String) -> Result<(), String> {
    let url = engine::web_address(&url).map_err(|e| e.to_string())?;
    let mut c = if cfg!(target_os = "macos") {
        std::process::Command::new("/usr/bin/open")
    } else if cfg!(windows) {
        let mut c = std::process::Command::new("rundll32");
        c.arg("url.dll,FileProtocolHandler");
        c
    } else {
        std::process::Command::new("xdg-open")
    };
    // The address cannot be taken for an option: it starts with http, https or mailto.
    c.arg(url).spawn().map(|_| ()).map_err(|_| "The address could not be opened.".into())
}

/// Called by the window once unsaved changes are dealt with.
/// A Mac puts its menu bar away by itself. Elsewhere it belongs to the window, and would stay above the page.
#[tauri::command]
fn full_screen(window: tauri::Window, yes: bool) -> Result<(), String> {
    #[cfg(not(target_os = "macos"))]
    if yes { window.hide_menu() } else { window.show_menu() }.map_err(|e| e.to_string())?;
    window.set_fullscreen(yes).map_err(|e| e.to_string())
}

/// Where an address leads. Nothing is loaded from it yet.
#[tauri::command]
async fn web_place(url: String) -> Result<webpage::Place, String> {
    apart(move || webpage::place(&url)).await
}
/// Makes a PDF of a page of the web.
#[tauri::command]
async fn web_page(app: AppHandle, ask: webpage::Ask) -> Result<webpage::Page, String> {
    apart(move || webpage::capture(&app, &ask)).await
}
#[tauri::command]
fn web_stop() {
    webpage::stop();
}
/// Runs something slow on a thread of its own.
async fn apart<T: Send + 'static>(f: impl FnOnce() -> anyhow::Result<T> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(f).await.map_err(|e| e.to_string())?.map_err(|e| format!("{e:#}"))
}
/// Shows the keys that the person has chosen: command, keys for a Mac menu, keys as text. Returns the commands that the menu bar has.
#[tauri::command]
fn menu_keys(app: AppHandle, keys: Vec<(String, Option<String>, String)>) -> Result<Vec<String>, String> {
    let mut found = vec![];
    let menus = app.menu().map_or(Ok(vec![]), |m| m.items()).map_err(|e| e.to_string())?;
    for menu in menus.iter().filter_map(|m| m.as_submenu()) {
        for item in menu.items().map_err(|e| e.to_string())? {
            let Some(item) = item.as_menuitem() else { continue };
            let Some((id, mac, text)) = keys.iter().find(|k| k.0 == item.id().0) else { continue };
            let done = if cfg!(target_os = "macos") {
                item.set_accelerator(mac.as_deref())
            } else {
                let name = item.text().map_err(|e| e.to_string())?;
                let name = name.split('\t').next().unwrap_or_default();
                item.set_text(if text.is_empty() { name.to_owned() } else { format!("{name}\t{text}") })
            };
            done.map_err(|e| e.to_string())?;
            found.push(id.clone());
        }
    }
    Ok(found)
}

#[tauri::command]
fn quit(app: AppHandle) {
    app.exit(0);
}

fn menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let mac = cfg!(target_os = "macos");
    // Ids are the command names of ui/js/main.js. Only a Mac menu handles its own shortcuts: elsewhere
    // the page does, because the web view gets the keys first, and the menu just shows them.
    let item = |id: &str, text: &str, mac_keys: &str, keys: &str| match (mac, keys) {
        (true, _) if !mac_keys.is_empty() => MenuItemBuilder::with_id(id, text).accelerator(mac_keys).build(app),
        (true, _) | (_, "") => MenuItemBuilder::with_id(id, text).build(app),
        _ => MenuItemBuilder::with_id(id, format!("{text}\t{keys}")).build(app),
    };
    let app_name = app.config().product_name.clone().unwrap_or_default();
    let quit = item("quit", &if mac { format!("Quit {app_name}") } else { "Exit".into() }, "Cmd+Q", "Ctrl+Q")?;

    let mut file = SubmenuBuilder::new(app, "File")
        .items(&[&item("open", "Open…", "Cmd+O", "Ctrl+O")?, &item("combine", "Combine PDFs…", "", "")?, &item("pictures", "Pictures to PDF…", "", "")?])
        .separator()
        .items(&[&item("save", "Save", "Cmd+S", "Ctrl+S")?, &item("save-as", "Save As…", "Cmd+Shift+S", "Ctrl+Shift+S")?])
        .separator()
        .items(&[&item("export-png", "Export Page as PNG…", "", "")?, &item("export-text", "Export Text…", "", "")?])
        .separator()
        .items(&[&item("password", "Password…", "", "")?])
        .separator()
        .items(&[&item("print", "Print…", "Cmd+P", "Ctrl+P")?, &item("close", "Close Tab", "Cmd+W", "Ctrl+W")?]);
    let settings = item("settings", "Settings…", "Cmd+,", "Ctrl+,")?;
    if !mac {
        file = file.separator().item(&settings).separator().item(&quit);
    }
    let edit = SubmenuBuilder::new(app, "Edit")
        .items(&[&item("undo", "Undo", "Cmd+Z", "Ctrl+Z")?, &item("redo", "Redo", "Cmd+Shift+Z", "Ctrl+Y")?])
        .separator()
        .cut()
        .copy()
        .paste()
        .select_all()
        .separator()
        .items(&[&item("find", "Find…", "Cmd+F", "Ctrl+F")?, &item("find-next", "Find Next", "Cmd+G", "Ctrl+G")?, &item("find-prev", "Find Previous", "Cmd+Shift+G", "Ctrl+Shift+G")?])
        .build()?;
    let mut view = SubmenuBuilder::new(app, "View")
        .items(&[&item("zoom-in", "Zoom In", "Cmd+=", "Ctrl++")?, &item("zoom-out", "Zoom Out", "Cmd+-", "Ctrl+-")?, &item("zoom-100", "Actual Size", "Cmd+0", "Ctrl+0")?])
        .items(&[&item("fit-width", "Fit Width", "Cmd+1", "Ctrl+1")?, &item("fit-page", "Fit Page", "Cmd+2", "Ctrl+2")?])
        .separator()
        .items(&[&item("one-page", "One Page at a Time", "", "")?, &item("scrolled", "Scrolling Pages", "", "")?, &item("two-pages", "Two Pages", "", "")?, &item("cover", "Book", "", "")?])
        .separator()
        .items(&[&item("present", "Show Pages Full Screen", "Cmd+Shift+P", "F5")?, &item("autoscroll", "Auto Scroll", "", "")?, &item("ruler", "Ruler", "", "")?, &item("gridlines", "Grid", "", "")?])
        .separator()
        .items(&[&item("tools", "All Tools…", "Cmd+Shift+A", "Ctrl+Shift+A")?, &item("sidebar", "Show or Hide Sidebar", "Cmd+Alt+S", "Ctrl+B")?]);
    if mac {
        view = view.fullscreen();
    }
    let mut window = SubmenuBuilder::new(app, "Window");
    if mac {
        window = window.minimize().maximize().separator();
    }
    let window = window.items(&[&item("next-tab", "Next Tab", "Ctrl+Tab", "Ctrl+Tab")?, &item("prev-tab", "Previous Tab", "Ctrl+Shift+Tab", "Ctrl+Shift+Tab")?]).build()?;
    let (file, view) = (file.build()?, view.build()?);
    if mac {
        let first = SubmenuBuilder::new(app, &app_name).about(None).separator().item(&settings).separator().services().separator().hide().hide_others().show_all().separator().item(&quit).build()?;
        MenuBuilder::new(app).items(&[&first, &file, &edit, &view, &window]).build()
    } else {
        let help = SubmenuBuilder::new(app, "Help").about(None).build()?;
        MenuBuilder::new(app).items(&[&file, &edit, &view, &window, &help]).build()
    }
}

/// Quit from the Dock or at log out skips the menu, so it is sent through the same question about unsaved changes.
#[cfg(target_os = "macos")]
fn guard_terminate(app: &AppHandle) {
    use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
    use objc2::{class, ffi, msg_send, sel};
    static APP: std::sync::OnceLock<AppHandle> = std::sync::OnceLock::new();
    extern "C-unwind" fn should(_: *mut AnyObject, _: Sel, _: *mut AnyObject) -> usize {
        let _ = APP.get().map(|a| a.emit("menu", "quit"));
        0 // NSTerminateCancel
    }
    let _ = APP.set(app.clone());
    unsafe {
        let ns: *mut AnyObject = msg_send![class!(NSApplication), sharedApplication];
        let delegate: *mut AnyObject = msg_send![ns, delegate];
        let class: *const AnyClass = ffi::object_getClass(delegate);
        let imp: extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) -> usize = should;
        ffi::class_addMethod(class as *mut _, sel!(applicationShouldTerminate:), std::mem::transmute::<_, Imp>(imp), c"Q@:@".as_ptr());
    }
}

#[cfg_attr(not(target_os = "macos"), allow(unused_variables))]
fn main() {
    let files = std::env::args_os().skip(1).map(PathBuf::from).filter(|p| p.is_file()).filter_map(|p| std::path::absolute(p).ok()).collect();
    let app = tauri::Builder::default();
    // A second file opened from Explorer goes to the window that is already there. A Mac does that by itself.
    #[cfg(not(target_os = "macos"))]
    let app = app.plugin(tauri_plugin_single_instance::init(|app, args, dir| {
        let files = args.iter().skip(1).map(|a| std::path::Path::new(&dir).join(a)).filter(|p| p.is_file());
        app.state::<Pending>().0.lock().unwrap().extend(files);
        let _ = app.emit("pending", ());
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.unminimize();
            let _ = w.set_focus();
        }
    }));
    app.plugin(tauri_plugin_dialog::init())
        .manage(Worker::start(pdfium_path()))
        .manage(Pending(Mutex::new(files)))
        .invoke_handler(tauri::generate_handler![call, pending, quit, open_link, full_screen, web_place, web_page, web_stop, menu_keys])
        .menu(menu)
        .on_menu_event(|app, e| drop(app.emit("menu", e.id().as_ref())))
        .on_window_event(|w, e| {
            if let (WindowEvent::CloseRequested { api, .. }, "main") = (e, w.label()) {
                api.prevent_close();
                let _ = w.emit("menu", "quit");
            }
        })
        .setup(|app| {
            let _ = editor::recovery::DATA.set(app.path().app_local_data_dir()?);
            // Not on this thread, so that the window need not wait for it.
            std::thread::spawn(passing::tidy);
            #[cfg(target_os = "macos")]
            guard_terminate(app.handle());
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("the app could not start")
        .run(|app, e| match e {
            #[cfg(target_os = "macos")]
            RunEvent::Opened { urls } => {
                app.state::<Pending>().0.lock().unwrap().extend(urls.iter().filter_map(|u| u.to_file_path().ok()));
                let _ = app.emit("pending", ());
            }
            RunEvent::Exit => {
                passing::clear();
                let _ = std::fs::remove_dir_all(editor::outside::dir());
            }
            _ => {}
        });
}

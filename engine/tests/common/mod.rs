#![allow(dead_code)]
use engine::*;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

// PDFium works on one thread at a time. A second copy of the library has a state of its own, though, so every test that
// runs at the same time as others gets an engine from another copy, and keeps it until it ends.
struct Shared(&'static Engine);
unsafe impl Send for Shared {}
static FREE: Mutex<Vec<Shared>> = Mutex::new(vec![]);
static COPIES: AtomicUsize = AtomicUsize::new(0);
struct Turn(&'static Engine);
impl Drop for Turn {
    fn drop(&mut self) {
        FREE.lock().unwrap_or_else(|e| e.into_inner()).push(Shared(self.0));
    }
}
thread_local! {
    static TURN: Turn = Turn(match FREE.lock().unwrap_or_else(|e| e.into_inner()).pop() {
        Some(e) => e.0,
        None => Box::leak(Box::new(Engine::new(&library(COPIES.fetch_add(1, Ordering::Relaxed))).unwrap())),
    });
}
/// The first copy is the library itself. The others stay in the folder for what tests make.
fn library(n: usize) -> PathBuf {
    let from = root().join("vendor").join(LIBRARY);
    if n == 0 {
        return from;
    }
    let made = std::fs::metadata(&from).unwrap();
    let age = made.modified().unwrap().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let to = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{n}-{}-{age}-{LIBRARY}", made.len()));
    if !to.exists() {
        // Another program of tests may be making the same copy.
        let part = to.with_extension(format!("{}.part", std::process::id()));
        std::fs::copy(&from, &part).unwrap();
        if std::fs::rename(&part, &to).is_err() {
            std::fs::remove_file(&part).ok();
        }
    }
    to
}
pub fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_owned()
}
pub fn eng() -> &'static Engine {
    TURN.with(|t| t.0)
}
pub fn sample(name: &str) -> Doc {
    eng().open(&root().join("tests-pdf").join(name), None).unwrap()
}
/// Saves, opens again, and returns the new document.
pub fn round(d: &mut Doc) -> Doc {
    eng().open_bytes(d.to_bytes().unwrap(), None).unwrap()
}
pub fn find(d: &mut Doc, page: usize, part: &str) -> BlockView {
    let b = d.blocks(page).unwrap();
    b.iter().find(|b| b.lines.iter().any(|l| l.text.contains(part))).cloned().unwrap_or_else(|| panic!("no {part:?} in {:#?}", b.iter().map(joined).collect::<Vec<_>>()))
}
pub fn joined(b: &BlockView) -> String {
    b.lines.iter().map(|l| l.text.clone()).collect::<Vec<_>>().join("\n")
}
pub fn shot(d: &mut Doc, page: usize, name: &str) {
    let out = root().join("tmp");
    std::fs::create_dir_all(&out).unwrap();
    std::fs::write(out.join(name), d.page_png(page, 110.0).unwrap()).unwrap();
}

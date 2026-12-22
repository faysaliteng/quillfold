#![allow(dead_code)]
use engine::*;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};

// PDFium works on one thread at a time. Every test has its own thread, which holds the lock until it ends.
struct Shared(&'static Engine);
unsafe impl Send for Shared {}
static ENGINE: Mutex<Option<Shared>> = Mutex::new(None);
thread_local! {
    static TURN: (MutexGuard<'static, Option<Shared>>, &'static Engine) = {
        let mut g = ENGINE.lock().unwrap_or_else(|e| e.into_inner());
        let e = g.get_or_insert_with(|| Shared(Box::leak(Box::new(Engine::new(&root().join("vendor").join(LIBRARY)).unwrap())))).0;
        (g, e)
    };
}
pub fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).parent().unwrap().to_owned()
}
pub fn eng() -> &'static Engine {
    TURN.with(|t| t.1)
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

//! The first click into a paragraph, by the time that the processor works for it. The clock would also count other programs.
mod kit;
use kit::*;
use std::time::Duration;

/// How long this thread has worked so far.
#[cfg(unix)]
fn worked() -> Duration {
    #[repr(C)]
    struct Time(i64, i64);
    extern "C" {
        fn clock_gettime(clock: i32, to: *mut Time) -> i32;
    }
    let mut t = Time(0, 0);
    assert_eq!(unsafe { clock_gettime(if cfg!(target_os = "macos") { 16 } else { 3 }, &mut t) }, 0);
    Duration::new(t.0 as u64, t.1 as u32)
}
#[cfg(windows)]
fn worked() -> Duration {
    extern "system" {
        fn GetCurrentThread() -> isize;
        fn GetThreadTimes(thread: isize, made: *mut u64, ended: *mut u64, system: *mut u64, own: *mut u64) -> i32;
    }
    let [mut made, mut ended, mut system, mut own] = [0u64; 4];
    assert_ne!(unsafe { GetThreadTimes(GetCurrentThread(), &mut made, &mut ended, &mut system, &mut own) }, 0);
    Duration::from_nanos((system + own) * 100)
}

/// A page full of small text, in paragraphs of six lines.
fn dense() -> Vec<u8> {
    let words = "Every line of this page is filled with words so that the program has much to do when one of them changes";
    let lines: String = (0..160).map(|i| {
        let (c, k) = (i / 80, i % 80);
        text_at(30 + c * 283, 760 - k * 8 - k / 6 * 6, &words[..70]).replace("12 Tf", "7 Tf")
    }).collect();
    one(&lines, dictionary! {})
}

/// What a click has to wait for: the lines with their fonts, and the page without them. Each document is new, so nothing is known yet.
#[test]
fn the_first_click_into_a_paragraph_is_quick() {
    let read = |n: &str| std::fs::read(root().join("tests-pdf").join(n)).unwrap();
    for (name, b) in [("report", read("report.pdf")), ("quartz", read("quartz.pdf")), ("garden", read("garden.pdf")), ("form", read("form.pdf")), ("dense", dense())] {
        let mut d = open(&b);
        let id = d.blocks(0).unwrap().iter().filter(|b| b.editable).max_by_key(|b| b.lines.len()).unwrap().id;
        let before = worked();
        d.sheet(0, &[id], &[]).unwrap();
        d.render_without(0, &[id], 1.5, None).unwrap();
        let ms = (worked() - before).as_millis();
        println!("{name}: {ms} ms");
        // Usually 2 to 24.
        assert!(ms < 100, "{name}: {ms} ms of work");
    }
}

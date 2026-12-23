//! Limits that only something many times slower than today goes over, also on a slow and busy computer.
//! Where it is possible, one way is compared with another.
mod kit;
use kit::*;
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

/// How long this program has worked. Unlike the clock on the wall it stands still while the computer does other things.
#[derive(Clone, Copy)]
struct Work(Duration);
impl Work {
    #[cfg(unix)]
    fn now() -> Work {
        extern "C" {
            fn clock() -> std::ffi::c_long;
        }
        Work(Duration::from_micros(unsafe { clock() } as u64))
    }
    #[cfg(windows)]
    fn now() -> Work {
        use std::ffi::c_void;
        extern "system" {
            fn GetCurrentProcess() -> *mut c_void;
            fn GetProcessTimes(process: *mut c_void, made: *mut u64, ended: *mut u64, system: *mut u64, own: *mut u64) -> i32;
        }
        let [mut made, mut ended, mut system, mut own] = [0u64; 4];
        assert!(unsafe { GetProcessTimes(GetCurrentProcess(), &mut made, &mut ended, &mut system, &mut own) } != 0);
        // Counted in steps of 100 ns.
        Work(Duration::from_nanos((system + own) * 100))
    }
    fn elapsed(self) -> Duration {
        Work::now().0 - self.0
    }
}

/// These run one after the other, and cargo runs nothing else at the same time.
fn alone() -> MutexGuard<'static, ()> {
    static ONE: Mutex<()> = Mutex::new(());
    let one = ONE.lock().unwrap_or_else(|e| e.into_inner());
    // Loading the library is not part of what is measured.
    eng();
    one
}
fn long(n: usize) -> Vec<u8> {
    let mut m = Mk::new();
    for i in 0..n {
        let c: String = (0..45).map(|l| text_at(50, 740 - l * 15, &format!("Page {i} line {l} with some ordinary words to read"))).collect();
        m.page(&c, helv(), dictionary! {});
    }
    m.done()
}
/// The shortest of some tries. Other programs can only make it longer.
fn best<T>(tries: usize, mut f: impl FnMut() -> T) -> Duration {
    (0..tries).map(|_| { let t = Work::now(); f(); t.elapsed() }).min().unwrap()
}
fn words(text: &str) -> Query {
    Query { text: text.into(), ..Default::default() }
}
/// Files of forms have many small parts, so writing and reading them takes long. This one has pages with 60 drawings and 60 comments.
fn many_parts(pages: usize) -> Vec<u8> {
    let mut m = Mk::new();
    for _ in 0..pages {
        let at = |i: i64| (40 + (i % 5) * 100, 740 - (i / 5) * 20);
        let c: String = (0..60).map(|i| format!("{} {} 60 8 re S ", at(i).0, at(i).1)).collect();
        let notes: Vec<Object> = (0..60)
            .map(|i| {
                let look = m.form(dictionary! { "BBox" => ints(&[0, 0, 60, 8]) }, "0 0 60 8 re S");
                let (x, y) = at(i);
                m.d.add_object(dictionary! { "Type" => "Annot", "Subtype" => "Square", "Rect" => ints(&[x, y, x + 60, y + 8]), "AP" => dictionary! { "N" => look } }).into()
            })
            .collect();
        m.page(&c, helv(), dictionary! { "Annots" => notes });
    }
    m.done()
}

#[test]
fn long_documents_are_quick() {
    let b = long(400);
    let _alone = alone();
    let mut last = Work::now();
    let mut t = |what: &str, max: u128| {
        let ms = last.elapsed().as_millis();
        println!("400 pages: {what:<14} {ms:>5} ms");
        assert!(ms < max, "{what} took {ms} ms");
        last = Work::now();
    };
    let mut d = open(&b);
    t("open", 500);
    assert_eq!(d.info().pages.len(), 400);
    t("info", 500);
    for i in (0..400).step_by(40) {
        d.render(i, 1.5, None).unwrap();
    }
    t("render 10", 1500);
    d.rotate_pages(&[200], 1).unwrap();
    t("rotate one", 700);
    d.add_annot(300, &NewAnnot::Highlight { rects: vec![r(50.0, 50.0, 100.0, 12.0)], color: [255, 220, 0] }).unwrap();
    t("highlight", 1000);
    d.undo().unwrap();
    t("undo", 700);
    let b = d.to_bytes().unwrap();
    t("save", 700);
    d.redact(100, &[r(50.0, 40.0, 100.0, 12.0)]).unwrap();
    t("redact", 4000);
    let all: Vec<usize> = (0..400).collect();
    d.rotate_pages(&all, 1).unwrap();
    t("rotate all", 1500);
    d.move_pages(&[0, 1, 2], 397).unwrap();
    t("move 3", 1000);
    d.delete_pages(&[5, 6, 7]).unwrap();
    t("delete 3", 2500);
    assert_eq!(load(&d.extract(&[1, 100]).unwrap()).get_pages().len(), 2);
    t("extract 2", 2500);
    let other = open(&b);
    d.insert_doc(&other, 10).unwrap();
    t("insert 400", 5000);
    d.move_annot(0, 0, r(9., 9., 9., 9.)).unwrap_err();
    d.add_annot(0, &NewAnnot::Square { rect: r(50.0, 50.0, 100.0, 12.0), color: [255, 0, 0], width: 1. }).unwrap();
    d.move_annot(0, 0, r(9., 9., 9., 9.)).unwrap();
    t("add and move", 3000);
    d.text(700).unwrap();
    assert_eq!(d.search("Page 399 line 44").unwrap().len(), 2);
    t("search", 4000);
    assert_eq!(d.page_count(), 797);
    assert_eq!(open(&b).page_count(), 400);
}

/// The text that was read for one search serves the next.
#[test]
fn a_second_search_need_not_read_the_pages_again() {
    let _alone = alone();
    let b = long(300);
    let mut d = open(&b);
    let first = best(1, || assert_eq!(d.find(0..300, &words("Page 299 line 44")).unwrap().len(), 1));
    let again = best(3, || assert_eq!(d.find(0..300, &words("line 43")).unwrap().len(), 300));
    println!("300 pages: first search {first:?}, another {again:?}");
    assert!(again * 3 < first, "the first took {first:?}, another {again:?}");
}

/// A long search lets others go first, and goes on where it stopped.
#[test]
fn a_search_can_be_done_in_parts() {
    let _alone = alone();
    let mut d = open(&long(60));
    let all = d.find(0..60, &words("line 7 ")).unwrap();
    let mut d = open(&d.to_bytes().unwrap());
    let (mut from, mut parts, mut got) = (0, 0, vec![]);
    while from < 60 {
        let (some, next) = d.find_within(from..60, &words("line 7 "), Some(Duration::ZERO)).unwrap();
        assert!(next == from + 1, "{from} to {next}");
        got.extend(some);
        from = next;
        parts += 1;
    }
    assert_eq!((parts, got.len(), all.len()), (60, 60, 60));
    assert_eq!(serde_json::to_string(&got).unwrap(), serde_json::to_string(&all).unwrap());
}

/// The parts of the file are read once for all pages.
#[test]
fn looking_for_objects_reads_the_file_once() {
    let _alone = alone();
    let mut d = open(&many_parts(60));
    d.rotate_pages(&[59], 1).unwrap();
    let first = best(1, || assert_eq!(d.objects(0).unwrap().len(), 60));
    let more = best(1, || (1..21).for_each(|i| assert_eq!(d.objects(i).unwrap().len(), 60)));
    println!("objects of one page {first:?}, of 20 more {more:?}");
    assert!(more < first * 10, "one page took {first:?}, 20 more {more:?}");
    // What was kept is not used after a change.
    d.delete_object(3, 0).unwrap();
    assert_eq!(d.objects(3).unwrap().len(), 59);
    d.undo().unwrap();
    assert_eq!(d.objects(3).unwrap().len(), 60);
}

/// What was done while nobody waited is not done again, and is never what an older revision looked like.
#[test]
fn getting_ready_makes_the_next_change_quicker() {
    let _alone = alone();
    let b = many_parts(120);
    let note = || NewAnnot::Square { rect: r(50.0, 50.0, 100.0, 12.0), color: [255, 0, 0], width: 1. };
    let mut d = open(&b);
    let mut take = |ready: bool| {
        (0..3)
            .map(|_| {
                if ready {
                    assert!(!d.prepare(&|| true), "it did not stop");
                    assert!(d.prepare(&|| false));
                }
                let t = Work::now();
                d.add_annot(0, &note()).unwrap();
                t.elapsed()
            })
            .min()
            .unwrap()
    };
    let (cold, ready) = (take(false), take(true));
    println!("a comment {cold:?}, when ready {ready:?}");
    assert!(ready * 2 < cold, "{cold:?} without getting ready, {ready:?} with it");
    assert_eq!(d.annots(0).unwrap().len(), 66);
    for n in (60..66).rev() {
        d.prepare(&|| false);
        d.undo().unwrap();
        assert_eq!(d.annots(0).unwrap().len(), n);
        assert_eq!(open(&d.to_bytes().unwrap()).annots(0).unwrap().len(), n);
    }
}

/// Only the page that was used longest ago is closed when there are too many, so the one before is still open.
#[test]
fn going_back_a_page_does_not_read_it_again() {
    let _alone = alone();
    let mut m = Mk::new();
    // Beside the page, so that reading takes long and drawing does not.
    let c = "-90 -90 5 5 re f ".repeat(20_000);
    for _ in 0..28 {
        m.page(&c, helv(), dictionary! {});
    }
    let mut d = open(&m.done());
    let mut turn = |i: usize| best(1, || drop(d.render(i, 0.1, None).unwrap()));
    // 24 pages stay open, so the 25th closes one.
    for i in 0..20 {
        turn(i);
    }
    let read: Duration = (20..28).map(&mut turn).sum();
    let back: Duration = (20..28).rev().map(&mut turn).sum();
    println!("8 pages for the first time {read:?}, and back {back:?}");
    assert!(back * 5 < read, "{read:?} for the first time, {back:?} back");
}

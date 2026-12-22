//! Reads the text of scanned pages: ocr IN.pdf OUT.pdf [LANGUAGE...]
use engine::*;
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let e = Engine::new(&std::path::Path::new("vendor").join(LIBRARY))?;
    let mut d = e.open(a[0].as_ref(), None)?;
    let mut all = vec![];
    for i in 0..d.page_count() {
        let t = std::time::Instant::now();
        let kind = d.page_kind(i)?;
        let r = d.read_page(i, &a[2..])?;
        println!("page {} {kind:?}: {} words, turns {}, tilt {:.2}, shrink {:.3}, {:?}", i + 1, r.words.len(), r.turns, r.tilt, r.shrink, t.elapsed());
        for w in &r.words {
            println!("  {:3} {:6.1} {:6.1} {:6.1} {:5.1} {:5.1} {}{}", w.sure, w.x, w.y, w.w, w.h, w.angle, w.text, if w.blank { "_" } else { "" });
        }
        all.push(r);
    }
    d.add_readings(&all, true)?;
    d.save(a[1].as_ref())
}

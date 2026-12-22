//! Turns files of other kinds into one PDF: typeset OUT.pdf IN...  (or an empty page: lined, grid, dots, letter, invoice)
use engine::*;
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let e = Engine::new(&std::path::Path::new("vendor").join(LIBRARY))?;
    let mut out: Option<Doc> = None;
    for f in &a[1..] {
        let t = std::time::Instant::now();
        let path = std::path::Path::new(f);
        let pattern = |p| e.new_doc(595.28, 841.89, 2, p);
        let d = match f.as_str() {
            "lined" => pattern(Pattern::Lined)?,
            "grid" => pattern(Pattern::Grid)?,
            "dots" => pattern(Pattern::Dots)?,
            "letter" => pattern(Pattern::Letter)?,
            "invoice" => pattern(Pattern::Invoice)?,
            _ if Way::of(path) == Some(Way::Office) => {
                let mut h = Helper::start(path)?;
                loop {
                    if let Some(p) = h.poll()? {
                        break e.read_file(&p, None, &Paper::default())?;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(100));
                }
            }
            _ => e.read_file(path, None, &Paper::default())?,
        };
        println!("{f}: {} pages in {:?}", d.page_count(), t.elapsed());
        match &mut out {
            Some(o) => drop(o.insert_doc(&d, usize::MAX)?),
            None => out = Some(d),
        }
    }
    out.unwrap().save(a[0].as_ref())
}

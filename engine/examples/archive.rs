//! archive LEVEL OUTDIR FILE... : saves copies for archiving, and says what came of it. LEVEL is a1b, a2b, a2u or a3b.
use engine::{Engine, Help, Standard};
use std::path::Path;

fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let level = Standard::ALL.into_iter().find(|s| format!("{s:?}").to_lowercase() == a[0]).expect("a1b, a2b, a2u or a3b");
    let e = Engine::new(&Path::new("vendor").join(engine::LIBRARY))?;
    for file in &a[2..] {
        let short = Path::new(file).file_stem().unwrap().to_string_lossy().into_owned();
        let start = std::time::Instant::now();
        let mut d = match e.open(file.as_ref(), None) {
            Ok(d) => d,
            Err(e) => {
                println!("{short}: does not open: {e}");
                continue;
            }
        };
        let mut pictures: Vec<usize> = vec![];
        for round in 0..2 {
            d.archive_start(level, &pictures)?;
            for p in &pictures {
                d.archive_picture(*p)?;
            }
            let c = match d.archive_build() {
                Ok(c) => c,
                Err(e) => {
                    println!("{short}: {e:#}");
                    break;
                }
            };
            let differ: Vec<usize> = (0..d.page_count()).filter(|p| !d.archive_look(*p).unwrap()).collect();
            println!("{short} round {round}: {} pages, {} pictures, {:?}", d.page_count(), pictures.len(), start.elapsed());
            c.notes.iter().for_each(|n| println!("    note {:?} {}", &n.pages[..n.pages.len().min(6)], n.text));
            c.faults.iter().for_each(|f| println!("    FAULT {:?} {} {:?} {}", f.help, f.rule, &f.pages[..f.pages.len().min(6)], f.text));
            if !differ.is_empty() {
                println!("    DIFFERENT {differ:?}");
            }
            let mut wrong: Vec<usize> = c.faults.iter().filter(|f| f.help == Help::Picture).flat_map(|f| f.pages.clone()).chain(differ).collect();
            wrong.sort();
            wrong.dedup();
            if c.faults.is_empty() && wrong.is_empty() {
                d.archive_save(&Path::new(&a[1]).join(format!("{short}-{}.pdf", a[0])))?;
                break;
            }
            pictures = wrong;
        }
    }
    Ok(())
}

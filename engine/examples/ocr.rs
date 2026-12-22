//! Shows how certain the words of a page are: ocr FILE LANGUAGE...
use engine::*;
fn main() -> anyhow::Result<()> {
    std::thread::spawn(run).join().unwrap()
}
fn run() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let e = Engine::new(&std::path::Path::new("vendor").join(LIBRARY))?;
    for l in &a[1..] {
        let mut d = e.open(a[0].as_ref(), None)?;
        let r = d.read_page(0, &if l == "auto" { vec![] } else { l.split('+').map(str::to_owned).collect::<Vec<_>>() })?;
        let mut n = std::collections::BTreeMap::new();
        r.words.iter().for_each(|w| *n.entry(w.sure).or_insert(0) += 1);
        println!("{l}: {n:?} {}", r.words.iter().map(|w| w.text.as_str()).collect::<Vec<_>>().join(" "));
    }
    Ok(())
}

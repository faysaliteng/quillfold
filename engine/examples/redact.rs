//! redact FILE PAGE WORD OUT.png : redacts a word, for looking at the result.
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let e = engine::Engine::new(&std::path::Path::new("vendor").join(engine::LIBRARY))?;
    let mut d = e.open(a[0].as_ref(), None)?;
    let p: usize = a[1].parse()?;
    let r = d.search(&a[2])?.iter().find(|h| h.page == p).unwrap().rects.clone();
    println!("{r:?}");
    d.redact(p, &r)?;
    std::fs::write(&a[3], d.page_png(p, 144.0)?)?;
    std::fs::write(a[3].replace(".png", ".pdf"), d.to_bytes()?)?;
    Ok(())
}

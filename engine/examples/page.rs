//! page FILE PAGE DPI OUT.png : draws a page.
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let e = engine::Engine::new(&std::path::Path::new("vendor").join(engine::LIBRARY))?;
    let mut d = e.open(a[0].as_ref(), None)?;
    std::fs::write(&a[3], d.page_png(a[1].parse()?, a[2].parse()?)?)?;
    Ok(())
}

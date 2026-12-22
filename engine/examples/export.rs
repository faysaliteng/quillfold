//! Turns a PDF into another kind of file: export IN.pdf OUT.docx
use engine::*;
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let e = Engine::new(&std::path::Path::new("vendor").join(LIBRARY))?;
    let mut d = e.open(a[0].as_ref(), None)?;
    for out in &a[1..] {
        let to = Target::from_ending(out.rsplit('.').next().unwrap()).unwrap();
        let leaves = (0..d.page_count()).map(|i| d.export_page(i, to)).collect::<anyhow::Result<Vec<_>>>()?;
        println!("{out} {:?}", export_write(leaves, to, out.as_ref(), "Test"));
    }
    Ok(())
}

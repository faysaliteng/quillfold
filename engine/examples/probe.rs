//! Prints the blocks of a page, optionally after an edit: probe FILE PAGE [FIND REPLACE] [OUT.png]
use engine::*;
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let e = Engine::new(&std::path::Path::new("vendor").join(engine::LIBRARY))?;
    let mut d = e.open(a[0].as_ref(), None)?;
    let page: usize = a[1].parse()?;
    if a.len() > 4 {
        let b = d.blocks(page)?;
        let b = b.iter().find(|b| b.lines.iter().any(|l| l.text.contains(&a[2]))).expect("not found");
        let t = b.lines.iter().map(|l| l.text.clone()).collect::<Vec<_>>().join("\n").replacen(&a[2], &a[3], 1);
        let s = std::time::Instant::now();
        d.edit_block(page, b.id, &t, &Restyle::default())?;
        eprintln!("edit took {:?}", s.elapsed());
        std::fs::write(&a[4], d.page_png(page, 110.0)?)?;
    }
    for b in d.blocks(page)? {
        println!("#{} {} {:.0} b{} i{} @{:.0},{:.0} {:.0}x{:.0} {}", b.id, b.family, b.size, b.bold, b.italic, b.rect.x, b.rect.y, b.rect.w, b.rect.h, if b.editable { "" } else { "LOCKED" });
        for l in b.lines {
            println!("    {}", l.text);
        }
    }
    Ok(())
}

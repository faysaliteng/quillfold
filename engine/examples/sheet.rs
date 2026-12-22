//! sheet FILE PAGE WORD : what the window is told about the paragraph with this word.
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let e = engine::Engine::new(&std::path::Path::new("vendor").join(engine::LIBRARY))?;
    let mut d = e.open(a[0].as_ref(), None)?;
    let page = a[1].parse()?;
    let b = d.blocks(page)?.into_iter().find(|b| b.lines.iter().any(|l| l.text.contains(&a[2]))).unwrap();
    let t = std::time::Instant::now();
    let s = d.sheet(page, &[b.id], &[])?;
    println!("{:?}, {} right {} room {}, fonts {:?}", t.elapsed(), s.align, s.right, s.room, s.fonts.iter().map(|f| f.1.len()).collect::<Vec<_>>());
    for l in &s.lines {
        println!("x {:.2} y {:.2} w {:.2} soft {}", l.x, l.y, l.w, l.soft);
        for r in &l.runs {
            println!("    {:?} at {:?} x {:.2} w {:.2} ls {:.3} ws {:.3} {} {} size {:.2} rise {:.2} wide {:.2} font {}", r.text, r.at, r.x, r.w, r.ls, r.ws, r.family, if r.bold { "bold" } else { "" }, r.size, r.rise, r.wide, r.font.is_some());
        }
    }
    Ok(())
}

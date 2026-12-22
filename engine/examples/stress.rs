//! Edits every paragraph of some pages, one at a time, and reports refusals: stress FILE FROM TO
use engine::*;
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let e = Engine::new(&std::path::Path::new("vendor").join(engine::LIBRARY))?;
    let mut d = e.open(a[0].as_ref(), None)?;
    let (from, to) = (a[1].parse::<usize>()?, a[2].parse::<usize>()?.min(d.page_count()));
    let (mut ok, mut no, mut locked, mut slow) = (0, 0, 0, 0u128);
    let t = std::time::Instant::now();
    for page in from..to {
        for id in 0..d.blocks(page)?.len() {
            let b = d.blocks(page)?[id].clone();
            if !b.editable {
                locked += 1;
                continue;
            }
            let text = b.lines.iter().map(|l| l.text.clone()).collect::<Vec<_>>().join("\n");
            let s = std::time::Instant::now();
            match d.edit_block(page, id, &(text.replacen(' ', "zz ", 1) + "Q"), &Restyle::default()) {
                Ok(()) => {
                    slow = slow.max(s.elapsed().as_millis());
                    ok += 1;
                    if ok % 25 == 0 {
                        d.save(std::path::Path::new(&format!("{}.p{page}.pdf", a[3])))?;
                    }
                    d.undo()?;
                }
                Err(e) => {
                    no += 1;
                    println!("p{page} #{id} {:?}: {e}", text.chars().take(70).collect::<String>());
                }
            }
        }
    }
    println!("{} pages {from}-{to}: ok {ok}, refused {no}, locked {locked}, slowest {slow} ms, total {:.0?}", a[0], t.elapsed());
    Ok(())
}

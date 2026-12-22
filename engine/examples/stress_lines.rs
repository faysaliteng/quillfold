//! Gives a word of every paragraph a new look and types another one, and reports refusals: stress_lines FILE FROM TO
use engine::*;
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let e = Engine::new(&std::path::Path::new("vendor").join(engine::LIBRARY))?;
    let mut d = e.open(a[0].as_ref(), None)?;
    let (from, to) = (a[1].parse::<usize>()?, a[2].parse::<usize>()?.min(d.page_count()));
    let (mut ok, mut no, mut slow, mut read) = (0, 0, 0u128, 0u128);
    for page in from..to {
        for b in d.blocks(page)?.into_iter().filter(|b| b.editable) {
            let t = std::time::Instant::now();
            let s = d.sheet(page, &[b.id], &[])?;
            read = read.max(t.elapsed().as_millis());
            let mut lines: Vec<NewLine> = s.lines.iter().map(|l| NewLine { x: l.x, y: l.y, pieces: l.runs.iter().map(|r| Piece { text: r.text.clone(), at: Some(r.at), ..Piece::default() }).collect(), ..NewLine::default() }).collect();
            lines[0].pieces[0].style.under = Some(true);
            lines[0].pieces[0].style.basic.color = Some([200, 0, 0]);
            lines.last_mut().unwrap().pieces.push(Piece { text: "Q".into(), like: Some(s.lines.last().unwrap().runs[0].at), ..Piece::default() });
            let t = std::time::Instant::now();
            match d.set_lines(page, &[b.id], &Lines { lines, ..Lines::default() }) {
                Ok(()) => {
                    slow = slow.max(t.elapsed().as_millis());
                    ok += 1;
                    d.undo()?;
                }
                Err(e) => {
                    no += 1;
                    println!("p{page} #{} {:?}: {e}", b.id, b.lines[0].text.chars().take(70).collect::<String>());
                }
            }
        }
    }
    println!("{} pages {from}-{to}: ok {ok}, refused {no}, slowest reading {read} ms, writing {slow} ms", a[0]);
    Ok(())
}

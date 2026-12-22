//! Shows what pages are made of: layout FILE [PAGE]
use engine::*;
fn show(p: &Para, deep: usize) {
    println!("{:deep$}P {:?} {}x{:.1} first {:.0} left {:.0} before {:.0} lead {:.1} {}{:?}", "", p.align, p.lines, p.size, p.first, p.left, p.before, p.lead, p.item.as_ref().map_or(String::new(), |i| format!("[{} {:?} L{}] ", i.sign, i.number, i.level)), p.runs.iter().map(|r| format!("{}{}{}{}{}", if r.look.bold { "*" } else { "" }, if r.look.italic { "/" } else { "" }, if r.underline { "_" } else { "" }, if r.link.is_some() { "@" } else { "" }, r.text)).collect::<Vec<_>>());
}
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let e = Engine::new(&std::path::Path::new("vendor").join(LIBRARY))?;
    let mut d = e.open(a[0].as_ref(), None)?;
    let pages = a.get(1).map_or(0..d.page_count(), |p| { let p: usize = p.parse().unwrap(); p - 1..p });
    for i in pages {
        let s = d.sheet(i)?;
        println!("== page {} {}x{} scanned {}", i + 1, s.w, s.h, s.scanned);
        for b in &s.bands {
            println!("BAND {} columns", b.columns.len());
            for c in &b.columns {
                println!(" COLUMN {:.0}-{:.0}", c.x0, c.x1);
                for p in &c.parts {
                    match p {
                        Part::Para(p) => show(p, 2),
                        Part::Picture(i) => println!("  PICTURE {:?} {} bytes jpeg {}", i.rect, i.data.len(), i.jpeg),
                        Part::Rule(r, _) => println!("  RULE {:?}", r),
                        Part::Table(t) => {
                            println!("  TABLE ruled {} {:?}", t.ruled, t.widths.iter().map(|w| *w as i32).collect::<Vec<_>>());
                            for r in &t.rows {
                                println!("    | {}", r.cells.iter().map(|c| format!("{}{}{}", c.text().replace('\n', "/"), if c.columns > 1 { format!(" <{}>", c.columns) } else { String::new() }, if c.rows > 1 { format!(" ^{}^", c.rows) } else { String::new() })).collect::<Vec<_>>().join(" | "));
                            }
                        }
                    }
                }
            }
        }
        s.leaning.iter().for_each(|p| show(p, 1));
    }
    Ok(())
}

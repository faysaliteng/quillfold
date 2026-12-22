//! stress2 FILE FROM TO : moves and deletes objects, and redacts words and odd areas, on every page.
use engine::*;
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let e = Engine::new(&std::path::Path::new("vendor").join(engine::LIBRARY))?;
    let mut d = e.open(a[0].as_ref(), None)?;
    let (from, to): (usize, usize) = (a[1].parse()?, a[2].parse()?);
    let mut n = std::collections::BTreeMap::<String, usize>::new();
    let mut slow = 0;
    for p in from..to.min(d.page_count()) {
        let size = d.info().pages[p];
        let objs = d.objects(p)?;
        let step = (objs.len() / 8).max(1);
        let mut acts: Vec<(String, Box<dyn Fn(&mut Doc) -> anyhow::Result<()>>)> = vec![];
        for o in objs.iter().step_by(step).cloned() {
            let (o2, id) = (o.clone(), o.id);
            acts.push((format!("move {o2:?}"), Box::new(move |d| d.move_object(p, id, Rect { x: o2.rect.x + 9.0, y: o2.rect.y + 14.0, ..o2.rect }))));
            acts.push((format!("delete {o:?}"), Box::new(move |d| d.delete_object(p, id))));
        }
        let words: Vec<String> = d.text(p)?.split_whitespace().filter(|w| w.chars().count() > 3).step_by(90).take(6).map(str::to_owned).collect();
        for w in words {
            acts.push((format!("redact word {w}"), Box::new(move |d| {
                let Some(h) = d.search(&w)?.into_iter().find(|h| h.page == p) else { return Ok(()) };
                d.redact(p, &h.rects)
            })));
        }
        for k in 0..4 {
            let r = Rect { x: size.0 * (0.1 + 0.17 * k as f32), y: size.1 * (0.12 + 0.21 * k as f32), w: size.0 * 0.23, h: size.1 * 0.09 };
            acts.push((format!("redact {r:?}"), Box::new(move |d| d.redact(p, &[r]))));
        }
        for (name, f) in acts {
            let t = std::time::Instant::now();
            let r = f(&mut d);
            slow = slow.max(t.elapsed().as_millis());
            let kind = name.split([' ', ':']).next().unwrap();
            match r {
                Ok(()) => {
                    *n.entry(format!("{kind} ok")).or_default() += 1;
                    d.undo()?;
                }
                Err(e) => {
                    *n.entry(format!("{kind} refused")).or_default() += 1;
                    println!("p{p} {name}: {e}");
                }
            }
        }
    }
    println!("{} {from}-{to}: {n:?}, slowest {slow} ms", a[0]);
    Ok(())
}

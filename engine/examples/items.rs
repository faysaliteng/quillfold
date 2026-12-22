//! items FILE PAGE [ID] : lists pictures and drawings.
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let mut d = engine::Engine::new(&std::path::Path::new("vendor").join(engine::LIBRARY))?.open(a[0].as_ref(), None)?;
    let p: usize = a[1].parse()?;
    let o = d.objects(p)?;
    if let Some(id) = a.get(2) {
        let id: usize = id.parse()?;
        let r = o.iter().find(|o| o.id == id).unwrap().rect;
        println!("{r:?} {:?}", d.move_object(p, id, engine::Rect { x: r.x + 9.0, y: r.y + 14.0, ..r }));
    } else {
        o.iter().for_each(|o| println!("{o:?}"));
    }
    Ok(())
}

use engine::*;
fn main() -> anyhow::Result<()> {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let e = Engine::new(&std::path::Path::new("vendor").join(LIBRARY))?;
    let mut d = e.open(a[0].as_ref(), None)?;
    let hit = d.search("invoice")?[0].rects[0];
    println!("{hit:?}");
    d.redact(0, &[hit])?;
    println!("{:?}", d.read_words(0)?.iter().map(|w| w.text.clone()).collect::<Vec<_>>());
    d.save(a[1].as_ref())
}

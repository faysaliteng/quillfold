//! Lists the system fonts that have a character, and how they would shape a word: fonts WORD
fn main() {
    let w = std::env::args().nth(1).unwrap();
    let mut db = fontdb::Database::new();
    db.load_system_fonts();
    for f in db.faces() {
        db.with_face_data(f.id, |d, i| {
            let Ok(t) = ttf_parser::Face::parse(d, i) else { return };
            if w.chars().all(|c| t.glyph_index(c).is_some_and(|g| g.0 != 0)) {
                let face = rustybuzz::Face::from_slice(d, i).unwrap();
                let mut b = rustybuzz::UnicodeBuffer::new();
                b.push_str(&w);
                b.guess_segment_properties();
                let g = rustybuzz::shape(&face, &[], b);
                let scripts: Vec<String> = t.tables().gsub.map(|g| g.scripts.into_iter().map(|s| s.tag.to_string()).collect()).unwrap_or_default();
                println!("{:32} w{} glyf={} var={} morx={} glyphs={} {}", f.post_script_name, f.weight.0, t.tables().glyf.is_some(), t.is_variable(), t.tables().morx.is_some(), g.len(), scripts.join(","));
            }
        });
    }
}

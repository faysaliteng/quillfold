//! Prints the content stream of a page: ops FILE PAGE
fn main() {
    let a: Vec<String> = std::env::args().collect();
    let d = lopdf::Document::load(&a[1]).unwrap();
    let id = d.get_pages()[&(a[2].parse::<u32>().unwrap() + 1)];
    println!("{}", String::from_utf8_lossy(&d.get_page_content(id)));
}

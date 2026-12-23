//! The list of cross references: the words of a link, and the words it leads to.
mod kit;
use kit::*;

fn pages(turn: i64, crop: bool) -> Vec<u8> {
    let mut mk = Mk::new();
    for i in 0..3 {
        let mut more = dictionary! { "Rotate" => turn };
        if crop {
            more.set("CropBox", ints(&[40, 30, 580, 760]));
        }
        let text = format!("{} {} {}", text_at(100, 600, &format!("See part {} for more", 3 - i)), text_at(100, 500, &format!("Heading of page {}", i + 1)), text_at(100, 300, "Lower down"));
        mk.page(&text, dictionary! { "Font" => dictionary! { "F1" => helv() } }, more);
    }
    mk.done()
}

#[test]
fn references_tell_their_words_and_where_they_lead() {
    for turn in [0, 90, 180, 270] {
        for crop in [false, true] {
            let what = format!("rotation {turn}, crop {crop}");
            let mut d = open(&pages(turn, crop));
            let find = |d: &mut Doc, page: usize, t: &str| d.search_in(page..page + 1, t).unwrap().remove(0).rects[0];
            let from = find(&mut d, 0, "part 3");
            let to = find(&mut d, 2, "Lower down");
            // One to a place, one to a page, one to the web, and one over an empty area.
            d.add_link(0, &[from], &Target::Page(Place { page: 2, y: Some(to.y - 3.0) })).unwrap();
            let see = find(&mut d, 0, "See");
            d.add_link(0, &[see], &Target::Page(Place { page: 1, y: None })).unwrap();
            let more = find(&mut d, 0, "more");
            d.add_link(0, &[more], &Target::Web { url: "https://example.org/".into() }).unwrap();
            let low = find(&mut d, 0, "Lower down");
            d.add_link(0, &[r(low.x + 40.0, low.y + 120.0, 30.0, 20.0)], &Target::Page(Place { page: 1, y: None })).unwrap();
            let mut e = open(&d.to_bytes().unwrap());
            let all = e.cross_refs(0).unwrap();
            let words: Vec<_> = all.iter().map(|x| (x.text.as_str(), x.to.page)).collect();
            assert_eq!(words, [("part 3", 2), ("See", 1), ("", 1)], "{what}");
            assert!(close(all[0].rect, from, 2.0), "{what}: {:?} {from:?}", all[0].rect);
            assert_eq!(all[1].toward, "See part 2 for more", "{what}");
            if turn == 0 {
                // Which line stands at a height is plain only where the text is upright.
                assert_eq!(all[0].toward, "Lower down", "{what}");
            }
            assert!(!all[0].toward.is_empty() && e.cross_refs(1).unwrap().is_empty(), "{what}");
        }
    }
}

#[test]
fn long_words_are_cut_and_damaged_places_left_out() {
    let mut d = open(&one(&text_at(20, 400, &"word ".repeat(60)), dictionary! {}));
    d.add_link(0, &[r(0.0, 380.0, 612.0, 24.0)], &Target::Page(Place { page: 0, y: None })).unwrap();
    let all = d.cross_refs(0).unwrap();
    assert!(all[0].text.chars().count() <= 121 && all[0].toward.ends_with('…'), "{all:?}");
    assert!(d.cross_refs(7).is_err());
}

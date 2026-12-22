//! Talking about comments: answers, and what a reviewer decided.
use crate::{drawn::*, file::*, lock, Doc};
use anyhow::{bail, Result};
use lopdf::{dictionary, text_string, Dictionary, Object, Stream};

/// What a comment can be marked as. The names are the ones that the PDF standard gives.
const STATES: [&str; 5] = ["None", "Accepted", "Rejected", "Cancelled", "Completed"];

impl Doc {
    pub fn add_reply(&mut self, page: usize, id: usize, text: &str) -> Result<()> {
        if text.trim().is_empty() {
            bail!("Write an answer first.");
        }
        self.change("Reply", lock::COMMENT, |d| d.answer(page, id, text.trim(), None))
    }
    /// Marks a comment as accepted, completed and so on. A new decision of the same person replaces the old one.
    pub fn set_state(&mut self, page: usize, id: usize, state: &str) -> Result<()> {
        if !STATES.contains(&state) {
            bail!("That state is not known.");
        }
        self.change("Set status", lock::COMMENT, |d| {
            let me = d.author.clone();
            let id = d.surgery(|f| {
                let to = annot_id(f, page, id)?;
                let p = f.page_iter().nth(page).unwrap();
                let all = list(f, f.get_dictionary(p)?, "Annots");
                let old: Vec<bool> = all
                    .iter()
                    .map(|a| f.dereference(a).ok().and_then(|a| a.1.as_dict().ok()).is_some_and(|a| a.get(b"IRT").and_then(Object::as_reference).ok() == Some(to) && a.has(b"State") && string(f, a, "T") == me))
                    .collect();
                let mut gone = Ids::new();
                drop_annots(f, p, &|i| old[i], &mut gone)?;
                purge(f, &gone);
                Ok(id - old[..id].iter().filter(|o| **o).count())
            })?;
            if state == "None" {
                return Ok(());
            }
            let said = if me.is_empty() { state.to_owned() } else { format!("{state} set by {me}") };
            d.answer(page, id, &said, Some(state))
        })
    }
    fn answer(&mut self, page: usize, id: usize, text: &str, state: Option<&str>) -> Result<()> {
        let mut x = Dictionary::new();
        self.sign_off(&mut x, true);
        self.surgery(|f| {
            let to = annot_id(f, page, id)?;
            let rect = f.get_dictionary(to)?.get(b"Rect")?.clone();
            x.set("Subtype", "Text");
            x.set("Rect", rect);
            x.set("IRT", to);
            x.set("RT", "R");
            x.set("Name", "Comment");
            x.set("Contents", text_string(text));
            // Answers are read in the list of comments, and must not cover the page with icons of their own.
            let none = f.add_object(Stream::new(dictionary! { "Type" => "XObject", "Subtype" => "Form", "BBox" => reals([0.0; 4]), "Resources" => Dictionary::new() }, vec![]));
            x.set("AP", dictionary! { "N" => none });
            x.set("F", 28);
            if let Some(s) = state {
                x.set("StateModel", text_string("Review"));
                x.set("State", text_string(s));
                x.set("F", 30);
            }
            hang(f, page, x).map(|_| ())
        })
    }
}

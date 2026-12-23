//! What the assistant needs from a document. The rest is in `crate::ai`.
use super::Done;
use crate::ai::{self, Basket, Piece};
use crate::arg;
use anyhow::{bail, Result};
use engine::{Doc, Engine};
use serde::Deserialize;
use serde_json::Value;

#[derive(Deserialize)]
struct Chosen {
    page: usize,
    text: String,
}

pub fn run(_: &Engine, d: &mut Doc, cmd: &str, a: &Value) -> Result<Option<Done>> {
    Ok(Some(match cmd {
        // Takes the text of a few pages, or text that was chosen, and keeps it for the next question.
        "ai_gather" => {
            if !d.may_take_text() {
                bail!("The author of this document does not allow its text to be copied, so it cannot be sent to an assistant.");
            }
            let mut more = Basket::default();
            for page in arg::<Option<Vec<usize>>>(a, "pages")?.unwrap_or_default() {
                let text = d.text(page)?;
                if text.trim().is_empty() {
                    more.empty.push(page);
                } else {
                    more.pieces.push(Piece { page, id: 0, text });
                }
            }
            let chosen = arg::<Option<Vec<Chosen>>>(a, "texts")?.unwrap_or_default();
            more.pieces.extend(chosen.into_iter().enumerate().filter(|(_, c)| !c.text.trim().is_empty()).map(|(id, c)| Piece { page: c.page, id, text: c.text }));
            Done::Told(ai::gather(arg(a, "basket")?, more)?)
        }
        _ => return Ok(None),
    }))
}

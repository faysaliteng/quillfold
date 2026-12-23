//! What the assistant needs from a document. The rest is in `crate::ai`.
use super::Done;
use crate::ai::{self, Basket, Piece};
use crate::arg;
use anyhow::{bail, Result};
use engine::{Doc, Engine, NewWording};
use serde::Deserialize;
use serde_json::{json, Value};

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
        // The same by paragraphs, whose places are kept. Tells which ones cannot get other words.
        "ai_wordings" => {
            if !d.may_take_text() || !d.may_change_text() {
                bail!("The author of this document does not allow its text to be copied and changed, so it cannot be translated in its place.");
            }
            let (mut more, mut left) = (Basket::default(), vec![]);
            for page in arg::<Vec<usize>>(a, "pages")? {
                let all = d.wordings(page)?;
                if all.is_empty() {
                    more.empty.push(page);
                }
                for w in all {
                    if w.editable {
                        more.pieces.push(Piece { page, id: w.id, text: w.text });
                    } else {
                        left.push(json!({ "page": page, "text": w.text, "why": "This text is drawn in a way that cannot be edited." }));
                    }
                }
            }
            let mut sum = ai::gather(arg(a, "basket")?, more)?;
            sum["left"] = json!(left);
            Done::Told(sum)
        }
        "ai_twin" => Done::Doc(d.twin(&arg::<String>(a, "name")?)?),
        // Puts the new words for one page in their places, as one step.
        "ai_place" => Done::Changed(json!({ "left": d.put_wordings(arg(a, "page")?, &arg::<Vec<NewWording>>(a, "wordings")?)? })),
        "ai_language" => {
            d.set_language(&arg::<String>(a, "code")?)?;
            Done::Changed(json!({}))
        }
        _ => return Ok(None),
    }))
}

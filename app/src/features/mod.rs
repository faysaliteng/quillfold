//! Commands of the bigger tools, one file for each area. `Session::dispatch` hands over what it does not know itself.
use anyhow::Result;
use engine::{Doc, Engine};
use serde_json::Value;

pub mod ai;
pub mod archive;
pub mod comments;
pub mod convert;
pub mod edit;
pub mod forms;
pub mod marks;
pub mod output;
pub mod pages;
pub mod places;
pub mod secure;
pub mod window;

/// What a command did.
pub enum Done {
    /// It changed the document. The value holds more facts for the window: an object, or null.
    Changed(Value),
    /// It only looked, or wrote another file.
    Told(Value),
    /// The contents of a file that is inside the document or goes into it.
    File(Vec<u8>),
    /// It took another document out of this one, to be shown on its own.
    Doc(Doc),
}

/// What a command that needs no open document did.
pub enum Made {
    /// A new document, to be shown in a tab of its own.
    Doc(Doc),
    Told(Value),
}

/// Runs a command that needs no open document. None if it is not one of those.
pub fn make(engine: &Engine, cmd: &str, a: &Value) -> Result<Option<Made>> {
    if let Some(made) = forms::make(cmd, a)? {
        return Ok(Some(made));
    }
    match convert::make(engine, cmd, a)? {
        None => output::make(engine, cmd, a),
        done => Ok(done),
    }
}
/// Runs a command on an open document. None if no area knows it.
pub fn run(engine: &Engine, d: &mut Doc, cmd: &str, a: &Value) -> Result<Option<Done>> {
    for area in [edit::run, pages::run, marks::run, forms::run, convert::run, secure::run, output::run, archive::run, comments::run, window::run, ai::run] {
        if let Some(done) = area(engine, d, cmd, a)? {
            return Ok(Some(done));
        }
    }
    Ok(None)
}

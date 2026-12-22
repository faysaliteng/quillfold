//! Watermarks, headers, page numbers, cropping, splitting, compressing and cleaning up.
use super::Done;
use anyhow::Result;
use engine::{Doc, Engine};
use serde_json::Value;

pub fn run(_engine: &Engine, _d: &mut Doc, cmd: &str, _a: &Value) -> Result<Option<Done>> {
    #[allow(clippy::match_single_binding)]
    match cmd {
        _ => Ok(None),
    }
}

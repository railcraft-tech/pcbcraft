//! `mark`: marks drawn on a board picture by the command that makes it.
//! Scripts draw the same marks through `Image`.

use anyhow::{Context, Result};
use pcbcraft_application::overlay::mark_from_json;
use pcbcraft_domain::geometry::PixelFrame;
use pcbcraft_domain::overlay::Mark;
use pcbcraft_render::paint_marks;
use serde_json::Value;

/// Parse the marks first, so a bad one fails before the picture is rendered.
pub fn parse(values: &[Value]) -> Result<Vec<Mark>> {
    values
        .iter()
        .enumerate()
        .map(|(index, value)| mark_from_json(value).with_context(|| format!("mark {}", index + 1)))
        .collect()
}

/// `png` with `marks` painted through `frame`.
pub fn paint(png: Vec<u8>, frame: &PixelFrame, marks: &[Mark]) -> Result<Vec<u8>> {
    if marks.is_empty() {
        return Ok(png);
    }
    paint_marks(&png, Some(frame), marks)
}

/// Clap parser for `--mark '{"kind": "arrow", ...}'`.
pub fn mark_json(text: &str) -> Result<Value, String> {
    serde_json::from_str(text).map_err(|err| format!("a mark is a JSON object: {err}"))
}

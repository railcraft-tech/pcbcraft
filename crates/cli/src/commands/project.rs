//! `pcbcraft project`: what comes before there is a board.

use std::path::{Path, PathBuf};

use clap::Args;
use pcbcraft_kicad::new_project::create;
use serde::Deserialize;
use serde_json::json;

use super::output::Outcome;

#[derive(Debug, Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProjectNewArgs {
    /// Name of the project, or a path that ends in it, such as boards/amplifier.
    /// Folders on the way are made.
    name: PathBuf,
}

pub fn new(cwd: &Path, args: &ProjectNewArgs) -> Outcome {
    Outcome::from_result(create(cwd, &args.name).and_then(|project| {
        Outcome::json(json!({
            "project": project.pro,
            "schematic": project.schematic,
            "board": project.board,
        }))
    }))
}

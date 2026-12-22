use std::path::Path;

use anyhow::{Context, Result};
use pcbcraft_application::net::{dump_json, render_dump, use_direct_links};
use pcbcraft_application::ports::BoardSource;
use pcbcraft_kicad::net::load_graph;
use pcbcraft_kicad::project::resolve_in;
use pcbcraft_kicad::saved::SavedFile;
use pcbcraft_kicad::KiCad;

use super::args::{NetDumpArgs, OutputFormat};
use super::output::Outcome;

pub fn dump(cwd: &Path, args: &NetDumpArgs) -> Outcome {
    Outcome::from_result(dump_result(cwd, args))
}

fn dump_result(cwd: &Path, args: &NetDumpArgs) -> Result<Outcome> {
    let project = resolve_in(cwd, args.project.as_deref(), None, None)?;
    let files: Vec<SavedFile> = [&project.schematic, &project.board]
        .into_iter()
        .flatten()
        .map(|path| SavedFile::of(path))
        .collect();
    let kicad = KiCad::from_env();
    let mut graph = load_graph(&kicad.cli, &project)?;
    let board = project.board.as_ref().context("the project has no board")?;
    let layout = kicad.tracks(board)?;
    use_direct_links(&mut graph, &args.name, &layout);
    let routed = layout.routed(&args.name);
    let outcome = match args.format {
        OutputFormat::Json => Outcome::json(dump_json(&graph, &args.name, &routed)?)?,
        _ => Outcome::text(render_dump(&graph, &args.name, &routed)?),
    };
    Ok(outcome.about(files))
}

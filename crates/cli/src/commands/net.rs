use std::path::Path;

use std::fs;

use anyhow::{Context, Result};
use pcbcraft_application::net::use_direct_links;
use pcbcraft_kicad::geometry::parse_tracks;
use pcbcraft_kicad::net::load_graph;
use pcbcraft_kicad::project::resolve_in;
use pcbcraft_kicad::KiCad;

use super::args::NetDumpArgs;
use super::output::CommandOutput;
use crate::net_dump;

pub fn dump(cwd: &Path, args: &NetDumpArgs) -> CommandOutput {
    CommandOutput::from_result(dump_result(cwd, args))
}

fn dump_result(cwd: &Path, args: &NetDumpArgs) -> Result<CommandOutput> {
    let project = resolve_in(cwd, args.project.as_deref(), None, None)?;
    let mut graph = load_graph(&KiCad::from_env().cli, &project)?;
    let board = project.board.as_ref().context("the project has no board")?;
    let text = fs::read_to_string(board).with_context(|| format!("read {}", board.display()))?;
    let layout = parse_tracks(&text)?;
    use_direct_links(&mut graph, &layout);
    Ok(CommandOutput::text(net_dump::render(&graph, &args.name)?))
}

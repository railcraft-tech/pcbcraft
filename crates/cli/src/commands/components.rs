use std::path::Path;

use anyhow::{bail, Result};
use pcbcraft_application::parts::{sync_components, usages_from_graph};
use pcbcraft_application::ports::ComponentStore;
use pcbcraft_kicad::net::load_graph;
use pcbcraft_kicad::project::resolve_in;
use pcbcraft_kicad::{KiCad, SqliteComponents};
use pcbcraft_suppliers::{LcscCatalog, PcbwayCatalog};

use super::args::{ShowArgs, SyncArgs};
use super::output::Outcome;
use crate::show_part;

pub fn sync(cwd: &Path, args: &SyncArgs) -> Outcome {
    Outcome::from_result(sync_result(cwd, args))
}

pub fn show(cwd: &Path, args: &ShowArgs) -> Outcome {
    Outcome::from_result(show_result(cwd, args))
}

fn sync_result(cwd: &Path, args: &SyncArgs) -> Result<Outcome> {
    let project = resolve_in(cwd, args.input.as_deref(), None, None)?;
    let graph = load_graph(&KiCad::from_env().cli, &project)?;
    let usage = usages_from_graph(&graph);
    let store = SqliteComponents::new(project.component_db());
    let stats = sync_components(
        &usage,
        &store,
        &LcscCatalog::default(),
        &PcbwayCatalog,
        args.refresh,
    )?;
    let report = format!(
        "Wrote {} (fetched {}, kept {}, used {})\n",
        project.component_db().display(),
        stats.fetched,
        stats.kept,
        stats.used
    );
    if stats.failed.is_empty() {
        return Ok(Outcome::text(report));
    }
    let mut notes = format!("{} part numbers were not fetched:\n", stats.failed.len());
    for (supplier, id, reason) in &stats.failed {
        notes.push_str(&format!("  {} {id}: {reason}\n", supplier.as_str()));
    }
    notes.push_str("Run it again to retry them; the fetched cards are kept.\n");
    Ok(Outcome::status(1, report, notes))
}

fn show_result(cwd: &Path, args: &ShowArgs) -> Result<Outcome> {
    let project = resolve_in(cwd, args.input.as_deref(), None, None)?;
    let store = SqliteComponents::new(project.component_db());
    let found = store.find(&args.part)?;
    if found.is_empty() {
        bail!(
            "no part '{}' in {}",
            args.part,
            project.component_db().display()
        );
    }
    Outcome::json(show_part::cards_json(&found))
}

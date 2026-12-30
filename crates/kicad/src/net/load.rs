use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use pcbcraft_domain::net::{Component, NetGraph};
use pcbcraft_domain::project::Project;
use sha2::{Digest, Sha256};

use super::board::track_widths;
use super::build::assemble;
use super::cache::NetCache;
use super::schematic::{parts_and_sheets, SheetPart};
use super::sexp::SExpr;
use crate::command::KiCadCli;
use crate::netlist::{mark, variations, Netlist};
use crate::panel::ensure_schematic;
use crate::sexp_util::child_atom;
use crate::variants::in_project_file;

/// The project name KiCad records in `(instances (project …))`: the stem of
/// the root schematic.
pub fn project_name(schematic: &Path) -> String {
    schematic
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default()
}

pub fn load_graph(cli: &KiCadCli, project: &Project) -> Result<NetGraph> {
    let schematic = project
        .schematic
        .as_ref()
        .context("project has no schematic")?;
    let board = project.board.as_ref().context("project has no board")?;
    let sheets = collect_sheets(schematic)?;
    let mut files = sheets.clone();
    files.push(board.clone());
    // It names the variants.
    let own = schematic.with_extension("kicad_pro");
    files.extend(own.is_file().then_some(own));
    let mut hashes = BTreeMap::new();
    for path in &files {
        hashes.insert(path.display().to_string(), hash_file(path)?);
    }
    let mut cache = NetCache::open(&project.net_cache())?;
    if let Some(graph) = cache.load_if_fresh(&hashes)? {
        return Ok(graph);
    }
    let board_text = std::fs::read_to_string(board)
        .with_context(|| format!("cannot read {}", board.display()))?;
    let graph = graph_of(cli, schematic, &sheets, &track_widths(&board_text)?)?;
    cache.store(&hashes, &graph)?;
    Ok(graph)
}

/// The parts of a schematic, without a board, as a variant has them.
pub(crate) fn parts_in_variant(
    cli: &KiCadCli,
    schematic: &Path,
    variant: &str,
) -> Result<Vec<Component>> {
    let sheets = collect_sheets(schematic)?;
    let graph = graph_of(cli, schematic, &sheets, &HashMap::new())?;
    Ok(graph.in_variant(Some(variant))?.components)
}

fn graph_of(
    cli: &KiCadCli,
    schematic: &Path,
    sheets: &[PathBuf],
    widths: &HashMap<String, Vec<f64>>,
) -> Result<NetGraph> {
    let name = project_name(schematic);
    let mut parts: Vec<SheetPart> = Vec::new();
    for path in sheets {
        let text = std::fs::read_to_string(path)
            .with_context(|| format!("cannot read {}", path.display()))?;
        let (found, _) = parts_and_sheets(&text, &name)?;
        for part in found {
            if !parts.iter().any(|own| own.reference == part.reference) {
                parts.push(part);
            }
        }
    }
    let list = Netlist::of(cli, schematic)?;
    let listed = list.parts();
    let listed = listed.filter_map(|own| Some((child_atom(own, "ref")?, own)));
    let listed: HashMap<&str, &SExpr> = listed.collect();
    let named = in_project_file(schematic)?.into_iter();
    let mut variants: BTreeMap<String, Vec<Component>> =
        named.map(|own| (own.name, Vec::new())).collect();
    for part in &mut parts {
        let Some(own) = listed.get(part.reference.as_str()) else {
            continue;
        };
        // A whole sheet can be left out, and only the netlist says that of a part.
        part.dnp = mark(own, "dnp") == Some(true);
        part.in_bom = mark(own, "exclude_from_bom") != Some(true);
        part.in_pos_files = mark(own, "exclude_from_pos_files") != Some(true);
        for variation in variations(own) {
            let varied = part.varied(&variation).component();
            variants.entry(variation.variant).or_default().push(varied);
        }
    }
    let parts = parts.iter().map(SheetPart::component).collect();
    Ok(assemble(parts, variants, list.groups(), widths))
}

pub(crate) fn collect_sheets(root: &Path) -> Result<Vec<PathBuf>> {
    ensure_schematic(root)?;
    let mut pending = vec![root.to_path_buf()];
    let mut seen = Vec::new();
    while let Some(path) = pending.pop() {
        if seen.iter().any(|seen: &PathBuf| seen == &path) {
            continue;
        }
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("cannot read {}", path.display()))?;
        let (_, sheets) = parts_and_sheets(&text, "")?;
        seen.push(path.clone());
        let dir = path.parent().unwrap_or_else(|| Path::new("."));
        for sheet in sheets {
            pending.push(dir.join(sheet.file));
        }
    }
    seen.sort();
    Ok(seen)
}

fn hash_file(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

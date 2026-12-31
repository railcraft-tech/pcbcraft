use std::collections::{BTreeMap, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use anyhow::{Context, Result};
use pcbcraft_domain::net::{Component, NetGraph};
use pcbcraft_domain::project::Project;
use sha2::{Digest, Sha256};

use super::board::track_widths;
use super::build::assemble;
use super::cache::NetCache;
use super::schematic::{parts_and_sheets, SheetPart};
use crate::command::KiCadCli;
use crate::memo::{Memo, Stamp};
use crate::netlist::Netlist;
use crate::panel::ensure_schematic;
use crate::schematic::read;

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
    let cache_path = project.net_cache();
    let stamps = files
        .iter()
        .map(|path| Ok((path, Stamp::of(path)?)))
        .collect::<Result<Vec<_>>>()?;
    let load = || load_graph_from_files(cli, schematic, board, &sheets, &files, &cache_path);
    if stamps.iter().any(|(_, stamp)| stamp.modified.is_none()) {
        return load();
    }
    // The disk cache still uses hashes. The in-process key includes every
    // sheet, the board and any project file that supplies variants.
    static GRAPHS: Memo<NetGraph> = Memo::new();
    let key = format!("{:?}", (&cli.bin, &cli.settings, &cache_path, stamps));
    Ok(GRAPHS.get_or_build(board, &key, load)?.as_ref().clone())
}

fn load_graph_from_files(
    cli: &KiCadCli,
    schematic: &Path,
    board: &Path,
    sheets: &[PathBuf],
    files: &[PathBuf],
    cache_path: &Path,
) -> Result<NetGraph> {
    let mut hashes = BTreeMap::new();
    for path in files {
        hashes.insert(path.display().to_string(), hash_file(path)?);
    }
    let cache = NetCache::at(cache_path.to_path_buf());
    if let Some(graph) = cache.load(&hashes) {
        return Ok(graph);
    }
    let board_text = std::fs::read_to_string(board)
        .with_context(|| format!("cannot read {}", board.display()))?;
    let graph = graph_of(cli, schematic, sheets, &track_widths(&board_text)?)?;
    cache.store(&hashes, &graph);
    Ok(graph)
}

/// The parts of a schematic, without a board, as a variant has them. This needs
/// no KiCad.
pub(crate) fn parts_in_variant(schematic: &Path, variant: Option<&str>) -> Result<Vec<Component>> {
    let (components, variants) = parts_of(schematic, &collect_sheets(schematic)?)?;
    let graph = NetGraph {
        components,
        variants,
        ..NetGraph::default()
    };
    Ok(graph.in_variant(variant)?.components)
}

fn graph_of(
    cli: &KiCadCli,
    schematic: &Path,
    sheets: &[PathBuf],
    widths: &HashMap<String, Vec<f64>>,
) -> Result<NetGraph> {
    let (parts, variants) = parts_of(schematic, sheets)?;
    let list = Netlist::of(cli, schematic)?;
    Ok(assemble(parts, variants, list.groups(), widths))
}

/// Those that are not as usual in a variant, by its name.
type Varied = BTreeMap<String, Vec<Component>>;

/// The parts as they usually are, and what is different in the variants.
fn parts_of(schematic: &Path, sheets: &[PathBuf]) -> Result<(Vec<Component>, Varied)> {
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
    let schematic = read(schematic)?;
    let named = schematic.variants.iter();
    let mut variants: Varied = named.map(|own| (own.name.clone(), Vec::new())).collect();
    // Its sheets say as much about a part as the part itself.
    let fitted = schematic.fitted_parts();
    for part in &mut parts {
        let Some(own) = fitted.get(part.reference.as_str()) else {
            continue;
        };
        part.fitting = own.usual;
        for (name, variation) in &own.variants {
            let varied = part.varied(variation).component();
            variants.entry(name.clone()).or_default().push(varied);
        }
    }
    Ok((parts.iter().map(SheetPart::component).collect(), variants))
}

pub(crate) fn collect_sheets(root: &Path) -> Result<Vec<PathBuf>> {
    type SheetStamps = Vec<(PathBuf, Stamp)>;
    static SHEETS: Memo<Mutex<SheetStamps>> = Memo::new();
    ensure_schematic(root)?;
    let memo = SHEETS.get_or_build(root, "", || Ok(Mutex::default()))?;
    let mut stamps = memo.lock().unwrap_or_else(|err| err.into_inner());
    if stamps.is_empty()
        || stamps
            .iter()
            .any(|(path, old)| old.modified.is_none() || Stamp::of(path).ok().as_ref() != Some(old))
    {
        *stamps = read_hierarchy(root)?;
    }
    Ok(stamps.iter().map(|(path, _)| path.clone()).collect())
}

fn read_hierarchy(root: &Path) -> Result<Vec<(PathBuf, Stamp)>> {
    let mut pending = vec![root.to_path_buf()];
    let mut seen = BTreeMap::new();
    while let Some(path) = pending.pop() {
        if seen.contains_key(&path) {
            continue;
        }
        let stamp = Stamp::of(&path)?;
        let text = std::fs::read_to_string(&path)
            .with_context(|| format!("cannot read {}", path.display()))?;
        let (_, sheets) = parts_and_sheets(&text, "")?;
        let dir = path.parent().unwrap_or_else(|| Path::new("."));
        pending.extend(sheets.into_iter().map(|sheet| dir.join(sheet.file)));
        seen.insert(path, stamp);
    }
    Ok(seen.into_iter().collect())
}

fn hash_file(path: &Path) -> Result<String> {
    let bytes = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    Ok(format!("{:x}", Sha256::digest(bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_changed_nested_sheet_refreshes_the_memoized_hierarchy() {
        let dir = crate::scratch::ScratchDir::new("net-hierarchy");
        let root = dir.join("a.kicad_sch");
        let child = dir.join("b.kicad_sch");
        let leaf = dir.join("c.kicad_sch");
        let branches = |name| format!("(kicad_sch (sheet (property \"Sheetfile\" \"{name}\")))");
        std::fs::write(&root, branches("b.kicad_sch")).unwrap();
        std::fs::write(&child, "(kicad_sch)").unwrap();
        let first = collect_sheets(&root).unwrap();
        assert_eq!(first, [root.clone(), child.clone()]);
        assert_eq!(collect_sheets(&root).unwrap(), first);
        std::fs::write(&child, branches("c.kicad_sch")).unwrap();
        std::fs::write(&leaf, "(kicad_sch)").unwrap();
        assert_eq!(
            collect_sheets(&root).unwrap(),
            [root.clone(), child, leaf.clone()]
        );
        std::fs::remove_file(leaf).unwrap();
        assert!(collect_sheets(&root).is_err());
    }
}

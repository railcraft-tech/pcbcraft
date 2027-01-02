//! `pcbcraft kicad` subcommands: finished drafts go into the board, in the
//! running KiCad that has it open or in its file, and into the sheets of the
//! schematic.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{ensure, Context, Result};
use clap::builder::{PossibleValuesParser, TypedValueParser};
use clap::Args;
use pcbcraft_application::board_update;
use pcbcraft_application::geometry::Draft;
use pcbcraft_application::live::{self, Decision, Desk, OnErrors, Proposal};
use pcbcraft_application::ports::SchematicEditor;
use pcbcraft_application::schematic;
use pcbcraft_domain::board_update::Wishes;
use pcbcraft_domain::schematic::FlawKind;
use pcbcraft_domain::validate::Violation;
use pcbcraft_kicad::project::{require_file, resolve_in, schematic_of};
use pcbcraft_kicad::{KiCad, KiCadCli};
use pcbcraft_kicad_client::{KicadApi, LiveSchematic};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::Value;

use super::geometry::Loaded;
use super::load_config;
use super::output::Outcome;
use super::schematic::open as open_schematic;

/// The values of `on_errors`, by the names [`OnErrors`] has in JSON.
pub const ON_ERRORS: [&str; 2] = ["take_back", "keep"];
/// The values of `decision`, by the names [`Decision`] has in JSON.
pub const DECISIONS: [&str; 2] = ["save", "take_back"];
/// The values of `accept`, by the names [`FlawKind`] has in JSON.
pub const READING_RULES: [&str; 5] = ["overlap", "cross", "crossroads", "near", "outside"];
/// The values of `document`, by the names [`Document`] has in JSON.
pub const DOCUMENTS: [&str; 2] = ["board", "schematic"];

#[derive(Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StatusArgs {
    /// The .kicad_pcb file, when it is not next to the project file.
    #[arg(long)]
    #[serde(default)]
    board: Option<PathBuf>,
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file.
    #[serde(default)]
    input: Option<PathBuf>,
}

#[derive(Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ApplyArgs {
    /// A JSON file with the list that items() of a draft returns, or - for
    /// standard input.
    #[arg(value_name = "CHANGES.json", value_parser = read_changes)]
    changes: Changes,
    /// The .kicad_pcb file, when it is not next to the project file.
    #[arg(long)]
    #[serde(default)]
    board: Option<PathBuf>,
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file.
    #[serde(default)]
    input: Option<PathBuf>,
    /// Name of the undo step in KiCad.
    #[arg(long)]
    #[serde(default)]
    name: Option<String>,
    /// When KiCad's DRC gets worse: remove the change again, or leave it in
    /// the editor without saving [default: kicad.on_errors in pcbcraft.yaml,
    /// or take_back].
    #[arg(long, value_parser = named::<OnErrors>(&ON_ERRORS))]
    #[serde(default)]
    on_errors: Option<OnErrors>,
    /// Send a draft that breaks pcbcraft's rules, and let KiCad's DRC decide.
    #[arg(long)]
    #[serde(default)]
    force: bool,
    /// Check everything up to KiCad's nets, and change nothing.
    #[arg(long)]
    #[serde(default)]
    dry_run: bool,
}

#[derive(Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SchematicApplyArgs {
    /// A JSON file with the list that items() of a schematic draft returns, or
    /// - for standard input.
    #[arg(value_name = "CHANGES.json", value_parser = read_changes)]
    changes: Changes,
    /// A .kicad_pro or .kicad_sch file.
    #[serde(default)]
    input: Option<PathBuf>,
    /// What the change is called.
    #[arg(long)]
    #[serde(default)]
    name: Option<String>,
    /// When KiCad's ERC gets worse or its netlist is not that of the draft: drop
    /// the change, or keep it in a copy until `resolve` [default:
    /// kicad.on_errors in pcbcraft.yaml, or take_back].
    #[arg(long, value_parser = named::<OnErrors>(&ON_ERRORS))]
    #[serde(default)]
    on_errors: Option<OnErrors>,
    /// Rules for reading that the draft may break, as `rule` in violations
    /// names them. All others still hold.
    #[arg(long, value_delimiter = ',', value_name = "RULE",
          value_parser = named::<FlawKind>(&READING_RULES))]
    #[serde(default)]
    accept: Vec<FlawKind>,
    /// Save a draft however hard it is to read, also when something has no room.
    #[arg(long)]
    #[serde(default)]
    force: bool,
    /// Let KiCad check a copy, and save nothing.
    #[arg(long)]
    #[serde(default)]
    dry_run: bool,
}

/// The changes of a draft as data. A type of its own, because clap takes a
/// `Vec` for several arguments.
#[derive(Debug, Clone, Deserialize)]
pub struct Changes(Vec<Value>);

#[derive(Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResolveArgs {
    /// Save the change with its errors, or remove it again.
    #[arg(value_parser = named::<Decision>(&DECISIONS))]
    decision: Decision,
    /// Which change: the one on the board, or the one of the schematic.
    #[arg(long, value_parser = named::<Document>(&DOCUMENTS), default_value = "board")]
    #[serde(default)]
    document: Document,
    /// Save with it, or without it when none waits, what a person edited in
    /// the board and did not save. Only when they agreed.
    #[arg(long)]
    #[serde(default)]
    edits: bool,
    /// The .kicad_pcb file, when it is not next to the project file.
    #[arg(long)]
    #[serde(default)]
    board: Option<PathBuf>,
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file.
    #[serde(default)]
    input: Option<PathBuf>,
}

#[derive(Args, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UpdatePcbArgs {
    /// Write the board. Without it, only say what would change.
    #[arg(long)]
    #[serde(default)]
    apply: bool,
    /// Take a part of the board with the same reference for the one of the
    /// schematic, when no part has its symbol. For a part that was deleted in
    /// the schematic and drawn again.
    #[arg(long)]
    #[serde(default)]
    by_reference: bool,
    /// Delete the parts that the schematic does not have. Locked ones stay, and
    /// those that are marked as not in the schematic.
    #[arg(long)]
    #[serde(default)]
    delete_extra: bool,
    /// Delete the tracks, vias, and zones of nets that no pad has any more.
    /// Locked ones stay, and those in a group.
    #[arg(long)]
    #[serde(default)]
    delete_copper: bool,
    /// Parts that get their footprint from the library anew, by reference.
    #[arg(long, value_delimiter = ',', value_name = "REF")]
    #[serde(default)]
    refresh: Vec<String>,
    /// Take the pads of these parts as the library has them. Otherwise they keep
    /// what was set on them on the board and the library does not say: how they
    /// join a zone, clearances, and margins. For a footprint that was corrected
    /// by taking such a setting out of it.
    #[arg(long)]
    #[serde(default)]
    reset_pads: bool,
    /// Take over the title block of the main sheet, such as its revision, which
    /// the Gerber job file has from the board. A row that is empty in the sheet
    /// stays as the board has it.
    #[arg(long)]
    #[serde(default)]
    title: bool,
    /// Another footprint for a part that is only on the board, such as a hole
    /// without a symbol. The part is named by its reference or id. Can be given
    /// more than once.
    #[arg(long, value_name = "REF=LIBRARY:NAME")]
    #[serde(default)]
    footprint: Vec<String>,
    /// When KiCad's DRC finds new errors: leave the board as it was, or keep the
    /// update beside it until `resolve` [default: kicad.on_errors in
    /// pcbcraft.yaml, or take_back].
    #[arg(long, value_parser = named::<OnErrors>(&ON_ERRORS))]
    #[serde(default)]
    on_errors: Option<OnErrors>,
    /// The .kicad_pcb file, when it is not next to the project file.
    #[arg(long)]
    #[serde(default)]
    board: Option<PathBuf>,
    /// A .kicad_pro, .kicad_sch, or .kicad_pcb file.
    #[serde(default)]
    input: Option<PathBuf>,
}

/// What a change was made to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Document {
    #[default]
    Board,
    Schematic,
}

/// How a draft goes into KiCad: the keys of the map that `apply` of a draft
/// takes.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct ApplyOptions {
    name: Option<String>,
    on_errors: Option<OnErrors>,
    force: bool,
    dry_run: bool,
}

/// How a draft of the schematic goes into its files: the keys of the map that
/// `apply` of a schematic draft takes.
#[derive(Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct SchematicApplyOptions {
    name: Option<String>,
    on_errors: Option<OnErrors>,
    accept: Vec<FlawKind>,
    force: bool,
    dry_run: bool,
}

/// `kicad status`: which KiCad runs, what it has open, and whether the board
/// and the schematic are ready for changes.
pub fn status(cwd: &Path, args: &StatusArgs) -> Outcome {
    Outcome::from_result((|| {
        let project = resolve_in(cwd, args.input.as_deref(), None, args.board.as_deref())?;
        let board = match (&args.board, &project.board) {
            (None, Some(board)) if !board.is_file() => None,
            (_, Some(board)) => Some(existing_board(board)?),
            (_, None) => None,
        };
        let kicad = KiCad::from_env();
        let api = KicadApi::from_env();
        let mut value = live::status(&api, &kicad, &kicad, board.as_deref());
        let main = project.schematic.filter(|main| main.is_file());
        let schematic = main.map(|main| at_schematic(&main, schematic::status));
        value["schematic"] = schematic.unwrap_or_default();
        Outcome::json(value)
    })())
}

/// `kicad apply`: a list of changes, checked as a draft and moved into KiCad or
/// into the file.
pub fn apply(cwd: &Path, args: &ApplyArgs) -> Outcome {
    Outcome::from_result((|| {
        let loaded = Loaded::open(cwd, args.input.as_deref(), args.board.as_deref())?;
        let (board, rules) = (Arc::clone(&loaded.board), Arc::clone(&loaded.rules));
        let draft = live::draft_of(board, rules, &args.changes.0)?;
        let options = ApplyOptions {
            name: args.name.clone(),
            on_errors: args.on_errors,
            force: args.force,
            dry_run: args.dry_run,
        };
        Outcome::json(apply_draft(cwd, &loaded, &draft, &options, None)?)
    })())
}

/// `kicad schematic-apply`: a list of changes, made as a draft and saved in the
/// sheets when KiCad finds nothing wrong with it.
pub fn schematic_apply(cwd: &Path, args: &SchematicApplyArgs) -> Outcome {
    Outcome::from_result((|| {
        let opened = open_schematic(cwd, args.input.as_deref())?;
        let mut draft = schematic::Draft::of(opened.basis, &args.changes.0)?;
        let options = SchematicApplyOptions {
            name: args.name.clone(),
            on_errors: args.on_errors,
            accept: args.accept.clone(),
            force: args.force,
            dry_run: args.dry_run,
        };
        let main = &opened.main;
        Outcome::json(apply_schematic_draft(cwd, main, &mut draft, &options)?)
    })())
}

/// The footprint for each part, from `H3=Library:Name`.
fn footprints(pairs: &[String]) -> Result<BTreeMap<String, String>> {
    let pairs = pairs.iter().map(|pair| {
        let parts = pair.split_once('=');
        let parts = parts.filter(|(part, id)| !part.is_empty() && id.contains(':'));
        let (part, id) = parts.with_context(|| {
            format!("'{pair}' is no part with a footprint, such as H3=Library:Name")
        })?;
        Ok((part.to_string(), id.to_string()))
    });
    pairs.collect()
}

/// `kicad update-pcb`: the board follows the schematic, in its file.
pub fn update_pcb(cwd: &Path, args: &UpdatePcbArgs) -> Outcome {
    Outcome::from_result((|| {
        let project = resolve_in(cwd, args.input.as_deref(), None, args.board.as_deref())?;
        let schematic = schematic_of(&project)?;
        require_file(schematic, "schematic")?;
        let board = project.board.as_ref().context("the project has no board")?;
        let (schematic, board) = (resolved(schematic)?, existing_board(board)?);
        let kicad = KiCad::from_env();
        let desk = board_update::Desk {
            schematic: &schematic,
            board: &board,
            files: &kicad,
            saved: &kicad,
            waiting: &kicad,
        };
        let request = board_update::Request {
            wishes: Wishes {
                by_reference: args.by_reference,
                delete_extra: args.delete_extra,
                delete_copper: args.delete_copper,
                refresh: args.refresh.iter().cloned().collect(),
                reset_pads: args.reset_pads,
                title: args.title,
                footprints: footprints(&args.footprint)?,
            },
            apply: args.apply,
            on_errors: on_errors(cwd, args.on_errors)?,
        };
        Outcome::json(board_update::update(&desk, &request)?)
    })())
}

/// `kicad resolve`: the end of a change that `apply` left open.
pub fn resolve(cwd: &Path, args: &ResolveArgs) -> Outcome {
    Outcome::from_result((|| {
        let input = args.input.as_deref();
        if args.document == Document::Schematic {
            ensure!(
                !args.edits,
                "edits is for the board. Save the schematic in KiCad"
            );
            let project = resolve_in(cwd, input, None, args.board.as_deref())?;
            let main = schematic_of(&project)?;
            require_file(main, "schematic")?;
            let resolve = |desk: &schematic::Desk| schematic::resolve(desk, args.decision);
            return Outcome::json(at_schematic(main, resolve)?);
        }
        let project = resolve_in(cwd, input, None, args.board.as_deref())?;
        let board = project.board.context("the project has no board")?;
        let board = existing_board(&board)?;
        Outcome::json(at_desk(&board, |desk| {
            live::resolve(desk, args.decision, args.edits)
        })?)
    })())
}

/// Save `draft` in the sheets of the schematic whose main file is `main`, when
/// KiCad finds nothing wrong with it.
pub(crate) fn apply_schematic_draft(
    cwd: &Path,
    main: &Path,
    draft: &mut schematic::Draft,
    options: &SchematicApplyOptions,
) -> Result<Value> {
    let proposal = schematic::Proposal {
        name: options.name.as_deref(),
        on_errors: on_errors(cwd, options.on_errors)?,
        accept: &options.accept,
        force: options.force,
        dry_run: options.dry_run,
    };
    at_schematic(main, |desk| schematic::apply(desk, draft, &proposal))
}

/// Do something with the schematic whose main file is `main`. This is the place
/// that chooses the editor: KiCad 11 goes along when it has the schematic open,
/// and any other one has to be closed.
fn at_schematic<T>(main: &Path, work: impl FnOnce(&schematic::Desk) -> T) -> T {
    let live = KicadApi::from_env().schematic(main);
    let kicad = kicad_of(live.as_ref());
    let editor: &dyn SchematicEditor = match &live {
        Some(live) => live,
        None => &kicad,
    };
    work(&schematic::Desk {
        main,
        files: &kicad,
        store: &kicad,
        editor,
    })
}

/// The KiCad that checks and draws a schematic.
pub(crate) fn kicad_for(main: &Path) -> KiCad {
    kicad_of(KicadApi::from_env().schematic(main).as_ref())
}

/// With the `kicad-cli` that belongs to the open editor, so that versions do not
/// mix.
fn kicad_of(live: Option<&LiveSchematic>) -> KiCad {
    let cli = live.and_then(LiveSchematic::cli);
    cli.map_or_else(KiCad::from_env, |bin| KiCad {
        cli: KiCadCli::from_env_or(bin),
    })
}

/// What the caller chose, or what is usual for the project.
fn on_errors(cwd: &Path, chosen: Option<OnErrors>) -> Result<OnErrors> {
    match chosen {
        Some(on_errors) => Ok(on_errors),
        None => Ok(load_config(cwd)?.kicad.on_errors),
    }
}

/// Move `draft`, which was made on `loaded`, into KiCad. `known` is what
/// KiCad's DRC says about the board without it, when it was asked before.
pub(crate) fn apply_draft(
    cwd: &Path,
    loaded: &Loaded,
    draft: &Draft,
    options: &ApplyOptions,
    known: Option<&[Violation]>,
) -> Result<Value> {
    let proposal = Proposal {
        draft,
        name: options.name.as_deref(),
        on_errors: on_errors(cwd, options.on_errors)?,
        force: options.force,
        dry_run: options.dry_run,
        known,
    };
    let board = resolved(&loaded.saved.path)?;
    at_desk(&board, |desk| live::apply(desk, &proposal))
}

/// Do something with the board in the KiCad that has it open, or with its file
/// when none has. The `kicad-cli` of that KiCad runs the DRC, so that versions
/// do not mix.
fn at_desk<T>(board: &Path, work: impl FnOnce(&mut Desk) -> Result<T>) -> Result<T> {
    let kicad = KiCad::from_env();
    let mut open = live::open(&KicadApi::from_env(), &kicad, board)?;
    let kicad = open.cli().map_or(kicad, |bin| KiCad {
        cli: KiCadCli::from_env_or(bin),
    });
    work(&mut Desk {
        board,
        open: &mut *open,
        files: &kicad,
        waiting: &kicad,
    })
}

/// The board as KiCad names it when it is open there.
fn existing_board(board: &Path) -> Result<PathBuf> {
    require_file(board, "board")?;
    resolved(board)
}

fn resolved(board: &Path) -> Result<PathBuf> {
    board
        .canonicalize()
        .with_context(|| format!("find {}", board.display()))
}

fn read_changes(file: &str) -> Result<Changes, String> {
    let text = if file == "-" {
        let mut text = String::new();
        let read = std::io::stdin().read_to_string(&mut text);
        read.map(|_| text)
    } else {
        std::fs::read_to_string(file)
    };
    serde_json::from_str(&text.map_err(|err| err.to_string())?).map_err(|err| err.to_string())
}

/// Clap parser for an option whose values have their names in JSON.
fn named<T>(names: &'static [&'static str]) -> impl TypedValueParser<Value = T>
where
    T: DeserializeOwned + Clone + Send + Sync + 'static,
{
    PossibleValuesParser::new(names)
        .map(|name| serde_json::from_value(name.into()).expect("a listed name"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_footprint_is_given_as_part_and_name() {
        let read = |pair: &str| footprints(&[pair.to_string()]);
        let one = read("H3=Hole:M3").unwrap();
        assert_eq!(one["H3"], "Hole:M3");
        for wrong in ["H3", "H3=M3", "=Hole:M3"] {
            let refused = read(wrong).unwrap_err().to_string();
            assert!(refused.contains("H3=Library:Name"), "{refused}");
        }
    }
}

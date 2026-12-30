use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use pcbcraft_application::export::{
    bom_of_copies, copies, correct_panel, correct_position, is_header_only, jlcpcb_bom,
    mechanical_page, unused_corrections_note, ListComparison,
};
use pcbcraft_application::geometry::{symbol_view, Guides};
use pcbcraft_application::ports::{BoardSource, Fabrication, RotationDb};
use pcbcraft_application::validate::{smallest, Smallest};
use pcbcraft_domain::drawing::Side;
use pcbcraft_domain::geometry::{
    board_window, parse_millimetres, render_frame, square_around, symbol_face, Face,
    KICAD_WHOLE_BOARD_MARGIN,
};
use pcbcraft_domain::net_class::format_mm;
use pcbcraft_domain::parts::{FallbackChoice, LCSC_FIELDS};
use pcbcraft_domain::project::Project;
use pcbcraft_kicad::board_setup::{loose_rules, LooseRules};
use pcbcraft_kicad::dxf::parse_outline;
use pcbcraft_kicad::excellon;
use pcbcraft_kicad::gerbers::zip_bytes;
use pcbcraft_kicad::panel::{self, PanelOrigin};
use pcbcraft_kicad::placement_files::corrections_beside;
use pcbcraft_kicad::project::{require_file, resolve_in};
use pcbcraft_kicad::rotation_db::{read_overlay, CachedRotationDb};
use pcbcraft_kicad::saved::SavedFile;
use pcbcraft_kicad::KiCad;
use pcbcraft_render::{png_size, PdfRenderer};

use super::args::{BomArgs, CplArgs, DrawingArgs, FileArgs, TwoDArgs};
use super::load_config;
use super::output::{place, MediaType, Outcome, ScratchDir, Target};

pub fn bom(cwd: &Path, args: &BomArgs) -> Outcome {
    Outcome::from_result(bom_result(cwd, args))
}

pub fn pos(cwd: &Path, args: &FileArgs) -> Outcome {
    Outcome::from_result(pos_result(cwd, args))
}

pub fn cpl(cwd: &Path, args: &CplArgs) -> Outcome {
    Outcome::from_result(cpl_result(cwd, args))
}

pub fn gerbers(cwd: &Path, args: &FileArgs) -> Outcome {
    Outcome::from_result(gerbers_result(cwd, args))
}

pub fn drawing(cwd: &Path, args: &DrawingArgs) -> Outcome {
    Outcome::from_result(drawing_result(cwd, args))
}

pub fn two_d(cwd: &Path, args: &TwoDArgs) -> Outcome {
    Outcome::from_result(two_d_result(cwd, args))
}

/// What the names of its files begin with, `radio-Lite` for a variant.
fn stem_of(project: &Project, variant: Option<&str>) -> String {
    let stem = project.stem();
    let Some(name) = variant else {
        return stem;
    };
    let is_kept = |own: char| own.is_alphanumeric() || "._-".contains(own);
    let name = name.replace(|own| !is_kept(own), "-");
    format!("{stem}-{name}")
}

/// The project of a panel has no schematic. Its board has one.
struct OfPanel {
    origin: PanelOrigin,
    /// `B1`, `B2`, and so on.
    copies: Vec<String>,
}

fn of_panel(project: &Project) -> Result<Option<OfPanel>> {
    let Some(board) = &project.board else {
        return Ok(None);
    };
    let Some(origin) = panel::origin(board) else {
        return Ok(None);
    };
    let geometry = KiCad::from_env().load(board)?;
    let parts = geometry.footprints.iter();
    let copies = copies(parts.map(|part| part.reference.as_str()));
    Ok(Some(OfPanel { origin, copies }))
}

/// Files of an old panel are of an old board.
fn panel_note(board: &Path) -> String {
    match panel::origin(board) {
        Some(origin) if origin.is_outdated => format!(
            "this panel is of an older {}. Make it again with `pcbcraft panel make` and the same arguments\n",
            origin.board.display()
        ),
        _ => String::new(),
    }
}

/// The schematic with the parts of a project. `named` is the one that the caller
/// asked for.
fn schematic_of(project: &Project, of: Option<&OfPanel>, named: bool) -> Result<PathBuf> {
    let own = project.schematic.clone();
    let schematic = match of.filter(|_| !named) {
        Some(of) => Some(of.origin.board.with_extension("kicad_sch")),
        None => own,
    };
    let schematic = schematic.context("no schematic")?;
    require_file(&schematic, "schematic")?;
    Ok(schematic)
}

/// Whether both lists of an order, of a board or of a panel, are about the same
/// parts. `bom` is that of one board.
fn compare(bom: &str, positions: &str, of: Option<&OfPanel>) -> Result<Option<ListComparison>> {
    let Some(of) = of else {
        return ListComparison::of(bom, positions);
    };
    let found = ListComparison::of(&bom_of_copies(bom, &of.copies)?, positions)?;
    Ok(found.map(|found| found.of_each_board(&of.copies)))
}

fn bom_result(cwd: &Path, args: &BomArgs) -> Result<Outcome> {
    let project = resolve_in(
        cwd,
        args.input.as_deref(),
        args.schematic.as_deref(),
        args.board.as_deref(),
    )?;
    let choices = FallbackChoice::parse_all(&args.use_fallback)?;
    let of_panel = of_panel(&project)?;
    let schematic = schematic_of(&project, of_panel.as_ref(), args.schematic.is_some())?;
    let mut files = vec![SavedFile::of(&schematic)];
    let dir = ScratchDir::new("bom");
    let temp = dir.join("bom.csv");
    let kicad = KiCad::from_env();
    let variant = args.variant.as_deref();
    kicad.export_bom(&schematic, variant, &temp)?;
    let bom = jlcpcb_bom(&fs::read_to_string(&temp)?, &choices)?;
    let mut compared = None;
    if let Some(board) = project.board.as_ref().filter(|board| board.is_file()) {
        files.push(SavedFile::of(board));
        let temp = dir.join("pos.csv");
        kicad.export_pos(board, variant, &temp)?;
        let positions = fs::read_to_string(&temp)?;
        if !is_header_only(&positions) {
            compared = compare(&bom.csv, &positions, of_panel.as_ref())?;
        }
    }
    let (csv, whose) = match &of_panel {
        Some(of) => (bom_of_copies(&bom.csv, &of.copies)?, " of each board"),
        None => (bom.csv, ""),
    };
    let file = csv_file(
        cwd,
        args.output.as_deref(),
        format!("{}-bom.csv", stem_of(&project, variant)),
        csv,
    );
    let file = file.after(&project.board.as_deref().map_or(String::new(), panel_note));
    let file = match compared {
        Some(compared) => with_comparison(file, &compared),
        // Nothing is placed yet, so there is no CPL that could differ.
        None if bom.without_number.is_empty() => file,
        None => file.after(&format!(
            "{} parts{whose} have no LCSC number (field {}): {}\n",
            bom.without_number.len(),
            LCSC_FIELDS.join(", "),
            bom.without_number.join(" ")
        )),
    };
    Ok(file.about(files))
}

/// The files are made in any case, so that one can look at them, but an order
/// whose lists do not match fails.
fn with_comparison(outcome: Outcome, compared: &ListComparison) -> Outcome {
    let code = i32::from(!compared.is_match());
    Outcome {
        code,
        ..outcome.after(&compared.to_string())
    }
}

fn pos_result(cwd: &Path, args: &FileArgs) -> Result<Outcome> {
    let project = resolve_in(
        cwd,
        args.input.as_deref(),
        args.schematic.as_deref(),
        args.board.as_deref(),
    )?;
    let board = project.board.as_ref().context("no board")?;
    require_file(board, "board")?;
    let saved = SavedFile::of(board);
    let dir = ScratchDir::new("pos");
    let temp = dir.join("pos.csv");
    let variant = args.variant.as_deref();
    KiCad::from_env().export_pos(board, variant, &temp)?;
    let text = fs::read_to_string(&temp)?;
    Ok(csv_file(
        cwd,
        args.output.as_deref(),
        format!("{}-pos.csv", stem_of(&project, variant)),
        text,
    )
    .after(&panel_note(board))
    .about([saved]))
}

fn cpl_result(cwd: &Path, args: &CplArgs) -> Result<Outcome> {
    let lists = assembly_lists(cwd, args)?;
    let db = CachedRotationDb {
        cache_dir: args.cache_dir.as_ref().map(|path| place(cwd, path)),
        explicit: args.db.as_ref().map(|path| place(cwd, path)),
    };
    let database = db.load(args.update)?;
    let own = own_corrections(cwd, args.local.as_deref())?;
    let mut extras = Vec::new();
    for path in &args.corrections {
        extras.push(read_overlay(&place(cwd, path))?);
    }
    let (positions, bom) = (&lists.positions, lists.bom.as_deref());
    let local = own.as_ref().map(|(_, text)| text.as_str());
    let (csv, changes) = match &lists.of_panel {
        Some(_) => {
            let own = correct_panel(positions, bom, &database, local, &extras)?;
            let changes = own.told(args.verbose);
            (own.csv, changes)
        }
        None => {
            let own = correct_position(positions, bom, &database, local, &extras)?;
            let changes = own.told(args.verbose);
            (own.csv, changes)
        }
    };
    let compared = match bom {
        Some(bom) => compare(bom, &csv, lists.of_panel.as_ref())?,
        None => None,
    };
    let compared = compared.unwrap_or_default();
    let report = match (args.quiet, &own) {
        (true, Some(_)) => String::new(),
        (true, None) => unused_warning(&lists.origin),
        (false, Some((file, _))) => {
            format!("Corrections of the project: {}\n{changes}", file.display())
        }
        (false, None) => format!("{}{changes}", unused_warning(&lists.origin)),
    };
    let report = panel_note(&lists.origin) + report.as_str();
    if args.dry_run {
        let note = Outcome::note(format!("{report}Not writing (dry-run).\n"));
        return Ok(with_comparison(note, &compared).about(lists.saved));
    }
    let name = format!("{}-cpl.csv", lists.stem);
    let file = csv_file(cwd, args.output.as_deref(), name, csv);
    Ok(with_comparison(file.after(&report), &compared).about(lists.saved))
}

/// The corrections of a panel lie beside its board.
fn unused_warning(origin: &Path) -> String {
    let board = panel::origin(origin).map(|own| own.board);
    let file = corrections_beside(board.as_deref().unwrap_or(origin));
    let note = file.map(|file| format!("warning: {}\n", unused_corrections_note(&file)));
    note.unwrap_or_default()
}

/// What a CPL is made from.
struct AssemblyLists {
    positions: String,
    /// Of one board, also for a panel.
    bom: Option<String>,
    of_panel: Option<OfPanel>,
    /// The board, or the position file.
    origin: PathBuf,
    stem: String,
    saved: Vec<SavedFile>,
}

fn assembly_lists(cwd: &Path, args: &CplArgs) -> Result<AssemblyLists> {
    let choices = FallbackChoice::parse_all(&args.use_fallback)?;
    let input = args.input.as_ref().map(|path| place(cwd, path));
    let table = input.filter(|path| path.extension().is_some_and(|own| own == "csv"));
    match table {
        Some(_) if args.variant.is_some() => bail!("--variant needs the project. A position file has the parts of one variant already"),
        Some(_) if !choices.is_empty() => bail!("--use-fallback needs the project, whose symbols name the spare parts. With a position file, the file of --bom says what is ordered"),
        Some(path) => lists_of_table(path, args.bom.as_ref().map(|bom| place(cwd, bom))),
        None => lists_of_project(cwd, args, &choices),
    }
}

fn lists_of_table(path: PathBuf, bom: Option<PathBuf>) -> Result<AssemblyLists> {
    let stem = path.file_stem().map(|stem| stem.to_string_lossy());
    Ok(AssemblyLists {
        positions: fs::read_to_string(&path)?,
        bom: bom.map(fs::read_to_string).transpose()?,
        of_panel: None,
        stem: stem.unwrap_or("positions".into()).into_owned(),
        origin: path,
        saved: Vec::new(),
    })
}

fn lists_of_project(
    cwd: &Path,
    args: &CplArgs,
    choices: &[FallbackChoice],
) -> Result<AssemblyLists> {
    let project = resolve_in(
        cwd,
        args.input.as_deref(),
        args.schematic.as_deref(),
        args.board.as_deref(),
    )?;
    let of_panel = of_panel(&project)?;
    let schematic = schematic_of(&project, of_panel.as_ref(), args.schematic.is_some())?;
    let board = project.board.as_ref().context("no board")?;
    require_file(board, "board")?;
    let saved = vec![SavedFile::of(&schematic), SavedFile::of(board)];
    let dir = ScratchDir::new("cpl");
    let kicad = KiCad::from_env();
    let bom_path = dir.join("bom.csv");
    let pos_path = dir.join("pos.csv");
    let variant = args.variant.as_deref();
    kicad.export_bom(&schematic, variant, &bom_path)?;
    kicad.export_pos(board, variant, &pos_path)?;
    let bom = fs::read_to_string(&bom_path)?;
    Ok(AssemblyLists {
        positions: fs::read_to_string(&pos_path)?,
        bom: Some(jlcpcb_bom(&bom, choices)?.csv),
        of_panel,
        origin: board.clone(),
        stem: stem_of(&project, variant),
        saved,
    })
}

/// The corrections in the file `local`, or in the one that `pcbcraft.yaml` names.
fn own_corrections(cwd: &Path, local: Option<&Path>) -> Result<Option<(PathBuf, String)>> {
    let file = match local {
        Some(path) => Some(path.to_path_buf()),
        None => load_config(cwd)?.export.corrections,
    };
    let Some(file) = file else {
        return Ok(None);
    };
    let text = fs::read_to_string(place(cwd, &file));
    let text = text.with_context(|| format!("cannot read {}", file.display()))?;
    Ok(Some((file, text)))
}

fn gerbers_result(cwd: &Path, args: &FileArgs) -> Result<Outcome> {
    let project = resolve_in(
        cwd,
        args.input.as_deref(),
        args.schematic.as_deref(),
        args.board.as_deref(),
    )?;
    let board = project.board.as_ref().context("no board")?;
    require_file(board, "board")?;
    let saved = SavedFile::of(board);
    let dir = ScratchDir::new("gerber");
    let kicad = KiCad::from_env();
    let variant = args.variant.as_deref();
    kicad.export_gerbers(board, variant, &dir)?;
    kicad.export_drill_split(board, &dir)?;
    let bytes = zip_bytes(&dir)?;
    let name = format!("{}-gerbers.zip", stem_of(&project, variant));
    let target = Target::of(cwd, args.output.as_deref(), &name);
    let file = Outcome::file(name, MediaType::Zip, bytes, target);
    let note = panel_note(board) + rules_note(&kicad, board).as_str();
    Ok(file.after(&note).about([saved]))
}

/// The last moment to hear that DRC was silent about what cannot be made.
/// A board without a project has no rules to compare.
fn rules_note(kicad: &KiCad, board: &Path) -> String {
    if !board.with_extension("kicad_pro").is_file() {
        return String::new();
    }
    match loose_rules(board) {
        Ok(LooseRules { rules, .. }) if rules.is_empty() => String::new(),
        Ok(loose) => match kicad.load(board) {
            Ok(geometry) => loose_note(&loose, |rule| smallest(&geometry, rule)),
            Err(err) => {
                let note = loose_note(&loose, |_| Smallest::NotMeasured);
                format!("{note}the board was not measured: {err:#}\n")
            }
        },
        Err(err) => {
            format!("the rules of the project were not compared with a fabricator: {err:#}\n")
        }
    }
}

/// `on_board` measures what a rule limits.
fn loose_note(loose: &LooseRules, on_board: impl Fn(&str) -> Smallest) -> String {
    let mut is_all_fine = true;
    let rules = loose.rules.iter().map(|rule| {
        let needs = rule.to.parse().unwrap_or(f64::INFINITY);
        let found = match on_board(&rule.label) {
            Smallest::At(size, at) if size + 1e-6 < needs => {
                is_all_fine = false;
                let size = format_mm(size);
                format!("the board has {size} mm at {:.2},{:.2}", at.x, at.y)
            }
            Smallest::At(size, _) => {
                format!("the smallest on the board is {} mm", format_mm(size))
            }
            Smallest::None => "the board has none that small".to_string(),
            Smallest::NotMeasured => {
                is_all_fine = false;
                "not measured on the board".to_string()
            }
        };
        let (label, from, to) = (&rule.label, &rule.from, &rule.to);
        format!("{label} {from} mm, needs {to} mm ({found})")
    });
    let rules = rules.collect::<Vec<_>>().join("; ");
    let whom = match loose.fabricators.as_slice() {
        [one] => format!("than {one} makes"),
        all => format!("than any fabricator pcbcraft knows ({})", all.join(", ")),
    };
    let setup = loose.fabricators.join("` or `pcbcraft board setup ");
    match is_all_fine {
        true => format!(
            "Board Setup allows less {whom}, but nothing on the board is so small: {rules}. `pcbcraft board setup {setup}` raises the rules, so that it stays so\n"
        ),
        false => format!(
            "Board Setup allows less {whom}, so DRC can pass a board that they refuse: {rules}. `pcbcraft board setup {setup}` raises the rules, then run DRC again\n"
        ),
    }
}

fn drawing_result(cwd: &Path, args: &DrawingArgs) -> Result<Outcome> {
    let project = resolve_in(cwd, args.input.as_deref(), None, args.board.as_deref())?;
    let board = project.board.as_ref().context("no board")?;
    require_file(board, "board")?;
    let saved = SavedFile::of(board);
    let sides = match &args.side {
        Some(text) => {
            let side = Side::parse(text).context("side must be front or back")?;
            vec![side]
        }
        None => Vec::new(),
    };
    let kicad = KiCad::from_env();
    let dir = ScratchDir::new("draw");
    let dxf_path = dir.join("outline.dxf");
    let drill_path = dir.join("drills.drl");
    kicad.export_dxf_outline(board, &dxf_path)?;
    kicad.export_excellon(board, &drill_path)?;
    let mut geometry = parse_outline(&fs::read_to_string(&dxf_path)?)?;
    let drills = excellon::parse(&fs::read_to_string(&drill_path)?)?;
    geometry.holes = drills.holes;
    geometry.slots = drills.slots;
    let page = mechanical_page(&sides, &geometry)?;
    let bytes = if args.full {
        let faces: Vec<Side> = if sides.is_empty() {
            vec![Side::Front, Side::Back]
        } else {
            sides.clone()
        };
        let mut svgs = Vec::new();
        for side in faces {
            let path = dir.join(format!("{}.svg", side.as_str()));
            kicad.export_svg(board, side, true, &path)?;
            svgs.push((side, fs::read_to_string(&path)?));
        }
        PdfRenderer.color(&page, &svgs)?
    } else {
        PdfRenderer.mechanical(&page, &geometry)?
    };
    let name = format!("{}-drawing.pdf", project.stem());
    let target = Target::of(cwd, args.output.as_deref(), &name);
    Ok(Outcome::file(name, MediaType::Pdf, bytes, target).about([saved]))
}

fn two_d_result(cwd: &Path, args: &TwoDArgs) -> Result<Outcome> {
    if args.around_space.is_some() && args.symbol.is_none() {
        bail!("--around-space requires --symbol");
    }
    let project = resolve_in(cwd, args.input.as_deref(), None, args.board.as_deref())?;
    let board = project.board.as_ref().context("no board")?;
    require_file(board, "board")?;
    let saved = SavedFile::of(board);
    let marks = super::marks::parse(&args.mark)?;
    let guides = Guides {
        labels: args.labels,
        grid: args.grid,
        highlight: args.highlight.clone(),
    };
    let requested = requested_face(args.side.as_deref())?;
    // Framing needs only outlines, not clearance rules, so a lone .kicad_pcb
    // renders and no geometry cache is written.
    let kicad = KiCad::from_env();
    let geometry = kicad.load(board)?;
    let board_window = board_window(&geometry);
    let (square, face) = match &args.symbol {
        Some(symbol) => {
            let margin = match &args.around_space {
                Some(text) => parse_millimetres(text)?,
                None => 5.0,
            };
            let (bounds, shapes) = symbol_view(&geometry, symbol)?;
            let own = symbol_face(&shapes);
            (square_around(bounds, margin), requested.unwrap_or(own))
        }
        // KiCad writes an image a few percent smaller than requested and keeps
        // the centre, so a margin keeps the board edges in the picture.
        None => (
            square_around(
                board_window,
                KICAD_WHOLE_BOARD_MARGIN * board_window.longer_side(),
            ),
            requested.unwrap_or(Face::Front),
        ),
    };
    // The camera is always aimed explicitly, so the pixel frame does not
    // depend on how KiCad fits a whole board by itself.
    let camera = render_frame(board_window, square);
    let variant = args.variant.as_deref();
    let stem = stem_of(&project, variant);
    let name = picture_name(&stem, args.symbol.as_deref(), requested);
    let dir = ScratchDir::new("2d");
    let temp = dir.join("render.png");
    let side = face.render_side();
    kicad.render_top(board, variant, &temp, args.width, side, camera)?;
    let bytes = fs::read(&temp)?;
    let (width, height) = png_size(&bytes)?;
    let frame = camera.pixels(board_window, args.width, width, height, face == Face::Back);
    // Only this face is in the picture.
    let shown = match face {
        Face::Front => ["F.Cu".to_string()],
        Face::Back => ["B.Cu".to_string()],
    };
    let mut all = guides
        .marks(&geometry, &frame, Some(&shown))
        .map_err(|err| anyhow::anyhow!("{err}"))?;
    all.extend(marks);
    let bytes = super::marks::paint(bytes, &frame, &all)?;
    let target = Target::of(cwd, args.output.as_deref(), &name);
    Ok(Outcome::image(name, bytes, frame, target).about([saved]))
}

fn requested_face(side: Option<&str>) -> Result<Option<Face>> {
    side.map(|side| {
        Face::parse(side).with_context(|| format!("--side must be front or back, not '{side}'"))
    })
    .transpose()
}

/// A part seen from a side that was asked for has a name of its own, so both
/// sides can lie beside each other.
fn picture_name(project: &str, symbol: Option<&str>, requested: Option<Face>) -> String {
    match (symbol, requested) {
        (Some(symbol), Some(Face::Front)) => format!("{project}-{symbol}-front-2d.png"),
        (Some(symbol), Some(Face::Back)) => format!("{project}-{symbol}-back-2d.png"),
        (Some(symbol), None) => format!("{project}-{symbol}-2d.png"),
        (None, Some(Face::Back)) => format!("{project}-back-2d.png"),
        (None, _) => format!("{project}-2d.png"),
    }
}

/// A CSV the command made, going to `output` or to `name` in `cwd`.
fn csv_file(cwd: &Path, output: Option<&Path>, name: String, text: String) -> Outcome {
    let target = Target::of(cwd, output, &name);
    Outcome::file(name, MediaType::Csv, text.into_bytes(), target)
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use pcbcraft_domain::geometry::{board_window, Face, Point};
    use serde_json::json;

    use super::{cpl, loose_note, picture_name, requested_face, two_d, LooseRules, Smallest};
    use crate::commands::args::{CplArgs, TwoDArgs};
    use crate::commands::output::{Frontend, Product, ScratchDir};
    use pcbcraft_application::ports::BoardSource;
    use pcbcraft_kicad::board_setup::Change;
    use pcbcraft_kicad::KiCad;

    const FIXTURE: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/two-resistors");

    #[test]
    fn a_side_that_is_given_wins_and_names_the_picture() {
        let back = requested_face(Some("back")).unwrap();
        assert_eq!(back, Some(Face::Back));
        assert_eq!(picture_name("pi", Some("J17"), back), "pi-J17-back-2d.png");
        assert_eq!(picture_name("pi", Some("J17"), None), "pi-J17-2d.png");
        assert_eq!(picture_name("pi", None, back), "pi-back-2d.png");
        assert_eq!(picture_name("pi", None, None), "pi-2d.png");
        let wrong = requested_face(Some("left")).unwrap_err();
        assert!(wrong.to_string().contains("not 'left'"), "{wrong}");
    }

    /// Needs `kicad-cli`, as the test of the frame does.
    #[test]
    #[ignore = "needs kicad-cli"]
    fn both_sides_of_the_board_can_be_seen_around_a_part() {
        let dir = ScratchDir::new("render-side");
        for file in ["board.kicad_pcb", "board.kicad_pro"] {
            std::fs::copy(Path::new(FIXTURE).join(file), dir.join(file)).unwrap();
        }
        let picture = |view: serde_json::Value| {
            let args: TwoDArgs = serde_json::from_value(view).unwrap();
            let Product::File { artifact, .. } = two_d(&dir, &args).product else {
                panic!("a file");
            };
            artifact.bytes
        };
        let view = |side| json!({"input": "board.kicad_pcb", "symbol": "R1", "side": side});
        let own = picture(json!({"input": "board.kicad_pcb", "symbol": "R1"}));
        assert!(own == picture(view("front")), "R1 is on the front");
        assert!(own != picture(view("back")), "the other side was asked for");
    }

    /// A CPL of one part on the back, whose BOM has `number` for it.
    fn exported_cpl(dir: &ScratchDir, number: &str) -> crate::commands::output::CommandOutput {
        std::fs::create_dir_all(dir.join("")).unwrap();
        for (name, text) in [
            (
                "pos.csv",
                "Ref,Val,Package,PosX,PosY,Rot,Side\nQ1,X,SOT-23,1,2,0,bottom\n",
            ),
            (
                "bom.csv",
                &format!("Designator,Comment,LCSC Part #\nQ1,X,{number}\n"),
            ),
            ("db.csv", "pattern,rotation\n^SOT-23,-90\n"),
        ] {
            std::fs::write(dir.join(name), text).unwrap();
        }
        let args: CplArgs = serde_json::from_value(
            json!({"input": "pos.csv", "bom": "bom.csv", "db": "db.csv", "quiet": true}),
        )
        .unwrap();
        cpl(&dir.join(""), &args).deliver(Frontend::Cli)
    }

    #[test]
    fn a_cpl_that_does_not_match_the_bom_is_written_and_fails() {
        let dir = ScratchDir::new("cpl-lists");
        let good = exported_cpl(&dir, "C1");
        assert_eq!(good.code, 0, "{}", good.stderr);
        std::fs::remove_file(dir.join("pos-cpl.csv")).unwrap();
        let bad = exported_cpl(&dir, "");
        assert_eq!(bad.code, 1);
        assert!(bad.stderr.contains("without an LCSC number"), "{bad:?}");
        assert!(dir.join("pos-cpl.csv").is_file());
    }

    #[test]
    fn a_loose_rule_comes_with_what_the_board_really_has() {
        let rule = |label: &str| Change {
            label: label.into(),
            from: "0.2".into(),
            to: "0.25".into(),
        };
        let loose = LooseRules {
            fabricators: vec!["jlcpcb".into()],
            rules: vec![rule("min_via_diameter"), rule("min_hole_to_hole")],
        };
        let place = Point::new(1.0, 2.0);
        let told = |via: f64| {
            loose_note(&loose, |rule| match rule {
                "min_via_diameter" => Smallest::At(via, place),
                _ => Smallest::None,
            })
        };
        let fine = told(0.4);
        assert!(
            fine.contains("(the smallest on the board is 0.4 mm)"),
            "{fine}"
        );
        assert!(fine.contains("nothing on the board is so small"), "{fine}");
        let used = told(0.2);
        assert!(
            used.contains("(the board has 0.2 mm at 1.00,2.00)"),
            "{used}"
        );
        assert!(used.contains("then run DRC again"), "{used}");
    }

    #[test]
    fn corrections_that_nobody_named_are_not_passed_over_in_silence() {
        let dir = ScratchDir::new("cpl-corrections");
        std::fs::create_dir_all(dir.join("")).unwrap();
        let turn = "transformations:\n  - ref: Q1\n    rotation: 45\n";
        std::fs::write(dir.join("corrections.yaml"), turn).unwrap();
        let angle = || {
            let table = std::fs::read_to_string(dir.join("pos-cpl.csv")).unwrap();
            table.trim().rsplit(',').next().unwrap().to_string()
        };

        let warned = exported_cpl(&dir, "C1");
        assert_eq!(warned.code, 0);
        assert!(
            warned.stderr.contains("corrections.yaml is not used"),
            "{warned:?}"
        );
        assert_eq!(angle(), "90.000000");

        let named = "export:\n  corrections: corrections.yaml\n";
        std::fs::write(dir.join("pcbcraft.yaml"), named).unwrap();
        let turned = exported_cpl(&dir, "C1");
        assert!(!turned.stderr.contains("not used"), "{turned:?}");
        assert_eq!(angle(), "225.000000");
    }

    /// Bounding box of the pixels KiCad painted: the background is transparent.
    fn painted_box(png_bytes: &[u8]) -> (f64, f64, f64, f64) {
        let decoder = png::Decoder::new(png_bytes);
        let mut reader = decoder.read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size()];
        let info = reader.next_frame(&mut pixels).unwrap();
        assert_eq!(
            info.color_type,
            png::ColorType::Rgba,
            "a transparent render"
        );
        let (mut x0, mut y0, mut x1, mut y1) = (u32::MAX, u32::MAX, 0, 0);
        for y in 0..info.height {
            for x in 0..info.width {
                if pixels[((y * info.width + x) * 4 + 3) as usize] > 128 {
                    (x0, y0, x1, y1) = (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1));
                }
            }
        }
        (x0.into(), y0.into(), x1.into(), y1.into())
    }

    /// KiCad draws the board where the pixel frame says it is.
    /// Needs `kicad-cli`: `cargo test -p pcbcraft -- --ignored render_frame`.
    #[test]
    #[ignore = "needs kicad-cli"]
    fn the_render_frame_matches_the_board_kicad_draws() {
        let dir = ScratchDir::new("render-frame");
        for file in ["board.kicad_pcb", "board.kicad_pro"] {
            std::fs::copy(Path::new(FIXTURE).join(file), dir.join(file)).unwrap();
        }
        let geometry = KiCad::from_env()
            .load(&dir.join("board.kicad_pcb"))
            .unwrap();
        let edges = board_window(&geometry);
        let views = [
            json!({"input": "board.kicad_pcb", "side": "front", "width": 400}),
            json!({"input": "board.kicad_pcb", "side": "back", "width": 400}),
            json!({"input": "board.kicad_pcb", "width": 1024}),
            // R1 sits 10 mm from the left and top edges, so both edges are in view.
            json!({"input": "board.kicad_pcb", "symbol": "R1", "around_space": "14mm", "width": 400}),
            json!({"input": "board.kicad_pcb", "symbol": "R1", "side": "back", "around_space": "14mm", "width": 400}),
        ];
        for view in views {
            let args: TwoDArgs = serde_json::from_value(view.clone()).unwrap();
            let outcome = two_d(&dir, &args);
            assert_eq!(outcome.code, 0, "{}", outcome.notes);
            let Product::File { artifact, .. } = outcome.product else {
                panic!("a file");
            };
            let frame = artifact.frame.expect("a framed picture");
            let (ax, ay) = frame.to_px(Point::new(edges.x_min, edges.y_min));
            let (bx, by) = frame.to_px(Point::new(edges.x_max, edges.y_max));
            let (w, h) = (f64::from(frame.width), f64::from(frame.height));
            let expected = (
                ax.min(bx).max(0.0),
                ay.min(by).max(0.0),
                ax.max(bx).min(w),
                ay.max(by).min(h),
            );
            let painted = painted_box(&artifact.bytes);
            let off = [
                painted.0 - expected.0,
                painted.1 - expected.1,
                painted.2 - expected.2,
                painted.3 - expected.3,
            ];
            assert!(
                off.iter().all(|d| d.abs() <= 3.0),
                "{view}: painted {painted:?}, expected {expected:?}"
            );
        }

        // A lone board renders too: framing needs no clearance rules, and no cache is written.
        let lone = ScratchDir::new("render-lone");
        std::fs::copy(
            Path::new(FIXTURE).join("board.kicad_pcb"),
            lone.join("board.kicad_pcb"),
        )
        .unwrap();
        let args: TwoDArgs =
            serde_json::from_value(json!({"input": "board.kicad_pcb", "width": 256})).unwrap();
        let outcome = two_d(&lone, &args);
        assert_eq!(outcome.code, 0, "{}", outcome.notes);
        assert!(!lone.join(".pcbcraft").exists());
    }
}

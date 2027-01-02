//! Write the sheets of a stackup into the board file, and read what a board says
//! about its build.

use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Context, Result};
use pcbcraft_domain::stackup::{layer_name, Build, SheetKind, Stackup, OUNCE_MM};
use serde_json::Value;

use super::copper_layers::{copper_layers, with_copper_layers};
use super::format_mm;
use crate::closed_board;
use crate::form::{Edits, Form};
use crate::saved::SavedFile;
use crate::scratch::ScratchDir;

/// Of FR4, which is what KiCad takes too. Factories do not name it.
const LOSS_TANGENT: f64 = 0.02;
const DEFAULT_THICKNESS_MM: f64 = 1.6;

/// What became of the board file.
#[derive(Debug, Clone, PartialEq)]
pub struct StackupChange {
    /// How many copper layers the board had.
    pub layers_before: usize,
    /// Of the finished board, with solder mask.
    pub thickness_mm: f64,
    pub thickness_before_mm: Option<f64>,
    /// The board had one already, with these heights or others.
    pub had_stackup: bool,
    /// The board asks for vias that are filled and capped.
    pub has_filled_vias: bool,
    /// Nothing had to be written.
    pub is_same: bool,
    /// The board from before, beside the new one.
    pub backup: Option<PathBuf>,
}

/// How a board is built, as far as its file says it. Without a stackup in it,
/// 1 oz outside and half an ounce inside.
pub fn read_build(board: &str) -> Result<Build> {
    let root = root(board)?;
    let layers = copper_names(board, root).len();
    let general = root.child(board, "general");
    let thickness = general.and_then(|own| number(board, own, "thickness"));
    let rows = stackup_of(board, root).map_or_else(Vec::new, |own| rows(board, own));
    let copper = |name: &str| {
        let own = rows.iter().find(|(own, _)| own == name)?;
        number(board, own.1, "thickness").filter(|mm| *mm > 0.0)
    };
    // Half an ounce is 0.0152 mm in a finished core.
    let ounces = |mm: Option<f64>, usual: f64| {
        mm.map_or(usual, |mm| ((mm / OUNCE_MM * 2.0).round() / 2.0).max(0.5))
    };
    Ok(Build {
        layers,
        thickness_mm: thickness.unwrap_or(DEFAULT_THICKNESS_MM),
        outer_oz: ounces(copper("F.Cu"), 1.0),
        inner_oz: match layers {
            0..=2 => 0.0,
            _ => ounces(copper("In1.Cu"), 0.5),
        },
    })
}

/// Puts a stackup into the board file, after KiCad has read a copy of it. With
/// `filled_vias` also whether the vias are filled and capped.
pub fn apply_stackup(
    path: &Path,
    stackup: &Stackup,
    filled_vias: Option<bool>,
    kicad_bin: &Path,
) -> Result<StackupChange> {
    let text = closed_board::read(path)?;
    let (mut next, mut change) = with_stackup(&text, stackup)?;
    if let Some(wanted) = filled_vias {
        next = with_filled_vias(&next, wanted)?;
    }
    change.has_filled_vias = has_filled_vias(&next)?;
    if next == text {
        change.is_same = true;
        return Ok(change);
    }
    let shown = path.display();
    ensure!(
        !SavedFile::of(path).open,
        "KiCad has {shown} open, and would put the old stackup back when it saves. Close the board there. After a crash of KiCad delete the file that ends in .lck beside it"
    );
    ensure!(
        !closed_board::waits(path, &text)?,
        "a change of {shown} waits for a decision, and would be lost. End it with kicad_resolve first"
    );
    probe(&next, stackup, kicad_bin)
        .context("KiCad does not read the stackup as it was meant; the board was not changed")?;
    change.backup = Some(closed_board::replace(path, &text, &next)?);
    Ok(change)
}

pub(super) fn root(board: &str) -> Result<Form> {
    let root = Form::first(board).filter(|own| own.head(board) == "kicad_pcb");
    root.context("expected a kicad_pcb file")
}

fn number(text: &str, form: Form, name: &str) -> Option<f64> {
    form.child(text, name)?.numbers(text).first().copied()
}

fn copper_names(text: &str, root: Form) -> Vec<String> {
    let layers = copper_layers(text, root).into_iter();
    layers.map(|(name, _)| name).collect()
}

fn stackup_of(text: &str, root: Form) -> Option<Form> {
    root.child(text, "setup")?.child(text, "stackup")
}

/// The layers of a stackup by name.
fn rows(text: &str, stackup: Form) -> Vec<(String, Form)> {
    let own = stackup.children(text).into_iter();
    own.filter(|own| own.head(text) == "layer")
        .filter_map(|own| Some((own.string(text, 0)?, own)))
        .collect()
}

/// The text of the board with the stackup and its number of copper layers. What the file says about mask, silk,
/// paste, and finish stays.
fn with_stackup(text: &str, stackup: &Stackup) -> Result<(String, StackupChange)> {
    let layers_before = copper_names(text, root(text)?).len();
    let count = stackup.layers();
    let text = &with_copper_layers(text, count)?;
    let root = root(text)?;
    let names = copper_names(text, root);
    for index in 0..count {
        let name = layer_name(index, count);
        ensure!(names.contains(&name), "the board has no layer {name}");
    }
    let old = stackup_of(text, root);
    let old_rows = old.map_or_else(Vec::new, |own| rows(text, own));
    let mut copper = old_rows.iter().filter(|(name, _)| name.ends_with(".Cu"));
    let ends = copper.next().map(|first| (first.1.start, first.1.end));
    let ends = ends.map(|(start, end)| (start, copper.next_back().map_or(end, |last| last.1.end)));

    let mut edits = Edits::default();
    let mut mask = MASK_MM * 2.0;
    match (old, ends) {
        (Some(_), Some(ends)) => {
            let around = old_rows
                .iter()
                .filter(|(_, own)| own.end <= ends.0 || own.start >= ends.1);
            mask = around
                .filter_map(|(_, own)| number(text, *own, "thickness"))
                .sum();
            edits.replace_span(ends, sheets(stackup).join("\n\t\t\t"));
        }
        // A stackup without copper says nothing that is worth keeping.
        (Some(own), None) => edits.replace(own, whole(text, root, stackup)),
        (None, _) => {
            let own = whole(text, root, stackup);
            match root.child(text, "setup") {
                Some(setup) => {
                    let at = setup.start + "(setup".len();
                    ensure!(
                        text[setup.start..].starts_with("(setup"),
                        "the setup of the board"
                    );
                    edits.insert(at, format!("\n\t\t{own}"));
                }
                None => {
                    let after = root
                        .child(text, "layers")
                        .context("the board has no layers")?;
                    edits.insert(after.end, format!("\n\t(setup\n\t\t{own}\n\t)"));
                }
            }
        }
    }
    let thickness_mm = stackup.thickness_mm() + mask;
    let general = root.child(text, "general");
    let thickness = general.and_then(|own| own.child(text, "thickness"));
    let before = thickness.and_then(|own| own.numbers(text).first().copied());
    let is_as_before = before.is_some_and(|own| (own - thickness_mm).abs() < 1e-4);
    match (thickness, general) {
        _ if is_as_before => {}
        (Some(own), _) => edits.replace(own, format!("(thickness {})", format_mm(thickness_mm))),
        (None, Some(own)) => edits.insert(
            own.end - 1,
            format!(" (thickness {})", format_mm(thickness_mm)),
        ),
        (None, None) => {}
    }
    let next = edits.made_in(text);
    let change = StackupChange {
        layers_before,
        thickness_mm,
        thickness_before_mm: before,
        had_stackup: ends.is_some(),
        has_filled_vias: false,
        is_same: false,
        backup: None,
    };
    Ok((next, change))
}

/// What the board says about the holes of its vias. Both make a via that a pad can
/// stand on.
const HOLE_ROWS: [&str; 2] = ["capping", "filling"];
/// The first format of a board file that has these rows.
const HOLE_ROWS_SINCE: f64 = 20250228.0;

/// Whether each of these rows says yes. One that is missing does not.
fn hole_rows(text: &str) -> Result<[bool; 2]> {
    let setup = root(text)?.child(text, "setup");
    Ok(HOLE_ROWS.map(|name| {
        let own = setup.and_then(|own| own.child(text, name));
        own.is_some_and(|own| own.text(text) == format!("({name} yes)"))
    }))
}

fn has_filled_vias(text: &str) -> Result<bool> {
    Ok(hole_rows(text)? == [true; 2])
}

/// The text of a board that has a setup, with vias that are filled and capped or not.
fn with_filled_vias(text: &str, wanted: bool) -> Result<String> {
    // A board can have one without the other, and then neither answer is there.
    if hole_rows(text)? == [wanted; 2] {
        return Ok(text.into());
    }
    let root = root(text)?;
    let format = number(text, root, "version").unwrap_or_default();
    ensure!(
        format >= HOLE_ROWS_SINCE,
        "the board is in a format of KiCad 9 or older, which has no place for filled vias. Open it in KiCad 10, save it, close it, and try again"
    );
    let setup = root
        .child(text, "setup")
        .context("the board has no setup")?;
    let word = if wanted { "yes" } else { "no" };
    let mut edits = Edits::default();
    for name in HOLE_ROWS {
        let row = format!("({name} {word})");
        match setup.child(text, name) {
            Some(own) => edits.replace(own, row),
            None => edits.insert(setup.end - 1, format!("\t{row}\n\t")),
        }
    }
    Ok(edits.made_in(text))
}

/// Of a side, when the board does not say. It is what KiCad takes.
const MASK_MM: f64 = 0.01;

/// Copper and insulation, as KiCad writes them.
fn sheets(stackup: &Stackup) -> Vec<String> {
    let mut own = Vec::new();
    for layer in 0..stackup.layers() {
        own.push(row(
            &stackup.layer_name(layer),
            "copper",
            &[format!(
                "(thickness {})",
                format_mm(stackup.copper_mm(layer))
            )],
        ));
        if layer + 1 == stackup.layers() {
            break;
        }
        let sheets = stackup.sheets(layer);
        // One entry holds all sheets between two copper layers, and has one type.
        let is_core = sheets.iter().all(|own| own.kind == SheetKind::Core);
        let kind = if is_core {
            SheetKind::Core
        } else {
            SheetKind::Prepreg
        };
        let mut parts = Vec::new();
        for (index, sheet) in sheets.iter().enumerate() {
            if index > 0 {
                parts.push("addsublayer".to_string());
            }
            parts.push(format!("(thickness {})", format_mm(sheet.mm)));
            parts.push(format!("(material {})", quoted(&sheet.material)));
            parts.push(format!("(epsilon_r {})", format_mm(sheet.epsilon)));
            parts.push(format!("(loss_tangent {LOSS_TANGENT})"));
        }
        own.push(row(
            &format!("dielectric {}", layer + 1),
            kind.name(),
            &parts,
        ));
    }
    own
}

pub(super) fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

fn row(name: &str, kind: &str, parts: &[String]) -> String {
    let mut own = format!("(layer {}\n\t\t\t\t(type {})", quoted(name), quoted(kind));
    for part in parts {
        own += &format!("\n\t\t\t\t{part}");
    }
    own + "\n\t\t\t)"
}

/// A stackup with the outer layers that the board has.
fn whole(text: &str, root: Form, stackup: &Stackup) -> String {
    let layers = root.child(text, "layers");
    let layers = layers.map_or_else(Vec::new, |own| own.children(text));
    let names: Vec<String> = layers
        .iter()
        .filter_map(|own| own.string(text, 0))
        .collect();
    let outer = |name: &str, kind: &str, parts: &[String]| {
        let is_there = names.iter().any(|own| own == name);
        is_there.then(|| row(name, kind, parts))
    };
    let mask = [format!("(thickness {MASK_MM})")];
    let mut own: Vec<String> = Vec::new();
    own.extend(outer("F.SilkS", "Top Silk Screen", &[]));
    own.extend(outer("F.Paste", "Top Solder Paste", &[]));
    own.extend(outer("F.Mask", "Top Solder Mask", &mask));
    own.extend(sheets(stackup));
    own.extend(outer("B.Mask", "Bottom Solder Mask", &mask));
    own.extend(outer("B.Paste", "Bottom Solder Paste", &[]));
    own.extend(outer("B.SilkS", "Bottom Silk Screen", &[]));
    own.push("(copper_finish \"None\")".into());
    own.push("(dielectric_constraints no)".into());
    format!("(stackup\n\t\t\t{}\n\t\t)", own.join("\n\t\t\t"))
}

/// Lets KiCad read a copy, and compares what it lists for the factory.
fn probe(text: &str, stackup: &Stackup, kicad_bin: &Path) -> Result<()> {
    let dir = ScratchDir::new("stackup-probe");
    let board = dir.join("board.kicad_pcb");
    fs::write(&board, constrained(text)?)?;
    let (status, _, stderr) = crate::command::output(
        kicad_bin,
        &[
            "pcb".into(),
            "export".into(),
            "gerbers".into(),
            // The smallest export that comes with a job file.
            "--layers".into(),
            "Edge.Cuts".into(),
            "--output".into(),
            dir.join("out").display().to_string(),
            board.display().to_string(),
        ],
    )?;
    let job = fs::read_to_string(dir.join("out").join("board-job.gbrjob"));
    let Ok(job) = job else {
        bail!(
            "kicad-cli could not load the board (exit {:?})\n{stderr}",
            status.code()
        );
    };
    let job: Value = serde_json::from_str(&job).context("the job file of KiCad")?;
    compare(&job, stackup)
}

/// KiCad lists the permittivity only when the board asks the factory to keep it.
fn constrained(text: &str) -> Result<String> {
    let own = stackup_of(text, root(text)?).context("the stackup is not in the file")?;
    let mut edits = Edits::default();
    match own.child(text, "dielectric_constraints") {
        Some(form) => edits.replace(form, "(dielectric_constraints yes)"),
        None => edits.insert(own.end - 1, " (dielectric_constraints yes)"),
    }
    Ok(edits.made_in(text))
}

fn compare(job: &Value, stackup: &Stackup) -> Result<()> {
    let rows = job["MaterialStackup"].as_array();
    let rows = rows.context("KiCad lists no stackup")?.iter();
    let rows = rows.filter(|row| row["Type"] == "Copper" || row["Type"] == "Dielectric");
    let read = |own: &Value| match own {
        Value::String(text) => text.parse().ok(),
        own => own.as_f64(),
    };
    let found = rows.map(|row| {
        let is_copper = row["Type"] == "Copper";
        let epsilon = if is_copper {
            None
        } else {
            read(&row["DielectricConstant"])
        };
        (is_copper, read(&row["Thickness"]), epsilon)
    });
    let found: Vec<(bool, Option<f64>, Option<f64>)> = found.collect();
    let mut wanted = Vec::new();
    for layer in 0..stackup.layers() {
        wanted.push((true, stackup.copper_mm(layer), None));
        if layer + 1 < stackup.layers() {
            let sheets = stackup.sheets(layer).iter();
            wanted.extend(sheets.map(|own| (false, own.mm, Some(own.epsilon))));
        }
    }
    let is_near = |a: f64, b: f64| (a - b).abs() < 0.001 + 0.005 * b;
    let is_same = found.len() == wanted.len()
        && found.iter().zip(&wanted).all(|(found, wanted)| {
            // A thickness is missing when KiCad would add layers of its own.
            found.0 == wanted.0
                && found.1.is_none_or(|own| is_near(own, wanted.1))
                && match (found.2, wanted.2) {
                    (Some(own), Some(epsilon)) => is_near(own, epsilon),
                    (own, epsilon) => own.is_none() && epsilon.is_none(),
                }
        });
    ensure!(is_same, "KiCad lists {found:?} in place of {wanted:?}");
    Ok(())
}

#[cfg(test)]
mod tests {
    use pcbcraft_domain::field::Stack;
    use pcbcraft_domain::stackup::Sheet;

    use super::*;
    use crate::geometry::{parse_board, parse_facts};

    fn sheet(kind: SheetKind, mm: f64, epsilon: f64) -> Sheet {
        Sheet {
            kind,
            material: "NP-155F 3313".into(),
            mm,
            epsilon,
        }
    }

    /// Two sheets of prepreg on each side of a core.
    fn four() -> Stackup {
        let outside = || {
            vec![
                sheet(SheetKind::Prepreg, 0.107, 4.1),
                sheet(SheetKind::Prepreg, 0.0994, 4.1),
            ]
        };
        Stackup::new(
            "JLC04161H-3313A",
            vec![0.035, 0.0152, 0.0152, 0.035],
            vec![
                outside(),
                vec![sheet(SheetKind::Core, 1.065, 4.38)],
                outside(),
            ],
        )
        .unwrap()
    }

    fn board(setup: &str) -> String {
        format!(
            "(kicad_pcb\n\t(version 20241229)\n\t(generator \"pcbnew\")\n\t(general\n\t\t(thickness 1.6)\n\t)\n\t(layers\n\
             \t\t(0 \"F.Cu\" signal)\n\t\t(4 \"In1.Cu\" signal)\n\t\t(6 \"In2.Cu\" signal)\n\t\t(2 \"B.Cu\" signal)\n\
             \t\t(13 \"F.Paste\" user)\n\t\t(15 \"B.Paste\" user)\n\t\t(5 \"F.SilkS\" user)\n\t\t(7 \"B.SilkS\" user)\n\
             \t\t(1 \"F.Mask\" user)\n\t\t(3 \"B.Mask\" user)\n\t\t(25 \"Edge.Cuts\" user)\n\t)\n{setup}\t(net 0 \"\")\n\
             \t(gr_rect\n\t\t(start 0 0)\n\t\t(end 10 10)\n\t\t(stroke\n\t\t\t(width 0.1)\n\t\t\t(type default)\n\t\t)\n\t\t(layer \"Edge.Cuts\")\n\t)\n)\n"
        )
    }

    const BARE: &str = "\t(setup\n\t\t(pad_to_mask_clearance 0)\n\t)\n";
    /// With another number of sheets, a green mask, and a finish.
    const OTHER: &str = "\t(setup\n\t\t(stackup\n\
        \t\t\t(layer \"F.SilkS\"\n\t\t\t\t(type \"Top Silk Screen\")\n\t\t\t)\n\
        \t\t\t(layer \"F.Paste\"\n\t\t\t\t(type \"Top Solder Paste\")\n\t\t\t)\n\
        \t\t\t(layer \"F.Mask\"\n\t\t\t\t(type \"Top Solder Mask\")\n\t\t\t\t(color \"Green\")\n\t\t\t\t(thickness 0.02)\n\t\t\t)\n\
        \t\t\t(layer \"F.Cu\"\n\t\t\t\t(type \"copper\")\n\t\t\t\t(thickness 0.035)\n\t\t\t)\n\
        \t\t\t(layer \"dielectric 1\"\n\t\t\t\t(type \"prepreg\")\n\t\t\t\t(thickness 0.1)\n\t\t\t)\n\
        \t\t\t(layer \"In1.Cu\"\n\t\t\t\t(type \"copper\")\n\t\t\t\t(thickness 0.035)\n\t\t\t)\n\
        \t\t\t(layer \"dielectric 2\"\n\t\t\t\t(type \"core\")\n\t\t\t\t(thickness 1.24)\n\t\t\t)\n\
        \t\t\t(layer \"In2.Cu\"\n\t\t\t\t(type \"copper\")\n\t\t\t\t(thickness 0.035)\n\t\t\t)\n\
        \t\t\t(layer \"dielectric 3\"\n\t\t\t\t(type \"prepreg\")\n\t\t\t\t(thickness 0.1)\n\t\t\t)\n\
        \t\t\t(layer \"B.Cu\"\n\t\t\t\t(type \"copper\")\n\t\t\t\t(thickness 0.035)\n\t\t\t)\n\
        \t\t\t(layer \"B.Mask\"\n\t\t\t\t(type \"Bottom Solder Mask\")\n\t\t\t\t(color \"Green\")\n\t\t\t\t(thickness 0.02)\n\t\t\t)\n\
        \t\t\t(layer \"B.Paste\"\n\t\t\t\t(type \"Bottom Solder Paste\")\n\t\t\t)\n\
        \t\t\t(layer \"B.SilkS\"\n\t\t\t\t(type \"Bottom Silk Screen\")\n\t\t\t)\n\
        \t\t\t(copper_finish \"ENIG\")\n\t\t\t(dielectric_constraints no)\n\t\t)\n\t\t(pad_to_mask_clearance 0.05)\n\t)\n";

    /// The heights as the field solver gets them.
    fn heights(text: &str) -> Vec<(f64, f64)> {
        let facts = parse_facts(text).unwrap();
        let board = parse_board(text).unwrap();
        let stack = Stack::of(&board, &facts).unwrap();
        assert!(
            stack.has_heights && stack.assumed.is_empty(),
            "{:?}",
            stack.assumed
        );
        let own = stack.slabs.iter();
        own.map(|slab| (slab.top - slab.bottom, slab.epsilon))
            .collect()
    }

    fn is_the_stackup(text: &str) {
        let wanted = [(0.2064, 4.1), (1.065, 4.38), (0.2064, 4.1)];
        for (own, wanted) in heights(text).iter().zip(&wanted) {
            assert!((own.0 - wanted.0).abs() < 1e-9 && (own.1 - wanted.1).abs() < 1e-9);
        }
    }

    #[test]
    fn a_board_without_a_stackup_gets_all_of_it() {
        for setup in [BARE, ""] {
            let text = board(setup);
            let (next, change) = with_stackup(&text, &four()).unwrap();
            is_the_stackup(&next);
            assert!(!change.had_stackup);
            assert_eq!(change.thickness_before_mm, Some(1.6));
            // Copper, sheets, and 0.01 mm of mask on each side.
            assert!((change.thickness_mm - 1.5982).abs() < 1e-9, "{change:?}");
            assert!(next.contains("(thickness 1.5982)"));
            assert!(next.contains("(layer \"F.Paste\""));
            assert_eq!(next.contains("pad_to_mask_clearance 0"), setup == BARE);
        }
    }

    #[test]
    fn another_stackup_keeps_its_mask_and_its_finish() {
        let text = board(OTHER);
        let (next, change) = with_stackup(&text, &four()).unwrap();
        is_the_stackup(&next);
        assert!(change.had_stackup);
        assert_eq!(next.matches("(color \"Green\")").count(), 2);
        assert!(next.contains("(copper_finish \"ENIG\")"));
        assert!(next.contains("(pad_to_mask_clearance 0.05)"));
        assert_eq!(next.matches("(layer \"In1.Cu\"").count(), 1);
        assert_eq!(next.matches("addsublayer").count(), 2);
        assert!((change.thickness_mm - 1.6182).abs() < 1e-9, "{change:?}");
        // Once more changes nothing, to the last letter.
        assert_eq!(with_stackup(&next, &four()).unwrap().0, next);
    }

    /// The board with two copper layers.
    fn two(setup: &str) -> String {
        let inner = "\t\t(4 \"In1.Cu\" signal)\n\t\t(6 \"In2.Cu\" signal)\n";
        board(setup).replace(inner, "")
    }

    /// Of a board with two layers.
    fn plain() -> Stackup {
        let core = sheet(SheetKind::Core, 1.5, 4.5);
        Stackup::new("JLC2", vec![0.035, 0.035], vec![vec![core]]).unwrap()
    }

    #[test]
    fn a_board_gets_the_copper_layers_of_its_stackup() {
        for setup in [BARE, ""] {
            let (next, change) = with_stackup(&two(setup), &four()).unwrap();
            assert_eq!(next, with_stackup(&board(setup), &four()).unwrap().0);
            assert_eq!(change.layers_before, 2);
            let (back, change) = with_stackup(&next, &plain()).unwrap();
            assert_eq!(copper_names(&back, root(&back).unwrap()), ["F.Cu", "B.Cu"]);
            assert_eq!(back.matches("(type \"copper\")").count(), 2);
            assert_eq!(change.layers_before, 4);
        }
        assert!(with_stackup("(kicad_sch)", &four()).is_err());
    }

    #[test]
    fn a_board_says_how_it_is_built() {
        let own = read_build(&board(OTHER)).unwrap();
        assert_eq!((own.layers, own.thickness_mm), (4, 1.6));
        assert_eq!((own.outer_oz, own.inner_oz), (1.0, 1.0));
        let own = read_build(&board(BARE)).unwrap();
        assert_eq!((own.outer_oz, own.inner_oz), (1.0, 0.5));
        let next = with_stackup(&board(BARE), &four()).unwrap().0;
        assert_eq!(read_build(&next).unwrap().inner_oz, 0.5);
    }

    /// As KiCad 10 writes a board.
    fn new_format(text: &str) -> String {
        text.replace("20241229", "20260206")
    }

    #[test]
    fn a_board_says_that_its_vias_are_filled_and_capped() {
        let rows = "\t(setup\n\t\t(capping no)\n\t\t(filling no)\n\t)\n";
        for setup in [rows, BARE] {
            let text = new_format(&board(setup));
            assert!(!has_filled_vias(&text).unwrap());
            let filled = with_filled_vias(&text, true).unwrap();
            assert!(has_filled_vias(&filled).unwrap(), "{filled}");
            assert_eq!(filled.matches("(filling ").count(), 1, "{filled}");
            assert_eq!(with_filled_vias(&filled, true).unwrap(), filled);
            let open = with_filled_vias(&filled, false).unwrap();
            assert!(!has_filled_vias(&open).unwrap(), "{open}");
            assert_eq!(open == text, setup == rows, "{open}");
        }
    }

    #[test]
    fn a_board_with_only_one_of_the_two_rows_gets_both_as_they_were_asked_for() {
        for (capping, filling) in [("no", "yes"), ("yes", "no")] {
            let rows = format!("\t(setup\n\t\t(capping {capping})\n\t\t(filling {filling})\n\t)\n");
            let text = new_format(&board(&rows));
            for (wanted, word) in [(false, "no"), (true, "yes")] {
                let made = with_filled_vias(&text, wanted).unwrap();
                for name in HOLE_ROWS {
                    assert!(made.contains(&format!("({name} {word})")), "{made}");
                }
                assert_eq!(has_filled_vias(&made).unwrap(), wanted);
            }
        }
    }

    #[test]
    fn a_board_of_an_older_kicad_has_no_place_for_filled_vias() {
        let text = board(BARE);
        let told = with_filled_vias(&text, true).unwrap_err().to_string();
        assert!(told.contains("save it"), "{told}");
        assert_eq!(with_filled_vias(&text, false).unwrap(), text);
    }

    /// A folder with a board, and a program in place of KiCad.
    fn project(script: &str) -> (ScratchDir, PathBuf, PathBuf) {
        let dir = ScratchDir::new("stackup-test");
        let path = dir.join("radio.kicad_pcb");
        fs::write(&path, board(BARE)).unwrap();
        let bin = dir.join("kicad-cli");
        crate::scratch::write_program(&bin, script);
        (dir, path, bin)
    }

    #[test]
    fn the_board_stays_when_kicad_reads_something_else() {
        let other = r#"#!/bin/sh
while [ $# -gt 0 ]; do
  if [ "$1" = "--output" ]; then out=$2; fi
  shift
done
mkdir -p "$out"
echo '{"MaterialStackup":[{"Type":"Copper"},{"Type":"Dielectric","DielectricConstant":"4.5"},{"Type":"Copper"}]}' > "$out/board-job.gbrjob"
"#;
        for script in [other, "#!/bin/sh\necho no board >&2\nexit 3\n"] {
            let (_dir, path, bin) = project(script);
            let before = fs::read_to_string(&path).unwrap();
            let err = apply_stackup(&path, &four(), None, &bin).unwrap_err();
            let err = format!("{err:#}");
            assert!(err.contains("was not changed"), "{err}");
            assert_eq!(fs::read_to_string(&path).unwrap(), before);
        }
    }

    #[test]
    fn a_board_that_is_open_or_waits_for_a_decision_is_left_alone() {
        let (dir, path, bin) = project("#!/bin/sh\nexit 3\n");
        let told = || {
            let err = apply_stackup(&path, &four(), None, &bin).unwrap_err();
            format!("{err:#}")
        };
        let lock = dir.join("~radio.kicad_pcb.lck");
        fs::write(&lock, "{}").unwrap();
        assert!(told().contains("Close the board there"), "{}", told());
        fs::remove_file(&lock).unwrap();
        closed_board::leave_waiting(&path, &fs::read_to_string(&path).unwrap());
        assert!(told().contains("waits for a decision"), "{}", told());
        // One that was made on another file is lost already.
        closed_board::leave_waiting(&path, "another board");
        assert!(told().contains("could not load"), "{}", told());
    }

    #[test]
    #[ignore = "runs the installed kicad-cli"]
    fn the_installed_kicad_reads_the_stackup_that_was_written() {
        for text in [board(BARE), board(OTHER), board(""), two(BARE), two("")] {
            let (_dir, path, _) = project("");
            fs::write(&path, text).unwrap();
            let cli = crate::command::KiCadCli::from_env();
            let before = fs::read_to_string(&path).unwrap();
            let change = apply_stackup(&path, &four(), None, &cli.bin).unwrap();
            assert!(!change.is_same);
            assert_eq!(fs::read_to_string(change.backup.unwrap()).unwrap(), before);
            is_the_stackup(&fs::read_to_string(&path).unwrap());
            let text = fs::read_to_string(&path).unwrap();
            let again = apply_stackup(&path, &four(), None, &cli.bin).unwrap();
            assert!(again.is_same);
            assert_eq!(fs::read_to_string(&path).unwrap(), text);
            // KiCad numbers the layers in the same way when it saves the board.
            let words = ["pcb", "upgrade", "--force"].map(String::from);
            let file = path.display().to_string();
            cli.run(&[&words[..], &[file]].concat()).unwrap();
            let saved = fs::read_to_string(&path).unwrap();
            let layers = |text: &str| -> Vec<String> {
                let own = root(text).unwrap().child(text, "layers").unwrap();
                let own = own.children(text).into_iter();
                let own = own.filter(|own| own.text(text).contains(".Cu\""));
                own.map(|own| own.text(text).to_string()).collect()
            };
            assert_eq!(layers(&saved), layers(&text));
            // The file is in KiCad's newest format now, which has the two rows.
            let filled = apply_stackup(&path, &four(), Some(true), &cli.bin).unwrap();
            assert!(filled.has_filled_vias && !filled.is_same);
            cli.run(&[&words[..], &[path.display().to_string()]].concat())
                .unwrap();
            assert!(has_filled_vias(&fs::read_to_string(&path).unwrap()).unwrap());
        }
    }
}

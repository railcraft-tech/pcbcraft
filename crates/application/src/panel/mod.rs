//! Makes a panel of a board: decides where the tabs go, lets the adapter write
//! the files into a scratch folder, compares what the DRC says about them with
//! what it says about the board, and only then puts them in their place.

mod blockers;
mod findings;
mod help;
mod limits;
mod places;

pub use places::TabSides;

use std::path::Path;

use anyhow::{anyhow, bail, Result};
use pcbcraft_domain::fab::FabProfile;
use pcbcraft_domain::geometry::Point;
use pcbcraft_domain::panel::{Copy, Cut, Edges, Layout, Panel, Places, Rails, Wishes};
use pcbcraft_domain::validate::{Severity, Violation};
use serde_json::{json, Map, Value};

use crate::geometry::round_mm;
use crate::ports::PanelFiles;
use places::{Finder, Near, Placed};

pub struct Request<'a> {
    pub board: &'a Path,
    pub output: &'a Path,
    pub wishes: Wishes,
    pub sides: TabSides,
    pub fab: &'a FabProfile,
    /// Write the panel also when the DRC says something new about it.
    pub keeps_errors: bool,
    /// Everything but writing.
    pub is_trial: bool,
}

/// The answer, and whether the panel is as good as the board.
pub fn make(files: &dyn PanelFiles, request: &Request) -> Result<(Value, bool)> {
    files.may_write(request.output)?;
    let source = files.source(request.board)?;
    if let Some(open) = source.violations.iter().find(is_open_outline) {
        bail!(
            "the outline of the board is not closed: {}. A panel needs a closed one",
            open.description
        );
    }
    let edges = Edges::of(&source.geometry)?;
    let layout = Layout::new(&edges.outline, request.wishes)?;
    let rules = source.rules.as_deref();
    let placed = match request.wishes.cut {
        Cut::Tabs => {
            let finder = Finder::new(layout.clone(), &edges, &source.geometry, rules, request.fab);
            let placed = finder.place(&request.sides);
            placed.map_err(|why| anyhow!("{why}. {}", finder.help(&request.sides)))?
        }
        Cut::VCut => Placed {
            panel: Panel::build(&layout, &edges, &Places::default(), 0.0)?,
            places: Places::default(),
            into_mm: 0.0,
            near: Vec::new(),
            notes: Vec::new(),
        },
    };
    let panel = &placed.panel;
    let made = files.make(&source, panel, request.output)?;
    let found = findings::compared(&source, panel, &made);
    let is_good = found.errors == 0;
    let writes = !request.is_trial && (is_good || request.keeps_errors);
    let mut answer = json!({
        "ok": is_good,
        "board": request.board.display().to_string(),
        "panel": request.output.display().to_string(),
        "written": writes,
        "sizeMm": size(panel),
        "copies": panel.copies.iter().map(|own| copy(panel, own)).collect::<Vec<_>>(),
        "marks": {
            "fiducials": panel.fiducials.len(),
            "toolingHoles": panel.tooling.len(),
        },
        "fabricator": limits::broken(request.fab, &layout, &source),
        "drc": found.json,
    });
    match request.wishes.cut {
        Cut::Tabs => answer["tabs"] = tabs(&placed),
        Cut::VCut => answer["vCuts"] = json!(panel.v_cuts.len()),
    }
    let mut notes = placed.notes.clone();
    if request.wishes.marks && request.wishes.rails != Rails::None && panel.fiducials.is_empty() {
        notes.push("no fiducials: the rails are too narrow or too short for them".into());
    }
    if !notes.is_empty() {
        answer["notes"] = json!(notes);
    }
    if !made.left_out.is_empty() {
        answer["leftOut"] = json!(made.left_out);
    }
    if writes {
        let written = files.write(request.output, &made)?;
        let written = written.iter().map(|file| file.display().to_string());
        answer["files"] = json!(written.collect::<Vec<_>>());
        let project = request.output.with_extension("kicad_pro");
        let export = |what: &str| format!("pcbcraft export {what} {}", quoted(&project));
        answer["next"] = json!(["gerbers", "bom", "cpl"].map(export));
    } else if !request.is_trial {
        answer["why"] = json!(
            "the DRC finds errors that the board does not have, see drc.new. Change the panel, or pass --on-errors keep to write it as it is"
        );
    }
    Ok((answer, is_good || request.keeps_errors))
}

fn is_open_outline(own: &&Violation) -> bool {
    own.kind == "invalid_outline" && own.severity == Severity::Error
}

/// For a shell, when there is a space in it.
fn quoted(path: &Path) -> String {
    let path = path.display().to_string();
    match path.contains(char::is_whitespace) {
        true => format!("'{path}'"),
        false => path,
    }
}

fn size(panel: &Panel) -> Value {
    json!({
        "width": hundredths(panel.window.width()),
        "height": hundredths(panel.window.height()),
    })
}

fn copy(panel: &Panel, own: &Copy) -> Value {
    let mut json = json!({
        "name": own.name(panel.names),
        "row": own.row + 1,
        "column": own.column + 1,
        "by": point(own.by),
    });
    if own.is_turned {
        json["turn"] = json!(180);
    }
    json
}

/// The tabs of one copy. They are at the same places on every copy that has
/// something beside it there.
fn tabs(placed: &Placed) -> Value {
    let mut sides = Map::new();
    for side in placed.panel.sides() {
        let own = placed.places.on(side).iter().map(|along| {
            let mut json = json!({"at": hundredths(*along)});
            let mut near = placed.near.iter();
            let near = near.find(|(own, at, _)| *own == side && at == along);
            let near = near.map_or(&[][..], |(_, _, near)| near);
            let named = |own: &Near| json!({"part": own.part, "mm": hundredths(own.mm)});
            if let Some(own) = near.iter().min_by(|one, other| one.mm.total_cmp(&other.mm)) {
                json["nearest"] = named(own);
            }
            let too_near = near.iter().filter(|own| own.is_too_near()).map(named);
            let too_near: Vec<Value> = too_near.collect();
            if !too_near.is_empty() {
                json["tooNear"] = json!(too_near);
            }
            json
        });
        sides.insert(side.as_str().into(), own.collect());
    }
    json!({
        "count": placed.panel.tabs.len(),
        "holes": placed.panel.holes().count(),
        "holesIntoBoardMm": placed.into_mm,
        "onEachBoard": sides,
    })
}

/// Exact, because people add it to the places on the board.
fn point(at: Point) -> Value {
    json!({"x": round_mm(at.x), "y": round_mm(at.y)})
}

fn hundredths(mm: f64) -> f64 {
    (mm * 100.0).round() / 100.0 + 0.0
}

#[cfg(test)]
mod tests;

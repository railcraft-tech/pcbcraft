//! Makes a panel of one or several boards: decides where the tabs go, lets the
//! adapter write the files into a scratch folder, compares what the DRC says about
//! them with what it says about each board, and only then puts them in their place.

mod blockers;
mod findings;
mod help;
mod limits;
mod places;

pub use places::TabSides;

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{anyhow, bail, Context, Result};
use pcbcraft_domain::fab::FabProfile;
use pcbcraft_domain::geometry::Point;
use pcbcraft_domain::panel::{Block, Copy, Cut, Edges, Layout, Panel, Rails, Tab, Wishes};
use pcbcraft_domain::validate::{Severity, Violation};
use serde_json::{json, Map, Value};

use crate::geometry::round_mm;
use crate::ports::{PanelFiles, PanelSource};
use places::{Finder, Near, Placed};

/// A board of the panel, and how its copies stand.
pub struct BoardRequest<'a> {
    /// What it is called when there are several.
    pub name: &'a str,
    pub board: &'a Path,
    pub wishes: Wishes,
    pub sides: TabSides,
}

pub struct Request<'a> {
    pub boards: Vec<BoardRequest<'a>>,
    pub output: &'a Path,
    pub fab: &'a FabProfile,
    /// Write the panel also when the DRC says something new about it.
    pub keeps_errors: bool,
    /// Everything but writing.
    pub is_trial: bool,
}

/// A board that was read, before its tabs have places.
struct Read<'a> {
    /// None when it is the only one.
    name: Option<&'a str>,
    asked: &'a BoardRequest<'a>,
    source: &'a PanelSource,
    edges: Edges,
    layout: Layout,
}

/// The answer, and whether the panel is as good as its boards.
pub fn make(files: &dyn PanelFiles, request: &Request) -> Result<(Value, bool)> {
    files.may_write(request.output)?;
    let is_one = request.boards.len() == 1;
    let named = |own: &BoardRequest| match is_one {
        true => "the board".to_string(),
        false => own.name.to_string(),
    };
    let sources = request.boards.iter().map(|own| {
        let source = files.source(own.board)?;
        if let Some(open) = source.violations.iter().find(is_open_outline) {
            bail!(
                "the outline of {} is not closed: {}. A panel needs a closed one",
                named(own),
                open.description
            );
        }
        Ok(source)
    });
    let sources = sources.collect::<Result<Vec<PanelSource>>>()?;
    let mut notes = in_one_piece(&request.boards, &sources)?;
    let boards = read(&request.boards, &sources)?;
    let placed = boards.iter().map(|own| own.placed(request.fab));
    let placed = placed.collect::<Result<Vec<Placed>>>()?;
    let blocks = boards.iter().zip(&placed).map(|(own, placed)| Block {
        layout: &own.layout,
        edges: &own.edges,
        places: &placed.places,
        into_mm: placed.into_mm,
    });
    let panel = &Panel::build(&blocks.collect::<Vec<_>>())?;
    let made = files.make(&sources, panel, request.output)?;
    let found = findings::compared(&sources, panel, &made);
    let is_good = found.errors == 0;
    let writes = !request.is_trial && (is_good || request.keeps_errors);
    let copies = panel.copies.iter().map(|own| {
        let mut json = copy(panel, own);
        if let Some(name) = boards[own.board].name {
            json["board"] = json!(name);
        }
        json
    });
    let mut answer = json!({
        "ok": is_good,
        "panel": request.output.display().to_string(),
        "written": writes,
        "sizeMm": size(panel),
        "copies": copies.collect::<Vec<_>>(),
        "marks": {
            "fiducials": panel.fiducials.len(),
            "toolingHoles": panel.tooling.len(),
        },
        "fabricator": limits::broken(request.fab, &boards),
        "drc": found.json,
    });
    match (&boards[..], &placed[..]) {
        ([own], [placed]) => {
            answer["board"] = json!(own.asked.board.display().to_string());
            match own.layout.wishes.cut {
                Cut::Tabs => answer["tabs"] = tabs(placed),
                Cut::VCut => answer["vCuts"] = json!(panel.v_cuts.len()),
            }
        }
        _ => {
            let all = boards.iter().zip(&placed).map(|(own, placed)| {
                json!({
                    "name": own.asked.name,
                    "board": own.asked.board.display().to_string(),
                    "tabs": tabs(placed),
                })
            });
            answer["boards"] = all.collect();
        }
    }
    for (own, placed) in boards.iter().zip(&placed) {
        notes.extend(placed.notes.iter().map(|note| own.about(note)));
    }
    let has_rails = |own: &Read| own.layout.wishes.marks && own.layout.wishes.rails != Rails::None;
    if boards.iter().any(has_rails) && panel.fiducials.is_empty() {
        notes.push("no fiducials: the rails are too narrow or too short for them".into());
    }
    if !made.left_out.is_empty() {
        answer["leftOut"] = json!(made.left_out);
    }
    if writes {
        let written = files.write(request.output, &made)?;
        let all = written.files.iter().map(|file| file.display().to_string());
        answer["files"] = json!(all.collect::<Vec<_>>());
        if written.was_other {
            notes.push(
                "the panel is not the one that was here before, so what was exported from that \
                 one is old. Run the commands in next again"
                    .into(),
            );
        }
        let project = request.output.with_extension("kicad_pro");
        let export = |what: &str| format!("pcbcraft export {what} {}", quoted(&project));
        answer["next"] = json!(["gerbers", "bom", "cpl"].map(export));
    } else if !request.is_trial {
        answer["why"] = json!(
            "the DRC finds errors that the board does not have, see drc.new. Change the panel, or pass --on-errors keep to write it as it is"
        );
    }
    if !notes.is_empty() {
        answer["notes"] = json!(notes);
    }
    Ok((answer, is_good || request.keeps_errors))
}

/// Refuses boards that cannot be made in one piece. The notes are about what the
/// panel has only once, and one of the boards wants otherwise.
fn in_one_piece(boards: &[BoardRequest], sources: &[PanelSource]) -> Result<Vec<String>> {
    let mut notes = Vec::new();
    let mut told: BTreeSet<&str> = BTreeSet::new();
    let all: Vec<_> = boards.iter().zip(sources).collect();
    // Two can differ in what the first one does not say.
    for (index, (first, source)) in all.iter().enumerate() {
        for (own, other) in &all[index + 1..] {
            let (one, two) = (first.name, own.name);
            let apart = source.make.apart(&other.make);
            if !apart.is_empty() {
                bail!(
                    "{one} and {two} cannot be made in one piece, because a panel has one of each: {}",
                    apart.join("; ")
                );
            }
            let choices = source.make.choices_apart(&other.make).into_iter();
            for (what, own, other) in choices.filter(|own| !told.contains(own.0)) {
                notes.push(format!("{what}: {one} says {own}, and {two} {other}. A panel has only one, so choose it for the order"));
            }
        }
        told.extend(source.make.choices.iter().map(|own| own.0));
    }
    Ok(notes)
}

/// Each board with its place in the panel.
fn read<'a>(boards: &'a [BoardRequest], sources: &'a [PanelSource]) -> Result<Vec<Read<'a>>> {
    let is_one = boards.len() == 1;
    let (mut edges, mut layouts) = (Vec::new(), Vec::new());
    for (own, source) in boards.iter().zip(sources) {
        let found = Edges::of(&source.geometry)
            .and_then(|edges| Ok((Layout::new(&edges.outline, own.wishes)?, edges)));
        let (layout, own_edges) = match is_one {
            true => found?,
            false => found.with_context(|| own.name.to_string())?,
        };
        edges.push(own_edges);
        layouts.push(layout);
    }
    let layouts = Layout::together(layouts)?;
    let all = boards.iter().zip(sources).zip(edges).zip(layouts);
    let all = all.map(|(((asked, source), edges), layout)| Read {
        name: (!is_one).then_some(asked.name),
        asked,
        source,
        edges,
        layout,
    });
    Ok(all.collect())
}

impl Read<'_> {
    /// A sentence with the name of the board, when there are several.
    fn about(&self, text: &str) -> String {
        match self.name {
            Some(name) => format!("{name}: {text}"),
            None => text.to_string(),
        }
    }

    fn placed(&self, fab: &FabProfile) -> Result<Placed> {
        let (source, sides) = (self.source, &self.asked.sides);
        match self.layout.wishes.cut {
            Cut::Tabs => {
                let rules = source.rules.as_deref();
                let layout = self.layout.clone();
                let finder = Finder::new(layout, &self.edges, &source.geometry, rules, fab);
                let placed = finder.place(sides);
                placed.map_err(|why| {
                    anyhow!(self.about(&format!("{why}. {}", finder.help(sides, self.name))))
                })
            }
            Cut::VCut => Ok(Placed::default()),
        }
    }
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

/// The tabs of the copies of one board, and where they are on it. They are at the
/// same places on every copy that has something beside it there.
fn tabs(placed: &Placed) -> Value {
    let mut sides = Map::new();
    for side in placed.sides() {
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
        "count": placed.tabs.len(),
        "holes": placed.tabs.iter().flat_map(Tab::holes).count(),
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

//! What a fabricator asks of a panel.

use std::collections::BTreeSet;

use pcbcraft_domain::fab::FabProfile;
use pcbcraft_domain::geometry::{is_below, outline_window, Source, Window};
use pcbcraft_domain::panel::{Cut, Layout, Side};
use serde_json::{json, Value};

use super::{hundredths, Read};
use crate::ports::PanelSource;
use crate::validate::body_shapes;

/// The pages of no fabricator allow less.
const COPPER_TO_V_CUT_MM: f64 = 0.4;
/// A body may touch the edge without reaching over it.
const OVER_MM: f64 = 0.05;
const LISTED: usize = 10;

/// The limits that a panel does not keep, and the parts that reach over an edge.
pub(super) fn broken(fab: &FabProfile, boards: &[Read]) -> Value {
    let mut json = json!({"name": fab.name});
    let mut breaks = Vec::new();
    if boards.len() > 1 {
        let most = fab.panel.and_then(|panel| panel.boards);
        if let Some(most) = most.filter(|most| boards.len() > *most) {
            breaks.push(format!(
                "{} different boards are more than the {most} of one panel",
                boards.len()
            ));
        }
        json["cost"] = json!("a panel of different boards costs extra. Compare its price with that of an order for each board");
    }
    let mut over = Vec::new();
    for own in boards {
        let (mut parts, own_breaks) = broken_by(fab, &own.layout, own.source);
        if let Some(name) = own.name {
            parts
                .iter_mut()
                .for_each(|part| part["board"] = json!(name));
        }
        over.extend(parts);
        // The gap and the tabs are the same for all.
        for own in own_breaks {
            if !breaks.contains(&own) {
                breaks.push(own);
            }
        }
    }
    json["breaks"] = json!(breaks);
    if !over.is_empty() {
        json["overEdge"] = json!(over);
    }
    json
}

/// The parts over an edge, and the limits that the copies of one board break.
fn broken_by(fab: &FabProfile, layout: &Layout, source: &PanelSource) -> (Vec<Value>, Vec<String>) {
    let mut breaks = Vec::new();
    let limits = fab.panel.unwrap_or_default();
    let wishes = layout.wishes;
    match wishes.cut {
        Cut::Tabs => {
            let gap_mm = limits.gap_mm;
            if let Some(least) = gap_mm.filter(|least| is_below(wishes.gap_mm, *least)) {
                breaks.push(format!(
                    "the gap of {} mm is under {least} mm",
                    hundredths(wishes.gap_mm)
                ));
            }
            let tab_mm = limits.tab_mm;
            if let Some(least) = tab_mm.filter(|least| is_below(wishes.tab_mm, *least)) {
                breaks.push(format!(
                    "a tab of {} mm is under {least} mm, the least for one with holes",
                    hundredths(wishes.tab_mm)
                ));
            }
        }
        Cut::VCut => {
            let (width, height) = (layout.window.width(), layout.window.height());
            if let Some((least, most)) = limits.v_cut_side_mm {
                if is_below(width.min(height), least) || is_below(most, width.max(height)) {
                    breaks.push(format!(
                        "a panel with V-cuts has {least} to {most} mm on each side, and this one is {} x {} mm",
                        hundredths(width),
                        hundredths(height)
                    ));
                }
            }
            let thickness = source.make.thickness_mm.zip(limits.v_cut_thickness_mm);
            if let Some((own, least)) = thickness.filter(|(own, least)| is_below(*own, *least)) {
                breaks.push(format!(
                    "a board of {own} mm is too thin for V-cuts, which need {least} mm"
                ));
            }
            let step = layout.board.width().min(layout.board.height());
            let spacing_mm = limits.v_cut_spacing_mm;
            if let Some(least) = spacing_mm.filter(|least| is_below(step, *least)) {
                breaks.push(format!(
                    "two V-cuts are {} mm apart, and {least} mm is the least",
                    hundredths(step)
                ));
            }
            let least = fab.copper_to_vcut_mm.unwrap_or(COPPER_TO_V_CUT_MM);
            breaks.extend(copper(layout, source, least));
        }
    }
    let to_part = limits.v_cut_to_part_mm.filter(|_| wishes.cut == Cut::VCut);
    let (over, near) = parts(layout, source, to_part);
    if let Some(least) = to_part.filter(|_| !near.is_empty()) {
        let near = listed(&near);
        breaks.push(format!("closer than {least} mm to a V-cut: {near}"));
    }
    (over, breaks)
}

/// How far something reaches past a side of the board. Negative while it stays
/// on it.
fn past(board: Window, side: Side, own: Window) -> f64 {
    match side {
        Side::Top => board.y_min - own.y_min,
        Side::Bottom => own.y_max - board.y_max,
        Side::Left => board.x_min - own.x_min,
        Side::Right => own.x_max - board.x_max,
    }
}

fn held(layout: &Layout) -> Vec<Side> {
    let sides = Side::ALL.into_iter();
    sides.filter(|side| layout.is_held(*side)).collect()
}

/// Copper that a V-cut would come too close to.
fn copper(layout: &Layout, source: &PanelSource, least: f64) -> Option<String> {
    let held = held(layout);
    let mut nearest = f64::INFINITY;
    let (mut count, mut sides) = (0, BTreeSet::new());
    for shape in &source.geometry.shapes {
        let is_copper = matches!(
            shape.source,
            Source::Track | Source::Pad | Source::Via | Source::Zone | Source::Graphic
        );
        if !is_copper || !shape.layer.ends_with(".Cu") {
            continue;
        }
        let own = outline_window(&shape.occupied);
        let mut is_near = false;
        for side in &held {
            let gap = -past(layout.board, *side, own);
            if is_below(gap, least) {
                nearest = nearest.min(gap);
                sides.insert(side.as_str());
                is_near = true;
            }
        }
        count += usize::from(is_near);
    }
    (count > 0).then(|| {
        format!(
            "{count} pieces of copper are closer than {least} mm to a V-cut, the nearest {} mm, at the {}",
            hundredths(nearest.max(0.0)),
            sides.into_iter().collect::<Vec<_>>().join(", ")
        )
    })
}

/// Parts that reach over an edge with something beside it, and names of parts
/// that are closer than `least` to one, when there is such a limit.
fn parts(layout: &Layout, source: &PanelSource, least: Option<f64>) -> (Vec<Value>, Vec<String>) {
    let held = held(layout);
    let (mut over, mut near) = (Vec::new(), Vec::new());
    for (part, shapes) in body_shapes(&source.geometry) {
        let mut is_near = false;
        for side in &held {
            let reach = shapes.iter().map(|shape| {
                let own = outline_window(&shape.occupied);
                past(layout.board, *side, own)
            });
            let reach = reach.fold(f64::NEG_INFINITY, f64::max);
            if is_below(OVER_MM, reach) {
                over.push(json!({
                    "part": part,
                    "side": side.as_str(),
                    "mm": hundredths(reach),
                }));
            } else {
                is_near |= least.is_some_and(|least| is_below(-reach, least));
            }
        }
        if is_near {
            near.push(part);
        }
    }
    (over, near)
}

/// The first names, and how many more there are.
pub(super) fn listed(names: &[String]) -> String {
    let first = names[..names.len().min(LISTED)].join(", ");
    match names.len().checked_sub(LISTED) {
        Some(more @ 1..) => format!("{first}, and {more} more"),
        _ => first,
    }
}

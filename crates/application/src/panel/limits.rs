//! What a fabricator asks of a panel.

use std::collections::BTreeSet;

use pcbcraft_domain::fab::FabProfile;
use pcbcraft_domain::geometry::{outline_window, Source, Window};
use pcbcraft_domain::panel::{Cut, Layout, Side};
use serde_json::{json, Value};

use super::hundredths;
use crate::ports::PanelSource;
use crate::validate::body_shapes;

/// The pages of no fabricator allow less.
const COPPER_TO_V_CUT_MM: f64 = 0.4;
/// A body may touch the edge without reaching over it.
const OVER_MM: f64 = 0.05;
const LISTED: usize = 10;

/// The limits that a panel does not keep, and the parts that reach over an edge.
pub(super) fn broken(fab: &FabProfile, layout: &Layout, source: &PanelSource) -> Value {
    let mut breaks = Vec::new();
    let limits = fab.panel.unwrap_or_default();
    let wishes = layout.wishes;
    match wishes.cut {
        Cut::Tabs => {
            if let Some(least) = limits.gap_mm.filter(|least| wishes.gap_mm < least - 1e-9) {
                breaks.push(format!(
                    "the gap of {} mm is under {least} mm",
                    hundredths(wishes.gap_mm)
                ));
            }
            if let Some(least) = limits.tab_mm.filter(|least| wishes.tab_mm < least - 1e-9) {
                breaks.push(format!(
                    "a tab of {} mm is under {least} mm, the least for one with holes",
                    hundredths(wishes.tab_mm)
                ));
            }
        }
        Cut::VCut => {
            let (width, height) = (layout.window.width(), layout.window.height());
            if let Some((least, most)) = limits.v_cut_side_mm {
                if width.min(height) < least - 1e-9 || width.max(height) > most + 1e-9 {
                    breaks.push(format!(
                        "a panel with V-cuts has {least} to {most} mm on each side, and this one is {} x {} mm",
                        hundredths(width),
                        hundredths(height)
                    ));
                }
            }
            let thickness = source.thickness_mm.zip(limits.v_cut_thickness_mm);
            if let Some((own, least)) = thickness.filter(|(own, least)| own < least) {
                breaks.push(format!(
                    "a board of {own} mm is too thin for V-cuts, which need {least} mm"
                ));
            }
            let step = layout.board.width().min(layout.board.height());
            if let Some(least) = limits.v_cut_spacing_mm.filter(|least| step < *least) {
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
    let (over, near) = parts(layout, source, to_part.unwrap_or(0.0));
    if !near.is_empty() {
        breaks.push(format!(
            "closer than {} mm to a V-cut: {}",
            to_part.unwrap_or(0.0),
            listed(&near)
        ));
    }
    let mut json = json!({"name": fab.name, "breaks": breaks});
    if !over.is_empty() {
        json["overEdge"] = json!(over);
    }
    json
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
            if gap < least - 1e-6 {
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
/// that are closer than `least` to one.
fn parts(layout: &Layout, source: &PanelSource, least: f64) -> (Vec<Value>, Vec<String>) {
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
            if reach > OVER_MM {
                over.push(json!({
                    "part": part,
                    "side": side.as_str(),
                    "mm": hundredths(reach),
                }));
            } else {
                is_near |= -reach < least - 1e-6;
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

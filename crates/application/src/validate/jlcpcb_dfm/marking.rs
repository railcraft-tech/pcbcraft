//! Silkscreen, SMD pad size, and holes inside SMD pads.

use std::collections::HashSet;

use pcbcraft_domain::geometry::{
    contains, filled_separation, outline_window, window_gap, BoardGeometry, PadForm, Shape, Source,
    Window,
};

use super::holes::Hole;
use super::{line_from_sites, shape_name, Band};
use crate::validate::spatial::interior;
use crate::validate::validator::Line;

const SMD_PAD_MIN_MM: f64 = 0.25;

pub(super) fn silk_width_line(board: &BoardGeometry, minimum: f64) -> Line {
    let band = Band::warn("silkscreen stroke", minimum);
    let sites = board
        .shapes
        .iter()
        .filter(|shape| shape.layer.ends_with("SilkS"))
        .filter_map(|shape| {
            let width = shape.width.filter(|width| *width > 0.0)?;
            band.site(width, || {
                let at = interior(&shape.occupied);
                format!(
                    "{} silk {:.3} mm on {} at {:.2},{:.2}",
                    shape_name(shape),
                    width,
                    shape.layer,
                    at.x,
                    at.y
                )
            })
        })
        .collect();
    line_from_sites("silk-width", sites)
}

pub(super) fn silk_height_line(board: &BoardGeometry, minimum: f64) -> Line {
    let band = Band::warn("silkscreen text height", minimum);
    let sites = board
        .shapes
        .iter()
        .filter(|shape| shape.layer.ends_with("SilkS"))
        .filter_map(|shape| {
            let height = shape.text_height_mm?;
            band.site(height, || {
                let at = interior(&shape.occupied);
                format!(
                    "{} silk text {:.3} mm tall at {:.2},{:.2}",
                    shape_name(shape),
                    height,
                    at.x,
                    at.y
                )
            })
        })
        .collect();
    line_from_sites("silk-height", sites)
}

pub(super) fn silk_pad_line(board: &BoardGeometry, minimum: f64) -> Line {
    let band = Band::warn("silkscreen to pad", minimum);
    let pads: Vec<(&Shape, Window)> = board
        .shapes
        .iter()
        .filter(|shape| shape.source == Source::Pad && shape.layer.ends_with(".Cu"))
        .map(|shape| (shape, outline_window(&shape.occupied)))
        .collect();
    let mut sites = Vec::new();
    for silk in board
        .shapes
        .iter()
        .filter(|shape| shape.layer.ends_with("SilkS"))
    {
        let side = if silk.layer.starts_with('B') {
            "B"
        } else {
            "F"
        };
        let silk_window = outline_window(&silk.occupied);
        for (pad, pad_window) in &pads {
            if !pad.layer.starts_with(side) || window_gap(silk_window, *pad_window) > minimum {
                continue;
            }
            let gap = filled_separation(&silk.occupied, &pad.occupied);
            sites.extend(band.site(gap.distance, || {
                format!(
                    "{} silk {:.3} mm from {} at {:.2},{:.2}",
                    shape_name(silk),
                    gap.distance,
                    shape_name(pad),
                    gap.at.x,
                    gap.at.y
                )
            }));
        }
    }
    line_from_sites("silk-to-pad", sites)
}

pub(super) fn pad_size_line(board: &BoardGeometry) -> Line {
    let band = Band::warn("SMD pad", SMD_PAD_MIN_MM);
    let mut seen = HashSet::new();
    let sites = board
        .shapes
        .iter()
        .filter(|shape| shape.pad_form.is_some_and(PadForm::is_flat) && shape.source == Source::Pad)
        .filter(|shape| seen.insert((shape.reference.as_deref(), shape.pad.as_deref())))
        .filter_map(|shape| {
            let window = outline_window(&shape.occupied);
            let (width, height) = (window.width(), window.height());
            band.site(width.min(height), || {
                format!("{} {:.3}×{:.3} mm", shape_name(shape), width, height)
            })
        })
        .collect();
    line_from_sites("smd-pad-size", sites)
}

pub(super) fn hole_in_pad_line(board: &BoardGeometry, holes: &[Hole<'_>]) -> Line {
    let band = Band::warn("", 0.001);
    let pads: Vec<(&Shape, Window)> = board
        .shapes
        .iter()
        .filter(|shape| shape.pad_form.is_some_and(PadForm::is_flat) && shape.source == Source::Pad)
        .map(|shape| (shape, outline_window(&shape.occupied)))
        .collect();
    let sites = holes
        .iter()
        .filter_map(|hole| {
            let (pad, _) = pads.iter().find(|(pad, window)| {
                window.contains_x(hole.center.x)
                    && window.contains_y(hole.center.y)
                    && contains(&pad.occupied, hole.center)
            })?;
            band.site(0.0, || {
                let hole_name = match hole.shape.reference {
                    Some(_) => format!("{} hole", shape_name(hole.shape)),
                    None => "via hole".to_string(),
                };
                format!(
                    "{hole_name} inside {} at {:.2},{:.2}",
                    shape_name(pad),
                    hole.center.x,
                    hole.center.y
                )
            })
        })
        .collect();
    line_from_sites("hole-in-smd-pad", sites)
}

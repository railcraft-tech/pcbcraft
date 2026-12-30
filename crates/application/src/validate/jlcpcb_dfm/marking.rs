//! Silkscreen, SMD pad size, and holes inside SMD pads.

use std::collections::HashSet;

use pcbcraft_domain::geometry::{
    contains, filled_separation, outline_window, overlap, window_gap, BoardGeometry, PadForm,
    Shape, Source, Window,
};

use super::holes::Hole;
use super::{shape_name, Band, Check};
use crate::validate::spatial::interior;

const SMD_PAD_MIN_MM: f64 = 0.25;

/// What is drawn on the silkscreen, each line with all its pieces: those of a
/// circle or a frame, and lines that go on where the one before ends.
fn silk_drawings(board: &BoardGeometry) -> Vec<Vec<&Shape>> {
    let mut drawings: Vec<Vec<&Shape>> = Vec::new();
    for shape in &board.shapes {
        if !shape.layer.ends_with("SilkS") {
            continue;
        }
        match drawings.last_mut() {
            Some(drawing) if goes_on(drawing[drawing.len() - 1], shape) => drawing.push(shape),
            _ => drawings.push(vec![shape]),
        }
    }
    drawings
}

fn goes_on(line: &Shape, next: &Shape) -> bool {
    let is_text = |shape: &Shape| shape.text_height_mm.is_some();
    line.reference == next.reference
        && line.layer == next.layer
        && line.width == next.width
        && !is_text(line)
        && !is_text(next)
        && overlap(&line.occupied, &next.occupied)
}

pub(super) fn silk_width_line(board: &BoardGeometry, minimum: f64) -> Check {
    let band = Band::warn("silkscreen stroke", minimum);
    let sites = silk_drawings(board)
        .into_iter()
        .filter_map(|drawing| {
            let shape = drawing[0];
            let width = shape.width.filter(|width| *width > 0.0)?;
            band.site(width, &[shape], || {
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
    Check::new("silk-width", sites)
}

pub(super) fn silk_height_line(board: &BoardGeometry, minimum: f64) -> Check {
    let band = Band::warn("silkscreen text height", minimum);
    let sites = board
        .shapes
        .iter()
        .filter(|shape| shape.layer.ends_with("SilkS"))
        .filter_map(|shape| {
            let height = shape.text_height_mm?;
            band.site(height, &[shape], || {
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
    Check::new("silk-height", sites)
}

pub(super) fn silk_pad_line(board: &BoardGeometry, minimum: f64) -> Check {
    let band = Band::warn("silkscreen to pad", minimum);
    let pads: Vec<(&Shape, Window)> = board
        .shapes
        .iter()
        .filter(|shape| shape.source == Source::Pad && shape.layer.ends_with(".Cu"))
        .map(|shape| (shape, outline_window(&shape.occupied)))
        .collect();
    let mut sites = Vec::new();
    for drawing in silk_drawings(board) {
        let silk = drawing[0];
        let side = &silk.layer[..1];
        // The board file does not say where the letters of a text have ink.
        let what = match silk.text_height_mm {
            Some(_) => "silk text (the box around it)",
            None => "silk",
        };
        let windows: Vec<Window> = drawing
            .iter()
            .map(|piece| outline_window(&piece.occupied))
            .collect();
        for (pad, pad_window) in pads.iter().filter(|(pad, _)| pad.layer.starts_with(side)) {
            let near = drawing.iter().zip(&windows);
            let near = near.filter(|(_, window)| window_gap(**window, *pad_window) <= minimum);
            let gaps = near.map(|(piece, _)| filled_separation(&piece.occupied, &pad.occupied));
            let Some(gap) = gaps.min_by(|one, other| one.distance.total_cmp(&other.distance))
            else {
                continue;
            };
            sites.extend(band.site(gap.distance, &[silk, pad], || {
                format!(
                    "{} {what} {:.3} mm from {} at {:.2},{:.2}",
                    shape_name(silk),
                    gap.distance,
                    shape_name(pad),
                    gap.at.x,
                    gap.at.y
                )
            }));
        }
    }
    Check::new("silk-to-pad", sites)
}

pub(super) fn pad_size_line(board: &BoardGeometry) -> Check {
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
            band.site(width.min(height), &[shape], || {
                format!("{} {:.3}×{:.3} mm", shape_name(shape), width, height)
            })
        })
        .collect();
    Check::new("smd-pad-size", sites)
}

pub(super) fn hole_in_pad_line(board: &BoardGeometry, holes: &[Hole<'_>]) -> Check {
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
            band.site(0.0, &[hole.shape, pad], || {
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
    Check::new("hole-in-smd-pad", sites)
}

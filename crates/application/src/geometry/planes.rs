//! Which copper layers are planes: how much of the board their pours cover, as
//! they were filled last, and drawn shapes with a net.

use pcbcraft_domain::geometry::{
    boundary_segments, contains, outline_area, outline_window, BoardGeometry, Outline, Shape,
    Source, Window,
};

/// For each copper layer whether the pours of the nets that count cover at
/// least `fill` of the board. All false without a board outline.
pub(crate) fn covered(
    board: &BoardGeometry,
    fill: f64,
    counts: impl Fn(&str) -> bool,
) -> Vec<bool> {
    let area = board_area(board).filter(|area| *area > 1e-6);
    let pours = board.shapes.iter().filter(|shape| {
        let net = shape.net.as_deref();
        shape.is_area_of_net() && net.is_some_and(&counts)
    });
    let pours: Vec<(&str, f64)> = pours
        .map(|shape| (shape.layer.as_str(), outline_area(&shape.occupied)))
        .collect();
    let layers = board.copper_layers.iter();
    layers
        .map(|layer| {
            let own = pours.iter().filter(|pour| pour.0 == layer);
            let filled: f64 = own.map(|pour| pour.1).sum();
            area.is_some_and(|area| filled / area + 1e-9 >= fill)
        })
        .collect()
}

/// Area inside the closed board outline without its cutouts; the bounding box
/// when the Edge.Cuts shapes never close.
pub(crate) fn board_area(board: &BoardGeometry) -> Option<f64> {
    let edges = || {
        let shapes = board.shapes.iter();
        shapes.filter(|shape| shape.source == Source::Edge)
    };
    let boards = edges().filter(|shape| shape.inset);
    let boards: Vec<&Outline> = boards.map(|shape| &shape.occupied).collect();
    if boards.is_empty() {
        let windows = edges().map(|shape| outline_window(&shape.occupied));
        let whole = windows.reduce(|one, other| Window {
            x_min: one.x_min.min(other.x_min),
            x_max: one.x_max.max(other.x_max),
            y_min: one.y_min.min(other.y_min),
            y_max: one.y_max.max(other.y_max),
        })?;
        return Some(whole.width().max(0.0) * whole.height().max(0.0));
    }
    let outer: f64 = boards.iter().map(|outline| outline_area(outline)).sum();
    let cutouts = edges().filter(|shape| !shape.inset && is_cutout(shape, &boards));
    let cutouts: f64 = cutouts.map(|shape| outline_area(&shape.occupied)).sum();
    Some(outer - cutouts)
}

/// Whether it is a closed Edge.Cuts loop inside the board. Loose strokes are not
/// closed loops, but their outline is; they reach the edge or enclose nothing.
fn is_cutout(shape: &Shape, boards: &[&Outline]) -> bool {
    let segments = boundary_segments(&shape.occupied);
    let probe = segments.first().map(|(from, _)| *from);
    probe.is_some_and(|at| boards.iter().any(|board| contains(board, at)))
}

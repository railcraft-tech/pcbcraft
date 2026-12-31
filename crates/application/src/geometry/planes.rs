//! Which copper layers are planes: how much of the board their pours cover, as
//! they were filled last, and drawn shapes with a net.

use std::collections::BTreeMap;

use pcbcraft_domain::geometry::{
    outline_area, outline_window, BoardGeometry, Edges, Source, Window,
};

/// Pours that cover this much of the board are a solid plane.
pub(crate) const SOLID_FILL: f64 = 0.6;

/// For each copper layer whether the pours of the nets that count cover at
/// least `fill` of the board. All false without a board outline. That is a layer
/// to look for a plane on: whether one is at a place, only its copper says.
pub(crate) fn covered(
    board: &BoardGeometry,
    fill: f64,
    counts: impl Fn(&str) -> bool,
) -> Vec<bool> {
    let shares = shares(board, counts).into_iter();
    let all = shares.map(|own| own.into_values().sum::<f64>());
    all.map(|share| share + 1e-9 >= fill).collect()
}

/// For each copper layer whether it is a plane as a whole: one net covers `fill`
/// of the board, or all that count cover [`SOLID_FILL`] together. Small pours of
/// many supplies are none.
pub(crate) fn plane_layers(
    board: &BoardGeometry,
    fill: f64,
    counts: impl Fn(&str) -> bool,
) -> Vec<bool> {
    let shares = shares(board, counts).into_iter();
    let is_plane = |own: BTreeMap<&str, f64>| {
        let all: f64 = own.values().sum();
        let largest = own.into_values().fold(0.0, f64::max);
        largest + 1e-9 >= fill || all + 1e-9 >= SOLID_FILL.max(fill)
    };
    shares.map(is_plane).collect()
}

/// For each copper layer which share of the board each net covers. Nothing
/// without a board outline.
fn shares(board: &BoardGeometry, counts: impl Fn(&str) -> bool) -> Vec<BTreeMap<&str, f64>> {
    let area = board_area(board).filter(|area| *area > 1e-6);
    let pours = board.shapes.iter().filter(|shape| {
        let net = shape.net.as_deref();
        shape.is_area_of_net() && net.is_some_and(&counts)
    });
    let mut found = vec![BTreeMap::new(); board.copper_layers.len()];
    let Some(area) = area else {
        return found;
    };
    for pour in pours {
        let mut layers = board.copper_layers.iter();
        let own = layers.position(|layer| *layer == pour.layer);
        let Some((own, net)) = own.zip(pour.net.as_deref()) else {
            continue;
        };
        *found[own].entry(net).or_default() += outline_area(&pour.occupied) / area;
    }
    found
}

/// Area inside the closed board outline without its cutouts; the bounding box
/// when the Edge.Cuts shapes never close.
pub(crate) fn board_area(board: &BoardGeometry) -> Option<f64> {
    let edges = Edges::of(board);
    if edges.boards.is_empty() {
        let strokes = board.shapes.iter();
        let strokes = strokes.filter(|shape| shape.source == Source::Edge);
        let windows = strokes.map(|shape| outline_window(&shape.occupied));
        let whole = windows.reduce(|one, other| Window {
            x_min: one.x_min.min(other.x_min),
            x_max: one.x_max.max(other.x_max),
            y_min: one.y_min.min(other.y_min),
            y_max: one.y_max.max(other.y_max),
        })?;
        return Some(whole.width().max(0.0) * whole.height().max(0.0));
    }
    Some(edges.area())
}

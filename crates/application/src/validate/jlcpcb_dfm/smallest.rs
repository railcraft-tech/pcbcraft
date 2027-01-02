//! What the rules of Board Setup limit, as small as the board really has it.

use pcbcraft_domain::geometry::{
    boundary_gap, filled_separation, outline_window, window_gap, BoardGeometry, Outline, Point,
    Shape, Source,
};

use super::copper::{outer_edge, Copper};
use super::holes::{annular, castellated, holes, owns_hole, Hole, Owners};
use super::{is_contact, SEARCH};

/// The smallest thing on a board that one rule limits.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Smallest {
    /// Its size or gap in millimetres, and its place.
    At(f64, Point),
    /// The board has nothing of the kind, or no gap below half a millimetre.
    None,
    /// pcbcraft does not measure what the rule limits.
    NotMeasured,
}

/// `rule` is the name of the rule in the project file.
pub fn smallest(board: &BoardGeometry, rule: &str) -> Smallest {
    let holes = holes(board);
    let found = match rule {
        "min_track_width" => least(board.shapes.iter().filter_map(track_width)),
        "min_via_diameter" => least(board.shapes.iter().filter_map(via_diameter)),
        "min_via_annular_width" => {
            let owners = Owners::new(board);
            let vias = holes.iter().filter(|hole| hole.via);
            least(vias.filter_map(|via| Some((annular(&owners, via)?, via.center))))
        }
        "min_through_hole_diameter" => least(holes.iter().map(|hole| (hole.drill, hole.center))),
        "min_hole_to_hole" => least(hole_gaps(&holes)),
        "min_hole_clearance" => least(hole_copper_gaps(&holes, &Copper::new(board))),
        "min_copper_edge_clearance" => least(edge_gaps(board, &holes)),
        "min_clearance" => {
            let gaps = Copper::new(board).hits().into_iter();
            let gaps = gaps.filter(|hit| !hit.same_net && !is_contact(hit.distance));
            least(gaps.map(|hit| (hit.distance, hit.at)))
        }
        _ => return Smallest::NotMeasured,
    };
    found.map_or(Smallest::None, |(size, at)| Smallest::At(size, at))
}

type Found = (f64, Point);

fn least(all: impl IntoIterator<Item = Found>) -> Option<Found> {
    all.into_iter()
        .min_by(|left, right| left.0.total_cmp(&right.0))
}

fn track_width(shape: &Shape) -> Option<Found> {
    let width = shape.width.filter(|_| shape.source == Source::Track)?;
    Some((width, outline_window(&shape.occupied).center()))
}

fn via_diameter(shape: &Shape) -> Option<Found> {
    match shape.occupied {
        Outline::Circle { center, radius } if shape.source == Source::Via => {
            Some((radius * 2.0, center))
        }
        _ => None,
    }
}

fn hole_gaps(holes: &[Hole<'_>]) -> Vec<Found> {
    let mut gaps = Vec::new();
    for (index, hole) in holes.iter().enumerate() {
        let window = outline_window(&hole.shape.occupied);
        for other in &holes[index + 1..] {
            if window_gap(window, outline_window(&other.shape.occupied)) < SEARCH {
                let gap = filled_separation(&hole.shape.occupied, &other.shape.occupied);
                gaps.push((gap.distance, gap.at));
            }
        }
    }
    gaps
}

/// From each hole to the copper of other nets, as KiCad compares them.
fn hole_copper_gaps(holes: &[Hole<'_>], copper: &Copper<'_>) -> Vec<Found> {
    let mut gaps = Vec::new();
    for hole in holes {
        let near = copper
            .grid
            .near(outline_window(&hole.shape.occupied), SEARCH);
        let near = near.into_iter().map(|index| copper.items[index]);
        let foreign = near.filter(|shape| {
            let is_same_net = hole.shape.net.is_some() && hole.shape.net == shape.net;
            !is_same_net && !owns_hole(hole, shape)
        });
        gaps.extend(foreign.map(|shape| {
            let gap = filled_separation(&hole.shape.occupied, &shape.occupied);
            (gap.distance, gap.at)
        }));
    }
    gaps
}

/// From the copper to the edges of the board. Castellated pads are cut on purpose.
fn edge_gaps(board: &BoardGeometry, holes: &[Hole<'_>]) -> Vec<Found> {
    let cut = castellated(holes, outer_edge(board)).pads;
    let is_cut = |shape: &Shape| {
        let pad = shape.reference.clone().zip(shape.pad.clone());
        pad.is_some_and(|pad| cut.contains(&pad))
    };
    let edges = board.shapes.iter();
    let edges: Vec<&Shape> = edges.filter(|own| own.source == Source::Edge).collect();
    let copper = Copper::new(board).items;
    let copper = copper.into_iter().filter(|shape| !is_cut(shape));
    let gaps = copper.flat_map(|shape| {
        let gaps = edges
            .iter()
            .map(|edge| boundary_gap(&shape.occupied, &edge.occupied));
        gaps.map(|gap| (gap.distance, gap.at))
    });
    gaps.collect()
}

#[cfg(test)]
mod tests {
    use super::super::super::emc::test_support::{bare, shape, track, via};
    use super::*;

    fn hole(net: &str, center: Point, drill: f64) -> Shape {
        let round = Outline::Circle {
            center,
            radius: drill / 2.0,
        };
        shape(Source::Hole, "drill", None, Some(net), round, None)
    }

    /// Two vias of GND and a track of SIG on a board of 100 x 80 mm.
    fn board() -> BoardGeometry {
        let (one, other) = (Point::new(10.0, 10.0), Point::new(10.7, 10.0));
        let mut board = bare();
        board.shapes.retain(|shape| shape.source == Source::Edge);
        board.shapes.extend([
            via("GND", one),
            via("GND", other),
            hole("GND", one, 0.3),
            hole("GND", other, 0.3),
            track("SIG", "F.Cu", Point::new(20.0, 0.3), 5.0, 0.2),
        ]);
        board
    }

    fn size(board: &BoardGeometry, rule: &str) -> f64 {
        match smallest(board, rule) {
            Smallest::At(size, _) => (size * 1000.0).round() / 1000.0,
            other => panic!("{rule}: {other:?}"),
        }
    }

    #[test]
    fn every_rule_is_told_the_smallest_thing_that_it_limits() {
        let mut board = board();
        assert_eq!(size(&board, "min_track_width"), 0.2);
        assert_eq!(size(&board, "min_via_diameter"), 0.6);
        assert_eq!(size(&board, "min_via_annular_width"), 0.15);
        assert_eq!(size(&board, "min_through_hole_diameter"), 0.3);
        assert_eq!(size(&board, "min_hole_to_hole"), 0.4);
        assert_eq!(size(&board, "min_copper_edge_clearance"), 0.2);

        // The two vias are 0.1 mm apart, but they are of one net.
        assert_eq!(smallest(&board, "min_clearance"), Smallest::None);
        assert_eq!(smallest(&board, "min_hole_clearance"), Smallest::None);
        let near = track("SIG", "F.Cu", Point::new(10.0, 10.65), 5.0, 0.2);
        board.shapes.push(near);
        assert_eq!(size(&board, "min_clearance"), 0.25);
        assert_eq!(size(&board, "min_hole_clearance"), 0.4);
    }

    #[test]
    fn what_is_not_there_is_told_from_what_is_not_measured() {
        assert_eq!(smallest(&bare(), "min_via_diameter"), Smallest::None);
        assert_eq!(smallest(&bare(), "min_connection"), Smallest::NotMeasured);
    }
}

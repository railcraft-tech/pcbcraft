//! How far a part is from the real outline of the board, side by side.

use std::collections::BTreeMap;

use pcbcraft_domain::geometry::{
    boundary_segments, closest_on_segment, contains, distance, rectangle, sample_outline,
    segment_distance, BoardGeometry, Outline, Point, Source, Window,
};

use crate::validate::spatial::board_box;

/// How exactly the round corners of a part are followed.
const TOLERANCE_MM: f64 = 0.05;

/// The outer outline of the board. A cut-out is no edge here: the rule is about
/// the machine that holds the board by its sides.
pub(super) struct BoardEdge {
    outlines: Vec<Outline>,
    pieces: Vec<Piece>,
    bounds: Window,
}

struct Piece {
    from: Point,
    to: Point,
    side: &'static str,
}

/// What one side of the board is from a part.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Gap {
    /// Negative by how far the part reaches past the edge.
    pub mm: f64,
    /// The place on the edge.
    pub at: Point,
}

impl BoardEdge {
    /// `None` without any Edge.Cuts. Lines that do not close count as the box
    /// around them.
    pub fn of(board: &BoardGeometry) -> Option<Self> {
        let bounds = board_box(board)?;
        let closed = board
            .shapes
            .iter()
            .filter(|shape| shape.source == Source::Edge && shape.inset);
        let mut outlines: Vec<Outline> = closed.map(|shape| shape.occupied.clone()).collect();
        if outlines.is_empty() {
            outlines.push(rectangle(bounds.center(), bounds.width(), bounds.height()));
        }
        let pieces = outlines.iter().flat_map(pieces).collect();
        Some(Self {
            outlines,
            pieces,
            bounds,
        })
    }

    /// Each side of the board that is closer than `reach` to a part, or that the
    /// part reaches past.
    pub fn gaps(&self, part: &[Outline], reach: f64) -> BTreeMap<&'static str, Gap> {
        let mut gaps: BTreeMap<&'static str, Gap> = BTreeMap::new();
        let mut keep = |side: &'static str, gap: Gap| {
            let so_far = gaps.entry(side).or_insert(gap);
            if gap.mm < so_far.mm {
                *so_far = gap;
            }
        };
        for (from, to) in part.iter().flat_map(boundary_segments) {
            for piece in &self.pieces {
                let (mm, middle) = segment_distance(from, to, piece.from, piece.to);
                if mm < reach {
                    let at = closest_on_segment(middle, piece.from, piece.to);
                    keep(piece.side, Gap { mm, at });
                }
            }
        }
        let corners = part
            .iter()
            .flat_map(|outline| sample_outline(outline, TOLERANCE_MM));
        for corner in corners.filter(|corner| !self.holds(*corner)) {
            let nearest = self.pieces.iter().map(|piece| {
                let at = closest_on_segment(corner, piece.from, piece.to);
                (distance(corner, at), at, piece.side)
            });
            if let Some((mm, at, side)) = nearest.min_by(|one, other| one.0.total_cmp(&other.0)) {
                keep(side, Gap { mm: -mm, at });
            }
        }
        gaps
    }

    /// Whether a rail on `side` holds the board at this place. It does not reach
    /// into a notch.
    pub fn is_on_rail(&self, side: &str, at: Point, reach: f64) -> bool {
        let depth = match side {
            "left" => at.x - self.bounds.x_min,
            "right" => self.bounds.x_max - at.x,
            "top" => at.y - self.bounds.y_min,
            _ => self.bounds.y_max - at.y,
        };
        depth <= reach
    }

    fn holds(&self, point: Point) -> bool {
        self.outlines.iter().any(|outline| contains(outline, point))
    }
}

/// The lines of an outline, each with the side of the board that it faces. A
/// round corner belongs to two sides, each up to its middle.
fn pieces(outline: &Outline) -> Vec<Piece> {
    let lines = boundary_segments(outline);
    let area: f64 = lines
        .iter()
        .map(|(from, to)| from.x * to.y - to.x * from.y)
        .sum();
    let turn = area.signum();
    lines
        .into_iter()
        .map(|(from, to)| {
            let out = Point::new(turn * (to.y - from.y), turn * (from.x - to.x));
            // Y grows downward: the smallest Y is the top edge in pcbnew.
            let side = match (out.x.abs() > out.y.abs(), out.x > 0.0, out.y > 0.0) {
                (true, true, _) => "right",
                (true, false, _) => "left",
                (false, _, true) => "bottom",
                (false, _, false) => "top",
            };
            Piece { from, to, side }
        })
        .collect()
}

//! The bare board: its outline, what is cut out of it, and its thickness.

use super::{
    boundary_segments, contains, outline_area, BoardGeometry, Outline, Point, Shape, Source,
};

/// The closed loops of Edge.Cuts.
#[derive(Debug, Clone, Default)]
pub struct Edges<'a> {
    pub boards: Vec<&'a Outline>,
    pub cutouts: Vec<&'a Outline>,
}

impl<'a> Edges<'a> {
    pub fn of(board: &'a BoardGeometry) -> Self {
        let shapes = board.shapes.iter();
        let edges: Vec<&Shape> = shapes
            .filter(|shape| shape.source == Source::Edge)
            .collect();
        let boards = edges.iter().filter(|shape| shape.inset);
        let boards: Vec<&Outline> = boards.map(|shape| &shape.occupied).collect();
        let others = edges.iter().filter(|shape| !shape.inset);
        let others = others.map(|shape| &shape.occupied);
        Self {
            cutouts: others.filter(|own| is_inside(own, &boards)).collect(),
            boards,
        }
    }

    pub fn area(&self) -> f64 {
        let sum = |outlines: &[&Outline]| -> f64 {
            let areas = outlines.iter().map(|outline| outline_area(outline));
            areas.sum()
        };
        sum(&self.boards) - sum(&self.cutouts)
    }

    fn has(&self, at: Point) -> bool {
        let is_in = |outlines: &[&Outline]| outlines.iter().any(|own| contains(own, at));
        is_in(&self.boards) && !is_in(&self.cutouts)
    }
}

/// Loose strokes are not closed loops, but their outline is; they reach the edge
/// or enclose nothing.
fn is_inside(outline: &Outline, boards: &[&Outline]) -> bool {
    let segments = boundary_segments(outline);
    let probe = segments.first().map(|(from, _)| *from);
    probe.is_some_and(|at| boards.iter().any(|board| contains(board, at)))
}

/// The board without copper and parts.
#[derive(Debug, Clone, Default)]
pub struct BarePlate<'a> {
    pub edges: Edges<'a>,
    /// Circles and stadiums. Vias are not among them: they are small, and there
    /// are many.
    pub holes: Vec<&'a Outline>,
    pub thickness_mm: f64,
}

impl<'a> BarePlate<'a> {
    pub fn of(board: &'a BoardGeometry, thickness_mm: f64) -> Self {
        let shapes = board.shapes.iter();
        let holes = shapes.filter(|own| own.source == Source::Hole && own.reference.is_some());
        Self {
            edges: Edges::of(board),
            holes: holes.map(|shape| &shape.occupied).collect(),
            thickness_mm,
        }
    }

    /// Whether there is something of the board at this place, and no hole.
    pub fn has(&self, at: Point) -> bool {
        self.edges.has(at) && !self.holes.iter().any(|hole| contains(hole, at))
    }
}

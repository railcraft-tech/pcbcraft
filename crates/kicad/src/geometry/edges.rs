//! Board outline: Edge.Cuts pieces chained into loops, and cutouts.

use pcbcraft_domain::geometry::{
    contains, stadium, ClearanceClass, Curve, Outline, PathOutline, Point, Shape, Source,
    THINNEST_PEN_MM,
};

use super::make_shape;
use super::outline::{arc_copper, dist};

/// A piece of Edge.Cuts: two ends and, for an arc, a point on it.
pub(super) type EdgeSeg = (Point, Point, Option<Point>);

/// A closed Edge.Cuts loop that lies inside another one is a cutout. Its
/// clearance grows outward like any obstacle. Only the outer outline is an inset.
pub(super) fn mark_cutouts(shapes: &mut [Shape]) {
    let probes: Vec<(usize, Point)> = shapes
        .iter()
        .enumerate()
        .filter(|(_, shape)| shape.source == Source::Edge && shape.inset)
        .map(|(index, shape)| {
            let point = match &shape.occupied {
                Outline::Circle { center, .. } => *center,
                Outline::Path(path) => path.start,
            };
            (index, point)
        })
        .collect();
    let holes: Vec<usize> = probes
        .iter()
        .filter(|(index, point)| {
            let nested = probes
                .iter()
                .filter(|(other, _)| other != index)
                .filter(|(other, _)| contains(&shapes[*other].occupied, *point))
                .count();
            nested % 2 == 1
        })
        .map(|(index, _)| *index)
        .collect();
    for index in holes {
        shapes[index].inset = false;
    }
}

/// Join segments that share an end into chains. The flag tells a closed loop.
/// Every segment is turned to follow the direction of travel.
pub(super) fn chain_segments(segments: Vec<EdgeSeg>) -> Vec<(Vec<EdgeSeg>, bool)> {
    let mut unused = segments;
    let mut chains = Vec::new();
    while !unused.is_empty() {
        let first = unused.remove(0);
        let start = first.0;
        let mut end = first.1;
        let mut chain = vec![first];
        while let Some(index) = unused
            .iter()
            .position(|(a, b, _)| dist(*a, end) < 1e-4 || dist(*b, end) < 1e-4)
        {
            let (a, b, mid) = unused.remove(index);
            if dist(a, end) < 1e-4 {
                chain.push((end, b, mid));
                end = b;
            } else {
                chain.push((end, a, mid));
                end = a;
            }
            if dist(end, start) < 1e-4 {
                break;
            }
        }
        // Two straight lines cannot enclose anything, but a line and an arc
        // (a D shape) or two arcs (a lens or a circle) can.
        let enough =
            chain.len() >= 3 || (chain.len() == 2 && chain.iter().any(|(_, _, mid)| mid.is_some()));
        let closed = enough && dist(end, start) < 1e-4;
        chains.push((chain, closed));
    }
    chains
}

/// A closed chain as one outline; arcs stay arcs.
pub(super) fn loop_outline(chain: &[EdgeSeg]) -> Outline {
    let start = chain[0].0;
    let last = chain.len() - 1;
    let segments = chain
        .iter()
        .enumerate()
        .map(|(index, (_, b, mid))| {
            let to = if index == last { start } else { *b };
            match mid {
                Some(mid) => Curve::Arc { to, mid: *mid },
                None => Curve::Line { to },
            }
        })
        .collect();
    Outline::Path(PathOutline { start, segments })
}

/// One stroke of an open chain: a stadium, or a ring sector for an arc.
pub(super) fn stroke(seg: EdgeSeg, width: f64) -> Outline {
    let (a, b, mid) = seg;
    mid.and_then(|mid| arc_copper(a, mid, b, width))
        .unwrap_or_else(|| stadium(a, b, width))
}

pub(super) fn chain_edge(lines: Vec<EdgeSeg>) -> Vec<Shape> {
    let mut shapes = Vec::new();
    for (chain, closed) in chain_segments(lines) {
        if closed {
            shapes.push(make_shape(
                Source::Edge,
                "Edge.Cuts".into(),
                None,
                None,
                None,
                None,
                true,
                ClearanceClass::Edge,
                true,
                loop_outline(&chain),
            ));
        } else {
            for seg in chain {
                shapes.push(make_shape(
                    Source::Edge,
                    "Edge.Cuts".into(),
                    None,
                    None,
                    None,
                    None,
                    true,
                    ClearanceClass::Edge,
                    false,
                    stroke(seg, THINNEST_PEN_MM),
                ));
            }
        }
    }
    shapes
}

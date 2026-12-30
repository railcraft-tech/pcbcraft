//! Which part of an area is copper, and the holes that join the layers.

use std::collections::BTreeMap;

use crate::geometry::{
    contains, outline_window, ray_hits, BoardGeometry, Curve, Outline, PadForm, Point, Shape,
    Source, Window,
};

/// Lines through each row of cells, when the copper is only seen as a whole. The
/// share of a track along them is right to a part of this many of a cell, and
/// that of one across them is exact.
pub const LINES: usize = 16;
/// The same when a narrow track has to carry a current.
pub const MANY_LINES: usize = 64;

/// A plated hole.
#[derive(Debug, Clone, PartialEq)]
pub struct Barrel {
    pub at: Point,
    pub diameter: f64,
    pub net: Option<String>,
    /// The first and the last copper layer that it joins.
    pub layers: (usize, usize),
}

/// Whether a shape is copper, on whatever layer it is.
pub fn is_copper(shape: &Shape) -> bool {
    let is_copper = matches!(
        shape.source,
        Source::Track | Source::Pad | Source::Via | Source::Zone | Source::Graphic
    );
    is_copper && shape.layer.ends_with(".Cu") && shape.pad_form != Some(PadForm::NonPlated)
}

/// The parts of a line that are in an outline, as distances from its start.
/// `along` has a length of 1.
pub fn spans(outline: &Outline, start: Point, along: Point, length: f64) -> Vec<(f64, f64)> {
    let mut hits = ray_hits(outline, start, along);
    hits.sort_by(f64::total_cmp);
    let mut own = Vec::new();
    if contains(outline, start) {
        hits.insert(0, 0.0);
    }
    // A line through a corner meets it twice or not at all, so ask at each piece
    // when the line does not end on the outside. That is slow in a large pour.
    if hits.len().is_multiple_of(2) {
        own.extend(hits.as_chunks().0.iter().map(|[from, to]| (*from, *to)));
    } else {
        let mut ends = vec![0.0];
        ends.extend(hits.into_iter().filter(|hit| *hit < length));
        ends.push(length);
        for pair in ends.windows(2) {
            let middle = (pair[0] + pair[1]) / 2.0;
            let at = Point::new(start.x + along.x * middle, start.y + along.y * middle);
            if pair[1] > pair[0] && contains(outline, at) {
                own.push((pair[0], pair[1]));
            }
        }
    }
    own.retain_mut(|(from, to)| {
        *from = from.max(0.0);
        *to = to.min(length);
        *to - *from > 1e-9
    });
    own
}

/// Each from corner to corner.
type Sides = Vec<[Point; 2]>;

/// The straight sides of an outline, or `None` when it has an arc.
fn sides(outline: &Outline) -> Option<Sides> {
    let Outline::Path(path) = outline else {
        return None;
    };
    let mut before = path.start;
    let sides = path.segments.iter().map(|curve| match curve {
        Curve::Line { to } => Some([std::mem::replace(&mut before, *to), *to]),
        Curve::Arc { .. } => None,
    });
    let mut own: Sides = sides.collect::<Option<_>>()?;
    own.push([before, path.start]);
    Some(own)
}

/// The parts of a line at a height that are between the sides of an outline. A
/// side has its lower end and not its upper one, so a corner is met once.
fn between(sides: &[[Point; 2]], y: f64) -> Vec<(f64, f64)> {
    let crossed = sides.iter().filter(|[a, b]| (a.y <= y) != (b.y <= y));
    let mut hits: Vec<f64> = crossed
        .map(|[a, b]| a.x + (b.x - a.x) * (y - a.y) / (b.y - a.y))
        .collect();
    hits.sort_by(f64::total_cmp);
    let pairs = hits.as_chunks().0.iter().map(|[from, to]| (*from, *to));
    pairs.filter(|(from, to)| to - from > 1e-9).collect()
}

/// Overlapping spans as one, in order.
pub fn merged(mut spans: Vec<(f64, f64)>) -> Vec<(f64, f64)> {
    spans.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut own: Vec<(f64, f64)> = Vec::new();
    for (from, to) in spans {
        match own.last_mut() {
            Some(last) if from <= last.1 + 1e-9 => last.1 = last.1.max(to),
            _ => own.push((from, to)),
        }
    }
    own
}

/// How much of each cell between the lines `x` and `y` the copper of each net
/// covers on one layer, seen along so many `lines` through each row. `each` gets
/// the column, the row, the net, and the share from 0 to 1, but only for nets
/// that `is_wanted`.
pub fn cover<'a>(
    board: &'a BoardGeometry,
    layer: &str,
    [x, y]: [&[f64]; 2],
    lines: usize,
    is_wanted: impl Fn(Option<&str>) -> bool,
    mut each: impl FnMut(usize, usize, Option<&'a str>, f64),
) {
    let (Some(first), Some(last)) = (x.first(), x.last()) else {
        return;
    };
    let window = Window {
        x_min: *first,
        x_max: *last,
        y_min: y[0],
        y_max: y[y.len() - 1],
    };
    let shapes = board.shapes.iter().enumerate().filter(|(index, shape)| {
        shape.layer == layer
            && is_copper(shape)
            && is_wanted(shape.net.as_deref())
            && board.shape_meets(*index, window)
    });
    let mut shapes: Vec<(Window, &Shape)> = shapes
        .map(|(index, shape)| (board.shape_window(index).occupied, shape))
        .collect();
    shapes.sort_by(|a, b| a.0.y_min.total_cmp(&b.0.y_min));
    let mut near: Vec<(Window, &Shape, Option<Sides>)> = Vec::new();
    let mut next = 0;
    for (row, ends) in y.windows(2).enumerate() {
        while shapes.get(next).is_some_and(|(own, _)| own.y_min < ends[1]) {
            let (own, shape) = shapes[next];
            near.push((own, shape, sides(&shape.occupied)));
            next += 1;
        }
        near.retain(|(own, _, _)| own.y_max > ends[0]);
        // A pour has thousands of sides, and few of them are in a row.
        let is_here = |[a, b]: &&[Point; 2]| a.y.min(b.y) <= ends[1] && a.y.max(b.y) >= ends[0];
        let here: Vec<Option<Sides>> = near
            .iter()
            .map(|(_, _, sides)| Some(sides.as_ref()?.iter().filter(is_here).copied().collect()))
            .collect();
        let mut sums: BTreeMap<(usize, Option<&str>), f64> = BTreeMap::new();
        for line in 0..lines {
            let share = (line as f64 + 0.5) / lines as f64;
            let at = ends[0] + (ends[1] - ends[0]) * share;
            let mut by_net: BTreeMap<Option<&str>, Vec<(f64, f64)>> = BTreeMap::new();
            for ((own, shape, _), sides) in near.iter().zip(&here) {
                let of_net = by_net.entry(shape.net.as_deref());
                if let Some(sides) = sides {
                    of_net.or_default().extend(between(sides, at));
                } else if own.y_min < at && at < own.y_max {
                    // From a little outside, so that the start is not on a side.
                    let start = own.x_min - 0.1;
                    let length = own.width() + 0.2;
                    let along = Point::new(1.0, 0.0);
                    let found = spans(&shape.occupied, Point::new(start, at), along, length);
                    let found = found.into_iter().map(|(a, b)| (a + start, b + start));
                    of_net.or_default().extend(found);
                }
            }
            for (net, spans) in by_net {
                for (from, to) in merged(spans) {
                    let mut column = x.partition_point(|line| *line <= from).saturating_sub(1);
                    while column + 1 < x.len() && x[column] < to {
                        let wide = x[column + 1] - x[column];
                        let part = to.min(x[column + 1]) - from.max(x[column]);
                        if part > 0.0 {
                            *sums.entry((column, net)).or_default() += part / wide / lines as f64;
                        }
                        column += 1;
                    }
                }
            }
        }
        for ((column, net), share) in sums {
            each(column, row, net, share.min(1.0));
        }
    }
}

impl Barrel {
    /// All plated holes of a board.
    pub fn all(board: &BoardGeometry) -> Vec<Self> {
        let around = |source| {
            let own = board.shapes.iter();
            own.filter(move |shape| shape.source == source)
        };
        let mut rings: Vec<(Window, &Shape)> = around(Source::Via)
            .chain(around(Source::Pad))
            .filter(|shape| is_copper(shape))
            .map(|shape| (outline_window(&shape.occupied), shape))
            .collect();
        rings.sort_by(|a, b| a.0.x_min.total_cmp(&b.0.x_min));
        let widest = rings.iter().map(|(window, _)| window.width());
        let widest = widest.fold(0.0, f64::max);
        let holes = around(Source::Hole).filter_map(|hole| {
            let window = outline_window(&hole.occupied);
            let at = window.center();
            let from = rings.partition_point(|(own, _)| own.x_min < at.x - widest - 1e-6);
            let on = rings[from..]
                .iter()
                .take_while(|(own, _)| own.x_min <= at.x);
            let on = on.filter(|(own, ring)| {
                own.contains_y(at.y)
                    && ring.reference == hole.reference
                    && contains(&ring.occupied, at)
            });
            let (mut first, mut last, mut net) = (usize::MAX, 0, hole.net.clone());
            for (_, ring) in on {
                let mut layers = board.copper_layers.iter();
                if let Some(layer) = layers.position(|layer| *layer == ring.layer) {
                    first = first.min(layer);
                    last = last.max(layer);
                    net = net.or_else(|| ring.net.clone());
                }
            }
            (first < last).then_some(Self {
                at,
                diameter: window.width().min(window.height()),
                net,
                layers: (first, last),
            })
        });
        holes.collect()
    }

    /// Whether it goes through the insulation under a copper layer.
    pub fn crosses(&self, slab: usize) -> bool {
        self.layers.0 <= slab && slab < self.layers.1
    }
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;
    use crate::geometry::{polygon, rectangle, stadium, ClearanceClass};

    /// Copper of a net on a layer.
    pub fn shape(source: Source, layer: &str, net: &str, occupied: Outline) -> Shape {
        Shape {
            source,
            layer: layer.into(),
            reference: None,
            pad: None,
            pad_nth: 0,
            net: Some(net.into()),
            width: None,
            blocks: true,
            clearance_class: ClearanceClass::Copper { net: None },
            clearance_mm: 0.0,
            mask_expansion_mm: 0.0,
            drill_length_mm: None,
            pad_form: None,
            text_height_mm: None,
            relief: None,
            own_clearance_mm: None,
            inset: false,
            inward: false,
            clearance: occupied.clone(),
            occupied,
        }
    }

    pub fn board(layers: &[&str], shapes: Vec<Shape>) -> BoardGeometry {
        BoardGeometry {
            copper_layers: layers.iter().map(|own| own.to_string()).collect(),
            outer_copper_mm: Some(0.035),
            inner_copper_mm: Some(0.0175),
            shapes,
            ..BoardGeometry::default()
        }
    }

    #[test]
    fn a_cell_knows_how_much_of_it_is_covered() {
        let track = stadium(Point::new(0.0, 1.0), Point::new(4.0, 1.0), 0.5);
        let plane = rectangle(Point::new(2.0, 2.5), 4.0, 1.0);
        let own = board(
            &["F.Cu"],
            vec![
                // Twice the same place counts once.
                shape(Source::Track, "F.Cu", "A", track.clone()),
                shape(Source::Track, "F.Cu", "A", track),
                shape(Source::Zone, "F.Cu", "B", plane),
            ],
        );
        let lines = [0.0, 1.0, 2.0, 3.0];
        let mut found = Vec::new();
        let wanted = |_: Option<&str>| true;
        cover(
            &own,
            "F.Cu",
            [&lines, &lines],
            LINES,
            wanted,
            |column, row, net, share| {
                if column == 1 {
                    found.push((row, net.unwrap().to_string(), share));
                }
            },
        );
        let shares: Vec<_> = found.iter().map(|own| (own.0, own.1.as_str())).collect();
        assert_eq!(shares, [(0, "A"), (1, "A"), (2, "B")]);
        for (own, wanted) in found.iter().zip([0.25, 0.25, 1.0]) {
            assert!((own.2 - wanted).abs() < 1e-9, "{own:?}");
        }
        let mut count = 0;
        let only = |net: Option<&str>| net == Some("B");
        cover(&own, "F.Cu", [&lines, &lines], LINES, only, |_, _, _, _| {
            count += 1
        });
        assert_eq!(count, 3);
    }

    #[test]
    fn a_line_from_the_inside_knows_that_it_is_inside() {
        let own = rectangle(Point::new(0.0, 0.0), 2.0, 2.0);
        let along = Point::new(1.0, 0.0);
        assert_eq!(spans(&own, Point::new(0.0, 0.0), along, 9.0), [(0.0, 1.0)]);
        assert_eq!(spans(&own, Point::new(-3.0, 0.5), along, 3.0), [(2.0, 3.0)]);
        assert!(spans(&own, Point::new(-3.0, 1.5), along, 9.0).is_empty());
        // From one leg of a U into the other.
        let corners = [
            (0.0, 0.0),
            (5.0, 0.0),
            (5.0, 4.0),
            (3.0, 4.0),
            (3.0, 1.0),
            (2.0, 1.0),
        ];
        let corners = corners.into_iter().chain([(2.0, 4.0), (0.0, 4.0)]);
        let corners: Vec<Point> = corners.map(|(x, y)| Point::new(x, y)).collect();
        let own = polygon(&corners);
        let start = Point::new(1.0, 2.0);
        assert_eq!(spans(&own, start, along, 9.0), [(0.0, 1.0), (2.0, 4.0)]);
        assert_eq!(spans(&own, start, along, 3.0), [(0.0, 1.0), (2.0, 3.0)]);
    }

    #[test]
    fn a_hole_joins_the_layers_that_have_a_ring_around_it() {
        let ring = |radius| Outline::Circle {
            center: Point::new(1.0, 1.0),
            radius,
        };
        let mut hole = shape(Source::Hole, "drill", "A", ring(0.15));
        hole.net = None;
        let own = board(
            &["F.Cu", "In1.Cu", "In2.Cu", "B.Cu"],
            vec![
                shape(Source::Via, "F.Cu", "A", ring(0.3)),
                shape(Source::Via, "In2.Cu", "A", ring(0.3)),
                hole.clone(),
            ],
        );
        let all = Barrel::all(&own);
        assert_eq!(all.len(), 1);
        assert_eq!((all[0].layers, all[0].net.as_deref()), ((0, 2), Some("A")));
        assert!((all[0].diameter - 0.3).abs() < 1e-9);
        assert!(all[0].crosses(1) && !all[0].crosses(2));
        // A hole for a screw joins nothing.
        assert!(Barrel::all(&board(&["F.Cu", "B.Cu"], vec![hole])).is_empty());
    }
}

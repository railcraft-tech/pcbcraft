//! Where KiCad found copper narrower than the rule for connections. Its report
//! has the width, and as the place of a pour a corner of it, so the place is
//! looked for: two corners of the copper that are so far from each other.

use std::collections::BTreeMap;

use pcbcraft_domain::geometry::{
    crossings, distance, filled_separation, outline_window, sample_outline, window_gap,
    BoardGeometry, ClearanceClass, Curve, Outline, Point, Shape, Source, Window,
};
use pcbcraft_domain::validate::Violation;

/// KiCad measures between the corners of its short lines, so an arc of ours can
/// be so far from them.
const ROUNDING: f64 = 0.012;
/// How fine an arc is taken apart when no corner fits.
const FINE: f64 = 0.02;

/// Whether a finding is about a narrow connection.
pub(crate) fn is_too_narrow(finding: &Violation) -> bool {
    finding.kind == "connection_width"
}

/// A corner of the copper, and how far along the outline of a pour it is.
#[derive(Clone, Copy)]
struct Corner {
    at: Point,
    along: Option<Along>,
}

#[derive(Clone, Copy)]
struct Along {
    outline: usize,
    from_start: f64,
    whole: f64,
}

impl Corner {
    fn new(at: Point) -> Self {
        Self { at, along: None }
    }

    /// Whether the edge of one pour leads from one to the other without a way
    /// around anything.
    fn is_beside(&self, other: &Self, limit: f64) -> bool {
        let (Some(one), Some(other)) = (self.along, other.along) else {
            return false;
        };
        let way = (one.from_start - other.from_start).abs();
        one.outline == other.outline && way.min(one.whole - way) < 2.0 * limit
    }
}

/// The middle of the narrow place that a finding is about, on the board that
/// KiCad had for it.
pub(super) fn place_of(board: &BoardGeometry, finding: &Violation) -> Option<Point> {
    let [limit, width] = lengths(&finding.description)?;
    let on = |layer: &&String| finding.description.ends_with(&format!("({layer})"));
    let named = board.copper_layers.iter().find(on);
    // A layer can have a name of its own.
    let layers = named.map_or(&board.copper_layers[..], std::slice::from_ref);
    let mut nets: Vec<&str> = finding
        .items
        .iter()
        .filter_map(|own| net_in(&own.description))
        .collect();
    nets.sort_unstable();
    nets.dedup();
    let copper = layers.iter().flat_map(|layer| {
        let nets = nets.iter();
        nets.map(move |net| Copper::of(board, finding, net, layer, limit))
    });
    let copper: Vec<Copper> = copper.collect();
    let best = |corners: &dyn Fn(&Copper) -> Vec<Corner>| {
        let found = copper
            .iter()
            .filter_map(|own| own.nearest(&corners(own), width));
        found.min_by(|one, other| one.0.total_cmp(&other.0))
    };
    let found = best(&|own| own.corners()).or_else(|| best(&|own| own.points()));
    found.map(|(_, at)| at)
}

/// The limit and the width, the last two lengths of a message in any language.
fn lengths(message: &str) -> Option<[f64; 2]> {
    let words: Vec<&str> = message.split(' ').collect();
    let lengths = words.windows(2).filter(|pair| pair[1].starts_with("mm"));
    let mut lengths = lengths.filter_map(|pair| pair[0].parse().ok()).rev();
    let width = lengths.next()?;
    Some([lengths.next()?, width])
}

/// The net that KiCad names in the description of copper.
fn net_in(description: &str) -> Option<&str> {
    let (_, net) = description.split_once('[')?;
    Some(net.split_once(']')?.0)
}

/// The copper of a net on a layer, as far as the place can be there.
struct Copper<'a> {
    pours: Vec<&'a Outline>,
    /// Tracks, vias, and pads.
    others: Vec<&'a Outline>,
    /// What the finding names of these. The place is beside it.
    named: Vec<&'a Outline>,
    limit: f64,
}

impl<'a> Copper<'a> {
    fn of(
        board: &'a BoardGeometry,
        finding: &Violation,
        net: &str,
        layer: &str,
        limit: f64,
    ) -> Self {
        let own = |shape: &&Shape| {
            shape.layer == layer
                && shape.net.as_deref() == Some(net)
                && matches!(shape.clearance_class, ClearanceClass::Copper { .. })
        };
        let own = board.shapes.iter().filter(own);
        let (pours, others): (Vec<&Shape>, Vec<&Shape>) =
            own.partition(|shape| shape.source == Source::Zone);
        let named = finding.items.iter().filter_map(|item| {
            let id = item.uuid.as_deref()?;
            let copper = board.copper.iter().find(|own| own.id == id)?;
            let mut shapes = board.shapes[copper.shapes.clone()].iter();
            shapes.find(|shape| shape.layer == layer)
        });
        let outlines =
            |shapes: Vec<&'a Shape>| shapes.into_iter().map(|own| &own.occupied).collect();
        Self {
            pours: outlines(pours),
            others: outlines(others),
            named: outlines(named.collect()),
            limit,
        }
    }

    /// How far copper can be from the place and still be named.
    fn reach(&self) -> f64 {
        self.limit + ROUNDING
    }

    fn is_near(&self, window: Window) -> bool {
        let mut named = self.named.iter().map(|own| outline_window(own));
        named.all(|own| window_gap(own, window) <= 2.0 * self.reach())
    }

    /// Those of the pours, and where the outlines of other copper cross them or
    /// each other.
    fn corners(&self) -> Vec<Corner> {
        let mut corners = Vec::new();
        for (outline, pour) in self.pours.iter().enumerate() {
            let Outline::Path(path) = pour else { continue };
            let ends = path.segments.iter().map(|curve| match curve {
                Curve::Line { to } | Curve::Arc { to, .. } => *to,
            });
            let points: Vec<Point> = std::iter::once(path.start).chain(ends).collect();
            let mut length = 0.0;
            let mut last = path.start;
            let lengths: Vec<f64> = points
                .iter()
                .map(|at| {
                    length += distance(last, *at);
                    last = *at;
                    length
                })
                .collect();
            let whole = length + distance(last, path.start);
            corners.extend(points.iter().zip(lengths).map(|(at, from_start)| Corner {
                at: *at,
                along: Some(Along {
                    outline,
                    from_start,
                    whole,
                }),
            }));
        }
        let others = self
            .others
            .iter()
            .filter(|own| self.is_near(outline_window(own)));
        let others: Vec<&Outline> = others.copied().collect();
        for (index, one) in others.iter().enumerate() {
            let beside = self.pours.iter().chain(&others[index + 1..]);
            let beside = beside
                .filter(|other| window_gap(outline_window(one), outline_window(other)) <= 0.0);
            corners.extend(
                beside
                    .flat_map(|other| crossings(one, other))
                    .map(Corner::new),
            );
        }
        corners.retain(|corner| self.is_near(dot(corner.at)));
        corners
    }

    /// The corners, and points all along tracks, vias, and pads.
    fn points(&self) -> Vec<Corner> {
        let mut points = self.corners();
        let others = self
            .others
            .iter()
            .filter(|own| self.is_near(outline_window(own)));
        points.extend(
            others
                .flat_map(|own| sample_outline(own, FINE))
                .map(Corner::new),
        );
        points.retain(|corner| self.is_near(dot(corner.at)));
        points
    }

    /// The middle between two corners that are as far from each other as the
    /// width says, and how much that is off.
    fn nearest(&self, corners: &[Corner], width: f64) -> Option<(f64, Point)> {
        let reach = width + ROUNDING;
        let square = |at: Point| [at.x, at.y].map(|mm| (mm / reach).floor() as i64);
        let mut squares: BTreeMap<[i64; 2], Vec<&Corner>> = BTreeMap::new();
        for corner in corners {
            squares.entry(square(corner.at)).or_default().push(corner);
        }
        let mut best: Option<(f64, Point)> = None;
        for corner in corners {
            let [x, y] = square(corner.at);
            let around = (x - 1..=x + 1).flat_map(|x| (y - 1..=y + 1).map(move |y| [x, y]));
            for other in around.filter_map(|square| squares.get(&square)).flatten() {
                let off = (distance(corner.at, other.at) - width).abs();
                let is_better = off <= best.map_or(ROUNDING, |best| best.0);
                if !is_better || corner.is_beside(other, self.limit) {
                    continue;
                }
                let at = Point::new(
                    (corner.at.x + other.at.x) / 2.0,
                    (corner.at.y + other.at.y) / 2.0,
                );
                let middle = Outline::Circle {
                    center: at,
                    radius: 0.0,
                };
                let mut named = self.named.iter();
                if named.all(|own| filled_separation(&middle, own).distance <= self.reach()) {
                    best = Some((off, at));
                }
            }
        }
        best
    }
}

fn dot(at: Point) -> Window {
    Window::square(at.x, at.y, 0.0)
}

#[cfg(test)]
mod tests {
    use pcbcraft_domain::geometry::polygon;
    use pcbcraft_domain::validate::{Severity, ViolationItem};

    use super::super::check::tests::{board, shape};
    use super::*;

    fn found(width: f64) -> Option<Point> {
        let mut board = board();
        // A pour of 10 x 10 with a cut from both sides. 0.1 mm are left between
        // the two, a little left of the middle.
        let points = [
            (0.0, 0.0),
            (4.0, 0.0),
            (4.0, 4.9),
            (4.5, 0.0),
            (10.0, 0.0),
            (10.0, 10.0),
            (4.5, 10.0),
            (4.0, 5.0),
            (3.5, 10.0),
            (0.0, 10.0),
        ];
        let points = points.map(|(x, y)| Point::new(x, y));
        let pour = shape(Source::Zone, "B.Cu", Some("GND"), polygon(&points));
        board.shapes = vec![pour];
        let finding = Violation {
            check: "drc".into(),
            severity: Severity::Error,
            kind: "connection_width".into(),
            description: format!(
                "Za wąskie (minimum płytki 0.2000 mm; obecnie {width:.4} mm) (B.Cu)"
            ),
            items: vec![ViolationItem {
                description: "Strefa [GND] na B.Cu".into(),
                uuid: Some("pour".into()),
                x_mm: Some(0.0),
                y_mm: Some(0.0),
            }],
        };
        place_of(&board, &finding)
    }

    #[test]
    fn a_narrow_connection_is_where_two_corners_are_so_far_apart() {
        assert_eq!(found(0.1), Some(Point::new(4.0, 4.95)));
        assert_eq!(found(0.15), None);
    }

    #[test]
    fn the_lengths_in_a_message_are_read_in_any_language() {
        let message = "Connection too narrow (rule 'power 3 A' width 0.2000 mm; actual 0.1 mm)";
        assert_eq!(lengths(message), Some([0.2, 0.1]));
        assert_eq!(lengths("Connection too narrow"), None);
    }
}

//! A wish of one run: some nets keep farther from the others than the rules
//! of the board ask.

use std::collections::{BTreeMap, HashMap};

use pcbcraft_domain::geometry::{
    distance, filled_separation, stadium, BoardGeometry, Change, ClearanceClass, GeometryError,
    NetPattern, Outline, Point, Source,
};
use pcbcraft_domain::names::unknown;

use super::super::check::{near, Measure};
use super::copper::{window, Copper};
use super::find::NECK_MM;

/// Smaller shortfalls are rounding.
const SLACK: f64 = 1e-6;
/// A line is looked at in pieces of this length, to tell which of them are
/// beside a pad.
const PIECE_MM: f64 = 0.1;

/// The distances between the nets of a board that a run keeps. Nets of one
/// pattern, such as the two of a pair, do not keep it from each other.
#[derive(Debug, Clone, Default)]
pub(super) struct Spacing {
    /// Nets that match the same patterns are one group, by its place in
    /// `apart`.
    groups: HashMap<String, usize>,
    /// The distance between two groups.
    apart: Vec<Vec<f64>>,
}

impl Spacing {
    pub fn of(board: &BoardGeometry, wishes: &[(String, f64)]) -> Result<Self, GeometryError> {
        if wishes.is_empty() {
            return Ok(Self::default());
        }
        let nets = board.shapes.iter().filter_map(|shape| shape.net.as_ref());
        let mut matching: BTreeMap<&String, Vec<bool>> =
            nets.map(|net| (net, Vec::new())).collect();
        for (pattern, mm) in wishes {
            if !(mm.is_finite() && *mm > 0.0) {
                let wrong = format!("spacing {mm} for '{pattern}'");
                return Err(GeometryError::BadLength(wrong));
            }
            let own = NetPattern::new("", pattern);
            let mut some = false;
            for (net, matched) in &mut matching {
                matched.push(own.matches(net));
                some |= matched.last() == Some(&true);
            }
            if !some {
                return Err(no_net(pattern, matching.keys().copied()));
            }
        }
        let mut kinds: Vec<&Vec<bool>> = matching.values().collect();
        kinds.sort_unstable();
        kinds.dedup();
        let between = |one: &[bool], other: &[bool]| {
            let both = one.iter().zip(other).zip(wishes);
            let apart = both.filter(|((one, other), _)| one != other);
            apart.map(|(_, (_, mm))| *mm).fold(0.0, f64::max)
        };
        let row = |one: &&Vec<bool>| kinds.iter().map(|other| between(one, other)).collect();
        Ok(Self {
            apart: kinds.iter().map(row).collect(),
            groups: matching
                .iter()
                .filter_map(|(net, own)| Some((net.to_string(), kinds.binary_search(&own).ok()?)))
                .collect(),
        })
    }

    /// The group of a net that keeps a distance from others.
    pub fn group(&self, net: &str) -> Option<usize> {
        let group = *self.groups.get(net)?;
        let some = self.apart[group].iter().any(|mm| *mm > 0.0);
        some.then_some(group)
    }

    /// The distance that a group keeps from a net. Copper without one is
    /// nobody's.
    pub fn from(&self, group: Option<usize>, net: Option<&str>) -> f64 {
        let other = net.and_then(|net| self.groups.get(net));
        let both = group.zip(other);
        both.map_or(0.0, |(group, other)| self.apart[group][*other])
    }

    pub fn most(&self) -> f64 {
        self.apart.iter().flatten().copied().fold(0.0, f64::max)
    }
}

/// The patterns are those of net classes, over the whole name with its sheet
/// path, which is easy to forget.
pub(super) fn no_net<'a>(
    pattern: &str,
    nets: impl Iterator<Item = &'a String> + Clone,
) -> GeometryError {
    let wider = [
        format!("*{pattern}"),
        format!("{pattern}*"),
        format!("*{pattern}*"),
    ];
    let found = wider.iter().find_map(|wide| {
        let own = NetPattern::new("", wide);
        let net = nets.clone().find(|net| own.matches(net));
        net.map(|net| (wide, net))
    });
    GeometryError::Unknown(match found {
        Some((wide, net)) => {
            format!("no net matches '{pattern}' as a whole; '{wide}' matches {net}")
        }
        None => {
            let nets: Vec<&str> = nets.map(String::as_str).collect();
            unknown("net that matches", pattern, &nets)
        }
    })
}

impl Copper {
    /// Where a new track or via is closer to other nets than the run wants.
    /// Beside the pads of its own net the rules of the board are enough: their
    /// neighbours are where they are. `around` is what is near it.
    pub fn crowded(&self, change: &Change, around: &[usize]) -> Vec<Measure> {
        let spacing = &self.scene.kit.spacing;
        let (net, layer, lines) = match change {
            Change::Track {
                net, layer, points, ..
            } => (net, Some(layer), points.as_slice()),
            Change::Via { net, at, .. } => (net, None, std::slice::from_ref(at)),
            _ => return Vec::new(),
        };
        let Some(group) = spacing.group(net) else {
            return Vec::new();
        };
        let wide = match change {
            Change::Track { width, .. } => *width,
            Change::Via { diameter, .. } => *diameter,
            _ => 0.0,
        };
        let pieces = self.away_from_pads(net, layer, lines, wide);
        let board = self.board();
        let mut found = Vec::new();
        for &index in around {
            let shape = &board.shapes[index];
            let on_layer =
                layer.map_or(shape.layer.ends_with(".Cu"), |layer| *layer == shape.layer);
            let copper = matches!(shape.clearance_class, ClearanceClass::Copper { .. })
                && shape.source != Source::Zone;
            let required = spacing.from(Some(group), shape.net.as_deref());
            if !on_layer || !copper || required <= 0.0 {
                continue;
            }
            let gaps = pieces
                .iter()
                .map(|piece| filled_separation(piece, &shape.occupied));
            let least = gaps.min_by(|one, other| one.distance.total_cmp(&other.distance));
            found.extend(
                least
                    .filter(|gap| gap.distance + SLACK < required)
                    .map(|gap| Measure {
                        rule: "spacing",
                        gap: gap.distance,
                        required,
                        at: Some(gap.at),
                        other: Some(index),
                        custom: None,
                    }),
            );
        }
        found
    }

    /// The copper of a line, or of a via at a single point, without what is
    /// beside pads of its net.
    fn away_from_pads(
        &self,
        net: &str,
        layer: Option<&String>,
        points: &[Point],
        wide: f64,
    ) -> Vec<Outline> {
        let board = self.board();
        // A way over cells and the line that it becomes differ a little.
        let reach = NECK_MM + self.scene.grid().step;
        let mut pads = near(board, window(points, 0.0), reach);
        pads.retain(|&index| {
            let shape = &board.shapes[index];
            shape.source == Source::Pad && shape.net.as_deref() == Some(net)
        });
        let is_beside = |at: Point| {
            let dot = Outline::Circle {
                center: at,
                radius: 0.0,
            };
            let mut pads = pads.iter();
            pads.any(|&pad| filled_separation(&dot, &board.shapes[pad].occupied).distance <= reach)
        };
        if layer.is_none() {
            let own = points.iter().filter(|at| !is_beside(**at));
            return own
                .map(|at| Outline::Circle {
                    center: *at,
                    radius: wide / 2.0,
                })
                .collect();
        }
        let mut lines = Vec::new();
        for pair in points.windows(2) {
            let (from, to) = (pair[0], pair[1]);
            let count = (distance(from, to) / PIECE_MM).ceil().max(1.0) as usize;
            let at = |step: usize| {
                let share = step as f64 / count as f64;
                Point::new(
                    from.x + (to.x - from.x) * share,
                    from.y + (to.y - from.y) * share,
                )
            };
            let mut start = None;
            for step in 0..count {
                let middle = Point::new(
                    (at(step).x + at(step + 1).x) / 2.0,
                    (at(step).y + at(step + 1).y) / 2.0,
                );
                match (start, is_beside(middle)) {
                    (None, false) => start = Some(step),
                    (Some(first), true) => {
                        lines.push(stadium(at(first), at(step), wide));
                        start = None;
                    }
                    _ => {}
                }
            }
            lines.extend(start.map(|first| stadium(at(first), to, wide)));
        }
        lines
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::check::tests::shape;

    fn board(nets: &[&str]) -> BoardGeometry {
        let dot = Outline::Circle {
            center: Point::new(0.0, 0.0),
            radius: 0.1,
        };
        let shapes = nets.iter();
        let shapes = shapes.map(|net| shape(Source::Pad, "F.Cu", Some(net), dot.clone()));
        BoardGeometry {
            shapes: shapes.collect(),
            ..BoardGeometry::default()
        }
    }

    fn wish(pattern: &str, mm: f64) -> (String, f64) {
        (pattern.into(), mm)
    }

    #[test]
    fn nets_of_one_pattern_keep_the_distance_only_from_the_others() {
        let board = board(&["/USB_DP", "/USB_DN", "/CLK", "GND"]);
        let own = Spacing::of(&board, &[wish("/USB_*", 0.65), wish("/CLK", 0.4)]).unwrap();
        let from = |one: &str, other: &str| own.from(own.group(one), Some(other));
        assert_eq!(from("/USB_DP", "/USB_DN"), 0.0);
        assert_eq!(
            (from("/USB_DP", "GND"), from("GND", "/USB_DN")),
            (0.65, 0.65)
        );
        assert_eq!((from("/CLK", "GND"), from("/CLK", "/USB_DP")), (0.4, 0.65));
        assert_eq!(own.from(own.group("GND"), None), 0.0);
        assert_eq!(own.most(), 0.65);
        assert_eq!(Spacing::default().group("GND"), None);
    }

    #[test]
    fn a_pattern_without_a_net_and_a_wrong_distance_are_refused() {
        let board = board(&["/USB_DP", "GND"]);
        let refused = |pattern: &str, mm: f64| {
            let wishes = [wish(pattern, mm)];
            Spacing::of(&board, &wishes).unwrap_err().to_string()
        };
        assert_eq!(
            refused("USB_*", 0.5),
            "no net matches 'USB_*' as a whole; '*USB_*' matches /USB_DP"
        );
        assert!(refused("GNT", 0.5).contains("'GND'"));
        assert!(refused("GND", 0.0).contains("spacing 0 for 'GND'"));
    }
}

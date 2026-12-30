//! Signal copper kept away from the board edge, and a ground pour along the
//! perimeter. Both use the real Edge.Cuts outline, not its bounding box.

use std::collections::BTreeMap;

use pcbcraft_domain::geometry::{distance, Point};
use serde::Deserialize;
use serde_json::{json, Value};

use super::clock_routing::clock_tokens;
use super::model::Model;
use super::nets::{is_ground, is_outer, is_power, net_has_token};
use super::{finish, number_schema, object_schema, pass};
use crate::ports::{Finding, TestStatus};
use crate::validate::spatial::Segments;
use crate::validate::validator::Line;

/// Pitch of the perimeter samples.
const STEP_MM: f64 = 2.0;

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Settings {
    /// Omitted: from the board's stackup.
    dielectric_height_mm: Option<f64>,
    /// Edge clearance in dielectric heights (the 3H rule).
    height_factor: f64,
    ring_mm: f64,
    ring_coverage: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            dielectric_height_mm: None,
            height_factor: 3.0,
            ring_mm: 2.0,
            ring_coverage: 0.90,
        }
    }
}

pub(super) fn schema() -> Value {
    object_schema(json!({
        "dielectricHeightMm": { "type": "number", "exclusiveMinimum": 0 },
        "heightFactor": { "type": "number", "exclusiveMinimum": 0 },
        "ringMm": number_schema(),
        "ringCoverage": { "type": "number", "minimum": 0, "maximum": 1 }
    }))
}

pub(super) fn run(model: &Model<'_>, settings: &Settings) -> Line {
    const NAME: &str = "board-edge";
    if model.edges.is_empty() {
        return pass(NAME, "no board outline");
    }
    let limit = |layer: &str| {
        settings.height_factor * model.dielectric_mm(layer, settings.dielectric_height_mm)
    };
    let clock = clock_tokens();
    // Per net, the closest gap and the track it was measured on.
    let mut closest: BTreeMap<&str, (f64, &str, Point)> = BTreeMap::new();
    for track in &model.tracks {
        if !is_outer(&track.layer) || is_ground(&track.net) || is_power(&track.net) {
            continue;
        }
        let limit = limit(&track.layer);
        let reach = limit + track.width / 2.0;
        let Some(centre) = model.edges.distance_within(track.a, track.b, reach) else {
            continue;
        };
        let gap = centre - track.width / 2.0;
        if gap + 1e-6 >= limit {
            continue;
        }
        let middle = Point::new((track.a.x + track.b.x) / 2.0, (track.a.y + track.b.y) / 2.0);
        let entry = closest.entry(track.net.as_str()).or_insert((
            f64::INFINITY,
            track.layer.as_str(),
            middle,
        ));
        if gap < entry.0 {
            *entry = (gap, track.layer.as_str(), middle);
        }
    }
    let mut findings = Vec::new();
    for (net, (gap, layer, at)) in closest {
        let status = if net_has_token(net, &clock) {
            TestStatus::Failed
        } else {
            TestStatus::Warning
        };
        let (gap, limit) = (gap.max(0.0), limit(layer));
        let text = format!(
            "{net} is {gap:.2} mm from the board edge, under {limit:.2} mm, on {layer} near {:.2},{:.2}",
            at.x, at.y
        );
        findings.push(
            Finding::new(status, text)
                .net(net)
                .on(layer)
                .at(at)
                .measured(gap, limit, "mm"),
        );
    }
    if let Some(coverage) = ring_coverage(model, settings.ring_mm) {
        if coverage + 1e-9 < settings.ring_coverage {
            let share = coverage * 100.0;
            findings.push(
                Finding::new(
                    TestStatus::Warning,
                    format!(
                        "ground pour covers {share:.0}% of the perimeter within {:.0} mm",
                        settings.ring_mm
                    ),
                )
                .measured(share, settings.ring_coverage * 100.0, "%"),
            );
        }
    }
    finish(NAME, findings)
}

/// Share of the closed board outline that has ground copper within `ring_mm`. `None` without a closed outline.
fn ring_coverage(model: &Model<'_>, ring_mm: f64) -> Option<f64> {
    let ground: Vec<_> = model
        .zones
        .iter()
        .filter(|zone| is_ground(&zone.net))
        .collect();
    let mut total = 0.0;
    let mut covered = 0.0;
    for outline in &model.boards {
        let boundary = Segments::of(outline);
        for (a, b) in boundary.all() {
            for (point, length) in along(*a, *b) {
                total += length;
                let hit = ground.iter().any(|zone| {
                    let reach = zone.window.grown(ring_mm);
                    reach.contains_x(point.x)
                        && reach.contains_y(point.y)
                        && zone.touches(point, ring_mm)
                });
                if hit {
                    covered += length;
                }
            }
        }
    }
    (total > 0.0).then_some(covered / total)
}

/// Pieces of `a`–`b` of at most [`STEP_MM`]: the middle and the length of each. A
/// rounded corner is many short chords, so pieces cannot count alike.
fn along(a: Point, b: Point) -> impl Iterator<Item = (Point, f64)> {
    let length = distance(a, b);
    let count = (length / STEP_MM).ceil() as usize;
    (0..count).map(move |index| {
        let t = (index as f64 + 0.5) / count as f64;
        let middle = Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
        (middle, length / count as f64)
    })
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use crate::ports::TestStatus;
    use pcbcraft_domain::geometry::{polygon, BoardGeometry, Point, Source};

    fn l_points(inset: f64) -> Vec<Point> {
        vec![
            Point::new(inset, inset),
            Point::new(60.0 - inset, inset),
            Point::new(60.0 - inset, 20.0 - inset),
            Point::new(20.0 - inset, 20.0 - inset),
            Point::new(20.0 - inset, 50.0 - inset),
            Point::new(inset, 50.0 - inset),
        ]
    }

    fn l_board() -> BoardGeometry {
        let mut board = bare();
        board.shapes = vec![
            edge_outline(polygon(&l_points(0.0))),
            zone_outline("GND", "B.Cu", polygon(&l_points(0.5))),
        ];
        board
    }

    #[test]
    fn a_trace_along_the_inner_notch_of_an_l_shaped_board_is_flagged() {
        let mut board = l_board();
        board.shapes.push(segment_track(
            "SDA",
            "F.Cu",
            Point::new(25.0, 19.0),
            Point::new(55.0, 19.0),
            0.2,
        ));
        board.shapes.push(segment_track(
            "SCL",
            "F.Cu",
            Point::new(8.0, 10.0),
            Point::new(12.0, 30.0),
            0.2,
        ));
        let lines = run(&board, &spec_only());
        let found = line(&lines, "board-edge");
        assert_eq!(found.status, TestStatus::Warning, "{:?}", found.details);
        assert_eq!(
            found.texts(),
            vec!["SDA is 0.90 mm from the board edge, under 4.80 mm, on F.Cu near 40.00,19.00"]
        );
    }

    #[test]
    fn an_l_shaped_pour_covers_an_l_shaped_perimeter() {
        let lines = run(&l_board(), &spec_only());
        let found = line(&lines, "board-edge");
        assert_eq!(found.status, TestStatus::Passed, "{:?}", found.details);
    }

    #[test]
    fn a_pour_whose_bounding_box_spans_the_board_does_not_cover_the_whole_perimeter() {
        let mut board = bare();
        board.shapes.retain(|shape| shape.source != Source::Zone);
        board.shapes.push(zone_outline(
            "GND",
            "B.Cu",
            polygon(&[
                Point::new(1.0, 1.0),
                Point::new(99.0, 1.0),
                Point::new(1.0, 79.0),
            ]),
        ));
        let lines = run(&board, &spec_only());
        let found = line(&lines, "board-edge");
        assert_eq!(found.status, TestStatus::Warning, "{:?}", found.details);
        assert!(
            found.texts()[0].starts_with("ground pour covers"),
            "{:?}",
            found.details
        );
    }

    #[test]
    fn edge_clearance_scales_with_the_height_factor() {
        let mut board = quiet();
        board
            .shapes
            .push(track("SPI_CLK", "F.Cu", Point::new(20.0, 2.0), 30.0, 0.2));
        let lines = run(&board, &spec_only());
        let found = line(&lines, "board-edge");
        assert_eq!(found.status, TestStatus::Failed, "{:?}", found.details);
        assert_eq!(
            found.texts(),
            vec!["SPI_CLK is 1.90 mm from the board edge, under 4.80 mm, on F.Cu near 35.00,2.00"]
        );
        let lines = run(
            &board,
            &spec_with("board-edge", serde_json::json!({ "heightFactor": 1.0 })),
        );
        assert_eq!(line(&lines, "board-edge").status, TestStatus::Passed);
    }
}

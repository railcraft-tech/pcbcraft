//! A ground via next to every signal via that moves the signal to a layer
//! with a different reference plane.

use std::collections::BTreeSet;

use pcbcraft_domain::geometry::{distance, segment_distance};
use serde::Deserialize;
use serde_json::{json, Value};

use super::clock_routing::clock_tokens;
use super::model::{Model, Via};
use super::nets::{is_ground, is_power, net_has_token};
use super::{dielectric_mm, finish, object_schema, pass};
use crate::ports::TestStatus;
use crate::validate::spatial::PointGrid;
use crate::validate::validator::Line;

/// A copper layer at least this full of ground or power pour is a plane.
const PLANE_FILL: f64 = 0.25;

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Settings {
    /// Omitted: the larger of 1 mm and twice the layer-count dielectric height.
    stitch_radius_mm: Option<f64>,
}

pub(super) fn schema() -> Value {
    object_schema(json!({ "stitchRadiusMm": { "type": "number", "exclusiveMinimum": 0 } }))
}

pub(super) fn run(model: &Model<'_>, settings: &Settings) -> Line {
    const NAME: &str = "return-path";
    let radius = settings
        .stitch_radius_mm
        .unwrap_or_else(|| (2.0 * dielectric_mm(model.board.copper_layers.len(), None)).max(1.0));
    let signals: Vec<&Via> = model
        .vias
        .iter()
        .filter(|via| !is_ground(&via.net))
        .collect();
    if signals.is_empty() {
        return pass(NAME, "no signal vias");
    }
    let planes = plane_layers(model);
    let changing: Vec<&Via> = signals
        .iter()
        .copied()
        .filter(|via| changes_reference(model, via, &planes))
        .collect();
    if changing.is_empty() {
        return pass(NAME, "no signal via changes its reference plane");
    }
    let ground = PointGrid::new(
        model
            .vias
            .iter()
            .filter(|via| is_ground(&via.net))
            .map(|via| via.at),
        2.0,
    );
    let clock = clock_tokens();
    let mut findings = Vec::new();
    for via in &changing {
        let nearest = ground.nearest(via.at).unwrap_or(f64::INFINITY);
        if nearest + 1e-6 < radius {
            continue;
        }
        let status = if net_has_token(&via.net, &clock) {
            TestStatus::Failed
        } else {
            TestStatus::Warning
        };
        findings.push((
            status,
            format!(
                "{} via at {:.2},{:.2} has no ground via within {radius:.1} mm",
                via.net, via.at.x, via.at.y
            ),
        ));
    }
    if findings.len() == changing.len()
        && findings
            .iter()
            .all(|(status, _)| *status != TestStatus::Failed)
    {
        return finish(
            NAME,
            vec![(
                TestStatus::Warning,
                format!(
                    "all {} signal vias lack a ground via within {radius:.1} mm",
                    findings.len()
                ),
            )],
        );
    }
    finish(NAME, findings)
}

/// Copper layer indexes whose ground or power pour fills at least [`PLANE_FILL`]
/// of the board.
fn plane_layers(model: &Model<'_>) -> BTreeSet<usize> {
    let Some(area) = model.board_area().filter(|area| *area > 1e-6) else {
        return BTreeSet::new();
    };
    model
        .board
        .copper_layers
        .iter()
        .enumerate()
        .filter(|(_, layer)| {
            let filled: f64 = model
                .zones
                .iter()
                .filter(|zone| {
                    zone.layer == **layer && (is_ground(&zone.net) || is_power(&zone.net))
                })
                .map(|zone| zone.area)
                .sum();
            filled / area + 1e-9 >= PLANE_FILL
        })
        .map(|(index, _)| index)
        .collect()
}

/// The layers the via joins are the ones where tracks of its net end on it;
/// without such tracks, the ends of its span. The return current needs a
/// ground via unless both layers sit next to the same plane. A via whose span
/// is unknown (one layer) always needs one.
fn changes_reference(model: &Model<'_>, via: &Via, planes: &BTreeSet<usize>) -> bool {
    let span: Vec<usize> = via
        .layers
        .iter()
        .filter_map(|layer| model.layer_index(layer))
        .collect();
    if span.len() < 2 {
        return true;
    }
    let mut joined: BTreeSet<usize> = model
        .tracks
        .iter()
        .filter(|track| track.net == via.net)
        .filter(|track| {
            let reach = via.radius + track.width / 2.0 + 0.01;
            distance(track.a, via.at) <= reach
                || distance(track.b, via.at) <= reach
                || segment_distance(via.at, via.at, track.a, track.b).0 <= reach
        })
        .filter_map(|track| model.layer_index(&track.layer))
        .filter(|index| span.contains(index))
        .collect();
    if joined.len() < 2 {
        joined = [span[0], span[span.len() - 1]].into_iter().collect();
    }
    let references: Vec<BTreeSet<usize>> = joined
        .iter()
        .map(|index| {
            [index.wrapping_sub(1), index + 1]
                .into_iter()
                .filter(|neighbour| planes.contains(neighbour))
                .collect()
        })
        .collect();
    let first = &references[0];
    let shared = references
        .iter()
        .skip(1)
        .all(|other| !first.is_disjoint(other) && !other.is_empty());
    !shared || first.is_empty()
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use crate::ports::TestStatus;
    use pcbcraft_domain::geometry::{BoardGeometry, Point, Source};

    #[test]
    fn a_clock_via_without_a_ground_via_fails_return_path() {
        let mut board = quiet();
        board.copper_layers = four_layers();
        board.shapes.push(via("SPI_CLK", Point::new(40.0, 40.0)));
        let lines = run(&board, &spec_only());
        assert_eq!(line(&lines, "return-path").status, TestStatus::Failed);
        board.shapes.push(via("GND", Point::new(40.5, 40.0)));
        let lines = run(&board, &spec_only());
        assert_eq!(line(&lines, "return-path").status, TestStatus::Passed);
    }

    /// Six layers: signal, GND plane, signal, signal, GND plane, signal.
    fn six_layers() -> BoardGeometry {
        let mut board = bare();
        board.shapes.retain(|shape| shape.source != Source::Zone);
        board.copper_layers = ["F.Cu", "In1.Cu", "In2.Cu", "In3.Cu", "In4.Cu", "B.Cu"]
            .map(String::from)
            .to_vec();
        for layer in ["In1.Cu", "In4.Cu"] {
            board
                .shapes
                .push(zone("GND", layer, Point::new(50.0, 40.0), 98.0, 78.0));
        }
        board
    }

    fn clock_via(board: &mut BoardGeometry, from: &str, to: &str) {
        let at = Point::new(40.0, 40.0);
        board
            .shapes
            .extend(through_via("SPI_CLK", at, &board.copper_layers.clone()));
        board.shapes.push(segment_track(
            "SPI_CLK",
            from,
            Point::new(10.0, 40.0),
            at,
            0.2,
        ));
        board.shapes.push(segment_track(
            "SPI_CLK",
            to,
            at,
            Point::new(70.0, 40.0),
            0.2,
        ));
    }

    #[test]
    fn a_via_between_layers_on_the_same_plane_needs_no_return_via() {
        let mut board = six_layers();
        clock_via(&mut board, "F.Cu", "In2.Cu");
        let lines = run(&board, &spec_only());
        let found = line(&lines, "return-path");
        assert_eq!(found.status, TestStatus::Passed, "{:?}", found.details);
        assert_eq!(
            found.details,
            vec!["no signal via changes its reference plane"]
        );
    }

    #[test]
    fn a_via_between_layers_on_different_planes_needs_a_return_via() {
        let mut board = six_layers();
        clock_via(&mut board, "F.Cu", "B.Cu");
        let lines = run(&board, &spec_only());
        assert_eq!(line(&lines, "return-path").status, TestStatus::Failed);
        board.shapes.extend(through_via(
            "GND",
            Point::new(40.6, 40.0),
            &board.copper_layers.clone(),
        ));
        let lines = run(&board, &spec_only());
        assert_eq!(line(&lines, "return-path").status, TestStatus::Passed);
    }
}

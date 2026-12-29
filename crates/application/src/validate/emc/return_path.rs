//! A ground via next to every signal via that moves the signal to a layer
//! with a different reference plane.

use std::collections::{BTreeMap, BTreeSet};

use pcbcraft_domain::geometry::{
    apply_clearance, distance, segment_distance, BoardGeometry, ClearanceRules, Point,
};
use serde::Deserialize;
use serde_json::{json, Value};

use super::clock_routing::clock_tokens;
use super::model::{Model, Via, Zone};
use super::nets::{is_ground, is_power, net_has_token};
use super::{finish, object_schema, pass};
use crate::geometry::{free_json, round_mm, Fit, FreeOptions};
use crate::ports::{Finding, Repair, TestStatus};
use crate::validate::validator::Line;

/// A copper layer at least this full of ground or power pour is a plane.
const PLANE_FILL: f64 = 0.25;

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Settings {
    /// Omitted: the larger of 1 mm and twice the outer dielectric height.
    stitch_radius_mm: Option<f64>,
}

pub(super) fn schema() -> Value {
    object_schema(json!({ "stitchRadiusMm": { "type": "number", "exclusiveMinimum": 0 } }))
}

pub(super) fn run(model: &Model<'_>, settings: &Settings) -> Line {
    const NAME: &str = "return-path";
    let radius = settings
        .stitch_radius_mm
        .unwrap_or_else(|| (2.0 * model.thinnest_outer_mm()).max(1.0));
    let signals: Vec<&Via> = model
        .vias
        .iter()
        .filter(|via| !is_ground(&via.net) && !is_power(&via.net))
        .collect();
    if signals.is_empty() {
        return pass(NAME, "no signal vias");
    }
    let planes: BTreeSet<usize> = model
        .planes(PLANE_FILL)
        .into_iter()
        .enumerate()
        .filter_map(|(index, plane)| plane.then_some(index))
        .collect();
    let changing: Vec<&Via> = signals
        .iter()
        .copied()
        .filter(|via| changes_reference(model, via, &planes))
        .collect();
    if changing.is_empty() {
        return pass(NAME, "no signal via changes its reference plane");
    }
    let ground = model.ground_points(2.0);
    let clock = clock_tokens();
    let mut lonely: Vec<(Option<f64>, &Via)> = changing
        .iter()
        .map(|via| (ground.nearest(via.at), *via))
        .filter(|(nearest, _)| nearest.is_none_or(|gap| gap + 1e-6 >= radius))
        .collect();
    let gap = |nearest: Option<f64>| nearest.unwrap_or(f64::INFINITY);
    lonely.sort_by(|left, right| gap(right.0).total_cmp(&gap(left.0)));
    let places = Places::of(model);
    let findings: Vec<Finding> = lonely
        .into_iter()
        .map(|(nearest, via)| {
            let status = if net_has_token(&via.net, &clock) {
                TestStatus::Failed
            } else {
                TestStatus::Warning
            };
            let closest = match nearest {
                Some(gap) => format!("the nearest is {gap:.2} mm away"),
                None => "the board has none".to_string(),
            };
            let text = format!(
                "{} via at {:.2},{:.2} has no ground via within {radius:.1} mm; {closest}",
                via.net, via.at.x, via.at.y
            );
            Finding::new(status, text)
                .net(&via.net)
                .at(via.at)
                .measured(gap(nearest), radius, "mm")
                .repair(
                    places
                        .as_ref()
                        .and_then(|places| places.near(via.at, nearest, radius)),
                )
        })
        .collect();
    let all = findings.len() == changing.len();
    let mut line = finish(NAME, findings);
    if all && changing.len() > 1 {
        line.notes.push(format!(
            "all {} signal vias lack a ground via within {radius:.1} mm",
            changing.len()
        ));
    }
    line
}

/// How far from a signal via a place for a ground via is looked for, and in
/// which steps, as `find_free` does it.
const REACH_MM: f64 = 5.0;
const STEP_MM: f64 = 0.1;
/// Places tried for one that also has a ground pour.
const PLACES: usize = 20;

/// Where one more ground via fits.
struct Places<'a> {
    /// With the clearances of the project around every shape.
    board: BoardGeometry,
    rules: &'a ClearanceRules,
    /// The net with the most ground copper, and its pours.
    net: &'a str,
    pours: Vec<&'a Zone<'a>>,
}

impl<'a> Places<'a> {
    /// None without rules, or without a pour that a via could go to.
    fn of(model: &'a Model<'a>) -> Option<Self> {
        let rules = model.design.rules.as_deref()?;
        let mut areas: BTreeMap<&str, f64> = BTreeMap::new();
        for zone in model.zones.iter().filter(|zone| is_ground(&zone.net)) {
            *areas.entry(&zone.net).or_default() += zone.area;
        }
        let (net, _) = areas.into_iter().max_by(|a, b| a.1.total_cmp(&b.1))?;
        let mut board = model.board.clone();
        apply_clearance(&mut board, rules);
        Some(Self {
            board,
            rules,
            net,
            pours: model.zones.iter().filter(|zone| zone.net == net).collect(),
        })
    }

    /// The nearest place that is closer than `present`, the ground via that is
    /// there already. A finding that cannot be repaired with a via says so.
    fn near(&self, at: Point, present: Option<f64>, radius: f64) -> Option<Repair> {
        let reach = present.unwrap_or(REACH_MM).min(REACH_MM);
        let via = Fit::Via {
            net: self.net.to_string(),
            diameter: None,
            drill: None,
        };
        let options = FreeOptions {
            radius: reach,
            step: STEP_MM,
            count: PLACES,
        };
        // A net class with a via that the board forbids has no answer.
        let free = free_json(&self.board, self.rules, at, &via, &options).ok()?;
        let places = free["free"].as_array()?.iter().filter_map(|place| {
            let at = Point::new(place["at"][0].as_f64()?, place["at"][1].as_f64()?);
            Some((at, place["distanceMm"].as_f64()?))
        });
        let is_closer = |gap: f64| present.is_none_or(|present| gap < present);
        let mut places = places.filter(|(at, gap)| {
            is_closer(*gap) && self.pours.iter().any(|pour| pour.touches(*at, 0.0))
        });
        let net = self.net;
        let Some((at, gap)) = places.next() else {
            let text = match present {
                Some(present) if present <= REACH_MM => {
                    format!("no {net} via fits nearer than that")
                }
                _ => format!("no {net} via fits within {REACH_MM:.0} mm"),
            };
            return Some(Repair { text, at: None });
        };
        let mut text = format!(
            "a {net} via fits at {:.2},{:.2}, {gap:.2} mm away",
            at.x, at.y
        );
        if gap + 1e-6 >= radius {
            text.push_str(", which is nearer but not near enough");
        }
        let at = Some([round_mm(at.x), round_mm(at.y)]);
        Some(Repair { text, at })
    }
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
    use std::sync::Arc;

    use super::super::model::Design;
    use super::super::test_support::*;
    use crate::ports::{Repair, TestStatus};
    use pcbcraft_domain::geometry::{
        rectangle, BoardGeometry, ClearanceRules, NetClass, Point, Source,
    };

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

    #[test]
    fn the_via_farthest_from_ground_comes_first_with_its_distance() {
        let mut board = bare();
        board.shapes.push(via("GND", Point::new(40.0, 40.0)));
        board.shapes.push(via("SDA", Point::new(44.0, 40.0)));
        board.shapes.push(via("SCL", Point::new(47.0, 40.0)));
        let lines = run(&board, &spec_only());
        let found = line(&lines, "return-path");
        let radius = found.details[0].limit.unwrap();
        assert_eq!(
            found.texts()[0],
            format!(
                "SCL via at 47.00,40.00 has no ground via within {radius:.1} mm; the nearest is 7.00 mm away"
            )
        );
        assert_eq!(
            found
                .details
                .iter()
                .map(|finding| (finding.net.as_deref(), finding.at, finding.value))
                .collect::<Vec<_>>(),
            [
                (Some("SCL"), Some([47.0, 40.0]), Some(7.0)),
                (Some("SDA"), Some([44.0, 40.0]), Some(4.0)),
            ]
        );
        assert_eq!(
            found.notes,
            [format!(
                "all 2 signal vias lack a ground via within {radius:.1} mm"
            )]
        );
    }

    #[test]
    fn a_board_without_a_ground_via_has_no_distance_to_one() {
        let mut board = bare();
        board.shapes.push(via("SDA", Point::new(42.5, 40.0)));
        let lines = run(&board, &spec_only());
        let found = line(&lines, "return-path");
        assert!(found.texts()[0].ends_with("; the board has none"));
        assert_eq!(found.details[0].value, None);
    }

    /// The board of the checks above with rules, so that a via can be placed.
    fn repaired(board: &BoardGeometry) -> Option<Repair> {
        let default = NetClass {
            name: "Default".into(),
            clearance: Some(0.2),
            via_diameter: Some(0.6),
            via_drill: Some(0.3),
            ..NetClass::default()
        };
        let design = Design {
            rules: Some(Arc::new(ClearanceRules {
                min_clearance: 0.2,
                classes: vec![default],
                ..ClearanceRules::default()
            })),
            ..Design::default()
        };
        let lines = run_with_design(board, &design, &spec_only());
        line(&lines, "return-path").details[0].repair.clone()
    }

    #[test]
    fn a_finding_says_where_a_ground_via_fits() {
        let mut board = bare();
        board.shapes.push(via("SCL", Point::new(40.0, 40.0)));
        let repair = repaired(&board).unwrap();
        // 0.3 + 0.2 + 0.3 mm from the middle of the via.
        assert_eq!(repair.text, "a GND via fits at 40.00,39.20, 0.80 mm away");
        assert_eq!(repair.at, Some([40.0, 39.2]));

        // Copper of another net all around, up to the ground via that is there.
        board.shapes.push(via("GND", Point::new(44.5, 40.0)));
        let mut large = pad("J1", "SDA", Point::new(40.0, 40.0));
        large.occupied = rectangle(Point::new(40.0, 40.0), 12.0, 12.0);
        board.shapes.push(large);
        let repair = repaired(&board).unwrap();
        assert_eq!(repair.text, "no GND via fits nearer than that");
        assert_eq!(repair.at, None);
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
            found.texts(),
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

    #[test]
    fn a_supply_via_needs_no_return_via() {
        let mut board = bare();
        board.shapes.push(via("+3V3", Point::new(40.0, 40.0)));
        let lines = run(&board, &spec_only());
        let found = line(&lines, "return-path");
        assert_eq!(found.status, TestStatus::Passed, "{:?}", found.details);
    }
}

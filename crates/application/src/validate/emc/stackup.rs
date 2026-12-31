//! Every signal layer next to a plane: no two adjacent signal layers. A pair
//! between two solid planes only warns: each of them has its plane, and what is
//! left is crosstalk between the two.

use serde::Deserialize;
use serde_json::{json, Value};

use super::model::Model;
use super::{finish, object_schema, pass};
use crate::geometry::SOLID_FILL;
use crate::ports::{Finding, TestStatus};
use crate::validate::validator::Line;

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Settings {
    min_plane_fill: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            min_plane_fill: 0.25,
        }
    }
}

pub(super) fn schema() -> Value {
    object_schema(json!({
        "minPlaneFill": { "type": "number", "exclusiveMinimum": 0, "maximum": 1 }
    }))
}

pub(super) fn run(model: &Model<'_>, settings: &Settings) -> Line {
    const NAME: &str = "stackup";
    if model.board.copper_layers.len() <= 2 {
        return pass(NAME, "two copper layers");
    }
    if model.board_area().is_none_or(|area| area <= 1e-6) {
        return pass(NAME, "no board outline");
    }
    let plane = model.planes(settings.min_plane_fill);
    let solid = model.planes(settings.min_plane_fill.max(SOLID_FILL));
    let layers = &model.board.copper_layers;
    let mut findings = Vec::new();
    for index in 0..plane.len().saturating_sub(1) {
        if plane[index] || plane[index + 1] {
            continue;
        }
        let pair = format!("{} and {}", layers[index], layers[index + 1]);
        let shielded = index > 0 && solid[index - 1] && solid.get(index + 2) == Some(&true);
        let (status, text) = if shielded {
            let (above, below) = (&layers[index - 1], &layers[index + 2]);
            (
                TestStatus::Warning,
                format!(
                    "{pair} are adjacent signal layers between the planes on {above} and {below}; route them at right angles"
                ),
            )
        } else {
            (
                TestStatus::Failed,
                format!("{pair} are adjacent signal layers"),
            )
        };
        findings.push(Finding::new(status, text).on(&format!(
            "{}, {}",
            layers[index],
            layers[index + 1]
        )));
    }
    finish(NAME, findings)
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use crate::ports::TestStatus;
    use crate::validate::validator::Line;
    use pcbcraft_domain::geometry::Point;

    #[test]
    fn an_avdd_plane_counts_as_a_plane() {
        let mut board = bare();
        board.copper_layers = four_layers();
        board
            .shapes
            .push(zone("AVDD", "In2.Cu", Point::new(50.0, 40.0), 100.0, 80.0));
        let lines = run(&board, &spec_only());
        let found = line(&lines, "stackup");
        assert_eq!(found.status, TestStatus::Failed, "{:?}", found.details);
        assert_eq!(
            found.texts(),
            vec!["F.Cu and In1.Cu are adjacent signal layers"]
        );
    }

    /// Six layers: signal, ground, signal, signal, ground, signal. The lower
    /// ground pour is `height` mm of the board's 80.
    fn pair_between_planes(net: &str, height: f64) -> Line {
        let mut board = bare();
        board.copper_layers = ["F.Cu", "In1.Cu", "In2.Cu", "In3.Cu", "In4.Cu", "B.Cu"]
            .map(String::from)
            .to_vec();
        let middle = Point::new(50.0, 40.0);
        board
            .shapes
            .push(zone("GND", "In1.Cu", middle, 100.0, 80.0));
        board
            .shapes
            .push(zone(net, "In4.Cu", middle, 100.0, height));
        line(&run(&board, &spec_only()), "stackup").clone()
    }

    #[test]
    fn a_signal_pair_between_solid_planes_only_warns() {
        // The usual board of six layers has a supply on the fifth one.
        for net in ["GND", "+3V3"] {
            let found = pair_between_planes(net, 80.0);
            assert_eq!(found.status, TestStatus::Warning, "{:?}", found.details);
            assert_eq!(
                found.texts(),
                ["In2.Cu and In3.Cu are adjacent signal layers between the planes on In1.Cu and In4.Cu; route them at right angles"]
            );
        }
        // A pour over half the board.
        let found = pair_between_planes("GND", 40.0);
        assert_eq!(found.status, TestStatus::Failed, "{:?}", found.details);
        assert_eq!(
            found.texts(),
            ["In2.Cu and In3.Cu are adjacent signal layers"]
        );
    }

    #[test]
    fn small_pours_of_several_nets_are_no_plane_together() {
        let status = |shares: &[(&str, f64)]| {
            let mut board = bare();
            board.copper_layers = four_layers();
            let mut from = 0.0;
            for (net, share) in shares {
                let width = share * 100.0;
                let at = Point::new(from + width / 2.0, 40.0);
                board.shapes.push(zone(net, "In2.Cu", at, width, 80.0));
                from += width;
            }
            let front = Point::new(50.0, 40.0);
            board.shapes.push(zone("GND", "In1.Cu", front, 100.0, 80.0));
            board.shapes.retain(|own| own.layer != "B.Cu");
            line(&run(&board, &spec_only()), "stackup").status
        };
        assert_eq!(status(&[("GND", 0.26)]), TestStatus::Passed);
        let two = [("GND", 0.13), ("+3V3", 0.13)];
        assert_eq!(status(&two), TestStatus::Failed);
        // A plane that is split between supplies is one all the same.
        let split = ["+5V", "+3V3", "+1V8", "+1V2"].map(|net| (net, 0.2));
        assert_eq!(status(&split), TestStatus::Passed);
    }
}

//! Every signal layer next to a plane: no two adjacent signal layers.

use serde::Deserialize;
use serde_json::{json, Value};

use super::model::Model;
use super::nets::{is_ground, is_power};
use super::{finish, object_schema, pass};
use crate::ports::TestStatus;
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
    let Some(area) = model.board_area().filter(|area| *area > 1e-6) else {
        return pass(NAME, "no board outline");
    };
    let plane: Vec<bool> = model
        .board
        .copper_layers
        .iter()
        .map(|layer| {
            let filled: f64 = model
                .zones
                .iter()
                .filter(|zone| {
                    zone.layer == *layer && (is_ground(&zone.net) || is_power(&zone.net))
                })
                .map(|zone| zone.area)
                .sum();
            filled / area + 1e-9 >= settings.min_plane_fill
        })
        .collect();
    let mut findings = Vec::new();
    for index in 0..plane.len().saturating_sub(1) {
        if !plane[index] && !plane[index + 1] {
            findings.push((
                TestStatus::Failed,
                format!(
                    "{} and {} are adjacent signal layers",
                    model.board.copper_layers[index],
                    model.board.copper_layers[index + 1]
                ),
            ));
        }
    }
    finish(NAME, findings)
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use crate::ports::TestStatus;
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
            found.details,
            vec!["F.Cu and In1.Cu are adjacent signal layers"]
        );
    }
}

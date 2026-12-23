//! First cavity resonances of the board between two neighbouring planes.
//! Informational.

use serde::Deserialize;
use serde_json::{json, Value};

use super::model::Model;
use super::{finish, object_schema, pass};
use crate::ports::{Finding, TestStatus};
use crate::validate::validator::Line;

/// A layer at least this full of ground or power pour is a plane.
const PLANE_FILL: f64 = 0.25;
/// FR-4, when neither the settings nor the stackup say.
const EPSILON_R: f64 = 4.4;

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Settings {
    /// Omitted: from the board's stackup.
    epsilon_r: Option<f64>,
}

pub(super) fn schema() -> Value {
    object_schema(json!({ "epsilonR": { "type": "number", "exclusiveMinimum": 0 } }))
}

pub(super) fn run(model: &Model<'_>, settings: &Settings) -> Line {
    const NAME: &str = "cavity-resonance";
    let Some(outline) = model.outline else {
        return pass(NAME, "no board outline");
    };
    let length = outline.width().max(1e-6);
    let width = outline.height().max(1e-6);
    if settings.epsilon_r.is_some_and(|epsilon_r| epsilon_r <= 0.0) {
        return finish(
            NAME,
            vec![Finding::new(
                TestStatus::Failed,
                "epsilonR must be positive",
            )],
        );
    }
    let layers = &model.board.copper_layers;
    let planes = model.planes(PLANE_FILL);
    let details: Vec<String> = (1..layers.len())
        .filter(|below| planes[below - 1] && planes[*below])
        .map(|below| {
            let epsilon_r = settings
                .epsilon_r
                .or_else(|| model.facts.dielectrics.get(below - 1)?.epsilon_r)
                .unwrap_or(EPSILON_R);
            let mhz = |m, n| cavity_mhz(m, n, length, width, epsilon_r);
            format!(
                "{} and {}: f10 {:.1} MHz, f01 {:.1} MHz, f11 {:.1} MHz",
                layers[below - 1],
                layers[below],
                mhz(1.0, 0.0),
                mhz(0.0, 1.0),
                mhz(1.0, 1.0)
            )
        })
        .collect();
    if details.is_empty() {
        return pass(NAME, "no two neighbouring planes");
    }
    Line::passed(NAME, details)
}

fn cavity_mhz(m: f64, n: f64, length_mm: f64, width_mm: f64, epsilon_r: f64) -> f64 {
    let length_m = length_mm / 1000.0;
    let width_m = width_mm / 1000.0;
    let hz = 299_792_458.0 / (2.0 * epsilon_r.sqrt())
        * ((m / length_m).powi(2) + (n / width_m).powi(2)).sqrt();
    hz / 1e6
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use pcbcraft_domain::geometry::Point;

    #[test]
    fn neighbouring_planes_resonate_with_the_permittivity_of_the_stackup() {
        let mut board = bare();
        board
            .shapes
            .push(zone("+3V3", "F.Cu", Point::new(50.0, 40.0), 98.0, 78.0));
        let lines = run(&board, &spec_only());
        assert_eq!(
            line(&lines, "cavity-resonance").texts(),
            vec!["F.Cu and B.Cu: f10 714.6 MHz, f01 893.3 MHz, f11 1143.9 MHz"]
        );
        let lines = run_with_facts(&board, &stackup(&[1.5]), &spec_only());
        assert_eq!(
            line(&lines, "cavity-resonance").texts(),
            vec!["F.Cu and B.Cu: f10 749.5 MHz, f01 936.9 MHz, f11 1199.8 MHz"]
        );
    }
}

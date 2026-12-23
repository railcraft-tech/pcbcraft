//! On boards with ground on two or more layers, no ground copper farther than
//! λ/20 from a ground via or a plated ground pad.

use std::collections::BTreeSet;

use pcbcraft_domain::geometry::Point;
use serde::Deserialize;
use serde_json::{json, Value};

use super::model::Model;
use super::nets::is_ground;
use super::{finish, lambda_mm, object_schema, pass};
use crate::ports::{Finding, TestStatus};
use crate::validate::spatial::PointGrid;
use crate::validate::validator::Line;

/// Sample pitch over each ground pour.
const STEP_MM: f64 = 2.0;

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Settings {
    #[serde(rename = "frequencyMHz", alias = "frequencyMhz")]
    frequency_mhz: f64,
    epsilon_r: f64,
    spacing_factor: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            frequency_mhz: 500.0,
            epsilon_r: 4.4,
            spacing_factor: 1.0,
        }
    }
}

pub(super) fn schema() -> Value {
    object_schema(json!({
        "frequencyMHz": { "type": "number", "exclusiveMinimum": 0 },
        "epsilonR": { "type": "number", "exclusiveMinimum": 0 },
        "spacingFactor": { "type": "number", "exclusiveMinimum": 0 }
    }))
}

pub(super) fn run(model: &Model<'_>, settings: &Settings) -> Line {
    const NAME: &str = "via-stitching";
    let Some(lambda) = lambda_mm(settings.frequency_mhz, settings.epsilon_r) else {
        return finish(
            NAME,
            vec![Finding::new(
                TestStatus::Failed,
                "frequencyMHz and epsilonR must be positive",
            )],
        );
    };
    let limit = settings.spacing_factor * lambda / 20.0;
    let layers: BTreeSet<&str> = model
        .zones
        .iter()
        .filter(|zone| is_ground(&zone.net))
        .map(|zone| zone.layer.as_str())
        .collect();
    if layers.len() == 1 {
        return pass(NAME, "ground is poured on one layer only");
    }
    let ground = model.ground_points(5.0);
    let Some(gap) = ground_pour_gap(model, &ground) else {
        return pass(NAME, "no ground zone");
    };
    if ground.is_empty() {
        return finish(
            NAME,
            vec![Finding::new(
                TestStatus::Warning,
                "no ground stitching vias",
            )],
        );
    }
    let (gap, at) = gap;
    if gap > limit + 1e-6 {
        finish(
            NAME,
            vec![Finding::new(
                TestStatus::Warning,
                format!(
                    "farthest ground copper, at {:.2},{:.2}, is {gap:.1} mm from a ground via, above {limit:.1} mm at {:.0} MHz",
                    at.x,
                    at.y,
                    settings.frequency_mhz
                ),
            )
            .at(at)
            .measured(gap, limit, "mm")],
        )
    } else {
        pass(
            NAME,
            &format!("farthest ground copper is {gap:.1} mm from a ground via"),
        )
    }
}

/// The ground copper farthest from a ground via: the distance and the point.
/// Each sample row is answered by one scanline over the pour's boundary. `None`
/// when no sample lands inside a ground pour.
fn ground_pour_gap(model: &Model<'_>, vias: &PointGrid) -> Option<(f64, Point)> {
    let mut worst: (f64, Point) = (0.0, Point::new(0.0, 0.0));
    let mut any = false;
    for pour in model.zones.iter().filter(|zone| is_ground(&zone.net)) {
        let segments = pour.segments();
        if segments.is_empty() {
            continue;
        }
        let window = segments.window();
        let mut y = window.y_min;
        while y <= window.y_max + 1e-6 {
            let crossings = segments.crossings(y);
            let mut passed = 0;
            let mut x = window.x_min;
            while x <= window.x_max + 1e-6 {
                while passed < crossings.len() && crossings[passed] <= x {
                    passed += 1;
                }
                if passed % 2 == 1 {
                    any = true;
                    let nearest = vias.nearest(Point::new(x, y)).unwrap_or(f64::MAX);
                    if nearest > worst.0 {
                        worst = (nearest, Point::new(x, y));
                    }
                }
                x += STEP_MM;
            }
            y += STEP_MM;
        }
    }
    any.then_some(worst)
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use crate::ports::TestStatus;
    use pcbcraft_domain::geometry::Point;

    #[test]
    fn one_physical_via_copied_per_layer_does_not_fill_the_ground_pour() {
        let mut board = bare();
        board
            .shapes
            .push(zone("GND", "F.Cu", Point::new(50.0, 40.0), 100.0, 80.0));
        for _ in 0..4 {
            board.shapes.push(via("GND", Point::new(10.0, 10.0)));
        }
        let lines = run(&board, &spec_only());
        assert_eq!(line(&lines, "via-stitching").status, TestStatus::Warning);
    }

    #[test]
    fn the_farthest_sample_is_measured_inside_a_concave_pour_only() {
        let mut board = bare();
        board
            .shapes
            .retain(|shape| shape.source != pcbcraft_domain::geometry::Source::Zone);
        // An L-shaped pour; its notch would be the farthest point from the via.
        board.shapes.push(zone_outline(
            "GND",
            "B.Cu",
            pcbcraft_domain::geometry::polygon(&[
                Point::new(0.0, 0.0),
                Point::new(20.0, 0.0),
                Point::new(20.0, 4.0),
                Point::new(4.0, 4.0),
                Point::new(4.0, 20.0),
                Point::new(0.0, 20.0),
            ]),
        ));
        board
            .shapes
            .push(zone("GND", "F.Cu", Point::new(2.0, 2.0), 4.0, 4.0));
        board.shapes.push(via("GND", Point::new(0.0, 0.0)));
        let lines = run(&board, &spec_only());
        let found = line(&lines, "via-stitching");
        // The farthest samples inside are (18, 2) and (2, 18); a bounding-box
        // sample in the notch, (20, 20), would be 28.3 mm away.
        assert_eq!(found.status, TestStatus::Warning);
        assert!(found.texts()[0].contains(" 18.1 mm"), "{:?}", found.details);
    }

    #[test]
    fn ground_on_one_layer_has_nothing_to_stitch() {
        let lines = run(&bare(), &spec_only());
        let found = line(&lines, "via-stitching");
        assert_eq!(found.status, TestStatus::Passed, "{:?}", found.details);
    }
}

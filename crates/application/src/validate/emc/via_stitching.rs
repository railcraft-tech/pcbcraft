//! No ground copper farther than λ/20 from a ground via.

use pcbcraft_domain::geometry::Point;
use serde::Deserialize;
use serde_json::{json, Value};

use super::model::Model;
use super::nets::is_ground;
use super::{finish, lambda_mm, object_schema, pass};
use crate::ports::TestStatus;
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
            vec![(
                TestStatus::Failed,
                "frequencyMHz and epsilonR must be positive".into(),
            )],
        );
    };
    let limit = settings.spacing_factor * lambda / 20.0;
    let ground = PointGrid::new(
        model
            .vias
            .iter()
            .filter(|via| is_ground(&via.net))
            .map(|via| via.at),
        5.0,
    );
    let Some(gap) = ground_pour_gap(model, &ground) else {
        return pass(NAME, "no ground zone");
    };
    if ground.is_empty() {
        return finish(
            NAME,
            vec![(TestStatus::Warning, "no ground stitching vias".into())],
        );
    }
    let (gap, at) = gap;
    if gap > limit + 1e-6 {
        finish(
            NAME,
            vec![(
                TestStatus::Warning,
                format!(
                    "farthest ground copper, at {:.2},{:.2}, is {gap:.1} mm from a ground via, above {limit:.1} mm at {:.0} MHz",
                    at.x,
                    at.y,
                    settings.frequency_mhz
                ),
            )],
        )
    } else {
        pass(
            NAME,
            &format!("farthest ground copper is {gap:.1} mm from a ground via"),
        )
    }
}

/// Largest distance from a sample inside any ground pour to the nearest
/// ground via. Each sample row is answered by one scanline over the pour's
/// boundary. `None` when no sample lands inside a ground pour.
/// The ground copper farthest from a ground via: the distance and the point.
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
        board.shapes.push(via("GND", Point::new(0.0, 0.0)));
        let lines = run(&board, &spec_only());
        let found = line(&lines, "via-stitching");
        // The farthest samples inside are (18, 2) and (2, 18); a bounding-box
        // sample in the notch, (20, 20), would be 28.3 mm away.
        assert_eq!(found.status, TestStatus::Warning);
        assert!(found.details[0].contains(" 18.1 mm"), "{:?}", found.details);
    }
}

//! On boards with ground on two or more layers, no ground copper farther than
//! λ/20 from a ground via or a plated ground pad.

use std::collections::BTreeSet;
use std::f64::consts::SQRT_2;

use pcbcraft_domain::geometry::{Point, Window};
use serde::Deserialize;
use serde_json::{json, Value};

use super::model::Model;
use super::nets::is_ground;
use super::{finish, lambda_mm, object_schema, pass};
use crate::ports::{Finding, TestStatus};
use crate::validate::spatial::{PointGrid, Segments};
use crate::validate::validator::Line;

/// The first squares that each ground pour is divided into.
const STEP_MM: f64 = 2.0;
/// How exactly the farthest place is found, so that it does not depend on how the
/// board is turned.
const EXACT_MM: f64 = 0.01;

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
    match layers.len() {
        0 => return pass(NAME, "no ground zone"),
        1 => return pass(NAME, "ground is poured on one layer only"),
        _ => {}
    }
    let ground = model.ground_points(5.0);
    if ground.is_empty() {
        return finish(
            NAME,
            vec![Finding::new(
                TestStatus::Warning,
                "no ground stitching vias",
            )],
        );
    }
    let (gap, at) = farthest_copper(model, &ground);
    let mhz = settings.frequency_mhz;
    let line = if gap > limit + 1e-6 {
        finish(
            NAME,
            vec![Finding::new(
                TestStatus::Warning,
                format!(
                    "farthest ground copper, at {:.2},{:.2}, is {gap:.1} mm from a ground via, above {limit:.1} mm at {mhz:.0} MHz",
                    at.x, at.y,
                ),
            )
            .at(at)
            .measured(gap, limit, "mm")],
        )
    } else {
        pass(
            NAME,
            &format!(
                "farthest ground copper is {gap:.1} mm from a ground via, within {limit:.1} mm at {mhz:.0} MHz"
            ),
        )
    };
    Line {
        notes: radio_note(model, settings).into_iter().collect(),
        ..line
    }
}

/// What the highest band of the radios would ask for, when it lies above the
/// frequency that was judged.
fn radio_note(model: &Model<'_>, settings: &Settings) -> Option<String> {
    let radios = model.design.product.radio.iter();
    let radio = radios.max_by(|one, other| one.band.total_cmp(&other.band))?;
    let mhz = radio.band / 1e6;
    if mhz <= settings.frequency_mhz {
        return None;
    }
    let near = lambda_mm(mhz, settings.epsilon_r)? / 20.0;
    Some(format!(
        "{} sends at {mhz:.0} MHz, where a 20th of the wavelength is {near:.1} mm. That was not judged: it matters around the radio, its antenna, and the line between them, not on the whole board",
        radio.part
    ))
}

/// The ground copper farthest from a ground via: the distance and the point.
fn farthest_copper(model: &Model<'_>, vias: &PointGrid) -> (f64, Point) {
    let gap = |at: Point| vias.nearest(at).unwrap_or(f64::MAX);
    let mut worst = (0.0, Point::new(0.0, 0.0));
    let mut squares: Vec<(Point, &Segments)> = Vec::new();
    for pour in model.zones.iter().filter(|zone| is_ground(&zone.net)) {
        let segments = pour.segments();
        for (corner, _) in segments.all() {
            if gap(*corner) > worst.0 {
                worst = (gap(*corner), *corner);
            }
        }
        let own = middles(segments.window());
        squares.extend(own.map(|at| (at, segments)));
    }
    let mut half = STEP_MM / 2.0;
    while !squares.is_empty() && half > EXACT_MM / 4.0 {
        let mut measured = Vec::new();
        for (at, segments) in squares {
            let gap = gap(at);
            if gap > worst.0 && segments.contains(at) {
                worst = (gap, at);
            }
            measured.push((gap, at, segments));
        }
        // Nothing in a square is farther than its middle by more than this. So
        // only the squares that may hold a farther place are divided again.
        let reach = half * SQRT_2;
        half /= 2.0;
        let may_be_worse = |(gap, at, segments): &(f64, Point, &Segments)| {
            gap + reach > worst.0 + EXACT_MM
                && (segments.contains(*at) || segments.distance_within(*at, *at, reach).is_some())
        };
        let left = measured.into_iter().filter(may_be_worse);
        let quarters = left.flat_map(|(_, at, segments)| {
            let own = Window::square(at.x, at.y, 2.0 * half).corners();
            own.map(|at| (at, segments))
        });
        squares = quarters.collect();
    }
    worst
}

/// The middles of the squares that cover a window.
fn middles(window: Window) -> impl Iterator<Item = Point> {
    let steps = |low: f64, high: f64| {
        let count = ((high - low) / STEP_MM).ceil() as usize;
        (0..count).map(move |index| low + (index as f64 + 0.5) * STEP_MM)
    };
    steps(window.y_min, window.y_max)
        .flat_map(move |y| steps(window.x_min, window.x_max).map(move |x| Point::new(x, y)))
}

#[cfg(test)]
mod tests {
    use super::super::model::Design;
    use super::super::test_support::*;
    use crate::ports::TestStatus;
    use crate::product::Written;
    use pcbcraft_domain::geometry::{polygon, rotate_point, BoardGeometry, Point, Source};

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
        // The farthest corners are (20, 4) and (4, 20). In the notch, (20, 20)
        // would be 28.3 mm away.
        assert_eq!(found.status, TestStatus::Warning);
        assert!(found.texts()[0].contains(" 20.4 mm"), "{:?}", found.details);
    }

    #[test]
    fn ground_on_one_layer_has_nothing_to_stitch() {
        let lines = run(&bare(), &spec_only());
        let found = line(&lines, "via-stitching");
        assert_eq!(found.status, TestStatus::Passed, "{:?}", found.details);
    }

    /// What is said of a pour on both sides with these vias, all of it turned.
    fn turned(corners: &[(f64, f64)], vias: &[(f64, f64)], degrees: f64) -> Vec<String> {
        let middle = Point::new(50.0, 40.0);
        let turn = |(x, y): &(f64, f64)| rotate_point(Point::new(*x, *y), middle, degrees);
        let mut board = bare();
        board.shapes.retain(|shape| shape.source != Source::Zone);
        let outline = polygon(&corners.iter().map(turn).collect::<Vec<_>>());
        for layer in ["F.Cu", "B.Cu"] {
            board
                .shapes
                .push(zone_outline("GND", layer, outline.clone()));
        }
        for at in vias {
            board.shapes.push(via("GND", turn(at)));
        }
        let lines = run(&board, &spec_only());
        let texts = line(&lines, "via-stitching").texts().into_iter();
        // Without the place, which turns with the board.
        let told = |text: &str| text.split(" is ").last().unwrap().to_string();
        texts.map(told).collect()
    }

    #[test]
    fn a_board_that_is_turned_around_has_the_same_answer() {
        // The top corner is thinner than the first squares, and between the four
        // vias the farthest place is no corner.
        let shape = [
            (40.0, 30.0),
            (61.3, 30.0),
            (61.3, 46.0),
            (45.7, 46.0),
            (45.0, 53.1),
            (44.3, 46.0),
            (40.0, 46.0),
        ];
        for (vias, wanted) in [
            (vec![(41.0, 31.0), (60.3, 45.0)], "17.3 mm"),
            (
                vec![(40.0, 30.0), (61.3, 30.0), (61.3, 46.0), (45.0, 53.1)],
                "13.6 mm",
            ),
        ] {
            for degrees in [0.0, 30.0, 90.0, 137.0, 180.0] {
                let texts = turned(&shape, &vias, degrees);
                assert!(texts[0].starts_with(wanted), "{degrees}: {texts:?}");
            }
        }
    }

    #[test]
    fn the_line_says_for_which_frequency_it_was_judged() {
        let lines = run(&stitched(), &spec_only());
        let found = line(&lines, "via-stitching");
        assert_eq!(found.status, TestStatus::Passed);
        assert_eq!(
            found.texts(),
            ["farthest ground copper is 7.1 mm from a ground via, within 14.3 mm at 500 MHz"]
        );
        assert_eq!(found.notes, Vec::<String>::new());
    }

    #[test]
    fn a_radio_above_the_frequency_is_a_note_and_no_finding() {
        let radios = |settings: serde_json::Value| {
            let product = serde_json::json!({ "radio": [
                { "part": "U1", "band": "868MHz" },
                { "part": "U2", "band": "2450MHz" }
            ] });
            let written: Written = serde_json::from_value(product).unwrap();
            let design = Design {
                product: written.read().unwrap(),
                ..Design::default()
            };
            let spec = spec_with("via-stitching", settings);
            let lines = run_with_design(&stitched(), &design, &spec);
            let found = line(&lines, "via-stitching");
            (found.status, found.notes.join("; "))
        };
        let (status, note) = radios(serde_json::json!({}));
        assert_eq!(status, TestStatus::Passed);
        let said = "U2 sends at 2450 MHz, where a 20th of the wavelength is 2.9 mm";
        assert!(note.starts_with(said), "{note}");
        let judged = radios(serde_json::json!({ "frequencyMHz": 2450 }));
        assert_eq!(judged, (TestStatus::Warning, String::new()));
    }

    /// Ground on both sides, and a grid of vias of 10 mm.
    fn stitched() -> BoardGeometry {
        let mut board = quiet();
        let front = zone("GND", "F.Cu", Point::new(50.0, 40.0), 100.0, 80.0);
        board.shapes.push(front);
        board
    }
}

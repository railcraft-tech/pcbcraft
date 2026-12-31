//! First cavity resonances of the board between two neighbouring planes.
//! Informational.

use pcbcraft_domain::geometry::{smallest_rectangle, Strips};
use serde::Deserialize;
use serde_json::{json, Value};

use super::model::Model;
use super::nets::is_ground;
use super::{finish, object_schema, pass};
use crate::geometry::PLANE_FILL;
use crate::ports::{Finding, TestStatus};
use crate::validate::validator::Line;

/// FR-4, when neither the settings nor the stackup say.
const EPSILON_R: f64 = 4.4;
/// Height of the rows in which the common copper is measured.
const STEP_MM: f64 = 0.1;
/// Two planes that have less than this share of the board in common make no cavity.
const CAVITY_SHARE: f64 = 0.1;
/// The formula is for a rectangle, so below this share of one it says little.
const WELL_FILLED: f64 = 0.8;
/// Holes around vias and pins, up to so wide, are much shorter than the wave and
/// do not count as missing.
const HOLE_MM: f64 = 5.0;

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
    if model.outline.is_none() {
        return pass(NAME, "no board outline");
    }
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
    let neighbours: Vec<usize> = (1..layers.len())
        .filter(|below| planes[below - 1] && planes[*below])
        .collect();
    if neighbours.is_empty() {
        return pass(NAME, "no two neighbouring planes");
    }
    let details = neighbours.into_iter().map(|below| {
        let own = [below - 1, below].map(|index| layers[index].as_str());
        let [above, under] = own;
        let Some(cavity) = Cavity::between(model, own) else {
            return format!("{above} and {under} do not lie above each other, so there is no cavity");
        };
        let epsilon_r = settings
            .epsilon_r
            .or_else(|| model.facts.dielectrics.get(below - 1)?.epsilon_r)
            .unwrap_or(EPSILON_R);
        let [long, short] = cavity.sides;
        let mhz = |m, n| cavity_mhz(m, n, long, short, epsilon_r);
        let rough = match cavity.fill < WELL_FILLED {
            true => format!(
                " (rough, because the copper covers {:.0}% of that rectangle)",
                cavity.fill * 100.0
            ),
            false => String::new(),
        };
        format!(
            "{above} and {under}, {long:.0} x {short:.0} mm: f10 {:.1} MHz, f01 {:.1} MHz, f11 {:.1} MHz{rough}",
            mhz(1.0, 0.0),
            mhz(0.0, 1.0),
            mhz(1.0, 1.0)
        )
    });
    Line::passed(NAME, details.collect())
}

/// The largest area that two pours on neighbouring layers have in common.
struct Cavity {
    /// Of the smallest rectangle around it.
    sides: [f64; 2],
    /// How much of that rectangle it covers.
    fill: f64,
}

impl Cavity {
    fn between(model: &Model<'_>, layers: [&str; 2]) -> Option<Self> {
        let [above, below] = layers.map(|layer| {
            let is_plane = |net: &str| is_ground(net) || model.is_power(net);
            let pours = model.zones.iter();
            let pours = pours.filter(|zone| zone.layer == layer && is_plane(&zone.net));
            pours.collect::<Vec<_>>()
        });
        let pairs = above
            .iter()
            .flat_map(|one| below.iter().map(move |other| (one, other)));
        // They have no more in common than the smaller one has, so after the first
        // few no other pair can have more.
        let pairs = pairs.map(|(one, other)| (one.area.min(other.area), one, other));
        let mut pairs: Vec<_> = pairs.collect();
        pairs.sort_by(|one, other| other.0.total_cmp(&one.0));
        let mut largest = Strips::of(&[], STEP_MM);
        for (most, one, other) in pairs {
            if largest.area() >= most {
                break;
            }
            let own = Strips::of(&[&[one.outline], &[other.outline]], STEP_MM);
            if own.area() > largest.area() {
                largest = own;
            }
        }
        if largest.area() < CAVITY_SHARE * model.board_area()? {
            return None;
        }
        let [long, short] = smallest_rectangle(&largest.ends());
        Some(Self {
            sides: [long, short],
            fill: largest.area_over_gaps(HOLE_MM) / (long * short),
        })
    }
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
    use pcbcraft_domain::geometry::{polygon, rectangle, rotate_point, BoardGeometry, Point};

    /// A supply on the front over ground on the back, all of it turned.
    fn planes(supply: &[(f64, f64)], ground: &[(f64, f64)], degrees: f64) -> BoardGeometry {
        let turned = |corners: &[(f64, f64)]| {
            let corners = corners.iter().map(|(x, y)| Point::new(*x, *y));
            let turn = |at| rotate_point(at, Point::new(50.0, 40.0), degrees);
            polygon(&corners.map(turn).collect::<Vec<_>>())
        };
        let mut board = bare();
        board.shapes = vec![
            edge_outline(turned(&BOARD)),
            zone_outline("+3V3", "F.Cu", turned(supply)),
            zone_outline("GND", "B.Cu", turned(ground)),
        ];
        board
    }

    const BOARD: [(f64, f64); 4] = [(0.0, 0.0), (100.0, 0.0), (100.0, 80.0), (0.0, 80.0)];

    fn told(board: &BoardGeometry) -> String {
        let lines = run(board, &spec_only());
        line(&lines, "cavity-resonance").texts().join("; ")
    }

    #[test]
    fn neighbouring_planes_resonate_with_the_permittivity_of_the_stackup() {
        let mut board = bare();
        board
            .shapes
            .push(zone("+3V3", "F.Cu", Point::new(50.0, 40.0), 98.0, 78.0));
        let told = |facts| {
            let lines = run_with_facts(&board, &facts, &spec_only());
            line(&lines, "cavity-resonance").texts().join("; ")
        };
        assert_eq!(
            told(Default::default()),
            "F.Cu and B.Cu, 98 x 78 mm: f10 729.2 MHz, f01 916.2 MHz, f11 1170.9 MHz"
        );
        assert_eq!(
            told(stackup(&[1.5])),
            "F.Cu and B.Cu, 98 x 78 mm: f10 764.8 MHz, f01 960.9 MHz, f11 1228.1 MHz"
        );
    }

    #[test]
    fn planes_beside_each_other_have_no_cavity() {
        let half = |from: f64| {
            [
                (from, 0.0),
                (from + 45.0, 0.0),
                (from + 45.0, 80.0),
                (from, 80.0),
            ]
        };
        assert_eq!(
            told(&planes(&half(0.0), &half(50.0), 0.0)),
            "F.Cu and B.Cu do not lie above each other, so there is no cavity"
        );
        // What they have in common is 40 mm wide, and not 100.
        let wide = [(5.0, 0.0), (100.0, 0.0), (100.0, 80.0), (5.0, 80.0)];
        let told = told(&planes(&half(0.0), &wide, 0.0));
        assert!(
            told.starts_with("F.Cu and B.Cu, 80 x 40 mm: f10 893.3 MHz"),
            "{told}"
        );
    }

    #[test]
    fn a_turned_board_resonates_as_the_same_board_that_is_not_turned() {
        for degrees in [0.0, 30.0, 90.0, 211.0] {
            let told = told(&planes(&BOARD, &BOARD, degrees));
            let mhz = told.split(' ').nth(8).unwrap().parse::<f64>().unwrap();
            assert!((mhz - 714.6).abs() < 3.0, "{degrees}: {told}");
            assert!(!told.contains("rough"), "{told}");
        }
    }

    #[test]
    fn a_plane_that_is_no_rectangle_gives_rough_numbers_and_one_with_holes_does_not() {
        let bent = [
            (0.0, 0.0),
            (100.0, 0.0),
            (100.0, 30.0),
            (30.0, 30.0),
            (30.0, 80.0),
            (0.0, 80.0),
        ];
        let said = told(&planes(&bent, &BOARD, 0.0));
        let rough = "(rough, because the copper covers 56% of that rectangle)";
        assert!(said.ends_with(rough), "{said}");

        // One line around ten columns of holes, as KiCad cuts them into a pour.
        let mut comb = vec![Point::new(0.0, 0.0)];
        for column in 0..10 {
            let x = 5.0 + 10.0 * column as f64;
            let corners = [(x, 0.0), (x, 79.0), (x + 4.0, 79.0), (x + 4.0, 0.0)];
            comb.extend(corners.map(|(x, y)| Point::new(x, y)));
        }
        comb.extend([(100.0, 0.0), (100.0, 80.0), (0.0, 80.0)].map(|(x, y)| Point::new(x, y)));
        let mut board = planes(&BOARD, &BOARD, 0.0);
        board.shapes[1] = zone_outline("+3V3", "F.Cu", polygon(&comb));
        board.shapes[0] = edge_outline(rectangle(Point::new(50.0, 40.0), 100.0, 80.0));
        let said = told(&board);
        assert!(!said.contains("rough"), "{said}");
    }
}

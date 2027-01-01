//! Where a via would nearly fit, and what is in the way there: the answer to
//! "why is there no place for a via?".

use pcbcraft_domain::geometry::{
    distance, BoardGeometry, ClearanceRules, GeometryError, Point, Source,
};
use serde_json::{json, Value};

use super::check::{close, in_the_way, reach, Measure, Owners, Placed};
use super::draft::point_json;
use super::dump::round_mm;
use super::free::places_around;

/// Rows and columns that are tried at most from the middle to the side. All
/// that is wrong with a place is measured, which takes longer than to say no.
const SIDE: f64 = 25.0;
/// What is missing counts more than how far away the place is: a millimetre
/// farther is worth as much as this.
const FARTHER: f64 = 0.02;

/// A place that breaks some rules.
struct Almost {
    at: Point,
    away: f64,
    missing: f64,
    broken: Vec<Measure>,
}

impl Almost {
    fn price(&self) -> f64 {
        self.missing + self.away * FARTHER
    }

    fn json(self, board: &BoardGeometry, via: &mut Placed<'_>) -> Value {
        via.move_via(self.at);
        json!({
            "at": point_json(self.at),
            "distanceMm": round_mm(self.away),
            "missingMm": round_mm(self.missing),
            "inTheWay": in_the_way(board, via, self.broken, Owners::default()),
        })
    }
}

/// The `count` places around a point at which least is missing for the via.
/// Places that a rule closes altogether, or that lie outside of the board, are
/// not nearly free. `around_all` is what may be in the way of any of them.
pub(super) fn almost_json(
    board: &BoardGeometry,
    rules: &ClearanceRules,
    (around, radius, step): (Point, f64, f64),
    mut via: Placed<'_>,
    around_all: &[usize],
    count: usize,
) -> Result<Vec<Value>, GeometryError> {
    let apart = via.window().width();
    let reach = reach(board, rules);
    let mut found: Vec<Almost> = Vec::new();
    for at in places_around(around, radius, step.max(radius / SIDE))? {
        via.move_via(at);
        let window = via.window();
        let among = around_all.iter().copied();
        let among: Vec<usize> = among
            .filter(|&own| close(board, own, window, reach))
            .collect();
        let mut measures = via.measures(board, &among, rules, Owners::default());
        measures.extend(via.bad_joints(board, &among, rules, Owners::default()));
        measures.retain(Measure::broken);
        let is_hopeless = |own: &Measure| match own.other.map(|index| &board.shapes[index]) {
            Some(other) => other.source == Source::Edge && own.gap <= 0.0,
            None => true,
        };
        if measures.is_empty() || measures.iter().any(is_hopeless) {
            continue;
        }
        let missing = measures.iter().map(|own| via.missing(board, own));
        found.push(Almost {
            at,
            away: distance(at, around),
            missing: missing.fold(0.0, f64::max),
            broken: measures,
        });
    }
    found.sort_by(|one, other| one.price().total_cmp(&other.price()));
    let mut chosen: Vec<Almost> = Vec::new();
    for own in found {
        if chosen.len() == count {
            break;
        }
        // Two answers closer than the via itself would be the same answer.
        if chosen.iter().all(|have| distance(have.at, own.at) >= apart) {
            chosen.push(own);
        }
    }
    let told = chosen.into_iter().map(|own| own.json(board, &mut via));
    Ok(told.collect())
}

#[cfg(test)]
mod tests {
    use pcbcraft_domain::geometry::stadium;

    use super::super::check::tests::{board, rules, shape};
    use super::super::check::{check_json, Candidate};
    use super::super::dump::point_from_json;
    use super::super::free::{free_json, Fit, FreeOptions};
    use super::*;

    /// The board with tracks of SCL on both sides of SDA, 1.1 mm beside it.
    fn three_tracks() -> BoardGeometry {
        let mut board = board();
        for y in [-1.1, 1.1] {
            let scl = stadium(Point::new(-9.0, y), Point::new(9.0, y), 0.25);
            let scl = shape(Source::Track, "F.Cu", Some("SCL"), scl);
            board.shapes.push(scl);
        }
        board
    }

    fn via_of_gnd() -> Fit {
        Fit::Via {
            net: "GND".into(),
            diameter: None,
            drill: None,
        }
    }

    /// The answer for a via of GND between SDA and a track of SCL beside it, up
    /// to `radius` around the middle between them.
    fn between_tracks(radius: f64, almost: Option<usize>) -> Value {
        let options = FreeOptions {
            radius,
            step: 0.1,
            count: 3,
            almost,
        };
        let middle = Point::new(0.0, 0.55);
        free_json(&three_tracks(), &rules(), middle, &via_of_gnd(), &options).unwrap()
    }

    #[test]
    fn a_nearly_free_place_names_all_that_a_check_of_it_finds() {
        let board = three_tracks();
        let options = FreeOptions {
            radius: 1.2,
            step: 0.1,
            count: 3,
            almost: Some(9),
        };
        let middle = Point::new(0.0, 0.0);
        let found = free_json(&board, &rules(), middle, &via_of_gnd(), &options).unwrap();
        let places = found["almost"].as_array().unwrap();
        assert!(places
            .iter()
            .any(|place| place["at"][1].as_f64() < Some(0.0)));
        for place in places {
            let via = Candidate::Via {
                at: point_from_json(&place["at"]).unwrap(),
                diameter: None,
                drill: None,
            };
            let check = check_json(&board, &rules(), "GND", &via).unwrap();
            let nets = |list: &Value| {
                let objects = list.as_array().unwrap().iter();
                let mut nets: Vec<_> = objects.map(|own| own["net"].to_string()).collect();
                nets.sort();
                nets
            };
            assert_eq!(
                nets(&place["inTheWay"]),
                nets(&check["violations"]),
                "{place}"
            );
        }
    }

    #[test]
    fn where_nothing_is_free_the_answer_names_what_is_in_the_way() {
        let found = between_tracks(0.5, None);
        assert_eq!(found["free"], json!([]));
        let best = &found["almost"][0];
        // 0.85 mm between the tracks for a via of 0.6 mm with 0.2 mm on each side.
        assert_eq!(best["at"], json!([0.0, 0.55]), "{found}");
        assert_eq!(best["missingMm"], 0.075);
        let in_the_way = best["inTheWay"].as_array().unwrap();
        let mut nets: Vec<_> = in_the_way.iter().map(|own| &own["net"]).collect();
        nets.sort_by_key(|net| net.to_string());
        assert_eq!(nets, ["SCL", "SDA"]);
        assert!(in_the_way.iter().all(|own| own["missingMm"] == 0.075));
    }

    #[test]
    fn nearly_free_places_are_told_beside_free_ones_only_when_asked_for() {
        assert_eq!(between_tracks(3.0, None)["almost"], Value::Null);
        let found = between_tracks(3.0, Some(2));
        assert_eq!(found["free"].as_array().unwrap().len(), 3);
        assert_eq!(found["almost"].as_array().unwrap().len(), 2);
        let none = between_tracks(0.5, Some(0));
        assert_eq!(none["almost"], Value::Null);
    }

    #[test]
    fn what_lies_on_a_track_has_to_move_out_of_it_first() {
        let found = between_tracks(0.5, Some(9));
        let places = found["almost"].as_array().unwrap();
        for place in places {
            let at = place["at"][1].as_f64().unwrap();
            // From the middle of the nearer track: half of it, the clearance,
            // and half the via.
            let nearer = at.min(1.1 - at);
            let missing = place["missingMm"].as_f64().unwrap();
            assert!((missing - (0.625 - nearer)).abs() < 0.0011, "{place}");
        }
    }

    #[test]
    fn a_place_outside_of_the_board_is_not_nearly_free() {
        let options = FreeOptions {
            radius: 1.0,
            step: 0.1,
            count: 3,
            almost: None,
        };
        let corner = Point::new(10.5, 10.5);
        let found = free_json(&board(), &rules(), corner, &via_of_gnd(), &options).unwrap();
        for place in found["almost"].as_array().unwrap() {
            assert!(place["at"][0].as_f64().unwrap() < 10.0, "{found}");
        }
    }
}

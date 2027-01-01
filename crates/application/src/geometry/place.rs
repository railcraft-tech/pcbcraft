//! Where a part of the board fits with its own pads, their nets, and its
//! courtyard. The check is the one of a move, so a place that is found here is
//! one that [`Draft::move_part`] takes.

use pcbcraft_domain::geometry::{
    distance, footprint_motion, map_outline, occupied_window, GeometryError, Item, Placement,
    Point, Shape, Source,
};
use serde_json::{json, Value};

use super::check::{near as close_to, reach, Placed};
use super::custom::name_unread;
use super::draft::{point_json, side, Draft};
use super::dump::round_mm;
use super::free::{places_around, FreeOptions};

/// What is left out is as the part is now.
#[derive(Debug, Clone, PartialEq)]
pub struct PlaceOptions {
    pub near: Option<Point>,
    pub search: FreeOptions,
    /// In degrees. The first one that fits at a place is taken.
    pub rotations: Vec<f64>,
    pub back: Option<bool>,
}

impl Draft {
    /// The places nearest to a point where a part breaks no rule and lies on no
    /// other, with the draft as it is. Nothing is moved. When there is none,
    /// `violations` and `overlaps` are those at the point itself.
    pub fn find_place(
        &self,
        reference: &str,
        options: &PlaceOptions,
    ) -> Result<Value, GeometryError> {
        let now = self.footprint(reference)?.placement();
        let near = options.near.unwrap_or(now.at);
        let FreeOptions {
            radius,
            step,
            count,
            ..
        } = options.search;
        let rotations = match options.rotations.as_slice() {
            [] => vec![now.rotation],
            given => given.to_vec(),
        };
        if let Some(wrong) = rotations.iter().find(|own| !own.is_finite()) {
            return Err(GeometryError::BadLength(format!("rotation {wrong}")));
        }
        let back = options.back.unwrap_or(now.back);
        let around = self.with_yards(&[reference]);
        let mut trial = around.clone();
        let mut place = |at: Point, rotation: f64| {
            trial.place_part(reference, Placement { at, rotation, back });
            trial.clone()
        };
        let there = rotations.iter().map(|&rotation| {
            let there = place(near, rotation);
            Body::new(&there, reference, (near, radius))
        });
        let there: Vec<Body> = there.collect();
        let mut breaks = |at: Point, rotation: f64| place(at, rotation).check_part(reference);
        let apart = self.least_side(reference);
        let mut found: Vec<(Point, f64)> = Vec::new();
        for at in places_around(near, radius, step)? {
            if found.len() == count {
                break;
            }
            // Whoever moves it there gives these numbers.
            let at = Point::new(round_mm(at.x), round_mm(at.y));
            if found.iter().any(|have| distance(have.0, at) < apart) {
                continue;
            }
            let mut turned = rotations.iter().zip(&there);
            let fits = turned.find(|(rotation, body)| {
                body.may_fit(&around, at) && breaks(at, **rotation).violations.is_empty()
            });
            found.extend(fits.map(|(rotation, _)| (at, *rotation)));
        }
        let places = found.iter().map(|(at, rotation)| {
            json!({
                "at": point_json(*at),
                "rotation": round_mm(*rotation),
                "side": side(back),
                "distanceMm": round_mm(distance(*at, near)),
            })
        });
        let mut answer = json!({
            "unit": "mm",
            "ref": reference,
            "near": point_json(near),
            "radiusMm": radius,
            "stepMm": step,
            "places": places.collect::<Vec<_>>(),
        });
        if found.is_empty() {
            let mut there = self.clone();
            let rotation = rotations[0];
            let to = Placement {
                at: near,
                rotation,
                back,
            };
            there.place_part(reference, to);
            answer["violations"] = json!(there.check_part(reference).violations);
            answer["overlaps"] = json!(there.overlaps(reference));
        }
        let pads = self.part_shapes(reference);
        let pads = pads.filter(|shape| shape.source == Source::Pad);
        name_unread(&mut answer, self.rules(), pads.map(Item::of));
        Ok(answer)
    }

    /// The shorter side of a part. Two places closer than this would be the
    /// same answer.
    fn least_side(&self, reference: &str) -> f64 {
        let shapes = self.part_shapes(reference);
        let body = shapes.filter(|shape| shape.source != Source::Keepout);
        let window = occupied_window(&body.collect::<Vec<_>>());
        window.map_or(0.0, |window| window.width().min(window.height()))
    }
}

/// A part as it would lie at the middle of the search, to try quickly where
/// it cannot be. Most places are such.
struct Body<'a> {
    reference: &'a str,
    middle: Point,
    /// Its courtyards, pads, and holes. Only the courtyards when a custom rule
    /// asks for one of them or for an area, because on the draft the part is
    /// somewhere else.
    shapes: Vec<Shape>,
    /// What a rule may ask about at any of the places.
    among: Vec<usize>,
    reach: f64,
}

impl<'a> Body<'a> {
    fn new(there: &Draft, reference: &'a str, (middle, radius): (Point, f64)) -> Self {
        let shapes: Vec<&Shape> = there.part_shapes(reference).collect();
        let reach = reach(there.board(), there.rules());
        let window = occupied_window(&shapes);
        let among = window.map(|window| close_to(there.board(), window.grown(radius), reach));
        let mut rules = there.rules().custom.rules.iter();
        let by_place = rules.any(|rule| rule.condition.follows(reference));
        let counts = |shape: &&&Shape| match shape.source {
            Source::Courtyard => true,
            Source::Pad | Source::Hole => !by_place,
            _ => false,
        };
        let mut shapes: Vec<Shape> = shapes.iter().filter(counts).copied().cloned().collect();
        // They are the quickest to say no.
        shapes.sort_by_key(|shape| shape.source != Source::Courtyard);
        Self {
            reference,
            middle,
            shapes,
            among: among.unwrap_or_default(),
            reach,
        }
    }

    /// False only where the check of a move finds something too.
    fn may_fit(&self, draft: &Draft, at: Point) -> bool {
        let still = |at: Point| Placement {
            at,
            rotation: 0.0,
            back: false,
        };
        let motion = footprint_motion(still(self.middle), still(at));
        self.shapes.iter().all(|shape| {
            let outline = map_outline(&shape.occupied, motion);
            let moved = shape.with_outlines(outline, shape.clearance.clone());
            let clashes = draft.courtyards(self.reference, &[&moved], &self.among);
            let placed = Placed::of_shape(&moved);
            clashes.is_empty()
                && placed.is_none_or(|placed| {
                    placed.fits(draft.board(), &self.among, draft.rules(), self.reach)
                })
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::custom::tests::{least, with};
    use super::super::draft::tests::{at, draft, track};
    use super::super::draft::MoveTo;
    use super::*;
    use pcbcraft_domain::geometry::{ClearanceRules, Quantity};

    fn options(near: Option<Point>, radius: f64) -> PlaceOptions {
        PlaceOptions {
            near,
            search: FreeOptions {
                radius,
                step: 0.1,
                count: 3,
                almost: Some(0),
            },
            rotations: Vec::new(),
            back: None,
        }
    }

    fn moved(draft: &Draft, place: &Value) -> Value {
        let at = Point::new(
            place["at"][0].as_f64().unwrap(),
            place["at"][1].as_f64().unwrap(),
        );
        let to = MoveTo {
            at: Some(at),
            rotation: place["rotation"].as_f64(),
            ..MoveTo::default()
        };
        draft.clone().move_part("R2", to, false).unwrap()
    }

    #[test]
    fn a_place_that_is_found_is_one_that_a_move_takes() {
        let mut draft = draft();
        // The track along y = 0 is of SDA, so pad 1 of GND has to keep away.
        let near = at(0.0, 0.0);
        let found = draft.find_place("R2", &options(Some(near), 3.0)).unwrap();
        let places = found["places"].as_array().unwrap();
        assert_eq!(places.len(), 3, "{found}");
        for place in places {
            let answer = moved(&draft, place);
            assert_eq!(answer["ok"], true, "{place}: {answer}");
        }
        // Half the track, half the pad, and the clearance: 0.725 mm.
        assert_eq!(places[0]["distanceMm"], 0.8);
        // It is a question only, and it sees the draft.
        assert!(draft.is_empty());
        let wall = track(
            "F.Cu",
            &[(-8.0, places[0]["at"][1].as_f64().unwrap()), (8.0, 0.8)],
        );
        draft.add("VCC", &wall, true).unwrap();
        let again = draft.find_place("R2", &options(Some(near), 3.0)).unwrap();
        assert_ne!(again["places"][0], places[0]);
    }

    #[test]
    fn a_part_that_fits_nowhere_is_told_what_is_in_the_way() {
        let draft = draft();
        let near = Some(at(0.0, 0.0));
        let found = draft.find_place("R2", &options(near, 0.4)).unwrap();
        assert_eq!(found["places"], json!([]));
        let violation = &found["violations"][0];
        assert_eq!(violation["net"], "SDA", "{found}");
        assert_eq!(violation["ownPad"], "1");
        // Upright its pads are on both sides of the track.
        let upright = PlaceOptions {
            rotations: vec![0.0, 90.0],
            ..options(near, 0.4)
        };
        let found = draft.find_place("R2", &upright).unwrap();
        assert_eq!(found["places"][0]["rotation"], 90.0, "{found}");
        assert_eq!(moved(&draft, &found["places"][0])["ok"], true);
        assert!(draft.find_place("R9", &upright).is_err());
    }

    #[test]
    fn custom_rules_count_for_the_pads_too() {
        let mut draft = draft();
        let far = least(
            Quantity::Clearance,
            1.5,
            "A.NetName == 'SDA' && A.Type == 'Track'",
        );
        draft.rules = std::sync::Arc::new(with(ClearanceRules::clone(&draft.rules), vec![far]));
        let near = Some(at(0.0, 0.0));
        let found = draft.find_place("R2", &options(near, 3.0)).unwrap();
        // 0.125 of the track, 0.4 of the pad, and 1.5 between them.
        assert_eq!(found["places"][0]["distanceMm"], 2.1, "{found}");
    }
}

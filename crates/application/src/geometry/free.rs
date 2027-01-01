//! The nearest places to a point where a via or a part fits.

use pcbcraft_domain::geometry::{
    boundary_gap, contains, distance, filled_separation, outline_window, rectangle, window_gap,
    BoardGeometry, ClearanceRules, GeometryError, Point, Shape, Source, Window,
};
use serde_json::{json, Value};

use super::almost::almost_json;
use super::check::{near, place, reach, Candidate};
use super::custom::{forbidden_json, name_unread, Custom};
use super::draft::point_json;
use super::dump::round_mm;
use super::prints::prints_under;

/// What has to fit.
#[derive(Debug, Clone, PartialEq)]
pub enum Fit {
    Via {
        net: String,
        diameter: Option<f64>,
        drill: Option<f64>,
    },
    /// A courtyard of this size on one face. `ignore` names parts that will
    /// move away, such as the part itself.
    Part {
        width: f64,
        height: f64,
        back: bool,
        ignore: Vec<String>,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct FreeOptions {
    /// How far from the point to look.
    pub radius: f64,
    /// Distance between tried places.
    pub step: f64,
    /// Places returned at most.
    pub count: usize,
    /// Places for a via that are nearly free to return as well. Without a number
    /// there are some when nothing is free.
    pub almost: Option<usize>,
}

/// Places that are nearly free in an answer without a free one.
pub(super) const ALMOST: usize = 3;

/// Places tried at most, so a fine step over a large radius cannot run on.
const TRIES: f64 = 250_000.0;

/// A millimetre farther away is worth as much as so much more that is missing.
pub(super) const FARTHER: f64 = 0.02;

/// The first `count` of some places that fit. Two of them closer than `apart`
/// would be the same answer.
pub(super) fn pick<T>(
    places: impl IntoIterator<Item = T>,
    at: impl Fn(&T) -> Point,
    (apart, count): (f64, usize),
    mut fits: impl FnMut(&T) -> bool,
) -> Vec<T> {
    let mut found: Vec<T> = Vec::new();
    for place in places {
        if found.len() == count {
            break;
        }
        let is_known = found
            .iter()
            .any(|have| distance(at(have), at(&place)) < apart);
        if !is_known && fits(&place) {
            found.push(place);
        }
    }
    found
}

/// The places of a grid around a point, the nearest first.
pub(super) fn places_around(
    around: Point,
    radius: f64,
    step: f64,
) -> Result<Vec<Point>, GeometryError> {
    for (name, value) in [("radius", radius), ("step", step)] {
        if !value.is_finite() || value <= 0.0 {
            return Err(GeometryError::BadLength(format!("{name} {value}")));
        }
    }
    let side = (radius / step).floor();
    if (2.0 * side + 1.0).powi(2) > TRIES {
        return Err(GeometryError::BadLength(format!(
            "step {step} (too fine for a radius of {radius})"
        )));
    }
    let mut points = Vec::new();
    let side = side as i64;
    for row in -side..=side {
        for column in -side..=side {
            let point = Point::new(
                around.x + column as f64 * step,
                around.y + row as f64 * step,
            );
            if distance(point, around) <= radius {
                points.push(point);
            }
        }
    }
    points.sort_by(|left, right| distance(*left, around).total_cmp(&distance(*right, around)));
    Ok(points)
}

pub fn free_json(
    board: &BoardGeometry,
    rules: &ClearanceRules,
    around: Point,
    fit: &Fit,
    options: &FreeOptions,
) -> Result<Value, GeometryError> {
    let points = places_around(around, options.radius, options.step)?;
    let found: Vec<Point>;
    let mut told = json!({});
    // A part moves tracks and vias away, so they do not close a place. The
    // answer names them.
    let mut crossed: Option<Crossed<'_>> = None;
    match fit {
        Fit::Via {
            net,
            diameter,
            drill,
        } => {
            let via = Candidate::Via {
                at: around,
                diameter: *diameter,
                drill: *drill,
            };
            let (mut placed, sizes, _) = place(board, rules, net, &via)?;
            if let Some(small) = sizes.first() {
                return Err(GeometryError::BadLength(small.told()));
            }
            name_unread(&mut told, rules, [placed.item]);
            let banned = Custom::of(board, rules, &placed.item).ban_everywhere();
            let points = if banned.is_some() { Vec::new() } else { points };
            if banned.is_some() {
                told["forbidden"] = json!(forbidden_json(std::iter::empty(), banned.clone()));
            }
            let window = placed.window();
            let reach = reach(board, rules);
            let among = near(board, window.grown(options.radius), reach);
            let wanted = (window.width(), options.count);
            found = pick(
                points,
                |at| *at,
                wanted,
                |at| {
                    placed.move_via(*at);
                    placed.fits_well(board, &among, rules, reach)
                },
            );
            let usual = if found.is_empty() { ALMOST } else { 0 };
            let almost = options.almost.unwrap_or(usual);
            if almost > 0 && banned.is_none() {
                let where_to = (around, options.radius, options.step);
                let almost = almost_json(board, rules, where_to, placed, &among, almost)?;
                told["almost"] = json!(almost);
            }
        }
        Fit::Part {
            width,
            height,
            back,
            ignore,
        } => {
            for value in [width, height] {
                if !value.is_finite() || *value <= 0.0 {
                    return Err(GeometryError::BadLength(format!("size {value}")));
                }
            }
            for name in ignore {
                if !board.footprints.iter().any(|part| part.reference == *name) {
                    return Err(board.no_symbol(name));
                }
            }
            crossed = Some(Crossed {
                size: (*width, *height),
                back: *back,
                ignore,
            });
            let blockers: Vec<(&Shape, Window)> = board
                .shapes
                .iter()
                .filter(|shape| blocks_part(shape, *back))
                .filter(|shape| {
                    !shape
                        .reference
                        .as_ref()
                        .is_some_and(|reference| ignore.contains(reference))
                })
                .map(|shape| (shape, outline_window(&shape.occupied)))
                .collect();
            let wanted = (width.min(*height), options.count);
            found = pick(
                points,
                |at| *at,
                wanted,
                |at| {
                    let body = rectangle(*at, *width, *height);
                    let window = outline_window(&body);
                    blockers.iter().all(|(shape, bounds)| {
                        if shape.source == Source::Edge && shape.inset {
                            return contains(&shape.occupied, *at)
                                && boundary_gap(&body, &shape.occupied).distance > 1e-6;
                        }
                        window_gap(window, *bounds) > 1e-6
                            || filled_separation(&body, &shape.occupied).distance > 1e-6
                    })
                },
            );
        }
    }
    let places: Vec<Value> = found
        .iter()
        .map(|at| {
            let mut place = json!({
                "at": [round_mm(at.x), round_mm(at.y)],
                "distanceMm": round_mm(distance(*at, around))
            });
            if let Some(crossed) = &crossed {
                place["crosses"] = json!(crossed.at(board, *at));
                place["coversPrint"] = json!(crossed.prints_at(board, *at));
            }
            place
        })
        .collect();
    told["unit"] = json!("mm");
    told["near"] = point_json(around);
    told["radiusMm"] = json!(options.radius);
    told["stepMm"] = json!(options.step);
    told["free"] = json!(places);
    Ok(told)
}

/// A part whose place may have tracks, vias, and texts in it.
struct Crossed<'a> {
    size: (f64, f64),
    back: bool,
    ignore: &'a [String],
}

impl Crossed<'_> {
    /// The tracks on its face and the vias that a place for it has in it, once
    /// for each net.
    fn at(&self, board: &BoardGeometry, at: Point) -> Vec<Value> {
        let layer = if self.back { "B.Cu" } else { "F.Cu" };
        let body = rectangle(at, self.size.0, self.size.1);
        let among = near(board, outline_window(&body), 0.0);
        let shapes = among.into_iter().map(|index| &board.shapes[index]);
        let copper = shapes.filter(|shape| {
            matches!(shape.source, Source::Track | Source::Via)
                && shape.layer == layer
                && filled_separation(&body, &shape.occupied).distance <= 1e-6
        });
        let mut found: Vec<Value> = Vec::new();
        for shape in copper {
            let entry = json!({"source": shape.source.as_str(), "net": shape.net});
            if !found.contains(&entry) {
                found.push(entry);
            }
        }
        found
    }

    /// What is printed in a place for it. The part would hide it.
    fn prints_at(&self, board: &BoardGeometry, at: Point) -> Vec<Value> {
        let layer = if self.back { "B.CrtYd" } else { "F.CrtYd" };
        let body = rectangle(at, self.size.0, self.size.1);
        prints_under(board, [(layer, &body)], self.ignore)
    }
}

/// Courtyards on the same face, pads that reach it, holes, keepouts, and the
/// board edge. Tracks and vias do not block: they can be routed again.
fn blocks_part(shape: &Shape, back: bool) -> bool {
    let face = if back { "B." } else { "F." };
    match shape.source {
        Source::Edge | Source::Keepout => {
            shape.source == Source::Edge || (shape.blocks && shape.layer.starts_with(face))
        }
        Source::Hole => shape.reference.is_some(),
        Source::Courtyard | Source::Pad => shape.layer.starts_with(face),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::super::check::check_json;
    use super::super::check::tests::{board, rules, shape};
    use super::*;

    const OPTIONS: FreeOptions = FreeOptions {
        radius: 5.0,
        step: 0.1,
        count: 3,
        almost: None,
    };

    #[test]
    fn a_via_moves_off_the_track_to_the_nearest_legal_place() {
        let fit = Fit::Via {
            net: "GND".into(),
            diameter: None,
            drill: None,
        };
        let found = free_json(&board(), &rules(), Point::new(0.0, 0.0), &fit, &OPTIONS).unwrap();
        let first = &found["free"][0];
        // Half the track, the clearance, and half the via: 0.625 mm, on a 0.1 grid.
        assert_eq!(first["distanceMm"], 0.7, "{found}");
        assert_eq!(found["free"].as_array().unwrap().len(), 3);
    }

    #[test]
    fn a_free_place_is_not_one_where_a_via_only_just_meets_its_own_pad() {
        let strict = ClearanceRules {
            min_connection: 0.15,
            ..rules()
        };
        let fit = Fit::Via {
            net: "GND".into(),
            diameter: None,
            drill: None,
        };
        // Its rim is at the side of the pad.
        let beside = Point::new(5.8, 5.0);
        let near =
            |rules: &ClearanceRules| free_json(&board(), rules, beside, &fit, &OPTIONS).unwrap();
        assert_eq!(near(&rules())["free"][0]["distanceMm"], 0.0);
        let found = near(&strict);
        assert!(
            found["free"][0]["distanceMm"].as_f64().unwrap() > 0.0,
            "{found}"
        );
        for place in found["free"].as_array().unwrap() {
            let via = Candidate::Via {
                at: super::super::dump::point_from_json(&place["at"]).unwrap(),
                diameter: None,
                drill: None,
            };
            let answer = check_json(&board(), &strict, "GND", &via).unwrap();
            assert_eq!(answer["ok"], true, "{answer}");
        }
    }

    #[test]
    fn a_part_avoids_courtyards_of_its_own_face_only() {
        let mut board = board();
        let mut yard = shape(
            Source::Courtyard,
            "F.CrtYd",
            None,
            rectangle(Point::new(0.0, 0.0), 4.0, 2.0),
        );
        yard.reference = Some("U1".into());
        board.shapes.push(yard);
        board
            .footprints
            .push(pcbcraft_domain::geometry::FootprintName::named("U1", "X"));
        let part = |back: bool, ignore: Vec<String>| Fit::Part {
            width: 2.0,
            height: 1.0,
            back,
            ignore,
        };
        let nearest = |fit: Fit| {
            free_json(&board, &rules(), Point::new(0.0, 0.0), &fit, &OPTIONS).unwrap()["free"][0]
                ["distanceMm"]
                .as_f64()
                .unwrap()
        };
        assert!((nearest(part(false, vec![])) - 1.6).abs() < 1e-9);
        assert_eq!(nearest(part(true, vec![])), 0.0);
        // The track of SDA is on the front, and the answer says so.
        for (back, crosses) in [
            (true, json!([])),
            (false, json!([{"source": "track", "net": "SDA"}])),
        ] {
            let fit = part(back, vec!["U1".into()]);
            let found = free_json(&board, &rules(), Point::new(0.0, 0.0), &fit, &OPTIONS);
            assert_eq!(found.unwrap()["free"][0]["crosses"], crosses);
        }
        assert_eq!(nearest(part(false, vec!["U1".into()])), 0.0);
        let unknown = part(false, vec!["u1".into()]);
        assert!(free_json(&board, &rules(), Point::new(0.0, 0.0), &unknown, &OPTIONS).is_err());
    }

    #[test]
    fn a_step_too_fine_for_the_radius_is_refused() {
        let fit = Fit::Via {
            net: "GND".into(),
            diameter: None,
            drill: None,
        };
        let options = FreeOptions {
            step: 0.001,
            ..OPTIONS
        };
        assert!(free_json(&board(), &rules(), Point::new(0.0, 0.0), &fit, &options).is_err());
    }
}

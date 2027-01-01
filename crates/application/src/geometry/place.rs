//! Where a part of the board fits with its own pads, their nets, and its
//! courtyard. The check is the one of a move, so a place that is found here is
//! one that [`Draft::move_part`] takes, at least once the tracks are gone that
//! the answer names.

use std::collections::BTreeMap;

use pcbcraft_domain::geometry::{
    distance, footprint_motion, map_outline, occupied_window, outline_window, GeometryError, Item,
    Placement, Point, Shape, Source,
};
use serde_json::{json, Value};

use super::almost::{is_hopeless, SIDE};
use super::check::{close, missing, near as close_to, reach, Measure, Owners, Placed};
use super::custom::name_unread;
use super::draft::{point_json, side, Draft};
use super::dump::round_mm;
use super::free::{pick, places_around, FreeOptions, ALMOST, FARTHER};
use super::route::{RouteOptions, Ways};

/// So many times more places are looked at than asked for, when each is judged
/// by its ways to the nets.
const LOOKED_AT: usize = 4;

/// What is left out is as the part is now.
#[derive(Debug, Clone)]
pub struct PlaceOptions {
    pub near: Option<Point>,
    pub search: FreeOptions,
    /// In degrees. The first one that fits at a place is taken.
    pub rotations: Vec<f64>,
    pub back: Option<bool>,
    /// Tracks and vias close no place, unless they are held. The answer names
    /// those that have to go.
    pub over_tracks: bool,
    /// Say of each place whether tracks get from there to the nets of the part,
    /// when they are routed like this.
    pub ways: Option<RouteOptions>,
}

impl Draft {
    /// The places nearest to a point where a part breaks no rule and lies on no
    /// other, with the draft as it is. Nothing is moved. When there is none,
    /// `violations` and `overlaps` are those at the point itself, and `almost`
    /// has the places where least is missing.
    pub fn find_place(
        &self,
        reference: &str,
        options: &PlaceOptions,
    ) -> Result<Value, GeometryError> {
        let search = Search::new(self, reference, options)?;
        let FreeOptions {
            radius,
            step,
            count,
            almost,
        } = options.search;
        let places = places_around(search.near, radius, step)?;
        let mut told = Vec::new();
        for spot in search.found(&places) {
            told.push(search.told(&spot)?);
        }
        if options.over_tracks || options.ways.is_some() {
            told.sort_by(|one, other| one.price().total_cmp(&other.price()));
            told.truncate(count);
        }
        let is_empty = told.is_empty();
        let told = told.into_iter().map(|place| place.json);
        let mut answer = json!({
            "unit": "mm",
            "ref": reference,
            "near": point_json(search.near),
            "radiusMm": radius,
            "stepMm": step,
            "places": told.collect::<Vec<_>>(),
        });
        if is_empty {
            let there = search.there(self.clone(), search.near, search.rotations[0]);
            answer["violations"] = json!(there.check_part(reference).violations);
            answer["overlaps"] = json!(there.overlaps(reference));
            let places = places_around(search.near, radius, step.max(radius / SIDE))?;
            answer["almost"] = json!(search.almost(&places, almost.unwrap_or(ALMOST)));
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

    /// Whether a shape is of a track or via that somebody may take away.
    fn goes_away(&self, index: usize) -> bool {
        let is_routed = matches!(
            self.board().shapes[index].source,
            Source::Track | Source::Via | Source::Hole
        );
        is_routed
            && match self.base().copper_with(index) {
                Some(item) => item.hold.is_none(),
                None => self.owners(None).of(index).is_some(),
            }
    }
}

/// The search for the places of one part.
struct Search<'a> {
    draft: &'a Draft,
    /// The draft with a courtyard for each part that has none.
    around: Draft,
    reference: &'a str,
    near: Point,
    back: bool,
    rotations: Vec<f64>,
    /// The part at `near`, for each of the rotations.
    bodies: Vec<Body<'a>>,
    options: &'a PlaceOptions,
}

/// A place for the part, with one of the rotations.
struct Spot {
    at: Point,
    turned: usize,
}

/// A place as the answer has it.
struct Told {
    json: Value,
    away: f64,
    must_move: f64,
    /// Something that cannot be moved is in one of the ways.
    blocked: bool,
}

impl Told {
    /// What nobody can move comes last.
    fn price(&self) -> f64 {
        let blocked = if self.blocked { 1e6 } else { 0.0 };
        blocked + self.must_move + self.away * FARTHER
    }
}

impl<'a> Search<'a> {
    fn new(
        draft: &'a Draft,
        reference: &'a str,
        options: &'a PlaceOptions,
    ) -> Result<Self, GeometryError> {
        let now = draft.footprint(reference)?.placement();
        let rotations = match options.rotations.as_slice() {
            [] => vec![now.rotation],
            given => given.to_vec(),
        };
        if let Some(wrong) = rotations.iter().find(|own| !own.is_finite()) {
            return Err(GeometryError::BadLength(format!("rotation {wrong}")));
        }
        let mut search = Self {
            draft,
            around: draft.with_yards(&[reference]),
            reference,
            near: options.near.unwrap_or(now.at),
            back: options.back.unwrap_or(now.back),
            rotations,
            bodies: Vec::new(),
            options,
        };
        let bodies = search.rotations.iter().map(|&rotation| {
            let there = search.there(search.around.clone(), search.near, rotation);
            let goes = |index: usize| options.over_tracks && there.goes_away(index);
            let within = (search.near, options.search.radius);
            Body::new(&there, reference, within, &goes)
        });
        search.bodies = bodies.collect();
        Ok(search)
    }

    /// A draft with the part at a place.
    fn there(&self, mut draft: Draft, at: Point, rotation: f64) -> Draft {
        let back = self.back;
        draft.place_part(self.reference, Placement { at, rotation, back });
        draft
    }

    fn at_spot(&self, draft: &Draft, spot: &Spot) -> Draft {
        self.there(draft.clone(), spot.at, self.rotations[spot.turned])
    }

    /// Each place with each rotation, in the numbers of the answer: whoever moves
    /// the part there gives these.
    fn spots<'b>(&'b self, places: &'b [Point]) -> impl Iterator<Item = (Spot, &'b Body<'a>)> {
        let places = places.iter();
        places.flat_map(|at| {
            let at = Point::new(round_mm(at.x), round_mm(at.y));
            let bodies = self.bodies.iter().enumerate();
            bodies.map(move |(turned, body)| (Spot { at, turned }, body))
        })
    }

    /// The places that a move takes, the nearest first, or with least of the
    /// tracks and vias in the way.
    fn found(&self, places: &[Point]) -> Vec<Spot> {
        let open = self.spots(places);
        let open = open.filter(|(spot, body)| body.may_fit(&self.around, spot.at));
        let asked = self.options.search.count;
        let count = match self.options.ways {
            Some(_) => asked * LOOKED_AT,
            None => asked,
        };
        let wanted = (self.draft.least_side(self.reference), count);
        let fits = |spot: &Spot| {
            let there = self.at_spot(&self.around, spot);
            let stays = |other: Option<usize>| !self.may_go(&there, other);
            let check = there.check_part_with(self.reference, &stays);
            check.violations.is_empty()
        };
        if !self.options.over_tracks {
            return pick(open.map(|own| own.0), |spot| spot.at, wanted, fits);
        }
        let priced = open.map(|(spot, body)| {
            let short = body.short(&self.around, spot.at, &body.loose);
            let all: f64 = short.iter().map(|own| own.1).sum();
            (all + distance(spot.at, self.near) * FARTHER, spot)
        });
        pick(by_price(priced), |spot| spot.at, wanted, fits)
    }

    fn may_go(&self, there: &Draft, other: Option<usize>) -> bool {
        self.options.over_tracks && other.is_some_and(|index| there.goes_away(index))
    }

    fn told(&self, spot: &Spot) -> Result<Told, GeometryError> {
        let away = distance(spot.at, self.near);
        let mut json = json!({
            "at": point_json(spot.at),
            "rotation": round_mm(self.rotations[spot.turned]),
            "side": side(self.back),
            "distanceMm": round_mm(away),
        });
        let mut there = self.at_spot(self.draft, spot);
        let mut moves = Moves::default();
        if self.options.over_tracks {
            let goes = |other: Option<usize>| self.may_go(&there, other);
            let check = there.check_part_with(self.reference, &goes);
            moves.add(check.violations);
            json["crosses"] = json!(moves.0.values().collect::<Vec<_>>());
            there.lift_crossed(self.reference);
        }
        let mut blocked = false;
        if let Some(options) = &self.options.ways {
            let Ways {
                told,
                blocked: closed,
            } = there.ways_of(self.reference, options)?;
            let violations = told.iter().filter_map(|way| way["violations"].as_array());
            moves.add(violations.flatten().cloned());
            json["ways"] = json!(told);
            blocked = closed;
        }
        let must_move = moves.missing();
        if self.options.over_tracks || self.options.ways.is_some() {
            json["mustMoveMm"] = json!(round_mm(must_move));
        }
        Ok(Told {
            json,
            away,
            must_move,
            blocked,
        })
    }

    /// The places where least is missing, and what is in the way there.
    fn almost(&self, places: &[Point], count: usize) -> Vec<Value> {
        if count == 0 {
            return Vec::new();
        }
        let priced = self.spots(places).filter_map(|(spot, body)| {
            let short = body.short(&self.around, spot.at, &body.among);
            if short
                .iter()
                .any(|own| is_hopeless(self.around.board(), &own.0))
            {
                return None;
            }
            let most = short.iter().map(|own| own.1).fold(0.0, f64::max);
            Some((most + distance(spot.at, self.near) * FARTHER, spot))
        });
        let wanted = (self.draft.least_side(self.reference), count);
        let nearest = pick(by_price(priced), |spot| spot.at, wanted, |_| true);
        let told = nearest.iter().map(|spot| {
            let there = self.at_spot(&self.around, spot);
            let stays = |other: Option<usize>| !self.may_go(&there, other);
            let check = there.check_part_with(self.reference, &stays);
            let missing = check.violations.iter().filter_map(missing_of);
            json!({
                "at": point_json(spot.at),
                "rotation": round_mm(self.rotations[spot.turned]),
                "side": side(self.back),
                "distanceMm": round_mm(distance(spot.at, self.near)),
                "missingMm": round_mm(missing.fold(0.0, f64::max)),
                "inTheWay": check.violations,
            })
        });
        told.collect()
    }
}

fn by_price(spots: impl Iterator<Item = (f64, Spot)>) -> impl Iterator<Item = Spot> {
    let mut spots: Vec<(f64, Spot)> = spots.collect();
    spots.sort_by(|one, other| one.0.total_cmp(&other.0));
    spots.into_iter().map(|own| own.1)
}

fn missing_of(violation: &Value) -> Option<f64> {
    violation["missingMm"].as_f64()
}

/// What has to move, each thing once with the worst rule that it breaks.
#[derive(Default)]
struct Moves(BTreeMap<String, Value>);

impl Moves {
    fn add(&mut self, violations: impl IntoIterator<Item = Value>) {
        // Nothing that moves away helps against a rule without a distance.
        let violations = violations.into_iter();
        for violation in violations.filter(|own| missing_of(own).is_some()) {
            let names = ["id", "draft", "ref", "pad", "net"].map(|key| &violation[key]);
            let known = self.0.entry(json!(names).to_string()).or_default();
            if missing_of(known) < missing_of(&violation) {
                *known = violation;
            }
        }
    }

    fn missing(&self) -> f64 {
        self.0.values().filter_map(missing_of).sum()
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
    /// Tracks and vias there that may go.
    loose: Vec<usize>,
    reach: f64,
}

impl<'a> Body<'a> {
    fn new(
        there: &Draft,
        reference: &'a str,
        (middle, radius): (Point, f64),
        goes: &dyn Fn(usize) -> bool,
    ) -> Self {
        let shapes: Vec<&Shape> = there.part_shapes(reference).collect();
        let reach = reach(there.board(), there.rules());
        let window = occupied_window(&shapes);
        let all = window.map(|window| close_to(there.board(), window.grown(radius), reach));
        let all = all.unwrap_or_default().into_iter();
        let (loose, among) = all.partition(|&index| goes(index));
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
            among,
            loose,
            reach,
        }
    }

    /// Its shapes with the part at another place.
    fn moved(&self, at: Point) -> impl Iterator<Item = Shape> + '_ {
        let still = |at: Point| Placement {
            at,
            rotation: 0.0,
            back: false,
        };
        let motion = footprint_motion(still(self.middle), still(at));
        self.shapes.iter().map(move |shape| {
            let outline = map_outline(&shape.occupied, motion);
            shape.with_outlines(outline, shape.clearance.clone())
        })
    }

    /// False only where the check of a move finds something too.
    fn may_fit(&self, draft: &Draft, at: Point) -> bool {
        self.moved(at).all(|moved| {
            let clashes = draft.courtyards(self.reference, &[&moved], &self.among);
            let placed = Placed::of_shape(&moved);
            clashes.is_empty()
                && placed.is_none_or(|placed| {
                    placed.fits(draft.board(), &self.among, draft.rules(), self.reach)
                })
        })
    }

    /// The rules that it breaks at a place together with some of what is there,
    /// each with how much is missing.
    fn short(&self, draft: &Draft, at: Point, others: &[usize]) -> Vec<(Measure, f64)> {
        let board = draft.board();
        let mut short = Vec::new();
        for moved in self.moved(at) {
            let window = outline_window(&moved.occupied);
            let near = others.iter().copied();
            let near = near.filter(|&index| close(board, index, window, self.reach));
            let near: Vec<usize> = near.collect();
            let mut broken = draft.courtyards(self.reference, &[&moved], &near);
            if let Some(placed) = Placed::of_shape(&moved) {
                broken.extend(placed.measures(board, &near, draft.rules(), Owners::default()));
            }
            broken.retain(Measure::broken);
            short.extend(broken.into_iter().map(|measure| {
                let other = measure.other.map(|index| &board.shapes[index]);
                let missing = missing(&measure, other, [&moved.occupied].into_iter());
                (measure, missing)
            }));
        }
        short
    }
}

#[cfg(test)]
mod tests {
    use super::super::custom::tests::{least, with};
    use super::super::draft::tests::{at, draft, track};
    use super::super::draft::MoveTo;
    use super::*;
    use pcbcraft_domain::geometry::{BoardGeometry, ClearanceRules, Hold, Quantity};
    use std::sync::Arc;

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
            over_tracks: false,
            ways: None,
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
    fn tracks_close_no_place_when_they_may_go_and_are_named() {
        let draft = draft();
        let near = Some(at(0.0, 0.0));
        let over = PlaceOptions {
            over_tracks: true,
            ..options(near, 0.4)
        };
        let found = draft.find_place("R2", &over).unwrap();
        let place = &found["places"][0];
        let crossed = &place["crosses"][0];
        assert_eq!(crossed["net"], "SDA", "{found}");
        assert_eq!(crossed["missingMm"], place["mustMoveMm"]);
        // A free place is better than one with a track to move, also when it is
        // farther away.
        let wide = PlaceOptions {
            search: options(near, 3.0).search,
            ..over.clone()
        };
        let found = draft.find_place("R2", &wide).unwrap();
        let first = &found["places"][0];
        assert_eq!(
            (&first["crosses"], &first["mustMoveMm"]),
            (&json!([]), &json!(0.0))
        );
        assert_eq!(moved(&draft, first)["ok"], true);

        // A track that is locked stays, and is named where least is missing.
        let mut board = BoardGeometry::clone(draft.base());
        for item in &mut board.copper {
            item.hold = Some(Hold::Locked);
        }
        let locked = Draft::new(Arc::new(board), Arc::clone(&draft.rules));
        let found = locked.find_place("R2", &over).unwrap();
        assert_eq!(found["places"], json!([]), "{found}");
        let almost = PlaceOptions {
            search: FreeOptions {
                almost: Some(2),
                ..over.search
            },
            ..over
        };
        let found = locked.find_place("R2", &almost).unwrap();
        let nearest = &found["almost"][0];
        // 0.725 mm are needed, and the search goes 0.4 mm away.
        assert_eq!(nearest["inTheWay"][0]["net"], "SDA", "{found}");
        assert_eq!(nearest["missingMm"], nearest["inTheWay"][0]["missingMm"]);
        // On the track itself all of it is missing.
        let there = &found["violations"][0];
        assert_eq!(
            (&there["gapMm"], &there["missingMm"]),
            (&json!(0.0), &json!(0.725))
        );
        assert!(
            (0.3..0.4).contains(&nearest["missingMm"].as_f64().unwrap()),
            "{found}"
        );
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

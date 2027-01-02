//! Why a connection is not made: what the cheapest way through copper of others
//! would come too close to, by how much, and where a via would be out of the way.

use pcbcraft_domain::geometry::{GeometryError, Point};
use serde_json::{json, Value};

use super::super::check::{violations_with, Measure};
use super::super::draft::{point_json, Draft};
use super::super::dump::round_mm;
use super::super::free::{free_json, Fit, FreeOptions};
use super::super::pours::Group;
use super::engine::Wanted;
use super::field::grids;
use super::lay::Laid;
use super::pieces::{Movable, Piece, Stay};
use super::router::{Router, Worst};
use super::site::Site;
use super::sizes::Used;
use super::RouteOptions;

/// The share of the time that is kept to say what is in the way.
const WHY: f64 = 0.1;
/// Pads that a group in an answer names.
const NAMED: usize = 12;
/// Vias in one way that another place is looked for.
const MOVED: usize = 3;
/// So far from where it is, and in steps of so much.
const ASIDE_MM: (f64, f64) = (1.0, 0.05);

const NO_TIME: &str = "the time was over before the search for what is in the way; \
                       route of this net alone on the result says it";
pub(super) const NO_WAY: &str =
    "no way was found, not even one through copper of other nets: the edge of \
                      the board closes it in, or the layers and vias that this run may use";

/// Why a net is still open: the cheapest way through copper of others.
pub(super) struct Reason {
    pub laid: Laid,
    /// Its corners, or more points of it.
    pub way: Vec<Point>,
}

/// The cheapest way through copper of others, as an answer has it.
pub(super) struct Cheapest {
    /// All that is in the way is tracks and vias that can be moved.
    pub movable: bool,
    pub violations: Vec<Value>,
    pub ends: Value,
    pub reason: Reason,
}

/// What is left of the time for a search, so that some remains for the reasons.
pub(super) fn but_for_why(left: &(dyn Fn() -> f64 + Sync)) -> impl Fn() -> f64 + Sync + use<'_> {
    move || ((left() - WHY) / (1.0 - WHY)).max(0.0)
}

impl Draft {
    /// What is still to be connected of a net, and why it is not: the rules
    /// that the cheapest way through copper of others would break. That goes
    /// rather through tracks and vias than through what cannot be moved. `why`
    /// is asked before each of these ways, until it says no.
    pub(super) fn still_open(
        &self,
        own: &Wanted,
        options: &RouteOptions,
        why: &mut dyn FnMut() -> bool,
    ) -> Result<(Vec<Value>, Option<Reason>), GeometryError> {
        let groups = self.groups(&own.net);
        let Some(mut groups) = own.open(self, groups) else {
            return Ok((Vec::new(), None));
        };
        let ends = own.has_ends();
        if !ends {
            groups.sort_by_key(|group| std::cmp::Reverse(group.pads.len()));
        }
        let named = |group: &Group| -> Vec<String> {
            let pads = group.pads.iter().take(NAMED);
            pads.map(ToString::to_string).collect()
        };
        let starts = if ends { 0..1 } else { 1..groups.len() };
        let mut answers: Vec<Value> = starts
            .clone()
            .map(|index| json!({"pads": named(&groups[index]), "why": NO_TIME}))
            .collect();
        let mut job = self.job(
            vec![own.clone()],
            &RouteOptions {
                push: false,
                ..options.clone()
            },
        )?;
        let stay = Stay::of(options.keep.iter().cloned().collect(), None);
        job.movable = Movable::all_but(stay, self);
        let grid = grids(self.board(), &job.kit.pens).into_iter().next();
        let Some(grid) = grid else {
            return Ok((answers, None));
        };
        let mut router = None;
        let mut first = None;
        for (index, answer) in starts.zip(&mut answers) {
            if !why() {
                break;
            }
            let router =
                router.get_or_insert_with(|| Router::new(Site::new(self.copper(&job, grid))));
            let mut groups = groups.clone();
            groups.swap(0, index);
            let Some(found) = self.cheapest(router, &own.net, &groups) else {
                answer["why"] = json!(NO_WAY);
                continue;
            };
            let answer = answer.as_object_mut().expect("it was made above");
            answer.remove("why");
            answer.insert("movable".into(), json!(found.movable));
            answer.insert("violations".into(), json!(found.violations));
            answer.insert("ends".into(), found.ends);
            first.get_or_insert(found.reason);
        }
        Ok((answers, first))
    }

    /// The cheapest way from the first group of a net to any other, through
    /// copper of others where it has to.
    pub(super) fn cheapest(
        &self,
        router: &mut Router,
        net: &str,
        groups: &[Group],
    ) -> Option<Cheapest> {
        let (way, laid) = router.in_the_way(net, groups)?;
        let worst = router.worst(&laid);
        let pieces = worst.iter().map(|own| {
            let other = own.measure.other?;
            router.site.copper.piece_of(other)
        });
        let pieces: Vec<Option<Piece>> = pieces.collect();
        let scene = &router.site.copper.scene;
        let points = way.steps.iter().map(|(_, cell)| scene.grid().point(*cell));
        let ends = [way.steps.first(), way.steps.last()].into_iter().flatten();
        let ends = ends.map(|(layer, cell)| {
            let layer = scene.layers().nth(*layer).map(|layer| layer.1);
            json!({"at": point_json(scene.grid().point(*cell)), "layer": layer})
        });
        Some(Cheapest {
            // Without anything in the way nothing is there to be moved.
            movable: !pieces.is_empty() && pieces.iter().all(Option::is_some),
            violations: self.told(&worst, &pieces, &laid),
            ends: ends.collect(),
            reason: Reason {
                way: points.collect(),
                laid,
            },
        })
    }

    /// In an attempt, name the first rule that is broken as what stopped it.
    pub(super) fn refuse_first(&mut self, reason: Option<Reason>) {
        let mut laid = reason.into_iter().flat_map(|own| own.laid);
        let first = laid.find(|own| !own.1.is_empty());
        if let Some((piece, measures)) = first.filter(|_| self.in_attempt()) {
            self.refuse(&piece, &measures);
        }
    }

    /// What is in the way, each with how much is missing, and the vias with a
    /// place where they would not be.
    fn told(&self, worst: &[Worst], pieces: &[Option<Piece>], laid: &Laid) -> Vec<Value> {
        let vias = worst.iter().zip(pieces);
        let vias = vias.filter_map(|(own, piece)| {
            let via = piece.filter(|piece| self.is_a_via(*piece))?;
            Some((&own.measure, via))
        });
        let places = vias.take(MOVED);
        let places = places.filter_map(|(own, via)| Some((own, self.place_beside(via, laid)?)));
        let places: Vec<(&Measure, Value)> = places.collect();
        let measures = worst.iter().map(|own| own.measure.clone()).collect();
        let owners = self.owners(None);
        violations_with(self.board(), measures, owners, |measure, entry| {
            let own = worst.iter().find(|own| own.measure == *measure);
            if let Some(missing) = own.and_then(|own| own.missing) {
                entry["missingMm"] = json!(round_mm(missing));
            }
            if let Some((_, place)) = places.iter().find(|own| own.0 == measure) {
                entry["moveTo"] = place.clone();
            }
        })
    }

    /// The nearest legal place for a via with a way laid, and how far it is.
    fn place_beside(&self, via: Piece, way: &Laid) -> Option<Value> {
        let mut there = self.clone();
        for (piece, _) in way {
            there.put(piece.clone());
        }
        let (at, _) = there.ends_of(via).into_iter().next()?;
        let lifted = there.lift_piece(via)?;
        let mut used = Used::default();
        lifted.add_to(&mut used, &there);
        let (diameter, drill) = used.usual_via()?;
        let fit = Fit::Via {
            net: lifted.net,
            diameter: Some(diameter),
            drill: Some(drill),
        };
        let (radius, step) = ASIDE_MM;
        let options = FreeOptions {
            radius,
            step,
            count: 1,
            almost: Some(0),
        };
        let found = free_json(there.board(), &there.rules, at, &fit, &options).ok()?;
        found["free"].get(0).cloned()
    }
}

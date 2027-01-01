//! Better places for many parts at once. The plan is made here, `domain`
//! moves the pieces, and the check of a move has the last word.

mod site;

use std::collections::BTreeMap;

use pcbcraft_domain::geometry::arrange::{
    run, Connections, Cooling, End, Found, Layout, Link, Parts, Piece, Plan, Pose, Room, Spot,
    Stay, Sum, Term, Wish, Wishes,
};
use pcbcraft_domain::geometry::{
    outline_area, union_window, GeometryError, Locks, NetPattern, Shape, Source, Window,
};
use pcbcraft_domain::names::unknown;
use serde::Deserialize;
use serde_json::{json, Value};

use self::site::{middle, Part, Site};
use super::draft::{Draft, MoveTo, PadId};
use super::dump::round_mm;
use super::route::RouteEnd;

/// Several runs from the same layout, each with dice of its own. The number is
/// fixed, because the result depends on it.
const RUNS: u64 = 4;
/// The moves of one run for each part, and what they begin and end with.
const MOVES: usize = 24000;
const HOT: f64 = 2.0;
const COLD: f64 = 0.02;
/// A net whose pours cover this much of the board is connected everywhere, so
/// it does not matter where its pads are.
const PLANE: f64 = 0.5;
/// The price of a millimetre that a wish misses.
const WISH: f64 = 10.0;
/// The search wants pads this much closer than the wish says, so that none is
/// missed by a hair.
const HAIR: f64 = 0.05;
/// The price of a millimetre that a part is away from where it was: when its
/// connections say where it belongs, and when nothing does.
const STAY: f64 = 0.05;
const STAY_ALONE: f64 = 1.0;

/// Which sides of the board a part may be on.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Sides {
    /// The one that it is on.
    #[default]
    Same,
    Any,
    Front,
    Back,
}

/// A part that may move, and how far. What is left out does not limit it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Movable {
    pub reference: String,
    pub sides: Sides,
    /// In degrees. Empty for the four right angles from the one it has.
    pub rotations: Vec<f64>,
    /// Where its position may be.
    pub window: Option<Window>,
    /// How far that may be from where it is now.
    pub within: Option<f64>,
    pub locks: Locks,
}

/// A part should be near a pad or a point.
#[derive(Debug, Clone, PartialEq)]
pub struct NearWish {
    pub reference: String,
    /// The pad of the part that counts. Without it, the one on the net of the
    /// other pad, or the position of the part.
    pub pad: Option<String>,
    pub near: RouteEnd,
    pub within: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ArrangeOptions {
    pub parts: Vec<Movable>,
    pub wishes: Vec<NearWish>,
    /// What a millimetre of a net costs, by names and patterns of names. Of
    /// several patterns the largest counts, and a name before all of them.
    pub weights: Vec<(String, f64)>,
    /// Parts go to multiples of this.
    pub step: f64,
    /// Keep the result although a part breaks a rule.
    pub force: bool,
}

/// One thing that a layout is judged by. To judge by one more, add it to
/// [`goals`].
struct Goal {
    name: &'static str,
    /// With its weights, for the search.
    term: Box<dyn Term>,
    /// In plain millimetres, for the answer.
    plain: Box<dyn Term>,
}

impl Goal {
    fn new<P: Parts>(name: &'static str, parts: impl Fn(bool) -> P) -> Self {
        Self {
            name,
            term: Box::new(Sum::new(parts(true))),
            plain: Box::new(Sum::new(parts(false))),
        }
    }
}

fn goals(parts: usize, links: &[Link], wishes: &[Wish]) -> Vec<Goal> {
    let weigh = |own: f64, weighted: bool| if weighted { own } else { 1.0 };
    let speaks = |part: usize| {
        let mut links = links.iter().flat_map(|link| &link.pins);
        let mut ends = wishes.iter().flat_map(|wish| wish.ends);
        links.any(|pin| pin.0 == part)
            || ends.any(|end| matches!(end, End::Pin(own, _) if own == part))
    };
    let stay: Vec<f64> = (0..parts)
        .map(|part| if speaks(part) { STAY } else { STAY_ALONE })
        .collect();
    vec![
        Goal::new("connections", |weighted| {
            let links = links.iter().map(|link| Link {
                weight: weigh(link.weight, weighted),
                ..link.clone()
            });
            Connections::new(links.collect(), parts)
        }),
        Goal::new("wishes", |weighted| {
            let wishes = wishes.iter().map(|wish| match weighted {
                true => Wish {
                    within: (wish.within - HAIR).max(0.0),
                    ..*wish
                },
                false => Wish {
                    weight: 1.0,
                    ..*wish
                },
            });
            Wishes::new(wishes.collect(), parts)
        }),
        Goal::new("moved", |weighted| {
            let stay = stay.iter().map(|own| weigh(*own, weighted));
            Stay::new(stay.collect())
        }),
    ]
}

/// The best of several runs, how many moves were tried, and whether there was
/// time for all of them.
fn anneal(plan: &Plan, start: &Layout, left: &(dyn Fn() -> f64 + Sync)) -> (Found, usize, bool) {
    let go_on = || left() > 0.0;
    // A part may be where it is not allowed to stay.
    let spots = start.spots.iter().zip(plan.pieces);
    let from = spots.map(|(spot, piece)| piece.room.nearest(*spot));
    let from: Vec<Spot> = from.collect();
    let cooling = |seed| Cooling {
        hot: HOT,
        cold: COLD,
        moves: MOVES * plan.pieces.len(),
        seed,
    };
    let runs: Vec<Found> = std::thread::scope(|scope| {
        let start = |seed| {
            let from = from.clone();
            scope.spawn(move || run(plan, from, cooling(seed), &go_on))
        };
        let runs: Vec<_> = (1..=RUNS).map(start).collect();
        let runs = runs.into_iter();
        runs.map(|run| run.join().expect("a run does not panic"))
            .collect()
    });
    let tried = runs.iter().map(|run| run.tried).sum();
    let best = runs.into_iter().reduce(|best, run| match run.beats(&best) {
        true => run,
        false => best,
    });
    (best.expect("there was a run"), tried, go_on())
}

/// What became of a wish.
fn told(own: &NearWish, wish: &Wish, [start, end]: [&Layout; 2]) -> Value {
    let near = match &own.near {
        RouteEnd::Pad(part, pad) => json!(format!("{part}.{pad}")),
        RouteEnd::At(at) => super::point_json(*at),
    };
    json!({
        "ref": own.reference,
        "pad": own.pad,
        "near": near,
        "withinMm": own.within,
        "beforeMm": round_mm(wish.distance(start)),
        "distanceMm": round_mm(wish.distance(end)),
        "ok": round_mm(wish.missing(end)) <= 0.0,
    })
}

impl Draft {
    /// Better places for some parts, all of them in one step. `left` says
    /// which share of the time is left.
    pub fn arrange(
        &mut self,
        options: &ArrangeOptions,
        left: &(dyn Fn() -> f64 + Sync),
    ) -> Result<Value, GeometryError> {
        if !(options.step.is_finite() && options.step > 0.0) {
            return Err(GeometryError::BadLength(format!("step {}", options.step)));
        }
        let moving = options.parts.iter().map(|own| own.reference.as_str());
        let around = self.with_yards(&moving.collect::<Vec<_>>());
        let parts = around.crew(&options.parts)?;
        let site = Site::new(&around, &parts);
        let (poses, gaps) = site.poses();
        let pieces = self.pieces(&parts, poses, &options.parts)?;
        let wishes = self.wishes(&parts, &options.wishes)?;
        let (links, uncounted) = self.links(&parts, &options.weights)?;
        let mut goals = goals(parts.len(), &links, &wishes);
        let terms: Vec<Box<dyn Term>> = goals.iter().map(|goal| goal.term.twin()).collect();
        let plan = Plan {
            pieces: &pieces,
            gaps: &gaps,
            ground: &site,
            terms: &terms,
            step: options.step,
        };
        let start = Layout::start(&pieces);
        let (found, tried, in_time) = anneal(&plan, &start, left);
        drop(site);
        let mut end = Layout {
            spots: found.spots,
            ..start.clone()
        };
        let locks: Vec<Locks> = options.parts.iter().map(|own| own.locks).collect();
        let mut answer = self.settle((&parts, &locks), (&start.spots, &mut end.spots), options)?;
        let mut terms = json!({});
        for goal in &mut goals {
            let (before, after) = (goal.plain.price(&start), goal.plain.price(&end));
            terms[goal.name] = json!({"beforeMm": round_mm(before), "afterMm": round_mm(after)});
        }
        let outside = pieces.iter().zip(&end.spots).zip(&parts);
        let outside = outside.filter(|((piece, spot), _)| !piece.room.holds(**spot));
        let outside: Vec<&str> = outside.map(|(_, part)| part.reference.as_str()).collect();
        let wishes = options.wishes.iter().zip(&wishes);
        answer["terms"] = terms;
        answer["wishes"] = wishes
            .map(|(own, wish)| told(own, wish, [&start, &end]))
            .collect();
        answer["outside"] = json!(outside);
        answer["uncounted"] = json!(uncounted);
        answer["tried"] = json!(tried);
        answer["outOfTime"] = json!(!in_time);
        Ok(answer)
    }

    /// Move the parts to where they were found to belong. One that breaks a
    /// rule there after all goes back, and `to` says where they are in the end.
    fn settle(
        &mut self,
        (parts, locks): (&[Part], &[Locks]),
        (from, to): (&[Spot], &mut [Spot]),
        options: &ArrangeOptions,
    ) -> Result<Value, GeometryError> {
        let is_named = |list: &Value, key: &str, part: &Part| {
            let mut list = list.as_array().into_iter().flatten();
            list.any(|own| own[key] == part.reference.as_str())
        };
        loop {
            let moves = (0..parts.len()).filter(|&part| from[part] != to[part]);
            let moves = moves.map(|part| {
                let there = MoveTo {
                    locks: locks[part],
                    ..parts[part].placement(to[part]).into()
                };
                (parts[part].reference.as_str(), there)
            });
            let moves: Vec<(&str, MoveTo)> = moves.collect();
            let mut trial = self.clone();
            let mut answer = trial.move_parts(&moves, options.force)?;
            if answer["ok"] != true && !options.force {
                let moved = (0..parts.len()).filter(|&part| from[part] != to[part]);
                let moved: Vec<usize> = moved.collect();
                let broken = moved.iter().copied();
                let broken =
                    broken.filter(|&part| is_named(&answer["violations"], "ownRef", &parts[part]));
                let mut back: Vec<usize> = broken.collect();
                if back.is_empty() {
                    back = moved;
                }
                back.into_iter().for_each(|part| to[part] = from[part]);
                continue;
            }
            *self = trial;
            // Those that stayed were not looked at yet.
            let stayed = (0..parts.len()).filter(|&part| from[part] == to[part]);
            let mut violations = Vec::new();
            for part in stayed {
                for mut violation in self.check_part(&parts[part].reference).violations {
                    violation["ownRef"] = json!(parts[part].reference);
                    violations.push(violation);
                }
            }
            if !violations.is_empty() {
                answer["ok"] = json!(false);
                let list = answer["violations"].as_array_mut().expect("it is a list");
                list.extend(violations);
            }
            answer["added"] = json!(!moves.is_empty());
            return Ok(answer);
        }
    }

    fn crew(&self, parts: &[Movable]) -> Result<Vec<Part>, GeometryError> {
        let mut crew: Vec<Part> = Vec::new();
        for own in parts {
            if crew.iter().any(|part| part.reference == own.reference) {
                return Err(GeometryError::Unknown(format!(
                    "{} is in the list twice",
                    own.reference
                )));
            }
            let from = self.may_move(&own.reference, own.locks)?.placement();
            if let Some(wrong) = own.rotations.iter().find(|own| !own.is_finite()) {
                return Err(GeometryError::BadLength(format!("rotation {wrong}")));
            }
            let quarters =
                (0..4).map(|quarter| (from.rotation + 90.0 * f64::from(quarter)) % 360.0);
            let rotations: Vec<f64> = match own.rotations.is_empty() {
                true => quarters.collect(),
                false => own.rotations.clone(),
            };
            let sides = match own.sides {
                Sides::Same => vec![from.back],
                Sides::Any => vec![false, true],
                Sides::Front => vec![false],
                Sides::Back => vec![true],
            };
            let ways = sides.iter();
            let ways = ways.flat_map(|&back| rotations.iter().map(move |own| (*own, back)));
            let mut ways: Vec<(f64, bool)> = ways.collect();
            let now = (from.rotation, from.back);
            // The way it lies now is the first one, allowed or not.
            let first = match ways.iter().position(|way| *way == now) {
                Some(at) => {
                    ways.swap(0, at);
                    0
                }
                None => {
                    ways.insert(0, now);
                    1
                }
            };
            crew.push(Part::new(self, &own.reference, from, (ways, first)));
        }
        Ok(crew)
    }

    fn pieces(
        &self,
        parts: &[Part],
        poses: Vec<Vec<Pose>>,
        options: &[Movable],
    ) -> Result<Vec<Piece>, GeometryError> {
        let pieces = parts.iter().zip(poses).zip(options);
        let pieces = pieces.map(|((part, poses), own)| {
            let start = Spot {
                at: part.from.at,
                pose: 0,
            };
            Ok(Piece {
                poses,
                start,
                room: self.room_of(own, part)?,
            })
        });
        pieces.collect()
    }

    /// Where the position of a part may be: on the board, when nothing else is
    /// said.
    fn room_of(&self, own: &Movable, part: &Part) -> Result<Room, GeometryError> {
        if let Some(wrong) = own.within.filter(|mm| !(mm.is_finite() && *mm > 0.0)) {
            return Err(GeometryError::BadLength(format!("within {wrong}")));
        }
        let shapes = &self.board().shapes;
        let edges: Vec<&Shape> = shapes.iter().filter(|shape| shape.inset).collect();
        let board = match edges.is_empty() {
            true => union_window(&shapes.iter().collect::<Vec<_>>()),
            false => union_window(&edges),
        };
        Ok(Room {
            window: own.window.unwrap_or(board),
            around: own.within.map(|mm| (part.from.at, mm)),
            poses: part.allowed.clone(),
        })
    }

    fn wishes(&self, parts: &[Part], wishes: &[NearWish]) -> Result<Vec<Wish>, GeometryError> {
        let ends = |own: &NearWish| -> Result<[End; 2], GeometryError> {
            let Some(piece) = parts
                .iter()
                .position(|part| part.reference == own.reference)
            else {
                let known: Vec<&str> = parts.iter().map(|part| part.reference.as_str()).collect();
                let part = unknown("part among those that may move", &own.reference, &known);
                return Err(GeometryError::Unknown(part));
            };
            let (near, net) = match &own.near {
                RouteEnd::At(at) => (End::Still(*at), None),
                RouteEnd::Pad(part, number) => {
                    let pad = self.pad(part, number)?;
                    let own = parts.iter().position(|own| own.reference == *part);
                    let end = own.map_or(End::Still(middle(pad)), |piece| {
                        End::Pin(piece, parts[piece].pin_of(&PadId::of(pad)))
                    });
                    (end, Some(pad.net.as_deref()))
                }
            };
            let part = &parts[piece];
            let pin = match (&own.pad, net) {
                (Some(number), _) => part.pin_of(&PadId::of(self.pad(&own.reference, number)?)),
                (None, None) => part.position(),
                (None, Some(net)) => {
                    let pin = net.and_then(|net| part.nets().position(|own| own == Some(net)));
                    pin.ok_or_else(|| {
                        GeometryError::Unknown(format!(
                            "{0} has no pad on the net of the pad that it should be near ({1}); \
                             name the pad that counts, like \"{0}.1\"",
                            own.reference,
                            net.unwrap_or("no net"),
                        ))
                    })?
                }
            };
            Ok([End::Pin(piece, pin), near])
        };
        let wishes = wishes.iter().map(|own| {
            if !(own.within.is_finite() && own.within >= 0.0) {
                return Err(GeometryError::BadLength(format!("within {}", own.within)));
            }
            Ok(Wish {
                ends: ends(own)?,
                within: own.within,
                weight: WISH,
            })
        });
        wishes.collect()
    }

    fn pad<'a>(&'a self, reference: &'a str, number: &str) -> Result<&'a Shape, GeometryError> {
        self.footprint(reference)?;
        let pads = || self.part_shapes_of(reference);
        let found = pads().find(|pad| pad.pad.as_deref() == Some(number));
        found.ok_or_else(|| {
            let known: Vec<&str> = pads().filter_map(|pad| pad.pad.as_deref()).collect();
            GeometryError::Unknown(unknown(&format!("pad on {reference}"), number, &known))
        })
    }

    fn part_shapes_of<'a>(&'a self, reference: &'a str) -> impl Iterator<Item = &'a Shape> {
        let shapes = self.part_shapes(reference);
        shapes.filter(|shape| shape.source == Source::Pad)
    }

    /// The nets that count of those on the parts, and the names of the others.
    fn links(
        &self,
        parts: &[Part],
        weights: &[(String, f64)],
    ) -> Result<(Vec<Link>, Vec<String>), GeometryError> {
        let mut nets: BTreeMap<&str, Link> = BTreeMap::new();
        for (piece, part) in parts.iter().enumerate() {
            for (pin, net) in part.nets().enumerate() {
                let Some(net) = net else { continue };
                let link = nets.entry(net).or_insert_with(|| Link {
                    weight: 1.0,
                    pins: Vec::new(),
                    still: Vec::new(),
                });
                link.pins.push((piece, pin));
            }
        }
        for pad in self.board().shapes.iter() {
            let moves = |own: &str| parts.iter().any(|part| part.reference == own);
            if pad.source == Source::Pad && !pad.reference.as_deref().is_some_and(moves) {
                let link = pad.net.as_deref().and_then(|net| nets.get_mut(net));
                if let Some(link) = link {
                    let at = middle(pad);
                    if !link.still.contains(&at) {
                        link.still.push(at);
                    }
                }
            }
        }
        for (net, link) in &mut nets {
            if self.is_everywhere(net) {
                link.weight = 0.0;
            }
        }
        // The least first, so the largest stays, and an exact name last.
        let mut weights: Vec<&(String, f64)> = weights.iter().collect();
        weights.sort_by(|one, other| {
            let exact = |own: &str| nets.contains_key(own);
            let names = exact(&one.0).cmp(&exact(&other.0));
            names.then(one.1.total_cmp(&other.1))
        });
        for (pattern, weight) in weights {
            if !(weight.is_finite() && *weight >= 0.0) {
                let wrong = format!("weight {weight} for '{pattern}'");
                return Err(GeometryError::BadLength(wrong));
            }
            let own = NetPattern::new("", pattern);
            let mut some = false;
            for (_, link) in nets.iter_mut().filter(|(net, _)| own.matches(net)) {
                link.weight = *weight;
                some = true;
            }
            if !some {
                let known: Vec<&str> = nets.keys().copied().collect();
                return Err(GeometryError::Unknown(unknown(
                    "net of these parts",
                    pattern,
                    &known,
                )));
            }
        }
        nets.retain(|_, link| link.pins.len() + link.still.len() > 1);
        let (links, uncounted): (Vec<_>, Vec<_>) =
            nets.into_iter().partition(|(_, link)| link.weight > 0.0);
        Ok((
            links.into_iter().map(|(_, link)| link).collect(),
            uncounted.into_iter().map(|(net, _)| net.into()).collect(),
        ))
    }

    /// Whether pours of a net cover most of a layer.
    fn is_everywhere(&self, net: &str) -> bool {
        let area = |shape: &Shape| outline_area(&shape.occupied);
        let edges = self.board().shapes.iter().filter(|shape| shape.inset);
        let board: f64 = edges.map(area).sum();
        self.board().copper_layers.iter().any(|layer| {
            let pours = self.board().pours.iter();
            let pours = pours.filter(|pour| {
                pour.net.as_deref() == Some(net) && pour.layers.iter().any(|own| own == layer)
            });
            let poured: f64 = pours.map(|pour| outline_area(&pour.outline)).sum();
            board > 0.0 && poured / board > PLANE
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::check::tests::shape;
    use super::super::custom::tests::{least, with};
    use super::super::draft::tests::{at, draft, with_hole};
    use super::*;
    use pcbcraft_domain::geometry::arrange::Dice;
    use pcbcraft_domain::geometry::{
        rectangle, BoardGeometry, ClearanceClass, ClearanceRules, Placement, Point, Quantity,
    };
    use std::sync::Arc;

    fn movable(reference: &str) -> Movable {
        Movable {
            reference: reference.into(),
            ..Movable::default()
        }
    }

    fn options(parts: &[&str]) -> ArrangeOptions {
        ArrangeOptions {
            parts: parts.iter().map(|own| movable(own)).collect(),
            wishes: Vec::new(),
            weights: Vec::new(),
            step: 0.05,
            force: false,
        }
    }

    fn near(reference: &str, pad: Option<&str>, to: Point, within: f64) -> NearWish {
        NearWish {
            reference: reference.into(),
            pad: pad.map(Into::into),
            near: RouteEnd::At(to),
            within,
        }
    }

    fn arranged(draft: &mut Draft, options: &ArrangeOptions) -> Value {
        draft.arrange(options, &|| 1.0).unwrap()
    }

    fn place(draft: &Draft, reference: &str) -> Placement {
        draft.footprint(reference).unwrap().placement()
    }

    #[test]
    fn connected_parts_come_together_and_one_undo_takes_them_back() {
        let mut moved = draft();
        let answer = arranged(&mut moved, &options(&["R1", "R2"]));
        assert_eq!(answer["ok"], true, "{answer}");
        assert_eq!(answer["added"], true);
        let connections = &answer["terms"]["connections"];
        let (before, after) = (&connections["beforeMm"], &connections["afterMm"]);
        assert!(
            after.as_f64().unwrap() < before.as_f64().unwrap() / 2.0,
            "{answer}"
        );
        assert_eq!(answer["parts"].as_array().unwrap().len(), 2);
        // The track at the pad of R1 stays where it is.
        let loose = |part: usize| answer["parts"][part]["looseTracks"].as_array().unwrap();
        assert_eq!((loose(0).len(), loose(1).len()), (1, 0), "{answer}");
        // The check of a move says the same.
        let there = ["R1", "R2"].map(|own| (own, place(&moved, own).into()));
        let checked = draft().move_parts(&there, false).unwrap();
        assert_eq!(checked["ok"], true, "{checked}");
        moved.undo();
        assert!(moved.is_empty());
        assert_eq!(place(&moved, "R1"), place(&draft(), "R1"));
    }

    #[test]
    fn the_same_question_has_the_same_answer() {
        let answer = || arranged(&mut draft(), &options(&["R1", "R2"]));
        assert_eq!(answer(), answer());
    }

    #[test]
    fn only_the_named_parts_move_and_no_farther_than_they_may() {
        let mut draft = draft();
        let stays = place(&draft, "R1");
        let mut options = options(&["R2"]);
        options.parts[0].within = Some(1.0);
        options.parts[0].rotations = vec![90.0];
        let answer = arranged(&mut draft, &options);
        assert_eq!(
            (&answer["ok"], &answer["outside"]),
            (&json!(true), &json!([]))
        );
        assert_eq!(place(&draft, "R1"), stays);
        let now = place(&draft, "R2");
        assert!(now.at.x >= -1.0 && now.at.x <= -0.5, "{now:?}");
        assert_eq!((now.rotation, now.back), (90.0, false));
        options.parts[0].sides = Sides::Back;
        arranged(&mut draft, &options);
        assert!(place(&draft, "R2").back);
    }

    #[test]
    fn holes_stay_out_of_courtyards_when_that_is_a_rule() {
        let wishes = [("R2", Point::new(-6.5, 7.5)), ("R1", Point::new(1.5, 2.5))];
        let missed = |parts: &[(&str, Point)], is_kept_out: bool| {
            let mut options = options(&parts.iter().map(|own| own.0).collect::<Vec<_>>());
            options.parts[0].rotations = vec![0.0];
            options.wishes = parts
                .iter()
                .map(|own| near(own.0, None, own.1, 0.0))
                .collect();
            let answer = arranged(&mut with_hole(is_kept_out), &options);
            assert_eq!(answer["ok"], true, "{answer}");
            answer["wishes"][0]["distanceMm"].as_f64().unwrap()
        };
        for wish in wishes {
            assert_eq!(missed(&[wish], false), 0.0, "{wish:?}");
            let missed = missed(&[wish], true);
            assert!(missed > 0.85 && missed < 1.0, "{wish:?} {missed}");
        }
        // Both of them move.
        let both = [("R1", Point::new(1.5, 2.5)), ("R2", Point::new(0.0, 5.0))];
        assert_eq!(missed(&both, false), 0.0);
        missed(&both, true);
    }

    #[test]
    fn a_locked_part_moves_only_when_that_is_wanted() {
        let free = draft();
        let mut board = free.board().clone();
        Arc::make_mut(&mut board).footprints[1].locked = true;
        let mut draft = Draft::new(board, free.rules.clone());
        let mut options = options(&["R2"]);
        assert!(draft.arrange(&options, &|| 1.0).is_err());
        options.parts[0].locks = Locks::new(true);
        assert_eq!(arranged(&mut draft, &options)["added"], true);
    }

    #[test]
    fn wishes_count_and_those_that_cannot_be_met_are_told() {
        let mut draft = draft();
        let mut options = options(&["R1", "R2"]);
        options.wishes = vec![
            near("R2", Some("2"), at(4.0, 3.0), 0.5),
            // On the track of the other net, where the pad cannot be.
            near("R1", Some("1"), at(-3.0, 0.0), 0.2),
        ];
        let answer = arranged(&mut draft, &options);
        assert_eq!(answer["ok"], true, "{answer}");
        let wishes = &answer["wishes"];
        assert_eq!(wishes[0]["ok"], true, "{answer}");
        assert_eq!(wishes[1]["ok"], false, "{answer}");
        let left = wishes[1]["distanceMm"].as_f64().unwrap();
        assert!((0.5..1.0).contains(&left), "{answer}");
    }

    #[test]
    fn a_wish_about_a_pad_takes_the_pad_of_the_same_net() {
        let mut draft = draft();
        let mut options = options(&["R2"]);
        options.wishes = vec![NearWish {
            near: RouteEnd::Pad("R1".into(), "2".into()),
            ..near("R2", None, at(0.0, 0.0), 2.0)
        }];
        let answer = arranged(&mut draft, &options);
        assert_eq!(answer["wishes"][0]["beforeMm"], 5.0);
        assert_eq!(answer["wishes"][0]["ok"], true, "{answer}");
        options.wishes[0].reference = "R1".into();
        let error = draft.arrange(&options, &|| 1.0).unwrap_err().to_string();
        assert!(error.contains("R1"), "{error}");
    }

    #[test]
    fn a_net_can_be_left_out_or_count_more() {
        let after = |weights: &[(&str, f64)]| {
            let weights = weights.iter().map(|own| (own.0.to_string(), own.1));
            let mut options = options(&["R2"]);
            options.weights = weights.collect();
            draft().arrange(&options, &|| 1.0)
        };
        let answer = after(&[("*", 0.0)]).unwrap();
        assert_eq!(answer["uncounted"], json!(["GND", "SDA"]));
        assert_eq!(answer["added"], false, "{answer}");
        let answer = after(&[("*", 0.0), ("SDA", 2.0)]).unwrap();
        assert_eq!(answer["uncounted"], json!(["GND"]));
        let error = after(&[("SDX", 1.0)]).unwrap_err().to_string();
        assert!(error.contains("SDX") && error.contains("SDA"), "{error}");
        assert!(after(&[("SDA", -1.0)]).is_err());
    }

    #[test]
    fn a_rule_that_only_the_last_check_knows_is_kept_too() {
        let mut draft = draft();
        let far = least(
            Quantity::Clearance,
            1.5,
            "A.NetName == 'SDA' && A.Type == 'Track' && B.intersectsCourtyard('R2')",
        );
        draft.rules = Arc::new(with(ClearanceRules::clone(&draft.rules), vec![far]));
        let mut options = options(&["R2"]);
        options.wishes = vec![near("R2", None, at(0.0, 1.0), 0.1)];
        let answer = arranged(&mut draft, &options);
        let part = place(&draft, "R2");
        let alone = draft.check_part("R2").violations;
        assert_eq!(answer["ok"], alone.is_empty(), "{answer}");
        assert!(
            alone.is_empty() || answer["added"] == false,
            "{part:?} {answer}"
        );
    }

    #[test]
    fn what_the_quick_check_takes_the_check_of_a_move_takes_too() {
        is_the_quick_check_right(&draft());
    }

    #[test]
    fn the_quick_check_knows_the_rule_areas_that_move_with_a_part() {
        let draft = draft();
        let mut board = BoardGeometry::clone(draft.board());
        let mut area = shape(
            Source::Keepout,
            "F.Cu",
            None,
            rectangle(at(-5.0, 6.0), 1.5, 1.0),
        );
        if let ClearanceClass::Keepout(forbids) = &mut area.clearance_class {
            (forbids.pads, forbids.tracks) = (true, true);
        }
        area.reference = Some("R1".into());
        board.shapes.push(area);
        is_the_quick_check_right(&Draft::new(Arc::new(board), draft.rules.clone()));
    }

    fn is_the_quick_check_right(draft: &Draft) {
        let mut options = options(&["R1", "R2"]);
        for part in &mut options.parts {
            part.rotations = vec![0.0, 30.0, 90.0];
            part.sides = Sides::Any;
        }
        let parts = draft.crew(&options.parts).unwrap();
        let site = Site::new(draft, &parts);
        let (poses, gaps) = site.poses();
        let pieces = draft.pieces(&parts, poses, &options.parts).unwrap();
        let plan = Plan {
            pieces: &pieces,
            gaps: &gaps,
            ground: &site,
            terms: &[],
            step: 0.05,
        };
        let cooling = Cooling {
            hot: 1.0,
            cold: 1.0,
            moves: 0,
            seed: 1,
        };
        let mut dice = Dice::new(3);
        let (mut quick, mut exact) = (0, 0);
        for _ in 0..3000 {
            let spots = pieces.iter().map(|piece| Spot {
                at: at(5.0 * dice.around(), 4.0 + 4.0 * dice.around()),
                pose: dice.of(piece.poses.len()),
            });
            let spots: Vec<Spot> = spots.collect();
            let found = run(&plan, spots.clone(), cooling, &|| false);
            let moves = parts.iter().zip(&spots);
            let moves =
                moves.map(|(part, spot)| (part.reference.as_str(), part.placement(*spot).into()));
            let moves: Vec<(&str, MoveTo)> = moves.collect();
            let answer = draft.clone().move_parts(&moves, false).unwrap();
            let is_legal = answer["ok"] == true;
            assert!(is_legal || found.depth > 0, "{spots:?} {answer}");
            quick += usize::from(found.depth == 0);
            exact += usize::from(is_legal);
        }
        // It is stricter only beside slanted edges.
        assert!(exact > 200 && quick * 10 > exact * 9, "{quick} of {exact}");
    }
}

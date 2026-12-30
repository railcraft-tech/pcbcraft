//! Places and routes in turns. For a net that stays open it looks at what is
//! in the way, makes room there, and routes again. Room comes from taking the
//! tracks at that place away, or from moving a small part. What leaves less
//! open stays. When nothing does, another net may stay open instead, as long as
//! that has not been so before: the way out can begin there.

use std::collections::{BTreeMap, BTreeSet, VecDeque};

use pcbcraft_domain::geometry::{
    distance, filled_separation, occupied_window, Change, GeometryError, NetPattern, Outline,
    PadForm, Placement, Point, Source,
};
use serde_json::{json, Value};

use super::super::check::Measure;
use super::super::draft::{length, point_json, side, Draft};
use super::super::dump::round_mm;
use super::engine::{Left, Wanted};
use super::pieces::{Movable, Piece, Stay};
use super::RouteOptions;

/// Parts that may be anywhere near the pins that they belong to, by how their
/// references begin. A lamp, a button, or a plug has its place in the case.
const PASSIVE: [&str; 4] = ["R", "C", "L", "FB"];
/// Such a part has no longer side than this.
const SMALL_MM: f64 = 4.0;
/// Parts so near to a place that is too narrow are asked to move.
const NEAR_MM: f64 = 1.5;
/// Tracks so near to such a place are taken away.
const CLEARED_MM: [f64; 2] = [1.0, 2.5];
/// How far a part goes in one step, in each of eight directions.
const STRIDES_MM: [f64; 4] = [0.25, 0.5, 1.0, 2.0];
/// Places of one net that are looked at, and steps that are tried for it.
const PLACES: usize = 4;
const STEPS: usize = 32;
/// Steps that are tried at the same time, and the share of all time that one of
/// them may take.
const TOGETHER: usize = 4;
const SLICE: f64 = 0.06;
/// What a via counts in millimetres of track, as for the router.
const VIA_MM: f64 = 1.5;
/// Places on a way that nothing is in are so far from each other.
const ALONG_MM: f64 = 2.0;
/// Points closer than this are one.
const SAME_MM: f64 = 1e-3;

/// What the loop may do.
#[derive(Debug, Clone, Default)]
pub struct ImproveOptions {
    /// How it routes. Tracks of others are always moved.
    pub route: RouteOptions,
    /// The nets to connect. Without any, all that are open.
    pub nets: Vec<String>,
    /// The parts that may move, as names or patterns. Without any, small
    /// resistors, capacitors, inductors, and beads.
    pub parts: Vec<String>,
    /// Parts that stay, whatever `parts` says.
    pub stay: Vec<String>,
    /// How far a part may be in the end from where it is now.
    pub within: f64,
}

/// A draft on the way to a better one.
#[derive(Clone)]
struct Stage {
    draft: Draft,
    /// The nets that are open, and in how many pieces each is.
    open: BTreeMap<String, usize>,
    score: Score,
}

impl Stage {
    fn of(draft: Draft) -> Self {
        let open = draft.open_pieces();
        let score = draft.score(&open);
        Self { draft, open, score }
    }

    fn names(&self) -> Vec<String> {
        self.open.keys().cloned().collect()
    }

    /// The nets that somebody wants to have connected, those with the least
    /// missing first.
    fn asked(&self, nets: &[String]) -> VecDeque<String> {
        let open = self.open.iter();
        let open = open.filter(|(net, _)| nets.is_empty() || nets.contains(net));
        let mut open: Vec<_> = open.map(|(net, pieces)| (*pieces, net.clone())).collect();
        open.sort();
        open.into_iter().map(|own| own.1).collect()
    }
}

/// The better one of two, the first when they are as good.
fn better(one: Option<Taken>, other: Option<Taken>) -> Option<Taken> {
    match (one, other) {
        (Some(one), Some(other)) if other.stage.score.beats(&one.stage.score) => Some(other),
        (one, other) => one.or(other),
    }
}

/// A step that was made for a net, and what came of it.
struct Taken {
    net: String,
    step: Step,
    stage: Stage,
}

/// One run of the loop.
struct Run<'a> {
    options: &'a ImproveOptions,
    /// The parts that may move, and where they were at the start.
    movers: Vec<(String, Placement)>,
    left: Left<'a>,
    tried: usize,
    /// The nets that were open together at some time.
    seen: BTreeSet<Vec<String>>,
}

impl Run<'_> {
    /// The best draft that was on the way, the steps to it, and whether there
    /// was time for all that could be tried.
    fn go(&mut self, start: Stage) -> Result<(Stage, Vec<Value>, bool), GeometryError> {
        self.seen.insert(start.names());
        let mut queue = start.asked(&self.options.nets);
        let (mut now, mut best) = (start.clone(), (start, 0));
        let mut steps: Vec<Value> = Vec::new();
        let mut aside: Option<Taken> = None;
        let in_time = loop {
            let taken = match queue.pop_front() {
                Some(_) if (self.left)() <= 0.0 => break false,
                Some(net) => {
                    let (taken, other) = self.step_for(&net, &now)?;
                    if taken.is_none() {
                        aside = better(aside, other);
                        continue;
                    }
                    taken
                }
                None => aside.take(),
            };
            let Some(taken) = taken else {
                break true;
            };
            let mut told = taken.step.json(&now.draft);
            told["net"] = json!(taken.net);
            told["open"] = json!(taken.stage.names());
            steps.push(told);
            now = taken.stage;
            aside = None;
            self.seen.insert(now.names());
            if now.score.beats(&best.0.score) {
                best = (now.clone(), steps.len());
            }
            queue = now.asked(&self.options.nets);
            // The one that had its turn waits for the others.
            let turn = queue.iter().position(|own| *own == taken.net);
            if let Some(net) = turn.and_then(|at| queue.remove(at)) {
                queue.push_back(net);
            }
        };
        steps.truncate(best.1);
        Ok((best.0, steps, in_time))
    }

    /// The first step that leaves less open. Without one, the best that leaves
    /// other nets open than ever before, but not more.
    fn step_for(
        &mut self,
        net: &str,
        now: &Stage,
    ) -> Result<(Option<Taken>, Option<Taken>), GeometryError> {
        let route = &self.options.route;
        let stay: BTreeSet<String> = route.keep.iter().cloned().collect();
        let movable = &Movable::all_but(Stay::of(stay, None), &now.draft);
        let places = now.draft.narrow_places(net, route)?;
        let within = self.options.within;
        let steps = now.draft.steps(&places, &self.movers, within, movable);
        let mut aside = None;
        // The first one needs no room, so nothing else is tried beside it.
        let (alone, rest) = steps.split_at(1);
        for some in std::iter::once(alone).chain(rest.chunks(TOGETHER)) {
            let left = self.left;
            if left() <= 0.0 {
                break;
            }
            self.tried += some.len();
            let found: Vec<Result<Option<Stage>, GeometryError>> = std::thread::scope(|scope| {
                let trials = some.iter().map(|step| {
                    let trial = move || now.trial(step, net, (route, movable), left);
                    scope.spawn(trial)
                });
                let trials: Vec<_> = trials.collect();
                let trials = trials.into_iter();
                trials
                    .map(|trial| trial.join().expect("a trial does not panic"))
                    .collect()
            });
            let mut taken = None;
            for (step, stage) in some.iter().zip(found) {
                let Some(stage) = stage? else {
                    continue;
                };
                let own = Some(Taken {
                    net: net.into(),
                    step: step.clone(),
                    stage,
                });
                let stage = &own.as_ref().expect("it is there").stage;
                if stage.score.open < now.score.open {
                    taken = better(taken, own);
                } else if stage.score.open == now.score.open && !self.seen.contains(&stage.names())
                {
                    aside = better(aside, own);
                }
            }
            if taken.is_some() {
                return Ok((taken, None));
            }
        }
        Ok((None, aside))
    }
}

impl Stage {
    /// What a step leads to, with all routed again that it took apart. None when
    /// the step cannot be made.
    fn trial(
        &self,
        step: &Step,
        net: &str,
        (options, movable): (&RouteOptions, &Movable),
        left: Left,
    ) -> Result<Option<Self>, GeometryError> {
        let mut draft = self.draft.clone();
        let taken = match step {
            Step::Route => BTreeSet::new(),
            Step::Clear { at, radius } => draft.pieces_around(*at, *radius, movable),
            Step::Move { reference, to } => match draft.shift(reference, *to, movable) {
                Some(taken) => taken,
                None => return Ok(None),
            },
        };
        draft.lift_stretches(taken, movable);
        let open = draft.open_pieces().into_iter();
        let more = open.filter(|(net, pieces)| self.open.get(net).is_none_or(|own| own < pieces));
        let nets = more.map(|own| own.0).chain([net.to_string()]);
        let nets: Vec<String> = nets.collect::<BTreeSet<_>>().into_iter().collect();
        let wanted = nets
            .iter()
            .map(|net| Wanted::all_of(net, &draft.groups(net)));
        let wanted: Vec<Wanted> = wanted.collect();

        let start = left();
        let until = (start - SLICE).max(0.0);
        let own_left = || ((left() - until) / (start - until)).max(0.0);
        let first = draft.next;
        draft.connect_all(wanted, options, &own_left)?;
        draft.finish_returns(&nets, options, first)?;
        Ok(Some(Self::of(draft)))
    }
}

/// One way to make room.
#[derive(Debug, Clone, PartialEq)]
enum Step {
    /// None: the net has not been tried alone yet.
    Route,
    Clear {
        at: Point,
        radius: f64,
    },
    Move {
        reference: String,
        to: Placement,
    },
}

/// How good a draft is. Less is better.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Score {
    /// Connections that are still to be made, on the whole board.
    open: usize,
    /// All tracks, and vias as so many millimetres.
    length_mm: f64,
    vias: usize,
}

impl Score {
    fn price(&self) -> f64 {
        self.length_mm + VIA_MM * self.vias as f64
    }

    fn beats(&self, other: &Self) -> bool {
        (self.open, self.price()) < (other.open, other.price())
    }

    fn json(&self) -> Value {
        json!({
            "missing": self.open,
            "lengthMm": round_mm(self.length_mm),
            "vias": self.vias,
        })
    }
}

impl Step {
    fn json(&self, before: &Draft) -> Value {
        match self {
            Self::Route => json!({ "did": "route" }),
            Self::Clear { at, radius } => {
                json!({ "did": "clear", "at": point_json(*at), "radiusMm": radius })
            }
            Self::Move { reference, to } => {
                let from = before.footprint(reference).map(|part| part.placement());
                let told = |own: Placement| {
                    json!({
                        "at": point_json(own.at),
                        "rotation": round_mm(own.rotation),
                        "side": side(own.back),
                    })
                };
                json!({
                    "did": "move",
                    "ref": reference,
                    "from": from.ok().map(told),
                    "to": told(*to),
                })
            }
        }
    }
}

impl Draft {
    /// Connect what is open by making room for it. `left` says which share of
    /// the time is left.
    pub fn improve(
        &mut self,
        options: &ImproveOptions,
        left: &(dyn Fn() -> f64 + Sync),
    ) -> Result<Value, GeometryError> {
        if !options.within.is_finite() || options.within < 0.0 {
            return Err(GeometryError::BadLength(format!(
                "within {}",
                options.within
            )));
        }
        for net in &options.nets {
            self.base().known_net(net)?;
        }
        let options = &ImproveOptions {
            route: RouteOptions {
                push: true,
                ..options.route.clone()
            },
            ..options.clone()
        };
        let mut run = Run {
            options,
            movers: self.movers(options)?,
            left,
            tried: 0,
            seen: BTreeSet::new(),
        };
        let first = self.next;
        let start = Stage::of(self.clone());
        let before = start.score;
        let (end, steps, in_time) = run.go(start)?;
        let open = end.asked(&options.nets);
        *self = end.draft;
        self.tidy(first);
        self.as_one_step(first);
        let moved = run.movers.iter().filter_map(|(reference, home)| {
            let now = self.footprint(reference).ok()?.placement();
            (now != *home).then(|| {
                json!({
                    "ref": reference,
                    "at": point_json(now.at),
                    "rotation": round_mm(now.rotation),
                    "side": side(now.back),
                    "movedMm": round_mm(distance(now.at, home.at)),
                })
            })
        });
        let moved: Vec<Value> = moved.collect();
        let ids: Vec<u32> = self.items.iter().map(|item| item.id).collect();
        let ids: Vec<u32> = ids.into_iter().filter(|id| *id >= first).collect();
        Ok(json!({
            "ok": open.is_empty(),
            "added": !ids.is_empty(),
            "ids": ids,
            "unit": "mm",
            "before": before.json(),
            "after": end.score.json(),
            "steps": steps,
            "parts": moved,
            "open": open,
            "tried": run.tried,
            "outOfTime": !in_time,
        }))
    }

    /// How good it is with these nets open.
    fn score(&self, open: &BTreeMap<String, usize>) -> Score {
        let (base, gone) = (self.base(), self.gone());
        let kept = base.copper.iter().enumerate();
        let kept = kept.filter(|(index, _)| !gone.contains(index));
        let mut score = Score {
            open: open.values().map(|own| own - 1).sum(),
            length_mm: 0.0,
            vias: 0,
        };
        for (index, item) in kept {
            score.length_mm += item.length_mm;
            score.vias += usize::from(base.is_via(index));
        }
        for item in &self.items {
            match &item.change {
                Change::Track { points, .. } => score.length_mm += length(points),
                Change::Via { .. } => score.vias += 1,
                _ => {}
            }
        }
        score
    }

    /// The nets in several pieces, and in how many.
    fn open_pieces(&self) -> BTreeMap<String, usize> {
        let open = self.open_nets().into_iter();
        open.map(|net| {
            let pieces = self.groups(&net).len();
            (net, pieces)
        })
        .collect()
    }

    /// The parts that may move, and where they are now.
    fn movers(&self, options: &ImproveOptions) -> Result<Vec<(String, Placement)>, GeometryError> {
        let patterns = |names: &[String]| -> Vec<NetPattern> {
            let names = names.iter();
            names
                .map(|name| NetPattern::new("", name.as_str()))
                .collect()
        };
        let (named, stay) = (patterns(&options.parts), patterns(&options.stay));
        let parts = &self.board().footprints;
        let fits = |own: &NetPattern, reference: &str| own.matches(reference);
        for own in named.iter().chain(&stay) {
            if !parts.iter().any(|part| fits(own, &part.reference)) {
                return Err(self.board().no_symbol(&own.pattern));
            }
        }
        let mut times: BTreeMap<&str, usize> = BTreeMap::new();
        for part in parts {
            *times.entry(&part.reference).or_default() += 1;
        }
        let movers = parts.iter().filter(|part| {
            let reference = part.reference.as_str();
            let is_asked = match named.is_empty() {
                true => self.is_small(reference),
                false => named.iter().any(|own| fits(own, reference)),
            };
            let stays = part.locked || stay.iter().any(|own| fits(own, reference));
            is_asked && !stays && times[reference] == 1
        });
        Ok(movers
            .map(|part| (part.reference.clone(), part.placement()))
            .collect())
    }

    /// Whether a part is a small one that has no place of its own.
    fn is_small(&self, reference: &str) -> bool {
        let kind = reference.trim_end_matches(|own: char| own.is_ascii_digit());
        if !PASSIVE.contains(&kind) {
            return false;
        }
        let shapes: Vec<_> = self.part_shapes(reference).collect();
        let is_flat = shapes.iter().all(|shape| {
            shape.source != Source::Hole && shape.pad_form.is_none_or(PadForm::is_flat)
        });
        let window = occupied_window(&shapes);
        is_flat && window.is_some_and(|own| own.width().max(own.height()) <= SMALL_MM)
    }

    /// Where the cheapest way for a net does not fit. When nothing is in it, it
    /// cuts a pour that has to stay whole, somewhere on its way.
    fn narrow_places(
        &self,
        net: &str,
        options: &RouteOptions,
    ) -> Result<Vec<Point>, GeometryError> {
        let own = Wanted::all_of(net, &self.groups(net));
        let mut once = false;
        let (_, reason) =
            self.still_open(&own, options, &mut || !std::mem::replace(&mut once, true))?;
        let Some(reason) = reason else {
            return Ok(Vec::new());
        };
        let measures = reason.broken.iter().flat_map(|own| &own.1);
        let mut measures: Vec<&Measure> = measures.collect();
        // What cannot be moved out of the way first.
        let is_part = |own: &Measure| {
            let other = own.other.map(|index| &self.board().shapes[index]);
            other.is_some_and(|shape| shape.reference.is_some())
        };
        measures.sort_by_key(|own| !is_part(own));
        let narrow: Vec<Point> = measures.iter().filter_map(|own| own.at).collect();
        let (all, apart) = match narrow.is_empty() {
            true => (reason.way, ALONG_MM),
            false => (narrow, CLEARED_MM[0]),
        };
        let mut places: Vec<Point> = Vec::new();
        for at in all {
            if places.len() < PLACES && places.iter().all(|own| distance(*own, at) > apart) {
                places.push(at);
            }
        }
        Ok(places)
    }

    /// What to try, the smallest steps first.
    fn steps(
        &self,
        places: &[Point],
        movers: &[(String, Placement)],
        within: f64,
        movable: &Movable,
    ) -> Vec<Step> {
        let mut steps = vec![Step::Route];
        for radius in CLEARED_MM {
            let clear = places.iter();
            steps.extend(clear.map(|&at| Step::Clear { at, radius }));
        }
        let mut scratch = self.clone();
        let mut moves: Vec<(f64, Step)> = Vec::new();
        for (reference, home) in movers {
            let now = scratch.footprint(reference).expect("it is a part");
            let now = now.placement();
            let room = scratch.room_around(reference, places);
            if room.iter().all(|own| *own > NEAR_MM) {
                continue;
            }
            for to in placements(now, *home, within) {
                scratch.place_part(reference, to);
                let after = scratch.room_around(reference, places);
                let more = room
                    .iter()
                    .zip(&after)
                    .map(|(was, is)| is.min(NEAR_MM) - was.min(NEAR_MM));
                let gain: f64 = more.sum();
                let is_turned = to.rotation != now.rotation;
                let far = distance(to.at, now.at);
                if (gain > SAME_MM || is_turned) && scratch.obstacles(reference, movable).is_some()
                {
                    let step = Step::Move {
                        reference: reference.clone(),
                        to,
                    };
                    moves.push((gain - far / 4.0, step));
                }
            }
            scratch.place_part(reference, now);
        }
        moves.sort_by(|one, other| other.0.total_cmp(&one.0));
        steps.extend(moves.into_iter().map(|own| own.1));
        steps.truncate(STEPS);
        steps
    }

    /// How far a part is from each place.
    fn room_around(&self, reference: &str, places: &[Point]) -> Vec<f64> {
        let places = places.iter().map(|&center| {
            let dot = Outline::Circle {
                center,
                radius: 0.0,
            };
            let pads = self.part_shapes(reference);
            let pads = pads.filter(|shape| shape.source == Source::Pad);
            let gaps = pads.map(|pad| filled_separation(&dot, &pad.occupied).distance);
            gaps.fold(f64::MAX, f64::min)
        });
        places.collect()
    }

    /// The tracks and vias in the way of a part at its place. None when there
    /// is something else that does not go away.
    fn obstacles(&self, reference: &str, movable: &Movable) -> Option<BTreeSet<Piece>> {
        let mut measures = self.check_part(reference).measures;
        measures.retain(Measure::broken);
        let pieces = measures.iter().map(|own| movable.piece(self, own.other?));
        pieces.collect()
    }

    /// Put a part at another place: the tracks and vias that have to go.
    fn shift(
        &mut self,
        reference: &str,
        to: Placement,
        movable: &Movable,
    ) -> Option<BTreeSet<Piece>> {
        let pieces = |draft: &Self| -> BTreeSet<Piece> {
            let attached = draft.attached(reference).into_iter();
            attached
                .filter_map(|own| movable.piece(draft, own.0))
                .collect()
        };
        let was = pieces(self);
        self.put(Change::Move {
            reference: reference.into(),
            to,
        });
        let mut taken = self.obstacles(reference, movable)?;
        // A via under a pad would drink the solder.
        let is = pieces(self);
        let vias = is.difference(&was).filter(|own| self.is_a_via(**own));
        taken.extend(vias.copied());
        taken.extend(was.difference(&is).copied());
        Some(taken)
    }

    fn is_a_via(&self, piece: Piece) -> bool {
        let shapes = self.shapes_of(piece).into_iter();
        let mut shapes = shapes.map(|index| &self.board().shapes[index]);
        shapes.any(|shape| shape.source == Source::Via)
    }

    /// The tracks and vias that come close to a point, on any layer.
    fn pieces_around(&self, at: Point, radius: f64, movable: &Movable) -> BTreeSet<Piece> {
        let dot = Outline::Circle {
            center: at,
            radius: 0.0,
        };
        let shapes = self.board().shapes.iter().enumerate();
        let near = shapes.filter(|(_, shape)| {
            matches!(shape.source, Source::Track | Source::Via)
                && filled_separation(&dot, &shape.occupied).distance < radius
        });
        near.filter_map(|(index, _)| movable.piece(self, index))
            .collect()
    }

    /// Take pieces away, and what leads only to them.
    fn lift_stretches(&mut self, pieces: BTreeSet<Piece>, movable: &Movable) {
        let mut queue: VecDeque<Piece> = pieces.into_iter().collect();
        while let Some(piece) = queue.pop_front() {
            if !self.has(piece) {
                continue;
            }
            let net = self.net_of(piece);
            let ends = self.ends_of(piece);
            self.take(piece);
            let Some(net) = net else {
                continue;
            };
            for (at, layer) in ends {
                queue.extend(self.loose_at(at, layer.as_deref(), &net, movable));
            }
        }
    }

    fn net_of(&self, piece: Piece) -> Option<String> {
        let first = self.shapes_of(piece).into_iter().next()?;
        self.board().shapes[first].net.clone()
    }

    /// The one track or via that is still at a point and ends there, with
    /// nothing else of its net to hold it.
    fn loose_at(
        &self,
        at: Point,
        layer: Option<&str>,
        net: &str,
        movable: &Movable,
    ) -> Option<Piece> {
        let layers = self.base().copper_layers.iter().map(String::as_str);
        let layers = layers.filter(|own| layer.is_none_or(|layer| layer == *own));
        let there = layers.flat_map(|layer| self.copper_at(at, layer, net));
        let there: Option<BTreeSet<Piece>> =
            there.map(|index| movable.piece(self, index)).collect();
        let there: Vec<Piece> = there?.into_iter().collect();
        let [piece] = there[..] else {
            return None;
        };
        let ends = self.ends_of(piece);
        let is_end = ends.iter().any(|end| distance(end.0, at) < SAME_MM);
        // A via with tracks on other layers still leads somewhere.
        let others = || {
            let layers = self.base().copper_layers.iter();
            let all = layers.flat_map(|layer| self.copper_at(at, layer, net));
            all.filter(|&index| movable.piece(self, index) != Some(piece))
                .count()
        };
        (is_end && (!self.is_a_via(piece) || others() < 2)).then_some(piece)
    }
}

/// Where a part may go from its place, not farther than `within` from home.
fn placements(now: Placement, home: Placement, within: f64) -> Vec<Placement> {
    let turned = [180.0, 90.0, 270.0].map(|more| Placement {
        rotation: (now.rotation + more) % 360.0,
        ..now
    });
    let mut found = turned.to_vec();
    for stride in STRIDES_MM {
        for eighth in 0..8 {
            let (sin, cos) = (f64::from(eighth) * 45.0).to_radians().sin_cos();
            // Whoever moves it there gives these numbers.
            let at = Point::new(
                round_mm(now.at.x + stride * cos),
                round_mm(now.at.y + stride * sin),
            );
            if distance(at, home.at) <= within + SAME_MM {
                found.push(Placement { at, ..now });
            }
        }
    }
    found
}

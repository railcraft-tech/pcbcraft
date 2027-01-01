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
use super::engine::{bytes_alone, Left, Wanted, BYTES};
use super::field::grids;
use super::pieces::{Lifted, Movable, Piece, Stay};
use super::sizes::Used;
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
/// Steps that are compared with each other. They are tried at the same time, or as
/// many of them as fit in this memory.
const TOGETHER: usize = 4;
const MEMORY: usize = 3_000_000_000;
/// The share of all time that one step may take.
const SLICE: f64 = 0.06;
/// The part of a trial that the net itself may take. The rest is for those that
/// the step took apart.
const OWN: f64 = 0.5;
/// What a via counts in millimetres of track, as for the router.
const VIA_MM: f64 = 1.5;
/// What a millimetre counts that another net has less, such as a second way of a
/// supply. It has to be worth more than what it saves.
const LESS: f64 = 10.0;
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
    /// The copper of nets that a step took apart, to make it again as it was, now
    /// or in a later step.
    had: BTreeMap<String, Used>,
    score: Score,
}

impl Stage {
    fn of(draft: Draft, start: &Draft, had: BTreeMap<String, Used>) -> Self {
        let open = draft.open_pieces();
        let shorter = draft.since(&start.items, start.next).shorter();
        let score = Score {
            shorter_mm: shorter.values().sum(),
            ..draft.score(&open)
        };
        Self {
            draft,
            open,
            had,
            score,
        }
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

impl Taken {
    /// Whether no net has less than before.
    fn is_clean(&self, before: &Stage) -> bool {
        self.stage.score.shorter_mm <= before.score.shorter_mm
    }
}

/// One run of the loop.
struct Run<'a> {
    options: &'a ImproveOptions,
    start: &'a Draft,
    /// The parts that may move, and where they were at the start.
    movers: Vec<(String, Placement)>,
    left: Left<'a>,
    /// How many steps are tried at the same time.
    at_once: usize,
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
        let places = now
            .draft
            .narrow_places(&now.draft.wanted(net, &now.had), route)?;
        let within = self.options.within;
        let steps = now.draft.steps(&places, &self.movers, within, movable);
        let (mut best, mut aside) = (None, None);
        // The first one needs no room, so nothing else is tried beside it.
        let (alone, rest) = steps.split_at(1);
        for some in std::iter::once(alone).chain(rest.chunks(TOGETHER)) {
            let (left, start) = (self.left, self.start);
            if left() <= 0.0 {
                break;
            }
            self.tried += some.len();
            let found = some.chunks(self.at_once).flat_map(|some| {
                std::thread::scope(|scope| {
                    let trials = some.iter().map(|step| {
                        let trial = move || now.trial(step, net, (route, movable, start), left);
                        scope.spawn(trial)
                    });
                    let trials: Vec<_> = trials.collect();
                    let trials = trials.into_iter();
                    let ends = trials.map(|trial| trial.join().expect("a trial does not panic"));
                    ends.collect::<Vec<Result<Option<Stage>, GeometryError>>>()
                })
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
            if let Some(own) = taken.take_if(|own| !own.is_clean(now)) {
                taken = self.spared(own, now)?;
            }
            // One that leaves a net with less waits for a better one.
            best = better(best, taken);
            if best.as_ref().is_some_and(|own| own.is_clean(now)) {
                break;
            }
        }
        match best {
            Some(best) => Ok((Some(best), None)),
            None => Ok((None, aside)),
        }
    }

    /// The same step again, with the nets left alone that have less after it. The
    /// better of both.
    fn spared(&mut self, own: Taken, now: &Stage) -> Result<Option<Taken>, GeometryError> {
        let route = &self.options.route;
        let shorter = own.stage.draft.since(&now.draft.items, now.draft.next);
        let shorter = shorter.shorter().into_keys();
        let keep: BTreeSet<String> = route.keep.iter().cloned().chain(shorter).collect();
        let movable = Movable::all_but(Stay::of(keep.clone(), None), &now.draft);
        let route = RouteOptions {
            keep: keep.into_iter().collect(),
            ..route.clone()
        };
        self.tried += 1;
        let with = (&route, &movable, self.start);
        let stage = now.trial(&own.step, &own.net, with, self.left)?;
        let again = stage.map(|stage| Taken {
            net: own.net.clone(),
            step: own.step.clone(),
            stage,
        });
        Ok(better(Some(own), again))
    }
}

impl Stage {
    /// What a step leads to. After the net itself, all that the step took away goes
    /// back to where it was, as far as there is still room, and only what is then
    /// open is routed again, as wide as it was. None when the step cannot be made.
    fn trial(
        &self,
        step: &Step,
        net: &str,
        (options, movable, beginning): (&RouteOptions, &Movable, &Draft),
        left: Left,
    ) -> Result<Option<Self>, GeometryError> {
        let mut draft = self.draft.clone();
        let first = draft.next;
        let taken = match step {
            Step::Route => BTreeSet::new(),
            Step::Clear { at, radius } => draft.pieces_around(*at, *radius, movable),
            Step::Move { reference, to } => match draft.shift(reference, *to, movable) {
                Some(taken) => taken,
                None => return Ok(None),
            },
        };
        let lifted = draft.lift_stretches(taken, movable);
        let mut had: BTreeMap<String, Used> = BTreeMap::new();
        for own in lifted.iter().filter(|own| own.net != net) {
            own.add_to(had.entry(own.net.clone()).or_default(), &draft);
        }
        // What a net had when it was taken apart first counts.
        had.extend(self.had.clone());

        let start = left();
        let until = (start - SLICE).max(0.0);
        let own_left = || ((left() - until) / (start - until)).max(0.0);
        let first_left = || ((own_left() - OWN) / (1.0 - OWN)).max(0.0);
        let bytes = BYTES / TOGETHER;
        let own = draft.wanted(net, &had);
        let own_time: Left = if lifted.is_empty() {
            &own_left
        } else {
            &first_left
        };
        draft.connect_all(vec![own], options, (own_time, bytes))?;
        draft.lay_all_back(lifted, movable);

        let open = draft.open_pieces().into_iter();
        let more = open.filter(|(own, pieces)| {
            own != net && self.open.get(own).is_none_or(|was| was < pieces)
        });
        let more: Vec<String> = more.map(|own| own.0).collect();
        if !more.is_empty() {
            let wanted = more.iter().map(|net| draft.wanted(net, &had));
            let wanted: Vec<Wanted> = wanted.collect();
            draft.connect_all(wanted, options, (&own_left, bytes))?;
        }
        let nets: Vec<String> = more.into_iter().chain([net.to_string()]).collect();
        draft.finish_returns(&nets, options, first)?;
        Ok(Some(Self::of(draft, beginning, had)))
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
    /// How much less the nets have that are shorter than at the start.
    shorter_mm: f64,
}

impl Score {
    fn price(&self) -> f64 {
        self.length_mm + VIA_MM * self.vias as f64 + LESS * self.shorter_mm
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
        let beginning = self.clone();
        let mut run = Run {
            options,
            start: &beginning,
            movers: self.movers(options)?,
            left,
            at_once: self.at_once(&options.route)?,
            tried: 0,
            seen: BTreeSet::new(),
        };
        let start = Stage::of(self.clone(), &beginning, BTreeMap::new());
        let before = start.score;
        let (end, steps, in_time) = run.go(start)?;
        let open = end.asked(&options.nets);
        *self = end.draft;
        self.tidy(beginning.next);
        self.as_one_step(beginning.next);
        let parts = run.movers.iter().filter_map(|(reference, home)| {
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
        let parts: Vec<Value> = parts.collect();
        let mut answer = self.since(&beginning.items, beginning.next).json();
        let moved = answer["moved"].as_array().into_iter().flatten();
        let narrower = moved.filter_map(|net| self.narrower(net.as_str()?));
        answer["narrower"] = narrower.collect();
        let violations = self.violations();
        answer["ok"] = json!(open.is_empty() && violations.is_empty());
        answer["violations"] = json!(violations);
        answer["before"] = before.json();
        answer["after"] = end.score.json();
        answer["steps"] = json!(steps);
        answer["parts"] = json!(parts);
        let still: Vec<&String> = open.iter().collect();
        self.add_hints(&mut answer, &still, &options.route);
        answer["open"] = json!(open);
        answer["tried"] = json!(run.tried);
        answer["outOfTime"] = json!(!in_time);
        Ok(answer)
    }

    /// How many trials the memory is enough for, on the finest grid.
    fn at_once(&self, options: &RouteOptions) -> Result<usize, GeometryError> {
        let job = self.job(Vec::new(), options)?;
        let grids = grids(self.board(), &job.kit.pens).into_iter();
        let needs = grids.map(|grid| bytes_alone(&grid, job.layers.len(), &job.kit));
        let needs = needs.max().unwrap_or_default().max(1);
        Ok((MEMORY / needs).clamp(1, TOGETHER))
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
            shorter_mm: 0.0,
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

    /// To connect all of a net, as it was when that is known.
    fn wanted(&self, net: &str, had: &BTreeMap<String, Used>) -> Wanted {
        Wanted {
            had: had.get(net).cloned(),
            ..Wanted::all_of(net, &self.groups(net))
        }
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

    /// Where the cheapest way to connect a net does not fit. When nothing is in it, it
    /// cuts a pour that has to stay whole, somewhere on its way.
    fn narrow_places(
        &self,
        own: &Wanted,
        options: &RouteOptions,
    ) -> Result<Vec<Point>, GeometryError> {
        let mut once = false;
        let (_, reason) =
            self.still_open(own, options, &mut || !std::mem::replace(&mut once, true))?;
        let Some(reason) = reason else {
            return Ok(Vec::new());
        };
        let measures = reason.laid.iter().flat_map(|own| &own.1);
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

    pub(super) fn is_a_via(&self, piece: Piece) -> bool {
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
    fn lift_stretches(&mut self, pieces: BTreeSet<Piece>, movable: &Movable) -> Vec<Lifted> {
        let mut queue: VecDeque<Piece> = pieces.into_iter().collect();
        let mut lifted = Vec::new();
        while let Some(piece) = queue.pop_front() {
            if !self.has(piece) {
                continue;
            }
            if let Some(own) = self.lift_piece(piece) {
                queue.extend(self.loose_beside(&own, movable));
                lifted.push(own);
            }
        }
        lifted
    }

    /// Put back what still has its place, but no way that is not whole any more.
    fn lay_all_back(&mut self, lifted: Vec<Lifted>, movable: &Movable) {
        let mut gone: Vec<Lifted> = Vec::new();
        for own in lifted.into_iter().rev() {
            if !self.lay_back(&own) {
                gone.push(own);
            }
        }
        let loose = gone.iter();
        let loose = loose.flat_map(|own| self.loose_beside(own, movable));
        let loose: BTreeSet<Piece> = loose.collect();
        self.lift_stretches(loose, movable);
    }

    /// What leads only to a piece that is gone.
    fn loose_beside(&self, gone: &Lifted, movable: &Movable) -> Vec<Piece> {
        let ends = gone.ends.iter();
        let loose =
            ends.filter_map(|(at, layer)| self.loose_at(*at, layer.as_deref(), &gone.net, movable));
        loose.collect()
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

//! Attempts on a draft: blocks of changes that stay together or not at all,
//! and what became of each, so the next try can start from what was in the way.

use std::collections::BTreeSet;
use std::sync::Arc;

use pcbcraft_domain::geometry::{
    overlap_depth, Change, GeometryError, Locks, Pick, Point, Pour, Shape, Source,
};
use pcbcraft_domain::names::unknown;
use serde_json::{json, Value};

use super::check::{Candidate, Measure};
use super::draft::{length, point_json, Draft, DraftItem, MoveTo, Open};
use super::dump::round_mm;

/// Obstacles listed for one attempt.
const OBSTACLES: usize = 3;
/// Attempts a report lists of those that fit, and of those that do not.
const LISTED: usize = 8;
/// Obstacles a report sums up.
const SUMMED: usize = 5;

/// Why a block ended before its last line.
#[derive(Debug, Clone, PartialEq)]
pub enum Stop {
    Blocked(Box<Refusal>),
    /// The block itself turned the result down.
    Rejected(String),
}

/// A change that was not added, and what stood in its way.
#[derive(Debug, Clone, PartialEq)]
pub struct Refusal {
    /// What the block had added before.
    before: Vec<Change>,
    change: Change,
    /// The worst first.
    obstacles: Vec<Obstacle>,
}

#[derive(Debug, Clone, PartialEq)]
struct Obstacle {
    /// The object in words, the same for every attempt it stops.
    what: String,
    rule: &'static str,
    /// How much farther away the change would have to be.
    missing: f64,
    at: Option<Point>,
}

impl Obstacle {
    fn json(&self) -> Value {
        json!({
            "what": self.what,
            "rule": self.rule,
            "missingMm": round_mm(self.missing),
            "at": self.at.map(point_json),
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
enum End {
    Fits {
        length: f64,
        vias: usize,
        margin: Value,
        /// Rules broken by changes that were forced.
        broken: usize,
        /// Nets it took tracks from and left in more pieces than the board.
        opens: Vec<String>,
    },
    Stopped(Stop),
    /// Every change fits, but the net is still in several pieces.
    Apart {
        net: String,
        separate: Value,
    },
}

/// One block and how it ended.
#[derive(Debug, Clone, PartialEq)]
pub struct Attempt {
    name: String,
    /// The changes it added, also when they were taken back.
    changes: Vec<Change>,
    /// The step of `undo` that each of them was in.
    steps: Vec<u32>,
    /// The ids they have in the draft, while they are in it.
    ids: Vec<u32>,
    /// Earlier changes that it took back.
    removed: Vec<u32>,
    end: End,
}

impl Attempt {
    pub(super) fn fits(&self) -> bool {
        matches!(self.end, End::Fits { .. })
    }

    /// Few vias before a short way, and of equal ways the one with more room.
    /// What leaves a connection open comes after those, and what breaks a rule
    /// last.
    fn rank(&self) -> ([usize; 3], f64, f64) {
        match &self.end {
            End::Fits {
                length,
                vias,
                margin,
                broken,
                opens,
            } => {
                let room = margin["marginMm"].as_f64().unwrap_or(f64::MAX);
                let counts = [*broken, opens.len(), *vias];
                (counts, (length * 100.0).round(), -room)
            }
            _ => ([usize::MAX; 3], self.missing(), 0.0),
        }
    }

    /// The shortfall that stopped it. Attempts that ended otherwise come last.
    fn missing(&self) -> f64 {
        match &self.end {
            End::Stopped(Stop::Blocked(refusal)) => refusal.missing(),
            _ => f64::MAX,
        }
    }

    pub(super) fn changes(&self) -> &[Change] {
        &self.changes
    }

    pub(super) fn name(&self) -> &str {
        &self.name
    }

    /// The change that did not fit, and where.
    pub(super) fn blocked(&self) -> Option<(&Change, Option<Point>)> {
        match &self.end {
            End::Stopped(Stop::Blocked(refusal)) => Some((
                &refusal.change,
                refusal.obstacles.iter().find_map(|obstacle| obstacle.at),
            )),
            _ => None,
        }
    }
}

impl Refusal {
    fn missing(&self) -> f64 {
        self.obstacles
            .first()
            .map_or(0.0, |obstacle| obstacle.missing)
    }
}

/// How an attempt is made.
#[derive(Debug, Clone, Default)]
pub struct AttemptOptions {
    /// Nets that must be in one piece at the end, pours included.
    pub joins: Vec<String>,
    /// Take the changes back even when they fit, to compare with others.
    pub only_try: bool,
}

/// Why the function of a block did not come to its end.
#[derive(Debug)]
pub enum Interrupted<E> {
    Stopped(Stop),
    /// Anything else, such as a net that does not exist. It is not an answer
    /// about the board, so it ends the attempt with an error.
    Failed(E),
}

impl Draft {
    /// A draft of no board, in the place of one that was taken away.
    pub fn nothing() -> Self {
        Self::new(Default::default(), Default::default())
    }

    /// Whether changes that do not fit end a block now.
    pub fn in_attempt(&self) -> bool {
        self.block.is_some()
    }

    /// The change that was just refused inside a block.
    pub fn take_refusal(&mut self) -> Option<Box<Refusal>> {
        self.block.as_mut()?.refused.take()
    }

    /// Run `work` on this draft as one block. Its changes stay when all of
    /// them fit; otherwise the draft is as it was. `work` gets the draft and
    /// gives it back, whatever happened.
    pub fn attempt<E: From<GeometryError>>(
        &mut self,
        name: &str,
        options: &AttemptOptions,
        work: impl FnOnce(Draft) -> (Draft, Result<(), Interrupted<E>>),
    ) -> Result<Value, E> {
        for net in &options.joins {
            self.base.known_net(net)?;
        }
        let mark = self.next;
        let before = self.items.clone();
        let outer = self.block.take();
        let earlier = std::mem::take(&mut self.attempts);
        let mut empty = Draft::new(Arc::clone(&self.base), Arc::clone(&self.rules));
        empty.next = mark;
        let mut own = std::mem::replace(self, empty);
        own.block = Some(Block {
            mark,
            refused: None,
        });
        let (own, result) = work(own);
        // The function may have put another draft in place of its own.
        let same = own.block.as_ref().is_some_and(|block| block.mark == mark)
            && Arc::ptr_eq(&own.base, &self.base);
        let result = if same {
            *self = own;
            result
        } else {
            Err(Interrupted::Failed(E::from(GeometryError::Unknown(
                "the function of an attempt put another draft in place of its own".into(),
            ))))
        };
        let nested = std::mem::replace(&mut self.attempts, earlier);
        self.block = outer;

        let stopped = match result {
            Ok(()) => None,
            Err(Interrupted::Stopped(stop)) => Some(stop),
            Err(Interrupted::Failed(error)) => {
                self.restore(&before, mark);
                return Err(error);
            }
        };
        let attempt = self.ended(name, &before, mark, stopped, &options.joins);
        let keep = attempt.fits() && !options.only_try;
        if !keep {
            self.restore(&before, mark);
        }
        self.attempts.push(attempt);
        self.attempts.extend(nested.into_iter().map(|mut inner| {
            inner.name = format!("{name} / {}", inner.name);
            inner
        }));
        let at = self.attempts.len() - 1;
        let at = (0..=at)
            .rev()
            .find(|&at| self.attempts[at].name == name)
            .expect("it was just added");
        Ok(self.attempt_json(&self.attempts[at]))
    }

    fn ended(
        &self,
        name: &str,
        before: &[DraftItem],
        mark: u32,
        stopped: Option<Stop>,
        joins: &[String],
    ) -> Attempt {
        let own: Vec<&DraftItem> = self.items.iter().filter(|item| item.id >= mark).collect();
        let mut changes: Vec<Change> = own.iter().map(|item| item.change.clone()).collect();
        let end = if let Some(stop) = stopped {
            // A function that was given the draft worked on a copy.
            if let Stop::Blocked(refusal) = &stop {
                changes.clone_from(&refusal.before);
            }
            End::Stopped(stop)
        } else if let Some((net, joined)) = joins
            .iter()
            .map(|net| (net, self.joined(net)))
            .find(|(_, joined)| joined["withPours"] != true)
        {
            End::Apart {
                net: net.clone(),
                separate: joined["separate"].clone(),
            }
        } else {
            let mut total = 0.0;
            let mut vias = 0;
            let mut broken = 0;
            let mut measured = Vec::new();
            let mut opens = BTreeSet::new();
            for item in &own {
                match &item.change {
                    Change::Track { points, .. } => total += length(points),
                    Change::Via { .. } => vias += 1,
                    Change::Move { .. }
                    | Change::Keepout { .. }
                    | Change::Zone(_)
                    | Change::Print(_) => {}
                    Change::Unroute { ids } => opens.extend(self.nets_of(ids)),
                }
                let measures = self.check_item(item).measures;
                broken += measures.iter().filter(|measure| measure.broken()).count();
                measured.push((item.id, measures));
            }
            let mut margin = self.smallest(measured);
            // The number of a change that may be gone in a moment.
            if let Some(margin) = margin.as_object_mut() {
                margin.remove("change");
            }
            opens.retain(|net| self.opens(net) == Open::Yes);
            End::Fits {
                length: total,
                vias,
                margin,
                broken,
                opens: opens.into_iter().map(str::to_string).collect(),
            }
        };
        let gone = |item: &&DraftItem| !self.items.iter().any(|left| left.id == item.id);
        Attempt {
            name: name.into(),
            changes,
            steps: own.iter().map(|item| item.batch).collect(),
            ids: own.iter().map(|item| item.id).collect(),
            removed: before.iter().filter(gone).map(|item| item.id).collect(),
            end,
        }
    }

    /// Back to the changes in `before`, without those from `mark` on.
    fn restore(&mut self, before: &[DraftItem], mark: u32) {
        while self.items.last().is_some_and(|item| item.id >= mark) {
            self.undo();
        }
        if self.items == before {
            return;
        }
        // The block took back something from before it.
        let mut fresh = Draft::new(Arc::clone(&self.base), Arc::clone(&self.rules));
        for item in before {
            fresh.next = item.id;
            fresh.put(item.change.clone());
            fresh.items.last_mut().expect("it was put there").batch = item.batch;
        }
        fresh.next = self.next;
        fresh.attempts = std::mem::take(&mut self.attempts);
        fresh.block = self.block.take();
        *self = fresh;
    }

    /// Put an attempt that fits on the draft: the one with this name, or the
    /// best one. `None` when none fits. It is checked again, because the
    /// draft may have changed since.
    pub fn choose(&mut self, name: Option<&str>) -> Result<Option<Value>, GeometryError> {
        let found = match name {
            Some(name) => {
                let found = self.attempts.iter().rposition(|one| one.name == name);
                let names: Vec<&str> = self.attempts.iter().map(|one| one.name.as_str()).collect();
                let at = found
                    .ok_or_else(|| GeometryError::Unknown(unknown("attempt", name, &names)))?;
                if !self.attempts[at].fits() {
                    let line = self.line(&self.attempts[at]);
                    return Err(GeometryError::Unknown(format!(
                        "'{name}' does not fit: {line}"
                    )));
                }
                Some(at)
            }
            None => self
                .ranked()
                .into_iter()
                .find(|&at| self.attempts[at].fits()),
        };
        let Some(at) = found else { return Ok(None) };
        let chosen = self.attempts[at].clone();
        if self.kept(&chosen) {
            return Ok(Some(self.attempt_json(&chosen)));
        }
        let (before, mark) = (self.items.clone(), self.next);
        for id in &chosen.removed {
            if self.items.iter().any(|item| item.id == *id) {
                self.remove(*id)?;
            }
        }
        let force = matches!(&chosen.end, End::Fits { broken, .. } if *broken > 0);
        let mut steps = chosen.steps.iter();
        let mut made: Vec<(usize, u32)> = Vec::new();
        for changes in chosen
            .changes
            .chunk_by(|one, next| is_move(one) && is_move(next))
        {
            let (first, next) = (self.items.len(), self.next);
            let answer = self.apply(changes, force)?;
            if answer["added"] != true {
                let first = answer["violations"][0].clone();
                self.restore(&before, mark);
                return Err(GeometryError::Unknown(format!(
                    "'{}' does not fit any more, the draft has changed since: {first}",
                    chosen.name
                )));
            }
            if is_move(&changes[0]) {
                // Together they fit. Now one by one, as they were made.
                self.undo();
                self.next = next;
                for change in changes {
                    self.put(change.clone());
                }
            }
            let own: Vec<u32> = steps.by_ref().take(changes.len()).copied().collect();
            made.extend((first..self.items.len()).zip(own));
        }
        for step in made.chunk_by(|(_, one), (_, next)| one == next) {
            let first = self.items[step[0].0].id;
            for (at, _) in step {
                self.items[*at].batch = first;
            }
        }
        let ids = self.items.iter().map(|item| item.id);
        self.attempts[at].ids = ids.filter(|id| *id >= mark).collect();
        Ok(Some(self.attempt_json(&self.attempts[at])))
    }

    /// Make changes again: one, or moves that may only fit together.
    fn apply(&mut self, changes: &[Change], force: bool) -> Result<Value, GeometryError> {
        match &changes[0] {
            Change::Track {
                net,
                layer,
                width,
                points,
            } => {
                let track = Candidate::Track {
                    points: points.clone(),
                    layer: layer.clone(),
                    width: Some(*width),
                };
                self.add(net, &track, force)
            }
            Change::Via {
                net,
                at,
                diameter,
                drill,
            } => {
                let via = Candidate::Via {
                    at: *at,
                    diameter: Some(*diameter),
                    drill: Some(*drill),
                };
                self.add(net, &via, force)
            }
            Change::Move { .. } => {
                let mut moves: Vec<(&str, MoveTo)> = Vec::new();
                for change in changes {
                    if let Change::Move { reference, to } = change {
                        moves.retain(|(earlier, _)| earlier != reference);
                        // It was agreed to when the attempt made it.
                        let to = MoveTo {
                            locks: Locks::Override,
                            ..(*to).into()
                        };
                        moves.push((reference, to));
                    }
                }
                self.move_parts(&moves, force)
            }
            Change::Keepout { layers, points } => self.keepout(layers, points),
            Change::Zone(pour) => Ok(self.add_zone(Pour::clone(pour))),
            Change::Print(change) => Ok(self.put_print(change.clone())),
            Change::Unroute { ids } => {
                // What an other change took away since is gone either way.
                let gone = self.gone();
                let gone: Vec<&str> = gone
                    .iter()
                    .map(|&item| self.base.copper[item].id.as_str())
                    .collect();
                let mut ids = ids.clone();
                ids.retain(|id| !gone.contains(&id.as_str()));
                let mut answer = self.unroute(Pick::Ids(&ids), Locks::Override)?;
                answer["added"] = json!(true);
                Ok(answer)
            }
        }
    }

    /// Remember a change that was refused, when a block has to end for it.
    pub(super) fn refuse(&mut self, change: &Change, measures: &[Measure]) {
        let Some(mark) = self.block.as_ref().map(|block| block.mark) else {
            return;
        };
        let own: Vec<Shape> = match change {
            Change::Move { reference, .. } => self.part_shapes(reference).cloned().collect(),
            _ => change.shapes(&self.base.copper_layers, &self.rules),
        };
        let mut obstacles: Vec<Obstacle> = Vec::new();
        for measure in measures.iter().filter(|measure| measure.broken()) {
            let obstacle = Obstacle {
                what: self.obstacle_name(measure, mark),
                rule: measure.rule,
                missing: self.missing(&own, measure),
                at: measure.at,
            };
            match obstacles.iter_mut().find(|one| one.what == obstacle.what) {
                Some(one) if one.missing >= obstacle.missing => {}
                Some(one) => *one = obstacle,
                None => obstacles.push(obstacle),
            }
        }
        obstacles.sort_by(|left, right| right.missing.total_cmp(&left.missing));
        let own_items = self.items.iter().filter(|item| item.id >= mark);
        let refusal = Refusal {
            before: own_items.map(|item| item.change.clone()).collect(),
            change: change.clone(),
            obstacles,
        };
        if let Some(block) = &mut self.block {
            block.refused = Some(Box::new(refusal));
        }
    }

    /// How much farther away the change would have to be. What overlaps has
    /// to move out first, which a gap of 0 does not say.
    fn missing(&self, own: &[Shape], measure: &Measure) -> f64 {
        let short = measure.required - measure.gap;
        let Some(other) = measure.other.map(|index| &self.board.shapes[index]) else {
            return short;
        };
        if measure.gap > 0.0 || other.source == Source::Edge {
            return short;
        }
        let meets = |shape: &&Shape| {
            shape.layer == other.layer
                || shape.source == Source::Hole
                || other.source == Source::Hole
        };
        let depth = own
            .iter()
            .filter(meets)
            .map(|shape| overlap_depth(&shape.occupied, &other.occupied))
            .fold(0.0, f64::max);
        short + depth
    }

    fn obstacle_name(&self, measure: &Measure, mark: u32) -> String {
        let Some(index) = measure.other else {
            return format!(
                "the {} rule, {} mm of {} mm",
                measure.rule,
                round_mm(measure.gap),
                round_mm(measure.required)
            );
        };
        let shape = &self.board.shapes[index];
        let net = shape.net.as_deref().filter(|net| !net.is_empty());
        let of_net = |what: &str| match net {
            Some(net) => format!("{what} of {net}"),
            None => format!("{what} without a net"),
        };
        let name = match (shape.source, shape.reference.as_deref()) {
            (Source::Pad, Some(part)) => {
                let pad = format!("pad {part}.{}", shape.pad.as_deref().unwrap_or("?"));
                net.map_or(pad.clone(), |net| format!("{pad} ({net})"))
            }
            (Source::Edge, _) => "the board edge".into(),
            (Source::Keepout, _) => "a keepout".into(),
            (source, Some(part)) => format!("{} of {part}", source.as_str()),
            (Source::Hole, None) => match net {
                Some(net) => format!("the hole of a {net} via"),
                None => "a hole".into(),
            },
            (source, None) => of_net(source.as_str()),
        };
        match self.owners(None).of(index) {
            Some(id) if id >= mark => format!("{name} from the same attempt"),
            Some(id) => format!("change {id}, {name}"),
            None => name,
        }
    }

    pub(super) fn kept(&self, attempt: &Attempt) -> bool {
        attempt.fits()
            && attempt
                .ids
                .iter()
                .all(|id| self.items.iter().any(|item| item.id == *id))
    }

    /// The attempts from the best to the one that failed by most.
    pub(super) fn ranked(&self) -> Vec<usize> {
        let mut order: Vec<usize> = (0..self.attempts.len()).collect();
        order.sort_by(|&left, &right| {
            let (left, right) = (self.attempts[left].rank(), self.attempts[right].rank());
            (left.0.cmp(&right.0))
                .then(left.1.total_cmp(&right.1))
                .then(left.2.total_cmp(&right.2))
        });
        order
    }

    /// Every attempt in the order they were made.
    pub fn attempts_json(&self) -> Vec<Value> {
        let all = self.attempts.iter();
        all.map(|attempt| self.attempt_json(attempt)).collect()
    }

    pub fn attempts(&self) -> &[Attempt] {
        &self.attempts
    }

    fn result(&self, attempt: &Attempt) -> &'static str {
        match &attempt.end {
            End::Fits { .. } if self.kept(attempt) => "kept",
            End::Fits { .. } => "fits",
            End::Stopped(Stop::Blocked(_)) => "blocked",
            End::Stopped(Stop::Rejected(_)) => "rejected",
            End::Apart { .. } => "not joined",
        }
    }

    fn attempt_json(&self, attempt: &Attempt) -> Value {
        let mut value = json!({
            "unit": "mm",
            "name": attempt.name,
            "ok": attempt.fits(),
            "result": self.result(attempt),
            "pieces": attempt.changes.len(),
        });
        match &attempt.end {
            End::Fits {
                length,
                vias,
                margin,
                broken,
                opens,
            } => {
                value["lengthMm"] = json!(round_mm(*length));
                value["vias"] = json!(vias);
                value["smallestMargin"] = margin.clone();
                value["brokenRules"] = json!(broken);
                value["opens"] = json!(opens);
            }
            End::Stopped(Stop::Blocked(refusal)) => {
                value["blockedAt"] = json!(attempt.changes.len() + 1);
                value["change"] = self.change_json(&refusal.change);
                value["missingMm"] = json!(round_mm(refusal.missing()));
                let first = refusal.obstacles.iter().take(OBSTACLES);
                value["obstacles"] = first.map(Obstacle::json).collect();
            }
            End::Stopped(Stop::Rejected(reason)) => value["reason"] = json!(reason),
            End::Apart { net, separate } => {
                value["net"] = json!(net);
                value["separate"] = separate.clone();
            }
        }
        value
    }

    /// One attempt in a few words, without its name.
    fn line(&self, attempt: &Attempt) -> String {
        match &attempt.end {
            End::Fits {
                length,
                vias,
                margin,
                broken,
                opens,
            } => {
                let mut parts = vec![format!("{length:.2} mm"), plural(*vias, "via")];
                if *broken > 0 {
                    parts.push(format!("forced, breaks {}", plural(*broken, "rule")));
                } else if let Some(margin) = margin["marginMm"].as_f64() {
                    parts.push(format!("{} mm to spare", short(margin)));
                } else {
                    parts.push("over 1 mm to spare".into());
                }
                if !opens.is_empty() {
                    parts.push(format!("leaves {} open", opens.join(" and ")));
                }
                parts.join(", ")
            }
            End::Stopped(Stop::Blocked(refusal)) => {
                let what = match &refusal.change {
                    Change::Track { net, layer, .. } => format!("track of {net} on {layer}"),
                    Change::Via { net, at, .. } => format!("via of {net} at {}", place(*at)),
                    Change::Move { reference, .. } => format!("move of {reference}"),
                    Change::Unroute { .. } => "removed tracks".into(),
                    Change::Keepout { .. } => "keepout".into(),
                    Change::Print(_) => "text".into(),
                    Change::Zone(pour) => {
                        format!("zone of {}", pour.net.as_deref().unwrap_or("no net"))
                    }
                };
                let piece = attempt.changes.len() + 1;
                let Some(worst) = refusal.obstacles.first() else {
                    return format!("piece {piece}, {what}");
                };
                let mut line = format!("piece {piece}, {what}: {}", worst.what);
                if let Some(at) = worst.at {
                    line.push_str(&format!(" at {}", place(at)));
                    line.push_str(&format!(", {} mm too close", short(worst.missing)));
                }
                match refusal.obstacles.len() - 1 {
                    0 => {}
                    more => line.push_str(&format!(", and {more} more")),
                }
                line
            }
            End::Stopped(Stop::Rejected(reason)) => reason.clone(),
            End::Apart { net, separate } => {
                let groups = separate.as_array().map(Vec::as_slice).unwrap_or_default();
                let groups: Vec<String> = groups
                    .iter()
                    .take(4)
                    .map(|group| {
                        let pads = group.as_array().map(Vec::as_slice).unwrap_or_default();
                        let pads: Vec<&str> = pads.iter().filter_map(Value::as_str).collect();
                        match pads.len() {
                            0..=3 => pads.join(" "),
                            many => format!("{} +{}", pads[..2].join(" "), many - 2),
                        }
                    })
                    .collect();
                format!("{net} is still apart: {}", groups.join(" | "))
            }
        }
    }

    /// What was tried, as text to read: the best first, then those that
    /// failed by least, and what was in the way most often.
    pub fn report(&self) -> String {
        if self.attempts.is_empty() {
            return "No attempts yet.\n".into();
        }
        let order = self.ranked();
        let (fit, failed): (Vec<&Attempt>, Vec<&Attempt>) = order
            .iter()
            .map(|&at| &self.attempts[at])
            .partition(|attempt| attempt.fits());
        let kept = fit.iter().filter(|attempt| self.kept(attempt)).count();
        let mut text = format!(
            "{}: {} fit, {} do not. On the draft: {}.\n",
            plural(self.attempts.len(), "attempt"),
            fit.len(),
            failed.len(),
            if kept == 0 {
                "none".into()
            } else {
                kept.to_string()
            },
        );
        let shown: Vec<&&Attempt> = fit
            .iter()
            .take(LISTED)
            .chain(failed.iter().take(LISTED))
            .collect();
        let width = |of: &dyn Fn(&Attempt) -> usize| shown.iter().map(|one| of(one)).max();
        let name = width(&|one| one.name.chars().count()).unwrap_or(0).min(40);
        let result = width(&|one| self.result(one).len()).unwrap_or(0);
        for (group, what) in [(&fit, "that fit"), (&failed, "that do not fit")] {
            for attempt in group.iter().take(LISTED) {
                text.push_str(&format!(
                    "  {:name$}  {:result$}  {}\n",
                    attempt.name,
                    self.result(attempt),
                    self.line(attempt),
                ));
            }
            if group.len() > LISTED {
                text.push_str(&format!("  and {} more {what}\n", group.len() - LISTED));
            }
        }
        for (what, tries, least) in self.in_the_way() {
            text.push_str(&format!(
                "In the way: {what}, in {tries} of {} that do not fit, by {} mm at least\n",
                failed.len(),
                short(least),
            ));
        }
        text
    }

    /// What stopped more than one attempt, with how many and the least
    /// shortfall, the most frequent first.
    fn in_the_way(&self) -> Vec<(String, usize, f64)> {
        let mut found: Vec<(String, usize, f64)> = Vec::new();
        for attempt in &self.attempts {
            let End::Stopped(Stop::Blocked(refusal)) = &attempt.end else {
                continue;
            };
            for obstacle in &refusal.obstacles {
                match found.iter_mut().find(|one| one.0 == obstacle.what) {
                    Some(one) => {
                        one.1 += 1;
                        one.2 = one.2.min(obstacle.missing);
                    }
                    None => found.push((obstacle.what.clone(), 1, obstacle.missing)),
                }
            }
        }
        found.retain(|one| one.1 > 1);
        found.sort_by(|left, right| right.1.cmp(&left.1).then(left.2.total_cmp(&right.2)));
        found.truncate(SUMMED);
        found
    }
}

/// A block that is running.
#[derive(Debug, Clone)]
pub(super) struct Block {
    /// The first id of its changes.
    mark: u32,
    refused: Option<Box<Refusal>>,
}

fn plural(count: usize, what: &str) -> String {
    format!("{count} {what}{}", if count == 1 { "" } else { "s" })
}

/// Micrometres are enough to read.
fn short(mm: f64) -> String {
    format!("{:.3}", mm)
}

fn place(at: Point) -> String {
    format!("[{:.2}, {:.2}]", at.x, at.y)
}

fn is_move(change: &Change) -> bool {
    matches!(change, Change::Move { .. })
}

#[cfg(test)]
mod tests {
    use pcbcraft_domain::geometry::CopperItem;

    use super::super::draft::tests::{at, draft, track};
    use super::super::MoveTo;
    use super::*;

    type Outcome = Result<(), Interrupted<GeometryError>>;

    /// What the script layer does: a refused change ends the block.
    fn add(draft: &mut Draft, net: &str, candidate: &Candidate) -> Outcome {
        draft
            .add(net, candidate, false)
            .map_err(Interrupted::Failed)?;
        match draft.take_refusal() {
            Some(refusal) => Err(Interrupted::Stopped(Stop::Blocked(refusal))),
            None => Ok(()),
        }
    }

    fn run(
        draft: &mut Draft,
        name: &str,
        options: &AttemptOptions,
        work: impl FnOnce(&mut Draft) -> Outcome,
    ) -> Result<Value, GeometryError> {
        draft.attempt(name, options, |mut own| {
            let result = work(&mut own);
            (own, result)
        })
    }

    fn keep() -> AttemptOptions {
        AttemptOptions::default()
    }

    fn only_try() -> AttemptOptions {
        AttemptOptions {
            only_try: true,
            ..AttemptOptions::default()
        }
    }

    #[test]
    fn a_block_stays_whole_or_not_at_all() {
        let mut draft = draft();
        draft
            .add("GND", &track("F.Cu", &[(4.0, -6.0), (6.0, -6.0)]), false)
            .unwrap();
        let start = Arc::clone(draft.board());
        let blocked = run(&mut draft, "across", &keep(), |own| {
            add(own, "GND", &track("F.Cu", &[(-8.0, -4.0), (-6.0, -4.0)]))?;
            own.remove(1).unwrap();
            add(own, "GND", &track("F.Cu", &[(0.0, -2.0), (0.0, 2.0)]))
        })
        .unwrap();
        assert_eq!(blocked["result"], "blocked", "{blocked}");
        assert_eq!(blocked["blockedAt"], 2);
        assert_eq!(blocked["obstacles"][0]["what"], "track of SDA");
        // It crosses: out of the way first, and then the clearance.
        assert!(blocked["missingMm"].as_f64().unwrap() > 1.0, "{blocked}");
        assert_eq!(**draft.board(), *start, "also what the block took back");
        assert_eq!(draft.items_json()[0]["id"], 1);

        let kept = run(&mut draft, "beside", &keep(), |own| {
            add(own, "GND", &track("F.Cu", &[(-8.0, -4.0), (-6.0, -4.0)]))
        })
        .unwrap();
        assert_eq!(
            (&kept["ok"], &kept["result"], &kept["lengthMm"]),
            (&json!(true), &json!("kept"), &json!(2.0))
        );
        assert_eq!(draft.items().len(), 2);
        // Undone, it is no longer on the draft, and the list says so.
        draft.undo();
        assert_eq!(draft.attempts_json()[1]["result"], "fits");
        assert!(!draft.in_attempt());
    }

    #[test]
    fn an_error_is_not_an_answer_and_leaves_the_draft_as_it_was() {
        let mut draft = draft();
        let result = run(&mut draft, "typo", &keep(), |own| {
            add(own, "GND", &track("F.Cu", &[(-8.0, -4.0), (-6.0, -4.0)]))?;
            add(own, "GDN", &track("F.Cu", &[(-8.0, -2.0), (-6.0, -2.0)]))
        });
        assert!(result.unwrap_err().to_string().contains("GDN"));
        assert!(draft.is_empty() && draft.attempts().is_empty());
        let other = super::super::draft::tests::draft();
        let swapped = draft.attempt("swapped", &keep(), |_| {
            (other, Ok::<(), Interrupted<GeometryError>>(()))
        });
        assert!(swapped.unwrap_err().to_string().contains("another draft"));
    }

    #[test]
    fn a_net_that_must_be_joined_is_checked_at_the_end() {
        let options = AttemptOptions {
            joins: vec!["SDA".into()],
            ..AttemptOptions::default()
        };
        let mut draft = draft();
        let half = run(&mut draft, "half", &options, |own| {
            add(own, "SDA", &track("F.Cu", &[(1.0, 5.0), (1.0, 3.0)]))
        })
        .unwrap();
        assert_eq!(
            (&half["ok"], &half["result"]),
            (&json!(false), &json!("not joined"))
        );
        assert_eq!(half["net"], "SDA");
        let whole = run(&mut draft, "whole", &options, |own| {
            add(own, "SDA", &track("F.Cu", &[(1.0, 5.0), (1.0, 0.0)]))?;
            add(own, "SDA", &track("F.Cu", &[(-4.0, 5.0), (-4.0, 0.0)]))
        })
        .unwrap();
        assert_eq!(whole["result"], "kept", "{whole}");
        let unknown = AttemptOptions {
            joins: vec!["SDX".into()],
            ..AttemptOptions::default()
        };
        assert!(run(&mut draft, "typo", &unknown, |_| Ok(())).is_err());
    }

    #[test]
    fn the_best_of_several_is_chosen_and_checked_again() {
        let mut draft = draft();
        assert!(draft.choose(None).unwrap().is_none());
        let start = Arc::clone(draft.board());
        for (name, end) in [("long", 8.0), ("short", 6.0)] {
            let row = run(&mut draft, name, &only_try(), |own| {
                add(own, "GND", &track("F.Cu", &[(4.0, -4.0), (end, -4.0)]))
            });
            assert_eq!(row.unwrap()["result"], "fits");
        }
        assert_eq!(**draft.board(), *start);
        let mut taken = draft.clone();
        let chosen = draft.choose(None).unwrap().unwrap();
        assert_eq!(
            (&chosen["name"], &chosen["result"]),
            (&json!("short"), &json!("kept"))
        );
        assert_eq!(draft.items().len(), 1);
        draft.choose(None).unwrap();
        assert_eq!(draft.items().len(), 1, "it is there already");

        taken
            .add("VCC", &track("F.Cu", &[(7.0, -5.0), (7.0, -3.0)]), false)
            .unwrap();
        let late = taken.choose(Some("long")).unwrap_err().to_string();
        assert!(late.contains("does not fit any more"), "{late}");
        assert_eq!(taken.items().len(), 1);
        assert!(taken
            .choose(Some("shrt"))
            .unwrap_err()
            .to_string()
            .contains("short"));
    }

    #[test]
    fn blocks_inside_blocks_end_on_their_own() {
        let mut draft = draft();
        let row = run(&mut draft, "outer", &keep(), |own| {
            add(own, "GND", &track("F.Cu", &[(4.0, -4.0), (6.0, -4.0)]))?;
            let inner = run(own, "inner", &keep(), |own| {
                add(own, "GND", &track("F.Cu", &[(4.0, -5.0), (6.0, -5.0)]))?;
                add(own, "GND", &track("F.Cu", &[(0.0, -2.0), (0.0, 2.0)]))
            });
            assert_eq!(inner.unwrap()["result"], "blocked");
            add(own, "GND", &track("F.Cu", &[(4.0, -6.0), (6.0, -6.0)]))
        })
        .unwrap();
        assert_eq!((&row["name"], &row["pieces"]), (&json!("outer"), &json!(2)));
        let names: Vec<Value> = draft
            .attempts_json()
            .iter()
            .map(|one| json!([one["name"], one["result"]]))
            .collect();
        assert_eq!(
            names,
            [
                json!(["outer", "kept"]),
                json!(["outer / inner", "blocked"])
            ]
        );
    }

    #[test]
    fn a_report_puts_the_best_first_and_sums_up_the_obstacles() {
        let mut draft = draft();
        assert_eq!(draft.report(), "No attempts yet.\n");
        for (name, x) in [("left", -2.0), ("middle", 0.0)] {
            run(&mut draft, name, &keep(), |own| {
                add(own, "GND", &track("F.Cu", &[(x, -2.0), (x, 2.0)]))
            })
            .unwrap();
        }
        run(&mut draft, "far", &keep(), |own| {
            add(own, "GND", &track("F.Cu", &[(4.0, -4.0), (6.0, -4.0)]))
        })
        .unwrap();
        run(&mut draft, "own rule", &keep(), |_| {
            Err(Interrupted::Stopped(Stop::Rejected(
                "too close to R2".into(),
            )))
        })
        .unwrap();
        let report = draft.report();
        let lines: Vec<&str> = report.lines().collect();
        assert_eq!(lines[0], "4 attempts: 1 fit, 3 do not. On the draft: 1.");
        assert!(lines[1].starts_with("  far       kept"), "{report}");
        assert!(
            lines[2].contains("track of GND on F.Cu: track of SDA at ["),
            "{report}"
        );
        assert!(lines[4].ends_with("rejected  too close to R2"), "{report}");
        assert!(
            lines[5].starts_with("In the way: track of SDA, in 2 of 3"),
            "{report}"
        );
        for number in 0..30 {
            run(&mut draft, &format!("more {number}"), &only_try(), |own| {
                add(own, "GND", &track("F.Cu", &[(4.0, -6.0), (6.0, -6.0)]))
            })
            .unwrap();
        }
        assert!(draft.report().lines().count() < 20, "{}", draft.report());
    }

    #[test]
    fn a_way_that_first_removes_a_track_is_kept_whole_or_not_at_all() {
        let mut draft = draft();
        let start = Arc::clone(draft.board());
        let across = track("F.Cu", &[(0.0, -2.0), (0.0, 2.0)]);
        for (name, end) in [("too far", 3.4), ("across", 2.0)] {
            let row = run(&mut draft, name, &only_try(), |own| {
                own.unroute(Pick::Net("SDA"), Locks::Keep)
                    .map_err(Interrupted::Failed)?;
                // Over the place of the track, and then onto the pad of R2.
                add(own, "GND", &across)?;
                add(own, "GND", &track("F.Cu", &[(0.0, 2.0), (1.0, end + 1.0)]))
            });
            assert_eq!(row.unwrap()["ok"], name == "across");
            assert_eq!(**draft.board(), *start);
        }
        assert_eq!(draft.choose(None).unwrap().unwrap()["result"], "kept");
        assert_eq!(draft.items_json()[0]["kind"], "unroute");
        assert_eq!(draft.items().len(), 3);
        // Something else can have removed the track since.
        while draft.undo().is_some() {}
        draft.unroute(Pick::Part("R1"), Locks::Keep).unwrap();
        draft.choose(Some("across")).unwrap();
        assert_eq!(draft.gone().len(), 2);
    }

    #[test]
    fn a_way_that_leaves_a_net_open_comes_after_one_that_does_not() {
        let mut first = draft();
        let corners = [(-4.0, 5.0), (-4.0, 0.0), (1.0, 0.0), (1.0, 5.0)];
        add(&mut first, "SDA", &track("F.Cu", &corners)).unwrap();
        // The same board with that track in its file.
        let mut board = (*first.as_board()).clone();
        board.copper.push(CopperItem {
            id: "link".into(),
            shapes: board.shapes.len() - 3..board.shapes.len(),
            ends: [at(-4.0, 5.0), at(1.0, 5.0)],
            length_mm: 15.0,
            hold: None,
        });
        let mut draft = Draft::new(Arc::new(board), Arc::clone(&first.rules));
        let link = ["link".to_string()];
        for (name, corners) in [("open", &corners[..2]), ("joined", &corners[..])] {
            let row = run(&mut draft, name, &only_try(), |own| {
                own.unroute(Pick::Ids(&link), Locks::Keep)
                    .map_err(Interrupted::Failed)?;
                add(own, "SDA", &track("F.Cu", corners))
            });
            let opens = if name == "open" {
                json!(["SDA"])
            } else {
                json!([])
            };
            assert_eq!(row.unwrap()["opens"], opens, "{name}");
        }
        let report = draft.report();
        assert!(report.contains("5.00 mm, 0 vias"), "{report}");
        assert!(report.contains("leaves SDA open"), "{report}");
        assert_eq!(draft.choose(None).unwrap().unwrap()["name"], "joined");
        assert_eq!(draft.summary(None).unwrap()["opens"], json!([]));
        draft.choose(Some("open")).unwrap();
        assert_eq!(draft.summary(None).unwrap()["opens"], json!([]), "both");
    }

    #[test]
    fn moves_that_are_chosen_are_undone_as_they_were_made() {
        let mut draft = draft();
        let moved = |own: &mut Draft, moves: &[(&str, f64, f64)]| {
            let moves: Vec<_> = moves
                .iter()
                .map(|(part, x, y)| (*part, MoveTo::at(at(*x, *y))))
                .collect();
            let answer = own.move_parts(&moves, true).unwrap();
            assert_eq!(answer["added"], true, "{answer}");
        };
        let steps = |draft: &Draft| {
            let mut draft = draft.clone();
            std::iter::from_fn(move || draft.undo()).count()
        };
        run(&mut draft, "three steps", &only_try(), |own| {
            moved(own, &[("R1", -8.0, 6.0)]);
            moved(own, &[("R2", 8.0, 6.0)]);
            moved(own, &[("R1", -8.0, -6.0), ("R2", 8.0, -6.0)]);
            Ok(())
        })
        .unwrap();
        draft.choose(None).unwrap();
        assert_eq!((draft.items().len(), steps(&draft)), (2, 3));
        draft.undo();
        let places: Vec<_> = draft.items_json();
        assert_eq!(places[0]["at"], json!([-8.0, 6.0]), "{places:?}");

        let mut draft = super::super::draft::tests::draft();
        run(&mut draft, "two steps", &only_try(), |own| {
            moved(own, &[("R1", -8.0, 6.0)]);
            moved(own, &[("R2", 8.0, 6.0)]);
            Ok(())
        })
        .unwrap();
        draft.choose(None).unwrap();
        assert_eq!(steps(&draft), 2);
    }

    #[test]
    fn a_moved_part_names_what_it_hits() {
        let mut draft = draft();
        let row = run(&mut draft, "beside", &keep(), |own| {
            own.move_part("R1", MoveTo::at(at(-1.0, 5.0)), false)
                .map_err(Interrupted::Failed)?;
            let refusal = own.take_refusal().expect("it lies on R2");
            Err(Interrupted::Stopped(Stop::Blocked(refusal)))
        })
        .unwrap();
        assert_eq!(row["change"]["ref"], "R1");
        let text = row["obstacles"].to_string();
        assert!(text.contains("R2"), "{text}");
        assert_eq!(draft.board().footprints[0].at, at(-5.0, 5.0));
    }
}

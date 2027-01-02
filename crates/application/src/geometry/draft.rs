//! A board with proposed changes on it: tracks, vias, and moved parts that
//! see each other, and tracks that are taken away. It is a model only. Nothing
//! here writes to a KiCad file.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, OnceLock};

use pcbcraft_domain::geometry::{
    distance, filled_separation, footprint_motion, is_joined, joined_copper, map_outline,
    occupied_window, opposite_layer, outline_window, overlap_depth, track_paths, BoardGeometry,
    Change, ClearanceRules, FootprintName, GeometryError, Locks, Outline, Placement, Point, Pour,
    PrintChange, Shape, Source, TrackAngle, Window,
};
use pcbcraft_domain::names::unknown;
use serde::Deserialize;
use serde_json::{json, Value};

use super::areas::zone_json;
use super::attempt::{Attempt, Block};
use super::check::{
    caught, check_among, close, least_gap, measure_json, missing, near, place, reach,
    violations_json, violations_with, Candidate, Measure, Owners, Placed,
};
use super::dump::round_mm;
use super::own_rules::Own;
use super::pours::Fills;
use super::prints;
use super::unroute::copper_json;

/// Gaps this much wider than the rules ask for still count as the smallest
/// margin of a draft.
const MARGIN_REACH: f64 = 1.0;
/// Copper this close touches.
const TOUCH: f64 = 1e-6;
/// Courtyards may overlap this much: rounding in the board file.
const YARD_TOUCH: f64 = 1e-3;
const HOLE_IN_YARD: &str = "hole-in-courtyard";
/// Groups of pads, and pads in one group, that a summary names.
const NAMED: usize = 12;

/// What to do about something locked.
pub(crate) const UNLOCK: &str =
    "When the user agrees to change what is locked, give locked: true. \
     Or unlock it in KiCad: select it, right-click, Locking > Unlock, and save the board";

/// One change of a draft. The id stays the same when others are removed.
#[derive(Debug, Clone, PartialEq)]
pub struct DraftItem {
    pub id: u32,
    /// The first of the changes that were made together with it.
    pub(super) batch: u32,
    pub change: Change,
}

/// Where a part is to go. What is left out stays as it is.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MoveTo {
    pub at: Option<Point>,
    pub rotation: Option<f64>,
    /// To the back face, or to the front.
    pub back: Option<bool>,
    pub locks: Locks,
}

impl MoveTo {
    /// Whether it says nothing about the place.
    pub fn is_empty(&self) -> bool {
        self.at.is_none() && self.rotation.is_none() && self.back.is_none()
    }

    pub fn at(at: Point) -> Self {
        Self {
            at: Some(at),
            ..Self::default()
        }
    }

    pub fn rotated(self, rotation: f64) -> Self {
        Self {
            rotation: Some(rotation),
            ..self
        }
    }
}

/// A face of the board, by the name that `side` has everywhere.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Face {
    Front,
    Back,
}

impl Face {
    pub fn is_back(self) -> bool {
        self == Self::Back
    }
}

impl From<Placement> for MoveTo {
    fn from(to: Placement) -> Self {
        Self {
            at: Some(to.at),
            rotation: Some(to.rotation),
            back: Some(to.back),
            locks: Locks::Keep,
        }
    }
}

/// A part that was put somewhere, and whether it can be there.
struct Placing {
    reference: String,
    from: Placement,
    to: Placement,
    attached: Vec<(usize, String, Point)>,
}

impl Placing {
    fn change(&self) -> Change {
        Change::Move {
            reference: self.reference.clone(),
            to: self.to,
        }
    }
}

/// A copy costs next to nothing until one of the two changes.
#[derive(Debug, Clone)]
pub struct Draft {
    pub(super) base: Arc<BoardGeometry>,
    pub(super) rules: Arc<ClearanceRules>,
    /// The base with every change applied. Shapes of the base keep their
    /// indexes, moved ones and the blanks of removed ones too; proposed copper
    /// follows them.
    pub(super) board: Arc<BoardGeometry>,
    /// The change each shape past the base belongs to.
    pub(super) owners: Vec<u32>,
    pub(super) items: Vec<DraftItem>,
    pub(super) next: u32,
    pub(super) attempts: Vec<Attempt>,
    /// The attempt that is running on this draft.
    pub(super) block: Option<Block>,
    /// The pours of the base and of the board, filled when they are asked for.
    pub(super) base_fills: Arc<OnceLock<Fills>>,
    pub(super) fills: OnceLock<Arc<Fills>>,
    /// Other rules than those of the project, when it has some.
    pub(super) own: Option<Arc<Own>>,
}

/// Whether a net is in more pieces than on the board.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Open {
    No,
    /// Only as the pours are now. Filled anew, they connect it.
    UntilFilled,
    Yes,
}

/// New copper as a change, with the sizes that an answer about it has.
pub(super) fn change_of(net: &str, candidate: &Candidate, sizes: &Value) -> Change {
    let size = |key: &str| sizes[key].as_f64().unwrap_or_default();
    match candidate {
        Candidate::Via { at, .. } => Change::Via {
            net: net.into(),
            at: *at,
            diameter: size("diameter"),
            drill: size("drill"),
        },
        Candidate::Track { points, layer, .. } => Change::Track {
            net: net.into(),
            layer: layer.clone(),
            width: size("width"),
            points: points.clone(),
        },
    }
}

impl Draft {
    pub fn new(base: Arc<BoardGeometry>, rules: Arc<ClearanceRules>) -> Self {
        if !base.shapes.is_empty() {
            // Measured once here, and carried along by every copy.
            base.shape_window(0);
        }
        Self {
            board: Arc::clone(&base),
            base,
            rules,
            owners: Vec::new(),
            items: Vec::new(),
            next: 1,
            attempts: Vec::new(),
            block: None,
            base_fills: Arc::default(),
            fills: OnceLock::new(),
            own: None,
        }
    }

    /// The board, to be changed.
    pub(super) fn board_mut(&mut self) -> &mut BoardGeometry {
        self.fills = OnceLock::new();
        Arc::make_mut(&mut self.board)
    }

    /// The model that the checks use. A removed track is a blank in it.
    pub(crate) fn board(&self) -> &Arc<BoardGeometry> {
        &self.board
    }

    /// The board with every change on it, to be asked like any other.
    pub fn as_board(&self) -> Arc<BoardGeometry> {
        if self.board.has_blanks() {
            Arc::new(self.board.without_blanks())
        } else {
            Arc::clone(&self.board)
        }
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Give the next change this number, for changes that had one before.
    pub fn number_next(&mut self, id: u32) {
        self.next = id;
    }

    /// The changes in the order they were made. Of several moves of one part
    /// only the last is listed: the others have no effect.
    pub fn items(&self) -> Vec<&DraftItem> {
        self.items
            .iter()
            .enumerate()
            .filter(|(at, item)| match &item.change {
                Change::Move { reference, .. } => {
                    !self.items[at + 1..].iter().any(|later| {
                        matches!(&later.change, Change::Move { reference: other, .. } if other == reference)
                    })
                }
                _ => true,
            })
            .map(|(_, item)| item)
            .collect()
    }

    pub(super) fn owners(&self, skip: Option<u32>) -> Owners<'_> {
        Owners {
            first: self.base.shapes.len(),
            ids: &self.owners,
            skip,
        }
    }

    /// Where the copper of a change is joined badly to other copper of its net.
    pub(super) fn bad_joints_of(&self, item: &DraftItem) -> Vec<Measure> {
        let (board, rules) = (&self.board, &self.rules);
        let own = Candidate::of(&item.change);
        let own = own.as_ref();
        let placed = own.and_then(|(net, piece)| place(board, rules, net, piece).ok());
        let Some((placed, ..)) = placed else {
            return Vec::new();
        };
        let around = near(board, placed.window(), least_gap(rules));
        placed.bad_joints(board, &around, rules, self.owners(Some(item.id)))
    }

    /// Check new copper against the board and everything proposed so far, and
    /// add it when it is legal or when `force` says so. The answer is that of
    /// `geometry check` with `added` and the `id` of the change.
    pub fn add(
        &mut self,
        net: &str,
        candidate: &Candidate,
        force: bool,
    ) -> Result<Value, GeometryError> {
        let answer = self.check(net, candidate)?;
        Ok(self.keep(net, candidate, answer, force))
    }

    /// Run a track through `points` at the angles asked for, and add it like
    /// [`Self::add`]. Of the ways to do that the smoothest legal one is
    /// taken. When there is none, the answer is about the smoothest.
    pub fn add_track(
        &mut self,
        net: &str,
        (points, layer, width): (&[Point], &str, Option<f64>),
        angle: TrackAngle,
        force: bool,
    ) -> Result<Value, GeometryError> {
        let (track, answer) = self.run_track(net, (points, layer, width), angle)?;
        Ok(self.keep(net, &track, answer, force))
    }

    /// The smoothest legal track through `points`, or the smoothest one, with
    /// what the check says about it.
    pub(super) fn run_track(
        &self,
        net: &str,
        (points, layer, width): (&[Point], &str, Option<f64>),
        angle: TrackAngle,
    ) -> Result<(Candidate, Value), GeometryError> {
        let mut first = None;
        for points in track_paths(points, angle, |at| self.connected(at, layer, net)) {
            let track = Candidate::Track {
                points,
                layer: layer.into(),
                width,
            };
            let answer = self.check(net, &track)?;
            if answer["ok"] == true {
                return Ok((track, answer));
            }
            first.get_or_insert((track, answer));
        }
        Ok(first.expect("there is always a way"))
    }

    pub(super) fn check(&self, net: &str, candidate: &Candidate) -> Result<Value, GeometryError> {
        check_among(&self.board, &self.rules, net, candidate, self.owners(None))
    }

    /// Whether a pad, via, or track of the net is at a point.
    fn connected(&self, at: Point, layer: &str, net: &str) -> bool {
        self.copper_at(at, layer, net)
            .any(|index| self.board.shapes[index].source != Source::Zone)
    }

    /// Add a checked change when it is legal or forced, and say so.
    pub(super) fn keep(
        &mut self,
        net: &str,
        candidate: &Candidate,
        mut answer: Value,
        force: bool,
    ) -> Value {
        let change = change_of(net, candidate, &answer["candidate"]);
        let id = if force || answer["ok"] == true {
            Some(self.put(change))
        } else {
            if self.in_attempt() {
                let item = DraftItem {
                    id: 0,
                    batch: 0,
                    change,
                };
                let measures = self.check_item(&item).measures;
                self.refuse(&item.change, &measures);
            }
            None
        };
        answer["added"] = json!(id.is_some());
        answer["id"] = json!(id);
        answer
    }

    /// Apply a change without asking whether it fits.
    pub(super) fn put(&mut self, change: Change) -> u32 {
        let change = self.as_one_point(change);
        match &change {
            Change::Move { reference, to } => self.place_part(reference, *to),
            Change::Unroute { ids } => self.show_copper(ids, false),
            Change::Zone(pour) => {
                let pour = Pour::clone(pour);
                self.board_mut().pours.push(pour);
            }
            Change::Track { .. }
            | Change::Via { .. }
            | Change::Keepout { .. }
            | Change::Print(_) => {}
        }
        let is_print = matches!(change, Change::Print(_));
        let shapes = change.shapes(&self.base.copper_layers, &self.rules);
        let id = self.remember(change);
        self.owners.extend(shapes.iter().map(|_| id));
        if !shapes.is_empty() {
            let board = self.board_mut();
            shapes.into_iter().for_each(|shape| board.push_shape(shape));
        }
        if is_print {
            self.settle_prints();
        }
        id
    }

    fn remember(&mut self, change: Change) -> u32 {
        let id = self.next;
        self.next += 1;
        self.items.push(DraftItem {
            id,
            batch: id,
            change,
        });
        id
    }

    /// Move a footprint when nothing is in the way or `force` says so.
    pub fn move_part(
        &mut self,
        reference: &str,
        to: MoveTo,
        force: bool,
    ) -> Result<Value, GeometryError> {
        let mut answer = self.move_parts(&[(reference, to)], force)?;
        let mut part = answer["parts"][0].take();
        for key in ["unit", "ok", "violations", "added"] {
            part[key] = answer[key].take();
        }
        for violation in part["violations"].as_array_mut().into_iter().flatten() {
            violation.as_object_mut().map(|own| own.remove("ownRef"));
        }
        Ok(part)
    }

    /// Move several footprints at once, all or none. Only the places where they
    /// end are checked, so two parts can change places.
    pub fn move_parts(
        &mut self,
        moves: &[(&str, MoveTo)],
        force: bool,
    ) -> Result<Value, GeometryError> {
        let mut placings: Vec<Placing> = Vec::new();
        for (reference, to) in moves {
            if placings.iter().any(|one| one.reference == *reference) {
                return Err(GeometryError::Unknown(format!(
                    "{reference} is in the list twice"
                )));
            }
            placings.push(self.placing(reference, *to)?);
        }
        for one in &placings {
            self.place_part(&one.reference, one.to);
        }
        let mut violations: Vec<Value> = Vec::new();
        let mut parts = Vec::new();
        let mut refused = None;
        for (index, one) in placings.iter().enumerate() {
            let checked = self.check_part(&one.reference);
            if !checked.violations.is_empty() {
                refused.get_or_insert((index, checked.measures));
            }
            // Two parts in each other's way are told once.
            let told = |violation: &Value| {
                let mut before = placings[..index].iter();
                before.any(|other| violation["ref"] == other.reference.as_str())
            };
            for mut violation in checked.violations {
                if !told(&violation) {
                    violation["ownRef"] = json!(one.reference);
                    violations.push(violation);
                }
            }
            parts.push(json!({
                "ref": one.reference,
                "at": point_json(one.to.at),
                "rotation": round_mm(one.to.rotation),
                "side": side(one.to.back),
                "narrowGaps": checked.slits,
                "cutsPours": checked.pours,
                "looseTracks": self.loose(&one.reference, &one.attached),
                "stuck": self.stuck(&one.reference, one.to),
                "coversPrint": self.prints_below(&one.reference),
                "overlaps": self.overlaps(&one.reference),
                "id": null,
            }));
        }
        let added = force || refused.is_none();
        if added {
            let batch = self.next;
            for (one, part) in placings.into_iter().zip(&mut parts) {
                part["id"] = json!(self.remember(one.change()));
                self.items.last_mut().expect("it was added").batch = batch;
            }
        } else {
            if let Some((index, measures)) = refused {
                self.refuse(&placings[index].change(), &measures);
            }
            for one in &placings {
                self.place_part(&one.reference, one.from);
            }
        }
        Ok(json!({
            "unit": "mm",
            "ok": violations.is_empty(),
            "violations": violations,
            "parts": parts,
            "added": added,
        }))
    }

    /// The part, when it is not locked or that does not matter.
    pub(super) fn may_move(
        &self,
        reference: &str,
        locks: Locks,
    ) -> Result<&FootprintName, GeometryError> {
        let part = self.footprint(reference)?;
        if part.locked && locks == Locks::Keep {
            return Err(GeometryError::Unknown(format!(
                "{reference} is locked. {UNLOCK}"
            )));
        }
        Ok(part)
    }

    /// Where a part is to go, with what is attached to it now.
    fn placing(&self, reference: &str, to: MoveTo) -> Result<Placing, GeometryError> {
        let part = self.may_move(reference, to.locks)?;
        let from = part.placement();
        let to = Placement {
            at: to.at.unwrap_or(from.at),
            rotation: to.rotation.unwrap_or(from.rotation),
            back: to.back.unwrap_or(from.back),
        };
        if ![to.at.x, to.at.y, to.rotation]
            .iter()
            .all(|value| value.is_finite())
        {
            return Err(GeometryError::BadOutline(
                "a part moves to finite numbers".into(),
            ));
        }
        Ok(Placing {
            reference: reference.into(),
            from,
            to,
            attached: self.attached(reference),
        })
    }

    /// Whether the board file has the part locked, so that a move of it on the
    /// draft was agreed to.
    pub(crate) fn moves_locked(&self, reference: &str) -> bool {
        let mut parts = self.base.footprints.iter();
        parts.any(|part| part.reference == reference && part.locked)
    }

    pub(super) fn footprint(&self, reference: &str) -> Result<&FootprintName, GeometryError> {
        let mut named = self
            .board
            .footprints
            .iter()
            .filter(|part| part.reference == reference);
        match (named.next(), named.next()) {
            (Some(part), None) => Ok(part),
            (None, _) => Err(self.board.no_symbol(reference)),
            _ => Err(GeometryError::Unknown(format!(
                "several footprints are named '{reference}', so it is unclear which one to move"
            ))),
        }
    }

    /// Put a part somewhere, measured from where the board file has it, so
    /// many moves do not add up rounding.
    pub(super) fn place_part(&mut self, reference: &str, to: Placement) {
        let base = Arc::clone(&self.base);
        let index = base
            .footprints
            .iter()
            .position(|part| part.reference == reference)
            .expect("the part is on the board");
        let home = base.footprints[index].placement();
        let motion = footprint_motion(home, to);
        let board = self.board_mut();
        let part = &mut board.footprints[index];
        (part.at, part.rotation, part.back) = (to.at, to.rotation, to.back);
        for (index, shape) in base.shapes.iter().enumerate() {
            if shape.reference.as_deref() == Some(reference) {
                let mut moved = shape.with_outlines(
                    map_outline(&shape.occupied, motion),
                    map_outline(&shape.clearance, motion),
                );
                moved.relief = shape.relief.map(|relief| relief.moved(home, to));
                if home.back != to.back {
                    moved.layer = opposite_layer(&shape.layer, &base.copper_layers);
                }
                board.replace_shape(index, moved);
            }
        }
        for (own, area) in board.areas.iter_mut().zip(&base.areas) {
            if area.part.as_deref() == Some(reference) {
                *own = area.moved(home, to, &base.copper_layers);
            }
        }
        self.move_prints(reference, home, to);
    }

    pub(super) fn part_shapes<'a>(&'a self, reference: &'a str) -> impl Iterator<Item = &'a Shape> {
        self.board.shapes[..self.base.shapes.len()]
            .iter()
            .filter(move |shape| shape.reference.as_deref() == Some(reference))
    }

    /// Tracks and vias that touch a pad of the part, with the pad and where.
    pub(super) fn attached(&self, reference: &str) -> Vec<(usize, String, Point)> {
        let mut found = Vec::new();
        for pad in self.part_shapes(reference) {
            if pad.source != Source::Pad || pad.net.is_none() {
                continue;
            }
            for index in near(&self.board, outline_window(&pad.occupied), TOUCH) {
                let shape = &self.board.shapes[index];
                if !matches!(shape.source, Source::Track | Source::Via)
                    || shape.net != pad.net
                    || shape.layer != pad.layer
                {
                    continue;
                }
                let gap = filled_separation(&shape.occupied, &pad.occupied);
                if gap.distance <= TOUCH {
                    found.push((index, pad.pad.clone().unwrap_or_default(), gap.at));
                }
            }
        }
        found
    }

    /// Those of `attached` that no pad of the part reaches any more.
    fn loose(&self, reference: &str, attached: &[(usize, String, Point)]) -> Vec<Value> {
        let mut listed: Vec<Value> = Vec::new();
        for &(index, ref pad, at) in attached {
            let shape = &self.board.shapes[index];
            let held = self.part_shapes(reference).any(|pad| {
                pad.source == Source::Pad
                    && pad.net == shape.net
                    && pad.layer == shape.layer
                    && is_joined(&shape.occupied, &pad.occupied)
            });
            if !held {
                let mut entry = self.owners(None).described(&self.board, index);
                entry["pad"] = json!(pad);
                entry["at"] = point_json(at);
                if !listed.contains(&entry) {
                    listed.push(entry);
                }
            }
        }
        listed
    }

    /// Take back the last change that is still there, with all that was made
    /// together with it. The number is that of the first of them.
    pub fn undo(&mut self) -> Option<u32> {
        let batch = self.items.last()?.batch;
        let mut undone = None;
        while let Some(last) = self.items.last().filter(|last| last.batch == batch) {
            let id = last.id;
            self.remove(id).ok()?;
            undone = Some(id);
        }
        undone
    }

    /// Take back one change. A part goes to its move before that one, or back
    /// to where the board has it.
    pub fn remove(&mut self, id: u32) -> Result<(), GeometryError> {
        let Some(at) = self.items.iter().position(|item| item.id == id) else {
            let ids: Vec<String> = self.items.iter().map(|item| item.id.to_string()).collect();
            let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
            return Err(GeometryError::Unknown(unknown(
                "change",
                &id.to_string(),
                &ids,
            )));
        };
        let removed = self.items.remove(at);
        if let Change::Move { reference, .. } = &removed.change {
            let left = self.items.iter().rev().find_map(|item| match &item.change {
                Change::Move {
                    reference: other,
                    to,
                } if other == reference => Some(*to),
                _ => None,
            });
            let to = left.unwrap_or_else(|| self.home(reference));
            self.place_part(reference, to);
            return Ok(());
        }
        if let Change::Unroute { ids } = &removed.change {
            self.show_copper(ids, true);
            return Ok(());
        }
        if let Change::Zone(pour) = &removed.change {
            let pours = &mut self.board_mut().pours;
            pours.retain(|own| own.id != pour.id);
            return Ok(());
        }
        let first = self.base.shapes.len();
        let owned = (0..self.owners.len()).rev();
        let own: Vec<usize> = owned.filter(|&own| self.owners[own] == id).collect();
        let board = self.board_mut();
        own.iter().for_each(|own| board.remove_shape(first + own));
        self.owners.retain(|owner| *owner != id);
        if let Change::Print(change) = &removed.change {
            self.restore_prints(change);
        }
        Ok(())
    }

    /// Where the board file has a part.
    pub(super) fn home(&self, reference: &str) -> Placement {
        let mut parts = self.base.footprints.iter();
        let part = parts.find(|part| part.reference == reference);
        part.expect("the part is on the board").placement()
    }

    pub(super) fn check_part(&self, reference: &str) -> Checked {
        self.check_part_with(reference, &|_| true)
    }

    /// [`Self::check_part`] with some of what may be in the way, as indexes of
    /// shapes. None stands for a rule that is about no other thing.
    pub(super) fn check_part_with(
        &self,
        reference: &str,
        counts: &dyn Fn(Option<usize>) -> bool,
    ) -> Checked {
        let board = &*self.board;
        let owners = self.owners(None);
        let shapes: Vec<&Shape> = self.part_shapes(reference).collect();
        let mut check = Checked::default();
        let Some(window) = occupied_window(&shapes) else {
            return check;
        };
        let reach = reach(board, &self.rules) + MARGIN_REACH;
        let among = near(board, window, reach);
        // A pad has a shape on each of its layers, and one for its hole.
        let mut by_pad: BTreeMap<&str, Vec<Measure>> = BTreeMap::new();
        let mut slits: BTreeMap<&str, Vec<Measure>> = BTreeMap::new();
        for shape in &shapes {
            let Some(placed) = Placed::of_shape(shape) else {
                continue;
            };
            let window = placed.window();
            let among: Vec<usize> = among
                .iter()
                .copied()
                .filter(|&index| close(board, index, window, reach))
                .collect();
            let pad = shape.pad.as_deref().unwrap_or_default();
            let measures = placed.measures(board, &among, &self.rules, owners);
            by_pad.entry(pad).or_default().extend(measures);
            let open = placed.slits(board, &among, &self.rules, owners);
            slits.entry(pad).or_default().extend(open);
            for pour in placed.touched(board, &among, owners).1 {
                if !check.pours.contains(&pour) {
                    check.pours.push(pour);
                }
            }
        }
        by_pad
            .entry("")
            .or_default()
            .extend(self.courtyards(reference, &shapes, &among));
        let areas = shapes.iter().filter(|own| own.source == Source::Keepout);
        let caught = areas.flat_map(|area| caught(board, area, &among));
        by_pad.entry("").or_default().extend(caught);
        let told = |pad: &str, measures: Vec<Measure>| {
            violations_with(board, measures, owners, |measure, place| {
                if !pad.is_empty() {
                    place["ownPad"] = json!(pad);
                }
                if let Some(other) = measure.other.map(|index| &board.shapes[index]) {
                    let own = shapes.iter().filter(|own| {
                        own.pad.as_deref().unwrap_or_default() == pad && is_beside(own, other)
                    });
                    let missing = missing(measure, Some(other), own.map(|own| &own.occupied));
                    place["missingMm"] = json!(round_mm(missing));
                }
            })
        };
        for (pad, mut measures) in by_pad {
            measures.retain(|measure| counts(measure.other));
            check.violations.extend(told(pad, measures.clone()));
            check.measures.extend(measures);
        }
        let slits = slits.into_iter();
        check.slits = slits.flat_map(|(pad, slits)| told(pad, slits)).collect();
        check
    }

    /// Courtyards of other parts that overlap this one's, and holes in the
    /// courtyard of the other part.
    pub(super) fn courtyards(
        &self,
        reference: &str,
        shapes: &[&Shape],
        among: &[usize],
    ) -> Vec<Measure> {
        let others = among
            .iter()
            .map(|&index| (index, &self.board.shapes[index]));
        let others = others.filter(|(_, other)| other.reference.as_deref() != Some(reference));
        let found = others.flat_map(|(index, other)| {
            shapes.iter().filter_map(move |own| {
                let (rule, at) = yard_clash(&self.rules, own, &own.occupied, other)?;
                Some(Measure {
                    rule,
                    gap: 0.0,
                    required: 0.0,
                    at: Some(at),
                    other: Some(index),
                    custom: None,
                })
            })
        });
        found.collect()
    }

    /// The rules that it breaks, each with the number of the change that does.
    pub(super) fn violations(&self) -> Vec<Value> {
        let items = self.new_items();
        let found = items.iter().flat_map(|item| {
            let mut found = self.check_item(item);
            found.name(item.id);
            found.violations
        });
        found.collect()
    }

    /// Every rule between one change and the rest of the board and the draft.
    pub(super) fn check_item(&self, item: &DraftItem) -> Checked {
        let board = &*self.board;
        let owners = self.owners(Some(item.id));
        let (net, candidate) = match &item.change {
            Change::Move { reference, .. } => return self.check_part(reference),
            // Nothing comes too close to copper that is gone. What is in a
            // keepout breaks the rule, not the keepout, and a zone is filled
            // around everything.
            change => match Candidate::of(change) {
                Some(new) => new,
                None => return Default::default(),
            },
        };
        let Ok((placed, mut measures, _)) = place(board, &self.rules, net, &candidate) else {
            // It was placed the same way when it was added.
            return Default::default();
        };
        let among = near(
            board,
            placed.window(),
            reach(board, &self.rules) + MARGIN_REACH,
        );
        measures.extend(placed.measures(board, &among, &self.rules, owners));
        measures.extend(placed.necks(board, &among, &self.rules, owners));
        let slits = placed.slits(board, &among, &self.rules, owners);
        Checked {
            violations: violations_json(board, measures.clone(), owners),
            measures,
            pours: placed.touched(board, &among, owners).1,
            slits: violations_json(board, slits, owners),
        }
    }

    /// What the draft adds up to, for one net or for all it touches: lengths,
    /// vias, the tightest place, what it breaks, and whether nets are joined.
    pub fn summary(&self, net: Option<&str>) -> Result<Value, GeometryError> {
        if let Some(net) = net {
            self.base.known_net(net)?;
            let mut value = self.net_summary(net, &self.new_items());
            value["unit"] = json!("mm");
            self.name_own_rules(&mut value);
            return Ok(value);
        }
        let mut names: Vec<&str> = Vec::new();
        let mut parts = Vec::new();
        for item in self.items() {
            match &item.change {
                Change::Track { net, .. } | Change::Via { net, .. } => {
                    if !names.contains(&net.as_str()) {
                        names.push(net);
                    }
                }
                Change::Unroute { ids } => {
                    for net in self.nets_of(ids) {
                        if !names.contains(&net) {
                            names.push(net);
                        }
                    }
                }
                Change::Move { reference, to } => {
                    let mut found = self.check_item(item);
                    found.name(item.id);
                    let mut value = self.item_json(item);
                    value["ok"] = json!(found.violations.is_empty());
                    value["smallestMargin"] = self.smallest([(item.id, found.measures)]);
                    value["violations"] = json!(found.violations);
                    value["narrowGaps"] = json!(found.slits);
                    value["cutsPours"] = json!(found.pours);
                    value["stuck"] = json!(self.stuck(reference, *to));
                    value["coversPrint"] = json!(self.prints_below(reference));
                    value["overlaps"] = json!(self.overlaps(reference));
                    parts.push(value);
                }
                Change::Zone(pour) => {
                    names.extend(pour.net.as_deref().filter(|net| !names.contains(net)));
                }
                Change::Keepout { .. } | Change::Print(_) => {}
            }
        }
        // What is there already is looked for once, and not for every net again.
        let items = self.new_items();
        let nets = names.iter().map(|net| self.net_summary(net, &items));
        let nets: Vec<Value> = nets.collect();
        let listed = |key: &str| -> Vec<&str> {
            let nets = nets.iter().filter(|net| net[key] == true);
            nets.filter_map(|net| net["net"].as_str()).collect()
        };
        let (mut opens, mut until_filled) = (listed("opens"), listed("untilFilled"));
        // Nets that only a moved part has.
        let mut others = self.moved_nets();
        others.retain(|net| !names.contains(net));
        for net in others {
            match self.opens(net) {
                Open::No => {}
                Open::UntilFilled => until_filled.push(net),
                Open::Yes => opens.push(net),
            }
        }
        // Nets whose pour was cut by copper of others.
        let (pours, cut_off) = self.pours_cut();
        for net in cut_off.iter().filter_map(|cut| cut["net"].as_str()) {
            until_filled.retain(|other| *other != net);
            if !opens.contains(&net) {
                opens.push(net);
            }
        }
        // What KiCad's fill connects is connected, whatever the estimate says.
        let mut still_open = self.open_nets();
        still_open.retain(|net| {
            let known = opens.contains(&net.as_str()) || until_filled.contains(&net.as_str());
            !known && pad_groups(&self.board, net, true).len() > 1
        });
        let total = |key: &str| -> f64 { nets.iter().filter_map(|net| net[key].as_f64()).sum() };
        let every = |key: &str| -> Vec<&Value> {
            let lists = nets.iter().chain(&parts).map(|value| &value[key]);
            lists.filter_map(Value::as_array).flatten().collect()
        };
        let violations = every("violations");
        let narrower = nets.iter().map(|net| &net["narrower"]);
        let narrower: Vec<&Value> = narrower.filter(|own| !own.is_null()).collect();
        let mut answer = json!({
            "unit": "mm",
            "ok": violations.is_empty(),
            "changes": self.items().len(),
            "lengthMm": round_mm(total("lengthMm")),
            "vias": total("vias") as usize,
            "violations": violations,
            "narrowGaps": every("narrowGaps"),
            "looseEnds": every("looseEnds"),
            "freeVias": every("freeVias"),
            "opens": opens,
            "stillOpen": still_open,
            "untilFilled": until_filled,
            "pours": pours,
            "cutOff": cut_off,
            "starved": self.starved_json(),
            "zones": self.zones_json(),
            "prints": self.prints_json(),
            "alreadyThere": self.already_there(),
            "narrower": narrower,
            "viasWithoutGround": self.without_ground(),
            "nets": nets,
            "parts": parts,
        });
        self.name_unread_rules(&mut answer, self.items.iter());
        self.name_own_rules(&mut answer);
        Ok(answer)
    }

    /// `items` are all changes without what the board has already.
    fn net_summary(&self, net: &str, items: &[DraftItem]) -> Value {
        let mut lengths: BTreeMap<&str, f64> = BTreeMap::new();
        let mut vias = 0;
        let mut violations = Vec::new();
        let mut slits = Vec::new();
        let mut pours: Vec<Value> = Vec::new();
        let mut measured = Vec::new();
        let mut loose = Vec::new();
        let mut free = Vec::new();
        for item in items {
            match &item.change {
                Change::Track {
                    net: own,
                    layer,
                    width,
                    points,
                } if own == net => {
                    *lengths.entry(layer).or_default() += length(points);
                    for end in [points.first(), points.last()].into_iter().flatten() {
                        let meets = self.meets(*end, layer, net, item.id);
                        if !meets && !self.is_poured(*end, *width, layer, net) {
                            loose.push(json!({
                                "change": item.id,
                                "layer": layer,
                                "at": point_json(*end)
                            }));
                        }
                    }
                }
                Change::Via { net: own, at, .. } if own == net => {
                    vias += 1;
                    if self.stands_alone(item) {
                        free.push(self.via_json(item.id, net, *at));
                    }
                }
                Change::Zone(pour) if pour.net.as_deref() == Some(net) => {}
                _ => continue,
            }
            let mut found = self.check_item(item);
            found.name(item.id);
            violations.extend(found.violations);
            slits.extend(found.slits);
            for pour in found.pours {
                if !pours.contains(&pour) {
                    pours.push(pour);
                }
            }
            measured.push((item.id, found.measures));
        }
        let total: f64 = lengths.values().sum();
        let lengths: BTreeMap<&str, f64> = lengths
            .into_iter()
            .map(|(layer, length)| (layer, round_mm(length)))
            .collect();
        let mut gone = self.gone();
        gone.retain(|&item| self.base.copper_net(item) == Some(net));
        let mut removed = copper_json(&self.base, &gone);
        removed.as_object_mut().and_then(|own| own.remove("nets"));
        let open = match self.cut_off(net).is_empty() {
            true => self.opens(net),
            false => Open::Yes,
        };
        json!({
            "net": net,
            "ok": violations.is_empty(),
            "lengthMm": round_mm(total),
            "tracksMm": lengths,
            "vias": vias,
            "removed": removed,
            "narrower": self.narrower(net),
            "smallestMargin": self.smallest(measured),
            "violations": violations,
            "narrowGaps": slits,
            "cutsPours": pours,
            "looseEnds": loose,
            "freeVias": free,
            "joined": self.joined(net),
            "opens": open == Open::Yes,
            "untilFilled": open == Open::UntilFilled,
        })
    }

    /// Whether the net is in more pieces than on the board, because a track of
    /// it is gone or a pad went elsewhere.
    pub(super) fn opens(&self, net: &str) -> Open {
        let gone = self.gone();
        let mut gone = gone.iter().map(|&item| self.base.copper_net(item));
        let loses = gone.any(|own| own == Some(net)) || self.moved_nets().contains(net);
        let pieces = |board| pad_groups(board, net, true).len();
        if !loses || pieces(&self.board) <= pieces(&self.base) {
            return Open::No;
        }
        let pieces = |fills: &Fills| fills.nets.get(net).map(Vec::len);
        if !self.board.pours.is_empty() {
            // On the board the net may have had no pour yet.
            let before = pieces(self.base_fills());
            let before = before.unwrap_or_else(|| pad_groups(&self.base, net, true).len());
            if pieces(self.fills()).is_some_and(|now| now <= before) {
                return Open::UntilFilled;
            }
        }
        Open::Yes
    }

    /// The nets on the pads of every part that moves.
    fn moved_nets(&self) -> BTreeSet<&str> {
        let moved = self.items.iter().filter_map(|item| match &item.change {
            Change::Move { reference, .. } => Some(reference.as_str()),
            _ => None,
        });
        let moved: BTreeSet<&str> = moved.collect();
        if moved.is_empty() {
            return moved;
        }
        let pads = self.base.shapes.iter().filter(|shape| {
            let own = shape.reference.as_deref();
            shape.source == Source::Pad && own.is_some_and(|own| moved.contains(own))
        });
        pads.filter_map(|pad| pad.net.as_deref()).collect()
    }

    /// The tightest rule of several changes. Null when nothing is within a
    /// millimetre of what the rules ask for.
    pub(super) fn smallest(
        &self,
        measured: impl IntoIterator<Item = (u32, Vec<Measure>)>,
    ) -> Value {
        measured
            .into_iter()
            .flat_map(|(id, measures)| measures.into_iter().map(move |measure| (id, measure)))
            .filter(|(_, measure)| {
                measure.other.is_some() && (measure.margin() <= MARGIN_REACH || measure.broken())
            })
            .min_by(|left, right| left.1.margin().total_cmp(&right.1.margin()))
            .map_or(Value::Null, |(id, measure)| {
                let mut value = measure_json(&self.board, &measure, self.owners(None));
                value["marginMm"] = json!(round_mm(measure.margin()));
                value["change"] = json!(id);
                value
            })
    }

    /// Whether a change is a via that no track and no pad of its net touches.
    /// Such a via hangs on a pour, or on nothing.
    pub fn stands_alone(&self, item: &DraftItem) -> bool {
        let Change::Via { net, .. } = &item.change else {
            return false;
        };
        let owners = self.owners(None);
        let first = self.base.shapes.len();
        (first..self.board.shapes.len())
            .filter(|&index| owners.of(index) == Some(item.id))
            .filter(|&index| self.board.shapes[index].source == Source::Via)
            .all(|index| {
                let own = &self.board.shapes[index];
                let around = near(&self.board, outline_window(&own.occupied), TOUCH);
                !around.into_iter().any(|other| {
                    let other = &self.board.shapes[other];
                    matches!(other.source, Source::Track | Source::Pad)
                        && other.layer == own.layer
                        && other.net.as_deref() == Some(net)
                        && is_joined(&own.occupied, &other.occupied)
                })
            })
    }

    /// A via for the summary, with the layers where a pour of its net is.
    fn via_json(&self, id: u32, net: &str, at: Point) -> Value {
        let on_pour = |layer: &&String| {
            self.copper_at(at, layer, net)
                .any(|index| self.board.shapes[index].is_area_of_net())
        };
        let layers = self.base.copper_layers.iter().filter(on_pour);
        json!({
            "change": id,
            "net": net,
            "at": point_json(at),
            "pours": layers.collect::<Vec<_>>(),
        })
    }

    /// Whether other copper of the net, pours included, is at the end of a track.
    fn meets(&self, end: Point, layer: &str, net: &str, id: u32) -> bool {
        let owners = self.owners(Some(id));
        self.copper_at(end, layer, net)
            .any(|index| owners.of(index) != Some(id))
    }

    /// The copper of a net at a point, as indexes into the shapes.
    pub(super) fn copper_at<'a>(
        &'a self,
        at: Point,
        layer: &'a str,
        net: &'a str,
    ) -> impl Iterator<Item = usize> + 'a {
        let tip = Outline::Circle {
            center: at,
            radius: TOUCH,
        };
        near(&self.board, outline_window(&tip), TOUCH)
            .into_iter()
            .filter(move |&index| {
                let shape = &self.board.shapes[index];
                shape.net.as_deref() == Some(net)
                    && shape.layer == layer
                    && filled_separation(&tip, &shape.occupied).distance <= TOUCH
            })
    }

    /// How far the net is connected: by tracks, vias, and pads alone, and with
    /// the pours as KiCad last filled them.
    pub(super) fn joined(&self, net: &str) -> Value {
        let with_pours = self.joined_groups(net);
        let without = pad_groups(&self.board, net, false).len() <= 1;
        let mut value = json!({
            "byTracks": without,
            "withPours": with_pours.len() <= 1,
        });
        if with_pours.len() > 1 {
            value["groups"] = json!(with_pours.len());
            value["separate"] = with_pours
                .iter()
                .take(NAMED)
                .map(|group| {
                    let mut names: Vec<String> =
                        group.iter().take(NAMED).map(PadId::to_string).collect();
                    if group.len() > NAMED {
                        names.push(format!("and {} more", group.len() - NAMED));
                    }
                    json!(names)
                })
                .collect();
        }
        value
    }

    /// Every change with exact coordinates, for whoever edits the board, and
    /// before them the rules that the draft has of its own.
    /// Texts that change come last: their places are those they have now, where
    /// their parts have been moved to.
    pub fn items_json(&self) -> Vec<Value> {
        let is_text =
            |item: &&DraftItem| matches!(item.change, Change::Print(PrintChange::Restyle { .. }));
        let (texts, others): (Vec<_>, Vec<_>) = self.items().into_iter().partition(is_text);
        let changes = others.into_iter().chain(texts);
        let changes = changes.map(|item| self.item_json(item));
        self.own_rules_item().into_iter().chain(changes).collect()
    }

    fn item_json(&self, item: &DraftItem) -> Value {
        let mut value = self.change_json(&item.change);
        value["id"] = json!(item.id);
        if let Change::Move { reference, .. } = &item.change {
            let home = self.home(reference);
            value["from"] = json!({
                "at": point_json(home.at),
                "rotation": round_mm(home.rotation),
                "side": side(home.back),
            });
            if self.moves_locked(reference) {
                value["locked"] = json!(true);
            }
        }
        value
    }

    pub(super) fn change_json(&self, change: &Change) -> Value {
        match change {
            Change::Track {
                net,
                layer,
                width,
                points,
            } => json!({
                "kind": "track",
                "net": net,
                "layer": layer,
                "width": width,
                "points": points.iter().map(|point| point_json(*point)).collect::<Vec<_>>(),
                "lengthMm": round_mm(length(points)),
            }),
            Change::Via {
                net,
                at,
                diameter,
                drill,
            } => json!({
                "kind": "via",
                "net": net,
                "at": point_json(*at),
                "diameter": diameter,
                "drill": drill,
                "layers": [self.base.copper_layers.first(), self.base.copper_layers.last()],
            }),
            Change::Move { reference, to } => json!({
                "kind": "move",
                "ref": reference,
                "at": point_json(to.at),
                "rotation": round_mm(to.rotation),
                "side": side(to.back),
            }),
            Change::Keepout { layers, points } => json!({
                "kind": "keepout",
                "layers": layers,
                "points": points.iter().map(|point| point_json(*point)).collect::<Vec<_>>(),
                "temporary": true,
            }),
            Change::Zone(pour) => zone_json(pour),
            Change::Print(change) => prints::change_json(self, change),
            Change::Unroute { ids } => {
                let own = ids.iter().map(String::as_str).collect();
                let mut value = copper_json(&self.base, &self.copper_of(&own));
                value["kind"] = json!("unroute");
                value["ids"] = json!(ids);
                if self.removes_locked(ids) {
                    value["locked"] = json!(true);
                }
                value
            }
        }
    }

    /// The part of the board a picture should show: around one net or part, or
    /// around every change. `None` is the whole board.
    pub fn window(
        &self,
        around: Option<&str>,
        attempts: bool,
    ) -> Result<Option<Window>, GeometryError> {
        let first = self.base.shapes.len();
        let tried: Vec<Shape> = if attempts && around.is_none() {
            let absent = self.absent();
            let changes = absent.iter().flat_map(|attempt| {
                let blocked = attempt.blocked().map(|(change, _)| change);
                attempt.changes().iter().chain(blocked)
            });
            changes
                .flat_map(|change| {
                    let mut shapes = change.shapes(&self.base.copper_layers, &self.rules);
                    shapes.extend(self.removed_shapes(change).cloned());
                    shapes
                })
                .collect()
        } else {
            Vec::new()
        };
        let copper = |net: Option<&str>| -> Vec<&Shape> {
            self.board.shapes[first..]
                .iter()
                .filter(|shape| net.is_none() || shape.net.as_deref() == net)
                .collect()
        };
        let zones: Vec<Shape> = self
            .items
            .iter()
            .flat_map(|item| item.change.zone_outlines())
            .collect();
        let shapes: Vec<&Shape> = match around {
            None => {
                let mut shapes = copper(None);
                shapes.extend(tried.iter().chain(&zones));
                for item in &self.items {
                    shapes.extend(self.removed_shapes(&item.change));
                    if let Change::Move { reference, .. } = &item.change {
                        shapes.extend(self.part_shapes(reference));
                        shapes.extend(self.base.shapes.iter().filter(|shape| {
                            shape.reference.as_deref() == Some(reference.as_str())
                        }));
                    }
                }
                shapes
            }
            Some(name) => {
                let of_net = |shape: &&Shape| shape.net.as_deref() == Some(name);
                let mut drafted = copper(Some(name));
                let changes = self.items.iter();
                let removed = changes.flat_map(|item| self.removed_shapes(&item.change));
                drafted.extend(removed.chain(&zones).filter(of_net));
                if !drafted.is_empty() {
                    drafted
                } else if self.board.shapes.iter().any(|shape| of_net(&shape)) {
                    self.board
                        .shapes
                        .iter()
                        .filter(|shape| of_net(shape) && shape.source == Source::Pad)
                        .collect()
                } else {
                    let part: Vec<&Shape> = self.part_shapes(name).collect();
                    if part.is_empty() {
                        let known: Vec<&str> = self
                            .board
                            .shapes
                            .iter()
                            .flat_map(|shape| [shape.net.as_deref(), shape.reference.as_deref()])
                            .flatten()
                            .collect();
                        return Err(GeometryError::Unknown(unknown(
                            "net or footprint",
                            name,
                            &known,
                        )));
                    }
                    part
                }
            }
        };
        Ok(occupied_window(&shapes).map(|window| {
            let side = window.width().max(window.height());
            window.grown((side * 0.15).max(1.5))
        }))
    }

    /// The board without the draft.
    pub fn base(&self) -> &BoardGeometry {
        &self.base
    }

    /// Those that every change is checked by.
    pub fn rules(&self) -> &Arc<ClearanceRules> {
        &self.rules
    }

    /// Each change with the broken rules that have a place on the board.
    pub(super) fn broken(&self) -> Vec<(&DraftItem, Vec<Measure>)> {
        self.items()
            .into_iter()
            .map(|item| {
                let mut measures = self.check_item(item).measures;
                measures.retain(|measure| measure.broken() && measure.at.is_some());
                measures.sort_by(|left, right| left.margin().total_cmp(&right.margin()));
                (item, measures)
            })
            .filter(|(_, measures)| !measures.is_empty())
            .collect()
    }
}

/// How far two courtyards may be in each other, or a hole in one. KiCad
/// compares the middle of the drawn lines, and parts may touch there. The
/// outlines here include half of each line.
pub(super) fn yard_overlap(one: &Shape, other: &Shape) -> f64 {
    let yards = [one, other].into_iter();
    let yards = yards.filter(|shape| shape.source == Source::Courtyard);
    let lines: f64 = yards.filter_map(|yard| yard.width).sum();
    lines / 2.0 + YARD_TOUCH
}

/// Whether two shapes are on one layer, or one of them is a hole.
fn is_beside(own: &Shape, other: &Shape) -> bool {
    own.layer == other.layer
        || [own, other]
            .iter()
            .any(|shape| shape.source == Source::Hole)
}

/// The rule about courtyards that a shape would break beside another one if it
/// was at an outline, and where.
pub(super) fn yard_clash(
    rules: &ClearanceRules,
    own: &Shape,
    there: &Outline,
    other: &Shape,
) -> Option<(&'static str, Point)> {
    let is_yard = |shape: &Shape| shape.source == Source::Courtyard;
    let rule = match (is_yard(own), is_yard(other)) {
        (true, true) if own.layer == other.layer => "courtyard-overlap",
        (true, false) if rules.is_kept_out_of_yards(other) => HOLE_IN_YARD,
        (false, true) if rules.is_kept_out_of_yards(own) => HOLE_IN_YARD,
        _ => return None,
    };
    let gap = filled_separation(there, &other.occupied);
    let is_apart = gap.distance > TOUCH;
    let overlaps = !is_apart && overlap_depth(there, &other.occupied) > yard_overlap(own, other);
    overlaps.then_some((rule, gap.at))
}

/// The pads of a net that copper connects, group by group, the largest first.
pub(super) fn pad_groups(board: &BoardGeometry, net: &str, pours: bool) -> Vec<BTreeSet<PadId>> {
    let groups = joined_copper(board, net, pours);
    let groups = groups.iter().map(|group| pads_of(board, group));
    let mut groups: Vec<_> = groups.filter(|group| !group.is_empty()).collect();
    groups.sort_by_key(|group| std::cmp::Reverse(group.len()));
    groups
}

/// One pad of the board. A part may have several with the same number.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct PadId {
    pub part: String,
    pub number: String,
    pub nth: u16,
}

impl PadId {
    pub fn of(pad: &Shape) -> Self {
        Self {
            part: pad.reference.clone().unwrap_or_default(),
            number: pad.pad.clone().unwrap_or_default(),
            nth: pad.pad_nth,
        }
    }
}

impl std::fmt::Display for PadId {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}.{}", self.part, self.number)
    }
}

/// The pads among some shapes.
pub(super) fn pads_of(board: &BoardGeometry, shapes: &[usize]) -> BTreeSet<PadId> {
    let shapes = shapes.iter().map(|&index| &board.shapes[index]);
    let pads = shapes.filter(|shape| shape.source == Source::Pad);
    pads.map(PadId::of).collect()
}

/// What was found about a change.
#[derive(Default)]
pub(super) struct Checked {
    pub measures: Vec<Measure>,
    pub violations: Vec<Value>,
    pours: Vec<Value>,
    /// Gaps to copper of the own net that break no rule.
    slits: Vec<Value>,
}

impl Checked {
    /// The places it is about, with the change they come from.
    fn name(&mut self, change: u32) {
        for place in self.violations.iter_mut().chain(&mut self.slits) {
            place["change"] = json!(change);
        }
    }
}

pub(super) fn side(back: bool) -> &'static str {
    if back {
        "back"
    } else {
        "front"
    }
}

pub(super) fn length(points: &[Point]) -> f64 {
    points
        .windows(2)
        .map(|pair| distance(pair[0], pair[1]))
        .sum()
}

/// `point` as every command prints one.
pub fn point_json(point: Point) -> Value {
    json!([round_mm(point.x), round_mm(point.y)])
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::attempt::{AttemptOptions, Interrupted};
    use super::super::check::tests::{board, rules, shape};
    use super::*;
    use pcbcraft_domain::geometry::{
        apply_clearance, rectangle, ClearanceClass, CopperItem, NamedArea, PadForm,
    };

    pub(crate) fn at(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    pub(crate) fn track(layer: &str, points: &[(f64, f64)]) -> Candidate {
        Candidate::Track {
            points: points.iter().map(|(x, y)| at(*x, *y)).collect(),
            layer: layer.into(),
            width: None,
        }
    }

    fn via(x: f64, y: f64) -> Candidate {
        Candidate::Via {
            at: at(x, y),
            diameter: None,
            drill: None,
        }
    }

    /// The board of the check tests with two parts, R1 at (-5, 5) and R2 at
    /// (0, 5), each with a GND pad on the left and an SDA pad on the right,
    /// and an SDA track at the pad of R1. The file calls that one `stub`, and
    /// the SDA track along y = 0 `bus`.
    pub(crate) fn draft() -> Draft {
        let mut board = board();
        for (name, x) in [("R1", -5.0), ("R2", 0.0)] {
            let mut own = Vec::new();
            for (pad, dx, net) in [("1", -1.0, "GND"), ("2", 1.0, "SDA")] {
                let mut shape = shape(
                    Source::Pad,
                    "F.Cu",
                    Some(net),
                    rectangle(at(x + dx, 5.0), 0.8, 0.8),
                );
                shape.pad = Some(pad.into());
                own.push(shape);
            }
            own.push(shape(
                Source::Courtyard,
                "F.CrtYd",
                None,
                rectangle(at(x, 5.0), 3.2, 1.4),
            ));
            for mut shape in own {
                shape.reference = Some(name.into());
                board.shapes.push(shape);
            }
            let mut part = FootprintName::named(name, "R");
            part.at = at(x, 5.0);
            board.footprints.push(part);
        }
        board.shapes.push(shape(
            Source::Track,
            "F.Cu",
            Some("SDA"),
            pcbcraft_domain::geometry::stadium(at(-4.0, 5.0), at(-4.0, 7.0), 0.25),
        ));
        let stub = board.shapes.len() - 1;
        for (id, shape, ends) in [
            ("bus", 1, [at(-5.0, 0.0), at(5.0, 0.0)]),
            ("stub", stub, [at(-4.0, 5.0), at(-4.0, 7.0)]),
        ] {
            board.shapes[shape].width = Some(0.25);
            board.copper.push(CopperItem {
                id: id.into(),
                shapes: shape..shape + 1,
                ends,
                length_mm: distance(ends[0], ends[1]),
                hold: None,
            });
        }
        apply_clearance(&mut board, &rules());
        Draft::new(Arc::new(board), Arc::new(rules()))
    }

    /// The same with a plated hole of R1 far outside of its courtyard, at
    /// (-6.5, 7.5), which the courtyards of other parts may keep out.
    pub(crate) fn with_hole(is_kept_out: bool) -> Draft {
        let draft = draft();
        let mut board = (**draft.board()).clone();
        let outline = Outline::Circle {
            center: at(-6.5, 7.5),
            radius: 0.2,
        };
        let mut hole = shape(Source::Hole, "drill", None, outline);
        hole.reference = Some("R1".into());
        hole.pad_form = Some(PadForm::Through);
        board.shapes.push(hole);
        let rules = ClearanceRules {
            no_plated_hole_in_yard: is_kept_out,
            ..rules()
        };
        Draft::new(Arc::new(board), Arc::new(rules))
    }

    #[test]
    fn a_courtyard_keeps_holes_of_other_parts_out_when_that_is_a_rule() {
        // R2 over the hole, and R1 with its hole into the courtyard of R2.
        for (part, to) in [("R2", at(-6.5, 7.5)), ("R1", at(1.5, 2.5))] {
            let moved = |is_kept_out| {
                let mut draft = with_hole(is_kept_out);
                draft.move_part(part, MoveTo::at(to), false).unwrap()
            };
            let free = moved(false);
            assert_eq!(free["ok"], true, "{free}");
            let refused = moved(true);
            let broken = refused["violations"].as_array().unwrap();
            assert_eq!(broken.len(), 1, "{refused}");
            assert_eq!(broken[0]["rule"], "hole-in-courtyard");
        }
        let rules = with_hole(true).rules.clone();
        let mut hole = with_hole(true).board().shapes.last().unwrap().clone();
        assert!(rules.is_kept_out_of_yards(&hole));
        hole.pad_form = Some(PadForm::NonPlated);
        assert!(!rules.is_kept_out_of_yards(&hole));
    }

    #[test]
    fn a_second_track_sees_the_first() {
        let mut draft = draft();
        let first = draft
            .add("GND", &track("F.Cu", &[(-8.0, -4.0), (8.0, -4.0)]), false)
            .unwrap();
        assert_eq!((&first["added"], &first["id"]), (&json!(true), &json!(1)));
        let across = track("F.Cu", &[(0.0, -6.0), (0.0, -2.0)]);
        let second = draft.add("VCC", &across, false).unwrap();
        assert_eq!(second["ok"], false, "{second}");
        assert_eq!(second["added"], false);
        assert_eq!(second["violations"][0]["draft"], 1, "names the change");
        assert_eq!(draft.items().len(), 1);
        // The same net may cross, and the board itself never changed.
        let same = draft.add("GND", &across, false).unwrap();
        assert_eq!(same["connects"][0]["draft"], 1, "{same}");
        let plain = check_among(&draft.base, &draft.rules, "VCC", &across, Owners::default());
        assert_eq!(plain.unwrap()["ok"], true);
    }

    #[test]
    fn a_via_without_a_track_or_pad_of_its_net_stands_alone() {
        let mut draft = draft();
        draft.add("VCC", &via(-6.0, -6.0), false).unwrap();
        let of = |draft: &Draft| draft.summary(None).unwrap()["freeVias"].clone();
        let alone = json!([{"change": 1, "net": "VCC", "at": [-6.0, -6.0], "pours": ["B.Cu"]}]);
        assert_eq!(of(&draft), alone);
        assert!(draft.stands_alone(draft.items()[0]));
        let way = track("F.Cu", &[(-6.0, -6.0), (-3.0, -6.0)]);
        draft.add("VCC", &way, false).unwrap();
        assert_eq!(of(&draft), json!([]));
        assert!(!draft.stands_alone(draft.items()[1]), "a track is no via");
    }

    #[test]
    fn a_forced_change_stays_and_is_reported() {
        let mut draft = draft();
        let blocked = track("F.Cu", &[(0.0, -2.0), (0.0, 2.0)]);
        assert_eq!(
            draft.add("GND", &blocked, false).unwrap()["id"],
            Value::Null
        );
        assert!(draft.is_empty());
        let forced = draft.add("GND", &blocked, true).unwrap();
        assert_eq!(
            (&forced["ok"], &forced["added"]),
            (&json!(false), &json!(true))
        );
        let summary = draft.summary(None).unwrap();
        assert_eq!(summary["ok"], false);
        assert_eq!(summary["nets"][0]["violations"][0]["change"], 1);
        assert_eq!(summary["violations"], summary["nets"][0]["violations"]);
        assert_eq!(draft.broken().len(), 1);
    }

    #[test]
    fn a_track_takes_the_way_that_is_free() {
        let mut draft = draft();
        let points = |answer: &Value| answer["candidate"]["points"].clone();
        let mut run = |from: (f64, f64), to: (f64, f64), angle| {
            let ends = [at(from.0, from.1), at(to.0, to.1)];
            let track = (&ends[..], "F.Cu", None);
            draft.add_track("GND", track, angle, false).unwrap()
        };
        let open = run((-8.0, -6.0), (-4.0, -4.0), TrackAngle::Deg45);
        assert_eq!(
            points(&open),
            json!([[-8.0, -6.0], [-6.0, -6.0], [-4.0, -4.0]])
        );
        let free = run((4.0, -6.0), (8.0, -4.0), TrackAngle::Free);
        assert_eq!(points(&free), json!([[4.0, -6.0], [8.0, -4.0]]));
        // A via on the first way: the other one is taken.
        let mut draft = super::tests::draft();
        draft.add("VCC", &via(-6.0, -6.0), false).unwrap();
        let ends = [at(-8.0, -6.0), at(-4.0, -4.0)];
        let around = draft
            .add_track("GND", (&ends, "F.Cu", None), TrackAngle::Deg45, false)
            .unwrap();
        assert_eq!(around["added"], true, "{around}");
        assert_eq!(
            points(&around),
            json!([[-8.0, -6.0], [-6.0, -4.0], [-4.0, -4.0]])
        );
    }

    #[test]
    fn a_corner_on_a_via_of_the_net_is_not_cut() {
        let turn = [at(-8.0, -6.0), at(-8.0, -4.0), at(-6.0, -4.0)];
        let corners = |draft: &mut Draft| {
            let answer = draft
                .add_track("GND", (&turn, "F.Cu", None), TrackAngle::Deg45, false)
                .unwrap();
            assert_eq!(answer["added"], true, "{answer}");
            answer["candidate"]["points"].as_array().unwrap().len()
        };
        assert_eq!(corners(&mut draft()), 4);
        let mut with_via = draft();
        with_via.add("GND", &via(-8.0, -4.0), false).unwrap();
        assert_eq!(corners(&mut with_via), 3);
    }

    #[test]
    fn undo_and_remove_restore_the_board() {
        let mut draft = draft();
        let start = Arc::clone(draft.board());
        draft.add("GND", &via(5.0, -5.0), false).unwrap();
        draft
            .add("GND", &track("F.Cu", &[(5.0, -5.0), (7.0, -5.0)]), false)
            .unwrap();
        draft.add("VCC", &via(-5.0, -5.0), false).unwrap();
        draft.remove(1).unwrap();
        let left: Vec<u32> = draft.items().iter().map(|item| item.id).collect();
        assert_eq!(left, [2, 3]);
        assert_eq!(draft.board().shapes.len(), start.shapes.len() + 1 + 3);
        assert!(draft
            .remove(1)
            .unwrap_err()
            .to_string()
            .starts_with("no change '1'"));
        assert_eq!(
            (draft.undo(), draft.undo(), draft.undo()),
            (Some(3), Some(2), None)
        );
        assert_eq!(**draft.board(), *start);
        // An id is never used again.
        assert_eq!(draft.add("GND", &via(5.0, -5.0), false).unwrap()["id"], 4);
    }

    /// Rules ask for it by name, wherever the part is.
    #[test]
    fn an_area_in_a_footprint_goes_with_its_part() {
        let base = draft();
        let mut board = BoardGeometry::clone(base.board());
        let area = |x: f64, y: f64| {
            let outline = rectangle(at(x, y), 1.0, 2.0);
            NamedArea::new("quiet".into(), vec!["F.Cu".into()], outline)
        };
        board.areas = vec![
            area(-5.0, 5.0).of_part(Some("R1".into())),
            area(0.0, 0.0).of_part(None),
        ];
        let mut draft = Draft::new(Arc::new(board), Arc::clone(&base.rules));
        let to = MoveTo {
            back: Some(true),
            ..MoveTo::at(at(-5.0, -5.0)).rotated(90.0)
        };
        draft.move_part("R1", to, true).unwrap();
        let areas = &draft.board().areas;
        let window = outline_window(&areas[0].outline);
        assert!((window.width() - 2.0).abs() < 1e-9 && (window.height() - 1.0).abs() < 1e-9);
        assert!(distance(window.center(), at(-5.0, -5.0)) < 1e-9);
        assert_eq!(areas[0].layers, ["B.Cu"]);
        assert_eq!(areas[1], area(0.0, 0.0));
    }

    #[test]
    fn a_copy_is_independent() {
        let mut one = draft();
        one.add("GND", &via(5.0, -5.0), false).unwrap();
        let mut two = one.clone();
        two.add("GND", &via(7.0, -5.0), false).unwrap();
        one.undo();
        assert_eq!((one.items().len(), two.items().len()), (0, 2));
    }

    #[test]
    fn a_moved_part_is_checked_and_names_the_tracks_it_leaves() {
        let mut draft = draft();
        let onto = draft
            .move_part("R1", MoveTo::at(at(-2.0, 5.0)), false)
            .unwrap();
        assert_eq!(onto["added"], false);
        let rules: Vec<&str> = onto["violations"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["rule"].as_str().unwrap())
            .collect();
        assert!(rules.contains(&"courtyard-overlap"), "{onto}");
        assert!(rules.contains(&"clearance"), "{onto}");
        assert_eq!(draft.board().footprints[0].at, at(-5.0, 5.0));
        // Courtyards 3.2 mm wide may touch, as in KiCad.
        let mut beside = |x: f64| {
            let to = MoveTo::at(at(x, 5.0));
            draft.move_part("R2", to, false).unwrap()["ok"] == true
        };
        assert!(!beside(-1.81));
        assert!(beside(-1.8));
        draft.undo();

        let away = draft
            .move_part("R1", MoveTo::at(at(-5.0, -5.0)).rotated(90.0), false)
            .unwrap();
        assert_eq!(away["added"], true, "{away}");
        assert_eq!(away["looseTracks"].as_array().unwrap().len(), 1);
        assert_eq!(away["looseTracks"][0]["pad"], "2");
        let pad = super::super::shapes::find_pad(draft.board(), "R1", "2").unwrap();
        assert_eq!(pad["at"], json!([-5.0, -6.0]), "turned counterclockwise");
        // R2 can now take its place, and a second move replaces the first.
        draft
            .move_part("R2", MoveTo::at(at(-5.0, 5.0)), false)
            .unwrap();
        draft
            .move_part("R2", MoveTo::at(at(-6.0, 5.0)), true)
            .unwrap();
        assert_eq!(draft.items_json().len(), 2);
        assert_eq!(draft.items_json()[1]["at"], json!([-6.0, 5.0]));
        draft.undo();
        assert_eq!(draft.items_json()[1]["at"], json!([-5.0, 5.0]));
        assert!(draft.move_part("R9", MoveTo::default(), false).is_err());
    }

    #[test]
    fn a_rule_area_of_a_part_goes_where_the_part_goes() {
        let mut board = BoardGeometry::clone(draft().base());
        // Over a part of its own pad too, which counts nowhere.
        let around = rectangle(at(-5.5, 7.0), 2.0, 4.0);
        let mut area = shape(Source::Keepout, "F.Cu", None, around);
        if let ClearanceClass::Keepout(forbids) = &mut area.clearance_class {
            forbids.pads = true;
        }
        area.reference = Some("R1".into());
        board.shapes.push(area);
        let base = Draft::new(Arc::new(board), Arc::new(rules()));
        let area = |draft: &Draft| {
            let mut shapes = draft.part_shapes("R1");
            let area = shapes.find(|shape| shape.source == Source::Keepout);
            let area = area.expect("R1 has one");
            (area.layer.clone(), outline_window(&area.occupied).center())
        };
        let broken = |answer: &Value| -> Vec<Value> {
            let list = answer["violations"].as_array().unwrap().iter();
            let keys = ["rule", "source", "ref", "net"];
            list.map(|entry| keys.iter().map(|key| entry[key].clone()).collect())
                .collect()
        };
        let through = |draft: &Draft| {
            let (layer, middle) = area(draft);
            let points = [(middle.x - 1.5, middle.y), (middle.x + 1.5, middle.y)];
            draft.clone().add("GND", &track(&layer, &points), false)
        };
        let inside = json!(["keepout", "keepout", "R1", null]);
        assert!(broken(&through(&base).unwrap()).contains(&inside));

        for (to, layer, middle) in [
            (MoveTo::at(at(-5.0, -5.0)), "F.Cu", at(-5.5, -3.0)),
            (
                MoveTo::at(at(5.0, -5.0)).rotated(90.0),
                "F.Cu",
                at(7.0, -4.5),
            ),
            (
                MoveTo {
                    back: Some(true),
                    ..MoveTo::at(at(-5.0, -5.0))
                },
                "B.Cu",
                at(-5.5, -7.0),
            ),
        ] {
            let mut draft = base.clone();
            let answer = draft.move_part("R1", to, false).unwrap();
            assert_eq!(answer["ok"], true, "{answer}");
            let now = area(&draft);
            assert_eq!(now.0, layer);
            assert!(distance(now.1, middle) < 1e-9, "{now:?} is not {middle:?}");
            assert_eq!(
                broken(&through(&draft).unwrap()),
                std::slice::from_ref(&inside)
            );
            // Nothing is left where it was.
            let old = track("F.Cu", &[(-7.0, 8.0), (-4.5, 8.0)]);
            assert_eq!(draft.add("GND", &old, false).unwrap()["ok"], true);
        }

        // It may not come down on a track, but on the other face it may.
        let mut draft = base.clone();
        let onto = MoveTo::at(at(-5.0, -3.0));
        let answer = draft.move_part("R1", onto, false).unwrap();
        let caught = json!(["keepout", "track", null, "SDA"]);
        assert_eq!(broken(&answer), [caught], "{answer}");
        let back = MoveTo {
            back: Some(true),
            ..MoveTo::at(at(-5.0, 1.9))
        };
        let answer = draft.move_part("R1", back, false).unwrap();
        assert_eq!(answer["ok"], true, "{answer}");
    }

    #[test]
    fn a_part_on_the_other_face_meets_what_is_there() {
        let mut draft = draft();
        let to = |x: f64| MoveTo {
            back: Some(true),
            ..MoveTo::at(at(x, 5.0))
        };
        // The GND pad of the board is on the back at (5, 5).
        let onto = draft.move_part("R1", to(6.0), false).unwrap();
        assert_eq!(onto["ok"], true, "GND meets GND: {onto}");
        assert_eq!(
            (&onto["side"], &onto["at"][0]),
            (&json!("back"), &json!(6.0))
        );
        assert_eq!(onto["looseTracks"][0]["pad"], "2");
        let onto = draft.move_part("R1", to(4.0), false).unwrap();
        assert_eq!(
            onto["violations"][0]["ownPad"], "2",
            "SDA meets GND: {onto}"
        );
        // R2 is on the front, so the back below it is free.
        let below = draft.move_part("R1", to(0.0), false).unwrap();
        assert_eq!(below["ok"], true, "{below}");
        let layers: BTreeSet<&str> = draft.part_shapes("R1").map(|own| &*own.layer).collect();
        assert_eq!(layers, BTreeSet::from(["B.Cu", "B.CrtYd"]));
        assert!(draft.board().footprints[0].back);
        // It stays there when only its place is given, and the list says all.
        draft
            .move_part("R1", MoveTo::at(at(0.0, 6.0)).rotated(90.0), false)
            .unwrap();
        let item = &draft.items_json()[0];
        assert_eq!(
            (&item["side"], &item["rotation"]),
            (&json!("back"), &json!(90.0))
        );
        assert_eq!(item["from"]["side"], "front");
        let start = tests::draft();
        while draft.undo().is_some() {}
        assert_eq!(draft.board(), start.board());
    }

    #[test]
    fn a_locked_part_moves_only_with_consent() {
        let mut board = (*draft().base).clone();
        board.footprints[0].locked = true;
        let mut draft = Draft::new(Arc::new(board), Arc::new(rules()));
        let to = MoveTo::at(at(-5.0, -5.0));
        let err = draft.move_part("R1", to, true).unwrap_err().to_string();
        assert!(
            err.contains("R1 is locked") && err.contains("locked: true"),
            "{err}"
        );
        let agreed = MoveTo {
            locks: Locks::Override,
            ..to
        };
        assert_eq!(draft.move_part("R1", agreed, false).unwrap()["ok"], true);
        draft
            .move_part("R2", MoveTo::at(at(0.0, 6.0)), false)
            .unwrap();
        let items = draft.items_json();
        assert_eq!(items[0]["locked"], true, "{items:?}");
        assert_eq!(items[1]["locked"], Value::Null, "{items:?}");
    }

    #[test]
    fn parts_change_places_when_only_the_end_counts() {
        let mut draft = draft();
        // The courtyards are 3.2 wide, and the parts 5 apart.
        let places = [("R1", at(0.0, 5.0)), ("R2", at(-5.0, 5.0))];
        let moves = places.map(|(name, to)| (name, MoveTo::at(to)));
        assert_eq!(
            draft.move_part("R1", moves[0].1, false).unwrap()["added"],
            false
        );
        let start = Arc::clone(draft.board());
        let answer = draft.move_parts(&moves, false).unwrap();
        assert_eq!(
            (&answer["ok"], &answer["added"], &answer["violations"]),
            (&json!(true), &json!(true), &json!([])),
            "{answer}"
        );
        let ids = [&answer["parts"][0]["id"], &answer["parts"][1]["id"]];
        assert_eq!(ids, [&json!(1), &json!(2)]);
        assert_eq!(draft.summary(None).unwrap()["ok"], true);
        assert_eq!(draft.items_json()[1]["at"], json!([-5.0, 5.0]));
        // One step back is both parts.
        assert_eq!(draft.undo(), Some(1));
        assert!(draft.is_empty());
        assert_eq!(*draft.board(), start);

        // All or none, and two parts that are in each other's way say so once.
        let both = [("R1", at(0.0, 9.0)), ("R2", at(1.0, 9.0))];
        let both = both.map(|(name, to)| (name, MoveTo::at(to)));
        let answer = draft.move_parts(&both, false).unwrap();
        assert_eq!(answer["added"], false, "{answer}");
        let yards = answer["violations"].as_array().unwrap().iter();
        let yards: Vec<&Value> = yards
            .filter(|one| one["rule"] == "courtyard-overlap")
            .collect();
        assert_eq!(yards.len(), 1, "{answer}");
        assert_eq!(
            (&yards[0]["ownRef"], &yards[0]["ref"]),
            (&json!("R1"), &json!("R2"))
        );
        assert!(draft.is_empty());
        assert_eq!(*draft.board(), start);
        assert_eq!(draft.move_parts(&both, true).unwrap()["added"], true);

        let twice = draft.move_parts(&[moves[0], moves[0]], false);
        assert!(twice.unwrap_err().to_string().contains("twice"));
    }

    #[test]
    fn an_attempt_keeps_parts_that_change_places() {
        let mut draft = draft();
        let places = [("R1", at(0.0, 5.0)), ("R2", at(-5.0, 5.0))];
        let moves = places.map(|(name, to)| (name, MoveTo::at(to)));
        let options = AttemptOptions {
            only_try: true,
            ..AttemptOptions::default()
        };
        let row = draft.attempt("swap", &options, |mut own| {
            let done = own.move_parts(&moves, false);
            let done = done.map(|answer| assert_eq!(answer["ok"], true));
            (own, done.map_err(Interrupted::Failed))
        });
        assert_eq!(row.unwrap()["result"], "fits");
        assert!(draft.is_empty());
        let chosen = draft.choose(None).unwrap().unwrap();
        assert_eq!(chosen["result"], "kept", "{chosen}");
        assert_eq!(draft.items().len(), 2);
    }

    #[test]
    fn a_track_drawn_to_a_moved_pad_connects_there() {
        let mut draft = draft();
        draft
            .move_part("R1", MoveTo::at(at(-5.0, -5.0)), false)
            .unwrap();
        let answer = draft
            .add("SDA", &track("F.Cu", &[(-4.0, -5.0), (-4.0, 0.0)]), false)
            .unwrap();
        let ends: Vec<&Value> = answer["connects"].as_array().unwrap().iter().collect();
        assert!(ends.iter().any(|end| end["ref"] == "R1"), "{answer}");
    }

    #[test]
    fn a_summary_measures_what_was_proposed() {
        let mut draft = draft();
        // From the SDA pad of R2 down to the SDA track along y = 0.
        draft
            .add(
                "SDA",
                &track("F.Cu", &[(1.0, 5.0), (1.0, 3.0), (3.0, 3.0)]),
                false,
            )
            .unwrap();
        let open = draft.summary(Some("SDA")).unwrap();
        assert_eq!(open["lengthMm"], 4.0);
        assert_eq!(open["looseEnds"][0]["at"], json!([3.0, 3.0]), "{open}");
        assert_eq!(draft.summary(None).unwrap()["looseEnds"], open["looseEnds"]);
        assert_eq!(open["joined"]["byTracks"], false);
        assert_eq!(open["joined"]["groups"], 2);
        draft
            .add("SDA", &track("F.Cu", &[(3.0, 3.0), (3.0, 0.0)]), false)
            .unwrap();
        draft
            .add("SDA", &track("F.Cu", &[(-4.0, 5.0), (-4.0, 0.0)]), false)
            .unwrap();
        let done = draft.summary(Some("SDA")).unwrap();
        assert_eq!(done["ok"], true, "{done}");
        assert_eq!(done["looseEnds"], json!([]));
        assert_eq!(done["joined"], json!({"byTracks": true, "withPours": true}));
        assert_eq!(done["tracksMm"], json!({"F.Cu": 12.0}));
        // The GND pad of R2 is 1.6 mm from the track, R1's 1.475 mm.
        assert_eq!(done["smallestMargin"], Value::Null, "{done}");
        draft
            .add("GND", &track("F.Cu", &[(0.0, 0.6), (2.0, 0.6)]), false)
            .unwrap();
        let tight = draft.summary(Some("GND")).unwrap();
        assert_eq!(tight["ok"], true, "{tight}");
        assert!(draft.summary(Some("nope")).is_err());
    }

    #[test]
    fn a_connection_that_the_board_had_is_missed() {
        let mut draft = draft();
        let link = track("F.Cu", &[(-4.0, 5.0), (-4.0, 0.0), (1.0, 0.0), (1.0, 5.0)]);
        draft.add("SDA", &link, false).unwrap();
        // The same board with that track in its file.
        let mut routed = Draft::new(draft.as_board(), Arc::clone(&draft.rules));
        assert_eq!(routed.summary(Some("SDA")).unwrap()["opens"], false);
        routed
            .move_part("R1", MoveTo::at(at(-5.0, -5.0)), false)
            .unwrap();
        let away = routed.summary(None).unwrap();
        assert_eq!(
            (&away["ok"], &away["opens"]),
            (&json!(true), &json!(["SDA"]))
        );
        assert_eq!(away["nets"], json!([]), "only a pad of it went elsewhere");
        let again = track("F.Cu", &[(-4.0, -5.0), (-4.0, 0.0)]);
        routed.add("SDA", &again, false).unwrap();
        let back = routed.summary(None).unwrap();
        assert_eq!(back["opens"], json!([]));
        assert_eq!(back["nets"][0]["opens"], false);
    }
}

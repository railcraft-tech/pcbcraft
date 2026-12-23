//! A board with proposed changes on it: tracks, vias, and moved parts that
//! see each other, and tracks that are taken away. It is a model only. Nothing
//! here writes to a KiCad file.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use pcbcraft_domain::geometry::{
    distance, filled_separation, footprint_motion, joined_copper, map_outline, occupied_window,
    opposite_layer, outline_window, overlap_depth, track_paths, BoardGeometry, Change,
    ClearanceRules, FootprintName, GeometryError, Outline, Placement, Point, Shape, Source,
    TrackAngle, Window,
};
use pcbcraft_domain::names::unknown;
use serde::Deserialize;
use serde_json::{json, Value};

use super::attempt::{Attempt, Block};
use super::check::{
    check_among, close, measure_json, near, place, reach, violations_json, Candidate, Measure,
    Owners, Placed,
};
use super::dump::round_mm;
use super::unroute::copper_json;

/// Gaps this much wider than the rules ask for still count as the smallest
/// margin of a draft.
const MARGIN_REACH: f64 = 1.0;
/// Copper this close touches.
const TOUCH: f64 = 1e-6;
/// Courtyards may overlap this much: rounding in the board file.
const YARD_TOUCH: f64 = 1e-3;
/// Groups of pads, and pads in one group, that a summary names.
const NAMED: usize = 12;

/// One change of a draft. The id stays the same when others are removed.
#[derive(Debug, Clone, PartialEq)]
pub struct DraftItem {
    pub id: u32,
    pub change: Change,
}

/// Where a part is to go. What is left out stays as it is.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct MoveTo {
    pub at: Option<Point>,
    pub rotation: Option<f64>,
    /// To the back face, or to the front.
    pub back: Option<bool>,
}

impl MoveTo {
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
    owners: Vec<u32>,
    pub(super) items: Vec<DraftItem>,
    pub(super) next: u32,
    pub(super) attempts: Vec<Attempt>,
    /// The attempt that is running on this draft.
    pub(super) block: Option<Block>,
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
        }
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
        let mut first = None;
        for points in track_paths(points, angle, |at| self.connected(at, layer, net)) {
            let track = Candidate::Track {
                points,
                layer: layer.into(),
                width,
            };
            let answer = self.check(net, &track)?;
            if answer["ok"] == true {
                return Ok(self.keep(net, &track, answer, force));
            }
            first.get_or_insert((track, answer));
        }
        let (track, answer) = first.expect("there is always a way");
        Ok(self.keep(net, &track, answer, force))
    }

    fn check(&self, net: &str, candidate: &Candidate) -> Result<Value, GeometryError> {
        check_among(&self.board, &self.rules, net, candidate, self.owners(None))
    }

    /// Whether a pad, via, or track of the net is at a point.
    fn connected(&self, at: Point, layer: &str, net: &str) -> bool {
        self.copper_at(at, layer, net)
            .any(|index| self.board.shapes[index].source != Source::Zone)
    }

    /// Add a checked change when it is legal or forced, and say so.
    fn keep(&mut self, net: &str, candidate: &Candidate, mut answer: Value, force: bool) -> Value {
        let size = |key: &str| answer["candidate"][key].as_f64().unwrap_or_default();
        let change = match candidate {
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
        };
        let id = if force || answer["ok"] == true {
            Some(self.put(change))
        } else {
            if self.in_attempt() {
                let item = DraftItem { id: 0, change };
                let measures = self.measures(&item).0;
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
        match &change {
            Change::Move { reference, to } => self.place_part(reference, *to),
            Change::Unroute { ids } => self.show_copper(ids, false),
            Change::Track { .. } | Change::Via { .. } => {}
        }
        let shapes = change.shapes(&self.base.copper_layers, &self.rules);
        let id = self.remember(change);
        if !shapes.is_empty() {
            let board = Arc::make_mut(&mut self.board);
            for shape in shapes {
                board.push_shape(shape);
                self.owners.push(id);
            }
        }
        id
    }

    fn remember(&mut self, change: Change) -> u32 {
        let id = self.next;
        self.next += 1;
        self.items.push(DraftItem { id, change });
        id
    }

    /// Move a footprint when nothing is in the way or `force` says so.
    pub fn move_part(
        &mut self,
        reference: &str,
        to: MoveTo,
        force: bool,
    ) -> Result<Value, GeometryError> {
        let part = self.footprint(reference)?;
        if part.locked {
            return Err(GeometryError::Unknown(format!(
                "{reference} is locked. Unlock it in KiCad first"
            )));
        }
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
        let attached = self.attached(reference);
        self.place_part(reference, to);
        let loose = self.loose(reference, attached);
        let checked = self.check_part(reference);
        let change = Change::Move {
            reference: reference.into(),
            to,
        };
        let id = if force || checked.violations.is_empty() {
            Some(self.remember(change))
        } else {
            self.refuse(&change, &checked.measures);
            self.place_part(reference, from);
            None
        };
        Ok(json!({
            "unit": "mm",
            "ok": checked.violations.is_empty(),
            "ref": reference,
            "at": point_json(to.at),
            "rotation": round_mm(to.rotation),
            "side": side(to.back),
            "violations": checked.violations,
            "cutsPours": checked.pours,
            "looseTracks": loose,
            "added": id.is_some(),
            "id": id,
        }))
    }

    fn footprint(&self, reference: &str) -> Result<&FootprintName, GeometryError> {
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
    fn place_part(&mut self, reference: &str, to: Placement) {
        let base = Arc::clone(&self.base);
        let index = base
            .footprints
            .iter()
            .position(|part| part.reference == reference)
            .expect("the part is on the board");
        let home = base.footprints[index].placement();
        let motion = footprint_motion(home, to);
        let board = Arc::make_mut(&mut self.board);
        let part = &mut board.footprints[index];
        (part.at, part.rotation, part.back) = (to.at, to.rotation, to.back);
        for (index, shape) in base.shapes.iter().enumerate() {
            if shape.reference.as_deref() == Some(reference) {
                let mut moved = shape.with_outlines(
                    map_outline(&shape.occupied, motion),
                    map_outline(&shape.clearance, motion),
                );
                if home.back != to.back {
                    moved.layer = opposite_layer(&shape.layer, &base.copper_layers);
                }
                board.replace_shape(index, moved);
            }
        }
    }

    pub(super) fn part_shapes<'a>(&'a self, reference: &'a str) -> impl Iterator<Item = &'a Shape> {
        self.board.shapes[..self.base.shapes.len()]
            .iter()
            .filter(move |shape| shape.reference.as_deref() == Some(reference))
    }

    /// Tracks and vias that touch a pad of the part, with the pad and where.
    fn attached(&self, reference: &str) -> Vec<(usize, String, Point)> {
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
    fn loose(&self, reference: &str, attached: Vec<(usize, String, Point)>) -> Vec<Value> {
        let mut listed: Vec<Value> = Vec::new();
        for (index, pad, at) in attached {
            let shape = &self.board.shapes[index];
            let held = self.part_shapes(reference).any(|pad| {
                pad.source == Source::Pad
                    && pad.net == shape.net
                    && pad.layer == shape.layer
                    && filled_separation(&shape.occupied, &pad.occupied).distance <= TOUCH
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

    /// Take back the last change that is still there.
    pub fn undo(&mut self) -> Option<u32> {
        let id = self.items.last()?.id;
        self.remove(id).ok()?;
        Some(id)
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
        let first = self.base.shapes.len();
        let board = Arc::make_mut(&mut self.board);
        for own in (0..self.owners.len()).rev() {
            if self.owners[own] == id {
                board.remove_shape(first + own);
                self.owners.remove(own);
            }
        }
        Ok(())
    }

    /// Where the board file has a part.
    fn home(&self, reference: &str) -> Placement {
        let mut parts = self.base.footprints.iter();
        let part = parts.find(|part| part.reference == reference);
        part.expect("the part is on the board").placement()
    }

    fn check_part(&self, reference: &str) -> PartCheck {
        let board = &*self.board;
        let owners = self.owners(None);
        let shapes: Vec<&Shape> = self.part_shapes(reference).collect();
        let mut check = PartCheck::default();
        let Some(window) = occupied_window(&shapes) else {
            return check;
        };
        let reach = reach(board, &self.rules) + MARGIN_REACH;
        let among = near(board, window, reach);
        // A pad has a shape on each of its layers, and one for its hole.
        let mut by_pad: BTreeMap<&str, Vec<Measure>> = BTreeMap::new();
        for shape in &shapes {
            let Some(placed) = Placed::of_part(shape) else {
                continue;
            };
            let window = placed.window();
            let among: Vec<usize> = among
                .iter()
                .copied()
                .filter(|&index| close(board, index, window, reach))
                .collect();
            by_pad
                .entry(shape.pad.as_deref().unwrap_or_default())
                .or_default()
                .extend(placed.measures(board, &among, &self.rules, owners));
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
        for (pad, measures) in by_pad {
            for mut violation in violations_json(board, measures.clone(), owners) {
                if !pad.is_empty() {
                    violation["ownPad"] = json!(pad);
                }
                check.violations.push(violation);
            }
            check.measures.extend(measures);
        }
        check
    }

    /// Courtyards of other parts that overlap this one's.
    fn courtyards(&self, reference: &str, shapes: &[&Shape], among: &[usize]) -> Vec<Measure> {
        let mut found = Vec::new();
        for yard in shapes
            .iter()
            .filter(|shape| shape.source == Source::Courtyard)
        {
            for &index in among {
                let other = &self.board.shapes[index];
                if other.source != Source::Courtyard
                    || other.layer != yard.layer
                    || other.reference.as_deref() == Some(reference)
                {
                    continue;
                }
                let gap = filled_separation(&yard.occupied, &other.occupied);
                if gap.distance > TOUCH {
                    continue;
                }
                // KiCad compares the middle of the drawn lines, and parts may
                // touch there. The outlines here include half of each line.
                let lines = (yard.width.unwrap_or(0.0) + other.width.unwrap_or(0.0)) / 2.0;
                if overlap_depth(&yard.occupied, &other.occupied) > lines + YARD_TOUCH {
                    found.push(Measure {
                        rule: "courtyard-overlap",
                        gap: 0.0,
                        required: 0.0,
                        at: Some(gap.at),
                        other: Some(index),
                    });
                }
            }
        }
        found
    }

    /// Every rule between one change and the rest of the board and the draft.
    pub(super) fn measures(&self, item: &DraftItem) -> (Vec<Measure>, Vec<Value>, Vec<Value>) {
        let board = &*self.board;
        let owners = self.owners(Some(item.id));
        let (net, candidate) = match &item.change {
            Change::Move { reference, .. } => {
                let check = self.check_part(reference);
                return (check.measures, check.violations, check.pours);
            }
            // Nothing comes too close to copper that is gone.
            Change::Unroute { .. } => return Default::default(),
            Change::Track {
                net,
                layer,
                width,
                points,
            } => (
                net,
                Candidate::Track {
                    points: points.clone(),
                    layer: layer.clone(),
                    width: Some(*width),
                },
            ),
            Change::Via {
                net,
                at,
                diameter,
                drill,
            } => (
                net,
                Candidate::Via {
                    at: *at,
                    diameter: Some(*diameter),
                    drill: Some(*drill),
                },
            ),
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
        let violations = violations_json(board, measures.clone(), owners);
        let pours = placed.touched(board, &among, owners).1;
        (measures, violations, pours)
    }

    /// What the draft adds up to, for one net or for all it touches: lengths,
    /// vias, the tightest place, what it breaks, and whether nets are joined.
    pub fn summary(&self, net: Option<&str>) -> Result<Value, GeometryError> {
        if let Some(net) = net {
            self.base.known_net(net)?;
            let mut value = self.net_summary(net);
            value["unit"] = json!("mm");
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
                Change::Move { .. } => {
                    let (measures, mut violations, pours) = self.measures(item);
                    for violation in &mut violations {
                        violation["change"] = json!(item.id);
                    }
                    let mut value = self.item_json(item);
                    value["ok"] = json!(violations.is_empty());
                    value["smallestMargin"] = self.smallest([(item.id, measures)]);
                    value["violations"] = json!(violations);
                    value["cutsPours"] = json!(pours);
                    parts.push(value);
                }
            }
        }
        let nets: Vec<Value> = names.iter().map(|net| self.net_summary(net)).collect();
        let mut opens: Vec<&str> = nets
            .iter()
            .filter(|net| net["opens"] == true)
            .filter_map(|net| net["net"].as_str())
            .collect();
        // Nets that only a moved part has.
        let mut others = self.moved_nets();
        others.retain(|net| !names.contains(net) && self.opens(net));
        opens.extend(others);
        let total = |key: &str| -> f64 { nets.iter().filter_map(|net| net[key].as_f64()).sum() };
        let every = |key: &str| -> Vec<&Value> {
            let lists = nets.iter().chain(&parts).map(|value| &value[key]);
            lists.filter_map(Value::as_array).flatten().collect()
        };
        let violations = every("violations");
        Ok(json!({
            "unit": "mm",
            "ok": violations.is_empty(),
            "changes": self.items().len(),
            "lengthMm": round_mm(total("lengthMm")),
            "vias": total("vias") as usize,
            "violations": violations,
            "looseEnds": every("looseEnds"),
            "opens": opens,
            "nets": nets,
            "parts": parts,
        }))
    }

    fn net_summary(&self, net: &str) -> Value {
        let mut lengths: BTreeMap<&str, f64> = BTreeMap::new();
        let mut vias = 0;
        let mut violations = Vec::new();
        let mut pours: Vec<Value> = Vec::new();
        let mut measured = Vec::new();
        let mut loose = Vec::new();
        for item in &self.items {
            match &item.change {
                Change::Track {
                    net: own,
                    layer,
                    points,
                    ..
                } if own == net => {
                    *lengths.entry(layer).or_default() += length(points);
                    for end in [points.first(), points.last()].into_iter().flatten() {
                        if !self.meets(*end, layer, net, item.id) {
                            loose.push(json!({
                                "change": item.id,
                                "layer": layer,
                                "at": point_json(*end)
                            }));
                        }
                    }
                }
                Change::Via { net: own, .. } if own == net => vias += 1,
                _ => continue,
            }
            let (measures, broken, cut) = self.measures(item);
            for mut violation in broken {
                violation["change"] = json!(item.id);
                violations.push(violation);
            }
            for pour in cut {
                if !pours.contains(&pour) {
                    pours.push(pour);
                }
            }
            measured.push((item.id, measures));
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
        json!({
            "net": net,
            "ok": violations.is_empty(),
            "lengthMm": round_mm(total),
            "tracksMm": lengths,
            "vias": vias,
            "removed": removed,
            "smallestMargin": self.smallest(measured),
            "violations": violations,
            "cutsPours": pours,
            "looseEnds": loose,
            "joined": self.joined(net),
            "opens": self.opens(net),
        })
    }

    /// Whether the net is in more pieces than on the board, because a track of
    /// it is gone or a pad went elsewhere.
    pub(super) fn opens(&self, net: &str) -> bool {
        let gone = self.gone();
        let mut gone = gone.iter().map(|&item| self.base.copper_net(item));
        let loses = gone.any(|own| own == Some(net)) || self.moved_nets().contains(net);
        loses && pad_groups(&self.board, net, true).len() > pad_groups(&self.base, net, true).len()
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

    /// Whether other copper of the net, pours included, is at the end of a track.
    fn meets(&self, end: Point, layer: &str, net: &str, id: u32) -> bool {
        let owners = self.owners(Some(id));
        self.copper_at(end, layer, net)
            .any(|index| owners.of(index) != Some(id))
    }

    /// The copper of a net at a point, as indexes into the shapes.
    fn copper_at<'a>(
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
        let with_pours = pad_groups(&self.board, net, true);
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
                    let mut names: Vec<String> = group
                        .iter()
                        .take(NAMED)
                        .map(|(reference, pad)| format!("{reference}.{pad}"))
                        .collect();
                    if group.len() > NAMED {
                        names.push(format!("and {} more", group.len() - NAMED));
                    }
                    json!(names)
                })
                .collect();
        }
        value
    }

    /// Every change with exact coordinates, for whoever edits the board.
    pub fn items_json(&self) -> Vec<Value> {
        self.items()
            .into_iter()
            .map(|item| self.item_json(item))
            .collect()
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
            Change::Unroute { ids } => {
                let own = ids.iter().map(String::as_str).collect();
                let mut value = copper_json(&self.base, &self.copper_of(&own));
                value["kind"] = json!("unroute");
                value["ids"] = json!(ids);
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
        let shapes: Vec<&Shape> = match around {
            None => {
                let mut shapes = copper(None);
                shapes.extend(&tried);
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
                drafted.extend(removed.filter(of_net));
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

    pub(super) fn base(&self) -> &BoardGeometry {
        &self.base
    }

    pub(super) fn rules(&self) -> &ClearanceRules {
        &self.rules
    }

    /// Each change with the broken rules that have a place on the board.
    pub(super) fn broken(&self) -> Vec<(&DraftItem, Vec<Measure>)> {
        self.items()
            .into_iter()
            .map(|item| {
                let mut measures = self.measures(item).0;
                measures.retain(|measure| measure.broken() && measure.at.is_some());
                measures.sort_by(|left, right| left.margin().total_cmp(&right.margin()));
                (item, measures)
            })
            .filter(|(_, measures)| !measures.is_empty())
            .collect()
    }
}

/// The pads of a net that copper connects, group by group, the largest first.
fn pad_groups(board: &BoardGeometry, net: &str, pours: bool) -> Vec<BTreeSet<(String, String)>> {
    let text = |value: &Option<String>| value.clone().unwrap_or_default();
    let groups = joined_copper(board, net, pours).into_iter().map(|group| {
        let shapes = group.into_iter().map(|index| &board.shapes[index]);
        let pads = shapes.filter(|shape| shape.source == Source::Pad);
        let pads = pads.map(|pad| (text(&pad.reference), text(&pad.pad)));
        pads.collect::<BTreeSet<_>>()
    });
    let mut groups: Vec<_> = groups.filter(|group| !group.is_empty()).collect();
    groups.sort_by_key(|group| std::cmp::Reverse(group.len()));
    groups
}

#[derive(Default)]
struct PartCheck {
    measures: Vec<Measure>,
    violations: Vec<Value>,
    pours: Vec<Value>,
}

fn side(back: bool) -> &'static str {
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
    use super::super::check::tests::{board, rules, shape};
    use super::*;
    use pcbcraft_domain::geometry::{apply_clearance, rectangle, CopperItem};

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
    fn a_locked_part_stays() {
        let mut draft = draft();
        Arc::make_mut(&mut draft.board).footprints[0].locked = true;
        let to = MoveTo::at(at(-5.0, -5.0));
        let err = draft.move_part("R1", to, true).unwrap_err().to_string();
        assert!(err.contains("R1 is locked"), "{err}");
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

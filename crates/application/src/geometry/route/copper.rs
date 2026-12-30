//! The copper of a draft while it is routed: which of it can be moved, what is
//! connected, and which rules a new piece breaks.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use pcbcraft_domain::geometry::maze::{tighten, CELL};
use pcbcraft_domain::geometry::{
    distance, filled_separation, is_joined, outline_window, segment_distance, stadium_axis,
    BoardGeometry, Change, ClearanceClass, CopperItem, Grid, Outline, Point, Shape, Source, Window,
};

use super::super::check::{close, least_gap, near, place, reach, Candidate, Measure, Placed};
use super::super::draft::{length, Draft, DraftItem, PadId};
use super::super::pours::{connected, starved, Fill, Fills, Group, Pads};
use super::cuts::Poured;
use super::field::{Drill, Field, Kit, Nets, Pen};
use super::returns::Grounds;
use super::router::nearest;
use super::wishes::Priced;

/// Copper this close touches.
const TOUCH: f64 = 1e-6;

/// The pad of a pour that nothing is connected to.
pub(super) fn plane() -> PadId {
    PadId {
        part: String::new(),
        number: "plane".into(),
        nth: 0,
    }
}

/// What a net is routed with, as places in the [`Kit`].
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Tools {
    /// The widest first. The others are for places beside pads.
    pub pens: Vec<usize>,
    /// None without vias. A second one is for places beside pads.
    pub drills: Vec<usize>,
    /// For layers where custom rules do not allow all of the pens: the places
    /// in `pens` of those that they do, the usual one first. None at all where
    /// they allow no tracks.
    pub only: BTreeMap<String, Vec<usize>>,
}

/// Which copper may be moved.
#[derive(Debug, Clone, Default)]
pub(super) enum Movable {
    #[default]
    Nothing,
    /// All that is not held, but for some.
    AllBut(Stay),
}

/// What stays where it is.
#[derive(Debug, Clone)]
pub(super) struct Stay {
    nets: BTreeSet<String>,
    /// The vias of this net, because signals need them where they are.
    vias_of: Option<String>,
    pieces: BTreeSet<Piece>,
}

impl Stay {
    pub fn of(nets: BTreeSet<String>, vias_of: Option<String>) -> Self {
        Self {
            nets,
            vias_of,
            pieces: BTreeSet::new(),
        }
    }
}

/// A track or via that can be moved.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Piece {
    /// Of the board file, by its first shape.
    Base(usize),
    /// A change of the draft.
    Item(u32),
}

/// What a piece is good for.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Use {
    None,
    /// A track with a free end is good for these pieces and pads, which meet
    /// it on its way.
    UpTo(Things),
    Full,
}

/// Pieces, and shapes of pads.
type Things = BTreeSet<Result<Piece, usize>>;

/// The middle line and half the width of a straight track.
fn axis(shape: &Shape) -> Option<(Point, Point, f64)> {
    match &shape.occupied {
        Outline::Path(path) if shape.source == Source::Track => stadium_axis(path),
        _ => None,
    }
}

/// What stays the same while a grid is routed on. Threads share it.
pub(super) struct Scene {
    pub kit: Kit,
    /// For each net that is routed or can be moved.
    pub tools: BTreeMap<String, Tools>,
    pub nets: Nets,
    /// Closed by what cannot be moved.
    pub field: Field,
    pub movable: Movable,
    /// Pours that are not to be cut.
    pub poured: Poured,
    pub priced: Priced,
    /// None when vias of signals need none of ground beside them.
    pub grounds: Option<Grounds>,
    /// The largest distance any rule asks for.
    pub reach: f64,
    /// Layers past those for tracks, where only pours are.
    planes: Vec<String>,
}

/// The copper at one moment.
#[derive(Clone)]
pub(super) struct Copper {
    pub scene: Arc<Scene>,
    pub draft: Draft,
    /// The pours as they were at the last [`Self::refill`], however much was
    /// moved since. None when no net that is routed or moved has any.
    pub fills: Option<Arc<Fills>>,
    /// Pads that had too few bridges to their pour at the start, and those
    /// that lost some until the last [`Self::refill`].
    before: Arc<BTreeMap<String, Pads>>,
    starved: Arc<BTreeMap<String, Pads>>,
}

impl Movable {
    fn piece(&self, draft: &Draft, index: usize) -> Option<Piece> {
        let Self::AllBut(stay) = self else {
            return None;
        };
        let shape = &draft.board().shapes[index];
        let net = shape.net.as_ref()?;
        let is_track = shape.source == Source::Track;
        if stay.nets.contains(net) || (!is_track && stay.vias_of.as_ref() == Some(net)) {
            return None;
        }
        let base = draft.base();
        let piece = if index < base.shapes.len() {
            let item = base.copper_with(index)?;
            item.hold
                .is_none()
                .then_some(Piece::Base(item.shapes.start))
        } else {
            draft.owners(None).of(index).map(Piece::Item)
        };
        piece.filter(|piece| !stay.pieces.contains(piece))
    }

    /// All but these, and but copper that nothing would say how to make
    /// again: what no pad is connected to, and vias that no track goes to, such
    /// as those that stitch two pours.
    pub fn all_but(stay: Stay, draft: &Draft) -> Self {
        let all = Self::AllBut(stay.clone());
        let mut loose: BTreeMap<&str, BTreeSet<Piece>> = BTreeMap::new();
        for (index, shape) in draft.board().shapes.iter().enumerate() {
            if let Some((piece, net)) = all.piece(draft, index).zip(shape.net.as_deref()) {
                loose.entry(net).or_default().insert(piece);
            }
        }
        for (net, own) in &mut loose {
            for group in draft.groups(net) {
                for index in group.shapes {
                    if let Some(piece) = all.piece(draft, index) {
                        own.remove(&piece);
                    }
                }
            }
        }
        let mut pieces: BTreeSet<Piece> = loose.into_values().flatten().collect();
        pieces.extend(all.lone_vias(draft));
        Self::AllBut(Stay { pieces, ..stay })
    }

    fn lone_vias(&self, draft: &Draft) -> BTreeSet<Piece> {
        let board = draft.board();
        let mut tracks: BTreeMap<(&str, &str), Vec<usize>> = BTreeMap::new();
        for (index, shape) in board.shapes.iter().enumerate() {
            if let Some(net) = shape.net.as_ref().filter(|_| shape.source == Source::Track) {
                tracks.entry((net, &shape.layer)).or_default().push(index);
            }
        }
        let (mut all, mut held) = (BTreeSet::new(), BTreeSet::new());
        for (index, via) in board.shapes.iter().enumerate() {
            if via.source != Source::Via {
                continue;
            }
            let Some((piece, net)) = self.piece(draft, index).zip(via.net.as_ref()) else {
                continue;
            };
            all.insert(piece);
            let window = board.shape_window(index).occupied;
            let mut own = tracks
                .get(&(net.as_str(), via.layer.as_str()))
                .into_iter()
                .flatten();
            if own.any(|&track| {
                close(board, track, window, TOUCH)
                    && is_joined(&via.occupied, &board.shapes[track].occupied)
            }) {
                held.insert(piece);
            }
        }
        &all - &held
    }
}

impl Scene {
    /// `layers` are those for tracks.
    pub fn new(
        draft: &Draft,
        (kit, tools): (Kit, BTreeMap<String, Tools>),
        layers: &[String],
        grid: Grid,
        movable: Movable,
    ) -> Self {
        let board = draft.board();
        let nets = Nets::of(board, &kit.spacing);
        let pours = board.pours.iter();
        let own = pours.filter(|pour| pour.net.as_ref().is_some_and(|net| tools.contains_key(net)));
        let mut planes: Vec<String> = Vec::new();
        for layer in own.flat_map(|pour| &pour.layers) {
            if !layers.contains(layer) && !planes.contains(layer) {
                planes.push(layer.clone());
            }
        }
        let moves = (0..board.shapes.len()).map(|index| movable.piece(draft, index).is_some());
        let moves: Vec<bool> = moves.collect();
        let skip = |index: usize| moves[index];
        Self {
            poured: Poured::of(draft, &nets, &grid, layers, &kit.cuts),
            priced: Priced::of(&kit.costs, &grid, layers),
            grounds: Grounds::of(draft, &kit, &grid, layers),
            field: Field::of(board, (&draft.rules, &nets), grid, layers, &kit, &skip),
            reach: reach(board, &draft.rules).max(kit.spacing.most()),
            kit,
            tools,
            nets,
            movable,
            planes,
        }
    }

    pub fn grid(&self) -> &Grid {
        &self.field.grid
    }

    /// The layers for tracks, and past them the planes.
    pub fn layers(&self) -> impl Iterator<Item = (usize, &str)> {
        let layers = self.field.layers.iter().chain(&self.planes);
        layers.map(String::as_str).enumerate()
    }

    /// Points along a line, about one for each cell.
    pub fn places<'a>(&self, line: &'a [Point]) -> impl Iterator<Item = Point> + 'a {
        let step = self.grid().step;
        line.windows(2).flat_map(move |pair| {
            let (from, to) = (pair[0], pair[1]);
            let steps = (distance(from, to) / step).ceil().max(1.0) as usize;
            (0..steps).map(move |at| {
                let share = at as f64 / steps as f64;
                Point::new(
                    from.x + (to.x - from.x) * share,
                    from.y + (to.y - from.y) * share,
                )
            })
        })
    }

    /// How much a line of a net goes where tracks are better not: what each
    /// place there costs more than a free one.
    fn dear(&self, net: &str, layer: usize, line: &[Point]) -> u32 {
        let owner = self.nets.number(Some(net));
        let cells = self.places(line).filter_map(|at| self.grid().cell(at));
        let more = cells.map(|cell| {
            let is_open = self.field.dear[layer].is_open(cell, owner);
            self.priced.at(layer, cell) - CELL + if is_open { 0 } else { CELL }
        });
        more.sum()
    }

    /// What a length costs to go.
    pub fn price(&self, mm: f64) -> u32 {
        (mm / self.grid().step * f64::from(CELL)) as u32
    }

    pub fn moves(&self) -> bool {
        matches!(self.movable, Movable::AllBut(..))
    }

    /// [`Tools::only`] of a net for each layer for tracks.
    pub fn only(&self, net: &str) -> Vec<Option<&Vec<usize>>> {
        let only = &self.tools[net].only;
        let layers = self.field.layers.iter();
        layers.map(|layer| only.get(layer)).collect()
    }

    pub fn drill(&self, net: &str) -> Drill {
        let drill = self.tools[net].drills.first();
        self.kit.drills[*drill.expect("only a drill makes vias")]
    }
}

impl Copper {
    pub fn new(scene: Scene, draft: Draft) -> Self {
        let mut copper = Self {
            scene: Arc::new(scene),
            draft,
            fills: None,
            before: Arc::default(),
            starved: Arc::default(),
        };
        copper.refill();
        copper.before = std::mem::take(&mut copper.starved);
        copper
    }

    /// Fill the pours anew around the copper there is now.
    pub fn refill(&mut self) {
        let poured = self.poured().next().is_some();
        self.fills = poured.then(|| Arc::clone(self.draft.shared_fills()));
        let Some(fills) = &self.fills else {
            return;
        };
        let mut starved = fills.starved.clone();
        starved.retain(|net, pads| {
            if let Some(before) = self.before.get(net) {
                pads.retain(|pad| !before.contains(pad));
            }
            !pads.is_empty() && self.scene.tools.contains_key(net)
        });
        self.starved = Arc::new(starved);
    }

    /// Whether a pad has too few bridges to its pour that had enough.
    pub fn starves(&self) -> bool {
        !self.starved.is_empty()
    }

    /// The pads of a net that have too few bridges and tracks to its pours, as
    /// those were filled last.
    pub fn hungry(&self, net: &str) -> Pads {
        let fills = self.fills.as_ref();
        fills.map_or_else(Pads::new, |fills| {
            starved(self.board(), &self.draft.rules, net, &fills.fills)
        })
    }

    /// The nets with pours that are routed or can be moved.
    pub fn poured(&self) -> impl Iterator<Item = &String> {
        let nets = self.draft.board().pours.iter();
        let nets: BTreeSet<&String> = nets.filter_map(|pour| pour.net.as_ref()).collect();
        let nets = nets.into_iter();
        nets.filter(|net| self.scene.tools.contains_key(*net))
    }

    pub fn fills(&self) -> impl Iterator<Item = &Fill> {
        self.fills.iter().flat_map(|fills| &fills.fills)
    }

    pub fn board(&self) -> &BoardGeometry {
        self.draft.board()
    }

    /// The track or via a shape belongs to, when it can be moved.
    pub fn piece_of(&self, index: usize) -> Option<Piece> {
        self.scene.movable.piece(&self.draft, index)
    }

    /// The connected copper of a net, group by group. A pour that nothing is
    /// connected to yet is one too, with [`plane`] for a pad. A pad that has
    /// lost too many of its bridges needs a track to the pour.
    pub fn groups(&self, net: &str) -> Vec<Group> {
        let fills = self.fills.as_ref();
        let fills = fills.map_or(&[][..], |fills| &fills.fills);
        let none = Pads::new();
        let starved = self.starved.get(net).unwrap_or(&none);
        let mut groups = connected(self.board(), net, fills, starved);
        if groups.iter().all(|group| group.islands.is_empty()) {
            let pours = &self.board().pours;
            let own = fills.iter().enumerate();
            let own = own.filter(|(_, fill)| pours[fill.pour].net.as_deref() == Some(net));
            let islands = own.flat_map(|(index, fill)| {
                let areas = fill.areas.iter().enumerate();
                areas.map(move |(island, area)| (*area, (index, island as u32 + 1)))
            });
            let largest = islands.max_by(|one, other| one.0.total_cmp(&other.0));
            groups.extend(largest.map(|(_, island)| Group {
                pads: Pads::from([plane()]),
                shapes: Vec::new(),
                islands: vec![island],
            }));
        }
        groups
    }

    /// The islands of pours that a group has: the layer, the place of the pour
    /// among the fills, and which of its islands.
    pub fn islands_of(&self, group: &Group) -> Vec<(usize, usize, BTreeSet<u32>)> {
        let mut found = Vec::new();
        for (index, fill) in self.fills().enumerate() {
            let own = group.islands.iter().filter(|island| island.0 == index);
            let own: BTreeSet<u32> = own.map(|island| island.1).collect();
            let layer = self.scene.layers().find(|layer| layer.1 == fill.layer);
            if let Some((layer, _)) = layer.filter(|_| !own.is_empty()) {
                found.push((layer, index, own));
            }
        }
        found
    }

    /// The track or via of the board file with this first shape.
    fn item(&self, first: usize) -> &CopperItem {
        let item = self.draft.base().copper_with(first);
        item.expect("a piece is a track or via")
    }

    /// Where the shapes of a change are on the board.
    fn indexes_of(&self, id: u32) -> impl Iterator<Item = usize> + '_ {
        let owners = self.draft.owners(None);
        let shapes = self.draft.base().shapes.len()..self.board().shapes.len();
        shapes.filter(move |&index| owners.of(index) == Some(id))
    }

    pub fn shapes_of(&self, piece: Piece) -> Vec<Shape> {
        let shapes = &self.board().shapes;
        match piece {
            Piece::Base(first) => shapes[self.item(first).shapes.clone()].to_vec(),
            Piece::Item(id) => {
                let own = self.indexes_of(id);
                own.map(|index| shapes[index].clone()).collect()
            }
        }
    }

    /// Whether a piece is still there.
    pub fn has(&self, piece: Piece) -> bool {
        match piece {
            Piece::Base(first) => !self.board().shapes[first].is_blank(),
            Piece::Item(id) => self.draft.items.iter().any(|item| item.id == id),
        }
    }

    /// Take a piece away. The indexes of what comes later on the board move
    /// up, also those in the groups.
    pub fn take(&mut self, piece: Piece, groups: &mut [Group]) {
        match piece {
            Piece::Base(first) => {
                let ids = vec![self.item(first).id.clone()];
                self.draft.put(Change::Unroute { ids });
            }
            Piece::Item(id) => {
                let gone: Vec<usize> = self.indexes_of(id).collect();
                self.draft.remove(id).expect("it is on the draft");
                for index in groups.iter_mut().flat_map(|group| &mut group.shapes) {
                    *index -= gone.iter().filter(|gone| **gone < *index).count();
                }
            }
        }
    }

    /// The ends of a track with its layer, or the middle of a via on all.
    pub fn ends(&self, piece: Piece) -> Vec<(Point, Option<String>)> {
        match piece {
            Piece::Base(first) => {
                let item = self.item(first);
                if item.shapes.len() > 1 {
                    return vec![(item.ends[0], None)];
                }
                let layer = &self.draft.base().shapes[first].layer;
                item.ends.map(|end| (end, Some(layer.clone()))).to_vec()
            }
            Piece::Item(id) => {
                let item = self.draft.items.iter().find(|item| item.id == id);
                match item.map(|item| &item.change) {
                    Some(Change::Via { at, .. }) => vec![(*at, None)],
                    Some(Change::Track { points, layer, .. }) => {
                        let ends = [points.first(), points.last()].into_iter().flatten();
                        ends.map(|end| (*end, Some(layer.clone()))).collect()
                    }
                    _ => Vec::new(),
                }
            }
        }
    }

    /// How wide a track is.
    fn width(&self, piece: Piece) -> Option<f64> {
        let shapes = self.shapes_of(piece);
        let first = shapes.first()?;
        first.width.or_else(|| Some(2.0 * axis(first)?.2))
    }

    /// Tracks, vias, pads, and drawn copper of a net at a point, on one layer or on
    /// any.
    pub fn touching(&self, at: Point, layer: Option<&str>, net: &str) -> Vec<usize> {
        let dot = Outline::Circle {
            center: at,
            radius: TOUCH,
        };
        self.touched_by(&dot, layer, net)
    }

    fn touched_by(&self, outline: &Outline, layer: Option<&str>, net: &str) -> Vec<usize> {
        let board = self.board();
        let mut found = near(board, outline_window(outline), TOUCH);
        found.retain(|&index| {
            let shape = &board.shapes[index];
            shape.source != Source::Zone
                && matches!(shape.clearance_class, ClearanceClass::Copper { .. })
                && shape.net.as_deref() == Some(net)
                && layer.is_none_or(|layer| shape.layer == layer)
                && is_joined(outline, &shape.occupied)
        });
        found
    }

    /// The pads and pieces among some shapes. A via and a through pad have a
    /// shape on each layer.
    fn things(&self, shapes: Vec<usize>, but: Piece) -> Things {
        let shapes = shapes.into_iter();
        let things = shapes.map(|index| self.piece_of(index).ok_or(index));
        things.filter(|own| *own != Ok(but)).collect()
    }

    /// Whether nothing is lost without a piece: it is a via that leads from no
    /// layer to another, or a track with a free end where nothing but the
    /// things at its other end is connected to it.
    pub fn leads_nowhere(&self, piece: Piece, net: &str) -> bool {
        self.use_of(piece, net) == Use::None
    }

    pub fn use_of(&self, piece: Piece, net: &str) -> Use {
        let ends = self.ends(piece);
        let at = |(at, layer): &(Point, Option<String>)| {
            let layer = layer.as_deref();
            let things = self.things(self.touching(*at, layer, net), piece);
            (things, self.in_pour(*at, layer, net))
        };
        let [from, to] = &ends[..] else {
            let mut vias = ends.iter();
            return match vias.any(|via| self.joins_layers(via.0, piece, net)) {
                true => Use::Full,
                false => Use::None,
            };
        };
        let (from, to) = (at(from), at(to));
        let is_free = |end: &(BTreeSet<_>, bool)| end.0.is_empty() && !end.1;
        let along = || {
            let mut along = BTreeSet::new();
            for shape in self.shapes_of(piece) {
                let own = self.touched_by(&shape.occupied, Some(&shape.layer), net);
                along.extend(self.things(own, piece));
            }
            along
        };
        if !is_free(&from) && !is_free(&to) {
            // From one thing to the same thing, such as what is left at a joint.
            let same = from.0.len() == 1 && from.0 == to.0 && !from.1 && !to.1;
            return if same && along() == from.0 {
                Use::None
            } else {
                Use::Full
            };
        }
        let mut along = along();
        along.retain(|own| !from.0.contains(own) && !to.0.contains(own));
        let both = is_free(&from) && is_free(&to);
        // What only touches the round end that is in use does not need the rest.
        let used = &ends[usize::from(is_free(&from))];
        if let Some(width) = self.width(piece).filter(|_| !both) {
            let round = Outline::Circle {
                center: used.0,
                radius: width / 2.0,
            };
            let near = self.touched_by(&round, used.1.as_deref(), net);
            let near = self.things(near, piece);
            along.retain(|own| !near.contains(own));
        }
        // Both ends free, and on the way one thing: a stub all the same.
        if along.len() <= usize::from(both) {
            Use::None
        } else {
            Use::UpTo(along)
        }
    }

    /// Whether a via leads from one thing to another one on another layer. The
    /// pours of two layers are two things.
    fn joins_layers(&self, at: Point, via: Piece, net: &str) -> bool {
        let (mut things, mut pours, mut layers) = (Things::new(), 0, 0);
        for (_, layer) in self.scene.layers() {
            let own = self.things(self.touching(at, Some(layer), net), via);
            let poured = self.in_pour(at, Some(layer), net);
            layers += usize::from(poured || !own.is_empty());
            pours += usize::from(poured);
            things.extend(own);
        }
        layers > 1 && things.len() + pours > 1
    }

    /// A track without its tail: it ends where the last of these things meets
    /// it. `None` when that is where it ends now, and for an arc.
    pub fn without_tail(&self, piece: Piece, along: &Things, net: &str) -> Option<Change> {
        let (layer, width, mut points) = match piece {
            Piece::Base(first) => {
                let shape = &self.board().shapes[first];
                axis(shape)?;
                let ends = self.item(first).ends.to_vec();
                (&shape.layer, self.width(piece)?, ends)
            }
            Piece::Item(id) => {
                let item = self.draft.items.iter().find(|item| item.id == id)?;
                let Change::Track {
                    layer,
                    width,
                    points,
                    ..
                } = &item.change
                else {
                    return None;
                };
                (layer, *width, points.clone())
            }
        };
        let is_met = self.touching(points[0], Some(layer), net).len() > 1;
        if !is_met && !self.in_pour(points[0], Some(layer), net) {
            points.reverse();
        }
        // A track of the board is not replaced to end beside the other one.
        let reach = match piece {
            Piece::Base(_) => TOUCH,
            Piece::Item(_) => width / 2.0,
        };
        let along = along.iter();
        let last = along.flat_map(|thing| self.meets(thing, layer, &points, reach));
        let last = last
            .map(|(line, on)| (line, distance(points[line], on), on))
            .max_by(|one, other| (one.0, one.1).partial_cmp(&(other.0, other.1)).unwrap())?;
        let left: f64 = length(&points);
        points.truncate(last.0 + 1);
        points.push(last.2);
        points.dedup_by(|one, other| distance(*one, *other) < TOUCH);
        (points.len() > 1 && length(&points) + TOUCH < left).then(|| Change::Track {
            net: net.into(),
            layer: layer.clone(),
            width,
            points,
        })
    }

    /// Where a thing meets a line with these corners, closer than `reach`: the
    /// piece of the line, and the point of it.
    fn meets(
        &self,
        thing: &Result<Piece, usize>,
        layer: &str,
        points: &[Point],
        reach: f64,
    ) -> Vec<(usize, Point)> {
        let shapes = match thing {
            Ok(piece) => self.shapes_of(*piece),
            Err(index) => vec![self.board().shapes[*index].clone()],
        };
        let shapes = shapes.iter().filter(|shape| shape.layer == layer);
        let meets = shapes.flat_map(|shape| {
            let middle = outline_window(&shape.occupied).center();
            let (from, to, _) = axis(shape).unwrap_or((middle, middle, 0.0));
            let lines = points.windows(2).enumerate();
            let near = lines.map(move |(line, pair)| {
                let (_, at) = segment_distance(pair[0], pair[1], from, to);
                (line, nearest(at, (pair[0], pair[1])))
            });
            near.filter(move |(_, on)| {
                let end = Outline::Circle {
                    center: *on,
                    radius: reach,
                };
                filled_separation(&end, &shape.occupied).distance <= TOUCH
            })
        });
        meets.collect()
    }

    /// Whether a line on a layer keeps every rule, and what this run wants
    /// besides. `around` is what is near it.
    pub fn takes(
        &self,
        net: &str,
        (points, layer): (&[Point], &str),
        pen: Pen,
        around: &[usize],
    ) -> bool {
        let track = Placed::track(net, (points, layer, pen.width), pen.clearance);
        track.fits(self.board(), around, &self.draft.rules, self.scene.reach)
            && !self.is_crowded(net, (points, layer), pen.width)
            && self.forbidden_cut(net, layer, points).is_none()
    }

    /// Whether a line comes closer to other nets than this run wants.
    fn is_crowded(&self, net: &str, (points, layer): (&[Point], &str), width: f64) -> bool {
        if self.scene.kit.spacing.group(net).is_none() {
            return false;
        }
        let track = Change::Track {
            net: net.into(),
            layer: layer.into(),
            width,
            points: points.to_vec(),
        };
        let around = self.around(points, width);
        !self.crowded(&track, &around).is_empty()
    }

    /// The same track with fewer bends and shorter where there is room. It
    /// still goes through each point where something of its net meets it. None
    /// when it stays as it is.
    pub fn straightened(&self, id: u32) -> Option<Change> {
        let item = self.draft.items.iter().find(|item| item.id == id)?;
        let Change::Track {
            net,
            layer,
            width,
            points,
        } = &item.change
        else {
            return None;
        };
        if points.len() < 3 {
            return None;
        }
        let scene = &self.scene;
        let on = scene.field.layers.iter().position(|own| own == layer)?;
        let pens = scene.tools[net].pens.iter();
        let mut pens = pens.map(|pen| scene.kit.pens[*pen]);
        let pen = pens.find(|pen| pen.width == *width)?;
        let own: Vec<usize> = self.indexes_of(id).collect();
        let shapes = own
            .iter()
            .map(|&index| &self.board().shapes[index].occupied);
        let touching = shapes.flat_map(|shape| self.touched_by(shape, Some(layer), net));
        let things: BTreeSet<usize> = touching.filter(|index| !own.contains(index)).collect();
        // What an end of the track touches stays joined in any case. Of the
        // others one point of the track is enough.
        let ends = [points.first(), points.last()].into_iter().flatten();
        let ends: Vec<usize> = ends
            .flat_map(|at| self.touching(*at, Some(layer), net))
            .collect();
        let things = things.into_iter().filter(|thing| !ends.contains(thing));
        let meets = things.filter_map(|index| {
            let meets = self
                .meets(&Err(index), layer, points, width / 2.0)
                .into_iter();
            let thing = &self.board().shapes[index].occupied;
            let away = |at: Point| {
                let dot = Outline::Circle {
                    center: at,
                    radius: 0.0,
                };
                filled_separation(&dot, thing).distance
            };
            meets.min_by(|one, other| away(one.1).total_cmp(&away(other.1)))
        });
        let mut meets: Vec<(usize, Point)> = meets.collect();
        // The last first, so that the places of the others stay.
        meets.sort_by_key(|own| std::cmp::Reverse(own.0));
        let mut bent = points.clone();
        for (line, at) in &meets {
            bent.insert(line + 1, *at);
        }
        bent.dedup_by(|one, other| distance(*one, *other) < TOUCH);
        let around = self.around(points, *width);
        let is_on = |line: &[Point], at: Point| {
            let mut pieces = line.windows(2);
            pieces.any(|pair| distance(nearest(at, (pair[0], pair[1])), at) < TOUCH)
        };
        let dear = |line: &[Point]| {
            let elsewhere = self.cuts(net, on, line).0 + self.astray(net, on, line);
            scene.dear(net, on, line) + elsewhere as u32 * CELL
        };
        let straight = tighten(bent, scene.kit.costs.bends()[0], &mut |new, old| {
            let mut met = meets.iter().map(|own| own.1);
            met.all(|at| !is_on(old, at) || is_on(new, at))
                && dear(new) <= dear(old)
                && self.takes(net, (new, layer), pen, &around)
        });
        let straight = self.without_crumbs(net, layer, straight, (*width, &own));
        let shorter = length(&straight) + TOUCH < length(points) || straight.len() < points.len();
        shorter.then(|| Change::Track {
            net: net.clone(),
            layer: layer.clone(),
            width: *width,
            points: straight,
        })
    }

    /// A line without a last or a first piece that is so short that the round
    /// end before it covers the same place. KiCad finds nothing at the end of
    /// such a piece, because all that is there belongs to its other end. In a
    /// pad or via it leads to the middle and stays.
    fn without_crumbs(
        &self,
        net: &str,
        layer: &str,
        mut line: Vec<Point>,
        (width, own): (f64, &[usize]),
    ) -> Vec<Point> {
        let there = |at: Point| {
            let mut there = self.touching(at, Some(layer), net);
            there.retain(|index| !own.contains(index));
            there
        };
        for _ in 0..2 {
            line.reverse();
            let [.., before, end] = line[..] else {
                continue;
            };
            let (ends, stays) = (there(end), there(before));
            let is_track = |index: &usize| {
                let shape = &self.board().shapes[*index];
                shape.source == Source::Track && stays.contains(index)
            };
            let is_crumb = line.len() > 2 && distance(before, end) < width / 2.0;
            if is_crumb && !self.in_pour(end, Some(layer), net) && ends.iter().all(is_track) {
                line.pop();
            }
        }
        line
    }

    /// Whether a pour of the net is at a point.
    fn in_pour(&self, at: Point, layer: Option<&str>, net: &str) -> bool {
        let mut own = self.fills().filter(|fill| {
            let pour = &self.draft.board().pours[fill.pour];
            pour.net.as_deref() == Some(net) && layer.is_none_or(|layer| fill.layer == layer)
        });
        own.any(|fill| {
            let cell = fill.islands.grid.cell(at);
            cell.is_some_and(|cell| fill.islands.at(cell).is_some())
        })
    }

    /// What is near a line with these corners.
    pub fn around(&self, points: &[Point], width: f64) -> Vec<usize> {
        near(self.board(), window(points, width), self.scene.reach)
    }

    /// The rules that a new track or via breaks. Of other changes none.
    pub fn broken_by(&self, change: &Change) -> Vec<Measure> {
        let around = match change {
            Change::Via { at, diameter, .. } => self.around(&[*at], *diameter),
            Change::Track { points, width, .. } => self.around(points, *width),
            _ => return Vec::new(),
        };
        let Some((net, piece)) = Candidate::of(change) else {
            return Vec::new();
        };
        let (board, rules) = (self.board(), &self.draft.rules);
        let Ok((placed, mut measures, _)) = place(board, rules, net, &piece) else {
            return Vec::new();
        };
        measures.extend(placed.measures(board, &around, rules, self.draft.owners(None)));
        measures.extend(self.crowded(change, &around));
        if let Change::Track { layer, points, .. } = change {
            measures.extend(self.forbidden_cut(net, layer, points));
        }
        measures.retain(Measure::broken);
        measures
    }

    /// The first track or via since `mark` that is joined badly to copper of
    /// its net. It can only be told when all of a connection is there.
    pub fn bad_joint_since(&self, mark: u32) -> Option<(&Change, Measure)> {
        let mut new = self.draft.items.iter().filter(|item| item.id >= mark);
        new.find_map(|item| Some((&item.change, self.bad_joint_of(item)?)))
    }

    /// The tracks and vias of the draft that touch a piece and are joined well.
    /// It may be this piece that makes the place wide enough.
    pub fn joined_beside(&self, piece: Piece) -> BTreeSet<Piece> {
        let shapes = self.shapes_of(piece);
        let beside = shapes.iter().flat_map(|shape| {
            let net = shape.net.as_deref().unwrap_or_default();
            let touched = self.touched_by(&shape.occupied, Some(&shape.layer), net);
            self.things(touched, piece)
        });
        let mut beside: BTreeSet<Piece> = beside.flatten().collect();
        let bad = self.joined_badly(&beside);
        beside.retain(|own| matches!(own, Piece::Item(_)) && !bad.contains(own));
        beside
    }

    /// Those of some pieces that are joined badly. Of the board's own that is
    /// not asked.
    pub fn joined_badly(&self, pieces: &BTreeSet<Piece>) -> BTreeSet<Piece> {
        let items = self.draft.items.iter();
        let items = items.filter(|item| pieces.contains(&Piece::Item(item.id)));
        let bad = items.filter(|item| self.bad_joint_of(item).is_some());
        bad.map(|item| Piece::Item(item.id)).collect()
    }

    fn bad_joint_of(&self, item: &DraftItem) -> Option<Measure> {
        let (board, rules) = (self.board(), &self.draft.rules);
        let (net, piece) = Candidate::of(&item.change)?;
        let (placed, ..) = place(board, rules, net, &piece).ok()?;
        let around = near(board, placed.window(), least_gap(rules));
        let owners = self.draft.owners(Some(item.id));
        let bad = placed.bad_joints(board, &around, rules, owners);
        bad.into_iter().next()
    }
}

/// The space that a line with these corners takes.
pub(super) fn window(points: &[Point], width: f64) -> Window {
    let xs = || points.iter().map(|at| at.x);
    let ys = || points.iter().map(|at| at.y);
    let half = width / 2.0;
    Window {
        x_min: xs().fold(f64::INFINITY, f64::min) - half,
        x_max: xs().fold(f64::NEG_INFINITY, f64::max) + half,
        y_min: ys().fold(f64::INFINITY, f64::min) - half,
        y_max: ys().fold(f64::NEG_INFINITY, f64::max) + half,
    }
}

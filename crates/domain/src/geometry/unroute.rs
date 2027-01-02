//! The tracks and vias of a board file, and which of them to take away when
//! something is routed anew.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;

use super::*;
use crate::names::unknown;

/// A point this far from copper still means it: where a rule is broken can be
/// the edge of the other object.
const REACH: f64 = 0.5;
/// A point as an outline.
const DOT: f64 = 1e-6;

/// A track, an arc, or a via of the board file.
#[derive(Debug, Clone, PartialEq)]
pub struct CopperItem {
    /// KiCad's id of it.
    pub id: String,
    /// Where its shapes are in [`BoardGeometry::shapes`]: one for a track, one
    /// for each layer of a via and one for its hole.
    pub shapes: Range<usize>,
    /// The ends of the centreline. A via has its centre twice.
    pub ends: [Point; 2],
    /// Along the centreline. 0 for a via.
    pub length_mm: f64,
    pub hold: Option<Hold>,
}

/// Why a track or via has to stay.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hold {
    Locked,
    /// KiCad deletes the whole pattern with any piece of it.
    Tuned,
    /// KiCad's API cannot put it back into its group.
    Grouped,
}

impl Hold {
    pub const ALL: [Self; 3] = [Self::Locked, Self::Tuned, Self::Grouped];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Locked => "locked",
            Self::Tuned => "part of a length tuning pattern",
            Self::Grouped => "in a group",
        }
    }
}

/// Which tracks and vias to take away. A stretch goes from one pad or branch
/// to the next, over vias, and has the vias that nothing else needs. A via is a
/// branch when more than two things meet there: tracks, its pad, and a pour.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Pick<'a> {
    /// Everything of a net.
    Net(&'a str),
    /// The stretch at a point.
    At {
        at: Point,
        net: Option<&'a str>,
        layer: Option<&'a str>,
    },
    /// The stretches that end at a pad, and those of other nets that lie on it.
    Pad { reference: &'a str, number: &'a str },
    /// The same for all pads of a part.
    Part(&'a str),
    /// These and nothing else.
    Ids(&'a [String]),
}

/// What a change does with something that is locked in KiCad.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Locks {
    #[default]
    Keep,
    /// Whoever locked it agreed to this one change.
    Override,
}

impl Locks {
    pub fn new(overridden: bool) -> Self {
        if overridden {
            Self::Override
        } else {
            Self::Keep
        }
    }
}

/// Indexes into [`BoardGeometry::copper`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Picked {
    pub items: BTreeSet<usize>,
    /// What belongs to the choice and has a [`Hold`].
    pub stays: BTreeSet<usize>,
    /// Those that lie on one of the pads and are of another net than the pad.
    pub foreign: BTreeSet<usize>,
    /// The pads that `items` lead to, but for those that were named, as indexes
    /// into [`BoardGeometry::shapes`].
    pub led_to: BTreeSet<usize>,
    /// The ends beside a pad that was named from which some of `items` begin.
    pub beside: Vec<Beside>,
    locks: Locks,
}

/// The end of a track that stops beside a pad of its net and meets nothing, for
/// example since the part has a footprint with smaller pads.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Beside {
    /// The track, in [`BoardGeometry::copper`].
    pub item: usize,
    /// The pad, in [`BoardGeometry::shapes`].
    pub pad: usize,
    pub at: Point,
    /// Between the copper of both.
    pub gap_mm: f64,
}

impl BoardGeometry {
    /// The tracks and vias that `pick` means, without those that are `gone`.
    pub fn pick(
        &self,
        pick: Pick,
        gone: &BTreeSet<usize>,
        locks: Locks,
    ) -> Result<Picked, GeometryError> {
        let drawn = |shape: &Shape| matches!(shape.source, Source::Track | Source::Via);
        if self.copper.is_empty() && self.shapes.iter().any(drawn) {
            return Err(GeometryError::Unknown(
                "the tracks of this file have no ids. KiCad gives them when it saves the board"
                    .into(),
            ));
        }
        let mut picked = Picked {
            locks,
            ..Picked::default()
        };
        match pick {
            Pick::Net(net) => {
                self.known_net(net)?;
                for item in Web::new(self, net, gone).items {
                    self.take(item, &mut picked);
                }
            }
            Pick::At { at, net, layer } => {
                let start = self.copper_nearest(at, net, layer, gone)?;
                let net = self.copper_net(start).unwrap_or_default();
                Web::new(self, net, gone).stretches([start], &mut picked);
            }
            Pick::Pad { reference, number } => {
                let pads = self.pads(reference)?;
                let mut own = pads.clone();
                own.retain(|&pad| self.shapes[pad].pad.as_deref() == Some(number));
                if own.is_empty() {
                    let numbers = pads
                        .iter()
                        .filter_map(|&pad| self.shapes[pad].pad.as_deref());
                    let numbers: Vec<&str> = numbers.collect();
                    let kind = format!("pad on {reference}");
                    return Err(GeometryError::Unknown(unknown(&kind, number, &numbers)));
                }
                self.stretches_from(&own, gone, &mut picked);
            }
            Pick::Part(reference) => {
                let own = self.pads(reference)?;
                self.stretches_from(&own, gone, &mut picked);
            }
            Pick::Ids(ids) => {
                for id in ids {
                    let there = |&item: &usize| self.copper[item].id == *id;
                    let item = (0..self.copper.len())
                        .find(there)
                        .filter(|item| !gone.contains(item))
                        .ok_or_else(|| {
                            GeometryError::Unknown(format!("there is no track or via {id}"))
                        })?;
                    self.take(item, &mut picked);
                }
                let nets = picked.items.iter().map(|&item| self.copper_net(item));
                for net in nets.collect::<BTreeSet<_>>() {
                    Web::new(self, net.unwrap_or_default(), gone).note_pads(&mut picked);
                }
            }
        }
        Ok(picked)
    }

    pub fn copper_net(&self, item: usize) -> Option<&str> {
        self.copper_shapes(item).next()?.net.as_deref()
    }

    /// The track or via that the shape at `index` belongs to.
    pub fn copper_with(&self, index: usize) -> Option<&CopperItem> {
        let after = self
            .copper
            .partition_point(|item| item.shapes.start <= index);
        let item = self.copper[..after].last()?;
        item.shapes.contains(&index).then_some(item)
    }

    pub fn is_via(&self, item: usize) -> bool {
        let first = self.copper_shapes(item).next();
        first.is_some_and(|shape| shape.source == Source::Via)
    }

    /// The copper of a track or via, one shape for each layer.
    fn copper_shapes(&self, item: usize) -> impl Iterator<Item = &Shape> {
        let shapes = self.shapes[self.copper[item].shapes.clone()].iter();
        shapes.filter(|shape| shape.source != Source::Hole)
    }

    /// Put an item where it belongs. Whether it is new among those to go.
    fn take(&self, item: usize, picked: &mut Picked) -> bool {
        let released = |hold| hold == Hold::Locked && picked.locks == Locks::Override;
        if self.copper[item].hold.is_some_and(|hold| !released(hold)) {
            picked.stays.insert(item);
            return false;
        }
        picked.items.insert(item)
    }

    /// An error with close names when no shape has the net.
    pub fn known_net(&self, net: &str) -> Result<(), GeometryError> {
        let nets = self.shapes.iter().filter_map(|shape| shape.net.as_deref());
        let nets: Vec<&str> = nets.collect();
        if nets.contains(&net) {
            return Ok(());
        }
        Err(GeometryError::Unknown(unknown("net", net, &nets)))
    }

    /// The pads of a part, as indexes of their shapes.
    fn pads(&self, reference: &str) -> Result<Vec<usize>, GeometryError> {
        let own = |shape: &Shape| shape.reference.as_deref() == Some(reference);
        let mut parts = self.footprints.iter();
        if !parts.any(|part| part.reference == reference) && !self.shapes.iter().any(own) {
            return Err(self.no_symbol(reference));
        }
        let pads = (0..self.shapes.len()).filter(|&index| {
            let shape = &self.shapes[index];
            shape.source == Source::Pad && own(shape)
        });
        Ok(pads.collect())
    }

    fn stretches_from(&self, pads: &[usize], gone: &BTreeSet<usize>, picked: &mut Picked) {
        let nets = pads
            .iter()
            .filter_map(|&pad| self.shapes[pad].net.as_deref());
        for net in nets.collect::<BTreeSet<&str>>() {
            let web = Web::new(self, net, gone);
            let own = pads.iter().copied();
            let own = own.filter(|&pad| self.shapes[pad].net.as_deref() == Some(net));
            let own: Vec<usize> = own.collect();
            let ends = web.ends.iter().map(|(_, end)| *end);
            let starts = ends.filter(|end| own.iter().any(|&pad| web.ends_in(*end, pad)));
            // A via in a pad can be the way for other copper as well.
            let starts = starts.filter(|&end| !self.is_via(end.0) || !web.forks(&web.joint(end)));
            let mut starts: Vec<usize> = starts.map(|(item, _)| item).collect();
            let beside = web.beside(&own);
            starts.extend(beside.iter().map(|end| end.item));
            web.stretches(starts, picked);
            let taken = |end: &Beside| picked.items.contains(&end.item);
            picked.beside.extend(beside.into_iter().filter(taken));
        }
        let mut foreign: BTreeMap<&str, BTreeSet<usize>> = BTreeMap::new();
        for item in pads.iter().flat_map(|&pad| self.foreign_copper(pad)) {
            if !gone.contains(&item) {
                let net = self.copper_net(item).unwrap_or_default();
                foreign.entry(net).or_default().insert(item);
            }
        }
        for (net, starts) in foreign {
            picked.foreign.extend(&starts);
            Web::new(self, net, gone).stretches(starts, picked);
        }
        picked.led_to.retain(|pad| !pads.contains(pad));
    }

    /// The tracks and vias on a pad that are of another net. They short it, for
    /// example since the pad got a new net from the schematic.
    pub fn foreign_copper(&self, pad: usize) -> impl Iterator<Item = usize> + '_ {
        let own = &self.shapes[pad];
        let net = own.net.as_deref().unwrap_or_default();
        let window = self.shape_window(pad).occupied;
        (0..self.copper.len()).filter(move |&item| {
            let mut shapes = self.copper[item].shapes.clone();
            self.copper_net(item).unwrap_or_default() != net
                && shapes.any(|index| {
                    let shape = &self.shapes[index];
                    shape.source != Source::Hole
                        && shape.layer == own.layer
                        && self.shape_meets(index, window)
                        && is_joined(&shape.occupied, &own.occupied)
                })
        })
    }

    /// The track or via at a point, or the nearest one within [`REACH`].
    fn copper_nearest(
        &self,
        at: Point,
        net: Option<&str>,
        layer: Option<&str>,
        gone: &BTreeSet<usize>,
    ) -> Result<usize, GeometryError> {
        if let Some(net) = net {
            self.known_net(net)?;
        }
        let copper: Vec<&str> = self.copper_layers.iter().map(String::as_str).collect();
        if let Some(layer) = layer.filter(|layer| !copper.contains(layer)) {
            let message = unknown("copper layer", layer, &copper);
            return Err(GeometryError::Unknown(message));
        }
        let dot = Outline::Circle {
            center: at,
            radius: DOT,
        };
        // How far away, whether it is a track, how far from its middle, which.
        let mut near: Vec<(f64, bool, f64, usize, &Shape)> = Vec::new();
        for item in (0..self.copper.len()).filter(|item| !gone.contains(item)) {
            let shapes = self.copper_shapes(item);
            let shapes = shapes.filter(|shape| {
                net.is_none_or(|net| shape.net.as_deref() == Some(net))
                    && layer.is_none_or(|layer| shape.layer == layer)
            });
            let [from, to] = self.copper[item].ends;
            near.extend(shapes.take(1).map(|shape| {
                let gap = filled_separation(&dot, &shape.occupied).distance;
                let aside = distance_to_segment(at, from, to);
                (gap, !self.is_via(item), aside, item, shape)
            }));
        }
        near.sort_by(|left, right| {
            (left.0.total_cmp(&right.0))
                .then(left.1.cmp(&right.1))
                .then(left.2.total_cmp(&right.2))
        });
        let whose = net.map_or_else(String::new, |net| format!(" of {net}"));
        let layer = layer.map_or_else(String::new, |layer| format!(" on {layer}"));
        let place = |at: Point| format!("{:.3},{:.3}", at.x, at.y);
        let missing = |rest: String| {
            let at = place(at);
            GeometryError::Unknown(format!("no track or via{whose}{layer} is at {at}{rest}"))
        };
        let Some(&(gap, _, _, item, first)) = near.first() else {
            return Err(missing(", or anywhere else".into()));
        };
        if gap > REACH {
            // The middle of the gap, so the copper is as far behind it.
            let middle = filled_separation(&dot, &first.occupied).at;
            let nearest = Point::new(2.0 * middle.x - at.x, 2.0 * middle.y - at.y);
            return Err(missing(format!(
                "; the nearest is {gap:.3} mm away, at {}",
                place(nearest)
            )));
        }
        let there = near.iter().take_while(|one| one.0 <= gap + DOT);
        let there: Vec<&Shape> = there.map(|(.., shape)| *shape).collect();
        if there.iter().all(|shape| shape.net == first.net) {
            return Ok(item);
        }
        let mut names: Vec<String> = there
            .iter()
            .map(|shape| {
                let net = shape.net.as_deref().unwrap_or("no net");
                format!("{net} on {}", shape.layer)
            })
            .collect();
        names.sort_unstable();
        names.dedup();
        Err(GeometryError::Unknown(format!(
            "several tracks are at {}: {}. Say which with net or layer",
            place(at),
            names.join(", ")
        )))
    }
}

/// An item and which of its ends. A via has only the first.
type End = (usize, usize);

/// The tracks and vias of one net, as pieces that meet at their ends.
struct Web<'a> {
    board: &'a BoardGeometry,
    items: Vec<usize>,
    /// From left to right.
    ends: Vec<(Point, End)>,
    /// Shapes of the board: the pads of the net, and those of others in which
    /// its copper ends.
    pads: BTreeSet<usize>,
    zones: Vec<usize>,
    /// Ends in no pad and not exactly where another item ends, with the end of
    /// another item in whose copper they lie.
    rough: BTreeMap<End, End>,
    /// Those that lie on the side of a track instead, with that track.
    aside: BTreeMap<End, usize>,
}

impl<'a> Web<'a> {
    fn new(board: &'a BoardGeometry, net: &str, gone: &BTreeSet<usize>) -> Self {
        let items = (0..board.copper.len())
            .filter(|item| !gone.contains(item) && board.copper_net(*item).unwrap_or("") == net);
        let items: Vec<usize> = items.collect();
        let mut ends: Vec<(Point, End)> = Vec::new();
        for &item in &items {
            let own = &board.copper[item].ends;
            ends.push((own[0], (item, 0)));
            if !board.is_via(item) {
                ends.push((own[1], (item, 1)));
            }
        }
        ends.sort_by(|left, right| left.0.x.total_cmp(&right.0.x));
        let of = |is_wanted: fn(&Shape) -> bool| {
            (0..board.shapes.len()).filter(move |&index| {
                let shape = &board.shapes[index];
                is_wanted(shape) && shape.net.as_deref() == Some(net)
            })
        };
        let mut web = Self {
            board,
            pads: of(|shape| shape.source == Source::Pad).collect(),
            zones: of(Shape::is_area_of_net).collect(),
            rough: BTreeMap::new(),
            aside: BTreeMap::new(),
            items,
            ends,
        };
        web.pads.extend(web.pads_at_ends());
        let ends = web.ends.iter().map(|(_, end)| *end);
        let lone = ends.filter(|&end| web.at_once(end).next().is_none() && !web.in_pad(end));
        let lone: Vec<End> = lone.collect();
        let radii = web.items.iter().map(|&item| web.radius(item));
        let reach = radii.fold(0.0, f64::max);
        for end in lone {
            if let Some(host) = web.end_under(end, reach) {
                web.rough.insert(end, host);
            } else if let Some(track) = web.track_under(end) {
                web.aside.insert(end, track);
            }
        }
        web
    }

    /// The pads in which something ends, whatever their nets are.
    fn pads_at_ends(&self) -> Vec<usize> {
        let is_at_end = |&pad: &usize| {
            let window = self.board.shape_window(pad).occupied;
            let first = self.ends.partition_point(|(at, _)| at.x < window.x_min);
            let near = self.ends[first..].iter();
            let mut near = near.take_while(|(at, _)| at.x <= window.x_max);
            near.any(|(_, end)| self.ends_in(*end, pad))
        };
        let pads = (0..self.board.shapes.len())
            .filter(|&index| self.board.shapes[index].source == Source::Pad);
        pads.filter(is_at_end).collect()
    }

    /// Put the stretch of every start into `picked`.
    fn stretches(&self, starts: impl IntoIterator<Item = usize>, picked: &mut Picked) {
        let mut vias = BTreeSet::new();
        for start in starts {
            if !self.board.take(start, picked) {
                continue;
            }
            let ways = if self.board.is_via(start) {
                self.through(start)
            } else {
                let ends = [(start, 0), (start, 1)];
                ends.iter()
                    .filter_map(|&end| self.next(end, &mut vias))
                    .collect()
            };
            for way in ways {
                self.follow(way, picked, &mut vias);
            }
        }
        for via in vias {
            if !picked.items.contains(&via) && self.idle(via, &picked.items) {
                self.board.take(via, picked);
            }
        }
        self.note_pads(picked);
    }

    /// Put the pads that the chosen tracks and vias of this net lead to into
    /// `picked`.
    fn note_pads(&self, picked: &mut Picked) {
        let own = picked.items.iter().copied();
        let own = own.filter(|item| self.items.binary_search(item).is_ok());
        let pads = own.flat_map(|item| {
            let ends = [(item, 0), (item, 1)].into_iter();
            let ends = ends.take(if self.board.is_via(item) { 1 } else { 2 });
            ends.flat_map(|end| self.pads_at(&self.joint(end)).collect::<Vec<_>>())
        });
        let pads: Vec<usize> = pads.collect();
        picked.led_to.extend(pads);
    }

    /// The ends of tracks that stop within [`REACH`] of one of these pads and
    /// meet nothing.
    fn beside(&self, pads: &[usize]) -> Vec<Beside> {
        let ends = self
            .ends
            .iter()
            .filter(|(_, (item, _))| !self.board.is_via(*item));
        let beside = ends.filter_map(|&(at, end)| {
            let radius = self.radius(end.0);
            let near = pads.iter().filter_map(|&pad| {
                let shape = &self.board.shapes[pad];
                let window = self.board.shape_window(pad).occupied.grown(radius + REACH);
                let is_near = window.contains_x(at.x)
                    && window.contains_y(at.y)
                    && self.layers(end.0).any(|layer| layer == shape.layer);
                let tip = Outline::Circle { center: at, radius };
                let gap_mm = is_near.then(|| filled_separation(&tip, &shape.occupied).distance)?;
                let item = end.0;
                (gap_mm <= REACH).then_some(Beside {
                    item,
                    pad,
                    at,
                    gap_mm,
                })
            });
            let nearest = near.min_by(|one, other| one.gap_mm.total_cmp(&other.gap_mm))?;
            self.is_loose(end, pads).then_some(nearest)
        });
        beside.collect()
    }

    /// Whether the end of a track meets no pad, no other copper, and no pour, but for
    /// these pads. Its end is round, and a pad or a track that only the round part
    /// touches is connected as well.
    fn is_loose(&self, end: End, pads: &[usize]) -> bool {
        !self.in_pad(end)
            && self.joint(end).len() == 1
            && !self.aside.contains_key(&end)
            && !self.touches(end, pads)
    }

    /// Whether the round end of a track touches copper of the net, without that of
    /// these pads and its own.
    fn touches(&self, end: End, pads: &[usize]) -> bool {
        let (center, radius) = (self.place(end), self.radius(end.0));
        let tip = Outline::Circle { center, radius };
        let window = outline_window(&tip);
        let copper = self.items.iter().filter(|item| **item != end.0);
        let copper = copper.flat_map(|&item| self.board.copper[item].shapes.clone());
        let others = self.pads.iter().chain(&self.zones).copied().chain(copper);
        let mut others = others.filter(|index| !pads.contains(index));
        others.any(|index| {
            let shape = &self.board.shapes[index];
            shape.source != Source::Hole
                && self.layers(end.0).any(|layer| layer == shape.layer)
                && self.board.shape_meets(index, window)
                && is_joined(&tip, &shape.occupied)
        })
    }

    /// Take a track that begins at `into`, and those after it up to a pad or a
    /// branch. A track on whose side something else ends is a branch too.
    fn follow(&self, mut into: End, picked: &mut Picked, vias: &mut BTreeSet<usize>) {
        while !self.passes(into.0) && self.board.take(into.0, picked) {
            match self.next((into.0, 1 - into.1), vias) {
                Some(next) => into = next,
                None => return,
            }
        }
    }

    /// The track that goes on from an end, when there is exactly one and no
    /// pad. The vias there are noted.
    fn next(&self, end: End, vias: &mut BTreeSet<usize>) -> Option<End> {
        let joint = self.joint(end);
        let (own, tracks): (Vec<End>, Vec<End>) =
            joint.iter().partition(|one| self.board.is_via(one.0));
        vias.extend(own.into_iter().map(|(via, _)| via));
        let mut on = tracks.into_iter().filter(|one| one.0 != end.0);
        match (on.next(), on.next()) {
            (Some(one), None)
                if self.pad_layers(&joint).is_empty()
                    && !self.branches(&joint)
                    && !self.leads_to_pour(&joint) =>
            {
                Some(one)
            }
            _ => None,
        }
    }

    /// Whether a via of a joint leads to a pour.
    fn leads_to_pour(&self, joint: &[End]) -> bool {
        let mut vias = joint.iter().filter(|end| self.board.is_via(end.0));
        vias.any(|&via| self.pours_of(via).next().is_some())
    }

    /// Whether more than two things meet at a via: its pads, a pour, and each
    /// track on another layer than the pads.
    fn forks(&self, joint: &[End]) -> bool {
        let sides = self.tracks_beyond_pads(joint).len()
            + usize::from(!self.pad_layers(joint).is_empty())
            + usize::from(self.leads_to_pour(joint));
        sides > 2 || self.branches(joint)
    }

    /// The tracks that go on from a via, when it is no branch. A track on the
    /// layer of a pad around the via belongs to the pad.
    fn through(&self, via: usize) -> Vec<End> {
        let joint = self.joint((via, 0));
        if self.forks(&joint) {
            return Vec::new();
        }
        self.tracks_beyond_pads(&joint)
    }

    /// The tracks of a joint on other layers than its pads.
    fn tracks_beyond_pads(&self, joint: &[End]) -> Vec<End> {
        let pads = self.pad_layers(joint);
        let tracks = joint.iter().copied().filter(|&(item, _)| {
            !self.board.is_via(item) && !self.layers(item).any(|layer| pads.contains(layer))
        });
        tracks.collect()
    }

    /// The layers on which a via meets a pour. One that is blind or buried does not
    /// reach all of them.
    fn pours_of(&self, via: End) -> impl Iterator<Item = &'a str> + '_ {
        let pours = self.pours_at(self.place(via));
        pours.filter(move |pour| self.layers(via.0).any(|layer| layer == *pour))
    }

    /// The layers on which a point lies in a pour, or in a drawn area of the net.
    fn pours_at(&self, at: Point) -> impl Iterator<Item = &'a str> + '_ {
        let board = self.board;
        let zones = self.zones.iter().filter(move |&&zone| {
            let window = board.shape_window(zone).occupied;
            window.contains_x(at.x)
                && window.contains_y(at.y)
                && contains(&board.shapes[zone].occupied, at)
        });
        zones.map(move |&zone| board.shapes[zone].layer.as_str())
    }

    /// Whether a via has nothing to connect when `taken` is gone. One that
    /// leads only to a filled area belongs to the track that is taken.
    fn idle(&self, via: usize, taken: &BTreeSet<usize>) -> bool {
        let joint = self.joint((via, 0));
        let asides = joint.iter().filter_map(|end| self.aside.get(end));
        let tracks = joint.iter().map(|(item, _)| item).chain(asides);
        let tracks = tracks.filter(|&&item| !self.board.is_via(item) && !taken.contains(&item));
        let mut left: BTreeSet<&str> = tracks.flat_map(|&item| self.layers(item)).collect();
        left.extend(self.pad_layers(&joint));
        if left.is_empty() {
            return true;
        }
        left.extend(self.pours_of((via, 0)));
        left.len() == 1
    }

    /// Every end that meets this one, over a via on all of its layers.
    fn joint(&self, end: End) -> Vec<End> {
        let mut joint = vec![end];
        let mut next = 0;
        while let Some(&from) = joint.get(next) {
            next += 1;
            let hosted = self.rough.iter().filter(|(_, host)| **host == from);
            let rough = self.rough.get(&from).into_iter();
            let rough = rough.chain(hosted.map(|(end, _)| end)).copied();
            for other in self.at_once(from).chain(rough) {
                if !joint.contains(&other) {
                    joint.push(other);
                }
            }
        }
        joint
    }

    /// The ends of other items at the same point.
    fn at_once(&self, end: End) -> impl Iterator<Item = End> + '_ {
        let near = self.near(self.place(end), JOIN_MM);
        near.filter(move |other| other.0 != end.0 && self.share(other.0, end.0))
    }

    /// The nearest end of another item in whose copper an end lies.
    fn end_under(&self, end: End, reach: f64) -> Option<End> {
        let at = self.place(end);
        let away = |other: &End| distance(self.place(*other), at);
        self.near(at, reach)
            .filter(|other| {
                other.0 != end.0
                    && self.share(other.0, end.0)
                    && away(other) <= self.radius(other.0)
                    && !self.behind(end, *other)
            })
            .min_by(|left, right| away(left).total_cmp(&away(right)))
    }

    /// Whether `other` is where the item of `end` has its other end: a track
    /// shorter than its width reaches back over it.
    fn behind(&self, end: End, other: End) -> bool {
        !self.board.is_via(end.0)
            && distance(self.place((end.0, 1 - end.1)), self.place(other)) <= JOIN_MM
    }

    /// The track on whose side an end lies, away from the ends of that track.
    fn track_under(&self, end: End) -> Option<usize> {
        let at = self.place(end);
        let ends = |item: usize| [0, 1].map(|own| distance(self.place((item, own)), at));
        self.items.iter().copied().find(|&item| {
            item != end.0
                && !self.board.is_via(item)
                && self.share(item, end.0)
                && self.covers(item, at)
                && ends(item).iter().all(|&away| away > self.radius(item))
        })
    }

    /// Whether something else hangs on the side of a track: an end, or a pad
    /// that it only runs over.
    fn passes(&self, item: usize) -> bool {
        self.aside.values().any(|&track| track == item)
            || self.pads.iter().any(|&pad| {
                let shape = &self.board.shapes[pad];
                let centre = self.board.shape_window(pad).occupied.center();
                self.layers(item).any(|layer| layer == shape.layer)
                    && self.covers(item, centre)
                    && ![0, 1].iter().any(|&end| self.ends_in((item, end), pad))
            })
    }

    fn branches(&self, joint: &[End]) -> bool {
        joint.iter().any(|end| self.aside.contains_key(end))
    }

    /// The layers of the pads that an end of the joint lies in.
    fn pad_layers(&self, joint: &[End]) -> BTreeSet<&str> {
        let pads = self.pads_at(joint);
        pads.map(|pad| self.board.shapes[pad].layer.as_str())
            .collect()
    }

    /// The pads that an end of the joint lies in.
    fn pads_at<'b>(&'b self, joint: &'b [End]) -> impl Iterator<Item = usize> + 'b {
        let pads = self.pads.iter().copied();
        pads.filter(|&pad| joint.iter().any(|&end| self.ends_in(end, pad)))
    }

    fn in_pad(&self, end: End) -> bool {
        self.pads.iter().any(|&pad| self.ends_in(end, pad))
    }

    fn ends_in(&self, end: End, pad: usize) -> bool {
        let shape = &self.board.shapes[pad];
        let at = self.place(end);
        let window = self.board.shape_window(pad).occupied;
        window.contains_x(at.x)
            && window.contains_y(at.y)
            && self.layers(end.0).any(|layer| layer == shape.layer)
            && contains(&shape.occupied, at)
    }

    fn covers(&self, item: usize, at: Point) -> bool {
        let first = self.board.copper[item].shapes.start;
        let window = self.board.shape_window(first).occupied;
        window.contains_x(at.x)
            && window.contains_y(at.y)
            && contains(&self.board.shapes[first].occupied, at)
    }

    /// The ends within `radius` of a point.
    fn near(&self, at: Point, radius: f64) -> impl Iterator<Item = End> + '_ {
        let first = self.ends.partition_point(|(end, _)| end.x < at.x - radius);
        self.ends[first..]
            .iter()
            .take_while(move |(end, _)| end.x <= at.x + radius)
            .filter(move |(end, _)| distance(*end, at) <= radius)
            .map(|(_, end)| *end)
    }

    fn place(&self, (item, end): End) -> Point {
        self.board.copper[item].ends[end]
    }

    fn layers(&self, item: usize) -> impl Iterator<Item = &'a str> {
        let shapes = self.board.copper_shapes(item);
        shapes.map(|shape| shape.layer.as_str())
    }

    fn share(&self, one: usize, other: usize) -> bool {
        self.layers(one)
            .any(|layer| self.layers(other).any(|own| own == layer))
    }

    fn radius(&self, item: usize) -> f64 {
        let widths = self.board.copper_shapes(item);
        widths.filter_map(|shape| shape.width).fold(0.0, f64::max) / 2.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    /// A board of four layers, drawn item by item. The id of an item is a word
    /// that says what it is.
    struct Drawn(BoardGeometry);

    impl Drawn {
        fn new() -> Self {
            Self(BoardGeometry {
                copper_layers: ["F.Cu", "In1.Cu", "In2.Cu", "B.Cu"]
                    .map(String::from)
                    .into(),
                ..BoardGeometry::default()
            })
        }

        fn lay(&mut self, id: &str, change: &Change, ends: [Point; 2]) -> &mut Self {
            let board = &mut self.0;
            let first = board.shapes.len();
            let shapes = change.shapes(&board.copper_layers, &ClearanceRules::default());
            board.shapes.extend(shapes);
            board.copper.push(CopperItem {
                id: id.into(),
                shapes: first..board.shapes.len(),
                ends,
                length_mm: distance(ends[0], ends[1]),
                hold: None,
            });
            self
        }

        fn track(&mut self, id: &str, layer: &str, from: (f64, f64), to: (f64, f64)) -> &mut Self {
            let ends = [at(from.0, from.1), at(to.0, to.1)];
            let track = Change::Track {
                net: "SIG".into(),
                layer: layer.into(),
                width: 0.2,
                points: ends.to_vec(),
            };
            self.lay(id, &track, ends)
        }

        fn via(&mut self, id: &str, x: f64, y: f64) -> &mut Self {
            let via = Change::Via {
                net: "SIG".into(),
                at: at(x, y),
                diameter: 0.6,
                drill: 0.3,
            };
            self.lay(id, &via, [at(x, y); 2])
        }

        /// A via that has copper only on these layers.
        fn blind(&mut self, id: &str, layers: &[&str], x: f64, y: f64) -> &mut Self {
            let layers = layers.iter().map(|layer| layer.to_string()).collect();
            let all = std::mem::replace(&mut self.0.copper_layers, layers);
            self.via(id, x, y);
            self.0.copper_layers = all;
            self
        }

        /// `R1.2`, 1 mm wide.
        fn pad(&mut self, name: &str, x: f64, y: f64) -> &mut Self {
            let (reference, number) = name.split_once('.').unwrap();
            let outline = rectangle(at(x, y), 1.0, 1.0);
            let mut pad = Shape::copper(Source::Pad, "F.Cu", "SIG", 1.0, outline);
            pad.reference = Some(reference.into());
            pad.pad = Some(number.into());
            self.0.shapes.push(pad);
            self
        }

        fn zone(&mut self, layer: &str) -> &mut Self {
            let outline = rectangle(at(0.0, 0.0), 100.0, 100.0);
            let zone = Shape::copper(Source::Zone, layer, "SIG", 0.0, outline);
            self.0.shapes.push(zone);
            self
        }

        fn ids(&self, items: &BTreeSet<usize>) -> Vec<&str> {
            let copper = &self.0.copper;
            items.iter().map(|&item| copper[item].id.as_str()).collect()
        }

        fn picked(&self, pick: Pick) -> Vec<&str> {
            self.ids(
                &self
                    .0
                    .pick(pick, &BTreeSet::new(), Locks::Keep)
                    .unwrap()
                    .items,
            )
        }

        fn at(&self, x: f64, y: f64) -> Vec<&str> {
            self.picked(Pick::At {
                at: at(x, y),
                net: None,
                layer: None,
            })
        }

        fn error(&self, pick: Pick) -> String {
            self.0
                .pick(pick, &BTreeSet::new(), Locks::Keep)
                .unwrap_err()
                .to_string()
        }
    }

    /// Two pads 20 mm apart, joined over the back.
    fn joined() -> Drawn {
        let mut board = Drawn::new();
        board
            .pad("R1.1", 0.0, 0.0)
            .track("out", "F.Cu", (0.0, 0.0), (5.0, 0.0))
            .via("down", 5.0, 0.0)
            .track("across", "B.Cu", (5.0, 0.0), (10.0, 0.0))
            .track("on", "B.Cu", (10.0, 0.0), (15.0, 0.0))
            .via("up", 15.0, 0.0)
            .track("in", "F.Cu", (15.0, 0.0), (20.0, 0.0))
            .pad("R2.1", 20.0, 0.0);
        board
    }

    const ALL: [&str; 6] = ["out", "down", "across", "on", "up", "in"];

    #[test]
    fn a_shape_belongs_to_its_track_or_via() {
        let board = joined().0;
        let mut ids: Vec<&str> = (0..board.shapes.len())
            .map(|index| {
                let item = board.copper_with(index);
                item.map_or("a pad", |item| item.id.as_str())
            })
            .collect();
        ids.dedup();
        assert_eq!(ids[1..=ALL.len()], ALL);
        assert_eq!([ids[0], ids[ALL.len() + 1]], ["a pad"; 2]);
    }

    #[test]
    fn a_stretch_goes_from_pad_to_pad_over_vias() {
        let board = joined();
        for x in [2.0, 5.0, 7.0, 12.0, 19.0] {
            assert_eq!(board.at(x, 0.0), ALL, "from {x}");
        }
        let pad = Pick::Pad {
            reference: "R2",
            number: "1",
        };
        assert_eq!(board.picked(pad), ALL);
        assert_eq!(board.picked(Pick::Part("R1")), ALL);
        assert_eq!(board.picked(Pick::Net("SIG")), ALL);
        let ids = ["on".to_string()];
        assert_eq!(board.picked(Pick::Ids(&ids)), ["on"]);
        let mut nameless = joined();
        nameless.0.copper.clear();
        assert!(nameless.error(Pick::Net("SIG")).contains("have no ids"));
        // What is gone is not found again.
        let gone = BTreeSet::from([2, 3]);
        let rest = board.0.pick(Pick::Part("R1"), &gone, Locks::Keep).unwrap();
        assert_eq!(board.ids(&rest.items), ["out", "down"]);
        assert!(board.0.pick(Pick::Ids(&ids), &gone, Locks::Keep).is_err());
    }

    #[test]
    fn a_stretch_ends_at_a_branch() {
        // At a corner of three tracks.
        let mut board = joined();
        board.track("spur", "B.Cu", (10.0, 0.0), (10.0, 5.0));
        assert_eq!(board.at(2.0, 0.0), ["out", "down", "across"]);
        assert_eq!(board.at(10.0, 3.0), ["spur"]);
        // Where a track ends on the side of another one.
        let mut board = joined();
        board.track("spur", "B.Cu", (12.0, 0.0), (12.0, 5.0));
        assert_eq!(board.at(2.0, 0.0), ["out", "down", "across"]);
        assert_eq!(board.at(12.0, 3.0), ["spur"]);
        assert_eq!(board.at(14.0, 0.0), ALL, "the track that was meant goes");
        // A pad that a track only runs over.
        let mut board = Drawn::new();
        board
            .pad("R1.1", 0.0, 0.0)
            .track("out", "F.Cu", (0.0, 0.0), (5.0, 0.0))
            .track("over", "F.Cu", (5.0, 0.0), (15.0, 0.0))
            .pad("R2.1", 10.0, 0.0);
        assert_eq!(board.at(2.0, 0.0), ["out"]);
    }

    /// As after a change of the schematic: the pad has its new net, and the
    /// tracks still have the old one.
    #[test]
    fn copper_of_another_net_on_a_pad_goes_too() {
        let give = |board: &mut Drawn, reference: &str, net: Option<&str>| {
            let mut shapes = board.0.shapes.iter_mut();
            let pad = shapes.find(|shape| shape.reference.as_deref() == Some(reference));
            pad.unwrap().net = net.map(String::from);
        };
        let pad = Pick::Pad {
            reference: "R1",
            number: "1",
        };
        for net in [Some("NEW"), None] {
            let mut board = joined();
            give(&mut board, "R1", net);
            for pick in [pad, Pick::Part("R1")] {
                let picked = board.0.pick(pick, &BTreeSet::new(), Locks::Keep).unwrap();
                assert_eq!(board.ids(&picked.items), ALL);
                assert_eq!(board.ids(&picked.foreign), ["out"]);
            }
            assert_eq!(board.picked(Pick::Part("R2")), ALL);
        }
        // A pad on the way ends the stretch, whatever its net is.
        let mut board = joined();
        board
            .track("before", "F.Cu", (-5.0, 0.0), (0.0, 0.0))
            .pad("R3.1", -5.0, 0.0);
        give(&mut board, "R1", Some("NEW"));
        assert_eq!(board.picked(Pick::Part("R3")), ["before"]);
        assert_eq!(board.at(2.0, 0.0), ALL);
        assert_eq!(board.picked(pad), [&ALL[..], &["before"]].concat());
        // It does not end there, and lies on it all the same.
        let mut board = Drawn::new();
        board.pad("R1.1", 0.0, 0.0);
        board.track("over", "F.Cu", (-5.0, 0.55), (5.0, 0.55));
        board.track("beside", "F.Cu", (-5.0, 0.7), (5.0, 0.7));
        board.track("below", "B.Cu", (-5.0, 0.0), (5.0, 0.0));
        assert_eq!(board.picked(pad), [""; 0], "on its own net it goes by");
        give(&mut board, "R1", Some("NEW"));
        assert_eq!(board.picked(pad), ["over"]);
    }

    #[test]
    fn a_via_goes_when_nothing_else_needs_it() {
        // Three tracks at one via: two are left, on one layer.
        let mut board = joined();
        board.track("spur", "F.Cu", (5.0, 0.0), (5.0, 5.0));
        assert_eq!(board.at(7.0, 0.0), ["down", "across", "on", "up", "in"]);
        assert_eq!(board.at(2.0, 0.0), ["out"], "it still joins two layers");
        assert_eq!(board.at(5.0, 0.0), ["down"], "a branch goes alone");
        // An area in between needs it too, and is a branch at every via.
        board.zone("In1.Cu");
        assert_eq!(board.at(7.0, 0.0), ["across", "on"]);
        assert_eq!(board.at(17.0, 0.0), ["in"]);
        // The via that takes one pad to the area goes with its track.
        let mut fan = Drawn::new();
        fan.pad("C1.1", 0.0, 0.0)
            .track("out", "F.Cu", (0.0, 0.0), (2.0, 0.0))
            .via("down", 2.0, 0.0)
            .zone("In1.Cu")
            .zone("B.Cu");
        assert_eq!(fan.picked(Pick::Part("C1")), ["out", "down"]);
        // One in the pad itself belongs to the part.
        let mut hot = Drawn::new();
        hot.pad("U1.9", 0.0, 0.0).via("a", 0.2, 0.0);
        hot.via("b", -0.2, 0.0).zone("In1.Cu");
        hot.track("away", "F.Cu", (0.0, 0.0), (4.0, 0.0));
        assert_eq!(hot.picked(Pick::Part("U1")), ["a", "b", "away"]);
        assert_eq!(hot.at(3.0, 0.0), ["away"]);
    }

    /// The pads that a choice leads to, by their names.
    fn led_to(board: &Drawn, picked: &Picked) -> Vec<String> {
        let pads = picked.led_to.iter().map(|&pad| &board.0.shapes[pad]);
        let name = |pad: &Shape| {
            let names = [&pad.reference, &pad.pad].map(|name| name.as_deref().unwrap());
            names.join(".")
        };
        pads.map(name).collect()
    }

    #[test]
    fn the_way_of_a_neighbour_to_a_pour_stays() {
        let picked = |board: &Drawn, pick: Pick| {
            let picked = board.0.pick(pick, &BTreeSet::new(), Locks::Keep).unwrap();
            let ids = board.ids(&picked.items).into_iter().map(String::from);
            (ids.collect::<Vec<_>>(), led_to(board, &picked))
        };
        let named = |ids: &[&str], pads: &[&str]| {
            let [ids, pads] = [ids, pads].map(|all| all.iter().map(|own| own.to_string()));
            (ids.collect::<Vec<_>>(), pads.collect::<Vec<_>>())
        };
        // Both pads use one via.
        let mut shared = Drawn::new();
        shared
            .pad("C1.1", 0.0, 0.0)
            .track("own", "F.Cu", (0.0, 0.0), (2.0, 0.0))
            .via("down", 2.0, 0.0)
            .track("other", "F.Cu", (2.0, 0.0), (5.0, 0.0))
            .pad("J1.1", 5.0, 0.0);
        let all = named(&["own", "down", "other"], &["J1.1"]);
        assert_eq!(picked(&shared, Pick::Part("C1")), all, "without a pour");
        shared.zone("In1.Cu");
        assert_eq!(picked(&shared, Pick::Part("C1")), named(&["own"], &[]));
        assert_eq!(picked(&shared, Pick::Part("J1")), named(&["other"], &[]));
        // In the pad, with a track on the back that goes to another part.
        let mut inside = Drawn::new();
        inside
            .pad("C1.1", 0.0, 0.0)
            .via("down", 0.0, 0.0)
            .track("back", "B.Cu", (0.0, 0.0), (5.0, 0.0))
            .via("up", 5.0, 0.0)
            .pad("J1.1", 5.0, 0.0);
        let all = named(&["down", "back", "up"], &["J1.1"]);
        assert_eq!(picked(&inside, Pick::Part("C1")).1, all.1);
        let mut poured = Drawn(inside.0.clone());
        poured.zone("In1.Cu");
        assert_eq!(picked(&poured, Pick::Part("C1")), named(&[], &[]));
        // And with a second track from there.
        inside.track("inner", "In2.Cu", (0.0, 0.0), (0.0, 5.0));
        assert_eq!(picked(&inside, Pick::Part("C1")), named(&[], &[]));
    }

    #[test]
    fn a_blind_via_meets_only_the_pours_of_its_layers() {
        let picked = |pour: &str| {
            let mut board = Drawn::new();
            board
                .pad("C1.1", 0.0, 0.0)
                .track("own", "F.Cu", (0.0, 0.0), (2.0, 0.0))
                .blind("down", &["F.Cu", "In1.Cu"], 2.0, 0.0)
                .track("other", "F.Cu", (2.0, 0.0), (5.0, 0.0))
                .pad("J1.1", 5.0, 0.0)
                .zone(pour);
            let picked = board.picked(Pick::Part("C1"));
            picked.into_iter().map(String::from).collect::<Vec<_>>()
        };
        assert_eq!(picked("In1.Cu"), ["own"]);
        // The via ends above this one, so nothing keeps the way of J1 there.
        assert_eq!(picked("B.Cu"), ["own", "down", "other"]);
    }

    #[test]
    fn a_choice_says_which_other_pads_it_leads_to() {
        let board = joined();
        let pads = |pick: Pick| {
            let picked = board.0.pick(pick, &BTreeSet::new(), Locks::Keep);
            led_to(&board, &picked.unwrap())
        };
        let at = Pick::At {
            at: at(7.0, 0.0),
            net: None,
            layer: None,
        };
        let pad = Pick::Pad {
            reference: "R1",
            number: "1",
        };
        assert_eq!(pads(Pick::Part("R1")), ["R2.1"]);
        assert_eq!(pads(pad), ["R2.1"]);
        assert_eq!(pads(at), ["R1.1", "R2.1"]);
        assert_eq!(pads(Pick::Ids(&["in".into()])), ["R2.1"]);
        // It means all of them.
        assert_eq!(pads(Pick::Net("SIG")), [""; 0]);
    }

    /// As after an update to a footprint with smaller pads.
    #[test]
    fn a_track_that_stops_beside_a_pad_goes_with_it() {
        let mut board = Drawn::new();
        board
            .pad("C1.1", 0.0, 0.0)
            .track("short", "F.Cu", (0.9, 0.0), (5.0, 0.0))
            .pad("R1.1", 5.0, 0.0)
            // Too far away, on another layer, and not at its end.
            .track("far", "F.Cu", (-1.2, 0.0), (-5.0, 0.0))
            .track("below", "B.Cu", (0.9, 0.0), (5.0, 3.0))
            .track("past", "F.Cu", (-3.0, 0.8), (3.0, 0.8));
        let pick = |board: &Drawn, reference: &str| {
            let pick = Pick::Part(reference);
            board.0.pick(pick, &BTreeSet::new(), Locks::Keep).unwrap()
        };
        let picked = pick(&board, "C1");
        assert_eq!(board.ids(&picked.items), ["short"]);
        assert_eq!(led_to(&board, &picked), ["R1.1"]);
        let [end] = picked.beside[..] else {
            panic!("{picked:?}");
        };
        assert_eq!((end.item, end.pad, end.at), (0, 0, at(0.9, 0.0)));
        assert!((end.gap_mm - 0.3).abs() < 1e-9, "{end:?}");
        assert!(pick(&board, "R1").beside.is_empty(), "it ends in this pad");
        // What meets something else there is no end.
        board.track("on", "F.Cu", (0.9, 0.0), (0.9, 5.0));
        assert!(pick(&board, "C1").items.is_empty());
        let mut poured = Drawn::new();
        poured
            .pad("C1.1", 0.0, 0.0)
            .track("short", "F.Cu", (0.9, 0.0), (5.0, 0.0))
            .zone("F.Cu");
        assert!(pick(&poured, "C1").items.is_empty());
        // Its round end still touches a pad of a neighbour, or a track that it does
        // not end on.
        let short = || {
            let mut board = Drawn::new();
            board.pad("C1.1", 0.0, 0.0);
            board.track("short", "F.Cu", (0.9, 0.0), (5.0, 0.0));
            board
        };
        assert_eq!(pick(&short(), "C1").items.len(), 1);
        let touches = short().pad("C2.1", 0.9, 0.58).0.clone();
        assert!(pick(&Drawn(touches), "C1").items.is_empty());
        let apart = short().pad("C2.1", 0.9, 0.62).0.clone();
        assert_eq!(pick(&Drawn(apart), "C1").items.len(), 1);
        let beside = short()
            .track("by", "F.Cu", (0.9, 0.15), (0.9, 5.0))
            .0
            .clone();
        assert!(pick(&Drawn(beside), "C1").items.is_empty());
        // What has to stay is not named as taken.
        let mut held = Drawn::new();
        held.pad("C1.1", 0.0, 0.0);
        held.track("short", "F.Cu", (0.9, 0.0), (5.0, 0.0));
        held.0.copper[0].hold = Some(Hold::Locked);
        let held = pick(&held, "C1");
        assert_eq!((held.stays.len(), held.beside.len()), (1, 0));
    }

    #[test]
    fn tracks_that_meet_only_roughly_belong_together() {
        let mut board = Drawn::new();
        // Pieces shorter than their width, as a drawn curve has them.
        board.pad("R1.1", 0.0, 0.0);
        for (index, id) in ["a", "b", "c", "d", "e", "f"].iter().enumerate() {
            let x = index as f64 * 0.05;
            board.track(id, "F.Cu", (0.6 + x, 0.0), (0.65 + x, 0.0));
        }
        board
            .track("to", "F.Cu", (0.0, 0.0), (0.6, 0.0))
            // It ends 0.05 mm beside the others, and in the ring of a via.
            .track("on", "F.Cu", (0.9, 0.05), (5.0, 0.0))
            .via("down", 5.2, 0.0)
            .track("away", "B.Cu", (5.2, 0.0), (9.0, 0.0));
        let all = ["a", "b", "c", "d", "e", "f", "to", "on", "down", "away"];
        assert_eq!(board.at(8.0, 0.0), all);
        assert_eq!(board.picked(Pick::Part("R1")), all);
    }

    #[test]
    fn what_has_a_hold_stays_and_ends_the_stretch() {
        let mut board = joined();
        board.0.copper[3].hold = Some(Hold::Locked);
        let picked = board
            .0
            .pick(Pick::Part("R1"), &BTreeSet::new(), Locks::Keep)
            .unwrap();
        assert_eq!(board.ids(&picked.items), ["out", "down", "across"]);
        assert_eq!(board.ids(&picked.stays), ["on"]);
        let all = board
            .0
            .pick(Pick::Net("SIG"), &BTreeSet::new(), Locks::Keep)
            .unwrap();
        assert_eq!((all.items.len(), all.stays.len()), (5, 1));
    }

    #[test]
    fn a_wrong_place_or_name_says_what_is_there() {
        let mut board = joined();
        let point = |x: f64, y: f64| Pick::At {
            at: at(x, y),
            net: None,
            layer: None,
        };
        assert_eq!(board.at(2.0, 0.4), ALL, "beside the track");
        let far = board.error(point(2.0, 3.0));
        assert!(far.contains("2.900 mm away, at 2.000,0.100"), "{far}");
        let back = Pick::At {
            at: at(2.0, 0.0),
            net: Some("SIG"),
            layer: Some("B.Cu"),
        };
        let back = board.error(back);
        assert!(back.starts_with("no track or via of SIG on B.Cu"), "{back}");
        board.track("other", "In1.Cu", (2.0, -1.0), (2.0, 1.0));
        let shape = board.0.copper[6].shapes.start;
        board.0.shapes[shape].net = Some("GND".into());
        let both = board.error(point(2.0, 0.0));
        assert!(both.contains("GND on In1.Cu, SIG on F.Cu"), "{both}");
        assert!(board
            .error(Pick::Net("SIGN"))
            .contains("did you mean 'SIG'"));
        assert!(board.error(Pick::Part("R3")).contains("R3"));
        let pad = Pick::Pad {
            reference: "R1",
            number: "7",
        };
        assert!(board.error(pad).contains("no pad on R1 '7'"));
    }
}

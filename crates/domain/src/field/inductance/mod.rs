//! The inductance of the way from a pad to a plane: its tracks, vias, and pours,
//! and the parts it goes through, as straight pieces of copper that induce in
//! each other. The plane is a mirror, so the way back of the current is in the
//! numbers.
//!
//! This is the inductance of a fast current, above some 10 MHz. It flows on the
//! side of the copper that faces the plane, so the thickness of the copper does
//! not count for the height.

mod circuit;
mod partial;

use std::collections::{BTreeMap, BTreeSet};

use crate::geometry::{
    contains, outline_area, outline_window, BoardGeometry, Point, Source, Window,
};

use super::plate::even;
use super::wires::{Strand, StrandForm, Within};
use super::{cover, is_copper, lines, Sizes, Stack, Wires};

use circuit::Circuit;
use partial::{Strip, Tube};

/// µ0 / 2π, in nH/mm.
const NH_PER_MM: f64 = 0.2;
/// About so many squares for the pours close to the pads. Twice as many change a
/// result by a few percent, and take eight times as long.
const CLOSE_SQUARES: f64 = 400.0;
/// At most so many in all.
const SQUARES: f64 = 900.0;
/// By how much larger a square is for each millimetre farther away.
const GROWTH: f64 = 0.2;
/// Close is so far around the pads.
const CLOSE_MM: f64 = 1.5;
/// Smaller squares are not worth it.
const LEAST_SQUARE_MM: f64 = 0.05;
/// A pour on the layer of a plane is a part of the plane when it is not smaller
/// than this share of the largest one.
const PLANE_SHARE: f64 = 0.1;
/// The current in a part flows so high over the board, as a share of the
/// distance between its pads. It gives capacitors from 0201 to 1206 what their
/// makers measure, 0.25 to 0.8 nH.
const PART_HEIGHT: f64 = 1.0 / 6.0;

/// A part that the current goes through, from pad to pad.
#[derive(Debug, Clone, PartialEq)]
pub struct Bridge {
    pub part: String,
    /// Places in [`BoardGeometry::shapes`].
    pub pads: [usize; 2],
}

/// Which copper there is on the way.
#[derive(Debug, Clone)]
pub struct WayArea<'q> {
    /// The net with the planes, and those of the pads.
    pub nets: &'q [String],
    /// The first of the nets has a plane on each of these layers.
    pub planes: &'q [usize],
    pub bridges: &'q [Bridge],
    /// Pads under one terminal of a part, which joins them.
    pub joined: &'q [Vec<usize>],
    /// Only copper in here counts.
    pub window: Window,
    /// Around the pads and the parts, where the squares of pours are small.
    pub close: Window,
}

/// The copper around some pads as a network.
pub struct Ways<'a> {
    board: &'a BoardGeometry,
    stack: &'a Stack,
    pieces: Vec<Piece>,
    /// Of the shapes of pads.
    nodes: BTreeMap<usize, usize>,
    plane: Option<usize>,
    /// The pours that are planes, by layer.
    pours: Vec<(usize, usize)>,
    planes: Vec<usize>,
    bridges: Vec<String>,
    count: usize,
}

struct Piece {
    ends: [usize; 2],
    copper: Copper,
    kind: Kind,
}

enum Copper {
    Strip(Strip, Option<Mirror>),
    Tube(Tube, Option<Mirror>),
    /// Only on its own.
    Lump(f64),
}

/// The side of a plane that a piece faces.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Mirror {
    layer: usize,
    z: f64,
    is_above: bool,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Kind {
    Track,
    Pour,
    Via(Point),
    Part(usize),
}

/// The way of a current of one ampere.
#[derive(Debug, Clone, PartialEq)]
pub struct Way {
    pub nh: f64,
    /// What the kinds of copper have of it.
    pub tracks: f64,
    pub vias: f64,
    pub pours: f64,
    pub parts: f64,
    /// Where it goes into the planes, and which share of it.
    pub into_plane: Vec<(Point, f64)>,
    /// The parts it goes through, and which share of it.
    pub through: Vec<(String, f64)>,
    /// The share that belongs to flat copper without a plane under it.
    pub uncovered: f64,
}

/// Where the current goes.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Goal<'q> {
    Plane,
    /// Pads, as places in [`BoardGeometry::shapes`].
    Pads(&'q [usize]),
}

impl<'a> Ways<'a> {
    /// Number of pieces before removing those that cannot carry current.
    pub fn piece_count(&self) -> usize {
        self.pieces.len()
    }

    pub fn new(board: &'a BoardGeometry, stack: &'a Stack, area: &WayArea) -> Self {
        let pours = plane_pours(board, stack, area);
        let whole: Vec<usize> = pours.iter().map(|(_, index)| *index).collect();
        let mut own = Self {
            board,
            stack,
            pieces: Vec::new(),
            nodes: BTreeMap::new(),
            plane: None,
            pours,
            planes: area.planes.to_vec(),
            bridges: area.bridges.iter().map(|own| own.part.clone()).collect(),
            count: 0,
        };
        let [x, y] = square_lines(board, stack, area, &whole);
        let within = Within {
            window: area.window,
            lines: [&x, &y],
            whole: &whole,
        };
        let nets = area.nets.iter().map(|net| {
            let wires = Wires::within(board, stack, net, Some(within));
            let (strands, count) = wires.strands();
            (wires, strands, count)
        });
        own.join(nets.collect(), area);
        own
    }

    /// Nodes that are one piece of copper become one, and the rest gets a place
    /// among the planes.
    fn join(&mut self, nets: Vec<(Wires, Vec<Strand>, usize)>, area: &WayArea) {
        let nodes = nets.iter().map(|own| own.2).sum();
        let mut same = Same::new(nodes);
        let mut before = 0;
        let mut necks = Vec::new();
        for (wires, strands, count) in nets {
            for index in 0..self.board.shapes.len() {
                if let Some(node) = wires.node_of(index) {
                    self.nodes.insert(index, before + node);
                }
            }
            for strand in strands {
                let ends = strand.ends.map(|own| own + before);
                match strand.form {
                    StrandForm::Joint => same.join(ends),
                    StrandForm::Neck { .. } => necks.push((ends, strand.form)),
                    form => {
                        if let Some((copper, kind)) = self.copper(&form) {
                            self.pieces.push(Piece { ends, copper, kind });
                        } else if matches!(form, StrandForm::Contact { .. }) {
                            same.join(ends);
                        }
                    }
                }
            }
            before += count;
        }
        for (place, bridge) in area.bridges.iter().enumerate() {
            let ends = bridge.pads.map(|pad| self.nodes.get(&pad).copied());
            if let ([Some(a), Some(b)], Some(copper)) = (ends, self.body(bridge.pads)) {
                self.pieces.push(Piece {
                    ends: [a, b],
                    copper,
                    kind: Kind::Part(place),
                });
            }
        }
        for pads in area.joined {
            let mut own = pads.iter().filter_map(|pad| self.nodes.get(pad));
            if let Some(first) = own.next() {
                own.for_each(|other| same.join([*first, *other]));
            }
        }
        for (_, pour) in &self.pours {
            if let Some(node) = self.nodes.get(pour) {
                same.join([self.plane.unwrap_or(*node), *node]);
                self.plane = Some(*node);
            }
        }
        // A neck counts only when nothing else joins its ends.
        let mut joined = same.clone();
        for piece in &self.pieces {
            joined.join(piece.ends);
        }
        for (ends, form) in necks {
            if joined.of(ends[0]) != joined.of(ends[1]) {
                joined.join(ends);
                if let Some((copper, kind)) = self.copper(&form) {
                    self.pieces.push(Piece { ends, copper, kind });
                }
            }
        }
        for piece in &mut self.pieces {
            piece.ends = piece.ends.map(|own| same.of(own));
        }
        self.pieces.retain(|own| own.ends[0] != own.ends[1]);
        self.nodes.values_mut().for_each(|own| *own = same.of(*own));
        self.plane = self.plane.map(|own| same.of(own));
        self.count = nodes;
    }

    fn copper(&self, form: &StrandForm) -> Option<(Copper, Kind)> {
        let thick = |layer: usize| self.stack.copper[layer].thickness();
        match *form {
            StrandForm::Flat {
                layer,
                from,
                to,
                width,
                is_pour,
            } => {
                let kind = if is_pour { Kind::Pour } else { Kind::Track };
                // The sides of a track carry some of the current as well.
                let width = if is_pour { width } else { width + thick(layer) };
                Some((self.strip(layer, from, to, width), kind))
            }
            StrandForm::Neck { layer, from, to } => {
                let far = (from.x - to.x).hypot(from.y - to.y) > 1e-3;
                far.then(|| (self.strip(layer, from, to, 0.25), Kind::Pour))
            }
            StrandForm::Wall {
                at,
                layer,
                diameter,
            } => {
                let (top, bottom) = self.gap(layer);
                let middle = (top + bottom) / 2.0;
                let tube = Tube {
                    at,
                    radius: diameter / 2.0,
                    bottom,
                    top,
                };
                Some((Copper::Tube(tube, self.mirror(middle, None)), Kind::Via(at)))
            }
            StrandForm::Contact { layer, times } => {
                let high = self.high(layer)?;
                (times > 1.2).then(|| (Copper::Lump(NH_PER_MM * high * times.ln()), Kind::Pour))
            }
            StrandForm::Joint => None,
        }
    }

    /// The insulation below a copper layer: its top, and its bottom.
    fn gap(&self, layer: usize) -> (f64, f64) {
        let copper = &self.stack.copper;
        (copper[layer].bottom, copper[layer + 1].top)
    }

    /// The plane that is nearest to a height, without the one on a layer.
    fn mirror(&self, z: f64, without: Option<usize>) -> Option<Mirror> {
        let planes = self.planes.iter().filter(|layer| Some(**layer) != without);
        let sides = planes.map(|layer| {
            let copper = &self.stack.copper[*layer];
            let is_above = z > (copper.top + copper.bottom) / 2.0;
            Mirror {
                layer: *layer,
                z: if is_above { copper.top } else { copper.bottom },
                is_above,
            }
        });
        sides.min_by(|a, b| (a.z - z).abs().total_cmp(&(b.z - z).abs()))
    }

    fn mirror_of(&self, layer: usize) -> Option<Mirror> {
        let copper = &self.stack.copper[layer];
        self.mirror((copper.top + copper.bottom) / 2.0, Some(layer))
    }

    /// How far a layer is from its plane.
    fn high(&self, layer: usize) -> Option<f64> {
        let mirror = self.mirror_of(layer)?;
        Some((self.face(layer, &mirror) - mirror.z).abs())
    }

    /// The side of a layer that faces a plane.
    fn face(&self, layer: usize, mirror: &Mirror) -> f64 {
        let copper = &self.stack.copper[layer];
        match mirror.is_above {
            true => copper.bottom,
            false => copper.top,
        }
    }

    fn strip(&self, layer: usize, from: Point, to: Point, width: f64) -> Copper {
        let mirror = self.mirror_of(layer);
        let z = match &mirror {
            Some(mirror) => self.face(layer, mirror),
            None => self.stack.copper[layer].top,
        };
        let strip = Strip { from, to, width, z };
        Copper::Strip(strip, mirror)
    }

    /// A part between two of its pads, as a strip of their width above the board.
    fn body(&self, pads: [usize; 2]) -> Option<Copper> {
        let shapes = pads.map(|pad| &self.board.shapes[pad]);
        let [a, b] = shapes.map(|own| outline_window(&own.occupied));
        let (from, to) = (a.center(), b.center());
        let far = (from.x - to.x).hypot(from.y - to.y);
        let layer = self.stack.layer(&shapes[0].layer)?;
        let is_back = layer > 0 && layer + 1 == self.stack.copper.len();
        let copper = &self.stack.copper[layer];
        let high = far * PART_HEIGHT;
        let z = if is_back {
            copper.bottom - high
        } else {
            copper.top + high
        };
        // Across the way from pad to pad.
        let across = |own: Window| match (from.x - to.x).abs() > (from.y - to.y).abs() {
            true => own.height(),
            false => own.width(),
        };
        let width = across(a).min(across(b));
        let strip = Strip { from, to, width, z };
        (far > 1e-3).then(|| Copper::Strip(strip, self.mirror(z, None)))
    }

    /// The network with an end, to ask for the ways of several pads. `None` when
    /// the goal is not on this copper.
    pub fn to(&self, goal: Goal, from: &[usize]) -> Option<Network<'_, 'a>> {
        let end = match goal {
            Goal::Plane => self.plane?,
            Goal::Pads(pads) => pads.iter().find_map(|pad| self.nodes.get(pad)).copied()?,
        };
        let mut kept: BTreeSet<usize> = BTreeSet::from([end]);
        kept.extend(from.iter().filter_map(|pad| self.nodes.get(pad)));
        let live = self.live(&kept);
        let mut places: BTreeMap<usize, usize> = BTreeMap::new();
        for node in live
            .iter()
            .flat_map(|own| self.pieces[*own].ends)
            .chain(kept)
        {
            let next = places.len();
            places.entry(node).or_insert(next);
        }
        let ends: Vec<[usize; 2]> = live
            .iter()
            .map(|own| self.pieces[*own].ends.map(|node| places[&node]))
            .collect();
        let mutual =
            |a: usize, b: usize| mutual(&self.pieces[live[a]].copper, &self.pieces[live[b]].copper);
        let is_square = |own: usize| self.pieces[live[own]].kind == Kind::Pour;
        let circuit = Circuit::new(places.len(), &ends, places[&end], is_square, mutual);
        Some(Network {
            ways: self,
            circuit,
            live,
            places,
        })
    }

    /// The pieces that can carry a current between the nodes: no dead ends.
    fn live(&self, kept: &BTreeSet<usize>) -> Vec<usize> {
        let mut degree = vec![0_usize; self.count];
        for node in self.pieces.iter().flat_map(|own| own.ends) {
            degree[node] += 1;
        }
        let mut live: Vec<usize> = (0..self.pieces.len()).collect();
        loop {
            let before = live.len();
            live.retain(|own| {
                let ends = self.pieces[*own].ends;
                let is_dead = ends
                    .iter()
                    .any(|node| degree[*node] == 1 && !kept.contains(node));
                if is_dead {
                    ends.iter().for_each(|node| degree[*node] -= 1);
                }
                !is_dead
            });
            if live.len() == before {
                return live;
            }
        }
    }

    /// Whether a plane lies under a place.
    fn is_covered(&self, at: Point, layer: usize) -> bool {
        let own = self.pours.iter().filter(|(own, _)| *own == layer);
        let mut own = own.map(|(_, index)| &self.board.shapes[*index].occupied);
        own.any(|outline| contains(outline, at))
    }
}

/// [`Ways`] to one goal.
pub struct Network<'w, 'a> {
    ways: &'w Ways<'a>,
    circuit: Circuit,
    live: Vec<usize>,
    places: BTreeMap<usize, usize>,
}

impl Network<'_, '_> {
    /// From a pad to the goal. `None` when no copper in the window leads there.
    pub fn from(&self, pad: usize) -> Option<Way> {
        let node = self.ways.nodes.get(&pad)?;
        let spread = self.circuit.spread(*self.places.get(node)?)?;
        let mut own = Way {
            nh: spread.nh,
            tracks: 0.0,
            vias: 0.0,
            pours: 0.0,
            parts: 0.0,
            into_plane: Vec::new(),
            through: Vec::new(),
            uncovered: 0.0,
        };
        let mut through: BTreeMap<usize, f64> = BTreeMap::new();
        for ((piece, amps), part) in self.live.iter().zip(&spread.amps).zip(&spread.parts) {
            let piece = &self.ways.pieces[*piece];
            if let Copper::Strip(strip, mirror) = &piece.copper {
                let middle = Point::new(
                    (strip.from.x + strip.to.x) / 2.0,
                    (strip.from.y + strip.to.y) / 2.0,
                );
                let is_covered = mirror.is_some_and(|own| self.ways.is_covered(middle, own.layer));
                if !is_covered && spread.nh > 0.0 {
                    own.uncovered += part / spread.nh;
                }
            }
            match piece.kind {
                Kind::Track => own.tracks += part,
                Kind::Pour => own.pours += part,
                Kind::Via(at) => {
                    own.vias += part;
                    // A hole through two planes can also bring some of it back.
                    let into = match self.ways.plane {
                        Some(plane) if piece.ends[1] == plane => *amps,
                        Some(plane) if piece.ends[0] == plane => -amps,
                        _ => continue,
                    };
                    match own.into_plane.iter_mut().find(|own| own.0 == at) {
                        Some(known) => known.1 += into,
                        None => own.into_plane.push((at, into)),
                    }
                }
                Kind::Part(bridge) => {
                    own.parts += part;
                    *through.entry(bridge).or_default() += amps.abs();
                }
            }
        }
        let mut parts: BTreeMap<&String, f64> = BTreeMap::new();
        for (bridge, share) in through {
            *parts.entry(&self.ways.bridges[bridge]).or_default() += share;
        }
        own.through = parts.into_iter().map(|(a, b)| (a.clone(), b)).collect();
        own.through.sort_by(|a, b| b.1.total_cmp(&a.1));
        own.into_plane.sort_by(|a, b| b.1.total_cmp(&a.1));
        Some(own)
    }
}

/// What two pieces have in common, with their images in the plane that both
/// face. A plane between them parts them. Along the plane an image carries the
/// current back, and across it the same way.
fn mutual(a: &Copper, b: &Copper) -> f64 {
    match (a, b) {
        (Copper::Strip(one, mirror), Copper::Strip(other, facing)) if mirror == facing => {
            match mirror {
                Some(own) => one.mutual_over(other, own.z),
                None => one.mutual(other),
            }
        }
        (Copper::Tube(one, mirror), Copper::Tube(other, facing)) if mirror == facing => {
            let image = mirror.map_or(0.0, |own| {
                one.mutual(&Tube {
                    bottom: 2.0 * own.z - other.top,
                    top: 2.0 * own.z - other.bottom,
                    ..*other
                })
            });
            one.mutual(other) + image
        }
        // The same piece: two lumps have nothing in common.
        (Copper::Lump(nh), Copper::Lump(_)) if std::ptr::eq(a, b) => *nh,
        _ => 0.0,
    }
}

/// The pours that are the planes, each with its layer.
fn plane_pours(board: &BoardGeometry, stack: &Stack, area: &WayArea) -> Vec<(usize, usize)> {
    let mut own = Vec::new();
    for layer in area.planes {
        let name = &stack.copper[*layer].name;
        let shapes = board.shapes.iter().enumerate();
        let pours = shapes.filter(|(_, own)| {
            own.is_area_of_net() && own.layer == *name && own.net.as_ref() == area.nets.first()
        });
        let pours: Vec<(usize, f64)> = pours
            .map(|(index, own)| (index, outline_area(&own.occupied).abs()))
            .collect();
        let largest = pours.iter().map(|own| own.1).fold(0.0, f64::max);
        let large = pours
            .into_iter()
            .filter(|own| own.1 >= largest * PLANE_SHARE);
        own.extend(large.map(|(index, _)| (*layer, index)));
    }
    own
}

/// The lines between the squares: small ones close to the pads, where the current
/// is dense, and larger ones farther away.
fn square_lines(
    board: &BoardGeometry,
    stack: &Stack,
    area: &WayArea,
    whole: &[usize],
) -> [Vec<f64>; 2] {
    let (window, close) = (area.window, area.close.grown(CLOSE_MM));
    let shapes = board.shapes.iter().enumerate();
    let pours = shapes.filter(|(index, own)| {
        !matches!(own.source, Source::Track | Source::Pad | Source::Via)
            && is_copper(own)
            && own.net.as_ref().is_some_and(|net| area.nets.contains(net))
            && !whole.contains(index)
            && board.shape_meets(*index, window)
    });
    let pours = BoardGeometry {
        shapes: pours.map(|(_, own)| own.clone()).collect(),
        ..BoardGeometry::default()
    };
    // The squares with copper, on all layers.
    let filled = |[x, y]: [&[f64]; 2]| {
        let mut count = 0.0;
        for layer in &stack.copper {
            let each = |_, _, _, share: f64| count += share;
            cover(&pours, &layer.name, [x, y], 2, |_| true, each);
        }
        count
    };
    let side = (close.width() * close.height()).sqrt() / 30.0;
    let x = even(close.x_min, close.x_max, side);
    let y = even(close.y_min, close.y_max, side);
    let mut fine = side * (filled([&x, &y]) / CLOSE_SQUARES).sqrt();
    loop {
        fine = fine.max(LEAST_SQUARE_MM);
        let along = |ends: [f64; 2], close: (f64, f64)| {
            let sizes = Sizes {
                fine,
                coarse: f64::INFINITY,
                growth: GROWTH,
                features: vec![close],
            };
            lines(&ends, &sizes, 0.0)
        };
        let x = along([window.x_min, window.x_max], (close.x_min, close.x_max));
        let y = along([window.y_min, window.y_max], (close.y_min, close.y_max));
        let count = filled([&x, &y]);
        if count <= SQUARES {
            return [x, y];
        }
        fine *= (count / SQUARES).sqrt().max(1.1);
    }
}

/// Nodes that are one.
#[derive(Clone)]
struct Same(Vec<usize>);

impl Same {
    fn new(count: usize) -> Self {
        Self((0..count).collect())
    }

    fn of(&mut self, node: usize) -> usize {
        let mut own = node;
        while self.0[own] != own {
            self.0[own] = self.0[self.0[own]];
            own = self.0[own];
        }
        own
    }

    fn join(&mut self, [a, b]: [usize; 2]) {
        let (a, b) = (self.of(a), self.of(b));
        self.0[a] = b;
    }
}

#[cfg(test)]
mod tests;

//! What a direct current does in the wires of a net, and the copper that carries
//! none.

use std::collections::BTreeSet;

use super::super::{FlowAnswer, Terminal};
use super::network::Network;
use super::{BoardGeometry, Form, Piece, Point, Way, Wires};
use crate::geometry::{stadium, Shape, Source};

/// A wire with less than this share of the current carries nothing.
const NOTHING: f64 = 1e-5;

/// The current in each wire.
pub struct Carried<'w, 'a> {
    wires: &'w Wires<'a>,
    /// From the first end to the second, or the other way below 0.
    amps: Vec<f64>,
    whole: f64,
    /// At each terminal that takes a current.
    volts: Vec<f64>,
    /// The nodes in the middle of the pads at the ends.
    ends: BTreeSet<usize>,
}

/// The track that is the longest for its width.
#[derive(Debug, Clone, PartialEq)]
pub struct Narrow {
    pub layer: usize,
    pub from: Point,
    pub to: Point,
    pub width: f64,
    pub mm: f64,
}

impl<'a> Wires<'a> {
    /// What goes from the first terminal to the others. `None` when no copper
    /// joins them.
    pub fn carried<'w>(&'w self, from: &Terminal, to: &[Terminal]) -> Option<Carried<'w, 'a>> {
        // All pads of the source are one node, as in a `Flow`.
        let ground = self.nodes;
        let sources: BTreeSet<usize> = self.pads(&from.shapes).iter().map(|own| own.0).collect();
        if sources.is_empty() {
            return None;
        }
        let node = |own: usize| if sources.contains(&own) { ground } else { own };
        let wires = self.wires.iter();
        let wires = wires.map(|own| (own.ends.map(node), own.siemens));
        // Of several pads with one number some can be without copper.
        let joined: BTreeSet<usize> = sources
            .iter()
            .flat_map(|own| self.reached(*own, &[]))
            .collect();
        let sinks: Vec<Vec<(usize, f64)>> = to
            .iter()
            .map(|sink| {
                let mut pads = self.pads(&sink.shapes);
                pads.retain(|(pad, _)| joined.contains(pad));
                let whole: f64 = pads.iter().map(|(_, area)| area).sum();
                let own = pads.into_iter();
                own.map(|(pad, area)| (node(pad), area / whole)).collect()
            })
            .collect();
        if sinks.iter().any(Vec::is_empty) {
            return None;
        }
        let into: Vec<(usize, f64)> = sinks
            .iter()
            .zip(to)
            .flat_map(|(own, sink)| own.iter().map(|(pad, share)| (*pad, share * sink.amps)))
            .collect();
        let volts = Network::new(self.nodes + 1, wires).volts(ground, &into)?;
        let at = |own: usize| volts[node(own)];
        let wires = self.wires.iter();
        let amps = wires.map(|own| (at(own.ends[0]) - at(own.ends[1])) * own.siemens);
        let means = sinks.iter().map(|own| {
            let shares = own.iter().map(|(pad, share)| volts[*pad] * share);
            shares.sum()
        });
        let mut ends = sources.clone();
        ends.extend(into.iter().map(|(pad, _)| *pad));
        Some(Carried {
            wires: self,
            amps: amps.collect(),
            whole: to.iter().map(|own| own.amps).sum(),
            volts: means.collect(),
            ends,
        })
    }

    /// The part of a track between two places on it.
    pub(super) fn track_of(&self, piece: &Piece<'a>, from: f64, to: f64) -> Vec<Shape> {
        let Form::Track { line, radius } = &piece.form else {
            return Vec::new();
        };
        let points = line.part(from, to);
        let pieces = points.windows(2).map(|pair| {
            let own = stadium(pair[0], pair[1], radius * 2.0);
            piece.shape.with_outlines(own.clone(), own)
        });
        pieces.collect()
    }
}

impl Carried<'_, '_> {
    fn is_live(&self, wire: usize) -> bool {
        self.amps[wire].abs() > self.whole * NOTHING
    }

    /// Whether some of it goes through a pour, where a square can be larger than
    /// a neck.
    pub fn is_in_pour(&self) -> bool {
        let wires = self.wires.wires.iter().enumerate();
        let mut live = wires.filter(|(index, _)| self.is_live(*index));
        live.any(|(_, wire)| match wire.way {
            Way::Inside { piece, .. } => matches!(self.wires.pieces[piece].form, Form::Pour),
            _ => false,
        })
    }

    /// About the same as [`super::super::Flow::answer`], without the places that get warm.
    pub fn answer(&self, to: &[Terminal]) -> FlowAnswer {
        let drops = self.volts.iter().zip(to);
        let mut own = FlowAnswer {
            volts: self.volts.clone(),
            watts: drops.map(|(volts, sink)| volts * sink.amps).sum(),
            spots: Vec::new(),
            densest: None,
            hole: None,
            holes: 0,
        };
        let mut holes: Vec<(Point, f64)> = Vec::new();
        for (index, wire) in self.wires.wires.iter().enumerate() {
            let amps = self.amps[index].abs();
            if !self.is_live(index) {
                continue;
            }
            match wire.way {
                Way::Track { piece, from, to } => {
                    let piece = &self.wires.pieces[piece];
                    let Form::Track { line, radius } = &piece.form else {
                        continue;
                    };
                    let thick = self.wires.stack.copper[piece.layer].thickness();
                    let density = amps / (2.0 * radius * thick);
                    if own.densest.is_none_or(|(_, _, most)| density > most) {
                        let at = line.at((from + to) / 2.0);
                        own.densest = Some((at, piece.layer, density));
                    }
                }
                // The pieces of one wall come one after the other.
                Way::Wall { at, .. } => match holes.last_mut() {
                    Some(last) if last.0 == at => last.1 = last.1.max(amps),
                    _ => holes.push((at, amps)),
                },
                Way::Inside { .. } => {}
            }
        }
        own.holes = holes.len();
        own.hole = holes.into_iter().max_by(|a, b| a.1.total_cmp(&b.1));
        own
    }

    /// The part of a track that carries something, from and to in millimetres
    /// along it.
    fn part(&self, piece: usize) -> Option<(f64, f64)> {
        let wires = self.wires.wires.iter().enumerate();
        let own = wires.filter_map(|(index, wire)| match wire.way {
            Way::Track {
                piece: own,
                from,
                to,
            } if own == piece && self.is_live(index) => Some((from, to)),
            _ => None,
        });
        own.reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
    }

    /// Where a solver has the most to do: the track with the most squares.
    pub fn narrowest(&self) -> Option<Narrow> {
        let pieces = self.wires.pieces.iter().enumerate();
        let own = pieces.filter_map(|(index, piece)| {
            let Form::Track { line, radius } = &piece.form else {
                return None;
            };
            let (from, to) = self.part(index)?;
            Some(Narrow {
                layer: piece.layer,
                from: line.at(from),
                to: line.at(to),
                width: radius * 2.0,
                mm: to - from,
            })
        });
        own.max_by(|a, b| (a.mm / a.width).total_cmp(&(b.mm / b.width)))
    }

    /// A board with only the copper of the net that carries something, and the
    /// terminals on it. A branch that ends nowhere, or at a pad that takes
    /// nothing, has one voltage and changes no answer, but it can take most of
    /// the bricks, and a solver needs the longer for it the longer it is.
    pub fn board(&self, terminals: &[&Terminal]) -> (BoardGeometry, Vec<Terminal>) {
        let wires = &self.wires;
        let mut nodes = self.ends.clone();
        let live = (0..wires.wires.len()).filter(|index| self.is_live(*index));
        let mut pours = BTreeSet::new();
        for wire in live.map(|index| &wires.wires[index]) {
            nodes.extend(wire.ends);
            if let Way::Inside { piece, .. } = wire.way {
                pours.insert(piece);
            }
        }
        let mut shapes = Vec::new();
        // Where each shape is that a terminal can have.
        let mut places = std::collections::BTreeMap::new();
        for (index, piece) in wires.pieces.iter().enumerate() {
            match &piece.form {
                Form::Track { line, .. } => match self.part(index) {
                    Some((from, to)) if from <= 0.0 && to >= line.length() => {
                        shapes.push(piece.shape.clone());
                    }
                    Some((from, to)) => shapes.extend(wires.track_of(piece, from, to)),
                    None => {}
                },
                Form::Pad => {
                    if piece.marks.iter().any(|mark| nodes.contains(&mark.node)) {
                        places.insert(piece.index, shapes.len());
                        shapes.push(piece.shape.clone());
                    }
                }
                Form::Pour if pours.contains(&index) => shapes.push(piece.shape.clone()),
                Form::Pour => {}
            }
        }
        let holes = wires.board.shapes.iter();
        shapes.extend(holes.filter(|own| own.source == Source::Hole).cloned());
        let board = BoardGeometry {
            copper_layers: wires.board.copper_layers.clone(),
            shapes,
            outer_copper_mm: wires.board.outer_copper_mm,
            inner_copper_mm: wires.board.inner_copper_mm,
            ..BoardGeometry::default()
        };
        let own = terminals.iter().map(|terminal| Terminal {
            shapes: terminal
                .shapes
                .iter()
                .filter_map(|index| places.get(index).copied())
                .collect(),
            ..(*terminal).clone()
        });
        (board, own.collect())
    }
}

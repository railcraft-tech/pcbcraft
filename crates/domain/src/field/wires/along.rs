//! A part of a line: the copper between two cuts across it.

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, BinaryHeap};
use std::ops::Range;

use thiserror::Error;

use super::super::Terminal;
use super::{BoardGeometry, Form, Inner, Point, Way, Wires, TOUCH_MM};

/// How far a cut may move to a place where the line is only a track.
const REACH_MM: f64 = 2.0;

#[derive(Debug, Error, Clone, PartialEq)]
pub enum AlongError {
    #[error("along is [a, b] in millimetres from {0}, with a from 0 and b above it")]
    NoPart(String),
    #[error("along begins at {from} mm, and the line ends after {whole:.2} mm")]
    Behind { from: f64, whole: f64 },
    #[error("at {mm} mm from {name} the line cannot be cut: within {REACH_MM} mm there is no track that is the only way between its ends. Take another place")]
    NoCut { mm: f64, name: String },
}

/// A board on which the net has only this part of a line, with all that hangs on
/// it, and all other nets as they are.
#[derive(Debug, Clone)]
pub struct Part {
    pub board: BoardGeometry,
    pub ends: [Terminal; 2],
    /// Where the cuts are, from the middle of the first pad. The ends of the line
    /// are not cut.
    pub along: [f64; 2],
    /// The length of the line.
    pub whole: f64,
}

/// A step on the way: the wire, whether against its direction, and how far from
/// the start it begins.
pub(super) struct Step {
    pub(super) wire: usize,
    pub(super) is_back: bool,
    pub(super) start: f64,
}

/// A track that ends here.
#[derive(Clone, Copy)]
pub(super) struct Cut {
    wire: usize,
    piece: usize,
    /// Along the track.
    mm: f64,
    /// The part of the track after it stays, or else the one before it.
    keeps_after: bool,
    /// From the start of the line.
    from_start: f64,
}

impl Wires<'_> {
    /// The copper between two places on the way from one terminal to another.
    /// `None` when no copper joins them.
    pub fn part(
        &self,
        from: &Terminal,
        to: &Terminal,
        [a, b]: [f64; 2],
    ) -> Option<Result<Part, AlongError>> {
        let (steps, whole) = self.way(from, to)?;
        Some(self.cut_out(from, to, [a, b], &steps, whole))
    }

    /// The shortest way from the middle of a pad to one of another terminal.
    pub(super) fn way(&self, from: &Terminal, to: &Terminal) -> Option<(Vec<Step>, f64)> {
        self.least(from, to, length)
    }

    /// The way on which the wires together have the least of something.
    pub(super) fn least(
        &self,
        from: &Terminal,
        to: &Terminal,
        of: impl Fn(&Way) -> f64,
    ) -> Option<(Vec<Step>, f64)> {
        // A node with a jump is two: this one, and one behind it on the other piece.
        let far_sides: BTreeMap<(usize, usize), usize> = self
            .jumps
            .iter()
            .enumerate()
            .map(|(index, jump)| ((jump.node, jump.piece), self.nodes + index))
            .collect();
        let node_on = |node: usize, way: &Way| match way {
            Way::Track { piece, .. } | Way::Inside { piece, .. } => {
                far_sides.get(&(node, *piece)).copied().unwrap_or(node)
            }
            Way::Wall { .. } => node,
        };
        let count = self.nodes + self.jumps.len();
        let mut near: Vec<Vec<(usize, Option<usize>, f64)>> = vec![Vec::new(); count];
        let mut join = |[one, other]: [usize; 2], wire: Option<usize>, much: f64| {
            near[one].push((other, wire, much));
            near[other].push((one, wire, much));
        };
        for (index, wire) in self.wires.iter().enumerate() {
            let ends = wire.ends.map(|node| node_on(node, &wire.way));
            join(ends, Some(index), of(&wire.way));
        }
        for (index, jump) in self.jumps.iter().enumerate() {
            let way = Way::Inside {
                piece: jump.piece,
                mm: jump.mm,
                inner: Inner::Shared,
            };
            join([jump.node, self.nodes + index], None, of(&way));
        }
        let goals: BTreeSet<usize> = self.pads(&to.shapes).iter().map(|own| own.0).collect();
        let mut far = vec![f64::INFINITY; count];
        // Where the way comes from, and through which wire.
        let mut before: Vec<Option<(usize, Option<usize>)>> = vec![None; count];
        // Millionths, because a heap needs an order.
        let mut open = BinaryHeap::new();
        for (node, _) in self.pads(&from.shapes) {
            far[node] = 0.0;
            open.push(Reverse((0_u64, node)));
        }
        let mut end = None;
        while let Some(Reverse((_, node))) = open.pop() {
            if goals.contains(&node) {
                end = Some(node);
                break;
            }
            for (other, wire, much) in &near[node] {
                let next = far[node] + much;
                if next + 1e-6 < far[*other] {
                    far[*other] = next;
                    before[*other] = Some((node, *wire));
                    open.push(Reverse(((next * 1e6) as u64, *other)));
                }
            }
        }
        let end = end?;
        let mut steps = Vec::new();
        let mut node = end;
        while let Some((last, wire)) = before[node] {
            if let Some(wire) = wire {
                let own = &self.wires[wire];
                steps.push(Step {
                    wire,
                    is_back: node == node_on(own.ends[0], &own.way),
                    start: far[last],
                });
            }
            node = last;
        }
        steps.reverse();
        Some((steps, far[end]))
    }

    fn cut_out(
        &self,
        from: &Terminal,
        to: &Terminal,
        [a, b]: [f64; 2],
        steps: &[Step],
        whole: f64,
    ) -> Result<Part, AlongError> {
        if !(a >= 0.0 && b > a && b.is_finite()) {
            return Err(AlongError::NoPart(from.name.clone()));
        }
        if a >= whole {
            return Err(AlongError::Behind { from: a, whole });
        }
        let no_cut = |mm: f64| AlongError::NoCut {
            mm,
            name: from.name.clone(),
        };
        let first = match a > 0.0 {
            true => Some(self.cut(steps, a, true).ok_or_else(|| no_cut(a))?),
            false => None,
        };
        let last = match b < whole {
            true => Some(self.cut(steps, b, false).ok_or_else(|| no_cut(b))?),
            false => None,
        };
        let along = [
            first.map_or(0.0, |own| own.from_start),
            last.map_or(whole, |own| own.from_start),
        ];
        if along[1] - along[0] < TOUCH_MM {
            return Err(no_cut(a));
        }
        let cuts: Vec<Cut> = [first, last].into_iter().flatten().collect();
        let start = match first {
            Some(cut) => self.beside(&cut),
            None => self.wires[steps[0].wire].ends[usize::from(steps[0].is_back)],
        };
        // Two cuts in one wire have no node between them.
        let is_one = matches!((first, last), (Some(a), Some(b)) if a.wire == b.wire);
        let kept = match is_one {
            true => BTreeSet::new(),
            false => self.reached(start, &cuts),
        };
        let (board, places) = self.with_only(&kept, &cuts);
        let end = |cut: Option<Cut>, pads: &Terminal| match cut {
            Some(cut) => Terminal {
                name: format!("{:.2} mm from {}", cut.from_start, from.name),
                // An arc is several shapes, one after the other.
                shapes: {
                    let own = &places[&self.pieces[cut.piece].index];
                    vec![if cut.keeps_after {
                        own.start
                    } else {
                        own.end - 1
                    }]
                },
                amps: 0.0,
                at: Some(self.place(&cut)),
            },
            None => Terminal {
                shapes: pads
                    .shapes
                    .iter()
                    .filter_map(|own| places.get(own).cloned())
                    .flatten()
                    .collect(),
                ..pads.clone()
            },
        };
        let ends = [end(first, from), end(last, to)];
        Ok(Part {
            board,
            ends,
            along,
            whole,
        })
    }

    /// The nearest place, from `mm` into the part that stays, where a cut takes
    /// the line apart.
    fn cut(&self, steps: &[Step], mm: f64, keeps_rest: bool) -> Option<Cut> {
        let order: Vec<&Step> = match keeps_rest {
            true => steps.iter().collect(),
            false => steps.iter().rev().collect(),
        };
        for step in order {
            let end = step.start + length(&self.wires[step.wire].way);
            let Way::Track { piece, from, to } = self.wires[step.wire].way else {
                continue;
            };
            let at = mm.clamp(step.start, end);
            let is_behind = if keeps_rest {
                end <= mm
            } else {
                step.start >= mm
            };
            if is_behind || end - step.start < TOUCH_MM {
                continue;
            }
            if (at - mm).abs() > REACH_MM {
                return None;
            }
            let along = at - step.start;
            let cut = Cut {
                wire: step.wire,
                piece,
                mm: if step.is_back {
                    to - along
                } else {
                    from + along
                },
                keeps_after: keeps_rest != step.is_back,
                from_start: at,
            };
            let own = self.beside(&cut);
            let [a, b] = self.wires[cut.wire].ends;
            let other = if own == a { b } else { a };
            if !self.reached(own, &[cut]).contains(&other) {
                return Some(cut);
            }
        }
        None
    }

    fn place(&self, cut: &Cut) -> Point {
        match &self.pieces[cut.piece].form {
            Form::Track { line, .. } => line.at(cut.mm),
            _ => unreachable!("only tracks are cut"),
        }
    }

    /// The node of the cut wire on the side that stays.
    fn beside(&self, cut: &Cut) -> usize {
        self.wires[cut.wire].ends[usize::from(cut.keeps_after)]
    }

    /// All nodes that hang together with one, without the wires that are cut.
    pub(super) fn reached(&self, start: usize, cuts: &[Cut]) -> BTreeSet<usize> {
        let mut near: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for (index, wire) in self.wires.iter().enumerate() {
            if wire.siemens > 0.0 && cuts.iter().all(|cut| cut.wire != index) {
                near.entry(wire.ends[0]).or_default().push(wire.ends[1]);
                near.entry(wire.ends[1]).or_default().push(wire.ends[0]);
            }
        }
        let mut own = BTreeSet::from([start]);
        let mut open = vec![start];
        while let Some(node) = open.pop() {
            for other in near.get(&node).into_iter().flatten() {
                if own.insert(*other) {
                    open.push(*other);
                }
            }
        }
        own
    }

    /// The board without the copper of the net that is behind a cut, and where
    /// its shapes are now.
    fn with_only(
        &self,
        kept: &BTreeSet<usize>,
        cuts: &[Cut],
    ) -> (BoardGeometry, BTreeMap<usize, Range<usize>>) {
        let pieces: BTreeMap<usize, usize> = self
            .pieces
            .iter()
            .enumerate()
            .map(|(piece, own)| (own.index, piece))
            .collect();
        let mut board = BoardGeometry {
            copper: Vec::new(),
            pours: Vec::new(),
            areas: Vec::new(),
            prints: Vec::new(),
            shapes: Vec::new(),
            windows: Default::default(),
            footprints: self.board.footprints.clone(),
            copper_layers: self.board.copper_layers.clone(),
            ..*self.board
        };
        let mut places = BTreeMap::new();
        for (index, shape) in self.board.shapes.iter().enumerate() {
            let Some(piece) = pieces.get(&index).copied() else {
                board.shapes.push(shape.clone());
                continue;
            };
            let own = &self.pieces[piece];
            let mut sides = cuts.iter().filter(|cut| cut.piece == piece).peekable();
            if sides.peek().is_some() {
                let Form::Track { line, .. } = &own.form else {
                    continue;
                };
                let (mut from, mut to) = (0.0, line.length());
                for cut in sides {
                    match cut.keeps_after {
                        true => from = cut.mm,
                        false => to = cut.mm,
                    }
                }
                let first = board.shapes.len();
                board.shapes.extend(self.track_of(own, from, to));
                places.insert(index, first..board.shapes.len());
            } else if own.marks.iter().any(|mark| kept.contains(&mark.node)) {
                places.insert(index, board.shapes.len()..board.shapes.len() + 1);
                board.shapes.push(shape.clone());
            }
        }
        (board, places)
    }
}

/// How far a wire goes across the board.
fn length(way: &Way) -> f64 {
    match way {
        Way::Track { from, to, .. } => to - from,
        Way::Inside { mm, .. } => *mm,
        Way::Wall { .. } => 0.0,
    }
}

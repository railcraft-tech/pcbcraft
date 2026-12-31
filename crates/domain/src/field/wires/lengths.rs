//! How far it is along the copper of a net.

use super::super::Terminal;
use super::network::Network;
use super::{Form, Point, Way, Wires, TOUCH_MM};

/// Where the way to something else leaves a line.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Branch {
    /// From there to the end of the line, along the copper.
    pub before_end: f64,
    /// `None` when the line has no track.
    pub at: Option<Point>,
}

/// How long a signal takes, in picoseconds for a millimetre.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pace {
    /// On an outer layer, partly in air.
    pub outer: f64,
    /// Between two planes, and down a via.
    pub inner: f64,
}

impl Wires<'_> {
    /// The picoseconds from one terminal to another on the fastest way, vias and
    /// the copper of the pads included. What hangs on the line counts for nothing.
    /// `None` when no copper joins the two.
    pub fn picoseconds(&self, from: &Terminal, to: &Terminal, pace: Pace) -> Option<f64> {
        let copper = &self.stack.copper;
        let on = |piece: usize| match self.pieces[piece].layer {
            layer if layer == 0 || layer + 1 == copper.len() => pace.outer,
            _ => pace.inner,
        };
        let own = self.least(from, to, |way| match *way {
            Way::Track { piece, from, to } => (to - from) * on(piece),
            Way::Inside { piece, mm, .. } => mm * on(piece),
            Way::Wall { layer, .. } => {
                (copper[layer].bottom - copper[layer + 1].top).max(0.0) * pace.inner
            }
        });
        own.map(|(_, picoseconds)| picoseconds)
    }

    /// Where the way to a third terminal leaves the line from one to another.
    /// `None` when no copper joins them.
    pub fn branch(&self, from: &Terminal, to: &Terminal, other: &Terminal) -> Option<Branch> {
        let (steps, whole) = self.way(from, to)?;
        let (_, behind) = self.way(to, other)?;
        let (_, past) = self.way(from, other)?;
        let before_end = ((whole + behind - past) / 2.0).clamp(0.0, whole);
        let place = whole - before_end;
        let mut nearest: Option<(f64, Point)> = None;
        for step in &steps {
            let Way::Track { piece, from, to } = self.wires[step.wire].way else {
                continue;
            };
            let Form::Track { line, .. } = &self.pieces[piece].form else {
                continue;
            };
            let mm = (place - step.start).clamp(0.0, to - from);
            let off = (place - step.start - mm).abs();
            if nearest.is_none_or(|(least, _)| off < least) {
                let at = line.at(if step.is_back { to - mm } else { from + mm });
                nearest = Some((off, at));
            }
        }
        Some(Branch {
            before_end,
            at: nearest.map(|(_, at)| at),
        })
    }

    /// How many millimetres of track lie between a pad and the places where its
    /// current goes on. An end is a pad or a via and what still comes behind it.
    /// Ways side by side count as their inductances do, two equal ones as half of
    /// one. The wide copper of a pad counts for nothing. `links` are ways that
    /// are no track, such as through a pour. All are shapes of the board.
    pub fn millimetres(
        &self,
        from: usize,
        links: &[([usize; 2], f64)],
        ends: &[(usize, f64)],
    ) -> Option<f64> {
        let behind = self.nodes;
        let share = |mm: f64| 1.0 / mm.max(TOUCH_MM);
        let wires = self.wires.iter().map(|wire| match wire.way {
            Way::Track { from, to, .. } => (wire.ends, share(to - from)),
            Way::Wall { .. } | Way::Inside { .. } => (wire.ends, share(0.0)),
        });
        let links = links.iter().filter_map(|([one, other], mm)| {
            Some(([self.middle(*one)?, self.middle(*other)?], share(*mm)))
        });
        let ends = ends
            .iter()
            .filter_map(|(shape, mm)| Some(([self.middle(*shape)?, behind], share(*mm))));
        let start = self.middle(from)?;
        let network = Network::new(self.nodes + 1, wires.chain(links).chain(ends));
        Some(network.volts(behind, &[(start, 1.0)])?[start])
    }

    /// The node in the middle of a pad or a via.
    pub(super) fn middle(&self, shape: usize) -> Option<usize> {
        let own = self.pieces.iter().find(|piece| piece.index == shape)?;
        matches!(own.form, Form::Pad).then(|| own.marks[0].node)
    }
}

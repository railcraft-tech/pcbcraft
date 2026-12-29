//! Where a signal goes into a net: between the pad and the plane under it, or
//! where the plane begins when it has a hole there.

use std::collections::BTreeSet;

use crate::geometry::{
    closest_on_segment, contains, filled_separation, middle_line, outline_window, segment_distance,
    window_gap, BoardGeometry, Point, Shape, Source, Window,
};

use super::copper::is_copper;
use super::waves::WaveError;
use super::{cover, Barrel, Stack, Terminal, LINES};

/// How far from a pad a port can be, along the copper of its net.
const REACH_MM: f64 = 3.0;
/// Between the places to try on a track.
const STEP_MM: f64 = 0.1;
const TOUCH: f64 = 1e-6;
/// How much of the copper under a port has to be there. A corner may be missing.
const WHOLE: f64 = 0.95;
/// Less than this between the two is not in the way.
const TRACE: f64 = 0.02;

/// One end of the signal.
#[derive(Debug, Clone, PartialEq)]
pub struct Port {
    pub layer: usize,
    pub plane: usize,
    pub plane_net: String,
    pub window: Window,
    /// How far it is from the pad, along the net.
    pub away: f64,
}

/// A piece of copper that the walk has come to.
struct Stop {
    shape: usize,
    at: Point,
    far: f64,
}

struct Walk<'a> {
    board: &'a BoardGeometry,
    stack: &'a Stack,
    net: &'a str,
    /// A side of the port at most.
    side: f64,
}

impl Port {
    /// `side` is how large it is at most.
    pub fn new(
        board: &BoardGeometry,
        stack: &Stack,
        net: &str,
        end: &Terminal,
        side: f64,
    ) -> Result<Self, WaveError> {
        let walk = Walk {
            board,
            stack,
            net,
            side,
        };
        if end.at.is_some() {
            let found = walk.from(end);
            return found.ok_or_else(|| WaveError::NoPlane(end.name.clone()));
        }
        let on_pads = end.shapes.iter().filter_map(|index| {
            let shape = &board.shapes[*index];
            Some((stack.layer(&shape.layer)?, outline_window(&shape.occupied)))
        });
        let on_pads: Vec<_> = on_pads.collect();
        if on_pads.is_empty() {
            return Err(WaveError::NoPad(end.name.clone()));
        }
        let mut found: Option<(f64, Self)> = None;
        for (layer, pad) in on_pads {
            let sides = [pad.width().min(side), pad.height().min(side)];
            if let Some((height, own)) = walk.port(layer, pad.center(), sides, 0.0) {
                if found.as_ref().is_none_or(|(least, _)| height < *least) {
                    found = Some((height, own));
                }
            }
        }
        let found = found.map(|(_, own)| own);
        let found = found.or_else(|| walk.from(end));
        found.ok_or_else(|| WaveError::NoPlane(end.name.clone()))
    }
}

impl Walk<'_> {
    /// A port at a place, and how high it is.
    fn port(
        &self,
        layer: usize,
        at: Point,
        [width, height]: [f64; 2],
        away: f64,
    ) -> Option<(f64, Port)> {
        let window = Window {
            x_min: at.x - width / 2.0,
            x_max: at.x + width / 2.0,
            y_min: at.y - height / 2.0,
            y_max: at.y + height / 2.0,
        };
        // The return current goes on from it to all sides.
        let under = window.grown(self.side / 2.0);
        let over = self.plane((0..layer).rev(), under);
        let under = self.plane(layer + 1..self.stack.copper.len(), under);
        let tall =
            |plane: usize| (self.stack.copper[plane].top - self.stack.copper[layer].top).abs();
        let both = [over, under].into_iter().flatten();
        let own = both.min_by(|a, b| tall(a.0).total_cmp(&tall(b.0)));
        own.map(|(plane, plane_net)| {
            let own = Port {
                layer,
                plane,
                plane_net,
                window,
                away,
            };
            (tall(plane), own)
        })
    }

    /// The first layer that has copper there, when it is whole.
    fn plane(
        &self,
        layers: impl Iterator<Item = usize>,
        window: Window,
    ) -> Option<(usize, String)> {
        let (x, y) = ([window.x_min, window.x_max], [window.y_min, window.y_max]);
        for layer in layers {
            let name = &self.stack.copper[layer].name;
            let (mut most, mut all) = ((0.0, None), 0.0);
            cover(
                self.board,
                name,
                [&x, &y],
                LINES,
                |_| true,
                |_, _, net, share| {
                    all += share;
                    if share > most.0 {
                        most = (share, net);
                    }
                },
            );
            if all < TRACE {
                continue;
            }
            let net = most.1.filter(|net| *net != self.net && most.0 >= WHOLE);
            return net.map(|net| (layer, net.to_string()));
        }
        None
    }

    /// The nearest place on a track, along the copper of the net.
    fn from(&self, end: &Terminal) -> Option<Port> {
        let pads = &end.shapes;
        let start = outline_window(&self.board.shapes[pads[0]].occupied);
        let near = start.grown(REACH_MM);
        let own = self.board.shapes.iter().enumerate();
        let own = own.filter(|(index, shape)| {
            is_copper(shape)
                && shape.net.as_deref() == Some(self.net)
                && self.stack.layer(&shape.layer).is_some()
                && self.board.shape_meets(*index, near)
        });
        let own: Vec<usize> = own.map(|(index, _)| index).collect();
        let barrels: Vec<Point> = Barrel::all(self.board)
            .into_iter()
            .filter(|own| own.net.as_deref() == Some(self.net))
            .map(|own| own.at)
            .collect();
        let mut open: Vec<Stop> = pads
            .iter()
            .map(|shape| Stop {
                shape: *shape,
                at: end.at.unwrap_or_else(|| {
                    outline_window(&self.board.shapes[*shape].occupied).center()
                }),
                far: 0.0,
            })
            .collect();
        let mut seen = BTreeSet::new();
        let mut best: Option<Port> = None;
        loop {
            let next = (0..open.len()).min_by(|a, b| open[*a].far.total_cmp(&open[*b].far))?;
            let stop = open.swap_remove(next);
            let is_later = |best: &Port| best.away <= stop.far;
            if best.as_ref().is_some_and(is_later) {
                return best;
            }
            if seen.insert(stop.shape) {
                self.along(&stop, &mut best);
                let next = own.iter().filter(|own| !seen.contains(own));
                open.extend(next.filter_map(|own| self.next(&stop, *own, &barrels)));
            }
            if open.is_empty() {
                return best;
            }
        }
    }

    /// The first good place on a track, to either side of where it is entered.
    fn along(&self, stop: &Stop, best: &mut Option<Port>) {
        let shape = &self.board.shapes[stop.shape];
        let line = middle_line(&shape.occupied).filter(|_| shape.source == Source::Track);
        let (Some((from, to)), Some(layer)) = (line, self.stack.layer(&shape.layer)) else {
            return;
        };
        for end in [from, to] {
            let length = (end.x - stop.at.x).hypot(end.y - stop.at.y);
            let count = (length / STEP_MM).ceil();
            for step in 0..=count as usize {
                let share = step as f64 / count.max(1.0);
                let far = stop.far + length * share;
                if far > REACH_MM || best.as_ref().is_some_and(|best| best.away <= far) {
                    break;
                }
                let at = Point::new(
                    stop.at.x + (end.x - stop.at.x) * share,
                    stop.at.y + (end.y - stop.at.y) * share,
                );
                if let Some((_, own)) = self.port(layer, at, [self.side; 2], far) {
                    *best = Some(own);
                    break;
                }
            }
        }
    }

    /// Where another piece of copper touches this one.
    fn next(&self, stop: &Stop, other: usize, barrels: &[Point]) -> Option<Stop> {
        let (a, b) = (&self.board.shapes[stop.shape], &self.board.shapes[other]);
        let at = if a.layer == b.layer {
            self.contact(stop, a, b)?
        } else {
            let mut both = barrels.iter();
            *both.find(|at| contains(&a.occupied, **at) && contains(&b.occupied, **at))?
        };
        let far = stop.far + (at.x - stop.at.x).hypot(at.y - stop.at.y);
        (far <= REACH_MM).then_some(Stop {
            shape: other,
            at,
            far,
        })
    }

    fn contact(&self, stop: &Stop, a: &Shape, b: &Shape) -> Option<Point> {
        let gap = window_gap(outline_window(&a.occupied), outline_window(&b.occupied));
        if gap > TOUCH {
            return None;
        }
        let touch = filled_separation(&a.occupied, &b.occupied);
        if touch.distance > TOUCH {
            return None;
        }
        let line = |shape: &Shape| {
            let line = middle_line(&shape.occupied);
            line.filter(|_| shape.source == Source::Track)
        };
        // On the middle of the track that comes next.
        Some(match (line(a), line(b)) {
            (Some(a), Some(b)) => {
                let at = segment_distance(a.0, a.1, b.0, b.1).1;
                closest_on_segment(at, b.0, b.1)
            }
            (None, Some(b)) => closest_on_segment(stop.at, b.0, b.1),
            (_, None) => match b.source {
                Source::Pad | Source::Via => outline_window(&b.occupied).center(),
                _ => touch.at,
            },
        })
    }
}

#[cfg(test)]
mod tests {
    use super::super::copper::tests::{board, shape};
    use super::*;
    use crate::geometry::{rectangle, stadium, BoardFacts, Outline};

    /// A pad with a hole on a track to the right, and a plane that begins at
    /// `from`.
    fn parts(from: f64) -> (BoardGeometry, Stack) {
        let at = Point::new(0.0, 0.0);
        let ring = |layer| {
            let own = Outline::Circle {
                center: at,
                radius: 0.4,
            };
            shape(Source::Pad, layer, "A", own)
        };
        let turn = Point::new(0.0, 1.0);
        let track = |from, to| shape(Source::Track, "F.Cu", "A", stadium(from, to, 0.2));
        let plane = rectangle(Point::new(from + 5.0, 0.0), 10.0, 16.0);
        let own = board(
            &["F.Cu", "B.Cu"],
            vec![
                ring("F.Cu"),
                ring("B.Cu"),
                track(at, turn),
                track(turn, Point::new(6.0, 1.0)),
                shape(Source::Zone, "B.Cu", "GND", plane),
            ],
        );
        let stack = Stack::of(&own, &BoardFacts::default()).unwrap();
        (own, stack)
    }

    fn port(from: f64) -> Result<Port, WaveError> {
        let (board, stack) = parts(from);
        let end = Terminal {
            name: "J1.1".into(),
            shapes: vec![0, 1],
            amps: 0.0,
            at: None,
        };
        Port::new(&board, &stack, "A", &end, 0.2)
    }

    #[test]
    fn a_port_goes_along_the_track_to_where_the_plane_begins() {
        let own = port(1.0).unwrap();
        assert_eq!((own.layer, own.plane, &*own.plane_net), (0, 1, "GND"));
        let at = own.window.center();
        // The plane goes on for half a port around it.
        assert!((1.15..1.35).contains(&at.x), "{own:?}");
        assert!((at.y - 1.0).abs() < 1e-6, "{own:?}");
        assert!((own.away - 1.0 - at.x).abs() < 1e-6, "{own:?}");
    }

    #[test]
    fn a_port_does_not_go_far() {
        let err = port(3.0).unwrap_err().to_string();
        assert!(err.contains("no plane"), "{err}");
    }
}

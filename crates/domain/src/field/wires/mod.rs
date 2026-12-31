//! The copper of one net as wires: its tracks between the places where other
//! copper touches them, the walls of its holes, and its pours as a coarse net of
//! squares. Without a solver it says which copper carries a current, about how
//! much is lost on the way, and which way a line takes. The bricks of
//! [`super::Flow`] say it exactly. Necks and thermal spokes of a pour can be
//! smaller than a square, so there it is only roughly right.

mod along;
mod carried;
mod lengths;
mod network;
mod strands;

use std::collections::BTreeMap;

use crate::geometry::{
    centre_line, contains, filled_separation, outline_area, outline_window, segment_distance,
    window_gap, BoardGeometry, Outline, Point, Shape, Source, Window,
};

use super::copper::{merged, spans};
use super::plate::{cell, even, wall, COPPER_SIEMENS};
use super::{cover, is_copper, Barrel, Stack, LINES};

pub use along::{AlongError, Part};
pub use carried::{Carried, Narrow};
pub use lengths::{Branch, Pace};
pub(super) use strands::{Form as StrandForm, Strand};

/// Copper that is this close touches, and a wire is not shorter.
const TOUCH_MM: f64 = 1e-3;
/// About so many squares for all pours of the net.
const SQUARES: f64 = 10_000.0;
/// Smaller squares are not worth it.
const LEAST_SQUARE_MM: f64 = 0.2;

pub struct Wires<'a> {
    board: &'a BoardGeometry,
    stack: &'a Stack,
    pieces: Vec<Piece<'a>>,
    nodes: usize,
    wires: Vec<Wire>,
    jumps: Vec<Jump>,
}

/// Two tracks that touch with their sides, for example where a line turns in a
/// narrow bow. One node stands for both places, which is right for a current and
/// too short for a length.
struct Jump {
    node: usize,
    /// The piece on the far side of it.
    piece: usize,
    /// From one middle line to the other.
    mm: f64,
}

/// One shape of the net.
struct Piece<'a> {
    /// Its place in [`BoardGeometry::shapes`].
    index: usize,
    shape: &'a Shape,
    layer: usize,
    window: Window,
    form: Form,
    /// Where something touches it, or where it ends.
    marks: Vec<Mark>,
}

enum Form {
    Track {
        line: Line,
        radius: f64,
    },
    /// A pad or a via. The first of its marks is in its middle.
    Pad,
    /// A pour, or copper of any other form.
    Pour,
}

#[derive(Clone, Copy)]
struct Mark {
    at: Point,
    /// On a track, from its start.
    mm: f64,
    /// How far around it the other copper touches.
    reach: f64,
    node: usize,
}

struct Wire {
    ends: [usize; 2],
    siemens: f64,
    way: Way,
}

#[derive(Clone, Copy, PartialEq)]
enum Way {
    /// Along the middle of a track, from the first node to the second.
    Track { piece: usize, from: f64, to: f64 },
    /// Through the insulation below a layer, on the wall of the hole at a place.
    Wall {
        at: Point,
        layer: usize,
        diameter: f64,
    },
    /// Inside of a pad or a pour.
    Inside { piece: usize, mm: f64, inner: Inner },
}

/// What a pad or a pour has at a place.
#[derive(Clone, Copy, PartialEq)]
enum Inner {
    /// From the middle of a pad to where something of a width touches it.
    Pad { to: Point, width: f64 },
    /// From the middle of a square to that of the next one.
    /// The width is that of the copper, a share of the square.
    Square {
        from: Point,
        to: Point,
        width: f64,
        share: f64,
    },
    /// From something that touches it to the middle of a square. The square
    /// stands for a round contact that is so many times wider.
    Contact { times: f64 },
    /// One place in two pours, or in two tracks that touch.
    Shared,
    /// Between two things that touch it, when the squares lose the copper there.
    Neck { from: Point, to: Point },
}

/// Only a part of a board, for a question about what is close to a place.
#[derive(Debug, Clone, Copy)]
pub(super) struct Within<'b> {
    pub window: Window,
    /// Between the squares of pours, along x and along y.
    pub lines: [&'b [f64]; 2],
    /// Pours that are one piece, like a pad.
    pub whole: &'b [usize],
}

/// The middle line of a track.
struct Line {
    points: Vec<Point>,
    /// How far each of them is from the first.
    mm: Vec<f64>,
}

impl Line {
    fn new(points: Vec<Point>) -> Self {
        let mut mm = vec![0.0];
        for pair in points.windows(2) {
            mm.push(mm[mm.len() - 1] + away(pair[0], pair[1]));
        }
        Self { points, mm }
    }

    fn length(&self) -> f64 {
        self.mm[self.mm.len() - 1]
    }

    fn at(&self, mm: f64) -> Point {
        let next = self.mm.partition_point(|own| *own < mm);
        let next = next.clamp(1, self.mm.len() - 1);
        let (from, to) = (self.points[next - 1], self.points[next]);
        let (start, end) = (self.mm[next - 1], self.mm[next]);
        let share = match end > start {
            true => ((mm - start) / (end - start)).clamp(0.0, 1.0),
            false => 0.0,
        };
        Point::new(
            from.x + (to.x - from.x) * share,
            from.y + (to.y - from.y) * share,
        )
    }

    /// The place on it that is nearest to a point, and how far away that is.
    fn nearest(&self, to: Point) -> (f64, f64) {
        let mut best = (0.0, f64::INFINITY);
        for (pair, mm) in self.points.windows(2).zip(&self.mm) {
            let (a, b) = (pair[0], pair[1]);
            let along = Point::new(b.x - a.x, b.y - a.y);
            let square = along.x * along.x + along.y * along.y;
            let share = match square > 0.0 {
                true => ((to.x - a.x) * along.x + (to.y - a.y) * along.y) / square,
                false => 0.0,
            };
            let share = share.clamp(0.0, 1.0);
            let at = Point::new(a.x + along.x * share, a.y + along.y * share);
            if away(at, to) < best.1 {
                best = (mm + square.sqrt() * share, away(at, to));
            }
        }
        best
    }

    /// The parts of it that lie in an outline.
    fn inside(&self, outline: &Outline) -> Vec<(f64, f64)> {
        let mut own = Vec::new();
        for (pair, mm) in self.points.windows(2).zip(&self.mm) {
            let length = away(pair[0], pair[1]);
            if length < TOUCH_MM {
                continue;
            }
            let along = Point::new(
                (pair[1].x - pair[0].x) / length,
                (pair[1].y - pair[0].y) / length,
            );
            let found = spans(outline, pair[0], along, length).into_iter();
            own.extend(found.map(|(from, to)| (mm + from, mm + to)));
        }
        merged(own)
    }

    /// The part of it between two places.
    fn part(&self, from: f64, to: f64) -> Vec<Point> {
        let mut own = vec![self.at(from)];
        let between = self.points.iter().zip(&self.mm);
        let between = between.filter(|(_, mm)| from < **mm && **mm < to);
        own.extend(between.map(|(point, _)| *point));
        own.push(self.at(to));
        own
    }
}

fn away(a: Point, b: Point) -> f64 {
    (a.x - b.x).hypot(a.y - b.y)
}

/// How wide the copper of a pad is, or of a via.
fn narrow_side(window: Window) -> f64 {
    window.width().min(window.height()).max(TOUCH_MM)
}

impl<'a> Wires<'a> {
    pub fn new(board: &'a BoardGeometry, stack: &'a Stack, net: &str) -> Self {
        Self::within(board, stack, net, None)
    }

    pub(super) fn within(
        board: &'a BoardGeometry,
        stack: &'a Stack,
        net: &str,
        within: Option<Within>,
    ) -> Self {
        let is_near =
            |window: Window| within.is_none_or(|own| window_gap(own.window, window) <= 0.0);
        let mut own = Self {
            board,
            stack,
            pieces: Vec::new(),
            nodes: 0,
            wires: Vec::new(),
            jumps: Vec::new(),
        };
        for (index, shape) in board.shapes.iter().enumerate() {
            let layer = stack.layer(&shape.layer);
            let is_own = is_copper(shape) && shape.net.as_deref() == Some(net);
            if let Some(layer) =
                layer.filter(|_| is_own && is_near(board.shape_window(index).occupied))
            {
                let is_whole = within.is_some_and(|own| own.whole.contains(&index));
                own.add(index, shape, layer, is_whole);
            }
        }
        own.pieces
            .sort_by(|a, b| a.window.x_min.total_cmp(&b.window.x_min));
        for first in 0..own.pieces.len() {
            let end = own.pieces[first].window.x_max + TOUCH_MM;
            for second in first + 1..own.pieces.len() {
                if own.pieces[second].window.x_min > end {
                    break;
                }
                own.join(first, second);
            }
        }
        for barrel in Barrel::all(board) {
            let window = Window::square(barrel.at.x, barrel.at.y, 0.0);
            if barrel.net.as_deref() == Some(net) && is_near(window) {
                own.wall(&barrel);
            }
        }
        for piece in 0..own.pieces.len() {
            match own.pieces[piece].form {
                Form::Track { .. } => own.track(piece),
                Form::Pad => own.pad(piece),
                Form::Pour => {}
            }
        }
        own.pours(within);
        own
    }

    fn node(&mut self) -> usize {
        self.nodes += 1;
        self.nodes - 1
    }

    /// Of a square of the copper of a layer.
    fn sheet(&self, layer: usize) -> f64 {
        COPPER_SIEMENS * self.stack.copper[layer].thickness() * 1e-3
    }

    fn add(&mut self, index: usize, shape: &'a Shape, layer: usize, is_whole: bool) {
        let window = outline_window(&shape.occupied);
        let line = centre_line(&shape.occupied).filter(|_| shape.source == Source::Track);
        let form = match (line, shape.source) {
            (Some(points), _) => Form::Track {
                line: Line::new(points),
                radius: shape.width.unwrap_or_else(|| narrow_side(window)) / 2.0,
            },
            (None, Source::Pad | Source::Via) => Form::Pad,
            (None, _) if is_whole => Form::Pad,
            (None, _) => Form::Pour,
        };
        let mut marks = Vec::new();
        let mut mark = |at: Point, mm: f64, node: usize| {
            marks.push(Mark {
                at,
                mm,
                reach: 0.0,
                node,
            });
        };
        match &form {
            Form::Track { line, .. } => {
                for mm in [0.0, line.length()] {
                    mark(line.at(mm), mm, self.node());
                }
            }
            Form::Pad => mark(window.center(), 0.0, self.node()),
            Form::Pour => {}
        }
        self.pieces.push(Piece {
            index,
            shape,
            layer,
            window,
            form,
            marks,
        });
    }

    /// A node wherever two pieces touch.
    fn join(&mut self, first: usize, second: usize) {
        let (a, b) = (&self.pieces[first], &self.pieces[second]);
        if a.layer != b.layer || window_gap(a.window, b.window) > TOUCH_MM {
            return;
        }
        for [one, other] in contacts(a, b) {
            let node = self.node();
            let mm = away(one.at, other.at);
            if mm > TOUCH_MM {
                self.jumps.push(Jump {
                    node,
                    piece: second,
                    mm,
                });
            }
            self.pieces[first].marks.push(Mark { node, ..one });
            self.pieces[second].marks.push(Mark { node, ..other });
        }
    }

    /// The wall of a hole, and what it touches on each layer.
    fn wall(&mut self, barrel: &Barrel) {
        let mut before = None;
        for layer in barrel.layers.0..=barrel.layers.1 {
            let node = self.node();
            for piece in &mut self.pieces {
                let is_there = piece.layer == layer
                    && piece.window.contains_x(barrel.at.x)
                    && piece.window.contains_y(barrel.at.y)
                    && contains(&piece.shape.occupied, barrel.at);
                if is_there {
                    let mm = match &piece.form {
                        Form::Track { line, .. } => line.nearest(barrel.at).0,
                        _ => 0.0,
                    };
                    piece.marks.push(Mark {
                        at: barrel.at,
                        mm,
                        reach: barrel.diameter / 2.0,
                        node,
                    });
                }
            }
            if let Some(before) = before {
                let copper = &self.stack.copper;
                let height = copper[layer - 1].bottom - copper[layer].top;
                self.wires.push(Wire {
                    ends: [before, node],
                    siemens: COPPER_SIEMENS * wall(barrel) / height.max(TOUCH_MM) * 1e-3,
                    way: Way::Wall {
                        at: barrel.at,
                        layer: layer - 1,
                        diameter: barrel.diameter,
                    },
                });
            }
            before = Some(node);
        }
    }

    /// A wire between each two places of a track.
    fn track(&mut self, piece: usize) {
        let own = &mut self.pieces[piece];
        let Form::Track { radius, .. } = own.form else {
            return;
        };
        own.marks.sort_by(|a, b| a.mm.total_cmp(&b.mm));
        let siemens = 2.0 * radius * self.sheet(self.pieces[piece].layer);
        for pair in self.pieces[piece].marks.windows(2) {
            let (from, to) = (pair[0].mm, pair[1].mm);
            self.wires.push(Wire {
                ends: [pair[0].node, pair[1].node],
                siemens: siemens / (to - from).max(TOUCH_MM),
                way: Way::Track { piece, from, to },
            });
        }
    }

    /// From the middle of a pad to each place where something touches it.
    fn pad(&mut self, piece: usize) {
        let own = &self.pieces[piece];
        let siemens = narrow_side(own.window) * self.sheet(own.layer);
        let middle = own.marks[0];
        for mark in &own.marks[1..] {
            let mm = away(middle.at, mark.at);
            self.wires.push(Wire {
                ends: [middle.node, mark.node],
                siemens: siemens / mm.max(TOUCH_MM),
                way: Way::Inside {
                    piece,
                    mm,
                    inner: Inner::Pad {
                        to: mark.at,
                        width: mark.reach * 2.0,
                    },
                },
            });
        }
    }

    /// The pours as squares on one grid, so that two that touch share some.
    fn pours(&mut self, within: Option<Within>) {
        let is_pour = |index: &usize| matches!(self.pieces[*index].form, Form::Pour);
        let all: Vec<usize> = (0..self.pieces.len()).filter(is_pour).collect();
        let windows = all.iter().map(|index| self.pieces[*index].window);
        let Some(window) = windows.reduce(|a, b| Window {
            x_min: a.x_min.min(b.x_min),
            x_max: a.x_max.max(b.x_max),
            y_min: a.y_min.min(b.y_min),
            y_max: a.y_max.max(b.y_max),
        }) else {
            return;
        };
        let lines = match within {
            Some(own) => own.lines.map(<[f64]>::to_vec),
            None => {
                let areas = all.iter().map(|index| &self.pieces[*index].shape.occupied);
                let area: f64 = areas.map(|own| outline_area(own).abs()).sum();
                let side = (area / SQUARES).sqrt().max(LEAST_SQUARE_MM);
                let along = |from: f64, to: f64| even(from, to, side);
                [
                    along(window.x_min, window.x_max),
                    along(window.y_min, window.y_max),
                ]
            }
        };
        let [x, y] = &lines;
        let mut sheets: Vec<(usize, Squares)> = Vec::new();
        for piece in all {
            let squares = self.squares(piece, [x, y]);
            for (other, beside) in &sheets {
                let (a, b) = (&self.pieces[piece], &self.pieces[*other]);
                if a.layer == b.layer && are_touching(a, b) {
                    let siemens = self.sheet(a.layer);
                    let mut both = shared(&squares, beside, &[(0, 0)]);
                    if both.is_empty() {
                        // The edge between them is a line of the grid.
                        both = shared(&squares, beside, &[(-1, 0), (1, 0), (0, -1), (0, 1)]);
                    }
                    self.wires.extend(both.into_iter().map(|ends| Wire {
                        ends,
                        siemens,
                        way: Way::Inside {
                            piece,
                            mm: 0.0,
                            inner: Inner::Shared,
                        },
                    }));
                }
            }
            sheets.push((piece, squares));
        }
    }

    fn squares(&mut self, piece: usize, [x, y]: [&[f64]; 2]) -> Squares {
        let own = &self.pieces[piece];
        let (layer, marks) = (own.layer, own.marks.clone());
        let alone = BoardGeometry {
            shapes: vec![own.shape.clone()],
            ..BoardGeometry::default()
        };
        let name = &self.stack.copper[layer].name;
        let mut squares = Squares::new();
        cover(
            &alone,
            name,
            [x, y],
            LINES,
            |_| true,
            |column, row, _, share| {
                squares.insert((column, row), (0, share));
            },
        );
        for (node, _) in squares.values_mut() {
            *node = self.node();
        }
        let sheet = self.sheet(layer);
        let middle = |(column, row): (usize, usize)| {
            Point::new(
                (x[column] + x[column + 1]) / 2.0,
                (y[row] + y[row + 1]) / 2.0,
            )
        };
        for (place, (node, share)) in &squares {
            let (wide, high) = (x[place.0 + 1] - x[place.0], y[place.1 + 1] - y[place.1]);
            for (beside, across) in [
                ((place.0 + 1, place.1), high),
                ((place.0, place.1 + 1), wide),
            ] {
                if let Some((other, less)) = squares.get(&beside) {
                    let mm = away(middle(*place), middle(beside));
                    let share = 2.0 * share * less / (share + less);
                    self.wires.push(Wire {
                        ends: [*node, *other],
                        siemens: sheet * across / mm * share,
                        way: Way::Inside {
                            piece,
                            mm,
                            inner: Inner::Square {
                                from: middle(*place),
                                to: middle(beside),
                                width: across * share,
                                share,
                            },
                        },
                    });
                }
            }
        }
        for mark in &marks {
            self.touch(piece, mark, &squares, middle, [x, y]);
        }
        // Squares can lose a neck of the pour. What touches it stays joined then.
        for pair in marks.windows(2) {
            self.wires.push(Wire {
                ends: [pair[0].node, pair[1].node],
                siemens: sheet * 1e-3,
                way: Way::Inside {
                    piece,
                    mm: away(pair[0].at, pair[1].at),
                    inner: Inner::Neck {
                        from: pair[0].at,
                        to: pair[1].at,
                    },
                },
            });
        }
        squares
    }

    /// From a place on a pour to the squares around it. A square stands for a
    /// round contact with a fifth of its side.
    fn touch(
        &mut self,
        piece: usize,
        mark: &Mark,
        squares: &Squares,
        middle: impl Fn((usize, usize)) -> Point,
        [x, y]: [&[f64]; 2],
    ) {
        let far = |place: &(usize, usize)| away(middle(*place), mark.at);
        let own = (cell(x, mark.at.x), cell(y, mark.at.y));
        let side = ((x[own.0 + 1] - x[own.0]) * (y[own.1 + 1] - y[own.1])).sqrt();
        let mut near: Vec<(usize, usize)> = squares.keys().copied().collect();
        near.retain(|place| far(place) <= mark.reach);
        if near.is_empty() {
            let mut all = squares.keys().copied();
            let nearest = || {
                squares
                    .keys()
                    .copied()
                    .min_by(|a, b| far(a).total_cmp(&far(b)))
            };
            near.extend(all.find(|place| *place == own).or_else(nearest));
        }
        let times = 0.2 * side / mark.reach.max(TOUCH_MM);
        let around = times.max(1.2).ln();
        let siemens = self.sheet(self.pieces[piece].layer) * std::f64::consts::TAU / around;
        let count = near.len() as f64;
        for place in near {
            self.wires.push(Wire {
                ends: [mark.node, squares[&place].0],
                siemens: siemens / count,
                way: Way::Inside {
                    piece,
                    mm: far(&place),
                    inner: Inner::Contact { times },
                },
            });
        }
    }

    /// The nodes in the middle of the pads, each with the area of its pad. The
    /// current of a pad with a hole comes from the outside.
    fn pads(&self, shapes: &[usize]) -> Vec<(usize, f64)> {
        let is_outer = |layer: usize| layer == 0 || layer + 1 == self.stack.copper.len();
        let own = self.pieces.iter();
        let own = own.filter(|piece| shapes.contains(&piece.index) && !piece.marks.is_empty());
        let own: Vec<&Piece> = own.collect();
        let has_outer = own.iter().any(|piece| is_outer(piece.layer));
        let own = own.iter().filter(|own| !has_outer || is_outer(own.layer));
        own.map(|own| (own.marks[0].node, outline_area(&own.shape.occupied).abs()))
            .collect()
    }
}

/// The squares of a pour by column and row: the node, and the share of copper.
type Squares = BTreeMap<(usize, usize), (usize, f64)>;

/// The nodes of two pours where a square of the one lies so many columns and rows
/// from a square of the other.
fn shared(one: &Squares, other: &Squares, steps: &[(isize, isize)]) -> Vec<[usize; 2]> {
    let mut own = Vec::new();
    for ((column, row), (node, _)) in one {
        for (across, up) in steps {
            let place = (
                column.wrapping_add_signed(*across),
                row.wrapping_add_signed(*up),
            );
            own.extend(other.get(&place).map(|(beside, _)| [*node, *beside]));
        }
    }
    own
}

fn are_touching(a: &Piece, b: &Piece) -> bool {
    window_gap(a.window, b.window) <= TOUCH_MM
        && filled_separation(&a.shape.occupied, &b.shape.occupied).distance <= TOUCH_MM
}

/// The places where two pieces of a layer touch, on the one and on the other.
/// The nodes come later. Pours find each other by their squares.
fn contacts(a: &Piece, b: &Piece) -> Vec<[Mark; 2]> {
    let mark = |at: Point, mm: f64, reach: f64| Mark {
        at,
        mm,
        reach,
        node: 0,
    };
    let swapped = |own: Vec<[Mark; 2]>| own.into_iter().map(|[one, other]| [other, one]);
    match (&a.form, &b.form) {
        (
            Form::Track { line, radius },
            Form::Track {
                line: other,
                radius: wide,
            },
        ) => {
            let near = radius + wide + TOUCH_MM;
            let mut own: Vec<[Mark; 2]> = Vec::new();
            let mut add = |one: f64, two: f64| {
                let is_known = own
                    .iter()
                    .any(|[a, b]| (a.mm - one).abs() < TOUCH_MM && (b.mm - two).abs() < TOUCH_MM);
                if !is_known {
                    own.push([mark(line.at(one), one, 0.0), mark(other.at(two), two, 0.0)]);
                }
            };
            let Some((one, two)) = closest(line, other)
                .filter(|own| own.2 <= near)
                .map(|own| (own.0, own.1))
            else {
                return own;
            };
            add(one, two);
            // Two that lie on each other touch more than once.
            let is_beside = |mm: f64, of: &Line| TOUCH_MM < mm && mm < of.length() - TOUCH_MM;
            for end in [0.0, line.length()] {
                let (mm, gap) = other.nearest(line.at(end));
                if gap <= near && is_beside(mm, other) {
                    add(end, mm);
                }
            }
            for end in [0.0, other.length()] {
                let (mm, gap) = line.nearest(other.at(end));
                if gap <= near && is_beside(mm, line) {
                    add(mm, end);
                }
            }
            own
        }
        (Form::Track { line, radius }, _) => {
            let found = line.inside(&b.shape.occupied);
            let mut own: Vec<f64> = Vec::new();
            for (from, to) in found {
                own.push(from);
                if to - from > TOUCH_MM {
                    own.push(to);
                }
            }
            if own.is_empty() {
                let gap = filled_separation(&a.shape.occupied, &b.shape.occupied);
                if gap.distance <= TOUCH_MM {
                    own.push(line.nearest(gap.at).0);
                }
            }
            let both = own.into_iter().map(|mm| {
                let at = line.at(mm);
                [mark(at, mm, 0.0), mark(at, 0.0, *radius)]
            });
            both.collect()
        }
        (_, Form::Track { .. }) => swapped(contacts(b, a)).collect(),
        (Form::Pour, Form::Pour) => Vec::new(),
        (Form::Pad, Form::Pour) => {
            let at = a.window.center();
            let reach = narrow_side(a.window) / 2.0;
            let is_near = contains(&b.shape.occupied, at) || are_touching(a, b);
            is_near
                .then(|| [mark(at, 0.0, 0.0), mark(at, 0.0, reach)])
                .into_iter()
                .collect()
        }
        (Form::Pour, Form::Pad) => swapped(contacts(b, a)).collect(),
        (Form::Pad, Form::Pad) => {
            // A via in a pad or a plane, which is the usual one, and much faster.
            let middle = |own: &Piece, other: &Piece| {
                let at = own.window.center();
                contains(&other.shape.occupied, at).then_some(at)
            };
            let at = middle(a, b).or_else(|| middle(b, a)).or_else(|| {
                let gap = filled_separation(&a.shape.occupied, &b.shape.occupied);
                (gap.distance <= TOUCH_MM).then_some(gap.at)
            });
            at.map(|at| [mark(at, 0.0, 0.0); 2]).into_iter().collect()
        }
    }
}

/// Where two middle lines are closest, on each of them, and how close.
fn closest(a: &Line, b: &Line) -> Option<(f64, f64, f64)> {
    let mut best: Option<(f64, Point)> = None;
    for one in a.points.windows(2) {
        for other in b.points.windows(2) {
            let (gap, at) = segment_distance(one[0], one[1], other[0], other[1]);
            if best.is_none_or(|(least, _)| gap < least) {
                best = Some((gap, at));
            }
        }
    }
    best.map(|(gap, at)| (a.nearest(at).0, b.nearest(at).0, gap))
}

#[cfg(test)]
mod tests;

//! Better places for several pieces at once, by simulated annealing: a piece
//! is moved, turned, or changes places with another one, and what makes the
//! layout worse is taken now and then, more and more seldom. It knows boxes,
//! pins, and prices, no nets and no rules. The same plan gives the same layout
//! each time, because the dice start from a number that is given.

use std::ops::Range;

mod cover;
mod dice;
mod run;
mod terms;

pub use cover::cover;
pub use dice::Dice;
pub use run::{apart, run, Cooling, Found};
pub use terms::{Connections, End, Link, Parts, Stay, Sum, Wish, Wishes};

use super::{distance, Point, Window};

/// A place on the board, and which of its poses a piece has there.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    pub at: Point,
    pub pose: usize,
}

/// Something of a piece that others keep away from, measured from where the
/// piece is.
#[derive(Debug, Clone, PartialEq)]
pub struct Body {
    pub window: Window,
    /// Boxes that cover it more tightly. Empty when the window does.
    pub boxes: Vec<Window>,
    /// One bit for each layer it is on.
    pub layers: u64,
    /// Its row in [`Gaps`].
    pub kind: usize,
}

/// A way to lay a piece: turned, on the front or on the back.
#[derive(Debug, Clone, PartialEq)]
pub struct Pose {
    pub back: bool,
    pub bodies: Vec<Body>,
    /// The places on it that a term can speak of, such as the middles of its
    /// pads, in the same order in every pose.
    pub pins: Vec<Point>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Piece {
    pub poses: Vec<Pose>,
    pub start: Spot,
    pub room: Room,
}

/// Where a piece may be. It may start from somewhere else.
#[derive(Debug, Clone, PartialEq)]
pub struct Room {
    pub window: Window,
    /// At most so far from a point.
    pub around: Option<(Point, f64)>,
    /// Which of its poses it may have.
    pub poses: Range<usize>,
}

impl Room {
    pub fn holds(&self, spot: Spot) -> bool {
        let Spot { at, pose } = spot;
        let near = |(middle, radius)| distance(at, middle) <= radius;
        self.poses.contains(&pose)
            && self.window.contains_x(at.x)
            && self.window.contains_y(at.y)
            && self.around.is_none_or(near)
    }

    /// The spot itself when it is in the room, or else one that is not far.
    pub fn nearest(&self, spot: Spot) -> Spot {
        if self.holds(spot) {
            return spot;
        }
        let of = &self.window;
        let x = spot.at.x.clamp(of.x_min, of.x_max);
        Spot {
            at: Point::new(x, spot.at.y.clamp(of.y_min, of.y_max)),
            pose: spot.pose.clamp(self.poses.start, self.poses.end - 1),
        }
    }
}

/// How far two bodies of different pieces stay apart, by their kinds.
#[derive(Debug, Clone, PartialEq)]
pub struct Gaps {
    kinds: usize,
    least: Vec<Gap>,
}

/// Measured between boxes, so two bodies that have it do so by their outlines
/// too.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Gap {
    /// Between the windows. Less than nothing is an overlap that is allowed.
    pub windows: f64,
    /// Between all of the boxes, which is enough as well.
    pub boxes: f64,
}

impl Gap {
    /// The two have nothing to do with each other.
    pub const NONE: Self = Self {
        windows: f64::NEG_INFINITY,
        boxes: f64::NEG_INFINITY,
    };
}

impl Gaps {
    pub fn new(kinds: usize, gap: impl Fn(usize, usize) -> Gap) -> Self {
        let pairs = (0..kinds * kinds).map(|pair| gap(pair / kinds, pair % kinds));
        Self {
            kinds,
            least: pairs.collect(),
        }
    }

    fn between(&self, one: usize, other: usize) -> Gap {
        self.least[one * self.kinds + other]
    }

    fn widest(&self) -> f64 {
        let least = self.least.iter().map(|gap| gap.windows);
        least.fold(0.0, f64::max)
    }
}

/// What is there and does not move.
pub trait Ground: Sync {
    /// How deep a piece would be in it, in millimetres. Nothing only where the
    /// piece may be.
    fn depth(&self, piece: usize, spot: Spot) -> f64;
}

/// The pieces with their places.
#[derive(Debug, Clone)]
pub struct Layout<'a> {
    pub pieces: &'a [Piece],
    pub spots: Vec<Spot>,
}

impl<'a> Layout<'a> {
    pub fn start(pieces: &'a [Piece]) -> Self {
        Self {
            pieces,
            spots: pieces.iter().map(|piece| piece.start).collect(),
        }
    }

    pub fn pose(&self, piece: usize) -> &'a Pose {
        &self.pieces[piece].poses[self.spots[piece].pose]
    }

    pub fn pin(&self, piece: usize, pin: usize) -> Point {
        let at = self.spots[piece].at;
        let own = self.pose(piece).pins[pin];
        Point::new(at.x + own.x, at.y + own.y)
    }
}

/// One thing that a layout is judged by. Its price is like a length in
/// millimetres, so that several can be added up. A run has terms of its own,
/// which may keep books.
pub trait Term: Send + Sync {
    /// The price of a layout, measured anew. Changes are counted from here.
    fn price(&mut self, layout: &Layout) -> f64;

    /// How much dearer the layout is now that some pieces went elsewhere.
    fn change(&mut self, layout: &Layout, moved: &[usize]) -> f64;

    /// The last change is taken back.
    fn undo(&mut self);

    /// Where this term would rather have a piece.
    fn hint(&self, _layout: &Layout, _piece: usize, _dice: &mut Dice) -> Option<Point> {
        None
    }

    fn twin(&self) -> Box<dyn Term>;
}

pub struct Plan<'a> {
    pub pieces: &'a [Piece],
    pub gaps: &'a Gaps,
    pub ground: &'a dyn Ground,
    pub terms: &'a [Box<dyn Term>],
    /// Pieces go to multiples of this.
    pub step: f64,
}

#[cfg(test)]
pub(super) mod tests {
    use super::*;

    /// One box of a millimetre with a pin in the middle, 20 mm to each side.
    pub fn tile(x: f64, y: f64) -> Piece {
        let body = Body {
            window: Window::square(0.0, 0.0, 1.0),
            boxes: Vec::new(),
            layers: 1,
            kind: 0,
        };
        let pose = Pose {
            back: false,
            bodies: vec![body],
            pins: vec![Point::new(0.0, 0.0)],
        };
        Piece {
            poses: vec![pose],
            start: Spot {
                at: Point::new(x, y),
                pose: 0,
            },
            room: Room {
                window: Window::square(0.0, 0.0, 40.0),
                around: None,
                poses: 0..1,
            },
        }
    }

    #[test]
    fn a_room_gives_the_spot_that_is_nearest() {
        let room = Room {
            poses: 1..3,
            ..tile(0.0, 0.0).room
        };
        let at = |x, y| Point::new(x, y);
        let spot = Spot {
            at: at(3.0, 25.0),
            pose: 0,
        };
        assert!(!room.holds(spot));
        let inside = Spot {
            at: at(3.0, 20.0),
            pose: 1,
        };
        assert_eq!(room.nearest(spot), inside);
        assert_eq!(room.nearest(inside), inside);
    }
}

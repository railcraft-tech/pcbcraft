//! Several copies of a board, or of several boards, in one piece, with rails
//! around them and cuts at which they come apart. All of it is lines, holes, and
//! places; what a board file says about them is for the adapter.

mod alike;
mod layout;
mod names;
mod tabs;

pub use alike::Make;
pub use layout::Layout;
pub use names::{number_of, part_of, Names};
pub use tabs::{Foot, Tab};

use std::collections::BTreeSet;

use crate::geometry::{BoardGeometry, Outline, Piece, Point, Rim, Source, Window};
use thiserror::Error;

/// Of the holes that a tab breaks at.
pub const BITE_MM: f64 = 0.6;
/// From the middle of one to the next, so 0.4 mm of board stay between them.
pub const BITE_PITCH_MM: f64 = 1.0;
/// Copper of a fiducial, and the opening of the mask around it.
pub const FIDUCIAL_MM: f64 = 1.0;
pub const FIDUCIAL_MASK_MM: f64 = 2.0;
/// Of the holes that hold the panel in a machine.
pub const TOOLING_MM: f64 = 2.0;
/// Different boards in one panel. Every way to break them into rows is tried, and
/// JLCPCB takes 10.
const MOST_KINDS: usize = 12;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cut {
    /// Milled around, held by tabs with rows of holes.
    Tabs,
    /// Scored in straight lines across the whole panel.
    VCut,
}

/// On which sides of the panel there are rails.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Rails {
    Frame,
    TopBottom,
    LeftRight,
    None,
}

impl Rails {
    pub fn has(self, side: Side) -> bool {
        match self {
            Self::Frame => true,
            Self::None => false,
            Self::TopBottom => side.is_level(),
            Self::LeftRight => !side.is_level(),
        }
    }
}

/// What somebody wants of a panel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Wishes {
    pub rows: usize,
    pub columns: usize,
    pub cut: Cut,
    /// Between two boards, and from a board to a rail.
    pub gap_mm: f64,
    pub rails: Rails,
    pub rail_mm: f64,
    pub tab_mm: f64,
    /// Fiducials and tooling holes in the rails.
    pub marks: bool,
    /// This side of the boards is at both ends of the panel: those in the half
    /// where it would look inward are turned by 180°.
    pub outside: Option<Side>,
}

/// Closer places along a side are the same one. People write hundredths, and that
/// is a little off for the place across from it on a turned board.
const SAME_PLACE_MM: f64 = 0.02;

/// A side of a board as pcbnew shows it, where Y grows downward.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

impl Side {
    pub const ALL: [Self; 4] = [Self::Top, Self::Bottom, Self::Left, Self::Right];

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Top => "top",
            Self::Bottom => "bottom",
            Self::Left => "left",
            Self::Right => "right",
        }
    }

    /// Whether the side runs from left to right.
    pub fn is_level(self) -> bool {
        matches!(self, Self::Top | Self::Bottom)
    }

    pub fn opposite(self) -> Self {
        match self {
            Self::Top => Self::Bottom,
            Self::Bottom => Self::Top,
            Self::Left => Self::Right,
            Self::Right => Self::Left,
        }
    }

    /// Away from the board.
    pub fn out(self) -> Point {
        match self {
            Self::Top => Point::new(0.0, -1.0),
            Self::Bottom => Point::new(0.0, 1.0),
            Self::Left => Point::new(-1.0, 0.0),
            Self::Right => Point::new(1.0, 0.0),
        }
    }

    /// How far along the side a point is.
    pub fn along(self, at: Point) -> f64 {
        if self.is_level() {
            at.x
        } else {
            at.y
        }
    }

    /// The point so far along the side and so far out from the edge of a window.
    pub fn place(self, window: Window, along: f64, out: f64) -> Point {
        match self {
            Self::Top => Point::new(along, window.y_min - out),
            Self::Bottom => Point::new(along, window.y_max + out),
            Self::Left => Point::new(window.x_min - out, along),
            Self::Right => Point::new(window.x_max + out, along),
        }
    }

    /// From where to where the side goes.
    pub fn span(self, window: Window) -> (f64, f64) {
        if self.is_level() {
            (window.x_min, window.x_max)
        } else {
            (window.y_min, window.y_max)
        }
    }
}

/// One board of the panel.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Copy {
    /// From 1 in the whole panel, board by board, and row by row.
    pub number: usize,
    /// Which one it is a copy of, when there are several boards.
    pub board: usize,
    /// Among the copies of the same board.
    pub row: usize,
    pub column: usize,
    /// By 180°.
    pub is_turned: bool,
    /// What is added to a point of the board to get its place in the panel. In a
    /// turned copy the point is taken away from it.
    pub by: Point,
}

impl Copy {
    /// Where a point of the board is in the panel.
    pub fn place(&self, at: Point) -> Point {
        match self.is_turned {
            true => Point::new(self.by.x - at.x, self.by.y - at.y),
            false => Point::new(self.by.x + at.x, self.by.y + at.y),
        }
    }

    /// The point of the board that is at this place of the panel.
    pub fn on_board(&self, at: Point) -> Point {
        match self.is_turned {
            true => self.place(at),
            false => Point::new(at.x - self.by.x, at.y - self.by.y),
        }
    }

    /// On which side of the copy a side of the board is, and the other way around.
    pub fn side(&self, side: Side) -> Side {
        match self.is_turned {
            true => side.opposite(),
            false => side,
        }
    }
}

/// Where the tabs of every copy are, in the places of the board itself: X at the
/// top and at the bottom, Y at the left and at the right.
///
/// A tab between two boards stands on both. So there is one only where both have
/// a place for it. With places at the left alone no board holds another one, unless
/// that one is turned and has its left side there as well.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Places([Vec<f64>; 4]);

impl Places {
    pub fn on(&self, side: Side) -> &[f64] {
        &self.0[side as usize]
    }

    /// The same place twice is one tab.
    pub fn add(&mut self, side: Side, along: f64) {
        if !self.has(side, along) {
            self.0[side as usize].push(along);
        }
    }

    fn has(&self, side: Side, along: f64) -> bool {
        self.find(side, along).is_some()
    }

    fn find(&self, side: Side, along: f64) -> Option<f64> {
        let mut own = self.on(side).iter().copied();
        own.find(|own| (own - along).abs() < SAME_PLACE_MM)
    }
}

/// The edges of a board: its outline, and what is cut out of it.
#[derive(Debug, Clone, PartialEq)]
pub struct Edges {
    pub outline: Outline,
    pub cutouts: Vec<Outline>,
}

impl Edges {
    /// Those of a board whose edges are closed, which its DRC has said before.
    pub fn of(board: &BoardGeometry) -> Result<Self, PanelError> {
        let edges = board.shapes.iter().filter(|own| own.source == Source::Edge);
        let (outer, cutouts): (Vec<_>, Vec<_>) = edges.partition(|own| own.inset);
        let [outline] = outer[..] else {
            return Err(PanelError::Outlines(outer.len()));
        };
        Ok(Self {
            outline: outline.occupied.clone(),
            cutouts: cutouts.iter().map(|own| own.occupied.clone()).collect(),
        })
    }
}

/// The copies of one board, and what holds them.
#[derive(Debug, Clone, Copy)]
pub struct Block<'a> {
    pub layout: &'a Layout,
    pub edges: &'a Edges,
    /// Only for tabs.
    pub places: &'a Places,
    /// How far the holes of a tab reach into the board, at most half of
    /// [`BITE_MM`].
    pub into_mm: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Panel {
    pub names: Names,
    pub copies: Vec<Copy>,
    pub window: Window,
    /// Every line and arc at which the panel is milled.
    pub edges: Vec<Piece>,
    pub v_cuts: Vec<(Point, Point)>,
    pub tabs: Vec<Tab>,
    /// On both faces.
    pub fiducials: Vec<Point>,
    pub tooling: Vec<Point>,
}

#[derive(Debug, Error, PartialEq)]
pub enum PanelError {
    #[error("the board has {0} outlines on Edge.Cuts, and a panel is made of a board with one")]
    Outlines(usize),
    #[error("a panel needs at least one row and one column, and more than one board or rails")]
    TooFew,
    #[error("a panel of {0} boards is more than the 400 that pcbcraft makes")]
    TooMany(usize),
    #[error(
        "{0} different boards are more than the {MOST_KINDS} that pcbcraft puts into one panel"
    )]
    TooManyKinds(usize),
    #[error("different boards need tabs and a rail all around them (cut: tabs, rails: frame). A V-cut goes straight through the whole panel, so also through the boards beside it, and boards of different sizes do not hold each other")]
    NoFrame,
    #[error("the {side} side of every board is at the outside of the panel already, because it has one {line}. Boards are turned where there are two or more")]
    NothingTurned {
        side: &'static str,
        line: &'static str,
    },
    #[error("{0} must be a positive number of millimetres")]
    BadLength(&'static str),
    #[error("a tab {tab_mm} mm wide has no room for two holes of {BITE_MM} mm")]
    NarrowTab { tab_mm: f64 },
    #[error("a V-cut goes straight through the whole panel, and the outline of the board is not a rectangle: it {0}. Use tabs (cut: tabs)")]
    NoRectangle(&'static str),
    #[error("there is no tab at the {side} side at {at:.2}: {why}")]
    NoFoot {
        side: &'static str,
        at: f64,
        why: &'static str,
    },
    #[error("two tabs lie on each other")]
    TabsMeet,
    #[error("the panel would fall apart into {pieces}. Each board has to hang on a rail, or on a board that does, and two boards hold each other only where both have a tab at the same place: {meeting}")]
    Loose { pieces: String, meeting: String },
}

impl Block<'_> {
    /// Every line at which it is milled, and the tabs. The outside of the panel is
    /// not one of them.
    fn cut(&self) -> Result<(Vec<Piece>, Vec<Tab>), PanelError> {
        let layout = self.layout;
        let rim = Rim::of(&self.edges.outline);
        let mut lines = Vec::new();
        for cutout in &self.edges.cutouts {
            let cutout = Rim::of(cutout);
            for copy in &layout.copies {
                let pieces = cutout.pieces().iter();
                lines.extend(pieces.map(|piece| piece.placed(|at| copy.place(at))));
            }
        }
        let mut tabs = Vec::new();
        match layout.wishes.cut {
            Cut::VCut => layout::is_rectangle(&rim)?,
            Cut::Tabs => {
                let (opened, found) = tabs::opened(layout, &rim, self.places, self.into_mm)?;
                lines.extend(opened);
                tabs = found;
            }
        }
        Ok((lines, tabs))
    }
}

impl Panel {
    /// Of one block, or of those that [`Layout::together`] has put beside each
    /// other.
    pub fn build(blocks: &[Block]) -> Result<Self, PanelError> {
        let layout = blocks.first().ok_or(PanelError::TooFew)?.layout;
        let (mut edges, mut tabs) = (Vec::new(), Vec::new());
        for block in blocks {
            let (lines, found) = block.cut()?;
            edges.extend(lines);
            tabs.extend(found);
        }
        edges.extend(layout.outside());
        let copies = blocks.iter().flat_map(|own| &own.layout.copies);
        Ok(Self {
            names: layout.names,
            copies: copies.copied().collect(),
            window: layout.window,
            edges,
            v_cuts: layout.v_cuts(),
            tabs,
            fiducials: layout.fiducials(),
            tooling: layout.tooling(),
        })
    }

    pub fn holes(&self) -> impl Iterator<Item = Point> + '_ {
        self.tabs.iter().flat_map(Tab::holes)
    }

    /// The sides at which the copy with this number hangs on something.
    pub fn held_at(&self, copy: usize) -> BTreeSet<Side> {
        let ends = self.tabs.iter().flat_map(Tab::ends);
        let own = ends.filter(|(number, _)| *number == copy);
        own.map(|(_, side)| side).collect()
    }
}

#[cfg(test)]
mod tests;

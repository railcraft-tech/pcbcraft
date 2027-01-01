//! Where the copies and the rails are.

use super::{Copy, Cut, Names, PanelError, Rails, Side, Wishes};
use super::{BITE_PITCH_MM, FIDUCIAL_MASK_MM, MOST_KINDS};
use crate::geometry::{
    is_below, outline_window, rectangle, round_rect, whole_nm, Outline, Piece, Point, Rim, Window,
};

/// Inner corners of a frame, as a cutter of 2 mm leaves them.
const CORNER_MM: f64 = 1.0;
/// From the end of a rail to the middle of a tooling hole, and of a fiducial.
const TOOLING_IN_MM: f64 = 3.0;
const FIDUCIAL_IN_MM: f64 = 8.0;
/// From the edge of the panel to the middle of a fiducial, at least. JLCPCB asks
/// for it.
const FIDUCIAL_EDGE_MM: f64 = 3.85;
const MOST: usize = 400;
const SAME_MM: f64 = 1e-4;

/// The copies of one board and the rails, before anything is cut.
#[derive(Debug, Clone, PartialEq)]
pub struct Layout {
    pub wishes: Wishes,
    /// Of the board in its own file.
    pub board: Window,
    pub copies: Vec<Copy>,
    /// Of the copies in the whole panel.
    pub names: Names,
    /// Around the copies, without the gap and the rails.
    pub grid: Window,
    /// Of the whole panel, also when other boards are beside these copies.
    pub window: Window,
}

impl Layout {
    /// `outline` is that of the board. The first copy stays where the board is.
    pub fn new(outline: &Outline, wishes: Wishes) -> Result<Self, PanelError> {
        let count = wishes.rows.saturating_mul(wishes.columns);
        if count < 2 && (count == 0 || wishes.rails == Rails::None) {
            return Err(PanelError::TooFew);
        }
        if count > MOST {
            return Err(PanelError::TooMany(count));
        }
        let wishes = Wishes {
            gap_mm: match wishes.cut {
                Cut::Tabs => wishes.gap_mm,
                Cut::VCut => 0.0,
            },
            ..wishes
        };
        let is_length = |mm: f64| mm.is_finite() && mm > 0.0;
        if wishes.cut == Cut::Tabs && !is_length(wishes.gap_mm) {
            return Err(PanelError::BadLength("the gap"));
        }
        if wishes.rails != Rails::None && !is_length(wishes.rail_mm) {
            return Err(PanelError::BadLength("the width of the rails"));
        }
        let is_wide = wishes.tab_mm.is_finite() && !is_below(wishes.tab_mm, 2.0 * BITE_PITCH_MM);
        if wishes.cut == Cut::Tabs && !is_wide {
            let tab_mm = wishes.tab_mm;
            return Err(PanelError::NarrowTab { tab_mm });
        }
        // When a copy is moved by whole nanometres, everything in it is rounded as
        // on the board.
        let board = outline_window(outline);
        let board = Window {
            x_min: whole_nm(board.x_min),
            x_max: whole_nm(board.x_max),
            y_min: whole_nm(board.y_min),
            y_max: whole_nm(board.y_max),
        };
        let step = Point::new(
            board.width() + wishes.gap_mm,
            board.height() + wishes.gap_mm,
        );
        if let Some(side) = wishes.outside {
            let (count, line) = lines(&wishes, side);
            if count < 2 {
                let side = side.as_str();
                return Err(PanelError::NothingTurned { side, line });
            }
        }
        let places =
            (0..wishes.rows).flat_map(|row| (0..wishes.columns).map(move |own| (row, own)));
        let copies = places.enumerate().map(|(index, (row, column))| {
            let is_turned = is_turned(&wishes, row, column);
            // About the middle of the board, so that it covers the same place.
            let (x, y) = match is_turned {
                true => (board.x_min + board.x_max, board.y_min + board.y_max),
                false => (0.0, 0.0),
            };
            Copy {
                number: index + 1,
                board: 0,
                row,
                column,
                is_turned,
                by: Point::new(
                    whole_nm(x + step.x * column as f64),
                    whole_nm(y + step.y * row as f64),
                ),
            }
        });
        let grid = Window {
            x_max: board.x_max + step.x * (wishes.columns - 1) as f64,
            y_max: board.y_max + step.y * (wishes.rows - 1) as f64,
            ..board
        };
        let wide = |side| {
            let has_rail = wishes.rails.has(side);
            let rail = wishes.gap_mm + wishes.rail_mm;
            if has_rail {
                rail
            } else {
                0.0
            }
        };
        let window = Window {
            x_min: grid.x_min - wide(Side::Left),
            x_max: grid.x_max + wide(Side::Right),
            y_min: grid.y_min - wide(Side::Top),
            y_max: grid.y_max + wide(Side::Bottom),
        };
        Ok(Self {
            wishes,
            board,
            copies: copies.collect(),
            names: Names::of(count),
            grid,
            window,
        })
    }

    /// The copies of several boards in one panel. Those of each board stay
    /// together in a window of the frame, and between two windows is one rail. The
    /// first board stays where it is.
    pub fn together(layouts: Vec<Self>) -> Result<Vec<Self>, PanelError> {
        let [first, _, ..] = &layouts[..] else {
            return Ok(layouts);
        };
        if layouts.len() > MOST_KINDS {
            return Err(PanelError::TooManyKinds(layouts.len()));
        }
        let is_framed =
            |own: &Self| (own.wishes.cut, own.wishes.rails) == (Cut::Tabs, Rails::Frame);
        if !layouts.iter().all(is_framed) {
            return Err(PanelError::NoFrame);
        }
        let count = layouts.iter().map(|own| own.copies.len()).sum();
        if count > MOST {
            return Err(PanelError::TooMany(count));
        }
        let start = Point::new(first.window.x_min, first.window.y_min);
        let sizes: Vec<(f64, f64)> = layouts
            .iter()
            .map(|own| (own.window.width(), own.window.height()))
            .collect();
        let (size, corners) = in_rows(&sizes, first.wishes.rail_mm);
        let window = Window {
            x_min: start.x,
            x_max: whole_nm(start.x + size.0),
            y_min: start.y,
            y_max: whole_nm(start.y + size.1),
        };
        let names = Names::of(count);
        let mut before = 0;
        let moved = layouts.into_iter().zip(corners).enumerate();
        let moved = moved.map(|(board, (own, corner))| {
            let by = Point::new(
                whole_nm(start.x + corner.x - own.window.x_min),
                whole_nm(start.y + corner.y - own.window.y_min),
            );
            let copies = own.copies.iter().map(|copy| Copy {
                number: before + copy.number,
                board,
                by: Point::new(whole_nm(copy.by.x + by.x), whole_nm(copy.by.y + by.y)),
                ..*copy
            });
            let copies: Vec<Copy> = copies.collect();
            before += copies.len();
            Self {
                copies,
                names,
                window,
                grid: Window {
                    x_min: own.grid.x_min + by.x,
                    x_max: own.grid.x_max + by.x,
                    y_min: own.grid.y_min + by.y,
                    y_max: own.grid.y_max + by.y,
                },
                ..own
            }
        });
        Ok(moved.collect())
    }

    /// Where the panel ends, unless its boards are at the edge themselves.
    pub(super) fn outside(&self) -> Vec<Piece> {
        let Wishes { cut, rails, .. } = self.wishes;
        if cut == Cut::Tabs && rails != Rails::Frame {
            return Vec::new();
        }
        let window = self.window;
        let outer = rectangle(window.center(), window.width(), window.height());
        Rim::of(&outer).pieces().to_vec()
    }

    pub(super) fn copy_at(&self, row: usize, column: usize) -> usize {
        row * self.wishes.columns + column
    }

    /// What is beside a copy at a side of the board: the index of another copy,
    /// or a rail.
    pub(super) fn beside(&self, copy: &Copy, side: Side) -> Option<Beside> {
        let side = copy.side(side);
        let Wishes { rows, columns, .. } = self.wishes;
        let (row, column) = (copy.row, copy.column);
        let next = match side {
            Side::Top => row.checked_sub(1).map(|row| (row, column)),
            Side::Bottom => (row + 1 < rows).then_some((row + 1, column)),
            Side::Left => column.checked_sub(1).map(|column| (row, column)),
            Side::Right => (column + 1 < columns).then_some((row, column + 1)),
        };
        match next {
            Some((row, column)) => Some(Beside::Copy(self.copy_at(row, column))),
            None if self.wishes.rails.has(side) => Some(Beside::Rail(self.rail_at(side))),
            None => None,
        }
    }

    /// Whether a board of this panel is held at a side at all.
    pub fn is_held(&self, side: Side) -> bool {
        let mut copies = self.copies.iter();
        copies.any(|copy| self.beside(copy, side).is_some())
    }

    /// The side at which a turned board meets one that is not turned.
    pub fn seam(&self) -> Option<Side> {
        self.wishes.outside.map(Side::opposite)
    }

    /// The place on a side of the board that lies at `along` of a turned one
    /// across from it.
    pub fn across(&self, side: Side, along: f64) -> f64 {
        let (from, to) = side.span(self.board);
        from + to - along
    }

    /// Whether a side can meet the one across from it. With two columns, of which
    /// one is turned, left meets left, and right meets the frame.
    pub fn meets_opposite(&self, side: Side) -> bool {
        let is_across = |seam: Side| seam.is_level() == side.is_level();
        !self.seam().is_some_and(is_across) || lines(&self.wishes, side).0 > 2
    }

    fn rail_at(&self, side: Side) -> usize {
        let is_second = matches!(side, Side::Bottom | Side::Right);
        usize::from(self.wishes.rails != Rails::Frame && is_second)
    }

    /// What a person calls one of [`Self::rails`].
    pub(super) fn rail_name(&self, index: usize) -> &'static str {
        match (self.wishes.rails, index) {
            (Rails::TopBottom, 0) => "the top rail",
            (Rails::TopBottom, _) => "the bottom rail",
            (Rails::LeftRight, 0) => "the left rail",
            (Rails::LeftRight, _) => "the right rail",
            (Rails::Frame | Rails::None, _) => "the frame",
        }
    }

    /// What the tabs of the boards end at, for each rail. With V-cuts the rails are
    /// one with the boards.
    pub(super) fn rails(&self) -> Vec<Outline> {
        let inner = self.grid.grown(self.wishes.gap_mm);
        let strip = |window: Window| rectangle(window.center(), window.width(), window.height());
        let outer = self.window;
        match self.wishes.rails {
            Rails::None => Vec::new(),
            Rails::Frame => vec![round_rect(
                inner.center(),
                inner.width(),
                inner.height(),
                CORNER_MM.min(self.wishes.gap_mm),
                0.0,
            )],
            Rails::TopBottom => vec![
                strip(Window {
                    y_max: inner.y_min,
                    ..outer
                }),
                strip(Window {
                    y_min: inner.y_max,
                    ..outer
                }),
            ],
            Rails::LeftRight => vec![
                strip(Window {
                    x_max: inner.x_min,
                    ..outer
                }),
                strip(Window {
                    x_min: inner.x_max,
                    ..outer
                }),
            ],
        }
    }

    /// From edge to edge of the panel, those from left to right first.
    pub(super) fn v_cuts(&self) -> Vec<(Point, Point)> {
        if self.wishes.cut != Cut::VCut {
            return Vec::new();
        }
        let lines = |count: usize, size: f64, start: f64, (first, last): (Side, Side)| {
            let has = move |index: usize| match index {
                0 => self.wishes.rails.has(first),
                index if index == count => self.wishes.rails.has(last),
                _ => true,
            };
            let lines = (0..=count).filter(move |index| has(*index));
            lines.map(move |index| start + size * index as f64)
        };
        let (board, all) = (self.board, self.window);
        let level = lines(
            self.wishes.rows,
            board.height(),
            board.y_min,
            (Side::Top, Side::Bottom),
        );
        let upright = lines(
            self.wishes.columns,
            board.width(),
            board.x_min,
            (Side::Left, Side::Right),
        );
        let level = level.map(|y| (Point::new(all.x_min, y), Point::new(all.x_max, y)));
        let upright = upright.map(|x| (Point::new(x, all.y_min), Point::new(x, all.y_max)));
        level.chain(upright).collect()
    }

    /// The two sides with the marks. A frame has them at the top and the bottom.
    fn marked(&self) -> Option<[Side; 2]> {
        let sides = match self.wishes.rails {
            Rails::None => return None,
            Rails::Frame | Rails::TopBottom => [Side::Top, Side::Bottom],
            Rails::LeftRight => [Side::Left, Side::Right],
        };
        let (from, to) = sides[0].span(self.window);
        let is_short = is_below(to - from, 2.0 * FIDUCIAL_IN_MM + FIDUCIAL_MASK_MM);
        (self.wishes.marks && !is_short).then_some(sides)
    }

    /// A place in the rail on a side, so far from the edge of the panel and so
    /// far from the start or the end of the rail.
    fn in_rail(&self, side: Side, from_edge: f64, from_end: f64, is_start: bool) -> Point {
        let (from, to) = side.span(self.window);
        let along = if is_start {
            from + from_end
        } else {
            to - from_end
        };
        side.place(self.window, along, -from_edge)
    }

    /// Three of them, so that a panel that lies the wrong way around is noticed.
    /// None when the rail is too narrow for them.
    pub fn fiducials(&self) -> Vec<Point> {
        let least = FIDUCIAL_EDGE_MM + FIDUCIAL_MASK_MM / 2.0;
        let is_narrow = is_below(self.wishes.rail_mm, least);
        let Some([one, other]) = self.marked().filter(|_| !is_narrow) else {
            return Vec::new();
        };
        [(one, true), (one, false), (other, true)]
            .map(|(side, is_start)| self.in_rail(side, FIDUCIAL_EDGE_MM, FIDUCIAL_IN_MM, is_start))
            .to_vec()
    }

    /// One at each corner, in the middle of the rail.
    pub fn tooling(&self) -> Vec<Point> {
        let is_narrow = is_below(self.wishes.rail_mm, super::TOOLING_MM + 1.0);
        let sides = self.marked().filter(|_| !is_narrow);
        let sides = sides.into_iter().flatten();
        let ends = sides.flat_map(|side| [(side, true), (side, false)]);
        ends.map(|(side, is_start)| {
            self.in_rail(side, self.wishes.rail_mm / 2.0, TOOLING_IN_MM, is_start)
        })
        .collect()
    }
}

/// How many boards are beside each other across a side, and what a person calls
/// one line of the others.
fn lines(wishes: &Wishes, side: Side) -> (usize, &'static str) {
    match side.is_level() {
        true => (wishes.rows, "row"),
        false => (wishes.columns, "column"),
    }
}

/// The half in which `outside` would look inward. Of an odd number the one in the
/// middle stays as it is. When every second one was turned, both ends would
/// show the same side only with an even number, and parts that reach over that
/// side would meet each other in between.
fn is_turned(wishes: &Wishes, row: usize, column: usize) -> bool {
    let Some(side) = wishes.outside else {
        return false;
    };
    let count = lines(wishes, side).0;
    let own = if side.is_level() { row } else { column };
    match side {
        Side::Right | Side::Bottom => own < count / 2,
        Side::Left | Side::Top => own >= count - count / 2,
    }
}

/// Windows of these sizes in rows, one after the other, with one rail between two:
/// the size of it all, and the upper left corner of each. Of all ways to break
/// them into rows it is the smallest one, and of equal ones that with the fewest
/// rows.
fn in_rows(sizes: &[(f64, f64)], rail: f64) -> ((f64, f64), Vec<Point>) {
    let placed = |breaks: usize| {
        let mut corners = Vec::with_capacity(sizes.len());
        let (mut width, mut height) = (0.0_f64, 0.0_f64);
        let (mut x, mut y) = (0.0, 0.0);
        for (index, size) in sizes.iter().enumerate() {
            if index > 0 && breaks & (1 << (index - 1)) != 0 {
                (x, y) = (0.0, height - rail);
            }
            corners.push(Point::new(x, y));
            width = width.max(x + size.0);
            height = height.max(y + size.1);
            x += size.0 - rail;
        }
        ((width, height), corners)
    };
    let area = |((width, height), _): &((f64, f64), Vec<Point>)| (width * height * 100.0).round();
    let mut ways: Vec<usize> = (0..1 << (sizes.len() - 1)).collect();
    ways.sort_by_key(|breaks| breaks.count_ones());
    let ways = ways.into_iter().map(placed);
    let best = ways.min_by(|one, other| area(one).total_cmp(&area(other)));
    best.unwrap_or_default()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Beside {
    Copy(usize),
    Rail(usize),
}

/// Whether V-cuts can go along all sides of an outline.
pub(super) fn is_rectangle(rim: &Rim) -> Result<(), PanelError> {
    let mut windows = rim.pieces().iter().map(|piece| piece.window());
    let first = windows.next().ok_or(PanelError::NoRectangle("is empty"))?;
    let around = windows.fold(first, |one, other| Window {
        x_min: one.x_min.min(other.x_min),
        x_max: one.x_max.max(other.x_max),
        y_min: one.y_min.min(other.y_min),
        y_max: one.y_max.max(other.y_max),
    });
    for piece in rim.pieces() {
        if piece.mid.is_some() {
            return Err(PanelError::NoRectangle("has round corners or sides"));
        }
        let own = piece.window();
        let lies_on =
            |a: f64, b: f64, side: f64| (a - side).abs() < SAME_MM && (b - side).abs() < SAME_MM;
        let is_side = lies_on(own.x_min, own.x_max, around.x_min)
            || lies_on(own.x_min, own.x_max, around.x_max)
            || lies_on(own.y_min, own.y_max, around.y_min)
            || lies_on(own.y_min, own.y_max, around.y_max);
        if !is_side {
            return Err(PanelError::NoRectangle(
                "has other sides than four straight ones",
            ));
        }
    }
    Ok(())
}

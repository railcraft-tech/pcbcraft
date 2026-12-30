//! What is drawn, and which of it stands on which page.

use std::rc::Rc;

use super::fonts::Face;
use super::style::{Color, HEIGHT};

/// One thing that is drawn. `y` grows downward.
#[derive(Debug, Clone, PartialEq)]
pub enum Mark {
    Text {
        x: f32,
        baseline: f32,
        text: String,
        face: Face,
        slanted: bool,
        size: f32,
        color: Color,
    },
    Fill {
        area: Area,
        color: Color,
    },
    Picture {
        area: Area,
        /// Which one, in the order in which they were given.
        picture: usize,
    },
    Link {
        area: Area,
        to: Goal,
    },
    /// Where the heading with this number stands.
    Heading {
        y: f32,
        heading: usize,
    },
    /// The page of a heading, with its last digit at `right`.
    PageOf {
        right: f32,
        baseline: f32,
        heading: usize,
    },
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Area {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Goal {
    Web(String),
    Heading(usize),
}

impl Mark {
    pub fn fill(x: f32, y: f32, width: f32, height: f32, color: Color) -> Self {
        let area = Area {
            x,
            y,
            width,
            height,
        };
        Self::Fill { area, color }
    }

    pub fn shift(&mut self, right: f32, down: f32) {
        match self {
            Self::Text { x, baseline, .. } => {
                *x += right;
                *baseline += down;
            }
            Self::PageOf {
                right: x, baseline, ..
            } => {
                *x += right;
                *baseline += down;
            }
            Self::Fill { area, .. } | Self::Picture { area, .. } | Self::Link { area, .. } => {
                area.x += right;
                area.y += down;
            }
            Self::Heading { y, .. } => *y += down,
        }
    }

    /// Makes one of two fills that touch. A viewer shows a fine line between them.
    fn joins(&mut self, other: &Self) -> bool {
        let (
            Self::Fill { area, color },
            Self::Fill {
                area: next,
                color: other,
            },
        ) = (self, other)
        else {
            return false;
        };
        let is_close = |one: f32, other: f32| (one - other).abs() < 0.01;
        let is_below = is_close(area.y + area.height, next.y);
        let is_same = is_close(area.x, next.x) && is_close(area.width, next.width);
        if color == other && is_below && is_same {
            area.height += next.height;
            return true;
        }
        false
    }
}

/// Something that stays on one page, for example a line, a picture with its
/// caption, or a row of a table.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Piece {
    pub height: f32,
    /// The room above it, unless it is the first on its page.
    pub above: f32,
    /// The next piece stands on the same page.
    pub keeps_next: bool,
    pub begins_page: bool,
    pub marks: Vec<Mark>,
    /// Comes again above this piece when it is the first on its page.
    pub head: Option<Rc<Piece>>,
}

impl Piece {
    pub fn new(height: f32, marks: Vec<Mark>) -> Self {
        Self {
            height,
            marks,
            ..Self::default()
        }
    }

    pub fn shift(&mut self, right: f32, down: f32) {
        for mark in &mut self.marks {
            mark.shift(right, down);
        }
        if let Some(head) = self.head.as_mut().filter(|_| right != 0.0) {
            Rc::make_mut(head).shift(right, 0.0);
        }
    }
}

/// The marks of each page, with `y` from the top of its text.
pub fn paginate(pieces: Vec<Piece>) -> Vec<Vec<Mark>> {
    let mut pages = Pages::default();
    let mut pieces = pieces.into_iter().peekable();
    while let Some(first) = pieces.next() {
        let mut group = vec![first];
        while group.last().is_some_and(|last| last.keeps_next) {
            let Some(next) = pieces.next_if(|next| !next.begins_page) else {
                break;
            };
            group.push(next);
        }
        if group[0].begins_page || !pages.has_room(&group) {
            pages.end_page();
        }
        for piece in group {
            // Only a group that is higher than a page is taken apart.
            if !pages.has_room(std::slice::from_ref(&piece)) {
                pages.end_page();
            }
            pages.put(piece);
        }
    }
    pages.end_page();
    pages.done
}

#[derive(Default)]
struct Pages {
    done: Vec<Vec<Mark>>,
    open: Vec<Mark>,
    y: f32,
}

impl Pages {
    fn is_empty(&self) -> bool {
        self.y == 0.0
    }

    /// Whether `group` fits below what is there. On an empty page there is no more
    /// room to be had.
    fn has_room(&self, group: &[Piece]) -> bool {
        let height: f32 = group.iter().map(|piece| piece.above + piece.height).sum();
        self.is_empty() || self.y + height <= HEIGHT
    }

    fn put(&mut self, mut piece: Piece) {
        let head = piece.head.take();
        match head {
            Some(head) if self.is_empty() => self.put(Rc::unwrap_or_clone(head)),
            _ if self.is_empty() => {}
            _ => self.y += piece.above,
        }
        piece.shift(0.0, self.y);
        self.y += piece.height;
        for mark in piece.marks {
            if !self.open.iter_mut().rev().any(|own| own.joins(&mark)) {
                self.open.push(mark);
            }
        }
    }

    fn end_page(&mut self) {
        if !self.is_empty() {
            self.done.push(std::mem::take(&mut self.open));
            self.y = 0.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A piece that can be found again by its number.
    fn piece(height: f32, heading: usize) -> Piece {
        Piece::new(height, vec![Mark::Heading { y: 0.0, heading }])
    }

    fn numbers(pages: &[Vec<Mark>]) -> Vec<Vec<usize>> {
        let number = |mark: &Mark| match mark {
            Mark::Heading { heading, .. } => Some(*heading),
            _ => None,
        };
        let page = |page: &Vec<Mark>| page.iter().filter_map(number).collect();
        pages.iter().map(page).collect()
    }

    #[test]
    fn a_heading_goes_to_the_next_page_with_what_it_belongs_to() {
        let mut heading = piece(20.0, 1);
        heading.keeps_next = true;
        let pieces = vec![
            piece(HEIGHT - 40.0, 0),
            heading,
            piece(30.0, 2),
            piece(9.0, 3),
        ];
        assert_eq!(numbers(&paginate(pieces)), [vec![0], vec![1, 2, 3]]);
    }

    #[test]
    fn what_is_higher_than_a_page_is_taken_apart_and_ends() {
        let mut long: Vec<Piece> = (0..5).map(|at| piece(HEIGHT * 0.4, at)).collect();
        long.iter_mut().for_each(|piece| piece.keeps_next = true);
        assert_eq!(numbers(&paginate(long)), [vec![0, 1], vec![2, 3], vec![4]]);
        assert_eq!(paginate(vec![piece(HEIGHT * 3.0, 0)]).len(), 1);
    }

    #[test]
    fn a_file_begins_a_page_and_the_room_above_the_first_piece_is_left_out() {
        let mut second = piece(10.0, 1);
        second.begins_page = true;
        second.above = 30.0;
        let pages = paginate(vec![piece(10.0, 0), second]);
        assert_eq!(pages[1], [Mark::Heading { y: 0.0, heading: 1 }]);
    }

    #[test]
    fn a_head_comes_again_on_each_page() {
        let head = Rc::new(piece(10.0, 99));
        let mut first = piece(10.0, 99);
        first.keeps_next = true;
        let rows = (0..4).map(|at| Piece {
            head: Some(head.clone()),
            ..piece(HEIGHT * 0.4, at)
        });
        let pages = paginate(std::iter::once(first).chain(rows).collect());
        assert_eq!(numbers(&pages), [vec![99, 0, 1], vec![99, 2, 3]]);
        assert!(matches!(pages[1][1], Mark::Heading { y, .. } if y == 10.0));
    }

    #[test]
    fn fills_that_touch_become_one() {
        let fill = |height| Piece::new(height, vec![Mark::fill(0.0, 0.0, 50.0, height, [0; 3])]);
        let pages = paginate(vec![fill(10.0), fill(20.0)]);
        assert_eq!(pages, [[Mark::fill(0.0, 0.0, 50.0, 30.0, [0; 3])]]);
    }
}

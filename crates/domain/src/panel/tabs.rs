//! The tabs that hold the copies, and the outlines opened where they are.

use super::layout::Beside;
use super::{Layout, PanelError, Places, Side, BITE_MM, BITE_PITCH_MM};
use crate::geometry::{distance, outline_window, polygon, window_gap, Piece, Point, Rim, Window};

/// So much an edge may slope or bend below a tab. More is a corner or a notch.
const UNEVEN_MM: f64 = 1.0;
const STRIP_MM: f64 = 1e-3;
/// So much room a cutter needs beside a tab.
const BESIDE_MM: f64 = 1.0;
const BESIDE_STEPS: usize = 5;

/// Where a tab stands on an edge.
#[derive(Debug, Clone, PartialEq)]
pub struct Foot {
    /// The edge below the tab, which is not milled.
    pub edge: Vec<Piece>,
    /// Its two ends, by the smaller place along the side first.
    ends: [Point; 2],
    /// The stretch of the rim.
    stretch: (f64, f64),
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tab {
    /// Index of the copy that it was made for.
    pub copy: usize,
    pub side: Side,
    /// The middle of the tab.
    pub at: Point,
    /// The rows of holes, one at each board.
    pub bites: Vec<Vec<Point>>,
}

impl Tab {
    pub fn holes(&self) -> impl Iterator<Item = Point> + '_ {
        self.bites.iter().flatten().copied()
    }
}

impl Foot {
    /// Where a tab stands on `rim` that comes from `start` towards `toward`.
    /// `side` says in which direction it is `width` wide.
    fn find(
        rim: &Rim,
        side: Side,
        start: Point,
        toward: Point,
        width: f64,
    ) -> Result<Self, &'static str> {
        let half = width / 2.0;
        let beside = |by: f64| {
            if side.is_level() {
                Point::new(start.x + by, start.y)
            } else {
                Point::new(start.x, start.y + by)
            }
        };
        let hit = |by: f64| rim.hit(beside(by), toward).ok_or("the board ends there");
        let (one, other) = (hit(-half)?, hit(half)?);
        // The cutter needs room beside the tab, and a side of the tab may not lie
        // on another edge.
        let nearest = distance(beside(-half), one.at).min(distance(beside(half), other.at));
        let steps = (1..=BESIDE_STEPS).map(|step| step as f64 / BESIDE_STEPS as f64 * BESIDE_MM);
        for by in steps.flat_map(|step| [-half - step, half + step]) {
            let beside = beside(by);
            let wall = rim.hit(beside, toward);
            if wall.is_some_and(|wall| distance(beside, wall.at) < nearest - UNEVEN_MM) {
                return Err("the edge has a notch or a corner");
            }
        }
        let middle = side.along(start);
        let is_below = |edge: &[Piece]| {
            edge.iter().all(|piece| {
                let (from, to) = side.span(piece.window());
                from >= middle - half - STRIP_MM && to <= middle + half + STRIP_MM
            })
        };
        let ways = [(one.along, other.along), (other.along, one.along)];
        let mut ways = ways
            .into_iter()
            .map(|(from, to)| (rim.between(from, to), (from, to)));
        let (edge, stretch) = ways
            .find(|(edge, _)| is_below(edge))
            .ok_or("the edge has a notch or a corner")?;
        // How far the edge comes out and goes back.
        let across = if side.is_level() {
            Side::Left
        } else {
            Side::Top
        };
        let spans = edge.iter().map(|piece| across.span(piece.window()));
        let (from, to) = spans.fold((f64::MAX, f64::MIN), |(from, to), own| {
            (from.min(own.0), to.max(own.1))
        });
        if to - from > UNEVEN_MM {
            return Err("the edge has a notch or a corner");
        }
        Ok(Self {
            edge,
            ends: [one.at, other.at],
            stretch,
        })
    }

    /// The foot of a tab at a side of the board itself.
    pub fn on_board(
        layout: &Layout,
        rim: &Rim,
        side: Side,
        along: f64,
    ) -> Result<Self, PanelError> {
        let gap = layout.wishes.gap_mm;
        let start = side.place(layout.board, along, gap / 2.0);
        let out = side.out();
        let toward = Point::new(-out.x, -out.y);
        Self::find(rim, side, start, toward, layout.wishes.tab_mm).map_err(|why| {
            PanelError::NoFoot {
                side: side.as_str(),
                at: along,
                why,
            }
        })
    }

    /// The middles of the holes along the edge, moved out so that they reach
    /// only `into` the board.
    pub fn bites(&self, side: Side, into: f64, by: Point) -> Vec<Point> {
        let length: f64 = self.edge.iter().map(Piece::length).sum();
        let count = ((length / BITE_PITCH_MM + 1e-6).floor() as usize).max(2);
        let out = side.out();
        let away = BITE_MM / 2.0 - into.clamp(0.0, BITE_MM / 2.0);
        let place = |index: usize| {
            let mut left = length * (index as f64 + 0.5) / count as f64;
            for piece in &self.edge {
                let own = piece.length();
                if left <= own {
                    return piece.at(left / own);
                }
                left -= own;
            }
            self.ends[1]
        };
        (0..count)
            .map(place)
            .map(|at| Point::new(at.x + out.x * away + by.x, at.y + out.y * away + by.y))
            .collect()
    }
}

/// The outlines of all boards and rails with the tabs between them, and the tabs.
pub(super) fn opened(
    layout: &Layout,
    rim: &Rim,
    places: &Places,
    into: f64,
) -> Result<(Vec<Piece>, Vec<Tab>), PanelError> {
    let rails = layout.rails();
    let facing: Vec<Rim> = rails.iter().map(|rail| Rim::of(&rail.facing)).collect();
    let boards = layout.copies.len();
    let index_of = |beside: Beside| match beside {
        Beside::Copy(copy) => copy,
        Beside::Rail(rail) => boards + rail,
    };
    // What is cut out of each board, and then of each rail.
    let mut stretches: Vec<Vec<(f64, f64)>> = vec![Vec::new(); boards + rails.len()];
    let mut held = Groups::new(boards + rails.len());
    let (mut lines, mut tabs) = (Vec::new(), Vec::new());
    let mut taken: Vec<Window> = Vec::new();
    for side in Side::ALL {
        for &along in places.on(side) {
            if !layout.is_held(side) {
                continue;
            }
            let foot = Foot::on_board(layout, rim, side, along)?;
            for (index, copy) in layout.copies.iter().enumerate() {
                let Some(beside) = layout.beside(copy, side) else {
                    continue;
                };
                stretches[index].push(foot.stretch);
                held.join(index, index_of(beside));
                // The board below or on the right has made this tab already.
                let is_known =
                    matches!(beside, Beside::Copy(_)) && matches!(side, Side::Bottom | Side::Right);
                if is_known {
                    continue;
                }
                let by = copy.by;
                let start = side.place(layout.board, along, layout.wishes.gap_mm / 2.0);
                let start = Point::new(start.x + by.x, start.y + by.y);
                let mut bites = vec![foot.bites(side, into, by)];
                let far = match beside {
                    Beside::Copy(other) => {
                        let back = side.opposite();
                        let far = Foot::on_board(layout, rim, back, along)?;
                        let by = layout.copies[other].by;
                        bites.push(far.bites(back, into, by));
                        far.ends.map(|end| Point::new(end.x + by.x, end.y + by.y))
                    }
                    Beside::Rail(rail) => {
                        let width = layout.wishes.tab_mm;
                        let far = Foot::find(&facing[rail], side, start, side.out(), width);
                        let far = far.map_err(|why| PanelError::NoFoot {
                            side: side.as_str(),
                            at: along,
                            why,
                        })?;
                        stretches[boards + rail].push(far.stretch);
                        far.ends
                    }
                };
                let near = foot.ends.map(|end| Point::new(end.x + by.x, end.y + by.y));
                let own = outline_window(&polygon(&[near[0], near[1], far[1], far[0]]));
                if taken.iter().any(|other| window_gap(*other, own) <= 0.0) {
                    return Err(PanelError::TabsMeet);
                }
                taken.push(own);
                lines.extend([0, 1].map(|end| Piece::line(near[end], far[end])));
                tabs.push(Tab {
                    copy: index,
                    side,
                    at: start,
                    bites,
                });
            }
        }
    }
    let pieces = held.count();
    if pieces > 1 {
        return Err(PanelError::Loose(pieces));
    }
    for (index, stretches) in stretches.iter().enumerate() {
        let left = match index.checked_sub(boards) {
            None => {
                let by = layout.copies[index].by;
                let left = rim.without(stretches);
                left.map(|left| left.iter().map(|own| own.moved(by)).collect())
            }
            Some(rail) => facing[rail].without(stretches),
        };
        lines.extend(left.ok_or(PanelError::TabsMeet)?);
    }
    let outside = rails.iter().filter_map(|rail| rail.outside.as_ref());
    lines.extend(outside.flat_map(|own| Rim::of(own).pieces().to_vec()));
    Ok((lines, tabs))
}

/// What hangs together.
struct Groups(Vec<usize>);

impl Groups {
    fn new(count: usize) -> Self {
        Self((0..count).collect())
    }

    fn first(&self, mut one: usize) -> usize {
        while self.0[one] != one {
            one = self.0[one];
        }
        one
    }

    fn join(&mut self, one: usize, other: usize) {
        let (one, other) = (self.first(one), self.first(other));
        self.0[one] = other;
    }

    fn count(&self) -> usize {
        let own = self.0.iter().enumerate();
        own.filter(|(index, first)| index == *first).count()
    }
}

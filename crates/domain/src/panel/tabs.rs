//! The tabs that hold the copies, and the outlines opened where they are.

use std::collections::BTreeMap;

use super::layout::Beside;
use super::{Copy, Layout, Names, PanelError, Places, Side, BITE_MM, BITE_PITCH_MM};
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
    /// Index of the copy that it was made for, and the side of the board there.
    pub copy: usize,
    pub side: Side,
    /// The copy that it goes to, and the side of the board there. A rail is `None`.
    pub other: Option<(usize, Side)>,
    /// The middle of the tab in the panel.
    pub at: Point,
    /// The rows of holes, one at each board.
    pub bites: Vec<Vec<Point>>,
}

impl Tab {
    /// The copies that it holds, and at which side of each.
    pub fn ends(&self) -> impl Iterator<Item = (usize, Side)> {
        std::iter::once((self.copy, self.side)).chain(self.other)
    }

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

    /// The ends as they are in the panel, by the smaller place first.
    fn ends_in(&self, copy: &Copy) -> [Point; 2] {
        let [one, other] = self.ends.map(|end| copy.place(end));
        match copy.is_turned {
            true => [other, one],
            false => [one, other],
        }
    }

    /// The middles of the holes along the edge, moved out so that they reach
    /// only `into` the board.
    pub fn bites(&self, side: Side, into: f64) -> Vec<Point> {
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
            .map(|at| Point::new(at.x + out.x * away, at.y + out.y * away))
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
                let start = side.place(layout.board, along, layout.wishes.gap_mm / 2.0);
                let start = copy.place(start);
                // The side as it is in the panel.
                let shown = copy.side(side);
                let mut other = None;
                if let Beside::Copy(own) = beside {
                    let of = &layout.copies[own];
                    let back = of.side(shown.opposite());
                    let Some(along) = places.find(back, back.along(of.on_board(start))) else {
                        continue;
                    };
                    other = Some((own, back, along));
                }
                stretches[index].push(foot.stretch);
                held.join(index, index_of(beside));
                // The board below or on the right makes this tab.
                if other.is_some() && matches!(shown, Side::Bottom | Side::Right) {
                    continue;
                }
                let on_panel = |holes: Vec<Point>, copy: &Copy| -> Vec<Point> {
                    holes.into_iter().map(|hole| copy.place(hole)).collect()
                };
                let mut bites = vec![on_panel(foot.bites(side, into), copy)];
                let far = match beside {
                    Beside::Copy(_) => {
                        let Some((own, back, along)) = other else {
                            continue;
                        };
                        let far = Foot::on_board(layout, rim, back, along)?;
                        let own = &layout.copies[own];
                        bites.push(on_panel(far.bites(back, into), own));
                        far.ends_in(own)
                    }
                    Beside::Rail(rail) => {
                        let width = layout.wishes.tab_mm;
                        let far = Foot::find(&facing[rail], shown, start, shown.out(), width);
                        let far = far.map_err(|why| PanelError::NoFoot {
                            side: side.as_str(),
                            at: along,
                            why,
                        })?;
                        stretches[boards + rail].push(far.stretch);
                        far.ends
                    }
                };
                let near = foot.ends_in(copy);
                let own = outline_window(&polygon(&[near[0], near[1], far[1], far[0]]));
                if taken.iter().any(|other| window_gap(*other, own) <= 0.0) {
                    return Err(PanelError::TabsMeet);
                }
                taken.push(own);
                lines.extend([0, 1].map(|end| Piece::line(near[end], far[end])));
                tabs.push(Tab {
                    copy: index,
                    side,
                    other: other.map(|(own, back, _)| (own, back)),
                    at: start,
                    bites,
                });
            }
        }
    }
    let pieces = held.groups();
    if pieces.len() > 1 {
        return Err(PanelError::Loose {
            pieces: told(layout, &pieces),
            meeting: meeting(layout),
        });
    }
    for (index, stretches) in stretches.iter().enumerate() {
        let left = match index.checked_sub(boards) {
            None => {
                let copy = &layout.copies[index];
                let place = |own: &Piece| own.placed(|at| copy.place(at));
                let left = rim.without(stretches);
                left.map(|left| left.iter().map(place).collect())
            }
            Some(rail) => facing[rail].without(stretches),
        };
        lines.extend(left.ok_or(PanelError::TabsMeet)?);
    }
    let outside = rails.iter().filter_map(|rail| rail.outside.as_ref());
    lines.extend(outside.flat_map(|own| Rim::of(own).pieces().to_vec()));
    Ok((lines, tabs))
}

/// Which places of two boards lie at each other.
fn meeting(layout: &Layout) -> String {
    let mut told = Vec::new();
    if layout.meets_opposite(Side::Left) {
        told.push("the left side of one is at the right side of the other".to_string());
    }
    if let Some(seam) = layout.seam() {
        let (side, (from, to)) = (seam.as_str(), seam.span(layout.board));
        told.push(format!(
            "the {side} side of a turned one is at the {side} side of the other, upside down, so a place there and its place across add up to {:.2}",
            from + to
        ));
    }
    told.join(", and ")
}

/// The pieces that a panel falls into, those with a rail first: `3 pieces: the
/// frame with B1; B2; B3`.
fn told(layout: &Layout, pieces: &[Vec<usize>]) -> String {
    const LISTED: usize = 6;
    let names = Names::of(layout.copies.len());
    let some = |own: Vec<String>, word: &str| match own.len().checked_sub(LISTED) {
        Some(more @ 1..) => format!("{}, and {more} more", own[..LISTED].join(word)),
        _ => own.join(word),
    };
    let piece = |own: &Vec<usize>| {
        let (boards, rails): (Vec<usize>, Vec<usize>) =
            own.iter().partition(|index| **index < layout.copies.len());
        let boards = boards.iter().map(|index| layout.copies[*index].name(names));
        let boards = some(boards.collect(), ", ");
        let rails = rails
            .iter()
            .map(|index| layout.rail_name(index - layout.copies.len()));
        let rails = rails.collect::<Vec<_>>().join(" and ");
        match (rails.is_empty(), boards.is_empty()) {
            (true, _) => boards,
            (false, true) => rails,
            (false, false) => format!("{rails} with {boards}"),
        }
    };
    let mut pieces: Vec<&Vec<usize>> = pieces.iter().collect();
    let rail = |own: &[usize]| {
        own.iter()
            .copied()
            .find(|index| *index >= layout.copies.len())
    };
    pieces.sort_by_key(|own| (rail(own).is_none(), rail(own), own[0]));
    let listed = pieces.iter().map(|own| piece(own)).collect();
    format!("{} pieces: {}", pieces.len(), some(listed, "; "))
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

    fn groups(&self) -> Vec<Vec<usize>> {
        let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
        for index in 0..self.0.len() {
            groups.entry(self.first(index)).or_default().push(index);
        }
        groups.into_values().collect()
    }
}

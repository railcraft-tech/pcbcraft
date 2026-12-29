//! Where the tabs go: away from parts, copper, and holes, and at the same places
//! on every copy.

use std::collections::BTreeSet;

use pcbcraft_domain::fab::FabProfile;
use pcbcraft_domain::geometry::{
    filled_separation, outline_window, overlap_depth, rectangle, window_gap, BoardGeometry,
    ClearanceRules, Outline, Point, Rim, Source, Window,
};
use pcbcraft_domain::panel::{Edges, Foot, Layout, Panel, PanelError, Places, Side, BITE_MM};

use crate::validate::body_shapes;

/// One tab for each side, and one more for every so many millimetres.
const EVERY_MM: f64 = 55.0;
const STEP_MM: f64 = 0.5;
/// From the end of a tab to a corner of the board, and to the next tab.
const APART_MM: f64 = 1.0;
/// Breaking a tab bends the board. Capacitors crack first.
const TO_PART_MM: f64 = 3.0;
const TO_CAPACITOR_MM: f64 = 5.0;
/// A board up to this size is held well enough by two sides.
const SMALL_MM: f64 = 30.0;
/// So far an edge may be behind the side of the board without a longer tab.
const UNEVEN_MM: f64 = 1.0;
/// A tab that reaches farther back would be a spring.
const DEEPEST_MM: f64 = 15.0;
/// Farther from it nothing matters to a tab.
const NEAR_MM: f64 = 8.0;
/// A part may lie so far over the edge at a tab. Many are drawn up to the edge.
const OVER_MM: f64 = 0.1;
/// From a hole without copper to copper, when neither the project nor the
/// fabricator asks for more.
const TO_COPPER_MM: f64 = 0.2;
const TO_HOLE_MM: f64 = 0.25;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TabSides {
    Auto,
    All,
    TopBottom,
    LeftRight,
}

/// Something near an edge of the board.
struct Obstacle {
    kind: Kind,
    outline: Outline,
    window: Window,
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
enum Kind {
    Copper,
    Hole,
    /// What the part looks like from above.
    Body(String),
}

/// The part nearest to a tab.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Near {
    pub part: String,
    pub mm: f64,
}

#[derive(Debug, Clone)]
struct Spot {
    along: f64,
    /// 1 when every part is as far away as it should be.
    score: f64,
    /// How far the holes may go into the board.
    into: f64,
    near: Option<Near>,
}

pub(super) struct Placed {
    pub panel: Panel,
    pub places: Places,
    pub into_mm: f64,
    /// The part nearest to the tabs of each place, by the smaller of both sides.
    pub near: Vec<(Side, f64, Option<Near>)>,
    pub notes: Vec<String>,
}

pub(super) struct Finder<'a> {
    layout: &'a Layout,
    edges: &'a Edges,
    rim: Rim,
    obstacles: Vec<Obstacle>,
    hole_to_copper: f64,
    hole_to_hole: f64,
}

/// What was found on two opposite sides.
struct Pair {
    side: Side,
    spots: Vec<Spot>,
    /// So many tabs should be on each side.
    wanted: usize,
    /// What was in the way where none fits.
    blockers: BTreeSet<String>,
}

impl<'a> Finder<'a> {
    pub fn new(
        layout: &'a Layout,
        edges: &'a Edges,
        board: &BoardGeometry,
        rules: Option<&ClearanceRules>,
        fab: &FabProfile,
    ) -> Self {
        let of_fab = fab.hole_to_copper.map_or(TO_COPPER_MM, |own| own.npth_mm);
        Self {
            layout,
            edges,
            rim: Rim::of(&edges.outline),
            obstacles: obstacles(board),
            hole_to_copper: rules
                .map_or(0.0, |rules| rules.min_hole_clearance)
                .max(of_fab),
            hole_to_hole: rules
                .map_or(0.0, |rules| rules.min_hole_to_hole)
                .max(TO_HOLE_MM),
        }
    }

    pub fn place(&self, sides: TabSides) -> Result<Placed, String> {
        let level = self.pair(Side::Top);
        let upright = self.pair(Side::Left);
        let is_small = self.layout.board.longer_side() <= SMALL_MM;
        let score = |pair: &Pair| pair.spots.iter().map(|spot| spot.score).fold(1.0, f64::min);
        let is_level_better = match (level.is_full(), upright.is_full()) {
            (true, false) => true,
            (false, true) => false,
            _ => score(&level) >= score(&upright),
        };
        let one = if is_level_better {
            [(true, false), (false, true)]
        } else {
            [(false, true), (true, false)]
        };
        let all = (true, true);
        let ways = match sides {
            TabSides::All => vec![all],
            TabSides::TopBottom => vec![(true, false)],
            TabSides::LeftRight => vec![(false, true)],
            TabSides::Auto if is_small => vec![one[0], one[1], all],
            TabSides::Auto => vec![all, one[0], one[1]],
        };
        let mut why: Vec<String> = Vec::new();
        for (has_level, has_upright) in ways {
            let used: Vec<&Pair> = [(has_level, &level), (has_upright, &upright)]
                .into_iter()
                .filter(|(is_used, pair)| *is_used && self.is_held(pair.side))
                .map(|(_, pair)| pair)
                .collect();
            let empty = used.iter().filter(|pair| pair.spots.is_empty());
            let mut problems: Vec<String> = empty.map(|pair| pair.no_room()).collect();
            if problems.is_empty() {
                match self.built(&used) {
                    Ok(mut placed) => {
                        if sides == TabSides::Auto && !is_small && !(has_level && has_upright) {
                            let left_out = if has_level { &upright } else { &level };
                            placed.notes.push(left_out.no_room());
                        }
                        return Ok(placed);
                    }
                    Err(error) => problems.push(error.to_string()),
                }
            }
            for problem in problems {
                if !why.contains(&problem) {
                    why.push(problem);
                }
            }
        }
        Err(why.join("; "))
    }

    fn is_held(&self, side: Side) -> bool {
        self.layout.is_held(side) || self.layout.is_held(side.opposite())
    }

    fn built(&self, used: &[&Pair]) -> Result<Placed, PanelError> {
        let mut places = Places::default();
        let (mut near, mut notes) = (Vec::new(), Vec::new());
        let mut into = BITE_MM / 2.0;
        let mut close = BTreeSet::new();
        for pair in used {
            let own = pair.spots.iter().map(|spot| spot.along).collect();
            if pair.side.is_level() {
                places.level = own;
            } else {
                places.upright = own;
            }
            for spot in &pair.spots {
                into = into.min(spot.into);
                if let Some(near) = spot.near.as_ref().filter(|_| spot.score < 1.0) {
                    let Near { part, mm } = near;
                    close.insert(format!("{part} ({mm:.1} mm)"));
                }
                near.push((pair.side, spot.along, spot.near.clone()));
            }
            if pair.spots.len() < pair.wanted {
                notes.push(format!(
                    "{} of {} tabs fit at the {} and {}; in the way: {}",
                    pair.spots.len(),
                    pair.wanted,
                    pair.side.as_str(),
                    pair.side.opposite().as_str(),
                    pair.blocked_by()
                ));
            }
        }
        if !close.is_empty() {
            let close: Vec<String> = close.into_iter().collect();
            notes.push(format!(
                "parts near a tab, which bend with the board when it is broken off: {}. {TO_PART_MM} mm are better, and {TO_CAPACITOR_MM} mm for a capacitor",
                close.join(", ")
            ));
        }
        // To a hundredth, so that rounding brings no hole nearer.
        let into = (into * 100.0 + 1e-6).floor() / 100.0;
        Ok(Placed {
            panel: Panel::build(self.layout, self.edges, &places, into)?,
            places,
            into_mm: into,
            near,
            notes,
        })
    }

    /// The best places for tabs on a side and on the one across from it.
    fn pair(&self, side: Side) -> Pair {
        let (from, to) = side.span(self.layout.board);
        let wanted = 1 + ((to - from) / EVERY_MM).floor() as usize;
        let span = (to - from) / wanted as f64;
        let free = (span / 2.0 - self.layout.wishes.tab_mm / 2.0 - APART_MM).max(0.0);
        let steps = (free / STEP_MM).floor() as i64;
        let (mut spots, mut blockers) = (Vec::new(), BTreeSet::new());
        for index in 0..wanted {
            let middle = from + span * (index as f64 + 0.5);
            let mut best: Option<Spot> = None;
            // From the middle outward, so an equal one nearer to the middle stays.
            let offsets = (0..=steps).flat_map(|step| [step, -step]);
            for offset in offsets {
                let along = middle + offset as f64 * STEP_MM;
                let along = (along * 1e4).round() / 1e4;
                match self.spot(side, along) {
                    Ok(spot) => {
                        let is_better = best
                            .as_ref()
                            .is_none_or(|best| spot.score > best.score + 1e-9);
                        if is_better {
                            best = Some(spot);
                        }
                    }
                    Err(blocker) => {
                        blockers.insert(blocker);
                    }
                }
                if best.as_ref().is_some_and(|best| best.score >= 1.0) {
                    break;
                }
            }
            spots.extend(best);
        }
        Pair {
            side,
            spots,
            wanted,
            blockers,
        }
    }

    /// A place on both sides, or what is in the way.
    fn spot(&self, side: Side, along: f64) -> Result<Spot, String> {
        let mut spot = Spot {
            along,
            score: 1.0,
            into: BITE_MM / 2.0,
            near: None,
        };
        for side in [side, side.opposite()] {
            if self.layout.is_held(side) {
                self.look(side, &mut spot)?;
            }
        }
        Ok(spot)
    }

    fn look(&self, side: Side, spot: &mut Spot) -> Result<(), String> {
        let foot = Foot::on_board(self.layout, &self.rim, side, spot.along);
        let foot = foot.map_err(|error| match error {
            PanelError::NoFoot { why, .. } => why.to_string(),
            other => other.to_string(),
        })?;
        let zero = Point::new(0.0, 0.0);
        let holes = foot.bites(side, 0.0, zero).into_iter();
        let holes: Vec<Outline> = holes
            .map(|center| Outline::Circle {
                center,
                radius: BITE_MM / 2.0,
            })
            .collect();
        // The tab itself, on which no part may lie. Where the edge steps back it
        // starts there, and a long one holds less.
        let half = self.layout.wishes.tab_mm / 2.0;
        let gap = self.layout.wishes.gap_mm;
        let depth = holes
            .iter()
            .map(|hole| depth(self.layout.board, side, hole))
            .fold(0.0, f64::max);
        let ends = [
            side.place(self.layout.board, spot.along - half, -depth),
            side.place(self.layout.board, spot.along + half, gap),
        ];
        let tab = Window {
            x_min: ends[0].x.min(ends[1].x),
            x_max: ends[0].x.max(ends[1].x),
            y_min: ends[0].y.min(ends[1].y),
            y_max: ends[0].y.max(ends[1].y),
        };
        let tab_outline = rectangle(tab.center(), tab.width(), tab.height());
        if depth > DEEPEST_MM {
            return Err("an edge far behind the side of the board".into());
        }
        if depth > UNEVEN_MM {
            spot.score = spot.score.min(gap / (gap + depth));
        }
        for own in &self.obstacles {
            if window_gap(own.window, tab) > NEAR_MM {
                continue;
            }
            let gaps = holes
                .iter()
                .map(|hole| filled_separation(hole, &own.outline).distance);
            let gap = gaps.fold(f64::INFINITY, f64::min);
            match &own.kind {
                Kind::Copper if gap < self.hole_to_copper => {
                    return Err("copper at the edge".into());
                }
                Kind::Copper => spot.into = spot.into.min(gap - self.hole_to_copper),
                Kind::Hole if gap < self.hole_to_hole + BITE_MM / 2.0 => {
                    return Err("a hole at the edge".into());
                }
                Kind::Hole => {}
                Kind::Body(part) => {
                    if overlap_depth(&tab_outline, &own.outline) > OVER_MM {
                        return Err(part.clone());
                    }
                    let wanted = if is_capacitor(part) {
                        TO_CAPACITOR_MM
                    } else {
                        TO_PART_MM
                    };
                    spot.score = spot.score.min(gap / wanted);
                    if spot.near.as_ref().is_none_or(|near| gap < near.mm) {
                        spot.near = Some(Near {
                            part: part.clone(),
                            mm: gap,
                        });
                    }
                }
            }
        }
        Ok(())
    }
}

impl Pair {
    fn is_full(&self) -> bool {
        self.spots.len() == self.wanted
    }

    fn blocked_by(&self) -> String {
        let names: Vec<&str> = self.blockers.iter().map(String::as_str).collect();
        match names.len() {
            0 => "nothing".into(),
            1..=6 => names.join(", "),
            count => format!("{}, and {} more", names[..6].join(", "), count - 6),
        }
    }

    fn no_room(&self) -> String {
        format!(
            "no tab at the {} and {}; in the way: {}",
            self.side.as_str(),
            self.side.opposite().as_str(),
            self.blocked_by()
        )
    }
}

/// How far behind the side of the window a hole at the edge is.
fn depth(board: Window, side: Side, hole: &Outline) -> f64 {
    let own = outline_window(hole);
    match side {
        Side::Top => own.y_max - board.y_min,
        Side::Bottom => board.y_max - own.y_min,
        Side::Left => own.x_max - board.x_min,
        Side::Right => board.x_max - own.x_min,
    }
}

fn is_capacitor(part: &str) -> bool {
    let rest = part.strip_prefix('C');
    rest.is_some_and(|rest| rest.starts_with(|own: char| own.is_ascii_digit()))
}

fn obstacles(board: &BoardGeometry) -> Vec<Obstacle> {
    let shapes = board.shapes.iter().filter_map(|shape| {
        let kind = match shape.source {
            Source::Hole => Kind::Hole,
            Source::Track | Source::Pad | Source::Via | Source::Zone | Source::Graphic
                if shape.layer.ends_with(".Cu") =>
            {
                Kind::Copper
            }
            _ => return None,
        };
        Some((kind, shape.occupied.clone()))
    });
    let bodies = body_shapes(board).into_iter();
    let bodies = bodies.flat_map(|(part, shapes)| {
        let own = shapes.into_iter();
        own.map(move |shape| (Kind::Body(part.clone()), shape.occupied.clone()))
    });
    shapes
        .chain(bodies)
        .map(|(kind, outline)| Obstacle {
            window: outline_window(&outline),
            kind,
            outline,
        })
        .collect()
}

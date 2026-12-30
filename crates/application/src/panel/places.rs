//! Where the tabs go: away from parts, copper, and holes, and at the same places
//! on every copy. Or where somebody wants them, when nothing is in the way there.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashSet};

use pcbcraft_domain::fab::FabProfile;
use pcbcraft_domain::geometry::{
    filled_separation, outline_window, overlap_depth, rectangle, window_gap, BoardGeometry,
    ClearanceRules, Outline, Point, Rim, Source, Window,
};
use pcbcraft_domain::panel::{Edges, Foot, Layout, Panel, PanelError, Places, Side, BITE_MM};

use super::hundredths;
use super::limits::listed;
use crate::validate::body_shapes;

/// One tab for each side, and one more for every so many millimetres.
const EVERY_MM: f64 = 55.0;
const STEP_MM: f64 = 0.5;
/// From the end of a tab to a corner of the board, and to the next tab.
const APART_MM: f64 = 1.0;
/// Breaking a tab bends the board. Ceramic capacitors crack first.
const TO_PART_MM: f64 = 3.0;
const TO_CERAMIC_MM: f64 = 5.0;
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

/// Which sides of a board have tabs.
#[derive(Debug, Clone, PartialEq)]
pub enum TabSides {
    /// Two that face each other for a small board, and all four for a larger one.
    Auto,
    /// These and no others.
    On(BTreeSet<Side>),
    /// No side is searched for a place: the tabs are here.
    At(Places),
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
    Body {
        part: String,
        is_ceramic: bool,
    },
}

/// A part near a tab.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Near {
    pub part: String,
    pub mm: f64,
    is_ceramic: bool,
}

impl Near {
    fn wanted_mm(&self) -> f64 {
        match self.is_ceramic {
            true => TO_CERAMIC_MM,
            false => TO_PART_MM,
        }
    }

    pub fn is_too_near(&self) -> bool {
        self.mm < self.wanted_mm()
    }

    /// What cracks first comes first, and then what is nearest.
    fn order(&self, other: &Self) -> Ordering {
        let ceramic = other.is_ceramic.cmp(&self.is_ceramic);
        ceramic.then(self.mm.total_cmp(&other.mm))
    }
}

#[derive(Debug, Clone)]
struct Spot {
    along: f64,
    /// 0 when every part is as far away as it should be. All that are not count,
    /// and near ones far more: a connector along the whole side is equally near
    /// everywhere, and then the capacitors behind it decide.
    strain: f64,
    /// How far the holes may go into the board.
    into: f64,
    /// The parts around it at each side.
    near: Vec<(Side, Vec<Near>)>,
}

pub(super) struct Placed {
    pub panel: Panel,
    pub places: Places,
    pub into_mm: f64,
    /// The parts around each tab.
    pub near: Vec<(Side, f64, Vec<Near>)>,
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

/// What was found on one side, or on two that face each other and have their tabs
/// at the same places.
struct Found {
    sides: Vec<Side>,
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

    pub fn place(&self, sides: &TabSides) -> Result<Placed, String> {
        let on = match sides {
            TabSides::Auto => return self.place_anywhere(),
            TabSides::On(sides) => sides,
            TabSides::At(places) => return self.place_at(places),
        };
        let found = [[Side::Top, Side::Bottom], [Side::Left, Side::Right]].map(|pair| {
            let pair: Vec<Side> = pair.into_iter().filter(|side| on.contains(side)).collect();
            (!pair.is_empty()).then(|| self.search(&pair))
        });
        let mut placed = self.placed(&found.iter().flatten().collect::<Vec<_>>())?;
        placed.notes.extend(unused(&placed.panel, on));
        Ok(placed)
    }

    /// The first way that holds everything.
    fn place_anywhere(&self) -> Result<Placed, String> {
        let level = self.search(&[Side::Top, Side::Bottom]);
        let upright = self.search(&[Side::Left, Side::Right]);
        let is_small = self.layout.board.longer_side() <= SMALL_MM;
        let strain = |own: &Found| own.spots.iter().map(|spot| spot.strain).sum::<f64>();
        let is_level_better = match (level.is_full(), upright.is_full()) {
            (true, false) => true,
            (false, true) => false,
            _ => strain(&level) <= strain(&upright),
        };
        let [better, other] = match is_level_better {
            true => [&level, &upright],
            false => [&upright, &level],
        };
        let all = vec![&level, &upright];
        let ways = match is_small {
            true => [vec![better], vec![other], all],
            false => [all, vec![better], vec![other]],
        };
        let mut why: Vec<String> = Vec::new();
        for way in ways {
            match self.placed(&way) {
                Ok(mut placed) => {
                    if !is_small {
                        let left_out = [&level, &upright].into_iter();
                        let left_out = left_out.filter(|own| !way.iter().any(|it| it.is(own)));
                        placed.notes.extend(left_out.map(Found::no_room));
                    }
                    return Ok(placed);
                }
                Err(problem) => why.push(problem),
            }
        }
        why.dedup();
        Err(why.join("; "))
    }

    /// The tabs at places that somebody chose. They may be near a part, but not
    /// on something.
    fn place_at(&self, places: &Places) -> Result<Placed, String> {
        let mut found = Vec::new();
        for side in Side::ALL {
            let spots = places.on(side).iter().map(|&along| {
                let spot = self.spot(&[side], along);
                spot.map_err(|why| {
                    let side = side.as_str();
                    format!("no tab fits at the {side} at {along}; in the way: {why}")
                })
            });
            let spots = spots.collect::<Result<Vec<_>, _>>()?;
            found.push(Found {
                sides: vec![side],
                wanted: spots.len(),
                spots,
                blockers: BTreeSet::new(),
            });
        }
        let placed = self.built(&found.iter().collect::<Vec<_>>());
        let mut placed = placed.map_err(|error| error.to_string())?;
        let wanted = found.iter().filter(|own| !own.spots.is_empty());
        let wanted = wanted.map(|own| own.sides[0]).collect();
        placed.notes.extend(unused(&placed.panel, &wanted));
        Ok(placed)
    }

    /// The panel with the tabs that were found, when each of the sides has some.
    fn placed(&self, found: &[&Found]) -> Result<Placed, String> {
        // Without a rail and without a board beside it, a side needs none.
        let is_held = |own: &&&Found| own.sides.iter().any(|side| self.layout.is_held(*side));
        let used: Vec<&Found> = found.iter().filter(is_held).copied().collect();
        let empty = used.iter().filter(|own| own.spots.is_empty());
        let problems: Vec<String> = empty.map(|own| own.no_room()).collect();
        if !problems.is_empty() {
            return Err(problems.join("; "));
        }
        self.built(&used).map_err(|error| error.to_string())
    }

    fn built(&self, used: &[&Found]) -> Result<Placed, PanelError> {
        let mut places = Places::default();
        let (mut near, mut notes) = (Vec::new(), Vec::new());
        let mut into = BITE_MM / 2.0;
        for own in used {
            for spot in &own.spots {
                own.sides
                    .iter()
                    .for_each(|side| places.add(*side, spot.along));
                into = into.min(spot.into);
                let own = spot.near.iter();
                near.extend(own.map(|(side, parts)| (*side, spot.along, parts.clone())));
            }
            if own.spots.len() < own.wanted {
                notes.push(format!(
                    "{} of {} tabs fit at the {}; in the way: {}",
                    own.spots.len(),
                    own.wanted,
                    own.at(),
                    own.blocked_by()
                ));
            }
        }
        // To a hundredth, so that rounding brings no hole nearer.
        let into = (into * 100.0 + 1e-6).floor() / 100.0;
        let panel = Panel::build(self.layout, self.edges, &places, into)?;
        let held = panel.sides();
        near.retain(|(side, ..)| held.contains(side));
        notes.extend(too_near(&near));
        notes.extend(one_sided(&panel));
        Ok(Placed {
            panel,
            places,
            into_mm: into,
            near,
            notes,
        })
    }

    /// The best places for tabs on some sides that have them at the same places.
    fn search(&self, sides: &[Side]) -> Found {
        let (from, to) = sides[0].span(self.layout.board);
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
                match self.spot(sides, along) {
                    Ok(spot) => {
                        let is_better = best
                            .as_ref()
                            .is_none_or(|best| spot.strain < best.strain - 1e-9);
                        if is_better {
                            best = Some(spot);
                        }
                    }
                    Err(blocker) => {
                        blockers.insert(blocker);
                    }
                }
                if best.as_ref().is_some_and(|best| best.strain <= 0.0) {
                    break;
                }
            }
            spots.extend(best);
        }
        Found {
            sides: sides.to_vec(),
            spots,
            wanted,
            blockers,
        }
    }

    /// A place on each of the sides, or what is in the way.
    fn spot(&self, sides: &[Side], along: f64) -> Result<Spot, String> {
        let mut spot = Spot {
            along,
            strain: 0.0,
            into: BITE_MM / 2.0,
            near: Vec::new(),
        };
        for side in sides.iter().filter(|side| self.layout.is_held(**side)) {
            self.look(*side, &mut spot)?;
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
            spot.strain += (depth / (gap + depth)).powi(2);
        }
        let mut near: BTreeMap<&str, Near> = BTreeMap::new();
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
                Kind::Body { part, is_ceramic } => {
                    if overlap_depth(&tab_outline, &own.outline) > OVER_MM {
                        return Err(part.clone());
                    }
                    let of_part = near.entry(part).or_insert_with(|| Near {
                        part: part.clone(),
                        mm: gap,
                        is_ceramic: *is_ceramic,
                    });
                    of_part.mm = of_part.mm.min(gap);
                }
            }
        }
        let mut near: Vec<Near> = near.into_values().collect();
        near.sort_by(Near::order);
        let too_near = near.iter().filter(|own| own.is_too_near());
        let strains = too_near.map(|own| (1.0 - own.mm / own.wanted_mm()).powi(2));
        spot.strain += strains.sum::<f64>();
        spot.near.push((side, near));
        Ok(())
    }
}

/// All parts that a tab bends too much, each at the tab nearest to it.
fn too_near(near: &[(Side, f64, Vec<Near>)]) -> Option<String> {
    let all = near.iter().flat_map(|(side, _, parts)| {
        let parts = parts.iter().filter(|own| own.is_too_near());
        parts.map(|own| (own, *side))
    });
    let mut all: Vec<(&Near, Side)> = all.collect();
    all.sort_by(|(one, _), (other, _)| one.order(other));
    let mut known = HashSet::new();
    all.retain(|(own, _)| known.insert(own.part.as_str()));
    let mut told = "the board bends where a tab is broken off".to_string();
    let kinds = [
        (true, "Ceramic capacitors, which crack first,"),
        (false, "Other parts"),
    ];
    for (is_ceramic, kind) in kinds {
        let own = all.iter().filter(|(own, _)| own.is_ceramic == is_ceramic);
        let named = own.map(|(own, side)| {
            let (part, mm, side) = (&own.part, hundredths(own.mm), side.as_str());
            format!("{part} ({mm} mm at the {side})")
        });
        let named: Vec<String> = named.collect();
        if !named.is_empty() {
            let wanted = if is_ceramic {
                TO_CERAMIC_MM
            } else {
                TO_PART_MM
            };
            told += &format!(
                ". {kind} closer to a tab than {wanted} mm: {}",
                listed(&named)
            );
        }
    }
    (!all.is_empty()).then_some(told)
}

/// Sides that should have tabs, where no board of the panel has one.
fn unused(panel: &Panel, wanted: &BTreeSet<Side>) -> Vec<String> {
    let held = panel.sides();
    let unused = wanted.difference(&held).map(|side| {
        let (side, back) = (side.as_str(), side.opposite().as_str());
        format!("no board has a tab at the {side}: there is no rail, and a tab between two boards has to be at the {back} of the other one too")
    });
    unused.collect()
}

/// Boards that hang at one side only. That holds them, but like a diving board.
fn one_sided(panel: &Panel) -> Option<String> {
    let mut sides = BTreeSet::new();
    let mut boards = Vec::new();
    for (index, copy) in panel.copies.iter().enumerate() {
        let held = panel.held_at(index);
        if held.len() == 1 {
            boards.push(copy.name(panel.names));
            sides.extend(held.into_iter().map(Side::as_str));
        }
    }
    (!boards.is_empty()).then(|| {
        let sides: Vec<&str> = sides.into_iter().collect();
        format!(
            "held at one side only ({}): {}. The other side is free and gives way when parts are placed there and when the board is broken off. Support it, or let a second side have tabs",
            sides.join(", "),
            listed(&boards)
        )
    })
}

impl Found {
    fn is(&self, other: &Self) -> bool {
        self.sides == other.sides
    }

    /// `left and right`
    fn at(&self) -> String {
        let sides: Vec<&str> = self.sides.iter().map(|side| side.as_str()).collect();
        sides.join(" and ")
    }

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
            "no tab at the {}; in the way: {}",
            self.at(),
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
    let ceramic = board.footprints.iter();
    let ceramic = ceramic.filter(|own| own.is_ceramic_capacitor());
    let ceramic: HashSet<&str> = ceramic.map(|own| own.reference.as_str()).collect();
    let bodies = body_shapes(board).into_iter();
    let bodies = bodies.flat_map(|(part, shapes)| {
        let is_ceramic = ceramic.contains(part.as_str());
        let own = shapes.into_iter();
        own.map(move |shape| {
            let part = part.clone();
            (Kind::Body { part, is_ceramic }, shape.occupied.clone())
        })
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

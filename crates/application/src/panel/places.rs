//! Where the tabs go: away from parts, copper, and holes, and at the same places
//! on every copy. Or where somebody wants them, when nothing is in the way there.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashSet};

use pcbcraft_domain::electrical::is_ceramic_capacitor;
use pcbcraft_domain::fab::FabProfile;
use pcbcraft_domain::geometry::{
    filled_separation, is_below, outline_window, overlap_depth, rectangle, whole_nm, window_gap,
    BoardGeometry, ClearanceRules, EdgeGrid, Outline, Point, Rim, Shape, Source, Window,
};
use pcbcraft_domain::panel::BITE_MM;
use pcbcraft_domain::panel::{Block, Edges, Foot, Layout, Panel, PanelError, Places, Side, Tab};

use super::blockers::{name_of, Blockers, InTheWay};
use super::hundredths;
use super::limits::listed;
use crate::geometry::body_shapes;

/// One tab for each side, and one more for every so many millimetres.
const EVERY_MM: f64 = 55.0;
/// From one place that is looked at to the next. Short steps are for a side where
/// long ones find nothing.
const STEPS_MM: [f64; 2] = [0.5, 0.1];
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
/// Parts farther from a tab do not matter to it.
const NEAR_MM: f64 = 8.0;
/// A part may lie so far over the edge at a tab. Many are drawn up to the edge.
const OVER_MM: f64 = 0.1;
/// From a hole without copper to copper, when neither the project nor the
/// fabricator asks for more.
const TO_COPPER_MM: f64 = 0.2;
const TO_HOLE_MM: f64 = 0.25;
/// With more of them an outline is sorted before it is measured.
const MANY_EDGES: usize = 100;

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

impl TabSides {
    /// Whether somebody wants tabs at this side.
    pub(super) fn has(&self, side: Side) -> bool {
        match self {
            Self::Auto => false,
            Self::On(sides) => sides.contains(&side),
            Self::At(places) => !places.on(side).is_empty(),
        }
    }
}

/// Something near an edge of the board.
struct Obstacle<'a> {
    kind: Kind,
    shape: &'a Shape,
    window: Window,
    /// Of a pour, which has too many to look at all of them for each hole.
    edges: Option<EdgeGrid<'a>>,
}

impl Obstacle<'_> {
    /// From the nearest of some holes at the edge. More than `reach` may be infinite.
    fn gap(&self, holes: &[Point], reach: f64) -> f64 {
        let radius = BITE_MM / 2.0;
        let gaps = holes.iter().map(|center| match &self.edges {
            Some(edges) => edges.gap(*center, radius, reach).unwrap_or(f64::INFINITY),
            None => {
                let center = *center;
                let hole = Outline::Circle { center, radius };
                filled_separation(&hole, &self.shape.occupied).distance
            }
        });
        gaps.fold(f64::INFINITY, f64::min)
    }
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
        is_below(self.mm, self.wanted_mm())
    }

    /// What cracks first comes first, and then what is nearest.
    fn order(&self, other: &Self) -> Ordering {
        let ceramic = other.is_ceramic.cmp(&self.is_ceramic);
        ceramic.then(self.mm.total_cmp(&other.mm))
    }
}

#[derive(Debug, Clone)]
struct Spot {
    /// One place, or that and the place across from it, where a side meets the
    /// same side of a turned board.
    alongs: Vec<f64>,
    /// 0 when every part is as far away as it should be. All that are not count,
    /// and near ones far more: a connector along the whole side is equally near
    /// everywhere, and then the capacitors behind it decide.
    strain: f64,
    /// How far the holes may go into the board.
    into: f64,
    /// The parts around it at each side and place.
    near: Vec<(Side, f64, Vec<Near>)>,
}

#[derive(Default)]
pub(super) struct Placed {
    pub tabs: Vec<Tab>,
    pub places: Places,
    pub into_mm: f64,
    /// The parts around each tab.
    pub near: Vec<(Side, f64, Vec<Near>)>,
    pub notes: Vec<String>,
}

impl Placed {
    /// The sides of the board at which some copy has a tab.
    pub fn sides(&self) -> BTreeSet<Side> {
        let ends = self.tabs.iter().flat_map(Tab::ends);
        ends.map(|(_, side)| side).collect()
    }
}

pub(super) struct Finder<'a> {
    pub(super) layout: Layout,
    pub(super) fab: &'a FabProfile,
    edges: &'a Edges,
    rim: Rim,
    obstacles: Vec<Obstacle<'a>>,
    hole_to_copper: f64,
    hole_to_hole: f64,
    /// Whether somebody reads what is in the way. If not, one thing is enough to
    /// close a place.
    pub(super) is_told: bool,
}

/// What was found on one side, or on two that face each other and have their tabs
/// at the same places.
pub(super) struct Found {
    pub sides: Vec<Side>,
    spots: Vec<Spot>,
    /// So many tabs should be on each side.
    wanted: usize,
    /// What was in the way where none fits.
    blockers: Blockers,
}

impl<'a> Finder<'a> {
    pub fn new(
        layout: Layout,
        edges: &'a Edges,
        board: &'a BoardGeometry,
        rules: Option<&ClearanceRules>,
        fab: &'a FabProfile,
    ) -> Self {
        let of_fab = fab.hole_to_copper.map_or(TO_COPPER_MM, |own| own.npth_mm);
        Self {
            layout,
            fab,
            edges,
            rim: Rim::of(&edges.outline),
            obstacles: obstacles(board),
            hole_to_copper: rules
                .map_or(0.0, |rules| rules.min_hole_clearance)
                .max(of_fab),
            hole_to_hole: rules
                .map_or(0.0, |rules| rules.min_hole_to_hole)
                .max(TO_HOLE_MM),
            is_told: true,
        }
    }

    /// Two sides that face each other have their tabs at the same places, because
    /// one tab can stand on both. One alone goes its own way.
    pub(super) fn together(&self, on: &BTreeSet<Side>) -> Vec<Vec<Side>> {
        let pairs = [[Side::Top, Side::Bottom], [Side::Left, Side::Right]].into_iter();
        let own = pairs.flat_map(|pair| {
            let own = pair.into_iter().filter(|side| on.contains(side));
            match self.layout.meets_opposite(pair[0]) {
                true => vec![own.collect()],
                false => own.map(|side| vec![side]).collect(),
            }
        });
        own.filter(|own: &Vec<Side>| !own.is_empty()).collect()
    }

    pub(super) fn outline(&self) -> &Outline {
        &self.edges.outline
    }

    fn search_on(&self, on: &[Side]) -> Vec<Found> {
        let sides = self.together(&on.iter().copied().collect());
        sides.iter().map(|own| self.search(own)).collect()
    }

    pub fn place(&self, sides: &TabSides) -> Result<Placed, String> {
        let on = match sides {
            TabSides::Auto => return self.place_anywhere(),
            TabSides::On(sides) => sides,
            TabSides::At(places) => return self.place_at(places),
        };
        let found = self.search_on(&on.iter().copied().collect::<Vec<_>>());
        self.place_on(on, &found.iter().collect::<Vec<_>>())
    }

    /// `found` is what the search says about the sides, as [`Self::together`] has
    /// them.
    pub(super) fn place_on(&self, on: &BTreeSet<Side>, found: &[&Found]) -> Result<Placed, String> {
        let placed = self.held_by(found);
        let mut placed = placed.map_err(|problems| told(&problems))?;
        placed.notes.extend(self.unused(&placed.sides(), on));
        Ok(placed)
    }

    /// The first way that holds everything.
    fn place_anywhere(&self) -> Result<Placed, String> {
        let level = self.search_on(&[Side::Top, Side::Bottom]);
        let upright = self.search_on(&[Side::Left, Side::Right]);
        let is_small = self.layout.board.longer_side() <= SMALL_MM;
        let is_full = |own: &[Found]| own.iter().all(Found::is_full);
        let strain = |own: &[Found]| {
            let spots = own.iter().flat_map(|own| &own.spots);
            spots.map(|spot| spot.strain).sum::<f64>()
        };
        let is_level_better = match (is_full(&level), is_full(&upright)) {
            (true, false) => true,
            (false, true) => false,
            _ => strain(&level) <= strain(&upright),
        };
        let all: Vec<&Found> = level.iter().chain(&upright).collect();
        // The side that turned boards have at the frame holds them alone, too.
        let outside = self.layout.wishes.outside;
        let outside = outside.filter(|side| !self.layout.meets_opposite(*side));
        let alone = all
            .iter()
            .filter(|own| outside.is_some_and(|side| own.sides == [side]));
        let alone: Vec<&Found> = alone.copied().collect();
        let (level, upright) = (level.iter().collect(), upright.iter().collect());
        let [better, other]: [Vec<&Found>; 2] = match is_level_better {
            true => [level, upright],
            false => [upright, level],
        };
        let ways = match is_small {
            true => [better, other, all.clone(), alone],
            false => [all.clone(), better, other, alone],
        };
        let mut why: Vec<String> = Vec::new();
        for way in ways.into_iter().filter(|way| !way.is_empty()) {
            match self.held_by(&way) {
                Ok(mut placed) => {
                    if !is_small {
                        let left_out = all.iter();
                        let left_out = left_out.filter(|own| !way.iter().any(|it| it.is(own)));
                        placed.notes.extend(left_out.map(|own| self.no_room(own)));
                    }
                    return Ok(placed);
                }
                Err(problems) => why.extend(problems),
            }
        }
        let mut known = HashSet::new();
        why.retain(|own| known.insert(own.clone()));
        Err(told(&why))
    }

    /// The tabs at places that somebody chose. They may be near a part, but not
    /// on something.
    fn place_at(&self, places: &Places) -> Result<Placed, String> {
        let mut found = Vec::new();
        for side in Side::ALL {
            let spots = places.on(side).iter().map(|&along| {
                let mut blockers = Blockers::default();
                let spot = self.spot(&[side], vec![along], &mut blockers);
                spot.ok_or_else(|| {
                    let (tab, side) = (self.layout.wishes.tab_mm, side.as_str());
                    let why = blockers.told();
                    format!("no tab of {tab} mm fits at the {side} at {along}; {why}")
                })
            });
            let spots = spots.collect::<Result<Vec<_>, _>>()?;
            found.push(Found {
                sides: vec![side],
                wanted: spots.len(),
                spots,
                blockers: Blockers::default(),
            });
        }
        let placed = self.built(&found.iter().collect::<Vec<_>>());
        let mut placed = placed.map_err(|error| error.to_string())?;
        let wanted = found.iter().filter(|own| !own.spots.is_empty());
        let wanted = wanted.map(|own| own.sides[0]).collect();
        placed.notes.extend(self.unused(&placed.sides(), &wanted));
        Ok(placed)
    }

    /// Sides that should have tabs, where no board of the panel has one.
    fn unused(&self, held: &BTreeSet<Side>, wanted: &BTreeSet<Side>) -> Vec<String> {
        let unused = wanted.difference(held).map(|side| {
            let other = match self.layout.meets_opposite(*side) {
                true => format!("at the {} of the other one too", side.opposite().as_str()),
                false => format!("at the {} of the turned one too, upside down", side.as_str()),
            };
            let side = side.as_str();
            format!("no board has a tab at the {side}: there is no rail, and a tab between two boards has to be {other}")
        });
        unused.collect()
    }

    /// The panel with the tabs that were found, when each of the sides has some.
    fn held_by(&self, found: &[&Found]) -> Result<Placed, Vec<String>> {
        // Without a rail and without a board beside it, a side needs none.
        let is_held = |own: &&&Found| own.sides.iter().any(|side| self.layout.is_held(*side));
        let used: Vec<&Found> = found.iter().filter(is_held).copied().collect();
        let empty = used.iter().filter(|own| own.spots.is_empty());
        let problems: Vec<String> = empty.map(|own| self.no_room(own)).collect();
        if !problems.is_empty() {
            return Err(problems);
        }
        self.built(&used).map_err(|error| vec![error.to_string()])
    }

    fn no_room(&self, own: &Found) -> String {
        let tab = self.layout.wishes.tab_mm;
        format!(
            "no tab of {tab} mm fits at the {}; {}",
            own.at(),
            own.blockers.told()
        )
    }

    fn built(&self, used: &[&Found]) -> Result<Placed, PanelError> {
        let mut places = Places::default();
        let (mut near, mut notes) = (Vec::new(), Vec::new());
        let mut into = BITE_MM / 2.0;
        for own in used {
            for spot in &own.spots {
                for side in &own.sides {
                    spot.alongs.iter().for_each(|own| places.add(*side, *own));
                }
                into = into.min(spot.into);
                near.extend(spot.near.iter().cloned());
            }
            if own.spots.len() < own.wanted {
                notes.push(format!(
                    "{} of {} tabs fit at the {}; {}",
                    own.spots.len(),
                    own.wanted,
                    own.at(),
                    own.blockers.told()
                ));
            }
        }
        // To a hundredth, so that rounding brings no hole nearer.
        let into = (into * 100.0 + 1e-6).floor() / 100.0;
        let block = Block {
            layout: &self.layout,
            edges: self.edges,
            places: &places,
            into_mm: into,
        };
        let panel = Panel::build(&[block])?;
        let alone = one_sided(&panel);
        let mut placed = Placed {
            tabs: panel.tabs,
            places,
            into_mm: into,
            near,
            notes,
        };
        let held = placed.sides();
        placed.near.retain(|(side, ..)| held.contains(side));
        placed.notes.extend(too_near(&placed.near));
        placed.notes.extend(alone);
        Ok(placed)
    }

    /// The best places for tabs on some sides that have them at the same places.
    pub(super) fn search(&self, sides: &[Side]) -> Found {
        let (from, to) = sides[0].span(self.layout.board);
        let wanted = 1 + ((to - from) / EVERY_MM).floor() as usize;
        let span = (to - from) / wanted as f64;
        let free = (span / 2.0 - self.layout.wishes.tab_mm / 2.0 - APART_MM).max(0.0);
        let (mut spots, mut blockers) = (Vec::new(), Blockers::default());
        // Each place on the one half has its place across on the other.
        let seam = self.layout.seam().filter(|seam| sides.contains(seam));
        let wanted = match seam {
            Some(_) => wanted.div_ceil(2),
            None => wanted,
        };
        for index in 0..wanted {
            let middle = from + span * (index as f64 + 0.5);
            // A row of holes can pass between two vias at a place that long steps
            // miss.
            let best = STEPS_MM.iter().find_map(|step| {
                let count = (free / step).floor() as i64;
                // From the middle outward, so an equal one nearer to it stays.
                let offsets = (0..=count).flat_map(|own| [own, -own]);
                let places = offsets.map(|own| middle + own as f64 * step);
                self.best(sides, places, &mut blockers)
            });
            spots.extend(best);
        }
        Found {
            sides: sides.to_vec(),
            spots,
            wanted,
            blockers,
        }
    }

    /// The first of the places that bend parts least.
    fn best(
        &self,
        sides: &[Side],
        places: impl Iterator<Item = f64>,
        blockers: &mut Blockers,
    ) -> Option<Spot> {
        let mut best: Option<Spot> = None;
        for along in places {
            let along = (along * 1e4).round() / 1e4;
            let mut alongs = vec![along];
            if let Some(seam) = self.layout.seam().filter(|seam| sides.contains(seam)) {
                let across = self.layout.across(seam, along);
                // In the middle it is one tab, and beside that there is no room
                // for two.
                let apart = (across - along).abs();
                if apart > STEPS_MM[1] / 2.0 {
                    if apart < self.layout.wishes.tab_mm + APART_MM {
                        continue;
                    }
                    alongs.push(across);
                }
            }
            let Some(spot) = self.spot(sides, alongs, blockers) else {
                continue;
            };
            let known = best.as_ref().map_or(f64::INFINITY, |best| best.strain);
            if spot.strain < known - 1e-9 {
                best = Some(spot);
            }
            if best.as_ref().is_some_and(|best| best.strain <= 0.0) {
                break;
            }
        }
        best
    }

    /// These places on each of the sides, unless something is in the way.
    fn spot(&self, sides: &[Side], alongs: Vec<f64>, blockers: &mut Blockers) -> Option<Spot> {
        let mut is_free = true;
        let mut spot = Spot {
            alongs: alongs.clone(),
            strain: 0.0,
            into: BITE_MM / 2.0,
            near: Vec::new(),
        };
        let sides = sides.iter().filter(|side| self.layout.is_held(**side));
        for (side, along) in sides.flat_map(|side| alongs.iter().map(move |own| (side, *own))) {
            if let Err(names) = self.look(*side, along, &mut spot) {
                blockers.add(*side, names);
                is_free = false;
                if !self.is_told {
                    break;
                }
            }
        }
        is_free.then_some(spot)
    }

    /// Adds what is near this side, or names all that is in the way.
    fn look(&self, side: Side, along: f64, spot: &mut Spot) -> Result<(), InTheWay> {
        let foot = Foot::on_board(&self.layout, &self.rim, side, along);
        let foot = foot.map_err(|error| match error {
            PanelError::NoFoot { why, .. } => InTheWay::edge(why),
            other => InTheWay::edge(other.to_string()),
        })?;
        let holes = foot.bites(side, 0.0);
        // The tab itself, on which no part may lie. Where the edge steps back it
        // starts there, and a long one holds less.
        let half = self.layout.wishes.tab_mm / 2.0;
        let gap = self.layout.wishes.gap_mm;
        let depth = holes
            .iter()
            .map(|hole| depth(self.layout.board, side, *hole))
            .fold(0.0, f64::max);
        let ends = [
            side.place(self.layout.board, along - half, -depth),
            side.place(self.layout.board, along + half, gap),
        ];
        let tab = Window {
            x_min: ends[0].x.min(ends[1].x),
            x_max: ends[0].x.max(ends[1].x),
            y_min: ends[0].y.min(ends[1].y),
            y_max: ends[0].y.max(ends[1].y),
        };
        let tab_outline = rectangle(tab.center(), tab.width(), tab.height());
        if is_below(DEEPEST_MM, depth) {
            return Err(InTheWay::edge("an edge far behind the side of the board"));
        }
        if depth > UNEVEN_MM {
            spot.strain += (depth / (gap + depth)).powi(2);
        }
        let mut near: BTreeMap<&str, Near> = BTreeMap::new();
        let (mut copper, mut bodies) = (Vec::new(), BTreeMap::new());
        let to_holes = self.hole_to_copper.max(self.hole_to_hole) + BITE_MM;
        for own in &self.obstacles {
            if !self.is_told && !(copper.is_empty() && bodies.is_empty()) {
                break;
            }
            let near_mm = match own.kind {
                Kind::Copper | Kind::Hole => to_holes,
                Kind::Body { .. } => NEAR_MM,
            };
            if window_gap(own.window, tab) > near_mm {
                continue;
            }
            let gap = own.gap(&holes, near_mm);
            if gap > near_mm {
                continue;
            }
            match &own.kind {
                Kind::Copper if is_below(gap, self.hole_to_copper) => {
                    copper.push((own.shape, self.hole_to_copper - gap));
                }
                Kind::Copper => {
                    spot.into = spot.into.min(whole_nm(gap - self.hole_to_copper));
                }
                Kind::Hole if is_below(gap, self.hole_to_hole + BITE_MM / 2.0) => {
                    copper.push((own.shape, self.hole_to_hole + BITE_MM / 2.0 - gap));
                }
                Kind::Hole => {}
                Kind::Body { part, is_ceramic } => {
                    let over = overlap_depth(&tab_outline, &own.shape.occupied);
                    if is_below(OVER_MM, over) {
                        let most = bodies.entry(part.as_str()).or_insert(0.0);
                        *most = f64::max(*most, over - OVER_MM);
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
        // The pads of a part that is in the way itself say nothing more.
        let own = |shape: &Shape| {
            let part = shape.reference.as_deref();
            part.is_some_and(|own| bodies.contains_key(own))
        };
        let mut blockers = InTheWay::default();
        for (shape, missing_mm) in copper.iter().filter(|(shape, _)| !own(shape)) {
            blockers.add(name_of(shape), *missing_mm);
        }
        for (part, missing_mm) in &bodies {
            blockers.add(part.to_string(), *missing_mm);
        }
        if !blockers.is_empty() {
            return Err(blockers);
        }
        let mut near: Vec<Near> = near.into_values().collect();
        near.sort_by(Near::order);
        let too_near = near.iter().filter(|own| own.is_too_near());
        let strains = too_near.map(|own| (1.0 - own.mm / own.wanted_mm()).powi(2));
        spot.strain += strains.sum::<f64>();
        spot.near.push((side, along, near));
        Ok(())
    }
}

fn told(problems: &[String]) -> String {
    problems.join(". Also ")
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

/// Boards that hang at one side only. That holds them, but like a diving board.
fn one_sided(panel: &Panel) -> Option<String> {
    let mut sides = BTreeSet::new();
    let mut boards = Vec::new();
    for copy in &panel.copies {
        let held = panel.held_at(copy.number);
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
}

/// How far behind the side of the window a hole at the edge is.
fn depth(board: Window, side: Side, hole: Point) -> f64 {
    let own = Window::square(hole.x, hole.y, BITE_MM);
    match side {
        Side::Top => own.y_max - board.y_min,
        Side::Bottom => board.y_max - own.y_min,
        Side::Left => own.x_max - board.x_min,
        Side::Right => board.x_max - own.x_min,
    }
}

fn obstacles(board: &BoardGeometry) -> Vec<Obstacle<'_>> {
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
        Some((kind, shape))
    });
    let ceramic = board.footprints.iter();
    let ceramic = ceramic.filter(|own| is_ceramic_capacitor(&own.reference, &own.name));
    let ceramic: HashSet<&str> = ceramic.map(|own| own.reference.as_str()).collect();
    let bodies = body_shapes(board).into_iter();
    let bodies = bodies.flat_map(|(part, shapes)| {
        let is_ceramic = ceramic.contains(part.as_str());
        let own = shapes.into_iter();
        own.map(move |shape| {
            let part = part.clone();
            (Kind::Body { part, is_ceramic }, shape)
        })
    });
    let all = shapes.chain(bodies).map(|(kind, shape)| Obstacle {
        window: outline_window(&shape.occupied),
        edges: match &shape.occupied {
            Outline::Path(path) if path.segments.len() > MANY_EDGES => {
                EdgeGrid::of(&shape.occupied)
            }
            _ => None,
        },
        kind,
        shape,
    });
    let mut all: Vec<Obstacle> = all.collect();
    // The outline of a pour is long, and often something else has closed the place.
    all.sort_by_key(|own| own.shape.source == Source::Zone);
    all
}

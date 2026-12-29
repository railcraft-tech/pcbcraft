//! The parts that may move as pieces of a plan, and the check of a move
//! beside everything that stays.

use std::cell::OnceCell;
use std::collections::{BTreeMap, HashSet};
use std::ops::Range;

use pcbcraft_domain::geometry::arrange::{apart, cover, Body, Gap, Gaps, Ground, Pose, Spot};
use pcbcraft_domain::geometry::{
    boundary_gap, contains, filled_separation, map_outline, occupied_window, outline_window,
    rectangle, BoardGeometry, ClearanceRules, Grid, Outline, Placement, Point, Shape, Source,
    Window,
};

use super::super::check::{caught, reach, Placed};
use super::super::draft::{yard_clash, yard_overlap, Draft, PadId};

/// Courtyards that are not boxes stay this much apart, which is no overlap by
/// the check of a move either.
const APART: f64 = 1e-5;
/// Rounding in the corners of a part that was turned.
const ROUNDING: f64 = 1e-6;
/// The bit of a hole beside those of the copper layers, and the first one of
/// the layers without copper.
const HOLE: u32 = 48;
const OTHERS: u32 = 49;

/// A part that may move.
pub(super) struct Part {
    pub reference: String,
    pub from: Placement,
    /// How it may lie: turned to an angle, and whether on the back.
    ways: Vec<(f64, bool)>,
    /// Which of them it may have. It can lie in another one now.
    pub allowed: Range<usize>,
    /// Its courtyards, rule areas, copper, and holes for each of these, as if
    /// it was at zero.
    shapes: Vec<Vec<Shape>>,
    /// The same shapes on the board.
    own: Vec<usize>,
    pub pads: Vec<PadId>,
}

impl Part {
    /// The first way is how it lies now, and those from `first` on are allowed.
    pub fn new(
        draft: &Draft,
        reference: &str,
        from: Placement,
        (ways, first): (Vec<(f64, bool)>, usize),
    ) -> Self {
        let mut trial = draft.clone();
        let shapes = ways.iter().map(|&(rotation, back)| {
            let at = Point::new(0.0, 0.0);
            trial.place_part(reference, Placement { at, rotation, back });
            let own = trial.part_shapes(reference).filter(|shape| counts(shape));
            own.cloned().collect()
        });
        let shapes: Vec<Vec<Shape>> = shapes.collect();
        let mut pads = Vec::new();
        for pad in shapes
            .iter()
            .flatten()
            .filter(|own| own.source == Source::Pad)
        {
            let pad = PadId::of(pad);
            if !pads.contains(&pad) {
                pads.push(pad);
            }
        }
        let own = draft.board().shapes.iter().enumerate();
        let own = own.filter(|(_, own)| own.reference.as_deref() == Some(reference));
        let own = own.filter(|(_, own)| counts(own)).map(|own| own.0);
        Self {
            reference: reference.into(),
            from,
            allowed: first..ways.len(),
            ways,
            shapes,
            own: own.collect(),
            pads,
        }
    }

    /// The net of each of its pads.
    pub fn nets(&self) -> impl Iterator<Item = Option<&str>> {
        self.pads.iter().map(|pad| {
            let mut shapes = self.shapes[0].iter();
            shapes.find(|shape| is_pad(shape, pad))?.net.as_deref()
        })
    }

    pub fn placement(&self, spot: Spot) -> Placement {
        let (rotation, back) = self.ways[spot.pose];
        Placement {
            at: spot.at,
            rotation,
            back,
        }
    }

    /// The middles of the pads, and the position of the part.
    fn pins(&self, way: usize) -> Vec<Point> {
        let middle = |pad: &PadId| {
            let mut shapes = self.shapes[way].iter();
            let shape = shapes.find(|shape| is_pad(shape, pad));
            middle(shape.expect("a part has its pads whatever way it lies"))
        };
        let pads = self.pads.iter().map(middle);
        pads.chain([Point::new(0.0, 0.0)]).collect()
    }

    pub fn pin_of(&self, pad: &PadId) -> usize {
        let pin = self.pads.iter().position(|own| own == pad);
        pin.expect("it is a pad of the part")
    }

    /// The pin for the position of the part.
    pub fn position(&self) -> usize {
        self.pads.len()
    }
}

pub(super) fn middle(shape: &Shape) -> Point {
    outline_window(&shape.occupied).center()
}

fn is_pad(shape: &Shape, pad: &PadId) -> bool {
    shape.source == Source::Pad && PadId::of(shape) == *pad
}

/// Whether the check of a move looks at a shape.
fn counts(shape: &Shape) -> bool {
    matches!(shape.source, Source::Courtyard | Source::Keepout) || Placed::of_shape(shape).is_some()
}

/// What stays, with the parts that may move.
pub(super) struct Site<'a> {
    board: &'a BoardGeometry,
    rules: &'a ClearanceRules,
    parts: &'a [Part],
    /// The shapes of each part for each way it can lie.
    things: Vec<Vec<Vec<Thing<'a>>>>,
    still: Tiles,
    reach: f64,
}

/// A courtyard, a rule area, some copper, or a hole of a part that is at zero.
struct Thing<'a> {
    shape: &'a Shape,
    /// `None` for a courtyard and a rule area.
    placed: Option<Placed<'a>>,
    around: Around,
}

/// What is quick to compare of a shape.
#[derive(Clone, Copy)]
struct Around {
    window: Window,
    /// Whether the window is all of it and nothing else.
    is_box: bool,
    layers: u64,
    /// The largest distance that it asks others to keep.
    most: f64,
}

impl Around {
    fn at(self, by: Point) -> Self {
        let window = self.window.shifted(by);
        Self { window, ..self }
    }

    /// False only where the two have nothing to do with each other.
    fn meets(&self, other: &Self) -> bool {
        self.layers & other.layers != 0
            && apart(self.window, other.window) <= self.most.max(other.most) + ROUNDING
    }
}

impl<'a> Site<'a> {
    pub fn new(draft: &'a Draft, parts: &'a [Part]) -> Self {
        let (board, rules) = (&**draft.board(), draft.rules());
        let moves: HashSet<&str> = parts.iter().map(|part| part.reference.as_str()).collect();
        // The courtyard of a part that moves is somewhere else on the board.
        // Where a custom rule asks for it, only the check of the finished moves
        // can tell.
        let mut custom = rules.custom.rules.iter();
        let by_yard = custom.any(|rule| moves.iter().any(|own| rule.condition.follows(own)));
        let mut site = Self {
            board,
            rules,
            parts,
            things: Vec::new(),
            still: Tiles::over(board),
            reach: reach(board, rules),
        };
        for (index, shape) in board.shapes.iter().enumerate() {
            let own = shape.reference.as_deref();
            if !own.is_some_and(|own| moves.contains(own)) {
                site.keep(index, shape);
            }
        }
        let thing = |shape: &'a Shape| Thing {
            shape,
            placed: Placed::of_shape(shape),
            around: site.around(shape),
        };
        let things = |shapes: &'a Vec<Shape>| {
            let shapes = shapes.iter();
            let shapes = shapes.filter(|own| Placed::of_shape(own).is_none() || !by_yard);
            let mut things: Vec<Thing> = shapes.map(thing).collect();
            // Courtyards and rule areas are the quickest to say no.
            things.sort_by_key(|thing| thing.placed.is_some());
            things
        };
        let things = parts
            .iter()
            .map(|part| part.shapes.iter().map(things).collect());
        site.things = things.collect();
        site
    }

    fn around(&self, shape: &Shape) -> Around {
        let rules = self.rules;
        let hole = match shape.source {
            Source::Hole => rules.min_hole_clearance.max(rules.min_hole_to_hole),
            _ => 0.0,
        };
        let is_yard = shape.source == Source::Courtyard;
        Around {
            window: outline_window(&shape.occupied),
            is_box: is_yard && is_square(&shape.occupied) && cover(&shape.occupied).is_empty(),
            layers: self.layers(shape),
            most: match shape.source {
                Source::Courtyard | Source::Keepout => 0.0,
                _ => shape.clearance_mm.max(hole).max(rules.custom_reach()),
            },
        }
    }

    /// Put a shape that stays into the tiles where a part has to look at it.
    fn keep(&mut self, index: usize, shape: &Shape) {
        match shape.source {
            Source::Courtyard
            | Source::Track
            | Source::Pad
            | Source::Via
            | Source::Graphic
            | Source::Hole
            | Source::Keepout => {
                if shape.source != Source::Graphic || Placed::of_shape(shape).is_some() {
                    let around = self.around(shape);
                    self.still
                        .keep((index, around), around.window.grown(self.reach));
                }
            }
            // It closes places from afar, so it is left out only where it is
            // surely far away.
            Source::Edge => {
                let around = Around {
                    window: self.still.grid.window().grown(TILE),
                    is_box: false,
                    layers: self.all_copper(),
                    most: 0.0,
                };
                for tile in 0..self.still.grid.len() {
                    let side = TILE + 2.0 * self.reach;
                    let place = rectangle(self.still.grid.point(tile), side, side);
                    let gap = match shape.inset {
                        true if !contains(&shape.occupied, self.still.grid.point(tile)) => 0.0,
                        true => boundary_gap(&place, &shape.occupied).distance,
                        false => filled_separation(&place, &shape.occupied).distance,
                    };
                    if gap <= 0.0 {
                        self.still.tiles[tile].push((index, around));
                    }
                }
            }
            Source::Zone => {}
        }
    }

    /// The shapes of the pieces, and how far they stay apart.
    pub fn poses(&self) -> (Vec<Vec<Pose>>, Gaps) {
        let mut kinds = Kinds::default();
        let poses = self.parts.iter().map(|part| {
            let ways = part.ways.iter().zip(&part.shapes).enumerate();
            let ways = ways.map(|(way, (&(_, back), shapes))| Pose {
                back,
                bodies: self.bodies(part.own.iter().copied().zip(shapes), &mut kinds),
                pins: part.pins(way),
            });
            ways.collect()
        });
        let poses = poses.collect();
        let gaps = Gaps::new(kinds.all.len(), |one, other| {
            self.gap(kinds.all[one], kinds.all[other])
        });
        (poses, gaps)
    }

    fn bodies<'s>(
        &self,
        shapes: impl Iterator<Item = (usize, &'s Shape)>,
        kinds: &mut Kinds,
    ) -> Vec<Body> {
        let mut bodies: Vec<Body> = Vec::new();
        for (own, shape) in shapes {
            let kind = kinds.of((own, shape), !self.rules.custom.rules.is_empty());
            let window = outline_window(&shape.occupied).grown(ROUNDING);
            let layers = self.layers(shape);
            // A pad has a shape on each of its layers.
            let same = |own: &&mut Body| own.kind == kind && own.window == window;
            if let Some(same) = bodies.iter_mut().find(same) {
                same.layers |= layers;
                continue;
            }
            bodies.push(Body {
                window,
                boxes: cover(&shape.occupied),
                layers,
                kind,
            });
        }
        bodies
    }

    /// Every copper layer, and the holes through them.
    fn all_copper(&self) -> u64 {
        1 << HOLE | ((1 << self.board.copper_layers.len()) - 1)
    }

    fn layers(&self, shape: &Shape) -> u64 {
        if shape.source == Source::Hole {
            let yards = match self.rules.is_kept_out_of_yards(shape) {
                true => 0b11 << OTHERS,
                false => 0,
            };
            return self.all_copper() | yards;
        }
        match self
            .board
            .copper_layers
            .iter()
            .position(|own| *own == shape.layer)
        {
            Some(depth) => 1 << depth,
            None => 1 << (OTHERS + u32::from(shape.layer.starts_with('B'))),
        }
    }

    /// How far two kinds of shapes stay apart by the check of a move.
    fn gap(&self, one: Kind, other: Kind) -> Gap {
        let shapes = [one, other].map(|kind| &self.board.shapes[kind.shape]);
        let is_kept_out = shapes
            .iter()
            .any(|own| self.rules.is_kept_out_of_yards(own));
        match shapes.map(|own| own.source) {
            [Source::Keepout, _] => self.gap_to_area(other, one),
            [_, Source::Keepout] => self.gap_to_area(one, other),
            [Source::Courtyard, other] | [other, Source::Courtyard]
                if other != Source::Courtyard && !is_kept_out =>
            {
                Gap::NONE
            }
            [Source::Courtyard, _] | [_, Source::Courtyard] => {
                // The depth of an overlap is measured along the edges.
                let along = one.is_square || other.is_square;
                let overlap = yard_overlap(shapes[0], shapes[1]) - 3.0 * ROUNDING;
                Gap {
                    windows: if along { -overlap } else { APART },
                    boxes: APART,
                }
            }
            _ => {
                let placed = Placed::of_shape(shapes[0]).expect("it has copper or a hole");
                let gap = placed.wanted(self.board, self.rules, other.shape);
                gap.map_or(Gap::NONE, |gap| Gap {
                    windows: gap,
                    boxes: gap,
                })
            }
        }
    }

    /// How far the copper or the hole of a part stays from a rule area.
    fn gap_to_area(&self, one: Kind, area: Kind) -> Gap {
        let [one, area] = [one, area].map(|kind| &self.board.shapes[kind.shape]);
        match Placed::of_shape(one).is_some_and(|one| one.forbidden_in(area)) {
            true => Gap {
                windows: APART,
                boxes: APART,
            },
            false => Gap::NONE,
        }
    }
}

/// Whether an outline has a level edge and an upright one.
fn is_square(outline: &Outline) -> bool {
    let edges = pcbcraft_domain::geometry::boundary_segments(outline);
    let has = |along: fn(&Point) -> f64, across: fn(&Point) -> f64| {
        let mut edges = edges.iter();
        edges.any(|(from, to)| {
            (along(from) - along(to)).abs() < 1e-9 && (across(from) - across(to)).abs() > 0.01
        })
    };
    has(|at| at.x, |at| at.y) && has(|at| at.y, |at| at.x)
}

/// Shapes that keep the same distance from all others are of one kind, which
/// one of them on the board stands for.
#[derive(Clone, Copy)]
struct Kind {
    shape: usize,
    is_square: bool,
}

#[derive(Default)]
struct Kinds {
    all: Vec<Kind>,
    known: BTreeMap<String, usize>,
}

impl Kinds {
    fn of(&mut self, (index, shape): (usize, &Shape), each: bool) -> usize {
        let is_yard = shape.source == Source::Courtyard;
        let is_square = is_yard && is_square(&shape.occupied);
        let is_area = shape.source == Source::Keepout;
        let key = match (is_yard || is_area, each) {
            (true, _) => format!("{:?} {:?} {is_square}", shape.clearance_class, shape.width),
            // A custom rule can be about any pad.
            (false, true) => index.to_string(),
            (false, false) => format!(
                "{:?} {:?} {:?} {:?} {}",
                shape.source, shape.pad_form, shape.net, shape.own_clearance_mm, shape.clearance_mm
            ),
        };
        *self.known.entry(key).or_insert_with(|| {
            let shape = index;
            self.all.push(Kind { shape, is_square });
            self.all.len() - 1
        })
    }
}

impl Ground for Site<'_> {
    fn depth(&self, piece: usize, spot: Spot) -> f64 {
        let things = self.things[piece][spot.pose].iter();
        things.map(|thing| self.depth_of(thing, spot.at)).sum()
    }
}

impl Site<'_> {
    fn depth_of(&self, thing: &Thing, at: Point) -> f64 {
        let around = thing.around.at(at);
        let mut near: Vec<&(usize, Around)> = Vec::new();
        for still in self.still.under(around.window) {
            // One that is in several tiles comes several times.
            if around.meets(&still.1) && !near.iter().any(|own| own.0 == still.0) {
                near.push(still);
            }
        }
        // How far it has to move at least, by the boxes.
        let short = |still: &Around| {
            let gap = around.most.max(still.most) - apart(around.window, still.window);
            gap.clamp(LEAST, MOST)
        };
        let there = OnceCell::new();
        let there = || there.get_or_init(|| shifted(thing.shape, at));
        let clashes =
            |other: &Shape| yard_clash(self.rules, thing.shape, &there().occupied, other).is_some();
        let Some(placed) = &thing.placed else {
            let broken = near.into_iter().filter(|(index, still)| {
                if thing.shape.source == Source::Keepout {
                    return caught(self.board, there(), &[*index]).next().is_some();
                }
                let other = &self.board.shapes[*index];
                if around.is_box && still.is_box {
                    let overlap = -apart(around.window, still.window);
                    return overlap > yard_overlap(thing.shape, other) - 3.0 * ROUNDING;
                }
                clashes(other)
            });
            return broken.map(|(_, still)| short(still)).sum();
        };
        // A custom rule can forbid it where nothing is.
        if near.is_empty() && self.rules.custom.rules.is_empty() {
            return 0.0;
        }
        let placed = placed.shifted(at);
        let fits = |among: &[usize]| placed.fits(self.board, among, self.rules, self.reach);
        if !fits(&[]) {
            return MOST;
        }
        let broken = near.into_iter().filter(|(index, _)| {
            let other = &self.board.shapes[*index];
            match other.source == Source::Courtyard {
                true => clashes(other),
                false => !fits(&[*index]),
            }
        });
        broken.map(|(_, still)| short(still)).sum()
    }
}

fn shifted(shape: &Shape, by: Point) -> Shape {
    let shift = |point: Point| Point::new(point.x + by.x, point.y + by.y);
    Shape {
        occupied: map_outline(&shape.occupied, shift),
        ..shape.clone()
    }
}

/// In millimetres.
const TILE: f64 = 1.0;
/// What is in the way counts as at least and at most so deep.
const LEAST: f64 = 0.05;
const MOST: f64 = 1.0;

/// Which shapes are near a place, tile by tile.
struct Tiles {
    /// The middles of the tiles.
    grid: Grid,
    tiles: Vec<Vec<(usize, Around)>>,
}

impl Tiles {
    fn over(board: &BoardGeometry) -> Self {
        let shapes: Vec<&Shape> = board.shapes.iter().collect();
        let window = occupied_window(&shapes).unwrap_or(Window::square(0.0, 0.0, 0.0));
        let grid = Grid::over(window.grown(TILE), TILE);
        Self {
            grid,
            tiles: vec![Vec::new(); grid.len()],
        }
    }

    fn keep(&mut self, still: (usize, Around), window: Window) {
        for tile in self.meeting(window) {
            self.tiles[tile].push(still);
        }
    }

    /// The tiles that a window meets. Past the grid the ones at its rim count.
    fn meeting(&self, window: Window) -> impl Iterator<Item = usize> {
        let all = self.grid.window();
        let tile = |x: f64, y: f64| {
            let at = Point::new(x.clamp(all.x_min, all.x_max), y.clamp(all.y_min, all.y_max));
            self.grid.cell(at).expect("it is on the grid")
        };
        let width = self.grid.columns;
        let first = tile(window.x_min, window.y_min);
        let last = tile(window.x_max, window.y_max);
        let rows = first / width..=last / width;
        rows.flat_map(move |row| {
            let columns = first % width..=last % width;
            columns.map(move |column| row * width + column)
        })
    }

    /// The shapes near a window. One can come more than once.
    fn under(&self, window: Window) -> impl Iterator<Item = &(usize, Around)> {
        self.meeting(window).flat_map(|tile| &self.tiles[tile])
    }
}

//! A board as a maze: which cells are too close to something for the middle of
//! a track or a via. The distances are those of `check`, which has the last
//! word on whatever is found here.

mod cells;

use std::collections::HashMap;
use std::ops::Range;
use std::sync::Arc;

use pcbcraft_domain::geometry::maze::{Owner, Walls};
use pcbcraft_domain::geometry::{
    outline_window, BoardGeometry, ClearanceClass, ClearanceRules, Demands, Grid, Item, Outline,
    PadForm, Quantity, Shape, Source, Window,
};

use super::super::custom::{beside_hole, Custom};
use super::super::pours::bridge_ends;
use super::cuts::Cuts;
use super::returns::Returns;
use super::spacing::Spacing;
use super::wishes::{Bundles, Costs};

/// Millimetres between two points of the grid, the finest first.
const STEPS: [f64; 4] = [0.025, 0.05, 0.1, 0.2];
/// Points on one layer. A larger board gets a coarser grid.
const POINTS: f64 = 4e6;
/// So far around everything a way may go when the board has no outline yet.
const BEYOND_MM: f64 = 3.0;

/// A track of a net, as wide as it is and as far from others as it has to be.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Pen {
    pub width: f64,
    pub clearance: f64,
    /// Which of [`Kit::askers`] says what gaps custom rules want, and where
    /// they allow nothing.
    pub asker: Option<usize>,
    /// The group of [`Spacing`] whose distances it keeps too.
    pub apart: Option<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Drill {
    pub diameter: f64,
    pub drill: f64,
    pub clearance: f64,
    /// Whether it may be in a pad that is soldered.
    pub in_pad: bool,
    /// As for a [`Pen`].
    pub asker: Option<usize>,
    pub apart: Option<usize>,
}

/// Every size that some net is routed with.
#[derive(Debug, Clone, Default)]
pub(super) struct Kit {
    pub pens: Vec<Pen>,
    pub drills: Vec<Drill>,
    /// One net of all those that custom rules want the same gaps for, and keep
    /// out of the same places.
    pub askers: Vec<String>,
    pub spacing: Spacing,
    pub cuts: Cuts,
    pub costs: Costs,
    pub bundles: Bundles,
    pub returns: Option<Returns>,
}

impl Kit {
    /// How many lists of cells there are, one for each pen on each layer and for
    /// each drill.
    pub fn sizes(&self, layers: usize) -> usize {
        layers * self.pens.len() + self.drills.len()
    }

    /// The asker for a net, or none when no custom rule wants other gaps or
    /// closes some places.
    pub fn asker(&mut self, rules: &ClearanceRules, layers: &[String], net: &str) -> Option<usize> {
        let demands = |net: &str| -> Vec<Arc<Demands>> {
            let tracks = layers.iter().map(|layer| Item::track(net, layer, None));
            let items = tracks.chain([Item::via(net)]);
            items.map(|item| rules.demands(&item)).collect()
        };
        let own = demands(net);
        if own.iter().all(|own| own.goes_as(&Demands::default())) {
            return None;
        }
        let known = self.askers.iter().position(|other| {
            let other = demands(other);
            other
                .iter()
                .zip(&own)
                .all(|(other, own)| other.goes_as(own))
        });
        Some(known.unwrap_or_else(|| {
            self.askers.push(net.to_string());
            self.askers.len() - 1
        }))
    }

    /// The custom rules for a pen on a layer.
    pub fn for_pen<'a>(
        &self,
        pen: &Pen,
        layer: &str,
        (board, rules): (&'a BoardGeometry, &'a ClearanceRules),
    ) -> Option<Custom<'a>> {
        let item = Item::track(&self.askers[pen.asker?], layer, Some(pen.width));
        Some(Custom::of(board, rules, &item))
    }

    pub fn for_drill<'a>(
        &self,
        drill: &Drill,
        (board, rules): (&'a BoardGeometry, &'a ClearanceRules),
    ) -> Option<Custom<'a>> {
        let item = Item::via(&self.askers[drill.asker?]);
        Some(Custom::of(board, rules, &item))
    }

    /// The place of a pen in the list, where it is added when it is new.
    pub fn pen(&mut self, pen: Pen) -> usize {
        let known = self.pens.iter().position(|own| *own == pen);
        known.unwrap_or_else(|| {
            self.pens.push(pen);
            self.pens.len() - 1
        })
    }

    /// The pens of a net with these widths. The first ones keep the distances
    /// that this run wants. Those that keep only the rules of the board come
    /// after them, for places beside pads.
    pub fn pens_of(
        &mut self,
        net: &str,
        widths: &[f64],
        (clearance, asker): (f64, Option<usize>),
    ) -> Vec<usize> {
        let mut pens = Vec::new();
        for apart in self.ways_apart(net) {
            pens.extend(widths.iter().map(|&width| {
                self.pen(Pen {
                    width,
                    clearance,
                    asker,
                    apart,
                })
            }));
        }
        pens
    }

    /// The same for a via.
    pub fn drills_of(&mut self, net: &str, drill: Drill) -> Vec<usize> {
        let ways = self.ways_apart(net).into_iter();
        ways.map(|apart| self.drill(Drill { apart, ..drill }))
            .collect()
    }

    fn ways_apart(&self, net: &str) -> Vec<Option<usize>> {
        let mut ways = vec![self.spacing.group(net), None];
        ways.dedup();
        ways
    }

    pub fn drill(&mut self, drill: Drill) -> usize {
        let known = self.drills.iter().position(|own| *own == drill);
        known.unwrap_or_else(|| {
            self.drills.push(drill);
            self.drills.len() - 1
        })
    }
}

/// The nets by number, for [`Walls`], and how far they keep from each other.
pub(super) struct Nets {
    numbers: HashMap<String, Owner>,
    spacing: Spacing,
}

/// Copper and holes without a net. They are in everybody's way.
const NOBODY: Owner = 1;

impl Nets {
    /// Nets past the last number are in everybody's way.
    pub fn of(board: &BoardGeometry, spacing: &Spacing) -> Self {
        let mut numbers = HashMap::new();
        let mut free = NOBODY + 1..=Walls::LAST_OWNER;
        for net in board.shapes.iter().filter_map(|shape| shape.net.as_ref()) {
            if !numbers.contains_key(net) {
                numbers.insert(net.clone(), free.next().unwrap_or(NOBODY));
            }
        }
        Self {
            numbers,
            spacing: spacing.clone(),
        }
    }

    pub fn number(&self, net: Option<&str>) -> Owner {
        net.and_then(|net| self.numbers.get(net))
            .copied()
            .unwrap_or(NOBODY)
    }

    /// How far a group keeps from a shape because this run wants it.
    fn apart(&self, group: Option<usize>, shape: &Shape) -> f64 {
        self.spacing.from(group, shape.net.as_deref())
    }
}

/// How a shape is in the way of the middle of something.
pub(super) struct Away {
    reach: f64,
    /// The way is inside of the shape, not outside.
    inside: bool,
    /// The number of its net, or nothing when nobody can make room.
    pub owner: Option<Owner>,
}

impl Away {
    pub fn close(&self, grid: &Grid, outline: &Outline, each: &mut dyn FnMut(Range<usize>)) {
        let each = &mut |span: Range<usize>| each(span);
        if self.inside {
            grid.outside(outline, self.reach, each);
        } else {
            grid.near(outline, self.reach, each);
        }
    }
}

/// Close the places where custom rules allow nothing with this radius. Nobody
/// can make room there.
fn close_places(grid: &Grid, custom: &Custom, radius: f64, walls: &mut Walls) {
    for place in custom.closed() {
        let away = Away {
            reach: place.reach(radius),
            inside: place.is_outside,
            owner: None,
        };
        away.close(grid, place.outline, &mut |span| walls.close(span, None));
    }
}

impl Pen {
    /// How a shape is in the way on a layer. Pours are not: they are filled
    /// around a track.
    pub fn away(
        &self,
        shape: &Shape,
        (layer, custom): (&str, Option<&Custom>),
        nets: &Nets,
        step: f64,
    ) -> Option<Away> {
        let half = self.width / 2.0;
        let gap = |what, usual| {
            let on = (shape, Some(layer));
            custom.map_or(usual, |custom| custom.gap_beside(what, on, usual))
        };
        let owner = Some(nets.number(shape.net.as_deref()));
        let (reach, inside, owner) = match &shape.clearance_class {
            _ if shape.source == Source::Zone => return None,
            ClearanceClass::Edge => {
                let gap = gap(Quantity::EdgeClearance, shape.clearance_mm);
                (gap + half, shape.inset, None)
            }
            ClearanceClass::Hole => {
                let gap = gap(beside_hole(shape), shape.clearance_mm);
                (gap + half, false, owner)
            }
            // Nobody makes room there either, but an answer can name it.
            ClearanceClass::Keepout(forbids) if forbids.tracks && shape.layer == layer => {
                (half, false, Some(NOBODY))
            }
            ClearanceClass::Copper { .. } if shape.layer == layer => {
                let gap = shape.gap_to(self.clearance);
                let gap = custom.map_or(gap, |custom| custom.clearance_beside(shape, gap));
                (gap.max(nets.apart(self.apart, shape)) + half, false, owner)
            }
            _ => return None,
        };
        // From one cell to the next, aslant, a track comes a little closer to
        // a corner than at both of them.
        let reach = (reach * reach + step * step / 2.0).sqrt();
        Some(Away {
            reach,
            inside,
            owner,
        })
    }
}

impl Drill {
    /// How a shape is in the way of a via, on any layer, for others and for
    /// its own net.
    pub fn away(
        &self,
        shape: &Shape,
        (rules, custom): (&ClearanceRules, Option<&Custom>),
        nets: &Nets,
    ) -> impl Iterator<Item = Away> {
        let gap = |what, here, usual| {
            custom.map_or(usual, |custom| {
                custom.gap_beside(what, (shape, here), usual)
            })
        };
        let (half, hole) = (self.diameter / 2.0, self.drill / 2.0);
        let owner = Some(nets.number(shape.net.as_deref()));
        let near = |reach: f64, owner: Option<Owner>| Away {
            reach,
            inside: false,
            owner,
        };
        let copper = shape.layer.ends_with(".Cu");
        let found = match &shape.clearance_class {
            _ if shape.source == Source::Zone => [None, None],
            ClearanceClass::Edge => {
                let gap = gap(Quantity::EdgeClearance, None, shape.clearance_mm);
                let edge = Away {
                    inside: shape.inset,
                    ..near(gap + half, None)
                };
                [Some(edge), None]
            }
            ClearanceClass::Hole => {
                let apart = gap(Quantity::HoleToHole, None, rules.min_hole_to_hole);
                let gap = gap(beside_hole(shape), None, shape.clearance_mm);
                [
                    Some(near(apart + hole, Some(NOBODY))),
                    Some(near(gap + half, owner)),
                ]
            }
            ClearanceClass::Keepout(forbids) if forbids.vias && copper => {
                [Some(near(half, Some(NOBODY))), None]
            }
            ClearanceClass::Copper { .. } if copper => {
                let own = shape.gap_to(self.clearance);
                let own = custom.map_or(own, |custom| custom.clearance_beside(shape, own));
                let here = Some(shape.layer.as_str());
                let from_hole = gap(Quantity::HoleClearance, here, rules.min_hole_clearance);
                let own = own.max(nets.apart(self.apart, shape));
                let reach = (own + half).max(from_hole + hole);
                let flat =
                    shape.source == Source::Pad && shape.pad_form.is_some_and(PadForm::is_flat);
                [
                    Some(near(reach, owner)),
                    (flat && !self.in_pad).then(|| near(half, Some(NOBODY))),
                ]
            }
            _ => [None, None],
        };
        found.into_iter().flatten()
    }
}

/// The shapes without those of a via on its second layer and further on: for
/// something that goes through all layers they are the same.
pub(super) fn once<'a>(shapes: impl Iterator<Item = &'a Shape>) -> impl Iterator<Item = &'a Shape> {
    let mut before: Option<&Outline> = None;
    shapes.filter(move |shape| {
        let own = (shape.source == Source::Via).then_some(&shape.occupied);
        let again = own.is_some() && own == before;
        before = own;
        !again
    })
}

/// The closed cells of a board for some pens and vias.
pub(super) struct Field {
    pub grid: Grid,
    /// The layers for tracks, by name.
    pub layers: Vec<String>,
    /// For each pen, for each layer.
    pub tracks: Vec<Vec<Walls>>,
    /// For each drill.
    pub vias: Vec<Walls>,
    /// For each layer the places that are better left alone: where a track
    /// takes a bridge between a pad and its pour away, and where a drawing opens
    /// the solder mask.
    pub dear: Vec<Walls>,
    /// The same for each drill, on all layers.
    pub dear_vias: Vec<Walls>,
}

impl Field {
    /// Without the shapes that `skip` names.
    pub fn of(
        board: &BoardGeometry,
        (rules, nets): (&ClearanceRules, &Nets),
        grid: Grid,
        layers: &[String],
        kit: &Kit,
        skip: &(dyn Fn(usize) -> bool + Sync),
    ) -> Self {
        let shapes = || {
            let shapes = board.shapes.iter().enumerate();
            shapes.filter(|(index, _)| !skip(*index)).map(|own| own.1)
        };
        let track = |pen: &Pen, layer: &str| {
            let mut walls = Walls::new(grid.len());
            let custom = kit.for_pen(pen, layer, (board, rules));
            for shape in shapes() {
                let on = (layer, custom.as_ref());
                if let Some(away) = pen.away(shape, on, nets, grid.step) {
                    away.close(&grid, &shape.occupied, &mut |span| {
                        walls.close(span, away.owner);
                    });
                }
            }
            if let Some(custom) = &custom {
                close_places(&grid, custom, pen.width / 2.0, &mut walls);
            }
            walls
        };
        let via = |drill: &Drill| {
            let mut walls = Walls::new(grid.len());
            let custom = kit.for_drill(drill, (board, rules));
            for shape in once(shapes()) {
                for away in drill.away(shape, (rules, custom.as_ref()), nets) {
                    away.close(&grid, &shape.occupied, &mut |span| {
                        walls.close(span, away.owner);
                    });
                }
            }
            if let Some(custom) = &custom {
                close_places(&grid, custom, drill.diameter / 2.0, &mut walls);
            }
            walls
        };
        let narrow = kit.pens.iter().map(|pen| pen.width / 2.0);
        let narrow = narrow.fold(f64::INFINITY, f64::min);
        let dear = |layers: &[String], radius: f64| {
            let mut walls = Walls::new(grid.len());
            for layer in layers {
                for (net, end, gap) in bridge_ends(board, layer) {
                    let owner = Some(nets.number(Some(net)));
                    grid.around_line(end, end, gap + radius, &mut |span| {
                        walls.close(span, owner);
                    });
                }
                let mask = layer.strip_suffix(".Cu").map(|side| format!("{side}.Mask"));
                let drawings = shapes().filter(|shape| {
                    shape.source == Source::Graphic && Some(&shape.layer) == mask.as_ref()
                });
                for drawing in drawings {
                    grid.near(&drawing.occupied, radius, &mut |span| {
                        walls.close(span, None);
                    });
                }
            }
            walls
        };
        // A track to a pad in such an opening goes to the middle of the pad,
        // not only to its rim.
        let track_dear = |layer: &String| {
            let mut walls = dear(std::slice::from_ref(layer), narrow);
            let pads = shapes().filter(|shape| shape.source == Source::Pad);
            for pad in pads.filter(|pad| pad.net.is_some() && pad.layer == *layer) {
                let owner = nets.number(pad.net.as_deref());
                grid.near(&pad.occupied, 0.0, &mut |span| walls.open(span, owner));
            }
            walls
        };
        let on_layers = layers.iter().map(track_dear);
        let radii = kit.drills.iter().map(|drill| drill.diameter / 2.0);
        let dear_vias = radii.map(|radius| dear(layers, radius)).collect();
        let dear = on_layers.collect();
        let (track, via) = (&track, &via);
        std::thread::scope(|scope| {
            let tracks: Vec<Vec<_>> = kit
                .pens
                .iter()
                .map(|pen| {
                    let layers = layers.iter();
                    layers
                        .map(|layer| scope.spawn(move || track(pen, layer)))
                        .collect()
                })
                .collect();
            let vias: Vec<_> = kit
                .drills
                .iter()
                .map(|drill| scope.spawn(move || via(drill)))
                .collect();
            Self {
                grid,
                layers: layers.to_vec(),
                tracks: tracks
                    .into_iter()
                    .map(|pen| pen.into_iter().map(done).collect())
                    .collect(),
                vias: vias.into_iter().map(done).collect(),
                dear,
                dear_vias,
            }
        })
    }
}

fn done(walls: std::thread::ScopedJoinHandle<'_, Walls>) -> Walls {
    walls.join().expect("the walls were built")
}

/// The board, or everything on it and a little more when it has no outline
/// that is closed.
fn whole(board: &BoardGeometry) -> Option<Window> {
    let around = |outline: bool| {
        let shapes = board.shapes.iter();
        let shapes = shapes.filter(|shape| !outline || shape.inset);
        let windows = shapes
            .filter(|shape| !shape.is_blank())
            .map(|shape| outline_window(&shape.occupied));
        windows.reduce(|all, next| Window {
            x_min: all.x_min.min(next.x_min),
            x_max: all.x_max.max(next.x_max),
            y_min: all.y_min.min(next.y_min),
            y_max: all.y_max.max(next.y_max),
        })
    };
    around(true).or_else(|| Some(around(false)?.grown(BEYOND_MM)))
}

/// A grid over the board for tracks as wide and as far apart as the pens, and
/// one twice as fine for places where that one finds no way.
pub(super) fn grids(board: &BoardGeometry, pens: &[Pen]) -> Vec<Grid> {
    let Some(window) = whole(board) else {
        return Vec::new();
    };
    let needs = pens.iter().map(|pen| pen.width + pen.clearance);
    let needs = needs.fold(f64::INFINITY, f64::min);
    let area = window.width() * window.height();
    let fits = |step: &f64| area / (step * step) <= POINTS;
    let coarse = STEPS.iter().rposition(|step| *step <= needs / 4.0);
    let coarse = coarse.unwrap_or(0);
    let mut steps: Vec<f64> = [Some(coarse), coarse.checked_sub(1)]
        .into_iter()
        .flatten()
        .map(|index| STEPS[index])
        .filter(fits)
        .collect();
    if steps.is_empty() {
        steps.push((area / POINTS).sqrt());
    }
    steps
        .into_iter()
        .map(|step| Grid::over(window, step))
        .filter(|grid| !grid.is_empty())
        .collect()
}

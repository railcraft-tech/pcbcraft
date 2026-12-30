//! What the pours would be if they were filled now. The fills in the board
//! file are as KiCad left them, so they do not know a draft. This is an
//! estimate on a grid, by the same rules: distances to other copper, holes,
//! the board edge, and rule areas, and the least width of a pour.

use std::collections::{BTreeMap, BTreeSet};
use std::ops::Range;
use std::sync::{Arc, OnceLock};

use pcbcraft_domain::geometry::{
    contains, filled_separation, joined_copper, outline_area, outline_window, stadium,
    stadium_axis, window_gap, BoardGeometry, ClearanceClass, ClearanceRules, Each, Grid,
    IslandRule, Islands, Outline, PadForm, PadLink, Point, Pour, Quantity, Shape, Source, Window,
};

use serde_json::{json, Value};

use super::custom::{beside_hole, Custom};
use super::draft::{pads_of, Draft, PadId};

mod drawn;
mod necks;
mod poured;

pub use drawn::Refilled;
use necks::PourNeck;

/// The least and the most between two points of the grid.
const STEPS: [f64; 2] = [0.02, 0.05];
/// Outlines this far apart still touch.
const TOUCH: f64 = 1e-6;
/// Where in a bridge the pen is tried, from its middle to its sides.
const ASIDE: [f64; 5] = [0.0, 0.5, -0.5, 1.0, -1.0];
/// Points for one pour. A larger one gets a coarser grid.
const POINTS: f64 = 2e6;

/// One pour on one of its layers.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Fill {
    /// An index into the pours of the board.
    pub pour: usize,
    pub layer: String,
    /// Where the middle of a pen as wide as the least width can be.
    pub islands: Islands,
    /// Of each island in square millimetres, with the edge the pen draws.
    pub areas: Vec<f64>,
    /// Those with a pad. The others are taken away.
    kept: Vec<bool>,
    /// Which bridges of a pad are not there, because something is in the way.
    /// Pads with all of them are left out.
    cut: BTreeMap<PadId, [bool; 4]>,
    /// Which of them end where the island of another pour was at first.
    short: BTreeMap<PadId, [bool; 4]>,
}

/// Every pour of a board as it would be filled.
#[derive(Debug, Clone, Default)]
pub(super) struct Fills {
    pub fills: Vec<Fill>,
    /// The copper of each net that has a pour, in groups that are connected,
    /// the one with most pads first. Copper without a pad is left out.
    pub nets: BTreeMap<String, Vec<Group>>,
    /// Pads of each net that has some with too few bridges to its pours.
    pub starved: BTreeMap<String, Pads>,
    necks: OnceLock<Vec<PourNeck>>,
}

pub(super) type Pads = BTreeSet<PadId>;

/// Copper of one net that is connected.
#[derive(Debug, Clone, Default)]
pub(super) struct Group {
    pub pads: Pads,
    /// Tracks, vias, and pads, as indexes into the shapes of the board.
    pub shapes: Vec<usize>,
    /// A fill and an island of it, from 1.
    pub islands: Vec<(usize, u32)>,
}

impl Fill {
    /// The areas of the islands that stay.
    pub fn areas(&self) -> Vec<f64> {
        let areas = self.areas.iter().zip(&self.kept);
        areas.filter(|own| *own.1).map(|own| *own.0).collect()
    }

    /// Whether an island that stays is at a cell.
    pub fn keeps(&self, cell: usize) -> bool {
        let island = self.islands.at(cell);
        island.is_some_and(|island| self.kept[island as usize - 1])
    }

    /// The islands closer to an outline than `reach`, from 0.
    fn beside(&self, outline: &Outline, reach: f64) -> BTreeSet<usize> {
        let mut found = BTreeSet::new();
        self.islands.grid.near(outline, reach, &mut |span| {
            found.extend(span.filter_map(|cell| self.islands.at(cell)));
        });
        found.into_iter().map(|own| own as usize - 1).collect()
    }
}

/// Something a pour keeps away from.
struct Obstacle<'a> {
    what: What<'a>,
    window: Window,
    /// From it to the middle of the pen.
    reach: f64,
    stops: Stops,
}

/// What ends at an obstacle.
#[derive(Clone, Copy, PartialEq)]
enum Stops {
    Everything,
    /// The gap around a pad, which has bridges across it.
    AllButBridges,
    /// The outline of a pour of the same net that goes first. The copper goes
    /// up to it.
    Pour,
}

enum What<'a> {
    Outline(&'a Outline),
    /// The pour is inside of it.
    Border(&'a Outline),
    Fill(&'a Fill),
}

impl<'a> Obstacle<'a> {
    fn new(outline: &'a Outline, reach: f64) -> Self {
        Self {
            what: What::Outline(outline),
            window: outline_window(outline),
            reach,
            stops: Stops::Everything,
        }
    }

    fn border(outline: &'a Outline, reach: f64) -> Self {
        Self {
            what: What::Border(outline),
            ..Self::new(outline, reach)
        }
    }

    fn close(&self, grid: &Grid, each: Each<'_>) {
        let each = &mut |span: Range<usize>| each(span);
        if let What::Border(outline) = self.what {
            return grid.outside(outline, self.reach, each);
        }
        let window = grid.window();
        if window_gap(window, self.window) > self.reach {
            return;
        }
        match &self.what {
            What::Outline(outline) => grid.near(outline, self.reach, each),
            What::Fill(fill) => {
                for cell in 0..grid.len() {
                    let at = fill.islands.grid.cell(grid.point(cell));
                    if at.is_some_and(|at| fill.keeps(at)) {
                        each(cell..cell + 1);
                    }
                }
                let border = fill.islands.border_in(window.grown(self.reach));
                for cell in border.filter(|cell| fill.keeps(*cell)) {
                    let at = fill.islands.grid.point(cell);
                    grid.around_line(at, at, self.reach, each);
                }
            }
            What::Border(_) => unreachable!(),
        }
    }
}

/// Fill every pour of a board.
pub(super) fn refill(board: &BoardGeometry, rules: &ClearanceRules) -> Fills {
    let (mut fills, mut nets) = fill(board, rules, Vec::new(), &[]);
    // As in KiCad, a pour takes the place of the islands of others that went,
    // but the bridges of pads there are not drawn any more.
    let layers = fills.iter().enumerate().filter(|(index, fill)| {
        let own = &board.pours[fill.pour];
        let window = outline_window(&own.outline);
        let mut later = fills[index + 1..].iter();
        fill.kept.contains(&false)
            && later.any(|later| {
                let other = &board.pours[later.pour];
                later.layer == fill.layer
                    && (other.net != own.net || own.net.is_none())
                    && window_gap(window, outline_window(&other.outline)) <= 0.0
            })
    });
    let layers: BTreeMap<String, usize> = layers
        .map(|own| (own.1.layer.clone(), own.0))
        .rev()
        .collect();
    if !layers.is_empty() {
        let stays = fills.iter().enumerate().filter(|(index, fill)| {
            let first = layers.get(&fill.layer);
            first.is_none_or(|first| index <= first)
        });
        let stays = stays.map(|(_, fill)| fill.clone()).collect();
        (fills, nets) = fill(board, rules, stays, &fills);
    }
    let starved = nets
        .keys()
        .map(|net| (net.clone(), starved(board, rules, net, &fills)))
        .filter(|own| !own.1.is_empty())
        .collect();
    Fills {
        fills,
        nets,
        starved,
        necks: OnceLock::new(),
    }
}

/// Fill the pours that are not filled yet, and take away what goes then.
/// `before` is how all of them were filled the first time.
fn fill(
    board: &BoardGeometry,
    rules: &ClearanceRules,
    filled: Vec<Fill>,
    before: &[Fill],
) -> (Vec<Fill>, BTreeMap<String, Vec<Group>>) {
    let layers = board.copper_layers.iter();
    let mut fills: Vec<Fill> = std::thread::scope(|scope| {
        let running: Vec<_> = layers
            .map(|layer| {
                let own = filled.iter().filter(|fill| fill.layer == *layer);
                let own: Vec<Fill> = own.cloned().collect();
                let before = before.iter().filter(|fill| fill.layer == *layer);
                let before: Vec<&Fill> = before.collect();
                scope.spawn(|| fill_layer(board, rules, layer, own, before))
            })
            .collect();
        let done = running.into_iter();
        done.flat_map(|layer| layer.join().expect("a pour was filled"))
            .collect()
    });
    let nets: BTreeSet<&str> = board
        .pours
        .iter()
        .filter_map(|pour| pour.net.as_deref())
        .collect();
    let nets: BTreeMap<String, Vec<Group>> = nets
        .into_iter()
        .map(|net| (net.to_string(), connected(board, net, &fills, &Pads::new())))
        .collect();
    take_loose_away(board, &nets, &mut fills);
    (fills, nets)
}

/// The islands no pad is connected to go, unless the pour keeps them. As in
/// KiCad, they all stay when no pad is connected to any on that layer.
fn take_loose_away(board: &BoardGeometry, nets: &BTreeMap<String, Vec<Group>>, fills: &mut [Fill]) {
    let groups = nets.values().flatten();
    let held: BTreeSet<(usize, u32)> = groups.flat_map(|group| group.islands.clone()).collect();
    for (index, fill) in fills.iter_mut().enumerate() {
        let pour = &board.pours[fill.pour];
        let islands = (index, 0)..(index + 1, 0);
        let whole = pour.net.is_none() || held.range(islands).next().is_none();
        for island in 0..fill.areas.len() {
            fill.kept[island] = whole
                || held.contains(&(index, island as u32 + 1))
                || match pour.islands {
                    IslandRule::Remove => false,
                    IslandRule::Keep => true,
                    IslandRule::RemoveBelow(area) => fill.areas[island] >= area,
                };
        }
    }
}

/// The pours of one layer, those that go first at the front. The first of them
/// can be there already.
fn fill_layer(
    board: &BoardGeometry,
    rules: &ClearanceRules,
    layer: &str,
    mut fills: Vec<Fill>,
    before: Vec<&Fill>,
) -> Vec<Fill> {
    let own = |pour: &Pour| pour.layers.iter().any(|own| own == layer);
    let mut order: Vec<usize> = (0..board.pours.len())
        .filter(|&pour| own(&board.pours[pour]))
        .collect();
    // As in KiCad, the greater id goes first when the priority is the same.
    order.sort_by_key(|&pour| {
        let pour = &board.pours[pour];
        std::cmp::Reverse((pour.priority, &pour.id))
    });
    for index in order.split_off(fills.len()) {
        let pour = &board.pours[index];
        let grid = grid_for(board, pour);
        let obstacles = obstacles(board, rules, pour, layer, &fills);
        let islands = Islands::find(grid, &|grid, each| {
            for obstacle in &obstacles {
                obstacle.close(grid, each);
            }
        });
        let areas = islands.grown_areas(pour.min_width_mm / 2.0);
        let before = before.get(fills.len());
        let short = before.map(|before| before.short_bridges(board, pour));
        fills.push(Fill {
            pour: index,
            layer: layer.into(),
            kept: vec![true; areas.len()],
            cut: cut_bridges(board, pour, layer, &obstacles),
            short: short.unwrap_or_default(),
            areas,
            islands,
        });
    }
    fills
}

/// Over the pour, as far as the board goes.
fn grid_for(board: &BoardGeometry, pour: &Pour) -> Grid {
    let mut window = outline_window(&pour.outline);
    let edges = board.shapes.iter().filter(|shape| shape.inset);
    let edges = edges.map(|edge| outline_window(&edge.occupied));
    if let Some(edge) = edges.reduce(|all, next| Window {
        x_min: all.x_min.min(next.x_min),
        x_max: all.x_max.max(next.x_max),
        y_min: all.y_min.min(next.y_min),
        y_max: all.y_max.max(next.y_max),
    }) {
        window = Window {
            x_min: window.x_min.max(edge.x_min),
            x_max: window.x_max.min(edge.x_max),
            y_min: window.y_min.max(edge.y_min),
            y_max: window.y_max.min(edge.y_max),
        };
    }
    let area = window.width().max(0.0) * window.height().max(0.0);
    let step = (pour.min_width_mm / 4.0).clamp(STEPS[0], STEPS[1]);
    Grid::over(window, step.max((area / POINTS).sqrt()))
}

fn obstacles<'a>(
    board: &'a BoardGeometry,
    rules: &'a ClearanceRules,
    pour: &'a Pour,
    layer: &'a str,
    before: &'a [Fill],
) -> Vec<Obstacle<'a>> {
    let pen = pour.min_width_mm / 2.0;
    let gap = pour.gap_mm.max(rules.for_net(pour.net.as_deref()));
    let custom = Custom::of_pour(board, rules, (pour, layer));
    let mut found = vec![Obstacle::border(&pour.outline, pen)];
    found.extend(pour.holes.iter().map(|hole| Obstacle::new(hole, pen)));
    for shape in &board.shapes {
        let same = pour.net.is_some() && shape.net == pour.net;
        let on = (shape, Some(layer));
        let to_edge = || custom.gap_beside(Quantity::EdgeClearance, on, shape.clearance_mm);
        let away = match (&shape.clearance_class, shape.source) {
            // The other pours are filled anew too.
            (_, Source::Zone) => None,
            (ClearanceClass::Edge, _) if shape.inset => {
                found.push(Obstacle::border(&shape.occupied, to_edge() + pen));
                None
            }
            (ClearanceClass::Edge, _) => Some(to_edge()),
            (ClearanceClass::Hole, _) => {
                let gap = || custom.gap_beside(beside_hole(shape), on, shape.clearance_mm);
                (!same).then(gap)
            }
            (ClearanceClass::Keepout(forbids), _) => {
                (forbids.pours && shape.layer == layer).then_some(0.0)
            }
            (ClearanceClass::Copper { .. }, _) if shape.layer != layer => None,
            (ClearanceClass::Copper { .. }, _) if !same => {
                Some(custom.clearance_beside(shape, gap.max(shape.clearance_mm)))
            }
            (ClearanceClass::Copper { .. }, _) => match link(pour, shape) {
                PadLink::None => Some(gap),
                PadLink::Thermal => {
                    let around = Obstacle::new(&shape.occupied, thermal_gap(pour, shape) + pen);
                    found.push(Obstacle {
                        stops: Stops::AllButBridges,
                        ..around
                    });
                    None
                }
                _ => None,
            },
            (ClearanceClass::None, _) => None,
        };
        found.extend(away.map(|away| Obstacle::new(&shape.occupied, away + pen)));
    }
    for fill in before {
        let other = &board.pours[fill.pour];
        if other.net == pour.net && pour.net.is_some() {
            // KiCad cuts this pour at the outline of the one that goes first.
            // An outline with holes is left out: the two count twice there.
            if other.holes.is_empty() {
                found.push(Obstacle {
                    stops: Stops::Pour,
                    ..Obstacle::new(&other.outline, 0.0)
                });
            }
        } else {
            found.push(Obstacle {
                what: What::Fill(fill),
                window: fill.islands.grid.window(),
                reach: gap.max(other.gap_mm) + pen + other.min_width_mm / 2.0,
                stops: Stops::Everything,
            });
        }
    }
    found
}

/// How copper of the net is connected to its pour: all but pads solidly.
fn link(pour: &Pour, shape: &Shape) -> PadLink {
    let own = shape.relief.and_then(|relief| relief.link);
    match (shape.source, own.unwrap_or(pour.pads)) {
        (Source::Pad, PadLink::ThermalThrough) if shape.pad_form.is_some_and(PadForm::is_flat) => {
            PadLink::Solid
        }
        (Source::Pad, PadLink::ThermalThrough) => PadLink::Thermal,
        (Source::Pad, link) => link,
        _ => PadLink::Solid,
    }
}

fn thermal_gap(pour: &Pour, pad: &Shape) -> f64 {
    let own = pad.relief.and_then(|relief| relief.gap_mm);
    own.unwrap_or(pour.thermal_gap_mm)
}

/// How wide the bridges of a pad are: not wider than the pad. `None` when that
/// is less than the least width of the pour, which has none then.
fn bridge_width(pour: &Pour, pad: &Shape) -> Option<f64> {
    let relief = pad.relief?;
    let wide = relief.bridge_mm.unwrap_or(pour.bridge_mm);
    let wide = wide.min(relief.narrow_side(&pad.occupied));
    (wide > pour.min_width_mm - TOUCH).then_some(wide)
}

/// The pads with bridges to a pour.
fn bridged_pads<'a>(
    board: &'a BoardGeometry,
    pour: &'a Pour,
    layer: &'a str,
) -> impl Iterator<Item = &'a Shape> {
    board.shapes.iter().filter(move |shape| {
        shape.source == Source::Pad
            && shape.layer == layer
            && shape.net.is_some()
            && shape.net == pour.net
            && link(pour, shape) == PadLink::Thermal
    })
}

/// The bridges that a pen as wide as the least width of the pour cannot draw,
/// because it comes too close to other copper on the way.
fn cut_bridges(
    board: &BoardGeometry,
    pour: &Pour,
    layer: &str,
    obstacles: &[Obstacle<'_>],
) -> BTreeMap<PadId, [bool; 4]> {
    let pen = pour.min_width_mm / 2.0;
    let cut = bridged_pads(board, pour, layer).filter_map(|pad| {
        let Some(wide) = bridge_width(pour, pad) else {
            return Some((PadId::of(pad), [true; 4]));
        };
        let reach = thermal_gap(pour, pad) + pen;
        let window = outline_window(&pad.occupied).grown(reach + wide);
        let near = obstacles.iter().filter_map(|other| match other.what {
            What::Outline(outline) if other.stops == Stops::Everything => {
                (window_gap(window, other.window) < other.reach).then_some((outline, other.reach))
            }
            _ => None,
        });
        let near: Vec<(&Outline, f64)> = near.collect();
        // From where the pen touches the pad to the pour.
        let ends = |reach: f64| pad.relief?.ends(&pad.occupied, reach);
        let (starts, ends) = (ends(pen)?, ends(reach)?);
        let cut = std::array::from_fn(|index| {
            let (from, to) = (starts[index], ends[index]);
            let middle = outline_window(&pad.occupied).center();
            let long = (to.x - middle.x).hypot(to.y - middle.y);
            let aside = |share: f64| {
                let aside = share * (wide / 2.0 - pen) / long;
                let (x, y) = (aside * (middle.y - to.y), aside * (to.x - middle.x));
                [from, to].map(|at| Point::new(at.x + x, at.y + y))
            };
            !ASIDE.iter().map(|&share| aside(share)).any(|[from, to]| {
                let line = stadium(from, to, pen);
                near.iter().all(|(outline, reach)| {
                    filled_separation(&line, outline).distance > reach - pen / 2.0 - TOUCH
                })
            })
        });
        Some((PadId::of(pad), cut))
    });
    cut.filter(|(_, cut)| cut.contains(&true)).collect()
}

/// A bridge from the middle of a pad to its pour.
struct Bridge {
    from: Point,
    to: Point,
    width: f64,
    /// What it ends in, from 0.
    island: Option<usize>,
}

impl Bridge {
    /// Whether two bridges of a pour meet between their pads. They join these
    /// where the pour itself does not fit between them.
    fn meets(&self, other: &Self) -> bool {
        let on = |at: Point, own: &Self| {
            let (x, y) = (own.to.x - own.from.x, own.to.y - own.from.y);
            let long = x.hypot(y);
            let at = Point::new(at.x - own.from.x, at.y - own.from.y);
            let (along, aside) = (at.x * x + at.y * y, at.x * y - at.y * x);
            (-TOUCH..long + TOUCH).contains(&(along / long))
                && (aside / long).abs() < own.width / 2.0 + TOUCH
        };
        on(self.to, other) && on(other.to, self)
    }
}

impl Fill {
    /// The bridges of a pad, or `None` when nobody knows where they are.
    fn bridges(&self, pour: &Pour, pad: &Shape) -> Option<Vec<Bridge>> {
        let pen = pour.min_width_mm / 2.0;
        let reach = thermal_gap(pour, pad) + pen;
        let ends = pad.relief?.ends(&pad.occupied, reach)?;
        let from = outline_window(&pad.occupied).center();
        let width = bridge_width(pour, pad).unwrap_or_default();
        let pad = PadId::of(pad);
        let (cut, short) = (self.cut.get(&pad), self.short.get(&pad));
        let ends = ends.into_iter().enumerate();
        let ends = ends.filter(|(index, _)| !cut.is_some_and(|cut| cut[*index]));
        let bridges = ends.map(|(index, to)| {
            let end = Outline::Circle {
                center: to,
                radius: 0.0,
            };
            let island = self.beside(&end, pen).into_iter().next();
            Bridge {
                from,
                to,
                width,
                island: island.filter(|_| !short.is_some_and(|short| short[index])),
            }
        });
        Some(bridges.collect())
    }

    /// The bridges that do not end in the pour.
    fn short_bridges(&self, board: &BoardGeometry, pour: &Pour) -> BTreeMap<PadId, [bool; 4]> {
        let pen = pour.min_width_mm / 2.0;
        let short = bridged_pads(board, pour, &self.layer).filter_map(|pad| {
            let ends = pad
                .relief?
                .ends(&pad.occupied, thermal_gap(pour, pad) + pen)?;
            let short = ends.map(|center| {
                let end = Outline::Circle {
                    center,
                    radius: 0.0,
                };
                self.beside(&end, pen).is_empty()
            });
            Some((PadId::of(pad), short))
        });
        short.filter(|(_, short)| short.contains(&true)).collect()
    }
}

/// Where the bridges of pads end on a layer, with the net and how far a pour of
/// it keeps away from other copper.
pub(super) fn bridge_ends<'a>(
    board: &'a BoardGeometry,
    layer: &'a str,
) -> impl Iterator<Item = (&'a str, Point, f64)> {
    let pours = board.pours.iter();
    let pours = pours.filter(move |pour| pour.layers.iter().any(|own| own == layer));
    pours.flat_map(move |pour| {
        let pen = pour.min_width_mm / 2.0;
        bridged_pads(board, pour, layer).flat_map(move |pad| {
            let relief = pad.relief.as_ref();
            let reach = thermal_gap(pour, pad) + pen;
            let ends = relief.and_then(|own| own.ends(&pad.occupied, reach));
            let ends = ends.into_iter().flatten();
            let ends = ends.filter(|end| contains(&pour.outline, *end));
            ends.map(move |end| (pad.net.as_deref().unwrap_or_default(), end, pour.gap_mm))
        })
    })
}

/// The pads of a net that fewer bridges tie to its pours than the rules ask
/// for. Tracks that leave the pad count as bridges. KiCad's DRC reports such
/// pads as starved, but not those without any bridge. A bridge to an island
/// counts like one to the rest of the pour, because KiCad counts it too.
pub(super) fn starved(
    board: &BoardGeometry,
    rules: &ClearanceRules,
    net: &str,
    fills: &[Fill],
) -> Pads {
    let mut starved = Pads::new();
    let own = |shape: &&Shape| shape.net.as_deref() == Some(net);
    for fill in fills {
        let pour = &board.pours[fill.pour];
        if pour.net.as_deref() != Some(net) || rules.min_bridges == 0 {
            continue;
        }
        let copper = board.shapes.iter().filter(own);
        let copper = copper.filter(|shape| shape.layer == fill.layer);
        let copper = copper.filter(|shape| shape.source != Source::Zone);
        let copper: Vec<&Shape> = copper.collect();
        let pads = copper.iter();
        let pads = pads.filter(|shape| link(pour, shape) == PadLink::Thermal);
        let pads = pads.filter_map(|pad| Some((pad, fill.bridges(pour, pad)?)));
        let pads: Vec<_> = pads.collect();
        for (index, (pad, bridges)) in pads.iter().enumerate() {
            let others = pads.iter().enumerate().filter(|other| other.0 != index);
            let others = others.flat_map(|other| &other.1 .1);
            let others: Vec<&Bridge> = others.filter(|other| other.island.is_none()).collect();
            let is_tied = |bridge: &&Bridge| {
                bridge.island.is_some() || others.iter().any(|other| bridge.meets(other))
            };
            let mut tied = bridges.iter().filter(is_tied).count();
            if tied == 0 {
                continue;
            }
            if tied < rules.min_bridges {
                let near = thermal_gap(pour, pad) / 2.0;
                let inside = |at: Point| {
                    let at = Outline::Circle {
                        center: at,
                        radius: 0.0,
                    };
                    filled_separation(&pad.occupied, &at).distance <= near
                };
                let tracks = copper.iter().filter(|shape| shape.source == Source::Track);
                let axes = tracks.filter_map(|track| match &track.occupied {
                    Outline::Path(path) => stadium_axis(path),
                    Outline::Circle { .. } => None,
                });
                tied += axes.filter(|axis| inside(axis.0) != inside(axis.1)).count();
            }
            if tied < rules.min_bridges {
                starved.insert(PadId::of(pad));
            }
        }
    }
    starved
}

/// The copper of a net with pads, joined by its pours, group by group, the one
/// with most pads first. The bridges of `loose` pads do not count.
pub(super) fn connected(
    board: &BoardGeometry,
    net: &str,
    fills: &[Fill],
    loose: &Pads,
) -> Vec<Group> {
    let groups = joined_copper(board, net, false);
    let own = |fill: &Fill| board.pours[fill.pour].net.as_deref() == Some(net);
    let own: Vec<usize> = (0..fills.len()).filter(|&fill| own(&fills[fill])).collect();
    // First the groups of copper, then the islands of each pour.
    let mut first = vec![groups.len()];
    for &fill in &own {
        first.push(first.last().expect("it has one") + fills[fill].areas.len());
    }
    let mut joined = Joined((0..first[own.len()]).collect());
    for (at, &fill) in own.iter().enumerate() {
        let one = &fills[fill];
        let pour = &board.pours[one.pour];
        let pen = pour.min_width_mm / 2.0;
        let rounding = one.islands.grid.step / 2.0;
        let mut open: Vec<(usize, Bridge)> = Vec::new();
        for (group, shapes) in groups.iter().enumerate() {
            for shape in shapes.iter().map(|&index| &board.shapes[index]) {
                let islands: Vec<usize> = match link(pour, shape) {
                    _ if shape.layer != one.layer => continue,
                    PadLink::None => continue,
                    PadLink::Thermal => {
                        if !loose.is_empty() && loose.contains(&PadId::of(shape)) {
                            continue;
                        }
                        let reach = thermal_gap(pour, shape) + pen + 3.0 * rounding;
                        let beside = || one.beside(&shape.occupied, reach).into_iter();
                        match one.bridges(pour, shape) {
                            None => beside().collect(),
                            Some(bridges) => {
                                let (tied, blocked): (Vec<_>, Vec<_>) = bridges
                                    .into_iter()
                                    .partition(|bridge| bridge.island.is_some());
                                open.extend(blocked.into_iter().map(|bridge| (group, bridge)));
                                tied.iter().filter_map(|bridge| bridge.island).collect()
                            }
                        }
                    }
                    _ => {
                        let beside = one.beside(&shape.occupied, pen + rounding);
                        beside.into_iter().collect()
                    }
                };
                for island in islands {
                    joined.join(group, first[at] + island);
                }
            }
        }
        for (index, (group, bridge)) in open.iter().enumerate() {
            for (other, beside) in &open[index + 1..] {
                if group != other && bridge.meets(beside) {
                    joined.join(*group, *other);
                }
            }
        }
        for (later, &other) in own.iter().enumerate().skip(at + 1) {
            let other = &fills[other];
            if other.layer == one.layer {
                let pens = [pour, &board.pours[other.pour]];
                for (island, meets) in meetings(one, other, pens) {
                    joined.join(first[at] + island, first[later] + meets);
                }
            }
        }
    }
    let mut all: BTreeMap<usize, Group> = BTreeMap::new();
    for (group, shapes) in groups.into_iter().enumerate() {
        let one = all.entry(joined.root(group)).or_default();
        one.pads.extend(pads_of(board, &shapes));
        one.shapes.extend(shapes);
    }
    all.retain(|_, group| !group.pads.is_empty());
    for (at, &fill) in own.iter().enumerate() {
        for island in 0..fills[fill].areas.len() {
            if let Some(group) = all.get_mut(&joined.root(first[at] + island)) {
                group.islands.push((fill, island as u32 + 1));
            }
        }
    }
    let mut groups: Vec<Group> = all.into_values().collect();
    groups.sort_by_key(|group| std::cmp::Reverse(group.pads.len()));
    groups
}

/// The islands of two pours of a net that touch or lie on each other.
fn meetings(one: &Fill, other: &Fill, pours: [&Pour; 2]) -> BTreeSet<(usize, usize)> {
    let mut found = BTreeSet::new();
    let [outline, beside] = pours.map(|pour| &pour.outline);
    // The grid cannot see a hair between them.
    if filled_separation(outline, beside).distance > TOUCH {
        return found;
    }
    let (grid, there) = (&one.islands.grid, &other.islands.grid);
    let pens: f64 = pours.iter().map(|pour| pour.min_width_mm / 2.0).sum();
    let reach = pens + grid.step + there.step;
    for cell in one.islands.border() {
        let (at, Some(own)) = (grid.point(cell), one.islands.at(cell)) else {
            continue;
        };
        there.around_line(at, at, reach, &mut |span| {
            let islands = span.filter_map(|cell| other.islands.at(cell));
            found.extend(islands.map(|meets| (own as usize - 1, meets as usize - 1)));
        });
    }
    found
}

/// How the pours of a net on a layer are divided, by their areas.
type Pieces = BTreeMap<(String, String), Vec<f64>>;

/// What the pours of a board were filled with when it was saved.
pub(super) fn saved_pieces(board: &BoardGeometry) -> Pieces {
    let mut pieces = Pieces::new();
    for pour in &board.pours {
        for layer in &pour.layers {
            let net = pour.net.clone().unwrap_or_default();
            pieces.entry((net, layer.clone())).or_default();
        }
    }
    let filled = board
        .shapes
        .iter()
        .filter(|shape| shape.source == Source::Zone);
    for shape in filled {
        let key = (shape.net.clone().unwrap_or_default(), shape.layer.clone());
        // Teardrops are zones too, in places without a pour.
        if let Some(areas) = pieces.get_mut(&key) {
            areas.push(outline_area(&shape.occupied));
        }
    }
    pieces
}

/// One entry for each net and layer with a pour. What is in `now` and not in
/// `before` has been there before too: a draft has no pours of its own.
pub(super) fn pieces_json(now: &Pieces, before: &Pieces) -> Vec<Value> {
    let measured = |areas: &[f64]| {
        let total: f64 = areas.iter().sum();
        let largest = areas.iter().copied().fold(0.0, f64::max);
        let share = if total > 0.0 { largest / total } else { 0.0 };
        json!({
            "islands": areas.len(),
            "areaMm2": (total * 100.0).round() / 100.0,
            "largest": (share * 1000.0).round() / 1000.0,
        })
    };
    let entries = now.iter().map(|(key, areas)| {
        let mut entry = measured(areas);
        entry["net"] = json!(key.0);
        entry["layer"] = json!(key.1);
        entry["before"] = before.get(key).map_or(Value::Null, |areas| measured(areas));
        entry
    });
    entries.collect()
}

/// Whether a pour has more islands than it had.
fn divided(entry: &Value) -> bool {
    // A new one was in no pieces before.
    let before = entry["before"]["islands"].as_u64();
    entry["islands"].as_u64() > before.or(Some(1))
}

impl Fills {
    fn pieces(&self, board: &BoardGeometry) -> Pieces {
        let mut pieces = Pieces::new();
        for fill in &self.fills {
            let net = board.pours[fill.pour].net.clone().unwrap_or_default();
            let areas = pieces.entry((net, fill.layer.clone())).or_default();
            areas.extend(fill.areas());
        }
        pieces
    }
}

impl Draft {
    /// The pours as they would be filled with the draft on the board.
    pub(super) fn fills(&self) -> &Fills {
        self.shared_fills()
    }

    pub(super) fn shared_fills(&self) -> &Arc<Fills> {
        self.fills
            .get_or_init(|| Arc::new(refill(&self.board, &self.rules)))
    }

    /// The same without the draft, so that both are the same estimate.
    pub(super) fn base_fills(&self) -> &Fills {
        self.base_fills
            .get_or_init(|| refill(&self.base, &self.rules))
    }

    /// The pours as they would be if they were filled now: the islands of
    /// each, and the pads that lose their connection.
    pub fn refill(&self) -> Value {
        let nets = self.fills().nets.iter().map(|(net, groups)| {
            json!({
                "net": net,
                "joined": groups.len() <= 1,
                "groups": groups.len(),
                "cutOff": self.cut_off(net),
                "starved": pad_names(&self.starved(net)),
            })
        });
        json!({
            "unit": "mm",
            "pours": self.pours_json(),
            "nets": nets.collect::<Vec<_>>(),
            "necks": self.necks_json(),
        })
    }

    fn pours_json(&self) -> Vec<Value> {
        let now = self.fills().pieces(&self.board);
        pieces_json(&now, &self.base_fills().pieces(&self.base))
    }

    /// The pours that the draft divides, and the nets that are in pieces then.
    pub(super) fn pours_cut(&self) -> (Vec<Value>, Vec<Value>) {
        if self.board.pours.is_empty() || self.is_empty() {
            return Default::default();
        }
        let mut pours = self.pours_json();
        pours.retain(divided);
        let nets = self.fills().nets.keys();
        let nets = nets.map(|net| (net, self.cut_off(net)));
        let nets = nets.filter(|(_, pads)| !pads.is_empty());
        let nets = nets.map(|(net, pads)| json!({"net": net, "pads": pads}));
        (pours, nets.collect())
    }

    /// Whether a pour of a net touches the round end of a track this wide.
    pub(super) fn is_poured(&self, at: Point, width: f64, layer: &str, net: &str) -> bool {
        let own = |pour: &Pour| pour.net.as_deref() == Some(net);
        if !self.board.pours.iter().any(own) {
            return false;
        }
        let at = Outline::Circle {
            center: at,
            radius: width / 2.0,
        };
        let mut fills = self.fills().fills.iter();
        fills.any(|fill| {
            let pour = &self.board.pours[fill.pour];
            let islands = || fill.beside(&at, pour.min_width_mm / 2.0);
            own(pour) && fill.layer == layer && islands().iter().any(|&island| fill.kept[island])
        })
    }

    pub(super) fn starved_json(&self) -> Vec<Value> {
        if self.board.pours.is_empty() || self.is_empty() {
            return Vec::new();
        }
        let nets = self.fills().starved.keys();
        let nets = nets.map(|net| (net, self.starved(net)));
        let nets = nets.filter(|own| !own.1.is_empty());
        nets.map(|(net, pads)| json!({"net": net, "pads": pad_names(&pads)}))
            .collect()
    }

    /// The pads that have too few bridges to their pour with the draft, and had
    /// enough on the board.
    pub(super) fn starved(&self, net: &str) -> Pads {
        let of = |fills: &Fills| fills.starved.get(net).cloned().unwrap_or_default();
        let now = of(self.fills());
        if now.is_empty() {
            return now;
        }
        &now - &of(self.base_fills())
    }

    /// The pads that would no longer be connected to most of those they are
    /// connected to on the board. Empty for a net that had no pour there.
    pub(super) fn cut_off(&self, net: &str) -> Vec<String> {
        let poured = |pour: &Pour| pour.net.as_deref() == Some(net);
        if !self.base.pours.iter().any(poured) {
            return Vec::new();
        }
        let nets = (self.fills().nets.get(net), self.base_fills().nets.get(net));
        let (Some(now), Some(before)) = nets else {
            return Vec::new();
        };
        let now: Vec<&BTreeSet<_>> = now.iter().map(|group| &group.pads).collect();
        let mut lost = Pads::new();
        for pads in before.iter().map(|group| &group.pads) {
            // Of equal parts the first stays.
            let most = now.iter().rev();
            let most = most.max_by_key(|now| pads.intersection(now).count());
            let away = pads.iter();
            let away = away.filter(|&pad| !most.is_some_and(|now| now.contains(pad)));
            lost.extend(away.cloned());
        }
        pad_names(&lost)
    }
}

fn pad_names(pads: &Pads) -> Vec<String> {
    pads.iter().map(PadId::to_string).collect()
}

/// Which of several things are connected.
struct Joined(Vec<usize>);

impl Joined {
    fn root(&mut self, mut at: usize) -> usize {
        while self.0[at] != at {
            self.0[at] = self.0[self.0[at]];
            at = self.0[at];
        }
        at
    }

    fn join(&mut self, one: usize, other: usize) {
        let (one, other) = (self.root(one), self.root(other));
        self.0[one] = other;
    }
}

#[cfg(test)]
pub(super) mod tests {
    use pcbcraft_domain::geometry::{apply_clearance, rectangle, Forbids, Relief};

    use super::super::check::tests::{board as empty, rules, shape};
    use super::super::check::Candidate;
    use super::*;

    const ALL: Forbids = Forbids {
        tracks: false,
        vias: false,
        pads: false,
        pours: true,
        parts: false,
    };

    fn at(x: f64, y: f64) -> Point {
        Point::new(x, y)
    }

    pub(crate) fn pour(net: &str, outline: Outline) -> Pour {
        Pour {
            id: net.into(),
            name: String::new(),
            net: Some(net.into()),
            layers: vec!["B.Cu".into()],
            outline,
            holes: Vec::new(),
            priority: 0,
            gap_mm: 0.3,
            min_width_mm: 0.2,
            pads: PadLink::Solid,
            thermal_gap_mm: 0.5,
            bridge_mm: 0.5,
            islands: IslandRule::Remove,
        }
    }

    pub(crate) fn pad(reference: &str, net: &str, x: f64, y: f64) -> Shape {
        let mut pad = shape(
            Source::Pad,
            "B.Cu",
            Some(net),
            rectangle(at(x, y), 1.0, 1.0),
        );
        pad.reference = Some(reference.into());
        pad.pad = Some("1".into());
        pad
    }

    /// The board of 20 x 20 with a pour of GND on its back, and two pads of
    /// GND left and right in it.
    pub(crate) fn board() -> BoardGeometry {
        let mut board = empty();
        board.shapes.retain(|shape| shape.source == Source::Edge);
        let pads = [pad("R1", "GND", -7.0, 0.0), pad("R2", "GND", 7.0, 0.0)];
        board.shapes.extend(pads);
        board.pours = vec![pour("GND", rectangle(at(0.0, 0.0), 16.0, 16.0))];
        // Nets have to be on the board to be used.
        board.shapes.push(pad("R3", "SDA", 0.0, 9.0));
        apply_clearance(&mut board, &rules());
        board.windows = Default::default();
        board
    }

    fn draft(board: BoardGeometry) -> Draft {
        Draft::new(Arc::new(board), Arc::new(rules()))
    }

    pub(super) fn track(draft: &mut Draft, net: &str, points: &[(f64, f64)]) {
        let track = Candidate::Track {
            points: points.iter().map(|&(x, y)| at(x, y)).collect(),
            layer: "B.Cu".into(),
            width: Some(0.25),
        };
        draft.add(net, &track, true).unwrap();
    }

    fn areas(board: &BoardGeometry) -> Vec<f64> {
        refill(board, &rules()).fills[0].areas()
    }

    /// The grid counts about half a step too much along each edge on it.
    fn assert_near(found: f64, wanted: f64, within: f64) {
        assert!((found - wanted).abs() < within, "{found} is not {wanted}");
    }

    #[test]
    fn a_pour_ends_at_its_outline_and_keeps_away_from_others() {
        let mut board = board();
        assert_near(areas(&board)[0], 256.0, 2.0);
        // Around a pad of another net a gap of 0.3 mm with round corners.
        board.shapes.push(pad("R4", "SDA", 0.0, 0.0));
        let gap = 1.6 * 1.6 - (4.0 - std::f64::consts::PI) * 0.09;
        assert_near(areas(&board)[0], 256.0 - gap, 2.0);
        // The board edge keeps 0.5 mm: a pour drawn over it ends there.
        board.pours[0].outline = rectangle(at(0.0, 0.0), 40.0, 40.0);
        assert_near(areas(&board)[0], 361.0 - gap - 1.6, 3.0);
    }

    #[test]
    fn a_rule_area_and_a_pour_that_goes_first_take_their_place() {
        let mut board = board();
        let area = rectangle(at(0.0, 4.0), 4.0, 4.0);
        let mut keepout = shape(Source::Keepout, "B.Cu", None, area.clone());
        keepout.clearance_class = ClearanceClass::Keepout(ALL);
        board.shapes.push(keepout);
        assert_near(areas(&board)[0], 240.0, 2.5);
        board.shapes.pop();
        let mut first = pour("SDA", area);
        first.priority = 1;
        first.islands = IslandRule::Keep;
        board.pours.push(first);
        let fills = refill(&board, &rules()).fills;
        assert_eq!((fills[0].pour, fills[1].pour), (1, 0));
        assert_near(fills[0].areas()[0], 16.0, 0.5);
        assert_near(fills[1].areas()[0], 256.0 - 4.6 * 4.6, 2.5);
    }

    #[test]
    fn a_track_across_a_pour_cuts_pads_off() {
        let mut draft = draft(board());
        track(&mut draft, "SDA", &[(0.0, -9.0), (0.0, 9.0)]);
        let refill = draft.refill();
        let entry = &refill["pours"][0];
        assert_eq!(
            (&entry["islands"], &entry["before"]["islands"]),
            (&json!(2), &json!(1))
        );
        assert_near(entry["largest"].as_f64().unwrap(), 0.5, 0.01);
        assert_eq!(refill["nets"][0]["joined"], false);
        assert_eq!(refill["nets"][0]["cutOff"].as_array().unwrap().len(), 1);
        let summary = draft.summary(None).unwrap();
        assert_eq!(summary["opens"], json!(["GND"]), "{summary}");
        assert_eq!(summary["pours"][0]["islands"], 2);
        assert_eq!(summary["cutOff"][0]["net"], "GND");
        // Another way for the net makes it one again.
        let around = [(-7.0, 0.0), (-7.0, -9.4), (7.0, -9.4), (7.0, 0.0)];
        track(&mut draft, "GND", &around);
        assert_eq!(draft.refill()["nets"][0]["joined"], true);
        assert_eq!(draft.summary(None).unwrap()["opens"], json!([]));
    }

    #[test]
    fn an_island_without_a_pad_goes_and_a_narrow_way_is_none() {
        let mut board = board();
        // A ring of another net around the middle, with an opening.
        let ring = |board: &mut BoardGeometry, opening: f64| {
            let lines = [
                ((-2.0, -2.0), (2.0, -2.0)),
                ((2.0, -2.0), (2.0, 2.0)),
                ((-2.0, 2.0), (-2.0, -2.0)),
                ((2.0, 2.0), (-2.0 + opening, 2.0)),
            ];
            for (from, to) in lines {
                let line =
                    pcbcraft_domain::geometry::stadium(at(from.0, from.1), at(to.0, to.1), 0.2);
                board
                    .shapes
                    .push(shape(Source::Track, "B.Cu", Some("SDA"), line));
            }
        };
        let plain = board.shapes.len();
        // Two halves of a track, two gaps, and a pen of 0.2 mm fit in 1 mm.
        for (opening, islands) in [(0.0, 1), (0.97, 1), (1.03, 1)] {
            board.shapes.truncate(plain);
            ring(&mut board, opening);
            let found = areas(&board);
            assert_eq!(found.len(), islands);
            let inside = 3.2 * 3.2;
            let open = opening > 1.0;
            let outside = 256.0 - 4.8 * 4.8;
            assert_near(found[0], if open { outside + inside } else { outside }, 3.0);
        }
        board.shapes.truncate(plain);
        ring(&mut board, 0.0);
        board.pours[0].islands = IslandRule::Keep;
        assert_eq!(areas(&board).len(), 2);
        board.pours[0].islands = IslandRule::RemoveBelow(5.0);
        assert_eq!(areas(&board).len(), 2);
        board.pours[0].islands = IslandRule::RemoveBelow(15.0);
        assert_eq!(areas(&board).len(), 1);
        // KiCad takes none away when all of them are without a pad.
        board.pours[0].islands = IslandRule::Remove;
        board.pours[0].net = Some("VCC".into());
        assert_eq!(areas(&board).len(), 2);
    }

    #[test]
    fn pads_are_connected_as_the_pour_says() {
        let mut board = board();
        let groups = |board: &BoardGeometry| refill(board, &rules()).nets["GND"].len();
        assert_eq!(groups(&board), 1);
        board.pours[0].pads = PadLink::Thermal;
        assert_eq!(groups(&board), 1);
        board.pours[0].pads = PadLink::None;
        assert_eq!(groups(&board), 2);
        board.pours[0].pads = PadLink::Solid;
        board.pours[0].holes = vec![rectangle(at(7.0, 0.0), 3.0, 3.0)];
        assert_eq!(groups(&board), 2);
    }

    #[test]
    fn a_pad_needs_two_bridges_to_its_pour() {
        let mut board = board();
        board.pours[0].pads = PadLink::Thermal;
        // With R2 it holds the largest part of the pour.
        board.shapes.push(pad("R5", "GND", 7.0, 5.0));
        let relief = Relief {
            turn: 0.0,
            first: Some(90.0),
            link: None,
            gap_mm: None,
            bridge_mm: None,
        };
        for pad in board.shapes.iter_mut() {
            pad.relief = (pad.source == Source::Pad).then_some(relief);
        }
        let rules = Arc::new(ClearanceRules {
            min_bridges: 2,
            ..rules()
        });
        let board = Arc::new(board);
        let mut draft = Draft::new(Arc::clone(&board), Arc::clone(&rules));
        let lines = [
            // Over the upper bridge of R1, over the lower one, and beside it.
            [(-9.0, -1.1), (-5.5, -1.1)],
            [(-9.0, 1.1), (-5.5, 1.1)],
            [(-5.9, -1.1), (-5.9, 1.1)],
        ];
        let starved = |draft: &Draft| draft.summary(None).unwrap()["starved"].clone();
        let mut found = Vec::new();
        for [from, to] in lines {
            track(&mut draft, "SDA", &[from, to]);
            found.push((starved(&draft), draft.cut_off("GND")));
        }
        let r1 = json!([{"net": "GND", "pads": ["R1.1"]}]);
        let none = || json!([]);
        assert_eq!(found[0], (none(), vec![]));
        // R1 is at the edge of the pour, so its fourth bridge ends beside it.
        assert_eq!(found[1], (r1.clone(), vec![]));
        assert_eq!(found[2], (none(), vec!["R1.1".to_string()]));
        // A track of its own that leaves the pad is as good as a bridge.
        draft.undo();
        assert_eq!(starved(&draft), r1);
        track(&mut draft, "GND", &[(-7.0, 0.0), (-4.0, 0.0)]);
        assert_eq!(starved(&draft), none());
        let sum = draft.summary(None).unwrap();
        let loose = sum["looseEnds"].as_array().unwrap().iter();
        // Those of SDA are. The last track ends in the pour of its net.
        assert!(!loose.clone().any(|end| end["change"] == 4), "{sum}");
        // Bridges to an island of its own count. `cut_off` is about those.
        let mut draft = Draft::new(Arc::clone(&board), Arc::clone(&rules));
        let ring = [(5.0, 3.0), (9.0, 3.0), (9.0, 7.0), (5.0, 7.0), (5.0, 3.0)];
        track(&mut draft, "SDA", &ring);
        assert_eq!(starved(&draft), none());
        assert_eq!(draft.cut_off("GND"), ["R5.1"]);
        // Without the rule nobody counts.
        let off = Arc::new(ClearanceRules {
            min_bridges: 0,
            ..(*rules).clone()
        });
        let mut draft = Draft::new(board, off);
        for [from, to] in &lines[..2] {
            track(&mut draft, "SDA", &[*from, *to]);
        }
        assert_eq!(starved(&draft), none());
    }

    #[test]
    fn a_track_is_connected_when_its_round_end_touches_the_pour() {
        let mut board = board();
        three_beside(&mut board);
        let mut draft = draft(board);
        for (to, loose) in [(-8.2, false), (-8.3, true)] {
            let track = Candidate::Track {
                points: vec![at(-9.0, 0.0), at(to, 0.0)],
                layer: "B.Cu".into(),
                width: Some(0.5),
            };
            draft.add("GND", &track, true).unwrap();
            let summary = draft.summary(None).unwrap();
            let ends = summary["looseEnds"].as_array().unwrap().len();
            assert_eq!(ends == 1, loose, "{summary}");
            draft.undo();
        }
    }

    #[test]
    fn a_pad_alone_in_its_pour_is_starved_like_any_other() {
        let mut board = board();
        board.pours[0].pads = PadLink::Thermal;
        for pad in &mut board.shapes {
            let alone = pad.reference.as_deref() == Some("R1");
            pad.relief = Some(Relief {
                turn: 0.0,
                first: Some(90.0),
                link: (!alone).then_some(PadLink::None),
                gap_mm: None,
                bridge_mm: None,
            });
        }
        let rules = ClearanceRules {
            min_bridges: 2,
            ..rules()
        };
        let mut draft = Draft::new(Arc::new(board), Arc::new(rules));
        assert!(draft.starved("GND").is_empty());
        // One of its three bridges is left, and KiCad reports that too.
        track(&mut draft, "SDA", &[(-9.0, -1.1), (-5.5, -1.1)]);
        track(&mut draft, "SDA", &[(-9.0, 1.1), (-5.5, 1.1)]);
        assert_eq!(pad_names(&draft.starved("GND")), ["R1.1"]);
    }

    /// KiCad 10 connects such pads, or does not.
    #[test]
    fn a_bridge_needs_room_and_the_least_width_of_the_pour() {
        // The pad of GND, the least width, the bridge, the gaps of the pour
        // and of the pad, and pins of another net beside it.
        let pins: &[[f64; 4]] = &[[-0.65, 0.0, 0.35, 1.0], [0.65, 0.0, 0.35, 1.0]];
        // One bridge has another pad beside its end, the others go nowhere.
        let corner: &[[f64; 4]] = &[
            [0.62, 0.7, 0.5, 0.2],
            [0.0, -1.0, 1.5, 0.2],
            [-0.9, 0.0, 0.2, 1.5],
            [0.9, -0.4, 0.2, 1.0],
        ];
        let cases = [
            (0.3, 0.25, 0.5, 0.2, 0.3, &[][..], true),
            // Narrower than the least width: the pad, and the bridge.
            (0.2, 0.25, 0.5, 0.2, 0.3, &[], false),
            (0.6, 0.25, 0.2, 0.2, 0.3, &[], false),
            // Their gaps close the way out between them, or do not.
            (0.35, 0.2, 0.4, 0.5, 0.5, pins, false),
            (0.35, 0.2, 0.4, 0.42, 0.5, pins, false),
            (0.35, 0.2, 0.4, 0.3, 0.5, pins, true),
            // Half of a wide bridge is enough.
            (0.6, 0.15, 0.5, 0.3, 0.5, corner, true),
            (0.6, 0.15, 0.15, 0.3, 0.5, corner, false),
        ];
        for (wide, least, bridge, gap, relief_gap, others, whole) in cases {
            let mut board = board();
            let own = &mut board.pours[0];
            (own.min_width_mm, own.bridge_mm) = (least, bridge);
            (own.gap_mm, own.thermal_gap_mm) = (gap, relief_gap);
            let link = |link| Relief {
                turn: 0.0,
                first: Some(90.0),
                link: Some(link),
                gap_mm: None,
                bridge_mm: None,
            };
            for shape in &mut board.shapes {
                shape.relief = Some(link(PadLink::Solid));
            }
            let mut own = pad("U1", "GND", 0.0, 0.0);
            own.occupied = rectangle(at(0.0, 0.0), wide, 1.0);
            own.relief = Some(link(PadLink::Thermal));
            board.shapes.push(own);
            for &[x, y, wide, high] in others {
                let mut other = pad("U1", "SDA", x, y);
                other.occupied = rectangle(at(x, y), wide, high);
                board.shapes.push(other);
            }
            let groups = refill(&board, &rules()).nets["GND"].len();
            let case = (wide, least, bridge, gap);
            assert_eq!(groups == 1, whole, "{case:?}");
        }
    }

    #[test]
    fn a_net_can_be_open_only_until_the_pour_is_filled() {
        let mut board = board();
        // As KiCad filled it before the second pad was there.
        let half = rectangle(at(-4.0, 0.0), 8.0, 16.0);
        board
            .shapes
            .push(shape(Source::Zone, "B.Cu", Some("GND"), half));
        let line = pcbcraft_domain::geometry::stadium(at(-7.0, 0.0), at(7.0, 0.0), 0.25);
        board.copper.push(pcbcraft_domain::geometry::CopperItem {
            id: "line".into(),
            shapes: board.shapes.len()..board.shapes.len() + 1,
            ends: [at(-7.0, 0.0), at(7.0, 0.0)],
            length_mm: 14.0,
            hold: None,
        });
        board
            .shapes
            .push(shape(Source::Track, "B.Cu", Some("GND"), line));
        let mut draft = draft(board);
        draft.put(pcbcraft_domain::geometry::Change::Unroute {
            ids: vec!["line".into()],
        });
        let summary = draft.summary(None).unwrap();
        assert_eq!(summary["untilFilled"], json!(["GND"]), "{summary}");
        assert_eq!(summary["opens"], json!([]));
        // A track of another net in the way changes that.
        track(&mut draft, "SDA", &[(0.0, -9.0), (0.0, 9.0)]);
        let summary = draft.summary(None).unwrap();
        assert_eq!(summary["untilFilled"], json!([]));
        assert_eq!(summary["opens"], json!(["GND"]));
    }

    /// Three pads of GND beside the pour.
    fn three_beside(board: &mut BoardGeometry) {
        let beside = [("R5", -6.0), ("R6", 0.0), ("R7", 6.0)];
        let beside = beside.map(|(part, y)| pad(part, "GND", -9.0, y));
        board.shapes.extend(beside);
    }

    #[test]
    fn a_larger_group_of_pads_does_not_cut_the_others_off() {
        let mut board = board();
        three_beside(&mut board);
        let mut draft = draft(board);
        track(&mut draft, "GND", &[(-9.0, -6.0), (-9.0, 6.0)]);
        assert_eq!(draft.refill()["nets"][0]["groups"], 2);
        assert_eq!(draft.refill()["nets"][0]["cutOff"], json!([]));
        assert_eq!(draft.summary(None).unwrap()["opens"], json!([]));
        // But a cut through the smaller group is told, also for the net alone.
        track(&mut draft, "SDA", &[(0.0, -9.0), (0.0, 9.0)]);
        assert_eq!(draft.refill()["nets"][0]["groups"], 3);
        assert_eq!(draft.refill()["nets"][0]["cutOff"], json!(["R2.1"]));
        let summary = draft.summary(None).unwrap();
        assert_eq!(summary["opens"], json!(["GND"]));
        for own in [&summary["nets"][0], &draft.summary(Some("GND")).unwrap()] {
            assert_eq!(own["opens"], json!(true), "{own}");
        }
    }

    #[test]
    fn a_pour_takes_the_place_of_an_island_that_went() {
        let mut board = board();
        let mut first = pour("VCC", rectangle(at(-0.5, 0.0), 9.0, 16.0));
        first.priority = 1;
        board.pours.push(first);
        // It has a pad on the left of a track that divides it.
        board.shapes.push(pad("U1", "VCC", -3.0, 0.0));
        let line = stadium(at(0.0, -9.4), at(0.0, 9.4), 0.4);
        let line = shape(Source::Track, "B.Cu", Some("SDA"), line);
        board.shapes.push(line);
        let fills = refill(&board, &rules());
        assert_eq!(fills.fills[0].pour, 1);
        assert_near(fills.fills[0].areas()[0], (5.0 - 0.5) * 16.0, 2.0);
        // On the left beside it, on the right up to the track.
        let areas = fills.fills[1].areas();
        assert_near(areas[0], (3.0 - 0.3) * 16.0, 2.0);
        assert_near(areas[1], (8.0 - 0.5) * 16.0, 2.0);
        // Bridges are drawn before that, so a pad there gets none. On the
        // left is R1 alone, on the right R2.
        assert_eq!(fills.nets["GND"].len(), 2);
        for (place, link, groups) in [
            (3.0, PadLink::Solid, 2),
            (3.0, PadLink::Thermal, 3),
            (7.0, PadLink::Thermal, 2),
        ] {
            let mut own = pad("U2", "GND", place, 5.0);
            own.relief = Some(Relief {
                turn: 0.0,
                first: Some(90.0),
                link: Some(link),
                gap_mm: None,
                bridge_mm: None,
            });
            board.shapes.push(own);
            let found = refill(&board, &rules()).nets["GND"].len();
            assert_eq!(found, groups, "{place} {link:?}");
            board.shapes.pop();
        }
    }

    /// KiCad 10 fills such pours like this.
    #[test]
    fn pours_that_meet_share_the_place_as_in_kicad() {
        let two = |one: Pour, other: Pour| {
            let mut board = board();
            board.pours = vec![one, other];
            board
        };
        let left = |net| pour(net, rectangle(at(-3.0, 0.0), 10.0, 16.0));
        let right = |net| pour(net, rectangle(at(3.0, 0.0), 10.0, 16.0));
        // Neither has the priority: the greater id goes first.
        for (ids, whole) in [(["a", "b"], 1), (["b", "a"], 0)] {
            let (mut one, mut other) = (left("GND"), right("SDA"));
            (one.islands, other.islands) = (IslandRule::Keep, IslandRule::Keep);
            (one.id, other.id) = (ids[0].into(), ids[1].into());
            let fills = refill(&two(one, other), &rules()).fills;
            assert_eq!(fills[0].pour, whole);
            assert_near(fills[0].areas()[0], 160.0, 3.0);
            assert_near(fills[1].areas()[0], (6.0 - 0.3) * 16.0, 3.0);
        }
        // Two of one net do not lie on each other, and are connected.
        let mut first = left("GND");
        first.priority = 1;
        let fills = refill(&two(first.clone(), right("GND")), &rules());
        assert_near(fills.fills[0].areas()[0], 160.0, 2.0);
        assert_near(fills.fills[1].areas()[0], 96.0, 3.0);
        assert_eq!(fills.nets["GND"].len(), 1);
        // So are two that only touch, but not two with a hair between them.
        for (gap, groups) in [(0.0, 1), (0.02, 2)] {
            let beside = pour("GND", rectangle(at(5.0 + gap, 0.0), 6.0, 16.0));
            let fills = refill(&two(first.clone(), beside), &rules());
            assert_eq!(fills.nets["GND"].len(), groups, "{gap}");
        }
    }

    #[test]
    fn a_pour_beside_the_board_is_empty() {
        let mut board = board();
        let aside = pour("SDA", rectangle(at(40.0, 0.0), 5.0, 5.0));
        board.pours.push(aside);
        let fills = refill(&board, &rules());
        let aside = fills.fills.iter().find(|fill| fill.pour == 1).unwrap();
        assert!(aside.areas().is_empty());
        assert_eq!(fills.nets["GND"].len(), 1);
    }
}

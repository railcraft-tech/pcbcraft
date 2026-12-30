//! Looks for the way of one net: the board as that net sees it, and the search
//! over it.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;

use pcbcraft_domain::geometry::maze::{Areas, Ground, Leg, Owner, Prices, Search, Way, CELL};
use pcbcraft_domain::geometry::{distance, Grid, Point, Source, Window};

use super::super::pours::{Fills, Group};
use super::copper::{Copper, Scene, Tools};
use super::engine::InTime;
use super::field::Pen;
use super::returns::Return;
use super::router::{axis, nearest};
use super::site::Site;
use super::traffic::Place;
use super::wishes::{astray, ASTRAY};

/// So far from a pad of the net a track may be narrower than its class says.
pub(super) const NECK_MM: f64 = 1.0;
/// To go through a cell that a pad closes costs as much as this many free ones,
/// to see what is in the way when there is no way at all.
const THROUGH: u32 = 40;
/// A place that is better left alone costs as much as this many free cells
/// more.
const DEAR: u32 = 8;
/// The same for a pour of another net that is rather not cut.
const POURED: u32 = 3;
/// A piece with a width of its own is at least so long.
const EVEN_MM: f64 = 0.3;

/// How a search deals with what is in the way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Mode {
    /// Not at all, or through what can make room.
    Lay,
    /// Through everything that is not solid.
    Through,
}

/// A piece of a net as the grid has it.
#[derive(Debug, Clone, Default)]
pub(super) struct Part {
    /// A layer and a cell in a track, via, or pad, and what it costs to begin
    /// there.
    pub cells: Vec<(usize, usize, u32)>,
    /// Of a pour the layer, its place among the fills, and the islands.
    pub islands: Vec<(usize, usize, BTreeSet<u32>)>,
}

impl Part {
    fn has(&self, fills: Option<&Fills>, grid: &Grid, (layer, cell): Place) -> bool {
        self.islands.iter().any(|(on, fill, own)| {
            *on == layer
                && fills.is_some_and(|fills| {
                    let islands = &fills.fills[*fill].islands;
                    let at = islands.grid.cell(grid.point(cell));
                    let island = at.and_then(|at| islands.at(at));
                    island.is_some_and(|island| own.contains(&island))
                })
        })
    }
}

impl Site {
    /// Which of these parts a way begins or ends in.
    pub fn hit(&self, parts: &[&Part], place: Place) -> usize {
        let (fills, grid) = (self.copper.fills.as_deref(), self.copper.scene.grid());
        let hit = parts.iter().position(|part| {
            let mut cells = part.cells.iter();
            cells.any(|cell| (cell.0, cell.1) == place) || part.has(fills, grid, place)
        });
        hit.expect("it is in one of them")
    }
}

/// Looks for ways. Each thread has its own.
pub(super) struct Finder {
    search: Search,
    /// Cells beside pads of the net that is routed.
    beside: Vec<bool>,
    marked: Vec<Range<usize>>,
    /// Places that broke a rule after all, for the connection being made. Vias
    /// are on the layer past the last.
    pub shut: HashSet<Place>,
}

/// The board as one net sees it.
pub(super) struct Seen<'a> {
    site: &'a Site,
    scene: &'a Scene,
    shut: &'a HashSet<Place>,
    beside: &'a [bool],
    net: Owner,
    tools: &'a Tools,
    /// From [`Tools::only`] for each layer for tracks.
    only: Vec<Option<&'a Vec<usize>>>,
    /// The usual pen for each layer for tracks.
    usual: Vec<Option<usize>>,
    via: u32,
    /// None when its vias need no ground beside them.
    grounds: Option<Return<'a>>,
    /// The place of its bundle among those of the [`Kit`](super::field::Kit).
    bundle: Option<usize>,
    mode: Mode,
}

impl Seen<'_> {
    fn is_shut(&self, place: Place) -> bool {
        !self.shut.is_empty() && self.shut.contains(&place)
    }

    /// The pens for a layer by their places among those of the net, the usual
    /// one first.
    fn ranks(&self, layer: usize) -> impl Iterator<Item = usize> + '_ {
        let only = self.only[layer];
        let count = only.map_or(self.tools.pens.len(), Vec::len);
        (0..count).map(move |nth| only.map_or(nth, |only| only[nth]))
    }

    /// The widest pen that fits, by its place among those of the net, and
    /// whether something that can make room is in its way.
    fn pen(&self, layer: usize, cell: usize) -> Option<(usize, bool)> {
        let makes_room = self.site.toll.is_some();
        let on = |rank: usize| Some((rank, self.is_busy(rank, layer, cell)?));
        if !self.beside[cell] {
            let usual = on(self.usual[layer]?);
            return usual.filter(|(_, busy)| !busy || makes_room);
        }
        let mut busy = None;
        for own in self.ranks(layer).filter_map(on) {
            if !own.1 {
                return Some(own);
            }
            busy = busy.or(makes_room.then_some(own));
        }
        busy
    }

    /// Whether something that can make room is in the way of a pen, or `None`
    /// when something else is.
    fn is_busy(&self, rank: usize, layer: usize, cell: usize) -> Option<bool> {
        let pen = self.tools.pens[rank];
        if !self.scene.field.tracks[pen][layer].is_open(cell, self.net) {
            return None;
        }
        let traffic = self.site.traffic.as_ref();
        Some(traffic.is_some_and(|traffic| traffic.on(pen, layer, cell, self.net)))
    }

    fn drill(&self, cell: usize) -> Option<usize> {
        let drills = &self.tools.drills;
        let drill = if self.beside[cell] {
            drills.last()
        } else {
            drills.first()
        };
        drill.copied()
    }

    /// Whether a via there is too close to something of another net that can
    /// make room.
    fn is_busy_via(&self, cell: usize) -> bool {
        let traffic = self.site.traffic.as_ref().zip(self.drill(cell));
        traffic.is_some_and(|(traffic, drill)| traffic.at_via(drill, cell, self.net))
    }

    /// The most that a cell costs when nothing is in the way. On a plane, where
    /// only vias begin, that is no matter of wishes.
    fn usual(&self, layer: usize, cell: usize) -> u32 {
        if layer >= self.scene.field.layers.len() {
            return CELL;
        }
        let price = self.scene.priced.at(layer, cell);
        price * self.bundle.map_or(100, |_| ASTRAY) / 100
    }

    /// Where a way goes through something of another net that can make room.
    pub fn busy(&self, way: &Way) -> Vec<Place> {
        let vias = self.scene.field.layers.len();
        let tracks = way.steps.iter().copied().filter(|&(layer, cell)| {
            layer < vias && self.pen(layer, cell).is_some_and(|pen| pen.1)
        });
        let through = way
            .vias()
            .into_iter()
            .filter(|&cell| self.is_busy_via(cell));
        tracks.chain(through.map(|cell| (vias, cell))).collect()
    }
}

impl Ground for Seen<'_> {
    fn enter(&self, layer: usize, cell: usize) -> Option<u32> {
        if layer >= self.scene.field.layers.len() || self.is_shut((layer, cell)) {
            return None;
        }
        let Some((rank, busy)) = self.pen(layer, cell) else {
            let narrowest = self.tools.pens[self.ranks(layer).last()?];
            let narrowest = &self.scene.field.tracks[narrowest][layer];
            let through = self.mode == Mode::Through && !narrowest.is_solid(cell);
            return through.then_some(CELL * THROUGH);
        };
        let mut price = self.scene.priced.at(layer, cell) + CELL / 2 * rank as u32;
        let traffic = self.site.traffic.as_ref();
        if let Some((bundle, traffic)) = self.bundle.zip(traffic) {
            price = price * traffic.lanes.price(bundle, (layer, cell), self.net) / 100;
        }
        if self.scene.poured.is_cut(layer, cell, self.net) {
            if self.scene.poured.never() {
                return (self.mode == Mode::Through).then_some(CELL * THROUGH);
            }
            price += POURED * CELL;
        }
        if !self.scene.field.dear[layer].is_open(cell, self.net) {
            price += DEAR * CELL;
        }
        let toll = self.site.toll.as_ref();
        Some(price + toll.map_or(0, |toll| toll.at(busy, self.site.quarrels.at(layer, cell))))
    }

    fn via(&self, cell: usize) -> Option<u32> {
        let drill = self.drill(cell)?;
        let place = (self.scene.field.layers.len(), cell);
        if self.is_shut(place) {
            return None;
        }
        let walls = &self.scene.field.vias[drill];
        if !walls.is_open(cell, self.net) {
            let through = self.mode == Mode::Through && !walls.is_solid(cell);
            return through.then_some(self.via * 10);
        }
        let traffic = self.site.traffic.as_ref();
        let busy = traffic.is_some_and(|traffic| traffic.at_via(drill, cell, self.net));
        let more = match &self.site.toll {
            None if busy => return None,
            None => 0,
            Some(toll) => toll.at_via(busy, self.site.quarrels.at(place.0, cell)),
        };
        let dear = !self.scene.field.dear_vias[drill].is_open(cell, self.net);
        let via = self.via * self.scene.priced.at(place.0, cell) / CELL;
        Some(via * (1 + 3 * u32::from(dear)) + self.via * more / CELL)
    }

    fn least_via(&self) -> u32 {
        self.via
    }

    fn joins(&self, cell: usize, from: usize, to: usize) -> bool {
        self.mode == Mode::Through
            || self
                .grounds
                .as_ref()
                .is_none_or(|own| own.allows(cell, from, to))
    }
}

/// The cells beside the pads of a net.
pub(super) fn beside(copper: &Copper, net: &str) -> Vec<Range<usize>> {
    let pads = copper.board().shapes.iter();
    let pads = pads.filter(|pad| pad.source == Source::Pad && pad.net.as_deref() == Some(net));
    let mut spans = Vec::new();
    for pad in pads {
        let grid = copper.scene.grid();
        grid.near(&pad.occupied, NECK_MM, &mut |span| spans.push(span));
    }
    spans
}

impl Finder {
    pub fn new(scene: &Scene) -> Self {
        Self {
            search: Search::new(*scene.grid(), scene.layers().count()),
            beside: vec![false; scene.grid().len()],
            marked: Vec::new(),
            shut: HashSet::new(),
        }
    }

    /// The memory it takes.
    pub fn bytes(scene: &Scene) -> usize {
        scene.grid().len() * (1 + Search::BYTES * scene.layers().count())
    }

    /// Look for ways of another net, which has pads [`beside`] these cells.
    pub fn turn_to(&mut self, beside: Vec<Range<usize>>) {
        for span in std::mem::replace(&mut self.marked, beside) {
            self.beside[span].fill(false);
        }
        for span in &self.marked {
            self.beside[span.clone()].fill(true);
        }
        self.shut.clear();
    }

    pub fn seen<'a>(&'a self, site: &'a Site, net: &str, mode: Mode) -> Seen<'a> {
        look(site, (&self.shut, &self.beside), net, mode)
    }

    /// The cells in the tracks, vias, and pads of a group, and how far each is
    /// from the middle of it.
    pub fn part(&self, site: &Site, net: &str, group: &Group, mode: Mode) -> Part {
        let (seen, copper) = (self.seen(site, net, mode), &site.copper);
        let grid = seen.scene.grid();
        let mut cells = Vec::new();
        for (layer, name) in seen.scene.layers() {
            for &index in &group.shapes {
                let shape = &copper.board().shapes[index];
                if shape.layer != name {
                    continue;
                }
                let axis = axis(shape);
                // Such an area is met anywhere, like a pour.
                let is_drawn = shape.source == Source::Graphic;
                grid.near(&shape.occupied, 0.0, &mut |span| {
                    for cell in span {
                        if seen.enter(layer, cell).is_some() || seen.via(cell).is_some() {
                            let at = grid.point(cell);
                            let away = match is_drawn {
                                true => 0.0,
                                false => distance(at, nearest(at, axis)),
                            };
                            // More than to go there.
                            let price = 2 * seen.scene.price(away);
                            cells.push((layer, cell, price * seen.usual(layer, cell) / CELL));
                        }
                    }
                });
            }
        }
        Part {
            cells,
            islands: copper.islands_of(group),
        }
    }

    /// The cheapest way from one part of a net to any of the others.
    pub fn find(
        &mut self,
        site: &Site,
        net: &str,
        (from, to): (&[&Part], &[&Part]),
        mode: Mode,
        in_time: InTime,
    ) -> Option<Way> {
        let scene = &*site.copper.scene;
        let grid = scene.grid();
        let fills = site.copper.fills.as_deref();
        let starts = from.iter().flat_map(|part| part.cells.iter().copied());
        let mut starts: Vec<(usize, usize, u32)> = starts.collect();
        for part in from {
            for (layer, ..) in &part.islands {
                let own = (0..grid.len()).filter(|&cell| part.has(fills, grid, (*layer, cell)));
                starts.extend(own.map(|cell| (*layer, cell, 0)));
            }
        }
        let ends = to.iter().flat_map(|part| part.cells.iter().copied());
        let islands = to.iter().flat_map(|part| &part.islands);
        let windows = islands.filter_map(|own| Some(fills?.fills[own.1].islands.grid.window()));
        let window = windows.reduce(|all, next| Window {
            x_min: all.x_min.min(next.x_min),
            x_max: all.x_max.max(next.x_max),
            y_min: all.y_min.min(next.y_min),
            y_max: all.y_max.max(next.y_max),
        });
        let is_end = |layer: usize, cell: usize| {
            let mut poured = to.iter().filter(|part| !part.islands.is_empty());
            poured.any(|part| part.has(fills, grid, (layer, cell)))
        };
        let areas = window.map(|window| Areas {
            window,
            is_end: &is_end,
        });
        let prices = Prices {
            bends: scene.kit.costs.bends().map(|mm| {
                let bundle = scene.kit.bundles.of_net(net);
                scene.price(astray(mm, bundle))
            }),
        };
        // Not `seen()`, which would borrow the search too.
        let seen = look(site, (&self.shut, &self.beside), net, mode);
        self.search
            .find(&seen, prices, starts, ends, areas, &mut || in_time())
    }

    /// The parts of a way with one pen each.
    pub fn legs(&self, site: &Site, net: &str, way: &Way, mode: Mode) -> Vec<Leg> {
        let seen = self.seen(site, net, mode);
        let grid = seen.scene.grid();
        let last = seen.tools.pens.len() - 1;
        let pens = seen.tools.pens.iter();
        let pens: Vec<Pen> = pens.map(|&pen| seen.scene.kit.pens[pen]).collect();
        let narrowest = |layer| seen.ranks(layer).last().unwrap_or(last);
        let mut evened: HashMap<Place, usize> = HashMap::new();
        for run in way.steps.chunk_by(|one, other| one.0 == other.0) {
            if run.len() > 1 {
                let ranks = run.iter();
                let ranks = ranks.map(|&(layer, cell)| {
                    let pen = seen.pen(layer, cell);
                    pen.map_or_else(|| narrowest(layer), |pen| pen.0)
                });
                let places = run.iter().map(|step| grid.point(step.1));
                let ranks = even_out(&places.collect::<Vec<_>>(), ranks.collect(), &pens);
                evened.extend(run.iter().copied().zip(ranks));
            }
        }
        way.legs(grid, |layer, cell| evened[&(layer, cell)])
    }
}

fn look<'a>(
    site: &'a Site,
    (shut, beside): (&'a HashSet<Place>, &'a [bool]),
    net: &str,
    mode: Mode,
) -> Seen<'a> {
    let scene = &*site.copper.scene;
    let (tools, only) = (&scene.tools[net], scene.only(net));
    let usual = only.iter().map(|only| match only {
        Some(only) => only.first().copied(),
        None => (!tools.pens.is_empty()).then_some(0),
    });
    let bundle = scene.kit.bundles.of_net(net);
    let via = scene.price(astray(scene.kit.costs.via(), bundle));
    Seen {
        site,
        scene,
        shut,
        beside,
        net: scene.nets.number(Some(net)),
        tools,
        usual: usual.collect(),
        only,
        via: via * site.toll.map_or(100, |toll| toll.vias) / 100,
        grounds: Return::of(site, net),
        bundle,
        mode,
    }
}

/// The pen at each place of a line, without pieces shorter than [`EVEN_MM`]:
/// there a narrower one beside it goes on. It fits wherever a wider one does.
fn even_out(places: &[Point], mut ranks: Vec<usize>, pens: &[Pen]) -> Vec<usize> {
    if ranks.iter().all(|rank| *rank == ranks[0]) {
        return ranks;
    }
    let narrower = |other: usize, own: usize| {
        let (other, own) = (pens[other], pens[own]);
        other.apart == own.apart && other.width < own.width
    };
    let mut on = 0.0;
    let mut far = vec![0.0];
    for pair in places.windows(2) {
        on += distance(pair[0], pair[1]);
        far.push(on);
    }
    // A narrow piece grows to both sides, so two that are close to each other
    // meet.
    let grown = (0..ranks.len()).map(|own| {
        let is_near = |other: &usize| (far[*other] - far[own]).abs() <= EVEN_MM / 2.0 + 1e-9;
        let before = (0..own).rev().take_while(is_near);
        let near = before.chain((own..ranks.len()).take_while(is_near));
        let near = near.map(|other| ranks[other]);
        let narrow = near.filter(|&other| narrower(other, ranks[own]));
        narrow.max().unwrap_or(ranks[own])
    });
    ranks = grown.collect();
    for _ in 0..2 {
        let change = ranks.iter().position(|rank| *rank != ranks[0]);
        if let Some(change) = change.filter(|&at| narrower(ranks[at], ranks[0])) {
            if (far[change] - far[0]).abs() < EVEN_MM {
                let narrow = ranks[change];
                ranks[..change].fill(narrow);
            }
        }
        // The same from the other end, and then as it was again.
        ranks.reverse();
        far.reverse();
    }
    ranks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_has_no_tiny_pieces_with_a_width_of_their_own() {
        let pen = |width, apart| Pen {
            width,
            clearance: 0.1,
            asker: None,
            apart,
        };
        let pens = [pen(0.3, None), pen(0.2, None)];
        // One place in every 0.05 mm.
        let evened = |ranks: &str, pens: &[Pen]| {
            let places = (0..ranks.len()).map(|at| Point::new(at as f64 * 0.05, 0.0));
            let own = ranks.bytes().map(|rank| usize::from(rank - b'0'));
            let own = even_out(&places.collect::<Vec<_>>(), own.collect(), pens);
            own.iter().map(usize::to_string).collect::<String>()
        };
        assert_eq!(evened("000000", &pens), "000000");
        let one = evened("00000000001000000000000", &pens);
        assert_eq!(one, "00000001111111000000000");
        // Two that are close to each other become one.
        let one = evened("0000000001000001000000000", &pens);
        assert_eq!(one, "0000001111111111111000000");
        // What is left at an end.
        let one = evened("00000011000000000000", &pens);
        assert_eq!(one, "11111111111000000000");
        let one = evened("00000000000011000000", &pens);
        assert_eq!(one, "00000000011111111111");
        // Not where the narrower one is closer to others.
        let pens = [pen(0.3, Some(0)), pen(0.2, None)];
        assert_eq!(evened("0000001000000", &pens), "0000001000000");
    }
}

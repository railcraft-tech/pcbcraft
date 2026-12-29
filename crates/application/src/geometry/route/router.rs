//! Makes one connection: looks for the cheapest way, takes away what it goes
//! through, and lays it.

use std::collections::{BTreeSet, HashMap, HashSet, VecDeque};

use pcbcraft_domain::geometry::maze::{Areas, Ground, Leg, Prices, Search, Way, CELL};
use pcbcraft_domain::geometry::{
    distance, outline_window, stadium_axis, Islands, Outline, Point, Shape, Source, Window,
};

use super::super::check::Measure;
use super::super::pours::Group;
use super::copper::{Copper, Piece, Scene, Tools};
use super::engine::InTime;
use super::field::Pen;
use super::lay::{Broken, Spot};
use super::traffic::{Place, Quarrels, Traffic};

/// A via costs as much as this many millimetres of track.
const VIA_MM: f64 = 1.5;
/// A bend of 45 and of 90 degrees.
pub(super) const BENDS_MM: [f64; 2] = [0.1, 0.4];
/// So far from a pad of the net a track may be narrower than its class says.
pub(super) const NECK_MM: f64 = 1.0;
/// To go through a cell that copper closes which can be moved costs as much as
/// this many free ones, and more for each time there was a quarrel about it.
const CROSS: u32 = 10;
const QUARREL: u32 = 20;
/// The same for a cell that a pad closes, to see what is in the way when there
/// is no way at all.
const THROUGH: u32 = 40;
/// A place that is better left alone costs as much as this many free cells
/// more.
const DEAR: u32 = 8;
/// The same for a pour of another net that is rather not cut.
const POURED: u32 = 3;
/// A piece with a width of its own is at least so long.
const EVEN_MM: f64 = 0.3;
/// How often a way that breaks a rule after all is looked for again.
const AGAIN: usize = 8;

/// What came of an attempt to connect something.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum Outcome {
    Connected,
    /// Not even when all is moved that can be.
    NoWay,
    /// What it pushed away could not be connected again.
    Crowded,
    OutOfTime,
}

/// How a search deals with what is in the way.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Mode {
    /// Not at all, or through what can be moved.
    Lay,
    /// Through everything that is not solid.
    Through,
}

/// What a search works with. Each thread has its own.
pub(super) struct Router {
    pub copper: Copper,
    /// Copper that can be moved, and what was laid since the start. None when
    /// one net is routed and nothing moves, because its own is not in its way.
    traffic: Option<Traffic>,
    quarrels: Quarrels,
    search: Search,
    /// Cells beside pads of the net that is routed.
    beside: Vec<bool>,
    /// Places that broke a rule after all, for the connection being made. Vias
    /// are on the layer past the last.
    shut: HashSet<Place>,
    /// What happened since the last [`Self::back_to`].
    counted: Vec<(Vec<Shape>, bool)>,
    pub notes: Vec<Place>,
    pub gone: Vec<Piece>,
}

/// The board as one net sees it.
struct Seen<'a> {
    scene: &'a Scene,
    traffic: Option<&'a Traffic>,
    quarrels: &'a Quarrels,
    shut: &'a HashSet<Place>,
    beside: &'a [bool],
    net: u32,
    tools: &'a Tools,
    /// From [`Tools::only`] for each layer for tracks.
    only: Vec<Option<&'a Vec<usize>>>,
    via: u32,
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
    /// whether something that can be moved is in its way.
    fn pen(&self, layer: usize, cell: usize) -> Option<(usize, bool)> {
        let pens = if self.beside[cell] { usize::MAX } else { 1 };
        let mut busy = None;
        for rank in self.ranks(layer).take(pens) {
            let pen = self.tools.pens[rank];
            if !self.scene.field.tracks[pen][layer].is_open(cell, self.net) {
                continue;
            }
            let traffic = self.traffic.as_ref();
            if !traffic.is_some_and(|traffic| traffic.on(pen, layer, cell, self.net)) {
                return Some((rank, false));
            }
            if self.scene.moves() {
                busy = busy.or(Some((rank, true)));
            }
        }
        busy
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
        let mut price = CELL + CELL / 2 * rank as u32;
        if self.scene.poured.is_cut(layer, cell, self.net) {
            if self.scene.poured.never() {
                return (self.mode == Mode::Through).then_some(CELL * THROUGH);
            }
            price += POURED * CELL;
        }
        if !self.scene.field.dear[layer].is_open(cell, self.net) {
            price += DEAR * CELL;
        }
        let quarrels = self.quarrels.at(layer, cell);
        Some(if busy {
            price + (CROSS + quarrels * QUARREL) * CELL
        } else {
            price + quarrels * CELL / 2
        })
    }

    fn via(&self, cell: usize) -> Option<u32> {
        let drills = &self.tools.drills;
        let drill = *if self.beside[cell] {
            drills.last()?
        } else {
            drills.first()?
        };
        if self.is_shut((self.scene.field.layers.len(), cell)) {
            return None;
        }
        let walls = &self.scene.field.vias[drill];
        if !walls.is_open(cell, self.net) {
            let through = self.mode == Mode::Through && !walls.is_solid(cell);
            return through.then_some(self.via * 10);
        }
        let traffic = self.traffic.as_ref();
        let busy = traffic.is_some_and(|traffic| traffic.at_via(drill, cell, self.net));
        if busy && !self.scene.moves() {
            return None;
        }
        let dear = !self.scene.field.dear_vias[drill].is_open(cell, self.net);
        Some(self.via * (1 + 2 * u32::from(busy) + 3 * u32::from(dear)))
    }
}

impl Router {
    pub fn new(copper: Copper) -> Self {
        let scene = &copper.scene;
        let traffic = (scene.moves() || scene.tools.len() > 1).then(|| {
            let mut traffic = Traffic::new(scene);
            let shapes = copper.board().shapes.iter().enumerate();
            let moved = shapes.filter(|(index, _)| copper.piece_of(*index).is_some());
            let moved: Vec<Shape> = moved.map(|own| own.1.clone()).collect();
            traffic.count(scene, &copper.draft, &moved, true);
            traffic
        });
        Self {
            traffic,
            quarrels: Quarrels::new(scene),
            search: Search::new(*scene.grid(), scene.layers().count()),
            beside: vec![false; scene.grid().len()],
            shut: HashSet::new(),
            counted: Vec::new(),
            notes: Vec::new(),
            gone: Vec::new(),
            copper,
        }
    }

    /// Another one that has seen the same.
    pub fn twin(&self) -> Self {
        let scene = &self.copper.scene;
        Self {
            copper: self.copper.clone(),
            traffic: self.traffic.clone(),
            quarrels: self.quarrels.clone(),
            search: Search::new(*scene.grid(), scene.layers().count()),
            beside: self.beside.clone(),
            shut: HashSet::new(),
            counted: Vec::new(),
            notes: Vec::new(),
            gone: Vec::new(),
        }
    }

    /// Forget what was done since the last time, and take over what others
    /// have done instead.
    pub fn back_to(&mut self, copper: &Copper, counted: &[(Vec<Shape>, bool)], notes: &[Place]) {
        for (shapes, there) in std::mem::take(&mut self.counted).into_iter().rev() {
            self.count(&shapes, !there);
        }
        for place in std::mem::take(&mut self.notes) {
            self.quarrels.forget(place);
        }
        self.gone.clear();
        self.copper = copper.clone();
        for (shapes, there) in counted {
            self.count(shapes, *there);
        }
        for place in notes {
            self.quarrels.note(*place);
        }
    }

    fn count(&mut self, shapes: &[Shape], there: bool) {
        if let Some(traffic) = &mut self.traffic {
            traffic.count(&self.copper.scene, &self.copper.draft, shapes, there);
        }
    }

    /// Count what was added or is gone, and remember that.
    pub(super) fn counts(&mut self, shapes: Vec<Shape>, there: bool) {
        if self.traffic.is_some() {
            self.count(&shapes, there);
            self.counted.push((shapes, there));
        }
    }

    fn seen(&self, net: &str, mode: Mode) -> Seen<'_> {
        let scene = &*self.copper.scene;
        Seen {
            scene,
            traffic: self.traffic.as_ref(),
            quarrels: &self.quarrels,
            shut: &self.shut,
            beside: &self.beside,
            net: scene.nets.number(Some(net)),
            tools: &scene.tools[net],
            only: scene.only(net),
            via: scene.price(VIA_MM),
            mode,
        }
    }

    fn mark_beside(&mut self, net: &str) {
        self.beside.fill(false);
        for pad in &self.copper.board().shapes {
            if pad.source == Source::Pad && pad.net.as_deref() == Some(net) {
                let grid = self.copper.scene.grid();
                grid.near(&pad.occupied, NECK_MM, &mut |span| {
                    self.beside[span].fill(true);
                });
            }
        }
    }

    /// The cells in the tracks, vias, and pads of a group, and how far each is
    /// from the middle of it.
    fn cells_of(&self, seen: &Seen, group: &Group) -> Vec<(usize, usize, u32)> {
        let scene = &self.copper.scene;
        let grid = scene.grid();
        let mut cells = Vec::new();
        for (layer, name) in scene.layers() {
            for &index in &group.shapes {
                let shape = &self.copper.board().shapes[index];
                if shape.layer != name {
                    continue;
                }
                let axis = axis(shape);
                grid.near(&shape.occupied, 0.0, &mut |span| {
                    for cell in span {
                        if seen.enter(layer, cell).is_some() || seen.via(cell).is_some() {
                            let at = grid.point(cell);
                            let away = distance(at, nearest(at, axis));
                            // More than to go there.
                            cells.push((layer, cell, 2 * scene.price(away)));
                        }
                    }
                });
            }
        }
        cells
    }

    fn find(&mut self, net: &str, groups: &[Group], mode: Mode, in_time: InTime) -> Option<Way> {
        let seen = self.seen(net, mode);
        let scene = &*self.copper.scene;
        let grid = *scene.grid();
        let inside = |layer: usize, cell: usize, (on, islands, own): &(_, &Islands, _)| {
            if *on != layer {
                return false;
            }
            let at = islands.grid.cell(grid.point(cell));
            let island = at.and_then(|at| islands.at(at));
            island.is_some_and(|island| BTreeSet::contains(own, &island))
        };
        let mut starts = self.cells_of(&seen, &groups[0]);
        for poured in self.copper.islands_of(&groups[..1]) {
            let own = (0..grid.len()).filter(|&cell| inside(poured.0, cell, &poured));
            starts.extend(own.map(|cell| (poured.0, cell, 0)));
        }
        let ends = groups[1..].iter();
        let ends: Vec<_> = ends.flat_map(|group| self.cells_of(&seen, group)).collect();
        let poured = self.copper.islands_of(&groups[1..]);
        let windows = poured.iter().map(|own| own.1.grid.window());
        let window = windows.reduce(|all, next| Window {
            x_min: all.x_min.min(next.x_min),
            x_max: all.x_max.max(next.x_max),
            y_min: all.y_min.min(next.y_min),
            y_max: all.y_max.max(next.y_max),
        });
        let is_end = |layer: usize, cell: usize| {
            let mut poured = poured.iter();
            poured.any(|own| inside(layer, cell, own))
        };
        let areas = window.map(|window| Areas {
            window,
            is_end: &is_end,
        });
        let prices = Prices {
            bends: BENDS_MM.map(|mm| scene.price(mm)),
        };
        // Not `seen()`, which would borrow the search too.
        let seen = Seen {
            scene,
            traffic: self.traffic.as_ref(),
            quarrels: &self.quarrels,
            shut: &self.shut,
            beside: &self.beside,
            net: seen.net,
            tools: &scene.tools[net],
            only: scene.only(net),
            via: seen.via,
            mode,
        };
        self.search
            .find(&seen, prices, starts, ends, areas, &mut || in_time())
    }

    /// Connect the first of these groups to any of the others, and put that on
    /// the draft. What it has to push away is gone then, and its nets are in
    /// `pushed`.
    pub fn connect(
        &mut self,
        net: &str,
        mut groups: Vec<Group>,
        pushed: &mut BTreeSet<String>,
        in_time: InTime,
    ) -> Outcome {
        self.mark_beside(net);
        self.shut.clear();
        for again in 0..AGAIN {
            let Some(way) = self.find(net, &groups, Mode::Lay, in_time) else {
                return match again {
                    _ if !in_time() => Outcome::OutOfTime,
                    0 => Outcome::NoWay,
                    // There may be one through a place that was shut.
                    _ => Outcome::Crowded,
                };
            };
            let copper = groups.iter().flat_map(|group| group.shapes.iter().copied());
            let ends = self.ends_of(net, &way, &copper.collect::<Vec<_>>());
            let legs = self.legs(net, &way, Mode::Lay);
            let laid = self.victims(net, &way, &legs).and_then(|victims| {
                if !victims.is_empty() {
                    self.quarrel(net, &way);
                    self.push_away(victims, pushed, &mut groups);
                }
                self.lay(net, &way, &legs, ends)
            });
            match laid {
                Ok(()) => return Outcome::Connected,
                Err(spot) => self.shut(spot),
            }
        }
        Outcome::Crowded
    }

    /// The tracks and vias that a way goes through, or a place where it is too
    /// close to something that stays.
    fn victims(&self, net: &str, way: &Way, legs: &[Leg]) -> Result<BTreeSet<Piece>, Spot> {
        let mut victims = BTreeSet::new();
        if !self.copper.scene.moves() {
            // Laying it tells.
            return Ok(victims);
        }
        let shapes = &self.copper.board().shapes;
        for (piece, measures) in self.broken(net, way, legs) {
            for measure in measures {
                let other = measure
                    .other
                    .filter(|&index| shapes[index].net.as_deref() != Some(net));
                let own = other.and_then(|index| self.copper.piece_of(index));
                victims.insert(own.ok_or_else(|| self.spot(&piece, &measure))?);
            }
        }
        Ok(victims)
    }

    /// Remember where the way goes through copper of others.
    fn quarrel(&mut self, net: &str, way: &Way) {
        let seen = self.seen(net, Mode::Lay);
        let layers = seen.scene.field.layers.len();
        let busy = way.steps.iter().filter(|(layer, cell)| {
            *layer < layers && seen.pen(*layer, *cell).is_some_and(|pen| pen.1)
        });
        let busy: Vec<Place> = busy.copied().collect();
        for place in busy {
            self.quarrels.note(place);
            self.notes.push(place);
        }
    }

    /// Take tracks and vias away, with what is left of them that leads
    /// nowhere. The groups are of a net that keeps all of its own.
    fn push_away(
        &mut self,
        victims: BTreeSet<Piece>,
        pushed: &mut BTreeSet<String>,
        groups: &mut [Group],
    ) {
        let mut open: VecDeque<Piece> = victims.into_iter().collect();
        let mut gone = BTreeSet::new();
        while let Some(piece) = open.pop_front() {
            if !gone.insert(piece) {
                continue;
            }
            let shapes = self.copper.shapes_of(piece);
            let Some(net) = shapes.first().and_then(|shape| shape.net.clone()) else {
                continue;
            };
            let ends = self.copper.ends(piece);
            self.copper.take(piece, groups);
            self.gone.push(piece);
            self.counts(shapes, false);
            // What it was connected to may lead nowhere now.
            for (at, layer) in ends {
                let beside = self.copper.touching(at, layer.as_deref(), &net);
                let pieces = beside
                    .into_iter()
                    .filter_map(|index| self.copper.piece_of(index));
                let pieces: BTreeSet<Piece> = pieces.collect();
                let loose = pieces.into_iter();
                open.extend(loose.filter(|piece| self.copper.leads_nowhere(*piece, &net)));
            }
            pushed.insert(net);
        }
    }

    /// Keep away from a place while this connection is made.
    fn shut(&mut self, spot: Spot) {
        let grid = self.copper.scene.grid();
        grid.around_line(spot.at, spot.at, grid.step * 1.01, &mut |span| {
            self.shut.extend(span.map(|cell| (spot.layer, cell)));
        });
    }

    /// The cheapest way through copper of others, and the pieces of it that
    /// would break rules, with those rules. It goes from the first group to
    /// any other.
    pub fn in_the_way(&mut self, net: &str, groups: &[Group]) -> Option<(Way, Broken)> {
        self.mark_beside(net);
        self.shut.clear();
        let way = self.find(net, groups, Mode::Through, &|| true)?;
        let legs = self.legs(net, &way, Mode::Through);
        let broken = self.broken(net, &way, &legs);
        Some((way, broken))
    }

    /// Of the rules that pieces break with one object only the worst.
    pub fn worst(&self, broken: &Broken) -> Vec<Measure> {
        let shapes = &self.copper.board().shapes;
        let object = |measure: &Measure| {
            let index = measure.other?;
            let shape = &shapes[index];
            Some(match self.copper.piece_of(index) {
                Some(piece) => (Some(piece), None),
                None => (
                    None,
                    Some((shape.source, &shape.reference, &shape.pad, &shape.net)),
                ),
            })
        };
        let mut worst: Vec<Measure> = Vec::new();
        for measure in broken.iter().flat_map(|piece| &piece.1) {
            let own = object(measure);
            let mut known = worst.iter_mut();
            match known.find(|known| own.is_some() && object(known) == own) {
                Some(known) if known.margin() <= measure.margin() => {}
                Some(known) => *known = measure.clone(),
                None => worst.push(measure.clone()),
            }
        }
        worst
    }

    /// The parts of a way with one pen each.
    fn legs(&self, net: &str, way: &Way, mode: Mode) -> Vec<Leg> {
        let seen = self.seen(net, mode);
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

/// The middle line of a shape, or its middle.
pub(super) fn axis(shape: &Shape) -> (Point, Point) {
    if shape.source == Source::Track {
        if let Outline::Path(path) = &shape.occupied {
            if let Some((from, to, _)) = stadium_axis(path) {
                return (from, to);
            }
        }
    }
    let middle = outline_window(&shape.occupied).center();
    (middle, middle)
}

/// The point of a line that is nearest to another.
pub(super) fn nearest(at: Point, (from, to): (Point, Point)) -> Point {
    let way = Point::new(to.x - from.x, to.y - from.y);
    let square = way.x * way.x + way.y * way.y;
    if square == 0.0 {
        return from;
    }
    let share = ((at.x - from.x) * way.x + (at.y - from.y) * way.y) / square;
    let share = share.clamp(0.0, 1.0);
    Point::new(from.x + way.x * share, from.y + way.y * share)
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

//! Makes one connection: looks for the cheapest way, takes away what it goes
//! through, and lays it.

use std::collections::{BTreeSet, VecDeque};

use pcbcraft_domain::geometry::maze::{Leg, Way};
use pcbcraft_domain::geometry::{outline_window, stadium_axis, Outline, Point, Shape, Source};

use super::super::check::Measure;
use super::super::pours::Group;
use super::copper::Copper;
use super::engine::InTime;
use super::find::{beside, Finder, Mode, Part};
use super::lay::{Laid, Spot};
use super::pieces::Piece;
use super::site::{Counted, Site};
use super::traffic::Place;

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

/// What makes connections. Each thread has its own.
pub(super) struct Router {
    pub site: Site,
    finder: Finder,
    /// What happened since the last [`Self::back_to`].
    counted: Counted,
    pub notes: Vec<Place>,
    pub gone: Vec<Piece>,
}

impl Router {
    pub fn new(site: Site) -> Self {
        Self {
            finder: Finder::new(&site.copper.scene),
            counted: Vec::new(),
            notes: Vec::new(),
            gone: Vec::new(),
            site,
        }
    }

    /// Forget what was done since the last time, and take over what others
    /// have done instead.
    pub fn back_to(&mut self, copper: &Copper, counted: &[(Vec<Shape>, bool)], notes: &[Place]) {
        for (shapes, there) in std::mem::take(&mut self.counted).into_iter().rev() {
            self.site.count(&shapes, !there);
        }
        for place in std::mem::take(&mut self.notes) {
            self.site.quarrels.forget(place);
        }
        self.gone.clear();
        self.site.copper = copper.clone();
        self.site.learn(counted, notes);
    }

    /// Count what was added or is gone, and remember that.
    pub(super) fn counts(&mut self, shapes: Vec<Shape>, there: bool) {
        if self.site.traffic.is_some() {
            self.site.count(&shapes, there);
            self.counted.push((shapes, there));
        }
    }

    fn find(&mut self, net: &str, groups: &[Group], mode: Mode, in_time: InTime) -> Option<Way> {
        let part = |group| self.finder.part(&self.site, net, group, mode);
        let from = part(&groups[0]);
        let to: Vec<Part> = groups[1..].iter().map(part).collect();
        let to: Vec<&Part> = to.iter().collect();
        self.finder
            .find(&self.site, net, (&[&from], &to), mode, in_time)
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
        self.finder.turn_to(beside(&self.site.copper, net));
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
            let legs = self.finder.legs(&self.site, net, &way, Mode::Lay);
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
        if !self.site.copper.scene.moves() {
            // Laying it tells.
            return Ok(victims);
        }
        let shapes = &self.site.copper.board().shapes;
        for (piece, measures) in self.laid(net, way, legs) {
            for measure in measures {
                let other = measure
                    .other
                    .filter(|&index| shapes[index].net.as_deref() != Some(net));
                let own = other.and_then(|index| self.site.copper.piece_of(index));
                victims.insert(own.ok_or_else(|| self.spot(&piece, &measure))?);
            }
        }
        Ok(victims)
    }

    /// Remember where the way goes through copper of others.
    fn quarrel(&mut self, net: &str, way: &Way) {
        for place in self.finder.seen(&self.site, net, Mode::Lay).busy(way) {
            self.site.quarrels.note(place);
            self.notes.push(place);
        }
    }

    /// Take tracks and vias away, with what is left of them that leads
    /// nowhere or is hardly joined. The groups are of a net that keeps all of its own.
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
            let shapes = self.site.copper.shapes_of(piece);
            let Some(net) = shapes.first().and_then(|shape| shape.net.clone()) else {
                continue;
            };
            let ends = self.site.copper.ends(piece);
            let joined = self.site.copper.joined_beside(piece);
            self.site.copper.take(piece, groups);
            self.gone.push(piece);
            self.counts(shapes, false);
            // What it was connected to may be joined badly now, or lead nowhere.
            open.extend(self.site.copper.joined_badly(&joined));
            for (at, layer) in ends {
                let beside = self.site.copper.touching(at, layer.as_deref(), &net);
                let pieces = beside
                    .into_iter()
                    .filter_map(|index| self.site.copper.piece_of(index));
                let pieces: BTreeSet<Piece> = pieces.collect();
                let loose = pieces.into_iter();
                open.extend(loose.filter(|piece| self.site.copper.leads_nowhere(*piece, &net)));
            }
            pushed.insert(net);
        }
    }

    /// Keep away from a place while this connection is made.
    fn shut(&mut self, spot: Spot) {
        let grid = self.site.copper.scene.grid();
        let around = spot.around.max(grid.step * 1.01);
        grid.around_line(spot.at, spot.at, around, &mut |span| {
            self.finder.shut.extend(span.map(|cell| (spot.layer, cell)));
        });
    }

    /// The cheapest way through copper of others, and its pieces with the rules
    /// that they would break. It goes from the first group to any other.
    pub fn in_the_way(&mut self, net: &str, groups: &[Group]) -> Option<(Way, Laid)> {
        self.finder.turn_to(beside(&self.site.copper, net));
        let way = self.find(net, groups, Mode::Through, &|| true)?;
        let legs = self.finder.legs(&self.site, net, &way, Mode::Through);
        let laid = self.laid(net, &way, &legs);
        Some((way, laid))
    }

    /// Of the rules that pieces break with one object only the worst.
    pub fn worst(&self, laid: &Laid) -> Vec<Worst> {
        let shapes = &self.site.copper.board().shapes;
        let object = |measure: &Measure| {
            let index = measure.other?;
            let shape = &shapes[index];
            Some(match self.site.copper.piece_of(index) {
                Some(piece) => (Some(piece), None),
                None => (
                    None,
                    Some((shape.source, &shape.reference, &shape.pad, &shape.net)),
                ),
            })
        };
        let broken = laid.iter().flat_map(|(piece, broken)| {
            let missing = self.site.copper.missing(piece, broken);
            broken.iter().zip(missing)
        });
        let mut worst: Vec<Worst> = Vec::new();
        for (measure, missing) in broken {
            let new = Worst {
                measure: measure.clone(),
                missing,
            };
            let own = object(measure);
            let mut known = worst.iter_mut();
            match known.find(|known| own.is_some() && object(&known.measure) == own) {
                Some(known) if known.short() >= new.short() => {}
                Some(known) => *known = new,
                None => worst.push(new),
            }
        }
        worst
    }
}

/// The worst rule that a way breaks with one object.
pub(super) struct Worst {
    pub measure: Measure,
    /// How much farther away the object would have to be, where that helps.
    pub missing: Option<f64>,
}

impl Worst {
    fn short(&self) -> f64 {
        self.missing.unwrap_or(-self.measure.margin())
    }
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

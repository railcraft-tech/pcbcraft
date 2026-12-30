//! How the other board lies on this one. Nobody has to say it: the connectors that
//! the boards share are at the same places when they are plugged together.
//!
//! A row of pins looks the same from both ends and from both sides, so several ways
//! can fit. The one is taken in which most connectors and pins meet, then the one in
//! which the nets belong together, and then the one with the same numbers.

use std::cmp::Ordering;

use super::{has_net, Connector, Mate};
use crate::footprint::Placed;
use crate::geometry::{distance, Point};

/// Connectors and holes that are this far beside each other still go together.
pub const IN_PLACE_MM: f64 = 0.25;
/// The pads of an SMD header stand beside the pins that it takes, but no farther.
const REACH_MM: f64 = 2.0;
/// Two sums of distances that differ by less are the same.
const SAME_MM: f64 = 0.05;

/// What is known about the two boards before anybody knows how they lie.
pub struct Boards<'a> {
    pub mates: &'a [Mate],
    /// The middles of the holes for screws, each on its own board.
    pub own_holes: &'a [Point],
    pub other_holes: &'a [Point],
    /// Whether the nets of two pins speak for each other.
    pub agree: &'a dyn Fn(&str, &str) -> bool,
}

/// One way in which the boards can lie.
#[derive(Debug, Clone, PartialEq)]
pub struct Fit {
    /// The way from the other board to this one. `on_back` when it is turned over.
    pub place: Placed,
    /// One for each mate.
    pub mates: Vec<Met>,
    score: Score,
}

/// Two connectors when the boards lie on each other.
#[derive(Debug, Clone, PartialEq)]
pub struct Met {
    /// The contact of this board and that of the other one, by their numbers in
    /// [`Connector::contacts`].
    pub pairs: Vec<(usize, usize)>,
    /// How far the middle of the other connector is from that of this one.
    pub beside: Point,
}

/// How the pins of two connectors are counted.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Numbering {
    /// Pins with the same number meet.
    Same,
    /// They would when one connector were turned by these degrees.
    Turned(f64),
    /// They would when one connector were on the other side of its board.
    Mirrored,
    Other,
}

/// Why nobody can say how the boards lie. A person has to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doubt {
    /// The pins fit when the board is turned over, and when it is not.
    Either,
    /// The sides of the connectors say one thing and their pins another. That is
    /// the mistake of a connector that is drawn for the wrong side, or a row of
    /// pins that goes through the board.
    Sides,
}

/// The first is the most important.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Score {
    in_place: usize,
    pins: usize,
    /// Between the pins that meet, all together.
    gaps_mm: f64,
    /// Whether the nets of most pins belong together. A few do in every wrong way,
    /// and that is no reason for it.
    nets_fit: bool,
    /// Between the pins with the same number, all together. When no way brings them
    /// together, the one is likely in which the first pins are at the same end.
    apart_mm: f64,
    holes: usize,
    beside_mm: f64,
}

impl Score {
    fn order(&self, other: &Self) -> Ordering {
        self.by_pins(other)
            .then(self.by_names(other))
            .then(self.holes.cmp(&other.holes))
            .then(closer(self.beside_mm, other.beside_mm))
    }

    fn by_pins(&self, other: &Self) -> Ordering {
        let pins = |own: &Self| (own.in_place, own.pins);
        let order = pins(self).cmp(&pins(other));
        order.then(closer(self.gaps_mm, other.gaps_mm))
    }

    fn by_names(&self, other: &Self) -> Ordering {
        let order = self.nets_fit.cmp(&other.nets_fit);
        order.then(closer(self.apart_mm, other.apart_mm))
    }
}

/// The smaller one is better, but not when it is only rounded another way.
fn closer(one: f64, two: f64) -> Ordering {
    match (one - two).abs() < SAME_MM {
        true => Ordering::Equal,
        false => two.total_cmp(&one),
    }
}

impl Boards<'_> {
    /// How the boards lie. `turned_over` is what a person said about it.
    pub fn fit(&self, turned_over: Option<bool>) -> Result<Fit, Doubt> {
        let said = turned_over.or_else(|| self.sides(|mate| mate.own.is_smd && mate.other.is_smd));
        if let Some(said) = said {
            return Ok(self.best(said));
        }
        let (plain, over) = (self.best(false), self.best(true));
        // More of the two boards lies on each other one way, and that is no chance.
        let places = plain.score.by_pins(&over.score);
        match places.then(plain.score.holes.cmp(&over.score.holes)) {
            Ordering::Greater => return Ok(plain),
            Ordering::Less => return Ok(over),
            Ordering::Equal => {}
        }
        match (self.sides(|_| true), plain.score.by_names(&over.score)) {
            (Some(true), Ordering::Greater) | (Some(false), Ordering::Less) => Err(Doubt::Sides),
            (Some(said), _) => Ok(if said { over } else { plain }),
            (None, Ordering::Greater) => Ok(plain),
            (None, Ordering::Less) => Ok(over),
            (None, Ordering::Equal) => Err(Doubt::Either),
        }
    }

    /// Whether the other board is turned over by the sides of the connectors that
    /// count, when they all say the same.
    fn sides(&self, counts: impl Fn(&Mate) -> bool) -> Option<bool> {
        let mut sides = self.mates.iter().filter(|mate| counts(mate));
        let first = sides.next()?.is_turned_over();
        sides
            .all(|mate| mate.is_turned_over() == first)
            .then_some(first)
    }

    fn best(&self, turned_over: bool) -> Fit {
        let ways = self.mates.iter().flat_map(|mate| ways(mate, turned_over));
        let fits = ways.map(|place| self.measured(place));
        let best = fits.max_by(|a, b| a.score.order(&b.score));
        let best = best.unwrap_or_else(|| self.measured(Placed::default()));
        // One connector gave the place. All that fit have a say in it, so that none
        // is told to be off because another one is.
        let beside: Vec<Point> = best
            .mates
            .iter()
            .filter(|met| met.is_in_place())
            .map(|met| met.beside)
            .collect();
        let mut place = best.place;
        place.at.x -= median(beside.iter().map(|own| own.x));
        place.at.y -= median(beside.iter().map(|own| own.y));
        self.measured(place)
    }

    fn measured(&self, place: Placed) -> Fit {
        let mates: Vec<Met> = self
            .mates
            .iter()
            .map(|mate| Met::of(mate, &place))
            .collect();
        let pairs = || {
            let all = self.mates.iter().zip(&mates);
            all.flat_map(|(mate, met)| {
                let pairs = met.pairs.iter();
                pairs.map(|(own, other)| (&mate.own.contacts[*own], &mate.other.contacts[*other]))
            })
        };
        let others = self.other_holes.iter().map(|own| place.on_board(*own));
        let others: Vec<Point> = others.collect();
        let is_met = |own: &&Point| {
            others
                .iter()
                .any(|other| distance(**own, *other) <= IN_PLACE_MM)
        };
        let holes = self.own_holes.iter().filter(is_met).count();
        let named = pairs().map(|(own, other)| (own.net.as_str(), other.net.as_str()));
        let named = named.filter(|(own, other)| has_net(own) && has_net(other));
        let named: Vec<(&str, &str)> = named.collect();
        let agreed = named
            .iter()
            .filter(|(own, other)| (self.agree)(own, other))
            .count();
        // The tabs that only hold a connector do not have to meet.
        let is_whole = |(mate, met): &(&Mate, &Met)| {
            let pins = mate.own.contacts.len().min(mate.other.contacts.len());
            met.is_in_place() && 2 * met.pairs.len() > pins
        };
        let gaps = pairs().map(|(own, other)| distance(own.at, place.on_board(other.at)));
        let apart = self.mates.iter().map(|mate| mate.apart_mm(&place));
        let score = Score {
            in_place: self.mates.iter().zip(&mates).filter(is_whole).count(),
            pins: pairs().count(),
            nets_fit: agreed * 5 >= named.len() * 4,
            gaps_mm: gaps.sum(),
            apart_mm: apart.sum(),
            holes,
            beside_mm: mates.iter().map(|met| met.beside_mm()).sum(),
        };
        Fit {
            place,
            mates,
            score,
        }
    }
}

impl Fit {
    /// Whether something besides one connector says that the boards lie this way.
    pub fn is_backed(&self) -> bool {
        self.score.in_place > 1 || self.score.holes > 0
    }

    /// Whether more connectors lie on each other than in another fit.
    pub fn is_better(&self, other: &Self) -> bool {
        self.score.in_place > other.score.in_place
    }
}

impl Met {
    fn of(mate: &Mate, place: &Placed) -> Self {
        let (own, other) = mate.middles();
        let other = place.on_board(other);
        let others = mate.other.contacts.iter().map(|pad| place.on_board(pad.at));
        let others: Vec<Point> = others.collect();
        let owns: Vec<Point> = mate.own.contacts.iter().map(|pad| pad.at).collect();
        let nearest = |at: Point, among: &[Point]| {
            let far = among.iter().map(|own| distance(*own, at)).enumerate();
            let near = far.filter(|(_, far)| *far <= REACH_MM);
            near.min_by(|a, b| a.1.total_cmp(&b.1)).map(|own| own.0)
        };
        let pairs = owns.iter().enumerate().filter_map(|(own, at)| {
            let other = nearest(*at, &others)?;
            (nearest(others[other], &owns) == Some(own)).then_some((own, other))
        });
        Self {
            pairs: pairs.collect(),
            beside: Point::new(other.x - own.x, other.y - own.y),
        }
    }

    pub fn beside_mm(&self) -> f64 {
        self.beside.x.hypot(self.beside.y)
    }

    pub fn is_in_place(&self) -> bool {
        self.beside_mm() <= IN_PLACE_MM
    }

    pub fn numbering(&self, mate: &Mate, place: &Placed) -> Numbering {
        let is_same = |met: &Self| {
            let mut pairs = met.pairs.iter();
            met.pairs.len() >= self.pairs.len()
                && pairs.all(|(own, other)| {
                    mate.own.contacts[*own].number == mate.other.contacts[*other].number
                })
        };
        if is_same(self) {
            return Numbering::Same;
        }
        let mut turned = ways(mate, place.on_back).into_iter();
        if let Some(way) = turned.find(|way| is_same(&Self::of(mate, way))) {
            return Numbering::Turned((way.turn - place.turn).rem_euclid(360.0).round());
        }
        let mut mirrored = ways(mate, !place.on_back).into_iter();
        match mirrored.any(|way| is_same(&Self::of(mate, &way))) {
            true => Numbering::Mirrored,
            false => Numbering::Other,
        }
    }
}

/// The four ways in which the middles of two connectors lie on each other. Every
/// footprint is drawn along the axes, so their turns say the rest.
fn ways(mate: &Mate, turned_over: bool) -> [Placed; 4] {
    let (own, other) = mate.middles();
    let turn = match turned_over {
        true => mate.own.turn + mate.other.turn,
        false => mate.own.turn - mate.other.turn,
    };
    [0.0, 90.0, 180.0, 270.0].map(|more| {
        let way = Placed {
            at: Point::new(0.0, 0.0),
            turn: (turn + more).rem_euclid(360.0),
            on_back: turned_over,
        };
        let middle = way.on_board(other);
        Placed {
            at: Point::new(own.x - middle.x, own.y - middle.y),
            ..way
        }
    })
}

fn median(values: impl Iterator<Item = f64>) -> f64 {
    let mut values: Vec<f64> = values.collect();
    values.sort_by(f64::total_cmp);
    match values.len() {
        0 => 0.0,
        count => (values[(count - 1) / 2] + values[count / 2]) / 2.0,
    }
}

impl Mate {
    /// How far the pins with the same number are from each other, all together.
    fn apart_mm(&self, place: &Placed) -> f64 {
        let pads = self.own.contacts.iter().filter_map(|own| {
            let mut others = self.other.contacts.iter();
            let other = others.find(|other| other.number == own.number)?;
            Some(distance(own.at, place.on_board(other.at)))
        });
        pads.sum()
    }
}

impl Connector {
    /// The contact of a pair, by its number in [`Self::contacts`].
    pub fn pin(&self, contact: usize) -> String {
        format!("{}.{}", self.reference, self.contacts[contact].number)
    }
}

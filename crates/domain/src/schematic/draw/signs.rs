//! Places for labels and supply symbols.

use std::collections::HashMap;

use super::super::drawn::{Drawn, Owner};
use super::super::place::{Area, Spot, Way, GRID};
use super::super::rules::{clash, Tie, WIDE_GAP};
use super::super::{Label, LabelKind, LabelShape, Mark, Style, Symbol, Turn};
use super::ground::{count, Arms, Here, Reach, Search};
use super::{is_tidy, line, texts, Piece, Work, LONGEST_STUB};

/// What is wanted.
pub(super) enum Kind<'a> {
    Local,
    Sheet(LabelShape),
    Global(LabelShape),
    /// With its pin at zero.
    Supply(&'a Symbol),
}

/// A label or a supply symbol with the way to it.
#[derive(Debug, Clone)]
pub(super) struct Post {
    /// The corners of the line to it. One point when it needs none.
    pub path: Vec<Spot>,
    pub sign: Sign,
    pub cost: u32,
}

#[derive(Debug, Clone)]
pub(super) enum Sign {
    Label(Label),
    Symbol(Box<Symbol>),
}

impl Work<'_> {
    /// The best place for the name of a net on one of its pieces, also as if one
    /// thing was not there.
    pub(super) fn post(
        &self,
        wish: usize,
        piece: usize,
        kind: &Kind,
        without: Option<Owner>,
    ) -> Option<Post> {
        let piece = &self.pieces[wish][piece];
        let area = piece.area()?.grown(i64::from(LONGEST_STUB.steps) * GRID);
        let ground = self.ground(wish, &[piece], area, true, without)?;
        let near = self.near(wish, piece, area, without);
        // What fits at a place does not depend on the way there, except for that
        // way itself.
        let mut known: Vec<[Option<bool>; 4]> = ground.spread([].into_iter());
        let mut signs: Vec<(Vec<Spot>, u32, Sign)> = Vec::new();
        let name = &self.wishes[wish].name;
        let search = Search {
            ground: &ground,
            starts: &near.starts(piece),
            most: LONGEST_STUB,
            toward: None,
        };
        let path = search.run(|here, trail| {
            for (cost, way) in kind.options(here) {
                let fits = &mut known[here.index][way as usize];
                if *fits == Some(false) {
                    continue;
                }
                let sign = kind.sign(name, here.spot, way);
                if !*fits.get_or_insert_with(|| near.fits(&sign, here.spot)) {
                    continue;
                }
                let trail = trail();
                if is_tidy(&trail) && is_clear(&sign, &trail, piece) {
                    signs.push((trail, cost, sign));
                    return Reach::End(cost);
                }
            }
            Reach::Nothing
        })?;
        let own = signs.into_iter().filter(|(trail, ..)| *trail == path.spots);
        let (_, _, sign) = own.min_by_key(|(_, cost, _)| *cost)?;
        Some(Post {
            path: path.spots,
            sign,
            cost: path.cost,
        })
    }

    /// Everything that a sign in an area could be too near to.
    pub(super) fn near(
        &self,
        wish: usize,
        piece: &Piece,
        area: Area,
        without: Option<Owner>,
    ) -> Near<'_> {
        // The longest texts reach this far.
        let area = area.grown(40 * GRID);
        let things = self.things.iter();
        let things = things.filter(|thing| without != Some(thing.owner));
        let things = things.filter_map(|thing| {
            let own_area = thing.area()?;
            area.overlaps(own_area.grown(1))
                .then(|| (own_area, piece.owners.contains(&thing.owner), thing))
        });
        let reserves = self.reserves(wish).map(line);
        Near {
            things: things.collect(),
            reserves: reserves.collect(),
            limits: self.limits,
        }
    }
}

impl Kind<'_> {
    /// The directions it can have at a place, the best one first, and what they
    /// cost. The direction of a supply symbol is that of its body. It lies on its
    /// side only where it has no room as it is.
    fn options(&self, here: &Here) -> Vec<(u32, Way)> {
        let arms = with_arrival(here);
        if let Self::Supply(symbol) = self {
            let Some(usual) = symbol.pins().next().map(|pin| pin.out.back()) else {
                return Vec::new();
            };
            let ways = [usual, Way::Left, Way::Right].into_iter();
            let ways = ways.filter(|way| *way == usual || !usual.is_horizontal());
            let ways = ways.filter(|way| !arms[*way as usize] && count(arms) < 3);
            let cost = |body: Way| match here.steps {
                0 if count(arms) == 1 && !arms[body.back() as usize] => 5,
                0 if count(arms) > 1 => 2,
                _ => 0,
            };
            let side = |way: Way| if way == usual { 0 } else { ON_ITS_SIDE };
            return ways.map(|way| (cost(way) + side(way), way)).collect();
        }
        let is_local = matches!(self, Self::Local);
        // Only a local label can be written over its own wire.
        let ways = Way::ALL.into_iter();
        let ways = ways.filter(|way| is_local || !arms[*way as usize]);
        let options = ways.map(|way| {
            let goes_on =
                here.way == Some(way) || (here.way.is_none() && arms[way.back() as usize]);
            let mut cost = stub_cost(here);
            if !goes_on && !arms[way as usize] {
                cost += 4;
            }
            if !way.is_horizontal() {
                cost += 12;
            }
            (cost, way)
        });
        let mut options: Vec<(u32, Way)> = options.collect();
        options.sort_by_key(|(cost, _)| *cost);
        options
    }

    fn sign(&self, name: &str, at: Spot, way: Way) -> Sign {
        let (kind, shape) = match self {
            Self::Supply(symbol) => {
                return Sign::Symbol(Box::new(laid(symbol, way).moved(at)));
            }
            Self::Local => (LabelKind::Local, LabelShape::Passive),
            Self::Sheet(shape) => (LabelKind::Sheet, *shape),
            Self::Global(shape) => (LabelKind::Global, *shape),
        };
        Sign::Label(Label {
            id: String::new(),
            kind,
            text: name.to_string(),
            at,
            way,
            shape,
            size: Style::SIZE,
        })
    }
}

/// What it costs when a supply symbol does not stand upright: more than any line
/// that is still easy to follow.
const ON_ITS_SIDE: u32 = 30;

/// A supply symbol with its body to one side of its pin, which is at zero.
fn laid(symbol: &Symbol, way: Way) -> Symbol {
    let is_there = |own: &Symbol| own.pins().next().is_some_and(|pin| pin.out.back() == way);
    if is_there(symbol) {
        return symbol.clone();
    }
    let turns = [90.0, 180.0, 270.0].map(|by| {
        let degrees = symbol.turn.degrees() as f64 + by;
        symbol.turned(symbol.at, Turn::new(degrees, symbol.turn.mirror()))
    });
    let Some(turned) = turns.into_iter().find(is_there) else {
        return symbol.clone();
    };
    let pin = turned.pins().next().map_or(Spot::default(), |pin| pin.at);
    let mut own = turned.moved(-pin);
    texts::beyond(&mut own, way);
    own
}

/// A label right at a pin is hard to read, and one step is little.
fn stub_cost(here: &Here) -> u32 {
    let is_bare_pin = count(here.arms) == 1;
    match here.steps {
        0 if is_bare_pin => 6,
        1 => 3,
        _ => 0,
    }
}

/// The ways that are taken at a place, with the one that led there.
fn with_arrival(here: &Here) -> Arms {
    let mut arms = here.arms;
    if let Some(way) = here.way {
        arms[way.back() as usize] = true;
    }
    arms
}

/// What is around a piece of a net.
pub(super) struct Near<'a> {
    /// With its area, and whether it belongs to the piece.
    things: Vec<(Area, bool, &'a Drawn)>,
    reserves: Vec<Drawn>,
    limits: Option<Area>,
}

impl Sign {
    /// The way its text goes, for a label.
    fn way(&self) -> Option<Way> {
        match self {
            Self::Label(label) => Some(label.way),
            Self::Symbol(_) => None,
        }
    }

    fn drawn(&self) -> Vec<Drawn> {
        match self {
            Self::Label(label) => vec![label.drawn(Owner::Label(usize::MAX))],
            Self::Symbol(symbol) => symbol.drawn(usize::MAX, ""),
        }
    }
}

/// Whether a sign at the end of a line leaves the line free, and the junction
/// where the line leaves the piece.
fn is_clear(sign: &Sign, trail: &[Spot], piece: &Piece) -> bool {
    let (Some(start), Some(end)) = (trail.first(), trail.last()) else {
        return true;
    };
    let is_label = matches!(sign, Sign::Label(_));
    let is_branch = piece.arms.get(start).is_some_and(|arms| count(*arms) == 2);
    let junction = (is_branch && !(is_label && start == end)).then(|| junction(*start));
    sign.drawn().iter().all(|part| {
        let tie = |is_joined| if is_joined { Tie::Joined } else { Tie::None };
        let is_free = junction
            .as_ref()
            .is_none_or(|mark| clash(part, mark, tie(part.joints.contains(start))).is_none());
        is_free
            && trail.windows(2).all(|ends| {
                let line = line(Area::between(ends[0], ends[1]));
                let is_last = ends[1] == *end && !part.joints.is_empty();
                clash(part, &line, tie(is_last)).is_none()
            })
    })
}

/// A junction that is not on the sheet yet.
fn junction(at: Spot) -> Drawn {
    let mark = Mark {
        id: String::new(),
        at,
    };
    mark.drawn(Owner::Junction(usize::MAX))
}

impl Near<'_> {
    fn fits(&self, sign: &Sign, spot: Spot) -> bool {
        sign.drawn().iter().all(|part| {
            self.has_room(part, |is_own, thing| {
                is_own && !part.joints.is_empty() && meets(thing, spot, sign.way())
            })
        })
    }

    /// Points with the ways out that can be used. Leaving from the middle of a
    /// line takes room for a junction.
    pub(super) fn starts(&self, piece: &Piece) -> HashMap<Spot, Arms> {
        let arms = piece.arms.iter().map(|(spot, arms)| {
            let is_open = count(*arms) != 2 || self.has_junction_room(*spot);
            (*spot, if is_open { *arms } else { [true; 4] })
        });
        arms.collect()
    }

    pub(super) fn has_junction_room(&self, at: Spot) -> bool {
        self.has_room(&junction(at), |_, thing| meets(thing, at, None))
    }

    fn has_room(&self, part: &Drawn, is_joined: impl Fn(bool, &Drawn) -> bool) -> bool {
        let Some(area) = part.area() else {
            return true;
        };
        let is_outside = |limits: Area| limits.shared(area) != area;
        if self.limits.is_some_and(is_outside) {
            return false;
        }
        let reach = area.grown(WIDE_GAP);
        let mut things = self.things.iter();
        let is_in_the_way = things.any(|(own_area, is_own, thing)| {
            reach.overlaps(own_area.grown(1)) && {
                let tie = if is_joined(*is_own, thing) {
                    Tie::Joined
                } else {
                    Tie::None
                };
                clash(part, thing, tie).is_some()
            }
        });
        let mut reserves = self.reserves.iter();
        !is_in_the_way && !reserves.any(|line| clash(part, line, Tie::None).is_some())
    }
}

/// Whether something with a joint at a spot is connected to a thing there. A
/// label also belongs to the wires that go on along its text.
fn meets(thing: &Drawn, spot: Spot, text_way: Option<Way>) -> bool {
    if thing.joints.contains(&spot) {
        return true;
    }
    let (Owner::Wire(_), Some((_, line))) = (thing.owner, thing.parts.first()) else {
        return false;
    };
    let goes_on = text_way.is_some_and(|way| {
        if way.is_horizontal() {
            line.height() == 0 && line.min.y == spot.y
        } else {
            line.width() == 0 && line.min.x == spot.x
        }
    });
    goes_on || line.touches(spot)
}

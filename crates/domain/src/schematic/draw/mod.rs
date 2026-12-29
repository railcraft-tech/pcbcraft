//! Draws connections on a sheet: lines where they are simple, labels and supply
//! symbols elsewhere. Nothing that is drawn here breaks one of the rules for
//! readable sheets.

mod ground;
mod signs;
mod texts;

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet, HashMap};

use super::drawn::{drawn, Drawn, Look, Owner};
use super::font::shown;
use super::nets::{clusters, Item};
use super::place::{Area, Spot, Way, GRID};
use super::rules::{Tie, WIDE_GAP};
use super::{Label, LabelKind, LabelShape, Mark, Power, Sheet, Symbol, Wire, WireKind};
use ground::{count, Arms, Ground, Most, Reach, Search};
use signs::Post;

/// A net as it has to be drawn on one sheet.
#[derive(Debug, Clone)]
pub struct Wish {
    /// What it is called on this sheet.
    pub name: String,
    pub sign: Sign,
    /// The name has to be seen, also when lines join everything.
    pub is_shown: bool,
    /// The pins of symbols and of sheets that belong to it.
    pub parts: Vec<Linked>,
    /// Pins that power comes in at, each with the symbol that says so. It has its
    /// pin at zero.
    pub sources: Vec<(Item, Box<Symbol>)>,
    /// Pins of sheets that need a line or a sign, also when the net is joined
    /// without them. KiCad wants something at each of them.
    pub loose: Vec<Item>,
    /// Ends that no line joins to the others. Each gets a sign.
    pub apart: Vec<Item>,
    /// Ends that a line joins to the others wherever there is a way.
    pub lined: Vec<Item>,
}

/// Ends of a net that are connected already, by lines or by names.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Linked {
    pub ends: Vec<Item>,
    /// They have the name of the net from something that is not on this canvas.
    pub is_named: bool,
}

/// What stands at the ends of a net that lines do not join.
#[derive(Debug, Clone)]
pub enum Sign {
    /// Labels for this sheet.
    Local,
    /// One label that leads to the sheet above. The others are for this sheet.
    Sheet(LabelShape),
    Global(LabelShape),
    /// A supply symbol with its pin at zero.
    Supply(Box<Symbol>),
}

impl Sign {
    fn kind(&self) -> signs::Kind<'_> {
        match self {
            Self::Local | Self::Sheet(_) => signs::Kind::Local,
            Self::Global(shape) => signs::Kind::Global(*shape),
            Self::Supply(symbol) => signs::Kind::Supply(symbol),
        }
    }
}

/// How a net was drawn.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Outcome {
    /// How many times a line joined two parts of the net.
    pub lines: usize,
    /// Labels and supply symbols.
    pub signs: usize,
    /// Why there is no line between the ends with a label.
    pub reason: Option<Reason>,
    /// Ends that no line and no label could be drawn at.
    pub missed: Vec<Item>,
    /// What is in the way there, by its name.
    pub near: Vec<String>,
    /// There is no room for the label that leads to the sheet above.
    pub is_cut_off: bool,
    /// Pins without room for the symbol of a source.
    pub without_flag: Vec<Item>,
    /// How far from ideal it is, all in all and at the worst place.
    cost: u32,
    worst: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reason {
    /// A line would be too long, or have more than two bends.
    Far,
    /// Something is in the way of a line.
    Blocked,
}

/// A line may be this long. Supply symbols are better than long supply lines.
const LONGEST: Most = Most {
    steps: 48,
    bends: 2,
};
const LONGEST_SUPPLY: Most = Most {
    steps: 12,
    bends: 2,
};
/// One that somebody asked for.
const LONGEST_WANTED: Most = Most {
    steps: 160,
    bends: 4,
};
/// How far a label or a supply symbol may be from what it names.
const LONGEST_STUB: Most = Most {
    steps: 16,
    bends: 2,
};

/// What labels cost where a line would have been possible, and an end that is
/// left open.
const BLOCKED: u32 = 40;
const MISSED: u32 = 10_000;
/// A label at the end of a short line costs less than this.
const TROUBLE: u32 = 14;

/// How often the nets are drawn anew in another order.
const ATTEMPTS: usize = 12;

/// A sheet, or a part of one that is drawn on its own.
#[derive(Debug, Clone, Default)]
pub struct Canvas {
    pub sheet: Sheet,
    /// The page that references are read for.
    pub path: String,
    /// The area to stay in.
    pub limits: Option<Area>,
    /// Symbols whose name and value still need a place.
    pub fresh: Vec<usize>,
    /// What the ids of new things start with.
    pub prefix: String,
}

/// Draws nets on a canvas.
pub fn draw(mut canvas: Canvas, wishes: &[Wish]) -> (Sheet, Vec<Outcome>) {
    let pieces = pieces(&canvas.sheet, &canvas.path, wishes);
    texts::place(&mut canvas, &kept_free(wishes, &pieces));
    let start = Work {
        things: drawn(&canvas.sheet, &canvas.path),
        sheet: canvas.sheet,
        limits: canvas.limits,
        path: &canvas.path,
        prefix: &canvas.prefix,
        wishes,
        pieces,
        outcomes: vec![Outcome::default(); wishes.len()],
        next_id: 0,
    };
    let mut order = first_order(&start);
    let mut best: Option<Work> = None;
    let mut seen = BTreeSet::new();
    while seen.len() < ATTEMPTS && seen.insert(order.clone()) {
        let mut work = start.clone();
        work.draw_all(&order);
        let troubled = work.troubled(&order);
        let is_better = best.as_ref().is_none_or(|best| work.score() < best.score());
        if is_better {
            best = Some(work);
        }
        // What found no good place comes first in the next attempt.
        let Some(troubled) = troubled.into_iter().find(|wish| {
            let mut next = order.clone();
            next.retain(|other| other != wish);
            next.insert(0, *wish);
            !seen.contains(&next)
        }) else {
            break;
        };
        order.retain(|wish| *wish != troubled);
        order.insert(0, troubled);
    }
    let mut best = best.unwrap_or(start);
    best.explain();
    (best.sheet, best.outcomes)
}

/// Things of a net that touch each other already.
#[derive(Debug, Clone, Default)]
struct Piece {
    owners: BTreeSet<Owner>,
    /// Points where something can be joined, with the ways that are taken.
    arms: BTreeMap<Spot, Arms>,
    ends: Vec<Item>,
    /// The parts of the wish that its ends are in. Pieces with one in common are
    /// connected already.
    groups: BTreeSet<usize>,
    /// A label or a supply symbol on it has the name of the net.
    is_named: bool,
}

impl Piece {
    /// The line out of a pin that nothing is joined to yet.
    fn way_out(&self) -> Option<(Spot, Way)> {
        let mut arms = self.arms.iter();
        let (spot, arms) = arms.next().filter(|_| self.arms.len() == 1)?;
        let mut taken = Way::ALL.into_iter().filter(|way| arms[*way as usize]);
        let into = taken.next()?;
        (!self.is_named && taken.next().is_none()).then_some((*spot, into.back()))
    }

    /// The room that is kept free for its line or its label.
    fn reserve(&self) -> Option<Area> {
        let (spot, out) = self.way_out()?;
        Some(Area::between(spot, spot + out.step().times(2 * GRID)))
    }

    fn area(&self) -> Option<Area> {
        Area::around(self.arms.keys().copied())
    }

    fn add_line(&mut self, from: Spot, to: Spot) {
        let way = Way::of(to - from);
        let length = from.along(to);
        let mut done = 0;
        while done <= length {
            let arms = self.arms.entry(from + way.step().times(done)).or_default();
            arms[way.back() as usize] |= done > 0;
            arms[way as usize] |= done < length;
            done = if done < length {
                (done + GRID).min(length)
            } else {
                length + 1
            };
        }
    }
}

/// Room for the lines out of pins, and for the supply symbols that will stand
/// right at them.
fn kept_free(wishes: &[Wish], pieces: &[Vec<Piece>]) -> Vec<Drawn> {
    let mut found = Vec::new();
    for (wish, pieces) in wishes.iter().zip(pieces) {
        for piece in pieces {
            found.extend(piece.reserve().map(line));
            if let (Sign::Supply(symbol), Some((spot, out))) = (&wish.sign, piece.way_out()) {
                let fits = |symbol: &Symbol| symbol.pins().any(|pin| pin.out == out.back());
                if fits(symbol) {
                    found.extend(symbol.moved(spot).drawn(usize::MAX, ""));
                }
            }
        }
    }
    found
}

/// A line that is not on the sheet yet.
fn line(area: Area) -> Drawn {
    Drawn {
        owner: Owner::Wire(usize::MAX),
        parts: vec![(Look::Line, area)],
        joints: vec![area.min, area.max],
    }
}

/// Whether a line that turns back leaves room between its two halves.
fn is_tidy(spots: &[Spot]) -> bool {
    spots.windows(4).all(|spots| {
        let turns_back = Way::of(spots[1] - spots[0]) == Way::of(spots[2] - spots[3]);
        !turns_back || spots[1].along(spots[2]) >= WIDE_GAP
    })
}

/// The pieces of each net on the sheet as it is.
fn pieces(sheet: &Sheet, path: &str, wishes: &[Wish]) -> Vec<Vec<Piece>> {
    let mut places: HashMap<Item, (usize, usize)> = HashMap::new();
    for (index, wish) in wishes.iter().enumerate() {
        for (group, part) in wish.parts.iter().enumerate() {
            places.extend(part.ends.iter().map(|end| (*end, (index, group))));
        }
    }
    let mut found = vec![Vec::new(); wishes.len()];
    for items in clusters(sheet, path) {
        let ends = items
            .iter()
            .filter_map(|item| Some((*item, *places.get(item)?)));
        let ends: Vec<(Item, (usize, usize))> = ends.collect();
        let Some((_, (wish, _))) = ends.first() else {
            continue;
        };
        let mut piece = Piece {
            ends: ends.iter().map(|(end, _)| *end).collect(),
            groups: ends.iter().map(|(_, (_, group))| *group).collect(),
            ..Piece::default()
        };
        for item in items {
            add_item(&mut piece, sheet, item, &wishes[*wish]);
        }
        found[*wish].push(piece);
    }
    found
}

fn add_item(piece: &mut Piece, sheet: &Sheet, item: Item, wish: &Wish) {
    // A name for one sheet does not name a net of the whole project.
    let is_global = matches!(wish.sign, Sign::Global(_) | Sign::Supply(_));
    let mut pin = |spot: Spot, out: Way| {
        piece.arms.entry(spot).or_default()[out.back() as usize] = true;
    };
    let owner = match item {
        Item::Wire(index) => {
            let Wire { ends, kind, .. } = &sheet.wires[index];
            let [from, to] = *ends;
            let is_straight = from.x == to.x || from.y == to.y;
            if is_straight && *kind == WireKind::Wire {
                piece.add_line(from, to);
            } else {
                piece.arms.extend(ends.map(|end| (end, [true; 4])));
            }
            Owner::Wire(index)
        }
        Item::Junction(index) => Owner::Junction(index),
        Item::NoConnect(index) => Owner::NoConnect(index),
        Item::Label(index) => {
            let label = &sheet.labels[index];
            let counts = match label.kind {
                LabelKind::Local | LabelKind::Sheet => !is_global,
                LabelKind::Global => is_global,
                LabelKind::Rule => false,
            };
            piece.is_named |= counts && label.text == wish.name;
            Owner::Label(index)
        }
        Item::Pin(index, lib_pin) => {
            let symbol = &sheet.symbols[index];
            let own = &symbol.lib.pins[lib_pin];
            pin(symbol.place(own.at), symbol.turn.way(own.out));
            let is_supply = symbol.lib.power == Some(Power::Global);
            piece.is_named |= is_supply && is_global && symbol.value() == wish.name;
            Owner::Symbol(index)
        }
        Item::Port(index, port) => {
            let own = &sheet.boxes[index].pins[port];
            pin(own.at, own.out);
            Owner::Box(index)
        }
    };
    piece.owners.insert(owner);
}

/// Near things first: a short line leaves the most room for the others. Supply
/// nets come last, their symbols fit nearly everywhere.
fn first_order(work: &Work) -> Vec<usize> {
    let mut order: Vec<usize> = (0..work.wishes.len()).collect();
    order.sort_by_key(|wish| {
        let spots = work.pieces[*wish].iter().filter_map(Piece::area);
        let spots: Vec<Spot> = spots.map(Area::centre).collect();
        let pairs = spots.iter().enumerate();
        let distances = pairs.flat_map(|(index, one)| {
            let others = spots[index + 1..].iter();
            others.map(|other| one.along(*other))
        });
        let is_supply = matches!(work.wishes[*wish].sign, Sign::Supply(_));
        (is_supply, distances.min().unwrap_or(i64::MAX))
    });
    order
}

/// A sheet that is being drawn.
#[derive(Clone)]
struct Work<'a> {
    sheet: Sheet,
    /// What is on the sheet.
    things: Vec<Drawn>,
    limits: Option<Area>,
    path: &'a str,
    prefix: &'a str,
    wishes: &'a [Wish],
    /// The pieces of each net.
    pieces: Vec<Vec<Piece>>,
    outcomes: Vec<Outcome>,
    next_id: usize,
}

impl Work<'_> {
    fn draw_all(&mut self, order: &[usize]) {
        for wish in order {
            self.join(*wish);
        }
        for wish in order {
            self.name(*wish);
        }
        for wish in order {
            self.flag(*wish);
        }
    }

    /// The nets that are not drawn well, the worst first.
    fn troubled(&self, order: &[usize]) -> Vec<usize> {
        let worst = |wish: &usize| self.outcomes[*wish].worst;
        let mut found: Vec<usize> = order.to_vec();
        found.retain(|wish| worst(wish) >= TROUBLE);
        found.sort_by_key(|wish| Reverse(worst(wish)));
        found
    }

    fn score(&self) -> u32 {
        self.outcomes.iter().map(|outcome| outcome.cost).sum()
    }

    /// Counts what one line or one sign of a net costs.
    fn pay(&mut self, wish: usize, cost: u32) {
        let outcome = &mut self.outcomes[wish];
        outcome.cost += cost;
        outcome.worst = outcome.worst.max(cost);
    }

    fn id(&mut self) -> String {
        self.next_id += 1;
        format!("{}{}", self.prefix, self.next_id)
    }

    /// Joins the pieces of a net with lines, the nearest first.
    fn join(&mut self, wish: usize) {
        let Wish { sign, lined, .. } = &self.wishes[wish];
        let most = match sign {
            Sign::Supply(_) => LONGEST_SUPPLY,
            _ => LONGEST,
        };
        self.join_within(wish, most, false);
        if !lined.is_empty() {
            self.join_within(wish, LONGEST_WANTED, true);
        }
        let of_wish = |piece: &&Piece| !self.is_one_of(piece, &self.wishes[wish].apart);
        if self.pieces[wish].iter().filter(of_wish).count() > 1 {
            // Would a line be simple if nothing was in its way?
            let pieces = 0..self.pieces[wish].len();
            let mut free = pieces.filter_map(|from| self.line_from(wish, from, most, false, false));
            let is_blocked = free.next().is_some();
            if is_blocked {
                self.pay(wish, BLOCKED);
            }
            self.outcomes[wish].reason = Some(if is_blocked {
                Reason::Blocked
            } else {
                Reason::Far
            });
        }
    }

    fn is_one_of(&self, piece: &Piece, ends: &[Item]) -> bool {
        piece.ends.iter().any(|end| ends.contains(end))
    }

    /// Draws lines that are not longer than `most`. With `is_wanted` only those to
    /// ends that somebody wants lines at.
    fn join_within(&mut self, wish: usize, most: Most, is_wanted: bool) {
        loop {
            let pieces = self.pieces[wish].len();
            let mut best: Option<(ground::Path, usize, usize)> = None;
            for from in 0..pieces {
                let found = self.line_from(wish, from, most, true, is_wanted);
                if let Some((path, to)) = found {
                    if best.as_ref().is_none_or(|(best, ..)| path.cost < best.cost) {
                        best = Some((path, from, to));
                    }
                }
            }
            let Some((path, from, to)) = best else {
                break;
            };
            // Long lines are fine, they only take room.
            self.outcomes[wish].cost += path.cost;
            self.outcomes[wish].lines += 1;
            let other = self.pieces[wish].remove(from.max(to));
            let index = from.min(to);
            let piece = &mut self.pieces[wish][index];
            piece.owners.extend(other.owners);
            for (spot, arms) in other.arms {
                let own = piece.arms.entry(spot).or_default();
                own.iter_mut()
                    .zip(arms)
                    .for_each(|(own, other)| *own |= other);
            }
            piece.ends.extend(other.ends);
            piece.groups.extend(other.groups);
            piece.is_named |= other.is_named;
            self.add_path(wish, index, &path.spots);
        }
    }

    /// The simplest line from a piece to one that comes after it in the list.
    fn line_from(
        &self,
        wish: usize,
        from: usize,
        most: Most,
        is_careful: bool,
        is_wanted: bool,
    ) -> Option<(ground::Path, usize)> {
        let pieces = &self.pieces[wish];
        let source = &pieces[from];
        let Wish { apart, lined, .. } = &self.wishes[wish];
        if self.is_one_of(source, apart) {
            return None;
        }
        let own_area = source.area()?;
        let longest = i64::from(most.steps) * GRID;
        let is_near = |piece: &Piece| {
            let area = piece.area();
            area.is_some_and(|area| area.gap(own_area) <= longest)
                && piece.groups.is_disjoint(&source.groups)
                && !self.is_one_of(piece, apart)
                && (!is_wanted || [piece, source].iter().any(|own| self.is_one_of(own, lined)))
        };
        let mut targets: HashMap<Spot, (usize, Arms)> = HashMap::new();
        let others = pieces.iter().enumerate().skip(from + 1);
        for (index, piece) in others.filter(|(_, piece)| is_near(piece)) {
            targets.extend(
                piece
                    .arms
                    .iter()
                    .map(|(spot, arms)| (*spot, (index, *arms))),
            );
        }
        let reach = Area::around(targets.keys().copied())?;
        let area = own_area.grown(longest);
        let area = area.shared(reach.with(own_area).grown(8 * GRID));
        let reached: BTreeSet<usize> = targets.values().map(|(index, _)| *index).collect();
        let reached = reached.into_iter().map(|index| &pieces[index]);
        let touched: Vec<&Piece> = reached.chain([source]).collect();
        let ground = self.ground(wish, &touched, area, is_careful, None)?;
        let near = self.near(wish, source, area, None);
        let ends = targets.iter().map(|(spot, (_, arms))| (*spot, Some(*arms)));
        let ends: Vec<Option<Arms>> = ground.spread(ends);
        let search = Search {
            ground: &ground,
            starts: &near.starts(source),
            most,
            toward: Some(reach),
        };
        let path = search.run(|here, trail| {
            let Some(arms) = &ends[here.index] else {
                return Reach::Nothing;
            };
            let side = here.way.map(|way| way.back() as usize);
            let is_open = side.is_some_and(|side| !arms[side]) && count(*arms) < 3;
            let has_room = count(*arms) != 2 || near.has_junction_room(here.spot);
            if !is_open || !has_room || !is_tidy(&trail()) {
                return Reach::Stop(None);
            }
            let is_straight = here.way.is_some_and(|way| arms[way as usize]);
            let cost = match count(*arms) {
                0 | 1 if is_straight => 0,
                0 | 1 => ground::SIDEWAYS,
                _ => ground::BRANCH,
            };
            Reach::Stop(Some(cost))
        })?;
        let last = path.spots.last()?;
        targets.get(last).map(|(piece, _)| (path.clone(), *piece))
    }

    /// Where a line of a net can go that starts and ends at some of its pieces.
    /// Without care only the parts of the net are in the way. `without` is looked at
    /// as if it was not there.
    fn ground(
        &self,
        wish: usize,
        touched: &[&Piece],
        area: Area,
        is_careful: bool,
        without: Option<Owner>,
    ) -> Option<Ground> {
        let area = self.limits.map_or(area, |limits| area.shared(limits));
        if area.width() < 0 || area.height() < 0 {
            return None;
        }
        let joints = touched.iter().flat_map(|piece| piece.arms.keys().copied());
        let joints: BTreeSet<Spot> = joints.collect();
        let mut ground = Ground::new(area, *joints.first()?);
        let owners = |piece: &Piece| piece.owners.clone();
        let of_net: BTreeSet<Owner> = self.pieces[wish].iter().flat_map(owners).collect();
        let touched: BTreeSet<Owner> = touched.iter().flat_map(|piece| owners(piece)).collect();
        for thing in &self.things {
            if without == Some(thing.owner) {
                continue;
            }
            if !is_careful && !of_net.contains(&thing.owner) {
                continue;
            }
            let is_own = touched.contains(&thing.owner);
            for (look, part) in &thing.parts {
                if !part.grown(3 * GRID).overlaps(area) {
                    continue;
                }
                if is_own && matches!(thing.owner, Owner::Wire(_)) {
                    ground.block_beside(*part);
                    continue;
                }
                // A step at the end of its own pin belongs to the pin, and one below
                // the text of its own label to the label.
                ground.block(look, *part, |step| {
                    let is_end = |spot| joints.contains(&spot) && thing.joints.contains(&spot);
                    let ends = [step.min, step.max];
                    if is_own && (ends.into_iter().any(is_end) || self.is_under(thing, step)) {
                        Tie::Joined
                    } else {
                        Tie::None
                    }
                });
            }
        }
        if is_careful {
            for reserve in self.reserves(wish) {
                ground.block(&Look::Line, reserve, |_| Tie::None);
            }
        }
        Some(ground)
    }

    /// Whether a line runs along the text of a label.
    fn is_under(&self, label: &Drawn, line: Area) -> bool {
        let Owner::Label(index) = label.owner else {
            return false;
        };
        let Label { at, way, .. } = self.sheet.labels[index];
        if way.is_horizontal() {
            line.height() == 0 && line.min.y == at.y
        } else {
            line.width() == 0 && line.min.x == at.x
        }
    }

    /// The room in front of the pins that belong to other nets.
    fn reserves(&self, wish: usize) -> impl Iterator<Item = Area> + '_ {
        let others = self.pieces.iter().enumerate();
        let others = others.filter(move |(other, _)| *other != wish);
        others.flat_map(|(_, pieces)| pieces.iter().filter_map(Piece::reserve))
    }

    /// Draws the lines between the points, and a junction where they join more
    /// than two others.
    fn add_path(&mut self, wish: usize, piece: usize, spots: &[Spot]) {
        for ends in spots.windows(2) {
            let index = self.sheet.wires.len();
            let id = self.id();
            let wire = Wire {
                id,
                ends: [ends[0], ends[1]],
                kind: WireKind::Wire,
            };
            self.things.push(wire.drawn(Owner::Wire(index)));
            self.sheet.wires.push(wire);
            let piece = &mut self.pieces[wish][piece];
            piece.owners.insert(Owner::Wire(index));
            piece.add_line(ends[0], ends[1]);
        }
        for spot in [spots.first(), spots.last()].into_iter().flatten() {
            let arms = self.pieces[wish][piece].arms.get(spot);
            if arms.is_some_and(|arms| count(*arms) > 2) {
                self.add_junction(wish, piece, *spot);
            }
        }
    }

    fn add_junction(&mut self, wish: usize, piece: usize, at: Spot) {
        if self.sheet.junctions.iter().any(|mark| mark.at == at) {
            return;
        }
        let index = self.sheet.junctions.len();
        let mark = Mark { id: self.id(), at };
        self.things.push(mark.drawn(Owner::Junction(index)));
        self.sheet.junctions.push(mark);
        let owners = &mut self.pieces[wish][piece].owners;
        owners.insert(Owner::Junction(index));
    }

    /// Puts the name of a net on its pieces: on all when there are several, and
    /// on one when the name has to be seen.
    fn name(&mut self, wish: usize) {
        let mut open = self.unnamed(wish);
        if let Sign::Sheet(shape) = self.wishes[wish].sign {
            // The label for the sheet above goes where it fits best.
            let kind = signs::Kind::Sheet(shape);
            let posts = (0..self.pieces[wish].len()).filter_map(|piece| {
                let post = self.post(wish, piece, &kind, None)?;
                Some((post.cost, piece, post))
            });
            let best = posts.min_by_key(|(cost, piece, _)| (*cost, *piece));
            if let Some((_, piece, post)) = best {
                self.outcomes[wish].signs += 1;
                self.add_post(wish, piece, post);
                open = self.unnamed(wish);
            } else {
                self.outcomes[wish].is_cut_off = true;
                self.pay(wish, MISSED);
            }
        }
        for piece in open {
            let kind = self.wishes[wish].sign.kind();
            match self.post(wish, piece, &kind, None) {
                Some(post) => {
                    self.outcomes[wish].signs += 1;
                    self.add_post(wish, piece, post);
                }
                None => self.miss(wish, piece),
            }
        }
    }

    /// Puts the symbols of sources where there is room for them.
    fn flag(&mut self, wish: usize) {
        for (end, symbol) in &self.wishes[wish].sources {
            let mut pieces = self.pieces[wish].iter();
            let piece = pieces.position(|piece| piece.ends.contains(end));
            let kind = signs::Kind::Supply(symbol);
            let post = piece.and_then(|piece| Some((piece, self.post(wish, piece, &kind, None)?)));
            match post {
                Some((piece, post)) => self.add_post(wish, piece, post),
                None => {
                    self.outcomes[wish].without_flag.push(*end);
                    self.pay(wish, BLOCKED);
                }
            }
        }
    }

    fn miss(&mut self, wish: usize, piece: usize) {
        let ends = self.pieces[wish].get(piece).map(|piece| piece.ends.clone());
        self.outcomes[wish].missed.extend(ends.unwrap_or_default());
        self.pay(wish, MISSED);
    }

    /// Says for the ends without room what is in the way: each thing without which
    /// there would be room, or otherwise what is nearest.
    fn explain(&mut self) {
        const MOST_NAMED: usize = 3;
        const FAR: i64 = 16 * GRID;
        for wish in 0..self.wishes.len() {
            let pieces = self.pieces[wish].iter().enumerate();
            let missed = &self.outcomes[wish].missed;
            let missed = pieces.filter(|(_, piece)| self.is_one_of(piece, missed));
            let mut near: Vec<Owner> = Vec::new();
            for (index, piece) in missed {
                let Some(area) = piece.area() else { continue };
                let things = self.things.iter().filter_map(|thing| {
                    let gap = thing.area()?.gap(area);
                    let is_own_line = matches!(thing.owner, Owner::Wire(_))
                        && piece.owners.contains(&thing.owner);
                    (gap <= FAR && !is_own_line).then_some((gap, thing.owner))
                });
                let mut things: Vec<(i64, Owner)> = things.collect();
                things.sort();
                let kind = self.wishes[wish].sign.kind();
                let frees = |owner: &Owner| self.post(wish, index, &kind, Some(*owner)).is_some();
                let owners = || things.iter().map(|(_, owner)| *owner);
                let alone: Vec<Owner> = owners().filter(frees).collect();
                if alone.is_empty() {
                    let others = owners().filter(|owner| !piece.owners.contains(owner));
                    near.extend(others.take(MOST_NAMED));
                } else {
                    near.extend(alone);
                }
            }
            let mut names: Vec<String> = Vec::new();
            for owner in near {
                let name = match owner {
                    Owner::Wire(index) => self.name_of_line(index),
                    _ => self.sheet.name_of(owner, self.path),
                };
                if !names.contains(&name) && names.len() < MOST_NAMED {
                    names.push(name);
                }
            }
            self.outcomes[wish].near = names;
        }
    }

    /// A line by a label or a pin on it.
    fn name_of_line(&self, wire: usize) -> String {
        let clusters = clusters(&self.sheet, self.path);
        let own = clusters.iter().find(|own| own.contains(&Item::Wire(wire)));
        let items = || own.into_iter().flatten();
        let label = items().find_map(|item| match item {
            Item::Label(index) => Some(format!(
                "the line {}",
                shown(&self.sheet.labels[*index].text)
            )),
            _ => None,
        });
        let pin = || {
            items().find_map(|item| {
                let Item::Pin(index, pin) = item else {
                    return None;
                };
                let symbol = &self.sheet.symbols[*index];
                let number = &symbol.lib.pins[*pin].number;
                let is_part = symbol.lib.power.is_none();
                is_part.then(|| format!("the line at {}.{number}", symbol.reference(self.path)))
            })
        };
        label.or_else(pin).unwrap_or_else(|| "a line".to_string())
    }

    /// The pieces that need the name of the net. Of pieces that are connected
    /// already, one is enough.
    fn unnamed(&self, wish: usize) -> Vec<usize> {
        // The parts of the wish that belong together, whether one has the name,
        // and the first piece.
        type Part = (BTreeSet<usize>, bool, usize);
        let mut parts: Vec<Part> = Vec::new();
        for (index, piece) in self.pieces[wish].iter().enumerate() {
            let mut groups = piece.groups.iter();
            let is_named =
                piece.is_named || groups.any(|group| self.wishes[wish].parts[*group].is_named);
            let mut own = (piece.groups.clone(), is_named, index);
            let (same, others): (Vec<Part>, Vec<Part>) = parts
                .into_iter()
                .partition(|(groups, ..)| !groups.is_disjoint(&piece.groups));
            for (groups, is_named, first) in same {
                own.0.extend(groups);
                own.1 |= is_named;
                own.2 = own.2.min(first);
            }
            parts = others;
            parts.push(own);
        }
        if parts.len() < 2 && !self.wishes[wish].is_shown {
            return Vec::new();
        }
        parts.retain(|(_, is_named, _)| !is_named);
        let mut open: Vec<usize> = parts.into_iter().map(|(.., first)| first).collect();
        let pieces = self.pieces[wish].iter().enumerate();
        let bare = pieces.filter(|(_, piece)| {
            let mut ends = piece.ends.iter();
            let is_loose = ends.any(|end| self.wishes[wish].loose.contains(end));
            is_loose && piece.way_out().is_some()
        });
        open.extend(bare.map(|(index, _)| index));
        open.sort_unstable();
        open.dedup();
        open
    }

    fn add_post(&mut self, wish: usize, piece: usize, post: Post) {
        self.pay(wish, post.cost);
        self.add_path(wish, piece, &post.path);
        let at = post.path.last().copied().unwrap_or_default();
        let id = self.id();
        let owner = match post.sign {
            signs::Sign::Label(label) => {
                let index = self.sheet.labels.len();
                let label = Label { id, ..label };
                self.things.push(label.drawn(Owner::Label(index)));
                self.sheet.labels.push(label);
                Owner::Label(index)
            }
            signs::Sign::Symbol(symbol) => {
                let index = self.sheet.symbols.len();
                let symbol = Symbol { id, ..*symbol };
                self.things.extend(symbol.drawn(index, ""));
                let out = symbol.pins().next().map(|pin| pin.out);
                self.sheet.symbols.push(symbol);
                if let Some(out) = out {
                    let arms = self.pieces[wish][piece].arms.entry(at).or_default();
                    arms[out.back() as usize] = true;
                    if count(*arms) > 2 {
                        self.add_junction(wish, piece, at);
                    }
                }
                Owner::Symbol(index)
            }
        };
        let piece = &mut self.pieces[wish][piece];
        piece.owners.insert(owner);
        piece.is_named = true;
    }
}

#[cfg(test)]
pub(super) mod tests;

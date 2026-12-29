//! Another symbol for a part that is there already, or the new state of its
//! symbol.

use std::sync::Arc;

use super::super::LibSymbol;
use super::edit::Crowd;
use super::*;

/// What tells which pin of the new symbol stands for one of the old. Pins that
/// find no other this way are tried the other way.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PinMatch {
    #[default]
    Number,
    Name,
}

/// What became of the pins of a part with another symbol.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Exchanged {
    /// The numbers of pins that the new symbol does not have, each with the net
    /// that it was on.
    pub gone: Vec<(String, Option<String>)>,
    /// The numbers of pins that the old one did not have.
    pub new: Vec<String>,
    /// Pins with another name: the number now, and both names.
    pub renamed: Vec<(String, String, String)>,
    /// Pins with another number, before and now.
    pub renumbered: Vec<(String, String)>,
    /// Pins of another type: the number now, and both types.
    pub retyped: Vec<(String, PinKind, PinKind)>,
    /// Whether anything of it is new.
    pub is_changed: bool,
}

impl Plan {
    /// Gives a part another symbol, on all of its units. It keeps its id, its place,
    /// and its fields, and its pins keep their nets. Lines at pins that are where
    /// they were stay. When the symbol is too near to something and `force` is not
    /// set, nothing changes, and the answer is what is in the way.
    pub fn exchange(
        &mut self,
        reference: &str,
        lib: &Arc<LibSymbol>,
        by: PinMatch,
        force: bool,
    ) -> Fallible<Result<Exchanged, Vec<Crowd>>> {
        let mut units: Vec<(Place, Symbol)> = Vec::new();
        for found in self.part(reference)? {
            let count = lib.units();
            let mut used = found.symbol.uses.iter().map(|used| used.unit);
            if let Some(unit) = used.find(|unit| *unit > count) {
                refuse!(
                    "unit {unit} of {reference} is placed, and {} has only {count}. Delete that unit first",
                    lib.id
                )
            }
            if units.iter().all(|(_, own)| own.id != found.symbol.id) {
                units.push((found.place, found.symbol.clone()));
            }
        }
        let mut next = self.clone();
        let mut answer = Exchanged::default();
        let mut crowd = Vec::new();
        for (place, old) in &units {
            crowd.extend(next.exchange_unit(*place, old, lib, by, &mut answer)?);
        }
        if !crowd.is_empty() && !force {
            return Ok(Err(crowd));
        }
        *self = next;
        Ok(Ok(answer))
    }

    fn exchange_unit(
        &mut self,
        place: Place,
        old: &Symbol,
        lib: &Arc<LibSymbol>,
        by: PinMatch,
        answer: &mut Exchanged,
    ) -> Fallible<Vec<Crowd>> {
        let id = old.id.as_str();
        let first = self.first_page(self.sheet_of(place));
        if old.lib_id == lib.id && old.lib.is_like(lib) {
            return Ok(Vec::new());
        }
        answer.is_changed = true;
        let unit = old.unit_on(self.path(first));
        let is_here = |pin: &LibPin| pin.portion.is_in(unit, old.style);
        let mut pairs = pairs(&old.lib, lib, by);
        let lib = &with_uses(&old.lib, lib, &pairs);
        pairs.retain(|from, to| is_here(&old.lib.pins[*from]) && is_here(&lib.pins[*to]));

        let was = old
            .lib
            .pins
            .iter()
            .enumerate()
            .filter(|(_, pin)| is_here(pin));
        let stays = |from: usize| {
            let (was, is) = (&old.lib.pins[from], &lib.pins[*pairs.get(&from)?]);
            ((was.at, was.out) == (is.at, is.out)).then(|| old.place(was.at))
        };
        let joined: BTreeSet<Spot> = was.clone().filter_map(|(from, _)| stays(from)).collect();
        let mut cut = Vec::new();
        for (from, pin) in was {
            if stays(from).is_none() && !joined.contains(&old.place(pin.at)) {
                cut.push(from);
            }
            let Some(to) = pairs.get(&from) else {
                let net = self.net_of(&End::of(first, id, from));
                let net = net.filter(|net| self.is_used(*net));
                let net = net.map(|net| self.net_name(net));
                answer.gone.push((pin.number.clone(), net));
                continue;
            };
            let is = &lib.pins[*to];
            if is.shown_name() != pin.shown_name() {
                let names = [pin, is].map(|pin| shown(pin.shown_name()));
                let [was, is_now] = names;
                answer.renamed.push((is.number.clone(), was, is_now));
            }
            if is.number != pin.number {
                let numbers = (pin.number.clone(), is.number.clone());
                answer.renumbered.push(numbers);
            }
            if is.kind != pin.kind {
                let own = (is.number.clone(), pin.kind, is.kind);
                answer.retyped.push(own);
            }
        }
        let known: BTreeSet<usize> = pairs.values().copied().collect();
        let new = lib.pins.iter().enumerate();
        let new = new.filter(|(to, pin)| is_here(pin) && !known.contains(to));
        let new: Vec<String> = new.map(|(_, pin)| pin.number.clone()).collect();
        let looks_the_same = cut.is_empty()
            && new.is_empty()
            && old.lib.body(unit, old.style) == lib.body(unit, old.style);
        answer.new.extend(new);

        let near = self.crowd(old, place, &joined);
        let Some(lifted) = self.lift(place, id, &cut) else {
            refuse!("the symbol {} is gone", old.lib_id)
        };
        self.rename_pins(id, &pairs, &cut);
        let mut symbol = Symbol {
            lib_id: lib.id.clone(),
            lib: Arc::clone(lib),
            ..old.clone()
        };
        symbol.follow(&old.lib);
        let symbols = &mut self.content_mut(place).symbols;
        symbols.insert(lifted.index, symbol.clone());
        self.add_pins(&symbol, place);
        for (from, flag) in lifted.flags {
            if let Some(to) = pairs.get(&from) {
                self.keep_source(End::of(first, id, *to), &flag);
            }
        }
        if !looks_the_same {
            self.fresh.insert(id.to_string());
        }
        self.check_pins(&symbol, place, &joined)?;
        // What stood as near to the old symbol is not in the way of the new one.
        let mut crowd = self.crowd(&symbol, place, &joined);
        crowd.retain(|own| {
            let mut near = near.iter();
            !near.any(|was| was.what == own.what && was.gap <= own.gap)
        });
        Ok(crowd)
    }

    /// Tells the nets which pins stand for those of a symbol now. The nets of pins
    /// whose lines are cut are drawn anew.
    fn rename_pins(&mut self, id: &str, pairs: &BTreeMap<usize, usize>, cut: &[usize]) {
        let is_its = |end: &End| end.owner == id && !end.is_port;
        let renamed = |end: &End| {
            Some(End {
                pin: *pairs.get(&end.pin)?,
                ..end.clone()
            })
        };
        for net in &mut self.nets {
            let own: Vec<End> = net.ends.extract_if(.., |end| is_its(end)).collect();
            net.is_touched |= own.iter().any(|end| cut.contains(&end.pin));
            net.ends.extend(own.iter().filter_map(renamed));
        }
        let own: Vec<(End, usize)> = self.net_of.extract_if(|end, _| is_its(end)).collect();
        let own = own
            .iter()
            .filter_map(|(end, net)| Some((renamed(end)?, *net)));
        self.net_of.extend(own);
        for ends in [&mut self.open, &mut self.sources] {
            let own: Vec<End> = ends.extract_if(.., |end| is_its(end)).collect();
            ends.extend(own.iter().filter_map(renamed));
        }
        let own = self.styles.extract_if(.., |end, _| is_its(end));
        let own: Vec<(End, LineStyle)> = own.collect();
        let own = own
            .iter()
            .filter_map(|(end, style)| Some((renamed(end)?, *style)));
        self.styles.extend(own);
    }
}

impl Symbol {
    /// Fields that were as the old library symbol has them become like those of the
    /// new one. What somebody wrote stays.
    fn follow(&mut self, old: &LibSymbol) {
        let lib = Arc::clone(&self.lib);
        let fields = lib.fields.iter();
        let fields = fields.filter(|own| own.name != "Reference" && !own.name.starts_with("ki_"));
        for own in fields {
            let is_there = self.fields.iter().any(|field| field.name == own.name);
            if !is_there {
                let at = self.at + self.turn.apply(own.at);
                self.fields.push(super::super::Field { at, ..own.clone() });
                continue;
            }
            if self.field(&own.name) == old.field(&own.name) {
                self.set(&own.name, &own.value);
            }
        }
    }
}

/// The new symbol with its pins set to the uses that somebody chose for the old.
fn with_uses(
    old: &LibSymbol,
    new: &Arc<LibSymbol>,
    pairs: &BTreeMap<usize, usize>,
) -> Arc<LibSymbol> {
    let mut own = Arc::clone(new);
    for (from, to) in pairs {
        if let Some(name) = old.pins[*from].other_use() {
            Arc::make_mut(&mut own).pins[*to].use_as(name);
        }
    }
    own
}

/// The pin of the new symbol for each of the old, by their places in the lists.
fn pairs(old: &LibSymbol, new: &LibSymbol, by: PinMatch) -> BTreeMap<usize, usize> {
    let same_number = |one: &LibPin, other: &LibPin| one.number == other.number;
    let shares_number = |one: &LibPin, other: &LibPin| {
        let others = other.numbers();
        one.numbers().iter().any(|number| others.contains(number))
    };
    let same_name = |one: &LibPin, other: &LibPin| {
        !one.shown_name().is_empty() && one.shown_name() == other.shown_name()
    };
    type Same<'a> = &'a dyn Fn(&LibPin, &LibPin) -> bool;
    let rules: [Same; 3] = match by {
        PinMatch::Number => [&same_number, &shares_number, &same_name],
        PinMatch::Name => [&same_name, &same_number, &shares_number],
    };
    let mut found: BTreeMap<usize, usize> = BTreeMap::new();
    let mut taken: BTreeSet<usize> = BTreeSet::new();
    for is_same in rules {
        for (from, one) in old.pins.iter().enumerate() {
            if found.contains_key(&from) {
                continue;
            }
            let mut others = new.pins.iter().enumerate();
            let other = others.find(|(to, other)| !taken.contains(to) && is_same(one, other));
            if let Some((to, _)) = other {
                found.insert(from, to);
                taken.insert(to);
            }
        }
    }
    found
}

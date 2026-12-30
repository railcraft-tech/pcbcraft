//! Parts, groups, and sheets of a plan.

use std::sync::Arc;

use super::super::drawn::{drawn, Owner};
use super::super::font::{Align, Style};
use super::super::place::{units, Turn};
use super::super::rules::{clash, Tie, TEXT_GAP};
use super::super::{paper_names, paper_size, Area, LibSymbol, Note, Page, Stamp, Use};
use super::*;
use crate::variant::{Variant, Variation, SAME_IN_VARIANTS};

/// A symbol that is going to be placed.
#[derive(Debug, Clone, PartialEq)]
pub struct NewSymbol {
    pub lib: Arc<LibSymbol>,
    /// `R7`, or `R?` for the next number.
    pub reference: String,
    pub at: Spot,
    pub turn: Turn,
    pub unit: u32,
    /// Value, footprint, and the rest, by their names.
    pub fields: Vec<(String, String)>,
    pub marks: Marks,
}

/// What becomes of a part when the board is made. What is left out stays as it
/// is, and for a new part as the library has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Marks {
    /// Do not fit it.
    pub dnp: Option<bool>,
    pub in_bom: Option<bool>,
    pub in_pos: Option<bool>,
}

impl Marks {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    fn put_on(self, symbol: &mut Symbol) {
        symbol.dnp = self.dnp.unwrap_or(symbol.dnp);
        symbol.in_bom = self.in_bom.unwrap_or(symbol.in_bom);
        symbol.in_pos = self.in_pos.unwrap_or(symbol.in_pos);
    }
}

/// Where a part goes. What is left out stays as it is.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Moving {
    pub at: Option<Spot>,
    pub turn: Option<Turn>,
    pub place: Option<Place>,
}

/// Something that a part stands too near to.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Crowd {
    /// `U1`, `a line`.
    pub what: String,
    pub gap: i64,
    pub needed: i64,
}

/// A symbol that was taken off its sheet.
pub(super) struct Lifted {
    /// Where it was among the symbols.
    pub index: usize,
    pub symbol: Symbol,
    /// The symbols that said at one of its pins that power comes in there. They
    /// went with the lines.
    pub flags: Vec<(usize, Symbol)>,
}

impl Plan {
    /// A new sheet below a page. `at` is the corner of its box. Returns its page.
    pub fn add_sheet(
        &mut self,
        above: usize,
        name: &str,
        file: &str,
        title: &str,
        at: Option<Spot>,
    ) -> Fallible<usize> {
        let parent = &self.schematic.pages[above];
        if self.pages_of(parent.sheet).nth(1).is_some() {
            refuse!(
                "{} is shown on several pages, so it gets no new sheets",
                self.schematic.sheets[parent.sheet].file
            )
        }
        if name.is_empty() || name.contains('/') {
            refuse!("'{name}' is not a name for a sheet")
        }
        let page_name = format!("{}{name}/", parent.name);
        let mut pages = self.schematic.pages.iter();
        if pages.any(|page| page.name.eq_ignore_ascii_case(&page_name)) {
            refuse!("there is a sheet {page_name} already")
        }
        let mut sheets = self.schematic.sheets.iter();
        if sheets.any(|sheet| sheet.file.eq_ignore_ascii_case(file)) {
            refuse!("{file} is the file of another sheet. Give this one another file")
        }
        let path = parent.path.clone();
        let numbers = self.schematic.pages.iter();
        let numbers = numbers.filter_map(|page| page.number.parse::<u32>().ok());
        let number = numbers.max().unwrap_or(self.schematic.pages.len() as u32) + 1;
        let id = self.new_id("sheet");
        let sheet = Sheet {
            file: file.to_string(),
            id: self.new_id("file"),
            title: title.to_string(),
            ..Sheet::default()
        };
        self.schematic.sheets.push(sheet);
        self.schematic.pages.push(Page {
            path: format!("{path}/{id}"),
            name: page_name,
            number: number.to_string(),
            sheet: self.schematic.sheets.len() - 1,
            parent: Some((above, id)),
        });
        let page = self.schematic.pages.len() - 1;
        self.boxes.insert(page, at);
        Ok(page)
    }

    /// A new group on a page. `at` is the corner of its frame.
    pub fn add_group(
        &mut self,
        page: usize,
        name: &str,
        title: &str,
        at: Option<Spot>,
    ) -> Fallible<usize> {
        if self.groups.iter().any(|group| group.name == name) {
            refuse!("there is a group '{name}' already")
        }
        if name.trim().is_empty() {
            refuse!("a group needs a name")
        }
        self.groups.push(PlannedGroup {
            name: name.to_string(),
            title: title.to_string(),
            page: self.first_page(self.schematic.pages[page].sheet),
            at,
            content: Sheet::default(),
            framed: None,
            is_cleared: false,
        });
        Ok(self.groups.len() - 1)
    }

    /// Gives a sheet a paper such as `A3` or `A4 portrait`. A new sheet otherwise
    /// gets the smallest one that has room.
    pub fn set_paper(&mut self, page: usize, paper: &str) -> Fallible<()> {
        let name = paper.strip_suffix(" portrait");
        let Some(size) = paper_size(name.unwrap_or(paper), name.is_some()) else {
            refuse!("{}", unknown("paper", paper, &paper_names()))
        };
        let sheet = self.schematic.pages[page].sheet;
        self.schematic.sheets[sheet].paper = size;
        self.papers.insert(sheet);
        Ok(())
    }

    /// Gives a sheet the title in its title block.
    pub fn set_title(&mut self, page: usize, title: &str) {
        let sheet = self.schematic.pages[page].sheet;
        self.schematic.sheets[sheet].title = title.to_string();
    }

    /// Changes what the title block of a sheet says beside the title.
    pub fn set_stamp(&mut self, page: usize, change: impl FnOnce(&mut Stamp)) {
        let sheet = self.schematic.pages[page].sheet;
        change(&mut self.schematic.sheets[sheet].stamp);
    }

    /// Says in one line what a sheet is for, below its box.
    pub fn describe(&mut self, page: usize, text: &str) -> Fallible<()> {
        const LONGEST: usize = 60;
        if text.contains('\n') || text.chars().count() > LONGEST {
            refuse!("the description of a sheet is one line of at most {LONGEST} characters")
        }
        if self.boxes.contains_key(&page) {
            self.descriptions.insert(page, text.to_string());
        } else {
            let (_, place, index) = self.box_of(page)?;
            self.content_mut(place).boxes[index].describe(text);
        }
        Ok(())
    }

    /// Puts the corner of the frame of a group somewhere else. What is in the
    /// group goes with it.
    pub fn move_group(&mut self, group: usize, at: Spot) {
        self.groups[group].at = Some(at);
    }

    /// The reference with the next number, `R8` for `R?`.
    fn numbered(&self, reference: &str, taken: &[String]) -> String {
        let Some(prefix) = reference.strip_suffix('?') else {
            return reference.to_string();
        };
        let own = self
            .symbols()
            .map(|found| found.symbol.reference(self.path(found.page)));
        let own = own.chain(taken.iter().map(String::as_str));
        let numbers = own.filter_map(|name| name.strip_prefix(prefix)?.parse::<u32>().ok());
        format!("{prefix}{}", numbers.max().unwrap_or(0) + 1)
    }

    /// Places a symbol. When it is too near to something and `force` is not set,
    /// it is not placed, and the answer is what is in the way.
    pub fn place(
        &mut self,
        new: NewSymbol,
        place: Place,
        force: bool,
    ) -> Fallible<Result<String, Vec<Crowd>>> {
        let reference = self.numbered(&new.reference, &[]);
        let (prefix, number) = split_reference(&reference);
        if number.is_none() || prefix.is_empty() || prefix.contains([' ', '.']) {
            refuse!(
                "'{}' is not a reference. Write R7, or R? for the next number",
                new.reference
            )
        }
        let units = new.lib.units();
        if new.unit == 0 || new.unit > units {
            refuse!("{} has the units 1 to {units}", new.lib.id)
        }
        let placed = self.part(&reference).unwrap_or_default();
        for other in &placed {
            let unit = other.symbol.unit_on(self.path(other.page));
            if other.symbol.lib_id != new.lib.id || unit == new.unit {
                refuse!(
                    "there is a {reference} already, {} on {}",
                    other.symbol.lib_id,
                    self.schematic.pages[other.page].name
                )
            }
        }
        // On a sheet that is used several times, a part has another reference on
        // each page, and all of its units have the same.
        let known = |page: usize| {
            let mut uses = placed.iter().flat_map(|own| &own.symbol.uses);
            let own = uses.find(|own| own.path == self.path(page))?;
            Some(own.clone())
        };
        let mut uses: Vec<Use> = Vec::new();
        let mut taken = vec![reference.clone()];
        for page in self.pages_of(self.sheet_of(place)) {
            let own = known(page).unwrap_or_else(|| {
                let own = if uses.is_empty() {
                    reference.clone()
                } else {
                    self.numbered(&format!("{prefix}?"), &taken)
                };
                Use::new(self.path(page), &own, new.unit)
            });
            taken.push(own.reference.clone());
            uses.push(Use {
                unit: new.unit,
                ..own
            });
        }
        let id = self.new_id("part");
        let mut symbol = Symbol {
            uses,
            ..Symbol::new(id.clone(), new.lib, new.at, new.turn, new.unit)
        };
        new.marks.put_on(&mut symbol);
        let first = symbol.uses.first().map(|own| own.reference.clone());
        symbol.set("Reference", first.as_deref().unwrap_or(&reference));
        for (name, value) in &new.fields {
            symbol.set(name, value);
        }
        symbol.tidy_variants();
        self.check_pins(&symbol, place, &BTreeSet::new())?;
        let crowd = self.crowd(&symbol, place, &BTreeSet::new());
        if !crowd.is_empty() && !force {
            return Ok(Err(crowd));
        }
        self.add_pins(&symbol, place);
        self.fresh.insert(id.clone());
        self.content_mut(place).symbols.push(symbol);
        Ok(Ok(id))
    }

    /// Gives the pins of a symbol nets, those that have none yet. Pins that the part
    /// connects itself are on one.
    pub(super) fn add_pins(&mut self, symbol: &Symbol, place: Place) {
        for page in self.pages_of(self.sheet_of(place)).collect::<Vec<_>>() {
            for (pins, name) in inner_nets(symbol, self.path(page)) {
                let ends = pins.iter().map(|pin| End::of(page, &symbol.id, *pin));
                let ends: Vec<End> = ends.collect();
                let new = ends.iter().filter(|end| !self.net_of.contains_key(end));
                let new: BTreeSet<End> = new.cloned().collect();
                if new.is_empty() {
                    continue;
                }
                let is_all = new.len() == ends.len();
                let mut net = self.add_net(PlannedNet {
                    ends: new,
                    ..PlannedNet::default()
                });
                if !is_all {
                    net = self.join(&ends, None);
                }
                let Some(name) = name.map(|name| escaped(&name)) else {
                    continue;
                };
                if self.nets[net].is_called(&name) {
                    continue;
                }
                let mut others = self.nets.iter();
                if let Some(known) = others.position(|net| net.is_called(&name)) {
                    self.join(&ends, Some(known));
                } else {
                    let own = &mut self.nets[net];
                    match own.global {
                        Some(_) => drop(own.more_names.insert(name)),
                        None => own.global = Some((name, GlobalSign::of(symbol))),
                    }
                }
            }
        }
    }

    /// A pin that lies on something else would be connected to it. `joined` are
    /// pins that are connected where they are.
    pub(super) fn check_pins(
        &self,
        symbol: &Symbol,
        place: Place,
        joined: &BTreeSet<Spot>,
    ) -> Fallible<()> {
        let path = self.path(self.first_page(self.sheet_of(place)));
        let own = symbol.reference(path);
        // The places in the old groups of a sheet are those of the sheet.
        let groups = self.old_groups(place);
        let groups = groups.map(|(group, _)| &group.content);
        let contents: Vec<&Sheet> = std::iter::once(self.content(place)).chain(groups).collect();
        let pins = symbol.pins_of(symbol.unit_on(path));
        for pin in pins.filter(|pin| !joined.contains(&pin.at)) {
            let number = &pin.pin.number;
            let others = contents.iter().flat_map(|content| &content.symbols);
            for other in others.filter(|other| other.id != symbol.id) {
                let mut pins = other.pins_of(other.unit_on(path));
                if let Some(hit) = pins.find(|other| other.at == pin.at) {
                    refuse!(
                        "pin {number} of {own} would lie on pin {} of {}. Leave room for a line between them",
                        hit.pin.number,
                        other.reference(path)
                    )
                }
            }
            let is_on = |content: &&Sheet| {
                let mut wires = content.wires.iter();
                let mut labels = content.labels.iter();
                let mut ports = content.boxes.iter().flat_map(|own| &own.pins);
                wires.any(|wire| {
                    Area::between(wire.ends[0], wire.ends[1]).touches(pin.at)
                        && (wire.ends.contains(&pin.at) || wire.passes(pin.at))
                }) || labels.any(|label| label.at == pin.at)
                    || ports.any(|port| port.at == pin.at)
            };
            if contents.iter().any(is_on) {
                refuse!("pin {number} of {own} would lie on a line. Place it beside the line, and connect it")
            }
        }
        Ok(())
    }

    /// The groups that are on a sheet already, with their frames. A group has
    /// none in it.
    fn old_groups(&self, place: Place) -> impl Iterator<Item = (&PlannedGroup, Area)> {
        let groups = self
            .groups
            .iter()
            .filter(move |group| place == Place::Sheet(self.schematic.pages[group.page].sheet));
        groups.filter_map(|group| Some((group, group.framed.as_ref()?.frame.area)))
    }

    /// What a symbol would stand too near to. What is connected to its pins at
    /// `joined` may be there.
    pub(super) fn crowd(
        &self,
        symbol: &Symbol,
        place: Place,
        joined: &BTreeSet<Spot>,
    ) -> Vec<Crowd> {
        let content = self.content(place);
        let path = self.path(self.first_page(self.sheet_of(place)));
        let own = symbol.drawn_body(usize::MAX, path);
        let is_own = |index: usize| content.symbols[index].id == symbol.id;
        let is_free = |index: usize| self.fresh.contains(&content.symbols[index].id);
        let mut found = Vec::new();
        for thing in drawn(content, path) {
            let counts = match thing.owner {
                Owner::Symbol(index) => !is_own(index),
                // Texts of new parts give way.
                Owner::Field(index, _) => !is_own(index) && !is_free(index),
                _ => !thing.joints.iter().any(|spot| joined.contains(spot)),
            };
            if let Some(flaw) = counts.then(|| clash(&own, &thing, Tie::None)).flatten() {
                found.push(Crowd {
                    what: content.name_of(thing.owner, path),
                    gap: flaw.gap,
                    needed: flaw.needed,
                });
            }
        }
        let areas = own.parts.iter().map(|(_, area)| *area);
        let area = areas.reduce(Area::with);
        for (group, frame) in self.old_groups(place) {
            if let Some(area) = area.filter(|area| area.gap(frame) < TEXT_GAP) {
                found.push(Crowd {
                    what: format!("the group {}", group.name),
                    gap: area.gap(frame),
                    needed: TEXT_GAP,
                });
            }
        }
        found
    }

    /// The one symbol that a reference and a unit mean.
    pub fn unit(&self, reference: &str, unit: Option<u32>) -> Fallible<Found<'_>> {
        let found = self.part(reference)?;
        let unit_of = |found: &Found| found.symbol.unit_on(self.path(found.page));
        let mut own = found
            .iter()
            .filter(|found| unit.is_none_or(|unit| unit_of(found) == unit));
        match (own.next(), own.next()) {
            (Some(one), None) => Ok(*one),
            (None, _) => refuse!("unit {} of {reference} is not placed", unit.unwrap_or(1)),
            _ => {
                let units: Vec<String> = found
                    .iter()
                    .map(|found| unit_of(found).to_string())
                    .collect();
                refuse!(
                    "{reference} has several units: {}. Say which with unit",
                    units.join(", ")
                )
            }
        }
    }

    /// Moves a part. Its connections are kept and drawn anew.
    pub fn move_part(
        &mut self,
        reference: &str,
        unit: Option<u32>,
        to: Moving,
        force: bool,
    ) -> Fallible<Result<String, Vec<Crowd>>> {
        let found = self.unit(reference, unit)?;
        let (from, page) = (found.place, found.page);
        let place = to.place.unwrap_or(from);
        let (old, new) = (self.sheet_of(from), self.sheet_of(place));
        for sheet in [old, new] {
            if old != new && self.pages_of(sheet).nth(1).is_some() {
                refuse!(
                    "{} is shown on several pages, so parts cannot go to or from it",
                    self.schematic.sheets[sheet].file
                )
            }
        }
        let at = to.at.unwrap_or(found.symbol.at);
        let turn = to.turn.unwrap_or(found.symbol.turn);
        let stays_as_it_is = turn == found.symbol.turn && place == from;
        let mut symbol = if stays_as_it_is {
            found.symbol.moved(at - found.symbol.at)
        } else {
            found.symbol.turned(at, turn)
        };
        let id = symbol.id.clone();
        self.check_pins(&symbol, place, &BTreeSet::new())?;
        let crowd = self.crowd(&symbol, place, &BTreeSet::new());
        if !crowd.is_empty() && !force {
            return Ok(Err(crowd));
        }
        let new_page = self.first_page(new);
        if old != new {
            let path = self.path(new_page).to_string();
            for used in &mut symbol.uses {
                used.path.clone_from(&path);
            }
        }
        let pins: Vec<usize> = (0..symbol.lib.pins.len()).collect();
        let flags = self.lift(from, &id, &pins).map(|lifted| lifted.flags);
        let first = self.first_page(old);
        for (pin, flag) in flags.into_iter().flatten() {
            self.keep_source(End::of(first, &id, pin), &flag);
        }
        if !stays_as_it_is {
            self.fresh.insert(id.clone());
        }
        self.content_mut(place).symbols.push(symbol);
        if old != new {
            self.change_page(&id, page, new_page);
        }
        for net in &mut self.nets {
            net.is_touched |= net.ends.iter().any(|end| end.owner == id);
        }
        Ok(Ok(id))
    }

    /// Takes a symbol off its sheet, and the lines at these pins with it.
    pub(super) fn lift(&mut self, place: Place, id: &str, pins: &[usize]) -> Option<Lifted> {
        let path = self.path(self.first_page(self.sheet_of(place))).to_string();
        let content = self.content_mut(place);
        let index = content.symbols.iter().position(|own| own.id == id)?;
        let symbol = content.symbols.remove(index);
        let unit = symbol.unit_on(&path);
        let mut supplies = Vec::new();
        for index in pins {
            let pin = &symbol.lib.pins[*index];
            if pin.portion.is_in(unit, symbol.style) {
                let cut = content.cut(symbol.place(pin.at), &path).supplies;
                supplies.extend(cut.into_iter().map(|supply| (*index, supply)));
            }
        }
        let index = index.min(content.symbols.len());
        for (_, supply) in &supplies {
            self.forget(&supply.id);
        }
        let is_flag = |supply: &Symbol| {
            let mut pins = supply.lib.pins.iter();
            pins.any(|pin| pin.kind == PinKind::PowerOut)
        };
        supplies.retain(|(_, supply)| is_flag(supply));
        Some(Lifted {
            index,
            symbol,
            flags: supplies,
        })
    }

    /// Takes the pins of a symbol that is gone off their nets.
    pub(super) fn forget(&mut self, id: &str) {
        let own = |end: &End| end.owner == id;
        for net in &mut self.nets {
            let count = net.ends.len();
            net.ends.retain(|end| !own(end));
            net.is_touched |= net.ends.len() != count;
        }
        self.net_of.retain(|end, _| !own(end));
        self.open.retain(|end| !own(end));
        self.sources.retain(|end| !own(end));
        self.styles.retain(|end, _| !own(end));
        self.fresh.remove(id);
    }

    /// Tells the nets that a symbol is on another page now.
    fn change_page(&mut self, id: &str, from: usize, to: usize) {
        let own = |end: &End| end.owner == id && end.page == from;
        let there = |end: &End| End {
            page: to,
            ..end.clone()
        };
        let nets = self.nets.iter_mut();
        for net in nets.filter(|net| net.ends.iter().any(own)) {
            net.ends = net
                .ends
                .iter()
                .map(|end| if own(end) { there(end) } else { end.clone() })
                .collect();
        }
        for ends in [&mut self.open, &mut self.sources] {
            let moved: Vec<End> = ends.iter().filter(|end| own(end)).cloned().collect();
            for end in moved {
                ends.remove(&end);
                ends.insert(there(&end));
            }
        }
        let moved = self.styles.extract_if(.., |end, _| own(end));
        let moved: Vec<(End, LineStyle)> = moved.collect();
        let moved = moved.iter().map(|(end, style)| (there(end), *style));
        self.styles.extend(moved);
        let moved: Vec<(End, usize)> = self.net_of.extract_if(|end, _| own(end)).collect();
        self.net_of
            .extend(moved.into_iter().map(|(end, net)| (there(&end), net)));
    }

    /// Takes a part away, with the lines that then lead nowhere.
    pub fn remove_part(&mut self, reference: &str, unit: Option<u32>) -> Fallible<()> {
        let found = self.unit(reference, unit)?;
        let (place, id) = (found.place, found.symbol.id.clone());
        let pins: Vec<usize> = (0..found.symbol.lib.pins.len()).collect();
        self.lift(place, &id, &pins);
        self.forget(&id);
        Ok(())
    }

    /// Changes fields of a part, on all of its units.
    pub fn set_fields(&mut self, reference: &str, fields: &[(String, String)]) -> Fallible<()> {
        self.change(reference, |symbol, _| {
            for (name, value) in fields {
                symbol.set(name, value);
            }
        })
    }

    /// Changes whether a part is fitted and in the files for it, all of its units.
    pub fn set_marks(&mut self, reference: &str, marks: Marks) -> Fallible<()> {
        self.change(reference, |symbol, _| marks.put_on(symbol))
    }

    /// A new variant, or one that is there already. Returns whether it is new.
    pub fn add_variant(&mut self, name: &str) -> Fallible<bool> {
        const USUAL: &str = "<Default>";
        if name.trim() != name || name.is_empty() || name.eq_ignore_ascii_case(USUAL) {
            refuse!("'{name}' is not a name for a variant")
        }
        let mut variants = self.schematic.variants.iter();
        let same = variants.find(|own| own.name.to_lowercase() == name.to_lowercase());
        match same {
            Some(own) if own.name == name => Ok(false),
            Some(own) => refuse!(
                "there is a variant '{}', and KiCad takes '{name}' for the same name",
                own.name
            ),
            None => {
                self.schematic.variants.push(Variant {
                    name: name.to_string(),
                    description: String::new(),
                });
                let unlisted = &mut self.schematic.unlisted_variants;
                unlisted.insert(name.to_string());
                Ok(true)
            }
        }
    }

    /// Changes what a part is in one variant, all of its units. The usual way and
    /// the other variants stay as they are.
    pub fn vary(
        &mut self,
        reference: &str,
        variant: &str,
        marks: Marks,
        fields: &[(String, String)],
    ) -> Fallible<()> {
        let known = self.schematic.variants.iter();
        let known: Vec<&str> = known.map(|own| own.name.as_str()).collect();
        if !known.contains(&variant) {
            refuse!(
                "{}. Make a new one with variant first",
                unknown("variant", variant, &known)
            )
        }
        let symbol = self.part(reference)?[0].symbol;
        for (name, _) in fields {
            if SAME_IN_VARIANTS.contains(&name.as_str()) {
                refuse!("all variants have the same board, so {name} is the same in each of them")
            }
            if !symbol.fields.iter().any(|field| field.name == *name) {
                refuse!(
                    "{reference} has no field {name}, and in a variant KiCad knows only the fields \
                     that a part has. Set it without variant first, it can be empty"
                )
            }
        }
        self.change(reference, |symbol, path| {
            let own = symbol.uses.iter_mut().find(|used| used.path == path);
            let Some(own) = own else {
                return;
            };
            let own = own.variants.entry(variant.to_string());
            let own = own.or_insert_with(|| Variation::new(variant));
            own.dnp = marks.dnp.or(own.dnp);
            own.in_bom = marks.in_bom.or(own.in_bom);
            own.in_pos = marks.in_pos.or(own.in_pos);
            own.fields.extend(fields.iter().cloned());
        })
    }

    /// Variants that KiCad would not find in the files: the project does not list
    /// them, and no part and no sheet is different in them, or not any more.
    pub fn unused_variants(&self) -> Vec<&str> {
        let is_used = |name: &str| {
            let mut uses = self.symbols().flat_map(|found| &found.symbol.uses);
            let mut boxes = self.schematic.sheets.iter().flat_map(|own| &own.boxes);
            uses.any(|used| used.variants.contains_key(name))
                || boxes.any(|own| own.variants.values().any(|own| own.contains_key(name)))
        };
        let names = self.schematic.unlisted_variants.iter();
        let names = names.map(String::as_str);
        names.filter(|name| !is_used(name)).collect()
    }

    /// Changes every unit of a part. The path is that of the page with this
    /// reference.
    fn change(&mut self, reference: &str, change: impl Fn(&mut Symbol, &str)) -> Fallible<()> {
        let found = self.part(reference)?.into_iter();
        let found = found.map(|found| {
            let path = self.path(found.page).to_string();
            (found.place, found.symbol.id.clone(), path)
        });
        let found: Vec<(Place, String, String)> = found.collect();
        for (place, id, path) in found {
            let mut symbols = self.content_mut(place).symbols.iter_mut();
            if let Some(symbol) = symbols.find(|symbol| symbol.id == id) {
                change(symbol, &path);
                symbol.tidy_variants();
            }
        }
        Ok(())
    }

    /// Writes a text for the reader. Its first line starts at `at`.
    pub fn write(&mut self, text: &str, at: Spot, size: f64, place: Place) -> String {
        let style = Style {
            size: units(size),
            ..Style::aligned(Align::Start, Align::Centre)
        };
        let id = self.new_id("text");
        let note = Note::text(id.clone(), text, at, style);
        self.content_mut(place).notes.push(note);
        id
    }
}

impl GlobalSign {
    /// What stands for the net that a symbol names.
    fn of(symbol: &Symbol) -> Self {
        Self::supply(symbol).unwrap_or(Self::Label(LabelShape::Passive))
    }
}

/// The pins of a symbol that are connected by themselves, and the name of the
/// net that they join without a line.
pub(super) fn inner_nets(symbol: &Symbol, path: &str) -> Vec<(Vec<usize>, Option<String>)> {
    let alone = Schematic {
        sheets: vec![Sheet {
            symbols: vec![symbol.clone()],
            ..Sheet::default()
        }],
        pages: vec![Page {
            path: path.to_string(),
            name: "/".to_string(),
            number: String::new(),
            sheet: 0,
            parent: None,
        }],
        ..Schematic::default()
    };
    let nets = Nets::of(&alone);
    let own = nets.nets.iter().enumerate().map(|(index, net)| {
        let pins = nets.pins(index).map(|(_, _, pin)| pin);
        let name = net.naming.is_global().then(|| net.name.clone());
        (pins.collect(), name)
    });
    own.collect()
}

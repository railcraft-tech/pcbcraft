//! A schematic with changes that are described and not drawn yet: which parts
//! are on it, where they stand, and which pins belong together.

#[cfg(test)]
mod change_tests;
mod drawing;
mod edit;
mod exchange;
mod framed;
mod join;
mod leftovers;
mod ports;
#[cfg(test)]
mod tests;

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use super::font::shown;
use super::nets::{Item, Naming, Nets};
use super::place::{Area, Spot};
use super::{
    BoxShape, LabelKind, LabelShape, LibPin, NoteKind, PinKind, Schematic, Sheet, SheetBox, Symbol,
};
use crate::names::unknown;
use framed::Framed;

pub use drawing::{Drawing, DrawnGroup, DrawnNet, Missed, Mistake};
pub use edit::{Crowd, Marks, Moving, NewSymbol};
pub use exchange::{Exchanged, PinMatch};
pub use framed::OtherFrame;
pub use join::{GlobalSign, LineStyle};
pub use leftovers::{Decorated, Decoration, Swept};

/// Why a change is not possible.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{0}")]
pub struct PlanError(String);

type Fallible<T> = Result<T, PlanError>;

/// Ends a function with a [`PlanError`].
macro_rules! refuse {
    ($($text:tt)*) => {
        return Err(PlanError(format!($($text)*)))
    };
}
use refuse;

#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    /// As it was before the plan.
    original: Arc<Schematic>,
    /// The sheets with what is in no group. The boxes of new sheets and the lines
    /// of new connections are not on them yet.
    schematic: Schematic,
    /// First those that are on the sheets already.
    groups: Vec<PlannedGroup>,
    other_frames: Vec<OtherFrame>,
    /// Where the boxes of new sheets have to be, by page. None for a free place.
    boxes: BTreeMap<usize, Option<Spot>>,
    /// What the boxes of new sheets say about them, by page.
    descriptions: BTreeMap<usize, String>,
    /// How big these boxes are and where their pins have to be, by page.
    shapes: BTreeMap<usize, BoxShape>,
    /// The sheets whose paper is not to be changed.
    papers: BTreeSet<usize>,
    nets: Vec<PlannedNet>,
    /// The net of each pin.
    net_of: HashMap<End, usize>,
    /// Pins that stay open on purpose.
    open: BTreeSet<End>,
    /// Pins that power comes in at, and the symbol that says so.
    sources: BTreeSet<End>,
    flag: Option<Box<Symbol>>,
    /// Pins of sheet boxes that a step took the line from, or asked something
    /// for. They get a line or a sign, whatever their net has elsewhere.
    loose: BTreeSet<End>,
    /// How somebody wants pins to be connected.
    styles: BTreeMap<End, LineStyle>,
    /// The ids of symbols whose texts need a place.
    fresh: BTreeSet<String>,
    next_id: usize,
}

/// Parts that stand together in a frame with a title.
#[derive(Debug, Clone, PartialEq)]
pub struct PlannedGroup {
    pub name: String,
    pub title: String,
    /// The page it is on.
    pub page: usize,
    /// Where the corner of its frame has to be. None for a free place, or for
    /// where it is already.
    pub at: Option<Spot>,
    /// Places in here are relative to an origin of its own. For a group that was
    /// on the sheet already, that is where the origin of the sheet was.
    content: Sheet,
    /// The frame that is on the sheet already.
    framed: Option<Arc<Framed>>,
    /// The frame and the title go.
    is_cleared: bool,
}

/// Pins that belong together.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct PlannedNet {
    ends: BTreeSet<End>,
    /// What it is called on each page where somebody gave it a name. New labels
    /// get the first name.
    names: BTreeMap<usize, Vec<String>>,
    /// A name for the whole project, and what stands for it.
    global: Option<(String, GlobalSign)>,
    /// More names like that.
    more_names: BTreeSet<String>,
    /// What KiCad calls it in the files. Empty for a new net.
    old_name: String,
    /// Somebody chose that name.
    had_name: bool,
    /// Its drawing may be incomplete.
    is_touched: bool,
}

/// A pin of a symbol or of a sheet box, on one page.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct End {
    /// Index into [`Schematic::pages`].
    pub page: usize,
    /// The id of the symbol or of the box.
    pub owner: String,
    /// Its place in the pins of the library symbol, or in those of the box.
    pub pin: usize,
    pub is_port: bool,
}

/// What a symbol stands on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Place {
    /// Index into [`Schematic::sheets`].
    Sheet(usize),
    /// Index into [`Plan::groups`].
    Group(usize),
}

/// A symbol of the plan with the page that its reference was found on.
#[derive(Debug, Clone, Copy)]
pub struct Found<'a> {
    pub symbol: &'a Symbol,
    pub place: Place,
    pub page: usize,
}

impl PlannedGroup {
    /// Whether it was on the sheet before the plan.
    pub fn is_old(&self) -> bool {
        self.framed.is_some()
    }

    /// The frame that it had then.
    pub fn frame(&self) -> Option<Area> {
        Some(self.framed.as_ref()?.frame.area)
    }
}

impl Plan {
    pub fn new(schematic: impl Into<Arc<Schematic>>) -> Self {
        let schematic = schematic.into();
        let mut plan = Self {
            original: Arc::clone(&schematic),
            schematic: Schematic::default(),
            groups: Vec::new(),
            other_frames: Vec::new(),
            boxes: BTreeMap::new(),
            descriptions: BTreeMap::new(),
            shapes: BTreeMap::new(),
            papers: BTreeSet::new(),
            nets: Vec::new(),
            net_of: HashMap::new(),
            open: BTreeSet::new(),
            sources: BTreeSet::new(),
            flag: None,
            loose: BTreeSet::new(),
            styles: BTreeMap::new(),
            fresh: BTreeSet::new(),
            next_id: 1,
        };
        plan.read_nets(&schematic);
        for (page, own) in schematic.pages.iter().enumerate() {
            let sheet = &schematic.sheets[own.sheet];
            for symbol in &sheet.symbols {
                let pins = symbol.lib.pins.iter().enumerate();
                let is_marked = |pin: &LibPin| {
                    let at = symbol.place(pin.at);
                    sheet.no_connects.iter().any(|mark| mark.at == at)
                };
                plan.open.extend(
                    pins.filter(|(_, pin)| is_marked(pin))
                        .map(|(pin, _)| End::of(page, &symbol.id, pin))
                        .filter(|end| plan.net_of.contains_key(end)),
                );
            }
        }
        plan.schematic = (*schematic).clone();
        plan.find_groups();
        plan
    }

    /// Makes groups of the frames on the sheets. They are called after their
    /// titles, with a number when there are several of one name.
    fn find_groups(&mut self) {
        for sheet in 0..self.schematic.sheets.len() {
            let page = self.first_page(sheet);
            let path = self.path(page).to_string();
            let (groups, others) = self.schematic.sheets[sheet].split(sheet, &path);
            self.other_frames.extend(others);
            for (framed, content) in groups {
                let title = framed.name().to_string();
                let numbered = (2..).map(|number| format!("{title} ({number})"));
                let mut names = std::iter::once(title.clone()).chain(numbered);
                let is_free = |name: &String| self.groups.iter().all(|own| own.name != *name);
                self.groups.push(PlannedGroup {
                    name: names.find(is_free).unwrap_or_default(),
                    title,
                    page,
                    at: None,
                    content,
                    framed: Some(Arc::new(framed)),
                    is_cleared: false,
                });
            }
        }
    }

    /// The nets as they are drawn.
    fn read_nets(&mut self, schematic: &Schematic) {
        let nets = Nets::of(schematic);
        for net in &nets.nets {
            let mut own = PlannedNet {
                old_name: net.name.clone(),
                had_name: net.naming.is_chosen(),
                ..PlannedNet::default()
            };
            let mut labels = BTreeSet::new();
            let mut shape = LabelShape::default();
            let mut supply = None;
            for cluster in net.clusters.iter().map(|index| &nets.clusters[*index]) {
                let page = &schematic.pages[cluster.page];
                let sheet = &schematic.sheets[page.sheet];
                own.ends
                    .extend(ends_among(&cluster.items, sheet, cluster.page));
                for item in &cluster.items {
                    match item {
                        Item::Label(index) => {
                            let label = &sheet.labels[*index];
                            match label.kind {
                                LabelKind::Global => shape = label.shape,
                                LabelKind::Local | LabelKind::Sheet => {
                                    labels.insert((cluster.page, label.kind, &label.text));
                                }
                                LabelKind::Rule => {}
                            }
                        }
                        Item::Pin(symbol, _) => {
                            let symbol = &sheet.symbols[*symbol];
                            if supply.is_none() && shown(symbol.value()) == net.name {
                                supply = GlobalSign::supply(symbol);
                            }
                        }
                        _ => {}
                    }
                }
            }
            // Labels for the sheet itself come before those for the one above.
            for (page, _, text) in labels {
                let names = own.names.entry(page).or_default();
                if !names.contains(text) {
                    names.push(text.clone());
                }
            }
            if net.naming.is_global() {
                let is_label = net.naming == Naming::Global;
                let sign = supply.filter(|_| !is_label);
                let sign = sign.unwrap_or(GlobalSign::Label(shape));
                own.global = Some((escaped(&net.name), sign));
                let names = net.global_names.iter().filter(|name| **name != net.name);
                own.more_names = names.map(|name| escaped(name)).collect();
            }
            self.add_net(own);
        }
    }

    fn add_net(&mut self, net: PlannedNet) -> usize {
        let index = self.nets.len();
        self.net_of
            .extend(net.ends.iter().map(|end| (end.clone(), index)));
        self.nets.push(net);
        index
    }

    /// The pages, and what is in no group on the sheets, before anything is
    /// drawn.
    pub fn schematic(&self) -> &Schematic {
        &self.schematic
    }

    /// The schematic that the plan changes.
    pub fn original(&self) -> &Schematic {
        &self.original
    }

    pub fn groups(&self) -> &[PlannedGroup] {
        &self.groups
    }

    /// The frames on the sheets that have a title and are no groups.
    pub fn other_frames(&self) -> &[OtherFrame] {
        &self.other_frames
    }

    /// The things that stand on a sheet or in a group.
    pub fn content(&self, place: Place) -> &Sheet {
        match place {
            Place::Sheet(sheet) => &self.schematic.sheets[sheet],
            Place::Group(group) => &self.groups[group].content,
        }
    }

    fn content_mut(&mut self, place: Place) -> &mut Sheet {
        match place {
            Place::Sheet(sheet) => &mut self.schematic.sheets[sheet],
            Place::Group(group) => &mut self.groups[group].content,
        }
    }

    /// The sheet that something will be on.
    pub fn sheet_of(&self, place: Place) -> usize {
        match place {
            Place::Sheet(sheet) => sheet,
            Place::Group(group) => self.schematic.pages[self.groups[group].page].sheet,
        }
    }

    /// Every page that shows a sheet.
    pub fn pages_of(&self, sheet: usize) -> impl Iterator<Item = usize> + '_ {
        let pages = self.schematic.pages.iter().enumerate();
        pages
            .filter(move |(_, page)| page.sheet == sheet)
            .map(|(index, _)| index)
    }

    /// The page that stands for a sheet that is used several times.
    fn first_page(&self, sheet: usize) -> usize {
        self.pages_of(sheet).next().unwrap_or(0)
    }

    fn path(&self, page: usize) -> &str {
        &self.schematic.pages[page].path
    }

    /// A page by its name, `/Power/`, the last part of it, or its file.
    pub fn page(&self, name: &str) -> Fallible<usize> {
        if name.trim().is_empty() {
            refuse!("a sheet has no empty name. The main sheet is \"/\"")
        }
        let pages = self.schematic.pages.iter().enumerate();
        let wanted = name.trim_matches('/');
        let named = |page: &str| {
            let page = page.trim_matches('/');
            page == wanted || page.rsplit('/').next() == Some(wanted)
        };
        let is_it = |(_, page): &(usize, &super::Page)| {
            named(&page.name) || self.schematic.sheets[page.sheet].file == name
        };
        let found: Vec<usize> = pages.filter(is_it).map(|(index, _)| index).collect();
        let whole = |page: &usize| self.schematic.pages[*page].name.trim_matches('/') == wanted;
        match found[..] {
            [page] => Ok(page),
            [] => {
                let names = self.schematic.pages.iter().map(|page| page.name.as_str());
                refuse!("{}", unknown("sheet", name, &names.collect::<Vec<_>>()))
            }
            _ => match found.iter().find(|page| whole(page)) {
                Some(page) => Ok(*page),
                None => {
                    let names = found.iter().map(|page| &*self.schematic.pages[*page].name);
                    let names = names.collect::<Vec<_>>().join(", ");
                    refuse!("'{name}' can be one of several sheets: {names}")
                }
            },
        }
    }

    /// The group with a name, when there is one.
    pub fn find_group(&self, name: &str) -> Fallible<Option<usize>> {
        let own = self.groups.iter().position(|group| group.name == name);
        let mut others = self.other_frames.iter();
        match others.find(|frame| frame.title == name) {
            Some(frame) if own.is_none() => {
                refuse!(
                    "the frame '{name}' is no group, because {}. Place parts on its sheet, with sheet and at",
                    frame.why
                )
            }
            _ => Ok(own),
        }
    }

    pub fn group(&self, name: &str) -> Fallible<usize> {
        let Some(group) = self.find_group(name)? else {
            let names = self.groups.iter().map(|group| group.name.as_str());
            refuse!("{}", unknown("group", name, &names.collect::<Vec<_>>()))
        };
        Ok(group)
    }

    /// Where something goes that is put at a spot: on a sheet, what is in the
    /// frame of a group belongs to the group.
    pub fn place_at(&self, place: Place, spot: Spot) -> Place {
        let Place::Sheet(sheet) = place else {
            return place;
        };
        let mut groups = self.groups.iter();
        let own = groups.position(|group| {
            let is_there = self.schematic.pages[group.page].sheet == sheet;
            let framed = group.framed.as_ref().filter(|_| is_there);
            framed.is_some_and(|framed| framed.frame.area.holds(spot))
        });
        own.map_or(place, Place::Group)
    }

    /// The box of a sheet by its id.
    fn sheet_box(&self, id: &str) -> Option<&SheetBox> {
        let groups = self.groups.iter().map(|group| &group.content);
        let mut boxes = self.schematic.sheets.iter().chain(groups);
        boxes.find_map(|own| own.boxes.iter().find(|own| own.id == id))
    }

    /// Every symbol on every page that shows it.
    pub fn symbols(&self) -> impl Iterator<Item = Found<'_>> {
        let sheets = (0..self.schematic.sheets.len()).map(Place::Sheet);
        let places = sheets.chain((0..self.groups.len()).map(Place::Group));
        places.flat_map(move |place| {
            self.pages_of(self.sheet_of(place)).flat_map(move |page| {
                let symbols = self.content(place).symbols.iter();
                symbols.map(move |symbol| Found {
                    symbol,
                    place,
                    page,
                })
            })
        })
    }

    /// The symbols with a reference: one for each unit that is placed.
    pub fn part(&self, reference: &str) -> Fallible<Vec<Found<'_>>> {
        let is_it = |found: &Found| found.symbol.reference(self.path(found.page)) == reference;
        let found: Vec<Found> = self.symbols().filter(is_it).collect();
        if found.is_empty() {
            let names = self.symbols().filter(|found| found.symbol.is_part());
            let names = names.map(|found| found.symbol.reference(self.path(found.page)));
            refuse!("{}", unknown("part", reference, &names.collect::<Vec<_>>()))
        }
        Ok(found)
    }

    /// The pins that a text such as `U1.7` or `U1.GND` means. A name stands for
    /// all pins that have it. `Power.EN` is the pin of a sheet box, when no part
    /// is called like the sheet.
    pub fn ends(&self, text: &str) -> Fallible<Vec<End>> {
        let Some((reference, wanted)) = text.split_once('.') else {
            refuse!("'{text}' is not a pin. Write the part and the pin, such as R1.2 or U1.GND")
        };
        let units = match (self.part(reference), self.page(reference)) {
            (Ok(units), _) => units,
            (Err(_), Ok(page)) => return Ok(vec![self.port(page, wanted)?]),
            (Err(unknown), Err(_)) => return Err(unknown),
        };
        let pins = || {
            units.iter().flat_map(|found| {
                let unit = found.symbol.unit_on(self.path(found.page));
                let lib = &found.symbol.lib;
                let own = lib.pins_of(unit, found.symbol.style);
                own.map(move |pin| (found, pin))
            })
        };
        let mut chosen: Vec<_> = pins()
            .filter(|(_, pin)| pin.numbers().iter().any(|number| number == wanted))
            .collect();
        if chosen.is_empty() {
            chosen = pins().filter(|(_, pin)| pin.is_named(wanted)).collect();
        }
        if chosen.is_empty() {
            let lib = &units[0].symbol.lib;
            let mut others = lib.pins.iter();
            let elsewhere = others.find(|pin| {
                pin.numbers().iter().any(|number| number == wanted) || pin.is_named(wanted)
            });
            if let Some(pin) = elsewhere {
                let unit = pin.portion.unit;
                refuse!("pin {wanted} of {reference} belongs to unit {unit}, which is not placed. Place it with the same reference and unit: {unit}")
            }
            let names = pins().flat_map(|(_, pin)| [&*pin.number, pin.shown_name()]);
            let names: Vec<&str> = names.filter(|name| !name.is_empty()).collect();
            refuse!(
                "{}",
                unknown(&format!("pin of {reference}"), wanted, &names)
            )
        }
        if chosen.iter().all(|(_, pin)| pin.kind == PinKind::NoConnect) {
            let lib = &units[0].symbol.lib_id;
            refuse!("{text} has the pin type no_connect in the symbol {lib}, which says that the pin is connected to nothing in the part. This is not the cross on the sheet. When the pin is used after all, correct its type in the library, and take the symbol over with refresh_symbol(\"{reference}\")")
        }
        let ends = chosen.into_iter().filter_map(|(found, pin)| {
            let index = found
                .symbol
                .lib
                .pins
                .iter()
                .position(|own| std::ptr::eq(own, pin))?;
            let end = End::of(found.page, &found.symbol.id, index);
            self.net_of.contains_key(&end).then_some(end)
        });
        Ok(ends.collect())
    }

    /// The symbol that a pin belongs to. None for the pin of a sheet box.
    pub fn symbol_of(&self, end: &End) -> Option<Found<'_>> {
        let mut symbols = self.symbols();
        symbols.find(|found| found.page == end.page && found.symbol.id == end.owner)
    }

    /// A pin as text, `R1.2`, or `Power.EN` for the pin of a sheet box.
    pub fn end_name(&self, end: &End) -> String {
        if let Some(found) = self.symbol_of(end) {
            let reference = found.symbol.reference(self.path(end.page));
            let number = &found.symbol.lib.pins[end.pin].number;
            return format!("{reference}.{number}");
        }
        let own = self.sheet_box(&end.owner);
        own.map_or_else(String::new, |own| {
            format!("{}.{}", own.name, shown(&own.pins[end.pin].name))
        })
    }

    /// Index into the nets of the plan.
    pub fn net_of(&self, end: &End) -> Option<usize> {
        self.net_of.get(end).copied()
    }

    /// The pins of a net, those of sheet boxes too.
    pub fn net_ends(&self, net: usize) -> impl Iterator<Item = &End> {
        self.nets[net].ends.iter()
    }

    /// What a net is called, or its first pin when nobody named it.
    pub fn net_name(&self, net: usize) -> String {
        let own = &self.nets[net];
        if let Some((name, _)) = &own.global {
            return shown(name);
        }
        if own.had_name {
            return own.old_name.clone();
        }
        let mut names = own.names.iter();
        if let Some((page, names)) = names.next() {
            let name = names.first().map_or("", String::as_str);
            return format!("{}{}", self.schematic.pages[*page].name, shown(name));
        }
        if !own.old_name.is_empty() {
            return own.old_name.clone();
        }
        let first = own.ends.iter().next();
        first.map_or_else(String::new, |end| {
            format!("the net of {}", self.end_name(end))
        })
    }

    fn new_id(&mut self, what: &str) -> String {
        self.next_id += 1;
        format!("{what}-{}", self.next_id)
    }
}

impl Found<'_> {
    /// One of its pins, by the place in the pins of the library symbol.
    pub fn end(&self, pin: usize) -> End {
        End::of(self.page, &self.symbol.id, pin)
    }
}

impl End {
    fn of(page: usize, owner: &str, pin: usize) -> Self {
        Self {
            page,
            owner: owner.to_string(),
            pin,
            is_port: false,
        }
    }

    /// The pin of a sheet box.
    fn port(page: usize, owner: &str, pin: usize) -> Self {
        Self {
            is_port: true,
            ..Self::of(page, owner, pin)
        }
    }
}

impl LibPin {
    /// Whether a text means this pin: its name, its name without the bar, or one
    /// of several names such as `PB6/PB7`.
    pub(super) fn is_named(&self, wanted: &str) -> bool {
        let plain = |name: &str| name.replace("~{", "").replace('}', "");
        let name = shown(self.shown_name());
        let mut parts = name.split('/').map(plain);
        !name.is_empty()
            && (name == wanted
                || plain(&name) == plain(wanted)
                || parts.any(|part| part == plain(wanted)))
    }
}

/// The pins among things on a page of a sheet.
fn ends_among<'a>(
    items: &'a [Item],
    sheet: &'a Sheet,
    page: usize,
) -> impl Iterator<Item = End> + 'a {
    items.iter().filter_map(move |item| match item {
        Item::Pin(symbol, pin) => Some(End::of(page, &sheet.symbols[*symbol].id, *pin)),
        Item::Port(own, pin) => Some(End::port(page, &sheet.boxes[*own].id, *pin)),
        _ => None,
    })
}

/// `R7` as `R` and 7. `R?` has no number.
fn split_reference(reference: &str) -> (&str, Option<u32>) {
    let name = reference.trim_end_matches(|letter: char| letter.is_ascii_digit());
    let number = reference[name.len()..].parse().ok();
    (name.strip_suffix('?').unwrap_or(name), number)
}

/// A name as KiCad stores it. A slash would look like the path of a sheet.
fn escaped(name: &str) -> String {
    name.replace('/', "{slash}")
}

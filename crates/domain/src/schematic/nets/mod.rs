//! What is connected in a schematic, by KiCad's rules.
//!
//! Things of one page that touch are a cluster. Clusters are one net when they
//! have a name in common, or when the pin of a sheet leads from one to the other.

mod touching;

pub use touching::clusters;

use std::cmp::Reverse;
use std::collections::{BTreeSet, HashMap};
use std::hash::Hash;

use super::bus::Bus;
use super::font::shown;
use super::{Label, LabelKind, LabelShape, LibPin, PinKind, Power, Schematic, Sheet, Symbol};
use touching::Joined;

/// Everything that is connected in a project.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Nets {
    pub clusters: Vec<Cluster>,
    pub nets: Vec<Net>,
}

/// Things of one page that touch each other.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Cluster {
    /// Index into [`Schematic::pages`].
    pub page: usize,
    pub items: Vec<Item>,
    /// Index into [`Nets::nets`]. None for a bus.
    pub net: Option<usize>,
}

/// Something that carries a net, by its place in the lists of its sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Item {
    Wire(usize),
    Junction(usize),
    NoConnect(usize),
    Label(usize),
    /// A symbol, and which pin of its library symbol.
    Pin(usize, usize),
    /// The box of a sheet, and which of its pins.
    Port(usize, usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Net {
    /// As KiCad calls it: `GND`, `/Power/VOUT`, `Net-(U1-OUT)`.
    pub name: String,
    pub naming: Naming,
    /// Every name of it that holds in the whole project.
    pub global_names: BTreeSet<String>,
    pub clusters: Vec<usize>,
}

/// What gives a net its name, from the weakest to the strongest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Naming {
    Pin,
    /// The pin of a sheet.
    Port,
    /// The label that goes with such a pin.
    Sheet,
    Local,
    LocalPower,
    GlobalPower,
    Global,
}

impl Naming {
    /// Whether the name holds in the whole project.
    pub fn is_global(self) -> bool {
        self >= Self::GlobalPower
    }

    /// Whether somebody chose the name.
    pub fn is_chosen(self) -> bool {
        self > Self::Pin
    }
}

impl Nets {
    pub fn of(schematic: &Schematic) -> Self {
        let mut build = Build {
            schematic,
            children: schematic
                .pages
                .iter()
                .enumerate()
                .filter_map(|(child, page)| Some((page.parent.clone()?, child)))
                .collect(),
            joined: Joined::default(),
            nodes: HashMap::new(),
            clusters: Vec::new(),
            drivers: Vec::new(),
        };
        for page in 0..schematic.pages.len() {
            build.add_page(page);
        }
        build.finish()
    }

    pub fn net_of(&self, page: usize, item: Item) -> Option<usize> {
        let mut clusters = self.clusters.iter();
        clusters
            .find(|cluster| cluster.page == page && cluster.items.contains(&item))?
            .net
    }

    /// The pins of parts on a net, as page, symbol, and pin.
    pub fn pins(&self, net: usize) -> impl Iterator<Item = (usize, usize, usize)> + '_ {
        let clusters = self.nets[net].clusters.iter();
        clusters.flat_map(|&index| {
            let cluster = &self.clusters[index];
            cluster.items.iter().filter_map(|item| match item {
                Item::Pin(symbol, pin) => Some((cluster.page, *symbol, *pin)),
                _ => None,
            })
        })
    }
}

impl Nets {
    /// The nets with a pin that takes power and none that gives it. KiCad's ERC
    /// calls that an error.
    pub fn without_source(&self, schematic: &Schematic) -> Vec<&Net> {
        let nets = self.nets.iter().enumerate();
        let has = |net: usize, kind: PinKind| {
            self.pins(net).any(|(page, symbol, pin)| {
                let sheet = &schematic.sheets[schematic.pages[page].sheet];
                sheet.symbols[symbol].lib.pins[pin].kind == kind
            })
        };
        let open = nets
            .filter(|(index, _)| has(*index, PinKind::PowerIn) && !has(*index, PinKind::PowerOut));
        open.map(|(_, net)| net).collect()
    }
}

/// Something that every cluster with it has in common.
#[derive(Debug, PartialEq, Eq, Hash)]
enum Node {
    Cluster(usize),
    /// A name on one page.
    Local(usize, String),
    Global(String),
    /// A name on the box of a page and on the label inside it.
    Port(usize, String),
    /// One net of a bus that goes through such a pin.
    PortMember(usize, String, usize),
    /// One net of a bus on a sheet.
    Member(usize, usize),
}

/// A name for a net.
#[derive(Debug)]
struct Driver {
    node: usize,
    naming: Naming,
    page: usize,
    item: Item,
    name: String,
}

struct Build<'a> {
    schematic: &'a Schematic,
    /// The page below a box, by the page of the box and its id.
    children: HashMap<(usize, String), usize>,
    joined: Joined,
    nodes: HashMap<Node, usize>,
    /// The node of each cluster next to it. None for a bus.
    clusters: Vec<(Cluster, Option<usize>)>,
    drivers: Vec<Driver>,
}

impl Build<'_> {
    fn node(&mut self, node: Node) -> usize {
        let joined = &mut self.joined;
        *self.nodes.entry(node).or_insert_with(|| joined.add())
    }

    fn join(&mut self, one: usize, other: Node) {
        let other = self.node(other);
        self.joined.join(one, other);
    }

    fn add_page(&mut self, page: usize) {
        let schematic = self.schematic;
        let path = &schematic.pages[page].path;
        let sheet = &schematic.sheets[schematic.pages[page].sheet];
        let first = self.clusters.len();
        for items in clusters(sheet, path) {
            self.add_cluster(page, sheet, items);
        }
        self.join_inside_symbols(page, sheet, first);
    }

    fn add_cluster(&mut self, page: usize, sheet: &Sheet, items: Vec<Item>) {
        let index = self.clusters.len();
        let path = &self.schematic.pages[page].path;
        let is_open = items.iter().any(|item| matches!(item, Item::NoConnect(_)));
        let mut names: Vec<(Naming, String, Item)> = items
            .iter()
            .filter_map(|item| {
                let (naming, name) = name_from(sheet, path, *item, is_open)?;
                Some((naming, name, *item))
            })
            .collect();
        names.sort_by_key(|(naming, name, _)| (Reverse(*naming), name.clone()));
        let aliases = &self.schematic.aliases;
        let main = names.first();
        let bus = main.and_then(|(_, name, _)| Bus::parse(name, aliases));
        let node = if let Some(bus) = bus {
            self.add_bus(page, sheet, index, &widest(bus, &names, aliases), &names);
            None
        } else {
            let node = self.node(Node::Cluster(index));
            for (naming, name, item) in names {
                self.add_name(page, sheet, node, naming, &name, item);
            }
            Some(node)
        };
        let cluster = Cluster {
            page,
            items,
            net: None,
        };
        self.clusters.push((cluster, node));
    }

    fn add_name(
        &mut self,
        page: usize,
        sheet: &Sheet,
        node: usize,
        naming: Naming,
        name: &str,
        item: Item,
    ) {
        match naming {
            Naming::Pin => {}
            Naming::Port => {
                if let Some(child) = self.child(page, sheet, item) {
                    self.join(node, Node::Port(child, name.to_string()));
                }
            }
            _ => self.join(node, Node::Local(page, name.to_string())),
        }
        if naming == Naming::Sheet {
            self.join(node, Node::Port(page, name.to_string()));
        }
        if naming.is_global() {
            self.join(node, Node::Global(name.to_string()));
        }
        self.drivers.push(Driver {
            node,
            naming,
            page,
            item,
            name: name.to_string(),
        });
    }

    fn add_bus(
        &mut self,
        page: usize,
        sheet: &Sheet,
        cluster: usize,
        bus: &Bus,
        names: &[(Naming, String, Item)],
    ) {
        let has_label = names.iter().any(|(naming, ..)| *naming > Naming::Port);
        for (naming, name, item) in names {
            let Some(other) = Bus::parse(name, &self.schematic.aliases) else {
                continue;
            };
            let port = match naming {
                Naming::Port => self.child(page, sheet, *item),
                Naming::Sheet => Some(page),
                _ => None,
            };
            for (index, member) in other.members.iter().enumerate() {
                let Some(matching) = bus.matching(&other, index) else {
                    continue;
                };
                let node = self.node(Node::Member(cluster, matching));
                if let Some(port) = port {
                    self.join(node, Node::PortMember(port, name.clone(), index));
                }
                // The pin of a sheet names the wires beside a bus only when no
                // label does.
                if *naming > Naming::Port || !has_label {
                    self.join(node, Node::Local(page, member.name.clone()));
                }
                if naming.is_global() {
                    self.join(node, Node::Global(member.name.clone()));
                }
                self.drivers.push(Driver {
                    node,
                    naming: *naming,
                    page,
                    item: *item,
                    name: member.name.clone(),
                });
            }
        }
    }

    /// The page below the box that a pin is on.
    fn child(&self, page: usize, sheet: &Sheet, item: Item) -> Option<usize> {
        let Item::Port(index, _) = item else {
            return None;
        };
        let id = sheet.boxes[index].id.clone();
        self.children.get(&(page, id)).copied()
    }

    /// Pins that a part connects by itself.
    fn join_inside_symbols(&mut self, page: usize, sheet: &Sheet, first: usize) {
        let has_joins =
            |symbol: &Symbol| symbol.lib.joins_same_numbers || !symbol.lib.jumpers.is_empty();
        if !sheet.symbols.iter().any(has_joins) {
            return;
        }
        let mut nodes = HashMap::new();
        for (cluster, node) in &self.clusters[first..] {
            debug_assert_eq!(cluster.page, page);
            for item in &cluster.items {
                if let (Item::Pin(symbol, pin), Some(node)) = (item, node) {
                    nodes.insert((*symbol, *pin), *node);
                }
            }
        }
        for (index, symbol) in sheet.symbols.iter().enumerate() {
            let lib = &symbol.lib;
            let mut groups: Vec<Vec<usize>> = Vec::new();
            let numbered = |number: &String| {
                let pins = lib.pins.iter().enumerate();
                let pins = pins.filter(|(_, pin)| pin.numbers().contains(number));
                pins.map(|(pin, _)| pin).collect::<Vec<_>>()
            };
            if lib.joins_same_numbers {
                groups.extend(lib.pins.iter().map(|pin| numbered(&pin.number)));
            }
            let jumpers = lib.jumpers.iter();
            groups.extend(jumpers.map(|numbers| numbers.iter().flat_map(numbered).collect()));
            for group in groups {
                let own = group.iter().filter_map(|pin| nodes.get(&(index, *pin)));
                let own: Vec<usize> = own.copied().collect();
                for pair in own.windows(2) {
                    self.joined.join(pair[0], pair[1]);
                }
            }
        }
    }

    fn finish(mut self) -> Nets {
        let mut best = HashMap::new();
        let mut counts: HashMap<usize, usize> = HashMap::new();
        let mut global_names: HashMap<usize, BTreeSet<String>> = HashMap::new();
        for driver in &self.drivers {
            let root = self.joined.find(driver.node);
            *counts.entry(root).or_default() += 1;
            if driver.naming.is_global() {
                let names = global_names.entry(root).or_default();
                names.insert(driver.name.clone());
            }
            let depth = self.schematic.pages[driver.page].path.matches('/').count();
            let rank = (
                Reverse(driver.naming),
                depth,
                self.is_second_choice(driver),
                full_name(self.schematic, driver, false),
            );
            if best.get(&root).is_none_or(|(old, _)| rank < *old) {
                best.insert(root, (rank, driver));
            }
        }
        let mut nets: Vec<Net> = Vec::new();
        let mut by_root = HashMap::new();
        let mut used: HashMap<String, usize> = HashMap::new();
        let mut clusters = Vec::new();
        for (index, (mut cluster, node)) in self.clusters.into_iter().enumerate() {
            if let Some(root) = node.map(|node| self.joined.find(node)) {
                let net = *by_root.entry(root).or_insert_with(|| {
                    let driver = best.get(&root).map(|(_, driver)| *driver);
                    let is_alone = counts.get(&root) == Some(&1);
                    let name = driver.map(|driver| full_name(self.schematic, driver, is_alone));
                    let mut name = name.unwrap_or_default();
                    let same = used.entry(name.clone()).or_default();
                    if *same > 0 {
                        name = format!("{name}_{same}");
                    }
                    *same += 1;
                    nets.push(Net {
                        name,
                        naming: driver.map_or(Naming::Pin, |driver| driver.naming),
                        global_names: global_names.remove(&root).unwrap_or_default(),
                        clusters: Vec::new(),
                    });
                    nets.len() - 1
                });
                nets[net].clusters.push(index);
                cluster.net = Some(net);
            }
            clusters.push(cluster);
        }
        Nets { clusters, nets }
    }

    /// KiCad prefers pins with a name and sheet pins that are outputs.
    fn is_second_choice(&self, driver: &Driver) -> bool {
        let page = &self.schematic.pages[driver.page];
        match driver.item {
            Item::Port(index, pin) => {
                let port = &self.schematic.sheets[page.sheet].boxes[index].pins[pin];
                port.shape != LabelShape::Output
            }
            Item::Pin(..) => driver.name.contains("-Pad"),
            _ => false,
        }
    }
}

/// The bus with the most members on a line. The others are parts of it.
fn widest(bus: Bus, names: &[(Naming, String, Item)], aliases: &[(String, Vec<String>)]) -> Bus {
    let strongest = names[0].0;
    let equal = names.iter().filter(|(naming, ..)| *naming == strongest);
    let buses = equal.filter_map(|(_, name, _)| Bus::parse(name, aliases));
    buses.fold(bus, |best, other| {
        if other.members.len() > best.members.len() {
            other
        } else {
            best
        }
    })
}

fn full_name(schematic: &Schematic, driver: &Driver, is_alone: bool) -> String {
    let page = &schematic.pages[driver.page];
    match (driver.naming, driver.item) {
        (Naming::Pin, Item::Pin(symbol, pin)) if is_alone => {
            let symbol = &schematic.sheets[page.sheet].symbols[symbol];
            name_of_pin(symbol, &page.path, &symbol.lib.pins[pin], true)
        }
        (Naming::Pin | Naming::GlobalPower | Naming::Global, _) => driver.name.clone(),
        _ => format!("{}{}", page.name, driver.name),
    }
}

/// The name that something gives to its net.
fn name_from(sheet: &Sheet, path: &str, item: Item, is_open: bool) -> Option<(Naming, String)> {
    match item {
        Item::Label(index) => {
            let Label { kind, text, .. } = &sheet.labels[index];
            let naming = match kind {
                LabelKind::Local => Naming::Local,
                LabelKind::Sheet => Naming::Sheet,
                LabelKind::Global => Naming::Global,
                LabelKind::Rule => return None,
            };
            Some((naming, shown(text)))
        }
        Item::Port(index, pin) => Some((Naming::Port, shown(&sheet.boxes[index].pins[pin].name))),
        Item::Pin(symbol, pin) => {
            let symbol = &sheet.symbols[symbol];
            let pin = &symbol.lib.pins[pin];
            if let Some((power, name)) = power_name(symbol, pin) {
                let naming = match power {
                    Power::Global => Naming::GlobalPower,
                    Power::Local => Naming::LocalPower,
                };
                return Some((naming, shown(name)));
            }
            let counts = symbol.is_part() && symbol.on_board;
            counts.then(|| (Naming::Pin, name_of_pin(symbol, path, pin, is_open)))
        }
        Item::Wire(_) | Item::Junction(_) | Item::NoConnect(_) => None,
    }
}

/// The net that a supply pin joins without a wire. A hidden supply pin of an
/// ordinary part joins the net of its own name.
fn power_name<'a>(symbol: &'a Symbol, pin: &'a LibPin) -> Option<(Power, &'a str)> {
    if pin.kind != PinKind::PowerIn {
        return None;
    }
    match symbol.lib.power {
        Some(power) => Some((power, symbol.value())),
        None => pin.hidden.then_some((Power::Global, pin.name.as_str())),
    }
}

/// KiCad's name for a net that nobody named.
fn name_of_pin(symbol: &Symbol, path: &str, pin: &LibPin, is_open: bool) -> String {
    let is_open = is_open || pin.kind == PinKind::NoConnect;
    let start = if is_open { "unconnected-" } else { "Net-" };
    let reference = symbol.reference(path);
    let numbers = pin.numbers();
    let number = numbers.first().unwrap_or(&pin.number);
    let name = pin.shown_name();
    if name.is_empty() || name == pin.number {
        return format!("{start}({reference}-Pad{number})");
    }
    let unit = symbol.unit_on(path);
    let mut others = symbol.lib.pins_of(unit, symbol.style);
    let has_twin = others.any(|other| {
        other.shown_name() == name
            && other.number != pin.number
            && is_open == (other.kind == PinKind::NoConnect)
    });
    let letter = if symbol.lib.units() > 1 {
        unit_letter(unit)
    } else {
        String::new()
    };
    let pad = if is_open || has_twin {
        format!("-Pad{number}")
    } else {
        String::new()
    };
    format!("{start}({reference}{letter}-{}{pad})", shown(name))
}

/// `A` for the first unit of a symbol, `AA` for the 27th.
pub fn unit_letter(unit: u32) -> String {
    let mut rest = unit;
    let mut letters = Vec::new();
    while rest > 0 {
        rest -= 1;
        letters.push(char::from(b'A' + (rest % 26) as u8));
        rest /= 26;
    }
    letters.iter().rev().collect()
}

#[cfg(test)]
mod tests;

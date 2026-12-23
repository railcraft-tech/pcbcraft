//! Which things of a sheet touch each other.

use std::collections::HashMap;

use super::super::{PinKind, Sheet, Spot, Wire, WireKind};
use super::Item;

/// The things of a sheet that touch each other, on the page with a path.
pub fn clusters(sheet: &Sheet, path: &str) -> Vec<Vec<Item>> {
    let mut items: Vec<Item> = Vec::new();
    let mut at: HashMap<Spot, Vec<usize>> = HashMap::new();
    let mut add = |item: Item, spots: &[Spot]| {
        for spot in spots {
            at.entry(*spot).or_default().push(items.len());
        }
        items.push(item);
    };
    for (index, wire) in sheet.wires.iter().enumerate() {
        add(Item::Wire(index), &wire.ends);
    }
    for (index, mark) in sheet.junctions.iter().enumerate() {
        add(Item::Junction(index), &[mark.at]);
    }
    for (index, mark) in sheet.no_connects.iter().enumerate() {
        add(Item::NoConnect(index), &[mark.at]);
    }
    for (index, label) in sheet.labels.iter().enumerate() {
        add(Item::Label(index), &[label.at]);
    }
    for (index, sheet_box) in sheet.boxes.iter().enumerate() {
        for (pin, port) in sheet_box.pins.iter().enumerate() {
            add(Item::Port(index, pin), &[port.at]);
        }
    }
    for (index, symbol) in sheet.symbols.iter().enumerate() {
        let unit = symbol.unit_on(path);
        for (pin, lib) in symbol.lib.pins.iter().enumerate() {
            if lib.portion.is_in(unit, symbol.style) {
                // A pin that is made to stay open joins nothing.
                let joins = usize::from(lib.kind != PinKind::NoConnect);
                add(Item::Pin(index, pin), &[symbol.place(lib.at)][..joins]);
            }
        }
    }
    join_touching(sheet, items, at)
}

fn join_touching(
    sheet: &Sheet,
    items: Vec<Item>,
    mut at: HashMap<Spot, Vec<usize>>,
) -> Vec<Vec<Item>> {
    // A label and a junction also join the lines that only pass them.
    let joints = sheet.labels.iter().map(|label| label.at);
    for spot in joints.chain(sheet.junctions.iter().map(|mark| mark.at)) {
        let passing = sheet.wires.iter().enumerate();
        let passing = passing.filter(|(_, wire)| wire.passes(spot));
        at.entry(spot)
            .or_default()
            .extend(passing.map(|(index, _)| index));
    }
    let mut joined = Joined::default();
    for _ in &items {
        joined.add();
    }
    for (spot, here) in &at {
        let kind = |index: &usize| match items[*index] {
            Item::Wire(wire) => Some(sheet.wires[wire].kind),
            _ => None,
        };
        let has_entry = here.iter().any(|item| kind(item) == Some(WireKind::Entry));
        let mut lines = sheet.wires.iter();
        let has_bus = here.iter().any(|item| kind(item) == Some(WireKind::Bus))
            || (has_entry && lines.any(|line| line.kind == WireKind::Bus && line.passes(*spot)));
        // What joins wires, and what joins buses.
        let mut first: [Option<usize>; 2] = [None, None];
        for item in here {
            let side = match (kind(item), items[*item]) {
                (Some(WireKind::Wire), _) | (_, Item::Pin(..)) => 0,
                (Some(WireKind::Bus), _) => 1,
                // The end of an entry on a bus joins no wire.
                (Some(WireKind::Entry), _) if has_bus => continue,
                _ => usize::from(has_bus),
            };
            match first[side] {
                Some(other) => joined.join(other, *item),
                None => first[side] = Some(*item),
            }
        }
    }
    let mut found: Vec<Vec<Item>> = Vec::new();
    let mut by_root = HashMap::new();
    for (index, item) in items.into_iter().enumerate() {
        let root = joined.find(index);
        let cluster = *by_root.entry(root).or_insert_with(|| {
            found.push(Vec::new());
            found.len() - 1
        });
        found[cluster].push(item);
    }
    found
}

impl Wire {
    /// Whether a point is on the line, but not at an end.
    pub fn passes(&self, spot: Spot) -> bool {
        let [from, to] = self.ends;
        let (line, way) = (to - from, spot - from);
        let along = way.x * line.x + way.y * line.y;
        line.x * way.y == line.y * way.x && 0 < along && along < line.x * line.x + line.y * line.y
    }
}

/// Which things belong together.
#[derive(Default)]
pub(super) struct Joined {
    parents: Vec<usize>,
}

impl Joined {
    pub fn add(&mut self) -> usize {
        self.parents.push(self.parents.len());
        self.parents.len() - 1
    }

    /// The one that stands for all that belong together.
    pub fn find(&mut self, mut index: usize) -> usize {
        while self.parents[index] != index {
            self.parents[index] = self.parents[self.parents[index]];
            index = self.parents[index];
        }
        index
    }

    pub fn join(&mut self, one: usize, other: usize) {
        let (one, other) = (self.find(one), self.find(other));
        self.parents[one.max(other)] = one.min(other);
    }
}

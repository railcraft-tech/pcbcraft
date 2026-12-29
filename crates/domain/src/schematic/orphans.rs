//! What is left on a sheet when a part is gone or got other pins: lines, labels,
//! and supply symbols that no part is connected to.

use std::collections::BTreeSet;

use super::drawn::Owner;
use super::font::shown;
use super::nets::{clusters, Item};
use super::{LabelKind, PinKind, Sheet, Spot, WireKind};

/// Things that are connected with each other and with nothing else.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Orphan {
    pub items: Vec<Item>,
    /// The one that says most about them.
    pub first: Owner,
    pub at: Spot,
}

impl Item {
    /// What it is a part of.
    pub(super) fn owner(self) -> Owner {
        match self {
            Self::Wire(index) => Owner::Wire(index),
            Self::Junction(index) => Owner::Junction(index),
            Self::NoConnect(index) => Owner::NoConnect(index),
            Self::Label(index) => Owner::Label(index),
            Self::Pin(index, _) => Owner::Symbol(index),
            Self::Port(index, _) => Owner::Box(index),
        }
    }
}

impl Sheet {
    /// What no pin of a part and no pin of a sheet box is connected to. Two names
    /// that are joined stay, because they join two nets, and so does a source at a
    /// supply symbol. `names` are the labels that other parts of the sheet have.
    pub fn orphans(&self, path: &str, names: &[&str]) -> Vec<Orphan> {
        let clusters = clusters(self, path);
        let label_of = |item: &Item| match item {
            Item::Label(index) => Some(&self.labels[*index]),
            _ => None,
        };
        // A label that leads to the sheet above also takes the nets there that have
        // a label with the same text.
        let is_used_above = |own: usize, text: &str| {
            let others = clusters
                .iter()
                .enumerate()
                .filter(|(index, _)| *index != own);
            let mut others = others.flat_map(|(_, items)| items.iter().filter_map(label_of));
            names.contains(&text)
                || others.any(|label| label.kind != LabelKind::Rule && label.text == text)
        };
        // A pin that is connected to nothing in its part joins no mark on it.
        let is_at_a_part = |at: Spot| {
            let mut parts = self.symbols.iter().filter(|own| own.lib.power.is_none());
            parts.any(|own| own.pins_of(own.unit_on(path)).any(|pin| pin.at == at))
        };
        let is_orphan = |index: usize, items: &[Item]| {
            let mut found = BTreeSet::new();
            let mut has_source = false;
            for item in items {
                match item {
                    Item::Port(..) => return false,
                    Item::Wire(index) if self.wires[*index].kind != WireKind::Wire => return false,
                    Item::Pin(index, pin) => {
                        let symbol = &self.symbols[*index];
                        if symbol.lib.power.is_none() {
                            return false;
                        }
                        if symbol.lib.pins[*pin].kind == PinKind::PowerOut {
                            has_source = true;
                        } else {
                            found.insert((true, shown(symbol.value())));
                        }
                    }
                    Item::Label(own) => {
                        let label = &self.labels[*own];
                        let is_up = label.kind == LabelKind::Sheet;
                        if is_up && is_used_above(index, &label.text) {
                            return false;
                        }
                        if label.kind != LabelKind::Rule {
                            found.insert((label.kind == LabelKind::Global, shown(&label.text)));
                        }
                    }
                    Item::NoConnect(own) if is_at_a_part(self.no_connects[*own].at) => {
                        return false;
                    }
                    Item::Wire(_) | Item::Junction(_) | Item::NoConnect(_) => {}
                }
            }
            found.len() + usize::from(has_source) < 2
        };
        let orphans = clusters.iter().enumerate();
        let orphans = orphans.filter(|(index, items)| is_orphan(*index, items));
        let orphans = orphans.filter_map(|(_, items)| {
            let first = items.iter().min_by_key(|item| match item {
                Item::Label(_) => 0,
                Item::Pin(..) => 1,
                Item::Wire(_) => 2,
                _ => 3,
            })?;
            Some(Orphan {
                items: items.clone(),
                first: first.owner(),
                at: self.spot_of_item(*first),
            })
        });
        orphans.collect()
    }

    fn spot_of_item(&self, item: Item) -> Spot {
        match item {
            Item::Wire(index) => self.wires[index].ends[0],
            Item::Junction(index) => self.junctions[index].at,
            Item::NoConnect(index) => self.no_connects[index].at,
            Item::Label(index) => self.labels[index].at,
            Item::Pin(index, pin) => {
                let symbol = &self.symbols[index];
                symbol.place(symbol.lib.pins[pin].at)
            }
            Item::Port(index, pin) => self.boxes[index].pins[pin].at,
        }
    }

    /// Takes orphans away. Returns the ids of the symbols among them.
    pub(super) fn remove_orphans(&mut self, orphans: &[Orphan]) -> Vec<String> {
        let gone: BTreeSet<Owner> = orphans
            .iter()
            .flat_map(|own| own.items.iter().map(|item| item.owner()))
            .collect();
        let symbols = gone.iter().filter_map(|owner| match owner {
            Owner::Symbol(index) => Some(self.symbols[*index].id.clone()),
            _ => None,
        });
        let symbols = symbols.collect();
        fn keep<T>(things: &mut Vec<T>, is_gone: impl Fn(usize) -> bool) {
            let mut index = 0;
            things.retain(|_| {
                index += 1;
                !is_gone(index - 1)
            });
        }
        keep(&mut self.symbols, |own| gone.contains(&Owner::Symbol(own)));
        keep(&mut self.wires, |own| gone.contains(&Owner::Wire(own)));
        keep(&mut self.junctions, |own| {
            gone.contains(&Owner::Junction(own))
        });
        keep(&mut self.no_connects, |own| {
            gone.contains(&Owner::NoConnect(own))
        });
        keep(&mut self.labels, |own| gone.contains(&Owner::Label(own)));
        symbols
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_sheet::*;
    use super::super::*;

    /// What is left of a sheet, as `symbols wires labels`.
    fn left(sheet: &Sheet) -> [usize; 3] {
        let mut sheet = sheet.clone();
        let orphans = sheet.orphans("", &[]);
        sheet.remove_orphans(&orphans);
        [sheet.symbols.len(), sheet.wires.len(), sheet.labels.len()]
    }

    fn ground(spot: Spot) -> Symbol {
        symbol("#PWR1", "GND", &supply(Power::Global), spot)
    }

    fn flag(spot: Spot) -> Symbol {
        let mut lib = supply(Power::Global);
        lib.pins[0].kind = PinKind::PowerOut;
        symbol("#FLG1", "PWR_FLAG", &lib, spot)
    }

    #[test]
    fn what_no_part_is_connected_to_is_an_orphan() {
        let resistor = part("Device:R", &["1"], &["2"]);
        let mut sheet = Sheet {
            symbols: vec![
                symbol("R1", "1k", &resistor, at(10, 10)),
                ground(at(30, 12)),
            ],
            wires: vec![
                wire(at(12, 10), at(14, 10)),
                wire(at(30, 10), at(30, 12)),
                wire(at(40, 10), at(44, 10)),
            ],
            labels: vec![
                label(LabelKind::Local, "MID", at(14, 10)),
                label(LabelKind::Local, "LX", at(44, 10)),
                label(LabelKind::Global, "VDD", at(50, 10)),
            ],
            no_connects: vec![junction(at(60, 10))],
            ..Sheet::default()
        };
        let orphans = sheet.orphans("", &[]);
        let names: Vec<String> = orphans
            .iter()
            .map(|own| sheet.name_of(own.first, ""))
            .collect();
        assert_eq!(orphans.len(), 4);
        assert!(names.contains(&"the label LX".to_string()), "{names:?}");
        assert_eq!(left(&sheet), [1, 1, 1]);
        // The box of a sheet counts like a part.
        sheet.boxes.push(sheet_box("Sub", &[("LX", at(40, 10))]));
        assert_eq!(left(&sheet), [1, 2, 2]);
    }

    #[test]
    fn a_mark_on_a_pin_that_is_connected_to_nothing_stays() {
        let chip = part("Lib:U", &["1"], &["2:NC:no_connect"]);
        let mut sheet = Sheet {
            symbols: vec![symbol("U1", "U", &chip, at(10, 10))],
            no_connects: vec![junction(at(12, 10))],
            ..Sheet::default()
        };
        assert_eq!(sheet.orphans("", &[]), []);
        sheet.no_connects[0].at = at(14, 10);
        assert_eq!(sheet.orphans("", &[]).len(), 1);
    }

    #[test]
    fn what_joins_two_nets_is_no_orphan() {
        let mut sheet = Sheet {
            symbols: vec![ground(at(10, 10)), flag(at(12, 10))],
            wires: vec![wire(at(10, 10), at(12, 10)), wire(at(20, 10), at(24, 10))],
            labels: vec![
                label(LabelKind::Local, "GNDA", at(20, 10)),
                label(LabelKind::Local, "GNDB", at(24, 10)),
            ],
            ..Sheet::default()
        };
        assert_eq!(left(&sheet), [2, 2, 2]);
        // A source at nothing, and one name twice.
        sheet.symbols.remove(0);
        sheet.labels[1].text = "GNDA".to_string();
        assert_eq!(left(&sheet), [0, 0, 0]);
        sheet.wires.clear();
        sheet.wires.push(line(at(1, 1), at(9, 1), WireKind::Bus));
        assert_eq!(left(&sheet)[1], 1);
    }

    #[test]
    fn a_label_for_the_sheet_above_belongs_to_the_others_with_its_name() {
        let resistor = part("Device:R", &["1"], &["2"]);
        let mut sheet = Sheet {
            symbols: vec![symbol("R1", "1k", &resistor, at(10, 10))],
            labels: vec![
                label(LabelKind::Local, "OUT", at(12, 10)),
                label(LabelKind::Sheet, "OUT", at(40, 10)),
            ],
            ..Sheet::default()
        };
        assert_eq!(left(&sheet)[2], 2);
        sheet.labels.remove(0);
        assert_eq!(left(&sheet)[2], 0);
        assert_eq!(sheet.orphans("", &["OUT"]).len(), 0);
    }
}

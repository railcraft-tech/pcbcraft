//! Takes a pin off its net, and with it the lines that then lead nowhere.

use std::collections::BTreeSet;

use super::place::{Area, Spot};
use super::{clusters, Item, Label, LabelKind, Mark, Sheet, Symbol, WireKind};

/// What went with the lines, to be drawn anew where the net still needs it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Cut {
    pub labels: Vec<Label>,
    pub supplies: Vec<Symbol>,
}

impl Sheet {
    /// Removes the line from a point where a pin was, up to the next pin or the
    /// next junction, and what is left there when it connects no part. Whatever
    /// else is connected stays connected. `path` is the page that units of symbols
    /// are read for.
    pub fn cut(&mut self, from: Spot, path: &str) -> Cut {
        let mut cut = Cut::default();
        let mut at = from;
        loop {
            self.no_connects.retain(|mark| mark.at != at);
            let is_here = |symbol: &Symbol| {
                let unit = symbol.unit_on(path);
                let mut pins = symbol.pins_of(unit);
                pins.any(|pin| pin.at == at)
            };
            let is_supply = |symbol: &Symbol| symbol.lib.power.is_some() && is_here(symbol);
            cut.supplies
                .extend(self.symbols.extract_if(.., |symbol| is_supply(symbol)));
            let ports = self.boxes.iter().flat_map(|sheet| &sheet.pins);
            if self.symbols.iter().any(is_here) || ports.into_iter().any(|pin| pin.at == at) {
                self.tidy_junction(at, 1);
                return cut;
            }
            let mut ends = self.wires.iter().enumerate();
            let ends = ends.by_ref().filter(|(_, wire)| wire.ends.contains(&at));
            let ends: Vec<usize> = ends.map(|(index, _)| index).collect();
            let has_joint = self.junctions.iter().any(|mark| mark.at == at)
                || self.labels.iter().any(|label| label.at == at);
            let passes = has_joint && self.wires.iter().any(|wire| wire.passes(at));
            let [last] = ends[..] else {
                if ends.is_empty() && !passes {
                    let own = |label: &mut Label| label.at == at;
                    cut.labels.extend(self.labels.extract_if(.., own));
                    self.junctions.retain(|mark| mark.at != at);
                } else {
                    cut.supplies.extend(self.drop_rest(at, path));
                }
                self.tidy_junction(at, 0);
                return cut;
            };
            if passes || self.wires[last].kind != WireKind::Wire {
                cut.supplies.extend(self.drop_rest(at, path));
                self.tidy_junction(at, 0);
                return cut;
            }
            let wire = self.wires.remove(last);
            let line = Area::between(wire.ends[0], wire.ends[1]);
            let next = if wire.ends[0] == at {
                wire.ends[1]
            } else {
                wire.ends[0]
            };
            let is_on = |label: &mut Label| {
                label.at != next
                    && line.touches(label.at)
                    && (wire.passes(label.at) || label.at == at)
            };
            cut.labels.extend(self.labels.extract_if(.., is_on));
            self.junctions.retain(|mark| mark.at != at);
            at = next;
        }
    }

    /// Whether a line ends at a point and nothing else is there.
    pub(super) fn is_open_end(&self, at: Spot, path: &str) -> bool {
        let ends = self.wires.iter().filter(|wire| wire.ends.contains(&at));
        let has_pin = self.symbols.iter().any(|symbol| {
            let mut pins = symbol.pins_of(symbol.unit_on(path));
            pins.any(|pin| pin.at == at)
        });
        let mut ports = self.boxes.iter().flat_map(|own| &own.pins);
        ends.count() == 1
            && !has_pin
            && !ports.any(|pin| pin.at == at)
            && !self.labels.iter().any(|label| label.at == at)
            && !self.wires.iter().any(|wire| wire.passes(at))
    }

    /// Removes the lines at a point when they lead to nothing but supply symbols.
    /// Returns these.
    fn drop_rest(&mut self, at: Spot, path: &str) -> Vec<Symbol> {
        let is_here = |item: &Item| match item {
            Item::Wire(wire) => {
                let wire = &self.wires[*wire];
                wire.ends.contains(&at) || wire.passes(at)
            }
            _ => false,
        };
        let is_rest = |item: &Item| match item {
            Item::Wire(_) | Item::Junction(_) => true,
            Item::Pin(symbol, _) => self.symbols[*symbol].lib.power.is_some(),
            _ => false,
        };
        let mut all = clusters(self, path).into_iter();
        let Some(rest) = all.find(|items| items.iter().any(is_here)) else {
            return Vec::new();
        };
        if !rest.iter().all(is_rest) {
            return Vec::new();
        }
        let mut symbols = BTreeSet::new();
        // The last ones first, because they are told by their number.
        for item in rest.into_iter().rev() {
            match item {
                Item::Wire(index) => drop(self.wires.remove(index)),
                Item::Junction(index) => drop(self.junctions.remove(index)),
                Item::Pin(index, _) => drop(symbols.insert(index)),
                _ => {}
            }
        }
        let symbols = symbols.into_iter().rev();
        symbols.map(|index| self.symbols.remove(index)).collect()
    }

    /// Removes a junction that joins only two lines. `pins` is how many pins end
    /// there.
    fn tidy_junction(&mut self, at: Spot, pins: usize) {
        let arms = self.wires.iter().map(|wire| {
            if wire.ends.contains(&at) {
                1
            } else {
                2 * usize::from(wire.passes(at))
            }
        });
        if arms.sum::<usize>() + pins < 3 {
            self.junctions.retain(|mark: &Mark| mark.at != at);
        }
    }
}

impl Cut {
    /// The labels that led to the sheet above.
    pub fn leaves_sheet(&self) -> bool {
        self.labels
            .iter()
            .any(|label| label.kind == LabelKind::Sheet)
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_sheet::*;
    use super::super::*;

    fn resistor(reference: &str, spot: Spot) -> Symbol {
        symbol(reference, "10k", &part("Device:R", &["1"], &["2"]), spot)
    }

    /// R1 and R2 on a line, and R3 joined to its middle.
    fn three() -> Sheet {
        let mut down = resistor("R3", at(15, 14));
        down.turn = Turn::new(90.0, None);
        Sheet {
            symbols: vec![resistor("R1", at(10, 10)), resistor("R2", at(20, 10)), down],
            wires: vec![
                wire(at(12, 10), at(15, 10)),
                wire(at(15, 10), at(18, 10)),
                wire(at(15, 10), at(15, 12)),
            ],
            junctions: vec![junction(at(15, 10))],
            labels: vec![
                label(LabelKind::Local, "MID", at(13, 10)),
                label(LabelKind::Sheet, "OUT", at(15, 11)),
            ],
            ..Sheet::default()
        }
    }

    #[test]
    fn a_line_goes_up_to_the_junction() {
        let mut sheet = three();
        sheet.symbols.remove(2);
        let cut = sheet.cut(at(15, 12), "");
        assert_eq!(sheet.wires.len(), 2);
        assert_eq!(sheet.junctions, []);
        assert_eq!(sheet.labels.len(), 1);
        assert!(cut.leaves_sheet());
    }

    #[test]
    fn the_others_stay_connected() {
        let mut sheet = three();
        sheet.symbols.remove(0);
        let cut = sheet.cut(at(12, 10), "");
        assert_eq!(cut.labels[0].text, "MID");
        assert_eq!(sheet.wires.len(), 2);
        assert_eq!(sheet.junctions, [], "a corner needs none");
        // Now R2 and R3 are the ends of one line.
        sheet.symbols.remove(0);
        sheet.cut(at(18, 10), "");
        assert_eq!((sheet.wires.len(), sheet.labels.len()), (0, 0));
        assert_eq!(sheet.symbols.len(), 1);
    }

    #[test]
    fn a_line_past_a_pin_stays() {
        // R3 hangs on a line from R1 to R2 that has an end at its pin.
        let mut sheet = three();
        sheet.symbols[2].at = at(15, 12);
        sheet.wires.pop();
        sheet.labels.clear();
        sheet.symbols.remove(2);
        sheet.cut(at(15, 10), "");
        assert_eq!((sheet.wires.len(), sheet.junctions.len()), (2, 0));
    }

    #[test]
    fn what_connects_no_part_goes() {
        let mut sheet = three();
        sheet.symbols.truncate(1);
        sheet.labels.clear();
        for (id, spot) in [("ground", at(15, 12)), ("flag", at(18, 10))] {
            let mut own = symbol("#PWR1", "GND", &supply(Power::Global), spot);
            own.id = id.to_string();
            sheet.symbols.push(own);
        }
        let mut named = sheet.clone();
        sheet.symbols.remove(0);
        let supplies = sheet.cut(at(12, 10), "").supplies.into_iter();
        let supplies: Vec<String> = supplies.map(|own| own.id).collect();
        assert_eq!(supplies, ["flag", "ground"]);
        assert_eq!(sheet, Sheet::default());
        // Something elsewhere can have the same name.
        named.symbols.remove(0);
        named.labels = vec![label(LabelKind::Local, "MID", at(18, 10))];
        assert!(named.cut(at(12, 10), "").supplies.is_empty());
        assert_eq!((named.symbols.len(), named.wires.len()), (2, 2));
    }

    #[test]
    fn supply_symbols_and_marks_go_with_the_pin() {
        let mut ground = symbol("#PWR1", "GND", &supply(Power::Global), at(12, 12));
        ground.id = "ground".to_string();
        let mut sheet = Sheet {
            symbols: vec![ground],
            wires: vec![wire(at(12, 10), at(12, 12))],
            no_connects: vec![junction(at(8, 10))],
            ..Sheet::default()
        };
        assert_eq!(sheet.cut(at(12, 10), "").supplies.len(), 1);
        sheet.cut(at(8, 10), "");
        assert_eq!(sheet, Sheet::default());
    }
}

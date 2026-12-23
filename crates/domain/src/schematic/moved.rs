//! Things of a sheet at another place.

use std::collections::HashMap;

use super::place::Spot;
use super::{Identified, Label, Mark, Note, NoteKind, Sheet, SheetBox, Symbol, Wire};

/// Something that has a place on a sheet.
pub trait Placed: Clone + PartialEq {
    /// A point that goes where it goes.
    fn spot(&self) -> Spot;

    /// Moves it with everything that belongs to it.
    fn shift(&mut self, by: Spot);

    /// How far it was moved. None when something else is different too.
    fn moved_from(&self, was: &Self) -> Option<Spot> {
        let by = self.spot() - was.spot();
        let mut there = was.clone();
        there.shift(by);
        (there == *self).then_some(by)
    }
}

impl Placed for Symbol {
    fn spot(&self) -> Spot {
        self.at
    }

    fn shift(&mut self, by: Spot) {
        *self = self.moved(by);
    }
}

impl Placed for Wire {
    fn spot(&self) -> Spot {
        self.ends[0]
    }

    fn shift(&mut self, by: Spot) {
        self.ends = self.ends.map(|end| end + by);
    }
}

impl Placed for Mark {
    fn spot(&self) -> Spot {
        self.at
    }

    fn shift(&mut self, by: Spot) {
        self.at += by;
    }
}

impl Placed for Label {
    fn spot(&self) -> Spot {
        self.at
    }

    fn shift(&mut self, by: Spot) {
        self.at += by;
    }
}

impl Placed for SheetBox {
    fn spot(&self) -> Spot {
        self.area.min
    }

    fn shift(&mut self, by: Spot) {
        self.area = self.area.moved(by);
        self.pins.iter_mut().for_each(|pin| pin.at += by);
        self.fields.iter_mut().for_each(|field| field.at += by);
    }
}

impl Placed for Note {
    fn spot(&self) -> Spot {
        self.area.min
    }

    fn shift(&mut self, by: Spot) {
        self.area = self.area.moved(by);
        if let NoteKind::Text { at, .. } = &mut self.kind {
            *at += by;
        }
    }
}

impl Sheet {
    /// All that is on the sheet somewhere else.
    pub(super) fn moved(mut self, by: Spot) -> Self {
        fn shift<T: Placed>(things: &mut [T], by: Spot) {
            things.iter_mut().for_each(|thing| thing.shift(by));
        }
        shift(&mut self.symbols, by);
        shift(&mut self.wires, by);
        shift(&mut self.junctions, by);
        shift(&mut self.no_connects, by);
        shift(&mut self.labels, by);
        shift(&mut self.boxes, by);
        shift(&mut self.notes, by);
        self
    }

    /// Puts what is on another one onto this one.
    pub(super) fn add(&mut self, other: Self) {
        self.symbols.extend(other.symbols);
        self.wires.extend(other.wires);
        self.junctions.extend(other.junctions);
        self.no_connects.extend(other.no_connects);
        self.labels.extend(other.labels);
        self.boxes.extend(other.boxes);
        self.notes.extend(other.notes);
    }

    /// Gives its things the order that they have on another sheet. Others come
    /// after them.
    pub(super) fn sort_like(&mut self, other: &Self) {
        fn sort<T: Identified>(things: &mut [T], others: &[T]) {
            let places = others.iter().enumerate();
            let places: HashMap<&str, usize> =
                places.map(|(place, other)| (other.id(), place)).collect();
            things.sort_by_key(|own| places.get(own.id()).copied().unwrap_or(usize::MAX));
        }
        sort(&mut self.symbols, &other.symbols);
        sort(&mut self.wires, &other.wires);
        sort(&mut self.junctions, &other.junctions);
        sort(&mut self.no_connects, &other.no_connects);
        sort(&mut self.labels, &other.labels);
        sort(&mut self.boxes, &other.boxes);
        sort(&mut self.notes, &other.notes);
    }

    /// How far each thing was moved since the sheet was as `before`, by its id.
    /// Those that are new or changed in another way are not in it.
    pub(super) fn moves_since<'a>(&'a self, before: &'a Self) -> HashMap<&'a str, Spot> {
        fn add<'a, T: Identified + Placed>(
            before: &'a [T],
            now: &'a [T],
            found: &mut HashMap<&'a str, Spot>,
        ) {
            let before = before.iter().map(|was| (was.id(), was));
            let before: HashMap<&str, &T> = before.collect();
            found.extend(now.iter().filter_map(|own| {
                let was = before.get(own.id())?;
                Some((own.id(), own.moved_from(was)?))
            }));
        }
        let mut found = HashMap::new();
        add(&before.symbols, &self.symbols, &mut found);
        add(&before.wires, &self.wires, &mut found);
        add(&before.junctions, &self.junctions, &mut found);
        add(&before.no_connects, &self.no_connects, &mut found);
        add(&before.labels, &self.labels, &mut found);
        add(&before.boxes, &self.boxes, &mut found);
        add(&before.notes, &self.notes, &mut found);
        found
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_sheet::*;
    use super::super::*;

    #[test]
    fn a_thing_takes_all_of_its_places_along() {
        let style = Style::aligned(Align::Start, Align::Centre);
        let old = Sheet {
            symbols: vec![symbol(
                "R1",
                "10k",
                &part("Device:R", &["1"], &["2"]),
                at(10, 10),
            )],
            wires: vec![wire(at(12, 10), at(20, 10))],
            junctions: vec![junction(at(15, 10))],
            labels: vec![label(LabelKind::Local, "MID", at(13, 10))],
            boxes: vec![sheet_box("Sub", &[("IN", at(0, 4))])],
            notes: vec![Note::text("words".to_string(), "Input", at(5, 5), style)],
            ..Sheet::default()
        };
        let by = at(3, -2);
        let new = old.clone().moved(by);
        let moves = new.moves_since(&old);
        assert_eq!(moves.len(), 6);
        assert!(moves.values().all(|own| *own == by));
        assert_eq!(new.boxes[0].pins[0].at, at(3, 2));
        assert_eq!(
            new.symbols[0].fields[1].at,
            old.symbols[0].fields[1].at + by
        );
        // Something else that changes is more than a move.
        let mut other = new.clone();
        other.wires[0].ends[1] += by;
        other.symbols[0].set("Value", "22k");
        assert_eq!(other.moves_since(&old).len(), 4);
        // The old order comes back, and new things stay at the end.
        let mut mixed = old.clone();
        mixed.wires.insert(0, wire(at(1, 1), at(2, 1)));
        mixed.wires.insert(0, wire(at(3, 3), at(4, 3)));
        mixed.sort_like(&old);
        assert_eq!(mixed.wires[0], old.wires[0]);
        assert_eq!(mixed.wires[1].ends[0], at(3, 3));
    }
}

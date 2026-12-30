//! The boxes of the sheets below: their size, and places for their pins.

use std::collections::BTreeMap;

use super::drawn::{Look, Owner};
use super::font::{shown, Align, Style};
use super::place::{units, Area, Spot, Way, GRID};
use super::rules::TEXT_GAP;
use super::{Field, LabelShape, SheetBox, SheetPin};
use crate::variant::Fitting;

/// Pins are this far from each other, and from the corners of the box.
const STEP: i64 = 2 * GRID;

/// The smallest box, and the smallest gap between two of them.
const LEAST_WIDTH: i64 = 10 * STEP;
const LEAST_ROWS: usize = 3;
const LEAST_GAP: i64 = 6 * STEP;

/// A row of boxes is not wider than this, so that it fits on A4 with labels on
/// both sides.
const ROW: i64 = 2_200_000;

/// Between two rows of boxes.
const ROW_GAP: i64 = 8 * STEP;

/// The field of a box that says what the sheet is for.
const DESCRIPTION: &str = "Description";

/// A box for a new sheet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewBox {
    pub id: String,
    pub name: String,
    pub file: String,
    /// See [`SheetBox::describe`].
    pub description: String,
    pub pins: Vec<NewPin>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewPin {
    pub id: String,
    pub name: String,
    pub shape: LabelShape,
    /// Pins of two boxes with the same number are connected.
    pub net: usize,
}

/// Where a pin of a box is best: on the side that faces the other end of its net,
/// and at the height of the pin there.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Across {
    pub side: Way,
    pub y: Option<i64>,
}

/// The size of a box and the places of its pins, as somebody wants them.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BoxShape {
    /// Width and height. The box gets larger when its pins need more room.
    pub size: Option<Spot>,
    /// The names of the pins on the left and on the right side, from top to bottom.
    /// The others stay on their side, below these.
    pub sides: [Vec<String>; 2],
}

/// The pins on the left and on the right side of a box, from top to bottom.
type Sides<'a> = [Vec<&'a NewPin>; 2];

/// Places boxes from left to right with their upper edges on one line, and goes
/// on below when a row is full. Pins that connect two neighbours are on the
/// sides that face each other, so that straight lines can join them.
pub fn in_rows(boxes: &[NewBox]) -> Vec<SheetBox> {
    let mut sides: Vec<Sides> = boxes.iter().map(|_| Sides::default()).collect();
    for index in 1..boxes.len() {
        for pin in &boxes[index - 1].pins {
            let mut others = boxes[index].pins.iter();
            let other = others.find(|other| other.net == pin.net);
            let is_placed = sides[index - 1][0].contains(&pin);
            if let Some(other) = other.filter(|_| !is_placed) {
                sides[index - 1][1].push(pin);
                sides[index][0].push(other);
            }
        }
    }
    // How many rows of each side face the next box.
    let facing: Vec<usize> = sides.iter().map(|sides| sides[1].len()).collect();
    for (own, sides) in boxes.iter().zip(&mut sides) {
        for pin in &own.pins {
            if !sides.iter().any(|side| side.contains(&pin)) {
                sides[usize::from(side_of(pin.shape) == Way::Right)].push(pin);
            }
        }
    }

    let mut corner = Spot::default();
    let mut lowest = 0;
    let mut placed: Vec<SheetBox> = Vec::new();
    for (index, own) in boxes.iter().enumerate() {
        let [left, right] = &sides[index];
        let rows = left.len().max(right.len()).max(LEAST_ROWS) as i64;
        let size = Spot::new(width(own, &sides[index]), (rows + 1) * STEP);
        if index > 0 {
            corner.x += gap(&sides[index - 1][1], left, facing[index - 1]);
        }
        if corner.x > 0 && corner.x + size.x > ROW {
            corner = Spot::new(0, lowest + ROW_GAP);
        }
        let mut new = SheetBox {
            id: own.id.clone(),
            name: own.name.clone(),
            file: own.file.clone(),
            area: Area::between(corner, corner + size),
            pins: Vec::new(),
            fields: Vec::new(),
            fitting: Fitting::default(),
            variants: BTreeMap::new(),
        };
        new.fields = new.usual_fields().into();
        new.describe(&own.description);
        for (side, out) in [(left, Way::Left), (right, Way::Right)] {
            for (row, pin) in side.iter().enumerate() {
                let x = if out == Way::Left { 0 } else { size.x };
                new.pins.push(SheetPin {
                    id: pin.id.clone(),
                    name: pin.name.clone(),
                    shape: pin.shape,
                    at: corner + Spot::new(x, (row as i64 + 1) * STEP),
                    out,
                    size: Style::SIZE,
                });
            }
        }
        corner.x += size.x;
        lowest = lowest.max(corner.y + size.y);
        placed.push(new);
    }
    placed
}

/// Signals go from left to right.
fn side_of(shape: LabelShape) -> Way {
    if shape == LabelShape::Input {
        Way::Left
    } else {
        Way::Right
    }
}

fn rounded_up(length: i64) -> i64 {
    (length + STEP - 1).div_euclid(STEP) * STEP
}

fn length(text: &str) -> i64 {
    Style::aligned(Align::Start, Align::End).ink(text).width()
}

fn longest<'a>(pins: impl IntoIterator<Item = &'a &'a NewPin>) -> i64 {
    let lengths = pins.into_iter().map(|pin| length(&pin.name));
    lengths.max().unwrap_or(0)
}

/// Wide enough for the names of all pins, and for the texts above and below it.
fn width(own: &NewBox, [left, right]: &Sides) -> i64 {
    // The arrow in front of each name, and room between the two sides.
    let pins = longest(left) + longest(right) + 4 * Style::SIZE + STEP;
    let texts = [&own.name, &file_text(&own.file), &own.description];
    let texts = texts.map(|text| length(text));
    rounded_up(texts.into_iter().fold(pins, i64::max)).max(LEAST_WIDTH)
}

/// Room for a label on each line between two boxes, or for one at each end where
/// there is no line.
fn gap(right: &[&NewPin], left: &[&NewPin], facing: usize) -> i64 {
    let on_lines = longest(&right[..facing]);
    let beside = longest(&right[facing..]) + longest(&left[facing..]);
    rounded_up(on_lines.max(beside) + 2 * STEP).max(LEAST_GAP)
}

pub(super) fn file_text(file: &str) -> String {
    format!("File: {file}")
}

impl NewBox {
    /// The box with its corner at a place. `across` says for each pin where it is
    /// best.
    pub fn at(&self, corner: Spot, across: &[Option<Across>]) -> SheetBox {
        let mut pins: Vec<(&NewPin, Option<Across>)> =
            self.pins.iter().zip(across.iter().copied()).collect();
        let height = |across: &Option<Across>| across.and_then(|own| own.y);
        // The others take the rows that are left.
        pins.sort_by_key(|(_, across)| height(across).map_or((true, 0), |y| (false, y)));
        let mut sides = Sides::default();
        for (pin, across) in &pins {
            let side = across.map_or(side_of(pin.shape), |own| own.side);
            sides[usize::from(side == Way::Right)].push(pin);
        }
        let rows = sides[0].len().max(sides[1].len()).max(LEAST_ROWS) as i64;
        let heights = pins.iter().filter_map(|(_, across)| height(across));
        let lowest = heights.max().map_or(0, |y| rounded_up(y - corner.y));
        let size = Spot::new(width(self, &sides), (rows * STEP).max(lowest) + STEP);
        let mut own = SheetBox {
            id: self.id.clone(),
            name: self.name.clone(),
            file: self.file.clone(),
            area: Area::between(corner, corner + size),
            pins: Vec::new(),
            fields: Vec::new(),
            fitting: Fitting::default(),
            variants: BTreeMap::new(),
        };
        own.fields = own.usual_fields().into();
        own.describe(&self.description);
        for (pin, across) in pins {
            own.add_pin(pin, across);
        }
        own
    }

    /// The box to the right of another one. `across` has the heights of the pins
    /// that both share.
    pub fn beside(&self, other: &SheetBox, across: &[Option<Across>]) -> SheetBox {
        let left =
            self.pins.iter().zip(across).filter(|(pin, across)| {
                across.map_or(side_of(pin.shape), |own| own.side) == Way::Left
            });
        let left: Vec<&NewPin> = left.map(|(pin, _)| pin).collect();
        let heights = across.iter().filter_map(|own| own.as_ref()?.y);
        let first = heights.min().unwrap_or(other.area.min.y);
        // Beside a high box it stands where the pins are.
        let is_near_top = first - other.area.min.y <= LEAST_ROWS as i64 * STEP;
        let top = if is_near_top {
            other.area.min.y
        } else {
            first - STEP
        };
        let room = rounded_up(longest(&left) + 2 * STEP).max(LEAST_GAP);
        let x = other.area.max.x + room;
        self.at(Spot::new(x, top).on_grid(), across)
    }
}

impl SheetBox {
    /// Its name over the box and its file below, as KiCad places them.
    fn usual_fields(&self) -> [Field; 2] {
        let Area { min, max } = self.area;
        let field = |name: &str, value: &str, y: i64, down: Align| Field {
            name: name.to_string(),
            value: value.to_string(),
            at: Spot::new(min.x, y),
            is_vertical: false,
            style: Style::aligned(Align::Start, down),
            hidden: false,
            shows_name: false,
        };
        [
            field("Sheetname", &self.name, min.y - units(0.7116), Align::End),
            field("Sheetfile", &self.file, max.y + units(0.5846), Align::Start),
        ]
    }

    /// Says in one line what the sheet is for. KiCad shows such a field of a sheet
    /// and moves it with the box. It stands below the name of the file.
    pub fn describe(&mut self, text: &str) {
        let mut fields = self.fields.iter_mut();
        if let Some(own) = fields.find(|field| field.name == DESCRIPTION) {
            own.value = text.to_string();
        } else if !text.is_empty() {
            let [_, file] = self.usual_fields();
            self.fields.push(Field {
                name: DESCRIPTION.to_string(),
                value: text.to_string(),
                at: file.at + Spot::new(0, file.style.line()),
                ..file
            });
        }
    }

    pub fn description(&self) -> &str {
        let mut fields = self.fields.iter();
        let own = fields.find(|field| field.name == DESCRIPTION);
        own.map_or("", |field| &field.value)
    }

    /// What it takes up with a label at each of its pins.
    pub(super) fn with_labels(&self) -> Area {
        let parts = self.drawn(Owner::Box(0)).parts.into_iter();
        let own = parts.fold(self.area, |all, (_, area)| all.with(area));
        let labels = self.pins.iter().map(|pin| {
            let far = length(&pin.name) + STEP;
            let far = if pin.out == Way::Left { -far } else { far };
            Area::between(pin.at, pin.at + Spot::new(far, 0))
        });
        labels.fold(own, Area::with)
    }

    /// Gives it another size and its pins other places. Its upper left corner
    /// stays.
    pub fn shape(&mut self, shape: &BoxShape) {
        let first = (self.area.min + Spot::new(0, STEP)).on_grid().y;
        let is_called = |pin: &SheetPin, name: &String| shown(&pin.name) == *name;
        let mut longest = 0;
        let mut lowest = first + (LEAST_ROWS as i64 - 1) * STEP;
        let size = shape.size.map(Spot::on_grid);
        let bottom = size.map_or(self.area.max.y, |size| self.area.min.y + size.y);
        for (names, out) in shape.sides.iter().zip([Way::Left, Way::Right]) {
            let place_of = |pin: &SheetPin| names.iter().position(|name| is_called(pin, name));
            let others = shape.sides.iter().flatten();
            let others: Vec<&String> = others.filter(|name| !names.contains(name)).collect();
            let is_here = |pin: &SheetPin| {
                let is_elsewhere = others.iter().any(|name| is_called(pin, name));
                place_of(pin).is_some() || (pin.out == out && !is_elsewhere)
            };
            let own = self.pins.iter().enumerate().filter(|(_, pin)| is_here(pin));
            let mut own: Vec<usize> = own.map(|(index, _)| index).collect();
            own.sort_by_key(|index| {
                let pin = &self.pins[*index];
                (place_of(pin).unwrap_or(usize::MAX), pin.at.y)
            });
            let fits = |index: &usize| self.pins[*index].at.y <= bottom - STEP;
            let is_as_before = names.is_empty() && own.iter().all(fits);
            for (row, index) in own.iter().enumerate() {
                let pin = &mut self.pins[*index];
                pin.out = out;
                if !is_as_before {
                    pin.at.y = first + row as i64 * STEP;
                }
                lowest = lowest.max(pin.at.y);
            }
            let lengths = own.iter().map(|index| length(&self.pins[*index].name));
            longest += lengths.max().unwrap_or(0);
        }
        let old = self.area.max;
        // The arrow in front of each name, and room between the two sides.
        let least = rounded_up(longest + 4 * Style::SIZE + STEP);
        let width = size.map_or(self.area.width(), |size| size.x);
        self.area.max.x = self.area.min.x + width.max(least);
        let least = lowest + STEP;
        self.area.max.y = if size.is_some() { bottom } else { old.y }.max(least);
        for pin in &mut self.pins {
            match pin.out {
                Way::Left => pin.at.x = self.area.min.x,
                Way::Right => pin.at.x = self.area.max.x,
                Way::Up => {}
                Way::Down => pin.at.y = self.area.max.y,
            }
        }
        let by = self.area.max.y - old.y;
        for field in self.fields.iter_mut().filter(|field| field.at.y >= old.y) {
            field.at.y += by;
        }
    }

    /// Adds a pin where it is best, or otherwise where the box has room for it. It
    /// makes the box higher when there is none.
    pub fn add_pin(&mut self, pin: &NewPin, across: Option<Across>) {
        let side = across.map_or(side_of(pin.shape), |own| own.side);
        let is_inside = |y: &i64| *y > self.area.min.y && *y < self.area.max.y && y % GRID == 0;
        let best = across.and_then(|own| own.y).filter(is_inside);
        let first = (self.area.min + Spot::new(0, STEP)).on_grid().y;
        let rows = |to: i64| {
            (0..)
                .map(move |row| first + row * STEP)
                .take_while(move |y| *y < to)
        };
        let place = |out: Way, y: i64| SheetPin {
            id: pin.id.clone(),
            name: pin.name.clone(),
            shape: pin.shape,
            at: if out == Way::Left {
                Spot::new(self.area.min.x, y)
            } else {
                Spot::new(self.area.max.x, y)
            },
            out,
            size: Style::SIZE,
        };
        let ways = [side, side.back()].into_iter();
        let inside = ways.flat_map(|out| rows(self.area.max.y - GRID).map(move |y| (out, y)));
        let below = rows(i64::MAX).map(|y| (side, y));
        let best = best.into_iter().map(|y| (side, y));
        let mut places = best
            .chain(inside)
            .chain(below)
            .map(|(out, y)| place(out, y));
        let Some(new) = places.find(|new| self.has_room(new)) else {
            return;
        };
        while self.area.max.y < new.at.y + STEP {
            self.grow();
        }
        self.pins.push(new);
    }

    fn has_room(&self, pin: &SheetPin) -> bool {
        let is_beside =
            |other: &SheetPin| other.at.x == pin.at.x && (other.at.y - pin.at.y).abs() < STEP;
        let mut alone = SheetBox {
            pins: vec![pin.clone()],
            fields: Vec::new(),
            ..self.clone()
        };
        let texts = |sheet: &SheetBox| -> Vec<Area> {
            let parts = sheet.drawn(Owner::Box(0)).parts.into_iter();
            let texts = parts.filter(|(look, _)| matches!(look, Look::Text(_)));
            texts.map(|(_, area)| area).collect()
        };
        let own = texts(&alone);
        alone.pins.clone_from(&self.pins);
        let others = texts(&alone);
        let is_free = |own: &Area| {
            !others
                .iter()
                .any(|other| own.grown(TEXT_GAP).overlaps(*other))
        };
        !self.pins.iter().any(is_beside) && own.iter().all(is_free)
    }

    /// One step higher, with the texts that stand below it.
    fn grow(&mut self) {
        let bottom = self.area.max.y;
        self.area.max.y += STEP;
        for field in self.fields.iter_mut().filter(|field| field.at.y >= bottom) {
            field.at.y += STEP;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_sheet::at;
    use super::super::*;
    use super::*;

    /// A box with pins `name:shape:net`.
    fn new(name: &str, pins: &[&str]) -> NewBox {
        let pins = pins.iter().map(|pin| {
            let words: Vec<&str> = pin.split(':').collect();
            NewPin {
                id: format!("{name}-{}", words[0]),
                name: words[0].to_string(),
                shape: LabelShape::parse(words[1]).unwrap(),
                net: words[2].parse().unwrap(),
            }
        });
        NewBox {
            id: name.to_string(),
            name: name.to_string(),
            file: format!("{name}.kicad_sch"),
            description: String::new(),
            pins: pins.collect(),
        }
    }

    fn sheet(boxes: Vec<SheetBox>) -> Sheet {
        Sheet {
            boxes,
            ..Sheet::default()
        }
    }

    fn broken(sheet: &Sheet) -> Vec<Flaw> {
        let flaws = flaws(sheet, "").into_iter();
        flaws
            .filter(|flaw| flaw.kind != FlawKind::Outside)
            .collect()
    }

    #[test]
    fn neighbours_face_each_other_with_the_pins_they_share() {
        let boxes = in_rows(&[
            new("Power", &["PGOOD:output:1", "EN:input:2"]),
            new(
                "MCU",
                &["EN:output:2", "USB_DP:bidirectional:3", "PGOOD:input:1"],
            ),
            new("USB", &["USB_DP:bidirectional:3", "PGOOD:input:1"]),
        ]);
        let pin = |index: usize, name: &str| {
            let sheet: &SheetBox = &boxes[index];
            let pin = sheet.pins.iter().find(|pin| pin.name == name).unwrap();
            (pin.out, pin.at.y - sheet.area.min.y)
        };
        assert_eq!(pin(0, "PGOOD"), (Way::Right, STEP));
        assert_eq!(pin(1, "PGOOD"), (Way::Left, STEP));
        assert_eq!(pin(0, "EN"), (Way::Right, 2 * STEP));
        assert_eq!(pin(1, "EN"), (Way::Left, 2 * STEP));
        assert_eq!(pin(1, "USB_DP"), (Way::Right, STEP));
        assert_eq!(pin(2, "USB_DP"), (Way::Left, STEP));
        // On the second box it is on the other side already.
        assert_eq!(pin(2, "PGOOD"), (Way::Left, 2 * STEP));
        assert!(boxes.iter().all(|sheet| sheet.area.min.y == 0));
        assert_eq!(broken(&sheet(boxes)), []);
    }

    #[test]
    fn a_box_is_as_wide_as_its_description() {
        let text = "3.3 V for all sheets, from the 5 V of USB-C";
        let power = NewBox {
            description: text.to_string(),
            ..new("Power", &["PGOOD:output:1"])
        };
        let mut boxes = in_rows(&[power, new("MCU", &["PGOOD:input:1"])]);
        assert_eq!([boxes[0].description(), boxes[1].description()], [text, ""]);
        // The name of the file is over it, one line higher.
        let parts = boxes[0].drawn(Owner::Box(0)).parts;
        let area = |wanted: &str| {
            let mut texts = parts.iter();
            let own = texts.find(|(look, _)| *look == Look::Text(wanted.to_string()));
            own.unwrap().1
        };
        let (file, own) = (area("File: Power.kicad_sch"), area(text));
        assert!(own.min.y > file.max.y && own.max.x < boxes[0].area.max.x);
        // Another text goes to the same place.
        boxes[0].describe("Makes 3.3 V");
        assert_eq!(boxes[0].fields.len(), 3);
        assert_eq!(boxes[0].description(), "Makes 3.3 V");
        assert_eq!(broken(&sheet(boxes)), []);
    }

    #[test]
    fn a_full_row_goes_on_below() {
        let many: Vec<NewBox> = (0..7)
            .map(|index| new(&format!("Channel{index}"), &["OUT:output:1"]))
            .collect();
        let boxes = in_rows(&many);
        assert!(boxes[6].area.min.y > boxes[0].area.max.y);
        assert!(boxes.iter().all(|sheet| sheet.area.max.x <= ROW));
        assert_eq!(broken(&sheet(boxes)), []);
    }

    #[test]
    fn a_box_beside_another_has_its_pins_across() {
        // One box with the pins at its upper end, and a high one with them below.
        for first in [1, 12] {
            let nets = (0..first).map(|index| format!("P{index}:output:{}", index + 10));
            let nets: Vec<String> = nets.collect();
            let mut pins: Vec<&str> = nets.iter().skip(1).map(String::as_str).collect();
            pins.extend(["SDA:bidirectional:1", "SCL:bidirectional:2"]);
            let other = in_rows(&[new("MCU", &pins)]).remove(0);
            let sensor = new(
                "Sensor",
                &[
                    "INT:output:4",
                    "SCL:input:2",
                    "ADDR:input:5",
                    "SDA:bidirectional:1",
                ],
            );
            let height = |name: &str| {
                let mut pins = other.pins.iter();
                pins.find(|pin| pin.name == name).map(|pin| pin.at.y)
            };
            let across = sensor.pins.iter().map(|pin| {
                let y = height(&pin.name);
                y.is_some().then_some(Across { side: Way::Left, y })
            });
            let own = sensor.beside(&other, &across.collect::<Vec<_>>());
            let pin = |name: &str| own.pins.iter().find(|pin| pin.name == name).unwrap();
            for name in ["SDA", "SCL"] {
                assert_eq!(pin(name).out, Way::Left);
                assert_eq!(Some(pin(name).at.y), height(name));
            }
            assert_eq!((pin("INT").out, pin("ADDR").out), (Way::Right, Way::Left));
            assert_eq!(own.area.min.y == other.area.min.y, first == 1);
            assert!(own.area.min.x > other.area.max.x);
            assert_eq!(own.area.height(), 4 * STEP);
            assert_eq!(broken(&sheet(vec![other, own])), []);
        }
    }

    #[test]
    fn a_pin_goes_into_a_gap_or_makes_the_box_higher() {
        let mut boxes = in_rows(&[new("Old", &["A:input:1", "B:input:2", "C:output:3"])]);
        let own = &mut boxes[0];
        let height = own.area.height();
        let pin = |name: &str, shape: LabelShape| NewPin {
            id: name.to_string(),
            name: name.to_string(),
            shape,
            net: 9,
        };
        own.add_pin(&pin("D", LabelShape::Input), None);
        assert_eq!((own.pins[3].out, own.pins[3].at), (Way::Left, at(0, 3)));
        assert_eq!(own.area.height(), height);
        for index in 0..4 {
            own.add_pin(&pin(&format!("E{index}"), LabelShape::Output), None);
        }
        assert!(own.area.height() > height);
        assert_eq!(broken(&sheet(boxes)), []);
    }
}

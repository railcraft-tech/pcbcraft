//! What is drawn on a page and where. The distances are those of KiCad.

use super::boxes::file_text;
use super::font::{shown, Align, Style};
use super::moved::Placed;
use super::nets::unit_letter;
use super::place::{Area, Spot, Way};
use super::symbol::{Field, LibSymbol, PlacedPin, Symbol};
use super::{Label, LabelKind, LabelShape, Mark, NoteKind, Sheet, SheetBox, Wire, WireKind, GRID};

/// A thing of a page as it is drawn.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Drawn {
    pub owner: Owner,
    pub parts: Vec<(Look, Area)>,
    /// Where other things connect to it.
    pub joints: Vec<Spot>,
}

/// A thing of a sheet, by its place in the lists of the sheet.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Owner {
    Symbol(usize),
    /// A symbol, and which of its fields.
    Field(usize, usize),
    Wire(usize),
    Junction(usize),
    NoConnect(usize),
    Label(usize),
    Box(usize),
    Note(usize),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Look {
    Text(String),
    /// The drawing of a part, the box of a sheet.
    Body,
    /// The drawing of a supply symbol, the outline of a label, the slanted piece
    /// between a wire and a bus.
    Sign,
    /// A wire or a pin. The area has no width.
    Line,
    /// A junction or a no-connect mark.
    Mark,
    /// A rectangle that other things may be inside of.
    Frame,
    /// Another outline like that.
    Outline,
}

/// Everything on the page with a path.
pub fn drawn(sheet: &Sheet, path: &str) -> Vec<Drawn> {
    let mut found = Vec::new();
    for (index, symbol) in sheet.symbols.iter().enumerate() {
        found.extend(symbol.drawn(index, path));
    }
    for (index, wire) in sheet.wires.iter().enumerate() {
        found.push(wire.drawn(Owner::Wire(index)));
    }
    for (index, mark) in sheet.junctions.iter().enumerate() {
        found.push(mark.drawn(Owner::Junction(index)));
    }
    for (index, mark) in sheet.no_connects.iter().enumerate() {
        found.push(mark.drawn(Owner::NoConnect(index)));
    }
    for (index, label) in sheet.labels.iter().enumerate() {
        found.push(label.drawn(Owner::Label(index)));
    }
    for (index, sheet_box) in sheet.boxes.iter().enumerate() {
        found.push(sheet_box.drawn(Owner::Box(index)));
    }
    for (index, note) in sheet.notes.iter().enumerate() {
        let look = match &note.kind {
            NoteKind::Text { text, .. } => Look::Text(text.clone()),
            NoteKind::Frame => Look::Frame,
            NoteKind::Shape | NoteKind::RuleArea => Look::Outline,
            NoteKind::Picture => Look::Body,
        };
        found.push(Drawn {
            owner: Owner::Note(index),
            parts: vec![(look, note.area)],
            joints: Vec::new(),
        });
    }
    found
}

impl Drawn {
    /// The box around all of it.
    pub fn area(&self) -> Option<Area> {
        let areas = self.parts.iter().map(|(_, area)| *area);
        areas.reduce(Area::with)
    }
}

impl Wire {
    pub fn drawn(&self, owner: Owner) -> Drawn {
        let [from, to] = self.ends;
        let look = match self.kind {
            WireKind::Entry => Look::Sign,
            WireKind::Wire | WireKind::Bus => Look::Line,
        };
        Drawn {
            owner,
            parts: vec![(look, Area::between(from, to))],
            joints: vec![from, to],
        }
    }
}

impl Mark {
    pub fn drawn(&self, owner: Owner) -> Drawn {
        let radius = match owner {
            Owner::NoConnect(_) => GRID / 2,
            _ => 4_572,
        };
        Drawn {
            owner,
            parts: vec![(Look::Mark, Area::between(self.at, self.at).grown(radius))],
            joints: vec![self.at],
        }
    }
}

impl Sheet {
    /// KiCad's id of a thing. A field has that of its symbol.
    pub fn id_of(&self, owner: Owner) -> &str {
        match owner {
            Owner::Symbol(index) | Owner::Field(index, _) => &self.symbols[index].id,
            Owner::Wire(index) => &self.wires[index].id,
            Owner::Junction(index) => &self.junctions[index].id,
            Owner::NoConnect(index) => &self.no_connects[index].id,
            Owner::Label(index) => &self.labels[index].id,
            Owner::Box(index) => &self.boxes[index].id,
            Owner::Note(index) => &self.notes[index].id,
        }
    }

    /// The point that a thing is known by.
    pub fn spot_of(&self, owner: Owner) -> Spot {
        match owner {
            Owner::Symbol(index) => self.symbols[index].spot(),
            Owner::Field(index, field) => self.symbols[index].fields[field].at,
            Owner::Wire(index) => self.wires[index].spot(),
            Owner::Junction(index) => self.junctions[index].spot(),
            Owner::NoConnect(index) => self.no_connects[index].spot(),
            Owner::Label(index) => self.labels[index].spot(),
            Owner::Box(index) => self.boxes[index].spot(),
            Owner::Note(index) => self.notes[index].spot(),
        }
    }

    /// What a thing is called in a message.
    pub fn name_of(&self, owner: Owner, path: &str) -> String {
        let part = |index: usize| {
            let symbol = &self.symbols[index];
            if symbol.lib.power.is_some() {
                format!("the symbol {}", shown(symbol.value()))
            } else {
                symbol.reference(path).to_string()
            }
        };
        match owner {
            Owner::Symbol(index) => part(index),
            Owner::Field(index, field) => {
                let name = self.symbols[index].fields[field].name.to_lowercase();
                format!("the {name} of {}", part(index))
            }
            Owner::Wire(_) => "a line".to_string(),
            Owner::Junction(_) => "a junction".to_string(),
            Owner::NoConnect(_) => "a no-connect mark".to_string(),
            Owner::Label(index) => format!("the label {}", shown(&self.labels[index].text)),
            Owner::Box(index) => format!("the sheet {}", self.boxes[index].name),
            Owner::Note(index) => match &self.notes[index].kind {
                NoteKind::Text { text, .. } => {
                    let line = text.lines().next().unwrap_or_default();
                    format!("the text \"{line}\"")
                }
                NoteKind::Frame => "a frame".to_string(),
                NoteKind::Shape => "a drawing".to_string(),
                NoteKind::RuleArea => "a rule area".to_string(),
                NoteKind::Picture => "a picture or table".to_string(),
            },
        }
    }
}

/// A text beside a point: `across` says which end of it is there.
fn text_at(text: &str, style: Style, is_vertical: bool, at: Spot) -> (Look, Area) {
    let ink = style.ink(text);
    let ink = if is_vertical { ink.turned() } else { ink };
    (Look::Text(text.to_string()), ink.moved(at))
}

/// Between a pin and the text over it, without the pen.
const PIN_TEXT_GAP: i64 = 2_032;

/// The end of a text that is at its start when it goes a way. Texts read to the
/// right or upward.
fn near_end(way: Way) -> Align {
    match way {
        Way::Right | Way::Up => Align::Start,
        Way::Left | Way::Down => Align::End,
    }
}

impl Symbol {
    /// What the symbol looks like on the page with a path, and then each of the
    /// fields that are shown. `index` is its place in the list of the sheet.
    pub fn drawn(&self, index: usize, path: &str) -> Vec<Drawn> {
        let mut found = vec![self.drawn_body(index, path)];
        for (field_index, field) in self.fields.iter().enumerate() {
            if let Some(text) = self.shown_text(field, path) {
                found.push(Drawn {
                    owner: Owner::Field(index, field_index),
                    parts: vec![self.drawn_field(field, &text)],
                    joints: Vec::new(),
                });
            }
        }
        found
    }

    /// The symbol without its fields.
    pub fn drawn_body(&self, index: usize, path: &str) -> Drawn {
        let unit = self.unit_on(path);
        let look = if self.is_part() {
            Look::Body
        } else {
            Look::Sign
        };
        let bodies = self.lib.bodies(unit, self.style).into_iter();
        let bodies = bodies.map(|body| (look.clone(), self.turn.area(body).moved(self.at)));
        let mut parts: Vec<(Look, Area)> = bodies.collect();
        for pin in self.pins_of(unit).filter(|pin| !pin.pin.hidden) {
            let end = pin.at + pin.out.back().step().times(pin.pin.length);
            parts.push((Look::Line, Area::between(pin.at, end)));
            parts.extend(texts_of_pin(&self.lib, pin));
        }
        Drawn {
            owner: Owner::Symbol(index),
            parts,
            joints: self.pins_of(unit).map(|pin| pin.at).collect(),
        }
    }

    /// The text of a field on a page, if it is shown.
    pub fn shown_text(&self, field: &Field, path: &str) -> Option<String> {
        let mut field = field.clone();
        if field.name == "Reference" {
            field.value = self.reference(path).to_string();
            if self.lib.units() > 1 {
                field.value.push_str(&unit_letter(self.unit_on(path)));
            }
        }
        (!field.hidden && !field.value.is_empty()).then(|| shown(&field.text()))
    }

    /// KiCad turns and mirrors the box of the text with the symbol, and then
    /// writes the text into the middle of the box, readable.
    pub fn drawn_field(&self, field: &Field, text: &str) -> (Look, Area) {
        let block = field.style.block(text);
        let block = if field.is_vertical {
            block.turned()
        } else {
            block
        };
        let block = self.turn.area(block).moved(field.at);
        let style = Style {
            across: Align::Centre,
            down: Align::Centre,
            ..field.style
        };
        let is_vertical = field.is_vertical != self.turn.is_sideways();
        text_at(text, style, is_vertical, block.centre())
    }
}

fn texts_of_pin(lib: &LibSymbol, placed: PlacedPin) -> Vec<(Look, Area)> {
    let PlacedPin { pin, at, out } = placed;
    let into = out.back();
    let is_vertical = !into.is_horizontal();
    let over = if is_vertical { Way::Left } else { Way::Up };
    let name = Some(shown(pin.shown_name())).filter(|name| lib.shows_names && !name.is_empty());
    let is_name_over = name.is_some() && lib.name_offset == 0;
    let beside = |text: &str, size: i64, side: Way| {
        let distance = size / 2 + PIN_TEXT_GAP + size / 8;
        let middle = at + into.step().times(pin.length / 2) + side.step().times(distance);
        let style = Style {
            size,
            ..Style::aligned(Align::Centre, Align::Centre)
        };
        text_at(text, style, is_vertical, middle)
    };
    let mut texts = Vec::new();
    if lib.shows_numbers && !pin.number.is_empty() {
        let side = if is_name_over { over.back() } else { over };
        texts.push(beside(&pin.number, pin.number_size, side));
    }
    if let Some(name) = name {
        texts.push(if is_name_over {
            beside(&name, pin.name_size, over)
        } else {
            let style = Style {
                size: pin.name_size,
                ..Style::aligned(near_end(into), Align::Centre)
            };
            let start = at + into.step().times(pin.length + lib.name_offset);
            text_at(&name, style, is_vertical, start)
        });
    }
    texts
}

/// A part of the size of a text.
fn part(size: i64, factor: f64) -> i64 {
    (size as f64 * factor).round() as i64
}

impl Label {
    pub fn drawn(&self, owner: Owner) -> Drawn {
        Drawn {
            owner,
            parts: self.parts(),
            joints: vec![self.at],
        }
    }

    fn parts(&self) -> Vec<(Look, Area)> {
        let Self { size, way, at, .. } = *self;
        let text = shown(&self.text);
        let along = way.step();
        // Above a text that reads to the right, left of one that reads upward.
        let above = if way.is_horizontal() {
            Way::Up
        } else {
            Way::Left
        }
        .step();
        let style = Style {
            size,
            ..Style::aligned(near_end(way), Align::Centre)
        };
        let write = |style: Style, at: Spot| text_at(&text, style, !way.is_horizontal(), at);
        // A shape that starts at the point and goes along the text.
        let shape = |length: i64, half: i64| {
            let half = above.times(half);
            Area::between(at - half, at + along.times(length) + half)
        };
        match self.kind {
            LabelKind::Local => {
                let style = Style {
                    down: Align::End,
                    ..style
                };
                vec![write(style, at + above.times(part(size, 0.15) + size / 8))]
            }
            LabelKind::Sheet => {
                let start = at + along.times(part(size, 0.15) + size);
                vec![(Look::Sign, shape(size, size / 2)), write(style, start)]
            }
            LabelKind::Global => {
                let margin = part(size, 0.375);
                let half = size / 2 + margin;
                let length = style.block(&text).width() + 2 * margin + size / 8;
                let (points, room) = match self.shape {
                    LabelShape::Passive => (0, 0),
                    LabelShape::Output => (1, 0),
                    LabelShape::Input => (1, size * 3 / 4),
                    LabelShape::Bidirectional | LabelShape::TriState => (2, size * 3 / 4),
                };
                let lower = if way.is_horizontal() { 1 } else { -1 };
                let start =
                    at + along.times(margin + room) - above.times(part(size, 0.0715) * lower);
                vec![
                    (Look::Sign, shape(length + points * half, half + size / 8)),
                    write(style, start),
                ]
            }
            LabelKind::Rule => {
                let up = Way::ALL[(way as usize + 1) % 4].step();
                let area = Area::between(at, at + up.times(2 * GRID));
                vec![(Look::Sign, area.grown(GRID / 2))]
            }
        }
    }
}

impl SheetBox {
    pub fn drawn(&self, owner: Owner) -> Drawn {
        let mut parts = vec![(Look::Body, self.area)];
        for field in self.fields.iter().filter(|field| !field.hidden) {
            let text = match field.name.as_str() {
                "Sheetfile" => file_text(&field.value),
                _ => field.text(),
            };
            if !field.value.is_empty() {
                parts.push(text_at(
                    &shown(&text),
                    field.style,
                    field.is_vertical,
                    field.at,
                ));
            }
        }
        for pin in &self.pins {
            // It looks like a label that is written into the box.
            let label = Label {
                id: String::new(),
                kind: LabelKind::Sheet,
                text: pin.name.clone(),
                at: pin.at,
                way: pin.out.back(),
                shape: pin.shape,
                size: pin.size,
            };
            parts.extend(label.parts());
        }
        Drawn {
            owner,
            parts,
            joints: self.pins.iter().map(|pin| pin.at).collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_sheet::{at, label, part, symbol};
    use super::super::Turn;
    use super::{Area, Drawn, LabelKind, LabelShape, Look, Owner, Way};

    /// The texts of a drawn thing with their areas.
    fn texts(things: &[Drawn]) -> Vec<(&str, Area)> {
        let parts = things.iter().flat_map(|thing| &thing.parts);
        let texts = parts.filter_map(|(look, area)| match look {
            Look::Text(text) => Some((text.as_str(), *area)),
            _ => None,
        });
        texts.collect()
    }

    #[test]
    fn a_label_is_written_over_its_line_and_away_from_its_point() {
        let text = |way: Way| {
            let mut own = label(LabelKind::Local, "SDA", at(10, 10));
            own.way = way;
            let own = own.drawn(Owner::Label(0));
            assert_eq!(own.joints, [at(10, 10)]);
            own.area().unwrap()
        };
        let (right, left) = (text(Way::Right), text(Way::Left));
        assert!(right.min.x >= at(10, 10).x && left.max.x <= at(10, 10).x);
        assert!(right.max.y < at(10, 10).y && left.max.y < at(10, 10).y);
        // Upright text stands left of its line.
        let up = text(Way::Up);
        assert!(up.max.x < at(10, 10).x && up.max.y <= at(10, 10).y);
        assert_eq!(up.width(), right.height());
    }

    #[test]
    fn labels_for_other_sheets_have_a_shape_around_their_text() {
        for (kind, shape) in [
            (LabelKind::Global, LabelShape::Input),
            (LabelKind::Global, LabelShape::Bidirectional),
            (LabelKind::Global, LabelShape::Passive),
        ] {
            let mut own = label(kind, "RESET", at(10, 10));
            own.shape = shape;
            let own = [own.drawn(Owner::Label(0))];
            let (look, sign) = &own[0].parts[0];
            assert_eq!(*look, Look::Sign);
            let (_, text) = texts(&own)[0];
            assert_eq!(sign.shared(text), text, "{shape:?}");
            assert!(sign.touches(at(10, 10)));
        }
        // The one for the sheet above has a small shape before its text.
        let own = [label(LabelKind::Sheet, "RESET", at(10, 10)).drawn(Owner::Label(0))];
        let (_, text) = texts(&own)[0];
        assert!(text.min.x > own[0].parts[0].1.max.x);
    }

    #[test]
    fn a_turned_symbol_keeps_its_texts_readable() {
        let mut own = symbol("R1", "10k", &part("Device:R", &["1"], &["2"]), at(10, 10));
        own.fields[0].at = at(10, 8);
        own.fields[1].hidden = true;
        let things = own.drawn(0, "");
        let own_text = |things: &[Drawn]| {
            let texts = texts(&things[1..]);
            assert_eq!(texts.len(), 1, "a hidden field is not drawn");
            texts[0].1
        };
        let level = own_text(&things);
        assert!(level.width() > level.height());
        assert!((level.centre() - at(10, 8)).x.abs() < 2_000);
        // Turned by 90 degrees it reads upward at the same place, unless its own
        // angle says otherwise.
        own.turn = Turn::new(90.0, None);
        let upright = own_text(&own.drawn(0, ""));
        assert_eq!(
            (upright.width(), upright.height()),
            (level.height(), level.width())
        );
        own.fields[0].is_vertical = true;
        assert_eq!(own_text(&own.drawn(0, "")).width(), level.width());
    }

    #[test]
    fn units_are_told_apart_by_a_letter() {
        let mut lib = part("Lib:DUAL", &["1", "2"], &["3", "4"]);
        for (pin, unit) in lib.pins.iter_mut().zip([1, 2, 1, 2]) {
            pin.portion.unit = unit;
        }
        let mut own = symbol("U1", "DUAL", &lib, at(10, 10));
        own.unit = 2;
        let things = own.drawn(0, "");
        let names: Vec<&str> = texts(&things[1..]).iter().map(|(text, _)| *text).collect();
        assert_eq!(names, ["U1B", "DUAL"]);
        assert_eq!(things[0].joints.len(), 2, "only the pins of its unit");
    }
}

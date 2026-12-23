//! Symbols: as a library has them, and as they are placed on a sheet.

use std::sync::Arc;

use super::font::{Align, Style};
use super::place::{Area, Spot, Turn, Way};

/// A symbol of a library, or the copy of it that a sheet keeps.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct LibSymbol {
    /// `Library:Name`.
    pub id: String,
    pub power: Option<Power>,
    pub pins: Vec<LibPin>,
    /// What is drawn: the extent of each line, arc, and text.
    pub strokes: Vec<Stroke>,
    /// Reference, value, footprint, and the rest, with their usual places.
    pub fields: Vec<Field>,
    /// Pin names are inside the body, this far from the pin. 0 puts them over
    /// the pin.
    pub name_offset: i64,
    pub shows_names: bool,
    pub shows_numbers: bool,
    /// Pins with the same number are one pin.
    pub joins_same_numbers: bool,
    /// Pins that are connected inside the part.
    pub jumpers: Vec<Vec<String>>,
    pub is_not_in_bom: bool,
    pub is_not_on_board: bool,
}

/// What makes a symbol name a net.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Power {
    /// Everywhere in the project.
    Global,
    /// On its sheet.
    Local,
}

/// Which parts of a symbol something belongs to. 0 stands for all of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Portion {
    pub unit: u32,
    /// The normal body is 1, an alternative one 2 and up.
    pub style: u32,
}

impl Portion {
    pub(super) fn is_in(self, unit: u32, style: u32) -> bool {
        (self.unit == 0 || self.unit == unit) && (self.style == 0 || self.style == style)
    }
}

/// Places in a library symbol are relative to its origin, with y down.
#[derive(Debug, Clone, PartialEq)]
pub struct LibPin {
    pub number: String,
    pub name: String,
    pub kind: PinKind,
    /// Where a wire joins it.
    pub at: Spot,
    /// The way out of the symbol.
    pub out: Way,
    pub length: i64,
    pub hidden: bool,
    pub portion: Portion,
    pub name_size: i64,
    pub number_size: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PinKind {
    Input,
    Output,
    Bidirectional,
    TriState,
    Passive,
    Free,
    Unspecified,
    PowerIn,
    PowerOut,
    OpenCollector,
    OpenEmitter,
    NoConnect,
}

impl PinKind {
    pub const ALL: [Self; 12] = [
        Self::Input,
        Self::Output,
        Self::Bidirectional,
        Self::TriState,
        Self::Passive,
        Self::Free,
        Self::Unspecified,
        Self::PowerIn,
        Self::PowerOut,
        Self::OpenCollector,
        Self::OpenEmitter,
        Self::NoConnect,
    ];

    /// The word KiCad's files use.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Input => "input",
            Self::Output => "output",
            Self::Bidirectional => "bidirectional",
            Self::TriState => "tri_state",
            Self::Passive => "passive",
            Self::Free => "free",
            Self::Unspecified => "unspecified",
            Self::PowerIn => "power_in",
            Self::PowerOut => "power_out",
            Self::OpenCollector => "open_collector",
            Self::OpenEmitter => "open_emitter",
            Self::NoConnect => "no_connect",
        }
    }

    pub fn parse(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.as_str() == word)
    }
}

impl LibPin {
    /// Its number, or all of them when one pin stands for several, `[1,3-5]`.
    pub fn numbers(&self) -> Vec<String> {
        let list = self.number.strip_prefix('[');
        let Some(list) = list.and_then(|list| list.strip_suffix(']')) else {
            return vec![self.number.clone()];
        };
        let mut numbers = Vec::new();
        for part in list.split(',').map(str::trim) {
            let range = part.split_once('-').and_then(|(first, last)| {
                let digits = first.trim_start_matches(|letter: char| !letter.is_ascii_digit());
                let letters = &first[..first.len() - digits.len()];
                let last: u32 = last.strip_prefix(letters)?.parse().ok()?;
                Some((letters, digits.parse::<u32>().ok()?..=last))
            });
            match range {
                Some((letters, range)) => numbers.extend(range.map(|n| format!("{letters}{n}"))),
                None => numbers.push(part.to_string()),
            }
        }
        numbers
    }

    /// Its name, empty when it has none.
    pub fn shown_name(&self) -> &str {
        Some(self.name.as_str())
            .filter(|name| *name != "~")
            .unwrap_or_default()
    }
}

/// Something drawn in a symbol.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Stroke {
    pub area: Area,
    pub portion: Portion,
}

/// A name and a value of a symbol or a sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub name: String,
    pub value: String,
    /// Where it is on the sheet, or in the library symbol.
    pub at: Spot,
    /// Reads upward when the symbol is not turned.
    pub is_vertical: bool,
    pub style: Style,
    pub hidden: bool,
    /// Drawn as `name: value`.
    pub shows_name: bool,
}

impl Field {
    pub fn text(&self) -> String {
        if self.shows_name {
            format!("{}: {}", self.name, self.value)
        } else {
            self.value.clone()
        }
    }
}

/// A symbol with more parts is a picture.
const MOST_BODIES: usize = 64;

impl LibSymbol {
    pub fn pins_of(&self, unit: u32, style: u32) -> impl Iterator<Item = &LibPin> {
        let pins = self.pins.iter();
        pins.filter(move |pin| pin.portion.is_in(unit, style))
    }

    /// The pins of a unit that a number or a name means.
    pub fn pins_called(&self, wanted: &str, unit: u32, style: u32) -> Vec<&LibPin> {
        let own = || self.pins_of(unit, style);
        let has_number = |pin: &&LibPin| pin.numbers().iter().any(|number| number == wanted);
        let numbered: Vec<&LibPin> = own().filter(has_number).collect();
        if !numbered.is_empty() {
            return numbered;
        }
        own().filter(|pin| pin.is_named(wanted)).collect()
    }

    /// The drawn body of a unit, without its pins.
    pub fn body(&self, unit: u32, style: u32) -> Option<Area> {
        let own = self.strokes.iter();
        own.filter(|stroke| stroke.portion.is_in(unit, style))
            .map(|stroke| stroke.area)
            .reduce(Area::with)
    }

    /// The parts of the body of a unit. Between them there is room, but not
    /// between the pins and the middle.
    pub fn bodies(&self, unit: u32, style: u32) -> Vec<Area> {
        let own = self.strokes.iter();
        let own = own.filter(|stroke| stroke.portion.is_in(unit, style));
        let mut bodies: Vec<Area> = own.map(|stroke| stroke.area).collect();
        let Some(body) = self.body(unit, style) else {
            return bodies;
        };
        if bodies.len() > MOST_BODIES {
            return vec![body];
        }
        for pin in self.pins_of(unit, style).filter(|pin| !pin.hidden) {
            let inner = pin.at + pin.out.back().step().times(pin.length);
            let core = Area::between(inner, body.centre());
            if !bodies.iter().any(|body| body.shared(core) == core) {
                bodies.push(core);
            }
        }
        bodies
    }

    /// How many units it has, at least 1.
    pub fn units(&self) -> u32 {
        let pins = self.pins.iter().map(|pin| pin.portion.unit);
        let strokes = self.strokes.iter().map(|stroke| stroke.portion.unit);
        pins.chain(strokes).max().unwrap_or(1).max(1)
    }

    pub fn field(&self, name: &str) -> Option<&str> {
        value_of(&self.fields, name)
    }
}

/// The value of a field that is not empty.
pub fn value_of<'a>(fields: &'a [Field], name: &str) -> Option<&'a str> {
    let field = fields.iter().find(|field| field.name == name)?;
    Some(field.value.as_str()).filter(|value| !value.is_empty())
}

/// A symbol on a sheet.
#[derive(Debug, Clone, PartialEq)]
pub struct Symbol {
    /// KiCad's id of it.
    pub id: String,
    /// The library symbol it was made from, `Library:Name`.
    pub lib_id: String,
    /// The sheet's own copy of that symbol.
    pub lib: Arc<LibSymbol>,
    pub at: Spot,
    pub turn: Turn,
    pub unit: u32,
    pub style: u32,
    pub fields: Vec<Field>,
    /// One for each page that shows the sheet.
    pub uses: Vec<Use>,
    /// Do not fit it when the board is assembled.
    pub dnp: bool,
    pub in_bom: bool,
    pub on_board: bool,
}

/// What a symbol is on one page of the project.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Use {
    /// The page, see [`super::Page::path`].
    pub path: String,
    pub reference: String,
    pub unit: u32,
}

/// A pin where it is on the sheet.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PlacedPin<'a> {
    pub pin: &'a LibPin,
    pub at: Spot,
    /// The way out of the symbol.
    pub out: Way,
}

impl Symbol {
    /// A symbol as the library has it.
    pub fn new(id: String, lib: Arc<LibSymbol>, at: Spot, turn: Turn, unit: u32) -> Self {
        // These are for searching the library.
        let fields = lib.fields.iter();
        let fields = fields.filter(|field| !field.name.starts_with("ki_"));
        let symbol = Self {
            id,
            lib_id: lib.id.clone(),
            at,
            turn,
            unit,
            style: 1,
            fields: fields.cloned().collect(),
            uses: Vec::new(),
            dnp: false,
            in_bom: !lib.is_not_in_bom,
            on_board: !lib.is_not_on_board,
            lib,
        };
        symbol.turned(at, turn)
    }

    /// It at another place, turned, with its fields where the library has them.
    pub fn turned(&self, at: Spot, turn: Turn) -> Self {
        let mut own = self.clone();
        (own.at, own.turn) = (at, turn);
        for field in &mut own.fields {
            let mut usual = self.lib.fields.iter();
            let usual = usual.find(|usual| usual.name == field.name);
            field.at = at + turn.apply(usual.map_or(Spot::default(), |usual| usual.at));
        }
        own
    }

    /// Gives a field a value. A field it did not have is not shown.
    pub fn set(&mut self, name: &str, value: &str) {
        let mut fields = self.fields.iter_mut();
        if let Some(field) = fields.find(|field| field.name == name) {
            field.value = value.to_string();
            return;
        }
        self.fields.push(Field {
            name: name.to_string(),
            value: value.to_string(),
            at: self.at,
            is_vertical: false,
            style: Style::aligned(Align::Centre, Align::Centre),
            hidden: true,
            shows_name: false,
        });
    }

    pub fn field(&self, name: &str) -> Option<&str> {
        value_of(&self.fields, name)
    }

    pub fn value(&self) -> &str {
        self.field("Value").unwrap_or_default()
    }

    /// Its reference on a page, `R1`.
    pub fn reference(&self, path: &str) -> &str {
        let used = self.uses.iter().find(|used| used.path == path);
        used.map_or_else(
            || self.field("Reference").unwrap_or_default(),
            |used| &used.reference,
        )
    }

    pub fn unit_on(&self, path: &str) -> u32 {
        let used = self.uses.iter().find(|used| used.path == path);
        used.map_or(self.unit, |used| used.unit)
    }

    /// Power symbols, flags, and graphics are not parts.
    pub fn is_part(&self) -> bool {
        self.lib.power.is_none()
            && !value_of(&self.lib.fields, "Reference").is_some_and(|name| name.starts_with('#'))
    }

    /// It and its fields somewhere else.
    pub fn moved(&self, by: Spot) -> Self {
        let mut moved = self.clone();
        moved.at += by;
        for field in &mut moved.fields {
            field.at += by;
        }
        moved
    }

    /// Where a place of the library symbol is on the sheet.
    pub fn place(&self, spot: Spot) -> Spot {
        self.at + self.turn.apply(spot)
    }

    pub fn pins(&self) -> impl Iterator<Item = PlacedPin<'_>> {
        self.pins_of(self.unit)
    }

    pub fn pins_of(&self, unit: u32) -> impl Iterator<Item = PlacedPin<'_>> {
        self.lib.pins_of(unit, self.style).map(|pin| PlacedPin {
            pin,
            at: self.place(pin.at),
            out: self.turn.way(pin.out),
        })
    }
}

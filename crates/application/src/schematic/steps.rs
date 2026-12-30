//! The steps of a draft as data, as a script or a list gives them.

use std::collections::BTreeMap;

use pcbcraft_domain::schematic::{Decoration, LineStyle, Marks, Mirror, PinMatch, Spot, GRID};
use serde::de::Error as _;
use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;

/// One change of a draft. What is left out has a usual value.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Step {
    Sheet(SheetStep),
    Group(GroupStep),
    Place(PlaceStep),
    Move(MoveStep),
    Set(SetStep),
    Variant(VariantStep),
    Delete(DeleteStep),
    Connect(ConnectStep),
    Net(NetStep),
    Power(PowerStep),
    /// Power comes in at these pins.
    Source(PinsStep),
    Disconnect(PinsStep),
    /// These pins stay open.
    NoConnect(PinsStep),
    Text(TextStep),
    /// Changes a text that is there.
    SetText(SetTextStep),
    /// Takes texts and drawings away.
    Clear(ClearStep),
    /// Takes away what no part is connected to.
    Sweep(SweepStep),
}

/// A place or a distance in steps of 1.27 mm, to the right and down.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
pub struct Steps([i64; 2]);

/// A new sheet with its box on another one, or one that is there already. The next
/// steps go there.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SheetStep {
    pub name: String,
    pub file: Option<String>,
    pub title: Option<String>,
    /// One line below the box: what the sheet is for.
    pub description: Option<String>,
    /// The sheet that gets the box. Otherwise the main sheet.
    pub parent: Option<String>,
    /// The corner of the box.
    pub at: Option<Steps>,
    /// `A3`, or `A4 portrait`.
    pub paper: Option<String>,
    /// The width and the height of the box.
    pub size: Option<Steps>,
    /// Where the pins of the box are.
    pub pins: Option<BoxPins>,
    /// The next four are the rest of the title block.
    #[serde(default, deserialize_with = "text_or_number")]
    pub rev: Option<String>,
    pub date: Option<String>,
    pub company: Option<String>,
    /// The comments from 1 on.
    pub comments: Option<Vec<String>>,
    /// Write `rev`, `date`, `company`, and `comments` on every sheet.
    pub all_sheets: Option<bool>,
}

/// The names of pins of a sheet box on its sides, from top to bottom.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BoxPins {
    #[serde(default)]
    pub left: Vec<String>,
    #[serde(default)]
    pub right: Vec<String>,
}

/// A new group of parts in a frame with a title, or one that is there already. The
/// next steps go there.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GroupStep {
    pub name: String,
    pub title: Option<String>,
    pub sheet: Option<String>,
    /// The corner of the frame.
    pub at: Option<Steps>,
}

/// A new part, or one more unit of a part.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlaceStep {
    /// `R7`, or `R?` for the next number.
    pub r#ref: String,
    /// `Device:R`. Not needed for one more unit.
    pub symbol: Option<String>,
    #[serde(default, deserialize_with = "text_or_number")]
    pub value: Option<String>,
    pub footprint: Option<String>,
    pub fields: Option<BTreeMap<String, String>>,
    pub dnp: Option<bool>,
    pub in_bom: Option<bool>,
    pub in_pos: Option<bool>,
    pub unit: Option<u32>,
    pub sheet: Option<String>,
    pub group: Option<String>,
    pub at: Option<Steps>,
    /// This pin of the part goes `by` some steps from the pin `from`.
    pub pin: Option<String>,
    pub from: Option<String>,
    pub by: Option<Steps>,
    pub rotation: Option<f64>,
    pub mirror: Option<MirrorWord>,
    pub force: Option<bool>,
}

/// Another place for a part.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MoveStep {
    pub r#ref: String,
    pub unit: Option<u32>,
    pub sheet: Option<String>,
    pub group: Option<String>,
    pub at: Option<Steps>,
    pub pin: Option<String>,
    pub from: Option<String>,
    pub by: Option<Steps>,
    pub rotation: Option<f64>,
    pub mirror: Option<MirrorWord>,
    pub force: Option<bool>,
}

/// A new variant of the design, or one that is there already: another way to fit
/// the same board.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VariantStep {
    pub name: String,
}

/// Other fields for a part, or another symbol.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetStep {
    pub r#ref: String,
    /// Change only what the part is in this variant.
    pub variant: Option<String>,
    #[serde(default, deserialize_with = "text_or_number")]
    pub value: Option<String>,
    pub footprint: Option<String>,
    pub fields: Option<BTreeMap<String, String>>,
    pub dnp: Option<bool>,
    pub in_bom: Option<bool>,
    pub in_pos: Option<bool>,
    /// Another symbol, `Lib:Name`.
    pub symbol: Option<String>,
    /// Take over what is new in the library for the symbol that it has.
    pub refresh: Option<bool>,
    /// How pins of the old and the new symbol belong together.
    pub pins_by: Option<PinsBy>,
    /// Also when the symbol is too near to something.
    pub force: Option<bool>,
}

impl SetStep {
    pub fn marks(&self) -> Marks {
        Marks {
            dnp: self.dnp,
            in_bom: self.in_bom,
            in_pos: self.in_pos,
        }
    }
}

/// What the same pin of two symbols has in common.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum PinsBy {
    Number,
    Name,
}

impl PinsBy {
    pub fn pin_match(self) -> PinMatch {
        match self {
            Self::Number => PinMatch::Number,
            Self::Name => PinMatch::Name,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DeleteStep {
    /// `R7`, or `Power.EN` for the pin of a sheet box.
    pub r#ref: String,
    /// One unit. Otherwise all of them.
    pub unit: Option<u32>,
}

/// `U1.7`, or `U1.GND` for all pins with the name.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PinsStep {
    pub pins: Vec<String>,
    /// Join two nets that both have a name.
    pub force: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConnectStep {
    pub pins: Vec<String>,
    pub style: Option<StyleWord>,
    /// Join two nets that both have a name.
    pub force: Option<bool>,
}

/// How pins are connected, when it is not left to pcbcraft.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum StyleWord {
    Label,
    Line,
}

impl StyleWord {
    pub fn style(self) -> LineStyle {
        match self {
            Self::Label => LineStyle::Label,
            Self::Line => LineStyle::Line,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NetStep {
    pub name: String,
    pub pins: Vec<String>,
    /// One net in the whole project.
    pub global: Option<bool>,
    pub style: Option<StyleWord>,
    pub force: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PowerStep {
    pub name: String,
    pub pins: Vec<String>,
    /// `power:GND`. Otherwise the one that fits the name.
    pub symbol: Option<String>,
    pub force: Option<bool>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextStep {
    pub text: String,
    pub at: Steps,
    /// In millimetres.
    pub size: Option<f64>,
    pub sheet: Option<String>,
    pub group: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SetTextStep {
    /// One of the ids of `s.sheets`.
    pub id: String,
    pub text: Option<String>,
    pub at: Option<Steps>,
    /// In millimetres.
    pub size: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ClearStep {
    pub sheet: Option<String>,
    pub group: Option<String>,
    /// Otherwise texts and graphics.
    pub what: Option<Vec<Clearable>>,
    /// Only these, by the ids of `s.sheets`.
    pub ids: Option<Vec<String>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Clearable {
    Text,
    Graphics,
    Pictures,
}

impl Clearable {
    pub fn decoration(self) -> Decoration {
        match self {
            Self::Text => Decoration::Text,
            Self::Graphics => Decoration::Graphics,
            Self::Pictures => Decoration::Picture,
        }
    }

    pub fn of(decoration: Decoration) -> Self {
        match decoration {
            Decoration::Text => Self::Text,
            Decoration::Graphics => Self::Graphics,
            Decoration::Picture => Self::Pictures,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SweepStep {
    /// Otherwise all of them.
    pub sheet: Option<String>,
}

/// The axis that a part is mirrored around.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum MirrorWord {
    X,
    Y,
    None,
}

impl MirrorWord {
    pub fn mirror(self) -> Option<Mirror> {
        match self {
            Self::X => Some(Mirror::X),
            Self::Y => Some(Mirror::Y),
            Self::None => None,
        }
    }

    pub fn of(mirror: Option<Mirror>) -> Self {
        match mirror {
            Some(Mirror::X) => Self::X,
            Some(Mirror::Y) => Self::Y,
            None => Self::None,
        }
    }
}

impl Steps {
    pub fn spot(self) -> Spot {
        let [x, y] = self.0;
        Spot::new(x, y).times(GRID)
    }
}

impl<'de> Deserialize<'de> for Steps {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let given = <[f64; 2]>::deserialize(deserializer)?;
        for value in given {
            if value.fract() != 0.0 || value.abs() > 10_000.0 {
                let steps = (value / 1.27).round();
                return Err(D::Error::custom(format!(
                    "places on a sheet are whole steps of 1.27 mm, and {value} is not one. {value} mm are about {steps} steps"
                )));
            }
        }
        Ok(Self(given.map(|value| value as i64)))
    }
}

/// A value such as 100 may come as a number.
fn text_or_number<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<String>, D::Error> {
    match Option::<Value>::deserialize(deserializer)? {
        None => Ok(None),
        Some(Value::String(text)) => Ok(Some(text)),
        Some(Value::Number(number)) => Ok(Some(number.to_string())),
        Some(other) => Err(D::Error::custom(format!(
            "a value is a text such as \"100nF\", not {other}"
        ))),
    }
}

impl Step {
    /// What it does, in a few words.
    pub fn title(&self) -> String {
        let pins = |pins: &[String]| pins.join(", ");
        match self {
            Self::Sheet(own) => format!("sheet {}", own.name),
            Self::Group(own) => format!("group {}", own.name),
            Self::Place(own) => format!("place {}", own.r#ref),
            Self::Move(own) => format!("move {}", own.r#ref),
            Self::Set(own) => match &own.variant {
                Some(variant) => format!("set {} in {variant}", own.r#ref),
                None => format!("set {}", own.r#ref),
            },
            Self::Variant(own) => format!("variant {}", own.name),
            Self::Delete(own) => format!("delete {}", own.r#ref),
            Self::Connect(own) => format!("connect {}", pins(&own.pins)),
            Self::Net(own) => format!("net {}", own.name),
            Self::Power(own) => format!("power {}", own.name),
            Self::Source(own) => format!("source {}", pins(&own.pins)),
            Self::Disconnect(own) => format!("disconnect {}", pins(&own.pins)),
            Self::NoConnect(own) => format!("no_connect {}", pins(&own.pins)),
            Self::Text(own) => format!("text \"{}\"", own.text),
            Self::SetText(own) => format!("set_text {}", own.id),
            Self::Clear(own) => match (&own.ids, &own.group, &own.sheet) {
                (Some(ids), ..) => format!("clear {}", ids.join(", ")),
                (None, Some(place), _) | (None, None, Some(place)) => format!("clear {place}"),
                (None, None, None) => "clear".to_string(),
            },
            Self::Sweep(own) => format!("sweep {}", own.sheet.as_deref().unwrap_or("all sheets")),
        }
    }

    /// It as data, without what was left out.
    pub fn json(&self) -> Value {
        let mut value = serde_json::to_value(self).unwrap_or_default();
        if let Value::Object(entries) = &mut value {
            entries.retain(|_, own| !own.is_null());
        }
        value
    }
}

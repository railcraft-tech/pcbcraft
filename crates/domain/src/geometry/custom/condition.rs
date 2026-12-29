//! The condition of a custom rule: its text as an [`Expr`], and what that
//! says about two things on the board. The details are those of KiCad 10, as
//! its DRC answered for small boards: `||` binds tighter than `&&`, a property
//! that a thing does not have is neither equal nor unequal to anything, and
//! texts are compared without their case.

use std::borrow::Cow;
use std::sync::Arc;

use super::super::clearance::glob_match;
use super::{Item, ItemKind, Layers};
use crate::geometry::{NamedArea, PadForm, Shape, Source};

/// One of the two things that a rule is about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    A,
    B,
}

impl Side {
    fn other(self) -> Self {
        match self {
            Self::A => Self::B,
            Self::B => Self::A,
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Expr {
    Fixed(bool),
    And(Box<Expr>, Box<Expr>),
    Or(Box<Expr>, Box<Expr>),
    Not(Box<Expr>),
    Compare(Term, Comparison, Term),
    Has(Side, Trait),
    /// Whether it reaches into the courtyard of a part. This depends on the
    /// place, so [`Places`] has the answer.
    InCourtyard(Side, Yard),
    /// Whether it is in a zone or rule area with a name, which depends on the
    /// place too.
    InArea(Side, AreaAsk),
    /// `AB.isCoupledDiffPair()`
    Coupled,
    /// A piece that pcbcraft cannot tell, as it is written.
    Unknown(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Comparison {
    Equal,
    Unequal,
    Less,
    LessOrEqual,
    Greater,
    GreaterOrEqual,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Term {
    /// A text of the rule. On the right side it can be a pattern.
    Text(String),
    Millimetres(f64),
    Property(Side, Property),
    /// `L`, the layer on which the rule is checked.
    Here,
    /// What a property was found to be.
    Known(Value<'static>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Property {
    NetName,
    NetClass,
    Layer,
    Type,
    PadType,
    PadNumber,
    /// The reference of the part it belongs to.
    Part,
    Width,
    ViaType,
}

/// What the functions of a condition ask of one thing.
#[derive(Debug, Clone, PartialEq)]
pub enum Trait {
    NetClass(String),
    ExactNetClass(String),
    Part(String),
    OnLayer(String),
    Plated,
    DiffPair(String),
}

/// The courtyards of the parts that a pattern names.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Yard {
    pub part: String,
    /// The back or the front one only.
    pub back: Option<bool>,
}

impl Yard {
    /// Whether a shape is one of these courtyards.
    pub fn is(&self, shape: &Shape) -> bool {
        let part = shape.reference.as_deref();
        shape.source == Source::Courtyard
            && self
                .back
                .is_none_or(|back| shape.layer.starts_with("B.") == back)
            && part.is_some_and(|part| matches(&self.part, part))
    }
}

/// The zones and rule areas that a pattern names, and what it is to be in one.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AreaAsk {
    pub name: String,
    /// It has to lie in the area as a whole, not only to reach into it.
    pub whole: bool,
    /// The function by its name in KiCad, which differ for zones.
    function: &'static str,
}

impl AreaAsk {
    const FUNCTIONS: [&'static str; 4] = [
        "intersectsArea",
        "intersectsKeepout",
        "insideArea",
        "enclosedByArea",
    ];

    /// `None` for another function, and for a name that is no name but `A`,
    /// `B`, or the id of a zone.
    fn parse(function: &str, name: &str) -> Option<Self> {
        let mut known = Self::FUNCTIONS.into_iter();
        let function = known.find(|own| own.eq_ignore_ascii_case(function))?;
        let is_id = name.len() == 36 && name.matches('-').count() == 4;
        (!matches!(name, "A" | "B") && !is_id).then(|| Self {
            name: name.to_string(),
            whole: function == "enclosedByArea",
            function,
        })
    }

    /// Whether an area is one of these.
    pub fn is(&self, area: &NamedArea) -> bool {
        matches(&self.name, &area.name)
    }
}

/// The value of a property.
#[derive(Debug, Clone, PartialEq)]
pub enum Value<'a> {
    /// A thing of this kind has no such property.
    Undefined,
    /// It has one, but the model of the board does not hold it.
    Unknown,
    Text(Cow<'a, str>),
    Layer(Cow<'a, str>),
    /// The one that wins first.
    Classes(Arc<[String]>),
    Millimetres(f64),
}

impl Value<'_> {
    fn kept(self) -> Value<'static> {
        match self {
            Self::Undefined => Value::Undefined,
            Self::Unknown => Value::Unknown,
            Self::Text(text) => Value::Text(Cow::Owned(text.into_owned())),
            Self::Layer(layer) => Value::Layer(Cow::Owned(layer.into_owned())),
            Self::Classes(classes) => Value::Classes(classes),
            Self::Millimetres(mm) => Value::Millimetres(mm),
        }
    }
}

/// Whether the thing that is placed, or the one it is measured against,
/// reaches into a courtyard or is in an area. `None` when that cannot be told.
pub trait Places {
    fn in_courtyard(&self, side: Side, yard: &Yard) -> Option<bool>;

    /// `here` is the layer on which the rule is checked, `None` when it is
    /// checked on none.
    fn in_area(&self, side: Side, area: &AreaAsk, here: Option<&str>) -> Option<bool>;
}

/// For questions about copper that has no place yet.
pub struct Nowhere;

impl Places for Nowhere {
    fn in_courtyard(&self, _: Side, _: &Yard) -> Option<bool> {
        None
    }

    fn in_area(&self, _: Side, _: &AreaAsk, _: Option<&str>) -> Option<bool> {
        None
    }
}

/// The two things as a condition sees them.
pub(super) struct Sight<'a> {
    pub a: Option<&'a Item<'a>>,
    pub b: Option<&'a Item<'a>>,
    /// The layer of `L`, empty for a rule that is about no layer. `None` as
    /// long as it is open.
    pub here: Option<&'a str>,
    pub places: &'a dyn Places,
    pub classes: &'a dyn Fn(Option<&str>) -> Arc<[String]>,
}

impl<'a> Sight<'a> {
    fn item(&self, side: Side) -> Option<&Item<'a>> {
        match side {
            Side::A => self.a,
            Side::B => self.b,
        }
    }

    fn property(&self, side: Side, property: Property) -> Value<'a> {
        let Some(item) = self.item(side) else {
            return Value::Undefined;
        };
        let text = |text: Option<&'a str>| {
            text.map_or(Value::Undefined, |text| Value::Text(Cow::Borrowed(text)))
        };
        let is_pad = item.kind == ItemKind::Pad;
        let is_connected = !matches!(item.kind, ItemKind::Text);
        match property {
            Property::NetName if is_connected => text(Some(item.net.unwrap_or_default())),
            Property::NetClass if is_connected => Value::Classes((self.classes)(item.net)),
            Property::NetName | Property::NetClass => Value::Undefined,
            Property::Layer => item
                .layer
                .map_or(Value::Undefined, |layer| Value::Layer(layer.into())),
            Property::Type => text(Some(item.kind.name())),
            Property::PadType if is_pad => match item.form {
                Some(PadForm::Smd) => text(Some("SMD")),
                Some(PadForm::Contact) => text(Some("Edge connector")),
                Some(PadForm::Through) => text(Some("Through-hole")),
                Some(PadForm::NonPlated) => text(Some("NPTH, mechanical")),
                None => Value::Unknown,
            },
            Property::PadNumber if is_pad => text(Some(item.pad.unwrap_or_default())),
            Property::PadType | Property::PadNumber => Value::Undefined,
            Property::Part => text(item.part),
            Property::Width if item.kind == ItemKind::Track => {
                item.width.map_or(Value::Unknown, Value::Millimetres)
            }
            Property::ViaType if item.kind == ItemKind::Via => match item.is_new {
                true => text(Some("Through")),
                false => Value::Unknown,
            },
            Property::Width | Property::ViaType => Value::Undefined,
        }
    }

    fn has(&self, side: Side, what: &Trait) -> Option<bool> {
        let Some(item) = self.item(side) else {
            return Some(false);
        };
        let is_connected = !matches!(item.kind, ItemKind::Text);
        match what {
            Trait::NetClass(name) => Some(
                is_connected
                    && (self.classes)(item.net)
                        .iter()
                        .any(|class| matches(name, class)),
            ),
            Trait::ExactNetClass(name) => {
                Some(is_connected && (self.classes)(item.net).join(",") == *name)
            }
            Trait::Part(name) => Some(item.part.is_some_and(|part| matches(name, part))),
            Trait::OnLayer(name) => match (item.kind, item.form, item.layer) {
                _ if !is_layer(name) => None,
                (ItemKind::Via, ..) | (ItemKind::Pad, Some(PadForm::Through), _) => {
                    Some(name.ends_with(".Cu"))
                }
                // Pads are on the layers of the mask and the paste too.
                (ItemKind::Pad, ..) if !name.ends_with(".Cu") => None,
                (_, _, layer) => Some(layer.is_some_and(|layer| matches(name, layer))),
            },
            Trait::Plated => Some(match item.kind {
                ItemKind::Via => true,
                ItemKind::Pad => item.form == Some(PadForm::Through),
                _ => false,
            }),
            Trait::DiffPair(name) => {
                let pair = item.net.and_then(pair_of);
                let named = pair.filter(|(base, _)| {
                    let short = base.strip_suffix('_').unwrap_or(base);
                    matches(name, base) || matches(name, short)
                });
                // Whether the other net of the pair exists is not known here.
                named.map_or(Some(false), |_| None)
            }
        }
    }

    fn value<'t>(&self, term: &'t Term) -> Value<'t>
    where
        'a: 't,
    {
        match term {
            Term::Text(text) => Value::Text(text.into()),
            Term::Millimetres(mm) => Value::Millimetres(*mm),
            Term::Property(side, property) => self.property(*side, *property),
            Term::Here => self
                .here
                .map_or(Value::Unknown, |layer| Value::Layer(layer.into())),
            Term::Known(value) => value.clone(),
        }
    }
}

/// The base name of a net of a differential pair, and the name of its partner:
/// a `P`, `N`, `+`, or `-` at the end, before digits and underscores.
fn pair_of(net: &str) -> Option<(&str, String)> {
    let base = net.trim_end_matches(|ch: char| ch.is_ascii_digit() || ch == '_');
    let end = &net[base.len()..];
    let partner = match base.chars().last()? {
        'P' => 'N',
        'N' => 'P',
        '+' => '-',
        '-' => '+',
        _ => return None,
    };
    let base = &base[..base.len() - 1];
    Some((base, format!("{base}{partner}{end}")))
}

/// Whether KiCad has a layer of this name on every board. The user can give
/// copper layers other names, which the model of the board does not hold.
fn is_layer(name: &str) -> bool {
    let inner = name
        .strip_prefix("In")
        .and_then(|rest| rest.strip_suffix(".Cu"));
    is_pattern(name)
        || matches!(name, "F.Cu" | "B.Cu" | "Edge.Cuts" | "Margin")
        || inner.is_some_and(|number| number.parse::<u8>().is_ok())
        || ["F.", "B."].iter().any(|side| {
            name.strip_prefix(side).is_some_and(|kind| {
                matches!(
                    kind,
                    "Mask"
                        | "Paste"
                        | "SilkS"
                        | "Silkscreen"
                        | "CrtYd"
                        | "Courtyard"
                        | "Fab"
                        | "Adhes"
                        | "Adhesive"
                )
            })
        })
}

fn is_pattern(text: &str) -> bool {
    text.contains(['*', '?'])
}

fn matches(pattern: &str, text: &str) -> bool {
    match is_pattern(pattern) {
        true => glob_match(pattern, text),
        false => pattern == text,
    }
}

/// Whether two texts differ by their case at most.
fn same(text: &str, other: &str) -> bool {
    let lower = |text: &str| -> Vec<char> { text.chars().flat_map(char::to_lowercase).collect() };
    text == other
        || (text.eq_ignore_ascii_case(other))
        || (!(text.is_ascii() && other.is_ascii()) && lower(text) == lower(other))
}

/// Whether a text is like one that a rule names, which can be a pattern.
fn like(text: &str, pattern: &str) -> bool {
    if is_pattern(pattern) {
        glob_match(&pattern.to_lowercase(), &text.to_lowercase())
    } else {
        same(text, pattern)
    }
}

fn compare(left: &Value, how: Comparison, right: &Value, by_rule: bool) -> Option<bool> {
    use Comparison::{Equal, Greater, GreaterOrEqual, Less, LessOrEqual, Unequal};
    if matches!(left, Value::Undefined) || matches!(right, Value::Undefined) {
        return Some(false);
    }
    if let (Value::Millimetres(left), Value::Millimetres(right)) = (left, right) {
        // KiCad counts in nanometres.
        let (left, right) = ((left * 1e6).round(), (right * 1e6).round());
        return Some(match how {
            Equal => left == right,
            Unequal => left != right,
            Less => left < right,
            LessOrEqual => left <= right,
            Greater => left > right,
            GreaterOrEqual => left >= right,
        });
    }
    let equal = match (left, right) {
        (Value::Classes(one), Value::Classes(other)) => one == other,
        (Value::Classes(classes), Value::Text(text))
        | (Value::Text(text), Value::Classes(classes)) => {
            let whole = classes.join(",");
            classes.iter().any(|class| same(class, text))
                || match by_rule {
                    true => like(&whole, text),
                    false => same(&whole, text),
                }
        }
        (Value::Layer(one), Value::Layer(other)) => one == other,
        (Value::Layer(layer), Value::Text(name)) | (Value::Text(name), Value::Layer(layer)) => {
            if !is_layer(name) {
                return None;
            }
            matches(name, layer)
        }
        (Value::Text(text), Value::Text(other)) => match by_rule {
            true => like(text, other),
            false => same(text, other),
        },
        _ => return None,
    };
    match how {
        Equal => Some(equal),
        Unequal => Some(!equal),
        _ => None,
    }
}

impl Expr {
    /// `None` when it depends on something that is not known.
    pub(super) fn holds(&self, sight: &Sight) -> Option<bool> {
        match self {
            Self::Fixed(truth) => Some(*truth),
            Self::And(one, other) => match one.holds(sight) {
                Some(false) => Some(false),
                truth => match other.holds(sight) {
                    Some(false) => Some(false),
                    also => Some(truth? && also?),
                },
            },
            Self::Or(one, other) => match one.holds(sight) {
                Some(true) => Some(true),
                truth => match other.holds(sight) {
                    Some(true) => Some(true),
                    also => Some(truth? || also?),
                },
            },
            Self::Not(own) => own.holds(sight).map(|truth| !truth),
            Self::Compare(left, how, right) => {
                let by_rule = matches!(right, Term::Text(_));
                compare(&sight.value(left), *how, &sight.value(right), by_rule)
            }
            Self::Has(side, what) => sight.has(*side, what),
            Self::InCourtyard(side, yard) => sight.places.in_courtyard(*side, yard),
            Self::InArea(side, area) => {
                let here = sight.here.filter(|layer| !layer.is_empty());
                sight.places.in_area(*side, area, here)
            }
            // Only a rule about two things asks this, and then A is known first.
            Self::Coupled => None,
            Self::Unknown(_) => None,
        }
    }

    /// The same with A and B in each other's place.
    fn swapped(&self) -> Self {
        let term = |term: &Term| match term {
            Term::Property(side, property) => Term::Property(side.other(), *property),
            term => term.clone(),
        };
        match self {
            Self::And(one, other) => Self::And(Box::new(one.swapped()), Box::new(other.swapped())),
            Self::Or(one, other) => Self::Or(Box::new(one.swapped()), Box::new(other.swapped())),
            Self::Not(own) => Self::Not(Box::new(own.swapped())),
            Self::Compare(left, how, right) => Self::Compare(term(left), *how, term(right)),
            Self::Has(side, what) => Self::Has(side.other(), what.clone()),
            Self::InCourtyard(side, yard) => Self::InCourtyard(side.other(), yard.clone()),
            Self::InArea(side, area) => Self::InArea(side.other(), area.clone()),
            Self::Fixed(_) | Self::Coupled | Self::Unknown(_) => self.clone(),
        }
    }

    /// What is left to ask when A is known, and B maybe not. In `sight` only
    /// A counts, and the layer when it is the only one.
    fn for_a(&self, sight: &Sight) -> Self {
        let term = |term: &Term| match term {
            Term::Property(Side::A, _) => Term::Known(sight.value(term).kept()),
            Term::Here if sight.here.is_some() => Term::Known(sight.value(term).kept()),
            term => term.clone(),
        };
        let fixed = |truth: Option<bool>, left: Self| truth.map_or(left, Self::Fixed);
        match self {
            Self::And(one, other) => match (one.for_a(sight), other.for_a(sight)) {
                (Self::Fixed(false), _) | (_, Self::Fixed(false)) => Self::Fixed(false),
                (Self::Fixed(true), left) | (left, Self::Fixed(true)) => left,
                (one, other) => Self::And(Box::new(one), Box::new(other)),
            },
            Self::Or(one, other) => either(one.for_a(sight), other.for_a(sight)),
            Self::Not(own) => match own.for_a(sight) {
                Self::Fixed(truth) => Self::Fixed(!truth),
                own => Self::Not(Box::new(own)),
            },
            Self::Compare(left, how, right) => {
                let (from, to) = (term(left), term(right));
                let is_open = |term: &Term| matches!(term, Term::Property(..) | Term::Here);
                let compared = Self::Compare(from, *how, to);
                match &compared {
                    // Nothing is equal or unequal to what is not there.
                    Self::Compare(Term::Known(Value::Undefined), ..)
                    | Self::Compare(_, _, Term::Known(Value::Undefined)) => Self::Fixed(false),
                    Self::Compare(from, _, to) if is_open(from) || is_open(to) => compared,
                    // The text of the rule can be a pattern, so it is asked first.
                    _ => fixed(self.holds(sight), Self::Unknown(self.shown())),
                }
            }
            Self::Has(Side::A, what) => {
                fixed(sight.has(Side::A, what), Self::Unknown(self.shown()))
            }
            Self::Coupled => {
                let net = sight.a.and_then(|item| item.net);
                net.and_then(pair_of)
                    .map_or(Self::Fixed(false), |(_, partner)| {
                        let partner = Term::Known(Value::Text(partner.into()));
                        let other = Term::Property(Side::B, Property::NetName);
                        Self::Compare(other, Comparison::Equal, partner)
                    })
            }
            _ => self.clone(),
        }
    }

    /// The same for a rule about two things, whose condition may hold either
    /// way round: A is the one that is known now, and B the other.
    pub(super) fn for_either(&self, sight: &Sight) -> Self {
        let (one, other) = (self.for_a(sight), self.swapped().for_a(sight));
        if one == other {
            one
        } else {
            either(one, other)
        }
    }

    /// The same for a rule about one thing: there is no B.
    pub(super) fn for_one(&self, sight: &Sight) -> Self {
        self.without_b().for_a(sight)
    }

    fn without_b(&self) -> Self {
        let is_b = |term: &Term| matches!(term, Term::Property(Side::B, _));
        match self {
            Self::And(one, other) => {
                Self::And(Box::new(one.without_b()), Box::new(other.without_b()))
            }
            Self::Or(one, other) => {
                Self::Or(Box::new(one.without_b()), Box::new(other.without_b()))
            }
            Self::Not(own) => Self::Not(Box::new(own.without_b())),
            Self::Compare(left, _, right) if is_b(left) || is_b(right) => Self::Fixed(false),
            Self::Has(Side::B, _)
            | Self::InCourtyard(Side::B, _)
            | Self::InArea(Side::B, _)
            | Self::Coupled => Self::Fixed(false),
            _ => self.clone(),
        }
    }

    /// Whether it can say something else about a part when that is moved: it
    /// asks for its courtyard, or for an area.
    pub fn follows(&self, part: &str) -> bool {
        match self {
            Self::And(one, other) | Self::Or(one, other) => {
                one.follows(part) || other.follows(part)
            }
            Self::Not(own) => own.follows(part),
            Self::InCourtyard(_, yard) => matches(&yard.part, part),
            Self::InArea(..) => true,
            _ => false,
        }
    }

    /// Whether the other says the same, maybe the other way round.
    fn is_like(&self, other: &Self) -> bool {
        self == other
            || match (self, other) {
                (Self::And(a, b), Self::And(c, d)) | (Self::Or(a, b), Self::Or(c, d)) => {
                    a.is_like(d) && b.is_like(c)
                }
                _ => false,
            }
    }

    /// The first piece that cannot be told, wherever the things are.
    pub fn unknown(&self) -> Option<String> {
        let is_open = |term: &Term, other: &Term| match (term, other) {
            (Term::Property(_, Property::ViaType), _) => true,
            (Term::Property(_, Property::Layer) | Term::Here, Term::Text(name)) => !is_layer(name),
            _ => false,
        };
        match self {
            Self::Unknown(text) => Some(text.clone()),
            Self::Has(_, Trait::DiffPair(_)) => Some(self.shown()),
            Self::Has(_, Trait::OnLayer(name)) if !is_layer(name) => Some(self.shown()),
            Self::Compare(left, _, right) if is_open(left, right) || is_open(right, left) => {
                Some(self.shown())
            }
            Self::And(one, other) | Self::Or(one, other) => {
                one.unknown().or_else(|| other.unknown())
            }
            Self::Not(own) => own.unknown(),
            _ => None,
        }
    }

    /// As a rule would write it.
    pub fn shown(&self) -> String {
        let side = |side: &Side| match side {
            Side::A => "A",
            Side::B => "B",
        };
        let term = |term: &Term| match term {
            Term::Text(text) => format!("'{text}'"),
            Term::Millimetres(mm) => format!("{mm}mm"),
            Term::Property(of, property) => format!("{}.{}", side(of), property.name()),
            Term::Here => "L".into(),
            Term::Known(value) => match value {
                Value::Text(text) | Value::Layer(text) => format!("'{text}'"),
                Value::Classes(classes) => format!("'{}'", classes.join(",")),
                Value::Millimetres(mm) => format!("{mm}mm"),
                Value::Undefined | Value::Unknown => "?".into(),
            },
        };
        // `||` binds tighter, so a sum of products needs brackets.
        let inner = |own: &Self| match own {
            Self::And(..) => format!("({})", own.shown()),
            _ => own.shown(),
        };
        match self {
            Self::Fixed(truth) => truth.to_string(),
            Self::And(one, other) => format!("{} && {}", one.shown(), other.shown()),
            Self::Or(one, other) => format!("{} || {}", inner(one), inner(other)),
            Self::Not(own) => format!("!({})", own.shown()),
            Self::Compare(left, how, right) => {
                format!("{} {} {}", term(left), how.sign(), term(right))
            }
            Self::Has(of, what) => format!("{}.{}", side(of), what.shown()),
            Self::InCourtyard(of, yard) => {
                let face = match yard.back {
                    None => "",
                    Some(false) => "Front",
                    Some(true) => "Back",
                };
                format!("{}.intersects{face}Courtyard('{}')", side(of), yard.part)
            }
            Self::InArea(of, area) => {
                format!("{}.{}('{}')", side(of), area.function, area.name)
            }
            Self::Coupled => "AB.isCoupledDiffPair()".into(),
            Self::Unknown(text) => text.clone(),
        }
    }
}

fn either(one: Expr, other: Expr) -> Expr {
    match (one, other) {
        (one, other) if one.is_like(&other) => one,
        (Expr::Fixed(true), _) | (_, Expr::Fixed(true)) => Expr::Fixed(true),
        (Expr::Fixed(false), left) | (left, Expr::Fixed(false)) => left,
        (one, other) => Expr::Or(Box::new(one), Box::new(other)),
    }
}

impl Comparison {
    const ALL: [(&'static str, Self); 6] = [
        ("==", Self::Equal),
        ("!=", Self::Unequal),
        ("<=", Self::LessOrEqual),
        (">=", Self::GreaterOrEqual),
        ("<", Self::Less),
        (">", Self::Greater),
    ];

    fn sign(self) -> &'static str {
        let mut all = Self::ALL.iter();
        all.find(|own| own.1 == self).expect("all are listed").0
    }
}

impl Property {
    /// By the name in a rule, where case and underscores do not count.
    fn parse(name: &str) -> Option<Self> {
        let name = name.replace('_', "").to_lowercase();
        Some(match name.as_str() {
            "netname" => Self::NetName,
            "netclass" => Self::NetClass,
            "layer" => Self::Layer,
            "type" => Self::Type,
            "padtype" => Self::PadType,
            "padnumber" => Self::PadNumber,
            "reference" | "parent" => Self::Part,
            "width" => Self::Width,
            "viatype" => Self::ViaType,
            _ => return None,
        })
    }

    fn name(self) -> &'static str {
        match self {
            Self::NetName => "NetName",
            Self::NetClass => "NetClass",
            Self::Layer => "Layer",
            Self::Type => "Type",
            Self::PadType => "Pad_Type",
            Self::PadNumber => "Pad_Number",
            Self::Part => "Reference",
            Self::Width => "Width",
            Self::ViaType => "Via_Type",
        }
    }
}

impl Trait {
    fn shown(&self) -> String {
        match self {
            Self::NetClass(name) => format!("hasNetclass('{name}')"),
            Self::ExactNetClass(name) => format!("hasExactNetclass('{name}')"),
            Self::Part(name) => format!("memberOfFootprint('{name}')"),
            Self::OnLayer(name) => format!("existsOnLayer('{name}')"),
            Self::Plated => "isPlated()".into(),
            Self::DiffPair(name) => format!("inDiffPair('{name}')"),
        }
    }
}

/// A condition as KiCad writes it in a rule. The error says what is wrong.
/// Names that pcbcraft does not know are no error but [`Expr::Unknown`].
pub fn parse_condition(text: &str) -> Result<Expr, String> {
    let tokens = tokens(text)?;
    if tokens.is_empty() {
        return Ok(Expr::Fixed(true));
    }
    let mut parser = Parser { tokens, at: 0 };
    let found = parser.all()?;
    match parser.next() {
        None => Ok(found),
        Some(more) => Err(format!("{} is not expected here", more.shown())),
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Token {
    Name(String),
    Text(String),
    /// With its unit, or without one.
    Number(f64, String),
    Sign(&'static str),
}

impl Token {
    fn shown(&self) -> String {
        match self {
            Self::Name(name) => format!("'{name}'"),
            Self::Text(text) => format!("the text '{text}'"),
            Self::Number(number, unit) => format!("{number}{unit}"),
            Self::Sign(sign) => format!("'{sign}'"),
        }
    }
}

const SIGNS: [&str; 18] = [
    "&&", "||", "==", "!=", "<=", ">=", "<", ">", "!", "(", ")", ",", ".", "+", "-", "*", "/", "^",
];

fn tokens(text: &str) -> Result<Vec<Token>, String> {
    let mut found = Vec::new();
    let mut rest = text.trim_start();
    while let Some(first) = rest.chars().next() {
        let run = |keep: &dyn Fn(char) -> bool| {
            let end = rest.find(|ch| !keep(ch)).unwrap_or(rest.len());
            rest.split_at(end)
        };
        if first == '\'' {
            let end = rest[1..].find('\'').ok_or("a text has no closing '")?;
            found.push(Token::Text(rest[1..=end].to_string()));
            rest = &rest[end + 2..];
        } else if first.is_ascii_digit() {
            let (number, after) = run(&|ch| ch.is_ascii_digit() || ch == '.');
            let value = number
                .parse()
                .map_err(|_| format!("{number} is not a number"))?;
            rest = after.trim_start();
            let end = rest.find(|ch: char| !ch.is_ascii_alphabetic());
            let (unit, after) = rest.split_at(end.unwrap_or(rest.len()));
            found.push(Token::Number(value, unit.to_string()));
            rest = after;
        } else if first.is_alphabetic() || first == '_' {
            let (name, after) = run(&|ch| ch.is_alphanumeric() || ch == '_');
            found.push(Token::Name(name.to_string()));
            rest = after;
        } else {
            let sign = SIGNS.iter().find(|sign| rest.starts_with(*sign));
            let sign = sign.ok_or_else(|| format!("'{first}' has no meaning in a condition"))?;
            found.push(Token::Sign(sign));
            rest = &rest[sign.len()..];
        }
        rest = rest.trim_start();
    }
    Ok(found)
}

/// A length of a rule in millimetres. `None` for a unit that KiCad does not
/// have, and for none at all.
pub fn millimetres(number: f64, unit: &str) -> Option<f64> {
    match unit {
        "mm" => Some(number),
        "mil" | "mils" => Some(number * 0.0254),
        "in" => Some(number * 25.4),
        _ => None,
    }
}

struct Parser {
    tokens: Vec<Token>,
    at: usize,
}

/// A piece of a condition, before it is known what it is good for.
enum Piece {
    Truth(Expr),
    Term(Term),
    /// A calculation, or a name that pcbcraft does not know.
    Unknown,
}

impl Parser {
    fn next(&mut self) -> Option<Token> {
        let token = self.tokens.get(self.at).cloned();
        self.at += 1;
        token
    }

    fn takes(&mut self, sign: &str) -> bool {
        let is_next = matches!(self.tokens.get(self.at), Some(Token::Sign(own)) if *own == sign);
        self.at += usize::from(is_next);
        is_next
    }

    fn needs(&mut self, sign: &str) -> Result<(), String> {
        if self.takes(sign) {
            return Ok(());
        }
        Err(match self.next() {
            Some(token) => format!("{} stands where '{sign}' belongs", token.shown()),
            None => format!("'{sign}' is missing at the end"),
        })
    }

    /// The tokens since a place, as they could be written.
    fn since(&self, from: usize) -> String {
        let mut text = String::new();
        for token in &self.tokens[from..self.at.min(self.tokens.len())] {
            match token {
                Token::Name(name) => text.push_str(name),
                Token::Text(own) => text.push_str(&format!("'{own}'")),
                Token::Number(number, unit) => text.push_str(&format!("{number}{unit}")),
                Token::Sign(sign @ ("(" | ")" | "." | "!")) => text.push_str(sign),
                Token::Sign(sign) => text.push_str(&format!(" {sign} ")),
            }
        }
        text
    }

    /// `… && …`, which binds less than `||`.
    fn all(&mut self) -> Result<Expr, String> {
        let mut found = self.any()?;
        while self.takes("&&") {
            found = Expr::And(Box::new(found), Box::new(self.any()?));
        }
        Ok(found)
    }

    fn any(&mut self) -> Result<Expr, String> {
        let mut found = self.compared()?;
        while self.takes("||") {
            found = Expr::Or(Box::new(found), Box::new(self.compared()?));
        }
        Ok(found)
    }

    fn compared(&mut self) -> Result<Expr, String> {
        let from = self.at;
        let left = self.sum()?;
        let signs = Comparison::ALL;
        let how = signs.into_iter().find(|(sign, _)| self.takes(sign));
        let Some((_, how)) = how else {
            return Ok(match left {
                Piece::Truth(found) => found,
                _ => Expr::Unknown(self.since(from)),
            });
        };
        let right = self.sum()?;
        Ok(match (left, right) {
            (Piece::Term(left), Piece::Term(right)) => Expr::Compare(left, how, right),
            _ => Expr::Unknown(self.since(from)),
        })
    }

    /// One piece, or a calculation with several.
    fn sum(&mut self) -> Result<Piece, String> {
        let mut found = self.piece()?;
        while ["+", "-", "*", "/", "^"]
            .iter()
            .any(|sign| self.takes(sign))
        {
            self.piece()?;
            found = Piece::Unknown;
        }
        Ok(found)
    }

    fn piece(&mut self) -> Result<Piece, String> {
        if self.takes("!") {
            return Ok(match self.piece()? {
                Piece::Truth(own) => Piece::Truth(Expr::Not(Box::new(own))),
                _ => Piece::Unknown,
            });
        }
        if self.takes("(") {
            let from = self.at;
            let found = self.all()?;
            // A value in brackets is no condition, and not worth more.
            let is_value = matches!(&found, Expr::Unknown(text) if *text == self.since(from));
            self.needs(")")?;
            return Ok(match is_value {
                true => Piece::Unknown,
                false => Piece::Truth(found),
            });
        }
        let from = self.at;
        match self.next() {
            Some(Token::Text(text)) => Ok(Piece::Term(Term::Text(text))),
            Some(Token::Number(number, unit)) => Ok(millimetres(number, &unit)
                .map_or(Piece::Unknown, |mm| Piece::Term(Term::Millimetres(mm)))),
            Some(Token::Name(name)) if name == "L" => Ok(Piece::Term(Term::Here)),
            Some(Token::Name(object)) => {
                self.needs(".")?;
                self.member(&object, from)
            }
            Some(token) => Err(format!("{} is not expected here", token.shown())),
            None => Err("something is missing at the end".into()),
        }
    }

    /// A property or a function of a thing.
    fn member(&mut self, object: &str, from: usize) -> Result<Piece, String> {
        let name = match self.next() {
            Some(Token::Name(name)) => name,
            Some(token) => return Err(format!("{} is not a property", token.shown())),
            None => return Err(format!("a property of {object} is missing at the end")),
        };
        let side = match object {
            "A" => Some(Side::A),
            "B" => Some(Side::B),
            _ => None,
        };
        if !self.takes("(") {
            let known = side.zip(Property::parse(&name));
            return Ok(known.map_or(Piece::Unknown, |(side, property)| {
                Piece::Term(Term::Property(side, property))
            }));
        }
        let mut given = Vec::new();
        while !self.takes(")") {
            if !given.is_empty() {
                self.needs(",")?;
            }
            given.push(match self.next() {
                Some(Token::Text(text)) => text,
                Some(token) => return Err(format!("{} is not a text", token.shown())),
                None => return Err("')' is missing at the end".into()),
            });
        }
        let known = function(object, side, &name.to_lowercase(), &given);
        let known = known.unwrap_or_else(|| Expr::Unknown(self.since(from)));
        Ok(Piece::Truth(known))
    }
}

/// `None` for a function that pcbcraft does not know.
fn function(object: &str, side: Option<Side>, name: &str, given: &[String]) -> Option<Expr> {
    if object == "AB" && name == "iscoupleddiffpair" {
        return Some(Expr::Coupled);
    }
    let side = side?;
    if name == "isplated" {
        return Some(Expr::Has(side, Trait::Plated));
    }
    let [given] = given else {
        return None;
    };
    if let Some(area) = AreaAsk::parse(name, given) {
        return Some(Expr::InArea(side, area));
    }
    let own = given.clone();
    let yard = |back: Option<bool>| {
        // `A`, `B`, and classes of components do not name a part.
        let is_part = !matches!(given.as_str(), "A" | "B") && !given.contains('$');
        is_part.then(|| {
            Expr::InCourtyard(
                side,
                Yard {
                    part: given.clone(),
                    back,
                },
            )
        })
    };
    let what = match name {
        "hasnetclass" => Trait::NetClass(own),
        "hasexactnetclass" => Trait::ExactNetClass(own),
        "memberoffootprint" => Trait::Part(own),
        "existsonlayer" => Trait::OnLayer(own),
        "indiffpair" => Trait::DiffPair(own),
        "intersectscourtyard" | "insidecourtyard" => return yard(None),
        "intersectsfrontcourtyard" | "insidefrontcourtyard" => return yard(Some(false)),
        "intersectsbackcourtyard" | "insidebackcourtyard" => return yard(Some(true)),
        _ => return None,
    };
    Some(Expr::Has(side, what))
}

impl Layers {
    /// By the word of a `(layer …)` clause. `None` for a name that not every
    /// board has.
    pub fn parse(word: &str) -> Option<Self> {
        match word {
            "outer" => Some(Self::Outer),
            "inner" => Some(Self::Inner),
            name => is_layer(name).then(|| Self::Named(name.to_string())),
        }
    }

    /// Whether some copper layer can be meant.
    pub(super) fn are_copper(&self) -> bool {
        match self {
            Self::Named(name) => is_pattern(name) || name.ends_with(".Cu"),
            _ => true,
        }
    }

    /// Whether a copper layer is meant.
    pub fn has(&self, layer: &str) -> bool {
        let is_outer = matches!(layer, "F.Cu" | "B.Cu");
        match self {
            Self::All => true,
            Self::Outer => is_outer,
            Self::Inner => !is_outer,
            Self::Named(name) => matches(name, layer),
        }
    }
}

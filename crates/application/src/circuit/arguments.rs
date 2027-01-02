//! What a script says of a part, as an element.

use anyhow::{bail, ensure, Context, Result};
use pcbcraft_domain::circuit::{
    read, read_written, Beyond, BiasCurve, Breakdown, Channel, Diode, Drive, Element, GateCharge,
    Mosfet, Unit,
};
use pcbcraft_domain::electrical::{is_bead_value, passive_kind, Kind};
use pcbcraft_domain::names::{letters, unknown};
use serde_json::{json, Map, Value};

use super::run::short;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PartKind {
    Resistor,
    Capacitor,
    Inductor,
    Bead,
    Diode,
    Mosfet,
    Voltage,
    Current,
    Load,
}

/// The keys that choose how a source goes over time.
const FORMS: [&str; 4] = ["value", "step", "points", "pulse"];

impl PartKind {
    pub const ALL: [Self; 9] = [
        Self::Resistor,
        Self::Capacitor,
        Self::Inductor,
        Self::Bead,
        Self::Diode,
        Self::Mosfet,
        Self::Voltage,
        Self::Current,
        Self::Load,
    ];

    /// Also the name of the function that adds one.
    pub fn name(self) -> &'static str {
        match self {
            Self::Resistor => "resistor",
            Self::Capacitor => "capacitor",
            Self::Inductor => "inductor",
            Self::Bead => "bead",
            Self::Diode => "diode",
            Self::Mosfet => "mosfet",
            Self::Voltage => "voltage",
            Self::Current => "current",
            Self::Load => "load",
        }
    }

    fn keys(self) -> &'static [&'static str] {
        match self {
            Self::Resistor => &["value", "keeps"],
            Self::Capacitor => &["value", "keeps", "esr", "esl", "start"],
            Self::Inductor => &["value", "keeps", "resistance", "start"],
            Self::Bead => &["value", "keeps", "resistance"],
            Self::Diode => &[
                "forward",
                "at",
                "breakdown",
                "clamp",
                "clamp_at",
                "both_ways",
                "capacitance",
            ],
            Self::Mosfet => &[
                "channel",
                "threshold",
                "resistance",
                "at",
                "ciss",
                "crss",
                "body",
            ],
            Self::Voltage | Self::Current => &[
                "value", "step", "points", "pulse", "at", "rise", "width", "period",
            ],
            Self::Load => &["power", "above"],
        }
    }

    pub(super) fn has_plain_value(self) -> bool {
        self.keys().contains(&"value")
    }

    pub(super) fn example(self) -> &'static str {
        match self {
            Self::Diode => "#{ forward: \"0.45V\", at: \"1A\" }",
            Self::Mosfet => {
                "#{ channel: \"p\", threshold: \"1.5V\", resistance: \"50mΩ\", at: \"10V\" }"
            }
            Self::Load => "#{ power: \"6W\", above: \"8V\" }",
            _ => "#{ value: 10 }",
        }
    }

    /// Whether a source gets another form over time, to which the arguments of
    /// the old one mean nothing.
    pub(super) fn is_other_form(self, old: &Map<String, Value>, new: &Map<String, Value>) -> bool {
        let is_new = |form: &&str| new.contains_key(*form) && !old.contains_key(*form);
        matches!(self, Self::Voltage | Self::Current) && FORMS.iter().any(is_new)
    }
}

/// What a part of the schematic is, when its value can say what it does.
pub(super) fn kind_of(reference: &str, value: &str) -> Option<PartKind> {
    let is_bead = letters(reference) == "FB" || is_bead_value(value);
    Some(match passive_kind(reference) {
        // In the place of a bead that nobody needs.
        _ if is_bead && read_written(value, Unit::Ohm) == Ok(0.0) => PartKind::Resistor,
        _ if is_bead => PartKind::Bead,
        Some(Kind::Resistor) => PartKind::Resistor,
        Some(Kind::Capacitor) => PartKind::Capacitor,
        Some(Kind::Inductor) => PartKind::Inductor,
        None => return None,
    })
}

/// What a part of the schematic is whose value does not say what it does, when
/// somebody else says it.
pub(super) fn kind_by(reference: &str, known: Option<&Map<String, Value>>) -> Result<PartKind> {
    let is_said = |keys: &[&str]| {
        let value = |key: &&str| known.and_then(|own| own.get(*key));
        keys.iter().filter_map(value).any(|own| !own.is_null())
    };
    match letters(reference).as_str() {
        "F" if is_said(&["value"]) => Ok(PartKind::Resistor),
        "F" => bail!(
            "the value of a fuse is its rating. Say with value what it has as a resistor: its \
             cold resistance by the datasheet"
        ),
        "D" | "LED" if is_said(&["forward", "breakdown"]) => Ok(PartKind::Diode),
        "D" | "LED" => bail!(
            "the value of a diode does not say what it does. Say it by its datasheet: forward and \
             at, and for a clamp breakdown, clamp, and clamp_at"
        ),
        _ => bail!(
            "only R, C, L, and FB have a value that says what they do, and a fuse and a diode can \
             be told. Describe on the nets of {reference} what it does there: load or current for \
             what a chip takes, diode, or mosfet"
        ),
    }
}

/// The value in the field of a symbol.
pub(super) fn written(kind: PartKind, text: &str) -> Result<f64> {
    if kind == PartKind::Bead {
        // `600R@100MHz` and `FB600R` are ways to write 600R.
        let own = text.split('@').next().unwrap_or_default().trim();
        let own = own.strip_prefix("FB").unwrap_or(own);
        return read_written(own, Unit::Ohm).ok().with_context(|| {
            format!(
                "'{text}' does not begin with its impedance at 100 MHz, such as 600R; write it \
                 into the schematic, or give the bead a value of its own"
            )
        });
    }
    let unit = match kind {
        PartKind::Capacitor => Unit::Farad,
        PartKind::Inductor => Unit::Henry,
        _ => Unit::Ohm,
    };
    Ok(read_written(text, unit)?)
}

pub(super) fn element(kind: PartKind, args: &Map<String, Value>) -> Result<Element> {
    for key in args.keys() {
        if !kind.keys().contains(&&**key) {
            bail!("{}", unknown("key", key, kind.keys()));
        }
    }
    let args = Args(args);
    Ok(match kind {
        PartKind::Resistor => Element::Resistor {
            ohms: args.in_use(args.at_least_zero("value", Unit::Ohm)?)?,
        },
        PartKind::Capacitor => capacitor(&args)?,
        PartKind::Inductor => Element::Inductor {
            henries: args.in_use(args.above_zero("value", Unit::Henry)?)?,
            resistance: args.at_least_zero("resistance", Unit::Ohm)?,
            start: args.number("start", Unit::Ampere)?,
        },
        PartKind::Bead => Element::Bead {
            ohms: args.in_use(args.above_zero("value", Unit::Ohm)?)?,
            resistance: args.at_least_zero("resistance", Unit::Ohm)?,
        },
        PartKind::Diode => Element::Diode(diode(&args)?),
        PartKind::Mosfet => Element::Mosfet(mosfet(&args)?),
        PartKind::Voltage => Element::Voltage(drive(&args, Unit::Volt)?),
        PartKind::Current => Element::Current(drive(&args, Unit::Ampere)?),
        PartKind::Load => Element::Load {
            watts: args
                .above_zero("power", Unit::Watt)?
                .context("a load needs power")?,
            above: args.above_zero("above", Unit::Volt)?.context(
                "a load needs above: the voltage below which it no longer takes its full power, \
                 such as the undervoltage lockout of a converter",
            )?,
        },
    })
}

/// An element that a disturbance is made of, as somebody would describe it.
pub(super) fn described(element: &Element) -> (PartKind, Map<String, Value>) {
    let source = |drive: &Drive| match drive {
        Drive::Constant(value) => json!({ "value": value }),
        Drive::Points(points) => json!({ "points": points }),
        Drive::Pulses { low, high, .. } => json!({ "pulse": [low, high] }),
    };
    let (kind, args) = match element {
        Element::Resistor { ohms } | Element::Contact { ohms, .. } => {
            (PartKind::Resistor, json!({ "value": ohms }))
        }
        Element::Capacitor {
            farads, esr, esl, ..
        } => {
            let args = json!({ "value": farads, "esr": esr, "esl": esl });
            (PartKind::Capacitor, args)
        }
        Element::Inductor {
            henries,
            resistance,
            ..
        } => {
            let args = json!({ "value": henries, "resistance": resistance });
            (PartKind::Inductor, args)
        }
        Element::Bead { ohms, resistance } => {
            let args = json!({ "value": ohms, "resistance": resistance });
            (PartKind::Bead, args)
        }
        Element::Voltage(drive) => (PartKind::Voltage, source(drive)),
        Element::Current(drive) => (PartKind::Current, source(drive)),
        Element::Diode(_) => (PartKind::Diode, json!({})),
        Element::Mosfet(_) => (PartKind::Mosfet, json!({})),
        Element::Load { watts, above } => {
            (PartKind::Load, json!({ "power": watts, "above": above }))
        }
    };
    let args = args.as_object().cloned().unwrap_or_default();
    (kind, args)
}

const NO_VALUE: &str = "it needs a value";

fn capacitor(args: &Args) -> Result<Element> {
    let value = args.above_zero("value", Unit::Farad)?;
    let curve = args.bias_curve()?;
    Ok(Element::Capacitor {
        farads: match curve {
            Some(_) => value.context(NO_VALUE)?,
            None => args.in_use(value)?,
        },
        curve,
        esr: args.at_least_zero("esr", Unit::Ohm)?,
        esl: args.at_least_zero("esl", Unit::Henry)?,
        start: args.number("start", Unit::Volt)?,
    })
}

fn diode(args: &Args) -> Result<Diode> {
    const FORWARD: &str = "a diode needs forward and at: the forward voltage, and at which current";
    let volts = args.above_zero("breakdown", Unit::Volt)?;
    let clamp = args.above_zero("clamp", Unit::Volt)?;
    let clamp_at = args.above_zero("clamp_at", Unit::Ampere)?;
    let ohms = match (volts, clamp, clamp_at) {
        (_, None, None) => None,
        (Some(volts), Some(clamp), Some(amperes)) => {
            ensure!(clamp > volts, "clamp is a voltage above breakdown");
            Some((clamp - volts) / amperes)
        }
        _ => bail!(
            "breakdown, clamp, and clamp_at belong together: where the diode begins to conduct, \
             and the voltage it has at the current clamp_at"
        ),
    };
    let forward = args.above_zero("forward", Unit::Volt)?;
    let at = args.above_zero("at", Unit::Ampere)?;
    let is_two_way = match args.0.get("both_ways") {
        None => false,
        Some(value) => value.as_bool().context("both_ways is true or false")?,
    };
    let forward = match (forward.zip(at), is_two_way) {
        (None, true) if volts.is_some() && forward.is_none() && at.is_none() => None,
        (_, true) => bail!("a clamp for both_ways has breakdown, and neither forward nor at"),
        (own, false) => Some(own.context(FORWARD)?),
    };
    Ok(Diode {
        forward,
        breakdown: volts.map(|volts| Breakdown {
            volts,
            ohms,
            known_to: clamp_at,
            beyond: Beyond::Straight,
        }),
        capacitance: args.above_zero("capacitance", Unit::Farad)?,
    })
}

/// Of the body diode of silicon.
const BODY_DIODE: f64 = 0.8;

fn mosfet(args: &Args) -> Result<Mosfet> {
    let channel = match args.0.get("channel").and_then(Value::as_str) {
        Some("n" | "N") => Channel::N,
        Some("p" | "P") => Channel::P,
        _ => bail!("a MOSFET needs its channel, \"n\" or \"p\""),
    };
    let threshold = args.above_zero("threshold", Unit::Volt)?;
    let threshold = threshold.context("a MOSFET needs its threshold, a voltage above 0")?;
    const RESISTANCE: &str = "a MOSFET needs resistance and at: what it has between drain and \
                              source when it is on, and with which voltage on the gate";
    let ohms = args.above_zero("resistance", Unit::Ohm)?;
    let ohms = ohms.context(RESISTANCE)?;
    let at = args.above_zero("at", Unit::Volt)?.context(RESISTANCE)?;
    ensure!(at > threshold, "at is a gate voltage above the threshold");
    let ciss = args.above_zero("ciss", Unit::Farad)?;
    let crss = args.above_zero("crss", Unit::Farad)?;
    let gate = match (ciss, crss) {
        (None, None) => None,
        (Some(ciss), Some(crss)) => {
            ensure!(ciss >= crss, "crss is a part of ciss, so it is not larger");
            Some(GateCharge {
                to_source: ciss - crss,
                to_drain: crss,
            })
        }
        _ => bail!("ciss and crss belong together: the datasheet has both"),
    };
    Ok(Mosfet {
        channel,
        threshold,
        ohms,
        at,
        body: args.above_zero("body", Unit::Volt)?.unwrap_or(BODY_DIODE),
        gate,
    })
}

/// How long an edge takes when nobody says so: next to nothing.
const EDGE: f64 = 10e-9;

fn drive(args: &Args, unit: Unit) -> Result<Drive> {
    let forms = FORMS.iter().filter(|form| args.0.contains_key(**form));
    let form = match forms.collect::<Vec<_>>()[..] {
        [form] => *form,
        [] => bail!("a source needs one of {}", FORMS.join(", ")),
        _ => bail!("a source has only one of {}", FORMS.join(", ")),
    };
    let allowed: &[&str] = match form {
        "step" => &["at", "rise"],
        "pulse" => &["at", "rise", "width", "period"],
        _ => &[],
    };
    for key in args.0.keys().filter(|key| *key != form) {
        ensure!(allowed.contains(&&**key), "{key} means nothing with {form}");
    }
    let at = args.at_least_zero("at", Unit::Second)?.unwrap_or(0.0);
    let rise = args.above_zero("rise", Unit::Second)?;
    Ok(match form {
        "value" => Drive::Constant(args.number("value", unit)?.context(NO_VALUE)?),
        "step" => {
            let (from, to) = args.pair("step", unit)?;
            let edge = at + rise.unwrap_or(EDGE);
            let mut points = vec![(0.0, from), (edge, to)];
            if at > 0.0 {
                points.insert(1, (at, from));
            }
            Drive::Points(points)
        }
        "points" => Drive::Points(args.points("points", unit)?),
        _ => {
            let (low, high) = args.pair("pulse", unit)?;
            let period = args.above_zero("period", Unit::Second)?;
            let period = period.context("a pulse needs its period")?;
            let width = args.above_zero("width", Unit::Second)?;
            let width = width.unwrap_or(period / 2.0);
            let rise = rise.unwrap_or(EDGE.min(period / 1000.0));
            ensure!(
                rise < width && width + rise < period,
                "a pulse is longer than its rise, and both fit into the period"
            );
            Drive::Pulses {
                low,
                high,
                at,
                width,
                period,
                rise,
            }
        }
    })
}

/// A number in the SI unit, or a text such as `10uF`.
pub(crate) fn amount(value: &Value, unit: Unit) -> Result<f64> {
    match value {
        Value::Number(number) => number.as_f64().context("too large a number"),
        Value::String(text) => Ok(read(text, unit)?),
        _ => bail!("a value is a number or a text such as \"10uF\""),
    }
}

struct Args<'a>(&'a Map<String, Value>);

impl Args<'_> {
    fn number(&self, key: &str, unit: Unit) -> Result<Option<f64>> {
        let value = self.0.get(key).filter(|value| !value.is_null());
        value
            .map(|value| amount(value, unit).with_context(|| key.to_string()))
            .transpose()
    }

    fn at_least_zero(&self, key: &str, unit: Unit) -> Result<Option<f64>> {
        let value = self.number(key, unit)?;
        ensure!(value.is_none_or(|own| own >= 0.0), "{key} is below 0");
        Ok(value)
    }

    fn above_zero(&self, key: &str, unit: Unit) -> Result<Option<f64>> {
        let value = self.number(key, unit)?;
        ensure!(value.is_none_or(|own| own > 0.0), "{key} has to be above 0");
        Ok(value)
    }

    /// What is left of a value in use, when `keeps` is one share.
    fn in_use(&self, value: Option<f64>) -> Result<f64> {
        let value = value.context(NO_VALUE)?;
        let Some(keeps) = self.0.get("keeps").filter(|own| !own.is_null()) else {
            return Ok(value);
        };
        ensure!(
            !keeps.is_object(),
            "only a capacitor keeps another share at each voltage"
        );
        let share = keeps.as_f64().filter(|own| *own > 0.0 && *own <= 1.0);
        let share = share.context("keeps is the share that is left, above 0 and up to 1")?;
        Ok(short(value * share))
    }

    /// `keeps` as shares at voltages, such as `{"0V": 1, "22V": 0.2}`.
    fn bias_curve(&self) -> Result<Option<BiasCurve>> {
        let Some(shares) = self.0.get("keeps").and_then(Value::as_object) else {
            return Ok(None);
        };
        let points = shares.iter().map(|(volts, share)| {
            let share = share.as_f64().context("a share is a number up to 1")?;
            Ok((read(volts, Unit::Volt)?, share))
        });
        let points: Result<Vec<(f64, f64)>> = points.collect();
        let curve = points.and_then(|points| Ok(BiasCurve::new(points)?));
        Ok(Some(curve.context("keeps")?))
    }

    fn pair(&self, key: &str, unit: Unit) -> Result<(f64, f64)> {
        let pair = self.0.get(key).and_then(Value::as_array);
        let Some([from, to]) = pair.map(Vec::as_slice) else {
            bail!("{key} is two values: from, and to");
        };
        let read = |value| amount(value, unit).with_context(|| key.to_string());
        Ok((read(from)?, read(to)?))
    }

    fn points(&self, key: &str, unit: Unit) -> Result<Vec<(f64, f64)>> {
        const SHAPE: &str = "points is a list of [time, value]";
        let rows = self.0.get(key).and_then(Value::as_array).context(SHAPE)?;
        let mut points: Vec<(f64, f64)> = Vec::new();
        for row in rows {
            let Some([time, value]) = row.as_array().map(Vec::as_slice) else {
                bail!(SHAPE);
            };
            let time = amount(time, Unit::Second).context("the time of a point")?;
            let value = amount(value, unit).context("the value of a point")?;
            let before = points.last().map_or(-1.0, |(before, _)| *before);
            ensure!(
                time >= 0.0 && time > before,
                "the times of points grow from 0 on"
            );
            points.push((time, value));
        }
        let (first, value) = *points.first().context(SHAPE)?;
        if first > 0.0 {
            points.insert(0, (0.0, value));
        }
        Ok(points)
    }
}

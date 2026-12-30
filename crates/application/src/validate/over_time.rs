//! What signals and parts of a circuit may do over time.

use anyhow::{bail, Context, Result};
use pcbcraft_domain::chart::labelled;
use pcbcraft_domain::circuit::{Signal, Transient, Unit};
use serde::Deserialize;
use serde_json::{json, Value};

use super::limits::{beyond, is_above, limit_schema, within, Limits, Reading};
use super::validator::Line;
use crate::circuit::arguments::amount;
use crate::circuit::measure::{signal_of, unit_of, Window};
use crate::ports::Limit;

/// The schema lets one of three through: a signal with limits, a signal with a
/// level and the longest time beyond it, and the energy of a part with limits.
#[derive(Debug, Clone, Deserialize)]
pub(super) struct Expected {
    signal: Option<Value>,
    energy: Option<String>,
    #[serde(flatten)]
    limits: Limits,
    above: Option<Value>,
    below: Option<Value>,
    longest: Option<Value>,
    from: Option<Value>,
    to: Option<Value>,
}

/// The nets that limits name, each with its place in the file.
pub(super) fn named_nets<'a>(
    limits: impl Iterator<Item = (&'a String, &'a Expected)>,
) -> Vec<(String, String)> {
    let nets = limits.flat_map(|(name, own)| {
        let nets = own.nets().into_iter();
        nets.map(move |net| (format!("expect {name}"), net))
    });
    nets.collect()
}

/// The schema of `expect`: limits by their names. `more` are keys that a test
/// type adds to each.
pub(super) fn expect_schema(more: &Value) -> Value {
    let amount = json!({ "type": ["string", "number"] });
    let level = limit_schema(&[Unit::Volt, Unit::Ampere]);
    let joules = limit_schema(&[Unit::Joule]);
    let has = |key: &str| json!({ "required": [key] });
    let mut properties = json!({
        "signal": {},
        "energy": { "type": "string", "minLength": 1 },
        "min": {},
        "max": {},
        "above": level,
        "below": level,
        "longest": limit_schema(&[Unit::Second]),
        "from": amount,
        "to": amount
    });
    if let (Some(all), Some(more)) = (properties.as_object_mut(), more.as_object()) {
        all.extend(more.clone());
    }
    json!({
        "type": "object",
        "minProperties": 1,
        // A line is skipped by its first word.
        "propertyNames": { "pattern": "^\\S+$" },
        "additionalProperties": {
            "type": "object",
            "additionalProperties": false,
            "oneOf": [has("signal"), has("energy")],
            "anyOf": [has("min"), has("max"), has("longest")],
            "dependentSchemas": {
                "energy": {
                    "properties": { "min": joules, "max": joules },
                    "not": has("longest")
                },
                "signal": { "properties": { "min": level, "max": level } },
                "above": has("longest"),
                "below": has("longest"),
                "longest": {
                    "oneOf": [has("above"), has("below")],
                    "not": { "anyOf": [has("min"), has("max")] }
                }
            },
            "properties": properties
        }
    })
}

impl Expected {
    /// The nets that its signal names.
    pub fn nets(&self) -> Vec<String> {
        let signal = self.signal.as_ref().map(signal_of);
        match signal {
            Some(Ok(Signal::Net(net))) => vec![net],
            Some(Ok(Signal::Between(one, other))) => vec![one, other],
            Some(Ok(Signal::Current(_)) | Err(_)) | None => Vec::new(),
        }
    }

    /// The signal that it is about, unless it is about energy.
    pub fn measured(&self) -> Result<Option<(Signal, Unit)>> {
        let signal = self.signal.as_ref().map(signal_of).transpose()?;
        Ok(signal.map(|signal| {
            let unit = unit_of(&signal);
            (signal, unit)
        }))
    }

    pub fn line(&self, name: &str, result: &Transient) -> Result<Line> {
        let (from, to) = Window::new(self.from.clone(), self.to.clone()).times(result)?;
        if let Some(part) = &self.energy {
            let own = Reading {
                value: result.energy(part, from, to)?,
                at: None,
            };
            let (name, what) = (format!("{name} {part}"), format!("the energy in {part}"));
            return self.limits.line(&name, &what, Unit::Joule, [own; 2]);
        }
        let signal = signal_of(self.signal.as_ref().context("a limit needs its signal")?)?;
        if let Some(longest) = &self.longest {
            return self.time_beyond(name, &signal, longest, result, (from, to));
        }
        let own = result.summary(&signal, from, to)?;
        let extremes = [(own.min, own.min_at), (own.max, own.max_at)].map(|(value, at)| Reading {
            value,
            at: Some((at, Unit::Second)),
        });
        let name = format!("{name} {signal}");
        self.limits
            .line(&name, &signal.to_string(), unit_of(&signal), extremes)
    }

    /// How long a signal stays beyond a level at a stretch.
    fn time_beyond(
        &self,
        name: &str,
        signal: &Signal,
        longest: &Value,
        result: &Transient,
        window: (f64, f64),
    ) -> Result<Line> {
        let longest = amount(longest, Unit::Second).context("longest")?;
        let (level, side) = match (&self.above, &self.below) {
            (Some(level), None) => (level, "above"),
            (None, Some(level)) => (level, "below"),
            _ => bail!("longest needs a level, above or below"),
        };
        let unit = unit_of(signal);
        let level = amount(level, unit).context(side)?;
        let found = result.longest_beyond(signal, level, side == "above", window)?;
        let beyond_what = format!("{side} {}", labelled(level, unit.symbol()));
        let time = |own: f64| labelled(own, Unit::Second.symbol());
        let length = found.map_or(0.0, |own| own.length());
        let finding = found.filter(|_| is_above(length, longest)).map(|own| {
            let text = format!(
                "{signal} is {beyond_what} for {} from {} on, longer than {}",
                time(length),
                time(own.from),
                time(longest)
            );
            beyond(text, length, longest, Unit::Second)
        });
        let held = finding.is_none().then(|| {
            let what = format!("the longest time of {signal} {beyond_what}");
            within(&what, length, Limit::Max(longest), Unit::Second)
        });
        let name = match found {
            Some(_) => format!("{name} {signal} {beyond_what} for {}", time(length)),
            None => format!("{name} {signal} never {beyond_what}"),
        };
        Ok(Line {
            held: held.into_iter().collect(),
            ..Line::from_findings(&name, finding.into_iter().collect(), 1)
        })
    }
}

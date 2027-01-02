//! What signals and parts of a circuit may do over time.

use anyhow::{bail, Context, Result};
use pcbcraft_domain::chart::{labelled, Chart, Level, Scale};
use pcbcraft_domain::circuit::{Signal, Summary, Transient, Unit};
use serde::Deserialize;
use serde_json::{json, Value};

use super::limits::{beyond, is_above, limit_schema, within, Bound, Limits, Reading, MAX, MIN};
use super::validator::Line;
use crate::circuit::arguments::amount;
use crate::circuit::measure::{curve, curve_notes, panel_of, signal_of, unit_of, Window};
use crate::circuit::spec::Named;
use crate::ports::{Finding, Limit, TestStatus};

/// How many tenths of the time a signal gets to reach its limit, when it goes on
/// as it was at the end. What is slower than that has settled.
const TENTHS: f64 = 100.0;

/// A signal that moves by less than this share of its range in the last tenth of
/// the time has settled.
const MOVES: f64 = 0.01;

/// Where decades of time begin, which have no 0. The fastest disturbance has its
/// peak within a nanosecond.
const FIRST_SHOWN: f64 = 1e-10;

/// What is not known because a signal still moves when the calculation ends.
enum Ending {
    /// It gets beyond its limit when it goes on like this.
    Beyond(Box<Finding>),
    /// It stays inside, and its highest or lowest value is another one.
    Inside(String),
}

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

/// The nets and parts that limits name.
pub(super) fn named<'a>(limits: impl Iterator<Item = (&'a String, &'a Expected)>) -> Named {
    let mut named = Named::default();
    for (name, own) in limits {
        let place = format!("expect {name}");
        named
            .parts
            .extend(own.energy.clone().map(|part| (place.clone(), part)));
        match own.signal.as_ref().map(signal_of) {
            Some(Ok(Signal::Net(net))) => named.nets.push((place, net)),
            Some(Ok(Signal::Between(one, other))) => {
                named.nets.extend([(place.clone(), one), (place, other)]);
            }
            Some(Ok(Signal::Current(part))) => named.parts.push((place, part)),
            Some(Err(_)) | None => {}
        }
    }
    named
}

/// Says what goes beyond its datasheet: clamps whose voltage is only a guess, and
/// capacitors whose capacitance is.
pub(super) fn datasheet_notes(result: &Transient) -> Vec<String> {
    let clamps = result.beyond_the_datasheet().into_iter();
    let notes = clamps.map(|(name, most, known)| {
        let [most, known] = [most, known].map(|own| labelled(own, Unit::Ampere.symbol()));
        format!("{name} takes {most}, and its voltage is known up to {known}: beyond that it is only a straight line")
    });
    notes.chain(curve_notes(result)).collect()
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
    /// The signal that it is about, unless it is about energy.
    pub fn measured(&self) -> Result<Option<(Signal, Unit)>> {
        let signal = self.signal.as_ref().map(signal_of).transpose()?;
        Ok(signal.map(|signal| {
            let unit = unit_of(&signal);
            (signal, unit)
        }))
    }

    /// The signal in each run with the limits that it is held against, over the
    /// time that counts. A run without a name is the only one. Energy has no curve.
    pub fn chart(
        &self,
        title: &str,
        runs: &[(String, &Transient)],
        scale: Scale,
    ) -> Result<Option<Chart>> {
        let Some((signal, unit)) = self.measured()? else {
            return Ok(None);
        };
        let window = Window::new(self.from.clone(), self.to.clone());
        let mut panel = panel_of(unit);
        for (run, result) in runs {
            let name = match run.is_empty() {
                true => signal.to_string(),
                false => format!("{signal}, {run}"),
            };
            let (from, to) = window.times(result)?;
            let from = match scale {
                Scale::Linear => from,
                Scale::Logarithmic => from.max(FIRST_SHOWN),
            };
            let line = curve(name, &signal, result, (from, to), scale)?;
            panel.lines.push(line);
        }
        let beyond = |side: &str| {
            let longest = self.longest.as_ref();
            let longest = longest.map(|own| amount(own, Unit::Second)).transpose()?;
            let longest = longest.map_or(String::new(), |own| {
                format!("at most {} ", labelled(own, Unit::Second.symbol()))
            });
            anyhow::Ok(format!("{longest}{side}"))
        };
        for (name, limit) in [
            ("at least".to_string(), &self.limits.min),
            ("at most".to_string(), &self.limits.max),
            (beyond("above")?, &self.above),
            (beyond("below")?, &self.below),
        ] {
            let limit = limit.as_ref().map(|own| amount(own, unit)).transpose()?;
            let level = limit.map(|own| Level::flat(name, own));
            panel.levels.extend(level);
        }
        let chart = Chart {
            scale,
            ..Chart::over_time(Some(title.into()), vec![panel])
        };
        Ok(chart.drawable())
    }

    /// A line for each limit.
    pub fn bounds(&self, name: &str, result: &Transient) -> Result<Vec<Bound>> {
        let (from, to) = Window::new(self.from.clone(), self.to.clone()).times(result)?;
        if let Some(part) = &self.energy {
            let own = Reading {
                value: result.energy(part, from, to)?,
                at: None,
            };
            let (name, what) = (format!("{name} {part}"), format!("the energy in {part}"));
            return self.limits.bounds(&name, &what, Unit::Joule, [own; 2]);
        }
        let signal = signal_of(self.signal.as_ref().context("a limit needs its signal")?)?;
        if let Some(longest) = &self.longest {
            let line = self.time_beyond(name, &signal, longest, result, (from, to))?;
            let side = "longest";
            return Ok(vec![Bound { side, line }]);
        }
        let own = result.summary(&signal, from, to)?;
        let extremes = [(own.min, own.min_at), (own.max, own.max_at)].map(|(value, at)| Reading {
            value,
            at: Some((at, Unit::Second)),
        });
        let unit = unit_of(&signal);
        let (name, what) = (format!("{name} {signal}"), signal.to_string());
        let mut bounds = self.limits.bounds(&name, &what, unit, extremes)?;
        let ending = self.ending(&signal, &own, result, (from, to))?;
        if let Some((side, ending)) = ending {
            let mut bounds = bounds.iter_mut();
            let own = bounds.find(|own| own.side == side);
            let line = &mut own.context("the signal is on its way to no limit")?.line;
            match ending {
                // Nobody knows then whether it stays inside.
                Ending::Beyond(finding) => {
                    *line = Line::from_findings(&line.name, vec![*finding], 1);
                }
                Ending::Inside(note) => line.notes.push(note),
            }
        }
        Ok(bounds)
    }

    /// Whether the calculation ends while a signal is on its way to its limit, and to
    /// which one. In each tenth of the time it is taken to go on by the same share of
    /// the tenth before, as a capacitor does that is charged through a resistor.
    fn ending(
        &self,
        signal: &Signal,
        own: &Summary,
        result: &Transient,
        (from, to): (f64, f64),
    ) -> Result<Option<(&'static str, Ending)>> {
        let tenth = (to - from) / 10.0;
        let before = result.at(signal, to - tenth)?;
        let earlier = result.at(signal, to - 2.0 * tenth)?;
        let moved = own.last - before;
        let (key, limit, extreme_at) = match moved > 0.0 {
            true => (MAX, &self.limits.max, own.max_at),
            false => (MIN, &self.limits.min, own.min_at),
        };
        let (way, side, extreme) = match moved > 0.0 {
            true => ("rises", "above", "highest"),
            false => ("falls", "below", "lowest"),
        };
        let Some(limit) = limit else {
            return Ok(None);
        };
        let unit = unit_of(signal);
        let limit = amount(limit, unit)?;
        let share = moved / (before - earlier);
        let left = match share > 0.0 && share < 1.0 {
            true => moved.abs() * share / (1.0 - share),
            false => f64::INFINITY,
        };
        let room = (limit - own.last) * moved.signum();
        let is_last = to >= result.end() && extreme_at >= to - tenth / 10.0;
        if !is_last || room <= 0.0 {
            return Ok(None);
        }
        let [last, limit_told] = [own.last, limit].map(|own| labelled(own, unit.symbol()));
        let end = labelled(to, Unit::Second.symbol());
        let moving = format!("{signal} still {way} when the calculation ends, {last} at {end}");
        if room > left.min(moved.abs() * TENTHS) {
            let is_moving = moved.abs() > MOVES * (own.max - own.min);
            return Ok(is_moving.then(|| {
                let note =
                    format!("{moving}, so that is not its {extreme} value: a longer time shows it");
                (key, Ending::Inside(note))
            }));
        }
        let text = format!(
            "{moving}, and gets {side} {limit_told} if it goes on like this: take a longer time"
        );
        let finding = Finding {
            status: Some(TestStatus::Warning),
            ..beyond(text, own.last, limit, unit)
        };
        Ok(Some((key, Ending::Beyond(Box::new(finding)))))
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
        let end = result.end();
        let is_open = window.1 >= end && {
            let by = result.at(signal, end)? - level;
            by != 0.0 && (by > 0.0) == (side == "above")
        };
        let open = (is_open && !is_above(length, longest)).then(|| {
            let text = format!(
                "{signal} is still {beyond_what} when the calculation ends at {}, so nobody knows whether it is for longer than {}: take a longer time",
                time(end),
                time(longest)
            );
            Finding {
                status: Some(TestStatus::Warning),
                ..beyond(text, length, longest, Unit::Second)
            }
        });
        let finding = found.filter(|_| is_above(length, longest)).map(|own| {
            let text = format!(
                "{signal} is {beyond_what} for {} from {} on, longer than {}",
                time(length),
                time(own.from),
                time(longest)
            );
            beyond(text, length, longest, Unit::Second)
        });
        let held = (finding.is_none() && open.is_none()).then(|| {
            let what = format!("the longest time of {signal} {beyond_what}");
            within(&what, length, Limit::Max(longest), Unit::Second)
        });
        let name = match found {
            Some(_) => format!("{name} {signal} {beyond_what} for {}", time(length)),
            None => format!("{name} {signal} never {beyond_what}"),
        };
        Ok(Line {
            held: held.into_iter().collect(),
            ..Line::from_findings(&name, finding.or(open).into_iter().collect(), 1)
        })
    }
}

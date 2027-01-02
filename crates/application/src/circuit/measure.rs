//! Questions about voltages and currents over time, as a script asks them.

use std::collections::BTreeMap;

use anyhow::{bail, ensure, Context, Result};
use pcbcraft_domain::chart::{labelled, Chart, Level, Line, Panel, Scale};
use pcbcraft_domain::circuit::{Signal, Transient, Unit};
use serde::Deserialize;
use serde_json::{json, Map, Value};

use super::arguments::amount;
use super::run::short;
use crate::chart::volts_or_amperes;

/// Which capacitances are only a guess, because the voltage goes beyond the points
/// that somebody gave. One line for all that have the same last point.
pub fn curve_notes(result: &Transient) -> Vec<String> {
    let what = "goes beyond";
    beyond_curves(result.beyond_the_curve(), what, "so a peak may be too low")
}

/// The same for capacitors that are past their curve at rest.
pub(super) fn curve_notes_at_rest(beyond: Vec<(&str, f64)>) -> Vec<String> {
    let what = "at rest is beyond";
    beyond_curves(beyond, what, "so there may be less of it")
}

/// `beyond` are capacitors with the last voltage of their curves.
fn beyond_curves(beyond: Vec<(&str, f64)>, what: &str, so: &str) -> Vec<String> {
    let mut alike: BTreeMap<String, Vec<&str>> = BTreeMap::new();
    for (name, volts) in beyond {
        let volts = labelled(volts, Unit::Volt.symbol());
        alike.entry(volts).or_default().push(name);
    }
    let notes = alike.iter().map(|(volts, names)| {
        let names = names.join(", ");
        format!("the voltage {what} the {volts} up to which the capacitance is known: {names}. From there on it does not fall here, {so}")
    });
    notes.collect()
}

/// A part of the time.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Window {
    from: Option<Value>,
    to: Option<Value>,
}

impl Window {
    pub(crate) fn new(from: Option<Value>, to: Option<Value>) -> Self {
        Self { from, to }
    }

    pub(crate) fn times(&self, result: &Transient) -> Result<(f64, f64)> {
        let time = |value: &Option<Value>, or: f64| match value {
            Some(value) => amount(value, Unit::Second),
            None => Ok(or),
        };
        let from = time(&self.from, 0.0).context("from")?;
        Ok((from, time(&self.to, result.end()).context("to")?))
    }
}

/// How a chart of signals looks.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartArgs {
    from: Option<Value>,
    to: Option<Value>,
    title: Option<String>,
    /// Limits to draw, by name, as texts with their unit.
    levels: Option<Map<String, Value>>,
}

/// How many points of a curve a script gets when it does not say.
pub const POINTS: usize = 200;

/// A net, two nets, or `I(L1)`.
pub(crate) fn signal_of(name: &Value) -> Result<Signal> {
    let nets = name.as_array().map(Vec::as_slice);
    match (name, nets) {
        (Value::String(name), _) => Ok(Signal::parse(name)),
        (_, Some([Value::String(one), Value::String(other)])) => {
            Ok(Signal::Between(one.clone(), other.clone()))
        }
        _ => bail!("a signal is a net, two nets, or a current such as \"I(L1)\""),
    }
}

pub(crate) fn unit_of(signal: &Signal) -> Unit {
    match signal {
        Signal::Current(_) => Unit::Ampere,
        _ => Unit::Volt,
    }
}

/// The largest, the smallest, and the mean of a signal.
pub fn summary(result: &Transient, name: &Value, window: &Window) -> Result<Value> {
    let (from, to) = window.times(result)?;
    let own = result.summary(&signal_of(name)?, from, to)?;
    Ok(json!({
        "max": short(own.max),
        "maxAt": short(own.max_at),
        "min": short(own.min),
        "minAt": short(own.min_at),
        "mean": short(own.mean),
        "rms": short(own.rms),
        "first": short(own.first),
        "last": short(own.last),
    }))
}

pub fn value_at(result: &Transient, name: &Value, time: &Value) -> Result<f64> {
    let time = amount(time, Unit::Second).context("time")?;
    Ok(short(result.at(&signal_of(name)?, time)?))
}

/// When a signal goes through a level, and whether it rises there.
pub fn crossings(result: &Transient, name: &Value, level: &Value) -> Result<Value> {
    let signal = signal_of(name)?;
    let unit = unit_of(&signal);
    let level = amount(level, unit).context("level")?;
    let crossings = result.crossings(&signal, level)?.into_iter();
    let rows = crossings.map(|own| json!({ "time": short(own.time), "rising": own.is_rising }));
    Ok(rows.collect())
}

/// Pairs of time and value, with every peak.
pub fn points(result: &Transient, name: &Value, count: usize) -> Result<Value> {
    let whole = (0.0, result.end());
    let points = result.points(&signal_of(name)?, whole, count.max(2), Scale::Linear)?;
    let rows = points.into_iter();
    let rows = rows.map(|(time, value)| json!([short(time), short(value)]));
    Ok(rows.collect())
}

/// What a part takes in, in joules.
pub fn energy(result: &Transient, part: &str) -> Result<f64> {
    Ok(short(result.energy(part, 0.0, result.end())?))
}

/// More than a chart is wide in pixels.
const CHART_POINTS: usize = 3000;

/// A signal from one time to another, with every peak, for an axis with this scale.
pub(crate) fn curve(
    name: String,
    signal: &Signal,
    result: &Transient,
    window: (f64, f64),
    scale: Scale,
) -> Result<Line> {
    let points = result.points(signal, window, CHART_POINTS, scale)?;
    Ok(Line { name, points })
}

/// What such a signal is drawn in, with nothing on it yet.
pub(crate) fn panel_of(unit: Unit) -> Panel {
    let name = match unit {
        Unit::Ampere => "Current",
        _ => "Voltage",
    };
    Panel {
        name: name.into(),
        unit: unit.symbol().into(),
        scale: Scale::Linear,
        lines: Vec::new(),
        levels: Vec::new(),
    }
}

/// Signals over time: the voltages in one panel, the currents in another.
pub fn chart(result: &Transient, names: &Value, args: &ChartArgs) -> Result<Chart> {
    let names = match names {
        Value::Array(names) => names.as_slice(),
        name => std::slice::from_ref(name),
    };
    let window = Window::new(args.from.clone(), args.to.clone()).times(result)?;
    let [mut voltages, mut currents] = [Unit::Volt, Unit::Ampere].map(panel_of);
    for name in names {
        let signal = signal_of(name)?;
        let line = curve(signal.to_string(), &signal, result, window, Scale::Linear)?;
        let panel = match signal {
            Signal::Current(_) => &mut currents,
            _ => &mut voltages,
        };
        panel.lines.push(line);
    }
    for (name, value) in args.levels.iter().flatten() {
        let (value, is_current) = volts_or_amperes(value).with_context(|| name.clone())?;
        let panel = if is_current {
            &mut currents
        } else {
            &mut voltages
        };
        ensure!(
            !panel.lines.is_empty(),
            "the level {name} has no line in its unit"
        );
        panel.levels.push(Level::flat(name, value));
    }
    let panels = [voltages, currents].into_iter();
    let panels = panels.filter(|panel| !panel.lines.is_empty()).collect();
    let chart = Chart::over_time(args.title.clone(), panels);
    chart.check()?;
    Ok(chart)
}

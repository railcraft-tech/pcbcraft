//! Questions about voltages and currents over time, as a script asks them.

use anyhow::{bail, Context, Result};
use pcbcraft_domain::circuit::{Signal, Transient, Unit};
use serde::Deserialize;
use serde_json::{json, Value};

use super::arguments::amount;
use super::run::short;

/// A part of the time.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Window {
    from: Option<Value>,
    to: Option<Value>,
}

/// How many points of a curve a script gets when it does not say.
pub const POINTS: usize = 200;

/// A net, two nets, or `I(L1)`.
fn signal_of(name: &Value) -> Result<Signal> {
    let nets = name.as_array().map(Vec::as_slice);
    match (name, nets) {
        (Value::String(name), _) => Ok(Signal::parse(name)),
        (_, Some([Value::String(one), Value::String(other)])) => {
            Ok(Signal::Between(one.clone(), other.clone()))
        }
        _ => bail!("a signal is a net, two nets, or a current such as \"I(L1)\""),
    }
}

/// The largest, the smallest, and the mean of a signal.
pub fn summary(result: &Transient, name: &Value, window: &Window) -> Result<Value> {
    let time = |value: &Option<Value>, or: f64| match value {
        Some(value) => amount(value, Unit::Second),
        None => Ok(or),
    };
    let from = time(&window.from, 0.0).context("from")?;
    let to = time(&window.to, result.end()).context("to")?;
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
    let unit = match signal {
        Signal::Current(_) => Unit::Ampere,
        _ => Unit::Volt,
    };
    let level = amount(level, unit).context("level")?;
    let crossings = result.crossings(&signal, level)?.into_iter();
    let rows = crossings.map(|own| json!({ "time": short(own.time), "rising": own.is_rising }));
    Ok(rows.collect())
}

/// Pairs of time and value, with every peak.
pub fn points(result: &Transient, name: &Value, count: usize) -> Result<Value> {
    let points = result.points(&signal_of(name)?, count.max(2))?.into_iter();
    let rows = points.map(|(time, value)| json!([short(time), short(value)]));
    Ok(rows.collect())
}

/// What a part takes in, in joules.
pub fn energy(result: &Transient, part: &str) -> Result<f64> {
    Ok(short(result.energy(part)?))
}

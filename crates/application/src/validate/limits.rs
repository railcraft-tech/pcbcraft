//! What a calculated value may be at least and at most, and what is said when it
//! is not.

use anyhow::{Context, Result};
use pcbcraft_domain::chart::labelled;
use pcbcraft_domain::circuit::Unit;
use serde::Deserialize;
use serde_json::Value;

use super::validator::Line;
use crate::circuit::arguments::amount;
use crate::circuit::short;
use crate::ports::{Finding, Held, Limit, TestStatus};

/// `min`, `max`, or both, as the file of a test has them.
#[derive(Debug, Clone, Default, Deserialize)]
pub(super) struct Limits {
    pub min: Option<Value>,
    pub max: Option<Value>,
}

/// A value, and where on its curve it is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Reading {
    pub value: f64,
    /// Such as `at 10 µs`, or nothing when the value is one of the whole.
    pub at: Option<(f64, Unit)>,
}

/// The keys of two limits.
pub(super) const MAX: &str = "max";
pub(super) const MIN: &str = "min";

/// The schema of a limit in one of these units. Without its unit a limit is
/// easily one of the wrong kind.
pub(super) fn limit_schema(units: &[Unit]) -> Value {
    let endings: Vec<String> = units.iter().map(|unit| pattern(*unit)).collect();
    serde_json::json!({ "type": "string", "pattern": format!("({})\\s*$", endings.join("|")) })
}

fn pattern(unit: Unit) -> String {
    let either_case = |ending: &str| {
        let letters = ending.chars();
        let letters = letters.map(|own| match own {
            // The two ways to write the sign, and the letter that stands for it.
            'u' => "[Uu\u{b5}\u{3bc}]".to_string(),
            own if own.is_ascii_alphabetic() => format!("[{}{own}]", own.to_ascii_uppercase()),
            own => own.to_string(),
        });
        letters.collect::<String>()
    };
    let mut endings: Vec<String> = unit.endings().iter().copied().map(either_case).collect();
    if unit == Unit::Ohm {
        // The two ways to write the sign.
        endings.extend(['\u{3a9}', '\u{2126}'].map(String::from));
    }
    if unit == Unit::WattPerSquareMetre {
        endings.push("[Ww]/[Mm]²".into());
    }
    endings.join("|")
}

/// The value as a person reads it, and one with more digits when that is needed
/// to tell it from its limit.
pub(super) fn told(value: f64, limit: f64, unit: Unit) -> [String; 2] {
    let texts = [value, limit].map(|own| labelled(own, unit.symbol()));
    match texts[0] == texts[1] {
        true => [value, limit].map(|own| format!("{} {}", short(own), unit.symbol())),
        false => texts,
    }
}

/// `what` is a value that lies on the wrong side of its limit.
pub(super) fn beyond(text: String, value: f64, limit: f64, unit: Unit) -> Finding {
    Finding {
        value: Some(short(value)),
        limit: Some(short(limit)),
        unit: Some(unit.symbol()),
        ..Finding::new(TestStatus::Failed, text)
    }
}

/// `what` is a value on the right side of its limit.
pub(super) fn within(what: &str, value: f64, limit: Limit, unit: Unit) -> Held {
    let limit = match limit {
        Limit::Min(own) => Limit::Min(short(own)),
        Limit::Max(own) => Limit::Max(short(own)),
    };
    Held {
        what: what.into(),
        value: short(value),
        limit,
        unit: unit.symbol(),
    }
}

/// Whether a value is above a limit by more than a rounding error.
pub(super) fn is_above(value: f64, limit: f64) -> bool {
    value > limit + limit.abs() * 1e-9
}

/// One of the limits of something, and how it was held. Each of them can depend on
/// something else, so they are judged one by one.
#[derive(Debug)]
pub(super) struct Bound {
    /// `min`, `max`, or `longest`.
    pub side: &'static str,
    pub line: Line,
}

impl Limits {
    /// A line for the lowest and the highest value of something, once for each limit.
    /// `name` stands before the values, `what` in a sentence about one of them.
    pub fn bounds(
        &self,
        name: &str,
        what: &str,
        unit: Unit,
        own: [Reading; 2],
    ) -> Result<Vec<Bound>> {
        let limit = |value: &Option<Value>, which: &'static str| {
            let value = value.as_ref().map(|value| amount(value, unit));
            value.transpose().context(which)
        };
        let (min, max) = (limit(&self.min, "min")?, limit(&self.max, "max")?);
        // What is left of a calculation around 0 is 0.
        let size = own
            .map(|own| own.value.abs())
            .into_iter()
            .fold(0.0, f64::max);
        let own = own.map(|own| Reading {
            value: if own.value.abs() < size * 1e-9 {
                0.0
            } else {
                own.value
            },
            ..own
        });
        let [lowest, highest] = own;
        let finding = |own: Reading, limit: f64, side: &str| {
            let [shown, allowed] = told(own.value, limit, unit);
            let at = own.at.map(|(at, across)| {
                let at = labelled(at, across.symbol());
                format!(" at {at}")
            });
            let at = at.unwrap_or_default();
            let text = format!("{what} is {shown}{at}, {side} {allowed}");
            beyond(text, own.value, limit, unit)
        };
        let [from, to] = own.map(|own| labelled(own.value, unit.symbol()));
        let range = match lowest.value == highest.value {
            true => to,
            false => format!("{from} to {to}"),
        };
        let name = format!("{name} {range}");
        let bound = |side, missed: Option<Finding>, held: Held| {
            let held = missed.is_none().then_some(held);
            let missed: Vec<Finding> = missed.into_iter().collect();
            let count = missed.len();
            let line = Line {
                held: held.into_iter().collect(),
                ..Line::from_findings(&name, missed, count)
            };
            Bound { side, line }
        };
        let highest = max.map(|max| {
            let is_missed = is_above(highest.value, max);
            let held = within(what, highest.value, Limit::Max(max), unit);
            bound(MAX, is_missed.then(|| finding(highest, max, "above")), held)
        });
        let lowest = min.map(|min| {
            let is_missed = is_above(-lowest.value, -min);
            let held = within(what, lowest.value, Limit::Min(min), unit);
            bound(MIN, is_missed.then(|| finding(lowest, min, "below")), held)
        });
        Ok(highest.into_iter().chain(lowest).collect())
    }
}

#[cfg(test)]
mod tests {
    use pcbcraft_domain::spectrum::LevelUnit;
    use serde_json::json;

    use super::super::validator::compiled;
    use super::*;

    #[test]
    fn a_limit_needs_a_unit_that_fits() {
        let is_right = |units: &[Unit], text: &str| {
            let schema = compiled(&limit_schema(units)).unwrap();
            schema.is_valid(&json!(text))
        };
        for (units, text, wanted) in [
            (&[Unit::Volt, Unit::Ampere][..], "3.3V", true),
            (&[Unit::Volt, Unit::Ampere], "-3 a", true),
            (&[Unit::Volt, Unit::Ampere], "3", false),
            (&[Unit::Ohm], "100mΩ", true),
            (&[Unit::Ohm], "100mohm", true),
            (&[Unit::Ohm], "4k7", false),
            (&[Unit::Decibel], "-20dB", true),
            (&[Unit::Decibel], "-20V", false),
            (&[Unit::DecibelMilliwatt], "20dBm", true),
            (&[Unit::DecibelMilliwatt], "20dB", false),
            (&[Unit::WattPerSquareMetre], "10 W/m²", true),
            (&[Unit::WattPerSquareMetre], "10W/m2", true),
            (&[Unit::WattPerSquareMetre], "10W", false),
            (&LevelUnit::UNITS, "56dBµV", true),
            (&LevelUnit::UNITS, "56 dBuV/m", true),
            (&LevelUnit::UNITS, "56dB", false),
        ] {
            assert_eq!(is_right(units, text), wanted, "{text}");
        }
    }

    #[test]
    fn one_value_is_no_range() {
        let limits: Limits = serde_json::from_value(json!({ "max": "10mJ" })).unwrap();
        let own = Reading {
            value: 0.02,
            at: None,
        };
        let own = limits.bounds("clamp D1 takes", "the energy in D1", Unit::Joule, [own; 2]);
        let own = own.unwrap();
        let [Bound { side: MAX, line }] = &own[..] else {
            panic!("{own:?}");
        };
        assert_eq!(line.name, "clamp D1 takes 20 mJ");
        assert_eq!(line.texts(), ["the energy in D1 is 20 mJ, above 10 mJ"]);
        assert_eq!(line.held, []);
    }

    #[test]
    fn what_is_inside_its_limit_is_said_with_the_limit() {
        let limits = json!({ "min": "4.5V", "max": "25V" });
        let limits: Limits = serde_json::from_value(limits).unwrap();
        let own = [4.0, 24.0].map(|value| Reading { value, at: None });
        let own = limits.bounds("rail VIN", "VIN", Unit::Volt, own).unwrap();
        let [highest, lowest] = &own[..] else {
            panic!("{own:?}");
        };
        assert_eq!((highest.side, lowest.side), (MAX, MIN));
        assert_eq!(lowest.line.texts(), ["VIN is 4 V, below 4.5 V"]);
        assert!(lowest.line.held.is_empty() && highest.line.details.is_empty());
        assert_eq!(
            serde_json::to_value(&highest.line.held).unwrap(),
            json!([{ "what": "VIN", "value": 24.0, "max": 25.0, "unit": "V" }])
        );
    }
}

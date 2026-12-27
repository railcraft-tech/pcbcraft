//! Values as people write them, for a part whose unit is known.

use super::{refuse, Fallible};
use crate::parts::parse_quantity;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unit {
    Ohm,
    Farad,
    Henry,
    Volt,
    Ampere,
    Watt,
    Second,
    Hertz,
}

impl Unit {
    /// How it is written after a number, in small letters, the longest first.
    fn endings(self) -> &'static [&'static str] {
        match self {
            Self::Ohm => &["ohms", "ohm", "r"],
            Self::Farad => &["farad", "f"],
            Self::Henry => &["henry", "h"],
            Self::Volt => &["v"],
            Self::Ampere => &["a"],
            Self::Watt => &["w"],
            Self::Second => &["s"],
            Self::Hertz => &["hz"],
        }
    }

    fn example(self) -> &'static str {
        match self {
            Self::Ohm => "4k7",
            Self::Farad => "10uF",
            Self::Henry => "2.2uH",
            Self::Volt => "12V",
            Self::Ampere => "1.5A",
            Self::Watt => "6W",
            Self::Second => "100us",
            Self::Hertz => "10kHz",
        }
    }
}

/// `4k7`, `10uF`, `100us`, or a number in the SI unit. The unit may be left out,
/// so `10u` will do for a capacitor.
pub fn read(text: &str, unit: Unit) -> Fallible<f64> {
    let compact: String = text
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .replace(['\u{3a9}', '\u{2126}', 'ω'], "ohm")
        .replace(['µ', 'μ'], "u");
    if let Some(value) = number(&compact, unit) {
        return Ok(value);
    }
    refuse!("'{text}' is not a value such as {}", unit.example())
}

fn number(compact: &str, unit: Unit) -> Option<f64> {
    let (sign, compact) = match compact.strip_prefix('-') {
        Some(rest) => (-1.0, rest),
        None => (1.0, compact),
    };
    if !compact.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '.' | '+' | 'R' | 'r')) {
        return None;
    }
    let plain = |text: &str| text.parse::<f64>().ok().filter(|value| value.is_finite());
    let lower = compact.to_ascii_lowercase();
    let ending = unit.endings().iter().find(|end| lower.ends_with(**end));
    // The endings are ASCII, so the cut is between characters.
    let body = &compact[..compact.len() - ending.map_or(0, |end| end.len())];
    // The parser of catalog values knows the prefixes and the point in 4k7. It
    // is asked for ohms, whose M is mega and m is milli.
    let value = plain(body).or_else(|| {
        let quantity = parse_quantity(&format!("{body}ohm")).ok()?;
        (quantity.dimension == crate::parts::Dimension::Ohm).then_some(quantity.si)
    })?;
    // `10k` in the field of a capacitor is a mistake, no 10,000 F.
    let is_mistake = matches!(unit, Unit::Farad | Unit::Henry) && value >= 1e3;
    (!is_mistake).then_some(sign * value)
}

/// The value in the field of a symbol, where more may follow: `10uF 50V`,
/// `4.7u 3A`, `10 kΩ 1%`, or `100n/50V`.
pub fn read_written(text: &str, unit: Unit) -> Fallible<f64> {
    if let Ok(value) = read(text, unit) {
        return Ok(value);
    }
    let mut words = text
        .split(|c: char| c.is_whitespace() || matches!(c, '/' | ',' | ';'))
        .filter(|word| !word.is_empty());
    let first = words.next().unwrap_or_default();
    if first.parse::<f64>().is_ok() {
        let second = words.next().unwrap_or_default();
        if let Ok(value) = read(&format!("{first}{second}"), unit) {
            return Ok(value);
        }
    }
    match read(first, unit) {
        Ok(value) => Ok(value),
        Err(_) => refuse!(
            "'{text}' does not begin with a value such as {}",
            unit.example()
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(value: f64, wanted: f64) -> bool {
        (value - wanted).abs() <= wanted.abs() * 1e-9
    }

    #[test]
    fn reads_values_with_and_without_their_unit() {
        for (text, unit, wanted) in [
            ("4k7", Unit::Ohm, 4700.0),
            ("0R05", Unit::Ohm, 0.05),
            ("10R", Unit::Ohm, 10.0),
            ("50mΩ", Unit::Ohm, 0.05),
            ("1M", Unit::Ohm, 1e6),
            ("10u", Unit::Farad, 10e-6),
            ("10µF", Unit::Farad, 10e-6),
            ("4u7", Unit::Farad, 4.7e-6),
            ("0.8uH", Unit::Henry, 0.8e-6),
            ("2u2", Unit::Henry, 2.2e-6),
            ("12", Unit::Volt, 12.0),
            ("3.3V", Unit::Volt, 3.3),
            ("-12 V", Unit::Volt, -12.0),
            ("500mA", Unit::Ampere, 0.5),
            ("6W", Unit::Watt, 6.0),
            ("100us", Unit::Second, 1e-4),
            ("1 ms", Unit::Second, 1e-3),
            ("2s", Unit::Second, 2.0),
            ("10MHz", Unit::Hertz, 1e7),
            ("1kHz", Unit::Hertz, 1e3),
            ("1e-6", Unit::Farad, 1e-6),
        ] {
            let value = read(text, unit).unwrap_or_else(|err| panic!("{text}: {err}"));
            assert!(close(value, wanted), "{text}: {value}");
        }
    }

    #[test]
    fn refuses_other_units_and_texts() {
        for (text, unit) in [
            ("10uF", Unit::Ohm),
            ("10k", Unit::Farad),
            ("12V", Unit::Second),
            ("1us", Unit::Hertz),
            ("", Unit::Volt),
            ("inf", Unit::Volt),
            ("nan", Unit::Ohm),
            ("DNP", Unit::Farad),
            ("R", Unit::Ohm),
        ] {
            let read = read(text, unit);
            assert!(read.is_err(), "{text}: {read:?}");
        }
    }

    #[test]
    fn a_field_may_say_more_than_the_value() {
        for (text, unit, wanted) in [
            ("10uF 50V", Unit::Farad, 10e-6),
            ("4.7u 3A", Unit::Henry, 4.7e-6),
            ("2.2n Y2 DNP", Unit::Farad, 2.2e-9),
            ("100pF C0G", Unit::Farad, 100e-12),
            ("10 kΩ 1%", Unit::Ohm, 1e4),
            ("100n/50V", Unit::Farad, 100e-9),
            ("22", Unit::Ohm, 22.0),
            ("22 1%", Unit::Ohm, 22.0),
        ] {
            let value = read_written(text, unit).unwrap_or_else(|err| panic!("{text}: {err}"));
            assert!(close(value, wanted), "{text}: {value}");
        }
        assert!(read_written("C", Unit::Farad).is_err());
        assert!(read_written("X7R 10u", Unit::Farad).is_err());
    }
}

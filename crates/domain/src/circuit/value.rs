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
    Metre,
    Joule,
    Decibel,
    DecibelMicrovolt,
    DecibelMicroampere,
    /// A power, in decibels over a milliwatt.
    DecibelMilliwatt,
    DecibelMicrovoltPerMetre,
    DecibelMicroamperePerMetre,
    /// The gain of an antenna over one that sends the same in every direction.
    DecibelIsotropic,
    WattPerSquareMetre,
    VoltPerMetre,
}

impl Unit {
    /// How it is written after a number, in small letters, the longest first.
    pub fn endings(self) -> &'static [&'static str] {
        match self {
            Self::Ohm => &["ohms", "ohm", "r"],
            Self::Farad => &["farad", "f"],
            Self::Henry => &["henry", "h"],
            Self::Volt => &["v"],
            Self::Ampere => &["a"],
            Self::Watt => &["w"],
            Self::Second => &["s"],
            Self::Hertz => &["hz"],
            Self::Metre => &["m"],
            Self::Joule => &["j"],
            Self::Decibel => &["db"],
            Self::DecibelMicrovolt => &["dbuv"],
            Self::DecibelMicroampere => &["dbua"],
            Self::DecibelMilliwatt => &["dbm"],
            Self::DecibelMicrovoltPerMetre => &["dbuv/m"],
            Self::DecibelMicroamperePerMetre => &["dbua/m"],
            Self::DecibelIsotropic => &["dbi"],
            Self::WattPerSquareMetre => &["w/m2"],
            Self::VoltPerMetre => &["v/m"],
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
            Self::Metre => "1.5m",
            Self::Joule => "40mJ",
            Self::Decibel => "-20dB",
            Self::DecibelMicrovolt => "56dBµV",
            Self::DecibelMicroampere => "40dBµA",
            Self::DecibelMilliwatt => "17dBm",
            Self::DecibelMicrovoltPerMetre => "30dBµV/m",
            Self::DecibelMicroamperePerMetre => "3.5dBµA/m",
            Self::DecibelIsotropic => "2dBi",
            Self::WattPerSquareMetre => "10W/m2",
            Self::VoltPerMetre => "61V/m",
        }
    }

    /// For a person.
    pub fn symbol(self) -> &'static str {
        match self {
            Self::Ohm => "Ω",
            Self::Farad => "F",
            Self::Henry => "H",
            Self::Volt => "V",
            Self::Ampere => "A",
            Self::Watt => "W",
            Self::Second => "s",
            Self::Hertz => "Hz",
            Self::Metre => "m",
            Self::Joule => "J",
            Self::Decibel => "dB",
            Self::DecibelMicrovolt => "dBµV",
            Self::DecibelMicroampere => "dBµA",
            Self::DecibelMilliwatt => "dBm",
            Self::DecibelMicrovoltPerMetre => "dBµV/m",
            Self::DecibelMicroamperePerMetre => "dBµA/m",
            Self::DecibelIsotropic => "dBi",
            Self::WattPerSquareMetre => "W/m²",
            Self::VoltPerMetre => "V/m",
        }
    }

    /// Whether it is a level, which takes no prefix: a decibel, or one of something.
    pub fn is_decibel(self) -> bool {
        self.symbol().starts_with("dB")
    }

    /// Whether a text ends with this unit. `56dBµV` ends with volts too, so the
    /// longer unit has to be asked first.
    pub fn is_named_in(self, text: &str) -> bool {
        let text = with_ascii_units(text.trim()).to_ascii_lowercase();
        self.endings().iter().any(|own| text.ends_with(own))
    }
}

/// `4k7`, `10uF`, `100us`, or a number in the SI unit. The unit may be left out,
/// so `10u` will do for a capacitor. There may be a space before the unit, but
/// not before more digits: `1k 0603` is not 1.0603 kΩ.
pub fn read(text: &str, unit: Unit) -> Fallible<f64> {
    let mut words = text.split_whitespace();
    let mut compact = words.next().unwrap_or_default().to_string();
    let mut is_one = true;
    for word in words {
        is_one &= !word.contains(|c: char| c.is_ascii_digit());
        compact.push_str(word);
    }
    let compact = with_ascii_units(&compact);
    match number(&compact, unit) {
        Some(value) if is_one => Ok(value),
        _ => refuse!("'{text}' is not a value such as {}", unit.example()),
    }
}

fn with_ascii_units(text: &str) -> String {
    text.replace(['\u{3a9}', '\u{2126}', 'ω'], "ohm")
        .replace(['µ', 'μ'], "u")
        .replace('²', "2")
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
    // The only unit that people write with this prefix.
    if let Some(body) = lower.strip_suffix("cm").filter(|_| unit == Unit::Metre) {
        return plain(body).map(|own| sign * own / 100.0);
    }
    let ending = unit.endings().iter().find(|end| lower.ends_with(**end));
    // The endings are ASCII, so the cut is between characters.
    let body = &compact[..compact.len() - ending.map_or(0, |end| end.len())];
    // The parser of catalog values knows the prefixes and the point in 4k7. It
    // is asked for ohms, whose M is mega and m is milli.
    let value = plain(body).or_else(|| {
        let quantity = parse_quantity(&format!("{body}ohm")).ok()?;
        (quantity.dimension == crate::parts::Dimension::Ohm).then_some(quantity.si)
    })?;
    // `10k` in the field of a capacitor is a mistake, no 10,000 F. A decibel
    // has no prefix but its own.
    let is_mistake = match unit {
        Unit::Farad | Unit::Henry => value >= 1e3,
        own if own.is_decibel() => plain(body).is_none(),
        _ => false,
    };
    (!is_mistake).then_some(sign * value)
}

/// The value in the field of a symbol, where more may follow: `10uF 50V`,
/// `4.7u 3A`, `10 kΩ 1%`, or `100n/50V`. A person wrote it for persons, so what
/// can be read in two ways is an error and not a guess.
pub fn read_written(text: &str, unit: Unit) -> Fallible<f64> {
    let mut words = text.split_whitespace();
    let word = words.next().unwrap_or_default();
    let mut own = first_value(word, text)?;
    let next = words.next().unwrap_or_default();
    // Nothing was cut off, so the unit may be in the next word.
    if own == word.replacen(',', ".", 1) && own.parse::<f64>().is_ok() {
        if next.len() == 3 && next.bytes().all(|own| own.is_ascii_digit()) {
            refuse!("'{text}' may be one number or two; write it without the space");
        }
        let letters = next.find(|c: char| !c.is_alphabetic());
        let joined = format!("{own}{}", &next[..letters.unwrap_or(next.len())]);
        if read(&joined, unit).is_ok() {
            own = joined;
        }
    }
    let Ok(value) = read(&own, unit) else {
        refuse!(
            "'{text}' does not begin with a value such as {}",
            unit.example()
        );
    };
    if matches!(unit, Unit::Farad | Unit::Henry) && !says_its_size(&own) {
        refuse!(
            "'{text}' may count in µ, in p, or be a code; write it with its unit, such as {}",
            unit.example()
        );
    }
    Ok(value)
}

/// The first of the values that `/`, `;`, and `,` keep apart in a word. Between
/// two digits a comma is the decimal point, as in `4,7k`.
fn first_value(word: &str, text: &str) -> Fallible<String> {
    let word = word.split(['/', ';']).next().unwrap_or_default();
    let Some((whole, rest)) = word.split_once(',') else {
        return Ok(word.into());
    };
    let is_number = !whole.is_empty() && whole.bytes().all(|own| own.is_ascii_digit());
    let digits = rest.bytes().take_while(u8::is_ascii_digit).count();
    if !is_number || digits == 0 {
        return Ok(whole.into());
    }
    if digits == 3 && whole != "0" || rest.contains([',', '.']) {
        refuse!("the comma in '{text}' may be a decimal point or not; write it with a point");
    }
    Ok(format!("{whole}.{rest}"))
}

/// Whether a capacitor or an inductor has a prefix or its unit. `0.1` is meant
/// in µF, `100` in pF, `104` is a code, `4R7` has µH, and `f` may be femto.
fn says_its_size(value: &str) -> bool {
    let is_plain = value.parse::<f64>().is_ok();
    match is_plain {
        // 1e-6 is no way to write anything but the SI unit.
        true => value.contains(['e', 'E']),
        false => {
            value.contains(['p', 'P', 'n', 'N', 'u', 'U', 'µ', 'μ', 'm', 'F', 'H', 'h'])
                || value.to_ascii_lowercase().ends_with("farad")
        }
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
            ("40mJ", Unit::Joule, 0.04),
            ("-17.6 dB", Unit::Decibel, -17.6),
            ("17 dBm", Unit::DecibelMilliwatt, 17.0),
            ("-2.5dBi", Unit::DecibelIsotropic, -2.5),
            ("10 W/m²", Unit::WattPerSquareMetre, 10.0),
            ("200mW/m2", Unit::WattPerSquareMetre, 0.2),
            ("61V/m", Unit::VoltPerMetre, 61.0),
            ("20 cm", Unit::Metre, 0.2),
            ("5mm", Unit::Metre, 0.005),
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
            ("3kdB", Unit::Decibel),
            ("17dB", Unit::DecibelMilliwatt),
            ("17dBm", Unit::Decibel),
            ("50mW", Unit::DecibelMilliwatt),
            ("2dBd", Unit::DecibelIsotropic),
            ("10W", Unit::WattPerSquareMetre),
            ("1kcm", Unit::Metre),
            ("", Unit::Volt),
            ("inf", Unit::Volt),
            ("nan", Unit::Ohm),
            ("DNP", Unit::Farad),
            ("R", Unit::Ohm),
            ("1k 2512", Unit::Ohm),
            ("10 000", Unit::Ohm),
            ("4,7k", Unit::Ohm),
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
            // A number after it is the size of the case or a voltage.
            ("1k 0603", Unit::Ohm, 1e3),
            ("1k 2512", Unit::Ohm, 1e3),
            ("22 0603", Unit::Ohm, 22.0),
            ("100n 50", Unit::Farad, 100e-9),
            ("10u 0805", Unit::Farad, 10e-6),
            ("10 k", Unit::Ohm, 1e4),
            ("10 k1%", Unit::Ohm, 1e4),
            ("4k7 Ω", Unit::Ohm, 4700.0),
            ("100 nF/50V", Unit::Farad, 100e-9),
            // A decimal comma, and one that is none.
            ("4,7k", Unit::Ohm, 4700.0),
            ("0,1R", Unit::Ohm, 0.1),
            ("0,1uF", Unit::Farad, 100e-9),
            ("0,100uF", Unit::Farad, 100e-9),
            ("4,7 u 3A", Unit::Henry, 4.7e-6),
            ("10k,1%", Unit::Ohm, 1e4),
            ("4.7k,1%", Unit::Ohm, 4700.0),
            ("100n,50V", Unit::Farad, 100e-9),
            // With its unit or as a power of ten it is meant.
            ("1F 5.5V", Unit::Farad, 1.0),
            ("1 H", Unit::Henry, 1.0),
            ("1e-6", Unit::Farad, 1e-6),
        ] {
            let value = read_written(text, unit).unwrap_or_else(|err| panic!("{text}: {err}"));
            assert!(close(value, wanted), "{text}: {value}");
        }
        assert!(read_written("C", Unit::Farad).is_err());
        assert!(read_written("X7R 10u", Unit::Farad).is_err());
    }

    /// A wrong value looks as good as a right one.
    #[test]
    fn a_field_that_can_mean_two_things_is_refused() {
        for (text, unit, wanted) in [
            ("1,000", Unit::Ohm, "comma"),
            ("2,200uF", Unit::Farad, "comma"),
            ("1,000.5", Unit::Ohm, "comma"),
            ("10 000", Unit::Ohm, "one number or two"),
            ("100,1%", Unit::Ohm, "begin with a value"),
            ("0.1", Unit::Farad, "with its unit"),
            ("0.1 50V", Unit::Farad, "with its unit"),
            ("100", Unit::Farad, "with its unit"),
            ("104", Unit::Farad, "with its unit"),
            ("100f", Unit::Farad, "with its unit"),
            ("4R7", Unit::Farad, "with its unit"),
            ("4R7", Unit::Henry, "with its unit"),
            ("100", Unit::Henry, "with its unit"),
        ] {
            let read = read_written(text, unit);
            let err = read.expect_err(text).to_string();
            assert!(err.contains(wanted), "{text}: {err}");
        }
    }
}

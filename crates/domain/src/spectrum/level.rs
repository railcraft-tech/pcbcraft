//! Levels in the units that analysers and standards use, and as decibels that can
//! be compared.

use anyhow::{bail, ensure, Result};

use crate::chart::labelled;
use crate::circuit::Unit;

/// What a level is a level of. Two of the same kind can be compared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quantity {
    /// At the input of a receiver, as a voltage or as the power that it makes in
    /// the resistance there.
    Voltage,
    Current,
    ElectricField,
    MagneticField,
}

impl Quantity {
    pub fn name(self) -> &'static str {
        match self {
            Self::Voltage => "a voltage or a power",
            Self::Current => "a current",
            Self::ElectricField => "an electric field",
            Self::MagneticField => "a magnetic field",
        }
    }
}

/// A unit such as `dBµV`, `dBm`, or `mV`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LevelUnit {
    unit: Unit,
    /// How many volts or amperes 1 of it is. 1 for decibels.
    scale: f64,
}

impl LevelUnit {
    /// Each way to write one, with µ as `u`.
    pub const NAMES: [&'static str; 11] = [
        "dBuV", "dBm", "dBuA", "dBuV/m", "dBuA/m", "V", "mV", "uV", "A", "mA", "uA",
    ];
    /// The units of a limit in a file.
    pub const UNITS: [Unit; 7] = [
        Unit::DecibelMicrovoltPerMetre,
        Unit::DecibelMicroamperePerMetre,
        Unit::DecibelMicrovolt,
        Unit::DecibelMicroampere,
        Unit::DecibelMilliwatt,
        Unit::Volt,
        Unit::Ampere,
    ];

    pub fn named(name: &str) -> Result<Self> {
        let plain = name.replace(['µ', 'μ'], "u");
        ensure!(
            Self::NAMES.contains(&&*plain),
            "'{name}' is no unit of a level; known: {}",
            Self::NAMES.join(", ").replace('u', "µ")
        );
        let one = format!("1{plain}");
        let Some((unit, value)) = Self::read(&one) else {
            bail!("'{name}' is no unit of a level");
        };
        let is_linear = matches!(unit, Unit::Volt | Unit::Ampere);
        Ok(Self {
            unit,
            scale: if is_linear { value } else { 1.0 },
        })
    }

    /// A value with its unit, such as `56dBµV`.
    fn read(text: &str) -> Option<(Unit, f64)> {
        let mut units = Self::UNITS.into_iter();
        let unit = units.find(|own| own.is_named_in(text))?;
        Some((unit, crate::circuit::read(text, unit).ok()?))
    }

    pub fn quantity(self) -> Quantity {
        match self.unit {
            Unit::Ampere | Unit::DecibelMicroampere => Quantity::Current,
            Unit::DecibelMicrovoltPerMetre => Quantity::ElectricField,
            Unit::DecibelMicroamperePerMetre => Quantity::MagneticField,
            _ => Quantity::Voltage,
        }
    }

    /// A value in this unit as decibels above a millionth: dBµV, dBµA, dBµV/m, or
    /// dBµA/m. A power needs the resistance that it is measured in.
    pub fn to_decibels(self, value: f64, ohms: f64) -> Result<f64> {
        match self.unit {
            Unit::Volt | Unit::Ampere => {
                ensure!(value >= 0.0, "a level in volts or amperes is not below 0");
                // Nothing at all is far below each limit.
                Ok(20.0 * (value * self.scale * 1e6).max(1e-20).log10())
            }
            Unit::DecibelMilliwatt => Ok(value + in_milliwatt(ohms)),
            _ => Ok(value),
        }
    }

    /// Decibels above a millionth in this unit.
    pub fn from_decibels(self, decibels: f64, ohms: f64) -> f64 {
        match self.unit {
            Unit::Volt | Unit::Ampere => 10f64.powf(decibels / 20.0) * 1e-6,
            Unit::DecibelMilliwatt => decibels - in_milliwatt(ohms),
            _ => decibels,
        }
    }

    /// The unit that a value of [`Self::from_decibels`] has.
    pub fn unit(self) -> Unit {
        self.unit
    }

    /// For a person. The digits of an analyser say no more than a tenth.
    pub fn shown(self, decibels: f64, ohms: f64) -> String {
        let value = self.from_decibels(decibels, ohms);
        match self.unit {
            Unit::Volt | Unit::Ampere => labelled(value, self.unit.symbol()),
            _ => format!("{value:.1} {}", self.unit.symbol()),
        }
    }
}

/// 1 mW in this resistance, in dBµV: 107 for 50 Ω.
fn in_milliwatt(ohms: f64) -> f64 {
    10.0 * ohms.log10() + 90.0
}

/// A limit as it stands in a file.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Level {
    pub value: f64,
    pub unit: LevelUnit,
}

impl Level {
    /// `56dBµV`, `-41.3 dBm`, or `2.3A`.
    pub fn read(text: &str) -> Result<Self> {
        let Some((unit, value)) = LevelUnit::read(text) else {
            bail!("'{text}' is not a level such as 56dBµV");
        };
        let unit = LevelUnit { unit, scale: 1.0 };
        Ok(Self { value, unit })
    }

    pub fn decibels(self, ohms: f64) -> Result<f64> {
        self.unit.to_decibels(self.value, ohms)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_millivolt_is_60_dbuv_in_each_unit() {
        for (name, value) in [
            ("dBµV", 60.0),
            ("dBuV", 60.0),
            ("V", 1e-3),
            ("mV", 1.0),
            ("µV", 1000.0),
            ("dBm", -46.9897),
        ] {
            let unit = LevelUnit::named(name).unwrap();
            assert_eq!(unit.quantity(), Quantity::Voltage, "{name}");
            let own = unit.to_decibels(value, 50.0).unwrap();
            assert!((own - 60.0).abs() < 1e-3, "{name}: {own}");
        }
        let unit = LevelUnit::named("dBm").unwrap();
        assert!((unit.to_decibels(0.0, 75.0).unwrap() - 108.75).abs() < 1e-2);
        assert_eq!(unit.shown(60.0, 50.0), "-47.0 dBm");
        let unit = LevelUnit::named("mA").unwrap();
        // 1 mV on 10 Ω is 100 µA.
        assert!((unit.to_decibels(0.1, 50.0).unwrap() - 40.0).abs() < 1e-9);
        assert_eq!(unit.shown(40.0, 50.0), "100 µA");
    }

    #[test]
    fn a_limit_has_its_unit() {
        for (text, value, quantity, symbol) in [
            ("56dBµV", 56.0, Quantity::Voltage, "dBµV"),
            ("-41.3 dBm", -41.3, Quantity::Voltage, "dBm"),
            ("30 dBuV/m", 30.0, Quantity::ElectricField, "dBµV/m"),
            ("12dBµA", 12.0, Quantity::Current, "dBµA"),
            ("-3.5dBµA/m", -3.5, Quantity::MagneticField, "dBµA/m"),
            ("2.3A", 2.3, Quantity::Current, "A"),
            ("80mA", 0.08, Quantity::Current, "A"),
        ] {
            let own = Level::read(text).unwrap();
            assert!((own.value - value).abs() < 1e-12, "{text}: {own:?}");
            assert_eq!(
                (own.unit.quantity(), own.unit.unit().symbol()),
                (quantity, symbol),
                "{text}"
            );
        }
        for wrong in ["56", "56dB", "56 dBx", "dBµV", "3Hz", "1kdBm"] {
            assert!(Level::read(wrong).is_err(), "{wrong}");
        }
        assert!(LevelUnit::named("dB").is_err());
        assert!(LevelUnit::named("V")
            .unwrap()
            .to_decibels(-1.0, 50.0)
            .is_err());
        // Nothing at all is a level too.
        assert!(LevelUnit::named("V")
            .unwrap()
            .to_decibels(0.0, 50.0)
            .is_ok());
    }
}

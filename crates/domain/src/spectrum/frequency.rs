//! The frequency of something in the product, how far it may be off, and where its
//! harmonics are.

use anyhow::{ensure, Context, Result};

use super::shown_hertz;
use crate::circuit::{read, Unit};

/// More of them are a mistake in a unit.
const MOST_HARMONICS: f64 = 1e4;

/// `500kHz ±20%`, or without the sign on the keyboard `500kHz +-20%`.
const SIGNS: [&str; 3] = ["±", "+/-", "+-"];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frequency {
    pub hertz: f64,
    /// As a share of it, such as 0.2. `None` when nobody said it.
    pub tolerance: Option<f64>,
}

/// Where a harmonic can be. Several that overlap are one.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Harmonics {
    /// The first of them and the last.
    pub numbers: [u32; 2],
    pub from: f64,
    pub to: f64,
}

impl Harmonics {
    /// Whether it is one frequency and not a range of them.
    pub fn is_exact(&self) -> bool {
        self.from == self.to
    }
}

impl From<f64> for Frequency {
    fn from(hertz: f64) -> Self {
        Self {
            hertz,
            tolerance: None,
        }
    }
}

impl Frequency {
    pub fn read(text: &str) -> Result<Self> {
        let parts = SIGNS.into_iter().find_map(|sign| text.split_once(sign));
        let (own, off) = match parts {
            Some((own, off)) => (own, Some(off)),
            None => (text, None),
        };
        let share = |off: &str| {
            let number = off.trim().strip_suffix('%')?.trim().parse::<f64>().ok()?;
            (0.0..50.0).contains(&number).then_some(number / 100.0)
        };
        let tolerance = off.map(|off| {
            share(off).context("how far a frequency may be off is less than 50%: 500kHz ±20%")
        });
        Ok(Self {
            hertz: read(own.trim(), Unit::Hertz)?,
            tolerance: tolerance.transpose()?,
        })
    }

    /// `500 kHz ±20 %`.
    pub fn shown(&self) -> String {
        let own = shown_hertz(self.hertz);
        match self.tolerance {
            Some(off) => format!("{own} ±{} %", (off * 1e4).round() / 100.0),
            None => own,
        }
    }

    /// Its multiples from one frequency to another.
    pub fn harmonics(&self, first: f64, last: f64) -> Result<Vec<Harmonics>> {
        let hertz = self.hertz;
        ensure!(
            hertz > 0.0 && last / hertz <= MOST_HARMONICS,
            "up to {last:e} Hz there are more than {MOST_HARMONICS} harmonics of {hertz:e} Hz"
        );
        let off = self.tolerance.unwrap_or(0.0);
        let ends = [1.0 - off, 1.0 + off].map(|share| share * hertz);
        // The ends are asked for in numbers that a rounding error moves.
        let from = (first / ends[1] * (1.0 - 1e-9)).ceil().max(1.0) as u32;
        let to = (last / ends[0] * (1.0 + 1e-9)).floor() as u32;
        let mut found: Vec<Harmonics> = Vec::new();
        for number in from..=to {
            let [from, to] = ends.map(|end| (end * f64::from(number)).clamp(first, last));
            match found.last_mut() {
                Some(own) if off > 0.0 && from <= own.to => {
                    own.numbers[1] = number;
                    own.to = to;
                }
                _ => found.push(Harmonics {
                    numbers: [number; 2],
                    from,
                    to,
                }),
            }
        }
        ensure!(
            !found.is_empty(),
            "no harmonic of {} lies between {} and {}",
            self.shown(),
            shown_hertz(first),
            shown_hertz(last)
        );
        Ok(found)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frequency_can_say_how_far_it_may_be_off() {
        for (text, wanted, shown) in [
            ("500kHz", (500e3, None), "500 kHz"),
            ("500kHz ±20%", (500e3, Some(0.2)), "500 kHz ±20 %"),
            ("25MHz +-0.005 %", (25e6, Some(5e-5)), "25 MHz ±0.01 %"),
            ("1e+6 +/- 5%", (1e6, Some(0.05)), "1 MHz ±5 %"),
            ("50Hz ±0%", (50.0, Some(0.0)), "50 Hz ±0 %"),
        ] {
            let own = Frequency::read(text).unwrap();
            assert_eq!((own.hertz, own.tolerance), wanted, "{text}");
            assert_eq!(own.shown(), shown);
        }
        for wrong in ["500kHz ±20", "500kHz ±60%", "500kHz ±", "±5%", "fast"] {
            assert!(Frequency::read(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn harmonics_that_overlap_are_one_range() {
        let places = |text: &str, first: f64, last: f64| -> Vec<_> {
            let own = Frequency::read(text).unwrap();
            let own = own.harmonics(first, last).unwrap().into_iter();
            own.map(|own| (own.numbers, own.from.round(), own.to.round()))
                .collect()
        };
        assert_eq!(
            places("500kHz", 900e3, 2e6),
            [
                ([2, 2], 1e6, 1e6),
                ([3, 3], 1.5e6, 1.5e6),
                ([4, 4], 2e6, 2e6)
            ]
        );
        // With 20 % the second ends at 1.2 MHz, where the third begins, and the fifth
        // can be as low as 2 MHz.
        assert_eq!(
            places("500kHz ±20%", 150e3, 2e6),
            [([1, 1], 400e3, 600e3), ([2, 5], 800e3, 2e6)]
        );
        let far = Frequency::from(500e3);
        assert!(far.harmonics(1.1e6, 1.4e6).is_err());
        assert!(Frequency::from(1.0).harmonics(1e6, 2e6).is_err());
    }
}

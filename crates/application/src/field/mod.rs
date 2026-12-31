//! Questions about the copper of a board that take a field solver: the
//! impedance of a track, the drop and the heat of a current, how warm parts get,
//! and what is left of a fast signal. Each answer says what it leaves out.

mod current;
mod heat;
mod impedance;
mod inductance;
mod raw;
mod waves;
mod width;

pub use current::{current, CurrentArgs};
pub use heat::{heat, HeatArgs};
pub use impedance::{impedance, Depth, ImpedanceArgs, NoAnswer, PairFields, Routed, Stretch};
pub(crate) use inductance::loop_nh;
#[cfg(test)]
pub(crate) use inductance::tests::board as inductance_board;
pub use inductance::{inductance, InductanceArgs};
pub use raw::{elmer_answer, openems_answer};
pub use waves::{fields, FieldsArgs, FieldsWork};
pub use width::FieldCalculator;

use std::time::Duration;

use anyhow::{bail, ensure, Result};
use pcbcraft_domain::circuit::{read, Unit};
use pcbcraft_domain::field::{is_copper, Stack, Terminal, Warm};
use pcbcraft_domain::geometry::{BoardFacts, BoardGeometry, GeometryError};
use pcbcraft_domain::names::unknown;
use serde::Deserialize;
use serde_json::{json, Value};

/// The copper of a net as so many bricks takes Elmer some five seconds.
const COPPER_BRICKS: usize = 120_000;
/// More of them change the heat of a board by a percent.
const BOARD_BRICKS: usize = 80_000;

/// What the model of a track takes for granted.
const MASK_AND_SIDES: &str = "assumed: solder mask of 0.015 mm on the tracks and 0.025 mm beside them, with a permittivity of 3.8; tracks that are 0.013 mm narrower on top than drawn";

/// How much time there still is.
pub type Left<'a> = &'a (dyn Fn() -> Duration + Sync);

/// A board and what its file says about the layers.
#[derive(Clone, Copy)]
pub struct Plate<'a> {
    pub board: &'a BoardGeometry,
    pub facts: &'a BoardFacts,
    /// Pours that are an estimate, because KiCad has not filled them yet.
    pub refilled: &'a [String],
}

/// `3`, `"3A"`, or `"500mW"`.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Amount {
    Number(f64),
    Text(String),
}

/// One name or several.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
pub enum Names {
    One(String),
    Many(Vec<String>),
}

impl Amount {
    fn read(&self, unit: Unit) -> Result<f64> {
        let own = match self {
            Self::Number(own) => *own,
            Self::Text(text) => read(text, unit)?,
        };
        ensure!(own.is_finite() && own > 0.0, "{own} has to be more than 0");
        Ok(own)
    }
}

impl Names {
    fn all(&self) -> Vec<String> {
        match self {
            Self::One(name) => vec![name.clone()],
            Self::Many(names) => names.clone(),
        }
    }
}

const EMPTY_ZONES: &str = "zones that have no copper in the file";

/// Copper that somebody misses is often a zone that KiCad has not filled yet.
fn because_of_zones(err: impl Into<anyhow::Error>, gaps: &[String]) -> anyhow::Error {
    let err = err.into();
    match gaps.iter().find(|gap| gap.starts_with(EMPTY_ZONES)) {
        Some(gap) => anyhow::anyhow!("{err}. There are {gap}"),
        None => err,
    }
}

impl Plate<'_> {
    fn stack(&self) -> Result<Stack> {
        Ok(Stack::of(self.board, self.facts)?)
    }

    /// What the file does not say, and copper that is not there yet.
    fn gaps(&self, stack: &Stack, nets: &[&str]) -> Vec<String> {
        let mut own = Vec::new();
        if !stack.assumed.is_empty() {
            own.push(format!("assumed: {}", stack.assumed.join("; ")));
        }
        if !self.refilled.is_empty() {
            own.push(format!(
                "assumed: pours that the draft changes, as pcbcraft fills them: {}",
                self.refilled.join(", ")
            ));
        }
        let empty = self.facts.empty_zones.iter();
        let empty: Vec<&str> = empty
            .filter(|zone| nets.is_empty() || nets.contains(&zone.net.as_str()))
            .map(|zone| zone.net.as_str())
            .collect();
        if !empty.is_empty() {
            let mut empty = empty;
            empty.sort_unstable();
            empty.dedup();
            own.push(format!(
                "{EMPTY_ZONES}: {}; fill them in KiCad with B and save",
                empty.join(", ")
            ));
        }
        own
    }

    /// The copper of `U1.3`, or of all pads of `J1`, on a net.
    fn terminal(&self, net: Option<&str>, name: &str, amps: f64) -> Result<Terminal> {
        let of = |reference: &str, pad: Option<&str>| -> Vec<usize> {
            let shapes = self.board.shapes.iter().enumerate();
            let own = shapes.filter(|(_, shape)| {
                is_copper(shape)
                    && shape.reference.as_deref() == Some(reference)
                    && shape.pad.is_some()
                    && pad.is_none_or(|pad| shape.pad.as_deref() == Some(pad))
            });
            own.map(|(index, _)| index).collect()
        };
        let is_part = |reference: &str| {
            let mut parts = self.board.footprints.iter();
            parts.any(|part| part.reference == reference) || !of(reference, None).is_empty()
        };
        let mut shapes = of(name, None);
        if shapes.is_empty() {
            let Some((reference, pad)) = name.rsplit_once('.') else {
                if is_part(name) {
                    bail!("{name} has no pads with copper");
                }
                return Err(self.board.no_symbol(name).into());
            };
            if !is_part(reference) {
                return Err(self.board.no_symbol(reference).into());
            }
            shapes = of(reference, Some(pad));
            if shapes.is_empty() {
                let all = of(reference, None).into_iter();
                let all = all.filter_map(|index| self.board.shapes[index].pad.as_deref());
                let all: Vec<&str> = all.collect();
                let text = unknown(&format!("pad on {reference}"), pad, &all);
                return Err(GeometryError::Unknown(text).into());
            }
        }
        if let Some(net) = net {
            let of_net = |index: &usize| self.board.shapes[*index].net.as_deref() == Some(net);
            let all: Vec<usize> = shapes.iter().copied().filter(of_net).collect();
            if all.is_empty() {
                let other = self.board.shapes[shapes[0]].net.as_deref();
                bail!(
                    "{name} is not on {net} but on {}",
                    other.unwrap_or("no net")
                );
            }
            shapes = all;
        }
        Ok(Terminal {
            name: name.into(),
            shapes,
            amps,
            at: None,
        })
    }

    fn warm(&self, warm: &Warm, ambient: f64) -> Value {
        json!({
            "at": [short(warm.at.x), short(warm.at.y)],
            "layer": self.board.copper_layers[warm.layer],
            "celsius": short(ambient + warm.kelvin),
        })
    }
}

/// Four digits are more than a model of a board deserves.
fn short(value: f64) -> f64 {
    if value == 0.0 || !value.is_finite() {
        return 0.0;
    }
    let digits = 3 - value.abs().log10().floor() as i32;
    // Powers of ten above 1 are exact, those below are not.
    match digits >= 0 {
        true => (value * 10_f64.powi(digits)).round() / 10_f64.powi(digits),
        false => (value / 10_f64.powi(-digits)).round() * 10_f64.powi(-digits),
    }
}

/// The air around the board.
#[derive(Debug, Clone, Copy)]
struct Air {
    ambient: f64,
    /// Watts per square metre and kelvin.
    takes: f64,
}

impl Air {
    /// Still air takes about 10 from each side of a board that stands free,
    /// radiation included.
    fn new(ambient: Option<f64>, takes: Option<f64>) -> Result<Self> {
        let own = Self {
            ambient: ambient.unwrap_or(25.0),
            takes: takes.unwrap_or(10.0),
        };
        ensure!(
            own.takes > 0.0 && own.takes.is_finite(),
            "air is what a square metre gives away for each kelvin: 10 for still air, 25 and more for a fan"
        );
        ensure!(own.ambient.is_finite(), "ambient is a temperature in °C");
        Ok(own)
    }

    fn gap(self) -> String {
        format!(
            "assumed: each side of the board gives {} W/(m²·K) to the air; a case, a heatsink, or a fan changes that",
            self.takes
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_keep_four_digits() {
        assert_eq!(short(0.012_345_6), 0.012_35);
        assert_eq!(short(123_456.0), 123_500.0);
        assert_eq!(short(-49.987), -49.99);
        assert_eq!(short(0.0), 0.0);
    }

    #[test]
    fn an_amount_is_a_number_or_a_text() {
        let read = |own: Value| {
            let own: Amount = serde_json::from_value(own).unwrap();
            own.read(Unit::Ampere)
        };
        assert_eq!(read(json!(3)).unwrap(), 3.0);
        assert_eq!(read(json!("500mA")).unwrap(), 0.5);
        assert!(read(json!(0)).is_err());
        assert!(read(json!("much")).is_err());
    }
}

//! What KiCad does not know about the product: the block `product` of
//! `pcbcraft.yaml`. It holds facts. What a test asks, and its limits, stand in
//! the file of the test.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use anyhow::{ensure, Context, Result};
use pcbcraft_domain::circuit::Unit;
use pcbcraft_domain::geometry::BoardGeometry;
use pcbcraft_domain::names::{letters, unknown};
use serde::Deserialize;
use serde_json::Value;

use crate::circuit::arguments::amount;

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Product {
    /// The parts that a cable or a hand reaches from outside. `None` when nobody
    /// said which, and then names have to do.
    pub ports: Option<BTreeMap<String, Port>>,
    /// What switches or oscillates, in hertz: a part or a net.
    pub frequencies: BTreeMap<String, f64>,
    /// Each way in which a radio transmits: a band, a mode, or an antenna.
    pub radio: Vec<Radio>,
    /// What only a document or a laboratory can show, and the file that shows it,
    /// relative to `pcbcraft.yaml`. `None` while nobody has it.
    pub documents: BTreeMap<String, Option<PathBuf>>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Port {
    /// The longest cable that is used with it, in metres.
    pub cable: Option<f64>,
    pub is_shielded: bool,
}

/// What is `None` nobody has said, and then nothing is calculated from it.
#[derive(Debug, Clone, PartialEq)]
pub struct Radio {
    pub part: String,
    /// What tells it from another one of the same part and band.
    pub name: Option<String>,
    /// In hertz.
    pub band: f64,
    /// The highest at the output of the transmitter, in dBm.
    pub power: Option<f64>,
    /// Of the antenna, in dBi.
    pub gain: Option<f64>,
    /// Between the two, in dB.
    pub loss: Option<f64>,
    /// The antenna is on a cable and not on the board.
    pub is_external: bool,
}

impl Product {
    /// The key `harmonics_of` of a test, in hertz: a name of `frequencies`, or a
    /// frequency.
    pub(crate) fn harmonics_of(&self, value: Option<&Value>) -> Result<Option<f64>> {
        let Some(value) = value else {
            return Ok(None);
        };
        let name = value.as_str().unwrap_or_default();
        if let Some(hertz) = self.frequencies.get(name) {
            return Ok(Some(*hertz));
        }
        let hertz = amount(value, Unit::Hertz).ok().filter(|own| *own > 0.0);
        hertz.map(Some).with_context(|| {
            format!(
                "harmonics_of is a frequency or a name under product.frequencies in \
                 pcbcraft.yaml: {}",
                self.unknown_frequency(name)
            )
        })
    }

    pub(crate) fn unknown_frequency(&self, name: &str) -> String {
        let known: Vec<&str> = self.frequencies.keys().map(String::as_str).collect();
        unknown("frequency", name, &known)
    }
}

/// As somebody writes it, with units.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Written {
    ports: Option<BTreeMap<String, Option<WrittenPort>>>,
    frequencies: BTreeMap<String, Value>,
    radio: Vec<WrittenRadio>,
    documents: BTreeMap<String, Option<PathBuf>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct WrittenPort {
    cable: Option<Value>,
    shielded: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct WrittenRadio {
    part: String,
    name: Option<String>,
    band: Value,
    power: Option<Value>,
    gain: Option<Value>,
    loss: Option<Value>,
    #[serde(default)]
    external: bool,
}

impl WrittenRadio {
    fn read(self) -> Result<Radio> {
        let number = |value: Option<Value>, unit, key: &'static str| {
            let value = value.map(|value| amount(&value, unit));
            value.transpose().context(key)
        };
        let loss = number(self.loss, Unit::Decibel, "loss")?;
        ensure!(
            loss.is_none_or(|own| own >= 0.0),
            "loss: has to be 0dB or more"
        );
        Ok(Radio {
            band: above_zero(&self.band, Unit::Hertz).context("band")?,
            power: number(self.power, Unit::DecibelMilliwatt, "power")?,
            gain: number(self.gain, Unit::DecibelIsotropic, "gain")?,
            loss,
            is_external: self.external,
            name: self.name,
            part: self.part,
        })
    }
}

fn above_zero(value: &Value, unit: Unit) -> Result<f64> {
    let own = amount(value, unit)?;
    ensure!(own > 0.0, "has to be above 0");
    Ok(own)
}

impl Written {
    pub(crate) fn read(self) -> Result<Product> {
        let port = |(name, own): (String, Option<WrittenPort>)| {
            let own = own.unwrap_or_default();
            let cable = own.cable.map(|cable| above_zero(&cable, Unit::Metre));
            let cable = cable.transpose();
            let port = Port {
                cable: cable.with_context(|| format!("ports.{name}.cable"))?,
                is_shielded: own.shielded,
            };
            anyhow::Ok((name, port))
        };
        let ports = self.ports.map(|own| own.into_iter().map(port).collect());
        let frequency = |(name, value): (String, Value)| {
            let own = above_zero(&value, Unit::Hertz);
            let own = own.with_context(|| format!("frequencies.{name}"))?;
            anyhow::Ok((name, own))
        };
        let frequencies = self.frequencies.into_iter().map(frequency);
        let radio = self.radio.into_iter().enumerate();
        let radio = radio.map(|(index, own)| {
            let part = own.part.clone();
            let place = || format!("radio, entry {} ({part})", index + 1);
            own.read().with_context(place)
        });
        for (name, file) in &self.documents {
            let is_empty = file.as_ref().is_some_and(|own| own.as_os_str().is_empty());
            ensure!(
                !name.trim().is_empty(),
                "documents: a document needs a name"
            );
            ensure!(
                !is_empty,
                "documents.{name}: write nothing behind it while there is no file"
            );
        }
        Ok(Product {
            ports: ports.transpose()?,
            frequencies: frequencies.collect::<Result<_>>()?,
            radio: radio.collect::<Result<_>>()?,
            documents: self.documents,
        })
    }
}

/// Where a name that the board does not have stands.
pub(crate) fn unknown_name(key: &str, kind: &str, name: &str, known: &[&str]) -> Option<String> {
    let is_known = known.contains(&name);
    (!is_known).then(|| {
        let text = unknown(kind, name, known);
        format!("product.{key} in pcbcraft.yaml: {text}")
    })
}

/// The parts under `product.key` that the board does not have.
pub(crate) fn unknown_parts<'a>(
    key: &str,
    names: impl Iterator<Item = &'a String>,
    board: &BoardGeometry,
) -> Vec<String> {
    let parts = parts_of(board);
    let wrong = names.filter_map(|name| {
        // Of all parts, those of the same kind say more than the first ones.
        let is_like = |own: &&str| letters(own) == letters(name);
        let like: Vec<&str> = parts.iter().copied().filter(is_like).collect();
        let known = if like.is_empty() { &parts } else { &like };
        unknown_name(key, "part", name, known)
    });
    wrong.collect()
}

pub(crate) fn parts_of(board: &BoardGeometry) -> Vec<&str> {
    let shapes = board.shapes.iter();
    let parts = shapes.filter_map(|shape| shape.reference.as_deref());
    parts.collect::<BTreeSet<_>>().into_iter().collect()
}

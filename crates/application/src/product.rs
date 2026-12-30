//! What KiCad does not know about the product: the block `product` of
//! `pcbcraft.yaml`. It holds facts. What a test asks, and its limits, stand in
//! the file of the test.

use std::collections::BTreeMap;
use std::path::PathBuf;

use anyhow::{ensure, Context, Result};
use pcbcraft_domain::circuit::Unit;
use pcbcraft_domain::names::unknown;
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
    documents: BTreeMap<String, Option<PathBuf>>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct WrittenPort {
    cable: Option<Value>,
    shielded: bool,
}

impl Written {
    pub(crate) fn read(self) -> Result<Product> {
        let above_zero = |value: &Value, unit| {
            let own = amount(value, unit)?;
            ensure!(own > 0.0, "has to be above 0");
            Ok(own)
        };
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
            documents: self.documents,
        })
    }
}

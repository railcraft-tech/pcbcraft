//! A piece of a circuit that a simulator calculates: parts taken from a
//! schematic or described by hand, and the questions about it.

mod arguments;
pub mod measure;
mod run;
#[cfg(test)]
mod tests;

pub use pcbcraft_domain::circuit::Transient;
pub use run::{SweepArgs, TransientArgs};

use anyhow::{bail, Context, Result};
use pcbcraft_domain::circuit as domain;
use pcbcraft_domain::circuit::{NetParts, Part};
use pcbcraft_domain::electrical::{passive_kind, Kind};
use serde::Deserialize;
use serde_json::{json, Map, Value};

pub use arguments::PartKind;

use crate::schematic::Basis;

/// The net that voltages are counted from when nobody names one.
pub const GROUND: &str = "GND";

/// A copy goes its own way.
#[derive(Debug, Clone)]
pub struct Circuit {
    model: domain::Circuit,
    /// How each part was described, in the order of the model.
    given: Vec<Given>,
}

#[derive(Debug, Clone)]
struct Given {
    kind: PartKind,
    args: Map<String, Value>,
}

/// The nets that a part is on.
#[derive(Debug, Clone)]
pub struct Ends {
    nets: [String; 2],
    gate: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Terminals {
    drain: String,
    gate: String,
    source: String,
}

impl From<[String; 2]> for Ends {
    fn from(nets: [String; 2]) -> Self {
        Self { nets, gate: None }
    }
}

impl Ends {
    /// Two nets, or for a transistor a map that says which is which.
    pub fn read(kind: PartKind, nets: Value) -> Result<Self> {
        if kind != PartKind::Mosfet {
            let nets = serde_json::from_value::<[String; 2]>(nets);
            return Ok(nets.context("a part is between two nets")?.into());
        }
        let ends: Terminals = serde_json::from_value(nets).context(
            "the nets of a MOSFET are a map: #{ drain: \"OUT\", gate: \"G\", source: \"VIN\" }",
        )?;
        Ok(Self {
            nets: [ends.drain, ends.source],
            gate: Some(ends.gate),
        })
    }
}

impl Circuit {
    pub fn empty(ground: Option<&str>) -> Result<Self> {
        Self::on(NetParts::new(), ground)
    }

    fn on(nets: NetParts, ground: Option<&str>) -> Result<Self> {
        Ok(Self {
            model: domain::Circuit::new(ground.unwrap_or(GROUND), nets)?,
            given: Vec::new(),
        })
    }

    /// The resistors, capacitors, and inductors called `references`, with the
    /// nets and values that they have in the schematic.
    pub fn from_schematic(
        basis: &Basis,
        references: &[String],
        ground: Option<&str>,
    ) -> Result<Self> {
        let mut own = Self::on(basis.parts_on_nets(), ground)?;
        for reference in references {
            own.take(basis, reference)
                .with_context(|| format!("take {reference} from the schematic"))?;
        }
        Ok(own)
    }

    fn take(&mut self, basis: &Basis, reference: &str) -> Result<()> {
        let part = basis.part_on_nets(reference)?;
        let kind = match passive_kind(reference) {
            Some(Kind::Resistor) => PartKind::Resistor,
            Some(Kind::Capacitor) => PartKind::Capacitor,
            Some(Kind::Inductor) => PartKind::Inductor,
            None => bail!(
                "only R, C, and L have a value that says what they do. Describe on the nets of \
                 {reference} what it does there: load or current for what a chip takes, diode, \
                 mosfet, or an inductor and a resistor for a ferrite bead"
            ),
        };
        let [one, other] = <[String; 2]>::try_from(part.nets).map_err(|nets| {
            anyhow::anyhow!("it has {} pins, and a part here has two ends", nets.len())
        })?;
        if !part.is_fitted {
            self.model.skip(reference);
            return Ok(());
        }
        // 100nF is 1e-7, not 1.0000000000000001e-7.
        let value = run::short(arguments::written(kind, &part.value)?);
        let args = Map::from_iter([("value".to_string(), json!(value))]);
        self.put(kind, reference, Ends::from([one, other]), args, true)
    }

    /// A part on its nets. `value` is a map of arguments, or the value alone.
    pub fn add(
        &mut self,
        kind: PartKind,
        name: &str,
        ends: impl Into<Ends>,
        value: Value,
    ) -> Result<()> {
        let args = match value {
            Value::Object(args) => args,
            value => match kind.has_plain_value() {
                true => Map::from_iter([("value".to_string(), value)]),
                false => bail!(
                    "a {} is described by a map: {}",
                    kind.name(),
                    kind.example()
                ),
            },
        };
        self.put(kind, name, ends.into(), args, false)
    }

    fn put(
        &mut self,
        kind: PartKind,
        name: &str,
        Ends { nets, gate }: Ends,
        args: Map<String, Value>,
        as_written: bool,
    ) -> Result<()> {
        if name.trim().is_empty() {
            bail!("a part needs a name");
        }
        self.model.add(Part {
            name: name.to_string(),
            nets,
            gate,
            element: arguments::element(kind, &args)?,
            as_written,
        })?;
        self.given.push(Given { kind, args });
        Ok(())
    }

    /// Changes some arguments of a part. The others stay, and `()` takes one away.
    pub fn set(&mut self, name: &str, changes: Map<String, Value>) -> Result<()> {
        let index = self.model.index(name)?;
        let Given { kind, args } = &self.given[index];
        let (kind, mut args) = (*kind, args.clone());
        if kind.is_other_form(&args, &changes) {
            args.clear();
        }
        let has_value = changes.contains_key("value");
        for (key, value) in changes {
            match value {
                Value::Null => args.remove(&key),
                value => args.insert(key, value),
            };
        }
        let element = arguments::element(kind, &args)?;
        let as_written = self.model.parts()[index].as_written && !has_value;
        self.model.change(index, element, as_written);
        self.given[index].args = args;
        Ok(())
    }

    pub fn remove(&mut self, name: &str) -> Result<()> {
        let index = self.model.index(name)?;
        self.model.remove(index);
        self.given.remove(index);
        Ok(())
    }

    /// Every part as it was described.
    pub fn parts(&self) -> Value {
        let parts = self.model.parts().iter().zip(&self.given);
        let parts = parts.map(|(part, given)| {
            let mut row = given.args.clone();
            row.insert("name".into(), json!(part.name));
            row.insert("kind".into(), json!(given.kind.name()));
            let nets = match (&part.gate, &part.nets) {
                (Some(gate), [drain, source]) => {
                    json!({ "drain": drain, "gate": gate, "source": source })
                }
                (None, nets) => json!(nets),
            };
            row.insert("nets".into(), nets);
            Value::Object(row)
        });
        parts.collect()
    }

    pub fn nets(&self) -> Vec<&str> {
        self.model.nets()
    }

    /// What the circuit leaves out, for a person.
    pub fn gaps(&self) -> Vec<String> {
        self.model.gaps()
    }
}

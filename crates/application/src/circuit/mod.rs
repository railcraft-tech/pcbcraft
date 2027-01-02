//! A piece of a circuit that a simulator calculates: parts taken from a
//! schematic or described by hand, and the questions about it.

pub(crate) mod arguments;
pub(crate) mod disturb;
pub mod measure;
mod raw;
mod run;
pub(crate) mod spec;
#[cfg(test)]
mod tests;

pub(crate) use run::{decibels, short, TEST_LIMIT};

pub use pcbcraft_domain::circuit::Transient;
pub use raw::{run_raw, RawAnswer};
pub use run::{Question, SweepArgs, TransientArgs};

use std::collections::{BTreeMap, BTreeSet};

use anyhow::{bail, Context, Result};
use pcbcraft_domain::circuit as domain;
use pcbcraft_domain::circuit::{Beyond, NetParts, Part};
use pcbcraft_domain::electrical::Pole;
use pcbcraft_domain::names::{natural, unknown};
use pcbcraft_domain::net::NetGraph;
use serde::Deserialize;
use serde_json::{json, Map, Value};

pub use arguments::PartKind;

use crate::schematic::{Basis, PartOnNets, PinOnNet};

/// The net that voltages are counted from when nobody names one.
pub const GROUND: &str = "GND";

/// What is left of a coil or a resistor that is bridged, in ohms.
const WIRE: f64 = 1e-3;

/// What somebody knows of parts better than the schematic does, by their names:
/// the same arguments that a part described by hand has.
pub type Known = BTreeMap<String, Map<String, Value>>;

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

/// The nets of a diode, from where it conducts to where.
fn anode_first([one, other]: [PinOnNet; 2]) -> Result<[String; 2]> {
    match [&one, &other].map(|pin| Pole::of_name(&pin.name)) {
        [Some(Pole::Plus), Some(Pole::Minus)] => Ok([one.net, other.net]),
        [Some(Pole::Minus), Some(Pole::Plus)] => Ok([other.net, one.net]),
        _ => bail!(
            "its pins are called '{}' and '{}' in the schematic, so nobody knows which one is the \
             anode. Call them A and K there, or describe it by hand, from the anode to the cathode",
            one.name,
            other.name
        ),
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

    /// The parts called `references`, with the nets and values that they have in
    /// the schematic, and what is known better.
    pub fn from_schematic(
        basis: &Basis,
        references: &[String],
        known: &Known,
        ground: Option<&str>,
    ) -> Result<Self> {
        let names: Vec<&str> = references.iter().map(String::as_str).collect();
        if let Some(name) = known.keys().find(|name| !references.contains(name)) {
            bail!("{}", unknown("part", name, &names));
        }
        let find = |reference: &str| basis.part_on_nets(reference);
        let parts = names.into_iter().map(|name| (name, known.get(name)));
        Self::taken(basis.parts_on_nets(), find, parts, ground)
    }

    /// The same with all of `parts` from the parts and nets that the tests of a
    /// project look at.
    pub fn from_graph(graph: &NetGraph, parts: &Known, ground: Option<&str>) -> Result<Self> {
        let names = graph.components.iter().map(|part| part.reference.as_str());
        let names: BTreeSet<&str> = names.collect();
        let mut nets = NetParts::new();
        for net in &graph.nets {
            let on = net.pins.iter().map(|pin| pin.reference.as_str());
            let mut on: Vec<String> = on
                .filter(|name| names.contains(name))
                .map(Into::into)
                .collect();
            on.sort_by_cached_key(|name| natural(name));
            on.dedup();
            nets.entry(net.name.clone()).or_default().extend(on);
        }
        let find = |reference: &str| {
            let part = graph
                .components
                .iter()
                .find(|own| own.reference == reference);
            let part = part.with_context(|| format!("there is no part {reference}"))?;
            let ends = graph.nets.iter().flat_map(|net| {
                let own = net.pins.iter().filter(|pin| pin.reference == reference);
                own.map(|pin| (natural(&pin.number), &pin.name, &net.name))
            });
            let mut ends: Vec<_> = ends.collect();
            ends.sort();
            let pins = ends.into_iter().map(|(_, name, net)| PinOnNet {
                name: name.clone(),
                net: net.clone(),
            });
            Ok(PartOnNets {
                is_fitted: PartOnNets::is_fitted(&part.value, part.dnp),
                value: part.value.clone(),
                pins: pins.collect(),
            })
        };
        let parts = parts.iter().map(|(name, known)| (&**name, Some(known)));
        Self::taken(nets, find, parts, ground)
    }

    fn taken<'a>(
        nets: NetParts,
        find: impl Fn(&str) -> Result<PartOnNets>,
        parts: impl Iterator<Item = (&'a str, Option<&'a Map<String, Value>>)>,
        ground: Option<&str>,
    ) -> Result<Self> {
        let mut own = Self::on(nets, ground)?;
        for (reference, known) in parts {
            let part = find(reference);
            part.and_then(|part| own.take(part, reference, known))
                .with_context(|| format!("take {reference} from the schematic"))?;
        }
        Ok(own)
    }

    fn take(
        &mut self,
        part: PartOnNets,
        reference: &str,
        known: Option<&Map<String, Value>>,
    ) -> Result<()> {
        // With a value of its own nobody asks what the schematic says: for a bead
        // that is often the number of the part.
        let value = known.and_then(|own| own.get("value"));
        let value = value.filter(|own| !own.is_null());
        let says = value.and_then(Value::as_str).unwrap_or(&part.value);
        let kind = match arguments::kind_of(reference, says) {
            Some(kind) => kind,
            None => arguments::kind_by(reference, known)?,
        };
        let pins = <[PinOnNet; 2]>::try_from(part.pins).map_err(|pins| {
            anyhow::anyhow!("it has {} pins, and a part here has two ends", pins.len())
        })?;
        if !part.is_fitted {
            self.model.skip(reference);
            return Ok(());
        }
        // The value of a diode says nothing, so all of it is known from elsewhere.
        if let (PartKind::Diode, Some(known)) = (kind, known) {
            let ends = match known.get("both_ways") == Some(&Value::Bool(true)) {
                true => pins.map(|pin| pin.net),
                false => anode_first(pins)?,
            };
            return self.put(kind, reference, Ends::from(ends), known.clone(), false);
        }
        let ends = Ends::from(pins.map(|pin| pin.net));
        let value = match value {
            Some(value) => value.clone(),
            // 100nF is 1e-7, not 1.0000000000000001e-7.
            None => json!(run::short(arguments::written(kind, &part.value)?)),
        };
        let args = Map::from_iter([("value".to_string(), value)]);
        self.put(kind, reference, ends, args, true)?;
        match known {
            Some(known) => self.set(reference, known.clone()),
            None => Ok(()),
        }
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
        let is_known_better = ["value", "keeps"]
            .iter()
            .any(|key| changes.contains_key(*key));
        for (key, value) in changes {
            match value {
                Value::Null => args.remove(&key),
                value => args.insert(key, value),
            };
        }
        let element = arguments::element(kind, &args)?;
        let as_written = self.model.parts()[index].as_written && !is_known_better;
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

    /// The same circuit as if somebody had never put this filter in: what lies in
    /// the line is a piece of wire, and what leads to the ground is gone.
    pub fn without(&self, names: &[String]) -> Result<Self> {
        let mut own = self.clone();
        // One that is not fitted is out already.
        for name in names.iter().filter(|name| !self.model.is_not_fitted(name)) {
            let index = own.model.index(name)?;
            let is_to_ground = own.model.parts()[index].nets.contains(&own.model.ground);
            match own.given[index].kind {
                kind if kind == PartKind::Capacitor
                    || kind == PartKind::Resistor && is_to_ground =>
                {
                    own.model.leave_out(index);
                    own.given.remove(index);
                }
                PartKind::Resistor | PartKind::Inductor | PartKind::Bead => {
                    let wire = Map::from_iter([("value".to_string(), json!(WIRE))]);
                    let element = arguments::element(PartKind::Resistor, &wire)?;
                    own.model.change(index, element, false);
                    own.given[index] = Given {
                        kind: PartKind::Resistor,
                        args: wire,
                    };
                }
                kind => bail!(
                    "{name} is a {}, and only resistors, capacitors, inductors, and beads can be left out",
                    kind.name()
                ),
            }
        }
        Ok(own)
    }

    /// The same with another course of these clamps beyond their datasheets.
    pub(crate) fn with_clamps(&self, ways: &[(String, Beyond)]) -> Self {
        Self {
            model: self.model.with_clamps(ways),
            given: self.given.clone(),
        }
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

    /// The net that voltages are counted from.
    pub(crate) fn ground(&self) -> &str {
        &self.model.ground
    }

    /// The full name of a net that a part of it is on.
    pub(crate) fn known_net(&self, name: &str) -> Result<String> {
        Ok(self.model.known_net(name)?)
    }

    /// An error with the names that it has, when there is no such part.
    pub(crate) fn known_part(&self, name: &str) -> Result<()> {
        self.model.index(name)?;
        Ok(())
    }

    /// What the circuit leaves out, for a person.
    pub fn gaps(&self) -> Vec<String> {
        self.model.gaps()
    }
}

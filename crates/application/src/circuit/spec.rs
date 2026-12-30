//! A circuit as the file of a test describes it.

use std::collections::BTreeMap;

use anyhow::{Context, Result};
use pcbcraft_domain::net::NetGraph;
use serde::Deserialize;
use serde_json::{json, Map, Value};

use super::{Circuit, Ends, PartKind};

/// What several test types have in common in their `spec`.
#[derive(Debug, Deserialize)]
pub(crate) struct CircuitSpec {
    pub project: String,
    ground: Option<String>,
    /// Parts of the schematic, with what they are in use.
    #[serde(default)]
    schematic: BTreeMap<String, Taken>,
    /// What the rest of the world does to them.
    #[serde(default)]
    parts: BTreeMap<String, Added>,
}

#[derive(Debug, Default, Deserialize)]
struct Taken {
    /// The share of its value that it has in use. Unlike another `value` it still
    /// sees a change of the schematic.
    keeps: Option<f64>,
    #[serde(flatten)]
    changes: Map<String, Value>,
}

#[derive(Debug, Deserialize)]
struct Added {
    kind: String,
    nets: Value,
    #[serde(flatten)]
    args: Map<String, Value>,
}

/// The properties of a `spec` with a circuit, together with those of its own.
pub(crate) fn with_circuit(own: Value) -> Value {
    let kinds = PartKind::ALL.map(PartKind::name);
    let mut all = json!({
        "project": { "type": "string", "minLength": 1 },
        "ground": { "type": "string", "minLength": 1 },
        "schematic": {
            "type": "object",
            "additionalProperties": {
                "type": "object",
                "properties": { "keeps": { "type": "number", "exclusiveMinimum": 0, "maximum": 1 } },
                // A value of its own has nothing to keep.
                "not": { "required": ["keeps", "value"] }
            }
        },
        "parts": {
            "type": "object",
            "additionalProperties": {
                "type": "object",
                "required": ["kind", "nets"],
                "properties": { "kind": { "enum": kinds } }
            }
        }
    });
    if let (Some(all), Value::Object(own)) = (all.as_object_mut(), own) {
        all.extend(own);
    }
    all
}

impl CircuitSpec {
    pub fn circuit(&self, graph: &NetGraph) -> Result<Circuit> {
        let references: Vec<String> = self.schematic.keys().cloned().collect();
        let mut circuit = Circuit::from_graph(graph, &references, self.ground.as_deref())?;
        for (name, Taken { keeps, changes }) in &self.schematic {
            // One that is not fitted is not there to be changed.
            if !circuit.has(name) {
                continue;
            }
            if let Some(share) = keeps {
                circuit.keep(name, *share).with_context(|| name.clone())?;
            }
            if !changes.is_empty() {
                let set = circuit.set(name, changes.clone());
                set.with_context(|| name.clone())?;
            }
        }
        for (name, part) in &self.parts {
            let mut kinds = PartKind::ALL.into_iter();
            let kind = kinds.find(|kind| kind.name() == part.kind);
            let kind = kind.with_context(|| format!("{name}: no kind {}", part.kind))?;
            let add = Ends::read(kind, part.nets.clone())
                .and_then(|ends| circuit.add(kind, name, ends, part.args.clone().into()));
            add.with_context(|| name.clone())?;
        }
        Ok(circuit)
    }

    /// Nets that neither the design nor a part of the test has: the ground, and
    /// those that `named` asks about, each with the place in the file. A circuit
    /// that cannot be put together for another reason is left to the run.
    pub fn unknown_nets(&self, graph: &NetGraph, named: &[(String, String)]) -> Vec<String> {
        let Ok(circuit) = self.circuit(graph) else {
            return Vec::new();
        };
        let is_in_the_design = |name: &str| graph.nets.iter().any(|net| net.name == name);
        let wrong = |place: &str, net: &str| {
            let error = circuit.known_net(net).err()?;
            Some(format!("{place}: {error:#}"))
        };
        let ground = self.ground.iter().filter(|name| !is_in_the_design(name));
        let ground = ground.filter_map(|name| wrong("ground", name));
        let named = named.iter().filter_map(|(place, net)| wrong(place, net));
        ground.chain(named).collect()
    }

    #[cfg(test)]
    pub fn set_ground(&mut self, name: &str) {
        self.ground = Some(name.into());
    }

    #[cfg(test)]
    pub fn take(&mut self, reference: &str) {
        self.schematic.insert(reference.into(), Taken::default());
    }
}

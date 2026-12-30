//! A circuit as the file of a test describes it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result};
use pcbcraft_domain::chart::labelled;
use pcbcraft_domain::net::NetGraph;
use serde::Deserialize;
use serde_json::{json, Map, Value};

use super::{Circuit, Ends, PartKind};
use crate::field::{inductance, InductanceArgs, Plate};
use crate::ports::BoardSource;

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
    /// What came from the board, for a person.
    #[serde(skip)]
    measured: Vec<String>,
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
    /// A pad such as `D1.2`: the inductor is the copper from there to the plane
    /// of its second net.
    layout: Option<String>,
    #[serde(flatten)]
    args: Map<String, Value>,
}

/// What the limits of a test name, each with its place in the file.
#[derive(Debug, Default)]
pub(crate) struct Named {
    pub nets: Vec<(String, String)>,
    /// Parts of the circuit, by the name that they have in it.
    pub parts: Vec<(String, String)>,
}

/// Stands for an inductance that is not looked up yet.
const UNKNOWN_HENRIES: f64 = 1e-9;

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
                "properties": { "kind": { "enum": kinds } },
                "dependentSchemas": {
                    "layout": {
                        "properties": {
                            "kind": { "const": "inductor" },
                            "layout": { "type": "string", "pattern": "^[^.]+\\.[^.]+$" }
                        },
                        "not": { "required": ["value"] }
                    }
                }
            }
        }
    });
    if let (Some(all), Value::Object(own)) = (all.as_object_mut(), own) {
        all.extend(own);
    }
    all
}

impl CircuitSpec {
    /// Looks up on the board what `layout` asks for.
    pub fn measure(&mut self, boards: &dyn BoardSource) -> Result<()> {
        let project = Path::new(&self.project);
        for (name, part) in &mut self.parts {
            let Some(pad) = &part.layout else {
                continue;
            };
            let nets = part.nets.as_array().and_then(|nets| nets.last());
            let net = nets.and_then(Value::as_str).unwrap_or_default();
            let board = boards.load(project)?;
            let facts = boards.facts(project)?;
            let footprints = boards.footprints(project)?;
            let unfitted = footprints.iter().filter(|own| own.is_unfitted);
            let unfitted: BTreeSet<String> = unfitted.map(|own| own.reference.clone()).collect();
            let plate = Plate {
                board: &board,
                facts: &facts,
                refilled: &[],
            };
            let args = InductanceArgs::default();
            let answer = inductance(plate, pad, net, &args, &unfitted);
            let answer = answer.with_context(|| format!("{name}: layout"))?;
            let nh = answer["nh"].as_f64();
            let nh = nh.with_context(|| format!("{name}: layout wants a pad, such as D1.2"))?;
            let henries = nh * 1e-9;
            part.args.insert("value".into(), json!(henries));
            part.args.entry("resistance").or_insert(json!(0));
            let henries = labelled(henries, "H");
            self.measured.push(format!(
                "{name}: {henries} from {pad} to {net}, by the copper of the board"
            ));
        }
        Ok(())
    }

    /// What a person has to know about the values in the circuit. A number never
    /// comes without what it does not know.
    pub fn notes(&self, circuit: &Circuit) -> Vec<String> {
        let gaps = circuit.gaps().into_iter();
        let gaps = gaps.map(|gap| format!("not simulated: {gap}"));
        self.measured.iter().cloned().chain(gaps).collect()
    }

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
            let mut args = part.args.clone();
            if part.layout.is_some() {
                args.entry("value").or_insert(json!(UNKNOWN_HENRIES));
            }
            let add = Ends::read(kind, part.nets.clone())
                .and_then(|ends| circuit.add(kind, name, ends, args.into()));
            add.with_context(|| name.clone())?;
        }
        Ok(circuit)
    }

    /// Nets that neither the design nor a part of the test has: the ground, and
    /// those of `named`. And parts that the circuit does not have. A circuit that
    /// cannot be put together for another reason is left to the run.
    pub fn unknown_names(&self, graph: &NetGraph, named: &Named) -> Vec<String> {
        let Ok(circuit) = self.circuit(graph) else {
            return Vec::new();
        };
        let is_in_the_design = |name: &str| graph.nets.iter().any(|net| net.name == name);
        let said = |place: &str, error: anyhow::Error| format!("{place}: {error:#}");
        let wrong_net = |place: &str, net: &str| Some(said(place, circuit.known_net(net).err()?));
        let ground = self.ground.iter().filter(|name| !is_in_the_design(name));
        let ground = ground.filter_map(|name| wrong_net("ground", name));
        let nets = named.nets.iter();
        let nets = nets.filter_map(|(place, net)| wrong_net(place, net));
        // One that the file takes and nobody fits is not in the circuit either.
        let parts = named.parts.iter();
        let parts = parts.filter(|(_, part)| !self.schematic.contains_key(part));
        let parts =
            parts.filter_map(|(place, part)| Some(said(place, circuit.known_part(part).err()?)));
        ground.chain(nets).chain(parts).collect()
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

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use pcbcraft_domain::geometry::{BoardGeometry, TrackLayout};

    use super::*;
    use crate::field::inductance_board;

    struct One(Arc<BoardGeometry>);

    impl BoardSource for One {
        fn load(&self, _: &Path) -> Result<Arc<BoardGeometry>> {
            Ok(Arc::clone(&self.0))
        }

        fn tracks(&self, _: &Path) -> Result<Arc<TrackLayout>> {
            anyhow::bail!("nobody asks for the tracks")
        }
    }

    #[test]
    fn an_inductor_takes_its_value_from_the_layout() {
        let own = |pad: &str| -> CircuitSpec {
            let spec = json!({
                "project": "board.kicad_pro",
                "parts": {
                    "way": { "kind": "inductor", "nets": ["foot", "GND"], "layout": pad },
                    "load": { "kind": "resistor", "nets": ["foot", "GND"], "value": "50Ω" }
                }
            });
            serde_json::from_value(spec).unwrap()
        };
        let layers = ["F.Cu", "In1.Cu", "In2.Cu", "B.Cu"];
        let boards = One(Arc::new(inductance_board(&layers, &["In1.Cu"])));
        let graph = NetGraph::default();
        // Before anybody looked the nets of the file can be checked already.
        let mut spec = own("U1.1");
        assert!(spec.circuit(&graph).is_ok());
        spec.measure(&boards).unwrap();
        let circuit = spec.circuit(&graph).unwrap();
        let parts = circuit.parts();
        let way = parts.as_array().unwrap();
        let way = way.iter().find(|own| own["name"] == "way").unwrap();
        let henries = way["value"].as_f64().unwrap();
        assert!((1e-10..1e-9).contains(&henries), "{henries:e}");
        assert_eq!(way["resistance"], 0);
        let notes = spec.notes(&circuit);
        assert!(notes[0].contains("from U1.1 to GND"), "{notes:?}");
        let err = own("U7.1").measure(&boards).unwrap_err();
        assert!(format!("{err:#}").contains("way: layout"), "{err:#}");
    }
}

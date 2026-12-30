//! A piece of the circuit over time, against limits.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result};
use pcbcraft_domain::chart::labelled;
use pcbcraft_domain::circuit::{Signal, Transient, Unit};
use pcbcraft_domain::net::NetGraph;
use serde::Deserialize;
use serde_json::{json, Map, Value};

use super::scheduler::TestContext;
use super::validator::{ready_jobs, spec_schema, Job, Line, ValidatorInterface};
use crate::circuit::arguments::amount;
use crate::circuit::measure::{signal_of, unit_of, Window};
use crate::circuit::{short, Circuit, Ends, PartKind, TransientArgs};
use crate::ports::{CircuitSimulator, Finding, TestStatus};

pub struct Simulation;

/// The simulator stops itself long before.
const LIMIT: Duration = Duration::from_secs(120);

#[derive(Debug, Deserialize)]
struct Spec {
    project: String,
    ground: Option<String>,
    /// Parts of the schematic, with what they are in use.
    #[serde(default)]
    schematic: BTreeMap<String, Taken>,
    /// What the rest of the world does to them.
    #[serde(default)]
    parts: BTreeMap<String, Added>,
    time: Value,
    step: Option<Value>,
    expect: BTreeMap<String, Expected>,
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

#[derive(Debug, Deserialize)]
struct Expected {
    signal: Value,
    min: Option<Value>,
    max: Option<Value>,
    from: Option<Value>,
    to: Option<Value>,
}

impl ValidatorInterface for Simulation {
    fn type_name(&self) -> &'static str {
        "Simulation"
    }

    fn scaffold(&self, project: &str) -> Value {
        json!({
            "project": project,
            "schematic": { "C1": { "keeps": 0.5, "esr": "5mΩ" } },
            "parts": {
                "supply": { "kind": "voltage", "nets": ["plug", "GND"], "step": ["0V", "12V"], "at": "1us" },
                "wire": { "kind": "resistor", "nets": ["plug", "cable"], "value": "90mΩ" },
                "cable": { "kind": "inductor", "nets": ["cable", "VIN"], "value": "0.7uH", "resistance": 0 }
            },
            "time": "200us",
            "expect": { "peak": { "signal": "VIN", "max": "25V" } }
        })
    }

    fn schema(&self) -> Value {
        let amount = json!({ "type": ["string", "number"] });
        // Without its unit a limit is easily one of the wrong kind.
        let limit = json!({ "type": "string", "pattern": "[VvAa]\\s*$" });
        let kinds = PartKind::ALL.map(PartKind::name);
        spec_schema(
            json!({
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
                },
                "time": amount,
                "step": amount,
                "expect": {
                    "type": "object",
                    "minProperties": 1,
                    // A line is skipped by its first word.
                    "propertyNames": { "pattern": "^\\S+$" },
                    "additionalProperties": {
                        "type": "object",
                        "additionalProperties": false,
                        "required": ["signal"],
                        "anyOf": [{ "required": ["min"] }, { "required": ["max"] }],
                        "properties": {
                            "signal": {},
                            "min": limit,
                            "max": limit,
                            "from": amount,
                            "to": amount
                        }
                    }
                }
            }),
            &["project", "time", "expect"],
        )
    }

    fn knows_variants(&self) -> bool {
        true
    }

    fn program(&self) -> Option<&'static str> {
        Some("ngspice")
    }

    fn unknown_names(&self, spec: &Value, ctx: &TestContext<'_>) -> Vec<String> {
        let Ok(spec) = serde_json::from_value::<Spec>(spec.clone()) else {
            return Vec::new();
        };
        let graph = ctx.graph.load(Path::new(&spec.project));
        graph.map_or(Vec::new(), |graph| spec.unknown_nets(&graph))
    }

    fn run(&self, file_name: &str, spec: &Value, ctx: &TestContext<'_>) -> Result<Vec<Job>> {
        let spec: Spec = serde_json::from_value(spec.clone()).context("spec Simulation")?;
        let graph = ctx.graph.load(Path::new(&spec.project))?;
        Ok(ready_jobs(file_name, spec.lines(&graph, ctx.simulator)?))
    }
}

impl Spec {
    fn lines(&self, graph: &NetGraph, simulator: &dyn CircuitSimulator) -> Result<Vec<Line>> {
        let circuit = self.circuit(graph)?;
        let args = TransientArgs::new(self.time.clone(), self.step.clone());
        let result = circuit.transient(simulator, &args, LIMIT)?;
        let lines = self.expect.iter().map(|(name, expected)| {
            let line = expected.line(name, &result);
            line.with_context(|| name.clone())
        });
        let mut lines: Vec<Line> = lines.collect::<Result<_>>()?;
        // A number never comes without what it does not know.
        let gaps = circuit.gaps();
        if let (Some(first), false) = (lines.first_mut(), gaps.is_empty()) {
            let gaps = gaps.iter().map(|gap| format!("not simulated: {gap}"));
            first.notes = gaps.collect();
        }
        Ok(lines)
    }

    /// Nets that neither the design nor a part of the test has. A circuit that
    /// cannot be put together for another reason is left to the run.
    fn unknown_nets(&self, graph: &NetGraph) -> Vec<String> {
        let Ok(circuit) = self.circuit(graph) else {
            return Vec::new();
        };
        let is_in_the_design = |name: &str| graph.nets.iter().any(|net| net.name == name);
        let wrong = |what: String, net: &str| {
            let error = circuit.known_net(net).err()?;
            Some(format!("{what}: {error:#}"))
        };
        let ground = self.ground.iter().filter(|name| !is_in_the_design(name));
        let ground = ground.filter_map(|name| wrong("ground".into(), name));
        let signals = self.expect.iter().flat_map(|(name, expected)| {
            let nets = match signal_of(&expected.signal) {
                Ok(Signal::Net(net)) => vec![net],
                Ok(Signal::Between(one, other)) => vec![one, other],
                Ok(Signal::Current(_)) | Err(_) => Vec::new(),
            };
            nets.into_iter()
                .filter_map(|net| wrong(format!("expect {name}"), &net))
                .collect::<Vec<_>>()
        });
        ground.chain(signals).collect()
    }

    fn circuit(&self, graph: &NetGraph) -> Result<Circuit> {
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
}

impl Expected {
    fn line(&self, name: &str, result: &Transient) -> Result<Line> {
        let signal = signal_of(&self.signal)?;
        let unit = unit_of(&signal);
        let symbol = match unit {
            Unit::Ampere => "A",
            _ => "V",
        };
        let limit = |value: &Option<Value>, which: &'static str| {
            let value = value.as_ref().map(|value| amount(value, unit));
            value.transpose().context(which)
        };
        let (min, max) = (limit(&self.min, "min")?, limit(&self.max, "max")?);
        let (from, to) = Window::new(self.from.clone(), self.to.clone()).times(result)?;
        let own = result.summary(&signal, from, to)?;
        let finding = |value: f64, at: f64, limit: f64, is_above: bool| {
            let [mut shown, mut allowed] = [value, limit].map(|own| labelled(own, symbol));
            if shown == allowed {
                [shown, allowed] = [value, limit].map(|own| format!("{} {symbol}", short(own)));
            }
            let side = if is_above { "above" } else { "below" };
            Finding {
                value: Some(short(value)),
                limit: Some(short(limit)),
                unit: Some(symbol),
                ..Finding::new(
                    TestStatus::Failed,
                    format!(
                        "{signal} is {shown} at {}, {side} {allowed}",
                        labelled(at, "s")
                    ),
                )
            }
        };
        // A rounding error is no failure.
        let slack = |limit: f64| limit.abs() * 1e-9;
        let too_high = max.filter(|max| own.max > *max + slack(*max));
        let too_low = min.filter(|min| own.min < *min - slack(*min));
        let findings = [
            too_high.map(|max| finding(own.max, own.max_at, max, true)),
            too_low.map(|min| finding(own.min, own.min_at, min, false)),
        ];
        let range = [own.min, own.max].map(|own| labelled(own, symbol));
        let name = format!("{name} {signal} {} to {}", range[0], range[1]);
        let findings: Vec<Finding> = findings.into_iter().flatten().collect();
        let count = findings.len();
        Ok(Line::from_findings(&name, findings, count))
    }
}

#[cfg(test)]
mod tests {
    use pcbcraft_domain::circuit::RawPlot;
    use pcbcraft_domain::net::{copper_net, Component, Pin};

    use super::*;

    /// 0, 30, and 12 V on VIN at 0, 10, and 100 µs, whatever is asked.
    struct Ringing;
    impl CircuitSimulator for Ringing {
        fn run(&self, netlist: &str, _: Duration) -> Result<RawPlot> {
            let mut names = vec!["time".to_string()];
            let mut real = vec![vec![0.0, 1e-5, 1e-4]];
            for (name, values) in [
                ("v(n1)", [0.0, 30.0, 12.0]),
                ("v(n3)", [0.0, 12.0, 12.0]),
                ("i(vi1)", [0.0, 40.0, 0.0]),
                ("i(vs2)", [0.0, -40.0, 0.0]),
                ("i(vi3)", [0.0, 40.0, 0.0]),
            ] {
                names.push(name.into());
                real.push(values.to_vec());
            }
            // Half of the 10 uF on the schematic.
            assert!(
                netlist.contains("rs1 m1 x1 5e-3\nc1 x1 0 5e-6\n"),
                "{netlist}"
            );
            Ok(RawPlot {
                names,
                real,
                imaginary: Vec::new(),
                ..RawPlot::default()
            })
        }
    }

    fn graph() -> NetGraph {
        let part = |reference: &str, value: &str, dnp| Component {
            reference: reference.into(),
            symbol: String::new(),
            value: value.into(),
            footprint: String::new(),
            description: String::new(),
            lcsc: None,
            lcsc_fallback: None,
            pcbway: None,
            dnp,
            in_bom: true,
            in_pos_files: true,
        };
        let pin = |own: &str| {
            let (reference, number) = own.split_once('.').unwrap();
            Pin {
                reference: reference.into(),
                number: number.into(),
                name: String::new(),
            }
        };
        let net = |name: &str, pins: &[&str]| {
            copper_net(name, pins.iter().map(|own| pin(own)).collect(), vec![])
        };
        NetGraph {
            components: vec![
                part("C1", "10uF 50V", false),
                part("C2", "47uF", true),
                part("U1", "LM", false),
            ],
            nets: vec![
                net("/Power/VIN", &["C1.1", "C2.1", "U1.3"]),
                net("GND", &["C1.2", "C2.2", "U1.1"]),
            ],
            ..NetGraph::default()
        }
    }

    fn spec(expect: Value) -> Spec {
        let spec = json!({
            "project": "board.kicad_pro",
            "schematic": { "C1": { "keeps": 0.5, "esr": "5mΩ" }, "C2": { "keeps": 0.5 } },
            "parts": {
                "supply": { "kind": "voltage", "nets": ["plug", "GND"], "step": ["0V", "12V"] },
                "wire": { "kind": "resistor", "nets": ["plug", "VIN"], "value": "90mΩ" }
            },
            "time": "100us",
            "expect": expect
        });
        serde_json::from_value(spec).unwrap()
    }

    #[test]
    fn each_limit_is_a_line_and_the_first_says_what_is_missing() {
        let own = spec(json!({
            "peak": { "signal": "VIN", "max": "25V" },
            "settled": { "signal": "VIN", "min": "11V", "max": "13V", "from": "95us" },
            "surge": { "signal": "I(wire)", "max": "50A", "min": "-1A" }
        }));
        let lines = own.lines(&graph(), &Ringing).unwrap();
        let names: Vec<_> = lines
            .iter()
            .map(|line| (&*line.name, line.status))
            .collect();
        assert_eq!(
            names,
            [
                ("peak VIN 0 V to 30 V", TestStatus::Failed),
                ("settled VIN 12 V to 13 V", TestStatus::Passed),
                ("surge I(wire) 0 A to 40 A", TestStatus::Passed),
            ]
        );
        assert_eq!(lines[0].texts(), ["VIN is 30 V at 10 µs, above 25 V"]);
        let finding = &lines[0].details[0];
        assert_eq!(
            (finding.value, finding.limit, finding.unit),
            (Some(30.0), Some(25.0), Some("V"))
        );
        assert_eq!(
            lines[0].notes,
            [
                "not simulated: not fitted, so left out: C2",
                "not simulated: on /Power/VIN but not in the circuit: U1",
            ]
        );
        assert!(lines[1].notes.is_empty());
    }

    #[test]
    fn a_limit_that_is_missed_by_little_is_shown_with_more_digits() {
        let own = spec(json!({ "peak": { "signal": "VIN", "max": "29.999V" } }));
        let lines = own.lines(&graph(), &Ringing).unwrap();
        assert_eq!(lines[0].texts(), ["VIN is 30 V at 10 µs, above 29.999 V"]);
    }

    #[test]
    fn a_wrong_spec_is_an_error() {
        for (expect, wanted) in [
            (
                json!({ "a": { "signal": "VOUT", "max": "3V" } }),
                "no net 'VOUT'",
            ),
            (json!({ "a": { "signal": "VIN", "max": "3A" } }), "max"),
            (
                json!({ "a": { "signal": "VIN", "max": "3V", "to": "1ms" } }),
                "between 0 and",
            ),
        ] {
            let err = spec(expect).lines(&graph(), &Ringing).unwrap_err();
            assert!(format!("{err:#}").contains(wanted), "{err:#}");
        }
        let mut own = spec(json!({ "a": { "signal": "VIN", "max": "3V" } }));
        own.schematic.insert("C9".into(), Taken::default());
        let err = own.lines(&graph(), &Ringing).unwrap_err();
        assert!(format!("{err:#}").contains("no part C9"), "{err:#}");
    }

    #[test]
    fn a_net_that_nobody_has_is_known_before_the_simulation() {
        let mut own = spec(json!({
            "a": { "signal": "VIN", "max": "3V" },
            "b": { "signal": ["VOUT", "GND"], "max": "3V" },
            "c": { "signal": "I(wire)", "max": "3A" }
        }));
        let unknown = own.unknown_nets(&graph());
        assert_eq!(unknown.len(), 1, "{unknown:?}");
        assert!(
            unknown[0].starts_with("expect b: no net 'VOUT'"),
            "{unknown:?}"
        );
        own.ground = Some("GNDD".into());
        let unknown = own.unknown_nets(&graph());
        assert!(
            unknown[0].starts_with("ground: no net 'GNDD'"),
            "{unknown:?}"
        );
    }

    #[test]
    fn without_the_simulator_nothing_passes() {
        let own = spec(json!({ "a": { "signal": "VIN", "max": "100V" } }));
        let simulator = super::super::scheduler::tests::NoSimulator;
        let err = own.lines(&graph(), &simulator).unwrap_err();
        assert!(format!("{err:#}").contains("no simulator"), "{err:#}");
    }

    #[test]
    fn the_schema_wants_a_unit_and_a_limit() {
        let schema = jsonschema::validator_for(&Simulation.schema()).unwrap();
        let with = |expect: Value| {
            let mut spec = Simulation.scaffold("board.kicad_pro");
            spec["expect"] = expect;
            schema.is_valid(&spec)
        };
        assert!(with(
            json!({ "a": { "signal": ["VIN", "OUT"], "min": "-3 V" } })
        ));
        for wrong in [
            json!({}),
            json!({ "a": { "signal": "VIN" } }),
            json!({ "a": { "signal": "VIN", "max": 3 } }),
            json!({ "a": { "signal": "VIN", "max": "3" } }),
            json!({ "a b": { "signal": "VIN", "max": "3V" } }),
            json!({ "a": { "signal": "VIN", "max": "3V", "mx": 1 } }),
        ] {
            assert!(!with(wrong.clone()), "{wrong}");
        }
        for (part, is_right) in [
            (json!({}), true),
            (json!({ "keeps": 0.4 }), true),
            (json!({ "keeps": 40 }), false),
            (json!({ "keeps": 0.4, "value": "1uF" }), false),
        ] {
            let mut spec = Simulation.scaffold("board.kicad_pro");
            spec["schematic"]["C1"] = part.clone();
            assert_eq!(schema.is_valid(&spec), is_right, "{part}");
        }
    }
}

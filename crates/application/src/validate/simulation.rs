//! A piece of the circuit over time, against limits.

use std::collections::BTreeMap;
use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result};
use pcbcraft_domain::chart::labelled;
use pcbcraft_domain::circuit::{Signal, Transient, Unit};
use pcbcraft_domain::net::NetGraph;
use serde::Deserialize;
use serde_json::{json, Value};

use super::limits::{beyond, is_above, limit_schema, Limits, Reading};
use super::scheduler::TestContext;
use super::validator::{ready_jobs, spec_schema, Job, Line, ValidatorInterface};
use crate::circuit::arguments::amount;
use crate::circuit::measure::{signal_of, unit_of, Window};
use crate::circuit::spec::{with_circuit, CircuitSpec};
use crate::circuit::TransientArgs;
use crate::ports::CircuitSimulator;

pub struct Simulation;

/// The simulator stops itself long before.
const LIMIT: Duration = Duration::from_secs(120);

#[derive(Debug, Deserialize)]
struct Spec {
    #[serde(flatten)]
    circuit: CircuitSpec,
    time: Value,
    step: Option<Value>,
    expect: BTreeMap<String, Expected>,
}

/// The schema lets one of three through: a signal with limits, a signal with a
/// level and the longest time beyond it, and the energy of a part with limits.
#[derive(Debug, Deserialize)]
struct Expected {
    signal: Option<Value>,
    energy: Option<String>,
    #[serde(flatten)]
    limits: Limits,
    above: Option<Value>,
    below: Option<Value>,
    longest: Option<Value>,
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
        let level = limit_schema(&[Unit::Volt, Unit::Ampere]);
        let has = |key: &str| json!({ "required": [key] });
        spec_schema(
            with_circuit(json!({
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
                        "oneOf": [has("signal"), has("energy")],
                        "anyOf": [has("min"), has("max"), has("longest")],
                        "dependentSchemas": {
                            "energy": {
                                "properties": { "min": limit_schema(&[Unit::Joule]), "max": limit_schema(&[Unit::Joule]) },
                                "not": has("longest")
                            },
                            "signal": { "properties": { "min": level, "max": level } },
                            "above": has("longest"),
                            "below": has("longest"),
                            "longest": {
                                "oneOf": [has("above"), has("below")],
                                "not": { "anyOf": [has("min"), has("max")] }
                            }
                        },
                        "properties": {
                            "signal": {},
                            "energy": { "type": "string", "minLength": 1 },
                            "min": {},
                            "max": {},
                            "above": level,
                            "below": level,
                            "longest": limit_schema(&[Unit::Second]),
                            "from": amount,
                            "to": amount
                        }
                    }
                }
            })),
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
        let graph = ctx.graph.load(Path::new(&spec.circuit.project));
        graph.map_or(Vec::new(), |graph| spec.unknown_nets(&graph))
    }

    fn run(&self, file_name: &str, spec: &Value, ctx: &TestContext<'_>) -> Result<Vec<Job>> {
        let spec: Spec = serde_json::from_value(spec.clone()).context("spec Simulation")?;
        let graph = ctx.graph.load(Path::new(&spec.circuit.project))?;
        Ok(ready_jobs(file_name, spec.lines(&graph, ctx.simulator)?))
    }
}

impl Spec {
    fn lines(&self, graph: &NetGraph, simulator: &dyn CircuitSimulator) -> Result<Vec<Line>> {
        let circuit = self.circuit.circuit(graph)?;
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

    fn unknown_nets(&self, graph: &NetGraph) -> Vec<String> {
        let named = self.expect.iter().flat_map(|(name, expected)| {
            let signal = expected.signal.as_ref().map(signal_of);
            let nets = match signal {
                Some(Ok(Signal::Net(net))) => vec![net],
                Some(Ok(Signal::Between(one, other))) => vec![one, other],
                Some(Ok(Signal::Current(_)) | Err(_)) | None => Vec::new(),
            };
            nets.into_iter()
                .map(move |net| (format!("expect {name}"), net))
        });
        self.circuit.unknown_nets(graph, &named.collect::<Vec<_>>())
    }
}

impl Expected {
    fn line(&self, name: &str, result: &Transient) -> Result<Line> {
        let (from, to) = Window::new(self.from.clone(), self.to.clone()).times(result)?;
        if let Some(part) = &self.energy {
            let own = Reading {
                value: result.energy(part, from, to)?,
                at: None,
            };
            let (name, what) = (format!("{name} {part}"), format!("the energy in {part}"));
            return self.limits.line(&name, &what, Unit::Joule, [own; 2]);
        }
        let signal = signal_of(self.signal.as_ref().context("a limit needs its signal")?)?;
        if let Some(longest) = &self.longest {
            return self.time_beyond(name, &signal, longest, result, (from, to));
        }
        let own = result.summary(&signal, from, to)?;
        let extremes = [(own.min, own.min_at), (own.max, own.max_at)].map(|(value, at)| Reading {
            value,
            at: Some((at, Unit::Second)),
        });
        let name = format!("{name} {signal}");
        self.limits
            .line(&name, &signal.to_string(), unit_of(&signal), extremes)
    }

    /// How long a signal stays beyond a level at a stretch.
    fn time_beyond(
        &self,
        name: &str,
        signal: &Signal,
        longest: &Value,
        result: &Transient,
        window: (f64, f64),
    ) -> Result<Line> {
        let longest = amount(longest, Unit::Second).context("longest")?;
        let (level, side) = match (&self.above, &self.below) {
            (Some(level), None) => (level, "above"),
            (None, Some(level)) => (level, "below"),
            _ => anyhow::bail!("longest needs a level, above or below"),
        };
        let unit = unit_of(signal);
        let level = amount(level, unit).context(side)?;
        let found = result.longest_beyond(signal, level, side == "above", window)?;
        let beyond_what = format!("{side} {}", labelled(level, unit.symbol()));
        let time = |own: f64| labelled(own, Unit::Second.symbol());
        let length = found.map_or(0.0, |own| own.length());
        let finding = found.filter(|_| is_above(length, longest)).map(|own| {
            let text = format!(
                "{signal} is {beyond_what} for {} from {} on, longer than {}",
                time(length),
                time(own.from),
                time(longest)
            );
            beyond(text, length, longest, Unit::Second)
        });
        let name = match found {
            Some(_) => format!("{name} {signal} {beyond_what} for {}", time(length)),
            None => format!("{name} {signal} never {beyond_what}"),
        };
        Ok(Line::from_findings(&name, finding.into_iter().collect(), 1))
    }
}

#[cfg(test)]
mod tests {
    use pcbcraft_domain::circuit::RawPlot;
    use pcbcraft_domain::net::{copper_net, Component, Pin};

    use super::*;
    use crate::ports::TestStatus;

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
    fn a_level_may_be_passed_for_a_while_and_a_part_takes_energy() {
        let own = spec(json!({
            // It goes up from 0 to 30 V in 10 µs, and down to 12 V in 90 µs.
            "clamped": { "signal": "VIN", "above": "24V", "longest": "20us" },
            "low": { "signal": "VIN", "below": "3V", "longest": "2us" },
            "reverse": { "signal": "VIN", "below": "-1V", "longest": "1ns" },
            "heat": { "energy": "C1", "max": "1mJ" }
        }));
        let lines = own.lines(&graph(), &Ringing).unwrap();
        let names: Vec<_> = lines.iter().map(|line| &*line.name).collect();
        assert_eq!(
            names,
            [
                "clamped VIN above 24 V for 32 µs",
                "heat C1 47.2 mJ",
                "low VIN below 3 V for 1 µs",
                "reverse VIN never below -1 V",
            ]
        );
        assert_eq!(
            lines[0].texts(),
            ["VIN is above 24 V for 32 µs from 8 µs on, longer than 20 µs"]
        );
        assert_eq!(
            lines[1].texts(),
            ["the energy in C1 is 47.2 mJ, above 1 mJ"]
        );
        assert_eq!(lines[2].status, TestStatus::Passed);
        assert_eq!(lines[3].status, TestStatus::Passed);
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
        own.circuit.take("C9");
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
        own.circuit.set_ground("GNDD");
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
        assert!(with(json!({ "a": { "energy": "C1", "max": "3mJ" } })));
        assert!(with(
            json!({ "a": { "signal": "VIN", "above": "3V", "longest": "3us", "from": "1us" } })
        ));
        for wrong in [
            json!({}),
            json!({ "a": { "signal": "VIN" } }),
            json!({ "a": { "signal": "VIN", "max": 3 } }),
            json!({ "a": { "signal": "VIN", "max": "3" } }),
            json!({ "a b": { "signal": "VIN", "max": "3V" } }),
            json!({ "a": { "signal": "VIN", "max": "3V", "mx": 1 } }),
            json!({ "a": { "max": "3V" } }),
            json!({ "a": { "signal": "VIN", "energy": "C1", "max": "3V" } }),
            json!({ "a": { "energy": "C1", "max": "3V" } }),
            json!({ "a": { "signal": "VIN", "max": "3J" } }),
            json!({ "a": { "signal": "VIN", "above": "3V" } }),
            json!({ "a": { "signal": "VIN", "longest": "3us" } }),
            json!({ "a": { "signal": "VIN", "above": "3V", "below": "1V", "longest": "3us" } }),
            json!({ "a": { "signal": "VIN", "above": "3V", "max": "4V", "longest": "3us" } }),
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

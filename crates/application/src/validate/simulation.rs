//! A piece of the circuit over time, against limits.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Context, Result};
use pcbcraft_domain::chart::Scale;
use pcbcraft_domain::net::NetGraph;
use serde::Deserialize;
use serde_json::{json, Value};

use super::cases::{self, judge, Judged};
use super::over_time::{datasheet_notes, expect_schema, named, Expected};
use super::scheduler::TestContext;
use super::validator::{ready_jobs, spec_schema, Job, Line, ValidatorInterface};
use crate::circuit::spec::{with_circuit, CircuitSpec};
use crate::circuit::{Circuit, TransientArgs, TEST_LIMIT};
use crate::ports::CircuitSimulator;

pub struct Simulation;

#[derive(Debug, Deserialize)]
struct Spec {
    #[serde(flatten)]
    circuit: CircuitSpec,
    time: Value,
    step: Option<Value>,
    expect: BTreeMap<String, Expected>,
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
        spec_schema(
            with_circuit(json!({
                "time": amount,
                "step": amount,
                "expect": expect_schema(&json!({}))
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
        graph.map_or(Vec::new(), |graph| spec.unknown_names(&graph))
    }

    fn run(&self, file_name: &str, spec: &Value, ctx: &TestContext<'_>) -> Result<Vec<Job>> {
        let mut spec: Spec = serde_json::from_value(spec.clone()).context("spec Simulation")?;
        spec.circuit.measure(ctx.boards)?;
        let graph = ctx.graph.load(Path::new(&spec.circuit.project))?;
        Ok(ready_jobs(file_name, spec.lines(&graph, ctx.simulator)?))
    }
}

impl Spec {
    fn lines(&self, graph: &NetGraph, simulator: &dyn CircuitSimulator) -> Result<Vec<Line>> {
        let corners = self.circuit.corners(graph)?;
        let args = TransientArgs::new(self.time.clone(), self.step.clone());
        let ask = |circuit: &Circuit| circuit.transient(simulator, &args, TEST_LIMIT);
        let cases = cases::over_time(&corners, ask)?;
        // Any of the lines may be skipped, so each says it.
        let notes = self.circuit.notes(&corners[0].circuit);
        let judged = |name: &str, expected: &Expected| {
            let own = cases.iter();
            let own = own.map(|(case, result)| Ok((case, expected.bounds(name, result)?)));
            let Judged { mut line, shown } = judge(own.collect::<Result<_>>()?);
            let (case, result) = &cases[shown];
            let run = (case.name().to_string(), result);
            let chart = expected.chart(&line.name, &[run], Scale::Linear)?;
            line.charts.extend(chart);
            line.notes.extend(datasheet_notes(result));
            line.notes.extend_from_slice(&notes);
            anyhow::Ok(line)
        };
        let lines = self.expect.iter();
        let lines =
            lines.map(|(name, expected)| judged(name, expected).with_context(|| name.clone()));
        lines.collect()
    }

    fn unknown_names(&self, graph: &NetGraph) -> Vec<String> {
        self.circuit
            .unknown_names(graph, &named(self.expect.iter()))
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use pcbcraft_domain::chart::Level;
    use pcbcraft_domain::circuit::RawPlot;
    use pcbcraft_domain::net::{copper_net, Component, Pin};

    use super::super::validator::compiled;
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
            "settled": { "signal": "VIN", "max": "13V", "from": "95us" },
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
        assert_eq!(lines[1].notes, lines[0].notes);
    }

    #[test]
    fn a_line_has_the_curve_that_it_judged_with_its_limits() {
        let own = spec(json!({
            "peak": { "signal": "VIN", "max": "25V", "min": "-1V", "to": "50us" },
            "surge": { "signal": "I(wire)", "above": "30A", "longest": "20us" },
            "heat": { "energy": "C1", "max": "1J" }
        }));
        let lines = own.lines(&graph(), &Ringing).unwrap();
        let chart = |name: &str| {
            let line = lines.iter().find(|own| own.name.starts_with(name));
            line.unwrap().charts.first()
        };
        let peak = chart("peak").unwrap();
        assert_eq!(peak.title.as_deref(), Some("peak VIN 0 V to 30 V"));
        assert!((peak.ends().1 - 5e-5).abs() < 1e-12, "{:?}", peak.ends());
        let panel = &peak.panels[0];
        assert_eq!((&*panel.unit, &*panel.lines[0].name), ("V", "VIN"));
        let limits = [Level::flat("at least", -1.0), Level::flat("at most", 25.0)];
        assert_eq!(panel.levels, limits);
        let panel = &chart("surge").unwrap().panels[0];
        assert_eq!(panel.name, "Current");
        assert_eq!(panel.levels, [Level::flat("at most 20 µs above", 30.0)]);
        assert_eq!(chart("heat"), None);
    }

    #[test]
    fn a_calculation_that_ends_too_early_is_no_answer() {
        // It goes from 30 V at 10 µs to 12 V at 100 µs, and the time ends there.
        let own = spec(json!({
            "low": { "signal": "VIN", "below": "14V", "longest": "50us", "from": "50us" },
            "min": { "signal": "VIN", "min": "11V" },
            "on": { "signal": "VIN", "min": "11V", "from": "15us" },
            "far": { "signal": "VIN", "min": "-300V", "from": "15us" },
            "settled": { "signal": "VIN", "min": "11V", "from": "15us", "to": "95us" }
        }));
        let lines = own.lines(&graph(), &Ringing).unwrap();
        let of = |name: &str| {
            let line = lines.iter().find(|own| own.name.starts_with(name));
            line.unwrap()
        };
        assert_eq!(of("low").status, TestStatus::Warning);
        assert_eq!(
            of("low").texts(),
            ["VIN is still below 14 V when the calculation ends at 100 µs, so nobody knows whether it is for longer than 50 µs: take a longer time"]
        );
        assert_eq!(of("min").status, TestStatus::Failed);
        assert_eq!(of("on").status, TestStatus::Warning);
        assert_eq!((of("on").held.len(), of("low").held.len()), (0, 0));
        assert_eq!(of("settled").held.len(), 1);
        assert_eq!(
            of("on").texts(),
            ["VIN still falls when the calculation ends, 12 V at 100 µs, and gets below 11 V if it goes on like this: take a longer time"]
        );
        assert_eq!(of("settled").status, TestStatus::Passed);
        // It cannot come that far, and nobody saw its lowest value.
        assert_eq!(
            (of("far").status, of("far").held.len()),
            (TestStatus::Passed, 1)
        );
        let moving = "VIN still falls when the calculation ends, 12 V at 100 µs, so that is not its lowest value: a longer time shows it";
        let says = |name: &str| of(name).notes.iter().any(|own| own == moving);
        assert!(says("far") && !says("on") && !says("settled"));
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
        let unknown = own.unknown_names(&graph());
        assert_eq!(unknown.len(), 1, "{unknown:?}");
        assert!(
            unknown[0].starts_with("expect b: no net 'VOUT'"),
            "{unknown:?}"
        );
        own.circuit.set_ground("GNDD");
        let unknown = own.unknown_names(&graph());
        assert!(
            unknown[0].starts_with("ground: no net 'GNDD'"),
            "{unknown:?}"
        );
    }

    #[test]
    fn a_part_that_nobody_has_is_known_before_the_simulation() {
        let own = spec(json!({
            "a": { "energy": "wier", "max": "3J" },
            "b": { "signal": "I(C7)", "max": "3A" },
            // Named in the file, and not fitted.
            "c": { "energy": "C2", "max": "3J" }
        }));
        let unknown = own.unknown_names(&graph());
        assert_eq!(unknown.len(), 2, "{unknown:?}");
        assert!(
            unknown[0].starts_with("expect a: no part 'wier'; known: 'C1'"),
            "{unknown:?}"
        );
        assert!(
            unknown[1].starts_with("expect b: no part 'C7'"),
            "{unknown:?}"
        );
    }

    #[test]
    fn a_filter_that_is_not_fitted_is_out_already() {
        let own = spec(json!({ "a": { "signal": "VIN", "max": "3V" } }));
        let circuit = own.circuit.circuit(&graph()).unwrap();
        let without = |name: &str| circuit.without(&[name.into()]);
        assert_eq!(without("C2").unwrap().parts(), circuit.parts());
        assert!(without("C1").unwrap().parts() != circuit.parts());
        assert!(without("C9").is_err());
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
        let schema = compiled(&Simulation.schema()).unwrap();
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
            (json!({ "keeps": { "0V": 1, "22V": 0.2 } }), true),
            (json!({ "keeps": { "22V": 0.2 } }), false),
            (json!({ "keeps": { "0V": 1, "22V": 20 } }), false),
        ] {
            let mut spec = Simulation.scaffold("board.kicad_pro");
            spec["schematic"]["C1"] = part.clone();
            assert_eq!(schema.is_valid(&spec), is_right, "{part}");
        }
    }
}

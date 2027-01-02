//! What a disturbance at a connector does to the circuit behind it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;
use std::sync::Arc;

use anyhow::{ensure, Context, Result};
use pcbcraft_domain::chart::{labelled, Chart, Scale};
use pcbcraft_domain::circuit::{Disturbance, SurgePath, Transient, THIN_CABLE_FARADS};
use pcbcraft_domain::names::unknown;
use pcbcraft_domain::net::NetGraph;
use serde::Deserialize;
use serde_json::{json, Value};

use super::cases::{self, judge, Case, Judged};
use super::over_time::{datasheet_notes, expect_schema, named, Expected};
use super::scheduler::TestContext;
use super::validator::{spec_schema, Job, Line, ValidatorInterface};
use crate::circuit::disturb::{EventArgs, SupplyArgs, WHOLE_BURST};
use crate::circuit::spec::{with_circuit, CircuitSpec, Corner};
use crate::circuit::{Circuit, TEST_LIMIT};
use crate::ports::{CircuitSimulator, Finding, Held};

pub struct PortImmunity;

/// A value that moves by less than this share between the first and the last
/// pulse of a burst does not grow with the burst.
const DRIFT: f64 = 0.01;

/// Of the charge of a pulse. A diode that takes less hardly conducts.
const LEAST_SHARE: f64 = 0.01;

#[derive(Debug, Deserialize)]
struct Spec {
    #[serde(flatten)]
    circuit: CircuitSpec,
    port: PortArgs,
    events: BTreeMap<String, EventArgs>,
    expect: BTreeMap<String, Limit>,
}

#[derive(Debug, Deserialize)]
struct PortArgs {
    /// `J1.1`.
    pin: String,
    /// The pin on which the current goes back. Without it the ground.
    #[serde(rename = "return")]
    back: Option<String>,
    #[serde(flatten)]
    supply: SupplyArgs,
}

#[derive(Debug, Deserialize)]
struct Limit {
    /// The events that it is for. Without them all.
    events: Option<Vec<String>>,
    #[serde(flatten)]
    expected: Expected,
}

impl Limit {
    fn is_for(&self, event: &String) -> bool {
        let events = self.events.as_ref();
        events.is_none_or(|events| events.contains(event))
    }
}

/// One event, with all that has to be known to calculate it.
struct Event {
    name: String,
    what: Disturbance,
    /// How long to look at it.
    time: f64,
    nets: [String; 2],
    pin: String,
    supply: SupplyArgs,
    limits: Vec<(String, Expected)>,
    corners: Arc<Vec<Corner>>,
    /// What the circuit does not know.
    notes: Vec<String>,
}

impl ValidatorInterface for PortImmunity {
    fn type_name(&self) -> &'static str {
        "PortImmunity"
    }

    fn scaffold(&self, project: &str) -> Value {
        json!({
            "project": project,
            "port": { "pin": "J1.1", "return": "J1.2", "supply": "12V" },
            "schematic": { "C1": { "keeps": 0.5, "esr": "5mΩ" } },
            "parts": {
                "clamp": {
                    "kind": "diode", "nets": ["GND", "VIN"], "forward": "0.9V", "at": "1A",
                    "breakdown": "14.4V", "clamp": "21.5V", "clamp_at": "18.6A"
                },
                "load": { "kind": "current", "nets": ["VIN", "GND"], "value": "100mA" }
            },
            "events": {
                "dip": { "kind": "dip", "to": "0V", "for": "1ms" },
                "esd": { "kind": "esd", "level": "4kV" },
                "surge": { "kind": "surge", "level": "500V" },
                "burst": { "kind": "burst", "level": "1kV" }
            },
            "expect": {
                "input": { "signal": "VIN", "max": "28V", "min": "-1V" },
                "reset": { "signal": "VIN", "below": "9V", "longest": "100us", "events": ["dip"] }
            }
        })
    }

    fn schema(&self) -> Value {
        let amount = json!({ "type": ["string", "number"] });
        let name = json!({ "type": "string", "minLength": 1 });
        let event = |kind: &str, required: &[&str], own: Value| {
            let mut properties = json!({ "kind": { "const": kind }, "time": amount });
            if let (Some(all), Value::Object(own)) = (properties.as_object_mut(), own) {
                all.extend(own);
            }
            json!({
                "if": { "required": ["kind"], "properties": { "kind": { "const": kind } } },
                "then": {
                    "additionalProperties": false,
                    "required": required,
                    "properties": properties
                }
            })
        };
        spec_schema(
            with_circuit(json!({
                "port": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["pin"],
                    "dependentRequired": { "supply_ohms": ["supply"] },
                    "properties": {
                        "pin": { "type": "string", "pattern": "^[^.]+\\.[^.]+$" },
                        "return": { "type": "string", "pattern": "^[^.]+\\.[^.]+$" },
                        "supply": amount,
                        "supply_ohms": amount
                    }
                },
                "events": {
                    "type": "object",
                    "minProperties": 1,
                    // A line is skipped by its first word.
                    "propertyNames": { "pattern": "^\\S+$" },
                    "additionalProperties": {
                        "type": "object",
                        "required": ["kind"],
                        "properties": { "kind": { "enum": ["dip", "esd", "surge", "burst"] } },
                        "allOf": [
                            event("dip", &["for"], json!({ "to": amount, "for": amount, "open": { "type": "boolean" } })),
                            event("esd", &["level"], json!({ "level": amount })),
                            event("surge", &["level"], json!({ "level": amount, "ohms": amount })),
                            event("burst", &["level"], json!({
                                "level": amount,
                                "every": amount,
                                "coupling": amount,
                                "pulses": { "type": "integer", "minimum": 1, "maximum": 100 }
                            }))
                        ]
                    }
                },
                "expect": expect_schema(&json!({
                    "events": { "type": "array", "items": name, "minItems": 1 }
                }))
            })),
            &["project", "port", "events", "expect"],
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
        let mut wrong = spec.wrong_events();
        if let Ok(graph) = ctx.graph.load(Path::new(&spec.circuit.project)) {
            wrong.extend(spec.unknown_pins(&graph));
            wrong.extend(spec.unknown_names(&graph));
        }
        wrong
    }

    fn run(&self, _: &str, spec: &Value, ctx: &TestContext<'_>) -> Result<Vec<Job>> {
        let mut spec: Spec = serde_json::from_value(spec.clone()).context("spec PortImmunity")?;
        spec.circuit.measure(ctx.boards)?;
        let graph = ctx.graph.load(Path::new(&spec.circuit.project))?;
        let jobs = spec.events(&graph)?.into_iter().map(|event| Job {
            label: event.name.clone(),
            subtest: true,
            run: Box::new(move |ctx| event.line(ctx.simulator)),
        });
        Ok(jobs.collect())
    }
}

/// The net of a pin such as `J1.1`, or what is wrong with it.
fn net_of(graph: &NetGraph, pin: &str) -> Result<String, String> {
    let (reference, number) = pin.split_once('.').unwrap_or((pin, ""));
    let pins = || {
        let nets = graph.nets.iter();
        nets.flat_map(|net| net.pins.iter().map(move |own| (own, net)))
    };
    let own = pins().filter(|(own, _)| own.reference == reference);
    let own: Vec<_> = own.collect();
    if let Some((_, net)) = own.iter().find(|(own, _)| own.number == number) {
        return Ok(net.name.clone());
    }
    let mut known: Vec<&str> = match own.is_empty() {
        true => pins().map(|(own, _)| own.reference.as_str()).collect(),
        false => own.iter().map(|(own, _)| own.number.as_str()).collect(),
    };
    known.sort_unstable();
    known.dedup();
    Err(match own.is_empty() {
        true => unknown("part", reference, &known),
        false => format!("{reference}: {}", unknown("pin", number, &known)),
    })
}

impl Spec {
    /// Events that cannot be, those that no limit is for, and limits for others.
    fn wrong_events(&self) -> Vec<String> {
        let known: Vec<&str> = self.events.keys().map(String::as_str).collect();
        let wrong = self.expect.iter().flat_map(|(name, limit)| {
            let named = limit.events.iter().flatten();
            let named = named.filter(|own| !self.events.contains_key(*own));
            let known = &known;
            named.map(move |own| format!("expect {name}: {}", unknown("event", own, known)))
        });
        let has_limit = |name: &String| self.expect.values().any(|limit| limit.is_for(name));
        let own = self.events.iter().filter_map(|(name, args)| {
            let error = match args.read() {
                Err(error) => format!("{error:#}"),
                Ok(_) if !has_limit(name) => "no limit in expect is for it".into(),
                Ok(_) => return None,
            };
            Some(format!("events {name}: {error}"))
        });
        own.chain(wrong).collect()
    }

    fn unknown_pins(&self, graph: &NetGraph) -> Vec<String> {
        let pins = [Some(&self.port.pin), self.port.back.as_ref()];
        let wrong = pins
            .into_iter()
            .flatten()
            .filter_map(|pin| net_of(graph, pin).err());
        wrong.map(|err| format!("port: {err}")).collect()
    }

    fn unknown_names(&self, graph: &NetGraph) -> Vec<String> {
        let limits = self.expect.iter();
        let limits = limits.map(|(name, limit)| (name, &limit.expected));
        let mut named = named(limits);
        // Those of the generator join the circuit with the event.
        named.parts.retain(|(_, part)| !Disturbance::is_part(part));
        // A port that no part of the circuit is on.
        if let Ok(net) = net_of(graph, &self.port.pin) {
            named
                .nets
                .push((format!("port: {} is on {net}", self.port.pin), net));
        }
        self.circuit.unknown_names(graph, &named)
    }

    fn events(self, graph: &NetGraph) -> Result<Vec<Event>> {
        let corners = Arc::new(self.circuit.corners(graph)?);
        let circuit = &corners[0].circuit;
        let net = |pin: &str| net_of(graph, pin).map_err(|err| anyhow::anyhow!("port: {err}"));
        let back = match &self.port.back {
            Some(pin) => net(pin)?,
            None => circuit.ground().to_string(),
        };
        let nets = [net(&self.port.pin)?, back];
        ensure!(
            nets[0] != nets[1],
            "port: {} is on {}, and so is its return",
            self.port.pin,
            nets[0]
        );
        let notes = self.circuit.notes(circuit);
        let events = self.events.into_iter().map(|(name, args)| {
            let limits = self.expect.iter().filter(|(_, limit)| limit.is_for(&name));
            let limits = limits.map(|(name, limit)| (name.clone(), limit.expected.clone()));
            let (what, time) = args.read().with_context(|| name.clone())?;
            Ok(Event {
                what,
                time,
                nets: nets.clone(),
                pin: self.port.pin.clone(),
                supply: self.port.supply.clone(),
                limits: limits.collect(),
                corners: Arc::clone(&corners),
                // Any of the events may be skipped, so each says it.
                notes: notes.clone(),
                name,
            })
        });
        events.collect()
    }
}

impl Event {
    fn line(self, simulator: &dyn CircuitSimulator) -> Result<Line> {
        let mut notes = vec![format!(
            "the waveform is that of {}, and a line that passes is no proof that the product does",
            self.what.standard()
        )];
        notes.extend(coupling_note(&self.what, &self.supply));
        let mut findings: Vec<Finding> = Vec::new();
        let mut held = Vec::new();
        let events: Vec<Disturbance> = std::iter::once(self.what)
            .chain(self.what.turned())
            .collect();
        let runs = events.iter().map(|what| {
            let is_only = events.len() == 1;
            let name = if is_only { String::new() } else { told(what) };
            let ask = |circuit: &Circuit| self.result(simulator, circuit, what);
            Ok((name, cases::over_time(&self.corners, ask)?))
        });
        let runs: Vec<(String, Vec<(Case, Transient)>)> = runs.collect::<Result<_>>()?;
        // For each limit the curve of each sign.
        let mut curves: Vec<Vec<(String, &Transient)>> = vec![Vec::new(); self.limits.len()];
        for (what, (run, cases)) in events.iter().zip(&runs) {
            // With both signs each text says for which it is.
            let sign = match run.is_empty() {
                true => String::new(),
                false => format!("{run}: "),
            };
            let mut told_of = BTreeSet::new();
            for ((name, expected), curves) in self.limits.iter().zip(&mut curves) {
                let lines = cases.iter();
                let lines = lines.map(|(case, result)| Ok((case, expected.bounds(name, result)?)));
                let lines: Result<Vec<_>> = lines.collect();
                let Judged { line, shown } = judge(lines.with_context(|| name.clone())?);
                let (case, result) = &cases[shown];
                let label = [run.as_str(), case.name()];
                let label: Vec<&str> = label.into_iter().filter(|own| !own.is_empty()).collect();
                curves.push((label.join(", "), result));
                if told_of.insert(shown) {
                    let own = datasheet_notes(result).into_iter();
                    let own = own.chain(share_note(result, &self.nets[0]));
                    let with = match case.name() {
                        "" => String::new(),
                        corner => format!("with {corner}: "),
                    };
                    notes.extend(own.map(|own| format!("{sign}{with}{own}")));
                }
                notes.push(format!("{sign}{}", line.name));
                for own in line.notes.iter().map(|own| format!("{sign}{own}")) {
                    // Two limits often have the same to say of a clamp.
                    if !notes.contains(&own) {
                        notes.push(own);
                    }
                }
                findings.extend(line.details.into_iter().map(|own| Finding {
                    text: format!("{sign}{}", own.text),
                    ..own
                }));
                held.extend(line.held.into_iter().map(|own| Held {
                    what: format!("{sign}{}", own.what),
                    ..own
                }));
                if let Some(drift) = drift(what, expected, result)? {
                    notes.push(format!("{sign}{drift}"));
                }
            }
        }
        let title = format!("{} {} at {}", self.name, told(&self.what), self.pin);
        // A discharge has its peak within a nanosecond, and what it leaves behind takes
        // microseconds. Only decades of time show both.
        let scale = match self.what {
            Disturbance::Discharge { .. } => Scale::Logarithmic,
            _ => Scale::Linear,
        };
        let limits = self.limits.iter().zip(&curves);
        let charts = limits.map(|((name, expected), curves)| {
            let chart = expected.chart(&format!("{title}: {name}"), curves, scale);
            chart.with_context(|| name.clone())
        });
        let charts: Vec<Option<Chart>> = charts.collect::<Result<_>>()?;
        notes.extend(self.notes);
        let count = findings.len();
        Ok(Line {
            notes,
            held,
            charts: charts.into_iter().flatten().collect(),
            ..Line::from_findings(&title, findings, count)
        })
    }

    fn result(
        &self,
        simulator: &dyn CircuitSimulator,
        circuit: &Circuit,
        what: &Disturbance,
    ) -> Result<Transient> {
        let mut circuit = circuit.clone();
        let [net, back] = &self.nets;
        let args = circuit.disturb([net, back], what, self.time, &self.supply)?;
        circuit.transient(simulator, &args, TEST_LIMIT)
    }
}

/// The disturbance in a few words, such as `surge -500 V`.
fn told(what: &Disturbance) -> String {
    let volts = |own: f64| labelled(own, "V");
    match what {
        Disturbance::Dip { to, time } => {
            let to = to.map_or("open".to_string(), |to| format!("to {}", volts(to)));
            format!("{to} for {}", labelled(*time, "s"))
        }
        Disturbance::Discharge { volts: own } => volts(*own),
        Disturbance::Surge { volts: own, path } => {
            let way = match path {
                SurgePath::Lines => "between the lines",
                SurgePath::Earth => "to the earth",
                SurgePath::Signal => "on a signal",
            };
            format!("{} {way}", volts(*own))
        }
        Disturbance::Burst {
            volts: own,
            pulses,
            farads,
            ..
        } => {
            let through = farads.map(|own| format!(" through {}", labelled(own, "F")));
            let through = through.unwrap_or_default();
            format!("{} {pulses} pulses{through}", volts(*own))
        }
    }
}

/// A clamp may be there and take nothing, because something behind it conducts at a
/// lower voltage. Every clamp is named, and every other diode that takes a part.
fn share_note(result: &Transient, port: &str) -> Option<String> {
    let shares = result.shares_of_diodes(port).into_iter();
    let shares =
        shares.filter(|(_, diode, share)| diode.breakdown.is_some() || *share >= LEAST_SHARE);
    let told: Vec<String> = shares
        .map(|(name, _, share)| match share < LEAST_SHARE {
            true => format!("{name} takes less than 1 %"),
            false => format!("{name} takes {:.0} %", 100.0 * share.min(1.0)),
        })
        .collect();
    (!told.is_empty()).then(|| format!("of the charge that comes in, {}", told.join(", ")))
}

/// A burst comes into a line of signals as hard as the cable in the clamp lets it,
/// and nobody said which cable that is.
fn coupling_note(what: &Disturbance, supply: &SupplyArgs) -> Option<String> {
    let is_open =
        matches!(what, Disturbance::Burst { farads: None, .. }) && supply.supply.is_none();
    is_open.then(|| {
        let thin = labelled(THIN_CABLE_FARADS, "F");
        format!(
            "the pulses come through {thin}, as into a thin cable; into a thick one it is up to 1 nF, which `coupling` of the event says"
        )
    })
}

/// Whether a signal moves on from pulse to pulse, and what a few pulses do not show
/// of a whole burst: there it goes further, and a part takes the energy of each.
fn drift(what: &Disturbance, expected: &Expected, result: &Transient) -> Result<Option<String>> {
    let Disturbance::Burst { pulses, period, .. } = what else {
        return Ok(None);
    };
    let is_whole = *pulses >= WHOLE_BURST;
    let count = |own: u32| format!("{own} pulse{}", if own == 1 { "" } else { "s" });
    let Some((signal, unit)) = expected.measured()? else {
        return Ok((!is_whole).then(|| {
            let calculated = count(*pulses);
            format!("this is the energy of {calculated}, and a whole burst has {WHOLE_BURST}")
        }));
    };
    if *pulses == 1 {
        return Ok(Some(format!(
            "one pulse does not show whether {signal} goes further in a whole burst"
        )));
    }
    // Before the second pulse and at the end, when the pulse itself is over.
    let one = result.at(&signal, *period * 0.999)?;
    let end = result.at(&signal, result.end())?;
    let span = result.summary(&signal, 0.0, result.end())?;
    if (end - one).abs() <= DRIFT * (span.max - span.min) {
        return Ok(None);
    }
    let [one, end] = [one, end].map(|own| labelled(own, unit.symbol()));
    let further = if is_whole {
        ""
    } else {
        ", and further in a whole burst"
    };
    Ok(Some(format!(
        "between the pulses {signal} moves from {one} to {end}{further}"
    )))
}

#[cfg(test)]
mod tests {
    use pcbcraft_domain::net::{copper_net, Pin};

    use super::super::validator::compiled;
    use super::*;

    #[test]
    fn the_schema_knows_the_keys_of_each_event() {
        let schema = compiled(&PortImmunity.schema()).unwrap();
        let with = |event: Value| {
            let mut spec = PortImmunity.scaffold("board.kicad_pro");
            spec["events"] = json!({ "a": event });
            spec["expect"] = json!({ "a": { "signal": "VIN", "max": "3V" } });
            schema.is_valid(&spec)
        };
        for right in [
            json!({ "kind": "dip", "for": "10ms" }),
            json!({ "kind": "dip", "for": "10ms", "open": true }),
            json!({ "kind": "surge", "level": "1kV", "ohms": "12Ω" }),
            json!({ "kind": "burst", "level": "1kV", "every": "200us", "pulses": 5 }),
            json!({ "kind": "burst", "level": "1kV", "coupling": "1nF" }),
            json!({ "kind": "esd", "level": "4kV", "time": "5us" }),
        ] {
            assert!(with(right.clone()), "{right}");
        }
        for wrong in [
            json!({ "kind": "dip" }),
            json!({ "kind": "flash", "level": "1kV" }),
            json!({ "level": "1kV" }),
            json!({ "kind": "esd", "level": "4kV", "for": "1ms" }),
            json!({ "kind": "dip", "for": "1ms", "level": "4kV" }),
        ] {
            assert!(!with(wrong.clone()), "{wrong}");
        }
    }

    #[test]
    fn what_an_event_cannot_be_is_said() {
        let read = |event: Value| {
            let args: EventArgs = serde_json::from_value(event).unwrap();
            args.read().map(|(what, _)| what)
        };
        for (event, wanted) in [
            (json!({ "kind": "esd", "level": 4 }), "such as 4kV"),
            (
                json!({ "kind": "surge", "level": "1kV", "ohms": 5 }),
                "2 between",
            ),
            (json!({ "kind": "dip", "for": "1us" }), "10 us or longer"),
            (
                json!({ "kind": "dip", "for": "1ms", "to": "5V", "open": true }),
                "has no voltage in `to`",
            ),
            (
                json!({ "kind": "esd", "level": "4kV", "time": "50ns" }),
                "time is 200 ns or longer",
            ),
            (
                json!({ "kind": "burst", "level": "1kV", "pulses": 0 }),
                "1 to 100",
            ),
            (
                json!({ "kind": "burst", "level": "1kV", "coupling": "100uF" }),
                "100pF to 1nF",
            ),
        ] {
            let err = format!("{:#}", read(event).unwrap_err());
            assert!(err.contains(wanted), "{err}");
        }
        let esd = json!({ "kind": "esd", "level": "4kV", "time": "5us", "for": "1ms" });
        let err = serde_json::from_value::<EventArgs>(esd).unwrap_err();
        assert!(err.to_string().contains("unknown field `for`"), "{err}");
        let surge = read(json!({ "kind": "surge", "level": "1kV" })).unwrap();
        assert_eq!(told(&surge), "1 kV between the lines");
        assert_eq!(told(&surge.turned().unwrap()), "-1 kV between the lines");
        let dip = read(json!({ "kind": "dip", "for": "2ms" })).unwrap();
        assert_eq!(told(&dip), "to 0 V for 2 ms");
        let dip = read(json!({ "kind": "dip", "for": "2ms", "open": true })).unwrap();
        assert_eq!(told(&dip), "open for 2 ms");
        let burst = read(json!({ "kind": "burst", "level": "1kV", "coupling": "1nF" })).unwrap();
        assert_eq!(told(&burst), "1 kV 75 pulses through 1 nF");
        let on_a_signal = |what| coupling_note(what, &SupplyArgs::default());
        assert_eq!(on_a_signal(&burst), None);
        let burst = read(json!({ "kind": "burst", "level": "1kV" })).unwrap();
        assert!(on_a_signal(&burst).unwrap().contains("through 100 pF"));
    }

    #[test]
    fn a_name_that_nobody_has_is_known_before_the_simulation() {
        let mut spec = PortImmunity.scaffold("board.kicad_pro");
        spec["schematic"] = json!({});
        spec["expect"]["reset"]["events"] = json!(["dipp"]);
        let spec: Spec = serde_json::from_value(spec).unwrap();
        assert_eq!(
            spec.wrong_events(),
            ["expect reset: no event 'dipp'; did you mean 'dip'?"]
        );
        let pin = |own: &str| {
            let (reference, number) = own.split_once('.').unwrap();
            Pin {
                reference: reference.into(),
                number: number.into(),
                name: String::new(),
            }
        };
        let graph = NetGraph {
            nets: vec![copper_net("VBUS", vec![pin("J1.1"), pin("J1.3")], vec![])],
            ..NetGraph::default()
        };
        let wrong = spec.unknown_pins(&graph);
        assert_eq!(wrong.len(), 1, "{wrong:?}");
        assert!(wrong[0].starts_with("port: J1: no pin '2'"), "{wrong:?}");
        let wrong = spec.unknown_names(&graph);
        assert_eq!(wrong.len(), 1, "{wrong:?}");
        assert!(
            wrong[0].starts_with("port: J1.1 is on VBUS: no net 'VBUS'"),
            "{wrong:?}"
        );
    }

    #[test]
    fn an_event_that_cannot_be_or_has_no_limit_is_known_before_the_simulation() {
        let mut spec = PortImmunity.scaffold("board.kicad_pro");
        spec["events"]["esd"]["level"] = "4".into();
        spec["expect"]["input"]["events"] = json!(["esd", "surge"]);
        let spec: Spec = serde_json::from_value(spec).unwrap();
        let wrong = spec.wrong_events();
        assert_eq!(wrong.len(), 2, "{wrong:?}");
        assert_eq!(wrong[0], "events burst: no limit in expect is for it");
        assert!(
            wrong[1].starts_with("events esd: level is the voltage"),
            "{wrong:?}"
        );
    }

    #[test]
    fn every_event_says_what_the_circuit_does_not_know() {
        let mut spec = PortImmunity.scaffold("board.kicad_pro");
        spec["schematic"] = json!({});
        spec["parts"]["buffer"] =
            json!({ "kind": "capacitor", "nets": ["VIN", "GND"], "value": "1uF" });
        let spec: Spec = serde_json::from_value(spec).unwrap();
        let pin = |number: &str| Pin {
            reference: "J1".into(),
            number: number.into(),
            name: String::new(),
        };
        let graph = NetGraph {
            nets: vec![
                copper_net("VIN", vec![pin("1")], vec![]),
                copper_net("GND", vec![pin("2")], vec![]),
            ],
            ..NetGraph::default()
        };
        let events = spec.events(&graph).unwrap();
        assert_eq!(events.len(), 4);
        for event in &events {
            assert_eq!(event.notes, ["not simulated: no ESR: buffer"]);
        }
    }

    #[test]
    fn a_limit_may_be_about_the_generator() {
        let mut spec = PortImmunity.scaffold("board.kicad_pro");
        spec["schematic"] = json!({});
        spec["port"]["pin"] = "J1.7".into();
        spec["expect"] = json!({
            "inrush": { "signal": "I(event feed)", "max": "10A" },
            "clamp": { "energy": "clmp", "max": "1J" }
        });
        let spec: Spec = serde_json::from_value(spec).unwrap();
        let wrong = spec.unknown_names(&NetGraph::default());
        assert_eq!(wrong.len(), 1, "{wrong:?}");
        assert!(wrong[0].starts_with("expect clamp: no part 'clmp'; did you mean 'clamp'"));
    }
}

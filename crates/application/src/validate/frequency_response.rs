//! An impedance or a gain of a piece of the circuit over frequency, against
//! limits.

use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use pcbcraft_domain::chart::{self, Chart, Level, Panel, Scale};
use pcbcraft_domain::circuit::{Points, Response, Sample, Sweep, Unit};
use pcbcraft_domain::net::NetGraph;
use pcbcraft_domain::spectrum::Harmonics;
use serde::Deserialize;
use serde_json::{json, Value};

use super::cases::{judge, Case, Judged};
use super::limits::{limit_schema, Bound, Limits, Reading};
use super::scheduler::TestContext;
use super::validator::{spec_schema, Job, ValidatorInterface};
use crate::circuit::arguments::amount;
use crate::circuit::spec::{with_circuit, CircuitSpec, Named};
use crate::circuit::{decibels, Circuit, Question, SweepArgs, TEST_LIMIT};
use crate::ports::CircuitSimulator;
use crate::product::{harmonics_note, Product};

pub struct FrequencyResponse;

/// In each decade. The peak of a filter that nothing damps is narrow.
const POINTS: u32 = 200;

/// Between the two points beside the highest or the lowest one. A resonance with a
/// quality of 150 is 6 dB higher than the points of a decade show.
const CLOSE_POINTS: u32 = 101;

#[derive(Debug, Deserialize)]
struct Spec {
    #[serde(flatten)]
    circuit: CircuitSpec,
    points: Option<u32>,
    expect: BTreeMap<String, Expected>,
}

/// The schema lets either `impedance` or `gain` through.
#[derive(Debug, Clone, Deserialize)]
struct Expected {
    /// A net against the ground, or two nets.
    impedance: Option<Nets>,
    /// The net that a source is looked for at.
    gain: Option<String>,
    source: Option<String>,
    /// Parts whose effect is asked for: the answer is compared with that of the
    /// circuit without them.
    #[serde(default)]
    without: Vec<String>,
    /// A name of `product.frequencies` or a frequency.
    harmonics_of: Option<Value>,
    from: Value,
    to: Value,
    #[serde(flatten)]
    limits: Limits,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum Nets {
    One(String),
    Two([String; 2]),
}

impl ValidatorInterface for FrequencyResponse {
    fn type_name(&self) -> &'static str {
        "FrequencyResponse"
    }

    fn scaffold(&self, project: &str) -> Value {
        json!({
            "project": project,
            "schematic": { "C1": { "keeps": 0.5, "esr": "5mΩ" }, "L1": { "resistance": "40mΩ" } },
            "parts": {
                "noise": { "kind": "voltage", "nets": ["switching", "GND"], "value": 0 },
                "inside": { "kind": "resistor", "nets": ["switching", "VIN"], "value": "1Ω" },
                "outside": { "kind": "resistor", "nets": ["VBUS", "GND"], "value": "50Ω" }
            },
            "expect": {
                "filter": {
                    "gain": "VBUS", "source": "noise", "without": ["L1", "C1"],
                    "from": "150kHz", "to": "30MHz", "max": "0dB"
                },
                "supply": { "impedance": "VIN", "from": "1kHz", "to": "1MHz", "max": "1Ω" }
            }
        })
    }

    fn schema(&self) -> Value {
        let amount = json!({ "type": ["string", "number"] });
        let name = json!({ "type": "string", "minLength": 1 });
        let has = |key: &str| json!({ "required": [key] });
        let limits = |unit| json!({ "min": limit_schema(&[unit]), "max": limit_schema(&[unit]) });
        spec_schema(
            with_circuit(json!({
                "points": { "type": "integer", "minimum": 1, "maximum": 1000 },
                "expect": {
                    "type": "object",
                    "minProperties": 1,
                    // A line is skipped by its first word.
                    "propertyNames": { "pattern": "^\\S+$" },
                    "additionalProperties": {
                        "type": "object",
                        "additionalProperties": false,
                        "required": ["from", "to"],
                        "oneOf": [has("impedance"), has("gain")],
                        "anyOf": [has("min"), has("max")],
                        "dependentRequired": { "gain": ["source"], "source": ["gain"] },
                        // What a ratio has is decibels.
                        "if": { "anyOf": [has("gain"), has("without")] },
                        "then": { "properties": limits(Unit::Decibel) },
                        "else": { "properties": limits(Unit::Ohm) },
                        "properties": {
                            "impedance": {
                                "oneOf": [
                                    name,
                                    { "type": "array", "items": name, "minItems": 2, "maxItems": 2 }
                                ]
                            },
                            "gain": name,
                            "source": name,
                            "without": { "type": "array", "items": name, "minItems": 1 },
                            "harmonics_of": amount,
                            "from": amount,
                            "to": amount,
                            "min": {},
                            "max": {}
                        }
                    }
                }
            })),
            &["project", "expect"],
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
        let mut wrong = spec.unknown_frequencies(ctx.product);
        if let Ok(graph) = ctx.graph.load(Path::new(&spec.circuit.project)) {
            wrong.extend(spec.unknown_names(&graph));
        }
        wrong
    }

    fn run(&self, _: &str, spec: &Value, ctx: &TestContext<'_>) -> Result<Vec<Job>> {
        let mut spec: Spec =
            serde_json::from_value(spec.clone()).context("spec FrequencyResponse")?;
        spec.circuit.measure(ctx.boards)?;
        let graph = ctx.graph.load(Path::new(&spec.circuit.project))?;
        let corners = Arc::new(spec.circuit.corners(&graph)?);
        let points = spec.points.unwrap_or(POINTS);
        let notes = spec.circuit.notes(&corners[0].circuit);
        let jobs = spec.expect.into_iter().map(|(name, expected)| {
            let corners = Arc::clone(&corners);
            let notes = notes.clone();
            Job {
                label: name.clone(),
                subtest: true,
                run: Box::new(move |ctx| {
                    let cases = corners.iter().map(|own| Case::corner(&own.name));
                    let cases: Vec<Case> = cases.collect();
                    let lines = cases.iter().zip(corners.iter()).map(|(case, own)| {
                        let (circuit, product) = (&own.circuit, ctx.product);
                        let own = expected.bounds(&name, circuit, points, product, ctx.simulator);
                        Ok((case, own?))
                    });
                    let lines: Result<Vec<_>> = lines.collect();
                    let Judged { mut line, shown } = judge(lines.with_context(|| name)?);
                    let circuit = &corners[shown].circuit;
                    line.notes
                        .extend(circuit.bias_notes(ctx.simulator, TEST_LIMIT)?);
                    line.notes.extend(notes);
                    Ok(line)
                }),
            }
        });
        Ok(jobs.collect())
    }
}

impl Spec {
    fn unknown_names(&self, graph: &NetGraph) -> Vec<String> {
        let mut named = Named::default();
        for (name, expected) in &self.expect {
            let place = |own: &String| (format!("expect {name}"), own.clone());
            named
                .nets
                .extend(match (&expected.impedance, &expected.gain) {
                    (Some(Nets::Two(nets)), _) => nets.iter().map(place).collect(),
                    (Some(Nets::One(net)), _) | (None, Some(net)) => vec![place(net)],
                    (None, None) => Vec::new(),
                });
            let parts = expected.source.iter().chain(&expected.without);
            named.parts.extend(parts.map(place));
        }
        self.circuit.unknown_names(graph, &named)
    }

    fn unknown_frequencies(&self, product: &Product) -> Vec<String> {
        let wrong = self.expect.iter().filter_map(|(name, expected)| {
            let error = product.harmonics_of(expected.harmonics_of.as_ref()).err()?;
            Some(format!("expect {name}: {error:#}"))
        });
        wrong.collect()
    }
}

impl Expected {
    /// A line for each limit.
    fn bounds(
        &self,
        name: &str,
        circuit: &Circuit,
        points: u32,
        product: &Product,
        simulator: &dyn CircuitSimulator,
    ) -> Result<Vec<Bound>> {
        let sweep = SweepArgs::new(self.from.clone(), self.to.clone(), points).sweep()?;
        let other = match self.without.is_empty() {
            true => None,
            false => Some(circuit.without(&self.without).context("without")?),
        };
        let ask = |sweep: Sweep| -> Result<Response> {
            let ask = |own: &Circuit| own.response(simulator, self.question()?, sweep, TEST_LIMIT);
            let response = ask(circuit)?;
            Ok(match &other {
                Some(other) => response.compared_with(&ask(other)?)?,
                None => response,
            })
        };
        let of = product.harmonics_of(self.harmonics_of.as_ref())?;
        let places = of.map(|own| own.harmonics(sweep.from, sweep.to));
        let places = places.transpose().context("harmonics_of")?;
        let (response, harmonics) = self.answers(sweep, places.as_deref(), &ask)?;
        let judged = harmonics.as_ref().unwrap_or(&response);
        let ends = judged.smallest().zip(judged.largest());
        let (smallest, largest) = ends.context("the simulator gave no points")?;
        let extremes = [smallest, largest].map(|own| Reading {
            value: self.value(own.size),
            at: Some((own.hertz, Unit::Hertz)),
        });
        let (short, sentence) = self.what();
        let name = format!("{name} {short}");
        let mut bounds = (self.limits).bounds(&name, &sentence, self.unit(), extremes)?;
        let note = self.harmonics_of.as_ref().zip(of);
        let note = note.map(|(value, of)| harmonics_note(value, &of));
        for Bound { line, .. } in &mut bounds {
            let chart = self.chart(&line.name, &short, &response, harmonics.as_ref())?;
            line.charts.extend(chart);
            line.notes.extend(note.clone());
        }
        Ok(bounds)
    }

    /// The whole answer, and the part of it that counts when only harmonics do.
    fn answers(
        &self,
        sweep: Sweep,
        places: Option<&[Harmonics]>,
        ask: &dyn Fn(Sweep) -> Result<Response>,
    ) -> Result<(Response, Option<Response>)> {
        let mut response = ask(sweep)?;
        if let Some([first, .., last] | [first @ last]) = places {
            if first.is_exact() && last.is_exact() {
                let count = last.numbers[1] - first.numbers[0] + 1;
                let harmonics = ask(Sweep {
                    from: first.from,
                    to: last.to,
                    points: Points::Even(count),
                })?;
                return Ok((response, Some(harmonics)));
            }
        }
        let ranges: Option<Vec<[f64; 2]>> =
            places.map(|own| own.iter().map(|own| [own.from, own.to]).collect());
        let part = |whole: &Response| ranges.as_ref().map(|own| whole.within(own));
        // The top of a resonance is between two points, and so is the bottom.
        type End = fn(&Response) -> Option<Sample>;
        let ends: [(bool, End); 2] = [
            (self.limits.max.is_some(), Response::largest),
            (self.limits.min.is_some(), Response::smallest),
        ];
        for (_, end) in ends.into_iter().filter(|(is_limited, _)| *is_limited) {
            let Some(own) = end(part(&response).as_ref().unwrap_or(&response)) else {
                continue;
            };
            let [mut from, mut to] = response.around(own.hertz);
            let range = ranges.iter().flatten();
            let mut range = range.filter(|[from, to]| (*from..=*to).contains(&own.hertz));
            if let Some(range) = range.next() {
                (from, to) = (from.max(range[0]), to.min(range[1]));
            }
            if from < to {
                let points = Points::Even(CLOSE_POINTS);
                response = response.with(&ask(Sweep { from, to, points })?);
            }
        }
        let harmonics = part(&response);
        Ok((response, harmonics))
    }

    fn is_ratio(&self) -> bool {
        self.gain.is_some() || !self.without.is_empty()
    }

    fn unit(&self) -> Unit {
        match self.is_ratio() {
            true => Unit::Decibel,
            false => Unit::Ohm,
        }
    }

    fn value(&self, size: f64) -> f64 {
        match self.is_ratio() {
            true => decibels(size),
            false => size,
        }
    }

    /// The whole answer, and the harmonics on it when only they are judged.
    fn chart(
        &self,
        title: &str,
        what: &str,
        response: &Response,
        harmonics: Option<&Response>,
    ) -> Result<Option<Chart>> {
        let line = |name: String, own: &Response| {
            let points = own.samples().iter();
            let points = points.map(|own| (own.hertz, self.value(own.size)));
            chart::Line {
                name,
                points: points.collect(),
            }
        };
        let mut lines = vec![line(what.into(), response)];
        // One harmonic alone is no line.
        let harmonics = harmonics.filter(|own| own.samples().len() > 1);
        lines.extend(harmonics.map(|own| line("at the harmonics, which count".into(), own)));
        let unit = self.unit();
        let limits = [
            ("at least", &self.limits.min),
            ("at most", &self.limits.max),
        ];
        let levels = limits.into_iter().filter_map(|(name, limit)| {
            let limit = amount(limit.as_ref()?, unit);
            Some(limit.map(|own| Level::flat(name, own)))
        });
        let panel = Panel {
            name: if self.is_ratio() { "Gain" } else { "Impedance" }.into(),
            unit: unit.symbol().into(),
            scale: match self.is_ratio() {
                true => Scale::Linear,
                false => Scale::Logarithmic,
            },
            lines,
            levels: levels.collect::<Result<_>>()?,
        };
        Ok(Chart::over_frequency(Some(title.into()), vec![panel]).drawable())
    }

    fn question(&self) -> Result<Question<'_>> {
        Ok(match (&self.impedance, &self.gain, &self.source) {
            (Some(Nets::One(net)), ..) => Question::Impedance { net, against: None },
            (Some(Nets::Two([net, against])), ..) => Question::Impedance {
                net,
                against: Some(against),
            },
            (None, Some(net), Some(source)) => Question::Gain { source, net },
            _ => anyhow::bail!("a limit is about an impedance, or a gain with its source"),
        })
    }

    /// What is measured: for the name of a line, and for a sentence.
    fn what(&self) -> (String, String) {
        let (mut short, mut sentence) = match (&self.impedance, &self.gain, &self.source) {
            (Some(nets), ..) => {
                let nets = match nets {
                    Nets::One(net) => net.clone(),
                    Nets::Two([net, against]) => format!("{net} to {against}"),
                };
                (nets.clone(), format!("the impedance of {nets}"))
            }
            (None, net, source) => {
                let [net, source] = [net, source].map(|own| own.as_deref().unwrap_or_default());
                let gain = format!("{source} at {net}");
                (gain.clone(), gain)
            }
        };
        if !self.without.is_empty() {
            sentence = format!(
                "{sentence}, compared with the circuit without {},",
                self.without.join(", ")
            );
            short = format!("{short} compared");
        }
        (short, sentence)
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use pcbcraft_domain::circuit::RawPlot;

    use super::super::validator::{compiled, Line};
    use super::*;
    use crate::ports::TestStatus;

    /// The voltage of a net over frequency, and always 1 when nothing but wire is in
    /// the way.
    struct Shape(fn(f64) -> f64);
    impl CircuitSimulator for Shape {
        fn run(&self, netlist: &str, _: Duration) -> Result<RawPlot> {
            let is_wire = netlist.contains(" 1e-3\n");
            let asked = netlist.lines().find_map(|own| own.strip_prefix(".ac "));
            let asked: Vec<&str> = asked.unwrap().split(' ').collect();
            let number = |index: usize| asked[index].parse::<f64>().unwrap();
            let (count, from, to) = (number(1), number(2), number(3));
            let hertz: Vec<f64> = match asked[0] {
                "dec" => {
                    let last = ((to / from).log10() * count).round() as i32;
                    let own = (0..=last).map(|own| from * 10f64.powf(f64::from(own) / count));
                    own.collect()
                }
                _ => {
                    let step = (to - from) / (count - 1.0).max(1.0);
                    let own = (0..count as i32).map(|own| from + step * f64::from(own));
                    own.collect()
                }
            };
            let sizes = hertz
                .iter()
                .map(|own| if is_wire { 1.0 } else { self.0(*own) });
            let sizes: Vec<f64> = sizes.collect();
            let nets = (1..=3).map(|net| format!("v(n{net})"));
            Ok(RawPlot {
                names: std::iter::once("frequency".to_string())
                    .chain(nets)
                    .collect(),
                imaginary: vec![vec![0.0; hertz.len()]; 4],
                real: std::iter::once(hertz)
                    .chain((0..3).map(|_| sizes.clone()))
                    .collect(),
                ..RawPlot::default()
            })
        }
    }

    /// 1, 10, and 2 at 1, 10, and 100 kHz, straight on logarithmic scales.
    fn peak(hertz: f64) -> f64 {
        match hertz <= 1e4 {
            true => hertz / 1e3,
            false => 10.0 * (1e4 / hertz).powf(5f64.log10()),
        }
    }

    /// 1 at low frequencies, and 100 at the resonance.
    fn resonance(hertz: f64) -> f64 {
        const QUALITY: f64 = 100.0;
        let own = hertz / 33.33e3;
        1.0 / (1.0 - own * own).hypot(own / QUALITY)
    }

    fn lines(expect: Value, product: &Product) -> Result<Vec<Line>> {
        lines_of(expect, product, Shape(peak))
    }

    fn lines_of(expect: Value, product: &Product, simulator: Shape) -> Result<Vec<Line>> {
        let spec = json!({
            "project": "board.kicad_pro",
            "parts": {
                "noise": { "kind": "voltage", "nets": ["IN", "GND"], "value": 0 },
                "coil": { "kind": "inductor", "nets": ["IN", "OUT"], "value": "2.2uH", "resistance": "50mΩ" },
                "shunt": { "kind": "capacitor", "nets": ["OUT", "GND"], "value": "100nF", "esr": 0 }
            },
            "expect": expect
        });
        let spec: Spec = serde_json::from_value(spec)?;
        let circuit = spec.circuit.circuit(&NetGraph::default())?;
        let expect = spec.expect.iter();
        expect
            .map(|(name, own)| {
                let bounds = own.bounds(name, &circuit, POINTS, product, &simulator)?;
                Ok(judge(vec![(&Case::corner(""), bounds)]).line)
            })
            .collect()
    }

    #[test]
    fn a_peak_is_found_and_named_with_its_frequency() {
        let own = lines(
            json!({
                "a": { "impedance": "OUT", "from": "1kHz", "to": "100kHz", "max": "5Ω", "min": "0.5Ω" },
                "b": { "gain": "OUT", "source": "noise", "from": "1kHz", "to": "100kHz", "max": "25dB" },
                "c": {
                    "gain": "OUT", "source": "noise", "without": ["coil", "shunt"],
                    "from": "1kHz", "to": "100kHz", "max": "0dB"
                }
            }),
            &Product::default(),
        );
        let own = own.unwrap();
        let names: Vec<_> = own.iter().map(|line| (&*line.name, line.status)).collect();
        assert_eq!(
            names,
            [
                ("a OUT 1 Ω to 10 Ω", TestStatus::Failed),
                ("b noise at OUT 0 dB to 20 dB", TestStatus::Passed),
                ("c noise at OUT compared 0 dB to 20 dB", TestStatus::Failed),
            ]
        );
        assert_eq!(
            own[0].texts(),
            ["the impedance of OUT is 10 Ω at 10 kHz, above 5 Ω"]
        );
        assert_eq!(
            own[2].texts(),
            ["noise at OUT, compared with the circuit without coil, shunt, is 20 dB at 10 kHz, above 0 dB"]
        );
    }

    #[test]
    fn only_the_harmonics_of_a_converter_count() {
        let frequencies = [("U3".to_string(), 5e4.into())].into();
        let product = Product {
            frequencies,
            ..Product::default()
        };
        let expect = |of: &str| {
            json!({ "a": {
                "gain": "OUT", "source": "noise", "harmonics_of": of,
                "from": "1kHz", "to": "100kHz", "max": "12dB"
            } })
        };
        // The peak at 10 kHz is none of them, and at 50 kHz there are 10 dB.
        let own = lines(expect("U3"), &product).unwrap();
        assert_eq!(own[0].status, TestStatus::Passed, "{own:?}");
        assert!(own[0].name.contains("6.02 dB to "), "{own:?}");
        // The peak is on the chart, and so is what counts.
        let panel = &own[0].charts[0].panels[0];
        let highest = panel.lines.iter().map(|line| {
            let points = line.points.iter().map(|point| point.1);
            points.fold(f64::MIN, f64::max)
        });
        let highest: Vec<f64> = highest.collect();
        assert!(highest[0] == 20.0 && highest[1] < 12.0, "{highest:?}");
        assert_eq!(panel.levels, [Level::flat("at most", 12.0)]);
        let own = lines(expect("10kHz"), &product).unwrap();
        assert_eq!(own[0].status, TestStatus::Failed, "{own:?}");
        for (of, wanted) in [("U4", "product.frequencies"), ("1MHz", "no harmonic")] {
            let err = format!("{:#}", lines(expect(of), &product).unwrap_err());
            assert!(err.contains(wanted), "{err}");
        }
    }

    #[test]
    fn the_top_of_a_narrow_resonance_is_found() {
        let expect = json!({ "a": {
            "gain": "OUT", "source": "noise", "from": "1kHz", "to": "100kHz", "max": "39dB"
        } });
        let own = lines_of(expect, &Product::default(), Shape(resonance)).unwrap();
        // The points of a decade only come to 38.3 dB.
        assert_eq!(own[0].status, TestStatus::Failed, "{own:?}");
        assert!(own[0].name.ends_with(" to 40 dB"), "{own:?}");
        let points = &own[0].charts[0].panels[0].lines[0].points;
        let highest = points.iter().map(|own| own.1).fold(f64::MIN, f64::max);
        assert!((highest - 40.0).abs() < 0.01, "{highest}");
    }

    #[test]
    fn a_converter_that_is_off_meets_a_resonance() {
        let line = |of: &str| {
            let expect = json!({ "a": {
                "gain": "OUT", "source": "noise", "harmonics_of": of,
                "from": "10kHz", "to": "100kHz", "max": "20dB"
            } });
            let own = lines_of(expect, &Product::default(), Shape(resonance)).unwrap();
            own.into_iter().next().unwrap()
        };
        let exact = line("30kHz");
        assert_eq!(exact.status, TestStatus::Passed, "{exact:?}");
        assert!(exact.notes[0].contains("each at exactly"), "{exact:?}");
        // 30 kHz and 12 % are 33.6 kHz.
        let wide = line("30kHz ±12%");
        assert_eq!(wide.status, TestStatus::Failed, "{wide:?}");
        assert!(wide.name.ends_with(" to 40 dB"), "{wide:?}");
        let note = "only the harmonics of 30 kHz ±12 % were looked at";
        assert_eq!(wide.notes[0], note);
        // It comes near, and is judged up to there and no farther.
        let near = line("30kHz ±5%");
        assert_eq!(near.status, TestStatus::Passed, "{near:?}");
    }

    #[test]
    fn the_schema_wants_one_question_and_its_unit() {
        let schema = compiled(&FrequencyResponse.schema()).unwrap();
        let with = |more: Value| {
            let mut spec = FrequencyResponse.scaffold("board.kicad_pro");
            let mut own = json!({ "from": "1kHz", "to": "1MHz" });
            own.as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            spec["expect"] = json!({ "a": own });
            schema.is_valid(&spec)
        };
        for right in [
            json!({ "impedance": "VIN", "max": "1Ω" }),
            json!({ "impedance": ["VIN", "OUT"], "min": "50 mohm" }),
            json!({ "impedance": "VIN", "without": ["C1"], "max": "-6dB" }),
            json!({ "gain": "VIN", "source": "noise", "max": "-20dB", "harmonics_of": "U3" }),
        ] {
            assert!(with(right.clone()), "{right}");
        }
        for wrong in [
            json!({ "impedance": "VIN" }),
            json!({ "impedance": "VIN", "max": "1V" }),
            json!({ "impedance": "VIN", "max": "3dB" }),
            json!({ "impedance": "VIN", "gain": "VIN", "source": "noise", "max": "3dB" }),
            json!({ "gain": "VIN", "max": "3dB" }),
            json!({ "impedance": "VIN", "source": "noise", "max": "3Ω" }),
            json!({ "gain": "VIN", "source": "noise", "max": "3Ω" }),
        ] {
            assert!(!with(wrong.clone()), "{wrong}");
        }
    }

    #[test]
    fn a_part_that_nobody_has_is_known_before_the_simulation() {
        let mut spec = FrequencyResponse.scaffold("board.kicad_pro");
        spec["schematic"] = json!({});
        spec["expect"] = json!({ "filter": {
            "gain": "VBUS", "source": "nose", "without": ["outside", "L1"],
            "from": 1, "to": 10, "max": "0dB"
        } });
        let spec: Spec = serde_json::from_value(spec).unwrap();
        let wrong = spec.unknown_names(&NetGraph::default());
        assert_eq!(wrong.len(), 2, "{wrong:?}");
        assert!(wrong[0].starts_with("expect filter: no part 'nose'"));
        assert!(wrong[1].starts_with("expect filter: no part 'L1'"));
    }

    #[test]
    fn a_filter_is_taken_out_of_its_line_and_from_the_ground() {
        let spec = json!({
            "project": "board.kicad_pro",
            "parts": {
                "source": { "kind": "voltage", "nets": ["IN", "GND"], "value": 0 },
                "coil": { "kind": "inductor", "nets": ["IN", "OUT"], "value": "2.2uH" },
                "damping": { "kind": "resistor", "nets": ["OUT", "mid"], "value": "1Ω" },
                "bulk": { "kind": "capacitor", "nets": ["mid", "GND"], "value": "10uF" },
                "load": { "kind": "resistor", "nets": ["OUT", "GND"], "value": "50Ω" }
            }
        });
        let spec: CircuitSpec = serde_json::from_value(spec).unwrap();
        let circuit = spec.circuit(&NetGraph::default()).unwrap();
        let names = ["coil", "damping", "bulk", "load"].map(String::from);
        let parts = circuit.without(&names).unwrap().parts();
        let left: Vec<_> = parts
            .as_array()
            .unwrap()
            .iter()
            .map(|own| {
                (
                    own["name"].as_str().unwrap(),
                    own["value"].as_f64().unwrap(),
                )
            })
            .collect();
        assert_eq!(left, [("coil", 1e-3), ("damping", 1e-3), ("source", 0.0)]);
        let err = circuit.without(&["source".into()]).unwrap_err();
        assert!(err.to_string().contains("only resistors"), "{err}");
        assert!(circuit.without(&["C9".into()]).is_err());
    }
}

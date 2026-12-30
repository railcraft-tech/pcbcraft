//! A trace that somebody measured or calculated, against the limits of a standard.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use anyhow::{ensure, Context, Result};
use pcbcraft_domain::chart::{self, Chart, Course, Panel, Scale};
use pcbcraft_domain::circuit::Unit;
use pcbcraft_domain::spectrum::{
    harmonic_at, read_table, shown_hertz, Band, Columns, Comparison, Curve, Detector, Excess, Gap,
    Level, LevelUnit, LimitLine, Margin, Point, Question, Receiver, Source, Table, Trace, Verdict,
};
use serde::Deserialize;
use serde_json::{json, Value};

use super::limits::{beyond, limit_schema, within};
use super::scheduler::TestContext;
use super::validator::{some, spec_schema, Job, Line, ValidatorInterface};
use crate::circuit::arguments::amount;
use crate::ports::{self, Finding, Held, NoResult, TestStatus, TextFiles};
use crate::product::Product;

pub struct SpectrumLimits;

/// Findings printed for each limit.
const CAP: usize = 10;
/// Harmonics named in one finding.
const NAMED: usize = 8;
/// The input of an analyser.
const OHMS: f64 = 50.0;

#[derive(Debug, Deserialize)]
struct Spec {
    trace: TraceArgs,
    limits: BTreeMap<String, LimitArgs>,
    reserve: Option<Value>,
    from: Option<Value>,
    to: Option<Value>,
    harmonics_of: Option<Value>,
    /// Names of `product.frequencies` that a peak may come from. Without it all.
    frequencies: Option<Vec<String>>,
}

#[derive(Debug, Clone, Deserialize)]
struct TableArgs {
    file: PathBuf,
    frequency: Option<String>,
    column: Option<usize>,
}

#[derive(Debug, Deserialize)]
struct TraceArgs {
    #[serde(flatten)]
    table: TableArgs,
    unit: String,
    #[serde(flatten)]
    receiver: ReceiverArgs,
    impedance: Option<Value>,
    #[serde(default)]
    swept: bool,
    #[serde(default)]
    factors: BTreeMap<String, Factor>,
    /// The unit after the factors, when a probe or an antenna made a voltage of
    /// something else.
    gives: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
struct ReceiverArgs {
    detector: String,
    bandwidth: Value,
}

/// What is added to each level.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Factor {
    Decibels(String),
    Table {
        #[serde(flatten)]
        table: TableArgs,
        #[serde(default)]
        subtract: bool,
    },
}

#[derive(Debug, Clone, Deserialize)]
struct LimitArgs {
    source: String,
    #[serde(flatten)]
    receiver: ReceiverArgs,
    bands: Vec<BandArgs>,
}

#[derive(Debug, Clone, Deserialize)]
struct BandArgs {
    from: Value,
    to: Value,
    limit: Ends,
}

/// The same limit in the whole band, or one at each end.
#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum Ends {
    One(String),
    Two([String; 2]),
}

/// A trace with its factors, in decibels above a millionth of its unit.
struct Measured {
    trace: Trace,
    unit: LevelUnit,
    ohms: f64,
    notes: Vec<String>,
}

/// What is asked of each limit of a file.
struct Asked {
    reserve: f64,
    range: [Option<f64>; 2],
    harmonics_of: Option<f64>,
    /// As it stands in the file, for a person.
    harmonics_name: String,
    sources: Vec<Source>,
}

impl ValidatorInterface for SpectrumLimits {
    fn type_name(&self) -> &'static str {
        "SpectrumLimits"
    }

    fn scaffold(&self, project: &str) -> Value {
        json!({
            "project": project,
            "trace": {
                "file": "traces/line.csv",
                "unit": "dBµV",
                "detector": "peak",
                "bandwidth": "9kHz"
            },
            "limits": {
                "own": {
                    "source": "where the numbers are from: the standard, its edition, and the table",
                    "detector": "quasi-peak",
                    "bandwidth": "9kHz",
                    "bands": [
                        { "from": "150kHz", "to": "1MHz", "limit": ["60dBµV", "50dBµV"] },
                        { "from": "1MHz", "to": "30MHz", "limit": "50dBµV" }
                    ]
                }
            },
            "reserve": "6dB"
        })
    }

    fn schema(&self) -> Value {
        let text = json!({ "type": "string", "pattern": "\\S" });
        let hertz = limit_schema(&[Unit::Hertz]);
        let decibels = limit_schema(&[Unit::Decibel]);
        let level = limit_schema(&LevelUnit::UNITS);
        let detector = json!({ "enum": Detector::ALL.map(Detector::name) });
        let plain = LevelUnit::NAMES.into_iter().map(String::from);
        let with_sign = LevelUnit::NAMES.into_iter().filter(|own| own.contains('u'));
        let with_sign = with_sign.map(|own| own.replace('u', "µ"));
        let unit = json!({ "enum": plain.chain(with_sign).collect::<Vec<_>>() });
        let table = |more: Value| {
            let mut properties = json!({
                "file": text,
                "frequency": { "enum": ["Hz", "kHz", "MHz", "GHz"] },
                "column": { "type": "integer", "minimum": 2 }
            });
            if let (Some(all), Value::Object(more)) = (properties.as_object_mut(), more) {
                all.extend(more);
            }
            properties
        };
        let named = |inner: Value| {
            json!({
                "type": "object",
                "minProperties": 1,
                // A line is skipped by its first word.
                "propertyNames": { "pattern": "^\\S+$" },
                "additionalProperties": inner
            })
        };
        let factor = json!({
            "oneOf": [
                decibels,
                spec_schema(table(json!({ "subtract": { "type": "boolean" } })), &["file"])
            ]
        });
        let mut trace = spec_schema(
            table(json!({
                "unit": unit,
                "detector": detector,
                "bandwidth": hertz,
                "impedance": { "type": ["string", "number"] },
                "swept": { "type": "boolean" },
                "factors": named(factor),
                "gives": unit
            })),
            &["file", "unit", "detector", "bandwidth"],
        );
        // What a probe or an antenna gives is known only by its factor.
        trace["dependentRequired"] = json!({ "gives": ["factors"] });
        let band = spec_schema(
            json!({
                "from": hertz,
                "to": hertz,
                "limit": {
                    "oneOf": [
                        level,
                        { "type": "array", "items": level, "minItems": 2, "maxItems": 2 }
                    ]
                }
            }),
            &["from", "to", "limit"],
        );
        let limit = spec_schema(
            json!({
                "source": text,
                "detector": detector,
                "bandwidth": hertz,
                "bands": { "type": "array", "items": band, "minItems": 1 }
            }),
            &["source", "detector", "bandwidth", "bands"],
        );
        spec_schema(
            json!({
                "project": text,
                "trace": trace,
                "limits": named(limit),
                "reserve": decibels,
                "from": hertz,
                "to": hertz,
                "harmonics_of": { "type": ["string", "number"] },
                "frequencies": { "type": "array", "items": text }
            }),
            &["trace", "limits"],
        )
    }

    fn unknown_names(&self, spec: &Value, ctx: &TestContext<'_>) -> Vec<String> {
        let Ok(spec) = serde_json::from_value::<Spec>(spec.clone()) else {
            return Vec::new();
        };
        spec.unknown_frequencies(ctx.product)
    }

    fn run(&self, _: &str, spec: &Value, ctx: &TestContext<'_>) -> Result<Vec<Job>> {
        let spec: Spec = serde_json::from_value(spec.clone()).context("spec SpectrumLimits")?;
        let asked = Rc::new(spec.asked(ctx.product)?);
        let measured = Rc::new(spec.trace.measured(ctx.files).context("trace")?);
        let jobs = spec.limits.into_iter().map(|(name, limit)| {
            let (asked, measured) = (Rc::clone(&asked), Rc::clone(&measured));
            Job {
                label: name.clone(),
                subtest: true,
                run: Box::new(move |_| limit.line(&name, &measured, &asked).with_context(|| name)),
            }
        });
        Ok(jobs.collect())
    }
}

impl Spec {
    fn unknown_frequencies(&self, product: &Product) -> Vec<String> {
        let harmonics = product.harmonics_of(self.harmonics_of.as_ref()).err();
        let harmonics = harmonics.map(|err| format!("{err:#}"));
        let named = self.frequencies.iter().flatten();
        let named = named.filter(|own| !product.frequencies.contains_key(*own));
        let named = named.map(|own| {
            let wrong = product.unknown_frequency(own);
            format!("frequencies: {wrong}; they are under product.frequencies in pcbcraft.yaml")
        });
        harmonics.into_iter().chain(named).collect()
    }

    fn asked(&self, product: &Product) -> Result<Asked> {
        let read = |value: &Option<Value>, unit, key: &'static str| {
            let value = value.as_ref().map(|own| amount(own, unit));
            value.transpose().context(key)
        };
        let sources = product.frequencies.iter().filter(|(name, _)| {
            let wanted = self.frequencies.as_ref();
            wanted.is_none_or(|wanted| wanted.contains(name))
        });
        Ok(Asked {
            reserve: read(&self.reserve, Unit::Decibel, "reserve")?.unwrap_or(0.0),
            range: [
                read(&self.from, Unit::Hertz, "from")?,
                read(&self.to, Unit::Hertz, "to")?,
            ],
            harmonics_of: product.harmonics_of(self.harmonics_of.as_ref())?,
            harmonics_name: match &self.harmonics_of {
                Some(Value::String(own)) => own.clone(),
                own => own.as_ref().map_or(String::new(), Value::to_string),
            },
            sources: sources
                .map(|(name, hertz)| Source {
                    name: name.clone(),
                    hertz: *hertz,
                })
                .collect(),
        })
    }
}

impl TableArgs {
    fn read(&self, files: &dyn TextFiles) -> Result<Table> {
        let columns = Columns {
            frequency: self.frequency.clone(),
            level: self.column,
        };
        let name = || self.file.display().to_string();
        read_table(&files.read(Path::new(&self.file))?, &columns).with_context(name)
    }
}

impl ReceiverArgs {
    fn read(&self) -> Result<Receiver> {
        let detector = Detector::named(&self.detector).context("detector")?;
        let bandwidth = amount(&self.bandwidth, Unit::Hertz).context("bandwidth")?;
        ensure!(bandwidth > 0.0, "a bandwidth is above 0");
        Ok(Receiver {
            detector,
            bandwidth,
        })
    }
}

impl TraceArgs {
    fn measured(&self, files: &dyn TextFiles) -> Result<Measured> {
        let ohms = self.impedance.as_ref().map(|own| amount(own, Unit::Ohm));
        let ohms = ohms.transpose().context("impedance")?.unwrap_or(OHMS);
        ensure!(ohms > 0.0, "an impedance is above 0");
        let table = self.table.read(files)?;
        let unit = LevelUnit::named(&self.unit)?;
        if let Some(own) = &table.unit {
            ensure!(
                LevelUnit::named(own)? == unit,
                "{} has levels in {}, and the test says {}",
                self.table.file.display(),
                own.replace('u', "µ"),
                self.unit
            );
        }
        let gives = self.gives.as_deref().map(LevelUnit::named).transpose()?;
        let levels = table.points.into_iter().map(|own| {
            let level = unit.to_decibels(own.level, ohms)?;
            Ok(Point { level, ..own })
        });
        let mut points: Vec<Point> = levels.collect::<Result<_>>()?;
        let mut notes = Vec::new();
        for (name, factor) in &self.factors {
            let before = points.len();
            let ends = factor.add_to(&mut points, files);
            let ends = ends.with_context(|| format!("factor {name}"))?;
            if let (Some([from, to]), true) = (ends, points.len() < before) {
                notes.push(format!(
                    "the factor {name} goes from {} to {}, so points outside of it do not count: {}",
                    shown_hertz(from),
                    shown_hertz(to),
                    before - points.len()
                ));
            }
        }
        ensure!(!points.is_empty(), "no point has all factors");
        Ok(Measured {
            trace: Trace::new(points, self.receiver.read()?, self.swept)?,
            unit: gives.unwrap_or(unit),
            ohms,
            notes,
        })
    }
}

impl Factor {
    /// Adds it to each point, and takes away the points for which nobody knows it.
    /// The ends of a table come back.
    fn add_to(&self, points: &mut Vec<Point>, files: &dyn TextFiles) -> Result<Option<[f64; 2]>> {
        match self {
            Self::Decibels(text) => {
                let own = amount(&Value::from(text.as_str()), Unit::Decibel)?;
                points.iter_mut().for_each(|point| point.level += own);
                Ok(None)
            }
            Self::Table { table, subtract } => {
                let curve = Curve::new(table.read(files)?.points)?;
                let sign = if *subtract { -1.0 } else { 1.0 };
                points.retain_mut(|point| {
                    let own = curve.at(point.hertz);
                    point.level += sign * own.unwrap_or(0.0);
                    own.is_some()
                });
                Ok(Some(curve.range()))
            }
        }
    }
}

/// A limit in decibels above a millionth of its unit, as traces are.
struct Limit {
    line: LimitLine,
    receiver: Receiver,
    unit: LevelUnit,
    ohms: f64,
}

impl LimitArgs {
    fn read(&self, ohms: f64) -> Result<Limit> {
        let mut unit = None;
        let bands = self.bands.iter().map(|own| {
            let hertz = |value: &Value| amount(value, Unit::Hertz);
            let ends = match &own.limit {
                Ends::One(own) => [own, own],
                Ends::Two([start, stop]) => [start, stop],
            };
            let [start, stop] = [Level::read(ends[0])?, Level::read(ends[1])?];
            for own in [start, stop] {
                let one = *unit.get_or_insert(own.unit);
                ensure!(one == own.unit, "the limits have different units");
            }
            // Over the logarithm of the level it would be another line.
            ensure!(
                start == stop || start.unit.unit().is_decibel(),
                "a limit that goes up or down has to be in decibels"
            );
            Ok(Band {
                from: hertz(&own.from).context("from")?,
                to: hertz(&own.to).context("to")?,
                start: start.decibels(ohms)?,
                stop: stop.decibels(ohms)?,
            })
        });
        let line = LimitLine::new(bands.collect::<Result<_>>()?)?;
        Ok(Limit {
            line,
            receiver: self.receiver.read()?,
            unit: unit.context("a limit needs a band")?,
            ohms,
        })
    }

    fn line(&self, name: &str, measured: &Measured, asked: &Asked) -> Result<Line> {
        let limit = self.read(measured.ohms)?;
        let kinds = [measured.unit, limit.unit].map(LevelUnit::quantity);
        ensure!(
            kinds[0] == kinds[1],
            "the trace is {} and the limit {}; with the factor of a probe or an antenna, \
             `gives` says what the trace is after it",
            kinds[0].name(),
            kinds[1].name()
        );
        let whole = limit.line.range();
        let range = [
            asked.range[0].unwrap_or(whole[0]).max(whole[0]),
            asked.range[1].unwrap_or(whole[1]).min(whole[1]),
        ];
        let line = limit.line.between(range[0], range[1])?;
        let question = Question {
            wanted: limit.receiver,
            reserve: asked.reserve,
            harmonics_of: asked.harmonics_of,
        };
        let found = Comparison::new(&measured.trace, &line, &question)?;
        let findings = limit.findings(&found, &measured.trace, asked);
        let is_warning = |own: &Finding| own.status == Some(TestStatus::Warning);
        debug_assert_eq!(found.is_below(), findings.iter().all(is_warning));

        let mut notes = vec![
            format!("the limit is from: {}", self.source.trim()),
            "a line that passes is about this trace, and is no proof that the product passes"
                .to_string(),
        ];
        let smallest = found.smallest.map(|own| limit.told(&own));
        notes.extend(smallest.map(|own| format!("the smallest margin: {own}")));
        notes.extend(limit.difference(&measured.trace.receiver));
        if range != whole {
            let [from, to] = range.map(shown_hertz);
            notes.push(format!("only from {from} to {to} was looked at"));
        }
        if asked.harmonics_of.is_some() {
            let own = &asked.harmonics_name;
            notes.push(format!("only the harmonics of {own} were looked at"));
        }
        notes.extend(measured.notes.iter().cloned());
        let closest = found.smallest.filter(|_| found.is_below());
        let short = match &found.smallest {
            Some(own) => {
                let at = shown_hertz(own.point.hertz);
                format!("{name} {} the limit at {at}", distance(own))
            }
            None => name.to_string(),
        };
        let chart = limit.chart(&short, &measured.trace, &line);
        Ok(Line {
            notes,
            held: closest.iter().map(|own| limit.held(own)).collect(),
            charts: chart.into_iter().collect(),
            ..Line::from_findings(&short, findings, CAP)
        })
    }
}

/// `2.3 dB below`.
fn distance(own: &Margin) -> String {
    let size = own.decibels.abs();
    // Less than a tenth is no 0.0.
    let digits = if size > 0.0 && size < 0.05 { 3 } else { 1 };
    let side = if own.decibels < 0.0 { "above" } else { "below" };
    format!("{size:.digits$} dB {side}")
}

fn receiver(own: &Receiver) -> String {
    let bandwidth = shown_hertz(own.bandwidth);
    format!("{} with {bandwidth}", own.detector.name())
}

fn no_result(text: String) -> Finding {
    Finding::new(TestStatus::Failed, text).no_result(NoResult::Error)
}

impl Limit {
    fn shown(&self, decibels: f64) -> String {
        self.unit.shown(decibels, self.ohms)
    }

    /// `58.2 dBµV at 1.5 MHz is 2.2 dB above the limit of 56.0 dBµV`.
    fn told(&self, own: &Margin) -> String {
        let [level, limit] = [own.point.level, own.limit].map(|own| self.shown(own));
        let at = shown_hertz(own.point.hertz);
        format!("{level} at {at} is {} the limit of {limit}", distance(own))
    }

    fn value(&self, decibels: f64) -> f64 {
        self.unit.from_decibels(decibels, self.ohms)
    }

    /// The limit, and the trace from its first frequency to its last.
    fn chart(&self, title: &str, trace: &Trace, line: &LimitLine) -> Option<Chart> {
        let place = |own: &Point| (own.hertz, self.value(own.level));
        let [from, to] = line.range();
        let points = trace.points().iter();
        let points = points.filter(|own| (from..=to).contains(&own.hertz));
        let unit = self.unit.unit();
        let pieces = line.course();
        let pieces = pieces.iter().map(|own| own.iter().map(place).collect());
        let panel = Panel {
            name: "Level".into(),
            unit: unit.symbol().into(),
            scale: match unit.is_decibel() {
                true => Scale::Linear,
                false => Scale::Logarithmic,
            },
            lines: vec![chart::Line {
                name: format!("trace, {}", receiver(&trace.receiver)),
                points: points.map(place).collect(),
            }],
            levels: vec![chart::Level {
                name: format!("limit for {}", self.receiver.detector.name()),
                course: Course::Pieces(pieces.collect()),
            }],
        };
        Chart::over_frequency(Some(title.into()), vec![panel]).drawable()
    }

    /// The level that is closest to the limit, when all of them are below.
    fn held(&self, own: &Margin) -> Held {
        let what = format!("the level at {}", shown_hertz(own.point.hertz));
        let limit = ports::Limit::Max(self.value(own.limit));
        within(&what, self.value(own.point.level), limit, self.unit.unit())
    }

    /// What the difference between the two receivers means for the answer.
    fn difference(&self, own: &Receiver) -> Option<String> {
        if *own == self.receiver {
            return None;
        }
        let bounds = own.bounds(&self.receiver);
        let says = match (bounds.lower, bounds.higher) {
            (Some(_), Some(_)) => "how much that can change is counted",
            (None, _) => {
                "what is below the limit holds, and what is above has to be measured again"
            }
            (_, None) => "it can show what is above the limit, but not that nothing is",
        };
        let [own, wanted] = [own, &self.receiver].map(receiver);
        Some(format!(
            "the trace is {own}, and the limit for {wanted}: {says}"
        ))
    }

    fn findings(&self, found: &Comparison, trace: &Trace, asked: &Asked) -> Vec<Finding> {
        let excesses = found.excesses.iter();
        let mut findings: Vec<Finding> =
            excesses.map(|own| self.excess(own, trace, asked)).collect();
        if found.bounds.higher.is_none() {
            let [own, wanted] = [&trace.receiver, &self.receiver].map(|own| own.detector.name());
            findings.push(no_result(format!(
                "a trace of {own} does not show that anything is below a limit for {wanted}, \
                 which can read more: measure with {wanted} or peak"
            )));
        }
        findings.extend(found.gaps.iter().map(|own| no_result(gap(own, trace))));
        if !found.missing.is_empty() {
            let numbers: Vec<String> = found.missing.iter().map(u32::to_string).collect();
            findings.push(no_result(format!(
                "the trace has no point at these harmonics of {}: {}",
                asked.harmonics_name,
                some(&numbers, NAMED)
            )));
        }
        findings
    }

    fn excess(&self, own: &Excess, trace: &Trace, asked: &Asked) -> Finding {
        let Excess {
            margin, verdict, ..
        } = own;
        let mut text = self.told(margin);
        match verdict {
            Verdict::InReserve => {
                text.push_str(&format!(", less than the reserve of {} dB", asked.reserve));
            }
            Verdict::Open if trace.receiver == self.receiver => {
                text.push_str(
                    ", but the limit has a step or an end near by: measure there in finer steps",
                );
            }
            Verdict::Open => {
                let wanted = receiver(&self.receiver);
                text.push_str(&format!(
                    ", which decides nothing: measure again there, {wanted}"
                ));
            }
            Verdict::Above | Verdict::Below => {}
        }
        if let Some((source, order)) = harmonic_at(margin.point.hertz, own.reach, &asked.sources) {
            text.push_str(&format!(
                "; it fits {} of {} ({})",
                ordinal(order),
                source.name,
                shown_hertz(source.hertz)
            ));
        }
        let (value, limit) = (self.value(margin.point.level), self.value(margin.limit));
        let finding = beyond(text, value, limit, self.unit.unit());
        match verdict {
            Verdict::Open => finding.no_result(NoResult::Error),
            Verdict::InReserve | Verdict::Below => Finding {
                status: Some(TestStatus::Warning),
                ..finding
            },
            Verdict::Above => finding,
        }
    }
}

/// `the 3rd harmonic`, or `the frequency` for the first.
fn ordinal(order: u32) -> String {
    let ending = match (order % 10, order % 100) {
        (1, own) if own != 11 => "st",
        (2, own) if own != 12 => "nd",
        (3, own) if own != 13 => "rd",
        _ => "th",
    };
    match order {
        1 => "the frequency".into(),
        _ => format!("the {order}{ending} harmonic"),
    }
}

fn gap(own: &Gap, trace: &Trace) -> String {
    let [from, to] = [own.from, own.to].map(shown_hertz);
    let Some(widest) = own.widest else {
        let [first, last] = trace.range().map(shown_hertz);
        return format!(
            "the limit goes from {from} to {to}, and the trace has no points there; it goes \
             from {first} to {last}"
        );
    };
    let bandwidth = trace.receiver.bandwidth;
    let mut text = format!(
        "from {from} to {to} the points are up to {} apart, and a bandwidth of {} sees what is \
         between them only up to {}",
        shown_hertz(widest),
        shown_hertz(bandwidth),
        shown_hertz(bandwidth / 2.0)
    );
    if trace.receiver.detector == Detector::Peak {
        text.push_str(
            "; when each point is the highest value of a sweep up to the next one, say \
             \"swept\": true",
        );
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::validate::scheduler::{schema_problems, LoadedTest};

    /// Files by their names.
    struct Files(&'static [(&'static str, &'static str)]);
    impl TextFiles for Files {
        fn read(&self, path: &Path) -> Result<String> {
            let mut files = self.0.iter();
            let own = files.find(|(name, _)| Path::new(name) == path);
            own.map(|(_, text)| text.to_string())
                .context("no such file")
        }
    }

    const FILES: Files = Files(&[
        // 4 kHz apart, with a peak at the third harmonic of 500 kHz.
        (
            "fine.csv",
            "Freq (MHz);dBuV\n1,488;30\n1,492;40\n1,496;50\n1,500;58,2\n1,504;50\n1,508;41\n1,512;30\n",
        ),
        (
            "sweep.csv",
            "Freq (Hz),dBuV\n1000000,30\n1100000,30\n1200000,50\n1300000,30\n",
        ),
        ("probe.csv", "Hz;dB\n1000000;20\n1250000;20\n"),
        ("mains.csv", "50;1,0\n100;0,01\n150;2,5\n200;0,01\n"),
    ]);

    fn spec(trace: Value, detector: &str, more: Value) -> Value {
        let mut spec = json!({
            "trace": { "file": "fine.csv", "unit": "dBµV", "detector": "peak", "bandwidth": "9kHz" },
            "limits": { "mains": {
                "source": "an example",
                "detector": detector,
                "bandwidth": "9kHz",
                "bands": [{ "from": "1.488MHz", "to": "1.512MHz", "limit": "56dBµV" }]
            } }
        });
        for (key, own) in trace.as_object().unwrap() {
            spec["trace"][key] = own.clone();
        }
        for (key, own) in more.as_object().unwrap() {
            spec[key] = own.clone();
        }
        spec
    }

    fn line_of(spec: Value) -> Result<Line> {
        assert_eq!(problems(spec.clone()), Vec::<String>::new());
        let spec: Spec = serde_json::from_value(spec)?;
        let product = Product {
            frequencies: [("U3".to_string(), 5e5)].into(),
            ..Product::default()
        };
        let asked = spec.asked(&product)?;
        let measured = spec.trace.measured(&FILES)?;
        let (name, limit) = spec.limits.iter().next().unwrap();
        limit.line(name, &measured, &asked)
    }

    fn problems(spec: Value) -> Vec<String> {
        schema_problems(&LoadedTest {
            name: "own".into(),
            type_name: "SpectrumLimits".into(),
            spec,
        })
    }

    fn has_result(line: &Line) -> bool {
        line.details.iter().all(|own| own.no_result.is_none())
    }

    #[test]
    fn a_peak_above_its_limit_is_named_with_the_converter_that_it_fits() {
        let line = line_of(spec(json!({}), "peak", json!({}))).unwrap();
        assert_eq!(line.name, "mains 2.2 dB above the limit at 1.5 MHz");
        assert_eq!(line.status, TestStatus::Failed);
        assert!(has_result(&line));
        assert_eq!(
            line.texts(),
            ["58.2 dBµV at 1.5 MHz is 2.2 dB above the limit of 56.0 dBµV; it fits the 3rd harmonic of U3 (500 kHz)"]
        );
        let own = &line.details[0];
        assert_eq!(
            (own.value, own.limit, own.unit),
            (Some(58.2), Some(56.0), Some("dBµV"))
        );
        assert_eq!(line.notes[0], "the limit is from: an example");
        // Nobody asked about U3 here.
        let quiet = spec(json!({}), "peak", json!({ "frequencies": [] }));
        assert!(line_of(quiet).unwrap().texts()[0].ends_with("56.0 dBµV"));
    }

    #[test]
    fn the_chart_has_the_trace_only_where_there_is_a_limit() {
        let part = json!({ "from": "1.494MHz", "to": "1.506MHz" });
        let own = line_of(spec(json!({}), "quasi-peak", part)).unwrap();
        let [chart] = own.charts.as_slice() else {
            panic!("{own:?}");
        };
        assert_eq!(chart.title.as_ref(), Some(&own.name));
        assert_eq!(chart.ends(), (1.494e6, 1.506e6));
        let panel = &chart.panels[0];
        assert_eq!((&*panel.unit, panel.scale), ("dBµV", Scale::Linear));
        let points = [(1.496e6, 50.0), (1.5e6, 58.2), (1.504e6, 50.0)];
        assert_eq!(panel.lines[0].points, points);
        let course = Course::Pieces(vec![vec![(1.494e6, 56.0), (1.506e6, 56.0)]]);
        assert_eq!(panel.levels[0].name, "limit for quasi-peak");
        assert_eq!(panel.levels[0].course, course);
    }

    #[test]
    fn a_peak_trace_can_pass_a_limit_for_quasi_peak_but_not_fail_it() {
        let above = line_of(spec(json!({}), "quasi-peak", json!({}))).unwrap();
        assert_eq!(above.status, TestStatus::Failed);
        assert!(!has_result(&above));
        let text = above.texts()[0].to_string();
        assert!(
            text.contains("decides nothing: measure again there, quasi-peak with 9 kHz"),
            "{text}"
        );

        let factors = json!({ "factors": { "pad": "-3dB" } });
        let below = line_of(spec(factors.clone(), "quasi-peak", json!({}))).unwrap();
        assert_eq!((below.status, below.details.len()), (TestStatus::Passed, 0));
        assert_eq!(below.name, "mains 0.8 dB below the limit at 1.5 MHz");
        assert_eq!(
            serde_json::to_value(&below.held).unwrap(),
            json!([{ "what": "the level at 1.5 MHz", "value": 55.2, "max": 56.0, "unit": "dBµV" }])
        );
        assert_eq!(above.held, []);
        assert!(below
            .notes
            .iter()
            .any(|own| own.contains("what is below the limit holds")));

        let near = line_of(spec(factors, "quasi-peak", json!({ "reserve": "6dB" }))).unwrap();
        assert_eq!(near.status, TestStatus::Warning);
        assert!(
            near.texts()[0].contains("less than the reserve of 6 dB"),
            "{near:?}"
        );
    }

    #[test]
    fn an_average_trace_can_fail_a_limit_for_quasi_peak_but_not_pass_it() {
        let average = |pad: &str| {
            let own = json!({ "detector": "average", "factors": { "pad": pad } });
            line_of(spec(own, "quasi-peak", json!({}))).unwrap()
        };
        let below = average("-20dB");
        assert_eq!(below.status, TestStatus::Failed);
        assert!(!has_result(&below));
        assert!(
            below.texts()[0].contains("measure with quasi-peak or peak"),
            "{below:?}"
        );
        let above = average("0dB");
        assert!(above.details[0].no_result.is_none(), "{above:?}");
        assert!(above.texts()[0].contains("above the limit"), "{above:?}");
        let err = line_of(spec(json!({ "detector": "rms" }), "quasi-peak", json!({})));
        assert!(err.unwrap_err().to_string().contains("says nothing"));
    }

    #[test]
    fn what_was_not_measured_is_no_pass() {
        let wide = json!({ "mains": {
            "source": "an example", "detector": "peak", "bandwidth": "9kHz",
            "bands": [
                { "from": "150kHz", "to": "1.2MHz", "limit": ["66dBµV", "60dBµV"] },
                { "from": "1.2MHz", "to": "1.3MHz", "limit": "60dBµV" }
            ]
        } });
        let sweep = |more: Value, limits: Value| {
            let mut trace = json!({ "file": "sweep.csv" });
            trace
                .as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            line_of(spec(trace, "peak", limits)).unwrap()
        };
        let own = sweep(json!({}), json!({ "limits": wide }));
        assert_eq!(own.status, TestStatus::Failed);
        assert!(!has_result(&own));
        let texts = own.texts();
        assert_eq!(texts.len(), 2, "{texts:?}");
        assert!(texts[0].contains("from 150 kHz to 1 MHz, and the trace has no points there"));
        assert!(texts[1].contains("up to 100 kHz apart") && texts[1].contains("\"swept\": true"));
        // The part that was measured, as the sweep of an analyser.
        let part = json!({ "limits": wide, "from": "1MHz" });
        let own = sweep(json!({ "swept": true }), part);
        assert_eq!(own.status, TestStatus::Passed, "{own:?}");
        assert!(own
            .notes
            .iter()
            .any(|note| note.contains("only from 1 MHz to 1.3 MHz")));
    }

    #[test]
    fn a_probe_makes_a_current_of_a_voltage() {
        let limits = |limit: &str| {
            json!({ "limits": { "cable": {
            "source": "an example", "detector": "peak", "bandwidth": "9kHz",
            "bands": [{ "from": "1MHz", "to": "1.2MHz", "limit": limit }]
        } } })
        };
        let probe = json!({
            "file": "sweep.csv", "swept": true, "gives": "dBµA",
            "factors": { "probe": { "file": "probe.csv", "subtract": true } }
        });
        // 50 dBµV through 10 Ω are 30 dBµA.
        let line = line_of(spec(probe.clone(), "peak", limits("31dBµA"))).unwrap();
        assert_eq!(line.name, "cable 1.0 dB below the limit at 1.2 MHz");
        let note =
            "the factor probe goes from 1 MHz to 1.25 MHz, so points outside of it do not count: 1";
        assert!(
            line.notes.iter().any(|own| own.starts_with(note)),
            "{line:?}"
        );
        let err = line_of(spec(probe, "peak", limits("31dBµV"))).unwrap_err();
        assert!(err.to_string().contains("the trace is a current"), "{err}");
        let bare = json!({ "gives": "dBµA" });
        assert!(!problems(spec(bare, "peak", json!({}))).is_empty());
    }

    #[test]
    fn harmonics_of_the_mains_have_limits_in_amperes() {
        let trace = json!({
            "file": "mains.csv", "unit": "A", "detector": "rms", "bandwidth": "5Hz"
        });
        let band =
            |from: &str, to: &str, limit: &str| json!({ "from": from, "to": to, "limit": limit });
        let more = json!({
            "harmonics_of": "50Hz",
            "limits": { "mains": {
                "source": "an example", "detector": "rms", "bandwidth": "5Hz",
                "bands": [band("140Hz", "160Hz", "2.3A"), band("240Hz", "260Hz", "1.14A")]
            } }
        });
        let line = line_of(spec(trace, "rms", more)).unwrap();
        let texts = line.texts();
        assert!(
            texts[0].starts_with("2.5 A at 150 Hz is 0.7 dB above the limit of 2.3 A"),
            "{texts:?}"
        );
        assert_eq!(
            texts[1],
            "the trace has no point at these harmonics of 50Hz: 5"
        );
    }

    #[test]
    fn a_unit_or_a_limit_that_is_wrong_is_said() {
        let err = |own: Value| format!("{:#}", line_of(own).unwrap_err());
        let dbm = err(spec(json!({ "unit": "dBm" }), "peak", json!({})));
        assert!(
            dbm.contains("has levels in dBµV, and the test says dBm"),
            "{dbm}"
        );
        let falling = json!({ "limits": { "a": {
            "source": "an example", "detector": "peak", "bandwidth": "9kHz",
            "bands": [{ "from": "1MHz", "to": "2MHz", "limit": ["2V", "1V"] }]
        } } });
        let falling = err(spec(json!({}), "peak", falling));
        assert!(falling.contains("has to be in decibels"), "{falling}");
        for (key, wrong) in [
            ("unit", json!("dB")),
            ("bandwidth", json!("9")),
            ("detector", json!("maximum")),
            ("factors", json!({ "cable": "2" })),
        ] {
            let own = spec(json!({ key: wrong }), "peak", json!({}));
            assert!(!problems(own).is_empty(), "{key}");
        }
        let mut bare = spec(json!({}), "peak", json!({}));
        bare["limits"]["mains"]["source"] = json!(" ");
        assert!(!problems(bare).is_empty());
    }

    #[test]
    fn a_frequency_that_the_product_does_not_have_is_a_mistake_in_the_file() {
        let more = json!({ "harmonics_of": "U4", "frequencies": ["U3", "U5"] });
        let spec: Spec = serde_json::from_value(spec(json!({}), "peak", more)).unwrap();
        let product = Product {
            frequencies: [("U3".to_string(), 5e5)].into(),
            ..Product::default()
        };
        let wrong = spec.unknown_frequencies(&product);
        assert_eq!(wrong.len(), 2, "{wrong:?}");
        assert!(wrong[0].contains("no frequency 'U4'"), "{wrong:?}");
        assert!(
            wrong[1].starts_with("frequencies: no frequency 'U5'"),
            "{wrong:?}"
        );
    }

    #[test]
    fn harmonics_are_counted_as_people_do() {
        for (order, wanted) in [
            (1, "the frequency"),
            (2, "the 2nd harmonic"),
            (11, "the 11th harmonic"),
            (23, "the 23rd harmonic"),
        ] {
            assert_eq!(ordinal(order), wanted);
        }
    }
}

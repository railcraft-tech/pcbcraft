//! Questions that a simulator answers.

use std::time::Duration;

use anyhow::{anyhow, ensure, Context, Result};
use pcbcraft_domain::circuit::Element;
use pcbcraft_domain::circuit::{
    Analysis, Netlist, Points, RawPlot, Response, Sample, Sweep, Transient, Unit,
};
use serde::Deserialize;
use serde_json::{json, Value};

use super::arguments::amount;
use super::measure::curve_notes_at_rest;
use super::Circuit;
use crate::ports::{CircuitSimulator, ProgramMissing};

/// The time is divided into at least so many steps.
const STEPS: f64 = 1000.0;
/// More steps are a mistake in a unit.
const MOST_STEPS: f64 = 1e6;
const POINTS_PER_DECADE: u32 = 30;
/// How long the test of a circuit waits for the simulator.
pub(crate) const TEST_LIMIT: Duration = Duration::from_secs(120);

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TransientArgs {
    pub(super) time: Value,
    pub(super) step: Option<Value>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SweepArgs {
    from: Value,
    to: Value,
    /// In each decade.
    points: Option<u32>,
}

impl TransientArgs {
    pub(crate) fn new(time: Value, step: Option<Value>) -> Self {
        Self { time, step }
    }

    fn analysis(&self) -> Result<(Analysis, f64)> {
        let time = amount(&self.time, Unit::Second).context("time")?;
        let step = self.step.as_ref().map(|step| amount(step, Unit::Second));
        let step = step.transpose().context("step")?.unwrap_or(time / STEPS);
        ensure!(time > 0.0, "time has to be above 0");
        ensure!(
            step > 0.0 && step <= time,
            "step is above 0 and at most time"
        );
        ensure!(
            time / step <= MOST_STEPS * (1.0 + 1e-9),
            "a step of {step:e} s makes more than {MOST_STEPS} of them; take a longer one"
        );
        Ok((Analysis::Transient { time, step }, time))
    }
}

impl SweepArgs {
    pub(crate) fn new(from: Value, to: Value, points: u32) -> Self {
        Self {
            from,
            to,
            points: Some(points),
        }
    }

    pub(crate) fn sweep(&self) -> Result<Sweep> {
        let from = amount(&self.from, Unit::Hertz).context("from")?;
        let to = amount(&self.to, Unit::Hertz).context("to")?;
        let points = self.points.unwrap_or(POINTS_PER_DECADE);
        ensure!(0.0 < from && from < to, "from is above 0 and below to");
        ensure!(
            (to / from).log10() <= 15.0,
            "at most 15 decades from from to to"
        );
        ensure!((1..=1000).contains(&points), "points is 1 to 1000");
        Ok(Sweep {
            from,
            to,
            points: Points::PerDecade(points),
        })
    }
}

/// What somebody wants to know of a circuit over frequency.
#[derive(Debug, Clone, Copy)]
pub enum Question<'a> {
    /// The impedance between two nets. The second is the ground when it is missing.
    Impedance {
        net: &'a str,
        against: Option<&'a str>,
    },
    /// How large the voltage of a net is for 1 V of a source.
    Gain { source: &'a str, net: &'a str },
}

impl Circuit {
    /// What the simulator gets for voltages and currents over time.
    pub fn netlist(&self, args: &TransientArgs) -> Result<String> {
        Ok(Netlist::new(&self.model, &args.analysis()?.0)?.text)
    }

    /// Voltages and currents over time.
    pub fn transient(
        &self,
        simulator: &dyn CircuitSimulator,
        args: &TransientArgs,
        limit: Duration,
    ) -> Result<Transient> {
        let (analysis, time) = args.analysis()?;
        let plot = self.run(simulator, &analysis, limit)?;
        Ok(Transient::new(self.model.clone(), plot, time)?)
    }

    /// The answer to a question, over frequency.
    pub fn response(
        &self,
        simulator: &dyn CircuitSimulator,
        question: Question,
        sweep: Sweep,
        limit: Duration,
    ) -> Result<Response> {
        let ground = &self.model.ground;
        let (analysis, net, against) = match question {
            Question::Impedance { net, against } => {
                let into = self.model.known_net(net)?;
                let from = self.model.known_net(against.unwrap_or(ground))?;
                ensure!(into != from, "an impedance is between two nets");
                let analysis = Analysis::Impedance {
                    into: into.clone(),
                    from: from.clone(),
                    sweep,
                };
                (analysis, into, from)
            }
            Question::Gain { source, net } => {
                let index = self.model.index(source)?;
                ensure!(
                    matches!(self.model.parts()[index].element, Element::Voltage(_)),
                    "{source} is no voltage source; for the voltage that a current makes ask for the impedance"
                );
                let analysis = Analysis::Gain {
                    source: index,
                    sweep,
                };
                (analysis, self.model.known_net(net)?, ground.clone())
            }
        };
        let plot = self.run(simulator, &analysis, limit)?;
        Ok(Response::new(&self.model, &plot, &net, &against)?)
    }

    /// What an answer over frequency does not know of capacitors with a share for each
    /// voltage: one without a voltage counts in full, and one beyond its last point as
    /// it is there.
    pub fn bias_notes(
        &self,
        simulator: &dyn CircuitSimulator,
        limit: Duration,
    ) -> Result<Vec<String>> {
        if !self.model.has_bias_curves() {
            return Ok(Vec::new());
        }
        let plot = self.run(simulator, &Analysis::Rest, limit)?;
        let names = self.model.without_bias(&plot)?.join(", ");
        let note = (!names.is_empty())
            .then(|| format!("no voltage across it at rest, so all of its capacitance: {names}"));
        let beyond = curve_notes_at_rest(self.model.bias_beyond_the_curve(&plot)?);
        Ok(note.into_iter().chain(beyond).collect())
    }

    /// The impedance that something sees between two nets.
    pub fn impedance(
        &self,
        simulator: &dyn CircuitSimulator,
        net: &str,
        against: Option<&str>,
        args: &SweepArgs,
        limit: Duration,
    ) -> Result<Value> {
        let question = Question::Impedance { net, against };
        let response = self.response(simulator, question, args.sweep()?, limit)?;
        let row = |own: Sample| json!({ "hz": short(own.hertz), "ohm": short(own.size), "degrees": short(own.degrees) });
        Ok(answer(&response, row))
    }

    /// How large the voltage of a net is for a source of 1 V or 1 A.
    pub fn gain(
        &self,
        simulator: &dyn CircuitSimulator,
        source: &str,
        net: &str,
        args: &SweepArgs,
        limit: Duration,
    ) -> Result<Value> {
        let question = Question::Gain { source, net };
        let response = self.response(simulator, question, args.sweep()?, limit)?;
        let row = |own: Sample| json!({ "hz": short(own.hertz), "db": short(decibels(own.size)), "degrees": short(own.degrees) });
        Ok(answer(&response, row))
    }

    fn run(
        &self,
        simulator: &dyn CircuitSimulator,
        analysis: &Analysis,
        limit: Duration,
    ) -> Result<RawPlot> {
        let netlist = Netlist::new(&self.model, analysis)?;
        let result = simulator.run(&netlist.text, limit);
        result.map_err(|err| match err.is::<ProgramMissing>() {
            true => err,
            false => anyhow!("{}", netlist.readable(&format!("{err:#}"))),
        })
    }
}

/// Nothing at all would be minus infinity, which JSON does not have.
pub(crate) fn decibels(ratio: f64) -> f64 {
    20.0 * ratio.max(1e-20).log10()
}

fn answer(response: &Response, row: impl Fn(Sample) -> Value) -> Value {
    json!({
        "max": response.largest().map(&row),
        "min": response.smallest().map(&row),
        "points": response.samples().iter().copied().map(&row).collect::<Vec<_>>(),
    })
}

/// Six digits, which is more than the values of parts deserve.
pub(crate) fn short(value: f64) -> f64 {
    format!("{value:.5e}").parse().unwrap_or(value)
}

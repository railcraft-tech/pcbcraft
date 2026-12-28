//! A netlist that somebody wrote by hand: the way out for a circuit that
//! [`Circuit`](super::Circuit) cannot describe. Nothing here knows the schematic.

use std::collections::BTreeSet;
use std::time::Duration;

use anyhow::{bail, ensure, Result};
use pcbcraft_domain::chart::{Chart, Line, Panel, Scale};
use pcbcraft_domain::circuit::{with_peaks, RawNetlist, RawPlot, Summary};
use pcbcraft_domain::names::unknown;
use serde_json::{json, Map, Value};

use super::run::short;
use crate::ports::{RawRun, RawSimulator};

/// More than a chart is wide in pixels.
const CHART_POINTS: usize = 3000;
/// More points are a file, not an answer.
const MOST_POINTS: usize = 5000;

pub struct RawAnswer {
    run: RawRun,
    left_out: Vec<String>,
}

/// Checks the netlist, and runs it only when nothing in it starts a program or
/// opens a file.
pub fn run_raw(simulator: &dyn RawSimulator, text: &str, limit: Duration) -> Result<RawAnswer> {
    let netlist = RawNetlist::read(text)?;
    Ok(RawAnswer {
        run: simulator.run_raw(&netlist, limit)?,
        left_out: netlist.left_out().to_vec(),
    })
}

/// A signal of one analysis.
struct Curve<'a> {
    name: &'a str,
    unit: &'static str,
    /// The size, when it is a complex number.
    values: Vec<f64>,
    degrees: Option<Vec<f64>>,
}

impl RawAnswer {
    /// Each analysis with its signals: all that the netlist names, or `names`.
    /// `points` is how many points of each curve to add.
    pub fn json(&self, names: &[String], points: Option<usize>) -> Result<Value> {
        let points = points.unwrap_or(0);
        ensure!(points <= MOST_POINTS, "points is at most {MOST_POINTS}");
        self.check(names)?;
        let analyses = self.run.plots.iter();
        let mut answer = json!({
            "analyses": analyses.map(|plot| analysis(plot, names, points)).collect::<Vec<_>>(),
        });
        for (key, lines) in [
            ("messages", &self.run.messages),
            ("leftOut", &self.left_out),
        ] {
            if !lines.is_empty() {
                answer[key] = json!(lines);
            }
        }
        Ok(answer)
    }

    pub fn messages(&self) -> &[String] {
        &self.run.messages
    }

    /// The curves of the only analysis that has some.
    pub fn chart(&self, names: &[String]) -> Result<Chart> {
        self.check(names)?;
        let mut plots = self.run.plots.iter();
        let mut plots = plots.by_ref().filter(|plot| plot.real[0].len() > 1);
        let (plot, other) = (plots.next(), plots.next());
        let Some(plot) = plot else {
            bail!("there is no curve to draw; it takes .tran, .ac, .dc, or .noise");
        };
        if let Some(other) = other {
            bail!(
                "'{}' and '{}' cannot share a chart; leave one of them in the netlist",
                plot.analysis,
                other.analysis
            );
        }
        chart(plot, names)
    }

    fn check(&self, names: &[String]) -> Result<()> {
        let known: BTreeSet<&str> = self
            .run
            .plots
            .iter()
            .flat_map(|plot| plot.names.iter().map(String::as_str))
            .collect();
        let known: Vec<&str> = known.into_iter().collect();
        for name in names {
            let wanted = normal(name);
            ensure!(
                known.contains(&&*wanted),
                "{}",
                unknown("signal", &wanted, &known)
            );
        }
        Ok(())
    }
}

/// As ngspice writes it: `V(OUT)` is `v(out)`.
fn normal(name: &str) -> String {
    let name = name.to_ascii_lowercase();
    name.split_whitespace().collect()
}

/// Inside a subcircuit, or made by ngspice for itself.
fn is_internal(name: &str) -> bool {
    name.contains(['.', '#', '$'])
}

fn unit_of(plot: &RawPlot, column: usize) -> &'static str {
    // These call each number a voltage, whatever it is.
    let is_mixed = ["Transfer", "Sensitivity", "Pole"];
    if is_mixed.iter().any(|name| plot.analysis.starts_with(name)) {
        return "";
    }
    match (&*plot.kinds[column], &*plot.names[column]) {
        ("time", _) => "s",
        ("frequency", _) => "Hz",
        (_, name) if name.contains("temp-sweep") => "°C",
        (_, name) if name.contains("res-sweep") => "Ω",
        (_, name) if name.contains("i-sweep") => "A",
        ("voltage", _) => "V",
        ("current", _) => "A",
        ("voltage-density", _) => "V/√Hz",
        ("current-density", _) => "A/√Hz",
        _ => "",
    }
}

/// What the first column counts, when the others are curves over it.
fn axis(plot: &RawPlot) -> Option<&[f64]> {
    let name = &plot.names[0];
    let is_axis = name == "time" || name == "frequency" || name.contains("-sweep");
    is_axis.then_some(&plot.real[0])
}

fn curves<'a>(plot: &'a RawPlot, names: &[String]) -> Vec<Curve<'a>> {
    let names: Vec<String> = names.iter().map(|name| normal(name)).collect();
    let first = usize::from(axis(plot).is_some());
    let columns = (first..plot.names.len()).filter(|column| {
        let own = &plot.names[*column];
        match names.is_empty() {
            true => !is_internal(own),
            false => names.contains(own),
        }
    });
    let curve = |column: usize| {
        let real = &plot.real[column];
        let imaginary = plot.imaginary.get(column);
        let pairs = |own: fn(f64, f64) -> f64| -> Option<Vec<f64>> {
            let pairs = real.iter().zip(imaginary?);
            Some(pairs.map(|(re, im)| own(*re, *im)).collect())
        };
        Curve {
            name: &plot.names[column],
            unit: unit_of(plot, column),
            values: pairs(f64::hypot).unwrap_or_else(|| real.clone()),
            degrees: pairs(|re, im| im.atan2(re).to_degrees()),
        }
    };
    columns.map(curve).collect()
}

fn analysis(plot: &RawPlot, names: &[String], points: usize) -> Value {
    let mut own = json!({ "analysis": plot.analysis });
    let axis = axis(plot);
    if let Some(over) = axis {
        let name = plot.names[0].trim_start_matches("v(").trim_end_matches(')');
        own["over"] = json!({
            "name": name,
            "unit": unit_of(plot, 0),
            "from": short(over[0]),
            "to": short(over[over.len() - 1]),
            "steps": over.len(),
        });
    }
    let signals = curves(plot, names).into_iter();
    let signals = signals.map(|curve| (curve.name.to_string(), signal(plot, axis, &curve, points)));
    own["signals"] = Value::Object(signals.collect::<Map<_, _>>());
    let internal = plot.names.iter().filter(|name| is_internal(name)).count();
    if names.is_empty() && internal > 0 {
        own["internalSignals"] = json!(internal);
    }
    own
}

fn signal(plot: &RawPlot, axis: Option<&[f64]>, curve: &Curve, points: usize) -> Value {
    let mut own = json!({});
    if !curve.unit.is_empty() {
        own["unit"] = json!(curve.unit);
    }
    let Some(axis) = axis else {
        own["value"] = json!(short(curve.values[0]));
        if let Some(degrees) = &curve.degrees {
            own["degrees"] = json!(short(degrees[0]));
        }
        return own;
    };
    let pairs = axis.iter().copied().zip(curve.values.iter().copied());
    let summary = Summary::of(&pairs.collect::<Vec<_>>());
    for (key, value) in [
        ("max", summary.max),
        ("maxAt", summary.max_at),
        ("min", summary.min),
        ("minAt", summary.min_at),
        ("first", summary.first),
        ("last", summary.last),
    ] {
        own[key] = json!(short(value));
    }
    // A sweep is not a time: its mean says nothing.
    if plot.names[0] == "time" && axis.len() > 1 {
        own["mean"] = json!(short(summary.mean));
        own["rms"] = json!(short(summary.rms));
    }
    if points > 0 {
        let kept = with_peaks(&curve.values, points.max(2)).into_iter();
        let rows = kept.map(|index| {
            let mut row = vec![short(axis[index]), short(curve.values[index])];
            row.extend(curve.degrees.as_ref().map(|own| short(own[index])));
            row
        });
        own["points"] = json!(rows.collect::<Vec<_>>());
    }
    own
}

fn chart(plot: &RawPlot, names: &[String]) -> Result<Chart> {
    let Some(axis) = axis(plot) else {
        bail!("'{}' has no curve to draw", plot.analysis);
    };
    let goes_on = |own: fn(f64, f64) -> bool| axis.windows(2).all(|pair| own(pair[0], pair[1]));
    ensure!(
        goes_on(|a, b| a <= b) || goes_on(|a, b| a >= b),
        "a sweep inside a sweep cannot be drawn; take one of them away"
    );
    let curves = curves(plot, names);
    let over_frequency = plot.names[0] == "frequency" && axis.iter().all(|own| *own > 0.0);
    let mut panels: Vec<Panel> = Vec::new();
    let mut add = |name: &str, unit: &str, curve: &Curve, values: &[f64]| {
        let kept = with_peaks(values, CHART_POINTS).into_iter();
        let line = Line {
            name: curve.name.into(),
            points: kept.map(|index| (axis[index], values[index])).collect(),
        };
        match panels.iter_mut().find(|panel| panel.name == name) {
            Some(panel) => panel.lines.push(line),
            None => panels.push(Panel {
                name: name.into(),
                unit: unit.into(),
                scale: Scale::Linear,
                lines: vec![line],
                levels: Vec::new(),
            }),
        }
    };
    for curve in &curves {
        let name = match curve.unit {
            "V" => "Voltage",
            "A" => "Current",
            _ => "Density",
        };
        add(name, curve.unit, curve, &curve.values);
    }
    for curve in &curves {
        if let Some(degrees) = &curve.degrees {
            add("Phase", "°", curve, degrees);
        }
    }
    for panel in &mut panels {
        let mut values = panel.lines.iter().flat_map(|line| &line.points);
        if over_frequency && panel.name != "Phase" && values.all(|point| point.1 > 0.0) {
            panel.scale = Scale::Logarithmic;
        }
    }
    let across = match &*plot.names[0] {
        "time" => "Time",
        "frequency" => "Frequency",
        _ => "Sweep",
    };
    let chart = Chart {
        title: None,
        across: across.into(),
        unit: unit_of(plot, 0).into(),
        scale: if over_frequency {
            Scale::Logarithmic
        } else {
            Scale::Linear
        },
        panels,
    };
    if let Err(err) = chart.check() {
        bail!("{err}; name the signals to draw");
    }
    Ok(chart)
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;

    use super::*;

    struct Fixed {
        run: RawRun,
        runs: Cell<usize>,
    }

    impl RawSimulator for Fixed {
        fn run_raw(&self, _: &RawNetlist, _: Duration) -> Result<RawRun> {
            self.runs.set(self.runs.get() + 1);
            Ok(self.run.clone())
        }
    }

    fn plot(analysis: &str, names: &[(&str, &str)], real: Vec<Vec<f64>>) -> RawPlot {
        RawPlot {
            analysis: analysis.into(),
            names: names.iter().map(|own| own.0.into()).collect(),
            kinds: names.iter().map(|own| own.1.into()).collect(),
            real,
            ..RawPlot::default()
        }
    }

    fn over_time() -> RawPlot {
        plot(
            "Transient Analysis",
            &[
                ("time", "time"),
                ("v(out)", "voltage"),
                ("i(v1)", "current"),
                ("v(x1.m)", "voltage"),
            ],
            vec![
                vec![0.0, 1.0, 2.0],
                vec![0.0, 4.0, 2.0],
                vec![0.0, -1.0, 0.0],
                vec![7.0; 3],
            ],
        )
    }

    fn over_frequency() -> RawPlot {
        let names = [("frequency", "frequency"), ("v(out)", "voltage")];
        let mut plot = plot("AC Analysis", &names, vec![vec![1e3, 1e4], vec![1.0, 0.0]]);
        plot.imaginary = vec![vec![0.0, 0.0], vec![0.0, -0.1]];
        plot
    }

    fn simulator(plots: Vec<RawPlot>) -> Fixed {
        let messages = vec!["Warning: x".into()];
        Fixed {
            run: RawRun { plots, messages },
            runs: Cell::new(0),
        }
    }

    const NETLIST: &str = "V1 out 0 1\n.print tran v(out)\n.tran 1u 1m";

    fn answer(plots: Vec<RawPlot>) -> RawAnswer {
        run_raw(&simulator(plots), NETLIST, Duration::from_secs(1)).unwrap()
    }

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn a_refused_netlist_is_never_run() {
        let own = simulator(vec![over_time()]);
        let bad = "V1 a 0 1\n.op\n.control\nshell ls\n.endc";
        let err = run_raw(&own, bad, Duration::from_secs(1)).err().unwrap();
        assert!(err.to_string().contains("nothing was run"), "{err}");
        assert_eq!(own.runs.get(), 0);
    }

    #[test]
    fn each_analysis_is_summed_up() {
        let point = plot("Operating Point", &[("v(out)", "voltage")], vec![vec![5.0]]);
        let own = answer(vec![over_time(), over_frequency(), point]);
        let all = own.json(&[], None).unwrap();
        let time = &all["analyses"][0];
        assert_eq!(
            time["over"],
            json!({ "name": "time", "unit": "s", "from": 0.0, "to": 2.0, "steps": 3 })
        );
        let out = &time["signals"]["v(out)"];
        assert_eq!(
            (&out["max"], &out["maxAt"], &out["mean"]),
            (&json!(4.0), &json!(1.0), &json!(2.5))
        );
        assert_eq!(time["signals"]["i(v1)"]["unit"], "A");
        assert_eq!(time["internalSignals"], 1);
        assert!(time["signals"].get("v(x1.m)").is_none());
        let sweep = &all["analyses"][1]["signals"]["v(out)"];
        assert_eq!((&sweep["min"], &sweep["mean"]), (&json!(0.1), &Value::Null));
        assert_eq!(
            all["analyses"][2]["signals"]["v(out)"],
            json!({ "unit": "V", "value": 5.0 })
        );
        assert_eq!(all["messages"], json!(["Warning: x"]));
        assert_eq!(all["leftOut"], json!([".print tran v(out)"]));
    }

    #[test]
    fn signals_and_points_are_chosen() {
        let own = answer(vec![over_time(), over_frequency()]);
        let all = own
            .json(&names(&["V( OUT )", "v(x1.m)"]), Some(10))
            .unwrap();
        let time = &all["analyses"][0]["signals"];
        assert_eq!(time.as_object().unwrap().len(), 2);
        assert_eq!(
            time["v(out)"]["points"],
            json!([[0.0, 0.0], [1.0, 4.0], [2.0, 2.0]])
        );
        assert_eq!(
            all["analyses"][1]["signals"]["v(out)"]["points"],
            json!([[1e3, 1.0, 0.0], [1e4, 0.1, -90.0]])
        );
        let err = own.json(&names(&["v(oot)"]), None).unwrap_err().to_string();
        assert!(err.contains("did you mean 'v(out)'"), "{err}");
        assert!(own.json(&[], Some(MOST_POINTS + 1)).is_err());
    }

    #[test]
    fn a_chart_has_a_panel_for_each_unit() {
        let time = answer(vec![over_time()]).chart(&[]).unwrap();
        let panels: Vec<_> = time.panels.iter().map(|own| &*own.name).collect();
        assert_eq!(panels, ["Voltage", "Current"]);
        assert_eq!(time.scale, Scale::Linear);
        let sweep = answer(vec![over_frequency()]).chart(&[]).unwrap();
        let panels = sweep.panels.iter().map(|own| (&*own.name, own.scale));
        assert_eq!(
            panels.collect::<Vec<_>>(),
            [("Voltage", Scale::Logarithmic), ("Phase", Scale::Linear)]
        );

        let point = plot("Operating Point", &[("v(out)", "voltage")], vec![vec![5.0]]);
        let nested = plot(
            "DC transfer characteristic",
            &[("v(v-sweep)", "voltage"), ("v(out)", "voltage")],
            vec![vec![0.0, 1.0, 0.0, 1.0], vec![0.0; 4]],
        );
        for (plots, wanted) in [
            (vec![point], "no curve"),
            (vec![over_time(), over_frequency()], "share a chart"),
            (vec![nested], "inside a sweep"),
        ] {
            let err = answer(plots).chart(&[]).unwrap_err().to_string();
            assert!(err.contains(wanted), "{err}");
        }
    }
}

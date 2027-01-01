//! A netlist that somebody wrote by hand: the way out for a circuit that
//! [`Circuit`](super::Circuit) cannot describe. Nothing here knows the schematic.

use std::collections::BTreeSet;
use std::path::Path;
use std::time::Duration;

use anyhow::{bail, ensure, Result};
use pcbcraft_domain::chart::{Chart, Line, Panel, Scale};
use pcbcraft_domain::circuit::{with_peaks, RawPlot, Summary};
use pcbcraft_domain::names::unknown;
use serde_json::{json, Map, Value};

use super::run::short;
use crate::ports::{RawRun, RawSimulator};

/// More than a chart is wide in pixels.
const CHART_POINTS: usize = 3000;
/// More points are a file, not an answer.
const MOST_POINTS: usize = 5000;
/// Of more signals than these an answer has only the names.
const MOST_SIGNALS: usize = 20;
/// The points of more signals than these have to be asked for by name.
const MOST_CURVES: usize = 8;

pub struct RawAnswer(RawRun);

/// Runs the netlist as it is, in `dir`.
pub fn run_raw(
    simulator: &dyn RawSimulator,
    text: &str,
    dir: &Path,
    limit: Duration,
) -> Result<RawAnswer> {
    let mut run = simulator.run_raw(text, dir, limit)?;
    run.messages.extend(idle_lines(text));
    Ok(RawAnswer(run))
}

/// What the netlist asks for and does not get: with the curves in a file, ngspice
/// leaves out the lines that measure and print, and ends well all the same.
fn idle_lines(text: &str) -> Vec<String> {
    const COMMAND: &str =
        "Write it as a command, after `run` between .control and .endc, and read `printed`";
    let instead = |word: &str| match word {
        ".meas" | ".measure" => Some(format!("{COMMAND}: `meas` without the dot")),
        ".four" => Some(format!("{COMMAND}: `fourier` with the same arguments")),
        ".print" | ".plot" => Some("The signals are in the answer without it".into()),
        _ => None,
    };
    let mut is_command = false;
    let mut found = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let word = line.split_whitespace().next().unwrap_or_default();
        let word = word.to_ascii_lowercase();
        match word.as_str() {
            ".control" => is_command = true,
            ".endc" => is_command = false,
            own if !is_command => found.extend(instead(own).map(|instead| {
                let line = line.trim();
                format!("line {} does nothing here: {line}. {instead}", index + 1)
            })),
            _ => {}
        }
    }
    found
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
    /// `points` is how many points of each curve to add. A file `is_whole`; an
    /// answer has the first signals only, unless they were asked for by name.
    pub fn json(&self, names: &[String], points: Option<usize>, is_whole: bool) -> Result<Value> {
        let points = points.unwrap_or(0);
        ensure!(points <= MOST_POINTS, "points is at most {MOST_POINTS}");
        self.check(names)?;
        let is_open = names.is_empty() && !is_whole;
        let most = if is_open { MOST_SIGNALS } else { usize::MAX };
        let count = self.0.plots.iter().map(|plot| columns(plot, names).len());
        let count = count.max().unwrap_or(0);
        ensure!(
            points == 0 || !is_open || count <= MOST_CURVES,
            "the points of {count} signals are a file and not an answer: name the ones to return in signal, or pass output"
        );
        let analyses = self.0.plots.iter();
        let analyses = analyses.map(|plot| analysis(plot, names, points, most));
        let mut answer = json!({ "analyses": analyses.collect::<Vec<_>>() });
        for (key, lines) in [("messages", &self.0.messages), ("printed", &self.0.printed)] {
            if !lines.is_empty() {
                answer[key] = json!(lines);
            }
        }
        Ok(answer)
    }

    pub fn messages(&self) -> &[String] {
        &self.0.messages
    }

    /// The curves of the only analysis that has some.
    pub fn chart(&self, names: &[String]) -> Result<Chart> {
        self.check(names)?;
        let mut plots = self.0.plots.iter();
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
            .0
            .plots
            .iter()
            .flat_map(|plot| plot.names.iter().map(String::as_str))
            .collect();
        let known: Vec<&str> = known.into_iter().collect();
        ensure!(
            names.is_empty() || !known.is_empty(),
            "there are no curves; put the analysis outside .control, and `run` inside it"
        );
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

/// Where the signals are: `names`, or all that the netlist names.
fn columns(plot: &RawPlot, names: &[String]) -> Vec<usize> {
    let names: Vec<String> = names.iter().map(|name| normal(name)).collect();
    let first = usize::from(axis(plot).is_some());
    let columns = (first..plot.names.len()).filter(|column| {
        let own = &plot.names[*column];
        match names.is_empty() {
            true => !is_internal(own),
            false => names.contains(own),
        }
    });
    columns.collect()
}

fn curve(plot: &RawPlot, column: usize) -> Curve<'_> {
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
}

fn analysis(plot: &RawPlot, names: &[String], points: usize, most: usize) -> Value {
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
    let columns = columns(plot, names);
    let (shown, others) = columns.split_at(columns.len().min(most));
    let signals = shown.iter().map(|column| {
        let curve = curve(plot, *column);
        (curve.name.to_string(), signal(plot, axis, &curve, points))
    });
    own["signals"] = Value::Object(signals.collect::<Map<_, _>>());
    if !others.is_empty() {
        let names = others.iter().map(|column| &plot.names[*column]);
        own["moreSignals"] = json!(names.collect::<Vec<_>>());
    }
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
    let curves = columns(plot, names).into_iter();
    let curves: Vec<Curve> = curves.map(|column| curve(plot, column)).collect();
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
    use super::*;

    struct Fixed(RawRun);

    impl RawSimulator for Fixed {
        fn run_raw(&self, _: &str, _: &Path, _: Duration) -> Result<RawRun> {
            Ok(self.0.clone())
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

    fn answer(plots: Vec<RawPlot>) -> RawAnswer {
        let simulator = Fixed(RawRun {
            plots,
            messages: vec!["Warning: x".into()],
            printed: vec!["t50 = 1".into()],
        });
        run_raw(&simulator, ".op", Path::new("."), Duration::from_secs(1)).unwrap()
    }

    fn names(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    #[test]
    fn each_analysis_is_summed_up() {
        let point = plot("Operating Point", &[("v(out)", "voltage")], vec![vec![5.0]]);
        let own = answer(vec![over_time(), over_frequency(), point]);
        let all = own.json(&[], None, false).unwrap();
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
        assert_eq!(all["printed"], json!(["t50 = 1"]));
    }

    #[test]
    fn a_line_that_measures_nothing_is_named() {
        let lines = [
            "V1 a 0 1",
            ".op",
            ".MEAS tran rise MAX v(a)",
            "* .meas in a comment",
            ".control",
            "run",
            "meas tran top MAX v(a)",
            ".endc",
            ".print v(a)",
        ];
        let own = idle_lines(&lines.join("\n"));
        assert_eq!(own.len(), 2, "{own:?}");
        assert!(own[0].starts_with("line 3 does nothing here: .MEAS tran rise"));
        assert!(own[0].contains("between .control and .endc"), "{own:?}");
        assert!(own[1].starts_with("line 9") && own[1].contains("in the answer"));
    }

    #[test]
    fn signals_and_points_are_chosen() {
        let own = answer(vec![over_time(), over_frequency()]);
        let all = own
            .json(&names(&["V( OUT )", "v(x1.m)"]), Some(10), false)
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
        let err = own.json(&names(&["v(oot)"]), None, false).unwrap_err();
        let err = err.to_string();
        assert!(err.contains("did you mean 'v(out)'"), "{err}");
        assert!(own.json(&[], Some(MOST_POINTS + 1), false).is_err());
    }

    #[test]
    fn many_signals_are_named_and_not_all_summed_up() {
        let all: Vec<String> = (0..30).map(|own| format!("v(n{own})")).collect();
        let mut kinds = vec![("time", "time")];
        kinds.extend(all.iter().map(|name| (&**name, "voltage")));
        let plot = plot("Transient Analysis", &kinds, vec![vec![0.0, 1.0]; 31]);
        let own = answer(vec![plot]);
        let short = own.json(&[], None, false).unwrap();
        let short = &short["analyses"][0];
        assert_eq!(short["signals"].as_object().unwrap().len(), MOST_SIGNALS);
        assert_eq!(short["moreSignals"].as_array().unwrap().len(), 10);
        assert_eq!(short["moreSignals"][0], "v(n20)");
        let err = own.json(&[], Some(100), false).unwrap_err().to_string();
        assert!(err.contains("points of 30 signals"), "{err}");
        // By name, or in a file, there are all of them.
        for (names, is_whole) in [(&all[..], false), (&[], true)] {
            let own = own.json(names, Some(100), is_whole).unwrap();
            let own = &own["analyses"][0];
            assert_eq!(own["signals"].as_object().unwrap().len(), 30);
            assert_eq!(own.get("moreSignals"), None);
        }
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

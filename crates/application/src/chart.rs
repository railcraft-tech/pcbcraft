//! Line charts from what a script says: lines with a name and points.

use anyhow::{bail, ensure, Context, Result};
use pcbcraft_domain::chart::{Chart, Level, Line, Panel, Scale};
use serde::Deserialize;
use serde_json::{Map, Value};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct GivenLine {
    name: String,
    points: Vec<(f64, f64)>,
}

/// How a chart of any lines looks.
#[derive(Debug, Clone, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChartArgs {
    title: Option<String>,
    /// The names of the axes, with their units after a comma: `Frequency, Hz`.
    x: Option<String>,
    y: Option<String>,
    /// The axes that go in decades: `x`, `y`, or `xy`.
    log: Option<String>,
    /// Limits to draw, by name.
    levels: Option<Map<String, Value>>,
}

/// Lines over one axis, all counted in the same unit.
pub fn of_lines(lines: Value, args: &ChartArgs) -> Result<Chart> {
    let lines: Vec<GivenLine> = serde_json::from_value(lines)
        .context("a line is a map of name and points, and a point is [x, y]")?;
    let log = args.log.as_deref().unwrap_or_default();
    ensure!(
        matches!(log, "" | "x" | "y" | "xy"),
        "log is \"x\", \"y\", or \"xy\""
    );
    let scale = |axis: char| match log.contains(axis) {
        true => Scale::Logarithmic,
        false => Scale::Linear,
    };
    let (across, unit) = axis_name(args.x.as_deref());
    let (name, up) = axis_name(args.y.as_deref());
    let levels = args.levels.iter().flatten();
    let levels = levels.map(|(name, value)| {
        let value = value.as_f64();
        let value = value.with_context(|| format!("the level {name} is not a number"))?;
        Ok(Level::flat(name, value))
    });
    let chart = Chart {
        title: args.title.clone(),
        across,
        unit,
        scale: scale('x'),
        panels: vec![Panel {
            name,
            unit: up,
            scale: scale('y'),
            levels: levels.collect::<Result<_>>()?,
            lines: lines
                .into_iter()
                .map(|GivenLine { name, points }| Line { name, points })
                .collect(),
        }],
    };
    chart.check()?;
    Ok(chart)
}

/// `Impedance, Ω` is a name and a unit.
fn axis_name(text: Option<&str>) -> (String, String) {
    let text = text.unwrap_or_default();
    let (name, unit) = text.rsplit_once(',').unwrap_or((text, ""));
    // The sign for ohm has a twin that fonts often lack.
    let unit = match unit.trim() {
        "ohm" | "Ohm" | "\u{2126}" => "Ω",
        unit => unit,
    };
    (name.trim().to_string(), unit.to_string())
}

/// `text` as a number in volts or amperes, whichever it ends with.
pub(crate) fn volts_or_amperes(text: &Value) -> Result<(f64, bool)> {
    use pcbcraft_domain::circuit::{read, Unit};
    let Some(text) = text.as_str() else {
        bail!("a level is a text with its unit, such as \"30V\" or \"3A\"");
    };
    match text.trim_end().ends_with(['A', 'a']) {
        true => Ok((read(text, Unit::Ampere)?, true)),
        false => {
            ensure!(
                text.trim_end().ends_with(['V', 'v']),
                "'{text}' ends neither with V nor with A"
            );
            Ok((read(text, Unit::Volt)?, false))
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn chart(lines: Value, args: Value) -> Result<Chart> {
        of_lines(lines, &serde_json::from_value(args)?)
    }

    #[test]
    fn lines_get_their_axes_from_the_arguments() {
        let lines = json!([{ "name": "with", "points": [[1e3, 0.1], [1e4, 2]] }]);
        let args = json!({ "x": "Frequency, Hz", "y": "Impedance, ohm", "log": "xy", "levels": { "limit": 1 } });
        let own = chart(lines.clone(), args).unwrap();
        assert_eq!(
            (&*own.across, &*own.unit, own.scale),
            ("Frequency", "Hz", Scale::Logarithmic)
        );
        let panel = &own.panels[0];
        assert_eq!(
            (&*panel.name, &*panel.unit, &panel.levels[..]),
            ("Impedance", "Ω", &[Level::flat("limit", 1.0)][..])
        );
        let plain = chart(lines.clone(), json!({ "y": "Error" })).unwrap();
        assert_eq!(
            (&*plain.panels[0].name, &*plain.panels[0].unit),
            ("Error", "")
        );
        for (lines, args, wanted) in [
            (lines.clone(), json!({ "log": "z" }), "log is"),
            (lines.clone(), json!({ "colour": 1 }), "colour"),
            (
                lines.clone(),
                json!({ "levels": { "a": "3V" } }),
                "not a number",
            ),
            (json!([[1, 2]]), json!({}), "name and points"),
            (json!([]), json!({}), "needs a line"),
            (
                json!([{ "name": "a", "points": [[0, 1], [1, 1]] }]),
                json!({ "log": "x" }),
                "no 0",
            ),
        ] {
            let err = format!("{:#}", chart(lines, args).unwrap_err());
            assert!(err.contains(wanted), "{err}");
        }
    }
}

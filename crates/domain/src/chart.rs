//! A line chart as data: what is on it, and where its axes get their numbers.

use thiserror::Error;

/// Panels under each other that share the axis across. Things that are counted
/// in different units never share a panel.
#[derive(Debug, Clone, PartialEq)]
pub struct Chart {
    pub title: Option<String>,
    /// What the axis across shows, such as `Time`.
    pub across: String,
    pub unit: String,
    pub scale: Scale,
    pub panels: Vec<Panel>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Panel {
    pub name: String,
    pub unit: String,
    pub scale: Scale,
    pub lines: Vec<Line>,
    pub levels: Vec<Level>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub name: String,
    pub points: Vec<(f64, f64)>,
}

/// A limit that the lines are looked at against.
#[derive(Debug, Clone, PartialEq)]
pub struct Level {
    pub name: String,
    pub course: Course,
}

/// How high a limit is from one side of the chart to the other.
#[derive(Debug, Clone, PartialEq)]
pub enum Course {
    /// The same everywhere.
    Flat(f64),
    /// Another one from place to place, and between two pieces there is none.
    Pieces(Vec<Vec<(f64, f64)>>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scale {
    Linear,
    Logarithmic,
}

/// As many as there are colours that stay apart for everybody.
pub const MOST_LINES: usize = 8;

#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[error("{0}")]
pub struct ChartError(pub String);

impl Level {
    pub fn flat(name: impl Into<String>, value: f64) -> Self {
        Self {
            name: name.into(),
            course: Course::Flat(value),
        }
    }

    fn values(&self) -> impl Iterator<Item = f64> + '_ {
        let (flat, pieces) = match &self.course {
            Course::Flat(value) => (Some(*value), &[][..]),
            Course::Pieces(pieces) => (None, pieces.as_slice()),
        };
        let bent = pieces.iter().flatten().map(|point| point.1);
        flat.into_iter().chain(bent)
    }

    fn places(&self) -> impl Iterator<Item = f64> + '_ {
        let pieces = match &self.course {
            Course::Flat(_) => &[][..],
            Course::Pieces(pieces) => pieces.as_slice(),
        };
        pieces.iter().flatten().map(|point| point.0)
    }
}

impl Chart {
    pub fn over_time(title: Option<String>, panels: Vec<Panel>) -> Self {
        Self {
            title,
            across: "Time".into(),
            unit: "s".into(),
            scale: Scale::Linear,
            panels,
        }
    }

    pub fn over_frequency(title: Option<String>, panels: Vec<Panel>) -> Self {
        Self {
            title,
            across: "Frequency".into(),
            unit: "Hz".into(),
            scale: Scale::Logarithmic,
            panels,
        }
    }

    /// Itself, when it can be drawn.
    pub fn drawable(self) -> Option<Self> {
        self.check().is_ok().then_some(self)
    }

    /// Whether it can be drawn.
    pub fn check(&self) -> Result<(), ChartError> {
        let refuse = |text: String| Err(ChartError(text));
        let lines = self.panels.iter().map(|panel| panel.lines.len());
        let lines: usize = lines.sum();
        if lines == 0 {
            return refuse("a chart needs a line".into());
        }
        if lines > MOST_LINES {
            return refuse(format!(
                "{lines} lines cannot be told apart; draw at most {MOST_LINES}, or more than one chart"
            ));
        }
        for panel in &self.panels {
            for line in &panel.lines {
                let name = &line.name;
                if line.points.len() < 2 {
                    return refuse(format!("{name} has fewer than two points"));
                }
                for (x, y) in &line.points {
                    if !(x.is_finite() && y.is_finite()) {
                        return refuse(format!("{name} has a point that is not a number"));
                    }
                    if !(self.scale.shows(*x) && panel.scale.shows(*y)) {
                        return refuse(format!(
                            "{name} goes through [{x:e}, {y:e}], and a logarithmic axis has no 0 and nothing below it"
                        ));
                    }
                }
            }
            for level in &panel.levels {
                let is_shown = |scale: Scale, value: f64| value.is_finite() && scale.shows(value);
                if !(level.values().all(|value| is_shown(panel.scale, value))
                    && level.places().all(|place| is_shown(self.scale, place)))
                {
                    return refuse(format!("the level {} is not on the axis", level.name));
                }
            }
        }
        let (from, to) = self.ends();
        if from >= to {
            return refuse("all points are above each other".into());
        }
        Ok(())
    }

    /// The first and the last place across that a line or a limit has.
    pub fn ends(&self) -> (f64, f64) {
        let lines = self.panels.iter().flat_map(|panel| &panel.lines);
        let lines = lines.flat_map(|line| line.points.iter().map(|point| point.0));
        let levels = self.panels.iter().flat_map(|panel| &panel.levels);
        range(lines.chain(levels.flat_map(Level::places)))
    }
}

impl Panel {
    /// The axis with room for each line and level.
    pub fn axis(&self) -> Axis {
        let lines = self.lines.iter();
        let values = lines.flat_map(|line| line.points.iter().map(|point| point.1));
        let (low, high) = range(values.chain(self.levels.iter().flat_map(Level::values)));
        Axis::around(low, high, self.scale, &self.unit)
    }
}

fn range(values: impl Iterator<Item = f64>) -> (f64, f64) {
    values.fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), value| {
        (low.min(value), high.max(value))
    })
}

impl Scale {
    fn shows(self, value: f64) -> bool {
        self == Self::Linear || value > 0.0
    }

    fn of(self, value: f64) -> f64 {
        match self {
            Self::Linear => value,
            Self::Logarithmic => value.log10(),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Axis {
    pub from: f64,
    pub to: f64,
    pub scale: Scale,
    /// With the prefix that the numbers leave out: `mV`.
    pub unit: String,
    pub ticks: Vec<Tick>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Tick {
    pub value: f64,
    pub text: String,
}

/// About so many numbers on a linear axis.
const TICKS: f64 = 5.0;

impl Axis {
    /// An axis that begins and ends exactly there.
    pub fn exactly(from: f64, to: f64, scale: Scale, unit: &str) -> Self {
        match scale {
            Scale::Linear => Self::linear(from, to, unit),
            Scale::Logarithmic => Self::logarithmic(from, to, unit),
        }
    }

    /// An axis from one round number to another with all values between them.
    pub fn around(low: f64, high: f64, scale: Scale, unit: &str) -> Self {
        match scale {
            Scale::Linear => {
                let (low, high) = roomy(low, high);
                let step = step(low, high);
                // A value that nobody sees above a tick needs no other tick.
                let from = (low / step + 0.01).floor() * step;
                let to = (high / step - 0.01).ceil() * step;
                Self::linear(from, to, unit)
            }
            Scale::Logarithmic => {
                let from = decade_step(low, f64::floor);
                let mut to = decade_step(high, f64::ceil);
                if to <= from * (1.0 + 1e-9) {
                    to = from * 10.0;
                }
                Self::logarithmic(from, to, unit)
            }
        }
    }

    fn linear(from: f64, to: f64, unit: &str) -> Self {
        let step = step(from, to);
        let (factor, prefix) = prefix(from.abs().max(to.abs()), unit);
        let digits = (-(step / factor * (1.0 + 1e-9)).log10().floor()).clamp(0.0, 9.0) as usize;
        let first = (from / step - 1e-6).ceil() as i64;
        let last = (to / step + 1e-6).floor() as i64;
        let ticks = (first..=last).map(|index| {
            let value = index as f64 * step;
            let text = format!("{:.digits$}", value / factor);
            Tick { value, text }
        });
        Self {
            from,
            to,
            scale: Scale::Linear,
            ticks: ticks.collect(),
            unit: format!("{prefix}{unit}"),
        }
    }

    fn logarithmic(from: f64, to: f64, unit: &str) -> Self {
        let decades = (to / from).log10();
        let steps: &[f64] = if decades > 2.5 {
            &[1.0]
        } else {
            &[1.0, 2.0, 5.0]
        };
        let every = (decades / 10.0).ceil().max(1.0) as i32;
        let mut ticks = Vec::new();
        for decade in from.log10().floor() as i32..=to.log10().ceil() as i32 {
            if decade % every != 0 {
                continue;
            }
            let values = steps.iter().map(|step| step * 10f64.powi(decade));
            let inside =
                values.filter(|value| *value >= from * 0.999_999 && *value <= to * 1.000_001);
            ticks.extend(inside.map(|value| {
                let (factor, prefix) = prefix(value, unit);
                Tick {
                    value,
                    text: format!("{}{prefix}", rounded(value / factor)),
                }
            }));
        }
        Self {
            from,
            to,
            scale: Scale::Logarithmic,
            ticks,
            unit: unit.to_string(),
        }
    }

    /// How far along a value lies, from 0 to 1.
    pub fn share(&self, value: f64) -> f64 {
        let [from, to, value] = [self.from, self.to, value].map(|own| self.scale.of(own));
        (value - from) / (to - from)
    }
}

/// A line that stays at one value gets some room around it. One that starts not
/// far above 0, for its height, is shown with the 0.
fn roomy(low: f64, high: f64) -> (f64, f64) {
    let size = low.abs().max(high.abs());
    if high - low <= size * 1e-6 {
        let room = if size > 0.0 { size * 0.1 } else { 1.0 };
        return (low - room, high + room);
    }
    if low > 0.0 && low < high / 2.0 {
        return (0.0, high);
    }
    if high < 0.0 && high > low / 2.0 {
        return (low, 0.0);
    }
    (low, high)
}

/// 1, 2, or 5 of some decade.
fn step(from: f64, to: f64) -> f64 {
    let raw = (to - from) / TICKS;
    let decade = 10f64.powf(raw.log10().floor());
    let factor = match raw / decade {
        own if own < 1.5 => 1.0,
        own if own < 3.5 => 2.0,
        own if own < 7.5 => 5.0,
        _ => 10.0,
    };
    factor * decade
}

/// The next 1, 2, or 5 of a decade in the direction that `round` takes.
fn decade_step(value: f64, round: fn(f64) -> f64) -> f64 {
    let decade = 10f64.powf(value.log10().floor());
    let steps = [1.0, 2.0, 5.0, 10.0].map(|step| step * decade);
    let is_up = round(0.5) > 0.5;
    let near = |step: &&f64| match is_up {
        true => **step >= value * 0.999_999,
        false => **step <= value * 1.000_001,
    };
    let found = match is_up {
        true => steps.iter().find(near),
        false => steps.iter().rev().find(near),
    };
    found.copied().unwrap_or(value)
}

/// Units that nobody writes a prefix before have none here.
fn prefix(value: f64, unit: &str) -> (f64, &'static str) {
    const PREFIXES: [(f64, &str); 9] = [
        (1e9, "G"),
        (1e6, "M"),
        (1e3, "k"),
        (1.0, ""),
        (1e-3, "m"),
        (1e-6, "µ"),
        (1e-9, "n"),
        (1e-12, "p"),
        (1e-15, "f"),
    ];
    let takes_one = matches!(
        unit,
        "V" | "A" | "W" | "s" | "Hz" | "Ω" | "F" | "H" | "J" | "W/m²" | "V/m"
    );
    if !takes_one || value == 0.0 {
        return (1.0, "");
    }
    let found = PREFIXES
        .iter()
        .find(|(factor, _)| value.abs() >= factor * 0.999_999);
    *found.unwrap_or(&PREFIXES[PREFIXES.len() - 1])
}

/// Three digits, without zeros at the end.
fn rounded(value: f64) -> String {
    if value == 0.0 {
        return "0".into();
    }
    let digits = (2.0 - value.abs().log10().floor()).clamp(0.0, 9.0) as usize;
    let text = format!("{value:.digits$}");
    match text.contains('.') {
        true => text.trim_end_matches('0').trim_end_matches('.').to_string(),
        false => text,
    }
}

/// A value for a label: `30.9 V`, `1.2 mA`.
pub fn labelled(value: f64, unit: &str) -> String {
    let (factor, prefix) = prefix(value, unit);
    let gap = if unit.is_empty() { "" } else { " " };
    format!("{}{gap}{prefix}{unit}", rounded(value / factor))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(axis: &Axis) -> Vec<&str> {
        axis.ticks.iter().map(|tick| &*tick.text).collect()
    }

    #[test]
    fn a_linear_axis_ends_at_round_numbers() {
        let axis = Axis::around(0.0, 30.93, Scale::Linear, "V");
        assert_eq!(texts(&axis), ["0", "5", "10", "15", "20", "25", "30", "35"]);
        assert_eq!((axis.from, axis.to, &*axis.unit), (0.0, 35.0, "V"));
        let axis = Axis::around(-0.0012, 0.0031, Scale::Linear, "A");
        assert_eq!(texts(&axis), ["-2", "-1", "0", "1", "2", "3", "4"]);
        assert_eq!(axis.unit, "mA");
        // A ripple is seen from near.
        let axis = Axis::around(11.98, 12.03, Scale::Linear, "V");
        assert_eq!(axis.ticks[0].text, "11.98");
        // From not far above 0, the 0 belongs to it.
        assert_eq!(Axis::around(3.0, 20.0, Scale::Linear, "V").from, 0.0);
        let axis = Axis::around(12.0, 12.0, Scale::Linear, "V");
        assert!(axis.from < 12.0 && axis.to > 12.0, "{axis:?}");
        let axis = Axis::around(0.0, 0.0, Scale::Linear, "V");
        assert!(axis.from < 0.0 && axis.to > 0.0, "{axis:?}");
    }

    #[test]
    fn an_axis_may_end_exactly_where_the_time_does() {
        let axis = Axis::exactly(0.0, 173e-6, Scale::Linear, "s");
        assert_eq!((axis.to, &*axis.unit), (173e-6, "µs"));
        assert_eq!(axis.ticks.last().unwrap().text, "160");
        assert!((axis.share(86.5e-6) - 0.5).abs() < 1e-12);
    }

    #[test]
    fn a_logarithmic_axis_has_decades() {
        let axis = Axis::exactly(1e3, 1e7, Scale::Logarithmic, "Hz");
        assert_eq!(texts(&axis), ["1k", "10k", "100k", "1M", "10M"]);
        assert!((axis.share(1e5) - 0.5).abs() < 1e-12);
        let axis = Axis::around(0.03, 0.7, Scale::Logarithmic, "Ω");
        assert_eq!(texts(&axis), ["20m", "50m", "100m", "200m", "500m", "1"]);
        let axis = Axis::around(2.0, 2.0, Scale::Logarithmic, "Ω");
        assert!(axis.to > axis.from, "{axis:?}");
        let axis = Axis::around(1e-12, 1e12, Scale::Logarithmic, "Ω");
        assert!(axis.ticks.len() <= 10, "{:?}", texts(&axis));
    }

    #[test]
    fn a_limit_that_ends_beyond_the_lines_makes_the_chart_wider() {
        let mut panel = Panel {
            name: "Level".into(),
            unit: "dBµV".into(),
            scale: Scale::Linear,
            lines: vec![Line {
                name: "trace".into(),
                points: vec![(2e5, 40.0), (1e6, 50.0)],
            }],
            levels: vec![Level {
                name: "limit".into(),
                course: Course::Pieces(vec![
                    vec![(1.5e5, 66.0), (5e5, 56.0)],
                    vec![(5e6, 60.0), (3e7, 60.0)],
                ]),
            }],
        };
        let own = Chart::over_frequency(None, vec![panel.clone()]);
        assert_eq!((own.ends(), own.check()), ((1.5e5, 3e7), Ok(())));
        let axis = own.panels[0].axis();
        assert!(axis.from <= 40.0 && axis.to >= 66.0, "{axis:?}");
        panel.levels[0].course = Course::Pieces(vec![vec![(0.0, 66.0), (5e5, 56.0)]]);
        assert_eq!(Chart::over_frequency(None, vec![panel]).drawable(), None);
    }

    #[test]
    fn labels_have_three_digits() {
        assert_eq!(labelled(30.928, "V"), "30.9 V");
        assert_eq!(labelled(0.00125, "A"), "1.25 mA");
        assert_eq!(labelled(-3.0, "dB"), "-3 dB");
        assert_eq!(labelled(0.012, "dB"), "0.012 dB");
        assert_eq!(labelled(0.0125, "W/m²"), "12.5 mW/m²");
        assert_eq!(labelled(0.0, "V"), "0 V");
        assert_eq!(labelled(1500.0, "Hz"), "1.5 kHz");
    }

    #[test]
    fn what_cannot_be_drawn_is_refused() {
        let line = |points: &[(f64, f64)]| Line {
            name: "A".into(),
            points: points.to_vec(),
        };
        let chart = |lines, scale| Chart {
            title: None,
            across: "Time".into(),
            unit: "s".into(),
            scale: Scale::Linear,
            panels: vec![Panel {
                name: "Voltage".into(),
                unit: "V".into(),
                scale,
                lines,
                levels: Vec::new(),
            }],
        };
        let good = line(&[(0.0, 0.0), (1.0, 1.0)]);
        assert!(chart(vec![good.clone()], Scale::Linear).check().is_ok());
        for (lines, scale, wanted) in [
            (vec![], Scale::Linear, "needs a line"),
            (vec![good.clone(); 9], Scale::Linear, "told apart"),
            (vec![good], Scale::Logarithmic, "logarithmic"),
            (vec![line(&[(0.0, 0.0)])], Scale::Linear, "two points"),
            (
                vec![line(&[(1.0, 0.0), (1.0, 2.0)])],
                Scale::Linear,
                "above each other",
            ),
            (
                vec![line(&[(1.0, f64::NAN), (2.0, 2.0)])],
                Scale::Linear,
                "not a number",
            ),
        ] {
            let err = chart(lines, scale).check().unwrap_err().to_string();
            assert!(err.contains(wanted), "{err}");
        }
    }
}

//! Clock nets: total length, distance from connectors they do not serve, and
//! share of the route on outer layers.

use std::collections::BTreeMap;

use pcbcraft_domain::geometry::{segment_distance, Point};
use serde::Deserialize;
use serde_json::{json, Value};

use super::classify::is_connector;
use super::model::{Model, Part, Track};
use super::nets::{is_outer, net_has_token};
use super::{finish, lambda_mm, number_schema, object_schema, string_list_schema, tokens};
use crate::ports::{Finding, TestStatus};
use crate::validate::validator::Line;

/// How far a clock keeps from a connector it does not serve: this share of the
/// shorter side of the board, and at most [`CONNECTOR_MM`].
const CONNECTOR_SHARE: f64 = 0.2;
const CONNECTOR_MM: f64 = 10.0;

/// Speed of light in mm/ns.
const C_MM_PER_NS: f64 = 299.792_458;

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Settings {
    max_length_mm: f64,
    /// Omitted: see [`connector_reach`].
    connector_mm: Option<f64>,
    outer_fraction: f64,
    pub(super) nets: Vec<String>,
    /// When set, the limit is also capped at λ/20 of the 5th harmonic.
    #[serde(rename = "frequencyMHz", alias = "frequencyMhz")]
    frequency_mhz: Option<f64>,
    /// When set, the limit is also capped at the length whose round trip
    /// equals the edge: tr · c / (2 · √εr).
    rise_time_ns: Option<f64>,
    epsilon_r: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            max_length_mm: 100.0,
            connector_mm: None,
            outer_fraction: 0.5,
            nets: tokens(&[
                "CLK", "CLOCK", "SCLK", "MCLK", "BCLK", "REFCLK", "SCK", "XTAL", "OSC", "XIN",
                "XOUT",
            ]),
            frequency_mhz: None,
            rise_time_ns: None,
            epsilon_r: 4.4,
        }
    }
}

pub(super) fn schema() -> Value {
    object_schema(json!({
        "maxLengthMm": number_schema(),
        "connectorMm": number_schema(),
        "outerFraction": { "type": "number", "minimum": 0, "maximum": 1 },
        "nets": string_list_schema(),
        "frequencyMHz": { "type": "number", "exclusiveMinimum": 0 },
        "riseTimeNs": { "type": "number", "exclusiveMinimum": 0 },
        "epsilonR": { "type": "number", "exclusiveMinimum": 0 }
    }))
}

/// Clock-net tokens with default settings, for checks that treat clocks as aggressors.
pub(super) fn clock_tokens() -> Vec<String> {
    Settings::default().nets
}

/// One clock net: how much of it there is, and where it comes near connectors.
#[derive(Default)]
struct Clock<'a> {
    length: f64,
    outer: f64,
    /// The longest track, one on an outer layer before any other.
    longest: Option<&'a Track>,
    /// Per connector, the closest pass and its place.
    passes: BTreeMap<&'a str, (f64, Point)>,
}

pub(super) fn run(model: &Model<'_>, settings: &Settings) -> Line {
    const NAME: &str = "clock-routing";
    let limit = match length_limit(settings) {
        Ok(limit) => limit,
        Err(message) => return finish(NAME, vec![Finding::new(TestStatus::Failed, message)]),
    };
    let reach = settings
        .connector_mm
        .unwrap_or_else(|| connector_reach(model));
    let limits = Limits {
        length: limit,
        reach,
        outer: (model.board.copper_layers.len() > 2).then_some(settings.outer_fraction),
    };
    let findings = clocks(model, settings, reach)
        .into_iter()
        .filter_map(|(net, clock)| clock.finding(net, &limits))
        .collect();
    finish(NAME, findings)
}

/// A small board has no room for the distance a large one can keep.
fn connector_reach(model: &Model<'_>) -> f64 {
    model.outline.map_or(CONNECTOR_MM, |outline| {
        (outline.width().min(outline.height()) * CONNECTOR_SHARE).min(CONNECTOR_MM)
    })
}

fn clocks<'a>(
    model: &'a Model<'_>,
    settings: &Settings,
    reach: f64,
) -> BTreeMap<&'a str, Clock<'a>> {
    let connectors: Vec<&Part> = model
        .parts
        .iter()
        .filter(|part| is_connector(part))
        .collect();
    let mut found: BTreeMap<&str, Clock> = BTreeMap::new();
    for track in &model.tracks {
        if net_has_token(&track.net, &settings.nets) {
            found
                .entry(&track.net)
                .or_default()
                .add(track, &connectors, reach);
        }
    }
    found
}

/// What a clock is measured against.
struct Limits {
    length: f64,
    reach: f64,
    /// `None` on a board without inner layers.
    outer: Option<f64>,
}

impl<'a> Clock<'a> {
    fn add(&mut self, track: &'a Track, connectors: &[&'a Part], reach: f64) {
        self.length += track.length;
        if is_outer(&track.layer) {
            self.outer += track.length;
        }
        let rank = |track: &Track| (is_outer(&track.layer), track.length);
        if self
            .longest
            .is_none_or(|longest| rank(track) > rank(longest))
        {
            self.longest = Some(track);
        }
        for connector in connectors {
            // The clock has to reach a connector it is routed to.
            if connector.pads.iter().any(|pad| pad.net == track.net) {
                continue;
            }
            let pass = connector
                .pads
                .iter()
                .map(|pad| segment_distance(pad.at, pad.at, track.a, track.b))
                .min_by(|left, right| left.0.total_cmp(&right.0))
                .filter(|(gap, _)| gap + 1e-6 < reach);
            let Some(pass) = pass else { continue };
            let closest = self.passes.entry(&connector.reference).or_insert(pass);
            if pass.0 < closest.0 {
                *closest = pass;
            }
        }
    }

    /// Everything wrong with the net in one finding. Its place and numbers are
    /// those of the first thing the text names.
    fn finding(&self, net: &str, limits: &Limits) -> Option<Finding> {
        let mut found: Vec<Finding> = Vec::new();
        found.extend(self.closest_pass(limits.reach));
        let middle = |track: &Track| {
            Point::new((track.a.x + track.b.x) / 2.0, (track.a.y + track.b.y) / 2.0)
        };
        let along = |text: String, value: f64, limit: f64, unit: &'static str| {
            let finding = Finding::new(TestStatus::Warning, text).measured(value, limit, unit);
            match self.longest {
                Some(track) => finding.on(&track.layer).at(middle(track)),
                None => finding,
            }
        };
        if self.length + 1e-6 > limits.length {
            let text = format!(
                "is {:.1} mm of clock routing, past {:.1} mm",
                self.length, limits.length
            );
            found.push(along(text, self.length, limits.length, "mm"));
        }
        let share = self.outer / self.length.max(1e-6);
        if let Some(limit) = limits.outer.filter(|limit| share + 1e-9 > *limit) {
            let text = format!("has {:.0}% of its length on an outer layer", share * 100.0);
            found.push(along(text, share * 100.0, limit * 100.0, "%"));
        }
        let text: Vec<&str> = found.iter().map(|finding| finding.text.as_str()).collect();
        let text = format!("{net} {}", text.join("; "));
        let worst = found.into_iter().next()?;
        Some(Finding { text, ..worst }.net(net))
    }

    fn closest_pass(&self, reach: f64) -> Option<Finding> {
        let mut passes: Vec<(&str, f64, Point)> = self
            .passes
            .iter()
            .map(|(connector, (gap, at))| (*connector, *gap, *at))
            .collect();
        passes.sort_by(|left, right| left.1.total_cmp(&right.1));
        let ((connector, gap, at), others) = passes.split_first()?;
        let others: Vec<&str> = others.iter().map(|(connector, ..)| *connector).collect();
        let also = match others.is_empty() {
            true => String::new(),
            false => format!(" (and near {})", others.join(", ")),
        };
        let text = format!(
            "passes {gap:.1} mm from {connector}, under {reach:.1} mm, near {:.2},{:.2}{also}",
            at.x, at.y
        );
        Some(
            Finding::new(TestStatus::Warning, text)
                .part(connector)
                .at(*at)
                .measured(*gap, reach, "mm"),
        )
    }
}

/// The smallest of `maxLengthMm`, λ/20 at five times `frequencyMHz`, and the
/// rise-time critical length.
fn length_limit(settings: &Settings) -> Result<f64, String> {
    if settings.epsilon_r <= 0.0 {
        return Err("epsilonR must be positive".into());
    }
    let mut limit = settings.max_length_mm;
    if let Some(mhz) = settings.frequency_mhz {
        let lambda = lambda_mm(5.0 * mhz, settings.epsilon_r)
            .ok_or_else(|| "frequencyMHz must be positive".to_string())?;
        limit = limit.min(lambda / 20.0);
    }
    if let Some(rise) = settings.rise_time_ns {
        if rise <= 0.0 {
            return Err("riseTimeNs must be positive".into());
        }
        limit = limit.min(rise * C_MM_PER_NS / (2.0 * settings.epsilon_r.sqrt()));
    }
    Ok(limit)
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use crate::ports::TestStatus;
    use pcbcraft_domain::geometry::{rectangle, BoardGeometry, Point, Shape};
    use serde_json::json;

    fn clock(length: f64) -> BoardGeometry {
        let mut board = quiet();
        board
            .shapes
            .push(track("SPI_CLK", "F.Cu", Point::new(2.0, 20.0), length, 0.2));
        board
    }

    #[test]
    fn a_long_clock_is_a_warning() {
        let lines = run(&clock(120.0), &spec_only());
        assert_eq!(line(&lines, "clock-routing").status, TestStatus::Warning);
    }

    #[test]
    fn a_clock_frequency_limits_length_to_a_twentieth_of_the_fifth_harmonic() {
        let board = clock(95.0);
        let lines = run(&board, &spec_only());
        assert_eq!(line(&lines, "clock-routing").status, TestStatus::Passed);
        let lines = run(
            &board,
            &spec_with("clock-routing", json!({ "frequencyMHz": 16 })),
        );
        let found = line(&lines, "clock-routing");
        assert_eq!(found.status, TestStatus::Warning);
        assert!(
            found.texts()[0].ends_with("past 89.3 mm"),
            "{:?}",
            found.details
        );
    }

    #[test]
    fn a_rise_time_limits_length_with_the_configured_permittivity() {
        let board = clock(80.0);
        let lines = run(
            &board,
            &spec_with("clock-routing", json!({ "riseTimeNs": 1.0 })),
        );
        let found = line(&lines, "clock-routing");
        assert_eq!(found.status, TestStatus::Warning);
        assert!(
            found.texts()[0].ends_with("past 71.5 mm"),
            "{:?}",
            found.details
        );
        let lines = run(
            &board,
            &spec_with(
                "clock-routing",
                json!({ "riseTimeNs": 1.0, "epsilonR": 3.0 }),
            ),
        );
        assert_eq!(line(&lines, "clock-routing").status, TestStatus::Passed);
        let lines = run(
            &board,
            &spec_with("clock-routing", json!({ "riseTimeNs": -1 })),
        );
        assert_eq!(line(&lines, "clock-routing").status, TestStatus::Failed);
    }

    #[test]
    fn a_connector_is_named_once_and_only_when_the_clock_does_not_end_there() {
        let mut board = clock(20.0);
        board
            .shapes
            .push(track("SPI_CLK", "F.Cu", Point::new(22.0, 20.0), 20.0, 0.2));
        for (index, x) in [10.0, 30.0].into_iter().enumerate() {
            board.shapes.extend(numbered_pad(
                "J1",
                &index.to_string(),
                "SDA",
                Point::new(x, 23.0),
                &["F.Cu"],
            ));
        }
        board
            .shapes
            .push(pad("J2", "SPI_CLK", Point::new(42.0, 20.0)));
        board.shapes.push(pad("J2", "GND", Point::new(42.0, 22.0)));
        let lines = run(&board, &spec_only());
        let found = line(&lines, "clock-routing");
        assert_eq!(
            found.texts(),
            ["SPI_CLK passes 3.0 mm from J1, under 10.0 mm, near 10.00,21.50"]
        );
    }

    /// A two-pin connector that does not carry the clock.
    fn stranger(reference: &str, at: Point) -> [Shape; 2] {
        [
            pad(reference, "SDA", at),
            pad(reference, "GND", Point::new(at.x, at.y + 2.0)),
        ]
    }

    #[test]
    fn a_clock_with_several_faults_is_one_finding_with_its_worst_place() {
        let mut board = clock(120.0);
        board.copper_layers = four_layers();
        board.shapes.extend(stranger("J1", Point::new(20.0, 25.0)));
        board.shapes.extend(stranger("J2", Point::new(50.0, 23.0)));
        let lines = run(&board, &spec_only());
        let found = line(&lines, "clock-routing");
        assert_eq!(
            found.texts(),
            ["SPI_CLK passes 3.0 mm from J2, under 10.0 mm, near 50.00,21.50 (and near J1); is 120.0 mm of clock routing, past 100.0 mm; has 100% of its length on an outer layer"]
        );
        let worst = &found.details[0];
        assert_eq!(worst.net.as_deref(), Some("SPI_CLK"));
        assert_eq!(worst.reference.as_deref(), Some("J2"));
        assert_eq!(worst.at, Some([50.0, 21.5]));
        assert_eq!((worst.value, worst.limit), (Some(3.0), Some(10.0)));
    }

    #[test]
    fn the_connector_distance_shrinks_with_the_board_until_it_is_set() {
        let mut board = clock(20.0);
        board.shapes.extend(stranger("J1", Point::new(10.0, 27.0)));
        let status = |board: &BoardGeometry, spec| line(&run(board, &spec), "clock-routing").status;
        assert_eq!(status(&board, spec_only()), TestStatus::Warning);
        // A fifth of the 30 mm side is 6 mm.
        board.shapes[0] = edge_outline(rectangle(Point::new(20.0, 20.0), 60.0, 30.0));
        assert_eq!(status(&board, spec_only()), TestStatus::Passed);
        let set = spec_with("clock-routing", json!({ "connectorMm": 10 }));
        assert_eq!(status(&board, set), TestStatus::Warning);
    }
}

//! Clock nets: total length, distance from connectors they do not serve, and
//! what lies on an outer layer without a whole plane below it.

use std::collections::BTreeMap;

use pcbcraft_domain::geometry::{distance, segment_distance, Point};
use serde::Deserialize;
use serde_json::{json, Value};

use super::model::{Model, Part, Track, Zone};
use super::nets::{is_ground, is_outer, is_power};
use super::{finish, lambda_mm, number_schema, object_schema, string_list_schema, tokens};
use crate::ports::{Finding, TestStatus};
use crate::validate::validator::Line;

/// How far a clock keeps from a connector it does not serve: this share of the
/// shorter side of the board, and at most [`CONNECTOR_MM`].
const CONNECTOR_SHARE: f64 = 0.2;
const CONNECTOR_MM: f64 = 10.0;

/// Steps along a track, to see what lies below it.
const STEP_MM: f64 = 0.1;
/// Around its own vias and pads a clock has no plane below it, because they go
/// through a hole in the plane. So wide is that hole beside the copper.
const HOLE_IN_PLANE_MM: f64 = 0.3;
/// Less than this without a plane is the corner of a hole in it, and no gap.
const NO_GAP_MM: f64 = 0.3;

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
pub(in crate::validate) fn clock_tokens() -> Vec<String> {
    Settings::default().nets
}

/// One clock net: how much of it there is, and where it comes near connectors.
#[derive(Default)]
struct Clock<'a> {
    length: f64,
    /// What lies on each outer layer.
    outer: BTreeMap<&'a str, Outside<'a>>,
    /// The longest track, one on an outer layer before any other.
    longest: Option<&'a Track>,
    /// Per connector, the closest pass and its place.
    passes: BTreeMap<&'a str, (f64, Point)>,
}

/// The part of a clock that is on one outer layer.
#[derive(Default)]
struct Outside<'a> {
    length: f64,
    /// What a plane should lie below: all but the ends at vias and pads.
    open: f64,
    /// How much of that is above the pour of each net on the next layer.
    above: BTreeMap<&'a str, f64>,
}

impl Outside<'_> {
    /// How much has no plane below it. The plane is the net that lies below most
    /// of it: from one net to another the return current finds no way.
    fn bare(&self) -> f64 {
        let whole = self.above.values().copied().fold(0.0, f64::max);
        self.open - whole
    }
}

pub(super) fn run(model: &Model<'_>, settings: &Settings) -> Line {
    const NAME: &str = "clock-routing";
    let length = match length_limit(settings) {
        Ok(limit) => limit,
        Err(message) => return finish(NAME, vec![Finding::new(TestStatus::Failed, message)]),
    };
    let reach = settings
        .connector_mm
        .unwrap_or_else(|| connector_reach(model));
    let limits = |net: &str| Limits {
        length: match (
            settings.frequency_mhz,
            model.design.product.frequencies.get(net),
        ) {
            (None, Some(hertz)) => length.min(harmonic_length(hertz / 1e6, settings.epsilon_r)),
            _ => length,
        },
        reach,
        outer: (model.board.copper_layers.len() > 2).then_some(settings.outer_fraction),
    };
    let findings = clocks(model, settings, reach)
        .into_iter()
        .filter_map(|(net, clock)| clock.finding(net, &limits(net)))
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
    let connectors: Vec<&Part> = model.connectors().collect();
    let planes: Vec<(&str, Vec<&Zone>)> = ["F.Cu", "B.Cu"]
        .map(|layer| (layer, pours_below(model, layer)))
        .into();
    let mut found: BTreeMap<&str, Clock> = BTreeMap::new();
    for track in &model.tracks {
        if !model.is_clock(&track.net, &settings.nets) {
            continue;
        }
        let clock = found.entry(&track.net).or_default();
        clock.add(track, &connectors, reach);
        if let Some((layer, pours)) = planes.iter().find(|(layer, _)| *layer == track.layer) {
            let outside = clock.outer.entry(*layer).or_default();
            outside.add(track, pours, model);
        }
    }
    found
}

/// The ground and supply pours on the layer next to an outer one.
fn pours_below<'a>(model: &'a Model<'_>, outer: &str) -> Vec<&'a Zone<'a>> {
    let layers = &model.board.copper_layers;
    let next = match outer {
        "F.Cu" => layers.get(1),
        _ => layers.iter().rev().nth(1),
    };
    let zones = model.zones.iter();
    let own = zones.filter(|zone| Some(&zone.layer) == next);
    own.filter(|zone| is_ground(&zone.net) || is_power(&zone.net))
        .collect()
}

impl<'a> Outside<'a> {
    fn add(&mut self, track: &Track, pours: &[&'a Zone<'a>], model: &Model<'_>) {
        self.length += track.length;
        let own_holes: Vec<(Point, f64)> = model
            .barrels()
            .filter(|barrel| barrel.net == track.net)
            .map(|barrel| (barrel.at, barrel.radius + HOLE_IN_PLANE_MM))
            .collect();
        let steps = (track.length / STEP_MM).ceil().max(1.0) as usize;
        let each = track.length / steps as f64;
        for step in 0..steps {
            let share = (step as f64 + 0.5) / steps as f64;
            let at = Point::new(
                track.a.x + (track.b.x - track.a.x) * share,
                track.a.y + (track.b.y - track.a.y) * share,
            );
            if own_holes
                .iter()
                .any(|(hole, reach)| distance(*hole, at) < *reach)
            {
                continue;
            }
            self.open += each;
            let is_below = |zone: &&&Zone| {
                zone.window.contains_x(at.x)
                    && zone.window.contains_y(at.y)
                    && zone.segments().contains(at)
            };
            if let Some(zone) = pours.iter().find(is_below) {
                *self.above.entry(&zone.net).or_default() += each;
            }
        }
    }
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
        let outer: f64 = self.outer.values().map(|own| own.length).sum();
        let bare: f64 = self.outer.values().map(Outside::bare).sum();
        let share = outer / self.length.max(1e-6);
        let is_outside = limits.outer.is_some_and(|limit| share + 1e-9 > limit);
        if is_outside && bare > NO_GAP_MM {
            let text = format!(
                "has {:.0}% of its length on an outer layer, {bare:.1} mm of it without a whole plane below",
                share * 100.0
            );
            found.push(along(text, bare, NO_GAP_MM, "mm"));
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

/// λ/20 at the fifth harmonic. A longer line begins to be an antenna for it.
fn harmonic_length(mhz: f64, epsilon_r: f64) -> f64 {
    lambda_mm(5.0 * mhz, epsilon_r).map_or(f64::INFINITY, |lambda| lambda / 20.0)
}

/// The smallest of `maxLengthMm`, λ/20 at five times `frequencyMHz`, and the
/// rise-time critical length.
fn length_limit(settings: &Settings) -> Result<f64, String> {
    if settings.epsilon_r <= 0.0 {
        return Err("epsilonR must be positive".into());
    }
    let mut limit = settings.max_length_mm;
    if let Some(mhz) = settings.frequency_mhz {
        if mhz <= 0.0 {
            return Err("frequencyMHz must be positive".into());
        }
        limit = limit.min(harmonic_length(mhz, settings.epsilon_r));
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
    use super::super::model::Design;
    use super::super::test_support::*;
    use crate::ports::TestStatus;
    use crate::product::Port;
    use pcbcraft_domain::geometry::{rectangle, BoardGeometry, Point, Shape};
    use serde_json::json;

    #[test]
    fn a_clock_may_pass_a_button_and_not_a_cable() {
        let mut board = clock(30.0);
        board.shapes.push(pad("SW1", "KEY", Point::new(10.0, 21.0)));
        let found = |cable: Option<f64>| {
            let mut design = Design::default();
            let port = Port {
                cable,
                ..Port::default()
            };
            design.product.ports = Some([("SW1".to_string(), port)].into());
            let lines = run_with_design(&board, &design, &spec_only());
            line(&lines, "clock-routing").texts().join("; ")
        };
        assert_eq!(found(None), "");
        assert!(found(Some(2.0)).contains("SW1"), "{}", found(Some(2.0)));
    }

    #[test]
    fn a_net_whose_frequency_the_product_names_is_a_clock_with_its_own_limit() {
        let mut board = quiet();
        let own = track("PIXELS", "F.Cu", Point::new(20.0, 40.0), 60.0, 0.2);
        board.shapes.push(own);
        let found = |hertz: Option<f64>| {
            let mut design = Design::default();
            let own = hertz.map(|hertz| ("PIXELS".to_string(), hertz));
            design.product.frequencies.extend(own);
            let lines = run_with_design(&board, &design, &spec_only());
            line(&lines, "clock-routing").texts().join("; ")
        };
        assert_eq!(found(None), "");
        assert_eq!(found(Some(10e6)), "");
        let said = "PIXELS is 60.0 mm of clock routing, past 57.2 mm";
        assert_eq!(found(Some(25e6)), said);
    }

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
            ["SPI_CLK passes 3.0 mm from J2, under 10.0 mm, near 50.00,21.50 (and near J1); is 120.0 mm of clock routing, past 100.0 mm; has 100% of its length on an outer layer, 120.0 mm of it without a whole plane below"]
        );
        let worst = &found.details[0];
        assert_eq!(worst.net.as_deref(), Some("SPI_CLK"));
        assert_eq!(worst.reference.as_deref(), Some("J2"));
        assert_eq!(worst.at, Some([50.0, 21.5]));
        assert_eq!((worst.value, worst.limit), (Some(3.0), Some(10.0)));
    }

    /// A clock on the front of four layers, 60 mm long, with a hole at its end.
    fn above(planes: Vec<Shape>) -> Vec<String> {
        let mut board = clock(60.0);
        board.copper_layers = four_layers();
        board.shapes.extend(through_via(
            "SPI_CLK",
            Point::new(62.0, 20.0),
            &four_layers(),
        ));
        board.shapes.extend(planes);
        let lines = run(&board, &spec_only());
        let texts = line(&lines, "clock-routing").texts();
        texts.into_iter().map(str::to_string).collect()
    }

    #[test]
    fn a_clock_on_the_outside_is_good_above_a_whole_plane() {
        let whole = zone("GND", "In1.Cu", Point::new(50.0, 40.0), 100.0, 80.0);
        assert!(above(vec![whole]).is_empty());
        // The hole that its own via makes in the plane is no gap.
        let up_to_the_via = zone("GND", "In1.Cu", Point::new(30.6, 40.0), 61.8, 80.0);
        assert!(above(vec![up_to_the_via]).is_empty());
    }

    #[test]
    fn a_clock_on_the_outside_above_a_slot_or_two_planes_is_a_warning() {
        let half =
            |net: &str, x: f64, width: f64| zone(net, "In1.Cu", Point::new(x, 40.0), width, 80.0);
        let slot = above(vec![half("GND", 15.0, 30.0), half("GND", 66.0, 68.0)]);
        assert_eq!(
            slot,
            ["SPI_CLK has 100% of its length on an outer layer, 2.0 mm of it without a whole plane below"]
        );
        let two = above(vec![half("GND", 25.0, 50.0), half("+3V3", 75.0, 50.0)]);
        assert!(two[0].contains("11.4 mm of it"), "{two:?}");
        // A plane of another layer is no plane below.
        let deep = zone("GND", "In2.Cu", Point::new(50.0, 40.0), 100.0, 80.0);
        assert!(above(vec![deep])[0].contains("mm of it without"));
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

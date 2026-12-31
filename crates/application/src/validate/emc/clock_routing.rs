//! Clock nets: total length, distance from connectors they do not serve, and
//! what of them has no whole plane beside it. That last one is asked about fast
//! pairs too.

use std::collections::{BTreeMap, HashMap};

use pcbcraft_domain::geometry::{distance, segment_distance, Point};
use serde::Deserialize;
use serde_json::{json, Value};

use super::model::{Model, Part, Track, Zone};
use super::nets::{is_ground, is_outer};
use super::{
    finish, lambda_mm, looked_at, number_schema, object_schema, string_list_schema, tokens,
};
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
/// Less than this without a plane is the edge of a hole in it, and no gap.
const NO_GAP_MM: f64 = 0.3;
/// The clearance around a via or a pad of another net may take the plane away for
/// this long, when the return current goes around it this near beside the track.
const ROUND_MM: f64 = 1.0;
/// A step this much farther on is on another track.
const NEXT_STEP: f64 = 2.5;

/// Speed of light in mm/ns.
const C_MM_PER_NS: f64 = 299.792_458;

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Settings {
    max_length_mm: f64,
    /// Omitted: see [`connector_reach`].
    connector_mm: Option<f64>,
    /// A clock with less of its length than this on the outer layers may lie
    /// above a gap there.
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
            outer_fraction: 0.0,
            nets: tokens(&[
                "CLK", "CLOCK", "SCK", "MCK", "BCK", "TCK", "XTAL", "OSC", "XIN", "XOUT",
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
    ways: Ways<'a>,
    /// The longest track, one on an outer layer before any other.
    longest: Option<&'a Track>,
    /// Per connector, the closest pass and its place.
    passes: BTreeMap<&'a str, (f64, Point)>,
}

/// What a net has on each layer, in small steps.
#[derive(Default)]
struct Ways<'a>(BTreeMap<&'a str, Vec<Step<'a>>>);

/// A piece of a track that a plane should lie beside: all but the ends at vias
/// and pads.
struct Step<'a> {
    at: Point,
    mm: f64,
    /// The pours above and below it, by their layer and net.
    beside: Vec<(&'a str, &'a str)>,
}

/// What of a net has no whole plane beside it.
#[derive(Clone, Copy, Default)]
struct Bare {
    mm: f64,
    /// The longest piece, and its middle.
    longest: Option<(f64, Point)>,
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
        length: match (settings.frequency_mhz, model.hertz(net)) {
            (None, Some(hertz)) => length.min(harmonic_length(hertz / 1e6, settings.epsilon_r)),
            _ => length,
        },
        reach,
        outer: settings.outer_fraction,
    };
    let planes = Planes::of(model);
    let clocks = clocks(model, settings, reach, &planes);
    let note = looked_at(
        clocks.keys().copied(),
        "clocks",
        "no net is called like a clock, and product.frequencies names none",
    );
    let (pairs, over_gaps) = fast_pairs(model, settings, &planes);
    let mut notes = vec![note];
    if !pairs.is_empty() {
        let what = "fast pairs, looked at only for gaps of the plane";
        notes.push(looked_at(pairs, what, ""));
    }
    let own = clocks.into_iter();
    let own = own.filter_map(|(net, clock)| clock.finding(net, &limits(net), &planes));
    let findings = own.chain(over_gaps).collect();
    Line {
        notes,
        ..finish(NAME, findings)
    }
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
    planes: &Planes<'a>,
) -> BTreeMap<&'a str, Clock<'a>> {
    let connectors: Vec<&Part> = model.connectors().collect();
    let mut found: BTreeMap<&str, Clock> = BTreeMap::new();
    for track in &model.tracks {
        if !model.is_clock(&track.net, &settings.nets) {
            continue;
        }
        let clock = found.entry(&track.net).or_default();
        clock.add(track, &connectors, reach);
        clock.ways.add(track, planes);
    }
    found
}

/// The pairs of USB, HDMI, and the like that are no clocks, and those of them
/// that run where no whole plane is.
fn fast_pairs<'a>(
    model: &'a Model<'_>,
    settings: &Settings,
    planes: &Planes<'a>,
) -> (Vec<&'a str>, Vec<Finding>) {
    let is_no_clock = |[net, _]: &[&str; 2]| !model.is_clock(net, &settings.nets);
    let pairs: Vec<[&str; 2]> = model.fast_pairs().filter(is_no_clock).collect();
    let halves: HashMap<&str, usize> = pairs
        .iter()
        .enumerate()
        .flat_map(|(index, own)| own.iter().map(move |net| (*net, index)))
        .collect();
    let mut ways: BTreeMap<(usize, &str), Ways> = BTreeMap::new();
    for track in &model.tracks {
        if let Some(index) = halves.get(track.net.as_str()) {
            let own = ways.entry((*index, &track.net)).or_default();
            own.add(track, planes);
        }
    }
    // One line for both halves, about the worse one.
    let mut worst: BTreeMap<usize, Bare> = BTreeMap::new();
    for ((index, _), own) in &ways {
        let bare = own.bare(true, planes);
        let so_far = worst.entry(*index).or_default();
        if bare.mm > so_far.mm {
            *so_far = bare;
        }
    }
    let findings = worst.into_iter().filter_map(|(index, bare)| {
        let [one, other] = pairs[index];
        let own = bare.finding(&format!("{one} and {other} run"))?;
        Some(own.net(one).other_net(other))
    });
    let names = pairs.iter().map(|[one, _]| *one).collect();
    (names, findings.collect())
}

fn is_within(zone: &Zone, at: Point) -> bool {
    zone.window.contains_x(at.x) && zone.window.contains_y(at.y) && zone.segments().contains(at)
}

/// The pours of ground and supplies next to each layer, and the holes that a net
/// makes in them with its own vias and pads.
struct Planes<'a> {
    beside: BTreeMap<&'a str, Vec<&'a Zone<'a>>>,
    holes: HashMap<&'a str, Vec<(Point, f64)>>,
}

impl<'a> Planes<'a> {
    fn of(model: &'a Model<'_>) -> Self {
        let layers = &model.board.copper_layers;
        let beside = layers.iter().enumerate().map(|(index, layer)| {
            let is_beside = |zone: &&Zone| {
                let own = layers.iter().position(|own| *own == zone.layer);
                own.is_some_and(|own| own.abs_diff(index) == 1)
            };
            let zones = model.zones.iter().filter(is_beside);
            let zones = zones.filter(|zone| is_ground(&zone.net) || model.is_power(&zone.net));
            (layer.as_str(), zones.collect())
        });
        let mut holes: HashMap<&str, Vec<(Point, f64)>> = HashMap::new();
        for barrel in model.barrels() {
            let own = (barrel.at, barrel.radius + HOLE_IN_PLANE_MM);
            holes.entry(&barrel.net).or_default().push(own);
        }
        Self {
            beside: beside.collect(),
            holes,
        }
    }

    /// Whether the plane goes on close beside a short piece without one, from
    /// before it to after it. It does so around a hole. Along a slot it does not,
    /// however narrow that is.
    fn goes_around(&self, layer: &str, plane: (&str, &str), piece: &[&Step]) -> bool {
        let [first, .., last] = piece else {
            return true;
        };
        let length = distance(first.at, last.at);
        if length > ROUND_MM {
            return false;
        }
        let zones: Vec<&&Zone> = self
            .beside
            .get(layer)
            .into_iter()
            .flatten()
            .filter(|zone| (zone.layer.as_str(), zone.net.as_str()) == plane)
            .collect();
        let along = Point::new(
            (last.at.x - first.at.x) / length.max(1e-9),
            (last.at.y - first.at.y) / length.max(1e-9),
        );
        let tenths = |mm: f64| (mm / STEP_MM).ceil() as i32;
        (1..=tenths(ROUND_MM)).any(|aside| {
            let aside = f64::from(aside) * STEP_MM;
            [aside, -aside].into_iter().any(|own| {
                // As far beyond both ends as it is beside, for a slot that is oblique.
                (0..=tenths(length + 2.0 * aside)).all(|step| {
                    let on = f64::from(step) * STEP_MM - aside;
                    let at = Point::new(
                        first.at.x + along.x * on - along.y * own,
                        first.at.y + along.y * on + along.x * own,
                    );
                    zones.iter().any(|zone| is_within(zone, at))
                })
            })
        })
    }
}

impl<'a> Ways<'a> {
    fn add(&mut self, track: &'a Track, planes: &Planes<'a>) {
        let zones = planes.beside.get(track.layer.as_str());
        let holes = planes.holes.get(track.net.as_str());
        let steps = (track.length / STEP_MM).ceil().max(1.0) as usize;
        let own = self.0.entry(&track.layer).or_default();
        for step in 0..steps {
            let share = (step as f64 + 0.5) / steps as f64;
            let at = Point::new(
                track.a.x + (track.b.x - track.a.x) * share,
                track.a.y + (track.b.y - track.a.y) * share,
            );
            let mut holes = holes.into_iter().flatten();
            if holes.any(|(hole, reach)| distance(*hole, at) < *reach) {
                continue;
            }
            let there = zones.into_iter().flatten();
            let there = there.filter(|zone| is_within(zone, at));
            own.push(Step {
                at,
                mm: track.length / steps as f64,
                beside: there
                    .map(|zone| (zone.layer.as_str(), zone.net.as_str()))
                    .collect(),
            });
        }
    }

    /// What has no whole plane beside it. On each layer the plane is the pour that
    /// lies beside most of the net: from one net to another the return current
    /// finds no way. With `outer` false only the layers inside the board count.
    fn bare(&self, outer: bool, planes: &Planes) -> Bare {
        let mut all = Bare::default();
        for (layer, steps) in &self.0 {
            if !outer && is_outer(layer) {
                continue;
            }
            let mut along: BTreeMap<(&str, &str), f64> = BTreeMap::new();
            for step in steps {
                for own in &step.beside {
                    *along.entry(*own).or_default() += step.mm;
                }
            }
            let whole = along.iter().max_by(|one, other| one.1.total_cmp(other.1));
            let whole = whole.map(|(own, _)| *own);
            let is_bare = |step: &&Step| whole.is_none_or(|whole| !step.beside.contains(&whole));
            let bare: Vec<&Step> = steps.iter().filter(is_bare).collect();
            let goes_on = |one: &&Step, next: &&Step| {
                distance(one.at, next.at) < NEXT_STEP * next.mm.max(one.mm)
            };
            for piece in bare.chunk_by(goes_on) {
                if whole.is_some_and(|whole| planes.goes_around(layer, whole, piece)) {
                    continue;
                }
                all.add(piece);
            }
        }
        all
    }
}

impl Bare {
    fn add(&mut self, piece: &[&Step]) {
        let mm = piece.iter().map(|step| step.mm).sum();
        self.mm += mm;
        let (Some(first), Some(last)) = (piece.first(), piece.last()) else {
            return;
        };
        if self.longest.is_none_or(|(longest, _)| mm > longest) {
            let middle = Point::new(
                (first.at.x + last.at.x) / 2.0,
                (first.at.y + last.at.y) / 2.0,
            );
            self.longest = Some((mm, middle));
        }
    }

    /// None when it is only the edge of a hole.
    fn finding(&self, start: &str) -> Option<Finding> {
        let (longest, at) = self.longest.filter(|_| self.mm > NO_GAP_MM)?;
        let text = format!(
            "{start} {:.1} mm without a whole plane beside, {longest:.1} mm of it in one piece near {:.2},{:.2}",
            self.mm, at.x, at.y
        );
        let own = Finding::new(TestStatus::Warning, text).at(at);
        Some(own.measured(self.mm, NO_GAP_MM, "mm"))
    }
}

/// What a clock is measured against.
struct Limits {
    length: f64,
    reach: f64,
    outer: f64,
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
    fn finding(&self, net: &str, limits: &Limits, planes: &Planes) -> Option<Finding> {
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
        let outer = self.ways.0.iter().filter(|(layer, _)| is_outer(layer));
        let outer = outer.flat_map(|(_, steps)| steps.iter().map(|step| step.mm));
        let share = outer.sum::<f64>() / self.length.max(1e-6);
        let bare = self.ways.bare(share + 1e-9 >= limits.outer, planes);
        found.extend(bare.finding("runs"));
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
    use pcbcraft_domain::geometry::{rectangle, BoardGeometry, Curve, Outline, Point, Shape};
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
            let own = hertz.map(|hertz| ("PIXELS".to_string(), hertz.into()));
            design.product.frequencies.extend(own);
            let lines = run_with_design(&board, &design, &spec_only());
            line(&lines, "clock-routing").texts().join("; ")
        };
        assert_eq!(found(None), "");
        assert_eq!(found(Some(10e6)), "");
        let said = "PIXELS is 60.0 mm of clock routing, past 57.2 mm";
        assert_eq!(found(Some(25e6)), said);
    }

    #[test]
    fn a_crystal_with_a_frequency_makes_clocks_of_its_nets() {
        let mut board = quiet();
        for (row, net) in ["Net-(U1-PA1)", "Net-(U1-PA2)"].iter().enumerate() {
            let at = Point::new(20.0, 40.0 + 5.0 * row as f64);
            board.shapes.push(track(net, "F.Cu", at, 60.0, 0.2));
            board.shapes.push(pad("Y1", net, at));
        }
        board.shapes.push(pad("Y1", "GND", Point::new(22.0, 42.0)));
        let mut design = Design::default();
        let own = |design: &Design| {
            let lines = run_with_design(&board, design, &spec_only());
            line(&lines, "clock-routing").clone()
        };
        assert!(own(&design).notes[0].starts_with("no net is called"));
        design.product.frequencies.insert("Y1".into(), 25e6.into());
        let found = own(&design);
        assert_eq!(found.notes, ["clocks: Net-(U1-PA1), Net-(U1-PA2)"]);
        assert_eq!(found.details.len(), 2, "{found:?}");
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
            ["SPI_CLK passes 3.0 mm from J2, under 10.0 mm, near 50.00,21.50 (and near J1); is 120.0 mm of clock routing, past 100.0 mm; runs 120.0 mm without a whole plane beside, 120.0 mm of it in one piece near 62.00,20.00"]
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
            ["SPI_CLK runs 2.0 mm without a whole plane beside, 2.0 mm of it in one piece near 31.00,20.00"]
        );
        let two = above(vec![half("GND", 25.0, 50.0), half("+3V3", 75.0, 50.0)]);
        assert!(two[0].contains("runs 11.4 mm without"), "{two:?}");
        // A plane of another layer is no plane below.
        let deep = zone("GND", "In2.Cu", Point::new(50.0, 40.0), 100.0, 80.0);
        assert!(above(vec![deep])[0].contains("mm without a whole plane"));
    }

    /// What is said about a net on one layer of a board whose ground is cut in two
    /// at x = 30, with a gap of 2 mm.
    fn above_a_cut(net: &str, track_on: &str, ground_on: &str, layers: usize) -> String {
        let mut board = bare();
        board.shapes.truncate(1);
        if layers == 4 {
            board.copper_layers = four_layers();
        }
        let own = track(net, track_on, Point::new(10.0, 20.0), 40.0, 0.2);
        board.shapes.push(own);
        for (x, width) in [(14.5, 29.0), (65.5, 69.0)] {
            let at = Point::new(x, 40.0);
            board.shapes.push(zone("GND", ground_on, at, width, 80.0));
        }
        if let Some(partner) = net.strip_suffix("DP").map(|own| format!("{own}DM")) {
            let at = Point::new(10.0, 20.4);
            board.shapes.push(track(&partner, track_on, at, 40.0, 0.2));
        }
        let lines = run(&board, &spec_only());
        line(&lines, "clock-routing").texts().join("; ")
    }

    #[test]
    fn a_cut_in_the_plane_counts_on_two_layers_inside_and_for_fast_pairs() {
        let gap = "2.0 mm without a whole plane beside, 2.0 mm of it in one piece near 30.00,20.00";
        let clock = format!("SCK runs {gap}");
        assert_eq!(above_a_cut("SCK", "F.Cu", "B.Cu", 2), clock);
        assert_eq!(above_a_cut("SCK", "In2.Cu", "In1.Cu", 4), clock);
        assert_eq!(above_a_cut("SCK", "In1.Cu", "In2.Cu", 4), clock);
        let pair = above_a_cut("USB_DP", "F.Cu", "In1.Cu", 4);
        let said = "USB_DP and USB_DM run 2.0 mm without a whole plane";
        assert!(pair.starts_with(said), "{pair}");
        // A slow line, or the halves of a pair that nobody knows as fast.
        assert_eq!(above_a_cut("SDA", "F.Cu", "In1.Cu", 4), "");
        assert_eq!(above_a_cut("X_DP", "F.Cu", "In1.Cu", 4), "");
    }

    #[test]
    fn a_hole_of_another_via_is_no_gap_and_a_slot_as_narrow_is_one() {
        // Drawn from a corner to the cut, around it, and back, as KiCad fills.
        let ground = |cut: Vec<Point>| {
            let mut plane = rectangle(Point::new(50.0, 40.0), 100.0, 80.0);
            if let Outline::Path(own) = &mut plane {
                let way = [own.start].into_iter().chain(cut.clone()).chain([cut[0]]);
                own.segments.extend(way.map(|to| Curve::Line { to }));
            }
            above(vec![zone_outline("GND", "In1.Cu", plane)])
        };
        let hole = [(29.7, 19.9), (30.3, 19.9), (30.3, 20.5), (29.7, 20.5)];
        assert!(ground(hole.map(|(x, y)| Point::new(x, y)).to_vec()).is_empty());
        let slot = |lean: f64| {
            let at = |x: f64, y: f64| Point::new(x + lean * (y - 20.0), y);
            vec![
                at(29.7, 10.0),
                at(30.3, 10.0),
                at(30.3, 30.0),
                at(29.7, 30.0),
            ]
        };
        for lean in [0.0, 0.7, -0.7] {
            let found = ground(slot(lean));
            assert_eq!(found.len(), 1, "a slot that leans by {lean}");
            assert!(found[0].contains("runs 0.6 mm without"), "{found:?}");
        }
    }

    #[test]
    fn a_line_inside_has_its_plane_on_one_of_two_sides() {
        let mut board = bare();
        board.copper_layers = four_layers();
        board
            .shapes
            .push(track("SCK", "In1.Cu", Point::new(10.0, 20.0), 40.0, 0.2));
        let half = |layer, x| zone("GND", layer, Point::new(x, 40.0), 40.0, 80.0);
        let said = |board: &BoardGeometry| {
            let lines = run(board, &spec_only());
            line(&lines, "clock-routing").texts().join("; ")
        };
        // Each covers a half, and from one to the other the current has no way.
        board
            .shapes
            .extend([half("F.Cu", 10.0), half("In2.Cu", 50.0)]);
        assert!(
            said(&board).starts_with("SCK runs 20.0 mm"),
            "{}",
            said(&board)
        );
        board
            .shapes
            .push(zone("GND", "F.Cu", Point::new(50.0, 40.0), 41.0, 80.0));
        board.shapes.retain(|own| own.layer != "In2.Cu");
        board
            .shapes
            .push(zone("+3V3", "In2.Cu", Point::new(50.0, 40.0), 100.0, 80.0));
        assert_eq!(said(&board), "");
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

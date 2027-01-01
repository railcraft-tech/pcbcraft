//! Signal copper kept away from the board edge, and a ground pour along the
//! perimeter. Both use the real Edge.Cuts outline, not its bounding box.

use std::collections::{BTreeMap, BTreeSet};
use std::f64::consts::SQRT_2;

use pcbcraft_domain::geometry::{distance, PadForm, Point, Shape};
use serde::Deserialize;
use serde_json::{json, Value};

use super::clock_routing::clock_tokens;
use super::model::{shape_center, Model, Track};
use super::nets::{is_ground, is_outer};
use super::{finish, number_schema, object_schema, pass};
use crate::ports::{Finding, TestStatus};
use crate::validate::spatial::Segments;
use crate::validate::validator::Line;

/// Pitch of the perimeter samples.
const STEP_MM: f64 = 2.0;
/// Pitch of the samples along a fast line.
const FINE_MM: f64 = 0.25;

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Settings {
    /// Omitted: from the board's stackup.
    dielectric_height_mm: Option<f64>,
    /// Edge clearance in dielectric heights (the 3H rule).
    height_factor: f64,
    /// How far a clock or a fast pair stays away at least. A thin dielectric makes
    /// the 3H rule 0.6 mm or less.
    fast_mm: f64,
    ring_mm: f64,
    ring_coverage: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            dielectric_height_mm: None,
            height_factor: 3.0,
            fast_mm: 2.3,
            ring_mm: 2.0,
            ring_coverage: 0.90,
        }
    }
}

pub(super) fn schema() -> Value {
    object_schema(json!({
        "dielectricHeightMm": { "type": "number", "exclusiveMinimum": 0 },
        "heightFactor": { "type": "number", "exclusiveMinimum": 0 },
        "fastMm": number_schema(),
        "ringMm": number_schema(),
        "ringCoverage": { "type": "number", "minimum": 0, "maximum": 1 }
    }))
}

pub(super) fn run(model: &Model<'_>, settings: &Settings) -> Line {
    const NAME: &str = "board-edge";
    if model.edges.is_empty() {
        return pass(NAME, "no board outline");
    }
    let limit = |layer: &str| {
        settings.height_factor * model.dielectric_mm(layer, settings.dielectric_height_mm)
    };
    let clock = clock_tokens();
    let fast: BTreeSet<&str> = model.fast_pairs().flatten().collect();
    let is_fast = |net: &str| fast.contains(net) || model.is_clock(net, &clock);
    // Per net, the closest gap. One that is under the height comes before any other.
    let mut closest: BTreeMap<&str, Close> = BTreeMap::new();
    for track in &model.tracks {
        if !is_outer(&track.layer) || is_ground(&track.net) || model.is_power(&track.net) {
            continue;
        }
        let under_height = Close::of(model, track, limit(&track.layer));
        let own = match is_fast(&track.net) {
            true => under_height.or_else(|| Close::of_fast(model, track, settings.fast_mm)),
            false => under_height,
        };
        let Some(own) = own else {
            continue;
        };
        let is_worse = |other: &Close| (other.is_fast, other.gap) > (own.is_fast, own.gap);
        if closest.get(track.net.as_str()).is_none_or(is_worse) {
            closest.insert(&track.net, own);
        }
    }
    let mut findings = Vec::new();
    for (net, own) in closest {
        let Close {
            gap,
            limit,
            layer,
            at,
            ..
        } = own;
        let is_slow = model.slow_hertz(net).is_some();
        let (status, why) = match (own.is_fast, model.is_clock(net, &clock)) {
            (false, true) if !is_slow => (TestStatus::Failed, ""),
            (false, _) => (TestStatus::Warning, ""),
            (true, true) => (TestStatus::Warning, " for a clock"),
            (true, false) => (TestStatus::Warning, " for a fast pair"),
        };
        let text = format!(
            "{} is {gap:.2} mm from the board edge, under {limit:.2} mm{why}, on {layer} near {:.2},{:.2}",
            model.told_net(net), at.x, at.y
        );
        findings.push(
            Finding::new(status, text)
                .net(net)
                .on(layer)
                .at(at)
                .measured(gap, limit, "mm"),
        );
    }
    if let Some(coverage) = ring_coverage(model, settings.ring_mm) {
        if coverage + 1e-9 < settings.ring_coverage {
            let share = coverage * 100.0;
            findings.push(
                Finding::new(
                    TestStatus::Warning,
                    format!(
                        "ground pour covers {share:.0}% of the perimeter within {:.0} mm",
                        settings.ring_mm
                    ),
                )
                .measured(share, settings.ring_coverage * 100.0, "%"),
            );
        }
    }
    Line {
        notes: model.named_clocks(&findings).into_iter().collect(),
        ..finish(NAME, findings)
    }
}

/// Where a track comes near the edge.
struct Close<'a> {
    gap: f64,
    limit: f64,
    /// The height above the plane would allow it, but not for a fast line.
    is_fast: bool,
    layer: &'a str,
    at: Point,
}

impl<'a> Close<'a> {
    fn of(model: &Model<'_>, track: &'a Track, limit: f64) -> Option<Self> {
        let at = Point::new((track.a.x + track.b.x) / 2.0, (track.a.y + track.b.y) / 2.0);
        Self::between(model, track, (track.a, track.b), limit, at)
    }

    /// The same without the way out of a connector of the net, or out of a contact
    /// of the board itself when it is a card. That cannot be farther from the edge,
    /// and at 45 degrees it has left the strip along the edge after the length of
    /// its diagonal.
    fn of_fast(model: &Model<'_>, track: &'a Track, limit: f64) -> Option<Self> {
        Self::of(model, track, limit)?;
        let pads = model.ports().flat_map(|part| &part.pads);
        let pads = pads.filter(|pad| pad.net == track.net).map(|pad| pad.at);
        let is_finger = |shape: &&Shape| {
            shape.pad_form == Some(PadForm::Contact) && shape.net.as_ref() == Some(&track.net)
        };
        let fingers = model.board.shapes.iter().filter(is_finger);
        let pads: Vec<Point> = pads.chain(fingers.map(shape_center)).collect();
        let count = (track.length / FINE_MM).ceil().max(1.0);
        let steps = (0..=count as usize).map(|step| {
            let share = step as f64 / count;
            let along = |from: f64, to: f64| from + (to - from) * share;
            Point::new(along(track.a.x, track.b.x), along(track.a.y, track.b.y))
        });
        let is_out = |at: &Point| pads.iter().all(|pad| distance(*pad, *at) > SQRT_2 * limit);
        let gaps = steps
            .filter(is_out)
            .filter_map(|at| Self::between(model, track, (at, at), limit, at));
        let own = gaps.min_by(|one, other| one.gap.total_cmp(&other.gap))?;
        Some(Self {
            is_fast: true,
            ..own
        })
    }

    fn between(
        model: &Model<'_>,
        track: &'a Track,
        (from, to): (Point, Point),
        limit: f64,
        at: Point,
    ) -> Option<Self> {
        let half = track.width / 2.0;
        let gap = model.edges.distance_within(from, to, limit + half)? - half;
        (gap + 1e-6 < limit).then(|| Self {
            gap: gap.max(0.0),
            limit,
            is_fast: false,
            layer: &track.layer,
            at,
        })
    }
}

/// Share of the closed board outline that has ground copper within `ring_mm`. `None` without a closed outline.
fn ring_coverage(model: &Model<'_>, ring_mm: f64) -> Option<f64> {
    let ground: Vec<_> = model
        .zones
        .iter()
        .filter(|zone| is_ground(&zone.net))
        .collect();
    let mut total = 0.0;
    let mut covered = 0.0;
    for outline in &model.boards {
        let boundary = Segments::of(outline);
        for (a, b) in boundary.all() {
            for (point, length) in along(*a, *b) {
                total += length;
                let hit = ground.iter().any(|zone| {
                    let reach = zone.window.grown(ring_mm);
                    reach.contains_x(point.x)
                        && reach.contains_y(point.y)
                        && zone.touches(point, ring_mm)
                });
                if hit {
                    covered += length;
                }
            }
        }
    }
    (total > 0.0).then_some(covered / total)
}

/// Pieces of `a`–`b` of at most [`STEP_MM`]: the middle and the length of each. A
/// rounded corner is many short chords, so pieces cannot count alike.
fn along(a: Point, b: Point) -> impl Iterator<Item = (Point, f64)> {
    let length = distance(a, b);
    let count = (length / STEP_MM).ceil() as usize;
    (0..count).map(move |index| {
        let t = (index as f64 + 0.5) / count as f64;
        let middle = Point::new(a.x + (b.x - a.x) * t, a.y + (b.y - a.y) * t);
        (middle, length / count as f64)
    })
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use crate::ports::TestStatus;
    use pcbcraft_domain::geometry::{
        polygon, BoardGeometry, FootprintName, PadForm, Point, Source,
    };

    fn l_points(inset: f64) -> Vec<Point> {
        vec![
            Point::new(inset, inset),
            Point::new(60.0 - inset, inset),
            Point::new(60.0 - inset, 20.0 - inset),
            Point::new(20.0 - inset, 20.0 - inset),
            Point::new(20.0 - inset, 50.0 - inset),
            Point::new(inset, 50.0 - inset),
        ]
    }

    fn l_board() -> BoardGeometry {
        let mut board = bare();
        board.shapes = vec![
            edge_outline(polygon(&l_points(0.0))),
            zone_outline("GND", "B.Cu", polygon(&l_points(0.5))),
        ];
        board
    }

    #[test]
    fn a_trace_along_the_inner_notch_of_an_l_shaped_board_is_flagged() {
        let mut board = l_board();
        board.shapes.push(segment_track(
            "SDA",
            "F.Cu",
            Point::new(25.0, 19.0),
            Point::new(55.0, 19.0),
            0.2,
        ));
        board.shapes.push(segment_track(
            "SCL",
            "F.Cu",
            Point::new(8.0, 10.0),
            Point::new(12.0, 30.0),
            0.2,
        ));
        let lines = run(&board, &spec_only());
        let found = line(&lines, "board-edge");
        assert_eq!(found.status, TestStatus::Warning, "{:?}", found.details);
        assert_eq!(
            found.texts(),
            vec!["SDA is 0.90 mm from the board edge, under 4.80 mm, on F.Cu near 40.00,19.00"]
        );
    }

    #[test]
    fn an_l_shaped_pour_covers_an_l_shaped_perimeter() {
        let lines = run(&l_board(), &spec_only());
        let found = line(&lines, "board-edge");
        assert_eq!(found.status, TestStatus::Passed, "{:?}", found.details);
    }

    #[test]
    fn a_pour_whose_bounding_box_spans_the_board_does_not_cover_the_whole_perimeter() {
        let mut board = bare();
        board.shapes.retain(|shape| shape.source != Source::Zone);
        board.shapes.push(zone_outline(
            "GND",
            "B.Cu",
            polygon(&[
                Point::new(1.0, 1.0),
                Point::new(99.0, 1.0),
                Point::new(1.0, 79.0),
            ]),
        ));
        let lines = run(&board, &spec_only());
        let found = line(&lines, "board-edge");
        assert_eq!(found.status, TestStatus::Warning, "{:?}", found.details);
        assert!(
            found.texts()[0].starts_with("ground pour covers"),
            "{:?}",
            found.details
        );
    }

    #[test]
    fn edge_clearance_scales_with_the_height_factor() {
        let mut board = quiet();
        board
            .shapes
            .push(track("SPI_CLK", "F.Cu", Point::new(20.0, 2.0), 30.0, 0.2));
        let lines = run(&board, &spec_only());
        let found = line(&lines, "board-edge");
        assert_eq!(found.status, TestStatus::Failed, "{:?}", found.details);
        assert_eq!(
            found.texts(),
            vec!["SPI_CLK is 1.90 mm from the board edge, under 4.80 mm, on F.Cu near 35.00,2.00"]
        );
        let lines = run(
            &board,
            &spec_with(
                "board-edge",
                serde_json::json!({ "heightFactor": 1.0, "fastMm": 0 }),
            ),
        );
        assert_eq!(line(&lines, "board-edge").status, TestStatus::Passed);
    }

    type Wire<'a> = (&'a str, (f64, f64), (f64, f64));

    /// Lines on a board of four layers with ground 0.2 mm below them, where three
    /// times the height are 0.6 mm.
    fn thin(lines: &[Wire<'_>]) -> (TestStatus, Vec<String>) {
        thin_with("Connector_USB:USB_A", PadForm::Smd, lines)
    }

    fn thin_with(part: &str, form: PadForm, lines: &[Wire<'_>]) -> (TestStatus, Vec<String>) {
        let mut board = quiet();
        board.copper_layers = four_layers();
        let plane = zone("GND", "In1.Cu", Point::new(50.0, 40.0), 100.0, 80.0);
        board.shapes.push(plane);
        for (net, from, to) in lines {
            let [from, to] = [from, to].map(|(x, y)| Point::new(*x, *y));
            board.shapes.push(segment_track(net, "F.Cu", from, to, 0.2));
        }
        board.footprints.push(FootprintName::named("X1", part));
        for (pin, (net, x)) in [("CLK1", 60.0), ("GND", 62.0)].into_iter().enumerate() {
            let at = Point::new(x, 1.0);
            let pin = pin.to_string();
            let mut pads = numbered_pad("X1", &pin, net, at, &["F.Cu"]);
            pads[0].pad_form = Some(form);
            board.shapes.append(&mut pads);
        }
        let facts = stackup(&[0.2, 1.2, 0.2]);
        let lines = run_with_facts(&board, &facts, &spec_only());
        let found = line(&lines, "board-edge");
        let texts = found.texts().into_iter().map(str::to_string);
        (found.status, texts.collect())
    }

    #[test]
    fn a_clock_or_a_fast_pair_near_the_edge_warns_however_thin_the_board_is() {
        let along = |net, y| thin(&[(net, (20.0, y), (40.0, y))]);
        assert_eq!(
            along("CLK1", 1.1),
            (
                TestStatus::Warning,
                vec!["CLK1 is 1.00 mm from the board edge, under 2.30 mm for a clock, on F.Cu near 20.00,1.10".into()]
            )
        );
        assert_eq!(along("CLK1", 2.5).0, TestStatus::Passed);
        assert_eq!(along("CLK1", 0.5).0, TestStatus::Failed);
        assert_eq!(along("SDA", 1.1).0, TestStatus::Passed);
        let pair = thin(&[
            ("USB_DP", (20.0, 1.1), (40.0, 1.1)),
            ("USB_DM", (20.0, 1.5), (40.0, 1.5)),
        ]);
        assert_eq!((pair.0, pair.1.len()), (TestStatus::Warning, 2));
        assert!(pair.1[0].contains("under 2.30 mm for a fast pair"));
        // The nearer one of two places is not the one that fails.
        let two = [
            ("CLK1", (20.0, 0.5), (40.0, 0.5)),
            ("CLK1", (20.0, 79.0), (40.0, 79.0)),
        ];
        let (status, texts) = thin(&two);
        assert_eq!((status, texts.len()), (TestStatus::Failed, 1));
    }

    #[test]
    fn a_line_may_leave_a_connector_at_the_edge_but_not_run_along_it() {
        let out = [
            ("CLK1", (60.0, 1.0), (63.0, 4.0)),
            ("CLK1", (63.0, 4.0), (63.0, 30.0)),
        ];
        assert_eq!(thin(&out), (TestStatus::Passed, vec![]));
        let (status, texts) = thin(&[("CLK1", (60.0, 1.0), (80.0, 1.0))]);
        assert_eq!(status, TestStatus::Warning, "{texts:?}");
        assert!(texts[0].contains("near 63.50"), "{texts:?}");
    }

    #[test]
    fn a_line_may_leave_the_contacts_of_a_card() {
        let out = [("CLK1", (60.0, 1.0), (60.0, 30.0))];
        let from = |form| thin_with("Card:Edge", form, &out).0;
        assert_eq!(from(PadForm::Contact), TestStatus::Passed);
        assert_eq!(from(PadForm::Smd), TestStatus::Warning);
    }
}

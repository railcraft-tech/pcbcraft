//! Long parallel runs of different signals on one layer, closer than the coupling
//! rule allows, and about how much of an edge gets over there. Ground and supply
//! nets shield rather than couple, and the halves of a differential pair belong
//! together.

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::{json, Value};

use super::clock_routing::clock_tokens;
use pcbcraft_domain::field::SideBySide;
use pcbcraft_domain::geometry::Point;

use super::model::{unit, Model, Track};
use super::nets::{are_pair, is_ground, is_outer, is_sensitive_net};
use super::{finish, number_schema, object_schema};
use crate::ports::{Finding, TestStatus};
use crate::validate::validator::Line;

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Settings {
    /// Omitted: from the board's stackup.
    dielectric_height_mm: Option<f64>,
    spacing_factor: f64,
    min_parallel_mm: f64,
    /// Two copper layers only: centre-to-centre spacing in trace widths (the
    /// 3W rule). The edge gap limit becomes the smaller of `spacingFactor · h`
    /// and `(widthFactor − 1) · wider trace`.
    width_factor: f64,
    /// Less than this of an edge is only counted, not named.
    min_percent: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            dielectric_height_mm: None,
            spacing_factor: 3.0,
            min_parallel_mm: 5.0,
            width_factor: 3.0,
            min_percent: 1.0,
        }
    }
}

pub(super) fn schema() -> Value {
    object_schema(json!({
        "dielectricHeightMm": { "type": "number", "exclusiveMinimum": 0 },
        "spacingFactor": { "type": "number", "exclusiveMinimum": 0 },
        "minParallelMm": number_schema(),
        "widthFactor": { "type": "number", "minimum": 1 },
        "minPercent": { "type": "number", "minimum": 0 }
    }))
}

/// An edge of usual logic. Half as long means twice the crosstalk of a short run.
const EDGE_PS: f64 = 1000.0;
/// Outside, partly in air, and between two planes.
const PS_PER_MM: [f64; 2] = [5.5, 7.0];
const COPPER_MM: f64 = 0.035;

/// Two tracks side by side.
struct Run {
    left: usize,
    right: usize,
    gap: f64,
    overlap: f64,
    /// Middle of the shared run.
    at: Point,
    /// What comes over on this run, and on an endless one like it.
    near_end: [f64; 2],
}

impl Run {
    /// Closer, then longer. Equal runs go by their place on the board, or the
    /// answer would change from run to run with the order of the grid.
    fn beats(&self, other: &Self) -> bool {
        const SAME_MM: f64 = 1e-9;
        if (self.gap - other.gap).abs() > SAME_MM {
            return self.gap < other.gap;
        }
        if (self.overlap - other.overlap).abs() > SAME_MM {
            return self.overlap > other.overlap;
        }
        (self.left, self.right) < (other.left, other.right)
    }
}

/// All runs of two nets on one layer.
struct Shared {
    closest: Run,
    /// Of all of them.
    length: f64,
    /// What comes over on all of them, and at most on the worst of them.
    near_end: [f64; 2],
}

impl Shared {
    fn of(run: Run) -> Self {
        Self {
            length: run.overlap,
            near_end: run.near_end,
            closest: run,
        }
    }

    fn add(&mut self, run: Run) {
        self.length += run.overlap;
        self.near_end[0] += run.near_end[0];
        self.near_end[1] = self.near_end[1].max(run.near_end[1]);
        if run.beats(&self.closest) {
            self.closest = run;
        }
    }

    fn percent(&self) -> f64 {
        100.0 * self.near_end[0].min(self.near_end[1])
    }
}

/// The planes beside a layer.
#[derive(Clone, Copy)]
struct Between {
    height: f64,
    cover: Option<f64>,
}

pub(super) fn run(model: &Model<'_>, settings: &Settings) -> Line {
    let layers = &model.board.copper_layers;
    let two_layer = layers.len() <= 2;
    let given = settings.dielectric_height_mm;
    let planes: HashMap<&str, Between> = layers
        .iter()
        .map(|layer| {
            let [height, cover] = match is_outer(layer) {
                true => [Some(model.dielectric_mm(layer, given)), None],
                false => model.planes_beside(layer),
            };
            let height = given.or(height);
            let height = height.unwrap_or_else(|| model.dielectric_mm(layer, None));
            (layer.as_str(), Between { height, cover })
        })
        .collect();
    let height_limit = |layer: &str| {
        let own = planes.get(layer);
        settings.spacing_factor * own.map_or(0.0, |own| own.height)
    };
    let limit = |left: &Track, right: &Track| {
        let height_limit = height_limit(&left.layer);
        if two_layer {
            let wider = left.width.max(right.width);
            height_limit.min((settings.width_factor - 1.0).max(0.0) * wider)
        } else {
            height_limit
        }
    };
    let signals: Vec<&Track> = model
        .tracks
        .iter()
        .filter(|track| !is_ground(&track.net) && !model.is_power(&track.net))
        .collect();
    let mut names: HashMap<&str, u32> = HashMap::new();
    let mut keys: Vec<(u32, u32)> = Vec::with_capacity(signals.len());
    for track in &signals {
        let next = names.len() as u32;
        let net = *names.entry(track.net.as_str()).or_insert(next);
        let next = names.len() as u32;
        let layer = *names.entry(track.layer.as_str()).or_insert(next);
        keys.push((net, layer));
    }
    let max_width = signals.iter().map(|track| track.width).fold(0.0, f64::max);
    let widest = layers.iter().map(|layer| height_limit(layer));
    let reach = widest.fold(0.0, f64::max) + max_width;
    let cell = reach.max(2.0);
    let cell_of = |mm: f64| (mm / cell).floor() as i64;
    let mut grid: HashMap<(u32, i64, i64), Vec<usize>> = HashMap::new();
    for (index, track) in signals.iter().enumerate() {
        let half = reach / 2.0;
        let (x0, x1) = (
            track.a.x.min(track.b.x) - half,
            track.a.x.max(track.b.x) + half,
        );
        let (y0, y1) = (
            track.a.y.min(track.b.y) - half,
            track.a.y.max(track.b.y) + half,
        );
        for cx in cell_of(x0)..=cell_of(x1) {
            for cy in cell_of(y0)..=cell_of(y1) {
                grid.entry((keys[index].1, cx, cy)).or_default().push(index);
            }
        }
    }
    let mut shared: HashMap<(u32, u32, u32), Shared> = HashMap::new();
    for ((_, cx, cy), cell) in &grid {
        for (position, &left) in cell.iter().enumerate() {
            for &right in &cell[position + 1..] {
                if keys[left].0 == keys[right].0 {
                    continue;
                }
                let (a, b) = (signals[left], signals[right]);
                let Some((gap, overlap, at)) = coupled(a, b) else {
                    continue;
                };
                // Two tracks are together in several cells, and count in the one
                // where their run has its middle.
                if (cell_of(at.x), cell_of(at.y)) != (*cx, *cy)
                    || gap + 1e-6 >= limit(a, b)
                    || are_pair(&a.net, &b.net)
                {
                    continue;
                }
                let (first, second) = if a.net <= b.net {
                    (left, right)
                } else {
                    (right, left)
                };
                let run = Run {
                    left: first,
                    right: second,
                    gap,
                    overlap,
                    at,
                    near_end: planes
                        .get(a.layer.as_str())
                        .map_or([0.0; 2], |own| near_end(a, b, gap, overlap, own)),
                };
                let key = (keys[first].0, keys[second].0, keys[left].1);
                match shared.get_mut(&key) {
                    Some(own) => own.add(run),
                    None => {
                        shared.insert(key, Shared::of(run));
                    }
                }
            }
        }
    }
    let clock = clock_tokens();
    let mut pairs: Vec<Shared> = shared.into_values().collect();
    pairs.retain(|own| own.length + 1e-6 >= settings.min_parallel_mm);
    // The most of it first.
    pairs.sort_by(|left, right| {
        let names = |own: &Shared| {
            (
                signals[own.closest.left].net.as_str(),
                signals[own.closest.right].net.as_str(),
                signals[own.closest.left].layer.as_str(),
            )
        };
        let percent = |own: &Shared| (own.percent() * 10.0).round() as i64;
        let by_size = percent(right).cmp(&percent(left));
        by_size.then_with(|| names(left).cmp(&names(right)))
    });
    let status = |pair: &Shared| {
        let nets = [pair.closest.left, pair.closest.right].map(|own| signals[own].net.as_str());
        let has_clock = nets.iter().any(|net| model.is_clock(net, &clock));
        match has_clock && nets.iter().any(|net| is_sensitive_net(net)) {
            true => TestStatus::Failed,
            false => TestStatus::Warning,
        }
    };
    // Even little is much for a line that is measured.
    let (pairs, weak): (Vec<Shared>, Vec<Shared>) = pairs.into_iter().partition(|own| {
        own.percent() + 1e-9 >= settings.min_percent || status(own) == TestStatus::Failed
    });
    let findings = pairs
        .into_iter()
        .map(|pair| {
            let status = status(&pair);
            let run = &pair.closest;
            let (left, right) = (signals[run.left], signals[run.right]);
            let (gap, limit) = (run.gap.max(0.0), limit(left, right));
            let text = format!(
                "{} and {} on {} run {:.1} mm with {gap:.2} mm between the edges, under {limit:.2} mm, near {:.2},{:.2}: about {:.1} % of an edge of 1 ns",
                left.net, right.net, left.layer, pair.length, run.at.x, run.at.y, pair.percent()
            );
            Finding::new(status, text)
                .net(&left.net)
                .other_net(&right.net)
                .on(&left.layer)
                .at(run.at)
                .measured(gap, limit, "mm")
        })
        .collect();
    let mut notes = Vec::new();
    if !weak.is_empty() {
        let more = match weak.len() {
            1 => "1 more pair of nets runs".to_string(),
            count => format!("{count} more pairs of nets run"),
        };
        notes.push(format!(
            "{more} as close, and less than {} % of an edge of 1 ns gets over",
            settings.min_percent
        ));
    }
    if let (true, Some(own)) = (two_layer, planes.get("F.Cu")) {
        notes.push(two_layer_note(settings, own));
    }
    Line {
        notes,
        ..finish("crosstalk", findings)
    }
}

fn side_by_side(width: f64, gap: f64, planes: &Between) -> SideBySide {
    SideBySide {
        width,
        apart: gap + width,
        thickness: COPPER_MM,
        height: planes.height,
        cover: planes.cover,
    }
}

/// What one run brings over, and what an endless one like it does.
fn near_end(left: &Track, right: &Track, gap: f64, overlap: f64, planes: &Between) -> [f64; 2] {
    let width = (left.width + right.width) / 2.0;
    let lines = side_by_side(width, gap.max(0.01), planes);
    let pace = PS_PER_MM[usize::from(!is_outer(&left.layer))];
    [lines.near_end_of(overlap, pace, EDGE_PS), lines.near_end()]
}

/// On two layers the plane is so far away that the rule of three widths leaves
/// much over.
fn two_layer_note(settings: &Settings, planes: &Between) -> String {
    let width: f64 = 0.2;
    let by_width = (settings.width_factor - 1.0).max(0.0) * width;
    let by_height = settings.spacing_factor * planes.height;
    let gap = by_width.min(by_height);
    let own = side_by_side(width, gap, planes);
    let percent = |mm: f64| 100.0 * own.near_end_of(mm, PS_PER_MM[0], EDGE_PS);
    format!(
        "with a plane {:.2} mm below, tracks of {width} mm that keep the limit of {gap:.2} mm still get about {:.0} % of an edge of 1 ns over 30 mm, and {:.0} % over 100 mm",
        planes.height,
        percent(30.0),
        percent(100.0),
    )
}

/// `(edge gap, parallel overlap, place)` of two nearly parallel tracks, all taken
/// over the stretch they share: tracks at a slight angle are farther apart, or
/// even meet, beyond it. `None` when they share none.
fn coupled(left: &Track, right: &Track) -> Option<(f64, f64, Point)> {
    if left.length < 1e-6 || right.length < 1e-6 {
        return None;
    }
    let u1 = unit(left.a, left.b);
    let u2 = unit(right.a, right.b);
    if (u1.x * u2.y - u1.y * u2.x).abs() > 0.17 {
        return None;
    }
    // Along and across the left track, from its start.
    let place = |point: Point| {
        let (dx, dy) = (point.x - left.a.x, point.y - left.a.y);
        (dx * u1.x + dy * u1.y, dy * u1.x - dx * u1.y)
    };
    let (along_left, _) = place(left.b);
    let ((a, across_a), (b, across_b)) = (place(right.a), place(right.b));
    let from = a.min(b).max(0.0);
    let to = a.max(b).min(along_left);
    if to <= from {
        return None;
    }
    let middle = (from + to) / 2.0;
    let across = across_a + (across_b - across_a) * (middle - a) / (b - a);
    let gap = across.abs() - left.width / 2.0 - right.width / 2.0;
    // Halfway between the two centrelines.
    let at = Point::new(
        left.a.x + u1.x * middle - u1.y * across / 2.0,
        left.a.y + u1.y * middle + u1.x * across / 2.0,
    );
    Some((gap, to - from, at))
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use crate::ports::TestStatus;
    use pcbcraft_domain::geometry::{BoardFacts, BoardGeometry, Point};

    fn pair(board: &mut BoardGeometry, left: &str, right: &str, y: f64, gap: f64) {
        board
            .shapes
            .push(track(left, "F.Cu", Point::new(10.0, y), 20.0, 0.2));
        board.shapes.push(track(
            right,
            "F.Cu",
            Point::new(12.0, y + gap + 0.2),
            20.0,
            0.2,
        ));
    }

    #[test]
    fn a_two_layer_board_uses_the_three_w_rule_not_three_h() {
        let mut board = quiet();
        pair(&mut board, "SDA", "SCL", 20.0, 1.0);
        let lines = run(&board, &spec_only());
        let found = line(&lines, "crosstalk");
        assert_eq!(found.status, TestStatus::Passed, "{:?}", found.details);
        pair(&mut board, "MOSI", "MISO", 40.0, 0.3);
        let lines = run(&board, &spec_only());
        let found = line(&lines, "crosstalk");
        assert_eq!(found.status, TestStatus::Warning, "{:?}", found.details);
        assert_eq!(
            found.texts(),
            vec!["MISO and MOSI on F.Cu run 18.0 mm with 0.30 mm between the edges, under 0.40 mm, near 21.00,40.25: about 4.6 % of an edge of 1 ns"]
        );
    }

    #[test]
    fn the_closest_segment_pair_of_two_nets_is_reported() {
        let mut board = quiet();
        pair(&mut board, "SDA", "SCL", 20.0, 0.35);
        pair(&mut board, "SDA", "SCL", 40.0, 0.15);
        pair(&mut board, "SDA", "SCL", 60.0, 0.25);
        let lines = run(&board, &spec_only());
        let found = line(&lines, "crosstalk");
        assert_eq!(
            found.texts(),
            vec!["SCL and SDA on F.Cu run 54.0 mm with 0.15 mm between the edges, under 0.40 mm, near 21.00,40.17: about 14.8 % of an edge of 1 ns"]
        );
    }

    fn found(board: &BoardGeometry, facts: &BoardFacts) -> (TestStatus, String, String) {
        let lines = run_with_facts(board, facts, &spec_only());
        let own = line(&lines, "crosstalk");
        (own.status, own.texts().join("; "), own.notes.join("; "))
    }

    #[test]
    fn a_line_in_pieces_couples_as_much_as_one_in_one_piece() {
        let texts = |pieces: usize| {
            let mut board = quiet();
            for (net, y) in [("SDA", 20.0), ("SCL", 20.4)] {
                let length = 30.0 / pieces as f64;
                for piece in 0..pieces {
                    let at = Point::new(10.0 + piece as f64 * length, y);
                    board.shapes.push(track(net, "F.Cu", at, length, 0.2));
                }
            }
            let (_, text, _) = found(&board, &BoardFacts::default());
            let (first, rest) = text.split_once(", near ").unwrap();
            let (_, percent) = rest.split_once(": ").unwrap();
            (first.to_string(), percent.to_string())
        };
        let whole = texts(1);
        assert_eq!(
            whole.0,
            "SCL and SDA on F.Cu run 30.0 mm with 0.20 mm between the edges, under 0.40 mm"
        );
        assert_eq!(whole, texts(10));
    }

    #[test]
    fn two_lines_inside_the_board_couple_too() {
        let mut board = quiet();
        board.copper_layers = four_layers();
        for (net, y) in [("SDA", 20.0), ("SCL", 20.3)] {
            let at = Point::new(10.0, y);
            board.shapes.push(track(net, "In2.Cu", at, 40.0, 0.2));
        }
        for (layer, net) in [("In1.Cu", "GND"), ("B.Cu", "GND")] {
            let plane = zone(net, layer, Point::new(50.0, 40.0), 100.0, 80.0);
            board.shapes.push(plane);
        }
        let facts = stackup(&[0.2, 0.2, 0.2]);
        let (status, text, _) = found(&board, &facts);
        assert_eq!(status, TestStatus::Warning);
        let said =
            "SCL and SDA on In2.Cu run 40.0 mm with 0.10 mm between the edges, under 0.60 mm";
        assert!(text.starts_with(said), "{text}");
    }

    #[test]
    fn what_hardly_gets_over_is_counted_and_named_only_at_a_line_that_is_measured() {
        let mut board = quiet();
        board.copper_layers = four_layers();
        let plane = zone("GND", "In1.Cu", Point::new(50.0, 40.0), 100.0, 80.0);
        board.shapes.push(plane);
        let facts = stackup(&[0.2, 1.2, 0.2]);
        pair(&mut board, "SDA", "SCL", 20.0, 0.5);
        let (status, text, notes) = found(&board, &facts);
        assert_eq!((status, text.as_str()), (TestStatus::Passed, ""));
        assert!(
            notes.starts_with("1 more pair of nets runs as close"),
            "{notes}"
        );
        pair(&mut board, "SCK", "AIN3", 40.0, 0.5);
        let (status, text, _) = found(&board, &facts);
        assert_eq!(status, TestStatus::Failed);
        assert!(text.starts_with("AIN3 and SCK on F.Cu"), "{text}");
    }

    #[test]
    fn on_two_layers_a_note_says_what_the_rule_leaves_over() {
        let notes = |layers: usize| {
            let mut board = quiet();
            if layers == 4 {
                board.copper_layers = four_layers();
            }
            found(&board, &BoardFacts::default()).2
        };
        assert_eq!(
            notes(2),
            "with a plane 1.60 mm below, tracks of 0.2 mm that keep the limit of 0.40 mm still get about 7 % of an edge of 1 ns over 30 mm, and 21 % over 100 mm"
        );
        assert_eq!(notes(4), "");
    }

    #[test]
    fn equal_runs_are_reported_at_the_same_place_every_time() {
        let mut board = quiet();
        for y in [20.0, 40.0, 60.0] {
            pair(&mut board, "SDA", "SCL", y, 0.25);
        }
        for _ in 0..20 {
            let lines = run(&board, &spec_only());
            let found = line(&lines, "crosstalk");
            assert_eq!(found.details.len(), 1);
            assert!(
                found.texts()[0].contains("near 21.00,20.23:"),
                "{:?}",
                found.details
            );
        }
    }

    #[test]
    fn a_clock_next_to_an_analog_input_fails_on_four_layers() {
        let mut board = quiet();
        board.copper_layers = four_layers();
        pair(&mut board, "SPI_CLK", "ADC_IN", 20.0, 0.5);
        let lines = run(&board, &spec_only());
        let found = line(&lines, "crosstalk");
        assert_eq!(found.status, TestStatus::Failed, "{:?}", found.details);
    }

    #[test]
    fn supplies_and_the_halves_of_a_pair_are_left_alone() {
        let mut board = quiet();
        pair(&mut board, "SDA", "GND", 20.0, 0.1);
        pair(&mut board, "SDA", "+3V3", 40.0, 0.1);
        pair(&mut board, "USB_D+", "USB_D-", 60.0, 0.1);
        let lines = run(&board, &spec_only());
        let found = line(&lines, "crosstalk");
        assert_eq!(found.status, TestStatus::Passed, "{:?}", found.details);
    }

    #[test]
    fn the_gap_is_measured_where_the_tracks_run_side_by_side() {
        let mut board = quiet();
        // The second track starts on the line of the first, 15 mm before it,
        // and climbs 1 mm in 10.
        board
            .shapes
            .push(track("SDA", "F.Cu", Point::new(30.0, 20.0), 20.0, 0.2));
        board.shapes.push(segment_track(
            "SCL",
            "F.Cu",
            Point::new(15.0, 20.0),
            Point::new(45.0, 23.0),
            0.2,
        ));
        let lines = run(&board, &spec_only());
        let found = line(&lines, "crosstalk");
        assert_eq!(found.status, TestStatus::Passed, "{:?}", found.details);
    }

    #[test]
    fn tracks_one_after_the_other_do_not_couple() {
        let mut board = quiet();
        for (net, x) in [("SDA", 10.0), ("SCL", 32.0)] {
            board
                .shapes
                .push(track(net, "F.Cu", Point::new(x, 20.0), 20.0, 0.2));
        }
        let every = serde_json::json!({ "minParallelMm": 0 });
        let lines = run(&board, &spec_with("crosstalk", every));
        let found = line(&lines, "crosstalk");
        assert_eq!(found.status, TestStatus::Passed, "{:?}", found.details);
    }

    #[test]
    fn the_stackup_sets_the_limit_on_four_layers() {
        let mut board = quiet();
        board.copper_layers = four_layers();
        pair(&mut board, "SDA", "SCL", 20.0, 0.4);
        let lines = run(&board, &spec_only());
        assert_eq!(line(&lines, "crosstalk").status, TestStatus::Warning);
        let status = |board: &BoardGeometry| {
            let lines = run_with_facts(board, &stackup(&[0.1, 1.2, 0.1]), &spec_only());
            line(&lines, "crosstalk").status
        };
        // Without a plane on the layer below, the next one is far away.
        assert_eq!(status(&board), TestStatus::Warning);
        let plane = zone("GND", "In1.Cu", Point::new(50.0, 40.0), 100.0, 80.0);
        board.shapes.push(plane);
        assert_eq!(status(&board), TestStatus::Passed);
    }
}

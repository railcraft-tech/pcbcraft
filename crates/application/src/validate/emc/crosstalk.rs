//! Long parallel runs of different signals on an outer layer, closer than the
//! coupling rule allows. Ground and supply nets shield rather than couple, and
//! the halves of a differential pair belong together.

use std::collections::HashMap;

use serde::Deserialize;
use serde_json::{json, Value};

use super::clock_routing::clock_tokens;
use pcbcraft_domain::geometry::Point;

use super::model::{unit, Model, Track};
use super::nets::{are_pair, is_ground, is_outer, is_power, is_sensitive_net, net_has_token};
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
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            dielectric_height_mm: None,
            spacing_factor: 3.0,
            min_parallel_mm: 5.0,
            width_factor: 3.0,
        }
    }
}

pub(super) fn schema() -> Value {
    object_schema(json!({
        "dielectricHeightMm": { "type": "number", "exclusiveMinimum": 0 },
        "spacingFactor": { "type": "number", "exclusiveMinimum": 0 },
        "minParallelMm": number_schema(),
        "widthFactor": { "type": "number", "minimum": 1 }
    }))
}

/// Worst pair found for one (net, net, layer) key.
struct Worst {
    left: usize,
    right: usize,
    gap: f64,
    overlap: f64,
    /// Middle of the shared run.
    at: Point,
}

impl Worst {
    /// Closer, then longer. Equal runs go by their place on the board, or the
    /// answer would change from run to run with the order of the grid.
    fn beats(&self, other: &Worst) -> bool {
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

pub(super) fn run(model: &Model<'_>, settings: &Settings) -> Line {
    let two_layer = model.board.copper_layers.len() <= 2;
    let height_limit = |layer: &str| {
        settings.spacing_factor * model.dielectric_mm(layer, settings.dielectric_height_mm)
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
    let outer: Vec<&Track> = model
        .tracks
        .iter()
        .filter(|track| is_outer(&track.layer) && track.length + 1e-6 >= settings.min_parallel_mm)
        .filter(|track| !is_ground(&track.net) && !is_power(&track.net))
        .collect();
    let mut names: HashMap<&str, u32> = HashMap::new();
    let mut keys: Vec<(u32, u32)> = Vec::with_capacity(outer.len());
    for track in &outer {
        let next = names.len() as u32;
        let net = *names.entry(track.net.as_str()).or_insert(next);
        let next = names.len() as u32;
        let layer = *names.entry(track.layer.as_str()).or_insert(next);
        keys.push((net, layer));
    }
    let max_width = outer.iter().map(|track| track.width).fold(0.0, f64::max);
    let reach = height_limit("F.Cu").max(height_limit("B.Cu")) + max_width;
    let cell = reach.max(2.0);
    let mut grid: HashMap<(u32, i64, i64), Vec<usize>> = HashMap::new();
    for (index, track) in outer.iter().enumerate() {
        let half = reach / 2.0;
        let (x0, x1) = (
            track.a.x.min(track.b.x) - half,
            track.a.x.max(track.b.x) + half,
        );
        let (y0, y1) = (
            track.a.y.min(track.b.y) - half,
            track.a.y.max(track.b.y) + half,
        );
        for cx in (x0 / cell).floor() as i64..=(x1 / cell).floor() as i64 {
            for cy in (y0 / cell).floor() as i64..=(y1 / cell).floor() as i64 {
                grid.entry((keys[index].1, cx, cy)).or_default().push(index);
            }
        }
    }
    let mut worst: HashMap<(u32, u32, u32), Worst> = HashMap::new();
    for cell in grid.values() {
        for (position, &left) in cell.iter().enumerate() {
            for &right in &cell[position + 1..] {
                if keys[left].0 == keys[right].0 {
                    continue;
                }
                let (a, b) = (outer[left], outer[right]);
                let Some((gap, overlap, at)) = coupled(a, b) else {
                    continue;
                };
                if overlap + 1e-6 < settings.min_parallel_mm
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
                let key = (keys[first].0, keys[second].0, keys[left].1);
                let found = Worst {
                    left: first,
                    right: second,
                    gap,
                    overlap,
                    at,
                };
                match worst.get_mut(&key) {
                    Some(so_far) => {
                        if found.beats(so_far) {
                            *so_far = found;
                        }
                    }
                    None => {
                        worst.insert(key, found);
                    }
                }
            }
        }
    }
    let clock = clock_tokens();
    let mut pairs: Vec<Worst> = worst.into_values().collect();
    pairs.sort_by(|left, right| {
        let names = |worst: &Worst| {
            (
                outer[worst.left].net.as_str(),
                outer[worst.right].net.as_str(),
                outer[worst.left].layer.as_str(),
            )
        };
        names(left).cmp(&names(right))
    });
    let findings = pairs
        .into_iter()
        .map(|pair| {
            let (left, right) = (outer[pair.left], outer[pair.right]);
            let aggressor = net_has_token(&left.net, &clock) || net_has_token(&right.net, &clock);
            let victim = is_sensitive_net(&left.net) || is_sensitive_net(&right.net);
            let status = if aggressor && victim {
                TestStatus::Failed
            } else {
                TestStatus::Warning
            };
            let (gap, limit) = (pair.gap.max(0.0), limit(left, right));
            let text = format!(
                "{} and {} on {} run {:.1} mm with {gap:.2} mm between the edges, under {limit:.2} mm, near {:.2},{:.2}",
                left.net, right.net, left.layer, pair.overlap, pair.at.x, pair.at.y
            );
            Finding::new(status, text)
                .net(&left.net)
                .other_net(&right.net)
                .on(&left.layer)
                .at(pair.at)
                .measured(gap, limit, "mm")
        })
        .collect();
    finish("crosstalk", findings)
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
    use pcbcraft_domain::geometry::{BoardGeometry, Point};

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
            vec!["MISO and MOSI on F.Cu run 18.0 mm with 0.30 mm between the edges, under 0.40 mm, near 21.00,40.25"]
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
            vec!["SCL and SDA on F.Cu run 18.0 mm with 0.15 mm between the edges, under 0.40 mm, near 21.00,40.17"]
        );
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
                found.texts()[0].ends_with("near 21.00,20.23"),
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
        let lines = run_with_facts(&board, &stackup(&[0.1, 1.2, 0.1]), &spec_only());
        let found = line(&lines, "crosstalk");
        assert_eq!(found.status, TestStatus::Passed, "{:?}", found.details);
    }
}

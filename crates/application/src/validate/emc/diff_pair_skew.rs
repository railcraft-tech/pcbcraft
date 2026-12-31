//! How much earlier one half of a differential pair arrives than the other: the
//! way between the pads, with its vias, and not all copper of the net.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use pcbcraft_domain::field::{Pace, Stack, Terminal, Wires};
use pcbcraft_domain::geometry::{distance, BoardGeometry, Point, Shape, Source};
use pcbcraft_domain::names::letters;
use serde::Deserialize;
use serde_json::{json, Value};

use super::classify::{is_tvs, prefix_is};
use super::model::{shape_center, Model, Part};
use super::nets::{is_outer, is_slow_pair, Link};
use super::{finish, looked_at, number_schema, object_schema};
use crate::ports::{Finding, TestStatus};
use crate::validate::validator::Line;
use crate::workers::{processors, side_by_side};

/// Two parts, one in each half, stand side by side when they are this close: the
/// capacitors of a PCIe pair.
const BESIDE_MM: f64 = 5.0;

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Settings {
    limit_ps: f64,
    /// Delay on the outer layers, partly in air.
    ps_per_mm: f64,
    /// Delay between planes, all in the laminate, and down a via.
    inner_ps_per_mm: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            limit_ps: 50.0,
            ps_per_mm: 5.5,
            inner_ps_per_mm: 7.0,
        }
    }
}

pub(super) fn schema() -> Value {
    object_schema(json!({
        "limitPs": number_schema(),
        "psPerMm": number_schema(),
        "innerPsPerMm": number_schema()
    }))
}

pub(super) fn run(model: &Model<'_>, settings: &Settings) -> Line {
    // A picosecond is nothing to an edge of CAN, which takes tens of nanoseconds.
    let (slow, pairs): (Vec<_>, Vec<_>) = model
        .pairs()
        .into_iter()
        .partition(|[name, _]| is_slow_pair(name));
    let mut notes = vec![looked_at(
        pairs.iter().map(|[name, _]| *name),
        "pairs",
        "no two nets are called like the halves of a fast pair",
    )];
    if !slow.is_empty() {
        let names = slow.iter().map(|[name, _]| *name);
        notes.push(looked_at(names, "too slow for skew to matter", ""));
    }
    let copper = Copper::of(model, &pairs);
    let skews = side_by_side(&pairs, processors(), |pair| {
        copper.skew(model, *pair, settings)
    });
    let ways = pairs.iter().zip(&skews);
    let without = ways.filter(|(_, own)| own.between.is_none());
    let without: Vec<&str> = without.map(|([name, _], _)| *name).collect();
    if !without.is_empty() {
        let what = "without a way from part to part, judged by all their track";
        notes.push(looked_at(without, what, ""));
    }
    let findings = pairs.iter().zip(&skews);
    let findings = findings.filter_map(|(pair, skew)| skew.finding(*pair, settings.limit_ps));
    let findings = findings.collect();
    Line {
        notes,
        ..finish("diff-pair-skew", findings)
    }
}

/// How far the two halves are apart in time.
struct Skew {
    picoseconds: f64,
    /// The pads at both ends. None when the tracks were only added up.
    between: Option<[String; 2]>,
}

impl Skew {
    fn finding(&self, [name, negative]: [&str; 2], generic_ps: f64) -> Option<Finding> {
        let skew = self.picoseconds;
        let limits = Limits::of(name, generic_ps);
        let (status, broken) = match limits.fail {
            Some(fail) if skew > fail + 1e-6 => (TestStatus::Failed, fail),
            _ if skew > limits.warn + 1e-6 => (TestStatus::Warning, limits.warn),
            _ => return None,
        };
        let between = match &self.between {
            Some([from, to]) => format!(" from {from} to {to}"),
            None => String::new(),
        };
        let text =
            format!("{name} and {negative} differ by {skew:.1} ps{between}, limit {broken} ps");
        let finding = Finding::new(status, text).net(name).other_net(negative);
        Some(finding.measured(skew, broken, "ps"))
    }
}

/// What a pair may differ by, in picoseconds. A bit of USB with 480 Mbit/s takes
/// 2083, one of HDMI with 6 Gbit/s 167, one of PCIe with 5 GT/s 200.
struct Limits {
    warn: f64,
    fail: Option<f64>,
}

impl Limits {
    /// By the protocol of the pair.
    fn of(net: &str, generic_ps: f64) -> Self {
        let (warn, fail) = match Link::of_net(net) {
            Some(Link::Pcie | Link::SuperSpeed) => (2.5, Some(5.0)),
            Some(Link::Hdmi) => (5.0, Some(25.0)),
            Some(Link::Usb) => (12.5, Some(25.0)),
            Some(Link::Ethernet) => (25.0, Some(50.0)),
            None => (generic_ps, None),
        };
        Self { warn, fail }
    }
}

/// The copper of all pairs, by net.
struct Copper<'a> {
    of_net: HashMap<&'a str, Vec<&'a Shape>>,
    stack: Option<Stack>,
}

/// A part, or two side by side, with the pads that the halves have there.
struct End<'a> {
    name: String,
    pads: [Vec<Pad<'a>>; 2],
}

/// A pad of a part on all of its layers.
#[derive(Clone)]
struct Pad<'a> {
    part: &'a str,
    number: &'a str,
    at: Point,
    terminal: Terminal,
}

impl<'a> Copper<'a> {
    fn of(model: &'a Model<'_>, pairs: &[[&'a str; 2]]) -> Self {
        let nets: BTreeSet<&str> = pairs.iter().flatten().copied().collect();
        let mut of_net: HashMap<&str, Vec<&Shape>> = HashMap::new();
        for shape in &model.board.shapes {
            let net = shape.net.as_deref().and_then(|own| nets.get(own));
            if let Some(net) = net {
                of_net.entry(net).or_default().push(shape);
            }
        }
        Self {
            of_net,
            stack: Stack::of(model.board, model.facts).ok(),
        }
    }

    fn skew(&self, model: &Model<'_>, pair: [&str; 2], settings: &Settings) -> Skew {
        let by_way = self
            .stack
            .as_ref()
            .and_then(|stack| self.by_way(model, stack, pair, settings));
        by_way.unwrap_or_else(|| {
            let [one, other] = pair.map(|net| all_tracks(model, net, settings));
            Skew {
                picoseconds: (one - other).abs(),
                between: None,
            }
        })
    }

    /// Between the two parts that are farthest apart along the pair. Where a part
    /// has a pad of each half more than once, such as a socket for a plug that fits
    /// both ways round, the worse way counts.
    fn by_way(
        &self,
        model: &Model<'_>,
        stack: &Stack,
        pair: [&str; 2],
        settings: &Settings,
    ) -> Option<Skew> {
        let boards = pair.map(|net| BoardGeometry {
            shapes: self.of_net[net].iter().copied().cloned().collect(),
            copper_layers: model.board.copper_layers.clone(),
            ..BoardGeometry::default()
        });
        let wires = [0, 1].map(|half| Wires::new(&boards[half], stack, pair[half]));
        let pads = [0, 1].map(|half| pads(&boards[half]));
        let ends = ends(model, pads);
        let pace = Pace {
            outer: settings.ps_per_mm,
            inner: settings.inner_ps_per_mm,
        };
        let mut longest: Option<(f64, Skew)> = None;
        for (index, from) in ends.iter().enumerate() {
            for to in &ends[index + 1..] {
                let mut mean: f64 = 0.0;
                let mut worst: Option<Skew> = None;
                for own in from.places() {
                    for other in to.places() {
                        let way = |half: usize| {
                            let (from, to) = (&own[half].terminal, &other[half].terminal);
                            wires[half].picoseconds(from, to, pace)
                        };
                        let Some((one, two)) = way(0).zip(way(1)) else {
                            continue;
                        };
                        mean = mean.max((one + two) / 2.0);
                        let picoseconds = (one - two).abs();
                        if worst
                            .as_ref()
                            .is_none_or(|own| picoseconds > own.picoseconds)
                        {
                            let between = Some([from.place_name(own), to.place_name(other)]);
                            worst = Some(Skew {
                                picoseconds,
                                between,
                            });
                        }
                    }
                }
                let Some(worst) = worst else { continue };
                if longest.as_ref().is_none_or(|(so_far, _)| mean > *so_far) {
                    longest = Some((mean, worst));
                }
            }
        }
        longest.map(|(_, own)| own)
    }
}

impl<'a> End<'a> {
    /// The pads that belong together, one of each half: those with the same letter
    /// in their number, such as A6 and A7 of a USB-C socket, then the nearest.
    fn places(&self) -> Vec<[&Pad<'a>; 2]> {
        let many = usize::from(self.pads[1].len() > self.pads[0].len());
        let row = |pad: &Pad| letters(pad.number).to_string();
        let places = self.pads[many].iter().filter_map(|own| {
            let far = |other: &&Pad| (row(own) != row(other), distance(own.at, other.at));
            let others = self.pads[1 - many].iter();
            let other = others.min_by(|left, right| {
                let (left, right) = (far(left), far(right));
                left.0.cmp(&right.0).then(left.1.total_cmp(&right.1))
            })?;
            Some(match many {
                0 => [own, other],
                _ => [other, own],
            })
        });
        places.collect()
    }

    fn place_name(&self, [one, other]: [&Pad<'a>; 2]) -> String {
        match self.pads.iter().any(|own| own.len() > 1) {
            true => format!("{} ({}, {})", self.name, one.number, other.number),
            false => self.name.clone(),
        }
    }
}

fn pads(board: &BoardGeometry) -> Vec<Pad<'_>> {
    let mut own: Vec<Pad> = Vec::new();
    for (index, shape) in board.shapes.iter().enumerate() {
        let Some(part) = shape.reference.as_deref() else {
            continue;
        };
        if shape.source != Source::Pad {
            continue;
        }
        let number = shape.pad.as_deref().unwrap_or_default();
        let at = shape_center(shape);
        let is_same = |own: &&mut Pad| {
            own.part == part && own.number == number && distance(own.at, at) < 1e-6
        };
        match own.iter_mut().find(is_same) {
            Some(same) => same.terminal.shapes.push(index),
            None => own.push(Pad {
                part,
                number,
                at,
                terminal: Terminal {
                    name: format!("{part}.{number}"),
                    shapes: vec![index],
                    amps: 0.0,
                    at: None,
                },
            }),
        }
    }
    own
}

/// Where a pair begins and ends: parts with a pad of both halves, and two equal
/// parts side by side with one each. A test point is no end, and a clamp is one
/// only when nothing else is there.
fn ends<'a>(model: &Model<'_>, pads: [Vec<Pad<'a>>; 2]) -> Vec<End<'a>> {
    let parts: HashMap<&str, &Part> = model
        .parts
        .iter()
        .filter(|part| !prefix_is(&part.reference, &["TP"]))
        .map(|part| (part.reference.as_str(), part))
        .collect();
    let mut by_part = pads.map(|own| {
        let mut by_part: BTreeMap<&str, Vec<Pad>> = BTreeMap::new();
        for pad in own.into_iter().filter(|pad| parts.contains_key(pad.part)) {
            by_part.entry(pad.part).or_default().push(pad);
        }
        by_part
    });
    let mut ends = Vec::new();
    let both: Vec<&str> = by_part[0].keys().copied().collect();
    for part in both {
        if by_part[1].contains_key(part) {
            let own = by_part.each_mut().map(|own| own.remove(part));
            ends.push(End {
                name: part.to_string(),
                pads: own.map(Option::unwrap_or_default),
            });
        }
    }
    let [ones, others] = by_part;
    let mut others: Vec<(&str, Vec<Pad>)> = others.into_iter().collect();
    for (one, own) in ones {
        let far = |other: &(&str, Vec<Pad>)| distance(own[0].at, other.1[0].at);
        let is_like =
            |other: &(&str, Vec<Pad>)| letters(one) == letters(other.0) && far(other) <= BESIDE_MM;
        let nearest = (0..others.len())
            .filter(|index| is_like(&others[*index]))
            .min_by(|left, right| far(&others[*left]).total_cmp(&far(&others[*right])));
        if let Some(index) = nearest {
            let (other, its) = others.remove(index);
            ends.push(End {
                name: format!("{one} and {other}"),
                pads: [own, its],
            });
        }
    }
    let is_clamp = |end: &End| parts.get(end.name.as_str()).is_some_and(|own| is_tvs(own));
    if ends.iter().filter(|end| !is_clamp(end)).count() > 1 {
        ends.retain(|end| !is_clamp(end));
    }
    ends
}

fn all_tracks(model: &Model<'_>, net: &str, settings: &Settings) -> f64 {
    let own = model.tracks.iter().filter(|track| track.net == net);
    own.map(|track| match is_outer(&track.layer) {
        true => track.length * settings.ps_per_mm,
        false => track.length * settings.inner_ps_per_mm,
    })
    .sum()
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use crate::ports::TestStatus;
    use pcbcraft_domain::geometry::{BoardGeometry, Point};

    #[test]
    fn a_slow_pair_warns_and_usb_full_speed_fails() {
        let mut board = quiet();
        board
            .shapes
            .push(track("NET_P", "F.Cu", Point::new(10.0, 20.0), 40.0, 0.2));
        board
            .shapes
            .push(track("NET_N", "F.Cu", Point::new(10.0, 21.0), 20.0, 0.2));
        board
            .shapes
            .push(track("USB_D+", "F.Cu", Point::new(10.0, 30.0), 40.0, 0.2));
        board
            .shapes
            .push(track("USB_D-", "F.Cu", Point::new(10.0, 31.0), 34.0, 0.2));
        let lines = run(&board, &spec_only());
        let found = line(&lines, "diff-pair-skew");
        assert_eq!(found.status, TestStatus::Failed, "{:?}", found.details);
        assert!(found
            .details
            .iter()
            .any(|detail| detail.text.contains("NET_P") && detail.text.contains("limit 50")));
        assert!(found
            .details
            .iter()
            .any(|detail| detail.text.contains("USB_D+") && detail.text.contains("limit 25")));
    }

    #[test]
    fn battery_and_speaker_terminals_are_not_pairs() {
        let mut board = quiet();
        for (net, y, length) in [
            ("BAT+", 20.0, 60.0),
            ("BAT-", 22.0, 10.0),
            ("SPK+", 40.0, 60.0),
            ("SPK-", 42.0, 10.0),
        ] {
            board
                .shapes
                .push(track(net, "F.Cu", Point::new(10.0, y), length, 0.5));
        }
        let lines = run(&board, &spec_only());
        let found = line(&lines, "diff-pair-skew");
        assert_eq!(found.status, TestStatus::Passed, "{:?}", found.details);
    }

    #[test]
    fn the_same_length_on_an_inner_layer_is_later() {
        let mut board = quiet();
        board.copper_layers = four_layers();
        for (net, layer, y) in [("NET_P", "F.Cu", 20.0), ("NET_N", "In1.Cu", 21.0)] {
            board
                .shapes
                .push(track(net, layer, Point::new(10.0, y), 40.0, 0.2));
        }
        let lines = run(&board, &spec_only());
        let found = line(&lines, "diff-pair-skew");
        assert_eq!(found.status, TestStatus::Warning);
        assert!(found.texts()[0].contains("60.0 ps"), "{:?}", found.details);
    }

    #[test]
    fn a_sheet_name_does_not_make_a_slow_pair_usb() {
        use super::Limits;
        let of = |net| {
            let own = Limits::of(net, 50.0);
            (own.warn, own.fail)
        };
        assert_eq!(of("/USB/D+"), (12.5, Some(25.0)));
        assert_eq!(of("/USB bridge/CAN_P"), (50.0, None));
        assert_eq!(of("/USB bridge/RS485_P"), (50.0, None));
        assert_eq!(of("HDMI_D0+"), (5.0, Some(25.0)));
    }

    /// `U1` and `J1`, 20 mm apart, joined by a straight line for each half.
    fn joined(names: [&str; 2]) -> BoardGeometry {
        let mut board = quiet();
        for (net, y) in names.iter().zip([20.0, 21.0]) {
            for (part, x) in [("U1", 10.0), ("J1", 30.0)] {
                board.shapes.push(pad(part, net, Point::new(x, y)));
            }
            let own = track(net, "F.Cu", Point::new(10.0, y), 20.0, 0.2);
            board.shapes.push(own);
        }
        board
    }

    fn found(board: &BoardGeometry) -> (TestStatus, String) {
        let lines = run(board, &spec_only());
        let own = line(&lines, "diff-pair-skew");
        (own.status, own.texts().join("; "))
    }

    #[test]
    fn what_hangs_on_a_line_is_no_way_for_the_signal() {
        let mut board = joined(["USB_D+", "USB_D-"]);
        assert_eq!(found(&board).0, TestStatus::Passed);
        // 8 mm to a test point.
        let stub = segment_track(
            "USB_D+",
            "F.Cu",
            Point::new(20.0, 20.0),
            Point::new(20.0, 12.0),
            0.2,
        );
        board.shapes.push(stub);
        board
            .shapes
            .push(pad("TP1", "USB_D+", Point::new(20.0, 12.0)));
        assert_eq!(found(&board).0, TestStatus::Passed);
    }

    #[test]
    fn a_via_costs_time_too() {
        // One half goes to the back and comes again.
        let mut board = joined(["PCIE_TX_P", "PCIE_TX_N"]);
        board
            .shapes
            .retain(|shape| shape.net.as_deref() != Some("PCIE_TX_P") || shape.reference.is_some());
        for (layer, from, length) in [
            ("F.Cu", 10.0, 5.0),
            ("B.Cu", 15.0, 10.0),
            ("F.Cu", 25.0, 5.0),
        ] {
            let at = Point::new(from, 20.0);
            let own = track("PCIE_TX_P", layer, at, length, 0.2);
            board.shapes.push(own);
        }
        for x in [15.0, 25.0] {
            let at = Point::new(x, 20.0);
            let layers = ["F.Cu".to_string(), "B.Cu".to_string()];
            board.shapes.extend(through_via("PCIE_TX_P", at, &layers));
            board.shapes.push(hole("PCIE_TX_P", at));
        }
        let (status, text) = found(&board);
        assert_eq!(status, TestStatus::Failed);
        // Twice through 1.53 mm.
        assert_eq!(
            text,
            "PCIE_TX_P and PCIE_TX_N differ by 21.4 ps from J1 to U1, limit 5 ps"
        );
    }

    #[test]
    fn both_ways_round_of_a_plug_are_measured_and_the_worse_one_counts() {
        let mut board = joined(["USB_D+", "USB_D-"]);
        board
            .shapes
            .retain(|shape| shape.reference.as_deref() != Some("J1"));
        // B6 hangs on A6 by 5 mm more, and B7 lies beside A7.
        for (number, net, at) in [
            ("A6", "USB_D+", (30.0, 20.0)),
            ("A7", "USB_D-", (30.0, 21.0)),
            ("B6", "USB_D+", (30.0, 15.0)),
            ("B7", "USB_D-", (31.0, 21.0)),
        ] {
            let at = Point::new(at.0, at.1);
            let own = numbered_pad("J1", number, net, at, &["F.Cu"]);
            board.shapes.extend(own);
        }
        for (net, from, to) in [
            ("USB_D+", (30.0, 20.0), (30.0, 15.0)),
            ("USB_D-", (30.0, 21.0), (31.0, 21.0)),
        ] {
            let [from, to] = [from, to].map(|(x, y)| Point::new(x, y));
            board.shapes.push(segment_track(net, "F.Cu", from, to, 0.2));
        }
        let (status, text) = found(&board);
        assert_eq!(status, TestStatus::Warning);
        assert_eq!(
            text,
            "USB_D+ and USB_D- differ by 21.6 ps from J1 (B6, B7) to U1, limit 12.5 ps"
        );
    }

    #[test]
    fn two_capacitors_side_by_side_are_an_end() {
        let mut board = joined(["PCIE_TX_P", "PCIE_TX_N"]);
        for (part, net, y) in [("C1", "PCIE_TX_P", 20.0), ("C2", "PCIE_TX_N", 21.0)] {
            for shape in &mut board.shapes {
                if shape.reference.as_deref() == Some("J1") && shape.net.as_deref() == Some(net) {
                    shape.reference = Some(part.into());
                }
            }
            let behind = Point::new(31.0, y);
            board.shapes.push(pad(part, &format!("{net}_C"), behind));
        }
        let lines = run(&board, &spec_only());
        let own = line(&lines, "diff-pair-skew");
        assert_eq!(own.status, TestStatus::Passed);
        assert_eq!(own.notes, ["pairs: PCIE_TX_P"], "a way was found");
    }
}

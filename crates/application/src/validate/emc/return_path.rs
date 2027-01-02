//! Signal vias that change their reference plane: with a via of the plane near
//! by, or with a capacitor when the two planes are ground and a supply.

use std::collections::BTreeMap;

use pcbcraft_domain::geometry::{apply_clearance, distance, BoardGeometry, ClearanceRules, Point};
use serde::Deserialize;
use serde_json::{json, Value};

use super::classify::prefix_is;
use super::clock_routing::clock_tokens;
use super::model::{Model, Part, Zone, LEAST_FARADS};
use super::nets::is_ground;
use super::{finish, number_schema, object_schema, pass};
use crate::geometry::{
    free_json, ground_net, is_signal, round_mm, Barrel, Fit, FreeOptions, Need, Planes, SignalVia,
    NEAR_MM,
};
use crate::ports::{Finding, Repair, TestStatus};
use crate::validate::validator::Line;
use crate::workers::{processors, side_by_side};

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Settings {
    /// Omitted: the larger of 1 mm and twice the thinner outer dielectric.
    stitch_radius_mm: Option<f64>,
    /// How far a capacitor between two planes may be from the via. It needs more
    /// room than a via of ground. A rule of thumb.
    capacitor_mm: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            stitch_radius_mm: None,
            capacitor_mm: 5.0,
        }
    }
}

pub(super) fn schema() -> Value {
    object_schema(json!({
        "stitchRadiusMm": { "type": "number", "exclusiveMinimum": 0 },
        "capacitorMm": number_schema()
    }))
}

/// A via whose return finds no way near by.
struct Lonely {
    via: SignalVia,
    need: Need,
    /// How far what it needs is away. None when the board has none.
    away: Option<f64>,
    /// The nearest capacitor.
    part: Option<String>,
}

pub(super) fn run(model: &Model<'_>, settings: &Settings) -> Line {
    const NAME: &str = "return-path";
    let radius = settings
        .stitch_radius_mm
        .unwrap_or_else(|| (2.0 * model.thinnest_outer_mm()).max(NEAR_MM));
    if !model.vias.iter().any(|via| is_signal(&via.net)) {
        return pass(NAME, "no signal vias");
    }
    let planes = Planes::of(model.board).with_gaps(model.known_gaps());
    let signals = planes.signals(model.board);
    let count = signals.len();
    // A large board has a thousand of them, and pours of many thousand corners.
    let needs = side_by_side(&signals, processors(), |via| planes.need(model.board, via));
    let changing = signals.into_iter().zip(needs);
    let changing: Vec<(SignalVia, Need)> = changing
        .filter(|(_, need)| *need != Need::Nothing)
        .collect();
    if changing.is_empty() {
        return pass(NAME, "no signal via changes its reference plane");
    }
    let to_supply = |own: &&(SignalVia, Need)| matches!(own.1, Need::Capacitor { .. });
    let to_supply = changing.iter().filter(to_supply).count();
    let mut notes = vec![format!(
        "{} of {count} signal vias change their reference plane, {to_supply} of them to a plane of another net",
        changing.len()
    )];
    let ways = Ways::of(model);
    let changes = changing.len();
    let mut lonely: Vec<Lonely> = changing
        .into_iter()
        .filter_map(|(via, need)| ways.lonely(via, need, radius, settings.capacitor_mm))
        .collect();
    let far = |own: &Lonely| own.away.unwrap_or(f64::INFINITY);
    lonely.sort_by(|one, other| far(other).total_cmp(&far(one)));
    let clock = clock_tokens();
    let places = Places::of(model);
    // On a large board this is most of the time of all checks.
    let repairs = side_by_side(&lonely, processors(), |own| match &own.need {
        Need::Capacitor { nets } => Some(Repair {
            text: format!("put 100 nF between {} and {} beside it", nets[0], nets[1]),
            at: None,
        }),
        need => {
            let places = places.as_ref().filter(|places| places.serves(need))?;
            places.near(own.via.at, own.away, radius)
        }
    });
    let findings: Vec<Finding> = lonely
        .into_iter()
        .zip(repairs)
        .map(|(own, repair)| {
            let net = &own.via.net;
            let is_fast = model.is_clock(net, &clock) && model.slow_hertz(net).is_none();
            let status = match is_fast {
                true => TestStatus::Failed,
                false => TestStatus::Warning,
            };
            let limit = match own.need {
                Need::Capacitor { .. } => settings.capacitor_mm,
                _ => radius,
            };
            let finding = Finding::new(status, own.text(&model.told_net(net), &planes, limit))
                .net(net)
                .at(own.via.at)
                .measured(own.away.unwrap_or(f64::INFINITY), limit, "mm")
                .repair(repair);
            match &own.part {
                Some(part) => finding.other_part(part),
                None => finding,
            }
        })
        .collect();
    if findings.len() == changes && changes == count && count > 1 && to_supply == 0 {
        notes = vec![format!(
            "all {count} signal vias lack a ground via within {radius:.1} mm"
        )];
    }
    notes.extend(model.named_clocks(&findings));
    Line {
        notes,
        ..finish(NAME, findings)
    }
}

impl Lonely {
    fn text(&self, net: &str, planes: &Planes, limit: f64) -> String {
        let at = self.via.at;
        let start = format!("{net} via at {:.2},{:.2}", at.x, at.y);
        let away = |none: &str| match (self.away, &self.part) {
            (Some(gap), Some(part)) => format!("the nearest is {part}, {gap:.2} mm away"),
            (Some(gap), None) => format!("the nearest is {gap:.2} mm away"),
            (None, _) => none.to_string(),
        };
        match &self.need {
            Need::Capacitor { nets: [one, other] } => format!(
                "{start} goes from the plane of {one} to that of {other}, and no capacitor joins them within {limit:.1} mm; {}",
                away("the board has none")
            ),
            Need::Via { net, layers } if !is_ground(net) => {
                let [one, other] = layers.map(|layer| planes.name(layer));
                format!(
                    "{start} has no {net} via between its planes on {one} and {other} within {limit:.1} mm; {}",
                    away("the board has none")
                )
            }
            _ => format!(
                "{start} has no ground via within {limit:.1} mm; {}",
                away("the board has none")
            ),
        }
    }
}

/// What the current of a return can take from one plane to another.
struct Ways<'a> {
    barrels: BTreeMap<String, Vec<Barrel>>,
    /// Fitted capacitors, with the pads that a via can be near to.
    capacitors: Vec<&'a Part>,
}

impl<'a> Ways<'a> {
    fn of(model: &'a Model<'_>) -> Self {
        let mut barrels: BTreeMap<String, Vec<Barrel>> = BTreeMap::new();
        for own in Barrel::all(model.board, |net| !is_signal(net)) {
            barrels.entry(own.net.clone()).or_default().push(own);
        }
        let capacitors = model.parts.iter().filter(|part| {
            let farads = model.farads(part);
            prefix_is(&part.reference, &["C"])
                && farads.is_none_or(|own| own >= LEAST_FARADS * (1.0 - 1e-9))
        });
        Self {
            barrels,
            capacitors: capacitors.collect(),
        }
    }

    /// None when what the via needs is near enough.
    fn lonely(&self, via: SignalVia, need: Need, radius: f64, capacitor_mm: f64) -> Option<Lonely> {
        let nearest = |ways: &mut dyn Iterator<Item = &Barrel>| {
            let away = ways.map(|own| distance(own.at, via.at));
            away.min_by(f64::total_cmp)
        };
        let (away, part, limit) = match &need {
            Need::Nothing => return None,
            Need::Ground => {
                let grounds = self.barrels.iter().filter(|(net, _)| is_ground(net));
                let mut grounds = grounds.flat_map(|(_, own)| own);
                (nearest(&mut grounds), None, radius)
            }
            Need::Via { net, layers } => {
                let own = self.barrels.get(net).into_iter().flatten();
                let mut own = own.filter(|own| own.joins(*layers));
                (nearest(&mut own), None, radius)
            }
            Need::Capacitor { nets } => {
                let own = self.capacitors.iter().filter_map(|part| {
                    let gap = |net: &String| {
                        let pads = part.pads.iter().filter(|pad| pad.net == *net);
                        let gaps = pads.map(|pad| distance(pad.at, via.at));
                        gaps.min_by(f64::total_cmp)
                    };
                    let [one, other] = nets.each_ref().map(gap);
                    Some((one?.min(other?), part.reference.clone()))
                });
                let own = own.min_by(|one, other| one.0.total_cmp(&other.0));
                let (away, part) = own.unzip();
                (away, part, capacitor_mm)
            }
        };
        let is_far = away.is_none_or(|away| away + 1e-6 >= limit);
        is_far.then_some(Lonely {
            via,
            need,
            away,
            part,
        })
    }
}

/// How far from a signal via a place for a ground via is looked for, and in
/// which steps, as `find_free` does it.
const REACH_MM: f64 = 5.0;
const STEP_MM: f64 = 0.1;
/// Places tried for one that also has a ground pour.
const PLACES: usize = 20;

/// Where one more ground via fits.
struct Places<'a> {
    /// With the clearances of the project around every shape.
    board: BoardGeometry,
    rules: &'a ClearanceRules,
    /// The net with the most ground copper, and its pours.
    net: &'a str,
    pours: Vec<&'a Zone<'a>>,
}

impl<'a> Places<'a> {
    /// None without rules, or without a pour that a via could go to.
    fn of(model: &'a Model<'a>) -> Option<Self> {
        let rules = model.design.rules.as_deref()?;
        let net = ground_net(model.board)?;
        let mut board = model.board.clone();
        apply_clearance(&mut board, rules);
        Some(Self {
            board,
            rules,
            net,
            pours: model.zones.iter().filter(|zone| zone.net == net).collect(),
        })
    }

    /// Whether a via of this net is what is needed.
    fn serves(&self, need: &Need) -> bool {
        match need {
            Need::Ground => true,
            Need::Via { net, .. } => net == self.net,
            Need::Nothing | Need::Capacitor { .. } => false,
        }
    }

    /// The nearest place that is closer than `present`, the ground via that is
    /// there already. A finding that cannot be repaired with a via says so.
    fn near(&self, at: Point, present: Option<f64>, radius: f64) -> Option<Repair> {
        let reach = present.unwrap_or(REACH_MM).min(REACH_MM);
        let via = Fit::Via {
            net: self.net.to_string(),
            diameter: None,
            drill: None,
        };
        let options = FreeOptions {
            radius: reach,
            step: STEP_MM,
            count: PLACES,
            almost: Some(0),
        };
        // A net class with a via that the board forbids has no answer.
        let free = free_json(&self.board, self.rules, at, &via, &options).ok()?;
        let places = free["free"].as_array()?.iter().filter_map(|place| {
            let at = Point::new(place["at"][0].as_f64()?, place["at"][1].as_f64()?);
            Some((at, place["distanceMm"].as_f64()?))
        });
        let is_closer = |gap: f64| present.is_none_or(|present| gap < present);
        let mut places = places.filter(|(at, gap)| {
            is_closer(*gap) && self.pours.iter().any(|pour| pour.touches(*at, 0.0))
        });
        let net = self.net;
        let Some((at, gap)) = places.next() else {
            let text = match present {
                Some(present) if present <= REACH_MM => {
                    format!("no {net} via fits nearer than that")
                }
                _ => format!("no {net} via fits within {REACH_MM:.0} mm"),
            };
            return Some(Repair { text, at: None });
        };
        let mut text = format!(
            "a {net} via fits at {:.2},{:.2}, {gap:.2} mm away",
            at.x, at.y
        );
        if gap + 1e-6 >= radius {
            text.push_str(", which is nearer but not near enough");
        }
        let at = Some([round_mm(at.x), round_mm(at.y)]);
        Some(Repair { text, at })
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::super::model::Design;
    use super::super::test_support::*;
    use crate::ports::{Repair, TestStatus};
    use pcbcraft_domain::geometry::{
        outline_window, rectangle, BoardGeometry, ClearanceRules, NetClass, Point, Source,
    };

    #[test]
    fn a_clock_via_without_a_ground_via_fails_return_path() {
        let mut board = quiet();
        board.copper_layers = four_layers();
        board.shapes.push(via("SPI_CLK", Point::new(40.0, 40.0)));
        let lines = run(&board, &spec_only());
        assert_eq!(line(&lines, "return-path").status, TestStatus::Failed);
        board.shapes.push(via("GND", Point::new(40.5, 40.0)));
        let lines = run(&board, &spec_only());
        assert_eq!(line(&lines, "return-path").status, TestStatus::Passed);
    }

    #[test]
    fn a_slow_clock_only_warns_when_somebody_says_how_slow_it_is() {
        let mut board = quiet();
        board.copper_layers = four_layers();
        board.shapes.push(via("CLK32", Point::new(40.0, 40.0)));
        let found = |hertz: Option<f64>| {
            let mut design = Design::default();
            let own = hertz.map(|hertz| ("CLK32".to_string(), hertz.into()));
            design.product.frequencies.extend(own);
            let lines = run_with_design(&board, &design, &spec_only());
            let own = line(&lines, "return-path");
            (own.status, own.printed().join("; "))
        };
        let (status, text) = found(None);
        assert_eq!(status, TestStatus::Failed);
        let note = "taken for fast clocks by their names: CLK32. One below 1 MHz only warns when product.frequencies names it";
        assert!(text.contains(note), "{text}");
        let (status, text) = found(Some(32768.0));
        assert_eq!(status, TestStatus::Warning);
        assert!(
            text.contains("CLK32 (32.768 kHz) via at 40.00,40.00"),
            "{text}"
        );
        assert!(!text.contains("by their names"), "{text}");
        let (status, text) = found(Some(8e6));
        assert_eq!(status, TestStatus::Failed);
        assert!(!text.contains("by their names"), "{text}");
    }

    #[test]
    fn the_via_farthest_from_ground_comes_first_with_its_distance() {
        let mut board = bare();
        board.shapes.push(via("GND", Point::new(40.0, 40.0)));
        board.shapes.push(via("SDA", Point::new(44.0, 40.0)));
        board.shapes.push(via("SCL", Point::new(47.0, 40.0)));
        let lines = run(&board, &spec_only());
        let found = line(&lines, "return-path");
        let radius = found.details[0].limit.unwrap();
        assert_eq!(
            found.texts()[0],
            format!(
                "SCL via at 47.00,40.00 has no ground via within {radius:.1} mm; the nearest is 7.00 mm away"
            )
        );
        assert_eq!(
            found
                .details
                .iter()
                .map(|finding| (finding.net.as_deref(), finding.at, finding.value))
                .collect::<Vec<_>>(),
            [
                (Some("SCL"), Some([47.0, 40.0]), Some(7.0)),
                (Some("SDA"), Some([44.0, 40.0]), Some(4.0)),
            ]
        );
        assert_eq!(
            found.notes,
            [format!(
                "all 2 signal vias lack a ground via within {radius:.1} mm"
            )]
        );
    }

    #[test]
    fn a_board_without_a_ground_via_has_no_distance_to_one() {
        let mut board = bare();
        board.shapes.push(via("SDA", Point::new(42.5, 40.0)));
        let lines = run(&board, &spec_only());
        let found = line(&lines, "return-path");
        assert!(found.texts()[0].ends_with("; the board has none"));
        assert_eq!(found.details[0].value, None);
    }

    /// The board of the checks above with rules, so that a via can be placed.
    fn repaired(board: &BoardGeometry) -> Option<Repair> {
        let default = NetClass {
            name: "Default".into(),
            clearance: Some(0.2),
            via_diameter: Some(0.6),
            via_drill: Some(0.3),
            ..NetClass::default()
        };
        let design = Design {
            rules: Some(Arc::new(ClearanceRules {
                min_clearance: 0.2,
                classes: vec![default],
                ..ClearanceRules::default()
            })),
            ..Design::default()
        };
        let lines = run_with_design(board, &design, &spec_only());
        line(&lines, "return-path").details[0].repair.clone()
    }

    #[test]
    fn a_finding_says_where_a_ground_via_fits() {
        let mut board = bare();
        board.shapes.push(via("SCL", Point::new(40.0, 40.0)));
        let repair = repaired(&board).unwrap();
        // 0.3 + 0.2 + 0.3 mm from the middle of the via.
        assert_eq!(repair.text, "a GND via fits at 40.00,39.20, 0.80 mm away");
        assert_eq!(repair.at, Some([40.0, 39.2]));

        // Copper of another net all around, up to the ground via that is there.
        board.shapes.push(via("GND", Point::new(44.5, 40.0)));
        let mut large = pad("J1", "SDA", Point::new(40.0, 40.0));
        large.occupied = rectangle(Point::new(40.0, 40.0), 12.0, 12.0);
        board.shapes.push(large);
        let repair = repaired(&board).unwrap();
        assert_eq!(repair.text, "no GND via fits nearer than that");
        assert_eq!(repair.at, None);
    }

    /// Six layers: signal, GND plane, signal, signal, GND plane, signal.
    fn six_layers() -> BoardGeometry {
        let mut board = bare();
        board.shapes.retain(|shape| shape.source != Source::Zone);
        board.copper_layers = ["F.Cu", "In1.Cu", "In2.Cu", "In3.Cu", "In4.Cu", "B.Cu"]
            .map(String::from)
            .to_vec();
        for layer in ["In1.Cu", "In4.Cu"] {
            board
                .shapes
                .push(zone("GND", layer, Point::new(50.0, 40.0), 98.0, 78.0));
        }
        board
    }

    fn clock_via(board: &mut BoardGeometry, from: &str, to: &str) {
        let at = Point::new(40.0, 40.0);
        board
            .shapes
            .extend(through_via("SPI_CLK", at, &board.copper_layers.clone()));
        board.shapes.push(segment_track(
            "SPI_CLK",
            from,
            Point::new(10.0, 40.0),
            at,
            0.2,
        ));
        board.shapes.push(segment_track(
            "SPI_CLK",
            to,
            at,
            Point::new(70.0, 40.0),
            0.2,
        ));
    }

    #[test]
    fn a_via_between_layers_on_the_same_plane_needs_no_return_via() {
        let mut board = six_layers();
        clock_via(&mut board, "F.Cu", "In2.Cu");
        let lines = run(&board, &spec_only());
        let found = line(&lines, "return-path");
        assert_eq!(found.status, TestStatus::Passed, "{:?}", found.details);
        assert_eq!(
            found.texts(),
            vec!["no signal via changes its reference plane"]
        );
    }

    #[test]
    fn a_via_between_layers_on_different_planes_needs_a_return_via() {
        let mut board = six_layers();
        clock_via(&mut board, "F.Cu", "B.Cu");
        let lines = run(&board, &spec_only());
        assert_eq!(line(&lines, "return-path").status, TestStatus::Failed);
        board.shapes.extend(through_via(
            "GND",
            Point::new(40.6, 40.0),
            &board.copper_layers.clone(),
        ));
        let lines = run(&board, &spec_only());
        assert_eq!(line(&lines, "return-path").status, TestStatus::Passed);
    }

    /// F.Cu to B.Cu between a plane of ground and one of `net`, with a stackup.
    fn over_to(net: &str) -> BoardGeometry {
        let mut board = bare();
        board.shapes.retain(|shape| shape.source != Source::Zone);
        board.copper_layers = four_layers();
        let middle = Point::new(50.0, 40.0);
        for (net, layer) in [("GND", "In1.Cu"), (net, "In2.Cu")] {
            board.shapes.push(zone(net, layer, middle, 98.0, 78.0));
        }
        clock_via(&mut board, "F.Cu", "B.Cu");
        board
    }

    fn capacitor(board: &mut BoardGeometry, x: f64) {
        board.shapes.push(pad("C1", "+3V3", Point::new(x, 40.0)));
        board
            .shapes
            .push(pad("C1", "GND", Point::new(x + 1.0, 40.0)));
    }

    #[test]
    fn between_ground_and_a_supply_only_a_capacitor_helps() {
        let mut board = over_to("+3V3");
        let layers = four_layers();
        board
            .shapes
            .extend(through_via("GND", Point::new(40.6, 40.0), &layers));
        let found = |board: &BoardGeometry, value: Option<&str>, unfitted: bool| {
            let mut design = Design::default();
            let value = value.map(|value| ("C1".to_string(), value.to_string()));
            design.values.extend(value);
            if unfitted {
                design.unfitted.insert("C1".into());
            }
            let lines = run_with_design(board, &design, &spec_only());
            let own = line(&lines, "return-path").clone();
            (own.status, own.texts().join("; "))
        };
        let (status, text) = found(&board, None, false);
        assert_eq!(status, TestStatus::Failed);
        assert_eq!(text, "SPI_CLK via at 40.00,40.00 goes from the plane of GND to that of +3V3, and no capacitor joins them within 5.0 mm; the board has none");
        capacitor(&mut board, 43.0);
        assert_eq!(found(&board, None, false).0, TestStatus::Passed);
        assert_eq!(found(&board, Some("100nF"), false).0, TestStatus::Passed);
        // Too small, and not on the board.
        assert_eq!(found(&board, Some("100pF"), false).0, TestStatus::Failed);
        assert_eq!(found(&board, Some("100nF"), true).0, TestStatus::Failed);

        let mut far = over_to("+3V3");
        capacitor(&mut far, 47.0);
        let (_, text) = found(&far, None, false);
        assert!(text.ends_with("the nearest is C1, 7.00 mm away"), "{text}");
    }

    #[test]
    fn a_via_of_ground_has_to_go_to_both_planes() {
        let mut board = over_to("GND");
        let status = |board: &BoardGeometry| line(&run(board, &spec_only()), "return-path").status;
        let at = Point::new(40.6, 40.0);
        let mut wrong = board.clone();
        wrong.shapes.extend(through_via("AGND", at, &four_layers()));
        assert_eq!(status(&wrong), TestStatus::Failed);
        let blind = ["F.Cu".to_string(), "In1.Cu".to_string()];
        let mut short = board.clone();
        short.shapes.extend(through_via("GND", at, &blind));
        assert_eq!(status(&short), TestStatus::Failed);
        board.shapes.extend(through_via("GND", at, &four_layers()));
        assert_eq!(status(&board), TestStatus::Passed);
    }

    #[test]
    fn a_plane_counts_only_where_its_copper_is() {
        // Ground on a quarter of the third layer, near the via or far from it.
        let status = |x: f64| {
            let mut board = over_to("GND");
            board
                .shapes
                .retain(|own| own.source != Source::Zone || own.layer != "In2.Cu");
            let at = Point::new(x, 40.0);
            board.shapes.push(zone("GND", "In1.Cu", at, 30.0, 78.0));
            board.shapes.retain(|own| {
                own.source != Source::Zone || outline_window(&own.occupied).width() < 40.0
            });
            // Both layers lie beside the second one.
            board.shapes.retain(|own| own.source != Source::Track);
            for layer in ["F.Cu", "In2.Cu"] {
                let from = Point::new(10.0, 40.0);
                let to = Point::new(40.0, 40.0);
                board
                    .shapes
                    .push(segment_track("SPI_CLK", layer, from, to, 0.2));
            }
            line(&run(&board, &spec_only()), "return-path").status
        };
        assert_eq!(status(40.0), TestStatus::Passed);
        assert_eq!(status(80.0), TestStatus::Failed);
    }

    #[test]
    fn of_two_planes_the_nearer_one_carries_the_return() {
        // Signal, GND, signal, GND, signal, signal: the third layer is five times
        // as far from the second one as from the fourth.
        let mut board = six_layers();
        board
            .shapes
            .retain(|own| own.source != Source::Zone || own.layer != "In4.Cu");
        board
            .shapes
            .push(zone("GND", "In3.Cu", Point::new(50.0, 40.0), 98.0, 78.0));
        clock_via(&mut board, "F.Cu", "In2.Cu");
        let status = |heights: &[f64]| {
            let lines = run_with_facts(&board, &stackup(heights), &spec_only());
            line(&lines, "return-path").status
        };
        assert_eq!(status(&[0.1, 0.55, 0.11, 0.55, 0.1]), TestStatus::Failed);
        assert_eq!(status(&[0.1, 0.2, 0.2, 0.55, 0.1]), TestStatus::Passed);
        // Nobody knows the heights.
        assert_eq!(status(&[]), TestStatus::Passed);
    }

    #[test]
    fn a_supply_via_needs_no_return_via() {
        let mut board = bare();
        board.shapes.push(via("+3V3", Point::new(40.0, 40.0)));
        let lines = run(&board, &spec_only());
        let found = line(&lines, "return-path");
        assert_eq!(found.status, TestStatus::Passed, "{:?}", found.details);
    }
}

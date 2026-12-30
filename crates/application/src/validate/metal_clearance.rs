//! Copper of another net under a nut, a washer, or the head of a screw. Only
//! solder mask is between them, and a screw that is tightened rubs through it.
//! No board file draws the metal, so neither KiCad's DRC nor the fab sees it.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result};
use pcbcraft_domain::footprint::{Footprint, Metal, METAL_FIELD};
use pcbcraft_domain::geometry::{
    filled_separation, outline_window, window_gap, BoardGeometry, Outline, Point, Shape, Source,
    Window,
};
use pcbcraft_domain::names::{is_unconnected, natural};
use pcbcraft_domain::net::roles::is_ground;
use serde::Deserialize;
use serde_json::{json, Value};

use super::attributes::is_mounting_hole;
use super::scheduler::TestContext;
use super::validator::{ready_jobs, some, spec_schema, Job, Line, ValidatorInterface};
use crate::ports::{Finding, TestStatus};

pub struct MetalClearance;

/// Findings printed for one part. There is one for each net and side.
const CAP: usize = 20;
/// Pads named in one finding.
const NAMED: usize = 4;
/// The line that names the holes without the field.
const OTHER_HOLES: &str = "other-holes";

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Spec {
    project: String,
    /// Copper that is closer to the edge of the metal than this warns.
    #[serde(default = "play_mm")]
    warn_mm: f64,
}

/// A screw is that far off the middle of its hole: M3 in 3.4 mm.
fn play_mm() -> f64 {
    0.2
}

impl ValidatorInterface for MetalClearance {
    fn type_name(&self) -> &'static str {
        "MetalClearance"
    }

    fn groups(&self) -> &'static [&'static str] {
        &["quick", "pcb"]
    }

    fn schema(&self) -> Value {
        spec_schema(
            json!({
                "project": { "type": "string", "minLength": 1 },
                "warnMm": { "type": "number", "minimum": 0 }
            }),
            &["project"],
        )
    }

    fn scaffold(&self, project: &str) -> Value {
        json!({ "project": project, "warnMm": play_mm() })
    }

    fn run(&self, file_name: &str, spec: &Value, ctx: &TestContext<'_>) -> Result<Vec<Job>> {
        let spec: Spec = serde_json::from_value(spec.clone()).context("spec MetalClearance")?;
        let project = Path::new(&spec.project);
        let board = ctx.boards.load(project)?;
        let parts = ctx.boards.footprints(project)?;
        Ok(ready_jobs(file_name, lines(&board, &parts, spec.warn_mm)))
    }
}

/// Copper on an outer layer that has a net. A picture in the copper has none, and
/// a metal that touches it joins nothing.
struct Copper<'a> {
    shape: &'a Shape,
    net: &'a str,
    window: Window,
}

/// Copper that is under the metal of a part, or close to it.
struct Near<'a> {
    copper: &'a Copper<'a>,
    /// From the middle of the metal, and how far the metal reaches.
    distance: f64,
    reach: f64,
    at: Point,
}

impl Near<'_> {
    fn is_under(&self) -> bool {
        self.distance < self.reach
    }
}

fn lines(board: &BoardGeometry, parts: &[Footprint], warn_mm: f64) -> Vec<Line> {
    let outer = |shape: &&Shape| matches!(shape.layer.as_str(), "F.Cu" | "B.Cu");
    let copper: Vec<Copper> = board
        .shapes
        .iter()
        .filter(outer)
        .filter_map(|shape| {
            let is_copper = matches!(
                shape.source,
                Source::Track | Source::Pad | Source::Via | Source::Zone | Source::Graphic
            );
            let net = shape.net.as_deref().filter(|net| !net.is_empty())?;
            is_copper.then(|| Copper {
                shape,
                net,
                window: outline_window(&shape.occupied),
            })
        })
        .collect();
    let mut parts: Vec<&Footprint> = parts.iter().collect();
    parts.sort_by_cached_key(|part| natural(&part.reference));
    let (with, without): (Vec<&Footprint>, Vec<&Footprint>) =
        parts.into_iter().partition(|part| part.metal.is_some());
    let mut found: Vec<Line> = with
        .iter()
        .map(|part| part_line(part, &copper, warn_mm))
        .collect();
    let holes = without
        .iter()
        .filter(|part| is_mounting_hole(&part.id) || part.is_screw_hole());
    let holes: Vec<String> = holes.map(|part| part.reference.clone()).collect();
    let mut notes = Vec::new();
    if with.is_empty() {
        notes.push(format!(
            "no part has the field {METAL_FIELD}, so nothing was checked"
        ));
    }
    if !holes.is_empty() {
        notes.push(format!(
            "without {METAL_FIELD}, so copper under a screw there is not found: {}",
            some(&holes, CAP)
        ));
    }
    if !notes.is_empty() {
        found.push(Line {
            name: match with.is_empty() {
                true => String::new(),
                false => OTHER_HOLES.into(),
            },
            subtest: !with.is_empty(),
            notes,
            ..Line::default()
        });
    }
    found
}

fn part_line(part: &Footprint, copper: &[Copper], warn_mm: f64) -> Line {
    let text = part.metal.as_deref().unwrap_or_default();
    let reference = part.reference.as_str();
    let Some(metal) = Metal::parse(text) else {
        let text = format!(
            "{METAL_FIELD} is \"{text}\": write 8, or front 8, back 6, in millimetres with a point"
        );
        let finding = Finding::new(TestStatus::Failed, text).part(reference);
        return Line::from_findings(reference, vec![finding], CAP);
    };
    let near = near(part, &metal, copper, warn_mm);
    let is_own = |near: &&Near| {
        let shape = near.copper.shape;
        shape.source == Source::Pad && shape.reference.as_deref() == Some(reference)
    };
    let (own, others): (Vec<&Near>, Vec<&Near>) = near.iter().partition(is_own);
    let touched = own.iter().filter(|near| near.is_under());
    let touched = touched.map(|near| near.copper.net);
    let mut nets: BTreeSet<&str> = touched.filter(|net| !is_unconnected(net)).collect();
    let mut said = format!("metal of {}", said_sides(&metal));
    if nets.is_empty() {
        // The case is ground on most devices, so a pour of ground may be there.
        // Of two grounds only one is right: the metal would join them.
        let grounds = others.iter().filter(|near| is_ground(near.copper.net));
        let ground = grounds.min_by(|a, b| a.distance.total_cmp(&b.distance));
        nets.extend(ground.map(|near| near.copper.net));
        said += match ground {
            Some(_) => ", not connected, over ",
            None => ", not connected",
        };
    } else {
        said += ", on ";
    }
    said += &nets.iter().copied().collect::<Vec<_>>().join(" and ");
    let mut findings: Vec<Finding> = too_narrow(part, &metal).into_iter().collect();
    findings.extend(joined(reference, &own));
    let mut groups: BTreeMap<(&str, &str), Vec<&Near>> = BTreeMap::new();
    for near in others {
        if !nets.contains(near.copper.net) {
            let group = (near.copper.shape.layer.as_str(), near.copper.net);
            groups.entry(group).or_default().push(near);
        }
    }
    let groups = groups.into_iter();
    findings.extend(groups.filter_map(|((layer, net), group)| {
        Some(finding(&group, net, warn_mm)?.part(reference).on(layer))
    }));
    let mut line = Line::from_findings(reference, findings, CAP);
    line.notes.push(said);
    line
}

/// The metal lies on pads of its own part that have different nets.
fn joined(reference: &str, own: &[&Near]) -> Option<Finding> {
    let mut nets: BTreeMap<&str, Vec<&Near>> = BTreeMap::new();
    for near in own.iter().filter(|near| near.is_under()) {
        if !is_unconnected(near.copper.net) {
            nets.entry(near.copper.net).or_default().push(near);
        }
    }
    let (one, other) = (nets.values().next()?, nets.values().nth(1)?);
    let named = nets.iter();
    let named = named.map(|(net, pads)| format!("{net} ({})", things(pads)));
    let named: Vec<String> = named.collect();
    let text = format!("the metal joins {}", named.join(" and "));
    let finding = Finding::new(TestStatus::Failed, text).part(reference);
    let finding = finding.net(one[0].copper.net).at(other[0].at);
    Some(finding.other_net(other[0].copper.net))
}

/// All copper on the sides of the metal that is closer to it than `warn_mm`.
fn near<'a>(
    part: &Footprint,
    metal: &Metal,
    copper: &'a [Copper<'a>],
    warn_mm: f64,
) -> Vec<Near<'a>> {
    let mut middles: Vec<Point> = part.screw_holes().iter().map(|hole| hole.at).collect();
    if middles.is_empty() {
        middles.push(part.place.at);
    }
    let mut found: Vec<Near> = Vec::new();
    for (layer, width) in metal.sides() {
        let reach = width / 2.0;
        let on_side = copper.iter().filter(|copper| copper.shape.layer == layer);
        found.extend(on_side.filter_map(|copper| {
            let gaps = middles.iter().filter_map(|&middle| {
                let least = window_gap(Window::square(middle.x, middle.y, 0.0), copper.window);
                let is_close = least < reach + warn_mm;
                is_close.then(|| nearest(middle, copper.shape))
            });
            let (distance, at) = gaps.min_by(|a, b| a.0.total_cmp(&b.0))?;
            (distance < reach + warn_mm).then_some(Near {
                copper,
                distance,
                reach,
                at,
            })
        }));
    }
    found
}

/// How far the copper is from the middle of the metal, and its closest point.
fn nearest(middle: Point, copper: &Shape) -> (f64, Point) {
    let dot = Outline::Circle {
        center: middle,
        radius: 0.0,
    };
    let gap = filled_separation(&dot, &copper.occupied);
    // The place of a gap is half way between the two.
    let across = |from: f64, half: f64| 2.0 * half - from;
    let at = Point::new(across(middle.x, gap.at.x), across(middle.y, gap.at.y));
    (gap.distance, at)
}

/// One finding for the copper of a net on one side. What is only close is left
/// out when there is copper under the metal too.
fn finding(group: &[&Near], net: &str, warn_mm: f64) -> Option<Finding> {
    let under: Vec<&Near> = group.iter().copied().filter(|n| n.is_under()).collect();
    let is_under = !under.is_empty();
    let told = if is_under { &under[..] } else { group };
    let nearest = told
        .iter()
        .min_by(|a, b| a.distance.total_cmp(&b.distance))?;
    let Near {
        distance, reach, ..
    } = nearest;
    let side = side_of(&nearest.copper.shape.layer);
    let things = things(told);
    let (status, text, limit) = if is_under {
        let text = format!(
            "{things} of {net} under the metal on the {side}: {distance:.2} mm from the middle, \
             and the metal reaches {reach:.2} mm"
        );
        (TestStatus::Failed, text, *reach)
    } else {
        let gap = distance - reach;
        let text = format!(
            "{things} of {net} {gap:.2} mm beside the metal on the {side}, and a screw has play \
             in its hole; {warn_mm:.2} mm is enough"
        );
        (TestStatus::Warning, text, reach + warn_mm)
    };
    let finding = Finding::new(status, text).net(net).at(nearest.at);
    Some(finding.measured(*distance, limit, "mm"))
}

/// `2 tracks, 1 via, pad R3.1`.
fn things(group: &[&Near]) -> String {
    let of = |source: Source| {
        let shapes = group.iter().map(|near| near.copper.shape);
        shapes.filter(move |shape| shape.source == source)
    };
    let mut found = Vec::new();
    for (source, one) in [
        (Source::Track, "track"),
        (Source::Via, "via"),
        (Source::Zone, "pour"),
        (Source::Graphic, "drawing"),
    ] {
        match of(source).count() {
            0 => {}
            1 => found.push(format!("1 {one}")),
            count => found.push(format!("{count} {one}s")),
        }
    }
    let pads: BTreeSet<String> = of(Source::Pad)
        .map(|pad| {
            let name = |text: &Option<String>| text.clone().unwrap_or_default();
            format!("{}.{}", name(&pad.reference), name(&pad.pad))
        })
        .collect();
    let pads: Vec<String> = pads.into_iter().collect();
    if !pads.is_empty() {
        let word = if pads.len() == 1 { "pad" } else { "pads" };
        found.push(format!("{word} {}", some(&pads, NAMED)));
    }
    found.join(", ")
}

/// The size of the thread, such as 3 for M3, is the usual mistake.
fn too_narrow(part: &Footprint, metal: &Metal) -> Option<Finding> {
    let hole = part.screw_holes().first()?.width;
    let (_, width) = metal.sides().find(|(_, width)| *width <= hole)?;
    let text = format!(
        "metal of {width} mm falls through the hole of {hole:.2} mm: {METAL_FIELD} is the width of \
         the head, nut, or washer, not of the thread"
    );
    let finding = Finding::new(TestStatus::Warning, text).part(&part.reference);
    Some(finding.measured(width, hole, "mm"))
}

fn said_sides(metal: &Metal) -> String {
    match (metal.front, metal.back) {
        (Some(front), Some(back)) if front == back => format!("{front} mm on both sides"),
        _ => {
            let sides = metal.sides();
            let sides = sides.map(|(layer, width)| format!("{width} mm on the {}", side_of(layer)));
            sides.collect::<Vec<_>>().join(" and ")
        }
    }
}

fn side_of(layer: &str) -> &'static str {
    match layer {
        "B.Cu" => "back",
        _ => "front",
    }
}

#[cfg(test)]
mod tests {
    use pcbcraft_domain::footprint::{Pad, PadKind, Placed};
    use pcbcraft_domain::geometry::rectangle;

    use super::super::emc::test_support::{bare, numbered_pad, pad, track, via_on, zone};
    use super::*;

    const MIDDLE: Point = Point { x: 50.0, y: 40.0 };

    /// A hole of 3.2 mm in the middle of the board, with what its field says.
    fn hole(reference: &str, field: Option<&str>) -> Footprint {
        Footprint {
            reference: reference.into(),
            id: "MountingHole:MountingHole_3.2mm_M3".into(),
            place: Placed {
                at: MIDDLE,
                ..Placed::default()
            },
            metal: field.map(str::to_string),
            pads: vec![Pad {
                number: String::new(),
                kind: PadKind::Hole,
                shape: "circle".into(),
                at: Point::new(0.0, 0.0),
                turn: 0.0,
                size: (3.2, 3.2),
                offset: Point::new(0.0, 0.0),
                drill: Some((3.2, 3.2)),
                corner: 0.0,
                layers: vec!["*.Cu".into()],
                parts: Vec::new(),
                net: None,
                pin_name: None,
                pin_type: None,
                usage: None,
            }],
            ..Footprint::default()
        }
    }

    /// A board without copper beside what the test adds.
    fn board(copper: Vec<Shape>) -> BoardGeometry {
        let mut board = bare();
        board.shapes = copper;
        board
    }

    fn right_of_the_middle(mm: f64) -> Point {
        Point::new(MIDDLE.x + mm, MIDDLE.y)
    }

    fn checked(copper: Vec<Shape>, field: &str) -> Line {
        let mut lines = lines(&board(copper), &[hole("H1", Some(field))], play_mm());
        assert_eq!(lines.len(), 1);
        lines.remove(0)
    }

    #[test]
    fn tracks_and_vias_under_a_nut_fail_on_the_side_where_the_nut_is() {
        let copper = || {
            vec![
                track("SIG", "B.Cu", right_of_the_middle(2.5), 10.0, 0.2),
                via_on("SIG", right_of_the_middle(3.0), "B.Cu"),
                via_on("SIG", right_of_the_middle(3.0), "F.Cu"),
            ]
        };
        let line = checked(copper(), "front 4, back 8");
        assert_eq!(line.status, TestStatus::Failed);
        assert_eq!(
            line.texts(),
            ["1 track, 1 via of SIG under the metal on the back: 2.50 mm from the middle, and the \
              metal reaches 4.00 mm"]
        );
        let found = &line.details[0];
        assert_eq!((found.value, found.limit), (Some(2.5), Some(4.0)));
        assert_eq!(found.at, Some([52.5, 40.0]));
        assert_eq!(found.layer.as_deref(), Some("B.Cu"));
        assert_eq!(found.net.as_deref(), Some("SIG"));
        assert_eq!(checked(copper(), "8").details.len(), 2);
        assert_eq!(checked(copper(), "front 4").status, TestStatus::Passed);
    }

    #[test]
    fn copper_that_a_loose_screw_would_reach_warns() {
        let at = |mm| checked(vec![via_on("SIG", right_of_the_middle(mm), "F.Cu")], "6");
        let close = at(3.4);
        assert_eq!(close.status, TestStatus::Warning);
        assert_eq!(
            close.texts(),
            [
                "1 via of SIG 0.10 mm beside the metal on the front, and a screw has play in its \
              hole; 0.20 mm is enough"
            ]
        );
        assert_eq!(at(3.6).status, TestStatus::Passed);
    }

    #[test]
    fn a_pour_of_ground_may_lie_under_a_metal_that_is_not_connected() {
        let pour = |net| zone(net, "F.Cu", right_of_the_middle(6.0), 8.0, 8.0);
        let ground = checked(vec![pour("GND")], "6");
        assert_eq!(ground.status, TestStatus::Passed);
        assert_eq!(
            ground.notes,
            ["metal of 6 mm on both sides, not connected, over GND"]
        );
        assert_eq!(checked(vec![pour("+5V")], "6").status, TestStatus::Failed);
        let mut other = pour("AGND");
        other.occupied = rectangle(right_of_the_middle(-6.0), 7.0, 8.0);
        let both = checked(vec![pour("GND"), other], "6");
        assert_eq!(both.details.len(), 1);
        assert_eq!(both.details[0].net.as_deref(), Some("AGND"));
    }

    #[test]
    fn a_metal_on_a_pad_of_its_part_has_the_net_of_the_pad() {
        let ring = |net| {
            let mut ring = pad("H1", net, right_of_the_middle(2.0));
            ring.layer = "B.Cu".into();
            ring
        };
        // The screw joins both sides, so the ring on the back counts on the front.
        let pour = |net| zone(net, "F.Cu", right_of_the_middle(6.0), 8.0, 8.0);
        let line = checked(vec![ring("CHASSIS"), pour("CHASSIS")], "6");
        assert_eq!(line.status, TestStatus::Passed);
        assert_eq!(line.notes, ["metal of 6 mm on both sides, on CHASSIS"]);
        let line = checked(vec![ring("CHASSIS"), pour("GND")], "6");
        assert_eq!(line.status, TestStatus::Failed);
        let line = checked(vec![ring("unconnected-(H1-Pad1)"), pour("GND")], "6");
        assert_eq!(line.status, TestStatus::Passed);
    }

    #[test]
    fn a_metal_on_two_pads_of_its_part_joins_their_nets() {
        let own =
            |number, net, mm| numbered_pad("H1", number, net, right_of_the_middle(mm), &["F.Cu"]);
        let with = |second| checked([own("1", "+5V", 2.0), own("2", second, -2.0)].concat(), "6");
        let line = with("GND");
        assert_eq!(line.status, TestStatus::Failed);
        assert_eq!(
            line.texts(),
            ["the metal joins +5V (pad H1.1) and GND (pad H1.2)"]
        );
        for same in ["+5V", "unconnected-(H1-Pad2)"] {
            assert_eq!(with(same).status, TestStatus::Passed, "{same}");
        }
    }

    #[test]
    fn pads_of_other_parts_are_named_and_copper_without_a_net_is_not() {
        let mut picture = pad("G1", "", right_of_the_middle(2.5));
        picture.source = Source::Graphic;
        picture.net = None;
        let mut copper = numbered_pad("R3", "1", "SIG", right_of_the_middle(3.0), &["F.Cu"]);
        copper.push(picture);
        let line = checked(copper, "7");
        assert_eq!(
            line.texts(),
            [
                "pad R3.1 of SIG under the metal on the front: 2.70 mm from the middle, and the \
              metal reaches 3.50 mm"
            ]
        );
    }

    #[test]
    fn a_field_that_cannot_be_read_fails_and_the_size_of_the_thread_warns() {
        let wrong = checked(Vec::new(), "M3");
        assert_eq!(wrong.status, TestStatus::Failed);
        assert_eq!(
            wrong.texts(),
            ["Metal-Diameter is \"M3\": write 8, or front 8, back 6, in millimetres with a point"]
        );
        let thread = checked(Vec::new(), "3");
        assert_eq!(thread.status, TestStatus::Warning);
        assert_eq!(
            thread.texts(),
            ["metal of 3 mm falls through the hole of 3.20 mm: Metal-Diameter is the width of the \
              head, nut, or washer, not of the thread"]
        );
    }

    #[test]
    fn holes_without_the_field_are_named_and_not_guessed() {
        let under = || board(vec![via_on("SIG", right_of_the_middle(2.0), "F.Cu")]);
        let none = lines(&under(), &[hole("H2", None), hole("H1", None)], play_mm());
        assert_eq!(none.len(), 1);
        assert_eq!(none[0].status, TestStatus::Passed);
        assert!(!none[0].subtest);
        assert_eq!(
            none[0].notes,
            [
                "no part has the field Metal-Diameter, so nothing was checked",
                "without Metal-Diameter, so copper under a screw there is not found: H1, H2"
            ]
        );
        let some = lines(
            &under(),
            &[hole("H1", Some("6")), hole("H2", None)],
            play_mm(),
        );
        let names: Vec<&str> = some.iter().map(|line| line.name.as_str()).collect();
        assert_eq!(names, ["H1", "other-holes"]);
        assert_eq!(some[1].status, TestStatus::Passed);
        let resistor = Footprint {
            reference: "R1".into(),
            ..Footprint::default()
        };
        let no_hole = lines(&under(), &[resistor], play_mm());
        assert_eq!(no_hole[0].notes.len(), 1);
    }
}

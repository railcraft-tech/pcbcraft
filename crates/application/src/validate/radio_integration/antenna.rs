//! The area that has to stay free of copper around an antenna on the board, on
//! every layer, and whether it is at the edge.

use std::collections::{BTreeMap, BTreeSet};

use pcbcraft_domain::footprint::{Footprint, Placed};
use pcbcraft_domain::geometry::{
    boundary_gap, outline_window, overlap, overlap_depth, polygon, window_gap, BoardFacts,
    BoardGeometry, ClearanceClass, Edges, NamedArea, Outline, Point, Pour, Shape, Source,
};
use serde::Deserialize;

use super::line;
use crate::ports::{Finding, TestStatus};
use crate::product::Radio;
use crate::validate::copper::{is_copper, things};
use crate::validate::validator::Line;

/// A module is often set back by this much, so that the panel can be cut.
const AT_THE_EDGE_MM: f64 = 1.0;

/// Two corners in millimetres, as the footprint is drawn in its library: from its
/// anchor, x to the right and y down.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize)]
pub(super) struct KeepOut {
    from: [f64; 2],
    to: [f64; 2],
}

impl KeepOut {
    pub fn is_empty(self) -> bool {
        (0..2).any(|axis| self.from[axis] == self.to[axis])
    }

    fn on_board(self, place: Placed) -> Outline {
        let ([x0, y0], [x1, y1]) = (self.from, self.to);
        let corners = [(x0, y0), (x1, y0), (x1, y1), (x0, y1)];
        polygon(&corners.map(|(x, y)| place.on_board(Point::new(x, y))))
    }
}

/// Parts with an antenna on the board, and where it wants no copper.
pub(super) struct Antennas {
    known: Vec<Antenna>,
    /// Parts of which nobody says it.
    open: Vec<String>,
    /// Parts whose antenna is on a cable.
    external: Vec<String>,
}

struct Antenna {
    part: String,
    /// Where the areas are from, for a person.
    from: &'static str,
    areas: Vec<NamedArea>,
}

impl Antennas {
    pub fn find(
        radios: &[Radio],
        parts: &[Footprint],
        board: &BoardGeometry,
        given: &BTreeMap<String, KeepOut>,
    ) -> Self {
        let mut found = Self {
            known: Vec::new(),
            open: Vec::new(),
            external: Vec::new(),
        };
        let named: BTreeSet<&str> = radios.iter().map(|radio| radio.part.as_str()).collect();
        for name in named {
            // One that has an antenna of its own and a socket needs the area too.
            let mut own = radios.iter().filter(|radio| radio.part == name);
            if own.all(|radio| radio.is_external) {
                found.external.push(name.into());
                continue;
            }
            let place = parts.iter().find(|part| part.reference == name);
            let place = place.map(|part| part.place).unwrap_or_default();
            let (from, areas) = match given.get(name) {
                Some(own) => {
                    let layers = board.copper_layers.clone();
                    let outline = own.on_board(place);
                    (
                        "keepOut",
                        vec![NamedArea::new(name.into(), layers, outline)],
                    )
                }
                None => ("its footprint", drawn(name, place, board)),
            };
            match areas.is_empty() {
                true => found.open.push(name.into()),
                false => found.known.push(Antenna {
                    part: name.into(),
                    from,
                    areas,
                }),
            }
        }
        found
    }

    pub fn keep_out(&self, board: &BoardGeometry, facts: &BoardFacts) -> Line {
        let mut notes = Vec::new();
        let mut findings = Vec::new();
        for part in &self.external {
            notes.push(format!(
                "{part}: its antenna is on a cable, so the board has no area for it"
            ));
        }
        for part in &self.open {
            let text = format!(
                "{part}: its footprint has no rule area for the antenna, one that goes through to \
                 the other side of the board, so no copper was looked at. Draw the area of the \
                 datasheet into the footprint, or give it under keepOut"
            );
            findings.push(Finding::new(TestStatus::Warning, text).part(part));
        }
        for antenna in &self.known {
            notes.push(format!(
                "{}: the area of {}, on {}",
                antenna.part,
                antenna.from,
                antenna.layers(board).join(", ")
            ));
            findings.extend(antenna.copper(board));
            findings.extend(antenna.not_filled(board, facts));
        }
        line("antenna-keep-out", notes, findings)
    }

    /// `None` when no area is known, or the board has no outline to compare with.
    pub fn at_the_edge(&self, board: &BoardGeometry) -> Option<Line> {
        let edges = Edges::of(board);
        if edges.boards.is_empty() || self.known.is_empty() {
            return None;
        }
        let inside = self.known.iter().filter_map(|antenna| {
            let gaps = antenna.areas.iter().map(|area| gap(&area.outline, &edges));
            let gap = gaps.fold(f64::INFINITY, f64::min);
            let part = &antenna.part;
            (gap > AT_THE_EDGE_MM).then(|| {
                let text = format!(
                    "the area of the antenna of {part} ends {gap:.1} mm inside the board; most \
                     antennas want to be at its edge or beyond it, see the datasheet"
                );
                let finding = Finding::new(TestStatus::Warning, text).part(part);
                finding.measured(gap, AT_THE_EDGE_MM, "mm")
            })
        });
        Some(line("antenna-edge", Vec::new(), inside.collect()))
    }
}

/// How far an area is from the closest edge. One that leaves the board is at it.
fn gap(area: &Outline, edges: &Edges) -> f64 {
    let is_on_board = edges.boards.iter().any(|board| overlap(area, board));
    if !is_on_board {
        return 0.0;
    }
    let all = edges.boards.iter().chain(&edges.cutouts);
    let gaps = all.map(|edge| boundary_gap(area, edge).distance);
    gaps.fold(f64::INFINITY, f64::min)
}

/// The rule areas of a footprint that are about its antenna. Many modules also
/// have one for what lies below them, a test pad for example, and that one is
/// only on their own side, often right beside that of the antenna. What goes
/// through to the other side is the antenna, and so is what lies over it.
fn drawn(part: &str, place: Placed, board: &BoardGeometry) -> Vec<NamedArea> {
    let [own_side, other_side] = match place.on_back {
        true => ["B.Cu", "F.Cu"],
        false => ["F.Cu", "B.Cu"],
    };
    let areas = board.shapes.iter().filter(|shape| {
        let ClearanceClass::Keepout(forbids) = shape.clearance_class else {
            return false;
        };
        let is_own = shape.reference.as_deref() == Some(part);
        is_own && shape.source == Source::Keepout && (forbids.pours || forbids.tracks)
    });
    let (through, others): (Vec<&Shape>, Vec<&Shape>) =
        areas.partition(|shape| shape.layer == other_side);
    let is_over = |own: &&Shape| {
        let mut through = through.iter();
        through.any(|area| shares_room(&own.occupied, &area.occupied))
    };
    let others = others.into_iter().filter(is_over);
    let area = |shape: &Shape, layers| NamedArea::new(part.into(), layers, shape.occupied.clone());
    // An antenna without a module has a feed on its own side, with pads that the
    // area leaves out there. So its own side has only what is drawn on it.
    let layers = board.copper_layers.iter().filter(|own| *own != own_side);
    let layers: Vec<String> = layers.cloned().collect();
    let through = through.iter().map(|own| area(own, layers.clone()));
    let others = others.map(|own| area(own, vec![own.layer.clone()]));
    through.chain(others).collect()
}

/// Two areas that only touch at an edge do not.
fn shares_room(a: &Outline, b: &Outline) -> bool {
    overlap(a, b) && overlap_depth(a, b) > 0.01
}

impl Antenna {
    fn layers<'a>(&self, board: &'a BoardGeometry) -> Vec<&'a str> {
        let layers = board.copper_layers.iter().map(String::as_str);
        let is_looked_at = |layer: &&str| self.areas.iter().any(|area| area.is_on(Some(layer)));
        layers.filter(is_looked_at).collect()
    }

    /// One finding for the copper of a net, on all layers together: a via through
    /// the board is one mistake.
    fn copper(&self, board: &BoardGeometry) -> Vec<Finding> {
        let mut nets: BTreeMap<&str, Vec<&Shape>> = BTreeMap::new();
        for area in &self.areas {
            let window = outline_window(&area.outline);
            let shapes = board.shapes.iter().enumerate();
            let inside = shapes.filter(|(index, shape)| {
                let is_own = shape.reference.as_deref() == Some(self.part.as_str());
                is_copper(shape)
                    && !is_own
                    && area.is_on(Some(&shape.layer))
                    && window_gap(window, board.shape_window(*index).occupied) <= 0.0
                    && area.is_reached_by(&shape.occupied)
            });
            for (_, shape) in inside {
                let net = shape.net.as_deref().unwrap_or_default();
                let known = nets.entry(net).or_default();
                if !known.iter().any(|own| std::ptr::eq(*own, shape)) {
                    known.push(shape);
                }
            }
        }
        let nets = nets.into_iter();
        nets.map(|(net, shapes)| self.finding(net, &shapes, &board.copper_layers))
            .collect()
    }

    fn finding(&self, net: &str, shapes: &[&Shape], layers: &[String]) -> Finding {
        let layers = layers.iter().map(String::as_str);
        let has_it = |layer: &&str| shapes.iter().any(|shape| shape.layer == *layer);
        let layers: Vec<&str> = layers.filter(has_it).collect();
        let mut things_once: Vec<&Shape> = Vec::new();
        for shape in shapes {
            let is_same = |own: &&Shape| {
                shape.source == Source::Via
                    && own.source == Source::Via
                    && own.occupied == shape.occupied
            };
            if !things_once.iter().any(is_same) {
                things_once.push(shape);
            }
        }
        let of = match net {
            "" => "without a net".to_string(),
            net => format!("of {net}"),
        };
        let text = format!(
            "{} {of} in the area of the antenna of {}, on {}",
            things(&things_once),
            self.part,
            layers.join(", ")
        );
        let at = shapes.iter().map(|shape| self.place(shape)).next();
        let mut finding = Finding::new(TestStatus::Failed, text).part(&self.part);
        if !net.is_empty() {
            finding = finding.net(net);
        }
        if let [layer] = layers[..] {
            finding = finding.on(layer);
        }
        match at {
            Some(at) => finding.at(at),
            None => finding,
        }
    }

    /// A place to look at: where the boxes of a shape and of an area meet.
    fn place(&self, shape: &Shape) -> Point {
        let own = outline_window(&shape.occupied);
        let areas = self.areas.iter().map(|area| outline_window(&area.outline));
        let meets = areas.filter_map(|area| {
            let (x_min, x_max) = (own.x_min.max(area.x_min), own.x_max.min(area.x_max));
            let (y_min, y_max) = (own.y_min.max(area.y_min), own.y_max.min(area.y_max));
            let middle = Point::new((x_min + x_max) / 2.0, (y_min + y_max) / 2.0);
            (x_min <= x_max && y_min <= y_max).then_some(middle)
        });
        meets.into_iter().next().unwrap_or(own.center())
    }

    /// A zone that nobody filled looks like free space.
    fn not_filled(&self, board: &BoardGeometry, facts: &BoardFacts) -> Vec<Finding> {
        let zones = facts.empty_zones.iter().filter(|zone| {
            let is_same = |pour: &&Pour| {
                pour.net.as_deref() == Some(zone.net.as_str()) && pour.layers == zone.layers
            };
            let mut pours = board.pours.iter().filter(is_same);
            pours.any(|pour| {
                self.areas.iter().any(|area| {
                    let is_on = |layer: &String| area.is_on(Some(layer));
                    pour.layers.iter().any(is_on) && area.is_reached_by(&pour.outline)
                })
            })
        });
        let findings = zones.map(|zone| {
            let layers = zone.layers.join(", ");
            let text = format!(
                "the zone of {} on {layers} reaches into the area of the antenna of {} and has no \
                 copper in the file: fill the zones, save, and run this again",
                zone.net, self.part
            );
            Finding::new(TestStatus::Warning, text)
                .part(&self.part)
                .net(&zone.net)
        });
        findings.collect()
    }
}

#[cfg(test)]
mod tests {
    use pcbcraft_domain::geometry::{rectangle, EmptyZone, Forbids, IslandRule, PadForm, PadLink};
    use serde_json::json;

    use super::*;
    use crate::validate::emc::test_support::{
        bare, four_layers, numbered_pad, pad, shape, through_via, track, via_on, zone,
    };

    /// At the right edge of a board that goes from 0 to 100 and from 0 to 80.
    const MIDDLE: Point = Point { x: 96.0, y: 40.0 };

    fn radio() -> Radio {
        Radio {
            part: "U1".into(),
            name: None,
            band: 2.4e9,
            power: None,
            chains: None,
            gain: None,
            loss: None,
            is_external: false,
        }
    }

    fn area(layer: &str) -> Shape {
        let mut area = shape(
            Source::Keepout,
            layer,
            Some("U1"),
            None,
            rectangle(MIDDLE, 8.0, 18.0),
            None,
        );
        area.clearance_class = ClearanceClass::Keepout(Forbids {
            tracks: true,
            vias: true,
            pads: false,
            pours: true,
            parts: false,
        });
        area
    }

    /// Four layers, with the area on both sides and nowhere else, as a footprint
    /// for a board with two layers has it.
    fn board(copper: Vec<Shape>) -> BoardGeometry {
        let mut board = bare();
        board.copper_layers = four_layers();
        board.shapes.pop();
        board.shapes.extend([area("F.Cu"), area("B.Cu")]);
        board.shapes.extend(copper);
        board
    }

    fn module(place: Placed) -> Footprint {
        Footprint {
            reference: "U1".into(),
            place,
            ..Footprint::default()
        }
    }

    fn found(board: &BoardGeometry) -> Antennas {
        let parts = [module(Placed::default())];
        Antennas::find(&[radio()], &parts, board, &BTreeMap::new())
    }

    fn checked(copper: Vec<Shape>) -> Line {
        let board = board(copper);
        found(&board).keep_out(&board, &BoardFacts::default())
    }

    #[test]
    fn one_via_on_an_inner_layer_below_the_antenna_is_found() {
        let line = checked(vec![via_on("SIG", MIDDLE, "In1.Cu")]);
        assert_eq!(line.status, TestStatus::Failed);
        assert_eq!(
            line.texts(),
            ["1 via of SIG in the area of the antenna of U1, on In1.Cu"]
        );
        let found = &line.details[0];
        assert_eq!(found.at, Some([96.0, 40.0]));
        assert_eq!(found.layer.as_deref(), Some("In1.Cu"));
        assert_eq!(
            line.notes,
            ["U1: the area of its footprint, on F.Cu, In1.Cu, In2.Cu, B.Cu"]
        );
        let clear = checked(vec![via_on("SIG", Point::new(90.0, 40.0), "In1.Cu")]);
        assert_eq!(clear.status, TestStatus::Passed);
    }

    #[test]
    fn a_via_through_the_board_is_one_finding_and_other_copper_is_named() {
        let mut copper = through_via("GND", MIDDLE, &four_layers());
        copper.push(track("GND", "In2.Cu", Point::new(80.0, 45.0), 14.0, 0.2));
        copper.push(zone("GND", "In2.Cu", Point::new(50.0, 40.0), 90.0, 80.0));
        copper.extend(numbered_pad("C3", "1", "+3V3", MIDDLE, &["B.Cu"]));
        let line = checked(copper);
        assert_eq!(
            line.texts(),
            [
                "pad C3.1 of +3V3 in the area of the antenna of U1, on B.Cu",
                "1 track, 1 via, 1 pour of GND in the area of the antenna of U1, on F.Cu, In1.Cu, \
                 In2.Cu, B.Cu"
            ]
        );
    }

    #[test]
    fn a_pour_that_ends_at_the_area_and_the_pads_of_the_module_are_no_finding() {
        let line = checked(vec![
            zone("GND", "In1.Cu", Point::new(46.0, 40.0), 92.0, 80.0),
            pad("U1", "GND", MIDDLE),
        ]);
        assert_eq!(line.status, TestStatus::Passed, "{:?}", line.texts());
    }

    #[test]
    fn copper_without_a_net_is_copper_too() {
        let mut logo = pad("G1", "", MIDDLE);
        logo.source = Source::Graphic;
        logo.net = None;
        let mut hole = pad("H1", "", MIDDLE);
        hole.pad_form = Some(PadForm::NonPlated);
        let line = checked(vec![logo, hole]);
        assert_eq!(
            line.texts(),
            ["1 drawing without a net in the area of the antenna of U1, on F.Cu"]
        );
    }

    #[test]
    fn an_area_only_on_the_side_of_the_module_is_not_taken_for_the_antenna() {
        let mut board = board(vec![via_on("SIG", MIDDLE, "F.Cu")]);
        board
            .shapes
            .retain(|own| own.source != Source::Keepout || own.layer != "B.Cu");
        let antennas = found(&board);
        let line = antennas.keep_out(&board, &BoardFacts::default());
        assert_eq!(line.status, TestStatus::Warning);
        assert!(line.texts()[0].starts_with("U1: its footprint has no rule area for the antenna"));
        assert!(antennas.at_the_edge(&board).is_none());
    }

    #[test]
    fn the_area_of_an_antenna_with_a_feed_leaves_out_its_own_side() {
        let mut board = board(vec![
            via_on("RF", MIDDLE, "F.Cu"),
            via_on("SIG", MIDDLE, "In1.Cu"),
        ]);
        for own in &mut board.shapes {
            if own.source == Source::Keepout && own.layer == "F.Cu" {
                own.occupied = rectangle(Point::new(99.0, 40.0), 1.0, 18.0);
            }
        }
        let line = found(&board).keep_out(&board, &BoardFacts::default());
        assert_eq!(line.details.len(), 1);
        assert_eq!(line.details[0].net.as_deref(), Some("SIG"));
        assert_eq!(
            line.notes,
            ["U1: the area of its footprint, on F.Cu, In1.Cu, In2.Cu, B.Cu"]
        );
        // What is drawn on that side keeps copper away there.
        board
            .shapes
            .push(via_on("GND", Point::new(99.0, 45.0), "F.Cu"));
        let line = found(&board).keep_out(&board, &BoardFacts::default());
        assert_eq!(
            line.texts(),
            [
                "1 via of GND in the area of the antenna of U1, on F.Cu",
                "1 via of SIG in the area of the antenna of U1, on In1.Cu"
            ]
        );
    }

    #[test]
    fn the_order_of_the_corners_does_not_hide_a_side() {
        let mut board = board(vec![via_on("SIG", MIDDLE, "F.Cu")]);
        let corners = [(100.0, 49.0), (92.0, 49.0), (92.0, 31.0), (100.0, 31.0)];
        for own in &mut board.shapes {
            if own.source == Source::Keepout && own.layer == "F.Cu" {
                own.occupied = polygon(&corners.map(|(x, y)| Point::new(x, y)));
            }
        }
        let line = found(&board).keep_out(&board, &BoardFacts::default());
        assert_eq!(
            line.texts(),
            ["1 via of SIG in the area of the antenna of U1, on F.Cu"]
        );
    }

    #[test]
    fn an_area_below_the_module_that_touches_that_of_the_antenna_is_not_part_of_it() {
        let beside = Point::new(88.0, 40.0);
        let mut board = board(vec![via_on("SIG", beside, "F.Cu")]);
        let mut below = area("F.Cu");
        below.occupied = rectangle(beside, 8.0, 18.0);
        board.shapes.push(below);
        let line = found(&board).keep_out(&board, &BoardFacts::default());
        assert_eq!(line.status, TestStatus::Passed, "{:?}", line.texts());
    }

    /// 9 to 13 mm above the middle of a module, as it is drawn.
    #[test]
    fn a_given_area_turns_with_its_module_and_goes_with_it_to_the_back() {
        let given: KeepOut =
            serde_json::from_value(json!({ "from": [-5, -13], "to": [5, -9] })).unwrap();
        let given = BTreeMap::from([("U1".to_string(), given)]);
        for (turn, on_back, inside) in [
            (0.0, false, Point::new(50.0, 29.0)),
            (90.0, false, Point::new(39.0, 40.0)),
            (180.0, false, Point::new(50.0, 51.0)),
            (0.0, true, Point::new(50.0, 51.0)),
        ] {
            let place = Placed {
                at: Point::new(50.0, 40.0),
                turn,
                on_back,
            };
            let mut board = board(vec![via_on("SIG", inside, "In2.Cu")]);
            let antennas = Antennas::find(&[radio()], &[module(place)], &board, &given);
            let line = antennas.keep_out(&board, &BoardFacts::default());
            assert_eq!(line.details.len(), 1, "{turn} {on_back}");
            // The area in the footprint is not looked at then.
            board.shapes.pop();
            board.shapes.push(via_on("SIG", MIDDLE, "In2.Cu"));
            let line = antennas.keep_out(&board, &BoardFacts::default());
            assert_eq!(line.status, TestStatus::Passed, "{turn} {on_back}");
        }
    }

    #[test]
    fn an_antenna_in_the_middle_of_the_board_warns_and_one_beyond_it_does_not() {
        let at = |x: f64| {
            let mut board = board(Vec::new());
            for own in &mut board.shapes {
                if own.source == Source::Keepout {
                    own.occupied = rectangle(Point::new(x, 40.0), 8.0, 18.0);
                }
            }
            found(&board).at_the_edge(&board).unwrap()
        };
        assert_eq!(at(96.0).status, TestStatus::Passed);
        assert_eq!(at(99.0).status, TestStatus::Passed);
        assert_eq!(at(105.0).status, TestStatus::Passed);
        let line = at(80.0);
        assert_eq!(line.status, TestStatus::Warning);
        assert_eq!(
            line.texts(),
            [
                "the area of the antenna of U1 ends 16.0 mm inside the board; most antennas want to \
              be at its edge or beyond it, see the datasheet"
            ]
        );
    }

    #[test]
    fn an_antenna_on_a_cable_needs_no_area_unless_the_part_has_one_too() {
        let external = || Radio {
            is_external: true,
            ..radio()
        };
        let board = board(vec![via_on("SIG", MIDDLE, "In1.Cu")]);
        let line = |radios: &[Radio]| {
            let antennas = Antennas::find(radios, &[], &board, &BTreeMap::new());
            antennas.keep_out(&board, &BoardFacts::default())
        };
        let cable = line(&[external()]);
        assert_eq!(cable.status, TestStatus::Passed);
        assert_eq!(
            cable.notes,
            ["U1: its antenna is on a cable, so the board has no area for it"]
        );
        assert_eq!(line(&[external(), radio()]).status, TestStatus::Failed);
    }

    #[test]
    fn a_zone_that_is_not_filled_warns_when_it_reaches_into_the_area() {
        let mut board = board(Vec::new());
        let pour = |right: f64| Pour {
            id: "zone".into(),
            name: String::new(),
            net: Some("GND".into()),
            layers: vec!["In1.Cu".into()],
            outline: rectangle(Point::new(right / 2.0, 40.0), right, 80.0),
            holes: Vec::new(),
            priority: 0,
            gap_mm: 0.2,
            min_width_mm: 0.2,
            pads: PadLink::Thermal,
            thermal_gap_mm: 0.5,
            bridge_mm: 0.5,
            islands: IslandRule::Remove,
        };
        let facts = BoardFacts {
            empty_zones: vec![EmptyZone {
                net: "GND".into(),
                layers: vec!["In1.Cu".into()],
            }],
            ..BoardFacts::default()
        };
        for (right, wanted) in [(100.0, TestStatus::Warning), (92.0, TestStatus::Passed)] {
            board.pours = vec![pour(right)];
            let line = found(&board).keep_out(&board, &facts);
            assert_eq!(line.status, wanted, "{right}");
        }
    }
}

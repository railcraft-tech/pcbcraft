use std::sync::Arc;

use pcbcraft_domain::geometry::{
    apply_clearance, distance, filled_separation, rectangle, stadium, BoardGeometry, Change,
    ClearanceClass, ClearanceRules, CopperItem, Curve, FootprintName, Hold, IslandRule, NamedArea,
    NetClass, Outline, PadLink, PathOutline, Point, Pour, Relief, Shape, Source,
};
use serde_json::{json, Value};

use super::super::check::tests::{rules, shape};
use super::super::check::Candidate;
use super::super::draft::tests::at;
use super::super::draft::Draft;
use super::super::pours::tests::pour;
use super::copper::{Copper, Use};
use super::field::grids;
use super::pieces::Piece;
use super::router::Router;
use super::site::Site;
use super::{Cuts, RouteEnd, RouteOptions, Wanted};

pub(super) const NO_HURRY: &(dyn Fn() -> f64 + Sync) = &|| 1.0;

/// A board to route on, 20 × 10 mm around the origin.
#[derive(Clone)]
pub(in super::super) struct Table(BoardGeometry);

impl Table {
    pub(in super::super) fn new(layers: &[&str]) -> Self {
        Self(BoardGeometry {
            copper_layers: layers.iter().map(|layer| layer.to_string()).collect(),
            shapes: vec![shape(
                Source::Edge,
                "Edge.Cuts",
                None,
                rectangle(at(0.0, 0.0), 20.0, 10.0),
            )],
            ..BoardGeometry::default()
        })
    }

    /// A pad on the front, 0.6 mm square. Each is a part of its own.
    pub(in super::super) fn pad(mut self, part: &str, net: &str, x: f64, y: f64) -> Self {
        let mut pad = shape(
            Source::Pad,
            "F.Cu",
            Some(net),
            rectangle(at(x, y), 0.6, 0.6),
        );
        pad.reference = Some(part.into());
        pad.pad = Some("1".into());
        self.0.shapes.push(pad);
        self
    }

    pub(in super::super) fn track(
        self,
        net: &str,
        layer: &str,
        from: (f64, f64),
        to: (f64, f64),
    ) -> Self {
        self.wide_track(net, layer, 0.25, from, to)
    }

    pub(super) fn wide_track(
        mut self,
        net: &str,
        layer: &str,
        width: f64,
        from: (f64, f64),
        to: (f64, f64),
    ) -> Self {
        let ends = [at(from.0, from.1), at(to.0, to.1)];
        let line = stadium(ends[0], ends[1], width);
        let mut line = shape(Source::Track, layer, Some(net), line);
        line.width = Some(width);
        self.copper(vec![line], ends);
        self
    }

    /// A via through all layers, with its diameter and its drill.
    pub(super) fn via(mut self, net: &str, place: (f64, f64), sizes: (f64, f64)) -> Self {
        let center = at(place.0, place.1);
        let circle = |size: f64| Outline::Circle {
            center,
            radius: size / 2.0,
        };
        let layers = self.0.copper_layers.iter();
        let copper = layers.map(|layer| shape(Source::Via, layer, Some(net), circle(sizes.0)));
        let hole = shape(Source::Hole, "*.Cu", Some(net), circle(sizes.1));
        self.copper(copper.chain([hole]).collect(), [center; 2]);
        self
    }

    fn copper(&mut self, shapes: Vec<Shape>, ends: [Point; 2]) {
        let first = self.0.shapes.len();
        self.0.copper.push(CopperItem {
            id: format!("item{first}"),
            shapes: first..first + shapes.len(),
            ends,
            length_mm: distance(ends[0], ends[1]),
            hold: None,
        });
        self.0.shapes.extend(shapes);
    }

    /// A track on the front along a part of a circle.
    fn arc(&mut self, net: &str, middle: Point, radius: f64, [from, to]: [f64; 2]) {
        let on = |radius: f64, angle: f64| {
            let (sin, cos) = angle.to_radians().sin_cos();
            at(middle.x + radius * cos, middle.y + radius * sin)
        };
        let arc = |radius: f64, end: f64| Curve::Arc {
            to: on(radius, end),
            mid: on(radius, (from + to) / 2.0),
        };
        let line = |to: Point| Curve::Line { to };
        let (inner, outer) = (radius - 0.125, radius + 0.125);
        let copper = Outline::Path(PathOutline {
            start: on(outer, from),
            segments: vec![
                arc(outer, to),
                line(on(inner, to)),
                arc(inner, from),
                line(on(outer, from)),
            ],
        });
        let copper = vec![shape(Source::Track, "F.Cu", Some(net), copper)];
        self.copper(copper, [on(radius, from), on(radius, to)]);
    }

    pub(in super::super) fn locked(mut self) -> Self {
        self.0.copper.last_mut().unwrap().hold = Some(Hold::Locked);
        self
    }

    /// An area with a name, for the conditions of custom rules.
    pub(super) fn area(mut self, name: &str, layers: &[&str], outline: Outline) -> Self {
        let layers = layers.iter().map(|layer| layer.to_string()).collect();
        let area = NamedArea::new(name.into(), layers, outline);
        self.0.areas.push(area);
        self
    }

    /// The courtyard of a part on the front.
    pub(super) fn yard(mut self, part: &str, outline: Outline) -> Self {
        let mut yard = shape(Source::Courtyard, "F.CrtYd", None, outline);
        yard.reference = Some(part.into());
        self.0.shapes.push(yard);
        self
    }

    fn pour(mut self, net: &str, layer: &str) -> Self {
        self.0.pours.push(Pour {
            layers: vec![layer.into()],
            pads: PadLink::Solid,
            islands: IslandRule::Remove,
            ..pour(net, rectangle(at(0.0, 0.0), 19.0, 9.0))
        });
        self
    }

    /// A part of its own with two pads at x, 1 mm from each other.
    pub(super) fn two_pads(mut self, part: &str, nets: [&str; 2], x: f64) -> Self {
        for (number, (net, y)) in nets.into_iter().zip([0.5, -0.5]).enumerate() {
            self = self.pad(part, net, x, y);
            let pad = self.0.shapes.last_mut().expect("it was added");
            pad.pad = Some((number + 1).to_string());
        }
        let mut own = FootprintName::named(part, "Two");
        own.at = at(x, 0.0);
        self.0.footprints.push(own);
        self
    }

    pub(super) fn with_shapes(mut self, shapes: impl IntoIterator<Item = Shape>) -> Self {
        self.0.shapes.extend(shapes);
        self
    }

    pub(super) fn draft(self) -> Draft {
        self.with(rules())
    }

    pub(in super::super) fn with(mut self, rules: ClearanceRules) -> Draft {
        apply_clearance(&mut self.0, &rules);
        Draft::new(Arc::new(self.0), Arc::new(rules))
    }
}

pub(super) fn route(draft: &mut Draft, net: &str, options: &RouteOptions) -> Value {
    draft.route(net, options, NO_HURRY).unwrap()
}

/// Nothing breaks a rule, leads nowhere, or was connected before and is not
/// now.
pub(super) fn assert_sound(draft: &Draft) {
    let summary = draft.summary(None).unwrap();
    assert_eq!(summary["ok"], true, "{summary}");
    assert_eq!(summary["looseEnds"], json!([]), "{summary}");
}

pub(super) fn push() -> RouteOptions {
    RouteOptions {
        push: true,
        ..RouteOptions::default()
    }
}

#[test]
fn a_net_goes_around_what_is_in_the_way() {
    let mut draft = Table::new(&["F.Cu"])
        .pad("R1", "SDA", -5.0, 0.0)
        .pad("R2", "SDA", 5.0, 0.0)
        .track("GND", "F.Cu", (0.0, -4.0), (0.0, 2.0))
        .draft();
    let answer = route(&mut draft, "SDA", &RouteOptions::default());
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["connected"], 1);
    assert_eq!(answer["vias"], 0);
    // Up to y = 2.45 and down again.
    let length = answer["lengthMm"].as_f64().unwrap();
    assert!((11.5..12.5).contains(&length), "{answer}");
    let items = draft.items_json();
    let points = items[0]["points"].as_array().unwrap();
    let mut ends = [points[0].clone(), points[points.len() - 1].clone()];
    ends.sort_by_key(ToString::to_string);
    assert_eq!(ends, [json!([-5.0, 0.0]), json!([5.0, 0.0])]);
    assert_sound(&draft);
    assert_eq!(route(&mut draft, "SDA", &push())["added"], false);
    draft.undo();
    assert!(draft.is_empty());
}

#[test]
fn without_a_way_it_says_what_is_there() {
    let fenced = || {
        Table::new(&["F.Cu", "B.Cu"])
            .pad("R1", "SDA", -5.0, 0.0)
            .pad("R2", "SDA", 5.0, 0.0)
            .pad("R3", "SDA", 7.0, 0.0)
            .track("GND", "F.Cu", (0.0, -4.8), (0.0, 4.8))
    };
    let flat = RouteOptions {
        no_vias: true,
        layers: vec!["F.Cu".into()],
        ..RouteOptions::default()
    };
    let mut draft = fenced().locked().draft();
    let answer = route(&mut draft, "SDA", &flat);
    assert_eq!(
        (&answer["ok"], &answer["connected"]),
        (&json!(false), &json!(1))
    );
    let missing = &answer["missing"][0];
    assert_eq!(missing["pads"], json!(["R1.1"]));
    assert_eq!(missing["movable"], false, "{missing}");
    assert_eq!(missing["violations"][0]["net"], "GND");
    assert_sound(&draft);
    // With a pad on each side somebody could move it.
    let fence = fenced()
        .pad("R4", "GND", 0.0, -4.0)
        .pad("R5", "GND", 0.0, 4.0);
    let mut draft = fence.draft();
    let answer = route(&mut draft, "SDA", &flat);
    assert_eq!(answer["missing"][0]["movable"], true, "{answer}");
    // Below it there is room.
    let answer = route(&mut draft, "SDA", &RouteOptions::default());
    assert_eq!((&answer["ok"], &answer["vias"]), (&json!(true), &json!(2)));
    assert_sound(&draft);
}

#[test]
fn a_track_gets_narrower_beside_its_pad_only() {
    // 0.65 mm between the neighbours: no room for 0.5 mm and 0.2 on each side.
    let mut draft = Table::new(&["F.Cu"])
        .pad("R1", "VCC", -5.0, 0.0)
        .pad("R2", "VCC", 5.0, 0.0)
        .track("GND", "F.Cu", (-6.0, 0.45), (-4.3, 0.45))
        .track("GND", "F.Cu", (-6.0, -0.45), (-4.3, -0.45))
        .track("GND", "F.Cu", (-6.0, -0.45), (-6.0, 0.45))
        .draft();
    let wide = RouteOptions {
        width: Some(0.5),
        ..RouteOptions::default()
    };
    assert_eq!(route(&mut draft, "VCC", &wide)["ok"], false);
    let neck = RouteOptions {
        neck: Some(0.2),
        ..wide
    };
    let answer = route(&mut draft, "VCC", &neck);
    assert_eq!(answer["ok"], true, "{answer}");
    let widths = &answer["widthsMm"];
    let (wide, narrow) = (&widths["0.5"], &widths["0.2"]);
    assert!(wide.as_f64().unwrap() > 8.0, "{answer}");
    assert!(narrow.as_f64().unwrap_or(0.0) < 1.5, "{answer}");
    assert_sound(&draft);
}

#[test]
fn two_ends_are_connected_and_the_rest_is_left() {
    let mut draft = Table::new(&["F.Cu"])
        .pad("R1", "SDA", -5.0, 0.0)
        .pad("R2", "SDA", 0.0, 3.0)
        .pad("R3", "SDA", 5.0, 0.0)
        .draft();
    let pad = |part: &str| Some(RouteEnd::Pad(part.into(), "1".into()));
    let options = RouteOptions {
        from: pad("R1"),
        to: pad("R3"),
        ..RouteOptions::default()
    };
    let answer = route(&mut draft, "SDA", &options);
    assert_eq!(
        (&answer["ok"], &answer["lengthMm"]),
        (&json!(true), &json!(10.0))
    );
    let options = RouteOptions {
        from: Some(RouteEnd::At(at(0.0, 3.0))),
        ..RouteOptions::default()
    };
    let answer = route(&mut draft, "SDA", &options);
    assert_eq!(
        (&answer["ok"], &answer["lengthMm"]),
        (&json!(true), &json!(3.0))
    );
    let wrong = RouteOptions {
        from: pad("R9"),
        ..RouteOptions::default()
    };
    let error = draft.route("SDA", &wrong, NO_HURRY).unwrap_err();
    assert_eq!(error.to_string(), "R9.1 is not a pad of SDA");
}

#[test]
fn a_plane_is_reached_with_one_via() {
    let mut draft = Table::new(&["F.Cu", "In1.Cu", "B.Cu"])
        .pad("R1", "GND", -5.0, 0.0)
        .pad("R2", "GND", 5.0, 0.0)
        .pour("GND", "In1.Cu")
        .draft();
    let answer = route(&mut draft, "GND", &RouteOptions::default());
    assert_eq!(
        (&answer["ok"], &answer["vias"]),
        (&json!(true), &json!(2)),
        "{answer}"
    );
    assert!(answer["lengthMm"].as_f64().unwrap() < 2.0, "{answer}");
    assert_sound(&draft);
}

fn apart(pattern: &str, mm: f64) -> RouteOptions {
    RouteOptions {
        spacing: vec![(pattern.into(), mm)],
        ..RouteOptions::default()
    }
}

/// The least gap between the tracks and vias of two nets.
fn gap(draft: &Draft, one: &str, other: &str) -> f64 {
    let shapes = |net: &str| -> Vec<&Shape> {
        let shapes = draft.board().shapes.iter();
        let own = shapes.filter(|shape| shape.net.as_deref() == Some(net));
        own.filter(|shape| matches!(shape.source, Source::Track | Source::Via))
            .collect()
    };
    let mut least = f64::INFINITY;
    for own in shapes(one) {
        for other in shapes(other)
            .iter()
            .filter(|other| other.layer == own.layer)
        {
            least = least.min(filled_separation(&own.occupied, &other.occupied).distance);
        }
    }
    least
}

#[test]
fn a_run_keeps_the_distance_that_it_is_asked_for() {
    let table = || {
        Table::new(&["F.Cu", "B.Cu"])
            .pad("R1", "SDA", -8.0, 0.0)
            .pad("R2", "SDA", 8.0, 0.0)
            .track("USB_DP", "F.Cu", (-4.0, 0.6), (4.0, 0.6))
            .locked()
            .track("USB_DN", "F.Cu", (-4.0, 1.1), (4.0, 1.1))
            .locked()
    };
    let mut near = table().draft();
    assert_eq!(
        route(&mut near, "SDA", &RouteOptions::default())["ok"],
        true
    );
    assert!(gap(&near, "SDA", "USB_DP") < 0.5);
    // From the others, and just as well the others from it.
    for (pattern, net) in [("USB_*", "SDA"), ("SDA", "SDA")] {
        let mut far = table().draft();
        let answer = route(&mut far, net, &apart(pattern, 1.2));
        assert_eq!(answer["ok"], true, "{answer}");
        assert!(gap(&far, "SDA", "USB_DP") >= 1.2 - 1e-6, "{pattern}");
        assert_sound(&far);
    }
    let error = near.route("SDA", &apart("USB", 1.0), NO_HURRY).unwrap_err();
    assert!(
        error.to_string().contains("no net matches 'USB'"),
        "{error}"
    );
}

#[test]
fn beside_its_pads_a_net_needs_no_more_than_the_rules() {
    // R1 lies between tracks that are closer than the wish.
    let mut draft = Table::new(&["F.Cu"])
        .pad("R1", "USB_DP", -8.0, 0.0)
        .pad("R2", "USB_DP", 8.0, 0.0)
        .track("GND", "F.Cu", (-8.4, 0.7), (-7.6, 0.7))
        .track("GND", "F.Cu", (-8.4, -0.7), (-7.6, -0.7))
        .track("VCC", "F.Cu", (0.0, -1.0), (0.0, 1.0))
        .draft();
    let answer = route(&mut draft, "USB_DP", &apart("USB_*", 0.8));
    assert_eq!(answer["ok"], true, "{answer}");
    assert!(gap(&draft, "USB_DP", "VCC") >= 0.8 - 1e-6);
    assert!(gap(&draft, "USB_DP", "GND") < 0.8);
    // A wish of the run, not a rule of the board.
    assert_sound(&draft);

    // Where there is no room for it, the answer says that it was the wish.
    let mut fenced = Table::new(&["F.Cu"])
        .pad("R1", "USB_DP", -8.0, 0.0)
        .pad("R2", "USB_DP", 8.0, 0.0)
        .track("VCC", "F.Cu", (0.0, -4.4), (0.0, -0.8))
        .locked()
        .track("VCC", "F.Cu", (0.0, 4.4), (0.0, 0.8))
        .locked()
        .draft();
    let answer = route(&mut fenced, "USB_DP", &apart("USB_*", 1.0));
    let broken = &answer["missing"][0]["violations"][0];
    assert_eq!(
        (&broken["rule"], &broken["requiredMm"]),
        (&json!("spacing"), &json!(1.0))
    );
    let answer = route(&mut fenced, "USB_DP", &apart("USB_*", 0.5));
    assert_eq!(answer["ok"], true, "{answer}");
}

#[test]
fn tracks_that_are_moved_keep_the_distance_too() {
    let mut draft = gate().draft();
    let options = RouteOptions {
        push: true,
        ..apart("SDA", 0.9)
    };
    let answer = route(&mut draft, "SDA", &options);
    assert_eq!(answer["ok"], true, "{answer}");
    assert!(gap(&draft, "SDA", "SCL") >= 0.9 - 1e-6, "{answer}");
    assert_sound(&draft);
}

/// SDA has to go below a fence, on the layer of a supply or on the back.
fn supply_below() -> Table {
    let table = Table::new(&["F.Cu", "In1.Cu", "B.Cu"])
        .pad("R1", "SDA", -5.0, 0.0)
        .pad("R2", "SDA", 5.0, 0.0)
        .pad("R3", "VCC", -8.0, 3.0)
        .pad("R4", "VCC", 8.0, -3.0)
        .track("GND", "F.Cu", (0.0, -4.8), (0.0, 4.8))
        .locked()
        .pour("VCC", "In1.Cu");
    let mut table = table;
    let area = rectangle(at(0.0, 0.0), 19.0, 9.0);
    let zone = shape(Source::Zone, "In1.Cu", Some("VCC"), area);
    table.0.shapes.push(zone);
    table
}

fn supply_draft() -> Draft {
    let mut draft = supply_below().draft();
    for (x, y) in [(-7.0, 3.0), (7.0, -3.0)] {
        let via = Candidate::Via {
            at: at(x, y),
            diameter: None,
            drill: None,
        };
        draft.add("VCC", &via, false).unwrap();
    }
    draft
}

fn below(layers: &[&str], cuts: Cuts) -> RouteOptions {
    RouteOptions {
        layers: layers.iter().map(|layer| layer.to_string()).collect(),
        cuts,
        ..RouteOptions::default()
    }
}

/// The layers with new tracks of SDA.
fn layers_of(draft: &Draft) -> Vec<String> {
    let items = draft.items_json();
    let own = items.iter().filter(|item| item["net"] == "SDA");
    let layers = own.filter_map(|item| item["layer"].as_str());
    let layers: std::collections::BTreeSet<String> = layers.map(String::from).collect();
    layers.into_iter().collect()
}

#[test]
fn the_pour_that_an_inner_layer_is_for_is_not_cut_without_need() {
    let mut draft = supply_draft();
    let mut all = below(&["F.Cu", "In1.Cu", "B.Cu"], Cuts::Rarely);
    let answer = route(&mut draft, "SDA", &all);
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(layers_of(&draft), ["B.Cu", "F.Cu"]);
    // Farther on the back than through it, but that is a fair price.
    let mut fenced = supply_below()
        .track("GND", "B.Cu", (0.0, -4.8), (0.0, 1.0))
        .locked()
        .draft();
    let mut free = fenced.clone();
    assert_eq!(route(&mut fenced, "SDA", &all)["ok"], true);
    assert_eq!(layers_of(&fenced), ["B.Cu", "F.Cu"]);
    all.cuts = Cuts::Freely;
    assert_eq!(route(&mut free, "SDA", &all)["ok"], true);
    assert_eq!(layers_of(&free), ["F.Cu", "In1.Cu"]);
}

#[test]
fn a_pour_is_never_cut_when_that_is_asked_for() {
    let only = |cuts: Cuts| below(&["F.Cu", "In1.Cu"], cuts);
    // Without another way it is cut all the same.
    let mut draft = supply_draft();
    let answer = route(&mut draft, "SDA", &only(Cuts::Rarely));
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(layers_of(&draft), ["F.Cu", "In1.Cu"]);
    for nets in [vec![], vec!["VCC".to_string()]] {
        let mut draft = supply_draft();
        let answer = route(&mut draft, "SDA", &only(Cuts::Never(nets)));
        assert_eq!(
            (&answer["ok"], &answer["added"]),
            (&json!(false), &json!(false))
        );
    }
    let others = only(Cuts::Never(vec!["GND".into()]));
    assert_eq!(route(&mut supply_draft(), "SDA", &others)["ok"], true);
    let wrong = only(Cuts::Never(vec!["VDD".into()]));
    assert!(draft.route("SDA", &wrong, NO_HURRY).is_err());

    // The answer names the pour that is in the way.
    let mut flat = Table::new(&["F.Cu"])
        .pad("R1", "SDA", -5.0, 0.0)
        .pad("R2", "SDA", 5.0, 0.0)
        .pad("R3", "VCC", 0.0, 3.0)
        .pour("VCC", "F.Cu");
    let area = rectangle(at(0.0, 0.0), 19.0, 9.0);
    let zone = shape(Source::Zone, "F.Cu", Some("VCC"), area);
    flat.0.shapes.push(zone);
    let never = below(&["F.Cu"], Cuts::Never(Vec::new()));
    let answer = route(&mut flat.draft(), "SDA", &never);
    let missing = &answer["missing"][0];
    assert_eq!(missing["movable"], false, "{answer}");
    let broken = &missing["violations"][0];
    assert_eq!(
        (&broken["rule"], &broken["net"]),
        (&json!("pour"), &json!("VCC"))
    );
}

#[test]
fn a_pour_on_an_outer_layer_is_cut_as_always() {
    let mut draft = Table::new(&["F.Cu", "In1.Cu", "B.Cu"])
        .pad("R1", "SDA", -5.0, 0.0)
        .pad("R2", "SDA", 5.0, 0.0)
        .pad("R3", "GND", 0.0, 3.0)
        .pour("GND", "F.Cu")
        .pour("GND", "B.Cu")
        .draft();
    let answer = route(&mut draft, "SDA", &RouteOptions::default());
    assert_eq!(answer["lengthMm"], 10.0, "{answer}");
}

/// A fence across the board that has to go around the end of the new track.
fn gate() -> Table {
    Table::new(&["F.Cu"])
        .pad("R1", "SDA", -5.0, 0.0)
        .pad("R2", "SDA", 5.0, 0.0)
        .pad("R3", "SCL", 0.0, -3.5)
        .pad("R4", "SCL", 0.0, 3.5)
        .track("SCL", "F.Cu", (0.0, -3.5), (0.0, 3.5))
        .track("GND", "F.Cu", (-1.0, 4.3), (1.0, 4.3))
        .track("GND", "F.Cu", (-1.0, -4.3), (1.0, -4.3))
}

#[test]
fn a_track_of_another_net_makes_room() {
    let mut draft = gate().draft();
    let answer = route(&mut draft, "SDA", &RouteOptions::default());
    assert_eq!(answer["ok"], false);
    assert_eq!(answer["missing"][0]["movable"], true, "{answer}");
    let answer = route(&mut draft, "SDA", &push());
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["moved"], json!(["SCL"]), "{answer}");
    let summary = draft.summary(None).unwrap();
    assert_eq!(summary["opens"], json!([]), "{summary}");
    assert_sound(&draft);
    assert!(draft.undo().is_some() && draft.is_empty());

    let kept = RouteOptions {
        keep: vec!["SCL".into()],
        ..push()
    };
    assert_eq!(route(&mut draft, "SDA", &kept)["ok"], false);
    let mut locked = gate();
    locked.0.copper[0].hold = Some(Hold::Locked);
    assert_eq!(route(&mut locked.draft(), "SDA", &push())["ok"], false);
}

#[test]
fn a_track_of_the_draft_makes_room_too() {
    let mut draft = Table::new(&["F.Cu"])
        .pad("R1", "SDA", -5.0, 0.0)
        .pad("R2", "SDA", 5.0, 0.0)
        .pad("R3", "SCL", 0.0, -3.5)
        .pad("R4", "SCL", 0.0, 3.5)
        .draft();
    assert_eq!(
        route(&mut draft, "SCL", &RouteOptions::default())["ok"],
        true
    );
    draft
        .route(
            "SDA",
            &RouteOptions {
                no_vias: true,
                ..push()
            },
            NO_HURRY,
        )
        .map(|answer| {
            assert_eq!(answer["ok"], true, "{answer}");
        })
        .unwrap();
    let summary = draft.summary(None).unwrap();
    assert_eq!(summary["opens"], json!([]), "{summary}");
    assert_sound(&draft);
}

#[test]
fn what_a_track_cuts_out_of_a_pour_is_connected_again() {
    let mut draft = Table::new(&["F.Cu", "B.Cu"])
        .pad("R1", "SDA", 0.0, -4.0)
        .pad("R2", "SDA", 0.0, 4.0)
        .pad("R3", "GND", -5.0, 0.0)
        .pad("R4", "GND", 5.0, 0.0)
        .pour("GND", "F.Cu")
        .track("GND", "B.Cu", (-0.5, -4.8), (-0.5, -4.7))
        .draft();
    let before = draft.summary(None).unwrap();
    assert_eq!(before["opens"], json!([]));
    // On the front it goes across the pour, from edge to edge.
    let mut front = draft.clone();
    let flat = RouteOptions {
        layers: vec!["F.Cu".into()],
        ..RouteOptions::default()
    };
    route(&mut front, "SDA", &flat);
    let answer = route(&mut draft, "SDA", &push());
    assert_eq!(answer["ok"], true, "{answer}");
    let summary = draft.summary(None).unwrap();
    assert_eq!(
        (&summary["cutOff"], &summary["opens"]),
        (&json!([]), &json!([]))
    );
    assert_sound(&draft);
}

#[test]
fn an_attempt_keeps_a_route_only_when_it_is_whole() {
    let mut draft = gate().draft();
    let before = draft.items().len();
    let answer = draft
        .attempt::<pcbcraft_domain::geometry::GeometryError>(
            "through",
            &Default::default(),
            |mut own| {
                let answer = own
                    .route("SDA", &RouteOptions::default(), NO_HURRY)
                    .unwrap();
                assert_eq!(
                    (&answer["ok"], &answer["added"]),
                    (&json!(false), &json!(false))
                );
                let refusal = own.take_refusal().expect("it was refused");
                (
                    own,
                    Err(super::super::Interrupted::Stopped(
                        super::super::Stop::Blocked(refusal),
                    )),
                )
            },
        )
        .unwrap();
    assert_eq!(answer["ok"], false, "{answer}");
    assert_eq!(draft.items().len(), before);
}

/// Pads at random places, in nets of two and three.
fn random(seed: u32, nets: usize) -> Table {
    let mut seed = seed;
    let mut next = |least: f64, most: f64| {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let share = f64::from(seed >> 8) / f64::from(1u32 << 24);
        ((least + share * (most - least)) * 20.0).round() / 20.0
    };
    let mut table = Table::new(&["F.Cu", "B.Cu"]);
    let mut taken: Vec<Point> = Vec::new();
    for net in 0..nets {
        for pad in 0..2 + net % 2 {
            let place = std::iter::repeat_with(|| at(next(-9.0, 9.0), next(-4.0, 4.0)))
                .take(500)
                .find(|own| taken.iter().all(|other| distance(*own, *other) > 1.3));
            let Some(place) = place else { continue };
            taken.push(place);
            table = table.pad(
                &format!("U{net}{pad}"),
                &format!("N{net}"),
                place.x,
                place.y,
            );
        }
    }
    table
}

#[test]
fn random_boards_are_connected_and_keep_every_rule() {
    for seed in 1..=4 {
        let mut draft = random(seed, 14).with(ClearanceRules {
            min_connection: 0.15 * f64::from(seed % 2),
            ..rules()
        });
        let mut twin = draft.clone();
        let answer = draft.autoroute(&[], &push(), NO_HURRY).unwrap();
        assert_eq!(answer["ok"], true, "seed {seed}: {answer}");
        assert_eq!(answer["connected"].as_array().unwrap().len(), 14);
        assert_sound(&draft);
        // Whichever thread is faster.
        twin.autoroute(&[], &push(), NO_HURRY).unwrap();
        assert_eq!(draft.items_json(), twin.items_json(), "seed {seed}");
    }
}

#[test]
fn time_that_is_over_leaves_a_sound_board() {
    let calls = std::sync::atomic::AtomicU32::new(0);
    for limit in [0, 3, 30, 300] {
        calls.store(0, std::sync::atomic::Ordering::Relaxed);
        let left = || {
            let count = calls.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            1.0 - f64::from(count.min(limit)) / f64::from(limit.max(1))
        };
        let mut draft = random(3, 14).draft();
        let answer = draft.autoroute(&[], &push(), &left).unwrap();
        if answer["ok"] == false {
            assert_eq!(answer["outOfTime"], true, "{answer}");
        }
        assert_sound(&draft);
    }
}

#[test]
fn pads_with_one_number_are_connected_one_by_one() {
    let mut table = Table::new(&["F.Cu"])
        .pad("SW1", "SDA", -5.0, 0.0)
        .pad("SW1", "SDA", 5.0, 0.0)
        .pad("R1", "SDA", 0.0, 3.0);
    table.0.shapes[2].pad_nth = 1;
    let mut draft = table.draft();
    let answer = route(&mut draft, "SDA", &RouteOptions::default());
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["connected"], 2);
}

#[test]
fn a_pour_is_kept_whole_when_its_net_has_no_tracks() {
    // SDA has to cross the back, where GND is only a pour, and would divide it.
    let mut draft = Table::new(&["F.Cu", "B.Cu"])
        .pad("R1", "SDA", -9.0, 0.0)
        .pad("R2", "SDA", 9.0, 0.0)
        .track("VCC", "F.Cu", (0.0, -4.4), (0.0, 4.4))
        .locked()
        .pour("GND", "B.Cu")
        .draft();
    let holes = [(-4.0, 3.0), (4.0, 3.0), (-4.0, -3.0), (4.0, -3.0)];
    for (x, y) in holes {
        let via = Candidate::Via {
            at: at(x, y),
            diameter: None,
            drill: None,
        };
        draft.add("VCC", &via, false).unwrap();
    }
    let answer = draft.autoroute(&["SDA".into()], &push(), NO_HURRY).unwrap();
    assert_eq!(answer["ok"], true, "{answer}");
    let summary = draft.summary(None).unwrap();
    assert_eq!(summary["cutOff"], json!([]), "{summary}");
}

#[test]
fn a_way_through_open_solder_mask_is_the_last_choice() {
    let logo = |height: f64| {
        let mut table = Table::new(&["F.Cu"])
            .pad("R1", "SDA", -5.0, 0.0)
            .pad("R2", "SDA", 5.0, 0.0);
        let mut logo = shape(
            Source::Graphic,
            "F.Mask",
            None,
            rectangle(at(0.0, 0.0), 2.0, height),
        );
        logo.clearance_class = ClearanceClass::None;
        logo.blocks = false;
        table.0.shapes.push(logo);
        let mut draft = table.draft();
        let answer = route(&mut draft, "SDA", &RouteOptions::default());
        assert_eq!(answer["ok"], true, "{answer}");
        answer["lengthMm"].as_f64().unwrap()
    };
    assert!(logo(4.0) > 11.0);
    // From edge to edge there is no way around.
    assert!(logo(10.0) < 10.1);
}

#[test]
fn a_clearance_of_its_own_holds_for_the_router_too() {
    let length = |mut table: Table, objects: Vec<Shape>| {
        table.0.shapes.extend(objects);
        let mut draft = table.draft();
        let answer = route(&mut draft, "SDA", &RouteOptions::default());
        assert_eq!(answer["ok"], true, "{answer}");
        answer["lengthMm"].as_f64().unwrap()
    };
    let table = || {
        Table::new(&["F.Cu"])
            .pad("R1", "SDA", -5.0, 0.0)
            .pad("R2", "SDA", 5.0, 0.0)
    };
    let hole = |own: Option<f64>| {
        let mut hole = shape(
            Source::Hole,
            "drill",
            None,
            rectangle(at(0.0, 0.0), 1.0, 1.0),
        );
        hole.clearance_class = ClearanceClass::Hole;
        hole.own_clearance_mm = own;
        vec![hole]
    };
    let near = length(table(), hole(None));
    assert!(length(table(), hole(Some(1.5))) > near + 0.5);

    // A wall with a gap of 0.55 mm. Two gaps of 0.2 mm and a track of 0.25 mm
    // do not fit in it, but its pads ask for less.
    let wall = table()
        .track("VCC", "F.Cu", (0.0, -4.4), (0.0, -0.575))
        .locked()
        .track("VCC", "F.Cu", (0.0, 0.575), (0.0, 4.4))
        .locked();
    let pads = [-0.575, 0.575].map(|y| {
        let mut pad = shape(
            Source::Pad,
            "F.Cu",
            Some("VCC"),
            rectangle(at(0.0, y), 0.6, 0.6),
        );
        pad.own_clearance_mm = Some(0.11);
        pad
    });
    assert!(length(wall, pads.into()) < 10.1);
}

#[test]
fn a_via_has_to_be_larger_than_its_drill() {
    let mut draft = Table::new(&["F.Cu", "B.Cu"])
        .pad("R1", "SDA", -5.0, 0.0)
        .pad("R2", "SDA", 5.0, 0.0)
        .track("GND", "F.Cu", (0.0, -4.8), (0.0, 4.8))
        .draft();
    let inside_out = RouteOptions {
        diameter: Some(0.5),
        drill: Some(0.8),
        ..RouteOptions::default()
    };
    let error = draft.route("SDA", &inside_out, NO_HURRY).unwrap_err();
    assert!(error.to_string().contains("not smaller than its diameter"));
    assert!(draft.is_empty());
}

#[test]
fn nets_see_each_other_when_nothing_may_be_moved() {
    // Each crosses all of the others.
    let mut table = Table::new(&["F.Cu", "B.Cu"]);
    for net in 0..5 {
        let (name, y) = (format!("N{net}"), 1.6 * f64::from(net) - 3.2);
        table = table.pad(&format!("L{net}"), &name, -7.0, y);
        table = table.pad(&format!("R{net}"), &name, 7.0, -y);
    }
    let mut draft = table.draft();
    let answer = draft.autoroute(&[], &RouteOptions::default(), NO_HURRY);
    let answer = answer.unwrap();
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["moved"], json!([]));
    assert_sound(&draft);
}

#[test]
fn a_board_without_a_closed_outline_is_routed_too() {
    let table = || {
        Table::new(&["F.Cu"])
            .pad("R1", "SDA", -5.0, 0.0)
            .pad("R2", "SDA", 5.0, 0.0)
            .track("GND", "F.Cu", (0.0, -1.0), (0.0, 1.0))
    };
    let line = |from: Point, to: Point| {
        let mut line = shape(Source::Edge, "Edge.Cuts", None, stadium(from, to, 0.05));
        line.inset = false;
        line
    };
    // Nothing drawn yet, one side of it, and one that no point of a grid is on.
    let nowhere = line(at(50.0, 50.0), at(50.0, 50.0));
    let side = line(at(-10.0, 4.0), at(10.0, 4.0));
    let upright = line(at(9.03, -4.0), at(9.03, 4.0));
    for edge in [nowhere, side, upright] {
        let mut table = table();
        table.0.shapes[0] = edge;
        let mut draft = table.draft();
        let answer = route(&mut draft, "SDA", &RouteOptions::default());
        assert_eq!(answer["ok"], true, "{answer}");
        assert_sound(&draft);
    }
}

#[test]
fn a_net_that_nobody_can_make_again_stays() {
    let mut rules = rules();
    rules.classes[0].track_width = None;
    rules.classes.push(NetClass {
        name: "Signal".into(),
        track_width: Some(0.25),
        ..NetClass::default()
    });
    rules.assignments = vec![("SDA".into(), "Signal".into())];
    // The only way is through an arc of VCC, and nothing else says how wide a
    // track of that net is.
    let mut table = Table::new(&["F.Cu"])
        .pad("R1", "SDA", -5.0, 0.0)
        .pad("R2", "SDA", 5.0, 0.0)
        .pad("R3", "VCC", 0.0, -1.0)
        .pad("R4", "VCC", 0.0, 1.0)
        .track("GND", "F.Cu", (0.0, -4.4), (0.0, -1.7))
        .locked()
        .track("GND", "F.Cu", (0.0, 4.4), (0.0, 1.7))
        .locked();
    table.arc("VCC", at(-1.0, 0.0), 2f64.sqrt(), [-45.0, 45.0]);
    let mut draft = table.with(rules);
    let answer = route(&mut draft, "SDA", &push());
    assert_eq!(answer["ok"], false, "{answer}");
    assert!(draft.items().is_empty());
}

#[test]
fn vias_between_two_pours_stay_where_they_are() {
    let mut draft = Table::new(&["F.Cu", "B.Cu"])
        .pad("R1", "SDA", -5.0, 0.0)
        .pad("R2", "SDA", 5.0, 0.0)
        .pad("R3", "GND", -8.0, 3.0)
        .pour("GND", "F.Cu")
        .pour("GND", "B.Cu")
        .draft();
    // They leave no way between them.
    for y in -4..=4 {
        let via = Candidate::Via {
            at: at(0.0, f64::from(y)),
            diameter: None,
            drill: None,
        };
        draft.add("GND", &via, false).unwrap();
    }
    let answer = route(&mut draft, "SDA", &push());
    assert_eq!(answer["ok"], false, "{answer}");
    assert_eq!(answer["missing"][0]["movable"], false, "{answer}");
    assert_eq!(draft.items().len(), 9);
}

#[test]
fn a_moved_track_keeps_its_width_to_the_nanometre() {
    // 6 mil, which is also the least that the board allows.
    let mut table = gate();
    table.0.shapes[5].occupied = stadium(at(0.0, -3.5), at(0.0, 3.5), 0.1524);
    let mut draft = table.with(ClearanceRules {
        min_track_width: 0.1524,
        ..rules()
    });
    let answer = route(&mut draft, "SDA", &push());
    assert_eq!(answer["ok"], true, "{answer}");
    let items = draft.items_json();
    let mut moved = items.iter().filter(|item| item["net"] == "SCL");
    assert!(moved.all(|item| item["width"] == 0.1524), "{items:?}");
    assert_sound(&draft);
}

#[test]
fn a_way_ends_on_an_arc_and_not_beside_it() {
    // A quarter of a circle at the end of a track. The part of it that is
    // nearest to R2 is its middle, and the center of its window lies beside it.
    for (radius, off) in [(1.3, 0.1), (1.4, 0.2)] {
        let mut table = Table::new(&["F.Cu"])
            .pad("R1", "SDA", -8.0, 0.0)
            .track("SDA", "F.Cu", (-8.0, 0.0), (-6.0, 0.0))
            .pad("R2", "SDA", off - 6.0, off - radius)
            .track("GND", "F.Cu", (-8.0, -0.5), (-6.0, -0.5))
            .locked();
        table.arc("SDA", at(-6.0, -radius), radius, [90.0, 0.0]);
        let mut draft = table.draft();
        let answer = route(&mut draft, "SDA", &RouteOptions::default());
        assert_eq!(answer["ok"], true, "{radius}: {answer}");
        assert!(answer["lengthMm"].as_f64().unwrap() < 1.4, "{answer}");
        assert_sound(&draft);
    }
}

#[test]
fn a_stub_after_a_narrow_place_leads_nowhere() {
    let mut draft = Table::new(&["F.Cu"])
        .pad("R1", "SDA", -5.0, 0.0)
        .pad("R2", "SDA", -5.0, 3.0)
        .draft();
    let points = [-5.0, 0.0, 0.2, 0.4];
    let mut last = 0;
    for (line, width) in points.windows(2).zip([0.25, 0.15, 0.25]) {
        let track = Candidate::Track {
            points: vec![at(line[0], 0.0), at(line[1], 0.0)],
            layer: "F.Cu".into(),
            width: Some(width),
        };
        let added = draft.add("SDA", &track, false).unwrap();
        last = added["id"].as_u64().unwrap() as u32;
    }
    // The wide piece before the narrow one touches it with its round end.
    let job = draft.job(Vec::new(), &push()).unwrap();
    let grid = grids(draft.board(), &job.kit.pens).remove(0);
    let copper: Copper = draft.copper(&job, grid);
    assert_eq!(copper.use_of(Piece::Item(last), "SDA"), Use::None);
}

#[test]
fn a_piece_from_a_thing_back_to_the_same_thing_leads_nowhere() {
    let use_of_last = |table: Table| {
        let draft = table.draft();
        let last = Piece::Base(draft.base().copper.last().unwrap().shapes.start);
        let job = draft.job(Vec::new(), &push()).unwrap();
        let grid = grids(draft.board(), &job.kit.pens).remove(0);
        draft.copper(&job, grid).use_of(last, "SDA")
    };
    let line = |table: Table| {
        let table = table.pad("R1", "SDA", -5.0, 0.0);
        table.track("SDA", "F.Cu", (-5.0, 0.0), (5.0, 0.0))
    };
    // What is left of a corner after the track beyond it went.
    let rest = |table: Table| table.track("SDA", "F.Cu", (1.0, 0.0), (1.05, 0.05));
    let table = || Table::new(&["F.Cu"]);
    assert_eq!(use_of_last(rest(line(table()))), Use::None);
    // Not when something else is there too.
    let more = line(table()).track("SDA", "F.Cu", (1.05, 0.05), (1.05, 3.0));
    assert_eq!(use_of_last(rest(more)), Use::Full);
}

#[test]
fn copper_that_was_drawn_with_a_net_connects_like_a_track() {
    // From 0 to 4, and R1 is on the left of it.
    let table = |net: Option<&str>| {
        let area = shape(
            Source::Graphic,
            "F.Cu",
            net,
            rectangle(at(2.0, 0.0), 4.0, 4.0),
        );
        let table = Table::new(&["F.Cu"]).pad("R1", "SDA", -5.0, 0.0);
        let table = table.with_shapes([area]);
        table.track("SDA", "F.Cu", (-5.0, 0.0), (1.0, 0.0))
    };
    let use_of_last = |table: Table| {
        let draft = table.draft();
        let last = Piece::Base(draft.base().copper.last().unwrap().shapes.start);
        let job = draft.job(Vec::new(), &push()).unwrap();
        let grid = grids(draft.board(), &job.kit.pens).remove(0);
        draft.copper(&job, grid).use_of(last, "SDA")
    };
    assert_eq!(use_of_last(table(Some("SDA"))), Use::Full);
    assert_eq!(use_of_last(table(None)), Use::None);
    // From the area on it is only a short way to R2.
    let mut draft = table(Some("SDA")).pad("R2", "SDA", 6.0, 0.0).draft();
    let answer = route(&mut draft, "SDA", &RouteOptions::default());
    assert_eq!(answer["ok"], true, "{answer}");
    assert!(answer["lengthMm"].as_f64().unwrap() < 3.0, "{answer}");
}

#[test]
fn a_track_ends_in_the_middle_of_a_pad_in_an_opening_of_the_solder_mask() {
    let mut table = Table::new(&["F.Cu"])
        .pad("JP1", "SDA", -5.0, 0.0)
        .pad("R1", "SDA", 5.0, 0.0);
    let opening = rectangle(at(-5.0, 0.0), 1.4, 1.4);
    let opening = shape(Source::Graphic, "F.Mask", None, opening);
    table.0.shapes.push(opening);
    let mut draft = table.with(ClearanceRules {
        min_connection: 0.2,
        ..rules()
    });
    let answer = route(&mut draft, "SDA", &RouteOptions::default());
    assert_eq!(answer["ok"], true, "{answer}");
    let items = draft.items();
    let ends = items.iter().flat_map(|item| match &item.change {
        Change::Track { points, .. } => vec![points[0], points[points.len() - 1]],
        _ => Vec::new(),
    });
    let ends: Vec<Point> = ends.collect();
    assert!(ends.contains(&at(-5.0, 0.0)), "{ends:?}");
    assert_sound(&draft);
}

#[test]
fn only_the_end_that_is_not_used_is_a_tail() {
    // The first track begins in a pour, the other one meets it on its way.
    let points = |low: f64| {
        let mut table = Table::new(&["F.Cu"])
            .pad("R1", "SDA", 0.0, 4.0)
            .pad("R2", "SDA", -9.0, 0.0)
            .track("SDA", "F.Cu", (-7.0, 0.0), (3.0, 0.0))
            .track("SDA", "F.Cu", (0.0, low), (0.0, 4.0))
            .pour("SDA", "F.Cu");
        table.0.pours[0].outline = rectangle(at(-7.0, 0.0), 4.0, 9.0);
        let draft = table.draft();
        let first = Piece::Base(draft.base().copper[0].shapes.start);
        let job = draft.job(Vec::new(), &push()).unwrap();
        let grid = grids(draft.board(), &job.kit.pens).remove(0);
        let copper = draft.copper(&job, grid);
        let Use::UpTo(along) = copper.use_of(first, "SDA") else {
            panic!("{:?}", copper.use_of(first, "SDA"));
        };
        match copper.without_tail(first, &along, "SDA") {
            Some(Change::Track { points, .. }) => points,
            _ => Vec::new(),
        }
    };
    let short = points(-0.2);
    assert_eq!(short.len(), 2);
    assert!(distance(short[0], at(-7.0, 0.0)) < 1e-6, "{short:?}");
    assert!(distance(short[1], at(0.0, 0.0)) < 1e-6, "{short:?}");
    // It only touches the side, so the new end would be beside it.
    assert_eq!(points(0.2), []);
}

#[test]
fn a_track_that_makes_a_joint_wide_enough_is_missed_when_it_goes() {
    let mut draft = Table::new(&["F.Cu"])
        .pad("R1", "SDA", 0.0, 0.0)
        .with(ClearanceRules {
            min_connection: 0.15,
            ..rules()
        });
    // The via only touches the side of the pad.
    let via = Candidate::Via {
        at: at(0.0, 0.6),
        diameter: None,
        drill: None,
    };
    let track = Candidate::Track {
        points: vec![at(0.0, 0.0), at(0.0, 0.6)],
        layer: "F.Cu".into(),
        width: None,
    };
    let mut add = |piece: &Candidate| {
        let added = draft.add("SDA", piece, true).unwrap();
        Piece::Item(added["id"].as_u64().unwrap() as u32)
    };
    let (via, track) = (add(&via), add(&track));
    let job = draft.job(Vec::new(), &push()).unwrap();
    let grid = grids(draft.board(), &job.kit.pens).remove(0);
    let mut copper = draft.copper(&job, grid);
    let joined = copper.joined_beside(track);
    assert_eq!(joined, [via].into());
    assert!(copper.joined_badly(&joined).is_empty());
    copper.take(track, &mut []);
    assert_eq!(copper.joined_badly(&joined), [via].into());
}

#[test]
fn a_via_leaves_no_gap_to_its_own_pads_that_nobody_can_etch() {
    let shapes = |x: f64| {
        let mut back = shape(
            Source::Pad,
            "B.Cu",
            Some("SDA"),
            rectangle(at(x, 0.3), 0.6, 0.6),
        );
        (back.reference, back.pad) = (Some("R2".into()), Some("1".into()));
        [back]
    };
    for step in 0..12 {
        let mut draft = Table::new(&["F.Cu", "B.Cu"])
            .pad("R1", "SDA", 0.0, 0.0)
            .with_shapes(shapes(0.8 + 0.07 * f64::from(step)))
            .draft();
        let answer = draft.autoroute(&[], &push(), NO_HURRY).unwrap();
        assert_eq!(answer["ok"], true, "{answer:#}");
        let summary = draft.summary(None).unwrap();
        assert_eq!(summary["vias"], 1);
        assert_eq!(summary["narrowGaps"], json!([]), "step {step}");
    }
}

#[test]
fn a_via_that_joins_two_tracks_of_one_layer_is_of_no_use() {
    let via = |table: Table| {
        let mut draft = table.draft();
        let via = Candidate::Via {
            at: at(0.0, 0.0),
            diameter: None,
            drill: None,
        };
        draft.add("SDA", &via, false).unwrap();
        let job = draft.job(Vec::new(), &push()).unwrap();
        let grid = grids(draft.board(), &job.kit.pens).remove(0);
        let own = Piece::Item(draft.items()[0].id);
        draft.copper(&job, grid).leads_nowhere(own, "SDA")
    };
    let bare = || Table::new(&["F.Cu", "B.Cu"]).pad("R1", "SDA", -3.0, 0.0);
    let table = || bare().track("SDA", "F.Cu", (-3.0, 0.0), (0.0, 0.0));
    assert!(via(table().track("SDA", "F.Cu", (0.0, 0.0), (0.0, 3.0))));
    assert!(!via(table().track("SDA", "B.Cu", (0.0, 0.0), (0.0, 3.0))));
    assert!(!via(table().pour("SDA", "B.Cu")));
    // It holds two pours together.
    assert!(!via(bare().pour("SDA", "F.Cu").pour("SDA", "B.Cu")));
}

#[test]
fn a_track_has_no_crumb_at_its_end() {
    let end = |table: Table, last: f64| {
        let mut draft = table.draft();
        let id = draft.put(Change::Track {
            net: "SDA".into(),
            layer: "F.Cu".into(),
            width: 0.25,
            points: vec![at(-1.0, 0.0), at(0.0, -1.0), at(0.0, last)],
        });
        let wanted = Wanted::all_of("SDA", &draft.groups("SDA"));
        let job = draft.job(vec![wanted], &push()).unwrap();
        let grid = grids(draft.board(), &job.kit.pens).remove(0);
        match draft.copper(&job, grid).straightened(id) {
            Some(Change::Track { points, .. }) => points[points.len() - 1].y,
            _ => last,
        }
    };
    let table = || Table::new(&["F.Cu"]).pad("R1", "SDA", -1.0, 0.0);
    let other = || table().track("SDA", "F.Cu", (0.0, -1.0), (4.0, -1.0));
    assert_eq!(end(other(), -1.005), -1.0);
    // Long enough to be a piece of its own, and one to the middle of a pad.
    assert_eq!(end(other(), -1.5), -1.5);
    assert_eq!(end(table().pad("R2", "SDA", 0.0, -1.005), -1.005), -1.005);
}

#[test]
fn a_track_of_the_board_loses_the_end_that_is_not_used_any_more() {
    // SCL goes through a lane of GND and has to go around SDA later. Then it
    // leaves its old track before the lane, which R3 still needs up to there.
    let mut draft = Table::new(&["F.Cu"])
        .pad("R1", "SCL", -8.9, 0.0)
        .pad("R2", "SCL", 8.9, 0.0)
        .track("SCL", "F.Cu", (-8.9, 0.0), (3.0, 0.0))
        .track("SCL", "F.Cu", (3.0, 0.0), (8.9, 0.0))
        .track("GND", "F.Cu", (0.0, 0.6), (4.0, 0.6))
        .locked()
        .track("GND", "F.Cu", (0.0, -0.6), (4.0, -0.6))
        .locked()
        .pad("R3", "SCL", -2.0, 0.0)
        .pad("R4", "SDA", 4.6, 2.5)
        .pad("R5", "SDA", 4.6, -2.5)
        .draft();
    let options = RouteOptions {
        layers: vec!["F.Cu".into()],
        no_vias: true,
        ..push()
    };
    let answer = route(&mut draft, "SDA", &options);
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["moved"], json!(["SCL"]));
    assert_eq!(draft.gone().len(), 2, "{:?}", draft.items());
    assert_sound(&draft);
}

#[test]
fn a_track_that_a_pad_needs_beside_its_bridges_stays() {
    // R3 has a bridge up, one down, and a track. SDA cuts the first, and the
    // track does not reach the pour any more. The long one has to give way.
    let mut table = Table::new(&["F.Cu"])
        .pad("R1", "SDA", -5.0, 1.35)
        .pad("R2", "SDA", 5.0, 1.35)
        .pad("R3", "GND", 0.0, 0.0)
        .pad("R4", "GND", 0.0, -3.5)
        .track("GND", "F.Cu", (0.0, 0.0), (0.0, 0.9))
        .track("GND", "F.Cu", (3.0, -4.4), (3.0, 4.4))
        .track("VCC", "F.Cu", (-0.75, -0.6), (-0.75, 0.6))
        .locked()
        .track("VCC", "F.Cu", (0.75, -0.6), (0.75, 0.6))
        .locked()
        .pour("GND", "F.Cu");
    table.0.pours[0].pads = PadLink::Thermal;
    for pad in &mut table.0.shapes {
        pad.relief = (pad.source == Source::Pad).then_some(Relief {
            turn: 0.0,
            first: Some(90.0),
            link: None,
            gap_mm: None,
            bridge_mm: None,
        });
    }
    let mut draft = table.with(ClearanceRules {
        min_bridges: 2,
        ..rules()
    });
    let answer = route(&mut draft, "SDA", &push());
    assert_eq!(answer["ok"], true, "{answer}");
    let summary = draft.summary(None).unwrap();
    assert_eq!(summary["starved"], json!([]), "{summary}");
}

#[test]
fn when_the_time_is_over_only_one_way_is_explained() {
    let mut table = Table::new(&["F.Cu"]);
    for pad in 0..6 {
        let x = 3.0 * f64::from(pad) - 7.5;
        table = table.pad(&format!("R{pad}"), "SDA", x, 0.0);
        table = table
            .track("GND", "F.Cu", (x + 1.5, -4.8), (x + 1.5, 4.8))
            .locked();
    }
    let draft = table.draft();
    let explained = |left: &(dyn Fn() -> f64 + Sync)| {
        let answer = draft.clone().route("SDA", &RouteOptions::default(), left);
        let answer = answer.unwrap();
        let missing = answer["missing"].as_array().unwrap();
        assert_eq!(missing.len(), 5, "{answer}");
        let told = missing.iter().filter(|own| own["violations"].is_array());
        told.count()
    };
    assert_eq!(explained(NO_HURRY), 5);
    assert_eq!(explained(&|| 0.0), 1);
}

/// What a run on a board starts with, for the net SDA.
fn router(table: Table, options: &RouteOptions) -> Router {
    let draft = table.draft();
    let wanted = Wanted {
        net: "SDA".into(),
        ..Wanted::default()
    };
    let job = draft.job(vec![wanted], options).unwrap();
    let grid = grids(draft.board(), &job.kit.pens).remove(0);
    Router::new(Site::new(draft.copper(&job, grid)))
}

#[test]
fn an_old_track_is_led_to_the_middle_of_a_via_beside_its_end() {
    let table = Table::new(&["F.Cu", "B.Cu"])
        .pad("R1", "SDA", -5.0, 0.0)
        .pad("R2", "SDA", 5.0, 0.0)
        .track("SDA", "F.Cu", (-5.0, 0.0), (0.02, 0.03));
    let mut router = router(table, &RouteOptions::default());
    let laid = |router: &Router| -> Vec<Vec<Point>> {
        let items = router.site.copper.draft.items();
        let lines = items.iter().filter_map(|item| match &item.change {
            Change::Track { points, .. } => Some(points.clone()),
            _ => None,
        });
        lines.collect()
    };
    let (end, via) = (at(0.02, 0.03), at(0.0, -0.05));
    router.join_end("SDA", 0, end, via);
    assert_eq!(laid(&router), [[end, via]]);
    // Not from where no track ends, and not when it ends in the middle.
    router.join_end("SDA", 0, at(-1.0, 0.0), via);
    router.join_end("SDA", 0, end, end);
    router.join_end("SDA", 1, end, via);
    assert_eq!(laid(&router).len(), 1);
}

#[test]
fn a_pour_is_cut_by_a_line_that_only_ends_in_it() {
    let mut table = Table::new(&["F.Cu", "B.Cu"])
        .pad("R1", "SDA", -5.0, 0.0)
        .pad("R2", "SDA", 7.0, 0.0)
        .pad("R3", "VCC", 2.0, 3.0)
        .pour("VCC", "F.Cu");
    table.0.pours[0].outline = rectangle(at(2.0, 0.0), 6.0, 9.0);
    let never = RouteOptions {
        cuts: Cuts::Never(Vec::new()),
        ..RouteOptions::default()
    };
    let router = router(table, &never);
    // The pour begins at -1, and the grid has a point there.
    let cut = |x: f64| {
        let line = [at(-5.0, 0.0), at(x, 0.0)];
        router.site.copper.forbidden_cut("SDA", "F.Cu", &line)
    };
    let step = router.site.copper.scene.grid().step;
    let first = (0..200)
        .map(|index| -1.5 + 0.01 * f64::from(index))
        .find(|x| cut(*x).is_some());
    let first = first.expect("a line into the pour cuts it");
    // As soon as its end is in, and not one point of the grid later.
    assert!(first < -1.0 + step, "{first}");
    assert_eq!(cut(first).unwrap().rule, "pour");
}

#[test]
fn a_track_loses_its_needless_bends_and_still_meets_what_joins_it() {
    // It goes around nothing, and another track of the net ends on it.
    let bent = |table: Table, joined: bool| {
        let mut draft = table.draft();
        let mut track = |points: &[(f64, f64)]| {
            let points = points.iter().map(|&(x, y)| at(x, y)).collect();
            let track = Change::Track {
                net: "SDA".into(),
                layer: "F.Cu".into(),
                width: 0.25,
                points,
            };
            draft.put(track)
        };
        track(&[
            (-5.0, 0.0),
            (-3.0, 0.0),
            (-2.0, 1.0),
            (2.0, 1.0),
            (3.0, 0.0),
            (5.0, 0.0),
        ]);
        if joined {
            track(&[(0.0, 1.0), (0.0, 3.0)]);
        }
        let id = draft.items()[0].id;
        let wanted = Wanted::all_of("SDA", &draft.groups("SDA"));
        let job = draft.job(vec![wanted], &RouteOptions::default()).unwrap();
        let grid = grids(draft.board(), &job.kit.pens).remove(0);
        match draft.copper(&job, grid).straightened(id) {
            Some(Change::Track { points, .. }) => Some(points),
            _ => None,
        }
    };
    let table = || {
        let ends = Table::new(&["F.Cu"]).pad("R1", "SDA", -5.0, 0.0);
        ends.pad("R2", "SDA", 5.0, 0.0)
    };
    assert_eq!(bent(table(), false).unwrap(), [at(-5.0, 0.0), at(5.0, 0.0)]);
    let met = table().pad("R3", "SDA", 0.0, 3.0);
    let around = [at(-5.0, 0.0), at(-4.0, 1.0), at(4.0, 1.0), at(5.0, 0.0)];
    assert_eq!(bent(met, true).unwrap(), around);
    // Nor does it go through what it went around.
    let blocked = table().track("GND", "F.Cu", (-1.6, 0.0), (1.6, 0.0));
    assert_eq!(bent(blocked, false).unwrap(), around);
}

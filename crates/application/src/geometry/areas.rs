//! Areas of a draft: keepouts that are only for the draft, and new copper
//! zones.

use std::collections::BTreeSet;

use pcbcraft_domain::geometry::{
    boundary_segments, outline_area, overlap_depth, polygon, segment_distance, Change,
    GeometryError, IslandRule, PadLink, Point, Pour,
};
use pcbcraft_domain::names::unknown;
use serde_json::{json, Value};

use super::draft::{pad_groups, point_json, Draft, PadId};
use super::dump::round_mm;

/// Outlines that meet this much only touch.
const TOUCH: f64 = 1e-3;

/// A zone to add. What is left out comes from a zone of the board: one of the
/// same net, or else the first.
#[derive(Debug, Clone, Default)]
pub struct ZoneOptions {
    pub net: String,
    pub layers: Vec<String>,
    pub points: Vec<Point>,
    /// The higher one is filled first. When it is left out, the zone goes
    /// before those of other nets that it lies on.
    pub priority: Option<u32>,
    pub name: Option<String>,
    pub clearance: Option<f64>,
    pub min_width: Option<f64>,
    pub pads: Option<PadLink>,
}

const LINKS: [(&str, PadLink); 4] = [
    ("solid", PadLink::Solid),
    ("thermal", PadLink::Thermal),
    ("none", PadLink::None),
    ("thermal_through", PadLink::ThermalThrough),
];

/// How pads are connected to a zone, by its name.
pub fn pad_link(name: &str) -> Result<PadLink, GeometryError> {
    let own = LINKS.iter().find(|own| own.0 == name);
    own.map(|own| own.1).ok_or_else(|| {
        let names = LINKS.map(|own| own.0);
        GeometryError::Unknown(unknown("way to connect pads", name, &names))
    })
}

/// What a script and an answer call a way to connect pads.
pub fn link_name(link: PadLink) -> &'static str {
    let own = LINKS.iter().find(|own| own.1 == link);
    own.expect("every way has a name").0
}

impl Draft {
    /// Keep new tracks, vias, and parts of this draft out of an area on some
    /// layers, or on every copper layer when none is named. What is there
    /// already stays.
    pub fn keepout(&mut self, layers: &[String], points: &[Point]) -> Result<Value, GeometryError> {
        let layers = match layers {
            [] => self.base.copper_layers.clone(),
            named => self.known_layers(named)?,
        };
        let points = corners(points)?;
        let change = Change::Keepout { layers, points };
        let mut answer = self.change_json(&change);
        answer["ok"] = json!(true);
        answer["added"] = json!(true);
        answer["id"] = json!(self.put(change));
        Ok(answer)
    }

    /// Add a copper zone. It breaks no rule: it is filled around everything
    /// that is there.
    pub fn zone(&mut self, options: &ZoneOptions) -> Result<Value, GeometryError> {
        let pour = self.pour_of(options)?;
        Ok(self.add_zone(pour))
    }

    pub(super) fn add_zone(&mut self, mut pour: Pour) -> Value {
        // Its own name among the pours of the draft.
        pour.id = format!("draft zone {}", self.next);
        let mut answer = zone_json(&pour);
        answer["ok"] = json!(true);
        answer["added"] = json!(true);
        answer["id"] = json!(self.put(Change::Zone(Box::new(pour))));
        answer
    }

    fn pour_of(&self, options: &ZoneOptions) -> Result<Pour, GeometryError> {
        self.base.known_net(&options.net)?;
        if options.layers.is_empty() {
            return Err(GeometryError::Unknown(
                "a zone needs a layer, such as F.Cu".into(),
            ));
        }
        let layers = self.known_layers(&options.layers)?;
        let points = corners(&options.points)?;
        for (what, mm) in [
            ("zone clearance", options.clearance),
            ("least zone width", options.min_width),
        ] {
            if mm.is_some_and(|mm| !(mm.is_finite() && mm > 0.0)) {
                let mm = mm.unwrap_or_default();
                return Err(GeometryError::BadLength(format!("{what} {mm}")));
            }
        }
        let like = self.like(&options.net);
        let mut pour = Pour {
            id: String::new(),
            name: options.name.clone().unwrap_or_default(),
            net: Some(options.net.clone()),
            layers,
            outline: polygon(&points),
            holes: Vec::new(),
            priority: 0,
            gap_mm: options.clearance.unwrap_or(like.gap_mm),
            min_width_mm: options.min_width.unwrap_or(like.min_width_mm),
            pads: options.pads.unwrap_or(like.pads),
            ..like
        };
        let below = self.board.pours.iter().filter(|own| lies_on(&pour, own));
        let above = below.map(|own| own.priority + 1).max();
        pour.priority = options.priority.or(above).unwrap_or(0);
        Ok(pour)
    }

    /// A zone of the board to take settings from, or what KiCad proposes.
    fn like(&self, net: &str) -> Pour {
        let pours = &self.base.pours;
        let own = pours.iter().find(|pour| pour.net.as_deref() == Some(net));
        own.or(pours.first()).cloned().unwrap_or(Pour {
            id: String::new(),
            name: String::new(),
            net: None,
            layers: Vec::new(),
            outline: polygon(&[]),
            holes: Vec::new(),
            priority: 0,
            gap_mm: 0.5,
            min_width_mm: 0.25,
            pads: PadLink::Thermal,
            thermal_gap_mm: 0.5,
            bridge_mm: 0.5,
            islands: IslandRule::Remove,
        })
    }

    /// The copper layers by these names.
    pub(super) fn known_layers(&self, named: &[String]) -> Result<Vec<String>, GeometryError> {
        let all = &self.base.copper_layers;
        if let Some(wrong) = named.iter().find(|layer| !all.contains(layer)) {
            let known: Vec<&str> = all.iter().map(String::as_str).collect();
            let message = unknown("copper layer", wrong, &known);
            return Err(GeometryError::Unknown(message));
        }
        // In the order of the board, each once.
        let layers = all.iter().filter(|layer| named.contains(layer));
        Ok(layers.cloned().collect())
    }

    /// What each new zone is filled with, layer by layer. A piece that no pad
    /// is connected to may be taken away, as the zone says.
    pub(super) fn zones_json(&self) -> Vec<Value> {
        let zones = self.items.iter().filter_map(|item| match &item.change {
            Change::Zone(pour) => Some((item.id, pour)),
            _ => None,
        });
        zones
            .map(|(id, pour)| {
                let own = |fill: &&super::pours::Fill| self.board.pours[fill.pour].id == pour.id;
                let fills = self.fills().fills.iter().filter(own);
                let filled = fills.map(|fill| {
                    let areas = fill.areas();
                    json!({
                        "layer": fill.layer,
                        "islands": areas.len(),
                        "areaMm2": round_mm(areas.iter().sum()),
                    })
                });
                json!({
                    "change": id,
                    "net": pour.net,
                    "priority": pour.priority,
                    "filled": filled.collect::<Vec<_>>(),
                })
            })
            .collect()
    }

    /// The pads of a net that are connected, group by group. The pours are as
    /// KiCad last filled them, or as they would be filled when one is new.
    pub(super) fn joined_groups(&self, net: &str) -> Vec<BTreeSet<PadId>> {
        let is_new = |change: &Change| matches!(change, Change::Zone(pour) if pour.net.as_deref() == Some(net));
        if self.items.iter().any(|item| is_new(&item.change)) {
            if let Some(groups) = self.fills().nets.get(net) {
                return groups.iter().map(|group| group.pads.clone()).collect();
            }
        }
        pad_groups(&self.board, net, true)
    }
}

/// Whether a zone shares a place with one of another net.
fn lies_on(pour: &Pour, other: &Pour) -> bool {
    other.net != pour.net
        && other.layers.iter().any(|layer| pour.layers.contains(layer))
        && overlap_depth(&pour.outline, &other.outline) > TOUCH
}

/// The corners of an area, each to the nanometre as KiCad keeps it.
fn corners(points: &[Point]) -> Result<Vec<Point>, GeometryError> {
    let bad = |why: &str| Err(GeometryError::BadOutline(why.into()));
    let nanometre = |mm: f64| (mm * 1e6).round() / 1e6;
    let mut corners: Vec<Point> = points
        .iter()
        .map(|at| Point::new(nanometre(at.x), nanometre(at.y)))
        .collect();
    if corners
        .iter()
        .any(|at| !at.x.is_finite() || !at.y.is_finite())
    {
        return bad("an area has finite corners");
    }
    if corners.len() > 1 && corners.first() == corners.last() {
        corners.pop();
    }
    corners.dedup();
    if corners.len() < 3 || outline_area(&polygon(&corners)) <= 0.0 {
        return bad("an area needs at least three corners that are not on one line");
    }
    let sides = boundary_segments(&polygon(&corners));
    for (index, one) in sides.iter().enumerate() {
        for (later, other) in sides.iter().enumerate().skip(index + 2) {
            let are_neighbours = index == 0 && later + 1 == sides.len();
            let gap = segment_distance(one.0, one.1, other.0, other.1).0;
            if !are_neighbours && gap <= 0.0 {
                return bad("the outline of the area crosses itself");
            }
        }
    }
    Ok(corners)
}

pub(super) fn zone_json(pour: &Pour) -> Value {
    let sides = boundary_segments(&pour.outline);
    let points: Vec<Value> = sides.iter().map(|side| point_json(side.0)).collect();
    json!({
        "kind": "zone",
        "net": pour.net,
        "layers": pour.layers,
        "points": points,
        "priority": pour.priority,
        "name": pour.name,
        "clearance": pour.gap_mm,
        "minWidth": pour.min_width_mm,
        "pads": link_name(pour.pads),
    })
}

#[cfg(test)]
mod tests {
    use pcbcraft_domain::geometry::rectangle;

    use super::super::draft::tests::{at, draft, track};
    use super::super::pours::tests::pour;
    use super::super::MoveTo;
    use super::*;
    use std::sync::Arc;

    fn square(x: f64, y: f64, half: f64) -> Vec<Point> {
        let corners = [(-half, -half), (half, -half), (half, half), (-half, half)];
        corners.map(|(dx, dy)| at(x + dx, y + dy)).to_vec()
    }

    fn zone(net: &str, points: Vec<Point>) -> ZoneOptions {
        ZoneOptions {
            net: net.into(),
            layers: vec!["B.Cu".into()],
            points,
            ..ZoneOptions::default()
        }
    }

    /// The board of the draft tests with a pour of VCC on the back.
    fn poured() -> Draft {
        let base = draft();
        let mut board = (**base.board()).clone();
        board
            .pours
            .push(pour("VCC", rectangle(at(0.0, 0.0), 19.0, 19.0)));
        Draft::new(Arc::new(board), Arc::clone(base.rules()))
    }

    #[test]
    fn a_keepout_forbids_what_comes_after_it_until_it_is_removed() {
        let mut draft = draft();
        let line = track("F.Cu", &[(-8.0, -4.0), (8.0, -4.0)]);
        let layers = ["F.Cu".to_string()];
        let answer = draft.keepout(&layers, &square(0.0, -4.0, 1.0)).unwrap();
        assert_eq!((&answer["ok"], &answer["id"]), (&json!(true), &json!(1)));
        let refused = draft.add("GND", &line, false).unwrap();
        assert_eq!(refused["violations"][0]["rule"], "keepout", "{refused}");
        assert_eq!(refused["violations"][0]["draft"], 1);
        let below = track("B.Cu", &[(-8.0, -4.0), (8.0, -4.0)]);
        assert_eq!(draft.add("GND", &below, false).unwrap()["ok"], true);
        let to = MoveTo::at(at(0.0, -4.0));
        let part = draft.move_part("R2", to, false).unwrap();
        assert_eq!(part["added"], false, "{part}");
        assert_eq!(draft.items_json()[0]["temporary"], true);
        draft.remove(1).unwrap();
        assert_eq!(draft.add("GND", &line, false).unwrap()["ok"], true);
        // What was there first breaks the rule from then on.
        draft.keepout(&layers, &square(0.0, -4.0, 1.0)).unwrap();
        assert_eq!(draft.summary(None).unwrap()["ok"], false);
        draft.undo();
        assert_eq!(draft.summary(None).unwrap()["ok"], true);
    }

    #[test]
    fn a_zone_goes_before_the_one_it_lies_on_and_is_filled() {
        let mut draft = poured();
        let answer = draft.zone(&zone("GND", square(0.0, 0.0, 3.0))).unwrap();
        assert_eq!(
            (&answer["ok"], &answer["priority"]),
            (&json!(true), &json!(1))
        );
        // As the zone that is there.
        assert_eq!(
            (&answer["pads"], &answer["clearance"]),
            (&json!("solid"), &json!(0.3))
        );
        let summary = draft.summary(None).unwrap();
        assert_eq!(summary["zones"][0]["net"], "GND", "{summary}");
        assert_eq!(draft.board().pours.len(), 2);
        assert_eq!(draft.base().pours.len(), 1);
        draft.remove(1).unwrap();
        assert_eq!(draft.board(), poured().board());

        // Beside it there is no need to be first.
        let mut outside = zone("SDA", square(0.0, 0.0, 3.0));
        outside.layers = vec!["F.Cu".into()];
        assert_eq!(draft.zone(&outside).unwrap()["priority"], 0);
        let low = ZoneOptions {
            priority: Some(0),
            ..zone("GND", square(0.0, 0.0, 3.0))
        };
        assert_eq!(draft.zone(&low).unwrap()["priority"], 0);
        assert_eq!(draft.summary(None).unwrap()["ok"], true);
    }

    #[test]
    fn a_zone_connects_what_its_net_has_in_it() {
        let mut draft = draft();
        assert_eq!(draft.joined("GND")["groups"], 3);
        let wide = ZoneOptions {
            layers: vec!["F.Cu".into()],
            pads: Some(PadLink::Solid),
            ..zone("GND", square(0.0, 0.0, 9.5))
        };
        draft.zone(&wide).unwrap();
        let joined = draft.joined("GND");
        // The third pad is on the back.
        assert_eq!(joined["separate"][0], json!(["R1.1", "R2.1"]), "{joined}");
        let summary = draft.summary(None).unwrap();
        let filled = &summary["zones"][0]["filled"][0];
        assert!(filled["areaMm2"].as_f64().unwrap() > 200.0, "{summary}");
    }

    #[test]
    fn an_area_needs_corners_and_layers_that_there_are() {
        let mut draft = draft();
        let mut refused = |own: ZoneOptions| draft.zone(&own).unwrap_err().to_string();
        let bow = [(0.0, 0.0), (2.0, 2.0), (2.0, 0.0), (0.0, 3.0)].map(|(x, y)| at(x, y));
        assert!(refused(zone("GND", bow.to_vec())).contains("crosses itself"));
        let line = [0.0, 1.0, 2.0].map(|x| at(x, 0.0));
        assert!(refused(zone("GND", line.to_vec())).contains("three corners"));
        assert!(refused(zone("GDN", square(0.0, 0.0, 1.0))).contains("GND"));
        let mut own = zone("GND", square(0.0, 0.0, 1.0));
        own.min_width = Some(0.0);
        assert!(refused(own.clone()).contains("least zone width"));
        own.layers = vec!["F.Mask".into()];
        assert!(refused(own.clone()).contains("copper layer"));
        own.layers.clear();
        assert!(refused(own).contains("needs a layer"));
        assert!(pad_link("solder").is_err());
    }
}

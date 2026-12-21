//! What is on a board, in one small reply: the outline, the copper layers, the
//! footprints with where they sit, and the nets with their pads. This is the
//! first question of a layout session, and the source of the names every
//! other geometry tool takes.

use std::collections::{BTreeMap, BTreeSet};

use pcbcraft_domain::geometry::{outline_window, BoardGeometry, Source, Window};
use serde_json::{json, Value};

use super::dump::round_mm;

pub fn board_summary(board: &BoardGeometry) -> Value {
    let mut courtyards: BTreeMap<&str, Window> = BTreeMap::new();
    let mut pads_of: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    let mut net_pads: BTreeMap<&str, BTreeSet<(&str, &str)>> = BTreeMap::new();
    let mut routed: BTreeSet<&str> = BTreeSet::new();
    let mut outline: Option<Window> = None;
    for shape in &board.shapes {
        let bounds = || outline_window(&shape.occupied);
        match shape.source {
            Source::Courtyard => {
                if let Some(reference) = shape.reference.as_deref() {
                    grow(courtyards.entry(reference).or_insert_with(bounds), bounds());
                }
            }
            Source::Pad => {
                if let (Some(reference), Some(pad)) =
                    (shape.reference.as_deref(), shape.pad.as_deref())
                {
                    pads_of.entry(reference).or_default().insert(pad);
                    if let Some(net) = shape.net.as_deref() {
                        net_pads.entry(net).or_default().insert((reference, pad));
                    }
                }
            }
            Source::Track | Source::Via | Source::Zone => {
                if let Some(net) = shape.net.as_deref() {
                    routed.insert(net);
                }
            }
            Source::Edge => match &mut outline {
                Some(window) => grow(window, bounds()),
                None => outline = Some(bounds()),
            },
            _ => {}
        }
    }
    let mut footprints: Vec<_> = board.footprints.iter().collect();
    footprints.sort_by_key(|footprint| natural(&footprint.reference));
    let footprints: Vec<Value> = footprints
        .into_iter()
        .map(|footprint| {
            let mut entry = json!({
                "ref": footprint.reference,
                "value": footprint.value,
                "footprint": footprint.name,
                "side": if footprint.back { "back" } else { "front" },
                "at": [round_mm(footprint.at.x), round_mm(footprint.at.y)],
                "rotation": round_mm(footprint.rotation),
                "pads": pads_of.get(footprint.reference.as_str()).map_or(0, BTreeSet::len),
            });
            if let Some(window) = courtyards.get(footprint.reference.as_str()) {
                entry["courtyard"] = window_json(*window);
            }
            entry
        })
        .collect();
    let nets: Vec<Value> = net_pads
        .iter()
        .map(|(net, pads)| {
            json!({
                "name": net,
                "pads": pads.len(),
                "copper": routed.contains(net),
            })
        })
        .collect();
    json!({
        "unit": "mm",
        "outline": outline.map(window_json),
        "copperLayers": board.copper_layers,
        "footprints": footprints,
        "nets": nets,
    })
}

fn grow(window: &mut Window, other: Window) {
    window.x_min = window.x_min.min(other.x_min);
    window.x_max = window.x_max.max(other.x_max);
    window.y_min = window.y_min.min(other.y_min);
    window.y_max = window.y_max.max(other.y_max);
}

fn window_json(window: Window) -> Value {
    json!({
        "xMin": round_mm(window.x_min),
        "xMax": round_mm(window.x_max),
        "yMin": round_mm(window.y_min),
        "yMax": round_mm(window.y_max),
    })
}

/// `R2` before `R10`: the letters, then the number.
fn natural(reference: &str) -> (String, u64, String) {
    let split = reference
        .find(|c: char| c.is_ascii_digit())
        .unwrap_or(reference.len());
    let (prefix, rest) = reference.split_at(split);
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    let tail = rest[digits.len()..].to_string();
    (prefix.to_string(), digits.parse().unwrap_or(0), tail)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcbcraft_domain::geometry::{
        rectangle, ClearanceClass, FootprintName, Outline, Point, Shape,
    };

    fn shape(
        source: Source,
        reference: Option<&str>,
        pad: Option<&str>,
        net: Option<&str>,
        outline: Outline,
    ) -> Shape {
        Shape {
            source,
            layer: "F.Cu".into(),
            reference: reference.map(Into::into),
            pad: pad.map(Into::into),
            net: net.map(Into::into),
            width: None,
            blocks: true,
            clearance_class: ClearanceClass::None,
            clearance_mm: 0.0,
            mask_expansion_mm: 0.0,
            drill_length_mm: None,
            pad_form: None,
            text_height_mm: None,
            inset: false,
            inward: false,
            clearance: outline.clone(),
            occupied: outline,
        }
    }

    #[test]
    fn footprints_sort_naturally_and_nets_count_their_pads() {
        let at = |x: f64| rectangle(Point::new(x, 0.0), 1.0, 1.0);
        let mut r10 = FootprintName::named("R10", "R_0402");
        r10.back = true;
        let board = BoardGeometry {
            copper_layers: vec!["F.Cu".into(), "B.Cu".into()],
            shapes: vec![
                shape(Source::Pad, Some("R2"), Some("1"), Some("GND"), at(0.0)),
                shape(Source::Pad, Some("R2"), Some("2"), Some("VCC"), at(1.0)),
                shape(Source::Pad, Some("R10"), Some("1"), Some("GND"), at(5.0)),
                shape(Source::Courtyard, Some("R2"), None, None, at(0.5)),
                shape(Source::Track, None, None, Some("GND"), at(3.0)),
                shape(
                    Source::Edge,
                    None,
                    None,
                    None,
                    rectangle(Point::new(0.0, 0.0), 20.0, 10.0),
                ),
            ],
            outer_copper_mm: None,
            inner_copper_mm: None,
            footprints: vec![r10, FootprintName::named("R2", "R_0402")],
            windows: Default::default(),
        };
        let summary = board_summary(&board);
        assert_eq!(summary["footprints"][0]["ref"], "R2");
        assert_eq!(summary["footprints"][0]["pads"], 2);
        assert!(summary["footprints"][0]["courtyard"].is_object());
        assert_eq!(summary["footprints"][1]["side"], "back");
        assert_eq!(
            summary["nets"][0],
            json!({"name": "GND", "pads": 2, "copper": true})
        );
        assert_eq!(
            summary["nets"][1],
            json!({"name": "VCC", "pads": 1, "copper": false})
        );
        assert_eq!(summary["outline"]["xMin"], -10.0);
    }
}

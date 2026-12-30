//! What is left to route: KiCad's unconnected items as pairs of pads, tracks,
//! and pours with their positions.

use std::collections::{BTreeMap, HashMap};

use pcbcraft_domain::validate::{Violation, ViolationItem};
use serde_json::{json, Value};

use super::dump::round_mm;

/// A board item KiCad's report names by its uuid.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BoardItem {
    /// `pad`, `track`, `via`, `zone`, or `graphic`.
    pub source: &'static str,
    pub net: Option<String>,
    pub reference: Option<String>,
    pub pad: Option<String>,
    pub layers: Vec<String>,
}

/// The missing connections in a DRC report, shortest first within a net, nets
/// with the most missing first. KiCad counts pours as connections, so this is
/// the ratsnest pcbnew shows after a refill.
pub fn unrouted_json(violations: &[Violation], items: &HashMap<String, BoardItem>) -> Value {
    let mut nets: BTreeMap<String, Vec<(f64, Value)>> = BTreeMap::new();
    for violation in violations
        .iter()
        .filter(|violation| violation.kind == "unconnected_items")
    {
        let known = |item: &ViolationItem| item.uuid.as_ref().and_then(|uuid| items.get(uuid));
        let net = violation
            .items
            .iter()
            .find_map(|item| known(item)?.net.clone())
            .unwrap_or_default();
        let ends: Vec<Value> = violation
            .items
            .iter()
            .map(|item| end(item, known(item)))
            .collect();
        let length = match violation.items.as_slice() {
            // KiCad gives a corner of the outline as the position of a pour or a
            // drawn shape, so a distance to one would say nothing.
            [from, to]
                if ![from, to]
                    .iter()
                    .any(|item| known(item).is_some_and(is_area)) =>
            {
                match (from.x_mm, from.y_mm, to.x_mm, to.y_mm) {
                    (Some(x0), Some(y0), Some(x1), Some(y1)) => Some((x1 - x0).hypot(y1 - y0)),
                    _ => None,
                }
            }
            _ => None,
        };
        nets.entry(net).or_default().push((
            length.unwrap_or(f64::INFINITY),
            json!({
                "from": ends.first().cloned().unwrap_or(Value::Null),
                "to": ends.get(1).cloned().unwrap_or(Value::Null),
                "distanceMm": length.map(round_mm)
            }),
        ));
    }
    let total: usize = nets.values().map(Vec::len).sum();
    let mut nets: Vec<(String, Vec<(f64, Value)>)> = nets.into_iter().collect();
    nets.sort_by_key(|(_, missing)| std::cmp::Reverse(missing.len()));
    let nets: Vec<Value> = nets
        .into_iter()
        .map(|(net, mut missing)| {
            missing.sort_by(|left, right| left.0.total_cmp(&right.0));
            json!({
                "net": net,
                "missing": missing.into_iter().map(|(_, pair)| pair).collect::<Vec<_>>()
            })
        })
        .collect();
    json!({ "unit": "mm", "unrouted": total, "nets": nets })
}

fn is_area(item: &BoardItem) -> bool {
    matches!(item.source, "zone" | "graphic")
}

fn end(item: &ViolationItem, known: Option<&BoardItem>) -> Value {
    let mut value = json!({});
    if let (Some(x), Some(y)) = (item.x_mm, item.y_mm) {
        value["at"] = json!([round_mm(x), round_mm(y)]);
    }
    match known {
        Some(known) => {
            value["source"] = json!(known.source);
            value["layers"] = json!(known.layers);
            if let Some(reference) = &known.reference {
                value["ref"] = json!(reference);
            }
            if let Some(pad) = &known.pad {
                value["pad"] = json!(pad);
            }
        }
        // Not found on the board, for example inside a group: KiCad's words.
        None => value["description"] = json!(item.description),
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcbcraft_domain::validate::Severity;

    #[test]
    fn missing_connections_are_grouped_by_net_with_both_ends() {
        let item = |uuid: &str, x: f64| ViolationItem {
            description: "Pad".into(),
            uuid: Some(uuid.into()),
            x_mm: Some(x),
            y_mm: Some(0.0),
        };
        let violation = |kind: &str, from: ViolationItem, to: ViolationItem| Violation {
            check: "drc".into(),
            severity: Severity::Error,
            kind: kind.into(),
            description: String::new(),
            items: vec![from, to],
        };
        let pad = |net: &str, reference: &str| BoardItem {
            source: "pad",
            net: Some(net.into()),
            reference: Some(reference.into()),
            pad: Some("1".into()),
            layers: vec!["F.Cu".into()],
        };
        let items = HashMap::from([
            ("a".to_string(), pad("SDA", "R1")),
            ("b".to_string(), pad("SDA", "U1")),
        ]);
        let report = unrouted_json(
            &[
                violation("clearance", item("a", 0.0), item("b", 1.0)),
                violation("unconnected_items", item("a", 0.0), item("b", 7.0)),
                violation("unconnected_items", item("a", 0.0), item("gone", 3.0)),
            ],
            &items,
        );
        assert_eq!(report["unrouted"], 2);
        let zone = HashMap::from([(
            "a".to_string(),
            BoardItem {
                source: "zone",
                ..pad("GND", "R1")
            },
        )]);
        let pour = unrouted_json(
            &[violation(
                "unconnected_items",
                item("a", 0.0),
                item("b", 7.0),
            )],
            &zone,
        );
        assert!(pour["nets"][0]["missing"][0]["distanceMm"].is_null());
        let missing = &report["nets"][0]["missing"];
        assert_eq!(report["nets"][0]["net"], "SDA");
        assert_eq!(missing[0]["distanceMm"], 3.0);
        assert_eq!(missing[0]["to"]["description"], "Pad");
        assert_eq!(missing[1]["to"]["ref"], "U1");
    }
}

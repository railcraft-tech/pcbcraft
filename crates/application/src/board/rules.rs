//! The rules that hold for one net, and where each of them comes from.

use std::fmt::Write as _;

use pcbcraft_domain::geometry::ClearanceRules;
use pcbcraft_domain::net_class::{format_mm, NetClassRef, NetClassTable, RefKind, LENGTH_FIELDS};
use serde_json::{json, Map, Value};

use super::custom_rules::{custom_net_rules, CustomNetRules};

/// Named as the source of a clearance the net classes set lower.
const BOARD_MINIMUM: &str = "board minimum";

#[derive(Debug, Clone, PartialEq)]
pub struct NetRules {
    pub net: String,
    /// The classes the net is in, the winning one first, `Default` last.
    pub classes: Vec<String>,
    /// The patterns and assignments that put it there.
    pub matched: Vec<NetClassRef>,
    pub lengths: Vec<RuleLength>,
    /// What the DRC refuses anything below, on every net.
    pub minimums: Vec<(&'static str, f64)>,
    /// What wins over all of that, when the board has custom rules.
    pub custom: Option<CustomNetRules>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RuleLength {
    /// One of [`LENGTH_FIELDS`].
    pub field: &'static str,
    pub mm: f64,
    /// The class the length comes from, or `board minimum`.
    pub from: String,
    /// The board minimum, when the class sets less and the DRC would refuse it.
    pub below: Option<f64>,
}

/// Each length comes from the first class of the net that sets it, as in KiCad.
/// `layers` are the copper layers of the board.
pub fn net_rules(
    table: &NetClassTable,
    rules: &ClearanceRules,
    layers: &[String],
    net: &str,
) -> NetRules {
    let classes = rules.net_rule(Some(net)).classes;
    let matched = table
        .references
        .iter()
        .filter(|reference| classes.contains(&reference.class))
        .filter(|reference| match reference.kind {
            // Both come from the same project file; these are compiled already.
            RefKind::Pattern => rules
                .patterns
                .iter()
                .any(|pattern| pattern.pattern == reference.text && pattern.matches(net)),
            RefKind::Assignment => reference.text == net,
        })
        .cloned()
        .collect();
    let minimums = vec![
        ("clearance", rules.min_clearance),
        ("track_width", rules.min_track_width),
        ("via_diameter", rules.min_via_diameter),
        ("via_drill", rules.min_via_drill),
        ("annular_width", rules.min_via_annular_width),
        ("hole_clearance", rules.min_hole_clearance),
        ("hole_to_hole", rules.min_hole_to_hole),
        ("edge_clearance", rules.min_copper_edge_clearance),
    ];
    let mut lengths = Vec::new();
    for field in LENGTH_FIELDS {
        let set = classes
            .iter()
            .filter_map(|name| table.class(name))
            .find_map(|class| Some((class.length(field)?, class.name.clone())));
        let least = minimums
            .iter()
            .find(|(name, _)| *name == field)
            .map(|(_, least)| *least);
        let length = match (field, set, least) {
            // The larger of the two holds, so nothing is ever below it.
            ("clearance", set, Some(least)) if set.as_ref().is_none_or(|(mm, _)| *mm < least) => {
                RuleLength {
                    field,
                    mm: least,
                    from: BOARD_MINIMUM.into(),
                    below: None,
                }
            }
            (_, Some((mm, from)), least) => RuleLength {
                field,
                mm,
                from,
                below: least.filter(|least| mm < *least),
            },
            (_, None, _) => continue,
        };
        lengths.push(length);
    }
    NetRules {
        net: net.into(),
        classes,
        matched,
        lengths,
        minimums,
        custom: custom_net_rules(rules, layers, net),
    }
}

impl NetRules {
    pub fn to_json(&self) -> Value {
        let lengths: Map<String, Value> = self
            .lengths
            .iter()
            .map(|length| {
                let mut value = json!({"mm": length.mm, "from": length.from});
                if let Some(least) = length.below {
                    value["belowMinimum"] = json!(least);
                }
                (length.field.to_string(), value)
            })
            .collect();
        let minimums: Map<String, Value> = self
            .minimums
            .iter()
            .map(|(name, mm)| (name.to_string(), json!(mm)))
            .collect();
        let mut value = json!({
            "net": self.net,
            "netClasses": self.classes,
            "matchedBy": self.matched,
            "rules": lengths,
            "minimums": minimums,
        });
        if let Some(custom) = &self.custom {
            value["custom"] = custom.to_json();
        }
        value
    }

    pub fn render(&self) -> String {
        let mut out = format!("{}  classes: {}\n", self.net, self.classes.join(", "));
        for reference in &self.matched {
            let kind = super::net_classes::kind_name(reference);
            let _ = writeln!(out, "  {kind} {} -> {}", reference.text, reference.class);
        }
        out.push('\n');
        for length in &self.lengths {
            let _ = write!(
                out,
                "{:<18} {} mm  from {}",
                length.field,
                format_mm(length.mm),
                length.from
            );
            if let Some(least) = length.below {
                let _ = write!(out, ", below the board minimum {} mm", format_mm(least));
            }
            out.push('\n');
        }
        let minimums: Vec<String> = self
            .minimums
            .iter()
            .map(|(name, mm)| format!("{name} {}", format_mm(*mm)))
            .collect();
        let _ = writeln!(out, "\nboard minimums: {}", minimums.join("  "));
        if let Some(custom) = &self.custom {
            out.push_str(&custom.render());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcbcraft_domain::geometry;
    use pcbcraft_domain::net_class::NetClass;

    fn project() -> (NetClassTable, ClearanceRules) {
        let mut default = NetClass::named("Default");
        for (field, mm) in [
            ("clearance", 0.08),
            ("track_width", 0.12),
            ("via_diameter", 0.6),
        ] {
            default.set_length(field, Some(mm));
        }
        let mut pair = NetClass::named("Pair");
        pair.set_length("diff_pair_gap", Some(0.15));
        pair.set_length("track_width", Some(0.3));
        let mut slow = NetClass::named("Slow");
        slow.set_length("clearance", Some(0.4));
        slow.set_length("track_width", Some(0.5));
        let reference = |kind, text: &str, class: &str| NetClassRef {
            kind,
            text: text.into(),
            class: class.into(),
        };
        let table = NetClassTable {
            classes: vec![default, pair, slow],
            references: vec![
                reference(RefKind::Pattern, "/USB_*", "Pair"),
                reference(RefKind::Assignment, "/USB_P", "Slow"),
                reference(RefKind::Assignment, "/USB_P", "Gone"),
                reference(RefKind::Pattern, "VBUS", "Slow"),
            ],
        };
        let class = |name: &str, priority| geometry::NetClass {
            name: name.into(),
            priority,
            ..Default::default()
        };
        let rules = ClearanceRules {
            min_clearance: 0.1,
            min_track_width: 0.15,
            classes: vec![class("Default", 99), class("Pair", 0), class("Slow", 1)],
            patterns: vec![geometry::NetPattern::new("Pair", "/USB_*")],
            assignments: vec![("/USB_P".into(), "Slow".into())],
            ..Default::default()
        };
        (table, rules)
    }

    #[test]
    fn each_length_names_the_first_class_that_sets_it() {
        let (table, rules) = project();
        let found = net_rules(&table, &rules, &[], "/USB_P");
        assert_eq!(found.classes, ["Pair", "Slow", "Default"]);
        let matched: Vec<&str> = found.matched.iter().map(|r| r.class.as_str()).collect();
        assert_eq!(matched, ["Pair", "Slow"]);
        let value = found.to_json();
        assert_eq!(
            value["rules"]["track_width"],
            json!({"mm": 0.3, "from": "Pair"})
        );
        assert_eq!(
            value["rules"]["clearance"],
            json!({"mm": 0.4, "from": "Slow"})
        );
        assert_eq!(
            value["rules"]["via_diameter"],
            json!({"mm": 0.6, "from": "Default"})
        );
        assert_eq!(value["rules"]["diff_pair_gap"]["from"], "Pair");
        assert!(value["rules"].get("microvia_drill").is_none());
    }

    #[test]
    fn a_board_minimum_raises_the_clearance_and_flags_the_width() {
        let (table, rules) = project();
        let found = net_rules(&table, &rules, &[], "GND");
        assert_eq!(found.classes, ["Default"]);
        assert!(found.matched.is_empty());
        let value = found.to_json();
        assert_eq!(
            value["rules"]["clearance"],
            json!({"mm": 0.1, "from": "board minimum"})
        );
        assert_eq!(value["rules"]["track_width"]["belowMinimum"], 0.15);
        let text = found.render();
        assert!(
            text.contains("0.12 mm  from Default, below the board minimum 0.15 mm"),
            "{text}"
        );
    }
}

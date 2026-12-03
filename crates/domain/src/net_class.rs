//! Net classes as KiCad keeps them in `net_settings` of the project file.
//!
//! Every length is in millimetres. A field left `None` on a class other than
//! `Default` is taken from `Default` by KiCad.

use serde::Serialize;
use thiserror::Error;

pub const DEFAULT_CLASS: &str = "Default";

/// Length fields in the order KiCad writes them (alphabetical).
pub const LENGTH_FIELDS: [&str; 9] = [
    "clearance",
    "diff_pair_gap",
    "diff_pair_via_gap",
    "diff_pair_width",
    "microvia_diameter",
    "microvia_drill",
    "track_width",
    "via_diameter",
    "via_drill",
];

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct NetClass {
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub priority: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub clearance: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub track_width: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub via_diameter: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub via_drill: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub microvia_diameter: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub microvia_drill: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diff_pair_width: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diff_pair_gap: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub diff_pair_via_gap: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum RefKind {
    /// An entry of `netclass_patterns`.
    Pattern,
    /// An entry of `netclass_assignments`.
    Assignment,
}

/// A place in the project that names a class.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct NetClassRef {
    pub kind: RefKind,
    /// The pattern, or the net name of an assignment.
    pub text: String,
    pub class: String,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct NetClassTable {
    pub classes: Vec<NetClass>,
    pub references: Vec<NetClassRef>,
}

#[derive(Debug, Error, PartialEq)]
pub enum NetClassError {
    #[error("a net class needs a name")]
    EmptyName,
    #[error("{field} of {class} must be a positive number of millimetres")]
    NotPositive { class: String, field: &'static str },
    #[error("{drill} of {class} must be smaller than {diameter}")]
    DrillTooLarge {
        class: String,
        drill: &'static str,
        diameter: &'static str,
    },
}

impl NetClass {
    pub fn named(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }

    pub fn length(&self, field: &str) -> Option<f64> {
        match field {
            "clearance" => self.clearance,
            "track_width" => self.track_width,
            "via_diameter" => self.via_diameter,
            "via_drill" => self.via_drill,
            "microvia_diameter" => self.microvia_diameter,
            "microvia_drill" => self.microvia_drill,
            "diff_pair_width" => self.diff_pair_width,
            "diff_pair_gap" => self.diff_pair_gap,
            "diff_pair_via_gap" => self.diff_pair_via_gap,
            _ => None,
        }
    }

    pub fn set_length(&mut self, field: &str, value: Option<f64>) {
        let slot = match field {
            "clearance" => &mut self.clearance,
            "track_width" => &mut self.track_width,
            "via_diameter" => &mut self.via_diameter,
            "via_drill" => &mut self.via_drill,
            "microvia_diameter" => &mut self.microvia_diameter,
            "microvia_drill" => &mut self.microvia_drill,
            "diff_pair_width" => &mut self.diff_pair_width,
            "diff_pair_gap" => &mut self.diff_pair_gap,
            "diff_pair_via_gap" => &mut self.diff_pair_via_gap,
            _ => return,
        };
        *slot = value;
    }

    /// The set length fields, in [`LENGTH_FIELDS`] order.
    pub fn lengths(&self) -> Vec<(&'static str, f64)> {
        LENGTH_FIELDS
            .iter()
            .filter_map(|field| self.length(field).map(|value| (*field, value)))
            .collect()
    }

    pub fn is_default(&self) -> bool {
        self.name == DEFAULT_CLASS
    }
}

impl NetClassTable {
    pub fn class(&self, name: &str) -> Option<&NetClass> {
        self.classes.iter().find(|class| class.name == name)
    }

    pub fn references_to(&self, name: &str) -> Vec<NetClassRef> {
        self.references
            .iter()
            .filter(|reference| reference.class == name)
            .cloned()
            .collect()
    }
}

pub fn validate(class: &NetClass) -> Result<(), NetClassError> {
    if class.name.trim().is_empty() {
        return Err(NetClassError::EmptyName);
    }
    for (field, value) in class.lengths() {
        if !value.is_finite() || value <= 0.0 {
            return Err(NetClassError::NotPositive {
                class: class.name.clone(),
                field,
            });
        }
    }
    for (drill, diameter) in [
        ("via_drill", "via_diameter"),
        ("microvia_drill", "microvia_diameter"),
    ] {
        if let (Some(d), Some(outer)) = (class.length(drill), class.length(diameter)) {
            if d >= outer {
                return Err(NetClassError::DrillTooLarge {
                    class: class.name.clone(),
                    drill,
                    diameter,
                });
            }
        }
    }
    Ok(())
}

/// `existing` with every field `patch` sets.
pub fn merge(existing: &NetClass, patch: &NetClass) -> NetClass {
    let mut out = existing.clone();
    for field in LENGTH_FIELDS {
        if let Some(value) = patch.length(field) {
            out.set_length(field, Some(value));
        }
    }
    if patch.priority.is_some() {
        out.priority = patch.priority;
    }
    out
}

/// One below the lowest-ranked class other than `Default`: KiCad sorts by
/// priority, and `Default` keeps the largest number.
pub fn next_priority(table: &NetClassTable) -> i64 {
    table
        .classes
        .iter()
        .filter(|class| !class.is_default())
        .filter_map(|class| class.priority)
        .max()
        .map_or(0, |max| max + 1)
}

/// Fields whose value differs, as `(field, before, after)`. `None` is unset.
pub fn differences(
    before: &NetClass,
    after: &NetClass,
) -> Vec<(&'static str, Option<String>, Option<String>)> {
    let mut out = Vec::new();
    if before.priority != after.priority {
        out.push((
            "priority",
            before.priority.map(|v| v.to_string()),
            after.priority.map(|v| v.to_string()),
        ));
    }
    for field in LENGTH_FIELDS {
        let (a, b) = (before.length(field), after.length(field));
        let same = match (a, b) {
            (Some(a), Some(b)) => (a - b).abs() < 1e-9,
            (None, None) => true,
            _ => false,
        };
        if !same {
            out.push((field, a.map(format_mm), b.map(format_mm)));
        }
    }
    out
}

/// Shortest decimal spelling, at most four places.
pub fn format_mm(value: f64) -> String {
    let rounded = (value * 10000.0).round() / 10000.0;
    let mut text = format!("{rounded:.4}");
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;

    fn power() -> NetClass {
        NetClass {
            track_width: Some(0.5),
            clearance: Some(0.2),
            ..NetClass::named("Power")
        }
    }

    #[test]
    fn validation_refuses_empty_names_bad_lengths_and_large_drills() {
        assert!(validate(&power()).is_ok());
        assert_eq!(
            validate(&NetClass::named(" ")),
            Err(NetClassError::EmptyName)
        );
        let zero = NetClass {
            clearance: Some(0.0),
            ..power()
        };
        assert!(matches!(
            validate(&zero),
            Err(NetClassError::NotPositive {
                field: "clearance",
                ..
            })
        ));
        let drill = NetClass {
            via_diameter: Some(0.4),
            via_drill: Some(0.4),
            ..power()
        };
        assert!(matches!(
            validate(&drill),
            Err(NetClassError::DrillTooLarge { .. })
        ));
    }

    #[test]
    fn merge_keeps_fields_the_patch_leaves_out() {
        let patch = NetClass {
            clearance: Some(0.3),
            ..NetClass::named("Power")
        };
        let merged = merge(&power(), &patch);
        assert_eq!(merged.clearance, Some(0.3));
        assert_eq!(merged.track_width, Some(0.5));
        let diff = differences(&power(), &merged);
        assert_eq!(
            diff,
            vec![("clearance", Some("0.2".into()), Some("0.3".into()))]
        );
    }

    #[test]
    fn next_priority_ignores_default() {
        let mut table = NetClassTable::default();
        table.classes.push(NetClass {
            priority: Some(i64::from(i32::MAX)),
            ..NetClass::named(DEFAULT_CLASS)
        });
        assert_eq!(next_priority(&table), 0);
        table.classes.push(NetClass {
            priority: Some(3),
            ..power()
        });
        assert_eq!(next_priority(&table), 4);
    }
}

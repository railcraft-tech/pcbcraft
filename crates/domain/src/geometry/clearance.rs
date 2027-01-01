//! KiCad clearance rules: the board minimums, net classes, and net-name
//! patterns, and how they grow each shape's clearance outline.

use std::collections::HashMap;
use std::fmt;
use std::sync::OnceLock;

use fancy_regex::Regex;

use super::*;
use crate::net_class::DEFAULT_CLASS;

/// A net class of the project. An omitted length comes from the next class
/// that matches the net, and in the end from `Default`, as in KiCad.
#[derive(Debug, Clone, Default)]
pub struct NetClass {
    pub name: String,
    pub clearance: Option<f64>,
    pub track_width: Option<f64>,
    pub via_diameter: Option<f64>,
    pub via_drill: Option<f64>,
    /// The lower number wins.
    pub priority: i64,
}

#[derive(Clone)]
pub struct NetPattern {
    pub class_name: String,
    pub pattern: String,
    /// The pattern as a regular expression, compiled on first use. `None`
    /// when it is not one. Compiling costs far more than matching.
    regex: OnceLock<Option<Regex>>,
}

impl NetPattern {
    pub fn new(class_name: impl Into<String>, pattern: impl Into<String>) -> Self {
        Self {
            class_name: class_name.into(),
            pattern: pattern.into(),
            regex: OnceLock::new(),
        }
    }

    /// KiCad tries a net-class pattern as a wildcard (`/USB_*`) and as a
    /// regular expression over the whole name (`/AUX([34]|1[0-2])`); either
    /// match counts.
    pub fn matches(&self, net: &str) -> bool {
        glob_match(&self.pattern, net)
            || self
                .regex
                .get_or_init(|| Regex::new(&format!("^(?:{})$", self.pattern)).ok())
                .as_ref()
                .is_some_and(|regex| regex.is_match(net).unwrap_or(false))
    }
}

/// The two names only: the geometry cache is keyed by this text, so it must
/// not depend on whether the pattern was used yet.
impl fmt::Debug for NetPattern {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("NetPattern")
            .field("class_name", &self.class_name)
            .field("pattern", &self.pattern)
            .finish()
    }
}

#[derive(Debug, Clone, Default)]
pub struct ClearanceRules {
    pub min_clearance: f64,
    pub min_hole_clearance: f64,
    pub min_copper_edge_clearance: f64,
    pub min_hole_to_hole: f64,
    pub min_track_width: f64,
    pub min_via_diameter: f64,
    pub min_via_drill: f64,
    pub min_via_annular_width: f64,
    /// From a text or a line of the silkscreen to others, and to an opening of
    /// the solder mask.
    pub min_silk_clearance: f64,
    /// So many bridges have to tie a pad to its pour. Zero does not count them.
    pub min_bridges: usize,
    /// How wide the connection of two pieces of copper has to be. Zero does
    /// not measure it.
    pub min_connection: f64,
    /// Whether a plated hole of a part breaks a rule in the courtyard of
    /// another one, and a hole without copper.
    pub no_plated_hole_in_yard: bool,
    pub no_plain_hole_in_yard: bool,
    pub classes: Vec<NetClass>,
    pub patterns: Vec<NetPattern>,
    /// Net name to class, set on single nets rather than by a pattern.
    pub assignments: Vec<(String, String)>,
    /// They win over all of the above.
    pub custom: CustomRules,
}

impl NetClass {
    pub fn length(&self, field: &str) -> Option<f64> {
        match field {
            "clearance" => self.clearance,
            "track_width" => self.track_width,
            "via_diameter" => self.via_diameter,
            "via_drill" => self.via_drill,
            _ => None,
        }
    }

    pub fn set_length(&mut self, field: &str, mm: f64) {
        let slot = match field {
            "clearance" => &mut self.clearance,
            "track_width" => &mut self.track_width,
            "via_diameter" => &mut self.via_diameter,
            "via_drill" => &mut self.via_drill,
            _ => return,
        };
        *slot = Some(mm);
    }
}

/// What the net classes say about one net.
#[derive(Debug, Clone, PartialEq)]
pub struct NetRule {
    /// Matching classes, the winning one first, `Default` last.
    pub classes: Vec<String>,
    pub clearance: f64,
    pub track_width: Option<f64>,
    pub via_diameter: Option<f64>,
    pub via_drill: Option<f64>,
}

impl ClearanceRules {
    /// Whether a shape is a hole that the courtyards of other parts keep out.
    pub fn is_kept_out_of_yards(&self, shape: &Shape) -> bool {
        let is_hole = shape.source == Source::Hole && shape.reference.is_some();
        is_hole
            && match shape.pad_form {
                Some(PadForm::Through) => self.no_plated_hole_in_yard,
                Some(PadForm::NonPlated) => self.no_plain_hole_in_yard,
                _ => false,
            }
    }

    pub fn for_net(&self, net: Option<&str>) -> f64 {
        self.net_rule(net).clearance
    }

    /// Every matching class in order of priority, each filling the lengths
    /// the ones before it left out. No clearance is below the board minimum.
    pub fn net_rule(&self, net: Option<&str>) -> NetRule {
        let mut classes: Vec<&NetClass> = Vec::new();
        if let Some(net) = net {
            let assigned = self
                .assignments
                .iter()
                .filter(|(name, _)| name == net)
                .map(|(_, class)| class);
            let by_pattern = self
                .patterns
                .iter()
                .filter(|pattern| pattern.matches(net))
                .map(|pattern| &pattern.class_name);
            for name in assigned.chain(by_pattern) {
                let class = self.classes.iter().find(|class| class.name == *name);
                if let Some(class) = class {
                    if class.name != DEFAULT_CLASS
                        && !classes.iter().any(|have| have.name == class.name)
                    {
                        classes.push(class);
                    }
                }
            }
            classes.sort_by_key(|class| class.priority);
        }
        classes.extend(
            self.classes
                .iter()
                .find(|class| class.name == DEFAULT_CLASS),
        );
        let first =
            |length: fn(&NetClass) -> Option<f64>| classes.iter().find_map(|class| length(class));
        NetRule {
            clearance: first(|class| class.clearance)
                .unwrap_or(self.min_clearance)
                .max(self.min_clearance),
            track_width: first(|class| class.track_width),
            via_diameter: first(|class| class.via_diameter),
            via_drill: first(|class| class.via_drill),
            classes: classes.iter().map(|class| class.name.clone()).collect(),
        }
    }
}

pub fn apply_clearance(board: &mut BoardGeometry, rules: &ClearanceRules) {
    board.windows = WindowCache::default();
    let mut by_net: HashMap<Option<String>, f64> = HashMap::new();
    for shape in &mut board.shapes {
        let distance = match (&shape.clearance_class, shape.own_clearance_mm) {
            (ClearanceClass::Copper { .. }, Some(own)) => own.max(rules.min_clearance),
            (ClearanceClass::Copper { net }, None) => *by_net
                .entry(net.clone())
                .or_insert_with(|| rules.for_net(net.as_deref())),
            (ClearanceClass::Hole, own) => {
                let gap = rules.min_hole_clearance.max(own.unwrap_or(0.0));
                if is_milled(shape) {
                    gap.max(rules.min_copper_edge_clearance)
                } else {
                    gap
                }
            }
            (ClearanceClass::Edge, _) => rules.min_copper_edge_clearance,
            (ClearanceClass::Keepout(_) | ClearanceClass::None, _) => 0.0,
        };
        shape.clearance_mm = distance;
        if distance.abs() < EPS && !shape.inset {
            shape.clearance_mm = 0.0;
            shape.inward = false;
            shape.clearance = shape.occupied.clone();
            continue;
        }
        if shape.inset {
            shape.inward = true;
            shape.clearance = offset_outline(&shape.occupied, -distance);
        } else {
            shape.inward = false;
            shape.clearance = offset_outline(&shape.occupied, distance);
        }
    }
}

/// Whether a hole is a slot without plating. For KiCad its rim is an edge of
/// the board.
pub(super) fn is_milled(hole: &Shape) -> bool {
    let sides = hole.drill_length_mm.zip(hole.width);
    hole.pad_form == Some(PadForm::NonPlated)
        && sides.is_some_and(|(long, narrow)| long > narrow + EPS)
}

pub(super) fn glob_match(pattern: &str, text: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let text: Vec<char> = text.chars().collect();
    glob_at(&pattern, &text)
}

/// The wildcards KiCad matches `netclass_patterns` with: `*` is any run of
/// characters, `?` is exactly one. Characters, not bytes, so a net name outside
/// ASCII counts the same way KiCad counts it.
fn glob_at(pattern: &[char], text: &[char]) -> bool {
    let mut index = 0;
    let mut text_at = 0;
    while index < pattern.len() {
        if pattern[index] == '*' {
            if index + 1 == pattern.len() {
                return true;
            }
            for skip in text_at..=text.len() {
                if glob_at(&pattern[index + 1..], &text[skip..]) {
                    return true;
                }
            }
            return false;
        }
        if text_at >= text.len() {
            return false;
        }
        if pattern[index] != '?' && pattern[index] != text[text_at] {
            return false;
        }
        index += 1;
        text_at += 1;
    }
    text_at == text.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn class(name: &str, priority: i64, clearance: Option<f64>, width: Option<f64>) -> NetClass {
        NetClass {
            name: name.into(),
            clearance,
            track_width: width,
            priority,
            ..NetClass::default()
        }
    }

    fn rules() -> ClearanceRules {
        ClearanceRules {
            min_clearance: 0.1,
            classes: vec![
                class("Default", i64::from(i32::MAX), Some(0.2), Some(0.25)),
                class("GPIO", 1, Some(0.05), None),
                class("Power", 0, None, Some(1.0)),
            ],
            patterns: vec![
                NetPattern::new("GPIO", "/AUX([34]|1[0-2])"),
                NetPattern::new("GPIO", ".*GPIO.*"),
            ],
            assignments: vec![("/AUX4".into(), "Power".into())],
            ..ClearanceRules::default()
        }
    }

    #[test]
    fn a_pattern_can_be_a_regular_expression_over_the_whole_name() {
        let rules = rules();
        for net in ["/AUX3", "/AUX12", "/GPIO26"] {
            assert_eq!(
                rules.net_rule(Some(net)).classes,
                ["GPIO", "Default"],
                "{net}"
            );
        }
        assert_eq!(rules.net_rule(Some("/AUX33")).classes, ["Default"]);
        assert_eq!(rules.net_rule(None).clearance, 0.2);
    }

    #[test]
    fn classes_fill_in_for_each_other_and_the_board_minimum_holds() {
        let rule = rules().net_rule(Some("/AUX4"));
        assert_eq!(rule.classes, ["Power", "GPIO", "Default"]);
        assert_eq!(rule.track_width, Some(1.0));
        assert_eq!(rule.clearance, 0.1);
    }

    #[test]
    fn a_pattern_prints_the_same_before_and_after_it_was_used() {
        let pattern = NetPattern::new("GPIO", "/AUX([34]|1[0-2])");
        let before = format!("{pattern:?}");
        assert!(pattern.matches("/AUX11") && !pattern.matches("/AUX2"));
        assert_eq!(format!("{pattern:?}"), before);
        assert!(!NetPattern::new("Bad", "/A(").matches("/A"));
    }
}

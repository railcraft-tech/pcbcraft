//! KiCad clearance rules: the board minimums, net classes, and net-name
//! patterns, and how they grow each shape's clearance outline.

use super::*;

#[derive(Debug, Clone)]
pub struct NetClass {
    pub name: String,
    pub clearance: f64,
    pub priority: i64,
}

#[derive(Debug, Clone)]
pub struct NetPattern {
    pub class_name: String,
    pub pattern: String,
}

#[derive(Debug, Clone)]
pub struct ClearanceRules {
    pub min_clearance: f64,
    pub min_hole_clearance: f64,
    pub min_copper_edge_clearance: f64,
    pub classes: Vec<NetClass>,
    pub patterns: Vec<NetPattern>,
}

impl ClearanceRules {
    pub fn for_net(&self, net: Option<&str>) -> f64 {
        let Some(net) = net else {
            return self.fallback();
        };
        let mut best: Option<&NetClass> = None;
        for pattern in &self.patterns {
            if !glob_match(&pattern.pattern, net) {
                continue;
            }
            let Some(class) = self
                .classes
                .iter()
                .find(|class| class.name == pattern.class_name)
            else {
                continue;
            };
            let replace = best
                .map(|current| class.priority < current.priority)
                .unwrap_or(true);
            if replace {
                best = Some(class);
            }
        }
        best.map(|class| class.clearance)
            .unwrap_or_else(|| self.fallback())
    }

    fn fallback(&self) -> f64 {
        self.classes
            .iter()
            .find(|class| class.name == "Default")
            .map(|class| class.clearance)
            .unwrap_or(self.min_clearance)
    }
}

pub fn apply_clearance(board: &mut BoardGeometry, rules: &ClearanceRules) {
    board.windows = WindowCache::default();
    for shape in &mut board.shapes {
        let distance = match &shape.clearance_class {
            ClearanceClass::Copper { net } => rules.for_net(net.as_deref()),
            ClearanceClass::Hole => rules.min_hole_clearance,
            ClearanceClass::Edge => rules.min_copper_edge_clearance,
            ClearanceClass::None => 0.0,
        };
        shape.clearance_mm = distance;
        if matches!(shape.clearance_class, ClearanceClass::None)
            || (distance.abs() < EPS && !shape.inset)
        {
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

fn glob_match(pattern: &str, text: &str) -> bool {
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

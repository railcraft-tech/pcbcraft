//! The rules that a draft has of its own, in the text of a `.kicad_pro`.

use anyhow::Result;
use pcbcraft_domain::geometry::{Minimum, OwnRules};

use crate::board_setup::json_edit::set_number;
use crate::net_classes::upsert_text;

/// The project with these rules in place of its own.
pub(crate) fn project_with(text: &str, own: &OwnRules) -> Result<String> {
    let mut text = text.to_string();
    for (minimum, mm) in own.minimums() {
        let rules = ["board", "design_settings", "rules"];
        let (key, name) = (key_of(*minimum), minimum.full_name());
        set_number(&mut text, &rules, key, *mm, name, &mut Vec::new())?;
    }
    for class in own.classes() {
        upsert_text(&mut text, class)?;
    }
    Ok(text)
}

/// What KiCad calls a minimum of the board.
pub(crate) fn key_of(minimum: Minimum) -> &'static str {
    match minimum {
        Minimum::Clearance => "min_clearance",
        Minimum::TrackWidth => "min_track_width",
        Minimum::ViaDiameter => "min_via_diameter",
        Minimum::ViaDrill => "min_through_hole_diameter",
        Minimum::AnnularWidth => "min_via_annular_width",
        Minimum::HoleClearance => "min_hole_clearance",
        Minimum::HoleToHole => "min_hole_to_hole",
        Minimum::EdgeClearance => "min_copper_edge_clearance",
        Minimum::Connection => "min_connection",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::read_clearance_rules;

    /// The copy that KiCad checks has the rules that the draft was checked with.
    #[test]
    fn kicad_reads_the_rules_that_the_draft_has() {
        let project = r#"{
  "board": {"design_settings": {"rules": {
    "min_clearance": 0.1, "min_track_width": 0.1, "min_hole_clearance": 0.1
  }}},
  "net_settings": {"classes": [
    {"clearance": 0.2, "name": "Default", "priority": 2147483647, "track_width": 0.25,
     "via_diameter": 0.6, "via_drill": 0.3},
    {"name": "Power", "priority": 0, "track_width": 0.5}
  ]}
}"#;
        let mut own = OwnRules::default();
        for (step, minimum) in Minimum::ALL.into_iter().enumerate() {
            let mm = 0.11 + step as f64 * 0.01;
            own.set(minimum.full_name(), mm).unwrap();
        }
        own.set_in_class("Default", "via_diameter", 0.45).unwrap();
        own.set_in_class("Power", "clearance", 0.3).unwrap();
        let before = read_clearance_rules(project).unwrap();
        let after = read_clearance_rules(&project_with(project, &own).unwrap()).unwrap();
        // The texts name every value, also those that are left alone.
        assert_eq!(
            format!("{after:?}"),
            format!("{:?}", own.over(&before).unwrap())
        );
        assert_ne!(format!("{after:?}"), format!("{before:?}"));
    }
}

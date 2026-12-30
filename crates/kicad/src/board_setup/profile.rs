//! Profile policy: which project, board and custom-rule values a fab profile raises.

use anyhow::{bail, Result};
use pcbcraft_domain::fab::Limits;

use super::json_edit::{
    bump, class_object, end_of_value, find_value, object_exists, object_number_token,
    object_string, raise_inside, raise_number, skip_ws,
};
use super::sexp_edit::{insert_after_sexp, raise_sexp, sexp_token_exists, split_forms, Piece};
use super::{format_mm, Change};

// KiCad's `Pad_Type` values are "Through-hole", "SMD", "Edge connector" and
// "NPTH, mechanical". An unknown value is not an error: the rule silently
// matches nothing, so the probe checks the NPTH condition on a real pad.
const PTH_PAD: &str = "A.Type == 'Pad' && A.Pad_Type == 'Through-hole'";
pub(super) const NPTH_PAD: &str = "A.Type == 'Pad' && A.Pad_Type == 'NPTH, mechanical'";

const SILK: &str = "A.Layer == 'F.SilkS' || A.Layer == 'B.SilkS'";
// A condition for A only would also hold print above copper that the solder
// mask covers, such as a filled area, and print goes there on every board.
const SILK_BESIDE_SILK_OR_MASK_OPENING: &str = "(A.Layer == 'F.SilkS' && (B.Layer == 'F.SilkS' || B.existsOnLayer('F.Mask'))) || (A.Layer == 'B.SilkS' && (B.Layer == 'B.SilkS' || B.existsOnLayer('B.Mask')))";

pub(super) fn edit_project(text: &str, limits: &Limits) -> Result<(String, Vec<Change>)> {
    let mut text = text.to_string();
    let mut changes = Vec::new();
    let rules = ["board", "design_settings", "rules"];
    raise_number(
        &mut text,
        &rules,
        "min_clearance",
        limits.track_space_mm,
        "board.design_settings.rules.min_clearance",
        &mut changes,
    )?;
    raise_number(
        &mut text,
        &rules,
        "min_track_width",
        limits.track_width_mm,
        "board.design_settings.rules.min_track_width",
        &mut changes,
    )?;
    raise_number(
        &mut text,
        &rules,
        "min_connection",
        limits.track_width_mm,
        "board.design_settings.rules.min_connection",
        &mut changes,
    )?;
    if let Some(drill) = limits.min_drill_mm() {
        raise_number(
            &mut text,
            &rules,
            "min_through_hole_diameter",
            drill,
            "board.design_settings.rules.min_through_hole_diameter",
            &mut changes,
        )?;
    }
    if let Some(spacing) = limits.min_hole_spacing_mm() {
        raise_number(
            &mut text,
            &rules,
            "min_hole_to_hole",
            spacing,
            "board.design_settings.rules.min_hole_to_hole",
            &mut changes,
        )?;
    }
    if let Some(copper) = limits.min_hole_copper_mm() {
        raise_number(
            &mut text,
            &rules,
            "min_hole_clearance",
            copper,
            "board.design_settings.rules.min_hole_clearance",
            &mut changes,
        )?;
    }
    if let Some(edge) = limits.copper_to_edge_mm {
        raise_number(
            &mut text,
            &rules,
            "min_copper_edge_clearance",
            edge,
            "board.design_settings.rules.min_copper_edge_clearance",
            &mut changes,
        )?;
    }
    if let Some(ring) = limits.via_annular_mm() {
        raise_number(
            &mut text,
            &rules,
            "min_via_annular_width",
            ring,
            "board.design_settings.rules.min_via_annular_width",
            &mut changes,
        )?;
    }
    if let Some(via) = limits.via_diameter_mm() {
        raise_number(
            &mut text,
            &rules,
            "min_via_diameter",
            via,
            "board.design_settings.rules.min_via_diameter",
            &mut changes,
        )?;
    }
    if let Some(mask) = limits.mask_to_copper_mm {
        raise_number(
            &mut text,
            &rules,
            "solder_mask_to_copper_clearance",
            mask,
            "board.design_settings.rules.solder_mask_to_copper_clearance",
            &mut changes,
        )?;
    }
    if let Some(silk) = limits.silk_to_pad_mm {
        raise_number(
            &mut text,
            &rules,
            "min_silk_clearance",
            silk,
            "board.design_settings.rules.min_silk_clearance",
            &mut changes,
        )?;
    }

    let zones = ["board", "design_settings", "defaults", "zones"];
    if object_exists(&text, &zones) {
        raise_number(
            &mut text,
            &zones,
            "min_clearance",
            limits.track_space_mm,
            "board.design_settings.defaults.zones.min_clearance",
            &mut changes,
        )?;
        raise_number(
            &mut text,
            &zones,
            "min_thickness",
            limits.track_width_mm,
            "board.design_settings.defaults.zones.min_thickness",
            &mut changes,
        )?;
    }
    let defaults = ["board", "design_settings", "defaults"];
    if let Some(stroke) = limits.silk_stroke_mm {
        raise_number(
            &mut text,
            &defaults,
            "silk_line_width",
            stroke,
            "board.design_settings.defaults.silk_line_width",
            &mut changes,
        )?;
        raise_number(
            &mut text,
            &defaults,
            "silk_text_thickness",
            stroke,
            "board.design_settings.defaults.silk_text_thickness",
            &mut changes,
        )?;
    }
    if let Some(height) = limits.silk_height_mm {
        raise_number(
            &mut text,
            &defaults,
            "silk_text_size_h",
            height,
            "board.design_settings.defaults.silk_text_size_h",
            &mut changes,
        )?;
        raise_number(
            &mut text,
            &defaults,
            "silk_text_size_v",
            height,
            "board.design_settings.defaults.silk_text_size_v",
            &mut changes,
        )?;
    }

    let severities = ["board", "design_settings", "rule_severities"];
    bump(&mut text, &severities, "clearance", "error", &mut changes)?;
    bump(&mut text, &severities, "track_width", "error", &mut changes)?;
    bump(
        &mut text,
        &severities,
        "connection_width",
        "error",
        &mut changes,
    )?;
    if limits.via_annular_mm().is_some() || limits.annular_fail_mm.is_some() {
        bump(
            &mut text,
            &severities,
            "annular_width",
            "error",
            &mut changes,
        )?;
    }
    if limits.min_drill_mm().is_some() {
        bump(
            &mut text,
            &severities,
            "drill_out_of_range",
            "error",
            &mut changes,
        )?;
    }
    if limits.min_hole_copper_mm().is_some() {
        bump(
            &mut text,
            &severities,
            "hole_clearance",
            "error",
            &mut changes,
        )?;
    }
    if limits.min_hole_spacing_mm().is_some() {
        bump(
            &mut text,
            &severities,
            "hole_to_hole",
            "error",
            &mut changes,
        )?;
    }
    if limits.copper_to_edge_mm.is_some() {
        bump(
            &mut text,
            &severities,
            "copper_edge_clearance",
            "error",
            &mut changes,
        )?;
    }
    if limits.mask_bridge_mm.is_some() {
        bump(
            &mut text,
            &severities,
            "solder_mask_bridge",
            "error",
            &mut changes,
        )?;
    }
    if limits.silk_height_mm.is_some() {
        bump(
            &mut text,
            &severities,
            "text_height",
            "warning",
            &mut changes,
        )?;
    }
    if limits.silk_stroke_mm.is_some() {
        bump(
            &mut text,
            &severities,
            "text_thickness",
            "warning",
            &mut changes,
        )?;
    }
    if limits.silk_to_pad_mm.is_some() {
        bump(
            &mut text,
            &severities,
            "silk_over_copper",
            "warning",
            &mut changes,
        )?;
        bump(
            &mut text,
            &severities,
            "silk_edge_clearance",
            "warning",
            &mut changes,
        )?;
        bump(
            &mut text,
            &severities,
            "silk_overlap",
            "warning",
            &mut changes,
        )?;
    }

    raise_classes(&mut text, limits, &mut changes)?;
    Ok((text, changes))
}

pub(super) fn edit_board(text: &str, limits: &Limits) -> Result<(String, Vec<Change>)> {
    let mut text = text.to_string();
    let mut changes = Vec::new();
    // `pad_to_mask_clearance` is the mask expansion around pads, not the
    // mask-to-copper clearance. Raising it widens every opening and makes mask
    // slivers between fine-pitch pads more likely, so it is left as designed.
    if let Some(bridge) = limits.mask_bridge_mm {
        if sexp_token_exists(&text, "solder_mask_min_width") {
            raise_sexp(
                &mut text,
                "solder_mask_min_width",
                bridge,
                "solder_mask_min_width",
                &mut changes,
            )?;
        } else {
            insert_after_sexp(
                &mut text,
                "pad_to_mask_clearance",
                &format!("(solder_mask_min_width {})", format_mm(bridge)),
            )?;
            changes.push(Change {
                label: "solder_mask_min_width".into(),
                from: "0".into(),
                to: format_mm(bridge),
            });
        }
    }
    Ok((text, changes))
}

/// The rules file with the rules of the profile. It stays empty when it was
/// and the profile has none.
pub(super) fn edit_rules(text: &str, limits: &Limits) -> (String, bool) {
    let block = design_rules(limits);
    if text.is_empty() && block.is_empty() {
        return (String::new(), false);
    }
    let pieces = split_forms(text);
    let mut kept = String::new();
    let mut dropped_gap = false;
    for piece in &pieces {
        match piece {
            Piece::Gap(gap) => {
                if dropped_gap {
                    if gap.contains('#') {
                        kept.push_str(gap);
                    }
                    dropped_gap = false;
                } else {
                    kept.push_str(gap);
                }
            }
            Piece::Form { text, rule } => {
                if rule
                    .as_ref()
                    .is_some_and(|name| name.starts_with("pcbcraft "))
                {
                    dropped_gap = true;
                    continue;
                }
                kept.push_str(text);
            }
        }
    }
    if !kept.contains("(version") {
        kept = format!("(version 1)\n{kept}");
    }
    if !kept.ends_with('\n') {
        kept.push('\n');
    }
    kept.push_str(&block);
    let changed = kept != text;
    (kept, changed)
}

pub(super) fn design_rules(limits: &Limits) -> String {
    let mut out = String::new();
    let name = &limits.name;
    if let Some(ring) = limits.annular_fail_mm {
        out.push_str(&rule(
            name,
            "pth annular",
            None,
            &format!("annular_width (min {}mm)", format_mm(ring)),
            Some(PTH_PAD),
        ));
    }
    if let Some(drill) = limits.npth_drill_fail_mm {
        if limits
            .min_drill_mm()
            .is_none_or(|global| drill > global + 1e-9)
        {
            out.push_str(&rule(
                name,
                "npth hole",
                None,
                &format!("hole_size (min {}mm)", format_mm(drill)),
                Some(NPTH_PAD),
            ));
        }
    }
    if let Some(ring) = limits.npth_annular_warn_mm {
        out.push_str(&rule(
            name,
            "npth annular",
            Some("warning"),
            &format!("annular_width (min {}mm)", format_mm(ring)),
            Some(NPTH_PAD),
        ));
    }
    if let (Some(pth), Some(global)) = (limits.pth_hole_spacing_mm, limits.min_hole_spacing_mm()) {
        if pth > global + 1e-9 {
            out.push_str(&rule(
                name,
                "pth hole spacing",
                None,
                &format!("hole_to_hole (min {}mm)", format_mm(pth)),
                Some("A.Type == 'Pad' && B.Type == 'Pad' && A.Pad_Type == 'Through-hole' && B.Pad_Type == 'Through-hole'"),
            ));
        }
    }
    if let (Some(outer), Some(global)) = (
        limits.pth_hole_copper_outer_fail_mm,
        limits.min_hole_copper_mm(),
    ) {
        if outer > global + 1e-9 {
            out.push_str(&rule(
                name,
                "pth hole to outer copper",
                None,
                &format!("hole_clearance (min {}mm)", format_mm(outer)),
                Some("A.Pad_Type == 'Through-hole' && (B.Layer == 'F.Cu' || B.Layer == 'B.Cu')"),
            ));
        }
    }
    if let Some(inner) = limits.pth_hole_copper_inner_mm {
        let outer = limits.pth_hole_copper_outer_fail_mm.unwrap_or(inner);
        let global = limits.min_hole_copper_mm().unwrap_or(0.0);
        if (inner - outer).abs() > 1e-9 && inner > global + 1e-9 {
            out.push_str(&rule(
                name,
                "pth hole to inner copper",
                None,
                &format!("hole_clearance (min {}mm)", format_mm(inner)),
                Some("A.Pad_Type == 'Through-hole' && B.Layer != 'F.Cu' && B.Layer != 'B.Cu'"),
            ));
        }
    }
    if let Some(gap) = limits.smd_pad_spacing_mm {
        if gap > limits.track_space_mm + 1e-9 {
            out.push_str(&rule(
                name,
                "smd pad spacing",
                None,
                &format!("clearance (min {}mm)", format_mm(gap)),
                Some("A.Type == 'Pad' && B.Type == 'Pad' && A.Pad_Type == 'SMD' && B.Pad_Type == 'SMD'"),
            ));
        }
    }
    if let Some(gap) = limits.smd_pad_to_track_mm {
        if gap > limits.track_space_mm + 1e-9 {
            out.push_str(&rule(
                name,
                "smd pad to track",
                None,
                &format!("clearance (min {}mm)", format_mm(gap)),
                Some("(A.Pad_Type == 'SMD' && B.Type == 'Track') || (B.Pad_Type == 'SMD' && A.Type == 'Track')"),
            ));
        }
    }
    if let Some(height) = limits.silk_height_mm {
        out.push_str(&rule(
            name,
            "silk height",
            Some("warning"),
            &format!("text_height (min {}mm)", format_mm(height)),
            Some(SILK),
        ));
    }
    if let Some(stroke) = limits.silk_stroke_mm {
        // `line_width` is not a constraint in KiCad 10.0.6. Emitting it makes
        // KiCad discard the whole rules file, so text thickness covers the stroke.
        out.push_str(&rule(
            name,
            "silk thickness",
            Some("warning"),
            &format!("text_thickness (min {}mm)", format_mm(stroke)),
            Some(SILK),
        ));
    }
    if let Some(gap) = limits.silk_to_pad_mm {
        out.push_str(&rule(
            name,
            "silk clearance",
            Some("warning"),
            &format!("silk_clearance (min {}mm)", format_mm(gap)),
            Some(SILK_BESIDE_SILK_OR_MASK_OPENING),
        ));
    }
    out
}

fn rule(
    profile: &str,
    title: &str,
    severity: Option<&str>,
    constraint: &str,
    condition: Option<&str>,
) -> String {
    let mut out = format!("(rule \"pcbcraft {profile} {title}\"\n");
    if let Some(severity) = severity {
        out.push_str(&format!("  (severity {severity})\n"));
    }
    out.push_str(&format!("  (constraint {constraint})\n"));
    if let Some(condition) = condition {
        out.push_str(&format!("  (condition \"{condition}\")\n"));
    }
    out.push_str(")\n");
    out
}

fn raise_classes(text: &mut String, limits: &Limits, changes: &mut Vec<Change>) -> Result<()> {
    let array = match find_value(text, &["net_settings", "classes"]) {
        Ok(span) => span,
        Err(_) => return Ok(()),
    };
    let mut names = Vec::new();
    let mut index = array.0 + 1;
    while index < array.1 {
        index = skip_ws(text, index);
        if text.as_bytes().get(index) == Some(&b',') {
            index += 1;
            continue;
        }
        if index >= array.1 || text.as_bytes().get(index) == Some(&b']') {
            break;
        }
        if text.as_bytes().get(index) != Some(&b'{') {
            bail!("net class is not an object");
        }
        let end = end_of_value(text, index)?;
        let body = &text[index..end];
        if let Some(name) = object_string(body, "name") {
            names.push(name);
        }
        index = end;
    }
    for name in names {
        let label = |field: &str| format!("net_settings.classes[{name}].{field}");
        raise_number_if_present(
            text,
            &["net_settings", "classes"],
            &name,
            "clearance",
            limits.track_space_mm,
            &label("clearance"),
            changes,
        )?;
        raise_number_if_present(
            text,
            &["net_settings", "classes"],
            &name,
            "track_width",
            limits.track_width_mm,
            &label("track_width"),
            changes,
        )?;
        if let Some(drill) = limits.via_drill_fail_mm {
            raise_number_if_present(
                text,
                &["net_settings", "classes"],
                &name,
                "via_drill",
                drill,
                &label("via_drill"),
                changes,
            )?;
        }
        if let Some(via) = limits.via_diameter_mm() {
            raise_number_if_present(
                text,
                &["net_settings", "classes"],
                &name,
                "via_diameter",
                via,
                &label("via_diameter"),
                changes,
            )?;
        }
        raise_number_if_present(
            text,
            &["net_settings", "classes"],
            &name,
            "diff_pair_width",
            limits.track_width_mm,
            &label("diff_pair_width"),
            changes,
        )?;
        raise_number_if_present(
            text,
            &["net_settings", "classes"],
            &name,
            "diff_pair_gap",
            limits.track_space_mm,
            &label("diff_pair_gap"),
            changes,
        )?;
    }
    Ok(())
}

fn raise_number_if_present(
    text: &mut String,
    array_path: &[&str],
    class_name: &str,
    key: &str,
    floor: f64,
    label: &str,
    changes: &mut Vec<Change>,
) -> Result<()> {
    let Some(span) = class_object(text, array_path, class_name)? else {
        return Ok(());
    };
    let body = &text[span.0..span.1];
    if object_number_token(body, key).is_none() {
        return Ok(());
    }
    raise_inside(text, span, key, floor, label, changes, false)
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::{sample_board, sample_pro, two_layer};
    use super::*;

    #[test]
    fn floors_only_rise_and_a_second_pass_is_identical() {
        let limits = two_layer();
        let (once, changes) = edit_project(&sample_pro(), &limits).unwrap();
        assert!(changes
            .iter()
            .any(|change| change.label.ends_with("min_track_width") && change.to == "0.1"));
        assert!(changes
            .iter()
            .all(|change| change.label != "board.design_settings.rules.min_clearance"));
        assert!(once.contains("\"hole_to_hole\": \"error\""));
        assert!(once.contains("\"track_width\": \"error\""));
        assert!(once.contains("\"text_height\": \"warning\""));
        let (twice, again) = edit_project(&once, &limits).unwrap();
        assert!(again.is_empty(), "{again:?}");
        assert_eq!(once, twice);
        assert!(once.contains("\"Power\""));
        assert!(once.contains("\"track_width\": 0.5"));
    }

    #[test]
    fn user_rules_stay_and_old_pcbcraft_rules_are_replaced() {
        let original = "(version 1)\n\n(rule \"U4 pady\"\n  (constraint clearance (min 0.12mm))\n  (condition \"A.Type == 'Pad'\"))\n\n(rule \"pcbcraft old spacing\"\n  (constraint clearance (min 0.01mm)))\n";
        let limits = two_layer();
        let (once, _) = edit_rules(original, &limits);
        assert!(once.contains("(rule \"U4 pady\""));
        assert!(once.contains("0.12mm"));
        assert!(!once.contains("pcbcraft old"));
        assert!(once.contains("pcbcraft jlcpcb"));
        let (twice, changed) = edit_rules(&once, &limits);
        assert!(!changed);
        assert_eq!(once, twice);
    }

    #[test]
    fn every_pad_type_in_the_rules_is_a_value_kicad_knows() {
        let rules = design_rules(&two_layer());
        let known = ["Through-hole", "SMD", "Edge connector", "NPTH, mechanical"];
        let mut seen = Vec::new();
        for piece in rules.split("Pad_Type == '").skip(1) {
            let value = &piece[..piece.find('\'').unwrap()];
            assert!(
                known.contains(&value),
                "unknown pad type {value:?} in\n{rules}"
            );
            seen.push(value);
        }
        assert!(seen.contains(&"NPTH, mechanical"), "{rules}");
        assert!(
            rules.contains(&format!("(condition \"{NPTH_PAD}\")")),
            "{rules}"
        );
    }

    #[test]
    fn silk_keeps_away_from_silk_and_from_openings_of_the_mask_only() {
        let rules = design_rules(&two_layer());
        let rule = rules.split("silk clearance").nth(1).unwrap();
        assert!(rule.contains("B.existsOnLayer('F.Mask')"), "{rule}");
        assert!(rule.contains("B.existsOnLayer('B.Mask')"), "{rule}");
        assert!(rule.contains("B.Layer == 'F.SilkS'"), "{rule}");
        assert!(rule.contains("B.Layer == 'B.SilkS'"), "{rule}");
    }

    #[test]
    fn the_board_keeps_its_mask_expansion() {
        let limits = two_layer();
        assert!(limits.mask_to_copper_mm.is_some());
        let (text, changes) = edit_board(sample_board(), &limits).unwrap();
        assert!(text.contains("(pad_to_mask_clearance 0)"), "{text}");
        assert!(
            changes
                .iter()
                .all(|change| change.label != "pad_to_mask_clearance"),
            "{changes:?}"
        );
    }
}

//! Read the custom rules of a board, the text of its `.kicad_dru` file. A rule
//! that is not understood is kept with the reason, so that an answer can name
//! it. What KiCad 10 takes for a mistake was tried with its DRC: one length
//! without a unit makes it leave out the whole file.

use pcbcraft_domain::geometry::{
    millimetres, parse_condition, Bans, CustomRule, Expr, Layers, Lengths, Limit, Quantity,
};

use crate::net::{atom_at, children, head, parse_sexp, SExpr};

/// The constraints that KiCad has and pcbcraft does not measure.
const NOT_MEASURED: [&str; 26] = [
    "assertion",
    "bridged_mask",
    "connection_width",
    "courtyard_clearance",
    "creepage",
    "diff_pair_gap",
    "diff_pair_uncoupled",
    "length",
    "min_resolved_spokes",
    "physical_clearance",
    "physical_hole_clearance",
    "silk_clearance",
    "skew",
    "solder_mask_expansion",
    "solder_mask_sliver",
    "solder_paste_abs_margin",
    "solder_paste_rel_margin",
    "text_height",
    "text_thickness",
    "thermal_relief_gap",
    "thermal_spoke_width",
    "track_angle",
    "track_segment_length",
    "via_count",
    "via_dangling",
    "zone_connection",
];

/// The rules in the order of the file, one for each constraint.
pub fn read_custom_rules(text: &str) -> Vec<CustomRule> {
    // A line that starts with # is a comment.
    let lines = text
        .lines()
        .filter(|line| !line.trim_start().starts_with('#'));
    let text = lines.collect::<Vec<_>>().join("\n");
    match parse_sexp(&format!("({text}\n)")) {
        Ok(file) => children(&file).iter().flat_map(read_entry).collect(),
        Err(error) => vec![broken(
            "(the whole file)",
            format!("it cannot be read: {error}"),
        )],
    }
}

fn read_entry(entry: &SExpr) -> Vec<CustomRule> {
    match head(entry) {
        Some("version") => Vec::new(),
        Some("rule") => read_rule(entry),
        other => {
            let what = other.unwrap_or("text outside of the rules");
            vec![broken(what, whole_file(&format!("'{what}' is no rule")))]
        }
    }
}

/// A rule that may be about anything.
fn broken(name: &str, problem: String) -> CustomRule {
    CustomRule {
        name: name.to_string(),
        limit: Limit::Other("unknown".into()),
        layers: Layers::All,
        is_ignored: false,
        condition: Expr::Fixed(true),
        problem: Some(problem),
    }
}

/// KiCad does not read a file with a mistake of this kind at all.
fn whole_file(mistake: &str) -> String {
    format!("{mistake}, and KiCad leaves out all custom rules for that")
}

fn read_rule(entry: &SExpr) -> Vec<CustomRule> {
    let mut rule = broken(atom_at(entry, 1).unwrap_or("(no name)"), String::new());
    rule.problem = None;
    let mut limits = Vec::new();
    for clause in children(entry).iter().skip(2) {
        let word = atom_at(clause, 1).unwrap_or_default();
        let read = match head(clause) {
            Some("constraint") => {
                let (limit, mistake) = read_limit(clause);
                limits.push(limit);
                mistake.map_or(Ok(()), Err)
            }
            Some("condition") => parse_condition(word)
                .map(|condition| rule.condition = condition)
                .map_err(|why| format!("the condition is not complete ({why})")),
            Some("layer") => Layers::parse(word)
                .map(|layers| rule.layers = layers)
                .ok_or_else(|| format!("there is no layer '{word}'")),
            Some("severity") => {
                rule.is_ignored = word == "ignore";
                Ok(())
            }
            other => Err(format!("'{}' is no part of a rule", other.unwrap_or("?"))),
        };
        if let Err(mistake) = read {
            rule.problem = Some(whole_file(&mistake));
        }
    }
    if limits.is_empty() && rule.problem.is_some() {
        limits.push(Limit::Other("unknown".into()));
    }
    let with_limit = |limit| CustomRule {
        limit,
        ..rule.clone()
    };
    limits.into_iter().map(with_limit).collect()
}

/// With a mistake the limit still says what the rule is about.
fn read_limit(clause: &SExpr) -> (Limit, Option<String>) {
    let name = atom_at(clause, 1).unwrap_or_default();
    let quantity = Quantity::ALL.into_iter().find(|own| own.name() == name);
    let read = match quantity {
        _ if name == "disallow" => read_bans(clause),
        Some(quantity) => read_lengths(clause).map(|lengths| Limit::Length(quantity, lengths)),
        None if NOT_MEASURED.contains(&name) => Ok(Limit::Other(name.to_string())),
        None => Err(format!("pcbcraft does not know the constraint '{name}'")),
    };
    match (read, quantity) {
        (Ok(limit), _) => (limit, None),
        (Err(why), Some(quantity)) => (Limit::Length(quantity, Lengths::default()), Some(why)),
        (Err(why), None) => (Limit::Other(name.to_string()), Some(why)),
    }
}

fn read_bans(clause: &SExpr) -> Result<Limit, String> {
    let mut bans = Bans::default();
    let mut other = None;
    for index in 2..children(clause).len() {
        match atom_at(clause, index).unwrap_or_default() {
            "track" => bans.tracks = true,
            "via" | "through_via" => bans.vias = true,
            "pad" => bans.pads = true,
            "hole" => bans.holes = true,
            // pcbcraft makes no vias of these kinds.
            "micro_via" | "blind_via" | "buried_via" => {}
            word @ ("footprint" | "zone" | "text" | "graphic") => other = Some(word),
            word => return Err(format!("nothing is called '{word}' in disallow")),
        }
    }
    Ok(match other {
        Some(word) if bans == Bans::default() => Limit::Other(format!("disallow {word}")),
        _ => Limit::Disallow(bans),
    })
}

fn read_lengths(clause: &SExpr) -> Result<Lengths, String> {
    let mut lengths = Lengths::default();
    for part in children(clause).iter().skip(2) {
        let place = match head(part) {
            Some("min") => &mut lengths.least,
            Some("opt") => &mut lengths.best,
            Some("max") => &mut lengths.most,
            _ => return Err("a length is not in (min …), (opt …), or (max …)".into()),
        };
        let words = (1..children(part).len()).filter_map(|index| atom_at(part, index));
        *place = Some(read_length(&words.collect::<Vec<_>>().join(" "))?);
    }
    Ok(lengths)
}

/// A length with its unit, or a sum of some.
fn read_length(text: &str) -> Result<f64, String> {
    let mut sum = 0.0;
    let mut rest = text.trim();
    let mut sign = 1.0;
    loop {
        if let Some(positive) = rest.strip_prefix('-') {
            sign = -sign;
            rest = positive.trim_start();
        }
        let end = rest.find(['+', '-']).unwrap_or(rest.len());
        let term = rest[..end].trim();
        let digits = term.find(|c: char| !c.is_ascii_digit() && c != '.');
        let (number, unit) = term.split_at(digits.unwrap_or(term.len()));
        let number: f64 = number
            .parse()
            .map_err(|_| format!("pcbcraft cannot calculate '{text}'"))?;
        let unit = unit.trim();
        if !unit.chars().all(|c| c.is_ascii_alphabetic()) {
            return Err(format!("pcbcraft cannot calculate '{text}'"));
        }
        sum += sign
            * millimetres(number, unit).ok_or_else(|| match unit {
                "" => format!("the length '{text}' has no unit"),
                _ => format!("the length '{text}' has a unit that KiCad does not know"),
            })?;
        if end == rest.len() {
            return Ok(sum);
        }
        sign = if rest[end..].starts_with('-') {
            -1.0
        } else {
            1.0
        };
        rest = rest[end + 1..].trim_start();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn only(text: &str) -> CustomRule {
        let mut rules = read_custom_rules(text);
        assert_eq!(rules.len(), 1, "{rules:?}");
        rules.remove(0)
    }

    fn problem(text: &str) -> String {
        only(text).problem.expect("a problem")
    }

    #[test]
    fn a_rule_is_read_with_its_constraint_layer_and_condition() {
        let rule = only(
            r#"(version 1)
            # (rule "off" (constraint disallow via))
            (rule "wide on the outside"
              (layer outer)
              (severity warning)
              (constraint track_width (min 8mil) (opt 0.3mm) (max "0.5mm + 0.1 mm"))
              (condition "A.hasNetclass('Power')"))"#,
        );
        assert_eq!(rule.name, "wide on the outside");
        assert_eq!(rule.layers, Layers::Outer);
        assert_eq!(rule.problem, None);
        assert!(!rule.is_ignored);
        assert_eq!(rule.condition.shown(), "A.hasNetclass('Power')");
        let Limit::Length(Quantity::TrackWidth, lengths) = rule.limit else {
            panic!("{rule:?}");
        };
        assert!((lengths.least.unwrap() - 0.2032).abs() < 1e-9);
        assert_eq!(lengths.best, Some(0.3));
        assert!((lengths.most.unwrap() - 0.6).abs() < 1e-9);
    }

    #[test]
    fn a_rule_with_several_constraints_is_one_for_each() {
        let rules = read_custom_rules(
            "(version 1) (rule RF (constraint disallow track through_via)
              (constraint clearance (min 1mm - 0.2mm)) (constraint length (max 10mm)))",
        );
        let bans = Bans {
            tracks: true,
            vias: true,
            ..Bans::default()
        };
        assert_eq!(rules[0].limit, Limit::Disallow(bans));
        let Limit::Length(Quantity::Clearance, lengths) = &rules[1].limit else {
            panic!("{rules:?}");
        };
        assert!((lengths.least.unwrap() - 0.8).abs() < 1e-9);
        assert_eq!(rules[2].limit, Limit::Other("length".into()));
        assert!(rules.iter().all(|rule| rule.name == "RF"));
    }

    #[test]
    fn a_mistake_in_a_rule_is_kept_with_the_rule() {
        let rule = |body: &str| problem(&format!("(version 1) (rule x {body})"));
        for (body, why) in [
            ("(constraint clearance (min 0.5))", "'0.5' has no unit"),
            ("(constraint clearance (min 500um))", "a unit that KiCad"),
            ("(constraint clearance (min 2*0.2mm))", "cannot calculate"),
            ("(constraint clearence (min 1mm))", "'clearence'"),
            ("(constraint disallow tracks)", "'tracks'"),
            (
                "(constraint disallow track) (layer Nope)",
                "no layer 'Nope'",
            ),
            ("(constraint disallow track) (when)", "'when' is no part"),
            (
                "(constraint disallow track) (condition \"A.NetName ==\")",
                "the condition",
            ),
        ] {
            let found = rule(body);
            assert!(found.contains(why), "{body}: {found}");
        }
        assert!(problem("(version 1) (rule x").contains("cannot be read"));
        assert!(problem("(version 1) (rul x)").contains("'rul' is no rule"));
    }

    #[test]
    fn the_rules_of_a_real_board_are_all_understood() {
        let rules = read_custom_rules(
            r#"(version 1)
(rule "J1 NPTH"
    (constraint hole_clearance (min 0.19mm))
    (condition "A.intersectsCourtyard('J1') && B.intersectsCourtyard('J1')"))
(rule "npth hole"
  (constraint hole_size (min 0.5mm))
  (condition "A.Type == 'Pad' && A.Pad_Type == 'NPTH'")
)
(rule "pth hole to inner copper"
  (constraint hole_clearance (min 0.3mm))
  (condition "A.Pad_Type == 'Through-hole' && B.Layer != 'F.Cu' && B.Layer != 'B.Cu'")
)
(rule "smd pad to track"
  (constraint clearance (min 0.1mm))
  (condition "(A.Pad_Type == 'SMD' && B.Type == 'Track') || (B.Pad_Type == 'SMD' && A.Type == 'Track')")
)
(rule "silk height"
  (severity warning)
  (constraint text_height (min 1mm))
  (condition "A.Layer == 'F.SilkS' || A.Layer == 'B.SilkS'")
)
(rule "USB: pour"
  (constraint clearance (min 0.4mm))
  (condition "A.NetClass == 'USB' && B.Type == 'Zone'")
)
(rule "6L: In2 is for power"
  (condition "A.Type == 'Track' && A.Layer == 'In2.Cu' && A.NetName != '+3V3' && A.NetName != 'GND'")
  (constraint disallow track))
(rule "6L: no vias for USB"
  (condition "A.Type == 'Via' && (A.NetName == '/USB_DP' || A.NetName == '/USB_DM')")
  (constraint disallow via))
"#,
        );
        assert_eq!(rules.len(), 8);
        for rule in &rules {
            assert_eq!(rule.problem, None, "{}", rule.name);
            assert_eq!(rule.condition.unknown(), None, "{}", rule.name);
        }
    }
}

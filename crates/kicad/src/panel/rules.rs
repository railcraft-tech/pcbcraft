//! The custom rules of a board for the nets and the parts of its panel, which
//! have other names there.

use std::collections::BTreeSet;

use pcbcraft_domain::panel::{Names, BITE_MM, BITE_PITCH_MM};

use crate::draft::mm;
use crate::form::{Edits, Form};
use crate::layout::quoted;

pub(super) struct PanelRules {
    pub text: String,
    /// What a rule asks for and a panel does not have.
    pub left_out: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum Named {
    Net,
    Part,
    /// `U1-3`
    Pad,
    /// Only the board has them.
    Group,
    Other,
}

/// `areas` are the names of the rule areas, which a panel has too.
pub(super) fn panel_rules(
    text: &str,
    names: Names,
    areas: &BTreeSet<String>,
    has_tabs: bool,
) -> PanelRules {
    let mut left_out = Vec::new();
    let is_empty = searched(text).trim().is_empty();
    let text = if is_empty { "(version 1)\n" } else { text };
    let mut out = with_conditions(text, &mut |condition| {
        renamed(condition, names, areas, &mut left_out)
    });
    if has_tabs {
        let between = mm((BITE_PITCH_MM - BITE_MM) * 0.9);
        let tab = "memberOfFootprint('pcbcraft:TAB')";
        out = format!(
            "{}\n\n(rule \"The holes that a tab breaks at\"\n\t(condition \"A.{tab} && B.{tab}\")\n\t(constraint hole_to_hole (min {between}mm))\n)\n",
            out.trim_end()
        );
    }
    left_out.sort();
    left_out.dedup();
    PanelRules {
        text: out,
        left_out,
    }
}

/// The text with nothing in its comments, where a parenthesis may miss the
/// other one. The rest stays where it is.
fn searched(text: &str) -> String {
    let lines = text.split_inclusive('\n');
    let lines = lines.map(|line| match line.trim_start().starts_with('#') {
        true => " ".repeat(line.len() - 1) + "\n",
        false => line.to_string(),
    });
    lines.collect()
}

/// The text with another string in each `(condition "…")`.
fn with_conditions(text: &str, change: &mut impl FnMut(&str) -> String) -> String {
    let searched = searched(text);
    let mut edits = Edits::default();
    let mut at = 0;
    while let Some(rule) = Form::at(&searched, at) {
        at = rule.end;
        for condition in rule.children(&searched) {
            if condition.head(&searched) != "condition" {
                continue;
            }
            let own = condition.string(&searched, 0);
            let span = condition.string_span(&searched, 0);
            if let (Some(own), Some(span)) = (own, span) {
                edits.replace_span(span, quoted(&change(&own)));
            }
        }
    }
    edits.made_in(text)
}

fn renamed(
    condition: &str,
    names: Names,
    areas: &BTreeSet<String>,
    left_out: &mut Vec<String>,
) -> String {
    let mut out = String::with_capacity(condition.len());
    let mut rest = condition;
    while let Some(start) = rest.find('\'') {
        let Some(length) = rest[start + 1..].find('\'') else {
            break;
        };
        let own = &rest[start + 1..start + 1 + length];
        let after = &rest[start + 2 + length..];
        out.push_str(&rest[..=start]);
        let mut say = |what: &str| {
            left_out.push(format!("the custom rule with {what} '{own}'"));
        };
        // `out` has the quote already.
        match kind_of(&out[..out.len() - 1], after) {
            _ if own.is_empty() || own == "*" => out.push_str(own),
            Named::Net => out.push_str(&names.any_net(own)),
            // The name of a footprint in a library.
            Named::Part if own.contains(':') => out.push_str(own),
            Named::Part => out.push_str(&names.any_part(own)),
            Named::Pad => match own.rsplit_once('-') {
                Some((part, pad)) => {
                    out.push_str(&format!("{}-{pad}", names.any_part(part)));
                }
                None => out.push_str(&names.any_part(own)),
            },
            Named::Group => {
                say("the group");
                out.push_str(own);
            }
            Named::Other => {
                if is_area(&out[..out.len() - 1]) && !areas.contains(own) {
                    say("the zone");
                }
                out.push_str(own);
            }
        }
        out.push('\'');
        rest = after;
    }
    out.push_str(rest);
    out
}

/// The name of the function whose argument comes after this text.
fn function(before: &str) -> Option<String> {
    let open = before.rfind('(')?;
    // Only other arguments are between.
    let is_open = !before[open..].contains(')');
    let words = |own: char| !(own.is_alphanumeric() || own == '_');
    let name = before[..open].rsplit(words).next()?;
    (is_open && !name.is_empty()).then(|| name.to_lowercase())
}

fn is_area(before: &str) -> bool {
    function(before).is_some_and(|name| name.ends_with("area"))
}

/// What a string in a condition is the name of.
fn kind_of(before: &str, after: &str) -> Named {
    let is_compared = |text: &str| text.ends_with("==") || text.ends_with("!=");
    let value = if is_compared(before.trim_end()) {
        let before = before.trim_end();
        Some(before[..before.len() - 2].trim_end().to_lowercase())
    } else {
        // The other way around, as in 'GND' == A.NetName
        let after = after.trim_start();
        let rest = after.strip_prefix("==").or(after.strip_prefix("!="));
        rest.map(|rest| {
            let ends = |own: char| own.is_whitespace() || matches!(own, ')' | '&' | '|');
            let rest = rest.trim_start();
            rest[..rest.find(ends).unwrap_or(rest.len())].to_lowercase()
        })
    };
    if let Some(value) = value {
        return match value {
            value if value.ends_with(".netname") => Named::Net,
            value if value.ends_with(".reference") => Named::Part,
            value if value.ends_with("getfield('reference')") => Named::Part,
            _ => Named::Other,
        };
    }
    match function(before).as_deref() {
        Some("indiffpair" | "iscoupleddiffpair") => Named::Net,
        Some("memberof" | "memberoffootprint") => Named::Part,
        Some(name) if name.ends_with("courtyard") => Named::Part,
        Some("fromto") => Named::Pad,
        Some("memberofgroup") => Named::Group,
        _ => Named::Other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn condition(own: &str) -> (String, Vec<String>) {
        let mut left_out = Vec::new();
        let areas = BTreeSet::from(["RF".to_string()]);
        let new = renamed(own, Names::of(4), &areas, &mut left_out);
        (new, left_out)
    }

    #[test]
    fn conditions_get_the_names_of_the_panel() {
        for (own, new) in [
            ("A.NetName == 'USB_*'", "A.NetName == 'B?/USB_*'"),
            (
                "'GND' != B.NetName && A.isPlated()",
                "'B?/GND' != B.NetName && A.isPlated()",
            ),
            (
                "A.NetName == '' || A.NetName == '*'",
                "A.NetName == '' || A.NetName == '*'",
            ),
            (
                "A.NetClass == 'HV' && !B.NetClass=='HV'",
                "A.NetClass == 'HV' && !B.NetClass=='HV'",
            ),
            (
                "A.inDiffPair('*') || A.inDiffPair('/D')",
                "A.inDiffPair('*') || A.inDiffPair('B?//D')",
            ),
            ("A.memberOfFootprint('U1')", "A.memberOfFootprint('U1_B?')"),
            (
                "A.memberOfFootprint('Package_QFP:*')",
                "A.memberOfFootprint('Package_QFP:*')",
            ),
            (
                "A.insideFrontCourtyard('J*')",
                "A.insideFrontCourtyard('J*_B?')",
            ),
            (
                "A.fromTo('IC14-*','IC5-3' )",
                "A.fromTo('IC14_B?-*','IC5_B?-3' )",
            ),
            ("A.Reference=='U1'", "A.Reference=='U1_B?'"),
            ("A.intersectsArea('RF')", "A.intersectsArea('RF')"),
        ] {
            assert_eq!(condition(own), (new.to_string(), Vec::new()), "{own}");
        }
        let (_, left_out) = condition("A.memberOfGroup('G') && B.enclosedByArea('POUR')");
        assert_eq!(
            left_out,
            [
                "the custom rule with the group 'G'",
                "the custom rule with the zone 'POUR'"
            ]
        );
    }

    #[test]
    fn only_conditions_change_and_comments_do_not_matter() {
        let text = "(version 1)\n# żółty :-)\n# (rule\n(rule \"NetName == 'X'\"\n\t(condition \"A.NetName == 'X'\")\n\t(constraint clearance (min 1mm)))\n";
        let made = panel_rules(text, Names::of(2), &BTreeSet::new(), true);
        assert!(made.text.starts_with("(version 1)\n"), "{}", made.text);
        assert!(
            made.text.contains("(rule \"NetName == 'X'\""),
            "{}",
            made.text
        );
        assert!(made.text.contains("(condition \"A.NetName == 'B?/X'\")"));
        assert!(made.text.contains("(constraint hole_to_hole (min 0.36mm))"));
        let own = panel_rules("", Names::of(2), &BTreeSet::new(), false);
        assert_eq!(own.text, "(version 1)\n");
    }
}

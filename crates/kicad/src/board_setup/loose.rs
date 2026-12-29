//! Rules of a project that let through what its fabricator does not make.

use std::fs;
use std::path::Path;

use anyhow::{Context, Result};
use pcbcraft_domain::fab::{built_in, limits, FabProfile};

use super::profile::edit_project;
use super::sexp_edit::{split_forms, Piece};
use super::{read_copper, Change};

const RULES: &str = "board.design_settings.rules.";
const MASK: &str = "green";

#[derive(Debug, PartialEq, Eq)]
pub struct LooseRules {
    /// The profile that `board setup` wrote. Without one, every built-in
    /// profile, and a rule is loose when it is looser than all of them.
    pub fabricators: Vec<String>,
    /// From the value of the project to the lowest one of the fabricators.
    pub rules: Vec<Change>,
}

/// Compares the project beside `board` with its fabricator. A profile of the
/// user's own is known by its name only, so there is nothing to compare with.
pub fn loose_rules(board: &Path) -> Result<LooseRules> {
    let read =
        |path: &Path| fs::read_to_string(path).with_context(|| format!("read {}", path.display()));
    let custom_rules = board.with_extension("kicad_dru");
    let custom_rules = match custom_rules.is_file() {
        true => read(&custom_rules)?,
        false => String::new(),
    };
    compare(
        &read(&board.with_extension("kicad_pro"))?,
        &read(board)?,
        &custom_rules,
    )
}

fn compare(project: &str, board: &str, custom_rules: &str) -> Result<LooseRules> {
    let written = written_profile(custom_rules);
    let profiles: Vec<FabProfile> = built_in()
        .into_iter()
        .filter(|profile| written.as_ref().is_none_or(|name| *name == profile.name))
        .collect();
    let copper = read_copper(board)?;
    let raised = profiles
        .iter()
        .map(|profile| {
            let limits = limits(profile, copper.layers, copper.outer_mm, MASK)?;
            Ok(below(edit_project(project, &limits)?.1))
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(LooseRules {
        fabricators: profiles.into_iter().map(|profile| profile.name).collect(),
        rules: below_all(raised),
    })
}

/// The name of the profile in the custom rules that `board setup` wrote.
fn written_profile(custom_rules: &str) -> Option<String> {
    split_forms(custom_rules).into_iter().find_map(|piece| {
        let Piece::Form { rule, .. } = piece else {
            return None;
        };
        let rule = rule?;
        let (name, _) = rule.strip_prefix("pcbcraft ")?.split_once(' ')?;
        Some(name.to_string())
    })
}

/// The changes that say a rule is too low. KiCad has a value of its own for a
/// missing one, and the clearance of a net class makes up for the one of the board.
fn below(changes: Vec<Change>) -> Vec<Change> {
    let is_class_clearance = |change: &Change| {
        change.label.starts_with("net_settings.") && change.label.ends_with("].clearance")
    };
    let is_class_low = changes.iter().any(is_class_clearance);
    changes
        .into_iter()
        .filter(|change| change.from != "missing")
        .filter_map(|change| {
            let label = change.label.strip_prefix(RULES)?.to_string();
            Some(Change { label, ..change })
        })
        .filter(|change| is_class_low || change.label != "min_clearance")
        .collect()
}

/// What is in every list, with the lowest value to go to.
fn below_all(lists: Vec<Vec<Change>>) -> Vec<Change> {
    let both = |mine: Vec<Change>, others: Vec<Change>| {
        let lower = |change: Change| {
            let other = others.iter().find(|other| other.label == change.label)?;
            Some(if millimetres(other) < millimetres(&change) {
                other.clone()
            } else {
                change
            })
        };
        mine.into_iter().filter_map(lower).collect()
    };
    lists.into_iter().reduce(both).unwrap_or_default()
}

fn millimetres(change: &Change) -> f64 {
    change.to.parse().unwrap_or(f64::INFINITY)
}

#[cfg(test)]
mod tests {
    use super::super::fixtures::{sample_board, sample_pro};
    use super::super::profile::edit_rules;
    use super::*;

    fn loose(project: &str, custom_rules: &str) -> Vec<String> {
        compare(project, sample_board(), custom_rules)
            .unwrap()
            .rules
            .iter()
            .map(|rule| format!("{} {} {}", rule.label, rule.from, rule.to))
            .collect()
    }

    fn with_hole_clearance(value: &str) -> String {
        let hole = format!("\"min_hole_clearance\": {value}, \"min_clearance\": 0.2");
        sample_pro().replacen("\"min_clearance\": 0.2", &hole, 1)
    }

    fn rules_of(profile: &FabProfile) -> String {
        edit_rules("", &limits(profile, 2, 0.035, MASK).unwrap()).0
    }

    #[test]
    fn a_rule_that_no_fabricator_accepts_is_loose_without_a_profile() {
        let rules = loose(&with_hole_clearance("0.1"), "");
        assert_eq!(
            rules,
            [
                "min_track_width 0.0 0.1",
                "min_connection 0.0 0.1",
                "min_hole_clearance 0.1 0.15"
            ]
        );
    }

    #[test]
    fn a_rule_that_one_fabricator_accepts_is_loose_only_for_the_other() {
        let project = with_hole_clearance("0.17");
        let hole = |custom_rules: &str| {
            loose(&project, custom_rules)
                .into_iter()
                .find(|rule| rule.starts_with("min_hole_clearance"))
        };
        assert_eq!(hole(""), None);
        assert_eq!(hole(&rules_of(&pcbcraft_domain::fab::pcbway())), None);
        assert_eq!(
            hole(&rules_of(&pcbcraft_domain::fab::jlcpcb())),
            Some("min_hole_clearance 0.17 0.2".into())
        );
    }

    #[test]
    fn a_profile_of_the_user_is_not_compared() {
        let mut own = pcbcraft_domain::fab::jlcpcb();
        own.name = "acme".into();
        let found = compare(&with_hole_clearance("0"), sample_board(), &rules_of(&own)).unwrap();
        assert_eq!(
            found,
            LooseRules {
                fabricators: vec![],
                rules: vec![]
            }
        );
    }

    #[test]
    fn a_low_board_clearance_counts_only_with_a_low_net_class() {
        let low = sample_pro().replacen("\"min_clearance\": 0.2", "\"min_clearance\": 0.0", 1);
        let is_named = |project: &str| {
            loose(project, "")
                .iter()
                .any(|rule| rule.starts_with("min_clearance"))
        };
        assert!(is_named(&low));
        assert!(!is_named(
            &low.replace("\"clearance\": 0.05", "\"clearance\": 0.2")
        ));
    }
}

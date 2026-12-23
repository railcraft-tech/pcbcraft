//! Which nets of the board the net classes really reach. A pattern is matched
//! against the whole net name, sheet path included, so it can catch far more
//! than its author meant.

use std::collections::BTreeSet;

use pcbcraft_domain::geometry::{BoardGeometry, ClearanceRules, NetPattern};
use pcbcraft_domain::names::{is_unconnected, natural};
use serde::Serialize;

/// Nets named in one line; the rest are counted.
const NAMED: usize = 5;

/// The nets one pattern of a class matches.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Catch {
    pub pattern: String,
    pub nets: Vec<String>,
    /// Those of `nets` whose own name does not match, only their sheet path.
    pub by_path: Vec<String>,
    /// Those of `nets` that are a single open pin.
    pub unconnected: Vec<String>,
    /// Those of `nets` that follow another class, which wins, and its name.
    pub elsewhere: Vec<(String, String)>,
}

/// A net that more than one class claims.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Overlap {
    pub net: String,
    /// The class whose lengths hold; the others fill what it leaves out.
    pub wins: String,
    /// Every class of the net but `Default`, the winning one first.
    pub classes: Vec<String>,
}

/// Every net with copper or a pad on the board.
pub fn board_nets(board: &BoardGeometry) -> Vec<&str> {
    let nets: BTreeSet<&str> = board
        .shapes
        .iter()
        .filter_map(|shape| shape.net.as_deref())
        .filter(|net| !net.is_empty())
        .collect();
    let mut nets: Vec<&str> = nets.into_iter().collect();
    nets.sort_by_cached_key(|net| natural(net));
    nets
}

/// What each of `patterns`, which `class` has in `rules`, catches of `nets`.
pub fn caught(
    rules: &ClearanceRules,
    class: &str,
    patterns: &[String],
    nets: &[&str],
) -> Vec<Catch> {
    let mut seen = BTreeSet::new();
    patterns
        .iter()
        .map(|pattern| pattern.trim())
        .filter(|pattern| seen.insert(*pattern))
        .filter_map(|text| {
            rules
                .patterns
                .iter()
                .find(|pattern| pattern.class_name == class && pattern.pattern == text)
        })
        .map(|pattern| catch(rules, pattern, nets))
        .collect()
}

fn catch(rules: &ClearanceRules, pattern: &NetPattern, nets: &[&str]) -> Catch {
    let mut found = Catch {
        pattern: pattern.pattern.clone(),
        ..Catch::default()
    };
    for net in nets.iter().filter(|net| pattern.matches(net)) {
        found.nets.push(net.to_string());
        if is_unconnected(net) {
            found.unconnected.push(net.to_string());
            continue;
        }
        if only_by_path(pattern, net) {
            found.by_path.push(net.to_string());
        }
        let wins = rules.net_rule(Some(net)).classes.into_iter().next();
        if let Some(wins) = wins.filter(|wins| *wins != pattern.class_name) {
            found.elsewhere.push((net.to_string(), wins));
        }
    }
    found
}

/// Nets with more than one class of their own, without single open pins.
pub fn overlaps(rules: &ClearanceRules, nets: &[&str]) -> Vec<Overlap> {
    nets.iter()
        .filter(|net| !is_unconnected(net))
        .filter_map(|net| {
            let mut classes = rules.net_rule(Some(net)).classes;
            classes.retain(|class| class != pcbcraft_domain::net_class::DEFAULT_CLASS);
            (classes.len() > 1).then(|| Overlap {
                net: net.to_string(),
                wins: classes[0].clone(),
                classes,
            })
        })
        .collect()
}

/// Whether `net` matches without its own name, the part after the last `/`,
/// having a share in it. A pattern that spells out a path means the path.
fn only_by_path(pattern: &NetPattern, net: &str) -> bool {
    let names_path = pattern.pattern.chars().skip(1).any(|ch| ch == '/');
    let Some((path, own)) = net.rsplit_once('/') else {
        return false;
    };
    !names_path && !path.is_empty() && !pattern.matches(own) && !pattern.matches(&format!("/{own}"))
}

impl Catch {
    /// What the pattern catches, and a warning for each kind of net that it
    /// may not be meant to.
    pub fn render(&self) -> String {
        let pattern = &self.pattern;
        if self.nets.is_empty() {
            return format!("warning: {pattern} catches no net of the board\n");
        }
        let mut out = format!(
            "{pattern} catches {}: {}\n",
            count(self.nets.len()),
            named(&self.nets)
        );
        if !self.by_path.is_empty() {
            out.push_str(&format!(
                "warning: {pattern} matches {} only through the sheet path, not the net's own name: {}\n",
                count(self.by_path.len()),
                named(&self.by_path)
            ));
        }
        if !self.unconnected.is_empty() {
            out.push_str(&format!(
                "warning: {pattern} matches {}: {}\n",
                counted(self.unconnected.len(), "unconnected pin"),
                named(&self.unconnected)
            ));
        }
        if !self.elsewhere.is_empty() {
            let nets: Vec<String> = self
                .elsewhere
                .iter()
                .map(|(net, class)| format!("{net} ({class})"))
                .collect();
            out.push_str(&format!(
                "warning: another class wins for {} of {pattern}: {}\n",
                count(nets.len()),
                named(&nets)
            ));
        }
        out
    }
}

/// The overlaps for a person, nets with the same classes on one line.
pub fn render_overlaps(overlaps: &[Overlap]) -> String {
    let mut groups: Vec<(&[String], Vec<String>)> = Vec::new();
    for overlap in overlaps {
        match groups
            .iter_mut()
            .find(|(classes, _)| *classes == overlap.classes)
        {
            Some((_, nets)) => nets.push(overlap.net.clone()),
            None => groups.push((&overlap.classes, vec![overlap.net.clone()])),
        }
    }
    groups
        .into_iter()
        .map(|(classes, nets)| {
            format!(
                "{} wins over {} for {}: {}\n",
                classes[0],
                classes[1..].join(", "),
                count(nets.len()),
                named(&nets)
            )
        })
        .collect()
}

fn count(nets: usize) -> String {
    counted(nets, "net")
}

fn counted(count: usize, thing: &str) -> String {
    format!("{count} {thing}{}", if count == 1 { "" } else { "s" })
}

/// Between semicolons: a sheet can be called `Motor, sensors`.
fn named(nets: &[String]) -> String {
    let mut text = nets[..nets.len().min(NAMED)].join("; ");
    if nets.len() > NAMED {
        text.push_str(&format!("; and {} more", nets.len() - NAMED));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcbcraft_domain::geometry::NetClass;

    fn rules(patterns: &[(&str, &str)]) -> ClearanceRules {
        let class = |name: &str, priority| NetClass {
            name: name.into(),
            priority,
            clearance: None,
            track_width: None,
            via_diameter: None,
            via_drill: None,
        };
        ClearanceRules {
            classes: vec![class("Default", 100), class("Fast", 0), class("GPIO", 1)],
            patterns: patterns
                .iter()
                .map(|(class, pattern)| NetPattern::new(*class, *pattern))
                .collect(),
            ..ClearanceRules::default()
        }
    }

    const NETS: &[&str] = &[
        "GND",
        "/GPIO7",
        "/Motor, GPIO header/SHUNT",
        "/Motor, GPIO header/GPIO_EN",
        "unconnected-(U3-GPIO12-Pad15)",
    ];

    fn one(rules: &ClearanceRules, class: &str, pattern: &str) -> Catch {
        let mut found = caught(rules, class, &[pattern.into()], NETS);
        assert_eq!(found.len(), 1);
        found.remove(0)
    }

    #[test]
    fn a_pattern_says_what_it_catches_and_how() {
        let rules = rules(&[("GPIO", ".*GPIO.*"), ("Fast", "*/GPIO_EN")]);
        let found = one(&rules, "GPIO", ".*GPIO.*");
        assert_eq!(found.nets, NETS[1..]);
        assert_eq!(found.by_path, ["/Motor, GPIO header/SHUNT"]);
        assert_eq!(found.unconnected, ["unconnected-(U3-GPIO12-Pad15)"]);
        assert_eq!(
            found.elsewhere,
            [("/Motor, GPIO header/GPIO_EN".into(), "Fast".into())]
        );
        assert_eq!(
            found.render(),
            "\
.*GPIO.* catches 4 nets: /GPIO7; /Motor, GPIO header/SHUNT; /Motor, GPIO header/GPIO_EN; unconnected-(U3-GPIO12-Pad15)
warning: .*GPIO.* matches 1 net only through the sheet path, not the net's own name: /Motor, GPIO header/SHUNT
warning: .*GPIO.* matches 1 unconnected pin: unconnected-(U3-GPIO12-Pad15)
warning: another class wins for 1 net of .*GPIO.*: /Motor, GPIO header/GPIO_EN (Fast)
"
        );
    }

    #[test]
    fn a_pattern_that_names_a_sheet_means_it() {
        let rules = rules(&[("GPIO", "/Motor*/*"), ("GPIO", "/Motor*")]);
        assert_eq!(one(&rules, "GPIO", "/Motor*/*").nets.len(), 2);
        assert!(one(&rules, "GPIO", "/Motor*/*").by_path.is_empty());
        assert_eq!(one(&rules, "GPIO", "/Motor*").by_path.len(), 2);
    }

    #[test]
    fn a_pattern_that_catches_nothing_is_a_warning() {
        let rules = rules(&[("GPIO", "VBUS*")]);
        assert_eq!(
            one(&rules, "GPIO", "VBUS*").render(),
            "warning: VBUS* catches no net of the board\n"
        );
    }

    #[test]
    fn a_net_of_two_classes_is_listed_with_the_one_that_wins() {
        let rules = rules(&[("GPIO", ".*GPIO.*"), ("Fast", "/GPIO*"), ("Default", "GND")]);
        let found = overlaps(&rules, NETS);
        assert_eq!(
            found,
            [Overlap {
                net: "/GPIO7".into(),
                wins: "Fast".into(),
                classes: vec!["Fast".into(), "GPIO".into()],
            }]
        );
        assert_eq!(
            render_overlaps(&found),
            "Fast wins over GPIO for 1 net: /GPIO7\n"
        );
    }

    #[test]
    fn a_long_list_names_the_first_nets_and_counts_the_rest() {
        let nets: Vec<String> = (0..7).map(|index| format!("D{index}")).collect();
        assert_eq!(named(&nets), "D0; D1; D2; D3; D4; and 2 more");
    }
}

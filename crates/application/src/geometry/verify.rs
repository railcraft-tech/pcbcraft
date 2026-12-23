//! What KiCad says about a draft that it did not say about the board: its DRC
//! run on both, and the difference.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{bail, Result};
use pcbcraft_domain::validate::{Severity, Violation, ViolationItem};
use serde_json::{json, Value};

use super::draft::{Draft, DraftItem};
use super::dump::round_mm;
use crate::ports::{DraftChecker, DraftFindings};

/// KiCad's findings about the draft that the board alone does not have.
/// `before` is what it says about the board, when that is known already; it is
/// returned for the next draft of the same board.
///
/// KiCad does not see everything: copper laid across another net takes over
/// its net when the board is loaded, and a part wholly off the board breaks no
/// rule of its own. So `ok` needs the rules pcbcraft checks as well.
pub fn verify(
    checker: &dyn DraftChecker,
    board: &Path,
    draft: &Draft,
    before: Option<&[Violation]>,
) -> Result<(Vec<Violation>, Value)> {
    let items: Vec<&DraftItem> = draft.items();
    if items.is_empty() {
        bail!("the draft has no changes to check");
    }
    let (before, after) = match before {
        Some(before) => (
            Ok(DraftFindings {
                violations: before.to_vec(),
                ..DraftFindings::default()
            }),
            checker.drc_with(board, &items),
        ),
        // Two runs of several seconds each, on two copies.
        None => std::thread::scope(|scope| {
            let plain = scope.spawn(|| checker.drc_with(board, &[]));
            let after = checker.drc_with(board, &items);
            let before = plain
                .join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("the DRC of the board crashed")));
            (before, after)
        }),
    };
    let before = before?.violations;
    let mut answer = difference(&before, &after?);
    let kept = draft.summary(None)?["ok"] == true;
    answer["keepsRules"] = json!(kept);
    answer["ok"] = json!(kept && answer["ok"] == true);
    Ok((before, answer))
}

/// What the DRC says after a change and did not say before. `ok` when there is
/// no new error and no connection was lost.
pub(crate) fn difference(before: &[Violation], after: &DraftFindings) -> Value {
    let DraftFindings {
        violations: after,
        changes,
    } = after;
    let listed = |all: &[Violation]| -> Vec<Value> {
        all.iter().map(|one| violation_json(one, changes)).collect()
    };
    let missing = |all: &[Violation]| -> Vec<Violation> {
        let missing = all.iter().filter(|one| one.kind == UNCONNECTED);
        missing.cloned().collect()
    };
    let findings = |all: &[Violation]| -> Vec<Violation> {
        all.iter()
            .filter(|violation| {
                violation.kind != UNCONNECTED && violation.severity != Severity::Exclusion
            })
            .cloned()
            .collect()
    };
    let (old, new) = (findings(before), findings(after));
    // The same objects break the same rule, or a finding of the same text is
    // at the same place: files without uuids get new ones on every load.
    let (old, new) = unmatched(old, new, by_uuid);
    let (gone, new) = unmatched(old, new, by_place);
    let (open, open_now) = (missing(before), missing(after));
    let mut unrouted = json!({"before": open.len(), "after": open_now.len()});
    let lost = open_now.len() > open.len();
    if lost {
        // With as many as before they can still be others, because KiCad
        // chooses anew what it would connect.
        let (open, open_now) = unmatched(open, open_now, by_uuid);
        unrouted["appeared"] = json!(listed(&unmatched(open, open_now, by_place).1));
    }
    let errors = new
        .iter()
        .filter(|violation| violation.severity == Severity::Error)
        .count();
    json!({
        "ok": errors == 0 && !lost,
        "errors": errors,
        "appeared": listed(&new),
        "gone": listed(&gone),
        "unrouted": unrouted,
        "total": total(before, after),
    })
}

/// How many findings there are, and how many of each rule after the change, so
/// that those from before have a name too.
pub(crate) fn total<'a, 'b>(
    before: impl IntoIterator<Item = &'a Violation>,
    after: impl IntoIterator<Item = &'b Violation>,
) -> Value {
    let mut rules: BTreeMap<&str, usize> = BTreeMap::new();
    for violation in after {
        *rules.entry(&violation.kind).or_default() += 1;
    }
    json!({
        "before": before.into_iter().count(),
        "after": rules.values().sum::<usize>(),
        "rules": rules,
    })
}

const UNCONNECTED: &str = "unconnected_items";

/// What is left of both lists when equal keys cancel out, one for one.
pub(crate) fn unmatched<T>(
    old: Vec<T>,
    new: Vec<T>,
    key: impl Fn(&T) -> Option<String>,
) -> (Vec<T>, Vec<T>) {
    let mut known: BTreeMap<String, usize> = BTreeMap::new();
    for key in old.iter().filter_map(&key) {
        *known.entry(key).or_default() += 1;
    }
    let mut matched: BTreeMap<String, usize> = BTreeMap::new();
    let new: Vec<T> = new
        .into_iter()
        .filter(|violation| {
            let Some(key) = key(violation) else {
                return true;
            };
            let used = matched.entry(key.clone()).or_default();
            if *used < known.get(&key).copied().unwrap_or(0) {
                *used += 1;
                return false;
            }
            true
        })
        .collect();
    let old = old
        .into_iter()
        .filter(|violation| {
            let left = key(violation).and_then(|key| matched.get_mut(&key));
            match left {
                Some(left) if *left > 0 => {
                    *left -= 1;
                    false
                }
                _ => true,
            }
        })
        .collect();
    (old, new)
}

pub(crate) fn by_uuid(violation: &Violation) -> Option<String> {
    let mut uuids = violation
        .items
        .iter()
        .map(|item| item.uuid.as_deref())
        .collect::<Option<Vec<_>>>()?;
    if uuids.is_empty() {
        return None;
    }
    uuids.sort_unstable();
    Some(format!("{} {}", violation.kind, uuids.join(" ")))
}

pub(crate) fn by_place(violation: &Violation) -> Option<String> {
    let mut items: Vec<String> = violation
        .items
        .iter()
        .map(|item| {
            format!(
                "{} {:.3} {:.3}",
                item.description,
                item.x_mm.unwrap_or(0.0),
                item.y_mm.unwrap_or(0.0)
            )
        })
        .collect();
    items.sort_unstable();
    Some(format!("{} {}", violation.kind, items.join("|")))
}

fn violation_json(violation: &Violation, changes: &BTreeMap<String, u32>) -> Value {
    let items = violation.items.iter();
    json!({
        "rule": violation.kind,
        "severity": violation.severity,
        "message": violation.description,
        "items": items.map(|item| item_json(item, changes)).collect::<Vec<_>>(),
    })
}

fn item_json(item: &ViolationItem, changes: &BTreeMap<String, u32>) -> Value {
    let mut value = json!({"what": item.description});
    if let (Some(x), Some(y)) = (item.x_mm, item.y_mm) {
        value["at"] = json!([round_mm(x), round_mm(y)]);
    }
    if let Some(id) = item.uuid.as_deref().and_then(|uuid| changes.get(uuid)) {
        value["change"] = json!(id);
    }
    value
}

#[cfg(test)]
mod tests {
    use super::*;

    fn finding(kind: &str, severity: Severity, items: &[(&str, &str, f64)]) -> Violation {
        Violation {
            check: "drc".into(),
            severity,
            kind: kind.into(),
            description: format!("{kind} text"),
            items: items
                .iter()
                .map(|(what, uuid, x)| ViolationItem {
                    description: (*what).into(),
                    uuid: (!uuid.is_empty()).then(|| (*uuid).into()),
                    x_mm: Some(*x),
                    y_mm: Some(0.0),
                })
                .collect(),
        }
    }

    #[test]
    fn only_what_the_draft_changed_is_left() {
        let own = "own";
        let before = [
            finding("clearance", Severity::Error, &[("Pad 1", "a", 1.0)]),
            finding("clearance", Severity::Error, &[("Pad 1", "a", 1.0)]),
            // A moved part: another place, the same objects.
            finding("silk_overlap", Severity::Warning, &[("R1", "r", 2.0)]),
            // A new uuid on every load, the same place.
            finding("silk_overlap", Severity::Warning, &[("R2", "x1", 3.0)]),
            finding("track_dangling", Severity::Warning, &[("Track", "t", 4.0)]),
            finding("unconnected_items", Severity::Error, &[("Pad 2", "p", 1.0)]),
        ];
        let after = [
            finding("clearance", Severity::Error, &[("Pad 1", "a", 1.0)]),
            finding("silk_overlap", Severity::Warning, &[("R1", "r", 9.0)]),
            finding("silk_overlap", Severity::Warning, &[("R2", "x2", 3.0)]),
            finding("clearance", Severity::Error, &[("Track", own, 5.0)]),
            finding("clearance", Severity::Exclusion, &[("Pad 9", "e", 5.0)]),
        ];
        let changed = |violations: &[Violation]| DraftFindings {
            violations: violations.to_vec(),
            changes: [(own.to_string(), 7)].into(),
        };
        let answer = difference(&before, &changed(&after));
        assert_eq!(answer["ok"], false);
        assert_eq!(answer["appeared"].as_array().unwrap().len(), 1, "{answer}");
        assert_eq!(answer["appeared"][0]["items"][0]["change"], 7);
        let gone: Vec<&str> = answer["gone"]
            .as_array()
            .unwrap()
            .iter()
            .map(|entry| entry["rule"].as_str().unwrap())
            .collect();
        assert_eq!(gone, ["clearance", "track_dangling"]);
        assert_eq!(answer["unrouted"], json!({"before": 1, "after": 0}));
        let rules = json!({"clearance": 3, "silk_overlap": 2});
        assert_eq!(
            answer["total"],
            json!({"before": 6, "after": 5, "rules": rules})
        );
        assert_eq!(difference(&before, &changed(&before))["ok"], true);
        let mut open = before.to_vec();
        open.push(finding(
            "unconnected_items",
            Severity::Error,
            &[("Pad 3", "q", 2.0)],
        ));
        let lost = difference(&before, &changed(&open));
        assert_eq!((&lost["ok"], &lost["errors"]), (&json!(false), &json!(0)));
        assert_eq!(lost["unrouted"]["after"], 2);
        let new = lost["unrouted"]["appeared"].as_array().unwrap();
        assert_eq!(
            (new.len(), &new[0]["items"][0]["what"]),
            (1, &json!("Pad 3"))
        );
    }

    /// KiCad that finds nothing, as with a track laid across another net.
    struct Silent;

    impl DraftChecker for Silent {
        fn drc_with(&self, _: &Path, _: &[&DraftItem]) -> Result<DraftFindings> {
            Ok(DraftFindings::default())
        }
    }

    #[test]
    fn a_draft_that_breaks_a_rule_is_not_verified_by_a_silent_kicad() {
        use super::super::draft::tests::{draft, track};
        let answer = |points| {
            let mut draft = draft();
            draft.add("GND", &track("F.Cu", points), true).unwrap();
            verify(&Silent, Path::new("b"), &draft, None).unwrap().1
        };
        let across = answer(&[(0.0, -2.0), (0.0, 2.0)]);
        assert_eq!(
            (&across["ok"], &across["keepsRules"], &across["errors"]),
            (&json!(false), &json!(false), &json!(0))
        );
        assert_eq!(answer(&[(-8.0, -4.0), (8.0, -4.0)])["ok"], true);
        assert!(verify(
            &Silent,
            Path::new("b"),
            &super::super::draft::tests::draft(),
            None
        )
        .is_err());
    }
}

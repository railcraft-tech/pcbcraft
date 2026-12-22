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

fn difference(before: &[Violation], after: &DraftFindings) -> Value {
    let DraftFindings {
        violations: after,
        changes,
    } = after;
    let listed = |all: &[Violation]| -> Vec<Value> {
        all.iter().map(|one| violation_json(one, changes)).collect()
    };
    let missing = |violation: &&Violation| violation.kind == UNCONNECTED;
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
    let unrouted = (
        before.iter().filter(missing).count(),
        after.iter().filter(missing).count(),
    );
    let errors = new
        .iter()
        .filter(|violation| violation.severity == Severity::Error)
        .count();
    json!({
        "ok": errors == 0 && unrouted.1 <= unrouted.0,
        "errors": errors,
        "appeared": listed(&new),
        "gone": listed(&gone),
        "unrouted": {"before": unrouted.0, "after": unrouted.1},
        "total": {"before": before.len(), "after": after.len()},
    })
}

const UNCONNECTED: &str = "unconnected_items";

/// What is left of both lists when equal keys cancel out, one for one.
fn unmatched(
    old: Vec<Violation>,
    new: Vec<Violation>,
    key: fn(&Violation) -> Option<String>,
) -> (Vec<Violation>, Vec<Violation>) {
    let mut known: BTreeMap<String, usize> = BTreeMap::new();
    for key in old.iter().filter_map(key) {
        *known.entry(key).or_default() += 1;
    }
    let mut matched: BTreeMap<String, usize> = BTreeMap::new();
    let new: Vec<Violation> = new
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

fn by_uuid(violation: &Violation) -> Option<String> {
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

fn by_place(violation: &Violation) -> Option<String> {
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
        assert_eq!(difference(&before, &changed(&before))["ok"], true);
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

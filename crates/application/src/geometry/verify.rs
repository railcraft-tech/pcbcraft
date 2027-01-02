//! What KiCad says about a draft that it did not say about the board: its DRC
//! run on both, and the difference.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{bail, Result};
use pcbcraft_domain::geometry::{Change, OwnRules};
use pcbcraft_domain::validate::{Severity, Violation, ViolationItem};
use serde_json::{json, Value};

use super::draft::{point_json, Draft, DraftItem};
use super::dump::round_mm;
use super::narrow;
use super::pours::{pieces_json, saved_pieces};
use crate::ports::{DraftChecker, DraftFindings};

/// KiCad's findings about the draft that the board alone does not have.
/// `before` is what it says about the board, when that is known already; it is
/// returned for the next draft of the same board.
///
/// KiCad does not see everything: copper laid across another net can take over
/// its net when the board is loaded, and a part wholly off the board breaks no
/// rule of its own. So `ok` needs the rules pcbcraft checks as well, and every
/// new track and via with the net it was given. It is for `apply` too, so no
/// part may be stuck.
///
/// The rules of its own that a draft may have hold for the draft, and those of the
/// project for the board. So what the board breaks under the new rules is new too.
pub fn verify(
    checker: &dyn DraftChecker,
    board: &Path,
    draft: &Draft,
    before: Option<&DraftFindings>,
) -> Result<(DraftFindings, Value)> {
    let own = draft.own_rules();
    if draft.is_empty() && own.is_empty() {
        bail!("the draft has no changes to check");
    }
    let items = draft.new_items();
    let items: Vec<&DraftItem> = items.iter().collect();
    let (before, after) = match before {
        Some(before) => (Ok(before.clone()), checker.drc_with(board, &items, &own)),
        // Two runs of several seconds each, on two copies.
        None => std::thread::scope(|scope| {
            let plain = scope.spawn(|| checker.drc_with(board, &[], &OwnRules::default()));
            let after = checker.drc_with(board, &items, &own);
            let before = plain
                .join()
                .unwrap_or_else(|_| Err(anyhow::anyhow!("the DRC of the board crashed")));
            (before, after)
        }),
    };
    let (before, after) = (before?, after?);
    let mut answer = difference(&before.violations, &after);
    let mut summary = draft.summary(None)?;
    let kept = summary["ok"] == true;
    let changed = changed_nets(&items, &after);
    answer["keepsRules"] = json!(kept);
    answer["alreadyThere"] = summary["alreadyThere"].take();
    let stuck = draft.stuck_json();
    answer["ok"] = json!(kept && changed.is_empty() && stuck.is_empty() && answer["ok"] == true);
    answer["stuck"] = json!(stuck);
    answer["netChanged"] = json!(changed);
    draft.name_own_rules(&mut answer);
    if let (Some(old), Some(new)) = (&before.loaded, &after.loaded) {
        answer["pours"] = json!(pieces_json(&saved_pieces(new), &saved_pieces(old)));
    }
    Ok((before, answer))
}

/// New tracks and vias that KiCad has on another net than the draft.
fn changed_nets(items: &[&DraftItem], after: &DraftFindings) -> Vec<Value> {
    let Some(board) = &after.loaded else {
        return Vec::new();
    };
    let mut changed: Vec<Value> = Vec::new();
    for (index, copper) in board.copper.iter().enumerate() {
        let Some(id) = after.changes.get(&copper.id) else {
            continue;
        };
        let change = items.iter().find(|item| item.id == *id);
        let (kind, net) = match change.map(|item| &item.change) {
            Some(Change::Track { net, .. }) => ("track", net),
            Some(Change::Via { net, .. }) => ("via", net),
            _ => continue,
        };
        let now = board.copper_net(index).unwrap_or_default();
        // One entry for a track of several pieces.
        if now != net && !changed.iter().any(|known| known["change"] == *id) {
            changed.push(json!({
                "change": id,
                "kind": kind,
                "at": point_json(copper.ends[0]),
                "net": net,
                "became": now,
            }));
        }
    }
    changed
}

/// What the DRC says after a change and did not say before. `ok` when there is
/// no new error and no connection was lost. `stayed` has the errors from before,
/// which nothing else names. With the board that was checked, a narrow
/// connection has its place too.
pub(crate) fn difference(before: &[Violation], after: &DraftFindings) -> Value {
    let DraftFindings {
        violations: after,
        changes,
        loaded,
    } = after;
    let json_of = |one: &&Violation| violation_json(one, changes);
    let placed = |all: &[&Violation]| -> Vec<Value> {
        let placed = all.iter().map(|one| {
            let mut entry = json_of(one);
            let place = loaded.as_ref().filter(|_| narrow::is_too_narrow(one));
            if let Some(at) = place.and_then(|board| narrow::place_of(board, one)) {
                entry["at"] = point_json(at);
            }
            entry
        });
        placed.collect()
    };
    let (old, now) = (findings(before), findings(after));
    // The same objects break the same rule, or a finding of the same text is
    // at the same place: files without uuids get new ones on every load.
    let (old, new) = unmatched(old, now.clone(), |one| by_uuid(one));
    let (gone, new) = unmatched(old, new, |one| by_place(one));
    let (open, open_now) = (missing(before), missing(after));
    let mut unrouted = json!({"before": open.len(), "after": open_now.len()});
    let lost = open_now.len() > open.len();
    if lost {
        // With as many as before they can still be others, because KiCad
        // chooses anew what it would connect.
        let (open, open_now) = unmatched(open, open_now, |one| by_uuid(one));
        let new = unmatched(open, open_now, |one| by_place(one)).1;
        unrouted["appeared"] = new.iter().map(json_of).collect();
    }
    let is_error = |one: &&Violation| one.severity == Severity::Error;
    let errors = new.iter().copied().filter(is_error).count();
    let is_new = |one: &&Violation| new.iter().any(|own| std::ptr::eq(*own, *one));
    let stayed = now.into_iter().filter(|one| is_error(one) && !is_new(one));
    let stayed: Vec<&Violation> = stayed.collect();
    json!({
        "ok": errors == 0 && !lost,
        "errors": errors,
        "appeared": placed(&new),
        "gone": gone.iter().map(json_of).collect::<Vec<_>>(),
        "stayed": {
            "errors": stayed.len(),
            "first": placed(&stayed[..stayed.len().min(STAYED)]),
        },
        "unrouted": unrouted,
        "total": total(before, after),
    })
}

fn missing(all: &[Violation]) -> Vec<&Violation> {
    let missing = all.iter().filter(|one| one.kind == UNCONNECTED);
    missing.collect()
}

/// What is no missing connection, and what nobody has excluded.
fn findings(all: &[Violation]) -> Vec<&Violation> {
    let counts = |one: &&Violation| one.kind != UNCONNECTED && one.severity != Severity::Exclusion;
    all.iter().filter(counts).collect()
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

/// As many errors from before are listed. A board in the middle of the work can
/// have hundreds.
const STAYED: usize = 10;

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

pub(crate) fn violation_json(violation: &Violation, changes: &BTreeMap<String, u32>) -> Value {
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
        let places = |entries: &Value| -> Vec<Value> {
            let entries = entries.as_array().unwrap().iter();
            entries.map(|own| own["items"][0]["at"].clone()).collect()
        };
        let changed = |violations: &[Violation]| DraftFindings {
            violations: violations.to_vec(),
            changes: [(own.to_string(), 7)].into(),
            loaded: None,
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
        // The one of the two that is left, and no warning.
        let stayed = &answer["stayed"];
        assert_eq!(
            (&stayed["errors"], places(&stayed["first"])),
            (&json!(1), vec![json!([1.0, 0.0])])
        );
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
        // Many are counted, and the first are shown.
        let many: Vec<Violation> = (0..12)
            .map(|x| {
                finding(
                    "clearance",
                    Severity::Error,
                    &[("Pad 1", "a", f64::from(x))],
                )
            })
            .collect();
        let stayed = &difference(&many, &changed(&many))["stayed"];
        assert_eq!(stayed["errors"], 12);
        assert_eq!(places(&stayed["first"]).len(), STAYED);
    }

    /// KiCad that moves everything new to another net and does not say so.
    struct Renames;

    impl DraftChecker for Renames {
        fn drc_with(&self, _: &Path, items: &[&DraftItem], _: &OwnRules) -> Result<DraftFindings> {
            use super::super::draft::tests::draft;
            let mut loaded = draft().as_board().as_ref().clone();
            let mut changes = BTreeMap::new();
            // The two tracks of the file stand for what was added.
            for (item, copper) in items.iter().zip(&mut loaded.copper) {
                copper.id = format!("new-{}", item.id);
                changes.insert(copper.id.clone(), item.id);
            }
            Ok(DraftFindings {
                changes,
                loaded: Some(loaded),
                ..DraftFindings::default()
            })
        }
    }

    #[test]
    fn copper_that_kicad_gave_another_net_is_an_error() {
        use super::super::draft::tests::{draft, track};
        let changed = |net| {
            let mut draft = draft();
            let points = [(-8.0, -4.0), (8.0, -4.0)];
            draft.add(net, &track("F.Cu", &points), false).unwrap();
            verify(&Renames, Path::new("b"), &draft, None).unwrap().1
        };
        let answer = changed("GND");
        assert_eq!(answer["ok"], false, "{answer}");
        let entry = &answer["netChanged"][0];
        assert_eq!(
            (&entry["change"], &entry["net"], &entry["became"]),
            (&json!(1), &json!("GND"), &json!("SDA"))
        );
        let same = changed("SDA");
        assert_eq!(
            (&same["ok"], &same["netChanged"]),
            (&json!(true), &json!([]))
        );
    }

    /// KiCad that finds nothing, as with a track laid across another net.
    struct Silent;

    impl DraftChecker for Silent {
        fn drc_with(&self, _: &Path, _: &[&DraftItem], _: &OwnRules) -> Result<DraftFindings> {
            Ok(DraftFindings::default())
        }
    }

    #[test]
    fn a_part_that_kicads_api_cannot_move_is_named_before_apply() {
        use super::super::draft::tests::{at, draft};
        use super::super::MoveTo;
        use pcbcraft_domain::geometry::Snag;
        let mut board = (**draft().board()).clone();
        board.footprints[0].snags = vec![Snag::TextBox];
        board.footprints[1].snags = vec![Snag::Group];
        let empty = Draft::new(board.into(), std::sync::Arc::clone(&draft().rules));
        let stuck = |reference: &str, rotation: f64| {
            let mut draft = empty.clone();
            let to = MoveTo::at(at(-5.0, -5.0)).rotated(rotation);
            let moved = draft.move_part(reference, to, false).unwrap();
            assert_eq!(moved["added"], true, "it keeps the rules: {moved}");
            let answer = verify(&Silent, Path::new("b"), &draft, None).unwrap().1;
            let summary = draft.summary(None).unwrap();
            assert_eq!(summary["parts"][0]["stuck"], moved["stuck"]);
            assert_eq!(answer["keepsRules"], true, "{answer}");
            assert_eq!(answer["ok"], moved["stuck"].is_null(), "{answer}");
            (moved["stuck"].clone(), answer["stuck"].clone())
        };
        let group = json!(Snag::Group.as_str());
        let entry = json!([{"change": 1, "ref": "R2", "why": group}]);
        assert_eq!(stuck("R2", 0.0), (group, entry));
        assert_eq!(stuck("R1", 90.0), (Value::Null, json!([])));
        assert_eq!(stuck("R1", 45.0).0, json!(Snag::TextBox.as_str()));
    }

    /// KiCad that finds one place too close as soon as a rule is stricter.
    struct Strict;

    impl DraftChecker for Strict {
        fn drc_with(&self, _: &Path, _: &[&DraftItem], own: &OwnRules) -> Result<DraftFindings> {
            let found = finding("hole_clearance", Severity::Error, &[("Via", "old", 1.0)]);
            Ok(DraftFindings {
                violations: own.minimums().iter().map(|_| found.clone()).collect(),
                ..DraftFindings::default()
            })
        }
    }

    #[test]
    fn a_draft_with_other_rules_is_checked_by_them_and_the_board_by_those_of_the_project() {
        let plain = super::super::draft::tests::draft();
        let mut own = OwnRules::default();
        own.set("min_hole_clearance", 0.4).unwrap();
        let board = std::sync::Arc::clone(plain.board());
        let draft = Draft::with_rules(board, std::sync::Arc::clone(plain.rules()), own).unwrap();
        // It has no changes, but something to ask.
        let answer = verify(&Strict, Path::new("b"), &draft, None).unwrap().1;
        assert_eq!(answer["ok"], false, "{answer}");
        assert_eq!(answer["appeared"][0]["rule"], "hole_clearance");
        assert_eq!(answer["ownRules"][0]["mm"], 0.4);
        assert_eq!(answer["total"]["before"], 0);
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

//! What the DRC says about a panel and does not say about its boards, copy by
//! copy.

use std::collections::{BTreeMap, BTreeSet, HashMap};

use pcbcraft_domain::geometry::Point;
use pcbcraft_domain::panel::{Copy, Names, Panel};
use pcbcraft_domain::validate::{Severity, Violation, ViolationItem};
use serde_json::{json, Value};

use crate::ports::{MadePanel, Origin, PanelSource};

/// KiCad lists no more of one kind.
const MOST_OF_A_KIND: usize = 199;
/// So many findings are in an answer.
const LISTED: usize = 20;

pub(super) struct Findings {
    pub errors: usize,
    pub json: Value,
}

struct New<'a> {
    violation: &'a Violation,
    copies: BTreeSet<usize>,
}

pub(super) fn compared(sources: &[PanelSource], panel: &Panel, made: &MadePanel) -> Findings {
    let by_number: HashMap<usize, &Copy> = panel
        .copies
        .iter()
        .map(|copy| (copy.number, copy))
        .collect();
    // How often each copy has used a finding of the board.
    let mut used: HashMap<(usize, String), usize> = HashMap::new();
    let mut new: BTreeMap<(usize, String), New> = BTreeMap::new();
    let mut full: BTreeSet<&str> = BTreeSet::new();
    let mut on_panel = 0;
    for (board, (source, violations)) in sources.iter().zip(&made.violations).enumerate() {
        let own = Known::of(source);
        let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
        for violation in violations {
            *kinds.entry(&violation.kind).or_default() += 1;
            let origins: Vec<Option<&Origin>> = violation
                .items
                .iter()
                .map(|item| made.origins.get(item.uuid.as_ref()?))
                .collect();
            let copies: BTreeSet<usize> = origins
                .iter()
                .filter_map(|origin| match origin {
                    Some(Origin::Copy { number, .. }) => Some(*number),
                    _ => None,
                })
                .collect();
            // Each board is measured by its own rules, and what is beside them by
            // those of the first one.
            let first = copies.first().and_then(|number| by_number.get(number));
            if first.map_or(0, |copy| copy.board) != board {
                continue;
            }
            on_panel += 1;
            if violation.severity == Severity::Exclusion {
                continue;
            }
            let mut ids = by_origin(violation, &origins, &source.nets);
            if let Some(copy) = first.filter(|_| copies.len() == 1) {
                // Things without ids on the board, like teardrops, are found by
                // their places.
                let key = match own.0.contains_key(&ids) {
                    true => Some(ids.clone()),
                    false => place_key(violation, |at| copy.on_board(at)),
                };
                let count = key.as_ref().and_then(|key| own.0.get(key));
                if let (Some(key), Some(count)) = (key, count) {
                    let used = used.entry((copy.number, key)).or_default();
                    *used += 1;
                    if *used <= *count {
                        continue;
                    }
                }
            }
            if copies.len() > 1 {
                ids.push_str(" between copies");
            }
            // The same one in each copy is one entry.
            let found = new.entry((board, ids)).or_insert_with(|| New {
                violation,
                copies: BTreeSet::new(),
            });
            found.copies.extend(copies);
        }
        let own = kinds.into_iter();
        let own = own.filter(|(_, count)| *count >= MOST_OF_A_KIND);
        full.extend(own.map(|(kind, _)| kind));
    }
    let mut new: Vec<New> = new.into_values().collect();
    new.sort_by_key(|own| own.violation.severity != Severity::Error);
    let is_error = |own: &&New| own.violation.severity == Severity::Error;
    let errors = new.iter().filter(is_error).count();
    let listed = new.iter().take(LISTED);
    let mut json = json!({
        "errors": errors,
        "warnings": new.len() - errors,
        "new": listed.map(|own| own.json(panel.names)).collect::<Vec<_>>(),
        "onBoard": sources.iter().map(|own| own.violations.len()).sum::<usize>(),
        "onPanel": on_panel,
    });
    if new.len() > LISTED {
        json["notListed"] = json!(new.len() - LISTED);
    }
    if !full.is_empty() {
        let full: Vec<&str> = full.into_iter().collect();
        json["cutOff"] = json!(format!(
            "KiCad stops at {MOST_OF_A_KIND} findings of a kind, so there can be new ones of {} that are not here",
            full.join(", ")
        ));
    }
    Findings { errors, json }
}

/// The findings about the board, each under its ids and under its places, with
/// how often it is there.
struct Known(HashMap<String, usize>);

impl Known {
    fn of(source: &PanelSource) -> Self {
        let mut counts: HashMap<String, usize> = HashMap::new();
        for violation in &source.violations {
            let id_of = |item: &ViolationItem| {
                let id = item.uuid.clone().unwrap_or_default();
                match source.edges.contains(&id) {
                    true => EDGE.to_string(),
                    false => id,
                }
            };
            let ids = violation.items.iter().map(id_of).collect();
            let place = place_key(violation, |at| at);
            let ids = id_key(violation, ids, &source.nets);
            for key in [Some(ids), place].into_iter().flatten() {
                // An edge of the board is several ones in the panel.
                let step = if key.contains(EDGE) {
                    usize::MAX / 2
                } else {
                    1
                };
                let count = counts.entry(key).or_default();
                *count = count.saturating_add(step);
            }
        }
        Self(counts)
    }
}

const EDGE: &str = "Edge.Cuts";

fn by_origin(
    violation: &Violation,
    origins: &[Option<&Origin>],
    nets: &HashMap<String, String>,
) -> String {
    let ids = violation
        .items
        .iter()
        .zip(origins)
        .map(|(item, origin)| match origin {
            Some(Origin::Copy { id, .. }) => id.clone(),
            Some(Origin::Edge) => EDGE.to_string(),
            None => item.uuid.clone().unwrap_or_default(),
        });
    id_key(violation, ids.collect(), nets)
}

fn id_key(violation: &Violation, mut ids: Vec<String>, nets: &HashMap<String, String>) -> String {
    // KiCad names any two ends of a missing connection, and others the next time.
    // Only how many a net has says something.
    if violation.kind == "unconnected_items" {
        if let Some(net) = ids.iter().find_map(|id| nets.get(id)) {
            return format!("{} of {net}", violation.kind);
        }
    }
    ids.sort_unstable();
    format!("{} {}", kind(violation), ids.join(" "))
}

/// KiCad finds two pieces of copper that touch in one of two ways, whichever it
/// tries first.
fn kind(violation: &Violation) -> &str {
    match violation.kind.as_str() {
        "shorting_items" => "clearance",
        kind => kind,
    }
}

/// The places of what a finding is about. `on_board` leads from a copy back to
/// the board.
fn place_key(violation: &Violation, on_board: impl Fn(Point) -> Point) -> Option<String> {
    let places = violation.items.iter().map(|item| {
        // Without -0.000.
        let round = |mm: f64| (mm * 1e3).round() / 1e3 + 0.0;
        let at = on_board(Point::new(item.x_mm?, item.y_mm?));
        Some(format!("{:.3},{:.3}", round(at.x), round(at.y)))
    });
    let mut places = places.collect::<Option<Vec<_>>>()?;
    places.sort_unstable();
    (!places.is_empty()).then(|| format!("{} at {}", kind(violation), places.join(" ")))
}

impl New<'_> {
    fn json(&self, names: Names) -> Value {
        let own = self.violation;
        let items = own.items.iter().map(|item| {
            let mut json = json!({"what": item.description});
            if let (Some(x), Some(y)) = (item.x_mm, item.y_mm) {
                json["at"] = json!({"x": x, "y": y});
            }
            json
        });
        let copies = self.copies.iter().map(|number| names.copy(*number));
        json!({
            "rule": own.kind,
            "severity": own.severity,
            "message": own.description,
            "copies": copies.collect::<Vec<_>>(),
            "items": items.collect::<Vec<_>>(),
        })
    }
}

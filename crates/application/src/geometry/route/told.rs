//! What a run did to a draft, for its answer.

use std::collections::{BTreeMap, BTreeSet};

use pcbcraft_domain::geometry::Change;
use serde_json::{json, Value};

use super::super::draft::{length, Draft, DraftItem};
use super::super::dump::round_mm;

/// A net that is made anew may well become so much shorter.
const LEAST_MM: f64 = 0.5;

/// A draft with all that came to it, and what it had before.
pub(super) struct Since<'a> {
    draft: &'a Draft,
    before: &'a [DraftItem],
    first: u32,
}

/// The net of a track or a via, and how long it is.
fn copper(change: &Change) -> Option<(&str, f64)> {
    match change {
        Change::Track { net, points, .. } => Some((net, length(points))),
        Change::Via { net, .. } => Some((net, 0.0)),
        _ => None,
    }
}

impl Draft {
    /// The changes from `first` on, where `before` are those that it had.
    pub(super) fn since<'a>(&'a self, before: &'a [DraftItem], first: u32) -> Since<'a> {
        Since {
            draft: self,
            before,
            first,
        }
    }
}

impl<'a> Since<'a> {
    fn new_items(&self) -> impl Iterator<Item = &'a DraftItem> + use<'a> {
        let first = self.first;
        self.draft.items.iter().filter(move |item| item.id >= first)
    }

    /// The changes that gave way.
    fn dropped(&self) -> impl Iterator<Item = &'a DraftItem> + use<'a> {
        let now: BTreeSet<u32> = self.draft.items.iter().map(|item| item.id).collect();
        self.before
            .iter()
            .filter(move |item| !now.contains(&item.id))
    }

    /// Tracks and vias that are no longer where they were, by net, and how long
    /// they are together.
    fn gone(&self) -> BTreeMap<&'a str, f64> {
        let mut gone: BTreeMap<&str, f64> = BTreeMap::new();
        let base = self.draft.base();
        for item in self.new_items() {
            let Change::Unroute { ids } = &item.change else {
                continue;
            };
            let ids = ids.iter().map(String::as_str).collect();
            for index in self.draft.copper_of(&ids) {
                if let Some(net) = base.copper_net(index) {
                    *gone.entry(net).or_default() += base.copper[index].length_mm;
                }
            }
        }
        // What came back to its place has another number.
        let is_back = |own: &Change| self.new_items().any(|item| item.change == *own);
        for item in self.dropped().filter(|item| !is_back(&item.change)) {
            if let Some((net, long)) = copper(&item.change) {
                *gone.entry(net).or_default() += long;
            }
        }
        gone
    }

    /// The nets with less track than before, and how much less. They are connected
    /// all the same, so a second way of a supply can be gone, or the end of a track
    /// that leads nowhere.
    pub fn shorter(&self) -> BTreeMap<String, f64> {
        let mut shorter = self.gone();
        for (net, long) in self.new_items().filter_map(|item| copper(&item.change)) {
            if let Some(less) = shorter.get_mut(net) {
                *less -= long;
            }
        }
        shorter.retain(|_, less| *less > LEAST_MM);
        let shorter = shorter.into_iter();
        shorter.map(|(net, less)| (net.to_string(), less)).collect()
    }

    pub fn json(&self) -> Value {
        let (mut total, mut vias) = (0.0, 0);
        let mut widths: BTreeMap<String, f64> = BTreeMap::new();
        for item in self.new_items() {
            match &item.change {
                Change::Track { points, width, .. } => {
                    total += length(points);
                    *widths.entry(width.to_string()).or_default() += length(points);
                }
                Change::Via { .. } => vias += 1,
                _ => {}
            }
        }
        let widths = widths.into_iter();
        let widths: BTreeMap<_, _> = widths
            .map(|(width, length)| (width, round_mm(length)))
            .collect();
        let shorter = self.shorter().into_iter();
        let shorter = shorter.map(|(net, less)| json!({ "net": net, "byMm": round_mm(less) }));
        let ids = |items: &mut dyn Iterator<Item = &DraftItem>| -> Vec<u32> {
            items.map(|item| item.id).collect()
        };
        json!({
            "unit": "mm",
            "lengthMm": round_mm(total),
            "vias": vias,
            "widthsMm": widths,
            "added": self.new_items().next().is_some(),
            "ids": ids(&mut self.new_items()),
            "moved": self.gone().into_keys().collect::<Vec<_>>(),
            "dropped": ids(&mut self.dropped()),
            "shorter": shorter.collect::<Vec<_>>(),
        })
    }
}

//! Moves of a draft that KiCad's API cannot make.

use pcbcraft_domain::geometry::{Change, Placement};
use serde_json::{json, Value};

use super::draft::Draft;

impl Draft {
    /// Why a part cannot be brought to a place through KiCad's API.
    pub(crate) fn stuck(&self, reference: &str, to: Placement) -> Option<&'static str> {
        let mut parts = self.base.footprints.iter();
        let part = parts.find(|part| part.reference == reference)?;
        let from = part.placement();
        let mut snags = part.snags.iter();
        let snag = snags.find(|snag| snag.stops(from, to))?;
        Some(snag.as_str())
    }

    /// The moves that `apply` will refuse for that reason.
    pub(super) fn stuck_json(&self) -> Vec<Value> {
        let items = self.items().into_iter();
        let stuck = items.filter_map(|item| match &item.change {
            Change::Move { reference, to } => {
                let why = self.stuck(reference, *to)?;
                Some(json!({"change": item.id, "ref": reference, "why": why}))
            }
            _ => None,
        });
        stuck.collect()
    }
}

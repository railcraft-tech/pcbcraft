//! What of a draft KiCad's API cannot do to a part.

use pcbcraft_domain::geometry::{Change, Placement, Snag};
use serde_json::{json, Value};

use super::draft::Draft;

impl Draft {
    /// Why a part cannot be brought to a place through KiCad's API.
    pub(crate) fn stuck(&self, reference: &str, to: Placement) -> Option<&'static str> {
        self.snag(reference, to, true).map(Snag::as_str)
    }

    /// Why a part does not come back through KiCad's API as it was, even when it
    /// stays where it is.
    pub(crate) fn damaged(&self, reference: &str) -> Option<&'static str> {
        self.stuck(reference, self.home(reference))
    }

    /// What stops a part on its way through KiCad's API, or in the text of the
    /// file.
    pub(crate) fn snag(&self, reference: &str, to: Placement, in_kicad: bool) -> Option<Snag> {
        let mut parts = self.base.footprints.iter();
        let part = parts.find(|part| part.reference == reference)?;
        let from = part.placement();
        let mut snags = part.snags.iter().copied();
        snags.find(|snag| {
            if in_kicad {
                snag.stops(from, to)
            } else {
                snag.stops_in_file(from, to)
            }
        })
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

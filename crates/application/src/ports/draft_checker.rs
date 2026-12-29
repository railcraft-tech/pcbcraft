use std::collections::BTreeMap;
use std::path::Path;

use pcbcraft_domain::geometry::{BoardGeometry, OwnRules};
use pcbcraft_domain::validate::Violation;

use crate::geometry::DraftItem;

/// Asks KiCad about a board with proposed changes on it. The project's own
/// files stay as they are: the changes go into a copy.
pub trait DraftChecker: Sync {
    /// The DRC findings of `board` with `items` applied, or of the board as it
    /// is when there are none. The rules are those of the project but for the
    /// ones in `own`.
    fn drc_with(
        &self,
        board: &Path,
        items: &[&DraftItem],
        own: &OwnRules,
    ) -> anyhow::Result<DraftFindings>;
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct DraftFindings {
    pub violations: Vec<Violation>,
    /// The change behind each uuid of the copy that a change added or moved.
    pub changes: BTreeMap<String, u32>,
    /// The board as KiCad had it for the check: with the nets it gave the
    /// copper, and with the zones filled again.
    pub loaded: Option<BoardGeometry>,
}

use std::path::Path;

use anyhow::Result;
use pcbcraft_domain::net_class::{NetClass, NetClassRef, NetClassTable};

/// Net classes kept in a project file.
pub trait NetClassStore {
    fn read(&self, project: &Path) -> Result<NetClassTable>;
    /// Writes every field `class` sets. A new name is appended; an existing
    /// class keeps the fields `class` leaves unset.
    fn upsert(&self, project: &Path, class: &NetClass) -> Result<()>;
    /// Appends one `netclass_patterns` entry per pattern, pointing at `class`.
    fn add_patterns(&self, project: &Path, class: &str, patterns: &[String]) -> Result<()>;
    /// Removes the class. With `with_references`, also the patterns and
    /// assignments that name it, which are returned.
    fn remove(&self, project: &Path, name: &str, with_references: bool)
        -> Result<Vec<NetClassRef>>;
}

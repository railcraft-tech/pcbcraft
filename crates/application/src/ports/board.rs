use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use pcbcraft_domain::geometry::{BoardGeometry, TrackLayout};

/// Boards are shared: one run asks for the same board from several validators.
pub trait BoardSource {
    fn load(&self, project: &Path) -> Result<Arc<BoardGeometry>>;
    fn tracks(&self, project: &Path) -> Result<Arc<TrackLayout>>;
}

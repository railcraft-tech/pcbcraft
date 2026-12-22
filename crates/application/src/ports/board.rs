use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use pcbcraft_domain::geometry::{BoardFacts, BoardGeometry, TrackLayout};

/// Boards are shared: one run asks for the same board from several validators.
pub trait BoardSource {
    fn load(&self, project: &Path) -> Result<Arc<BoardGeometry>>;
    fn tracks(&self, project: &Path) -> Result<Arc<TrackLayout>>;
    /// The stackup and the zones without copper. A source that knows neither says nothing.
    fn facts(&self, _project: &Path) -> Result<Arc<BoardFacts>> {
        Ok(Arc::default())
    }
}

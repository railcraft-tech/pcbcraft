use std::path::Path;
use std::sync::Arc;

use anyhow::Result;
use pcbcraft_domain::footprint::Footprint;
use pcbcraft_domain::geometry::{BoardFacts, BoardGeometry, ClearanceRules, TrackLayout};

/// Boards are shared: one run asks for the same board from several validators.
pub trait BoardSource {
    fn load(&self, project: &Path) -> Result<Arc<BoardGeometry>>;
    fn tracks(&self, project: &Path) -> Result<Arc<TrackLayout>>;
    /// The stackup and the zones without copper. A source that knows neither says nothing.
    fn facts(&self, _project: &Path) -> Result<Arc<BoardFacts>> {
        Ok(Arc::default())
    }
    /// The footprints as they are drawn, with the pin types of their pads.
    fn footprints(&self, _project: &Path) -> Result<Arc<Vec<Footprint>>> {
        Ok(Arc::default())
    }
    /// The clearances and sizes that the project asks for. `load` leaves them
    /// out. None when the project has no rules that can be read.
    fn rules(&self, _project: &Path) -> Result<Option<Arc<ClearanceRules>>> {
        Ok(None)
    }
}

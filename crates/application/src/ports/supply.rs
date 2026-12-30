use std::path::Path;

use pcbcraft_domain::parts::Supplier;

/// A part number of one symbol.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UsedPart {
    pub reference: String,
    pub supplier: Supplier,
    pub part_id: String,
    /// The spare parts, as they are written in the symbol. Only LCSC has them.
    pub fallback: String,
}

/// Part numbers taken from the schematic.
pub trait UsedParts {
    /// One entry for each number of each symbol that is ordered: that is fitted
    /// and in the BOM, in the variant when there is one.
    fn list(&self, project: &Path, variant: Option<&str>) -> anyhow::Result<Vec<UsedPart>>;
}

/// Live stock for one catalog id. `Ok(None)` means the catalog returned no quantity.
pub trait PartStock {
    fn lookup(&self, supplier: Supplier, part_id: &str) -> anyhow::Result<Option<u64>>;
}

use std::collections::BTreeMap;
use std::path::Path;

/// One placed schematic symbol, including a power symbol and each hierarchical instance.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SchematicSymbol {
    pub reference: String,
    pub value: String,
    /// Its symbol in the library, such as `Device:D_TVS`.
    pub symbol: String,
    /// Sheet file name, such as `mcp-buttons.kicad_sch`.
    pub sheet: String,
    /// Instance path. Empty when the symbol has no `(instances)` block.
    pub path: String,
    pub uuid: String,
    /// Names of its pins by their numbers, those of every unit.
    pub pins: BTreeMap<String, String>,
}

/// References read from the schematic files. This does not load the board or the netlist.
pub trait SchematicSymbols {
    fn symbols(&self, project: &Path) -> anyhow::Result<Vec<SchematicSymbol>>;
}

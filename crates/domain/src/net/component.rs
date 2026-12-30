use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Component {
    pub reference: String,
    pub symbol: String,
    pub value: String,
    pub footprint: String,
    pub description: String,
    pub lcsc: Option<String>,
    /// The spare parts, as they are written in the symbol.
    pub lcsc_fallback: Option<String>,
    pub pcbway: Option<String>,
    pub dnp: bool,
    /// KiCad `(in_bom yes|no)`. Missing flag means yes.
    pub in_bom: bool,
    /// KiCad `(in_pos_files yes|no)`. Missing flag means yes.
    pub in_pos_files: bool,
}

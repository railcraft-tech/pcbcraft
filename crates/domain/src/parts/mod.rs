mod attributes;
mod fallback;
mod lcsc;
mod offer;
mod pcbway;
mod search;
mod supplier;
mod units;

/// Symbol fields that hold the LCSC number, the first filled one wins.
pub const LCSC_FIELDS: [&str; 4] = ["LCSC", "LCSC Part #", "LCSC Part Number", "LCSC Part"];

pub use attributes::{
    add_param, parse_product_attributes, parse_product_attributes_text, AttrError,
    ProductAttributes,
};
pub use fallback::{fallback_numbers, lcsc_number, FallbackChoice, LCSC_FALLBACK_FIELD};
pub use lcsc::{
    attribute_quantity, keyword as lcsc_keyword, matches as lcsc_matches, tolerance_window,
    LcscQuery,
};
pub use offer::{ElecParam, PartRecord};
pub use pcbway::{matches as pcbway_matches, PcbwayQuery};
pub use search::{parse_spec, Item, Query, SpecError, SpecFile, SupplierCatalog};
pub use supplier::Supplier;
pub use units::{parse_quantity, schematic_ohms, Dimension, Quantity};

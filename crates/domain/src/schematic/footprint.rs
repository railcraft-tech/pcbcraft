//! Footprints, as far as a schematic has to know them.

use std::collections::BTreeSet;

use super::symbol::{LibPin, LibSymbol};
use crate::names::natural;

/// A footprint of a library.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct LibFootprint {
    /// `Library:Name`.
    pub id: String,
    pub description: String,
    /// The numbers of its pads. Several pads can have the same.
    pub pads: BTreeSet<String>,
}

impl LibFootprint {
    /// The pins of a symbol that find no pad with their number, so they would
    /// stay open on the board.
    pub fn pins_without_pad(&self, lib: &LibSymbol) -> Vec<String> {
        let numbers = lib.pins.iter().flat_map(LibPin::numbers);
        let has_none = |number: &String| !number.is_empty() && !self.pads.contains(number);
        let missing: BTreeSet<String> = numbers.filter(has_none).collect();
        let mut missing: Vec<String> = missing.into_iter().collect();
        missing.sort_by_cached_key(|number| natural(number));
        missing
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schematic::test_sheet::part;

    #[test]
    fn a_pin_needs_a_pad_with_its_number() {
        let footprint = |pads: &[&str]| LibFootprint {
            pads: pads.iter().map(|pad| pad.to_string()).collect(),
            ..LibFootprint::default()
        };
        let mut lib = part("Device:R", &["1"], &[]);
        let mut without = |number: &str, pads: &[&str]| {
            lib.pins[0].number = number.to_string();
            footprint(pads).pins_without_pad(&lib)
        };
        assert!(without("1", &["1", "2", "MP"]).is_empty());
        assert_eq!(without("A", &["1", "2"]), ["A"]);
        // One pin that stands for several.
        assert_eq!(without("[2,9-11]", &["1", "2", "10"]), ["9", "11"]);
        // KiCad complains about a pin without a number itself.
        assert!(without("", &["1"]).is_empty());
    }
}

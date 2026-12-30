//! Whether the BOM and the CPL are about the same parts. JLCPCB orders from the
//! first and places from the second, so a part in only one of them is bought
//! and left off, or has nothing to place.

use std::collections::BTreeMap;

use anyhow::{Context, Result};
use pcbcraft_domain::cpl::parse_bom;
use pcbcraft_domain::names::natural;
use pcbcraft_domain::parts::LCSC_FIELDS;

use super::bom::designators;
use super::cpl::is_fiducial;

/// What the BOM and the CPL say about different parts. The names are sorted.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ListComparison {
    /// Placed and in the BOM, but nobody says which part it is.
    pub without_number: Vec<String>,
    pub not_in_bom: Vec<String>,
    /// Ordered by its number, and not placed.
    pub not_placed: Vec<String>,
    /// In the BOM without a number, and not placed: neither bought nor placed,
    /// such as a connector that is soldered by hand.
    pub by_hand: Vec<String>,
}

impl ListComparison {
    /// `positions` is a CPL or a position file of KiCad. A BOM from elsewhere
    /// that has other columns cannot be compared.
    pub fn of(bom: &str, positions: &str) -> Result<Option<Self>> {
        let Some(ordered) = names(bom, "Designator")? else {
            return Ok(None);
        };
        let Ok((numbers, _)) = parse_bom(bom) else {
            return Ok(None);
        };
        let placed = match names(positions, "Designator")? {
            Some(placed) => placed,
            None => names(positions, "Ref")?.context("the positions have no designators")?,
        };
        let mut found = Self::default();
        for (key, name) in &placed {
            match (ordered.contains_key(key), numbers.contains_key(&key.1)) {
                (false, _) => found.not_in_bom.push(name.clone()),
                (true, false) => found.without_number.push(name.clone()),
                (true, true) => {}
            }
        }
        for (key, name) in &ordered {
            match (placed.contains_key(key), numbers.contains_key(&key.1)) {
                (true, _) => {}
                (false, true) => found.not_placed.push(name.clone()),
                (false, false) => found.by_hand.push(name.clone()),
            }
        }
        Ok(Some(found))
    }

    pub fn is_match(&self) -> bool {
        [&self.without_number, &self.not_in_bom, &self.not_placed]
            .iter()
            .all(|parts| parts.is_empty())
    }
}

impl std::fmt::Display for ListComparison {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if !self.is_match() {
            writeln!(f, "the BOM and the CPL do not match:")?;
        }
        let fields = LCSC_FIELDS.join(", ");
        let nameless = format!("placed, but without an LCSC number (field {fields})");
        for (parts, text) in [
            (&self.without_number, nameless.as_str()),
            (&self.not_in_bom, "placed, but not in the BOM"),
            (
                &self.not_placed,
                "ordered, but not placed (excluded from position files, or not on the board)",
            ),
        ] {
            if !parts.is_empty() {
                writeln!(f, "  {text}: {}", parts.join(" "))?;
            }
        }
        if !self.by_hand.is_empty() {
            let parts = self.by_hand.join(" ");
            writeln!(f, "neither ordered nor placed, for your own hands: {parts}")?;
        }
        Ok(())
    }
}

/// A name in the order that people expect, and in upper case.
type Key = (Vec<(String, u64)>, String);

/// The names in a column, or `None` when there is no such column.
fn names(csv_text: &str, column: &str) -> Result<Option<BTreeMap<Key, String>>> {
    let text = csv_text.trim_start_matches('\u{feff}');
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        .from_reader(text.as_bytes());
    let headers = reader.headers()?.clone();
    let Some(column) = headers.iter().position(|name| name == column) else {
        return Ok(None);
    };
    let mut found = BTreeMap::new();
    for record in reader.records() {
        let record = record?;
        let parts = designators(record.get(column).unwrap_or(""));
        for name in parts.filter(|name| !is_fiducial(name)) {
            let key = name.to_ascii_uppercase();
            found.insert((natural(&key), key), name);
        }
    }
    Ok(Some(found))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOM: &str = "Designator,Comment,LCSC Part #\n\"R10,R2,R1\",1k,C1\nJ1,USB,C2\nJ2,Pad,\nJ3,Pad,\nFID1,x,\n";

    #[test]
    fn a_part_in_only_one_list_is_a_mismatch_and_named() {
        let cpl = "Designator,Mid X\nR1,1\nR2,2\nR10,2\nU9,3\nJ2,3\nFP1,1\n";
        let found = ListComparison::of(BOM, cpl).unwrap().unwrap();
        assert!(!found.is_match());
        assert_eq!(
            found.to_string(),
            "the BOM and the CPL do not match:\n  \
             placed, but without an LCSC number (field LCSC, LCSC Part #, LCSC Part Number, LCSC Part): J2\n  \
             placed, but not in the BOM: U9\n  \
             ordered, but not placed (excluded from position files, or not on the board): J1\n\
             neither ordered nor placed, for your own hands: J3\n"
        );
    }

    #[test]
    fn a_part_for_the_own_hands_is_no_mismatch() {
        let positions = "Ref,Val,PosX\nR10,1k,1\nR1,1k,1\nR2,1k,1\nJ1,USB,2\n";
        let found = ListComparison::of(BOM, positions).unwrap().unwrap();
        assert!(found.is_match());
        assert_eq!(found.by_hand, ["J2", "J3"]);
    }

    #[test]
    fn a_bom_with_other_columns_is_not_compared() {
        let cpl = "Designator,Mid X\nR1,1\n";
        assert_eq!(ListComparison::of("Part,LCSC\nR1,C1\n", cpl).unwrap(), None);
    }
}

//! Variants of a design, as KiCad 10 has them: one board that is fitted in
//! several ways. The usual way has no name.

use std::collections::BTreeMap;

use anyhow::{ensure, Result};

use crate::names::unknown;

/// The board has one part with one name for all variants, so these are the same
/// in each of them, whatever a file says.
pub const SAME_IN_VARIANTS: [&str; 2] = ["Reference", "Footprint"];

/// A variant as a design lists it.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Variant {
    pub name: String,
    pub description: String,
}

/// What is not as usual for a part in one variant.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Variation {
    pub variant: String,
    /// Do not fit it.
    pub dnp: Option<bool>,
    pub in_bom: Option<bool>,
    pub on_board: Option<bool>,
    pub in_pos: Option<bool>,
    pub in_simulation: Option<bool>,
    /// Other values for fields that the part has.
    pub fields: BTreeMap<String, String>,
}

/// Whether a part is fitted, and in which lists and files it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Fitting {
    /// Do not fit it.
    pub dnp: bool,
    pub in_bom: bool,
    pub on_board: bool,
    pub in_pos: bool,
}

impl Default for Fitting {
    fn default() -> Self {
        Self {
            dnp: false,
            in_bom: true,
            on_board: true,
            in_pos: true,
        }
    }
}

impl Fitting {
    /// As it is in a variant.
    pub fn varied(self, own: &Variation) -> Self {
        Self {
            dnp: own.dnp.unwrap_or(self.dnp),
            in_bom: own.in_bom.unwrap_or(self.in_bom),
            on_board: own.on_board.unwrap_or(self.on_board),
            in_pos: own.in_pos.unwrap_or(self.in_pos),
        }
    }

    /// Of something on a sheet. KiCad's sheets say nothing about position files.
    pub fn on_sheet(self, sheet: Self) -> Self {
        Self {
            dnp: self.dnp || sheet.dnp,
            in_bom: self.in_bom && sheet.in_bom,
            on_board: self.on_board && sheet.on_board,
            in_pos: self.in_pos,
        }
    }
}

impl Variation {
    pub fn new(variant: &str) -> Self {
        Self {
            variant: variant.to_string(),
            ..Self::default()
        }
    }

    /// Whether the part is as usual in this variant.
    pub fn is_empty(&self) -> bool {
        let Self {
            variant: _,
            dnp,
            in_bom,
            on_board,
            in_pos,
            in_simulation,
            fields,
        } = self;
        let marks = [dnp, in_bom, on_board, in_pos, in_simulation];
        marks.iter().all(|mark| mark.is_none()) && fields.is_empty()
    }

    pub fn set(&mut self, own: Fitting) {
        self.dnp = Some(own.dnp);
        self.in_bom = Some(own.in_bom);
        self.on_board = Some(own.on_board);
        self.in_pos = Some(own.in_pos);
    }

    /// Lets it say only what is not as usual, as KiCad has it. `field` is the
    /// usual value of a field. A variant knows no fields that the part does not
    /// have, and those of [`SAME_IN_VARIANTS`] are never different.
    pub fn keep_differences<'a>(
        &mut self,
        usual: Fitting,
        field: impl Fn(&str) -> Option<&'a str>,
    ) {
        let marks = [
            (&mut self.dnp, usual.dnp),
            (&mut self.in_bom, usual.in_bom),
            (&mut self.on_board, usual.on_board),
            (&mut self.in_pos, usual.in_pos),
        ];
        for (mark, usual) in marks {
            *mark = mark.filter(|own| *own != usual);
        }
        self.fields.retain(|name, value| {
            let is_different = field(name).is_some_and(|usual| usual != value);
            is_different && !SAME_IN_VARIANTS.contains(&name.as_str())
        });
    }

    /// What a footprint of a board can hold of it, for a part with these fields.
    /// The usual footprint and the reference are the same in every variant.
    pub fn on_footprint(mut self, has: impl Fn(&str) -> bool) -> Self {
        self.on_board = None;
        self.in_simulation = None;
        self.fields.retain(|name, _| has(name));
        self
    }

    /// The difference in words, such as `dnp: yes, Value: 22k`.
    pub fn in_words(&self) -> String {
        let marks = [
            ("dnp", self.dnp),
            ("in BOM", self.in_bom),
            ("on board", self.on_board),
            ("in position files", self.in_pos),
            ("in simulation", self.in_simulation),
        ];
        let marks = marks.into_iter().filter_map(|(name, is)| {
            let is = if is? { "yes" } else { "no" };
            Some(format!("{name}: {is}"))
        });
        let fields = self
            .fields
            .iter()
            .map(|(name, value)| format!("{name}: {value}"));
        let words: Vec<String> = marks.chain(fields).collect();
        if words.is_empty() {
            "as usual".into()
        } else {
            words.join(", ")
        }
    }

    /// The value of a field in this variant, where `usual` is what it has
    /// otherwise.
    pub fn value<'a>(&'a self, field: &str, usual: &'a str) -> &'a str {
        self.fields.get(field).map_or(usual, String::as_str)
    }
}

/// KiCad takes a name that it does not know for the usual way, and says nothing.
pub fn ensure_known<'a>(name: &str, known: impl IntoIterator<Item = &'a str>) -> Result<()> {
    let known: Vec<&str> = known.into_iter().collect();
    ensure!(known.contains(&name), unknown("variant", name, &known));
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_has_to_be_one_that_the_project_has() {
        assert!(ensure_known("Lite", ["Full", "Lite"]).is_ok());
        let wrong = ensure_known("lite", ["Full", "Lite"]).unwrap_err();
        assert_eq!(wrong.to_string(), "no variant 'lite'; did you mean 'Lite'?");
        let none = ensure_known("Lite", []).unwrap_err();
        assert_eq!(none.to_string(), "no variant 'Lite', and there are none");
    }

    #[test]
    fn a_variation_without_a_difference_is_empty() {
        let mut own = Variation::new("Lite");
        assert!(own.is_empty());
        assert_eq!(own.value("Value", "10k"), "10k");
        assert_eq!(own.in_words(), "as usual");
        own.fields.insert("Value".into(), "22k".into());
        assert!(!own.is_empty());
        assert_eq!(own.value("Value", "10k"), "22k");
        own.dnp = Some(false);
        assert_eq!(own.in_words(), "dnp: no, Value: 22k");
    }

    #[test]
    fn a_footprint_holds_only_what_a_board_knows() {
        let field = |name: &str| (name.to_string(), "new".to_string());
        let own = Variation {
            in_simulation: Some(false),
            on_board: Some(false),
            in_bom: Some(false),
            fields: ["Value", "Footprint"].map(field).into(),
            ..Variation::new("Lite")
        };
        let own = own.on_footprint(|name| name == "Value");
        assert_eq!(own.in_words(), "in BOM: no, Value: new");
    }
}

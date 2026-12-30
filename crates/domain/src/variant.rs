//! Variants of a design, as KiCad 10 has them: one board that is fitted in
//! several ways. The usual way has no name.

use std::collections::BTreeMap;

use anyhow::{ensure, Result};

use crate::names::unknown;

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
        own.fields.insert("Value".into(), "22k".into());
        assert!(!own.is_empty());
        assert_eq!(own.value("Value", "10k"), "22k");
    }
}

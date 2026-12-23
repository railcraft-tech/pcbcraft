//! Whether the parts of a draft have footprints, and whether these fit. KiCad says
//! so only when the board is updated.

use std::collections::{BTreeMap, BTreeSet};

use anyhow::Result;
use pcbcraft_domain::names::natural;
use pcbcraft_domain::schematic::{LibSymbol, Symbol};
use serde_json::{json, Value};

use super::libraries::Checked;
use super::read::MOST_FOUND;
use super::{Basis, Draft};

/// The field of a part with its footprint.
const FIELD: &str = "Footprint";

/// The footprints of the parts that a draft adds or changes.
pub(super) struct Footprints {
    /// The parts that have none.
    pub missing: Vec<String>,
    /// Those that do not exist, or have no pad for a pin.
    pub bad: Vec<Value>,
}

impl Basis {
    /// The footprints with all of the words in their name, or when there is none,
    /// in their description.
    pub fn find_footprint(&self, words: &str) -> Result<Value> {
        let ids = self.libraries.find_footprints(words)?;
        let found = ids.iter().take(MOST_FOUND);
        let found = found.filter_map(|id| match self.libraries.footprint(id) {
            Checked::There(own) => Some(json!({
                "footprint": own.id,
                "pads": own.pads.len(),
                "description": own.description,
            })),
            _ => None,
        });
        Ok(found.collect())
    }

    fn uses(&self, footprint: &str) -> bool {
        let sheets = self.schematic.sheets.iter();
        let mut symbols = sheets.flat_map(|sheet| &sheet.symbols);
        symbols.any(|symbol| symbol.field(FIELD) == Some(footprint))
    }
}

impl Draft {
    pub(super) fn footprints(&self) -> Footprints {
        let mut missing = BTreeSet::new();
        let mut used: BTreeMap<(&str, &str), (&LibSymbol, BTreeSet<&str>)> = BTreeMap::new();
        for changed in self.changed() {
            for symbol in changed.sheet.symbols.iter().filter(|own| needs_one(own)) {
                let mut before = changed.before.iter().flat_map(|sheet| &sheet.symbols);
                let before = before.find(|before| before.id == symbol.id);
                let is_same = |before: &Symbol| {
                    before.field(FIELD) == symbol.field(FIELD) && before.lib == symbol.lib
                };
                if before.is_some_and(is_same) {
                    continue;
                }
                let reference = symbol.reference(changed.path);
                match symbol.field(FIELD) {
                    None => {
                        missing.insert(reference);
                    }
                    Some(own) => {
                        let empty = || (&*symbol.lib, BTreeSet::new());
                        let entry = used.entry((own, &symbol.lib_id)).or_insert_with(empty);
                        entry.1.insert(reference);
                    }
                }
            }
        }
        let bad = used
            .into_iter()
            .filter_map(|((footprint, _), (lib, parts))| {
                let what = self.basis().misfit(footprint, lib)?;
                Some(json!({"footprint": footprint, "parts": sorted(parts), "what": what}))
            });
        Footprints {
            bad: bad.collect(),
            missing: sorted(missing),
        }
    }
}

impl Basis {
    /// Why a footprint cannot be used for a symbol.
    fn misfit(&self, footprint: &str, lib: &LibSymbol) -> Option<String> {
        let own = match self.libraries.footprint(footprint) {
            Checked::There(own) => own,
            // Another part has it, so it is somewhere.
            Checked::Missing(_) if self.uses(footprint) => return None,
            Checked::Missing(why) => return Some(why),
            Checked::Unknown => return None,
        };
        let pins = own.pins_without_pad(lib);
        (!pins.is_empty()).then(|| {
            let word = if pins.len() == 1 { "pin" } else { "pins" };
            let pads = sorted(own.pads.iter().map(String::as_str));
            format!(
                "no pad for {word} {}. Its pads are {}",
                few(&pins),
                few(&pads)
            )
        })
    }
}

/// Supply symbols and drawings have nothing on the board.
fn needs_one(symbol: &Symbol) -> bool {
    symbol.is_part() && symbol.on_board
}

fn sorted<'a>(names: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut names: Vec<String> = names.into_iter().map(str::to_string).collect();
    names.sort_by_cached_key(|name| natural(name));
    names
}

/// The first of many names.
fn few(names: &[String]) -> String {
    const MOST: usize = 12;
    match names.len() {
        0 => "none".to_string(),
        count if count > MOST => {
            format!("{} and {} more", names[..MOST].join(", "), count - MOST)
        }
        _ => names.join(", "),
    }
}

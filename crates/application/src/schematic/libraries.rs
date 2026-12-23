//! The symbols that a draft can place, and the footprints of its parts.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use anyhow::{ensure, Result};
use pcbcraft_domain::schematic::{LibFootprint, LibSymbol, Schematic};

use crate::ports::{FootprintLibrary, SymbolEntry, SymbolLibrary};

/// The libraries of a project. A symbol is read once, so all parts that a draft
/// makes from it are the same.
pub struct Libraries {
    symbols: Box<dyn SymbolLibrary>,
    footprints: Box<dyn FootprintLibrary>,
    folder: PathBuf,
    known: RefCell<HashMap<String, Arc<LibSymbol>>>,
    checked: RefCell<HashMap<String, Checked>>,
}

/// What was found out about a footprint.
#[derive(Clone)]
pub(super) enum Checked {
    There(Arc<LibFootprint>),
    /// Why it cannot be used.
    Missing(String),
    /// Its library is not installed here.
    Unknown,
}

impl Libraries {
    /// `folder` is that of the project.
    pub fn new(
        symbols: Box<dyn SymbolLibrary>,
        footprints: Box<dyn FootprintLibrary>,
        folder: PathBuf,
    ) -> Self {
        Self {
            symbols,
            footprints,
            folder,
            known: RefCell::default(),
            checked: RefCell::default(),
        }
    }

    /// `id` is `Library:Name`. When the library is not installed here, the copy
    /// on one of the sheets will do.
    pub(super) fn symbol(&self, id: &str, schematic: &Schematic) -> Result<Arc<LibSymbol>> {
        if let Some(known) = self.known.borrow().get(id) {
            return Ok(Arc::clone(known));
        }
        let lib = match self.symbols.symbol(&self.folder, id) {
            Ok(lib) => Arc::new(lib),
            Err(err) => {
                let symbols = schematic.sheets.iter().flat_map(|sheet| &sheet.symbols);
                let copy = symbols.clone().find(|symbol| symbol.lib_id == id);
                Arc::clone(&copy.ok_or(err)?.lib)
            }
        };
        self.known.borrow_mut().insert(id.to_string(), lib.clone());
        Ok(lib)
    }

    pub(super) fn find_symbols(&self, words: &str) -> Result<Vec<SymbolEntry>> {
        self.symbols.search(&self.folder, some(words)?)
    }

    /// The footprint `Library:Name`.
    pub(super) fn footprint(&self, id: &str) -> Checked {
        if let Some(known) = self.checked.borrow().get(id) {
            return known.clone();
        }
        let found = match self.footprints.footprint(&self.folder, id) {
            Ok(Some(own)) => Checked::There(Arc::new(own)),
            Ok(None) => Checked::Unknown,
            Err(err) => Checked::Missing(format!("{err:#}")),
        };
        let mut checked = self.checked.borrow_mut();
        checked.entry(id.to_string()).or_insert(found).clone()
    }

    pub(super) fn find_footprints(&self, words: &str) -> Result<Vec<String>> {
        self.footprints.find(&self.folder, some(words)?)
    }
}

/// Without a word everything would fit.
fn some(words: &str) -> Result<&str> {
    ensure!(!words.trim().is_empty(), "say what to look for");
    Ok(words)
}

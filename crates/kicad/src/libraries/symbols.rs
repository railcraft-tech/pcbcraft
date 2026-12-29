//! Libraries of symbols.

use std::collections::BTreeSet;
use std::fs;
use std::path::Path;

use anyhow::{bail, ensure, Context, Result};
use pcbcraft_application::ports::{SymbolEntry, SymbolLibrary};
use pcbcraft_domain::names::unknown;
use pcbcraft_domain::schematic::LibSymbol;
use pcbcraft_domain::search::Wanted;

use super::{Libraries, Library, Table};
use crate::form::{Edits, Form};
use crate::layout::quoted;
use crate::net::parse_sexp;
use crate::schematic::lib_symbol;
use crate::KiCad;

const EXTENSION: &str = "kicad_sym";

impl SymbolLibrary for KiCad {
    fn symbol(&self, project: &Path, id: &str) -> Result<LibSymbol> {
        let definition = Libraries::of(project, Table::Symbols)?.definition(id)?;
        Ok(lib_symbol(&parse_sexp(&definition)?, id))
    }

    fn search(&self, project: &Path, words: &str) -> Result<Vec<SymbolEntry>> {
        Libraries::of(project, Table::Symbols)?.symbols(words)
    }
}

impl Libraries {
    /// The definition of `Library:Name` as a sheet keeps it: with everything
    /// that it takes over from another symbol.
    pub fn definition(&self, id: &str) -> Result<String> {
        let (library, name) = self.find(id)?;
        let Some(library) = library else {
            bail!(self.unknown(id));
        };
        let missing = || format!("the library of {id} is at {}", library.path.display());
        let mut names = Vec::new();
        for file in library.files(EXTENSION).with_context(missing)? {
            let text = with_empty_texts(fs::read_to_string(&file).with_context(missing)?);
            if let Some(definition) = resolved(&text, name)? {
                return Ok(renamed(&definition, name, id));
            }
            names.extend(symbols(&text).map(|(name, _)| name));
        }
        let names: Vec<&str> = names.iter().map(String::as_str).collect();
        bail!(unknown("symbol", name, &names))
    }

    /// A table for KiCad with those of the libraries that have one of the names.
    pub fn table(&self, names: &BTreeSet<&str>) -> String {
        let own = self.libraries.iter();
        let own = own.filter(|own| names.contains(own.name.as_str()));
        let rows = own.map(|own| {
            let path = own.path.display().to_string().replace('\\', "/");
            format!(
                "(lib (name {}) (type \"KiCad\") (uri {}) (options \"\") (descr \"\"))\n",
                quoted(&own.name),
                quoted(&path)
            )
        });
        format!(
            "(sym_lib_table (version 7)\n{})\n",
            rows.collect::<String>()
        )
    }

    /// The symbols with all of the words in their name, keywords, or
    /// description. The closest come first.
    fn symbols(&self, words: &str) -> Result<Vec<SymbolEntry>> {
        let wanted = Wanted::of(words);
        let found = self.search(|library| library.symbols(&wanted))?.into_iter();
        let found = found.map(|(id, description)| SymbolEntry { id, description });
        Ok(found.collect())
    }
}

impl Library {
    fn symbols(&self, wanted: &Wanted) -> Vec<(usize, String, String)> {
        let mut found = Vec::new();
        for file in self.files(EXTENSION).unwrap_or_default() {
            let text = fs::read_to_string(file).unwrap_or_default();
            for (name, form) in symbols(&text) {
                let id = format!("{}:{name}", self.name);
                let own = form.text(&text);
                let description = property_text(own, "Description").unwrap_or_default();
                let keywords = property_text(own, "ki_keywords").unwrap_or_default();
                let distance = wanted.distance(&id, &format!("{description} {keywords}"));
                found.extend(distance.map(|distance| (distance, id, description)));
            }
        }
        found
    }
}

/// The definitions in the text of a library, with their names.
fn symbols(text: &str) -> impl Iterator<Item = (String, Form)> + '_ {
    let root = Form::first(text);
    let forms = root.map_or_else(Vec::new, |root| root.children(text));
    let forms = forms.into_iter();
    let symbols = forms.filter(|form| form.head(text) == "symbol");
    symbols.filter_map(|form| Some((form.string(text, 0)?, form)))
}

fn property_text(symbol: &str, name: &str) -> Option<String> {
    let start = symbol.find(&format!("(property \"{name}\""))?;
    Form::at(symbol, start)?.string(symbol, 1)
}

/// Since this format an empty text is `""`. Before, `~` stood for it.
const EMPTY_TEXTS: f64 = 20_250_318.0;

/// A library with the empty texts that a sheet of KiCad 10 has. There a pin named
/// `~` would have this name, and so would its net.
fn with_empty_texts(text: String) -> String {
    let Some(root) = Form::first(&text) else {
        return text;
    };
    let format = root.child(&text, "version");
    let format = format.and_then(|own| own.numbers(&text).first().copied());
    if format.is_none_or(|format| format >= EMPTY_TEXTS) || !text.contains("\"~\"") {
        return text;
    }
    let mut edits = Edits::default();
    let mut left = root.children(&text);
    while let Some(form) = left.pop() {
        let place = match form.head(&text) {
            "symbol" | "pin" => {
                left.extend(form.children(&text));
                continue;
            }
            "property" => 1,
            "name" | "number" => 0,
            _ => continue,
        };
        if form.string(&text, place).as_deref() == Some("~") {
            edits.replace_span(form.string_span(&text, place).unwrap_or_default(), "\"\"");
        }
    }
    edits.made_in(&text)
}

/// The definition with all that it takes over from the symbols it extends.
fn resolved(text: &str, name: &str) -> Result<Option<String>> {
    let all: Vec<(String, Form)> = symbols(text).collect();
    let find = |name: &str| {
        all.iter()
            .find(|(own, _)| own == name)
            .map(|(_, form)| *form)
    };
    let Some(mut form) = find(name) else {
        return Ok(None);
    };
    let mut derived = Vec::new();
    while let Some(parent) = form
        .children(text)
        .into_iter()
        .find(|child| child.head(text) == "extends")
        .and_then(|extends| extends.string(text, 0))
    {
        ensure!(derived.len() < 16, "the symbol {name} extends itself");
        derived.push(form);
        form = find(&parent)
            .with_context(|| format!("{name} extends {parent}, which the library does not have"))?;
    }
    let mut own = form.text(text).to_string();
    while let Some(form) = derived.pop() {
        for property in form.children(text) {
            if property.head(text) == "property" {
                own = with_property(&own, property.text(text));
            }
        }
    }
    Ok(Some(own))
}

/// Fields that a symbol always has. An empty one takes over the text of the
/// symbol it extends.
const ALWAYS: [&str; 7] = [
    "Reference",
    "Value",
    "Footprint",
    "Datasheet",
    "Description",
    "ki_keywords",
    "ki_fp_filters",
];

fn with_property(symbol: &str, property: &str) -> String {
    let form = Form {
        start: 0,
        end: property.len(),
    };
    let name = form.string(property, 0).unwrap_or_default();
    let is_empty = form
        .string(property, 1)
        .is_none_or(|value| value.is_empty());
    let mut symbol = symbol.to_string();
    if is_empty && ALWAYS.contains(&name.as_str()) {
        return symbol;
    }
    let children = Form {
        start: 0,
        end: symbol.len(),
    }
    .children(&symbol);
    let mut properties = children
        .iter()
        .filter(|child| child.head(&symbol) == "property");
    let mut last = None;
    let old = properties.find(|own| {
        last = Some(**own);
        own.string(&symbol, 0).as_deref() == Some(&name)
    });
    match (old, last) {
        (Some(old), _) => symbol.replace_range(old.start..old.end, property),
        (None, Some(last)) => symbol.insert_str(last.end, &format!("\n\t\t{property}")),
        (None, None) => symbol.insert_str(symbol.len() - 1, property),
    }
    symbol
}

/// A definition under the name that a sheet uses. The names of its units start
/// with the name alone.
pub(crate) fn renamed(definition: &str, name: &str, id: &str) -> String {
    let form = Form {
        start: 0,
        end: definition.len(),
    };
    let mut text = definition.to_string();
    let units = form.children(definition).into_iter().rev();
    for unit in units.filter(|child| child.head(definition) == "symbol") {
        if let (Some((start, end)), Some(old)) =
            (unit.string_span(definition, 0), unit.string(definition, 0))
        {
            let mut parts = old.rsplitn(3, '_');
            let (style, number) = (parts.next().unwrap_or("0"), parts.next().unwrap_or("0"));
            text.replace_range(start..end, &quoted(&format!("{name}_{number}_{style}")));
        }
    }
    if let Some((start, end)) = form.string_span(definition, 0) {
        text.replace_range(start..end, &quoted(id));
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch::ScratchDir;

    const LIBRARY: &str = r#"(kicad_symbol_lib
	(version 20251024)
	(symbol "LDO"
		(pin_names (offset 0.5))
		(property "Reference" "U" (at 0 2 0) (effects (font (size 1.27 1.27))))
		(property "Value" "LDO" (at 0 0 0))
		(property "Footprint" "SOT:SOT-23" (at 0 0 0))
		(property "Description" "Regulator (fixed)" (at 0 0 0))
		(property "ki_keywords" "power linear" (at 0 0 0))
		(symbol "LDO_0_1" (rectangle (start -5 5) (end 5 -5)))
		(symbol "LDO_1_1" (pin power_in line (at -7.62 0 0) (length 2.54) (name "IN") (number "1")))
	)
	(symbol "LDO_3V3" (extends "LDO")
		(property "Value" "LDO_3V3" (at 0 0 0))
		(property "Footprint" "" (at 0 0 0))
		(property "Output" "3.3 V" (at 0 0 0))
	)
	(symbol "LDO_3V3_A" (extends "LDO_3V3")
		(property "Value" "LDO_3V3_A" (at 0 0 0))
		(property "ki_keywords" "automotive" (at 0 0 0))
	)
)"#;

    fn project() -> ScratchDir {
        let folder = ScratchDir::new("symbols");
        fs::write(folder.join("own.kicad_sym"), LIBRARY).unwrap();
        let table = r#"(sym_lib_table
          (lib (name "own")(type "KiCad")(uri "${KIPRJMOD}/own.kicad_sym")(options "")(descr ""))
          (lib (name "off")(type "KiCad")(uri "nowhere")(options "")(descr "")(disabled))
          (lib (name "gone")(type "KiCad")(uri "${KIPRJMOD}/gone.kicad_sym")(options "")(descr "")))"#;
        fs::write(folder.join(Table::Symbols.file()), table).unwrap();
        folder
    }

    #[test]
    fn a_derived_symbol_has_everything_of_its_parents() {
        let folder = project();
        let libraries = Libraries::with(&folder, None, Table::Symbols).unwrap();
        let text = libraries.definition("own:LDO_3V3_A").unwrap();
        let symbol = lib_symbol(&parse_sexp(&text).unwrap(), "own:LDO_3V3_A");
        assert_eq!(symbol.pins.len(), 1);
        assert_eq!(symbol.pins[0].portion.unit, 1);
        assert_eq!(symbol.field("Value"), Some("LDO_3V3_A"));
        assert_eq!(symbol.field("Footprint"), Some("SOT:SOT-23"));
        assert_eq!(symbol.field("Output"), Some("3.3 V"));
        assert_eq!(symbol.field("ki_keywords"), Some("automotive"));
        assert!(text.starts_with("(symbol \"own:LDO_3V3_A\""), "{text}");
        assert!(text.contains("(symbol \"LDO_3V3_A_1_1\""), "{text}");
        assert!(!text.contains("extends"), "{text}");
    }

    #[test]
    fn an_older_library_says_nothing_as_kicad_10_does() {
        let pin = "(pin input line (at 0 0 0) (length 2) (name \"~\") (number \"1\"))";
        let own = |format: u32| {
            let text = format!(
                "(kicad_symbol_lib (version {format}) (symbol \"R\" \
                 (property \"Datasheet\" \"~\" (at 0 0 0)) (property \"~\" \"a~\" (at 0 0 0)) \
                 (symbol \"R_1_1\" (text \"~\" (at 0 0 0)) {pin})))"
            );
            let folder = project();
            fs::write(folder.join("own.kicad_sym"), text).unwrap();
            let libraries = Libraries::with(&folder, None, Table::Symbols).unwrap();
            libraries.definition("own:R").unwrap()
        };
        let new = own(20251024);
        assert_eq!(new.matches("\"~\"").count(), 4);
        let converted = new
            .replace("(name \"~\")", "(name \"\")")
            .replace("\"Datasheet\" \"~\"", "\"Datasheet\" \"\"");
        assert_eq!(own(20241209), converted);
    }

    #[test]
    fn a_wrong_name_gets_the_close_ones() {
        let folder = project();
        let libraries = Libraries::with(&folder, None, Table::Symbols).unwrap();
        let error = |id| format!("{:#}", libraries.definition(id).unwrap_err());
        assert!(
            error("own:LDO_3V").contains("LDO_3V3"),
            "{}",
            error("own:LDO_3V")
        );
        assert!(error("won:LDO").contains("own"), "{}", error("won:LDO"));
        assert!(
            error("gone:X").contains("gone.kicad_sym"),
            "{}",
            error("gone:X")
        );
        assert!(error("LDO").contains("Library:Name"), "{}", error("LDO"));
    }

    #[test]
    fn a_search_looks_at_names_keywords_and_descriptions() {
        let folder = project();
        let libraries = Libraries::with(&folder, None, Table::Symbols).unwrap();
        let ids = |wanted| {
            let found = libraries.symbols(wanted).unwrap().into_iter();
            found.map(|entry| entry.id).collect::<Vec<_>>()
        };
        assert_eq!(ids("ldo"), ["own:LDO", "own:LDO_3V3", "own:LDO_3V3_A"]);
        assert_eq!(ids("own fixed regulator"), ["own:LDO"]);
        assert_eq!(ids("automotive"), ["own:LDO_3V3_A"]);
    }
}

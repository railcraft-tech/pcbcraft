//! Which variants a project names, and which of them its board knows. `kicad-cli`
//! takes any other name for the usual way and says nothing, so it is asked for
//! none that is not there.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context, Result};
use pcbcraft_domain::variant::ensure_known;
use serde_json::Value;

use crate::command::KiCadCli;
use crate::fabrication::read_board;
use crate::form::Form;
use crate::net::parse_sexp;
use crate::netlist::{of_kind, variations, Netlist};
use crate::sexp_util::child_atom;

/// Those in the project file beside a schematic. KiCad also knows a variant that
/// only a symbol has.
pub(crate) fn in_project_file(schematic: &Path) -> Result<BTreeSet<String>> {
    let file = schematic.with_extension("kicad_pro");
    if !file.is_file() {
        return Ok(BTreeSet::new());
    }
    let wrong = || format!("cannot read {}", file.display());
    let text = std::fs::read_to_string(&file).with_context(wrong)?;
    let project: Value = serde_json::from_str(&text).with_context(wrong)?;
    let own = project.pointer("/schematic/variants");
    let own = own.and_then(Value::as_array).into_iter().flatten();
    let names = own.filter_map(|own| own["name"].as_str().map(String::from));
    Ok(names.collect())
}

pub(crate) fn ensure_in_schematic(cli: &KiCadCli, schematic: &Path, name: &str) -> Result<()> {
    let mut known = in_project_file(schematic)?;
    if known.contains(name) {
        return Ok(());
    }
    let list = Netlist::of(cli, schematic)?;
    known.extend(list.parts().flat_map(variations).map(|own| own.variant));
    ensure_known(name, known.iter().map(String::as_str))
}

/// Those that a board lists.
pub(crate) fn on_board(text: &str) -> Result<BTreeSet<String>> {
    let root = Form::first(text).context("the board file has no content")?;
    let Some(list) = root.child(text, "variants") else {
        return Ok(BTreeSet::new());
    };
    let list = parse_sexp(list.text(text))?;
    let names = of_kind(&list, "variant").filter_map(|own| child_atom(own, "name"));
    Ok(names.map(String::from).collect())
}

pub(crate) fn ensure_on_board(board: &Path, name: &str) -> Result<()> {
    let known = on_board(&read_board(board)?)?;
    ensure_known(name, known.iter().map(String::as_str)).with_context(|| {
        format!(
            "{} does not have this variant. `pcbcraft kicad update-pcb --apply` or Update PCB \
             from Schematic in KiCad brings the variants of the schematic to the board",
            board.display()
        )
    })
}

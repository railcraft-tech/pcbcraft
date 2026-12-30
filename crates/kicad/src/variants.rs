//! Which variants a project names, and which of them its board knows. `kicad-cli`
//! takes any other name for the usual way and says nothing, so it is asked for
//! none that is not there.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context, Result};
use pcbcraft_domain::variant::{ensure_known, Variant, Variation};
use serde_json::Value;

use crate::command::KiCadCli;
use crate::fabrication::read_board;
use crate::form::Form;
use crate::layout::quoted;
use crate::net::{atom_at, parse_sexp, SExpr};
use crate::netlist::{of_kind, variations, Netlist};
use crate::sexp_util::{child, child_atom};

/// Those in the project file beside a schematic. KiCad also knows a variant that
/// only a symbol has.
pub(crate) fn in_project_file(schematic: &Path) -> Result<Vec<Variant>> {
    let file = schematic.with_extension("kicad_pro");
    if !file.is_file() {
        return Ok(Vec::new());
    }
    let wrong = || format!("cannot read {}", file.display());
    let text = std::fs::read_to_string(&file).with_context(wrong)?;
    let project: Value = serde_json::from_str(&text).with_context(wrong)?;
    let own = project.pointer("/schematic/variants");
    let own = own.and_then(Value::as_array).into_iter().flatten();
    let variants = own.filter_map(|own| {
        let word = |name: &str| own[name].as_str().map(String::from);
        Some(Variant {
            name: word("name")?,
            description: word("description").unwrap_or_default(),
        })
    });
    Ok(variants.collect())
}

/// All that a schematic has: those of its project, and those that only its
/// symbols and sheets name.
pub(crate) fn of_schematic(schematic: &Path, list: &Netlist) -> Result<Vec<Variant>> {
    let mut all = in_project_file(schematic)?;
    let named: BTreeSet<String> = list
        .parts()
        .flat_map(variations)
        .map(|own| own.variant)
        .collect();
    for name in named {
        if !all.iter().any(|own| own.name == name) {
            all.push(Variant {
                name,
                description: String::new(),
            });
        }
    }
    Ok(all)
}

pub(crate) fn ensure_in_schematic(cli: &KiCadCli, schematic: &Path, name: &str) -> Result<()> {
    let is_listed = |all: &[Variant]| all.iter().any(|own| own.name == name);
    if is_listed(&in_project_file(schematic)?) {
        return Ok(());
    }
    let known = of_schematic(schematic, &Netlist::of(cli, schematic)?)?;
    ensure_known(name, known.iter().map(|own| own.name.as_str()))
}

/// Those that a board lists.
pub(crate) fn on_board(text: &str) -> Result<Vec<Variant>> {
    let root = Form::first(text).context("the board file has no content")?;
    let Some(list) = root.child(text, "variants") else {
        return Ok(Vec::new());
    };
    let list = parse_sexp(list.text(text))?;
    let variants = of_kind(&list, "variant").filter_map(|own| {
        Some(Variant {
            name: child_atom(own, "name")?.to_string(),
            description: child_atom(own, "description").unwrap_or_default().into(),
        })
    });
    Ok(variants.collect())
}

/// The list of a board, `(variants …)`.
pub(crate) fn board_list(variants: &[Variant]) -> String {
    let variants = variants.iter().map(|own| {
        let mut text = format!("(variant (name {})", quoted(&own.name));
        if !own.description.is_empty() {
            text.push_str(&format!("(description {})", quoted(&own.description)));
        }
        text + ")"
    });
    format!("(variants {})", variants.collect::<String>())
}

/// What a footprint of a board says about its variants.
pub(crate) fn of_footprint(footprint: &SExpr) -> impl Iterator<Item = Variation> + '_ {
    of_kind(footprint, "variant").filter_map(|own| {
        let mark = |name| child(own, name).map(|own| atom_at(own, 1) != Some("no"));
        let without = |name| mark(name).map(|is_out| !is_out);
        let fields = of_kind(own, "field").filter_map(|field| {
            let value = child_atom(field, "value").unwrap_or_default();
            Some((child_atom(field, "name")?.to_string(), value.to_string()))
        });
        Some(Variation {
            dnp: mark("dnp"),
            in_bom: without("exclude_from_bom"),
            in_pos: without("exclude_from_pos_files"),
            fields: fields.collect(),
            ..Variation::new(child_atom(own, "name")?)
        })
    })
}

/// The same as text, `(variant …)`, or nothing when the part is as usual.
pub(crate) fn footprint_form(own: &Variation) -> String {
    if own.is_empty() {
        return String::new();
    }
    let marks = [
        ("dnp", own.dnp),
        ("exclude_from_bom", own.in_bom.map(|is_in| !is_in)),
        ("exclude_from_pos_files", own.in_pos.map(|is_in| !is_in)),
    ];
    let marks = marks.into_iter().filter_map(|(name, is)| {
        let is = if is? { "yes" } else { "no" };
        Some(format!("({name} {is})"))
    });
    let fields = own.fields.iter();
    let fields = fields.map(|(name, value)| {
        let [name, value] = [name, value].map(|word| quoted(word));
        format!("(field (name {name})(value {value}))")
    });
    let all: String = marks.chain(fields).collect();
    format!("(variant (name {}){all})", quoted(&own.variant))
}

pub(crate) fn ensure_on_board(board: &Path, name: &str) -> Result<()> {
    let known = on_board(&read_board(board)?)?;
    let known = known.iter().map(|own| own.name.as_str());
    ensure_known(name, known).with_context(|| {
        format!(
            "{} does not have this variant. `pcbcraft kicad update-pcb --apply` or Update PCB \
             from Schematic in KiCad brings the variants of the schematic to the board",
            board.display()
        )
    })
}

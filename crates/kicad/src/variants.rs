//! Which variants a project names, and which of them its board knows. `kicad-cli`
//! takes any other name for the usual way and says nothing, so it is asked for
//! none that is not there.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{Context, Result};
use pcbcraft_domain::variant::{ensure_known, Variant, Variation};
use serde_json::Value;

use crate::command::KiCadCli;
use crate::fabrication::{read_board, KiCad};
use crate::form::Form;
use crate::layout::quoted;
use crate::net::{atom_at, parse_sexp, SExpr};
use crate::netlist::{of_kind, variations, Netlist};
use crate::panel;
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

/// Adds those that the list does not have. Only a project describes them.
pub(crate) fn add_named(list: &mut Vec<Variant>, names: impl IntoIterator<Item = String>) {
    for name in names {
        if !list.iter().any(|own| own.name == name) {
            list.push(Variant {
                name,
                description: String::new(),
            });
        }
    }
}

/// All that a schematic has: those of its project, and those that only its
/// symbols and sheets name.
pub(crate) fn of_schematic(schematic: &Path, list: &Netlist) -> Result<Vec<Variant>> {
    let mut all = in_project_file(schematic)?;
    let named = list.parts().flat_map(variations);
    let named: BTreeSet<String> = named.map(|own| own.variant).collect();
    add_named(&mut all, named);
    Ok(all)
}

impl KiCad {
    /// The names of the variants of a schematic.
    pub fn variants(&self, schematic: &Path) -> Result<Vec<String>> {
        let all = of_schematic(schematic, &Netlist::of(&self.cli, schematic)?)?;
        Ok(all.into_iter().map(|own| own.name).collect())
    }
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

/// The `(variant …)` forms of a footprint or of a symbol on a page, each with
/// its name and its other fields. The marks have other words in the two.
fn read<'a>(
    item: &'a SExpr,
    marks: impl Fn(&dyn Fn(&str) -> Option<bool>) -> Variation + 'a,
) -> impl Iterator<Item = Variation> + 'a {
    of_kind(item, "variant").filter_map(move |own| {
        let mark = |name: &str| child(own, name).map(|own| atom_at(own, 1) != Some("no"));
        let fields = of_kind(own, "field").filter_map(|field| {
            let value = child_atom(field, "value").unwrap_or_default();
            Some((child_atom(field, "name")?.to_string(), value.to_string()))
        });
        Some(Variation {
            variant: child_atom(own, "name")?.to_string(),
            fields: fields.collect(),
            ..marks(&mark)
        })
    })
}

/// What a footprint of a board says about its variants.
pub(crate) fn of_footprint(footprint: &SExpr) -> impl Iterator<Item = Variation> + '_ {
    read(footprint, |mark| Variation {
        dnp: mark("dnp"),
        in_bom: mark("exclude_from_bom").map(|is_out| !is_out),
        in_pos: mark("exclude_from_pos_files").map(|is_out| !is_out),
        ..Variation::default()
    })
}

/// What a symbol says about its variants on one page, in its `(path …)`. Before
/// KiCad 10 was released, `in_bom` was written the wrong way round.
pub(crate) fn of_symbol(path: &SExpr, is_early: bool) -> impl Iterator<Item = Variation> + '_ {
    read(path, move |mark| Variation {
        dnp: mark("dnp"),
        in_bom: mark("in_bom").map(|is_in| is_in != is_early),
        on_board: mark("on_board"),
        in_pos: mark("in_pos_files"),
        in_simulation: mark("exclude_from_sim").map(|is_out| !is_out),
        ..Variation::default()
    })
}

/// The variants that the box of a sheet names on its pages.
pub(crate) fn names_on(path: &SExpr) -> impl Iterator<Item = &str> {
    of_kind(path, "variant").filter_map(|own| child_atom(own, "name"))
}

pub(crate) fn footprint_form(own: &Variation) -> String {
    let marks = [
        ("dnp", own.dnp),
        ("exclude_from_bom", own.in_bom.map(|is_in| !is_in)),
        ("exclude_from_pos_files", own.in_pos.map(|is_in| !is_in)),
    ];
    form(own, marks)
}

pub(crate) fn symbol_form(own: &Variation) -> String {
    let marks = [
        ("dnp", own.dnp),
        ("exclude_from_sim", own.in_simulation.map(|is_in| !is_in)),
        ("in_bom", own.in_bom),
        ("on_board", own.on_board),
        ("in_pos_files", own.in_pos),
    ];
    form(own, marks)
}

/// A `(variant …)`, or nothing when the part is as usual.
fn form<const COUNT: usize>(own: &Variation, marks: [(&str, Option<bool>); COUNT]) -> String {
    if own.is_empty() {
        return String::new();
    }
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
        let then = match panel::origin(board) {
            Some(_) => ", and then `pcbcraft panel make` to the panel",
            None => "",
        };
        format!(
            "{} does not have this variant. `pcbcraft kicad update-pcb --apply` or Update PCB \
             from Schematic in KiCad brings the variants of the schematic to the board{then}",
            board.display()
        )
    })
}

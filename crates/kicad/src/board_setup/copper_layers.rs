//! Give a board another number of copper layers.

use std::collections::BTreeMap;

use anyhow::{ensure, Context, Result};
use pcbcraft_domain::stackup::layer_name;

use super::stackup::{quoted, root};
use crate::form::{Edits, Form};
use crate::net::{atom_at, children, head, parse_sexp, SExpr};

/// The copper layers in the table of the board, from the front to the back.
pub(super) fn copper_layers(text: &str, root: Form) -> Vec<(String, Form)> {
    let table = root.child(text, "layers");
    let rows = table.map_or_else(Vec::new, |own| own.children(text));
    let rows = rows
        .into_iter()
        .filter_map(|own| Some((own.string(text, 0)?, own)));
    rows.filter(|(name, _)| name.ends_with(".Cu")).collect()
}

/// The board with so many copper layers. New ones are inner layers behind those
/// that are there. Of too many the last inner ones go, when they are empty.
pub(super) fn with_copper_layers(text: &str, count: usize) -> Result<String> {
    let layers = copper_layers(text, root(text)?);
    let names: Vec<String> = (0..count).map(|index| layer_name(index, count)).collect();
    let gone = layers.iter().filter(|(name, _)| !names.contains(name));
    let gone: Vec<&(String, Form)> = gone.collect();
    ensure_empty(text, &gone)?;

    let mut edits = Edits::default();
    for (_, row) in gone {
        edits.remove(text, *row);
    }
    let back = layers.iter().find(|(name, _)| name == "B.Cu");
    let (_, back) = back.context("the board has no layer B.Cu")?;
    // Up to KiCad 8 the back had the number 31.
    let is_old = back.head(text) == "31";
    let before_back = text[..back.start].trim_end().len();
    for (index, name) in names.iter().enumerate() {
        if !layers.iter().any(|(own, _)| own == name) {
            let number = if is_old { index } else { 2 * index + 2 };
            let row = format!("\n\t\t({number} {} signal)", quoted(name));
            edits.insert(before_back, row);
        }
    }
    Ok(edits.made_in(text))
}

/// KiCad would delete what is on a layer that goes, and nobody would see it.
fn ensure_empty(text: &str, layers: &[&(String, Form)]) -> Result<()> {
    if layers.is_empty() {
        return Ok(());
    }
    let board = parse_sexp(text).context("board s-expression")?;
    let things = children(&board).iter();
    let things = things.filter(|item| !matches!(head(item), Some("layers" | "setup")));
    let things: Vec<&SExpr> = things.collect();
    let mut found = Vec::new();
    for (layer, _) in layers {
        let mut kinds: BTreeMap<&str, usize> = BTreeMap::new();
        for item in things.iter().filter(|item| is_on(item, layer)) {
            *kinds.entry(kind_of(item)).or_default() += 1;
        }
        let kinds = kinds
            .iter()
            .map(|(kind, count)| format!("{kind} ({count})"));
        let kinds: Vec<String> = kinds.collect();
        if !kinds.is_empty() {
            found.push(format!("{layer} has {}", kinds.join(", ")));
        }
    }
    ensure!(
        found.is_empty(),
        "the stackup has fewer copper layers than the board, and those that would go are not \
         empty: {}. Move or delete that first",
        found.join("; ")
    );
    Ok(())
}

/// Whether a thing, or something in it, names the layer as its own.
fn is_on(item: &SExpr, layer: &str) -> bool {
    let is_list = matches!(head(item), Some("layer" | "layers"));
    let mut names = (1..).map_while(|index| atom_at(item, index));
    (is_list && names.any(|name| name == layer))
        || children(item).iter().any(|child| is_on(child, layer))
}

fn kind_of(item: &SExpr) -> &'static str {
    match head(item) {
        Some("segment" | "arc") => "tracks",
        Some("via") => "vias",
        Some("zone") => "zones",
        Some("footprint") => "parts",
        _ => "drawings",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FOUR: &str = "(kicad_pcb\n\t(layers\n\t\t(0 \"F.Cu\" signal)\n\t\t(4 \"In1.Cu\" power)\n\
        \t\t(6 \"In2.Cu\" signal)\n\t\t(2 \"B.Cu\" signal)\n\t\t(25 \"Edge.Cuts\" user)\n\t)\n)\n";

    #[test]
    fn layers_come_and_go_before_the_back() {
        let six = with_copper_layers(FOUR, 6).unwrap();
        let new =
            "(6 \"In2.Cu\" signal)\n\t\t(8 \"In3.Cu\" signal)\n\t\t(10 \"In4.Cu\" signal)\n\t\t(2 ";
        assert_eq!(six, FOUR.replace("(6 \"In2.Cu\" signal)\n\t\t(2 ", new));
        assert_eq!(with_copper_layers(&six, 4).unwrap(), FOUR);
        assert_eq!(with_copper_layers(FOUR, 4).unwrap(), FOUR);
    }

    #[test]
    fn a_board_of_kicad_8_keeps_its_numbers() {
        let old = "(kicad_pcb (layers (0 \"F.Cu\" signal) (31 \"B.Cu\" signal)))";
        let next = with_copper_layers(old, 4).unwrap();
        let inner = ["(1 \"In1.Cu\" signal)", "(2 \"In2.Cu\" signal)"];
        assert!(inner.iter().all(|row| next.contains(row)), "{next}");
    }

    #[test]
    fn a_layer_with_something_on_it_does_not_go() {
        let things = "(segment (layer \"In2.Cu\")) (arc (layer \"In2.Cu\")) \
            (via (layers \"F.Cu\" \"In1.Cu\")) (via (layers \"F.Cu\" \"B.Cu\")) \
            (zone (layers \"In1.Cu\" \"In2.Cu\")) (gr_line (layer \"B.Cu\")) \
            (footprint \"a:b\" (layer \"F.Cu\") (pad \"1\" thru_hole circle (layers \"*.Cu\"))) \
            (footprint \"a:c\" (layer \"F.Cu\") (fp_text user \"In1.Cu\" (layer \"In1.Cu\")))\n)";
        let text = FOUR.replacen("\n)\n", things, 1);
        let refused = with_copper_layers(&text, 2).unwrap_err().to_string();
        assert!(
            refused.contains(
                "In1.Cu has parts (1), vias (1), zones (1); In2.Cu has tracks (2), zones (1)."
            ),
            "{refused}"
        );
        assert!(with_copper_layers(&text, 6).is_ok());
    }
}

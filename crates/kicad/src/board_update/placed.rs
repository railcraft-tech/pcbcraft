//! What a board has of its schematic.

use std::collections::BTreeMap;

use anyhow::{ensure, Result};
use pcbcraft_domain::board_update::{Copper, Marks, PadNet, PlacedBoard, PlacedPart};

use super::footprint::BOARD_ONLY;
use crate::board_text::board_sexp;
use crate::closed_board::COPPER;
use crate::geometry::holds;
use crate::net::{atom_at, children, head, SExpr};
use crate::sexp_util::{child, child_atom, is_locked, item_id};
use crate::title_block::title_block;
use crate::variants;

/// KiCad looks for matching footprints with this. It is no field.
pub(super) const FILTERS: &str = "ki_fp_filters";

pub(super) fn placed_board(text: &str) -> Result<PlacedBoard> {
    let board = board_sexp(text)?;
    ensure!(
        !children(&board)
            .iter()
            .any(|item| head(item) == Some("net")),
        "the board has the format of KiCad 9 or older. Save it once in KiCad, or run `kicad-cli \
         pcb upgrade` on it"
    );
    let mut placed = PlacedBoard::default();
    let mut copper: BTreeMap<String, Copper> = BTreeMap::new();
    let holds = holds(&board);
    for item in children(&board) {
        match head(item) {
            Some("footprint") => placed.parts.push(placed_part(item)),
            Some("title_block") => placed.title = title_block(item),
            Some(kind) if kind == "zone" || COPPER.contains(&kind) => {
                if let Some(net) = child_atom(item, "net") {
                    let own = copper.entry(net.to_string()).or_default();
                    let id = item_id(item).filter(|id| !holds.contains_key(id));
                    match id.filter(|_| !is_locked(item)) {
                        Some(id) => own.free.push(id.to_string()),
                        None => own.held += 1,
                    }
                }
            }
            _ => {}
        }
    }
    placed.copper = copper;
    placed.variants = variants::on_board(text)?;
    Ok(placed)
}

fn placed_part(item: &SExpr) -> PlacedPart {
    let variants = variants::of_footprint(item);
    let mut part = PlacedPart {
        variants: variants.map(|own| (own.variant.clone(), own)).collect(),
        id: item_id(item).unwrap_or_default().to_string(),
        path: child_atom(item, "path").map(str::to_string),
        footprint: atom_at(item, 1).unwrap_or_default().to_string(),
        is_locked: is_locked(item),
        ..PlacedPart::default()
    };
    for own in children(item) {
        match head(own) {
            Some("property") => {
                let word = |index| atom_at(own, index).unwrap_or_default().to_string();
                match word(1).as_str() {
                    "Reference" => part.reference = word(2),
                    "Value" => part.value = word(2),
                    FILTERS => {}
                    name => part.fields.push((name.to_string(), word(2))),
                }
            }
            Some("attr") => {
                let words = (1..).map_while(|index| atom_at(own, index));
                let words: Vec<&str> = words.collect();
                part.is_board_only = words.contains(&BOARD_ONLY);
                part.marks = Marks {
                    is_unfitted: words.contains(&"dnp"),
                    is_not_in_bom: words.contains(&"exclude_from_bom"),
                    is_not_in_positions: words.contains(&"exclude_from_pos_files"),
                };
            }
            Some("pad") => {
                let word = |name| child_atom(own, name).unwrap_or_default().to_string();
                let net = PadNet {
                    net: word("net"),
                    function: word("pinfunction"),
                    kind: word("pintype"),
                };
                let is_hole = atom_at(own, 2) == Some("np_thru_hole");
                if !is_hole {
                    let number = atom_at(own, 1).unwrap_or_default();
                    part.pads.push((number.to_string(), net));
                }
            }
            _ => {}
        }
    }
    part
}

/// The numbers of the pads of a footprint.
pub(super) fn pad_numbers(footprint: &SExpr) -> impl Iterator<Item = String> + '_ {
    let pads = children(footprint).iter();
    let pads = pads.filter(|item| head(item) == Some("pad"));
    let numbers = pads.filter_map(|pad| atom_at(pad, 1));
    numbers
        .filter(|number| !number.is_empty())
        .map(str::to_string)
}

/// `(at x y angle)` of a footprint as [`board_sexp`] gives it, and whether it is
/// on the back.
pub(super) fn place_of(item: &SExpr) -> ([f64; 2], f64, bool) {
    let at = child(item, "at");
    let number = |index| {
        at.and_then(|at| atom_at(at, index)?.parse().ok())
            .unwrap_or(0.0)
    };
    let is_back = child_atom(item, "layer") == Some("B.Cu");
    ([number(1), number(2)], number(3), is_back)
}

//! Board items by the uuid KiCad's reports name them with.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use pcbcraft_application::geometry::BoardItem;

use super::{copper_layers, listed_copper, net_of, net_table};
use crate::memo::Memo;
use crate::net::{atom_at, children, head, parse_sexp, SExpr};
use crate::sexp_util::{child_atom, layer_tokens, property};

/// [`board_items`] of a file, shared while it is unchanged.
pub fn load_board_items(board: &Path) -> Result<Arc<HashMap<String, BoardItem>>> {
    static ITEMS: Memo<HashMap<String, BoardItem>> = Memo::new();
    ITEMS.get_or_build(board, "", || {
        let text = std::fs::read_to_string(board)
            .with_context(|| format!("cannot read {}", board.display()))?;
        board_items(&text)
    })
}

/// Pads, tracks, vias, and zones of a board, by uuid.
pub fn board_items(text: &str) -> Result<HashMap<String, BoardItem>> {
    let expr = parse_sexp(text).context("board s-expression")?;
    let copper = copper_layers(&expr);
    let nets = net_table(&expr);
    let mut items = HashMap::new();
    let mut add = |item: &SExpr, source: &'static str, reference: Option<&String>| {
        if let Some(uuid) = child_atom(item, "uuid") {
            items.insert(
                uuid.to_string(),
                BoardItem {
                    source,
                    net: net_of(item, &nets),
                    reference: reference.cloned(),
                    pad: reference.and_then(|_| atom_at(item, 1)).map(str::to_string),
                    // Tracks and zones have one `layer`; pads, vias, and wide zones a list.
                    layers: match child_atom(item, "layer") {
                        Some(layer) => vec![layer.to_string()],
                        None => listed_copper(&layer_tokens(item), &copper),
                    },
                },
            );
        }
    };
    for item in children(&expr).iter().skip(1) {
        match head(item) {
            Some("segment" | "arc") => add(item, "track", None),
            Some("via") => add(item, "via", None),
            Some("zone") => add(item, "zone", None),
            Some("footprint") => {
                let reference = property(item, "Reference");
                for pad in children(item).iter().filter(|pad| head(pad) == Some("pad")) {
                    add(pad, "pad", reference.as_ref());
                }
            }
            _ => {}
        }
    }
    Ok(items)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pad_is_found_by_its_uuid() {
        let items = board_items(
            r#"(kicad_pcb (layers (0 "F.Cu" signal) (2 "B.Cu" signal)) (net 1 "GND")
              (footprint "R" (layer "F.Cu") (at 1 1) (uuid "f")
                (property "Reference" "R1" (at 0 0))
                (pad "2" smd rect (at 0 0) (size 1 1) (layers "F.Cu" "F.Mask") (net 1 "GND") (uuid "p")))
              (segment (start 0 0) (end 1 0) (width 0.2) (layer "B.Cu") (net 1) (uuid "s")))"#,
        )
        .unwrap();
        let pad = &items["p"];
        assert_eq!((pad.source, pad.net.as_deref()), ("pad", Some("GND")));
        assert_eq!(pad.reference.as_deref(), Some("R1"));
        assert_eq!(pad.pad.as_deref(), Some("2"));
        assert_eq!(pad.layers, ["F.Cu"]);
        assert_eq!(items["s"].layers, ["B.Cu"]);
    }
}

//! What a schematic wants on its board, from the netlist that KiCad itself uses
//! for *Update PCB from Schematic*.

use std::collections::BTreeMap;

use pcbcraft_domain::board_update::{Marks, PadNet, WantedPart};

use crate::net::{atom_at, children, SExpr};
use crate::netlist::{fields, of_kind, variations, Netlist};
use crate::sexp_util::{child, child_atom};

/// These are no fields of the part, or are said elsewhere.
const NO_FIELDS: [&str; 3] = ["Reference", "Value", "Footprint"];

pub(super) fn wanted_parts(list: &Netlist) -> Vec<WantedPart> {
    let mut pads = pads_by_part(list);
    let parts = list.parts().filter_map(|comp| {
        let mut part = wanted_part(comp)?;
        part.pads = pads.remove(&part.reference).unwrap_or_default();
        Some(part)
    });
    parts.collect()
}

/// None for a symbol that is not meant for the board.
fn wanted_part(comp: &SExpr) -> Option<WantedPart> {
    let properties: BTreeMap<&str, &str> = of_kind(comp, "property")
        .filter_map(|own| {
            let value = child_atom(own, "value").unwrap_or_default();
            Some((child_atom(own, "name")?, value))
        })
        .collect();
    if properties.contains_key("exclude_from_board") {
        return None;
    }
    let word = |name| child_atom(comp, name).unwrap_or_default().to_string();
    let sheet = child(comp, "sheetpath");
    let sheet = |name| {
        sheet
            .and_then(|sheet| child_atom(sheet, name))
            .unwrap_or("/")
    };
    let ids = child(comp, "tstamps").map(children).unwrap_or_default();
    let ids = (1..ids.len()).filter_map(|index| atom_at(child(comp, "tstamps")?, index));
    let fields = fields(comp).filter(|(name, _)| !NO_FIELDS.contains(name));
    let fields = fields.map(|(name, value)| (name.to_string(), value.to_string()));
    let fields: Vec<(String, String)> = fields.collect();
    let has = |name: &str| name == "Value" || fields.iter().any(|(own, _)| own == name);
    let variants = variations(comp)
        .into_iter()
        .map(|own| own.on_footprint(has));
    let variants = variants.map(|own| (own.variant.clone(), own)).collect();
    let units = child(comp, "units").into_iter();
    let units = units.flat_map(|units| of_kind(units, "unit")).map(|unit| {
        let pins = child(unit, "pins").into_iter();
        let pins = pins.flat_map(|pins| of_kind(pins, "pin"));
        let pins = pins.filter_map(|pin| child_atom(pin, "num").map(str::to_string));
        let name = child_atom(unit, "name").unwrap_or_default();
        (name.to_string(), pins.collect())
    });
    Some(WantedPart {
        paths: ids.map(|id| format!("{}{id}", sheet("tstamps"))).collect(),
        reference: word("ref"),
        value: word("value"),
        footprint: word("footprint"),
        fields,
        variants,
        sheet: sheet("names").to_string(),
        sheet_file: properties.get("Sheetfile").unwrap_or(&"").to_string(),
        filters: properties.get("ki_fp_filters").map(|own| own.to_string()),
        units: units.collect(),
        marks: Marks {
            is_unfitted: properties.contains_key("dnp"),
            is_not_in_bom: properties.contains_key("exclude_from_bom"),
            is_not_in_positions: properties.contains_key("exclude_from_pos_files"),
        },
        ..WantedPart::default()
    })
}

fn pads_by_part(list: &Netlist) -> BTreeMap<String, BTreeMap<String, PadNet>> {
    let mut parts: BTreeMap<String, BTreeMap<String, PadNet>> = BTreeMap::new();
    for net in list.nets() {
        for node in of_kind(net, "node") {
            let word = |name| child_atom(node, name).unwrap_or_default().to_string();
            let pad = PadNet {
                net: child_atom(net, "name").unwrap_or_default().to_string(),
                function: word("pinfunction"),
                kind: word("pintype"),
            };
            parts
                .entry(word("ref"))
                .or_default()
                .insert(word("pin"), pad);
        }
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_netlist_says_what_each_part_is_and_where_its_pads_go() {
        let text = r#"(export (version "E") (components
            (comp (ref "U1") (value "TL072") (footprint "SO:SO-8")
              (fields (field (name "Footprint") "SO:SO-8") (field (name "Datasheet"))
                (field (name "LCSC") "C1"))
              (property (name "Sheetname") (value "amp")) (property (name "Sheetfile") (value "amp.kicad_sch"))
              (variants (variant (name "Lite") (property (name "dnp") (value "0"))
                (property (name "exclude_from_sim") (value "1"))
                (fields (field (name "Footprint") "SO:X") (field (name "LCSC") "C2"))))
              (property (name "dnp")) (property (name "ki_fp_filters") (value "SO*"))
              (sheetpath (names "/amp/") (tstamps "/s1/")) (tstamps "a" "b")
              (units (unit (name "A") (pins (pin (num "1")) (pin (num "2"))))))
            (comp (ref "TP1") (value "x") (property (name "exclude_from_board"))
              (sheetpath (names "/") (tstamps "/")) (tstamps "t")))
          (nets (net (code "1") (name "GND") (node (ref "U1") (pin "4") (pinfunction "V-") (pintype "power_in")))))"#;
        let parts = wanted_parts(&Netlist::read(text).unwrap());
        assert_eq!(parts.len(), 1);
        let part = &parts[0];
        assert_eq!(part.paths, ["/s1/a", "/s1/b"]);
        assert_eq!(
            (part.sheet.as_str(), part.sheet_file.as_str()),
            ("/amp/", "amp.kicad_sch")
        );
        let field = |name: &str, value: &str| (name.to_string(), value.to_string());
        assert_eq!(part.fields, [field("Datasheet", ""), field("LCSC", "C1")]);
        assert!(part.marks.is_unfitted && !part.marks.is_not_in_bom);
        assert_eq!(part.variants["Lite"].in_words(), "dnp: no, LCSC: C2");
        assert_eq!(
            part.units,
            [("A".to_string(), vec!["1".to_string(), "2".into()])]
        );
        let pad = &part.pads["4"];
        assert_eq!((pad.net.as_str(), pad.function.as_str()), ("GND", "V-"));
    }
}

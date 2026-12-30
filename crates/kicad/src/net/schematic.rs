use std::collections::BTreeMap;

use anyhow::Result;
use pcbcraft_domain::net::Component;
use pcbcraft_domain::parts::{LCSC_FALLBACK_FIELD, LCSC_FIELDS};
use pcbcraft_domain::variant::Variation;

use super::sexp::{atom_at, children, head, parse, SExpr};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SheetRef {
    pub file: String,
}

/// A symbol with all of its fields, as they are when nobody asks for a variant.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct SheetPart {
    pub reference: String,
    symbol: String,
    fields: Vec<(String, String)>,
    pub dnp: bool,
    pub in_bom: bool,
    pub in_pos_files: bool,
}

impl SheetPart {
    pub fn component(&self) -> Component {
        let field = |names: &[&str]| prop(&self.fields, names);
        Component {
            reference: self.reference.clone(),
            symbol: self.symbol.clone(),
            value: field(&["Value"]).unwrap_or_default(),
            footprint: field(&["Footprint"]).unwrap_or_default(),
            description: field(&["Description", "Datasheet"]).unwrap_or_default(),
            lcsc: field(&LCSC_FIELDS),
            lcsc_fallback: field(&[LCSC_FALLBACK_FIELD]),
            pcbway: field(&["PCBWay", "PCBWay Part #", "PCBWay Part Number"]),
            dnp: self.dnp,
            in_bom: self.in_bom,
            in_pos_files: self.in_pos_files,
        }
    }

    /// The part in a variant. Like KiCad this takes no value for a field that the
    /// part does not have.
    pub fn varied(&self, own: &Variation) -> Self {
        let fields = self.fields.iter();
        let fields = fields.map(|(name, usual)| (name.clone(), own.value(name, usual).into()));
        Self {
            fields: fields.collect(),
            dnp: own.dnp.unwrap_or(self.dnp),
            in_bom: own.in_bom.unwrap_or(self.in_bom),
            in_pos_files: own.in_pos.unwrap_or(self.in_pos_files),
            ..self.clone()
        }
    }
}

/// Components and sub-sheets of one schematic file. A symbol on a sheet that
/// is used several times yields one component per instance. `project` is the
/// project name: instances recorded for another project that shares the file
/// are left out.
pub fn components_and_sheets(text: &str, project: &str) -> Result<(Vec<Component>, Vec<SheetRef>)> {
    let (parts, sheets) = parts_and_sheets(text, project)?;
    Ok((parts.iter().map(SheetPart::component).collect(), sheets))
}

/// The same with the parts as they stand on the sheet.
pub(crate) fn parts_and_sheets(
    text: &str,
    project: &str,
) -> Result<(Vec<SheetPart>, Vec<SheetRef>)> {
    let expr = parse(text)?;
    let mut parts = Vec::new();
    let mut sheets = Vec::new();
    walk(&expr, false, project, &mut parts, &mut sheets);
    Ok((parts, sheets))
}

fn walk(
    expr: &SExpr,
    in_library: bool,
    project: &str,
    parts: &mut Vec<SheetPart>,
    sheets: &mut Vec<SheetRef>,
) {
    let Some(name) = head(expr) else {
        return;
    };
    if name == "lib_symbols" {
        return;
    }
    if !in_library && name == "symbol" {
        parts.extend(parts_from(expr, project));
    }
    if name == "property" {
        if let (Some(key), Some(value)) = (atom_at(expr, 1), atom_at(expr, 2)) {
            if key == "Sheetfile" || key == "Sheet file" {
                sheets.push(SheetRef {
                    file: value.to_string(),
                });
            }
        }
    }
    for child in children(expr).iter().skip(1) {
        walk(child, in_library, project, parts, sheets);
    }
}

fn parts_from(expr: &SExpr, project: &str) -> Vec<SheetPart> {
    let mut symbol = String::new();
    let mut props = Vec::new();
    let mut instances = Vec::new();
    let mut dnp = false;
    let mut in_bom = true;
    let mut in_pos_files = true;
    for child in children(expr).iter().skip(1) {
        match head(child) {
            Some("lib_id") => {
                if let Some(id) = atom_at(child, 1) {
                    symbol = id.to_string();
                }
            }
            Some("dnp") => {
                dnp = atom_at(child, 1) == Some("yes");
            }
            Some("in_bom") => {
                in_bom = atom_at(child, 1) != Some("no");
            }
            Some("in_pos_files") => {
                in_pos_files = atom_at(child, 1) != Some("no");
            }
            Some("property") => {
                if let (Some(key), Some(value)) = (atom_at(child, 1), atom_at(child, 2)) {
                    props.push((key.to_string(), value.to_string()));
                }
            }
            Some("instances") => instances.extend(instance_refs(child, project)),
            _ => {}
        }
    }
    let references: Vec<String> = if instances.is_empty() {
        prop(&props, &["Reference"]).into_iter().collect()
    } else {
        instances
            .into_iter()
            .map(|(_, reference)| reference)
            .collect()
    };
    references
        .into_iter()
        .filter(|reference| !reference.starts_with('#'))
        .map(|reference| SheetPart {
            reference,
            symbol: symbol.clone(),
            fields: props.clone(),
            dnp,
            in_bom,
            in_pos_files,
        })
        .collect()
}

/// One placed symbol, including a power symbol. Instance references win over the property.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PlacedSymbol {
    pub reference: String,
    pub value: String,
    pub uuid: String,
    /// Sheet path from `(instances (path …))`. Empty when the file has no instances.
    pub path: String,
    /// Names of its pins by their numbers, those of every unit.
    pub pins: BTreeMap<String, String>,
}

/// Placed symbols outside `lib_symbols`. A symbol with several instances
/// yields one entry each; `project` works as in [`components_and_sheets`].
pub fn placed_symbols(text: &str, project: &str) -> Result<Vec<PlacedSymbol>> {
    let expr = parse(text)?;
    let library = children(&expr)
        .iter()
        .find(|child| head(child) == Some("lib_symbols"));
    let library = library.map(children).unwrap_or_default().iter();
    let pins = library.filter_map(|symbol| {
        let mut pins = BTreeMap::new();
        collect_pins(symbol, &mut pins);
        Some((atom_at(symbol, 1)?.to_string(), pins))
    });
    let mut symbols = Vec::new();
    collect_placed(&expr, project, &pins.collect(), &mut symbols);
    Ok(symbols)
}

/// Pin names by symbol, then by number.
type PinNames = BTreeMap<String, BTreeMap<String, String>>;

fn collect_pins(symbol: &SExpr, pins: &mut BTreeMap<String, String>) {
    for child in children(symbol) {
        match head(child) {
            Some("symbol") => collect_pins(child, pins),
            Some("pin") => {
                let named = |name| {
                    let own = children(child).iter().find(|own| head(own) == Some(name));
                    own.and_then(|own| atom_at(own, 1))
                };
                if let (Some(number), Some(name)) = (named("number"), named("name")) {
                    pins.insert(number.to_string(), name.to_string());
                }
            }
            _ => {}
        }
    }
}

fn collect_placed(expr: &SExpr, project: &str, pins: &PinNames, symbols: &mut Vec<PlacedSymbol>) {
    let Some(name) = head(expr) else {
        return;
    };
    if name == "lib_symbols" {
        return;
    }
    if name == "symbol" {
        symbols.extend(placed_from(expr, project, pins));
        return;
    }
    for child in children(expr).iter().skip(1) {
        collect_placed(child, project, pins, symbols);
    }
}

fn placed_from(expr: &SExpr, project: &str, pins: &PinNames) -> Vec<PlacedSymbol> {
    let mut lib_id = None;
    // The name in this file, when the symbol was changed in it.
    let mut lib_name = None;
    let mut value = String::new();
    let mut property_reference = None;
    let mut uuid = String::new();
    let mut instances = Vec::new();
    for child in children(expr).iter().skip(1) {
        match head(child) {
            Some("lib_id") => lib_id = atom_at(child, 1),
            Some("lib_name") => lib_name = atom_at(child, 1),
            Some("uuid") => {
                if let Some(id) = atom_at(child, 1) {
                    uuid = id.to_string();
                }
            }
            Some("property") => {
                if let (Some(key), Some(text)) = (atom_at(child, 1), atom_at(child, 2)) {
                    match key {
                        "Reference" => property_reference = Some(text.to_string()),
                        "Value" => value = text.to_string(),
                        _ => {}
                    }
                }
            }
            Some("instances") => instances.extend(instance_refs(child, project)),
            _ => {}
        }
    }
    let Some(lib_id) = lib_id else {
        return Vec::new();
    };
    let pins = pins.get(lib_name.unwrap_or(lib_id));
    let pins = pins.cloned().unwrap_or_default();
    if instances.is_empty() {
        return vec![PlacedSymbol {
            reference: property_reference.unwrap_or_default(),
            value,
            uuid,
            path: String::new(),
            pins,
        }];
    }
    instances
        .into_iter()
        .map(|(path, reference)| PlacedSymbol {
            reference,
            value: value.clone(),
            uuid: uuid.clone(),
            path,
            pins: pins.clone(),
        })
        .collect()
}

/// `(path, reference)` of each instance. When some instances belong to
/// `project`, only those are kept; otherwise (a renamed project) all are.
fn instance_refs(instances: &SExpr, project: &str) -> Vec<(String, String)> {
    let mut found = Vec::new();
    walk_instance(instances, "", String::new(), &mut found);
    if found.iter().any(|(owner, _, _)| owner == project) {
        found.retain(|(owner, _, _)| owner == project);
    }
    found
        .into_iter()
        .map(|(_, path, reference)| (path, reference))
        .collect()
}

fn walk_instance(
    expr: &SExpr,
    project: &str,
    path: String,
    found: &mut Vec<(String, String, String)>,
) {
    let Some(name) = head(expr) else {
        return;
    };
    let project = if name == "project" {
        atom_at(expr, 1).unwrap_or("")
    } else {
        project
    };
    let path = if name == "path" {
        atom_at(expr, 1).unwrap_or("").to_string()
    } else {
        path
    };
    if name == "reference" {
        if let Some(reference) = atom_at(expr, 1) {
            found.push((project.to_string(), path.clone(), reference.to_string()));
        }
    }
    for child in children(expr).iter().skip(1) {
        if matches!(child, SExpr::List(_)) {
            walk_instance(child, project, path.clone(), found);
        }
    }
}

fn prop(props: &[(String, String)], keys: &[&str]) -> Option<String> {
    for key in keys {
        if let Some((_, value)) = props
            .iter()
            .find(|(name, value)| name == key && !value.is_empty())
        {
            return Some(value.clone());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_lcsc_and_skips_the_library_symbol() {
        let text = r#"
(kicad_sch
  (lib_symbols
    (symbol "Device:R"
      (property "Reference" "R" (at 0 0 0))
      (property "Value" "R" (at 0 0 0))
    )
  )
  (symbol
    (lib_id "Device:R")
    (property "Reference" "R1" (at 0 0 0))
    (property "Value" "10k" (at 0 0 0))
    (property "Footprint" "Resistor_SMD:R_0805" (at 0 0 0))
    (property "LCSC-Fallback" "C2, C3" (at 0 0 0))
    (property "LCSC Part #" "C17414" (at 0 0 0))
    (property "Description" "resistor" (at 0 0 0))
  )
  (sheet
    (property "Sheetfile" "child.kicad_sch" (at 0 0 0))
  )
)
"#;
        let (components, sheets) = components_and_sheets(text, "board").unwrap();
        assert_eq!(components.len(), 1);
        assert_eq!(components[0].reference, "R1");
        assert_eq!(components[0].lcsc.as_deref(), Some("C17414"));
        assert_eq!(components[0].lcsc_fallback.as_deref(), Some("C2, C3"));
        assert_eq!(components[0].symbol, "Device:R");
        assert!(!components[0].dnp);
        assert_eq!(sheets[0].file, "child.kicad_sch");
    }

    #[test]
    fn a_dnp_symbol_is_marked() {
        let text = r#"
(kicad_sch
  (symbol
    (lib_id "Device:C")
    (dnp yes)
    (property "Reference" "C16" (at 0 0 0))
    (property "Value" "DNP" (at 0 0 0))
  )
)
"#;
        let (components, _) = components_and_sheets(text, "board").unwrap();
        assert!(components[0].dnp);
    }

    #[test]
    fn a_mounting_hole_keeps_the_bom_and_position_flags() {
        let text = r#"
(kicad_sch
  (symbol
    (lib_id "Mechanical:MountingHole")
    (in_bom no)
    (in_pos_files no)
    (property "Reference" "H1" (at 0 0 0))
    (property "Value" "MountingHole_3.2mm_M3" (at 0 0 0))
    (property "Footprint" "MountingHole:MountingHole_3.2mm_M3" (at 0 0 0))
  )
)
"#;
        let (components, _) = components_and_sheets(text, "board").unwrap();
        assert!(!components[0].in_bom);
        assert!(!components[0].in_pos_files);
        assert_eq!(
            components[0].footprint,
            "MountingHole:MountingHole_3.2mm_M3"
        );
    }

    #[test]
    fn missing_flags_mean_the_part_is_in_the_bom_and_the_position_file() {
        let text = r#"
(kicad_sch
  (symbol
    (lib_id "Device:R")
    (property "Reference" "R1" (at 0 0 0))
  )
)
"#;
        let (components, _) = components_and_sheets(text, "board").unwrap();
        assert!(components[0].in_bom);
        assert!(components[0].in_pos_files);
    }

    #[test]
    fn placed_symbols_keep_power_symbols_and_skip_the_library() {
        let text = r##"
(kicad_sch
  (lib_symbols
    (symbol "Device:R"
      (property "Reference" "R" (at 0 0 0))
      (property "Value" "R" (at 0 0 0))
      (symbol "R_1_1"
        (pin passive line (at 0 0 0) (length 1) (name "VIN" (effects)) (number "1" (effects)))
      )
    )
  )
  (symbol
    (lib_id "Device:R")
    (uuid "11111111-2222-3333-4444-555555555555")
    (property "Reference" "R1" (at 0 0 0))
    (property "Value" "10k" (at 0 0 0))
  )
  (symbol
    (lib_id "power:+3V3")
    (uuid "aaaaaaaa-bbbb-cccc-dddd-eeeeeeeeeeee")
    (property "Reference" "#PWR057" (at 0 0 0))
    (property "Value" "+3V3" (at 0 0 0))
  )
)
"##;
        let symbols = placed_symbols(text, "board").unwrap();
        assert_eq!(symbols.len(), 2);
        assert_eq!(symbols[0].reference, "R1");
        assert_eq!(symbols[0].value, "10k");
        assert_eq!(symbols[0].uuid, "11111111-2222-3333-4444-555555555555");
        assert_eq!(
            symbols[0].pins,
            [("1".to_string(), "VIN".to_string())].into()
        );
        assert_eq!(symbols[1].reference, "#PWR057");
        let (components, _) = components_and_sheets(text, "board").unwrap();
        assert_eq!(components.len(), 1);
        assert_eq!(components[0].reference, "R1");
    }

    #[test]
    fn each_instance_reference_is_its_own_symbol() {
        let text = r#"
(kicad_sch
  (symbol
    (lib_id "Device:R")
    (uuid "00fe1dd8-4c48-4789-80fe-ae1092b4e42f")
    (property "Reference" "R1" (at 0 0 0))
    (property "Value" "10k" (at 0 0 0))
    (instances
      (project "board"
        (path "/root/sheet-a"
          (reference "R2")
          (unit 1)
        )
        (path "/root/sheet-b"
          (reference "R?")
          (unit 1)
        )
      )
    )
  )
)
"#;
        let symbols = placed_symbols(text, "board").unwrap();
        assert_eq!(symbols.len(), 2);
        assert_eq!(symbols[0].reference, "R2");
        assert_eq!(symbols[0].path, "/root/sheet-a");
        assert_eq!(symbols[0].value, "10k");
        assert_eq!(symbols[1].reference, "R?");
        assert_eq!(symbols[1].path, "/root/sheet-b");
        assert_eq!(symbols[1].uuid, "00fe1dd8-4c48-4789-80fe-ae1092b4e42f");
    }

    #[test]
    fn a_sheet_used_twice_gives_one_component_per_instance() {
        let text = r#"
(kicad_sch
  (symbol
    (lib_id "Device:R")
    (property "Reference" "R1" (at 0 0 0))
    (property "Value" "10k" (at 0 0 0))
    (property "LCSC" "C25804" (at 0 0 0))
    (instances
      (project "board"
        (path "/root/channel-a" (reference "R1") (unit 1))
        (path "/root/channel-b" (reference "R101") (unit 1))
      )
      (project "other-board"
        (path "/x/channel" (reference "R7") (unit 1))
      )
    )
  )
)
"#;
        let (components, _) = components_and_sheets(text, "board").unwrap();
        let references: Vec<&str> = components.iter().map(|c| c.reference.as_str()).collect();
        assert_eq!(references, ["R1", "R101"]);
        assert_eq!(components[1].lcsc.as_deref(), Some("C25804"));
        let (renamed, _) = components_and_sheets(text, "renamed").unwrap();
        assert_eq!(renamed.len(), 3);
    }

    #[test]
    fn a_symbol_without_instances_uses_the_reference_property() {
        let text = r##"
(kicad_sch
  (symbol
    (lib_id "power:GND")
    (property "Reference" "#PWR?" (at 0 0 0))
    (property "Value" "GND" (at 0 0 0))
  )
)
"##;
        let symbols = placed_symbols(text, "board").unwrap();
        assert_eq!(symbols.len(), 1);
        assert_eq!(symbols[0].reference, "#PWR?");
        assert!(symbols[0].path.is_empty());
    }
}

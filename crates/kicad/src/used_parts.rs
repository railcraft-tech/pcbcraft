use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use pcbcraft_application::ports::{SchematicSymbol, SchematicSymbols, UsedPart, UsedParts};
use pcbcraft_domain::net::Component;
use pcbcraft_domain::parts::Supplier;

use crate::fabrication::KiCad;
use crate::net::{
    collect_sheets, components_and_sheets, parts_in_variant, placed_symbols, project_name,
};

impl UsedParts for KiCad {
    fn list(&self, project: &Path, variant: Option<&str>) -> Result<Vec<UsedPart>> {
        let schematic = schematic_of(project);
        let components = match variant {
            Some(name) => parts_in_variant(&self.cli, &schematic, name)?,
            None => usual_parts(&schematic)?,
        };
        let ordered = components.into_iter().filter(|own| own.in_bom && !own.dnp);
        let mut parts = Vec::new();
        for component in ordered {
            if let Some(id) = nonempty(component.lcsc) {
                parts.push(UsedPart {
                    reference: component.reference.clone(),
                    supplier: Supplier::Lcsc,
                    part_id: id,
                    fallback: component.lcsc_fallback.unwrap_or_default(),
                });
            }
            if let Some(id) = nonempty(component.pcbway) {
                parts.push(UsedPart {
                    reference: component.reference,
                    supplier: Supplier::Pcbway,
                    part_id: id,
                    fallback: String::new(),
                });
            }
        }
        Ok(parts)
    }
}

/// The parts of all sheets. This needs no KiCad.
fn usual_parts(schematic: &Path) -> Result<Vec<Component>> {
    let name = project_name(schematic);
    let mut parts = Vec::new();
    for sheet in collect_sheets(schematic)? {
        let text = std::fs::read_to_string(&sheet)
            .with_context(|| format!("cannot read {}", sheet.display()))?;
        parts.extend(components_and_sheets(&text, &name)?.0);
    }
    Ok(parts)
}

impl SchematicSymbols for KiCad {
    fn symbols(&self, project: &Path) -> Result<Vec<SchematicSymbol>> {
        let schematic = schematic_of(project);
        let name = project_name(&schematic);
        let sheets = collect_sheets(&schematic)?;
        let mut symbols = Vec::new();
        for sheet in sheets {
            let text = std::fs::read_to_string(&sheet)
                .with_context(|| format!("cannot read {}", sheet.display()))?;
            let file_name = sheet
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_else(|| sheet.display().to_string());
            for symbol in placed_symbols(&text, &name)? {
                symbols.push(SchematicSymbol {
                    reference: symbol.reference,
                    value: symbol.value,
                    sheet: file_name.clone(),
                    path: symbol.path,
                    uuid: symbol.uuid,
                    pins: symbol.pins,
                });
            }
        }
        Ok(symbols)
    }
}

fn nonempty(value: Option<String>) -> Option<String> {
    value.filter(|text| !text.is_empty())
}

fn schematic_of(path: &Path) -> PathBuf {
    match path.extension().and_then(|ext| ext.to_str()) {
        Some("kicad_pro") | Some("kicad_pcb") => path.with_extension("kicad_sch"),
        _ => path.to_path_buf(),
    }
}

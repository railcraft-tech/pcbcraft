//! Reads the JSON reports of `kicad-cli sch erc` and `kicad-cli pcb drc`.
//!
//! An ERC report lists its violations per sheet, under `sheets[].violations`.
//! A DRC report has three lists: `violations`, `unconnected_items`, and
//! `schematic_parity`. A report with none of these is refused, so a change of
//! format fails the test instead of passing it.

use anyhow::{bail, Context, Result};
use pcbcraft_domain::validate::{Severity, Violation, ViolationItem};
use serde_json::Value;

/// The DRC lists that hold findings.
const DRC_LISTS: [&str; 3] = ["violations", "unconnected_items", "schematic_parity"];

pub fn parse_report(text: &str, check: &str) -> Result<Vec<Violation>> {
    let value: Value = serde_json::from_str(text)?;
    let mut violations = Vec::new();
    let found_sheets = by_sheet(&value, check);
    let mut found = found_sheets.is_some();
    for (path, mut violation) in found_sheets.into_iter().flatten() {
        if !path.is_empty() && path != "/" {
            violation.description = format!("{} (sheet {path})", violation.description);
        }
        violations.push(violation);
    }
    for key in DRC_LISTS {
        if value.get(key).is_some_and(Value::is_array) {
            found = true;
            violations.extend(list(&value, key).iter().map(|item| violation(item, check)));
        }
    }
    if !found {
        bail!("the {check} report has neither sheets nor violations; is kicad-cli a supported version?");
    }
    Ok(violations)
}

/// The findings of an ERC report, each with the name of its page.
pub fn parse_erc(text: &str) -> Result<Vec<(String, Violation)>> {
    let found = by_sheet(&serde_json::from_str(text)?, "erc");
    found.context("the erc report has no sheets; is kicad-cli a supported version?")
}

fn by_sheet(report: &Value, check: &str) -> Option<Vec<(String, Violation)>> {
    let sheets = report.get("sheets")?.as_array()?;
    let found = sheets.iter().flat_map(|sheet| {
        let path = sheet.get("path").and_then(Value::as_str).unwrap_or("");
        let own = list(sheet, "violations").iter();
        own.map(move |item| (path.to_string(), violation(item, check)))
    });
    Some(found.collect())
}

fn list<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

fn violation(item: &Value, check: &str) -> Violation {
    let text = |key: &str| {
        item.get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    };
    let excluded = item
        .get("excluded")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let severity = if excluded {
        Severity::Exclusion
    } else {
        Severity::parse(
            item.get("severity")
                .and_then(Value::as_str)
                .unwrap_or("error"),
        )
    };
    let items = list(item, "items")
        .iter()
        .map(|node| {
            let pos = node.get("pos");
            ViolationItem {
                description: node
                    .get("description")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string(),
                uuid: node.get("uuid").and_then(Value::as_str).map(str::to_string),
                x_mm: pos.and_then(|pos| pos.get("x")).and_then(Value::as_f64),
                y_mm: pos.and_then(|pos| pos.get("y")).and_then(Value::as_f64),
            }
        })
        .collect();
    Violation {
        check: check.to_string(),
        severity,
        kind: text("type"),
        description: text("description"),
        items,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Trimmed from a KiCad 10.0.8 `sch erc --format json` report.
    const ERC: &str = r#"{
      "$schema": "https://schemas.kicad.org/erc.v1.json",
      "coordinate_units": "mm",
      "kicad_version": "10.0.8",
      "sheets": [
        {"path": "/", "uuid_path": "/a", "violations": [
          {"description": "Input Power pin not driven by any Output Power pins",
           "items": [{"description": "Symbol #PWR01 Pin 1", "pos": {"x": 1.5, "y": 2.5}, "uuid": "u1"}],
           "severity": "error", "type": "power_pin_not_driven"}
        ]},
        {"path": "/power/", "uuid_path": "/a/b", "violations": [
          {"description": "Pin not connected", "items": [], "severity": "warning", "type": "pin_not_connected"}
        ]}
      ],
      "source": "board.kicad_sch"
    }"#;

    /// Trimmed from a KiCad 10.0.8 `pcb drc --format json` report.
    const DRC: &str = r#"{
      "coordinate_units": "mm",
      "violations": [
        {"description": "Silkscreen clearance", "items": [{"description": "Segment of D6 on B.Silkscreen", "pos": {"x": 3, "y": 4}, "uuid": "s"}],
         "severity": "warning", "type": "silk_overlap"},
        {"description": "Courtyards overlap", "excluded": true, "items": [], "severity": "error", "type": "courtyards_overlap"}
      ],
      "unconnected_items": [
        {"description": "Missing connection between items",
         "items": [{"description": "Zone 'GND' on F.Cu", "pos": {"x": 21.8, "y": 23.8}, "uuid": "z1"},
                   {"description": "Zone 'GND_1' on In1.Cu", "pos": {"x": 21.8, "y": 23.8}, "uuid": "z2"}],
         "severity": "error", "type": "unconnected_items"}
      ],
      "schematic_parity": []
    }"#;

    #[test]
    fn erc_violations_come_from_every_sheet() {
        let violations = parse_report(ERC, "erc").unwrap();
        assert_eq!(violations.len(), 2);
        assert_eq!(violations[0].kind, "power_pin_not_driven");
        assert_eq!(violations[0].severity, Severity::Error);
        assert_eq!(violations[0].items[0].x_mm, Some(1.5));
        assert!(violations[1].description.ends_with("(sheet /power/)"));
        let by_page = parse_erc(ERC).unwrap();
        assert_eq!(
            (&*by_page[1].0, &*by_page[1].1.description),
            ("/power/", "Pin not connected")
        );
    }

    #[test]
    fn an_unrouted_connection_is_a_drc_error() {
        let violations = parse_report(DRC, "drc").unwrap();
        assert_eq!(violations.len(), 3);
        assert_eq!(violations[1].severity, Severity::Exclusion);
        assert_eq!(violations[2].kind, "unconnected_items");
        assert_eq!(violations[2].severity, Severity::Error);
        assert_eq!(violations[2].items.len(), 2);
    }

    #[test]
    fn a_report_of_an_unknown_shape_is_refused() {
        assert!(parse_report(r#"{"kicad_version": "11.0"}"#, "erc").is_err());
    }
}

//! Every placed schematic symbol has a numbered reference.

use std::path::Path;

use anyhow::{Context, Result};
use serde::Deserialize;
use serde_json::Value;

use super::scheduler::TestContext;
use super::validator::{project_schema, ready_jobs, Job, Line, ValidatorInterface};
use crate::ports::{SchematicSymbol, TestStatus};

pub struct Enumeration;

#[derive(Deserialize)]
struct Spec {
    project: String,
}

impl ValidatorInterface for Enumeration {
    fn type_name(&self) -> &'static str {
        "Enumeration"
    }

    fn groups(&self) -> &'static [&'static str] {
        &["schematics", "quick"]
    }

    fn schema(&self) -> Value {
        project_schema()
    }

    fn run(&self, file_name: &str, spec: &Value, ctx: &TestContext<'_>) -> Result<Vec<Job>> {
        let spec: Spec = serde_json::from_value(spec.clone()).context("spec Enumeration")?;
        let symbols = ctx.symbols.symbols(Path::new(&spec.project))?;
        Ok(ready_jobs(file_name, lines(file_name, &symbols)))
    }
}

/// A reference is numbered when it has a digit and no `?`.
fn is_numbered(reference: &str) -> bool {
    let reference = reference.trim();
    !reference.is_empty()
        && !reference.contains('?')
        && reference.chars().any(|c| c.is_ascii_digit())
}

fn lines(file_name: &str, symbols: &[SchematicSymbol]) -> Vec<Line> {
    let mut missing: Vec<&SchematicSymbol> = symbols
        .iter()
        .filter(|symbol| !is_numbered(&symbol.reference))
        .collect();
    missing.sort_by(|left, right| {
        left.sheet
            .cmp(&right.sheet)
            .then(left.reference.cmp(&right.reference))
            .then(left.uuid.cmp(&right.uuid))
            .then(left.path.cmp(&right.path))
    });
    if missing.is_empty() {
        return vec![Line {
            name: file_name.to_string(),
            subtest: false,
            status: TestStatus::Passed,
            details: vec![count_detail(symbols.len()).into()],
            assertions: 1,
            ..Line::default()
        }];
    }
    missing
        .into_iter()
        .map(|symbol| Line {
            name: line_name(symbol),
            subtest: true,
            status: TestStatus::Failed,
            details: path_detail(symbol).into_iter().map(Into::into).collect(),
            assertions: 1,
            ..Line::default()
        })
        .collect()
}

fn line_name(symbol: &SchematicSymbol) -> String {
    let mut parts = Vec::new();
    let reference = symbol.reference.trim();
    parts.push(if reference.is_empty() {
        "(none)".to_string()
    } else {
        reference.to_string()
    });
    let value = symbol.value.trim();
    if !value.is_empty() {
        parts.push(value.to_string());
    }
    if !symbol.sheet.is_empty() {
        parts.push(symbol.sheet.clone());
    }
    let short = short_uuid(&symbol.uuid);
    if !short.is_empty() {
        parts.push(short);
    }
    parts.join(" ")
}

fn short_uuid(uuid: &str) -> String {
    uuid.chars()
        .filter(|c| c.is_ascii_hexdigit())
        .take(8)
        .collect()
}

fn path_detail(symbol: &SchematicSymbol) -> Vec<String> {
    let path = symbol.path.trim();
    if path.is_empty() {
        Vec::new()
    } else {
        vec![path.to_string()]
    }
}

fn count_detail(count: usize) -> String {
    match count {
        0 => "no symbols".into(),
        1 => "1 symbol".into(),
        n => format!("{n} symbols"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn symbol(reference: &str, value: &str) -> SchematicSymbol {
        SchematicSymbol {
            reference: reference.into(),
            value: value.into(),
            symbol: "Device:R".into(),
            sheet: "board.kicad_sch".into(),
            path: String::new(),
            uuid: "00fe1dd8-4c48-4789-80fe-ae1092b4e42f".into(),
            pins: Default::default(),
        }
    }

    #[test]
    fn numbered_symbols_are_one_passing_line() {
        let lines = lines(
            "enum",
            &[
                symbol("R1", "10k"),
                symbol("C3", "100n"),
                symbol("#PWR057", "+3V3"),
                symbol("SW10", "SW"),
            ],
        );
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].status, TestStatus::Passed);
        assert!(!lines[0].subtest);
        assert_eq!(lines[0].texts(), ["4 symbols"]);
        assert_eq!(lines[0].name, "enum");
    }

    #[test]
    fn a_duplicate_reference_still_passes() {
        let lines = lines("enum", &[symbol("R1", "10k"), symbol("R1", "10k")]);
        assert_eq!(lines[0].status, TestStatus::Passed);
        assert_eq!(lines[0].texts(), ["2 symbols"]);
    }

    #[test]
    fn an_empty_schematic_passes() {
        let lines = lines("enum", &[]);
        assert_eq!(lines[0].status, TestStatus::Passed);
        assert_eq!(lines[0].texts(), ["no symbols"]);
    }

    #[test]
    fn an_unnumbered_symbol_fails_and_names_the_reference() {
        let mut missing = symbol("R?", "10k");
        missing.sheet = "mcp-buttons.kicad_sch".into();
        missing.path = "/root/sheet-b".into();
        let lines = lines(
            "enum",
            &[
                symbol("R1", "1k"),
                missing,
                symbol("#PWR?", "GND"),
                symbol("R", "22"),
            ],
        );
        assert_eq!(lines.len(), 3);
        assert!(lines.iter().all(|line| line.subtest));
        assert!(lines.iter().all(|line| line.status == TestStatus::Failed));
        assert_eq!(lines[0].name, "#PWR? GND board.kicad_sch 00fe1dd8");
        assert_eq!(lines[1].name, "R 22 board.kicad_sch 00fe1dd8");
        assert_eq!(lines[2].name, "R? 10k mcp-buttons.kicad_sch 00fe1dd8");
        assert!(lines[0].details.is_empty());
        assert!(lines[1].details.is_empty());
        assert_eq!(lines[2].texts(), ["/root/sheet-b"]);
    }

    #[test]
    fn a_blank_reference_is_not_numbered() {
        let lines = lines("enum", &[symbol("  ", "10k")]);
        assert_eq!(lines[0].status, TestStatus::Failed);
        assert!(lines[0].name.starts_with("(none) "));
    }

    #[test]
    fn one_numbered_symbol_uses_the_singular_count() {
        let lines = lines("enum", &[symbol("U3", "MCP23017")]);
        assert_eq!(lines[0].texts(), ["1 symbol"]);
    }
}

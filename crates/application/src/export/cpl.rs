//! Five-column JLCPCB CPL on top of the correction engine in `domain::cpl`.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;

use anyhow::{Context, Result};
use pcbcraft_domain::cpl::{correct, parse_bom, Database, LocalDb, PosFile};

#[derive(Debug, Default)]
pub struct CplOptions {
    pub corrections: Vec<String>,
    pub local_yaml: Option<String>,
    pub quiet: bool,
}

pub struct CplOutput {
    pub csv: String,
    pub report: String,
}

pub fn correct_position(
    pos_csv: &str,
    bom_csv: Option<&str>,
    database_csv: &str,
    local_yaml: Option<&str>,
    extra_csv: &[String],
) -> Result<CplOutput> {
    if is_empty(pos_csv) {
        return Ok(CplOutput {
            csv: "Designator,Mid X,Mid Y,Layer,Rotation\n".into(),
            report: String::new(),
        });
    }
    let mut db = Database::parse(database_csv).context("correction database")?;
    for extra in extra_csv {
        db.overlay(Database::parse(extra).context("corrections")?);
    }
    let local = match local_yaml {
        Some(text) => LocalDb::parse(text).context("local database")?,
        None => LocalDb::default(),
    };
    let pos = PosFile::parse(pos_csv).context("position file")?;
    let (bom, warnings) = match bom_csv {
        Some(text) => parse_bom(text).context("BOM")?,
        None => (HashMap::new(), Vec::new()),
    };
    let (cpl, mut report) = correct(&db, &local, &pos, &bom)?;
    report.warnings.extend(warnings);
    let csv = five_columns(&cpl.to_csv()?)?;
    if let Some(bom_csv) = bom_csv {
        report.warnings.extend(mismatches(bom_csv, &csv)?);
    }
    Ok(CplOutput {
        csv,
        report: report.to_string(),
    })
}

/// Parts in only one of the two files. JLCPCB orders from the BOM and places
/// from the CPL, so such a part is bought and left off, or has nothing to place.
fn mismatches(bom_csv: &str, cpl_csv: &str) -> Result<Vec<String>> {
    let names = |text: &str| -> Result<BTreeSet<String>> {
        let text = text.trim_start_matches('\u{feff}');
        let mut reader = csv::ReaderBuilder::new()
            .flexible(true)
            .from_reader(text.as_bytes());
        let headers = reader.headers()?.clone();
        // A BOM from elsewhere may name the column differently; it is then not compared.
        let Some(column) = headers.iter().position(|name| name == "Designator") else {
            return Ok(BTreeSet::new());
        };
        let mut found = BTreeSet::new();
        for record in reader.records() {
            found.extend(super::bom::designators(record?.get(column).unwrap_or("")));
        }
        Ok(found)
    };
    let (bom, cpl) = (names(bom_csv)?, names(cpl_csv)?);
    if bom.is_empty() {
        return Ok(Vec::new());
    }
    let mut warnings = Vec::new();
    for (only, text) in [
        (
            bom.difference(&cpl),
            "in the BOM but not placed (excluded from position files, or not on the board)",
        ),
        (cpl.difference(&bom), "placed but not in the BOM"),
    ] {
        let only: Vec<&str> = only
            .map(String::as_str)
            .filter(|name| !is_fiducial(name))
            .collect();
        if !only.is_empty() {
            warnings.push(format!("{text}: {}", only.join(" ")));
        }
    }
    Ok(warnings)
}

fn is_empty(text: &str) -> bool {
    text.lines().filter(|line| !line.trim().is_empty()).count() <= 1
}

pub fn five_columns(csv_text: &str) -> Result<String> {
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        .from_reader(csv_text.as_bytes());
    let headers = reader.headers().context("CPL header")?.clone();
    let index = |name: &str| {
        headers
            .iter()
            .position(|header| header.eq_ignore_ascii_case(name))
            .with_context(|| format!("missing column {name}"))
    };
    let designator = index("Designator")?;
    let x = index("Mid X")?;
    let y = index("Mid Y")?;
    let layer = index("Layer")?;
    let rotation = index("Rotation")?;
    let mut out = Vec::new();
    {
        let mut writer = csv::WriterBuilder::new()
            .terminator(csv::Terminator::CRLF)
            .from_writer(&mut out);
        writer.write_record(["Designator", "Mid X", "Mid Y", "Layer", "Rotation"])?;
        for record in reader.records() {
            let record = record.context("CPL row")?;
            let reference = record.get(designator).unwrap_or("").trim().to_string();
            if is_fiducial(&reference) {
                continue;
            }
            let layer_cell = record.get(layer).unwrap_or("").trim().to_ascii_lowercase();
            let side = match layer_cell.as_str() {
                "top" => "Top",
                "bottom" => "Bottom",
                _ => "",
            };
            let side = if side.is_empty() {
                record.get(layer).unwrap_or("").trim().to_string()
            } else {
                side.to_string()
            };
            let row = [
                reference,
                record.get(x).unwrap_or("").trim().to_string(),
                record.get(y).unwrap_or("").trim().to_string(),
                side,
                record.get(rotation).unwrap_or("").trim().to_string(),
            ];
            writer.write_record(&row)?;
        }
        writer.flush()?;
    }
    let mut text = String::from_utf8(out).context("writing CPL")?;
    text = text.replace("\r\n", "\n");
    Ok(text)
}

/// `FP1` or `FID1`: a mark for the machine, not a part.
fn is_fiducial(reference: &str) -> bool {
    ["FP", "FID"].iter().any(|prefix| {
        reference
            .strip_prefix(prefix)
            .is_some_and(|number| !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()))
    })
}

#[allow(dead_code)]
pub fn unused_path(path: PathBuf) -> PathBuf {
    path
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_in_only_one_file_are_named() {
        let bom = "Designator,Comment\n\"R1,R2\",1k\nJ1,USB\nFID1,x\n";
        let cpl = "Designator,Mid X\nR1,1\nR2,2\nU9,3\n";
        assert_eq!(
            mismatches(bom, cpl).unwrap(),
            [
                "in the BOM but not placed (excluded from position files, or not on the board): J1",
                "placed but not in the BOM: U9"
            ]
        );
    }

    #[test]
    fn drops_fiducials_and_normalizes_the_layer() {
        let csv = "\
Designator,Mid X,Mid Y,Layer,Rotation
R1,1,2,top,90
FP1,0,0,bottom,0
";
        let out = five_columns(csv).unwrap();
        assert!(out.contains("R1,1,2,Top,90"));
        assert!(!out.contains("FP1"));
        assert!(out.starts_with("Designator,Mid X,Mid Y,Layer,Rotation\n"));
    }
}

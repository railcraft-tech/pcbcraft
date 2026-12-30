//! Five-column JLCPCB CPL on top of the correction engine in `domain::cpl`.

use std::collections::HashMap;
use std::path::Path;

use anyhow::{Context, Result};
use pcbcraft_domain::cpl::{correct, parse_bom, Database, LocalDb, PosFile, Report};

pub struct CplOutput {
    pub csv: String,
    pub report: Report,
}

impl CplOutput {
    /// What was changed: every part, or only what a rule did.
    pub fn told(&self, is_verbose: bool) -> String {
        match is_verbose {
            true => self.report.to_string(),
            false => self.report.summary(),
        }
    }
}

/// The corrections of a project from the text of their file.
pub fn corrections_of(text: Option<&str>) -> Result<Option<LocalDb>> {
    let parsed = text.map(LocalDb::parse).transpose();
    parsed.context("local database")
}

pub fn correct_position(
    pos_csv: &str,
    bom_csv: Option<&str>,
    database_csv: &str,
    local: Option<LocalDb>,
    extra_csv: &[String],
) -> Result<CplOutput> {
    if is_empty(pos_csv) {
        return Ok(CplOutput {
            csv: "Designator,Mid X,Mid Y,Layer,Rotation\n".into(),
            report: Report::default(),
        });
    }
    let mut db = Database::parse(database_csv).context("correction database")?;
    for extra in extra_csv {
        db.overlay(Database::parse(extra).context("corrections")?);
    }
    let local = local.unwrap_or_default();
    let pos = PosFile::parse(pos_csv).context("position file")?;
    let (bom, warnings) = match bom_csv {
        Some(text) => parse_bom(text).context("BOM")?,
        None => (HashMap::new(), Vec::new()),
    };
    let (cpl, mut report) = correct(&db, &local, &pos, &bom)?;
    report.warnings.extend(warnings);
    let csv = five_columns(&cpl.to_csv()?)?;
    Ok(CplOutput { csv, report })
}

/// What to say about a file of corrections that lies beside the project, when
/// nobody named it.
pub fn unused_corrections_note(file: &Path) -> String {
    format!(
        "{} is not used: name it in pcbcraft.yaml under `export` as `corrections`, or pass it as `local`",
        file.display()
    )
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
pub(super) fn is_fiducial(reference: &str) -> bool {
    ["FP", "FID"].iter().any(|prefix| {
        reference
            .strip_prefix(prefix)
            .is_some_and(|number| !number.is_empty() && number.chars().all(|c| c.is_ascii_digit()))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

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

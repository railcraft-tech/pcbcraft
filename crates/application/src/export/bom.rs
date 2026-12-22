//! The JLCPCB bill of materials from KiCad's BOM export.

use anyhow::{Context, Result};
use pcbcraft_domain::parts::LCSC_FIELDS;

pub struct JlcpcbBom {
    /// `Designator`, `Comment`, `Footprint`, `LCSC Part #`.
    pub csv: String,
    /// Designators on rows without an LCSC number. JLCPCB cannot place them.
    pub without_number: Vec<String>,
}

/// Merge the columns that can hold an LCSC number into `LCSC Part #`, the
/// first filled one winning, and replace a comment that contains a comma with
/// the footprint name, because JLCPCB splits it.
pub fn jlcpcb_bom(csv_text: &str) -> Result<JlcpcbBom> {
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        .from_reader(csv_text.as_bytes());
    let headers = reader.headers().context("BOM header")?.clone();
    let column = |name: &str| headers.iter().position(|header| header == name);
    let designator = column("Designator").context("BOM has no Designator column")?;
    let comment = column("Comment").context("BOM has no Comment column")?;
    let footprint = column("Footprint").context("BOM has no Footprint column")?;
    let numbers: Vec<usize> = LCSC_FIELDS.iter().filter_map(|name| column(name)).collect();
    let mut out = Vec::new();
    let mut without_number = Vec::new();
    {
        let mut writer = csv::WriterBuilder::new()
            .quote_style(csv::QuoteStyle::Always)
            .from_writer(&mut out);
        writer.write_record(["Designator", "Comment", "Footprint", "LCSC Part #"])?;
        for record in reader.records() {
            let record = record.context("BOM")?;
            let cell = |index: usize| record.get(index).unwrap_or("");
            let number = numbers
                .iter()
                .map(|index| cell(*index).trim())
                .find(|number| !number.is_empty())
                .unwrap_or("");
            if number.is_empty() {
                without_number.extend(designators(cell(designator)));
            }
            let comment = if cell(comment).contains(',') {
                let name = cell(footprint);
                name.rsplit_once(':').map_or(name, |(_, name)| name)
            } else {
                cell(comment)
            };
            writer.write_record([cell(designator), comment, cell(footprint), number])?;
        }
        writer.flush()?;
    }
    Ok(JlcpcbBom {
        csv: String::from_utf8(out).context("writing BOM")?,
        without_number,
    })
}

/// `R1,R2` as names.
pub(super) fn designators(cell: &str) -> impl Iterator<Item = String> + '_ {
    cell.split(',')
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn comma_in_comment_becomes_the_footprint_name() {
        let csv = "Designator,Comment,Footprint,LCSC Part #\n\"R1\",\"1k, 1%\",\"Resistor_SMD:R_0805\",\"C1\"\n";
        let bom = jlcpcb_bom(csv).unwrap();
        assert!(bom.csv.contains("\"R_0805\""));
        assert!(!bom.csv.contains("1k, 1%"));
        assert!(bom.without_number.is_empty());
    }

    #[test]
    fn rows_grouped_by_value_keep_their_own_values() {
        let csv = "Designator,Comment,Footprint,LCSC Part #\n\"C1,C2\",\"100n\",\"Capacitor_SMD:C_0402\",\"\"\n\"C3\",\"1u\",\"Capacitor_SMD:C_0402\",\"\"\n";
        let bom = jlcpcb_bom(csv).unwrap();
        assert!(bom.csv.contains("\"C1,C2\",\"100n\""), "{}", bom.csv);
        assert!(bom.csv.contains("\"C3\",\"1u\""), "{}", bom.csv);
        assert_eq!(bom.without_number, ["C1", "C2", "C3"]);
    }

    #[test]
    fn the_number_comes_from_whichever_field_is_filled() {
        let csv = "Designator,Comment,Footprint,LCSC,LCSC Part #,LCSC Part Number,LCSC Part\nR1,1k,R,C1,,,\nR2,2k,R,,C2,,\nR3,3k,R,,,,C3\n";
        let bom = jlcpcb_bom(csv).unwrap();
        assert_eq!(
            bom.csv,
            "\"Designator\",\"Comment\",\"Footprint\",\"LCSC Part #\"\n\"R1\",\"1k\",\"R\",\"C1\"\n\"R2\",\"2k\",\"R\",\"C2\"\n\"R3\",\"3k\",\"R\",\"C3\"\n"
        );
        assert!(bom.without_number.is_empty());
    }
}

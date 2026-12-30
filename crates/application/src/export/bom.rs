//! The JLCPCB bill of materials from KiCad's BOM export.

use anyhow::{bail, Context, Result};
use pcbcraft_domain::names::{natural, unknown};
use pcbcraft_domain::parts::{FallbackChoice, LCSC_FALLBACK_FIELD, LCSC_FIELDS};

pub struct JlcpcbBom {
    /// `Designator`, `Comment`, `Footprint`, `LCSC Part #`.
    pub csv: String,
    /// Designators on rows without an LCSC number. JLCPCB cannot place them.
    pub without_number: Vec<String>,
}

/// A row of the bill: parts with the same number, value, and footprint.
struct Row {
    designators: Vec<String>,
    comment: String,
    footprint: String,
    number: String,
}

/// Merge the columns that can hold an LCSC number into `LCSC Part #`, the
/// first filled one winning, and replace a comment that contains a comma with
/// the footprint name, because JLCPCB splits it. `choices` are the symbols for
/// which a spare part is ordered.
pub fn jlcpcb_bom(csv_text: &str, choices: &[FallbackChoice]) -> Result<JlcpcbBom> {
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        .from_reader(csv_text.as_bytes());
    let headers = reader.headers().context("BOM header")?.clone();
    let column = |name: &str| headers.iter().position(|header| header == name);
    let designator = column("Designator").context("BOM has no Designator column")?;
    let comment = column("Comment").context("BOM has no Comment column")?;
    let footprint = column("Footprint").context("BOM has no Footprint column")?;
    let numbers: Vec<usize> = LCSC_FIELDS.iter().filter_map(|name| column(name)).collect();
    let fallback = column(LCSC_FALLBACK_FIELD);
    let mut rows: Vec<Row> = Vec::new();
    let mut names: Vec<String> = Vec::new();
    for record in reader.records() {
        let record = record.context("BOM")?;
        let cell = |index: usize| record.get(index).unwrap_or("");
        let mut own = numbers.iter().map(|index| cell(*index).trim());
        let own = own.find(|number| !number.is_empty()).unwrap_or("");
        for name in designators(cell(designator)) {
            let choice = choices.iter().find(|choice| choice.reference == name);
            let number = match choice {
                Some(choice) => choice.number(own, fallback.map_or("", cell))?,
                None => own.to_string(),
            };
            let same = |row: &&mut Row| {
                (row.comment.as_str(), row.footprint.as_str(), &row.number)
                    == (cell(comment), cell(footprint), &number)
            };
            names.push(name.clone());
            match rows.iter_mut().find(same) {
                Some(row) => row.designators.push(name),
                None => rows.push(Row {
                    designators: vec![name],
                    comment: cell(comment).to_string(),
                    footprint: cell(footprint).to_string(),
                    number,
                }),
            }
        }
    }
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    for choice in choices {
        if !names.contains(&choice.reference.as_str()) {
            bail!(unknown("part in the BOM", &choice.reference, &names));
        }
    }
    for row in &mut rows {
        row.designators.sort_by_cached_key(|name| natural(name));
    }
    let without_number = rows.iter().filter(|row| row.number.is_empty());
    let without_number = without_number.flat_map(|row| row.designators.iter().cloned());
    Ok(JlcpcbBom {
        without_number: without_number.collect(),
        csv: written(&rows)?,
    })
}

fn written(rows: &[Row]) -> Result<String> {
    let mut writer = csv::WriterBuilder::new()
        .quote_style(csv::QuoteStyle::Always)
        .from_writer(Vec::new());
    writer.write_record(["Designator", "Comment", "Footprint", "LCSC Part #"])?;
    for row in rows {
        let comment = if row.comment.contains(',') {
            let name = row.footprint.as_str();
            name.rsplit_once(':').map_or(name, |(_, name)| name)
        } else {
            &row.comment
        };
        let designators = row.designators.join(",");
        writer.write_record([&designators, comment, &row.footprint, &row.number])?;
    }
    String::from_utf8(writer.into_inner().context("writing BOM")?).context("writing BOM")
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
        let bom = jlcpcb_bom(csv, &[]).unwrap();
        assert!(bom.csv.contains("\"R_0805\""));
        assert!(!bom.csv.contains("1k, 1%"));
        assert!(bom.without_number.is_empty());
    }

    #[test]
    fn rows_grouped_by_value_keep_their_own_values() {
        let csv = "Designator,Comment,Footprint,LCSC Part #\n\"C1,C2\",\"100n\",\"Capacitor_SMD:C_0402\",\"\"\n\"C3\",\"1u\",\"Capacitor_SMD:C_0402\",\"\"\n";
        let bom = jlcpcb_bom(csv, &[]).unwrap();
        assert!(bom.csv.contains("\"C1,C2\",\"100n\""), "{}", bom.csv);
        assert!(bom.csv.contains("\"C3\",\"1u\""), "{}", bom.csv);
        assert_eq!(bom.without_number, ["C1", "C2", "C3"]);
    }

    #[test]
    fn the_number_comes_from_whichever_field_is_filled() {
        let csv = "Designator,Comment,Footprint,LCSC,LCSC Part #,LCSC Part Number,LCSC Part\nR1,1k,R,C1,,,\nR2,2k,R,,C2,,\nR3,3k,R,,,,C3\n";
        let bom = jlcpcb_bom(csv, &[]).unwrap();
        assert_eq!(
            bom.csv,
            "\"Designator\",\"Comment\",\"Footprint\",\"LCSC Part #\"\n\"R1\",\"1k\",\"R\",\"C1\"\n\"R2\",\"2k\",\"R\",\"C2\"\n\"R3\",\"3k\",\"R\",\"C3\"\n"
        );
        assert!(bom.without_number.is_empty());
    }

    const SWITCHES: &str = "Designator,Comment,Footprint,LCSC,LCSC-Fallback\n\
        \"SW1,SW3\",Up,SW,C1,\"C2, C3\"\nSW2,Up,SW,C1,\n";

    fn ordered(choices: &[&str]) -> Result<Vec<String>> {
        let choices: Vec<String> = choices.iter().map(|text| text.to_string()).collect();
        let bom = jlcpcb_bom(SWITCHES, &FallbackChoice::parse_all(&choices)?)?;
        let rows = bom.csv.lines().skip(1);
        Ok(rows.map(|row| row.replace('"', "")).collect())
    }

    #[test]
    fn a_spare_part_that_is_not_asked_for_changes_nothing() {
        assert_eq!(ordered(&[]).unwrap(), ["SW1,SW2,SW3,Up,SW,C1"]);
    }

    #[test]
    fn a_row_is_split_when_only_one_of_its_parts_takes_a_spare() {
        assert_eq!(
            ordered(&["SW1"]).unwrap(),
            ["SW1,Up,SW,C2", "SW2,SW3,Up,SW,C1"]
        );
        assert_eq!(
            ordered(&["SW3=C3", "SW1=C3"]).unwrap(),
            ["SW1,SW3,Up,SW,C3", "SW2,Up,SW,C1"]
        );
    }

    #[test]
    fn a_spare_part_that_the_symbol_does_not_have_is_refused() {
        for (choice, expected) in [
            ("SW2", "SW2 has no spare part"),
            ("SW1=C9", "C9 is no spare part of SW1"),
            ("SW11", "no part in the BOM 'SW11'"),
        ] {
            let error = ordered(&[choice]).unwrap_err().to_string();
            assert!(error.contains(expected), "{error}");
        }
    }
}

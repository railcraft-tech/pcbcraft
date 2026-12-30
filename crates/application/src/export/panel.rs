//! The BOM and the CPL of a panel, from the schematic of its one board. A part
//! has the name of its copy behind its own there: `R1_B2`.

use std::collections::btree_map::{BTreeMap, Entry};
use std::collections::BTreeSet;

use anyhow::{Context, Result};
use pcbcraft_domain::names::natural;
use pcbcraft_domain::panel::part_of;

use super::bom::designators;
use super::cpl::{correct_position, CplOutput};

/// The names of the copies that the parts of a board belong to: `B1`, `B2`.
pub fn copies<'a>(references: impl Iterator<Item = &'a str>) -> Vec<String> {
    let names = references.filter_map(|name| part_of(name).map(|(_, copy)| copy));
    let mut names: Vec<&str> = names.collect::<BTreeSet<_>>().into_iter().collect();
    names.sort_by_key(|name| natural(name));
    names.into_iter().map(str::to_string).collect()
}

/// The BOM of one board with the parts of every copy.
pub fn bom_of_copies(bom_csv: &str, copies: &[String]) -> Result<String> {
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        .from_reader(bom_csv.as_bytes());
    let headers = reader.headers().context("BOM header")?.clone();
    let column = headers.iter().position(|name| name == "Designator");
    let column = column.context("BOM has no Designator column")?;
    let mut writer = csv::WriterBuilder::new()
        .quote_style(csv::QuoteStyle::Always)
        .from_writer(Vec::new());
    writer.write_record(&headers)?;
    for record in reader.records() {
        let record = record.context("BOM")?;
        let cells = record.iter().enumerate().map(|(index, cell)| {
            if index != column {
                return cell.to_string();
            }
            let names = copies
                .iter()
                .flat_map(|copy| designators(cell).map(move |part| format!("{part}_{copy}")));
            names.collect::<Vec<_>>().join(",")
        });
        writer.write_record(cells.collect::<Vec<_>>())?;
    }
    let bytes = writer.into_inner().context("writing BOM")?;
    String::from_utf8(bytes).context("writing BOM")
}

pub struct PanelCpl {
    pub csv: String,
    /// The name of each copy, and what was done to its parts.
    copies: Vec<(String, CplOutput)>,
}

impl PanelCpl {
    /// Like [`CplOutput::told`]. The copies are the same, so what is said about
    /// one mostly holds for all, and then it is said once.
    pub fn told(&self, is_verbose: bool) -> String {
        let mut reports: Vec<(String, Vec<&str>)> = Vec::new();
        for (copy, own) in &self.copies {
            let report = own.told(is_verbose);
            match reports.iter_mut().find(|(other, _)| *other == report) {
                Some((_, copies)) => copies.push(copy),
                None => reports.push((report, vec![copy])),
            }
        }
        let is_one = reports.len() == 1;
        let reports = reports.into_iter().filter(|(report, _)| !report.is_empty());
        let reports = reports.map(|(report, copies)| match is_one {
            true => format!("each of the {} boards:\n{report}", copies.len()),
            false => format!("{}:\n{report}", copies.join(", ")),
        });
        reports.collect()
    }
}

/// Corrects each copy like the board itself, so what the corrections say about
/// `R1` holds for `R1_B1` and `R1_B2`. `bom_csv` is that of one board.
pub fn correct_panel(
    pos_csv: &str,
    bom_csv: Option<&str>,
    database_csv: &str,
    local_yaml: Option<&str>,
    extra_csv: &[String],
) -> Result<PanelCpl> {
    let mut csv = String::new();
    let mut copies = Vec::new();
    for (copy, positions) in by_copy(pos_csv)? {
        let own = correct_position(&positions, bom_csv, database_csv, local_yaml, extra_csv)?;
        let mut lines = own.csv.lines();
        let header = lines.next().unwrap_or_default();
        if csv.is_empty() {
            csv = format!("{header}\n");
        }
        for line in lines {
            // The five columns start with the designator, which has no comma.
            let (part, rest) = line.split_once(',').context("CPL row")?;
            csv.push_str(&match copy.as_str() {
                "" => format!("{part},{rest}\n"),
                copy => format!("{part}_{copy},{rest}\n"),
            });
        }
        copies.push((copy, own));
    }
    Ok(PanelCpl { csv, copies })
}

/// The position file of each copy with the names that the board has.
fn by_copy(pos_csv: &str) -> Result<BTreeMap<String, String>> {
    let mut reader = csv::ReaderBuilder::new()
        .flexible(true)
        .from_reader(pos_csv.as_bytes());
    let headers = reader.headers().context("position file")?.clone();
    let column = headers
        .iter()
        .position(|name| matches!(name.trim(), "Ref" | "Designator"));
    let column = column.context("the position file has no Ref column")?;
    let mut writers: BTreeMap<String, csv::Writer<Vec<u8>>> = BTreeMap::new();
    for record in reader.records() {
        let record = record.context("position file")?;
        let name = record.get(column).unwrap_or("");
        let (part, copy) = part_of(name).unwrap_or((name, ""));
        let cells = record.iter().enumerate();
        let cells = cells.map(|(index, cell)| if index == column { part } else { cell });
        let writer = match writers.entry(copy.to_string()) {
            Entry::Occupied(own) => own.into_mut(),
            Entry::Vacant(own) => {
                let mut writer = csv::Writer::from_writer(Vec::new());
                writer.write_record(&headers)?;
                own.insert(writer)
            }
        };
        writer.write_record(cells)?;
    }
    let texts = writers.into_iter().map(|(copy, writer)| {
        let bytes = writer.into_inner().context("position file")?;
        Ok((copy, String::from_utf8(bytes)?))
    });
    texts.collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_copy_is_in_the_bom_with_each_part_once() {
        let parts = ["R1_B1", "TAB1", "R1_B10", "R1_B2", "FID1", "C1_B2"];
        assert_eq!(copies(parts.into_iter()), ["B1", "B2", "B10"]);
        let copies = ["B1", "B2"].map(str::to_string);
        let bom = "Designator,Comment,Footprint\n\"R1,R2\",10k,R_0603\nU1,\"a, b\",SOT\n";
        let all = bom_of_copies(bom, &copies).unwrap();
        assert_eq!(
            all,
            r#""Designator","Comment","Footprint"
"R1_B1,R2_B1,R1_B2,R2_B2","10k","R_0603"
"U1_B1,U1_B2","a, b","SOT"
"#
        );
    }

    #[test]
    fn a_correction_of_a_part_holds_for_each_copy() {
        let pos = "Ref,Val,Package,PosX,PosY,Rot,Side\n\"R1_B1\",\"10k\",\"R_0603\",1.0,2.0,0.0,top\n\"R1_B2\",\"10k\",\"R_0603\",11.0,2.0,0.0,top\n";
        let local = "transformations:\n  - ref: R1\n    rotation: 90\n";
        let database = "\"Footprint pattern\",\"Correction\"\n\"^Nothing\",\"0\"\n";
        let plain = correct_panel(pos, None, database, None, &[]).unwrap();
        assert_eq!(plain.csv.lines().count(), 3, "{}", plain.csv);
        assert!(plain.csv.contains("R1_B2,11"), "{}", plain.csv);
        let told = plain.told(false);
        assert!(
            told.starts_with("each of the 2 boards:\nChanged parts: 0 of 1."),
            "{told}"
        );
        let turned = correct_panel(pos, None, database, Some(local), &[]);
        let turned = turned.unwrap().csv;
        let rows: Vec<&str> = turned.lines().skip(1).collect();
        assert!(rows.iter().all(|row| row.contains("Top,90")), "{turned}");
    }
}

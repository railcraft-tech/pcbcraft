//! The BOM and the CPL of a panel, from the schematics of its boards. A part has
//! the name of its copy behind its own there: `R1_B2`.

use std::collections::btree_map::{BTreeMap, Entry};
use std::collections::BTreeSet;

use anyhow::{bail, ensure, Context, Result};
use pcbcraft_domain::cpl::LocalDb;
use pcbcraft_domain::names::natural;
use pcbcraft_domain::panel::part_of;
use pcbcraft_domain::parts::FallbackChoice;

use super::bom::designators;
use super::cpl::{correct_position, corrections_of, CplOutput};
use super::lists::ListComparison;

/// A board of a panel, and what the lists of the panel need of it.
#[derive(Debug, Clone, Default)]
pub struct PanelPart {
    /// What it is called when there are several.
    pub name: Option<String>,
    /// `B1`, `B2`, and so on.
    pub copies: Vec<String>,
    /// Those of them that are turned by 180 degrees.
    pub turned: Vec<String>,
    /// That of the board alone.
    pub bom: String,
    /// The corrections of its project.
    pub corrections: Option<String>,
}

/// The names of the copies that the parts of a board belong to: `B1`, `B2`.
pub fn copies<'a>(references: impl Iterator<Item = &'a str>) -> Vec<String> {
    let names = references.filter_map(|name| part_of(name).map(|(_, copy)| copy));
    let mut names: Vec<&str> = names.collect::<BTreeSet<_>>().into_iter().collect();
    names.sort_by_key(|name| natural(name));
    names.into_iter().map(str::to_string).collect()
}

/// The BOM of all boards with the parts of every copy. What two boards order in the
/// same words is one row.
pub fn bom_of_panel(boards: &[PanelPart]) -> Result<String> {
    let mut header: Option<csv::StringRecord> = None;
    // The cells of each row, without the designators, and those.
    let mut rows: Vec<(Vec<String>, Vec<String>)> = Vec::new();
    for board in boards {
        let mut reader = csv::ReaderBuilder::new()
            .flexible(true)
            .from_reader(board.bom.as_bytes());
        let own = reader.headers().context("BOM header")?.clone();
        let column = own.iter().position(|name| name == "Designator");
        let column = column.context("BOM has no Designator column")?;
        let same = header.get_or_insert_with(|| own.clone());
        ensure!(*same == own, "the BOMs of the boards have other columns");
        for record in reader.records() {
            let record = record.context("BOM")?;
            let mut cells: Vec<String> = record.iter().map(str::to_string).collect();
            let parts = std::mem::take(&mut cells[column]);
            let parts: Vec<String> = designators(&parts).collect();
            let copies = board.copies.iter();
            let names =
                copies.flat_map(|copy| parts.iter().map(move |own| format!("{own}_{copy}")));
            match rows.iter_mut().find(|(own, _)| *own == cells) {
                Some((_, all)) => all.extend(names),
                None => rows.push((cells, names.collect())),
            }
        }
    }
    let header = header.context("the panel has no board")?;
    let column = header.iter().position(|name| name == "Designator");
    let mut writer = csv::WriterBuilder::new()
        .quote_style(csv::QuoteStyle::Always)
        .from_writer(Vec::new());
    writer.write_record(&header)?;
    for (mut cells, names) in rows {
        cells[column.unwrap_or(0)] = names.join(",");
        writer.write_record(cells)?;
    }
    let bytes = writer.into_inner().context("writing BOM")?;
    String::from_utf8(bytes).context("writing BOM")
}

/// The spare parts that are ordered for each board. With several boards `SW1_B3`
/// is the part of the board that has this copy, for all of its copies.
pub fn choices_of(
    choices: &[FallbackChoice],
    boards: &[PanelPart],
) -> Result<Vec<Vec<FallbackChoice>>> {
    if boards.len() < 2 {
        return Ok(vec![choices.to_vec(); boards.len()]);
    }
    let mut found = vec![Vec::new(); boards.len()];
    for choice in choices {
        let own = part_of(&choice.reference).and_then(|(part, copy)| {
            let has = |board: &PanelPart| board.copies.iter().any(|own| own == copy);
            Some((part, boards.iter().position(has)?))
        });
        let Some((part, board)) = own else {
            let names = boards.iter().filter_map(|board| {
                let (copy, name) = (board.copies.first()?, board.name.as_ref()?);
                Some(format!("{}_{copy} of {name}", choice.reference))
            });
            bail!(
                "this panel has several boards, so a spare part is asked for with the name that the part has on a copy: {}. It holds for all copies of the board",
                names.collect::<Vec<_>>().join(", or ")
            );
        };
        found[board].push(FallbackChoice {
            reference: part.to_string(),
            number: choice.number.clone(),
        });
    }
    Ok(found)
}

/// Whether both lists of an order are about the same parts. What is wrong on every
/// copy of a board is said once, as on the board.
pub fn compare_panel(boards: &[PanelPart], positions: &str) -> Result<Option<ListComparison>> {
    let found = ListComparison::of(&bom_of_panel(boards)?, positions)?;
    Ok(found.map(|found| found.of_each_board(boards)))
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

/// Corrects each copy like the board itself, so what the corrections of a board
/// say about `R1` holds for `R1_B1` and `R1_B2`.
pub fn correct_panel(
    pos_csv: &str,
    boards: &[PanelPart],
    database_csv: &str,
    extra_csv: &[String],
) -> Result<PanelCpl> {
    let mut csv = String::new();
    let mut copies = Vec::new();
    for (copy, positions) in by_copy(pos_csv)? {
        let board = boards.iter().find(|board| board.copies.contains(&copy));
        // What stands beside the boards has no copy.
        let board = board.or(boards.first()).context("the panel has no board")?;
        let bom = Some(board.bom.as_str());
        let corrections = corrections_of(board.corrections.as_deref())?;
        let corrections = match board.turned.contains(&copy) {
            true => corrections.map(LocalDb::upside_down),
            false => corrections,
        };
        let own = correct_position(&positions, bom, database_csv, corrections, extra_csv)?;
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

    fn board(name: &str, copies: &[&str], bom: &str) -> PanelPart {
        PanelPart {
            name: (!name.is_empty()).then(|| name.to_string()),
            copies: copies.iter().map(|own| own.to_string()).collect(),
            bom: bom.to_string(),
            ..PanelPart::default()
        }
    }

    #[test]
    fn every_copy_is_in_the_bom_with_each_part_once() {
        let parts = ["R1_B1", "TAB1", "R1_B10", "R1_B2", "FID1", "C1_B2"];
        assert_eq!(copies(parts.into_iter()), ["B1", "B2", "B10"]);
        let bom = "Designator,Comment,Footprint\n\"R1,R2\",10k,R_0603\nU1,\"a, b\",SOT\n";
        let all = bom_of_panel(&[board("", &["B1", "B2"], bom)]).unwrap();
        assert_eq!(
            all,
            r#""Designator","Comment","Footprint"
"R1_B1,R2_B1,R1_B2,R2_B2","10k","R_0603"
"U1_B1,U1_B2","a, b","SOT"
"#
        );
    }

    const HEADER: &str = "Designator,Comment,Footprint,LCSC Part #\n";

    #[test]
    fn two_boards_order_the_same_part_in_one_row() {
        let main = format!("{HEADER}\"R1,R2\",10k,R_0603,C1\nU1,MCU,QFN,C2\n");
        let relay = format!("{HEADER}R1,22k,R_0603,C3\nR7,10k,R_0603,C1\nJ1,Plug,J,\n");
        let boards = [
            board("main", &["B1", "B2"], &main),
            board("relay", &["B3"], &relay),
        ];
        let all = bom_of_panel(&boards).unwrap().replace('"', "");
        assert_eq!(
            all.lines().skip(1).collect::<Vec<_>>(),
            [
                "R1_B1,R2_B1,R1_B2,R2_B2,R7_B3,10k,R_0603,C1",
                "U1_B1,U1_B2,MCU,QFN,C2",
                "R1_B3,22k,R_0603,C3",
                "J1_B3,Plug,J,",
            ]
        );
        // U1 is on no copy of the first board, and the plug has no number.
        let placed = "R1_B1 R2_B1 R1_B2 R2_B2 R1_B3 R7_B3 J1_B3".split(' ');
        let placed: Vec<String> = placed.map(|own| format!("{own},1\n")).collect();
        let cpl = format!("Designator,Mid X\n{}", placed.concat());
        let found = compare_panel(&boards, &cpl).unwrap().unwrap();
        assert_eq!(found.not_placed, ["main:U1"]);
        assert_eq!(found.without_number, ["relay:J1"]);
        assert!(found.not_in_bom.is_empty(), "{found}");
    }

    #[test]
    fn a_spare_part_is_asked_for_on_a_copy() {
        let boards = [
            board("main", &["B1", "B2"], ""),
            board("relay", &["B3"], ""),
        ];
        let of = |text: &str| {
            let choices = FallbackChoice::parse_all(&[text.to_string()]).unwrap();
            choices_of(&choices, &boards)
        };
        let found = of("SW1_B2=C5,SW1_B3").unwrap();
        let [main, relay] = &found[..] else {
            panic!("two boards");
        };
        assert_eq!(main[0].number.as_deref(), Some("C5"));
        assert_eq!(
            (relay[0].reference.as_str(), &relay[0].number),
            ("SW1", &None)
        );
        for wrong in ["SW1", "SW1_B4"] {
            let error = of(wrong).unwrap_err().to_string();
            assert!(error.contains("_B1 of main, or "), "{error}");
        }
        let one = [board("", &["B1", "B2"], "")];
        let choices = FallbackChoice::parse_all(&["SW1".to_string()]).unwrap();
        assert_eq!(choices_of(&choices, &one).unwrap()[0][0].reference, "SW1");
    }

    #[test]
    fn a_correction_of_a_part_holds_for_each_copy() {
        let pos = "Ref,Val,Package,PosX,PosY,Rot,Side\n\"R1_B1\",\"10k\",\"R_0603\",1.0,2.0,0.0,top\n\"R1_B2\",\"10k\",\"R_0603\",11.0,2.0,0.0,top\n";
        let local = "transformations:\n  - ref: R1\n    rotation: 90\n";
        let database = "\"Footprint pattern\",\"Correction\"\n\"^Nothing\",\"0\"\n";
        let bom = format!("{HEADER}R1,10k,R_0603,C1\n");
        let own = board("", &["B1", "B2"], &bom);
        let plain = correct_panel(pos, std::slice::from_ref(&own), database, &[]).unwrap();
        assert_eq!(plain.csv.lines().count(), 3, "{}", plain.csv);
        assert!(plain.csv.contains("R1_B2,11"), "{}", plain.csv);
        let told = plain.told(false);
        assert!(
            told.starts_with("each of the 2 boards:\nChanged parts: 0 of 1."),
            "{told}"
        );
        let corrected = PanelPart {
            corrections: Some(local.into()),
            ..own
        };
        // A plug that goes 1.3 mm up on the board goes down where that is turned.
        let moved = PanelPart {
            corrections: Some("transformations:\n  - ref: R1\n    x: 0.5\n    y: 1.3\n".into()),
            turned: vec!["B2".into()],
            ..corrected.clone()
        };
        let moved = correct_panel(pos, &[moved], database, &[]).unwrap().csv;
        assert!(
            moved.contains("R1_B1,1.500000,3.300000,")
                && moved.contains("R1_B2,10.500000,0.700000,"),
            "{moved}"
        );
        let turned = correct_panel(pos, std::slice::from_ref(&corrected), database, &[]);
        let turned = turned.unwrap().csv;
        let rows: Vec<&str> = turned.lines().skip(1).collect();
        assert!(rows.iter().all(|row| row.contains("Top,90")), "{turned}");
        // Another board has an R1 as well, and corrections of its own.
        let first = PanelPart {
            copies: vec!["B1".into()],
            ..corrected
        };
        let boards = [first, board("relay", &["B2"], &bom)];
        let both = correct_panel(pos, &boards, database, &[]).unwrap().csv;
        let rows: Vec<&str> = both.lines().skip(1).collect();
        assert!(
            rows[0].starts_with("R1_B1") && rows[0].contains("Top,90"),
            "{both}"
        );
        assert!(
            rows[1].starts_with("R1_B2") && rows[1].contains("Top,0"),
            "{both}"
        );
    }
}

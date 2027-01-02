//! Combines the database and the position file into a corrected CPL.

use std::collections::{BTreeMap, HashMap};

use anyhow::{Context, Result};

use super::db::{footprint_item, Database, Hit};
use super::fit::Laid;
use super::local::LocalDb;
use super::placement::{
    angular_separation, format_mm, format_number, jlc_rotation, position_delta, DEG_EPSILON,
    MM_EPSILON,
};
use super::table::{cell, layer_text, parse_mm, parse_side, Cpl, InputRow, PosFile};
use crate::footprint::Placed;
use crate::geometry::Point;
use crate::parts::lcsc_number;

/// Where KiCad has a part, and where the factory is told to put it.
#[derive(Debug)]
pub struct Placement {
    pub designator: String,
    pub package: String,
    /// The number that is ordered, or nothing.
    pub lcsc: String,
    pub bottom: bool,
    pub rotation_from: f64,
    pub rotation_to: f64,
    pub x_from: f64,
    pub y_from: f64,
    pub x_to: f64,
    pub y_to: f64,
    pub rule: Option<Hit>,
}

impl Placement {
    fn is_turned(&self) -> bool {
        angular_separation(self.rotation_from, self.rotation_to) > DEG_EPSILON
    }

    fn is_moved(&self) -> bool {
        (self.x_to - self.x_from).abs() > MM_EPSILON || (self.y_to - self.y_from).abs() > MM_EPSILON
    }

    fn is_changed(&self) -> bool {
        self.is_turned() || self.is_moved()
    }

    /// How the part lies against its footprint, both seen from the side of the
    /// board that they are on.
    pub fn laid(&self) -> Laid {
        let mirrored = jlc_rotation(self.rotation_from, None, self.bottom);
        // The y of a position file points up.
        let moved = Point::new(self.x_to - self.x_from, self.y_from - self.y_to);
        Laid {
            turn: (self.rotation_to - mirrored).rem_euclid(360.0),
            shift: self.footprint().in_footprint(moved),
        }
    }

    /// A way in the footprint as a way on the board.
    pub(super) fn on_board(&self, way: Point) -> Point {
        self.footprint().on_board(way)
    }

    /// How the footprint lies, as if it was at the origin of the board.
    fn footprint(&self) -> Placed {
        Placed {
            turn: self.rotation_from,
            on_back: self.bottom,
            ..Placed::default()
        }
    }
}

impl std::fmt::Display for Placement {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let side = if self.bottom { "bottom" } else { "top" };
        write!(f, "{:<8} {:<7} {}", self.designator, side, self.package)?;
        if self.is_turned() {
            write!(
                f,
                "  angle {}° → {}°",
                format_number(self.rotation_from),
                format_number(self.rotation_to)
            )?;
        }
        if self.is_moved() {
            write!(
                f,
                "  position {},{} → {},{}",
                format_number(self.x_from),
                format_number(self.y_from),
                format_number(self.x_to),
                format_number(self.y_to)
            )?;
        }
        if let Some(rule) = &self.rule {
            write!(f, "  ({})", rule_note(rule))?;
        } else {
            write!(f, "  (bottom mirror)")?;
        }
        Ok(())
    }
}

fn rule_note(rule: &Hit) -> String {
    let mut note = format!("{}, {}°", rule.key, rule.rotation);
    if rule.board_offset {
        if rule.offset_x != 0.0 {
            note.push_str(&format!(", X {} mm", format_number(rule.offset_x)));
        }
        if rule.offset_y != 0.0 {
            note.push_str(&format!(", Y {} mm", format_number(rule.offset_y)));
        }
    } else if rule.offset_x != 0.0 || rule.offset_y != 0.0 {
        note.push_str(&format!(
            ", offset {}/{} mm",
            format_number(rule.offset_x),
            format_number(rule.offset_y)
        ));
    }
    note.push_str(&format!(", match {}", rule.field));
    note
}

#[derive(Debug, Default)]
pub struct Report {
    /// Every part, as the position file has them.
    pub placements: Vec<Placement>,
    pub warnings: Vec<String>,
    pub unmatched: BTreeMap<String, usize>,
    /// Parts with a footprint of EasyEDA that a common rule would have turned, by rule.
    pub spared: BTreeMap<String, Vec<String>>,
}

impl Report {
    /// The parts that go to another place or angle than KiCad has them.
    pub fn changes(&self) -> impl Iterator<Item = &Placement> {
        self.placements.iter().filter(|part| part.is_changed())
    }

    /// The parts that a rule has turned or moved, and only the count of the others.
    pub fn summary(&self) -> String {
        let mut lines: Vec<String> = self.warnings.iter().map(warning_line).collect();
        if !self.placements.is_empty() {
            let ruled = self.changes().filter(|part| part.rule.is_some());
            lines.extend(ruled.map(Placement::to_string));
            lines.extend(self.spared_lines());
            lines.push(self.counts());
            lines.push(
                "`verbose` names every changed part, and the footprints with no rule.".into(),
            );
        }
        lines.iter().map(|line| format!("{line}\n")).collect()
    }

    fn spared_lines(&self) -> impl Iterator<Item = String> + '_ {
        self.spared.iter().map(|(rule, parts)| {
            format!(
                "The common rule {rule} leaves out {}: a footprint of EasyEDA lies right already",
                parts.join(", ")
            )
        })
    }

    pub fn counts(&self) -> String {
        let changed = self.changes().count();
        let mirror = self.changes().filter(|part| part.rule.is_none()).count();
        let ruled = changed - mirror;
        let matched = self.placements.iter().filter(|part| part.rule.is_some());
        let idle = matched.count().saturating_sub(ruled);
        let mut text = format!(
            "Changed parts: {changed} of {}. From a rule: {ruled}. Bottom mirror only: {mirror}.",
            self.placements.len()
        );
        if idle > 0 {
            text.push_str(&format!(" Rule with no geometry change: {idle}."));
        }
        let unmatched_parts: usize = self.unmatched.values().sum();
        text.push_str(&format!(
            " No rule: {unmatched_parts} parts in {} footprints.",
            self.unmatched.len()
        ));
        text
    }
}

fn warning_line(warning: &String) -> String {
    format!("warning: {warning}")
}

/// Every changed part, and the footprints that no rule is for.
impl std::fmt::Display for Report {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for warning in &self.warnings {
            writeln!(f, "{}", warning_line(warning))?;
        }
        if self.placements.is_empty() {
            return Ok(());
        }
        for change in self.changes() {
            writeln!(f, "{change}")?;
        }
        for line in self.spared_lines() {
            writeln!(f, "{line}")?;
        }
        writeln!(f, "{}", self.counts())?;
        if !self.unmatched.is_empty() {
            writeln!(f, "Footprints with no rule:")?;
            for (name, count) in &self.unmatched {
                writeln!(f, "  {count}× {name}")?;
            }
        }
        Ok(())
    }
}

pub fn correct(
    db: &Database,
    local: &LocalDb,
    pos: &PosFile,
    bom: &HashMap<String, String>,
) -> Result<(Cpl, Report)> {
    let mut header = vec![
        "Designator".to_string(),
        "Val".to_string(),
        "Package".to_string(),
        "Mid X".to_string(),
        "Mid Y".to_string(),
        "Rotation".to_string(),
        "Layer".to_string(),
    ];
    for idx in &pos.cols.extras {
        header.push(pos.header.get(*idx).cloned().unwrap_or_default());
    }

    let mut rows = Vec::with_capacity(pos.rows.len());
    let mut report = Report::default();

    let mut used_local = vec![false; local.len()];
    for row in &pos.rows {
        rows.push(correct_row(
            db,
            local,
            &mut used_local,
            pos,
            bom,
            row,
            &mut report,
        )?);
    }
    for (index, used) in used_local.iter().enumerate() {
        if !used {
            report.warnings.push(format!(
                "local rule {} does not match any part",
                local.label(index)
            ));
        }
    }
    Ok((Cpl::new(header, rows), report))
}

fn correct_row(
    db: &Database,
    local: &LocalDb,
    used_local: &mut [bool],
    pos: &PosFile,
    bom: &HashMap<String, String>,
    row: &InputRow,
    report: &mut Report,
) -> Result<Vec<String>> {
    let cols = &pos.cols;
    let designator = cell(row, cols.designator).to_string();
    let value = cols
        .value
        .map(|idx| cell(row, idx))
        .unwrap_or("")
        .to_string();
    let package = cell(row, cols.package).to_string();
    let where_ = format!("row {} ({designator})", row.line);

    let bottom = parse_side(cell(row, cols.layer))
        .with_context(|| format!("{where_}: unknown layer \"{}\"", cell(row, cols.layer)))?;
    let rotation = parse_mm(cell(row, cols.rotation), "angle").context(where_.clone())?;
    let x = parse_mm(cell(row, cols.x), "position X").context(where_.clone())?;
    let y = parse_mm(cell(row, cols.y), "position Y").context(where_.clone())?;

    let row_lcsc = cols.lcsc.map(|idx| cell(row, idx)).unwrap_or("");
    if !row_lcsc.is_empty() && lcsc_number(row_lcsc).is_none() {
        report
            .warnings
            .push(format!("{where_}: \"{row_lcsc}\" is not an LCSC number"));
    }
    let lcsc = if !row_lcsc.is_empty() {
        row_lcsc.to_string()
    } else {
        bom.get(&designator.to_ascii_uppercase())
            .cloned()
            .unwrap_or_default()
    };

    let remote = db
        .lookup(&designator, &value, &package, &lcsc)
        .with_context(|| where_.clone())?;
    let rule = if let Some(index) = local.lookup(&designator, &package, &lcsc) {
        used_local[index] = true;
        Some(local.hit(index))
    } else {
        remote
    };
    if rule.is_none() {
        let name = footprint_item(&package);
        let name = if name.is_empty() { "(no name)" } else { name };
        *report.unmatched.entry(name.to_string()).or_insert(0) += 1;
        if let Some(rule) = db.spared_from(&package).with_context(|| where_.clone())? {
            let parts = report.spared.entry(rule.to_string()).or_default();
            parts.push(designator.clone());
        }
    }

    let new_rotation = jlc_rotation(rotation, rule.as_ref().map(|hit| hit.rotation), bottom);
    let (dx, dy) = match &rule {
        Some(hit) if hit.board_offset => (hit.offset_x, hit.offset_y),
        Some(hit) if hit.offset_x.abs() > 0.0 || hit.offset_y.abs() > 0.0 => {
            position_delta(hit.offset_x, hit.offset_y, rotation, bottom)
        }
        _ => (0.0, 0.0),
    };
    let rotation_text = if angular_separation(rotation, new_rotation) > DEG_EPSILON {
        format_mm(new_rotation)
    } else {
        cell(row, cols.rotation).to_string()
    };
    let x_text = if dx.abs() > MM_EPSILON {
        format_mm(x + dx)
    } else {
        cell(row, cols.x).to_string()
    };
    let y_text = if dy.abs() > MM_EPSILON {
        format_mm(y + dy)
    } else {
        cell(row, cols.y).to_string()
    };

    report.placements.push(Placement {
        designator: designator.clone(),
        package: package.clone(),
        lcsc,
        bottom,
        rotation_from: rotation,
        rotation_to: new_rotation,
        x_from: x,
        y_from: y,
        x_to: x + dx,
        y_to: y + dy,
        rule,
    });

    let mut out = vec![
        designator,
        value,
        package,
        x_text,
        y_text,
        rotation_text,
        layer_text(cell(row, cols.layer), bottom),
    ];
    for idx in &cols.extras {
        out.push(row.cells.get(*idx).cloned().unwrap_or_default());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cpl::db::MatchField;

    fn run(db_csv: &str, pos_csv: &str, bom_csv: Option<&str>) -> (String, Report) {
        let db = Database::parse(db_csv).unwrap();
        let pos = PosFile::parse(pos_csv).unwrap();
        let (bom, warnings) = match bom_csv {
            Some(text) => parse_bom_for_test(text),
            None => (HashMap::new(), Vec::new()),
        };
        let (cpl, mut report) = correct(&db, &LocalDb::default(), &pos, &bom).unwrap();
        report.warnings.extend(warnings);
        (cpl.to_csv().unwrap(), report)
    }

    fn parse_bom_for_test(text: &str) -> (HashMap<String, String>, Vec<String>) {
        crate::cpl::parse_bom(text).unwrap()
    }

    #[test]
    fn corrects_rotation_and_mirrors_the_bottom() {
        let db = "pattern,rotation\n^SOT-23,-90\n";
        let pos = "\
Ref,Val,Package,PosX,PosY,Rot,Side
Q1,AO3401A,SOT-23,43.900000,-57.100000,180.000000,bottom
C1,100nF,C_0402_1005Metric,1.000000,2.000000,180.000000,bottom
C2,100nF,C_0402_1005Metric,3,4,0,top
D1,X,SOT-23,5,6,0,top
";
        let (csv, report) = run(db, pos, None);
        assert_eq!(
            csv,
            "\
Designator,Val,Package,Mid X,Mid Y,Rotation,Layer
Q1,AO3401A,SOT-23,43.900000,-57.100000,270.000000,bottom
C1,100nF,C_0402_1005Metric,1.000000,2.000000,0.000000,bottom
C2,100nF,C_0402_1005Metric,3,4,0,top
D1,X,SOT-23,5,6,270.000000,top
"
        );
        assert_eq!(report.placements.len(), 4);
        assert_eq!(report.changes().count(), 3);
        assert!(report.changes().any(|change| {
            change.designator == "Q1" && change.rule.as_ref().unwrap().key == "^SOT-23"
        }));
        assert!(report
            .changes()
            .any(|change| change.designator == "C1" && change.rule.is_none()));
        assert_eq!(report.unmatched.get("C_0402_1005Metric"), Some(&2));

        let named = |text: &str| {
            let lines = text.lines().filter(|line| line.contains("angle"));
            let names = lines.map(|line| line.split(' ').next().unwrap().to_string());
            names.collect::<Vec<_>>()
        };
        assert_eq!(named(&report.summary()), ["Q1", "D1"]);
        assert!(report.summary().contains("Bottom mirror only: 1."));
        assert_eq!(named(&report.to_string()), ["Q1", "C1", "D1"]);
    }

    #[test]
    fn a_footprint_of_easyeda_keeps_its_angle_and_the_report_says_so() {
        let db = "pattern,rotation\n^DFN-,270\n";
        let pos = "\
Ref,Val,Package,PosX,PosY,Rot,Side
Q1,X,DFN-3L_L1.0-W0.6-P0.65-BR,1,2,0,top
Q2,X,DFN-8-1EP_3x3mm_P0.5mm,3,4,0,top
";
        let (csv, report) = run(db, pos, None);
        assert!(csv.contains("BR,1,2,0,top"), "{csv}");
        assert!(csv.contains("0.5mm,3,4,270.000000,top"), "{csv}");
        let said = "The common rule ^DFN- leaves out Q1: ";
        assert!(report.summary().contains(said), "{}", report.summary());
        assert!(report.to_string().contains(said), "{report}");
    }

    #[test]
    fn keeps_an_equivalent_angle_text() {
        let db = "pattern,rotation\n^SOT-23,0\n";
        let pos = "\
Ref,Val,Package,PosX,PosY,Rot,Side
Q1,X,SOT-23,1,2,-90,top
Q2,X,SOT-23,1,2,-90,bottom
";
        let (csv, report) = run(db, pos, None);
        assert!(csv.contains("Q1,X,SOT-23,1,2,-90,top"), "{csv}");
        assert!(csv.contains("Q2,X,SOT-23,1,2,-90,bottom"), "{csv}");
        assert!(report.changes().next().is_none(), "{report:?}");
    }

    #[test]
    fn offset_uses_the_angle_before_the_correction() {
        let db = r#"pattern,rotation,offset_x,offset_y
^PinHeader_2x05_P1\.27mm_Vertical,90,2.54,0.635
"#;
        let pos = "\
Ref,Val,Package,PosX,PosY,Rot,Side
J1,HDR,PinHeader_2x05_P1.27mm_Vertical,10.000000,20.000000,0.000000,top
J2,HDR,PinHeader_2x05_P1.27mm_Vertical,10.000000,20.000000,90.000000,top
";
        let (csv, report) = run(db, pos, None);
        assert!(
            csv.contains(
                "J1,HDR,PinHeader_2x05_P1.27mm_Vertical,12.540000,19.365000,90.000000,top"
            ),
            "{csv}"
        );
        assert!(
            csv.contains(
                "J2,HDR,PinHeader_2x05_P1.27mm_Vertical,10.635000,22.540000,180.000000,top"
            ),
            "{csv}"
        );
        assert_eq!(report.changes().count(), 2);
    }

    #[test]
    fn lcsc_from_the_bom_wins_and_a_quoted_comma_survives() {
        let db = "pattern,rotation\nC99999,45\n^SOT-23,-90\n^Q1$,10\n";
        let pos = "\
Ref,Val,Package,PosX,PosY,Rot,Side
Q1,\"A, B\",SOT-23,1,2,0,top
";
        let bom = "Designator,LCSC Part #\nQ1,C99999\n";
        let (csv, report) = run(db, pos, Some(bom));
        assert_eq!(
            csv,
            "\
Designator,Val,Package,Mid X,Mid Y,Rotation,Layer
Q1,\"A, B\",SOT-23,1,2,45.000000,top
"
        );
        assert_eq!(
            report
                .changes()
                .next()
                .unwrap()
                .rule
                .as_ref()
                .unwrap()
                .field,
            MatchField::Lcsc
        );
    }

    #[test]
    fn semicolon_export_and_back_side_alias() {
        let db = "pattern,rotation\n^SOT-23,-90\n";
        let pos = "\
Ref;Val;Package;PosX;PosY;Rot;Side
Q1;X;SOT-23;1;2;0;top
Q2;X;C_0402;3;4;180;back
";
        let (csv, _) = run(db, pos, None);
        assert!(csv.contains("Q1,X,SOT-23,1,2,270.000000,top"), "{csv}");
        assert!(csv.contains("Q2,X,C_0402,3,4,0.000000,bottom"), "{csv}");
    }

    #[test]
    fn local_rule_replaces_the_remote_one_and_shifts_on_board_axes() {
        let db = Database::parse("pattern,rotation\n^(.*?_|V)?QFN-(16|20|24|28|40)(-|_|$),270\n")
            .unwrap();
        let local = LocalDb::parse(
            "\
transformations:
  - ref: U1
    rotation: 90
  - ref: J2
    x: -1.5
  - ref: MISSING
    y: 1
",
        )
        .unwrap();
        let pos = PosFile::parse(
            "\
Ref,Val,Package,PosX,PosY,Rot,Side
U1,ESP,QFN-40-1EP,10.000000,20.000000,0.000000,top
J2,BAT,Molex,10.000000,20.000000,90.000000,top
",
        )
        .unwrap();
        let (cpl, report) = correct(&db, &local, &pos, &HashMap::new()).unwrap();
        let csv = cpl.to_csv().unwrap();
        assert!(
            csv.contains("U1,ESP,QFN-40-1EP,10.000000,20.000000,90.000000,top"),
            "{csv}"
        );
        assert!(
            csv.contains("J2,BAT,Molex,8.500000,20.000000,90.000000,top"),
            "{csv}"
        );
        assert!(report
            .warnings
            .iter()
            .any(|warning| warning.contains("MISSING")));
        assert_eq!(
            report
                .changes()
                .next()
                .unwrap()
                .rule
                .as_ref()
                .unwrap()
                .field,
            crate::cpl::db::MatchField::LocalRef
        );
    }
}

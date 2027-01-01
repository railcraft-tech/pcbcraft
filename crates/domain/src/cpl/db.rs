//! Correction database of the kicad-jlcpcb-tools plugin.
//!
//! The plugin downloads the same CSV (`fetch_remote_corrections` in
//! `library.py`) and keeps it in SQLite. Here it stays a CSV. Matching follows
//! `match_correction`: the exact LCSC number first, then the designator, the
//! value, and the footprint. Within one field the longest match wins.
//!
//! One thing is not as in the plugin. The rules of the common file say how the
//! footprints of KiCad's libraries lie against the drawings of EasyEDA. A footprint
//! that is such a drawing lies right, and a rule that fits its name turns it wrongly.

use anyhow::{anyhow, bail, Context, Result};
use fancy_regex::Regex;

use super::{delimiter, header_key, strip_bom};
use crate::easyeda::is_package_name;
use crate::parts::lcsc_number;

/// The same URL kicad-jlcpcb-tools uses.
pub const CORRECTIONS_URL: &str =
    "https://raw.githubusercontent.com/matthewlai/JLCKicadTools/master/jlc_kicad_tools/cpl_rotations_db.csv";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MatchField {
    Lcsc,
    Reference,
    Value,
    Footprint,
    LocalLcsc,
    LocalRef,
    LocalFootprint,
}

impl std::fmt::Display for MatchField {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Lcsc => "LCSC",
            Self::Reference => "reference",
            Self::Value => "value",
            Self::Footprint => "footprint",
            Self::LocalLcsc => "LCSC number, local file",
            Self::LocalRef => "reference, local file",
            Self::LocalFootprint => "footprint, local file",
        })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Hit {
    pub key: String,
    pub field: MatchField,
    pub rotation: i64,
    pub offset_x: f64,
    pub offset_y: f64,
    /// Offset on the position-file axes. The remote database rotates it with the footprint.
    pub board_offset: bool,
}

struct PatternRule {
    key: String,
    rotation: i64,
    offset_x: f64,
    offset_y: f64,
    regex: Regex,
    /// It is from a file that somebody laid over the common one, and is meant as it is.
    is_own: bool,
}

impl PatternRule {
    fn has_effect(&self) -> bool {
        self.rotation.rem_euclid(360) != 0 || self.offset_x != 0.0 || self.offset_y != 0.0
    }
}

struct LcscRule {
    lcsc: String,
    rotation: i64,
    offset_x: f64,
    offset_y: f64,
}

pub struct Database {
    lcsc: Vec<LcscRule>,
    patterns: Vec<PatternRule>,
}

impl Database {
    pub fn parse(text: &str) -> Result<Self> {
        let text = strip_bom(text);
        if text.trim().is_empty() {
            bail!("correction database is empty");
        }
        let mut reader = csv::ReaderBuilder::new()
            .delimiter(delimiter(text))
            .flexible(true)
            .from_reader(text.as_bytes());
        let headers = reader
            .headers()
            .context("correction database header")?
            .iter()
            .map(clean_header)
            .collect::<Vec<_>>();
        let cols = db_columns(&headers)?;

        let mut db = Database {
            lcsc: Vec::new(),
            patterns: Vec::new(),
        };
        for record in reader.records() {
            let record = record.context("correction database")?;
            let line = record.position().map(|pos| pos.line()).unwrap_or(0);
            if record.iter().all(|cell| cell.trim().is_empty()) {
                continue;
            }
            db.push_row(&cols, &record)
                .with_context(|| format!("correction database, line {line}"))?;
        }
        if db.is_empty() {
            bail!("correction database has no rules");
        }
        Ok(db)
    }

    pub fn len(&self) -> usize {
        self.lcsc.len() + self.patterns.len()
    }

    pub fn is_empty(&self) -> bool {
        self.lcsc.is_empty() && self.patterns.is_empty()
    }

    pub fn overlay(&mut self, extra: Database) {
        for rule in extra.lcsc {
            upsert_lcsc(&mut self.lcsc, rule);
        }
        for rule in extra.patterns {
            let rule = PatternRule {
                is_own: true,
                ..rule
            };
            upsert_pattern(&mut self.patterns, rule);
        }
    }

    /// The common rule that would turn or move a footprint of EasyEDA, and does not.
    pub fn spared_from(&self, package: &str) -> Result<Option<&str>> {
        let package = footprint_item(package);
        if !is_package_name(package) {
            return Ok(None);
        }
        let common = self.patterns.iter().filter(|rule| !rule.is_own);
        let rule = longest(common, package)?;
        Ok(rule
            .filter(|rule| rule.has_effect())
            .map(|rule| rule.key.as_str()))
    }

    pub fn lookup(
        &self,
        reference: &str,
        value: &str,
        package: &str,
        lcsc: &str,
    ) -> Result<Option<Hit>> {
        if let Some(key) = lcsc_number(lcsc) {
            if let Some(rule) = self.lcsc.iter().find(|rule| rule.lcsc == key) {
                return Ok(Some(Hit {
                    key: rule.lcsc.clone(),
                    field: MatchField::Lcsc,
                    rotation: rule.rotation,
                    offset_x: rule.offset_x,
                    offset_y: rule.offset_y,
                    board_offset: false,
                }));
            }
        }

        let package = footprint_item(package);
        let only_own = is_package_name(package);
        for (field, text) in [
            (MatchField::Reference, reference.trim()),
            (MatchField::Value, value.trim()),
            (MatchField::Footprint, package),
        ] {
            let is_spared = field == MatchField::Footprint && only_own;
            let rules = self.patterns.iter();
            let rules = rules.filter(|rule| rule.is_own || !is_spared);
            if let Some(rule) = longest(rules, text)? {
                return Ok(Some(Hit {
                    key: rule.key.clone(),
                    field,
                    rotation: rule.rotation,
                    offset_x: rule.offset_x,
                    offset_y: rule.offset_y,
                    board_offset: false,
                }));
            }
        }
        Ok(None)
    }

    fn push_row(&mut self, cols: &DbCols, record: &csv::StringRecord) -> Result<()> {
        let pattern = field(record, Some(cols.pattern)).trim().to_string();
        if pattern.is_empty() {
            bail!("empty pattern");
        }
        let rotation = parse_whole_degrees(field(record, Some(cols.rotation)))?;
        let offset_x = parse_offset(field(record, cols.offset_x))?;
        let offset_y = parse_offset(field(record, cols.offset_y))?;

        if let Some(lcsc) = lcsc_key(&pattern) {
            upsert_lcsc(
                &mut self.lcsc,
                LcscRule {
                    lcsc,
                    rotation,
                    offset_x,
                    offset_y,
                },
            );
            return Ok(());
        }

        let source = python_carets(&pattern);
        let regex = Regex::new(&source).with_context(|| format!("pattern \"{pattern}\""))?;
        upsert_pattern(
            &mut self.patterns,
            PatternRule {
                key: pattern,
                rotation,
                offset_x,
                offset_y,
                regex,
                is_own: false,
            },
        );
        Ok(())
    }
}

/// The official file has a space before the quote of the last column
/// (`"Offset X", "Offset Y"`). The parser then reads the quote as content.
fn clean_header(name: &str) -> String {
    name.trim().trim_matches('"').trim().to_string()
}

struct DbCols {
    pattern: usize,
    rotation: usize,
    offset_x: Option<usize>,
    offset_y: Option<usize>,
}

fn db_columns(headers: &[String]) -> Result<DbCols> {
    let mut pattern = None;
    let mut rotation = None;
    let mut offset_x = None;
    let mut offset_y = None;
    for (idx, header) in headers.iter().enumerate() {
        if header.trim().is_empty() {
            bail!("empty column name in the database header");
        }
        match header_key(header).as_str() {
            "pattern" | "footprint pattern" | "regex" => {
                assign(&mut pattern, idx, header)?;
            }
            "rotation" | "correction" => assign(&mut rotation, idx, header)?,
            "offset x" | "offsetx" => assign(&mut offset_x, idx, header)?,
            "offset y" | "offsety" => assign(&mut offset_y, idx, header)?,
            other => bail!("unknown database column '{other}'"),
        }
    }
    let pattern = pattern.context("database header is missing a pattern column")?;
    let rotation = rotation.context("database header is missing a rotation column")?;
    Ok(DbCols {
        pattern,
        rotation,
        offset_x,
        offset_y,
    })
}

fn assign(slot: &mut Option<usize>, idx: usize, name: &str) -> Result<()> {
    if slot.replace(idx).is_some() {
        bail!("repeated column \"{name}\"");
    }
    Ok(())
}

fn field(record: &csv::StringRecord, idx: Option<usize>) -> &str {
    idx.and_then(|idx| record.get(idx)).unwrap_or("")
}

fn longest<'a>(
    rules: impl Iterator<Item = &'a PatternRule>,
    text: &str,
) -> Result<Option<&'a PatternRule>> {
    let mut best: Option<&PatternRule> = None;
    let mut best_len = 0usize;
    for rule in rules {
        let matched = rule
            .regex
            .find(text)
            .with_context(|| format!("pattern \"{}\"", rule.key))?;
        if let Some(found) = matched {
            let len = found.as_str().chars().count();
            if best.is_none() || len > best_len {
                best = Some(rule);
                best_len = len;
            }
        }
    }
    Ok(best)
}

fn upsert_pattern(list: &mut Vec<PatternRule>, rule: PatternRule) {
    if let Some(slot) = list.iter_mut().find(|existing| existing.key == rule.key) {
        *slot = rule;
    } else {
        list.push(rule);
    }
}

fn upsert_lcsc(list: &mut Vec<LcscRule>, rule: LcscRule) {
    if let Some(slot) = list.iter_mut().find(|existing| existing.lcsc == rule.lcsc) {
        *slot = rule;
    } else {
        list.push(rule);
    }
}

/// Footprint name without the library prefix (`Lib:Name` → `Name`).
pub(crate) fn footprint_item(package: &str) -> &str {
    let package = package.trim();
    match package.rsplit_once(':') {
        Some((_, name)) if !name.trim().is_empty() => name.trim(),
        _ => package,
    }
}

/// A bare LCSC number, optionally anchored as `^C12345$`, is a part rule, not a
/// footprint pattern. The plugin keeps such rules apart and checks them first.
fn lcsc_key(pattern: &str) -> Option<String> {
    let trimmed = pattern.trim();
    let inner = trimmed.strip_prefix('^').unwrap_or(trimmed);
    let inner = inner.strip_suffix('$').unwrap_or(inner);
    if inner.contains(['\\', '.', '*', '+', '?', '[', '(', '|', '^', '$']) {
        return None;
    }
    lcsc_number(inner)
}

/// In Python's `re` a second `^` at the start of a pattern is a literal, not an
/// anchor. The database has a `^^WSON-…` typo; without this rewrite Rust would match WSON.
fn python_carets(pattern: &str) -> String {
    match pattern.strip_prefix("^^") {
        Some(rest) => format!(r"^\^{rest}"),
        None => pattern.to_string(),
    }
}

fn parse_whole_degrees(text: &str) -> Result<i64> {
    let text = text.trim();
    if text.is_empty() {
        bail!("missing angle");
    }
    if let Ok(value) = text.parse::<i64>() {
        return Ok(value);
    }
    let float: f64 = text
        .parse()
        .map_err(|_| anyhow!("angle \"{text}\" is not a number"))?;
    if !float.is_finite() {
        bail!("angle \"{text}\" is not a number");
    }
    let rounded = float.round();
    if (float - rounded).abs() > 1e-6 || !(i64::MIN as f64..=i64::MAX as f64).contains(&rounded) {
        bail!("angle \"{text}\" must be a whole number of degrees");
    }
    Ok(rounded as i64)
}

fn parse_offset(text: &str) -> Result<f64> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(0.0);
    }
    let value: f64 = text
        .parse()
        .map_err(|_| anyhow!("offset \"{text}\" is not a number"))?;
    if !value.is_finite() {
        bail!("offset \"{text}\" is not a number");
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn load(csv: &str) -> Database {
        Database::parse(csv).unwrap()
    }

    fn rotation(db: &Database, package: &str) -> i64 {
        db.lookup("U1", "X", package, "").unwrap().unwrap().rotation
    }

    #[test]
    fn official_header_and_short_rows() {
        let csv = "\
\"Footprint pattern\",\"Rotation\",\"Offset X\", \"Offset Y\"
\"^SOT-23\",-90
\"^USB_C_Receptacle_XKB_U262-16XN-4BVC11\",0,1.44,0
";
        let db = load(csv);
        assert_eq!(db.len(), 2);
        let sot = db.lookup("Q1", "AO3401A", "SOT-23", "").unwrap().unwrap();
        assert_eq!(sot.rotation, -90);
        assert_eq!(sot.offset_x, 0.0);
        assert_eq!(sot.offset_y, 0.0);
        let usb = db
            .lookup("J1", "USB", "USB_C_Receptacle_XKB_U262-16XN-4BVC11", "")
            .unwrap()
            .unwrap();
        assert_eq!(usb.rotation, 0);
        assert_eq!(usb.offset_x, 1.44);
        assert_eq!(usb.offset_y, 0.0);
    }

    #[test]
    fn longest_match_and_field_order() {
        let mut db = load("pattern,rotation\n^SOT-23,-90\n");
        db.overlay(load("pattern,rotation\n^SOT-23-5,180\n"));
        assert_eq!(rotation(&db, "SOT-23-5"), 180);
        assert_eq!(rotation(&db, "SOT-23"), -90);
        assert_eq!(rotation(&db, "Package_TO_SOT_SMD:SOT-23-3"), -90);

        let db = load("pattern,rotation\n^SOT-23,-90\n^Q1$,10\n");
        let hit = db.lookup("Q1", "X", "SOT-23", "").unwrap().unwrap();
        assert_eq!(hit.field, MatchField::Reference);
        assert_eq!(hit.rotation, 10);

        let db = load("pattern,rotation\n^SPECIAL,15\n^SOT-23,-90\n");
        let hit = db
            .lookup("Q1", "SPECIAL-123", "SOT-23", "")
            .unwrap()
            .unwrap();
        assert_eq!(hit.field, MatchField::Value);
        assert_eq!(hit.rotation, 15);
    }

    #[test]
    fn a_common_rule_by_footprint_leaves_a_drawing_of_easyeda_as_it_is() {
        let name = "DFN-3L_L1.0-W0.6-P0.65-BR";
        let hit = |db: &Database, lcsc: &str| db.lookup("Q1", "X", name, lcsc).unwrap();
        let mut db = load("pattern,rotation\n^DFN-,270\n^SOT-,0\nC99999,45\n");
        assert_eq!(rotation(&db, "DFN-8-1EP_3x3mm_P0.5mm"), 270);
        assert_eq!(hit(&db, ""), None);
        assert_eq!(db.spared_from(name).unwrap(), Some("^DFN-"));
        assert_eq!(hit(&db, "C99999").unwrap().rotation, 45);
        // Nothing happens to these anyway.
        for other in ["DFN-8-1EP_3x3mm_P0.5mm", "SOT-23-3_L2.9-W1.3-P1.90"] {
            assert_eq!(db.spared_from(other).unwrap(), None, "{other}");
        }
        db.overlay(load("pattern,rotation\n^DFN-3L_,90\n"));
        assert_eq!(hit(&db, "").unwrap().rotation, 90);
    }

    #[test]
    fn lcsc_rule_outranks_a_footprint_pattern() {
        let db = load("pattern,rotation\nC99999,45\n^SOT-23,-90\n");
        let hit = db.lookup("Q1", "X", "SOT-23", "c99999").unwrap().unwrap();
        assert_eq!(hit.field, MatchField::Lcsc);
        assert_eq!(hit.key, "C99999");
        assert_eq!(hit.rotation, 45);
        assert!(db.lookup("Q1", "X", "C99999", "").unwrap().is_none());
    }

    #[test]
    fn upstream_patterns_that_need_fancy_regex() {
        let db = load("pattern,rotation\n^SOP-4_,0\n^SOP-(?!18_),270\n^SOP-18_,0\n");
        assert_eq!(rotation(&db, "SOP-4_3.9x4.9mm"), 0);
        assert_eq!(rotation(&db, "SOP-8_3.9x4.9mm"), 270);
        assert_eq!(rotation(&db, "SOP-18_5.3x11.6mm"), 0);

        let db = load("pattern,rotation\n^(.*?_|V)?QFN-(16|20|24|28|40)(-|_|$),270\n");
        assert_eq!(rotation(&db, "QFN-40-1EP_5x5mm_P0.4mm"), 270);
        assert!(db.lookup("U1", "X", "QFN-48-1EP", "").unwrap().is_none());
    }

    #[test]
    fn doubled_caret_stays_a_literal_like_python() {
        let db = load("pattern,rotation\n^^WSON-8-1EP_6x5mm_P1.27mm,-90\n");
        assert!(db
            .lookup("U1", "X", "WSON-8-1EP_6x5mm_P1.27mm", "")
            .unwrap()
            .is_none());
        assert!(db
            .lookup("U1", "X", "^WSON-8-1EP_6x5mm_P1.27mm", "")
            .unwrap()
            .is_some());
    }

    #[test]
    fn rejects_a_fractional_angle_and_a_broken_regex() {
        assert!(Database::parse("pattern,rotation\n^OK,90.5\n").is_err());
        assert!(Database::parse("pattern,rotation\n[,90\n").is_err());
        assert!(Database::parse("rotation\n90\n").is_err());
        assert!(Database::parse("").is_err());
    }

    #[test]
    fn equal_length_keeps_the_earlier_rule() {
        let db = load("pattern,rotation\n^AB,1\n^A.,2\n");
        let hit = db.lookup("R1", "AB", "ZZZ", "").unwrap().unwrap();
        assert_eq!(hit.rotation, 1);
    }
}

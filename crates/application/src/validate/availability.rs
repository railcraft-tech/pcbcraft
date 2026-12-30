//! One subtest per LCSC or PCBWay part used on the schematic.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use anyhow::{Context, Result};
use pcbcraft_domain::names::{natural, unknown};
use pcbcraft_domain::parts::{fallback_numbers, Supplier};
use serde::Deserialize;
use serde_json::Value;

use super::scheduler::TestContext;
use super::validator::{Job, Line, ValidatorInterface};
use crate::ports::{Finding, NoResult, PartStock, TestStatus, UsedPart, UsedParts};

const DEFAULT_MINIMUM: u64 = 100;
/// Findings printed for one number: a group of symbols has one.
const CAP: usize = 20;

pub struct PartAvailability;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Spec {
    project: String,
    #[serde(default = "default_minimum")]
    default_minimum: u64,
    /// Optional per-part stock floor. The key is the LCSC, PCBWay, or other catalog number.
    #[serde(default)]
    part: BTreeMap<String, u64>,
    /// What the customer has in stock at JLCPCB, by LCSC number.
    #[serde(default)]
    own_stock: BTreeMap<String, u64>,
}

fn default_minimum() -> u64 {
    DEFAULT_MINIMUM
}

impl Spec {
    /// The pieces that are needed of a number, when it says so itself.
    fn minimum(&self, number: &str) -> Option<u64> {
        entry(&self.part, number)
    }
}

fn entry(entries: &BTreeMap<String, u64>, number: &str) -> Option<u64> {
    let mut entries = entries.iter();
    let own = entries.find(|(key, _)| key.eq_ignore_ascii_case(number));
    own.map(|(_, value)| *value)
}

/// One line of the test, either already decided or waiting on a stock lookup.
enum Check {
    Done(Line),
    Stock(Position),
}

/// A number of the catalog that is ordered for some symbols.
struct Position {
    name: String,
    supplier: Supplier,
    offer: Offer,
    /// The symbols, together when they have the same spare parts.
    groups: Vec<Group>,
    /// What is wrong with the spare parts of a symbol.
    mistakes: Vec<String>,
}

struct Group {
    references: Vec<String>,
    spares: Vec<Offer>,
}

/// A number, and how much of it has to be there.
#[derive(PartialEq)]
struct Offer {
    number: String,
    minimum: u64,
    /// The own stock of the customer.
    own: Option<u64>,
}

/// The checks of one file, before any stock lookup.
///
/// The scheduler prints the suite header from this list, then finishes one at
/// a time so each line can appear immediately.
fn checks(spec: &Value, variant: Option<&str>, parts: &dyn UsedParts) -> Result<Vec<Check>> {
    let spec: Spec = serde_json::from_value(spec.clone()).context("spec PartAvailability")?;
    let used = parts.list(Path::new(&spec.project), variant)?;
    if used.is_empty() {
        let line = Line::from_findings("", vec![no_parts()], CAP);
        return Ok(vec![Check::Done(Line {
            subtest: false,
            ..line
        })]);
    }
    let mut by_number: BTreeMap<(&str, &str), Vec<&UsedPart>> = BTreeMap::new();
    for part in &used {
        let key = (part.part_id.as_str(), part.supplier.as_str());
        by_number.entry(key).or_default().push(part);
    }
    let mut suppliers: BTreeMap<&str, usize> = BTreeMap::new();
    for (number, _) in by_number.keys() {
        *suppliers.entry(number).or_default() += 1;
    }
    let positions: Vec<Position> = by_number
        .iter()
        .map(|((number, supplier), symbols)| Position {
            name: match suppliers[number] {
                1 => number.to_string(),
                _ => format!("{supplier}:{number}"),
            },
            ..position(symbols, &spec)
        })
        .collect();
    let typos = misnamed(&spec, &positions).into_iter().map(Check::Done);
    Ok(typos
        .chain(positions.into_iter().map(Check::Stock))
        .collect())
}

fn no_parts() -> Finding {
    Finding::new(
        TestStatus::Failed,
        "no LCSC or PCBWay part numbers on the schematic",
    )
}

/// The symbols that share a number, which are at least one.
fn position(symbols: &[&UsedPart], spec: &Spec) -> Position {
    let first = symbols[0];
    let is_lcsc = first.supplier == Supplier::Lcsc;
    let minimum = spec.minimum(&first.part_id).unwrap_or(spec.default_minimum);
    let offer = |number: &str, minimum: u64| Offer {
        number: number.to_string(),
        minimum,
        own: entry(&spec.own_stock, number).filter(|_| is_lcsc),
    };
    let mut groups: Vec<Group> = Vec::new();
    let mut mistakes = BTreeSet::new();
    for symbol in symbols {
        let spares = fallback_numbers(&symbol.reference, &symbol.part_id, &symbol.fallback);
        let spares = spares.unwrap_or_else(|mistake| {
            mistakes.insert(mistake.to_string());
            Vec::new()
        });
        let spares: Vec<Offer> = spares
            .iter()
            .map(|number| offer(number, spec.minimum(number).unwrap_or(minimum)))
            .collect();
        match groups.iter_mut().find(|group| group.spares == spares) {
            Some(group) => group.references.push(symbol.reference.clone()),
            None => groups.push(Group {
                references: vec![symbol.reference.clone()],
                spares,
            }),
        }
    }
    for group in &mut groups {
        // The units of one symbol have the same reference.
        group.references.sort_by_cached_key(|name| natural(name));
        group.references.dedup();
    }
    Position {
        name: String::new(),
        supplier: first.supplier,
        offer: offer(&first.part_id, minimum),
        groups,
        mistakes: mistakes.into_iter().collect(),
    }
}

/// An entry for a part number that is not on the schematic is a typo, and the
/// part it meant is then checked against something else.
fn misnamed(spec: &Spec, positions: &[Position]) -> Vec<Line> {
    let spares = |position: &'_ Position| {
        let spares = position.groups.iter().flat_map(|group| &group.spares);
        spares.map(|spare| spare.number.clone()).collect::<Vec<_>>()
    };
    let known: Vec<String> = positions
        .iter()
        .flat_map(|position| [vec![position.offer.number.clone()], spares(position)].concat())
        .collect();
    let known: Vec<&str> = known.iter().map(String::as_str).collect();
    let named: BTreeSet<&String> = spec.part.keys().chain(spec.own_stock.keys()).collect();
    let typos = named.into_iter().filter(|number| {
        let mut known = known.iter();
        !known.any(|own| own.eq_ignore_ascii_case(number))
    });
    typos
        .map(|number| {
            let text = unknown("part number on the schematic", number, &known);
            Line::from_findings(number, vec![Finding::new(TestStatus::Failed, text)], CAP)
        })
        .collect()
}

impl Check {
    fn label(&self) -> &str {
        match self {
            Check::Done(line) => &line.name,
            Check::Stock(position) => &position.name,
        }
    }

    fn finish(self, stock: &dyn PartStock) -> Line {
        match self {
            Check::Done(line) => line,
            Check::Stock(position) => Line {
                assertions: 1,
                ..Line::from_findings(&position.name, position.findings(stock), CAP)
            },
        }
    }
}

impl Position {
    fn findings(&self, stock: &dyn PartStock) -> Vec<Finding> {
        let mistakes = self.mistakes.iter();
        let mut findings: Vec<Finding> = mistakes
            .map(|text| Finding::new(TestStatus::Failed, text))
            .collect();
        match self.offer.supply(self.supplier, stock) {
            Supply::Own(own) => findings.push(Finding::new(
                TestStatus::Passed,
                format!("{own} of your own stock at JLCPCB"),
            )),
            Supply::Public(_) => {}
            Supply::Short(short) => {
                let groups = self.groups.iter();
                findings.extend(groups.map(|group| self.spared(group, &short, stock)));
            }
        }
        findings
    }

    /// There is too little of the number. A spare part that has enough makes
    /// it a warning, because the board can be ordered, but not as it is.
    fn spared(&self, group: &Group, short: &Short, stock: &dyn PartStock) -> Finding {
        let Short { why, no_result } = short;
        let finding = |status, text: String| Finding {
            no_result: no_result.clone(),
            ..Finding::new(status, text)
        };
        let whom = match self.groups.len() {
            1 => String::new(),
            _ => format!("{}: ", group.references.join(", ")),
        };
        let first = &group.references[0];
        let mut tried = Vec::new();
        for (index, spare) in group.spares.iter().enumerate() {
            let quantity = match spare.supply(self.supplier, stock) {
                Supply::Own(own) => format!("{own} of your own stock"),
                Supply::Public(quantity) => quantity.to_string(),
                Supply::Short(short) => {
                    tried.push(format!("{}: {}", spare.number, short.why));
                    continue;
                }
            };
            let number = &spare.number;
            let choices: Vec<String> = group
                .references
                .iter()
                .map(|reference| match index {
                    0 => reference.clone(),
                    _ => format!("{reference}={number}"),
                })
                .collect();
            let text = format!(
                "{whom}{why}; the spare part {number} has {quantity}. Export the BOM and the CPL with --use-fallback {}",
                choices.join(",")
            );
            return finding(TestStatus::Warning, text).part(first);
        }
        let text = match tried.is_empty() {
            true => format!("{whom}{why}"),
            false => format!(
                "{whom}{why}, and no spare part has enough ({})",
                tried.join("; ")
            ),
        };
        finding(TestStatus::Failed, text).part(first)
    }
}

enum Supply {
    Own(u64),
    Public(u64),
    Short(Short),
}

/// Too little, or nobody can tell.
struct Short {
    why: String,
    no_result: Option<NoResult>,
}

impl Offer {
    fn supply(&self, supplier: Supplier, stock: &dyn PartStock) -> Supply {
        let minimum = self.minimum;
        if let Some(own) = self.own.filter(|own| *own >= minimum) {
            return Supply::Own(own);
        }
        let mut no_result = None;
        let short = match stock.lookup(supplier, &self.number) {
            Ok(Some(quantity)) if quantity >= minimum => return Supply::Public(quantity),
            Ok(Some(quantity)) => format!("stock {quantity} is below {minimum}"),
            Ok(None) => format!("no stock reported; minimum is {minimum}"),
            Err(err) => {
                no_result = Some(NoResult::from(&err));
                format!("{err:#}")
            }
        };
        let why = match self.own {
            Some(own) => format!("{short}, and your own stock has only {own}"),
            None => short,
        };
        Supply::Short(Short { why, no_result })
    }
}

impl ValidatorInterface for PartAvailability {
    fn type_name(&self) -> &'static str {
        "PartAvailability"
    }

    fn scaffold(&self, project: &str) -> Value {
        serde_json::json!({ "project": project, "defaultMinimum": 10, "part": {} })
    }

    fn groups(&self) -> &'static [&'static str] {
        &["supplier"]
    }

    fn knows_variants(&self) -> bool {
        true
    }

    fn schema(&self) -> Value {
        let quantities = serde_json::json!({
            "type": "object",
            "additionalProperties": { "type": "integer", "minimum": 0 }
        });
        serde_json::json!({
            "type": "object",
            "additionalProperties": false,
            "required": ["project"],
            "properties": {
                "project": { "type": "string", "minLength": 1 },
                "defaultMinimum": { "type": "integer", "minimum": 0 },
                "part": quantities,
                "ownStock": quantities
            }
        })
    }

    fn run(&self, file_name: &str, spec: &Value, ctx: &TestContext<'_>) -> Result<Vec<Job>> {
        let checks = checks(spec, ctx.variant, ctx.used_parts)?;
        let jobs = checks.into_iter().map(|check| {
            let subtest = !matches!(&check, Check::Done(line) if !line.subtest);
            let label = match check.label() {
                "" => file_name.to_string(),
                name => name.to_string(),
            };
            let name = label.clone();
            Job {
                label,
                subtest,
                run: Box::new(move |ctx| {
                    Ok(Line {
                        name,
                        ..check.finish(ctx.stock)
                    })
                }),
            }
        });
        Ok(jobs.collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Listed(Vec<UsedPart>);

    impl UsedParts for Listed {
        fn list(&self, _: &Path, _: Option<&str>) -> Result<Vec<UsedPart>> {
            Ok(self.0.clone())
        }
    }

    struct Stocks;

    impl PartStock for Stocks {
        fn lookup(&self, _: Supplier, part_id: &str) -> Result<Option<u64>> {
            Ok(match part_id {
                "C1" => Some(100),
                "C2" => Some(12),
                "C3" => Some(5000),
                _ => None,
            })
        }
    }

    /// Symbols as `reference number spares`.
    fn lines(spec: Value, symbols: &[&str]) -> Vec<Line> {
        let mut full = serde_json::json!({ "project": "board.kicad_pro" });
        for (key, value) in spec.as_object().unwrap() {
            full[key] = value.clone();
        }
        let used = symbols.iter().map(|symbol| {
            let mut words = symbol.splitn(3, ' ').map(str::to_string);
            UsedPart {
                reference: words.next().unwrap(),
                supplier: Supplier::Lcsc,
                part_id: words.next().unwrap(),
                fallback: words.next().unwrap_or_default(),
            }
        });
        let checks = checks(&full, None, &Listed(used.collect())).unwrap();
        checks
            .into_iter()
            .map(|check| check.finish(&Stocks))
            .collect()
    }

    #[test]
    fn each_part_is_its_own_subtest() {
        let lines = lines(serde_json::json!({}), &["R1 C2", "R2 C1", "R3 C2"]);
        let names: Vec<&str> = lines.iter().map(|line| line.name.as_str()).collect();
        assert_eq!(names, ["C1", "C2"]);
        assert_eq!(lines[0].status, TestStatus::Passed);
        assert_eq!(lines[1].status, TestStatus::Failed);
        assert_eq!(lines[1].texts(), ["stock 12 is below 100"]);
    }

    #[test]
    fn a_missing_threshold_is_one_hundred() {
        let lines = lines(serde_json::json!({"defaultMinimum": 10}), &["R1 C2"]);
        assert_eq!(lines[0].status, TestStatus::Passed);
    }

    #[test]
    fn a_part_entry_overrides_the_default_minimum() {
        let spec = serde_json::json!({ "part": { "C2": 200, "C1": 50 } });
        let lines = lines(spec, &["R1 C1", "R2 C2"]);
        assert_eq!(lines[0].status, TestStatus::Passed);
        assert_eq!(lines[1].texts(), ["stock 12 is below 200"]);
    }

    #[test]
    fn a_spare_part_with_enough_makes_it_a_warning_that_says_what_to_export() {
        let found = lines(serde_json::json!({}), &["SW2 C2 C3", "SW1 C2 C3"]);
        assert_eq!(found[0].status, TestStatus::Warning);
        assert_eq!(
            found[0].texts(),
            ["stock 12 is below 100; the spare part C3 has 5000. Export the BOM and the CPL with --use-fallback SW1,SW2"]
        );
        let found = lines(serde_json::json!({}), &["SW1 C2 C4,C3"]);
        let text = &found[0].details[0].text;
        assert!(text.ends_with("--use-fallback SW1=C3"), "{text}");
    }

    #[test]
    fn a_spare_part_is_not_asked_for_when_the_first_one_is_there() {
        let found = lines(serde_json::json!({}), &["SW1 C1 C2"]);
        assert_eq!(found[0].status, TestStatus::Passed);
        assert!(found[0].details.is_empty());
    }

    #[test]
    fn a_line_fails_and_names_every_spare_part_when_none_has_enough() {
        let found = lines(
            serde_json::json!({"defaultMinimum": 6000}),
            &["U1 C2 C3,C4"],
        );
        assert_eq!(found[0].status, TestStatus::Failed);
        assert_eq!(
            found[0].texts(),
            ["stock 12 is below 6000, and no spare part has enough (C3: stock 5000 is below 6000; C4: no stock reported; minimum is 6000)"]
        );
    }

    #[test]
    fn a_symbol_without_a_spare_part_still_fails_beside_one_that_has_one() {
        let found = lines(serde_json::json!({}), &["SW1 C2 C3", "SW2 C2"]);
        assert_eq!(found[0].status, TestStatus::Failed);
        assert_eq!(found[0].texts()[0], "SW2: stock 12 is below 100");
        assert!(found[0].texts()[1].starts_with("SW1: "));
    }

    #[test]
    fn a_mistake_in_the_field_fails_although_the_first_part_is_there() {
        let found = lines(serde_json::json!({}), &["SW1 C1 C1"]);
        assert_eq!(found[0].status, TestStatus::Failed);
        assert!(found[0].texts()[0].contains("SW1: LCSC-Fallback names C1"));
    }

    #[test]
    fn own_stock_counts_when_it_is_enough() {
        let spec = serde_json::json!({ "ownStock": { "c2": 120 } });
        let found = lines(spec, &["R1 C2"]);
        assert_eq!(found[0].status, TestStatus::Passed);
        assert_eq!(found[0].texts(), ["120 of your own stock at JLCPCB"]);

        let spec = serde_json::json!({ "ownStock": { "C2": 20 } });
        let found = lines(spec, &["R1 C2"]);
        assert_eq!(found[0].status, TestStatus::Failed);
        assert_eq!(
            found[0].texts(),
            ["stock 12 is below 100, and your own stock has only 20"]
        );
    }

    #[test]
    fn own_stock_of_a_spare_part_counts_too() {
        let spec = serde_json::json!({ "ownStock": { "C4": 100 } });
        let found = lines(spec, &["U1 C2 C4"]);
        assert_eq!(found[0].status, TestStatus::Warning);
        assert!(found[0].texts()[0].contains("C4 has 100 of your own stock"));
    }

    #[test]
    fn a_number_that_is_not_on_the_schematic_fails_its_own_line() {
        let spec = serde_json::json!({ "part": { "C3": 1 }, "ownStock": { "C9": 5 } });
        let found = lines(spec, &["R1 C1 C3"]);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].name, "C9");
        assert!(found[0].texts()[0].contains("no part number on the schematic 'C9'"));
        assert_eq!(found[1].status, TestStatus::Passed);
    }
}

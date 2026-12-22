//! LCSC query and the local filter that decides a real alternative.

use std::collections::BTreeMap;

use super::offer::PartRecord;
use super::units::{parse_quantity, Dimension, Quantity};

#[derive(Debug, Clone, PartialEq)]
pub enum Constraint {
    Range { min: Quantity, max: Quantity },
    OneOf(Vec<String>),
}

#[derive(Debug, Clone, PartialEq)]
pub struct LcscQuery {
    pub category: String,
    pub package: Vec<String>,
    pub constraints: BTreeMap<String, Constraint>,
}

pub fn keyword(query: &LcscQuery) -> String {
    let mut parts = Vec::new();
    if !query.category.is_empty() {
        parts.push(query.category.clone());
    }
    if let Some(package) = query.package.first() {
        parts.push(package.clone());
    }
    for key in ["resistance", "capacitance", "inductance"] {
        if let Some(Constraint::Range { min, max }) = query.constraints.get(key) {
            let mid = (min.si + max.si) / 2.0;
            parts.push(format_eng(mid, min.dimension));
            break;
        }
    }
    parts.join(" ")
}

pub fn matches(record: &PartRecord, query: &LcscQuery) -> bool {
    if !query.package.is_empty()
        && !query
            .package
            .iter()
            .any(|package| same_package(&record.package, package))
    {
        return false;
    }
    query.constraints.iter().all(|(key, constraint)| {
        let Some(param) = record.parameters.iter().find(|param| {
            aliases(key)
                .iter()
                .any(|alias| param_key(&param.name) == *alias)
                || param_key(&param.name) == param_key(key)
        }) else {
            return false;
        };
        match constraint {
            Constraint::OneOf(accepted) => accepted.iter().any(|item| {
                param_key(&param.value) == param_key(item)
                    || param_key(&param.value).contains(&param_key(item))
            }),
            Constraint::Range { min, max } => {
                let Some(si) = param
                    .si
                    .or_else(|| parse_quantity(&param.value).ok().map(|q| q.si))
                else {
                    return false;
                };
                let (low, high) = (min.si.min(max.si), min.si.max(max.si));
                // Relative: a picofarad is 1e-12.
                let slack = high.abs() * 1e-9;
                si + slack >= low && si - slack <= high
            }
        }
    })
}

/// Whether one name is the other with a prefix or a detail added: `R0805` and
/// `0805`, `LQFP-48(7x7)` and `LQFP-48`.
fn same_package(left: &str, right: &str) -> bool {
    let key = |text: &str| -> String {
        text.trim_end_matches(')')
            .chars()
            .filter(|c| !c.is_whitespace())
            .map(|c| match c {
                '(' => '_',
                other => other.to_ascii_uppercase(),
            })
            .collect()
    };
    let (left, right) = (key(left), key(right));
    !left.is_empty()
        && !right.is_empty()
        && (names_package(&left, &right) || names_package(&right, &left))
}

fn names_package(long: &str, short: &str) -> bool {
    let digit = |c: Option<char>| c.is_some_and(|c| c.is_ascii_digit());
    long.match_indices(short).any(|(at, _)| {
        let before = long[..at].chars().next_back();
        if digit(before) && digit(short.chars().next()) {
            return false;
        }
        if !digit(short.chars().next_back()) {
            return true;
        }
        let after = &long[at + short.len()..];
        if digit(after.chars().next()) {
            return false;
        }
        // A lead count makes another package, `SOT-23-6`, unless it is the count
        // the plain name stands for, `SOT-23-3`.
        let leads: String = after
            .strip_prefix('-')
            .unwrap_or_default()
            .chars()
            .take_while(char::is_ascii_digit)
            .collect();
        match leads.parse::<u32>() {
            Ok(leads) => leads <= 3 || (leads == 4 && short.ends_with("SOT-223")),
            Err(_) => leads.is_empty(),
        }
    })
}

fn param_key(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

/// Catalog attribute parsed back into a quantity, matched by the same aliases as search.
pub fn tolerance_window(
    record: &PartRecord,
    part: Dimension,
) -> Option<crate::electrical::Tolerance> {
    let param = record.parameters.iter().find(|param| {
        aliases("tolerance")
            .iter()
            .any(|alias| param_key(&param.name) == *alias)
            || param_key(&param.name) == param_key("tolerance")
    })?;
    let quantity = parse_quantity(&param.value).ok()?;
    match quantity.dimension {
        Dimension::Percent => Some(crate::electrical::Tolerance::Relative(quantity.si / 100.0)),
        dimension if dimension == part => Some(crate::electrical::Tolerance::Absolute(quantity.si)),
        _ => None,
    }
}

/// Catalog attribute parsed back into a quantity, matched by the same aliases as search.
pub fn attribute_quantity(record: &PartRecord, key: &str) -> Option<Quantity> {
    let expected = match key {
        "resistance" => Dimension::Ohm,
        "capacitance" => Dimension::Farad,
        "inductance" => Dimension::Henry,
        "tolerance" => Dimension::Percent,
        "power" => Dimension::Watt,
        "voltage" => Dimension::Volt,
        "current" => Dimension::Ampere,
        _ => return None,
    };
    let param = record.parameters.iter().find(|param| {
        aliases(key)
            .iter()
            .any(|alias| param_key(&param.name) == *alias)
            || param_key(&param.name) == param_key(key)
    })?;
    let quantity = parse_quantity(&param.value).ok()?;
    if quantity.dimension != expected {
        return None;
    }
    Some(quantity)
}

fn aliases(key: &str) -> &'static [&'static str] {
    match key {
        "resistance" => &["resistance"],
        "capacitance" => &["capacitance"],
        "inductance" => &["inductance"],
        "tolerance" => &["tolerance"],
        "power" => &["power", "powerrating"],
        "voltage" => &["voltage", "voltagerating", "ratedvoltage"],
        "current" => &["current", "currentrating"],
        "dielectric" => &["dielectric", "temperaturecoefficient"],
        _ => &[],
    }
}

fn format_eng(si: f64, dimension: Dimension) -> String {
    let (scale, suffix) = match dimension {
        Dimension::Ohm | Dimension::Volt | Dimension::Watt | Dimension::Ampere => {
            if si >= 1e6 {
                (1e6, "M")
            } else if si >= 1e3 {
                (1e3, "k")
            } else {
                (1.0, "")
            }
        }
        Dimension::Farad | Dimension::Henry => {
            if si >= 1e-3 {
                (1e-3, "m")
            } else if si >= 1e-6 {
                (1e-6, "u")
            } else if si >= 1e-9 {
                (1e-9, "n")
            } else {
                (1e-12, "p")
            }
        }
        Dimension::Percent => (1.0, ""),
    };
    let unit = match dimension {
        Dimension::Ohm => "ohm",
        Dimension::Farad => "F",
        Dimension::Henry => "H",
        Dimension::Volt => "V",
        Dimension::Watt => "W",
        Dimension::Ampere => "A",
        Dimension::Percent => "%",
    };
    format!("{}{suffix}{unit}", trim_num(si / scale))
}

fn trim_num(value: f64) -> String {
    let text = format!("{value:.4}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parts::{parse_quantity, ElecParam, PartRecord, Supplier};

    fn record(package: &str, resistance: &str) -> PartRecord {
        PartRecord {
            supplier: Supplier::Lcsc,
            part_id: "C1".into(),
            mpn: "RC0805".into(),
            manufacturer: "Yageo".into(),
            package: package.into(),
            category: "Resistors".into(),
            description: String::new(),
            stock: Some(100),
            price: Some(0.01),
            price_quantity: Some(1),
            library: Some("basic".into()),
            parameters: vec![ElecParam {
                name: "Resistance".into(),
                value: resistance.into(),
                si: parse_quantity(resistance).ok().map(|q| q.si),
            }],
        }
    }

    #[test]
    fn keyword_uses_the_middle_of_the_range() {
        let query = LcscQuery {
            category: "resistor".into(),
            package: vec!["0805".into()],
            constraints: BTreeMap::from([(
                "resistance".into(),
                Constraint::Range {
                    min: parse_quantity("9k").unwrap(),
                    max: parse_quantity("11k").unwrap(),
                },
            )]),
        };
        assert_eq!(keyword(&query), "resistor 0805 10kohm");
    }

    #[test]
    fn a_part_outside_the_range_or_package_is_rejected() {
        let query = LcscQuery {
            category: "resistor".into(),
            package: vec!["0805".into()],
            constraints: BTreeMap::from([(
                "resistance".into(),
                Constraint::Range {
                    min: parse_quantity("9.9k").unwrap(),
                    max: parse_quantity("10.1k").unwrap(),
                },
            )]),
        };
        assert!(matches(&record("0805", "10k"), &query));
        assert!(!matches(&record("0603", "10k"), &query));
        assert!(!matches(&record("0805", "100k"), &query));
    }

    #[test]
    fn another_lead_count_is_another_package() {
        for (have, want, fits) in [
            ("SOT-23", "SOT-23", true),
            ("SOT-23-3L", "SOT-23", true),
            ("SOT-23", "SOT-23-3", true),
            ("SOT-23-6", "SOT-23", false),
            ("SOT-23", "SOT-23-6", false),
            ("SOT-223-4", "SOT-223", true),
            ("TO-252-2(DPAK)", "TO-252", true),
            ("LQFP-48(7x7)", "lqfp-48", true),
            ("LQFP-48(7x7)", "LQFP-48_7x7mm_P0.5mm", true),
            ("QFN-32-EP(5x5)", "QFN", true),
            ("0805", "R_0805_2012Metric", true),
            ("", "0805", false),
        ] {
            assert_eq!(same_package(have, want), fits, "{have} for {want}");
        }
    }

    #[test]
    fn a_picofarad_range_is_not_widened() {
        let query = LcscQuery {
            category: "capacitor".into(),
            package: Vec::new(),
            constraints: BTreeMap::from([(
                "capacitance".into(),
                Constraint::Range {
                    min: parse_quantity("9.9pF").unwrap(),
                    max: parse_quantity("10.1pF").unwrap(),
                },
            )]),
        };
        let capacitor = |value: &str| {
            let mut found = record("0402", "1k");
            found.parameters = vec![ElecParam {
                name: "Capacitance".into(),
                value: value.into(),
                si: parse_quantity(value).ok().map(|q| q.si),
            }];
            found
        };
        assert!(matches(&capacitor("10pF"), &query));
        assert!(!matches(&capacitor("9.1pF"), &query));
        assert!(!matches(&capacitor("11pF"), &query));
    }
}

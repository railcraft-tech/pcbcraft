//! LCSC query and the local filter that decides a real alternative.

use std::collections::BTreeMap;

use super::offer::{ElecParam, PartRecord};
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
        let Some(param) = parameter(record, key) else {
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
    let param = parameter(record, key)?;
    let quantity = parse_quantity(&param.value).ok()?;
    if quantity.dimension != expected {
        return None;
    }
    Some(quantity)
}

/// The attribute of a part that the key of a search or a test means.
fn parameter<'a>(record: &'a PartRecord, key: &str) -> Option<&'a ElecParam> {
    let named = |names: &[&str]| {
        record
            .parameters
            .iter()
            .find(|param| names.contains(&param_key(&param.name).as_str()))
    };
    let own = param_key(key);
    let names = [aliases(key), &[own.as_str()]].concat();
    named(&names).or_else(|| {
        // The catalog calls the highest working voltage of a resistor
        // `Voltage-Supply(Max)`. A thermistor that is a chip has the limit of its
        // supply under that name, so it is no alias for every part.
        let resistor = record.category.to_ascii_lowercase().contains("resistor");
        (key == "voltage" && resistor)
            .then(|| named(&["voltagesupplymax"]))
            .flatten()
    })
}

fn aliases(key: &str) -> &'static [&'static str] {
    match key {
        "resistance" => &["resistance"],
        "capacitance" => &["capacitance"],
        "inductance" => &["inductance"],
        "tolerance" => &["tolerance"],
        "power" => &["power", "powerrating", "powerwatts"],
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
    fn power_in_watts_is_the_power_rating() {
        let mut resistor = record("0402", "10k");
        resistor.parameters.push(ElecParam {
            name: "Power(Watts)".into(),
            value: "62.5mW".into(),
            si: parse_quantity("62.5mW").ok().map(|q| q.si),
        });
        assert_eq!(
            attribute_quantity(&resistor, "power"),
            parse_quantity("62.5mW").ok()
        );
        let at_least = |min: &str| LcscQuery {
            category: "resistor".into(),
            package: Vec::new(),
            constraints: BTreeMap::from([(
                "power".into(),
                Constraint::Range {
                    min: parse_quantity(min).unwrap(),
                    max: parse_quantity("1W").unwrap(),
                },
            )]),
        };
        assert!(matches(&resistor, &at_least("50mW")));
        assert!(!matches(&resistor, &at_least("100mW")));
    }

    #[test]
    fn the_highest_supply_voltage_is_a_rating_of_resistors_only() {
        let part = |category: &str, voltages: &[(&str, &str)]| {
            let mut found = record("0201", "10k");
            found.category = category.into();
            for (name, value) in voltages {
                found.parameters.push(ElecParam {
                    name: (*name).into(),
                    value: (*value).into(),
                    si: parse_quantity(value).ok().map(|q| q.si),
                });
            }
            found
        };
        let supply = ("Voltage-Supply(Max)", "25V");
        let rating = ("Voltage Rating", "50V");
        let chip_resistor = "Chip Resistor - Surface Mount";
        for (category, voltages, expected) in [
            (chip_resistor, &[supply][..], Some("25V")),
            ("Through Hole Resistors", &[supply], Some("25V")),
            // The TMP6131 is a chip that is sold as a thermistor.
            ("PTC Thermistors", &[supply], None),
            ("Operational Amplifier", &[supply], None),
            (chip_resistor, &[supply, rating], Some("50V")),
            (chip_resistor, &[rating, supply], Some("50V")),
            ("PTC Thermistors", &[supply, rating], Some("50V")),
        ] {
            let found = part(category, voltages);
            let volts = attribute_quantity(&found, "voltage").map(|q| q.raw);
            assert_eq!(volts.as_deref(), expected, "{category} {voltages:?}");
            for wanted in ["25V", "50V"] {
                let exactly = parse_quantity(wanted).unwrap();
                let query = LcscQuery {
                    category: "resistor".into(),
                    package: Vec::new(),
                    constraints: BTreeMap::from([(
                        "voltage".into(),
                        Constraint::Range {
                            min: exactly.clone(),
                            max: exactly,
                        },
                    )]),
                };
                assert_eq!(
                    matches(&found, &query),
                    expected == Some(wanted),
                    "{category} {voltages:?} for {wanted}"
                );
            }
        }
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

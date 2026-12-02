//! Electrical quantities written the way a catalog and a YAML spec write them.

use thiserror::Error;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Dimension {
    Ohm,
    Farad,
    Henry,
    Volt,
    Watt,
    Ampere,
    Percent,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Quantity {
    pub si: f64,
    pub dimension: Dimension,
    pub raw: String,
}

#[derive(Debug, Error, PartialEq, Eq)]
pub enum UnitError {
    #[error("unrecognized quantity '{0}'")]
    Unknown(String),
}

pub fn schematic_ohms(raw: &str) -> Option<f64> {
    if let Ok(quantity) = parse_quantity(raw) {
        return (quantity.dimension == Dimension::Ohm).then_some(quantity.si);
    }
    let text = raw.trim();
    if text.is_empty()
        || text.chars().filter(|c| *c == '.').count() > 1
        || !text.chars().all(|c| c.is_ascii_digit() || c == '.')
    {
        return None;
    }
    text.parse().ok()
}

pub fn parse_quantity(raw: &str) -> Result<Quantity, UnitError> {
    let trimmed = raw.trim().trim_start_matches(['±', '+']);
    let compact: String = trimmed
        .chars()
        .filter(|c| !c.is_whitespace())
        .collect::<String>()
        .replace(['Ω', 'ω'], "ohm")
        .replace(['µ', 'μ'], "u");
    if compact.is_empty() {
        return Err(UnitError::Unknown(raw.into()));
    }
    let compact = expand_rkm(&compact);
    let (dimension, number) = split_unit(&compact).ok_or_else(|| UnitError::Unknown(raw.into()))?;
    let si = parse_number(&number).ok_or_else(|| UnitError::Unknown(raw.into()))?;
    Ok(Quantity {
        si,
        dimension,
        raw: raw.trim().to_string(),
    })
}

/// IEC 60062 RKM notation puts the multiplier where the decimal point goes:
/// `4k7` is `4.7k`, `2M2` is `2.2M`, `1n5F` is `1.5nF`, `4R7` and `R47` are ohms.
/// Anything else comes back unchanged.
fn expand_rkm(text: &str) -> String {
    let Some(marker_at) = text.find(|c: char| !c.is_ascii_digit()) else {
        return text.to_string();
    };
    let (whole, rest) = text.split_at(marker_at);
    let mut chars = rest.chars();
    let marker = chars.next().expect("non-empty");
    let tail = chars.as_str();
    let fraction_len = tail
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(tail.len());
    if fraction_len == 0 {
        return text.to_string();
    }
    let (fraction, unit) = tail.split_at(fraction_len);
    let is_ohm_marker = matches!(marker, 'R' | 'r');
    if whole.is_empty() && !is_ohm_marker {
        return text.to_string();
    }
    let whole = if whole.is_empty() { "0" } else { whole };
    if is_ohm_marker {
        let unit = if unit.is_empty() { "ohm" } else { unit };
        return format!("{whole}.{fraction}{unit}");
    }
    if matches!(
        marker,
        'p' | 'P' | 'n' | 'N' | 'u' | 'U' | 'm' | 'M' | 'k' | 'K' | 'G' | 'g'
    ) {
        return format!("{whole}.{fraction}{marker}{unit}");
    }
    text.to_string()
}

fn split_unit(text: &str) -> Option<(Dimension, String)> {
    let lower = text.to_ascii_lowercase();
    if let Some(body) = lower.strip_suffix('%') {
        return Some((Dimension::Percent, body.to_string()));
    }
    if lower.ends_with('w') && !lower.contains("ohm") {
        return Some((Dimension::Watt, power_body(&lower)?));
    }
    if let Some(body) = lower.strip_suffix("henry") {
        return Some((Dimension::Henry, body.to_string()));
    }
    if let Some(body) = lower.strip_suffix('h') {
        if !body.ends_with("om") {
            return Some((Dimension::Henry, body.to_string()));
        }
    }
    if let Some(body) = lower.strip_suffix("farad") {
        return Some((Dimension::Farad, body.to_string()));
    }
    if let Some(body) = lower.strip_suffix('f') {
        return Some((Dimension::Farad, body.to_string()));
    }
    if let Some(body) = lower.strip_suffix("ohm") {
        return Some((Dimension::Ohm, preserve_mega(text, body)));
    }
    if let Some(body) = lower.strip_suffix('v') {
        return Some((Dimension::Volt, body.to_string()));
    }
    if let Some(body) = lower.strip_suffix('a') {
        if !body.is_empty()
            && body
                .chars()
                .all(|c| c.is_ascii_digit() || c == '.' || is_prefix(c))
        {
            return Some((Dimension::Ampere, body.to_string()));
        }
    }
    if let Some(body) = lower.strip_suffix('r') {
        return Some((Dimension::Ohm, preserve_mega(text, body)));
    }
    if lower.ends_with(['k', 'm']) && lower.chars().any(|c| c.is_ascii_digit()) {
        return Some((Dimension::Ohm, preserve_mega(text, &lower)));
    }
    if lower.ends_with(['p', 'n', 'u']) && lower.chars().any(|c| c.is_ascii_digit()) {
        return Some((Dimension::Farad, lower));
    }
    None
}

/// `1M` is mega. A lower-case `m` stays milli.
fn preserve_mega(original: &str, lowered_body: &str) -> String {
    let orig_compact: String = original.chars().filter(|c| !c.is_whitespace()).collect();
    if orig_compact.ends_with('M') || orig_compact.ends_with("Mohm") || orig_compact.ends_with("MΩ")
    {
        let out = lowered_body.to_string();
        if let Some(stripped) = out.strip_suffix('m') {
            return format!("{stripped}M");
        }
    }
    lowered_body.to_string()
}

fn is_prefix(c: char) -> bool {
    matches!(c, 'p' | 'n' | 'u' | 'm' | 'k' | 'g')
}

fn power_body(text: &str) -> Option<String> {
    let body = text.strip_suffix('w')?;
    if let Some((num, den)) = body.split_once('/') {
        let num: f64 = num.parse().ok()?;
        let den: f64 = den.parse().ok()?;
        if den == 0.0 {
            return None;
        }
        return Some(format!("{}", num / den));
    }
    Some(body.to_string())
}

fn parse_number(text: &str) -> Option<f64> {
    let (digits, mult) = split_prefix(text)?;
    let value: f64 = digits.parse().ok()?;
    Some(value * mult)
}

fn split_prefix(text: &str) -> Option<(&str, f64)> {
    if text.is_empty() {
        return None;
    }
    let last = text.chars().last()?;
    let mult = match last {
        'p' => 1e-12,
        'n' => 1e-9,
        'u' => 1e-6,
        'm' => 1e-3,
        'k' => 1e3,
        'M' => 1e6,
        'g' => 1e9,
        _ => return Some((text, 1.0)),
    };
    let body = &text[..text.len() - last.len_utf8()];
    if body.is_empty() {
        return None;
    }
    Some((body, mult))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_catalog_spellings() {
        assert!((parse_quantity("10k").unwrap().si - 10_000.0).abs() < 1e-6);
        assert_eq!(parse_quantity("10k").unwrap().dimension, Dimension::Ohm);
        assert!((parse_quantity("10 kΩ").unwrap().si - 10_000.0).abs() < 1e-6);
        assert!((parse_quantity("100nF").unwrap().si - 100e-9).abs() < 1e-18);
        assert!((parse_quantity("1%").unwrap().si - 1.0).abs() < 1e-9);
        assert!((parse_quantity("±1%").unwrap().si - 1.0).abs() < 1e-9);
        assert!((parse_quantity("1/16W").unwrap().si - 0.0625).abs() < 1e-9);
        assert!((parse_quantity("16V").unwrap().si - 16.0).abs() < 1e-9);
        assert_eq!(parse_quantity("16V").unwrap().dimension, Dimension::Volt);
        assert_eq!(schematic_ohms("22"), Some(22.0));
        assert_eq!(schematic_ohms("10k"), Some(10_000.0));
        assert_eq!(schematic_ohms("100nF"), None);
    }

    #[test]
    fn reads_rkm_infix_values() {
        let cases: &[(&str, f64, Dimension)] = &[
            ("4k7", 4_700.0, Dimension::Ohm),
            ("4K7", 4_700.0, Dimension::Ohm),
            ("4k7Ω", 4_700.0, Dimension::Ohm),
            ("4k7 ohm", 4_700.0, Dimension::Ohm),
            ("4R7", 4.7, Dimension::Ohm),
            ("4r7", 4.7, Dimension::Ohm),
            ("0R05", 0.05, Dimension::Ohm),
            ("R47", 0.47, Dimension::Ohm),
            ("4R7Ω", 4.7, Dimension::Ohm),
            ("2M2", 2.2e6, Dimension::Ohm),
            ("2M2Ω", 2.2e6, Dimension::Ohm),
            ("4m7", 4.7e-3, Dimension::Ohm),
            ("1n5", 1.5e-9, Dimension::Farad),
            ("1n5F", 1.5e-9, Dimension::Farad),
            ("4u7", 4.7e-6, Dimension::Farad),
            ("4µ7F", 4.7e-6, Dimension::Farad),
            ("1p5", 1.5e-12, Dimension::Farad),
            ("2u2H", 2.2e-6, Dimension::Henry),
            ("4m7H", 4.7e-3, Dimension::Henry),
        ];
        for (text, si, dimension) in cases {
            let quantity = parse_quantity(text).unwrap_or_else(|_| panic!("{text}"));
            assert_eq!(quantity.dimension, *dimension, "{text}");
            assert!(
                (quantity.si - si).abs() <= si.abs() * 1e-12,
                "{text}: {}",
                quantity.si
            );
            assert_eq!(quantity.raw, text.trim(), "{text}");
        }
        assert_eq!(schematic_ohms("4k7"), Some(4_700.0));
        assert_eq!(schematic_ohms("0R05"), Some(0.05));
        assert_eq!(schematic_ohms("1n5"), None);
    }

    #[test]
    fn rkm_rewrite_leaves_plain_values_alone() {
        for text in [
            "10k", "4.7k", "100nF", "1/16W", "16V", "1M", "1m", "R", "k7", "1%",
        ] {
            assert_eq!(expand_rkm(text), text, "{text}");
        }
        assert!((parse_quantity("1M").unwrap().si - 1e6).abs() < 1e-6);
        assert!((parse_quantity("1m").unwrap().si - 1e-3).abs() < 1e-12);
        assert!(parse_quantity("k7").is_err());
    }
}

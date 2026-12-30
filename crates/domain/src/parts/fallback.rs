//! Spare parts: what may be ordered when the part of a symbol is gone.

use anyhow::{bail, Result};

/// The symbol field with the spare parts: LCSC numbers separated by commas, the
/// best one first.
pub const LCSC_FALLBACK_FIELD: &str = "LCSC-Fallback";

/// `c2040` as `C2040`. `None` for anything that is not `C` and digits.
pub fn lcsc_number(text: &str) -> Option<String> {
    let number = text.trim().to_ascii_uppercase();
    let digits = number.strip_prefix('C')?;
    let is_number = !digits.is_empty() && digits.bytes().all(|digit| digit.is_ascii_digit());
    is_number.then_some(number)
}

/// The spare parts of a symbol, from the text of its field. `own` is the number
/// that the symbol has already.
pub fn fallback_numbers(reference: &str, own: &str, field: &str) -> Result<Vec<String>> {
    let own = lcsc_number(own);
    let mut numbers: Vec<String> = Vec::new();
    let texts = field.split(',').map(str::trim);
    for text in texts.filter(|text| !text.is_empty()) {
        let Some(number) = lcsc_number(text) else {
            bail!(
                "{reference}: '{text}' in {LCSC_FALLBACK_FIELD} is not an LCSC number; write numbers such as C2837531, separated by commas"
            );
        };
        if own.as_ref() == Some(&number) {
            bail!("{reference}: {LCSC_FALLBACK_FIELD} names {number}, which is the part itself");
        }
        if numbers.contains(&number) {
            bail!("{reference}: {LCSC_FALLBACK_FIELD} names {number} twice");
        }
        numbers.push(number);
    }
    Ok(numbers)
}

/// A symbol for which a spare part is ordered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FallbackChoice {
    pub reference: String,
    /// `None` takes the best one.
    pub number: Option<String>,
}

impl FallbackChoice {
    /// `SW1` and `SW1=C318884`, also several in one text, separated by commas.
    pub fn parse_all(texts: &[String]) -> Result<Vec<Self>> {
        let mut choices: Vec<Self> = Vec::new();
        let texts = texts.iter().flat_map(|text| text.split(','));
        for text in texts.map(str::trim).filter(|text| !text.is_empty()) {
            let (reference, number) = match text.split_once('=') {
                None => (text, None),
                Some((reference, number)) => match lcsc_number(number) {
                    Some(number) => (reference.trim(), Some(number)),
                    None => bail!("'{text}' has no LCSC number after the =, such as SW1=C318884"),
                },
            };
            if choices.iter().any(|choice| choice.reference == reference) {
                bail!("a spare part for {reference} is asked for twice");
            }
            choices.push(Self {
                reference: reference.to_string(),
                number,
            });
        }
        Ok(choices)
    }

    /// The number to order for the symbol, whose fields are `own` and `field`.
    pub fn number(&self, own: &str, field: &str) -> Result<String> {
        let reference = &self.reference;
        let numbers = fallback_numbers(reference, own, field)?;
        let Some(best) = numbers.first() else {
            bail!("{reference} has no spare part: its field {LCSC_FALLBACK_FIELD} is empty");
        };
        match &self.number {
            None => Ok(best.clone()),
            Some(wanted) if numbers.contains(wanted) => Ok(wanted.clone()),
            Some(wanted) => bail!(
                "{wanted} is no spare part of {reference}; its field {LCSC_FALLBACK_FIELD} has {}",
                numbers.join(", ")
            ),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_number_is_c_and_digits_in_any_case() {
        assert_eq!(lcsc_number(" c2040 ").as_deref(), Some("C2040"));
        for text in ["", "C", "2040", "C20-40", "CC2040", "C2040A"] {
            assert_eq!(lcsc_number(text), None, "{text}");
        }
    }

    #[test]
    fn spare_parts_keep_their_order() {
        let numbers = fallback_numbers("SW1", "C1", "C2837531, c318884,").unwrap();
        assert_eq!(numbers, ["C2837531", "C318884"]);
        assert!(fallback_numbers("SW1", "C1", " ").unwrap().is_empty());
    }

    #[test]
    fn a_mistake_in_the_field_names_the_symbol() {
        for (field, expected) in [
            ("C2; C3", "SW1: 'C2; C3' in LCSC-Fallback"),
            ("C2, c2", "SW1: LCSC-Fallback names C2 twice"),
            ("C2, C1", "names C1, which is the part itself"),
        ] {
            let error = fallback_numbers("SW1", "c1", field).unwrap_err();
            assert!(error.to_string().contains(expected), "{error}");
        }
    }

    #[test]
    fn a_choice_is_the_best_spare_part_or_a_certain_one() {
        let texts = ["SW1,SW2=c318884".to_string(), "U1".to_string()];
        let choices = FallbackChoice::parse_all(&texts).unwrap();
        let references: Vec<&str> = choices.iter().map(|own| own.reference.as_str()).collect();
        assert_eq!(references, ["SW1", "SW2", "U1"]);
        let numbers = |index: usize| choices[index].number("C1", "C2837531, C318884");
        assert_eq!(numbers(0).unwrap(), "C2837531");
        assert_eq!(numbers(1).unwrap(), "C318884");
        let error = choices[2].number("C1", "").unwrap_err().to_string();
        assert!(error.contains("U1 has no spare part"), "{error}");
        let error = choices[1].number("C1", "C5").unwrap_err().to_string();
        assert!(error.contains("C318884 is no spare part of SW2"), "{error}");
    }

    #[test]
    fn a_choice_without_a_number_or_made_twice_is_refused() {
        for (text, expected) in [("SW1=best", "after the ="), ("SW1,SW1=C2", "twice")] {
            let error = FallbackChoice::parse_all(&[text.to_string()]).unwrap_err();
            assert!(error.to_string().contains(expected), "{error}");
        }
    }
}

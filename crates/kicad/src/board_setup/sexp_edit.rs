//! Text edits of the board file and the custom rules file.

use anyhow::{bail, Context, Result};

use super::{format_mm, Change};

pub(super) fn raise_sexp(
    text: &mut String,
    token: &str,
    floor: f64,
    label: &str,
    changes: &mut Vec<Change>,
) -> Result<()> {
    let Some((start, end, current)) = sexp_number(text, token) else {
        return Ok(());
    };
    if current + 1e-9 >= floor {
        return Ok(());
    }
    let next = format_mm(floor);
    changes.push(Change {
        label: label.to_string(),
        from: text[start..end].to_string(),
        to: next.clone(),
    });
    text.replace_range(start..end, &next);
    Ok(())
}

pub(super) fn sexp_token_exists(text: &str, token: &str) -> bool {
    sexp_number(text, token).is_some()
}

pub(super) fn sexp_number(text: &str, token: &str) -> Option<(usize, usize, f64)> {
    let needle = format!("({token}");
    let mut from = 0;
    while let Some(found) = text[from..].find(&needle) {
        let index = from + found + needle.len();
        let rest = text[index..].trim_start();
        let skipped = text[index..].len() - rest.len();
        let number: String = rest
            .chars()
            .take_while(|c| c.is_ascii_digit() || *c == '.' || *c == '-')
            .collect();
        if let Ok(value) = number.parse::<f64>() {
            let start = index + skipped;
            return Some((start, start + number.len(), value));
        }
        from = index;
    }
    None
}

pub(super) fn insert_after_sexp(text: &mut String, token: &str, insertion: &str) -> Result<()> {
    let needle = format!("({token}");
    let start = text
        .find(&needle)
        .with_context(|| format!("missing ({token}"))?;
    let mut depth = 0_i32;
    let bytes = text.as_bytes();
    let mut index = start;
    let mut in_string = false;
    while index < text.len() {
        let byte = bytes[index];
        if byte == b'"' && (index == 0 || bytes[index - 1] != b'\\') {
            in_string = !in_string;
        }
        if !in_string {
            if byte == b'(' {
                depth += 1;
            } else if byte == b')' {
                depth -= 1;
                if depth == 0 {
                    text.insert_str(index + 1, &format!("\n\t\t{insertion}"));
                    return Ok(());
                }
            }
        }
        index += 1;
    }
    bail!("unclosed ({token}")
}

pub(super) enum Piece {
    Gap(String),
    Form { text: String, rule: Option<String> },
}

pub(super) fn split_forms(text: &str) -> Vec<Piece> {
    let mut pieces = Vec::new();
    let mut index = 0;
    let chars: Vec<char> = text.chars().collect();
    while index < chars.len() {
        if chars[index].is_whitespace() || chars[index] == '#' {
            let start = index;
            while index < chars.len() && chars[index] != '(' {
                if chars[index] == '#' {
                    while index < chars.len() && chars[index] != '\n' {
                        index += 1;
                    }
                } else if chars[index].is_whitespace() {
                    index += 1;
                } else {
                    break;
                }
            }
            pieces.push(Piece::Gap(chars[start..index].iter().collect()));
            continue;
        }
        if chars[index] == '(' {
            let start = index;
            let mut depth = 0_i32;
            let mut in_string = false;
            while index < chars.len() {
                let ch = chars[index];
                if ch == '"' && (index == 0 || chars[index - 1] != '\\') {
                    in_string = !in_string;
                }
                if !in_string {
                    if ch == '(' {
                        depth += 1;
                    } else if ch == ')' {
                        depth -= 1;
                        index += 1;
                        if depth == 0 {
                            break;
                        }
                        continue;
                    }
                }
                index += 1;
            }
            let form: String = chars[start..index].iter().collect();
            let rule = rule_name(&form);
            pieces.push(Piece::Form { text: form, rule });
            continue;
        }
        let start = index;
        index += 1;
        pieces.push(Piece::Gap(chars[start..index].iter().collect()));
    }
    pieces
}

fn rule_name(form: &str) -> Option<String> {
    let trimmed = form.trim_start();
    let rest = trimmed.strip_prefix("(rule")?.trim_start();
    let rest = rest.strip_prefix('"')?;
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sexp_number_rises_in_place_and_never_falls() {
        let mut text = "(setup\n\t(solder_mask_min_width 0.05) (other 1))".to_string();
        let mut changes = Vec::new();
        raise_sexp(&mut text, "solder_mask_min_width", 0.1, "w", &mut changes).unwrap();
        raise_sexp(&mut text, "other", 0.5, "o", &mut changes).unwrap();
        assert_eq!(text, "(setup\n\t(solder_mask_min_width 0.1) (other 1))");
        assert_eq!(changes.len(), 1);
    }

    #[test]
    fn forms_keep_comments_in_gaps_and_names_only_rules() {
        let text = "(version 1)\n# note (not a form)\n(rule \"a (b)\" (condition \"x == ')'\"))\n";
        let pieces = split_forms(text);
        let joined: String = pieces
            .iter()
            .map(|piece| match piece {
                Piece::Gap(gap) => gap.as_str(),
                Piece::Form { text, .. } => text.as_str(),
            })
            .collect();
        assert_eq!(joined, text);
        let names: Vec<Option<String>> = pieces
            .iter()
            .filter_map(|piece| match piece {
                Piece::Form { rule, .. } => Some(rule.clone()),
                Piece::Gap(_) => None,
            })
            .collect();
        assert_eq!(names, vec![None, Some("a (b)".into())]);
    }
}

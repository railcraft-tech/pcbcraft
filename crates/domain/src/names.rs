//! Messages for a name that matches nothing: a net, a footprint reference, a
//! layer, a test. The message names what was asked for and the closest names
//! that exist, so the caller can retry without listing everything first. Also the
//! order that people expect of names.

/// Names suggested at most.
const SHOWN: usize = 8;

/// `no net 'gnd'; did you mean 'GND'?`, or the closest few names, or every
/// name when there are only a few.
pub fn unknown(kind: &str, wanted: &str, candidates: &[&str]) -> String {
    let mut names: Vec<&str> = candidates.to_vec();
    names.sort_unstable();
    names.dedup();
    let close = closest(wanted, &names);
    if close.len() == 1 {
        return format!("no {kind} '{wanted}'; did you mean '{}'?", close[0]);
    }
    if !close.is_empty() {
        return format!("no {kind} '{wanted}'; close: {}", quoted(&close));
    }
    if names.is_empty() {
        return format!("no {kind} '{wanted}', and there are none");
    }
    if names.len() <= SHOWN {
        return format!("no {kind} '{wanted}'; known: {}", quoted(&names));
    }
    format!(
        "no {kind} '{wanted}'; {} exist, for example {}",
        names.len(),
        quoted(&names[..SHOWN])
    )
}

/// Names that differ from `wanted` only by case, a sheet path, or a typo,
/// best first.
pub fn closest<'a>(wanted: &str, names: &[&'a str]) -> Vec<&'a str> {
    let key = normal(wanted);
    let mut scored: Vec<(usize, &str)> = names
        .iter()
        .filter_map(|name| score(&key, name).map(|score| (score, *name)))
        .collect();
    scored.sort();
    let best = scored.first().map(|(score, _)| *score);
    scored
        .into_iter()
        .filter(|(score, _)| Some(*score) == best || *score <= 1)
        .map(|(_, name)| name)
        .take(SHOWN)
        .collect()
}

/// Whether KiCad named the net after one pin that is connected to nothing.
pub fn is_unconnected(net: &str) -> bool {
    net.trim().starts_with("unconnected-(")
}

/// Whether KiCad named the net after one of its pins, because nobody did:
/// `Net-(U1-OUT)`.
pub fn is_made_up(net: &str) -> bool {
    net.trim().starts_with("Net-(")
}

/// What a reference says about the kind of a part: `C` of `C12`, in capitals.
pub fn letters(reference: &str) -> String {
    let own = reference.chars();
    let own = own.take_while(|own| own.is_ascii_alphabetic());
    own.collect::<String>().to_ascii_uppercase()
}

/// Sorts names by the numbers in them: `R2` before `R10`, and `U1.2` before
/// `U1.10`.
pub fn natural(name: &str) -> Vec<(String, u64)> {
    let mut parts = Vec::new();
    let mut rest = name;
    while !rest.is_empty() {
        let is_digit = |letter: char| letter.is_ascii_digit();
        let (word, after) = rest.split_at(rest.find(is_digit).unwrap_or(rest.len()));
        let end = after.find(|letter| !is_digit(letter));
        let (number, after) = after.split_at(end.unwrap_or(after.len()));
        parts.push((word.to_string(), number.parse().unwrap_or(0)));
        rest = after;
    }
    parts
}

/// Lower case, without the hierarchical sheet path KiCad puts before a local
/// net name (`/power/VBUS` and `VBUS`).
fn normal(name: &str) -> String {
    name.rsplit('/').next().unwrap_or(name).to_lowercase()
}

/// 0 for the same name up to case and sheet path, then the edit distance.
/// `None` when the names are not alike.
fn score(key: &str, name: &str) -> Option<usize> {
    let other = normal(name);
    if other == key {
        return Some(0);
    }
    let distance = edit_distance(key, &other);
    let allowed = match key.chars().count() {
        0..=2 => 0,
        3..=5 => 1,
        _ => 2,
    };
    if distance <= allowed {
        return Some(distance + 1);
    }
    if key.len() >= 3 && (other.starts_with(key) || other.contains(key)) {
        return Some(4);
    }
    None
}

fn edit_distance(left: &str, right: &str) -> usize {
    let right: Vec<char> = right.chars().collect();
    let mut row: Vec<usize> = (0..=right.len()).collect();
    for (i, a) in left.chars().enumerate() {
        let mut previous = row[0];
        row[0] = i + 1;
        for (j, b) in right.iter().enumerate() {
            let above = row[j + 1];
            row[j + 1] = if a == *b {
                previous
            } else {
                1 + previous.min(above).min(row[j])
            };
            previous = above;
        }
    }
    row[right.len()]
}

fn quoted(names: &[&str]) -> String {
    names
        .iter()
        .map(|name| format!("'{name}'"))
        .collect::<Vec<_>>()
        .join(", ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reference_begins_with_the_letters_of_its_kind() {
        let own = ["C12", "fb1", "TVS2A", "#PWR01", "C"];
        assert_eq!(own.map(letters), ["C", "FB", "TVS", "", "C"]);
    }

    #[test]
    fn case_and_a_sheet_path_are_one_suggestion() {
        assert_eq!(
            unknown("net", "gnd", &["GND", "VBUS", "/USB_P"]),
            "no net 'gnd'; did you mean 'GND'?"
        );
        assert_eq!(
            unknown("net", "USB_P", &["GND", "/USB_P", "/USB_N"]),
            "no net 'USB_P'; did you mean '/USB_P'?"
        );
    }

    #[test]
    fn a_typo_is_found_and_unrelated_names_are_listed() {
        assert_eq!(
            unknown("net", "GNDD", &["GND", "VBUS"]),
            "no net 'GNDD'; did you mean 'GND'?"
        );
        assert_eq!(
            unknown("footprint", "Q9", &["R1", "R2"]),
            "no footprint 'Q9'; known: 'R1', 'R2'"
        );
        let many: Vec<String> = (1..=20).map(|n| format!("R{n}")).collect();
        let many: Vec<&str> = many.iter().map(String::as_str).collect();
        assert!(unknown("footprint", "U7", &many).starts_with("no footprint 'U7'; 20 exist"));
        assert_eq!(unknown("test", "x", &[]), "no test 'x', and there are none");
    }

    #[test]
    fn names_sort_by_the_numbers_in_them() {
        let mut names = ["U1.10", "R10", "U1.2", "R2", "U1.GND", "GND", "R2A"];
        names.sort_by_key(|name| natural(name));
        assert_eq!(
            names,
            ["GND", "R2", "R2A", "R10", "U1.2", "U1.10", "U1.GND"]
        );
    }

    #[test]
    fn a_short_name_needs_an_exact_match_up_to_case() {
        assert!(closest("U9", &["U1", "U2"]).is_empty());
        assert_eq!(closest("u1", &["U1", "U2"]), ["U1"]);
    }
}

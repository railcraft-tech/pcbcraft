//! What a pin does in a converter that switches, by its name in the symbol.
//! A name that says nothing for sure is `None`.

use super::roles::is_ground;

/// The surer one comes first: a chip with `PMID` and `VIN` switches the current
/// of `PMID`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum ConverterRole {
    /// The end of the inductor.
    Switch,
    /// The input of the switches behind the transistor of a charger that guards
    /// the supply.
    Bridge,
    /// The input of the switches, beside another one for the chip itself.
    PowerInput,
    Input,
    /// Feeds the chip, but may as well be made by it.
    Supply,
    Output,
    PowerGround,
    /// Ground of the reference and the logic. No switched current goes there.
    QuietGround,
    Ground,
}

/// A chip with several converters calls their pins `VIN_A` and `PHASE_A`, or
/// `SW1` and `VIN1`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConverterPin {
    pub role: ConverterRole,
    /// `A`, `1`, or empty for a chip with one converter.
    pub channel: String,
}

const ROLES: &[(ConverterRole, &[&str])] = &[
    (
        ConverterRole::Switch,
        &["SW", "VSW", "LX", "VLX", "PH", "PHASE"],
    ),
    (ConverterRole::Bridge, &["PMID"]),
    (
        ConverterRole::PowerInput,
        &["PVIN", "VINP", "PVDD", "PVCC", "VDDP"],
    ),
    (ConverterRole::Input, &["VIN", "IN"]),
    (
        ConverterRole::Supply,
        &["VCC", "VDD", "VBAT", "BAT", "VBUS", "VS", "VP", "VSYS"],
    ),
    (
        ConverterRole::Output,
        &["VOUT", "VO", "OUT", "PVOUT", "SYS"],
    ),
    (ConverterRole::PowerGround, &["PGND", "GNDP", "PVSS"]),
    (
        ConverterRole::QuietGround,
        &["AGND", "GNDA", "SGND", "AVSS", "VSSA", "DGND"],
    ),
    (
        ConverterRole::Ground,
        &["GND", "VSS", "EP", "PAD", "EPAD", "TAB", "TPAD"],
    ),
];

/// A controller chip writes these into the names of the pins of its converter:
/// `VBAT_DCDC`, `VDDSMPS`.
const INSIDE: &[&str] = &["DCDC", "SMPS"];

impl ConverterPin {
    pub fn named(name: &str) -> Option<Self> {
        let mut words = words(name);
        let is_inside = strip_inside(&mut words);
        let (place, role, digits) = words.iter().enumerate().find_map(|(place, word)| {
            let (role, digits) = role_of(word)?;
            Some((place, role, digits.to_string()))
        })?;
        words.remove(place);
        let role = match role {
            ConverterRole::Input | ConverterRole::Supply if is_inside => ConverterRole::PowerInput,
            ConverterRole::Ground if is_inside => ConverterRole::PowerGround,
            other => other,
        };
        let channel = match digits.is_empty() {
            true => words.concat(),
            false => digits,
        };
        Some(Self { role, channel })
    }

    /// How surely a pin belongs to the converter of a switch pin: 0 when both
    /// have the same channel, 1 when only one of them has any. `PVIN1` and `PVIN2`
    /// beside `PH` are pins side by side, and `PMID` beside `SW1` serves them all.
    /// `None` for `VIN_LDO` beside `SW`, and for a pin of another channel.
    pub fn distance_to(&self, switch: &Self) -> Option<u8> {
        let is_number = || self.channel.chars().all(|ch| ch.is_ascii_digit());
        if self.channel == switch.channel {
            Some(0)
        } else if self.channel.is_empty() || switch.channel.is_empty() && is_number() {
            Some(1)
        } else {
            None
        }
    }
}

/// Uppercase words of a name without KiCad's marks for a bar, a subscript, and
/// a superscript: `V_{IN}` is `VIN`.
fn words(name: &str) -> Vec<String> {
    let mut plain = name.to_string();
    for mark in ["~{", "_{", "^{", "}"] {
        plain = plain.replace(mark, "");
    }
    let words = plain.split(|ch: char| !ch.is_ascii_alphanumeric());
    let words = words.filter(|word| !word.is_empty());
    words.map(str::to_ascii_uppercase).collect()
}

fn strip_inside(words: &mut Vec<String>) -> bool {
    let before = words.concat().len();
    for word in words.iter_mut() {
        for inside in INSIDE {
            if let Some(rest) = word.strip_suffix(inside) {
                *word = rest.to_string();
            }
        }
    }
    words.retain(|word| !word.is_empty());
    words.concat().len() < before
}

/// The role of a word, and the number behind it.
fn role_of(word: &str) -> Option<(ConverterRole, &str)> {
    let stem = word.trim_end_matches(|ch: char| ch.is_ascii_digit());
    let digits = &word[stem.len()..];
    // The two ends of the inductor of a converter with four switches.
    if stem == "L" && matches!(digits, "1" | "2") {
        return Some((ConverterRole::Switch, digits));
    }
    let known = ROLES.iter().find(|(_, names)| names.contains(&stem));
    match known {
        Some((role, _)) => Some((*role, digits)),
        // `VSSIO`, `USB1_VSS`: any other ground is a ground.
        None => is_ground(word).then_some((ConverterRole::Ground, "")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named(name: &str) -> Option<(ConverterRole, String)> {
        ConverterPin::named(name).map(|pin| (pin.role, pin.channel))
    }

    #[test]
    fn the_pins_of_converters_are_known_by_their_names() {
        use ConverterRole::*;
        for (name, role, channel) in [
            ("SW", Switch, ""),
            ("Vsw", Switch, ""),
            ("LX", Switch, ""),
            ("VLXSMPS", Switch, ""),
            ("VREG_LX", Switch, "VREG"),
            ("PHASE_A", Switch, "A"),
            ("SW1", Switch, "1"),
            ("L2", Switch, "2"),
            ("PMID", Bridge, ""),
            ("PVIN2", PowerInput, "2"),
            ("VBAT_DCDC", PowerInput, ""),
            ("VDDSMPS", PowerInput, ""),
            ("V_{IN}", Input, ""),
            ("VREG_VIN", Input, "VREG"),
            ("VIN_LDO", Input, "LDO"),
            ("VDD_PMU", Supply, "PMU"),
            ("V_{OUT}", Output, ""),
            ("P_{GND}", PowerGround, ""),
            ("VSS_DCDC", PowerGround, ""),
            ("VSSSMPS", PowerGround, ""),
            ("A_{GND}", QuietGround, ""),
            ("GND", Ground, ""),
        ] {
            assert_eq!(named(name), Some((role, channel.to_string())), "{name}");
        }
    }

    #[test]
    fn other_pins_say_nothing_about_a_converter() {
        for name in ["", "~", "FB", "EN", "~{CE}", "BTST", "REGN", "ACDRV1", "PG"] {
            assert_eq!(named(name), None, "{name}");
        }
    }

    #[test]
    fn an_input_belongs_to_the_switch_pin_of_its_channel() {
        for (input, switch, distance) in [
            ("VIN_D", "PHASE_D", Some(0)),
            ("VIN_C", "PHASE_D", None),
            ("VIN_LDO", "PHASE_D", None),
            ("VIN_LDO", "SW", None),
            ("VREG_VIN", "VREG_LX", Some(0)),
            ("VBAT_DCDC", "LX", Some(0)),
            // Two pins side by side for one converter, and one pin for two.
            ("PVIN1", "PH", Some(1)),
            ("PVIN2", "PH", Some(1)),
            ("PMID", "SW1", Some(1)),
        ] {
            let [own, of] = [input, switch].map(|name| ConverterPin::named(name).unwrap());
            assert_eq!(own.distance_to(&of), distance, "{input} beside {switch}");
        }
    }
}

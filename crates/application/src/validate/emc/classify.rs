//! Part roles guessed from the reference prefix and from the names of the
//! footprint, the value, and the symbol.

use pcbcraft_domain::circuit::{read_written, Unit};
use pcbcraft_domain::electrical::is_bead_value;
use pcbcraft_domain::names::letters;

use super::model::Part;
use super::nets::Link;

pub(super) fn prefix_is(reference: &str, prefixes: &[&str]) -> bool {
    let prefix = letters(reference);
    prefixes.iter().any(|item| prefix == *item)
}

/// Library and name of a footprint or a symbol. Only the name tells what a part
/// is: a project library can be called anything, `usb-parts` for one.
fn split_name(id: &str) -> (&str, &str) {
    id.split_once(':').unwrap_or(("", id))
}

/// What the schematic says that a part is: its value and the name of its symbol.
/// A diode in `D_SOD-923` can have an order code that nobody knows and still be
/// drawn as `D_TVS`.
fn said_of(part: &Part) -> [String; 2] {
    [&part.value, split_name(&part.symbol).1].map(str::to_ascii_uppercase)
}

fn named(part: &Part, needles: &[&str]) -> bool {
    contains_word(split_name(&part.footprint).1, needles)
}

fn contains_word(text: &str, needles: &[&str]) -> bool {
    let upper = text.to_ascii_uppercase();
    needles
        .iter()
        .any(|needle| upper.contains(&needle.to_ascii_uppercase()))
}

/// A lone solder pad called `J1` is a wire joint, not a connector.
const CONNECTOR_PINS: usize = 2;

pub(super) fn is_connector(part: &Part) -> bool {
    !is_tvs(part)
        && part.pins().count() >= CONNECTOR_PINS
        && is_called_connector(&part.reference, &part.footprint)
}

pub(in crate::validate) fn is_called_connector(reference: &str, footprint: &str) -> bool {
    const WORDS: &[&str] = &[
        "CONNECTOR",
        "PINHEADER",
        "PIN_HEADER",
        "USB",
        "HDMI",
        "RJ45",
    ];
    let (library, name) = split_name(footprint);
    prefix_is(reference, &["J"])
        || library.to_ascii_uppercase().starts_with("CONNECTOR")
        || contains_word(name, WORDS)
}

pub(super) fn is_external(part: &Part) -> bool {
    is_external_footprint(&part.footprint)
}

/// Whether a cable from outside goes into it.
pub(in crate::validate) fn is_external_footprint(footprint: &str) -> bool {
    const WORDS: &[&str] = &["USB", "ETH", "HDMI", "RJ45", "TYPE-C", "TYPE_C"];
    contains_word(split_name(footprint).1, WORDS)
}

/// What the pairs of a connector carry. One of type C can come without the word
/// USB in its name.
pub(super) fn link_of_connector(part: &Part) -> Option<Link> {
    if !is_connector(part) {
        return None;
    }
    let is_type_c = || named(part, &["TYPE-C", "TYPE_C"]).then_some(Link::Usb);
    Link::named(split_name(&part.footprint).1).or_else(is_type_c)
}

pub(super) fn is_filter(part: &Part) -> bool {
    is_tvs(part) || is_bead(part) || is_choke(part)
}

/// A ferrite bead. In its place there is often a jumper at first, and that is
/// none. In a symbol only the word bead says it: `L_Ferrite` is a coil with a
/// ferrite core.
pub(super) fn is_bead(part: &Part) -> bool {
    const WORDS: &[&str] = &["FERRITE", "BEAD"];
    let is_called_so = prefix_is(&part.reference, &["FB"])
        || named(part, WORDS)
        || contains_word(&part.value, WORDS)
        || is_bead_value(&part.value)
        || contains_word(split_name(&part.symbol).1, &["BEAD"]);
    is_called_so && !is_jumper(part)
}

/// Two or more coils on one core.
pub(super) fn is_choke(part: &Part) -> bool {
    const WORDS: &[&str] = &["COMMONMODE", "COMMON_MODE"];
    let is_called_so = named(part, WORDS)
        || named(part, &["CHOKE"])
        || contains_word(&part.value, WORDS)
        || contains_word(&part.value, &["CHOKE"])
        || contains_word(split_name(&part.symbol).1, WORDS);
    is_called_so && !is_jumper(part)
}

/// Below this a part is a piece of wire.
const JUMPER_OHMS: f64 = 1.0;

fn is_jumper(part: &Part) -> bool {
    ohms_of(&part.reference, &part.value).is_some_and(|ohms| ohms < JUMPER_OHMS)
}

/// The ohms that a value says. On a resistor a number is enough. The `10u` of a coil
/// counts in henries, so there it takes the sign of the unit, or a 0.
pub(super) fn ohms_of(reference: &str, value: &str) -> Option<f64> {
    let ohms = read_written(value, Unit::Ohm).ok()?;
    let is_resistor = prefix_is(reference, &["R", "RN"]);
    (is_resistor || ohms == 0.0 || says_ohms(value)).then_some(ohms)
}

/// Whether the unit stands in the first word, as in `0R22` and `10mΩ`, or behind it.
fn says_ohms(value: &str) -> bool {
    let mut words = value.split_whitespace().map(str::to_lowercase);
    let has_sign = |word: &str| {
        word.contains("ohm") || word.contains(['\u{3c9}', '\u{2126}']) || word.contains('r')
    };
    let first = words.next().unwrap_or_default();
    let first = first.split(['/', ';']).next().unwrap_or_default();
    let next = words.next().unwrap_or_default();
    has_sign(first) || next.starts_with(char::is_alphabetic) && has_sign(&next)
}

/// A TVS usually sits in a plain `SOT-23-6` or `D_SMA`, so its value and its
/// symbol count too.
pub(super) fn is_tvs(part: &Part) -> bool {
    const WORDS: &[&str] = &["TVS", "ESD", "USBLC", "RCLAMP", "PRTR", "SRV05", "SP050"];
    const FAMILIES: &[&str] = &[
        "ESD", "PESD", "SRV05", "SP05", "TPD", "SMAJ", "SMBJ", "SMCJ", "SMF", "P4SM", "P6SM",
        "NUP", "CDSOT", "IP42",
    ];
    let can_be_a_family = prefix_is(&part.reference, &["D", "U", "TVS", "ESD"]);
    let says_so = |text: &String| {
        contains_word(text, &["TVS", "USBLC", "RCLAMP", "PRTR"])
            || can_be_a_family && FAMILIES.iter().any(|family| text.starts_with(family))
    };
    named(part, WORDS) || said_of(part).iter().any(says_so)
}

/// A Zener diode in a package that says nothing, such as `D_SOD-123`.
pub(super) fn is_zener(part: &Part) -> bool {
    const FAMILIES: &[&str] = &[
        "BZX", "BZT", "BZV", "BZG", "MMSZ", "MMBZ", "MM3Z", "MM5Z", "1N47", "1N52", "1N53",
        "1SMA59", "PZU", "UDZ", "DDZ",
    ];
    let says_so = |text: &String| {
        text.contains("ZENER") || FAMILIES.iter().any(|family| text.starts_with(family))
    };
    prefix_is(&part.reference, &["D", "ZD", "DZ"])
        && (named(part, &["ZENER"]) || said_of(part).iter().any(says_so))
}

pub(super) fn is_power_inductor(part: &Part) -> bool {
    const WORDS: &[&str] = &["FERRITE", "BEAD"];
    prefix_is(&part.reference, &["L"])
        && !named(part, WORDS)
        && !contains_word(&part.value, WORDS)
        && !is_bead_value(&part.value)
        && !contains_word(
            split_name(&part.symbol).1,
            &["BEAD", "COMMONMODE", "COMMON_MODE"],
        )
}

/// Whether the field of a coil stays inside.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Shield {
    /// Its name says so.
    Named,
    /// Its catalog card says so, in these words.
    OfCard(String),
    /// It has none.
    Open,
    Unknown,
}

/// That can only be known when somebody wrote it down: no footprint of KiCad says it.
pub(super) fn shield_of(part: &Part) -> Shield {
    const NONE: &[&str] = &[
        "UNSHIELD",
        "NON-SHIELD",
        "NON_SHIELD",
        "NON SHIELD",
        "NONSHIELD",
    ];
    let names = [
        split_name(&part.footprint).1,
        &part.value,
        split_name(&part.symbol).1,
    ];
    if names.iter().any(|text| contains_word(text, NONE)) {
        return Shield::Open;
    }
    if names.iter().any(|text| contains_word(text, &["SHIELD"])) {
        return Shield::Named;
    }
    let Some(card) = &part.card else {
        return Shield::Unknown;
    };
    let parameters = card.parameters.iter().map(|own| own.value.as_str());
    let texts: Vec<&str> = parameters
        .chain([card.category.as_str(), &card.description])
        .collect();
    if texts.iter().any(|text| contains_word(text, NONE)) {
        return Shield::Open;
    }
    let found = |words| texts.iter().find(|text| contains_word(text, words));
    // A power inductor that is pressed into its core has no open gap. "Molded" alone
    // is also said of an open coil in plastic.
    match found(&["SHIELD"]).or_else(|| found(&["MOLDING POWER"])) {
        Some(text) => Shield::OfCard(text.to_string()),
        None => Shield::Unknown,
    }
}

/// A crystal, a resonator, or an oscillator.
pub(super) fn is_crystal(part: &Part) -> bool {
    const WORDS: &[&str] = &["CRYSTAL", "RESONATOR", "OSCILLATOR"];
    prefix_is(&part.reference, &["Y"])
        || named(part, WORDS)
        || contains_word(split_name(&part.symbol).1, WORDS)
}

pub(super) fn is_sensitive_part(part: &Part) -> bool {
    prefix_is(&part.reference, &["Y"])
        || named(part, &["CRYSTAL", "RESONATOR", "ADC", "OPAMP", "OP_AMP"])
        || contains_word(&part.footprint, &["RF_"])
}

#[cfg(test)]
mod tests {
    use super::super::model::Pad;
    use super::*;
    use pcbcraft_domain::geometry::Point;

    fn part(reference: &str, footprint: &str, value: &str) -> Part {
        Part {
            reference: reference.into(),
            footprint: footprint.into(),
            value: value.into(),
            symbol: String::new(),
            card: None,
            back: None,
            center: Point::new(0.0, 0.0),
            pads: vec![pad("1", "SDA"), pad("2", "GND")],
        }
    }

    fn pad(number: &str, net: &str) -> Pad {
        Pad {
            number: Some(number.into()),
            net: net.into(),
            at: Point::new(0.0, 0.0),
        }
    }

    #[test]
    fn a_library_name_does_not_make_a_connector() {
        assert!(!is_connector(&part("C1", "usb-parts:C_0402", "100n")));
        assert!(!is_external(&part("J1", "usb-parts:PinHeader_1x04", "")));
        assert!(is_connector(&part("X1", "Connector_JST:JST_PH_2P", "")));
        assert!(is_external(&part("J2", "Connector_USB:USB_C_16P", "")));
    }

    #[test]
    fn a_connector_has_two_pins_with_nets() {
        let mut joint = part("J1", "Connector_Wire:SolderWire_1x01", "");
        joint.pads = vec![pad("1", "VBUS")];
        assert!(!is_connector(&joint));
        // The front and the back pad of one wire joint.
        joint.pads.push(pad("1", "VBUS"));
        assert!(!is_connector(&joint));
        joint.pads.push(pad("2", ""));
        assert!(!is_connector(&joint));
        joint.pads.push(pad("3", "GND"));
        assert!(is_connector(&joint));
    }

    #[test]
    fn a_tvs_in_a_plain_package_is_known_by_its_value() {
        let array = part("U7", "Package_TO_SOT_SMD:SOT-23-6", "USBLC6-2SC6");
        assert!(is_tvs(&array) && is_filter(&array) && !is_connector(&array));
        assert!(is_tvs(&part("D1", "Diode_SMD:D_SMA", "SMAJ24A")));
        assert!(!is_tvs(&part("D2", "Diode_SMD:D_SMA", "SS34")));
        // A transceiver whose order code ends in ESD.
        assert!(!is_tvs(&part("U3", "Package_SO:SOIC-8", "MAX485ESD+")));
    }

    #[test]
    fn the_symbol_says_what_the_value_does_not() {
        let drawn_as = |symbol: &str, mut part: Part| {
            part.symbol = symbol.into();
            part
        };
        let diode = || part("D6", "Diode_SMD:D_SOD-923", "D5V0L1B2S9");
        assert!(!is_tvs(&diode()));
        assert!(is_tvs(&drawn_as("Device:D_TVS", diode())));
        assert!(is_zener(&drawn_as("Device:D_Zener", diode())));
        // The name of a library says nothing.
        assert!(!is_tvs(&drawn_as("tvs-and-more:D_Schottky", diode())));

        let coil = || part("L2", "Inductor_SMD:L_1210", "744232090");
        assert!(is_filter(&drawn_as("Device:FerriteBead", coil())));
        assert!(!is_power_inductor(&drawn_as("Device:FerriteBead", coil())));
        // A coil with a ferrite core.
        assert!(!is_filter(&drawn_as("Device:L_Ferrite", coil())));
        assert!(is_power_inductor(&drawn_as("Device:L_Ferrite", coil())));
    }

    #[test]
    fn a_bead_drawn_as_an_inductor_filters_and_does_not_leak() {
        let bead = part("L3", "Inductor_SMD:L_0603", "600R@100MHz");
        assert!(is_filter(&bead) && !is_power_inductor(&bead));
        let coil = part("L1", "Inductor_SMD:L_1210", "10uH");
        assert!(!is_filter(&coil) && is_power_inductor(&coil));
    }

    #[test]
    fn a_jumper_in_the_place_of_a_bead_is_no_filter() {
        for value in ["0R", "0", "0.1R"] {
            assert!(!is_filter(&part("FB1", "Inductor_SMD:L_0603", value)));
        }
        for value in ["", "600R", "BLM18PG121SN1"] {
            assert!(is_filter(&part("FB1", "Inductor_SMD:L_0603", value)));
        }
        assert!(is_filter(&part("D1", "Diode_SMD:D_TVS", "0")));
    }

    #[test]
    fn the_number_of_a_coil_counts_in_henries() {
        for (reference, value, ohms) in [
            ("L1", "10u", None),
            ("L1", "51u", None),
            ("L1", "100n", None),
            ("FB1", "2.2uH", None),
            ("L1", "0", Some(0.0)),
            ("L1", "0R", Some(0.0)),
            ("FB1", "0R22", Some(0.22)),
            ("FB1", "10mΩ", Some(0.01)),
            ("FB1", "10 mOhm", Some(0.01)),
            ("FB1", "600R/2A", Some(600.0)),
            ("R1", "0.1", Some(0.1)),
            ("R1", "10m", Some(0.01)),
        ] {
            let own = ohms_of(reference, value);
            let is_it = match (own, ohms) {
                (Some(own), Some(ohms)) => (own - ohms).abs() < 1e-9,
                (own, ohms) => own == ohms,
            };
            assert!(is_it, "{reference} {value}: {own:?}");
        }
        // So a coil with such a value is no wire.
        for value in ["10u", "100n"] {
            assert!(!is_jumper(&part("L1", "Inductor_SMD:L_0603", value)));
        }
    }

    #[test]
    fn a_shield_is_only_one_when_the_name_does_not_deny_it() {
        let coil = |footprint: &str| part("L1", footprint, "10uH");
        for (footprint, own) in [
            ("Coils:L_7x7_Shielded", Shield::Named),
            ("Coils:L_7x7_Unshielded", Shield::Open),
            ("Coils:L_7x7", Shield::Unknown),
            ("shielded:L_7x7", Shield::Unknown),
        ] {
            assert_eq!(shield_of(&coil(footprint)), own, "{footprint}");
            // It switches all the same.
            assert!(is_power_inductor(&coil(footprint)));
        }
    }
}

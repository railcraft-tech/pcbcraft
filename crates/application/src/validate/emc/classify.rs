//! Part roles guessed from the reference prefix and the footprint name.

use super::model::Part;
use super::nets::Link;

pub(super) fn prefix_is(reference: &str, prefixes: &[&str]) -> bool {
    let prefix = ref_prefix(reference);
    prefixes.iter().any(|item| prefix == *item)
}

fn ref_prefix(reference: &str) -> String {
    reference
        .chars()
        .take_while(|ch| ch.is_ascii_alphabetic())
        .collect::<String>()
        .to_ascii_uppercase()
}

/// Library and footprint name. Only the name tells what a part is: a project
/// library can be called anything, `usb-parts` for one.
fn split_footprint(part: &Part) -> (&str, &str) {
    part.footprint
        .split_once(':')
        .unwrap_or(("", part.footprint.as_str()))
}

fn named(part: &Part, needles: &[&str]) -> bool {
    contains_word(split_footprint(part).1, needles)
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
    if is_tvs(part) || part.pins().count() < CONNECTOR_PINS {
        return false;
    }
    let library = split_footprint(part).0.to_ascii_uppercase();
    prefix_is(&part.reference, &["J"])
        || library.starts_with("CONNECTOR")
        || named(
            part,
            &[
                "CONNECTOR",
                "PINHEADER",
                "PIN_HEADER",
                "USB",
                "HDMI",
                "RJ45",
            ],
        )
}

pub(super) fn is_external(part: &Part) -> bool {
    named(part, &["USB", "ETH", "HDMI", "RJ45", "TYPE-C", "TYPE_C"])
}

/// What the pairs of a connector carry. One of type C can come without the word
/// USB in its name.
pub(super) fn link_of_connector(part: &Part) -> Option<Link> {
    if !is_connector(part) {
        return None;
    }
    let is_type_c = || named(part, &["TYPE-C", "TYPE_C"]).then_some(Link::Usb);
    Link::named(split_footprint(part).1).or_else(is_type_c)
}

pub(super) fn is_filter(part: &Part) -> bool {
    const WORDS: &[&str] = &["FERRITE", "BEAD", "CHOKE", "COMMONMODE", "COMMON_MODE"];
    prefix_is(&part.reference, &["FB"])
        || is_tvs(part)
        || named(part, WORDS)
        || contains_word(&part.value, WORDS)
        || is_bead_value(&part.value)
}

/// `600R@100MHz`: beads are rated by impedance at a frequency.
fn is_bead_value(value: &str) -> bool {
    let value = value.to_ascii_uppercase().replace(' ', "");
    value.contains("@100M")
}

/// A TVS usually sits in a plain `SOT-23-6` or `D_SMA`, so its value counts too.
pub(super) fn is_tvs(part: &Part) -> bool {
    const WORDS: &[&str] = &["TVS", "ESD", "USBLC", "RCLAMP", "PRTR", "SRV05", "SP050"];
    const FAMILIES: &[&str] = &[
        "ESD", "PESD", "SRV05", "SP05", "TPD", "SMAJ", "SMBJ", "SMCJ", "SMF", "P4SM", "P6SM",
        "NUP", "CDSOT", "IP42",
    ];
    let value = part.value.to_ascii_uppercase();
    named(part, WORDS)
        || contains_word(&value, &["TVS", "USBLC", "RCLAMP", "PRTR"])
        || (prefix_is(&part.reference, &["D", "U", "TVS", "ESD"])
            && FAMILIES.iter().any(|family| value.starts_with(family)))
}

/// A capacitor of a kind that is no ceramic says so in its footprint: `CP_` in
/// the libraries of KiCad, `CAP-SMD_BD` and `CASE-` in those of EasyEDA.
pub(super) fn is_ceramic(part: &Part) -> bool {
    let name = split_footprint(part).1.to_ascii_uppercase();
    prefix_is(&part.reference, &["C"])
        && !["CP_", "CAP-SMD_BD", "CASE-"]
            .iter()
            .any(|start| name.starts_with(start))
        && !contains_word(&name, &["ELEC", "TANTAL", "POLAR"])
}

pub(super) fn is_power_inductor(part: &Part) -> bool {
    const WORDS: &[&str] = &["FERRITE", "BEAD", "SHIELD"];
    prefix_is(&part.reference, &["L"])
        && !named(part, WORDS)
        && !contains_word(&part.value, WORDS)
        && !is_bead_value(&part.value)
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
    fn a_bead_drawn_as_an_inductor_filters_and_does_not_leak() {
        let bead = part("L3", "Inductor_SMD:L_0603", "600R@100MHz");
        assert!(is_filter(&bead) && !is_power_inductor(&bead));
        let coil = part("L1", "Inductor_SMD:L_1210", "10uH");
        assert!(!is_filter(&coil) && is_power_inductor(&coil));
    }
}

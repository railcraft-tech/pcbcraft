//! Part roles guessed from the reference prefix and the footprint name.

use super::model::Part;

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

fn contains_word(text: &str, needles: &[&str]) -> bool {
    let upper = text.to_ascii_uppercase();
    needles
        .iter()
        .any(|needle| upper.contains(&needle.to_ascii_uppercase()))
}

pub(super) fn is_connector(part: &Part) -> bool {
    prefix_is(&part.reference, &["J"])
        || contains_word(
            &part.footprint,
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
    contains_word(
        &part.footprint,
        &["USB", "ETH", "HDMI", "RJ45", "TYPE-C", "TYPE_C"],
    )
}

pub(super) fn is_filter(part: &Part) -> bool {
    prefix_is(&part.reference, &["FB"])
        || is_tvs(part)
        || contains_word(
            &part.footprint,
            &["FERRITE", "BEAD", "CHOKE", "COMMONMODE", "COMMON_MODE"],
        )
}

pub(super) fn is_tvs(part: &Part) -> bool {
    contains_word(
        &part.footprint,
        &["TVS", "ESD", "USBLC", "RCLAMP", "PRTR", "SRV05", "SP050"],
    )
}

pub(super) fn is_power_inductor(part: &Part) -> bool {
    prefix_is(&part.reference, &["L"])
        && !contains_word(&part.footprint, &["FERRITE", "BEAD", "SHIELD"])
}

pub(super) fn is_sensitive_part(part: &Part) -> bool {
    prefix_is(&part.reference, &["Y"])
        || contains_word(
            &part.footprint,
            &["CRYSTAL", "RESONATOR", "ADC", "OPAMP", "OP_AMP", "RF_"],
        )
}

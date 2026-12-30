//! Net-name heuristics. Names are split into tokens and matched token by
//! token, so `AVDD` is a rail and `5V_EN` is not.

/// Tokens that turn a rail-looking name into a control or sense signal.
const QUALIFIERS: &[&str] = &[
    "EN", "ENABLE", "SHDN", "PG", "PGOOD", "POK", "PWRGD", "DET", "DETECT", "SENSE", "SNS", "FB",
    "MON", "CTRL", "CTL", "ADC", "FLT", "FAULT", "ALERT", "OK", "SEL",
];

/// The net's own name, without the sheets it lies on: `/3V3 buck/BOOT` is
/// `BOOT`, not a 3.3 V rail.
pub fn leaf(net: &str) -> &str {
    net.rsplit('/')
        .find(|part| !part.trim().is_empty())
        .unwrap_or(net)
}

/// Uppercase tokens split on anything but letters, digits and dots, so
/// `+3.3V` keeps its decimal point.
fn rail_tokens(net: &str) -> Vec<String> {
    leaf(net)
        .split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '.'))
        .map(|part| part.trim_matches('.').to_ascii_uppercase())
        .filter(|part| !part.is_empty())
        .collect()
}

/// Uppercase tokens split on anything but letters and digits.
fn word_tokens(net: &str) -> Vec<String> {
    leaf(net)
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .map(|part| part.to_ascii_uppercase())
        .collect()
}

pub fn is_ground(net: &str) -> bool {
    rail_tokens(net).iter().any(|token| is_ground_token(token))
}

fn is_ground_token(token: &str) -> bool {
    if token.contains("GND") || token == "GROUND" || token == "0V" || token == "EARTH" {
        return true;
    }
    let bare = strip_domain(token);
    match bare.strip_prefix("VSS") {
        Some(rest) => {
            matches!(rest, "" | "A" | "D" | "IO" | "Q")
                || rest.chars().all(|ch| ch.is_ascii_digit())
        }
        None => false,
    }
}

pub fn is_power(net: &str) -> bool {
    if is_ground(net) {
        return false;
    }
    let tokens = rail_tokens(net);
    if tokens.iter().any(|token| is_qualifier(token)) {
        return false;
    }
    leaf(net).trim_start().starts_with('+') || tokens.iter().any(|token| is_rail_token(token))
}

/// The volts that the name of a rail says: 3.3 of `+3V3`, 5 of `/USB_5V`, and -12
/// of `-12V`. None for `VCC`, and for a net that is no rail.
pub fn rail_volts(net: &str) -> Option<f64> {
    if !is_power(net) {
        return None;
    }
    let is_negative = leaf(net).trim_start().starts_with('-');
    rail_tokens(net).into_iter().find_map(|token| {
        let bare = token.strip_prefix("PP");
        let bare = bare.or(token.strip_prefix(['V', 'P', 'N']));
        let (volts, _) = voltage(bare.unwrap_or(&token))?;
        let is_negative = is_negative || token.starts_with('N');
        Some(if is_negative { -volts } else { volts })
    })
}

fn is_qualifier(token: &str) -> bool {
    let word = token.trim_end_matches(|ch: char| ch.is_ascii_digit());
    QUALIFIERS.contains(&word)
}

/// `AVDD` → `VDD`, `DVCC` → `VCC`, `PVIN` → `VIN`.
fn strip_domain(token: &str) -> &str {
    match token.as_bytes() {
        [b'A' | b'D' | b'P', b'V', ..] => &token[1..],
        _ => token,
    }
}

fn is_rail_token(token: &str) -> bool {
    if is_voltage(token) {
        return true;
    }
    if let Some(rest) = token.strip_prefix("PP") {
        if rest.starts_with(|ch: char| ch.is_ascii_digit()) && is_voltage_prefix(rest) {
            return true;
        }
    }
    // `V5V`, and `P3V3` as opposed to `N12V`.
    let bare = token.strip_prefix(['V', 'P', 'N']);
    if bare.is_some_and(is_voltage) {
        return true;
    }
    let bare = strip_domain(token);
    if ["VCC", "VDD", "VEE"]
        .iter()
        .any(|word| bare.starts_with(word))
    {
        return true;
    }
    ["VIN", "VBUS", "VBAT", "VSYS", "VMOT"].iter().any(|word| {
        bare.strip_prefix(word)
            .is_some_and(|rest| rest == "T" || rest.chars().all(|ch| ch.is_ascii_digit()))
    })
}

/// `3V3`, `5V`, `12V`, `1V8`, `5V0`, `3.3V`, `1.8V`, `12VDC`, `3V3A`; never `0V`.
fn is_voltage(token: &str) -> bool {
    let Some((_, rest)) = voltage(token) else {
        return false;
    };
    rest.len() <= 3 && rest.chars().all(|ch| ch.is_ascii_alphabetic())
}

/// A voltage followed by anything, as in `PP3V3` + `_S0` written without a separator.
fn is_voltage_prefix(token: &str) -> bool {
    voltage(token).is_some()
}

/// The volts at the start of a token, and what follows them.
fn voltage(token: &str) -> Option<(f64, &str)> {
    let digits = token.len()
        - token
            .trim_start_matches(|ch: char| ch.is_ascii_digit())
            .len();
    if digits == 0 {
        return None;
    }
    let mut rest = &token[digits..];
    let mut value: f64 = token[..digits].parse().ok()?;
    if let Some(fraction) = rest.strip_prefix('.') {
        let count = fraction.len()
            - fraction
                .trim_start_matches(|ch: char| ch.is_ascii_digit())
                .len();
        if count == 0 || !fraction[count..].starts_with('V') {
            return None;
        }
        value += format!("0.{}", &fraction[..count]).parse::<f64>().ok()?;
        rest = &fraction[count + 1..];
    } else {
        rest = rest.strip_prefix('V')?;
        let count = rest.len()
            - rest
                .trim_start_matches(|ch: char| ch.is_ascii_digit())
                .len();
        if count > 0 {
            value += format!("0.{}", &rest[..count]).parse::<f64>().ok()?;
        }
        rest = &rest[count..];
    }
    (value > 0.0).then_some((value, rest))
}

/// A token from `tokens`, alone or followed by a digit (`CLK`, `CLK2`).
pub fn net_has_token(net: &str, tokens: &[String]) -> bool {
    let parts = word_tokens(net);
    tokens.iter().any(|token| {
        let token = token.to_ascii_uppercase();
        parts.iter().any(|part| matches_token(part, &token))
    })
}

fn matches_token(part: &str, token: &str) -> bool {
    part == token
        || (part.starts_with(token)
            && part.len() > token.len()
            && part.as_bytes()[token.len()].is_ascii_digit())
}

/// Like [`net_has_token`] for converter switch nodes. `SW1`, `SW2` are push
/// buttons by reference designator, so `SW` matches only as a whole token;
/// nets that name a button never match.
pub fn is_switch_node(net: &str, tokens: &[String]) -> bool {
    let parts = word_tokens(net);
    // `VBAT_SW` is a rail behind a switch.
    if is_power(net) {
        return false;
    }
    let button = parts.iter().any(|part| {
        ["BTN", "BUTTON", "KEY", "PB", "PUSH", "ENC", "ENCODER"]
            .iter()
            .any(|word| matches_token(part, word))
    });
    if button {
        return false;
    }
    tokens.iter().any(|token| {
        let token = token.to_ascii_uppercase();
        parts.iter().any(|part| {
            if token == "SW" {
                part == "SW"
            } else {
                matches_token(part, &token)
            }
        })
    })
}

pub fn is_sensitive_net(net: &str) -> bool {
    let name = leaf(net).to_ascii_uppercase();
    name.contains("ADC") || name.contains("SENSE") || name.contains("AIN") || name.contains("ISEN")
}

pub fn is_outer(layer: &str) -> bool {
    layer == "F.Cu" || layer == "B.Cu"
}

/// Tokens that make a bare `+`/`-` suffix a differential pair rather than a
/// battery or speaker terminal.
const DIFF_TOKENS: &[&str] = &[
    "D", "DP", "DM", "DIFF", "LVDS", "CAN", "RS485", "RS422", "MIC", "USB", "ETH", "TX", "RX",
    "TD", "RD", "TXD", "RXD", "HDMI", "MIPI", "PCIE", "SATA", "CLK", "DATA",
];

/// `SBU` is the side band of USB-C.
const SLOW_PAIRS: &[&str] = &["CAN", "CANH", "RS485", "RS422", "MIC", "AUDIO", "SBU"];

/// What a fast pair carries.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Link {
    Usb,
    SuperSpeed,
    Pcie,
    Hdmi,
    Ethernet,
}

impl Link {
    /// What a word such as the name of a net or of a footprint says.
    pub fn named(text: &str) -> Option<Self> {
        let text = text.to_ascii_uppercase();
        let has = |word: &str| text.contains(word);
        let usb = has("USB");
        if has("PCIE") {
            Some(Self::Pcie)
        } else if has("HDMI") {
            Some(Self::Hdmi)
        } else if usb && (has("SS") || has("TX") || has("RX")) {
            Some(Self::SuperSpeed)
        } else if usb {
            Some(Self::Usb)
        } else if has("ETH") || has("RJ45") {
            Some(Self::Ethernet)
        } else {
            None
        }
    }

    /// By the net's own name, else by the sheet it is on: `/USB/D+` is USB,
    /// `/USB bridge/CAN_P` is not.
    pub fn of_net(net: &str) -> Option<Self> {
        if is_slow_pair(net) {
            return None;
        }
        Self::named(leaf(net)).or_else(|| Self::named(net))
    }
}

/// Whether a net is called after a bus or a signal for which no connector and no
/// sheet makes a fast pair.
pub fn is_slow_pair(net: &str) -> bool {
    let words = word_tokens(net);
    let is_slow = |word: &String| SLOW_PAIRS.iter().any(|slow| matches_token(word, slow));
    let is_fast = |word: &String| {
        Link::named(word).is_some() || matches!(word.as_str(), "D" | "DP" | "DM" | "DN")
    };
    if Link::named(leaf(net)).is_none() {
        return words.iter().any(is_slow);
    }
    // `MIC_USB_DP` and `USB_AUDIO_DP` are USB, and `USB_MIC_P` is a microphone.
    let last = words
        .iter()
        .rev()
        .find(|word| is_slow(word) || is_fast(word));
    last.is_some_and(is_slow)
}

/// Whether the two nets are the halves of one differential pair, which are
/// coupled on purpose.
pub fn are_pair(left: &str, right: &str) -> bool {
    let names =
        |one: &str, other: &str| pair_names(one).is_some_and(|(_, _, partner)| partner == other);
    names(left, right) || names(right, left)
}

/// `(group, is_positive, partner)` for a differential-pair net name. The
/// partner of `USB_DP` can be `USB_DM` or `USB_DN`; of these two it names the
/// first, so whoever looks for pairs starts from the negative one.
pub fn pair_names(name: &str) -> Option<(String, bool, String)> {
    const PAIRS: &[(&str, &str)] = &[("_P", "_N"), ("_DP", "_DM"), ("_DP", "_DN"), ("_D+", "_D-")];
    for (positive, negative) in PAIRS {
        if let Some(prefix) = name.strip_suffix(positive) {
            return Some((prefix.to_string(), true, format!("{prefix}{negative}")));
        }
        if let Some(prefix) = name.strip_suffix(negative) {
            return Some((prefix.to_string(), false, format!("{prefix}{positive}")));
        }
    }
    let (prefix, positive) = match (name.strip_suffix('+'), name.strip_suffix('-')) {
        (Some(prefix), _) => (prefix, true),
        (_, Some(prefix)) => (prefix, false),
        _ => return None,
    };
    let differential = word_tokens(prefix)
        .iter()
        .any(|part| DIFF_TOKENS.iter().any(|token| matches_token(part, token)));
    if !differential {
        return None;
    }
    let partner = if positive { "-" } else { "+" };
    Some((prefix.to_string(), positive, format!("{prefix}{partner}")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tokens(values: &[&str]) -> Vec<String> {
        values.iter().map(|value| (*value).to_string()).collect()
    }

    #[test]
    fn ground_names_are_recognised_by_token() {
        for name in [
            "GND",
            "/GND",
            "AGND",
            "PGND",
            "DGND",
            "GNDA",
            "GND_1",
            "VSS",
            "AVSS",
            "VSSA",
            "VSS_1",
            "DVSS",
            "0V",
            "/sheet/GND",
        ] {
            assert!(is_ground(name), "{name} should be ground");
        }
        for name in ["VSSEL", "SPI_MOSI", "+3V3", "10V", "VSENSE"] {
            assert!(!is_ground(name), "{name} should not be ground");
        }
    }

    #[test]
    fn power_rails_are_recognised_by_token() {
        for name in [
            "+3V3", "+5V", "+12V", "-12V", "VCC", "VDD", "AVDD", "AVCC", "DVDD", "VDDA", "VDDIO",
            "VCC_3V3", "VIN", "PVIN", "VBUS", "USB_VBUS", "VBAT", "VEE", "12V", "24V", "2V5",
            "1V8", "1.8V", "3.3V", "+2.5V", "5V0", "VDD_1V2", "PP3V3_S0", "V3V3",
        ] {
            assert!(is_power(name), "{name} should be a rail");
        }
    }

    #[test]
    fn control_and_signal_nets_are_not_rails() {
        for name in [
            "5V_EN",
            "EN_5V0",
            "3V3_PG",
            "VBUS_DET",
            "VIN_SENSE",
            "VDD_EN",
            "SPI_MOSI",
            "SW1",
            "GND",
            "AVSS",
            "LED1",
            "VINX_DATA",
            "Net-(U1-Pad3)",
            "0V",
        ] {
            assert!(!is_power(name), "{name} should not be a rail");
        }
    }

    #[test]
    fn net_tokens_match_alone_or_with_a_number() {
        let clock = tokens(&["CLK", "XTAL"]);
        assert!(net_has_token("SPI_CLK", &clock));
        assert!(net_has_token("CLK2", &clock));
        assert!(net_has_token("/mcu/XTAL_IN", &clock));
        assert!(!net_has_token("CLKA", &clock));
        assert!(!net_has_token("BLACK", &clock));
    }

    #[test]
    fn the_name_of_a_rail_says_its_volts() {
        for (net, volts) in [
            ("+3V3", Some(3.3)),
            ("/power/1V25_CORE", Some(1.25)),
            ("+3.3VA", Some(3.3)),
            ("PP5V_S0", Some(5.0)),
            ("V12V", Some(12.0)),
            ("-12V", Some(-12.0)),
            ("N12V_MGMT", Some(-12.0)),
            ("P0V85", Some(0.85)),
            ("VCC", None),
            ("5V_EN", None),
            ("GND", None),
        ] {
            assert_eq!(rail_volts(net), volts, "{net}");
        }
    }

    #[test]
    fn a_push_button_net_is_not_a_switch_node() {
        let nodes = tokens(&["SW", "PH", "LX"]);
        for name in ["SW", "BUCK_SW", "SW_NODE", "LX", "LX1", "PH"] {
            assert!(
                is_switch_node(name, &nodes),
                "{name} should be a switch node"
            );
        }
        for name in [
            "SW1",
            "SW2",
            "Net-(SW1-Pad1)",
            "BTN_SW",
            "KEY1",
            "BUTTON_LX",
            "SWDIO",
        ] {
            assert!(
                !is_switch_node(name, &nodes),
                "{name} should not be a switch node"
            );
        }
    }

    #[test]
    fn the_negative_half_of_usb_ends_in_m_or_n() {
        for negative in ["/USB_DM", "/USB_DN"] {
            let own = pair_names(negative);
            assert_eq!(own, Some(("/USB".into(), false, "/USB_DP".into())));
            assert!(are_pair("/USB_DP", negative) && are_pair(negative, "/USB_DP"));
        }
        assert!(!are_pair("/USB_DM", "/USB_DN"));
    }

    #[test]
    fn a_fast_pair_is_known_by_its_name_and_then_by_its_sheet() {
        for (net, link) in [
            ("/USB/D+", Some(Link::Usb)),
            ("/CM5/USB3-0-RX_P", Some(Link::SuperSpeed)),
            ("/CM5/HDMI1_D2_N", Some(Link::Hdmi)),
            ("/CM5/ETH_PI.TRD0_P", Some(Link::Ethernet)),
            ("/USB bridge/CAN_P", None),
            ("/USB bridge/RS485_P", None),
            ("/USB/USBC1_SBU_P", None),
            ("/USB_MIC_P", None),
            ("/MIC_USB_DP", Some(Link::Usb)),
            ("/USB_AUDIO_D+", Some(Link::Usb)),
            ("/CAN_USB_N", Some(Link::Usb)),
            ("LVDS_TX0+", None),
        ] {
            assert_eq!(Link::of_net(net), link, "{net}");
        }
    }

    #[test]
    fn plus_and_minus_pair_only_with_a_differential_token() {
        assert_eq!(
            pair_names("USB_D+"),
            Some(("USB".into(), true, "USB_D-".into()))
        );
        assert_eq!(
            pair_names("NET_N"),
            Some(("NET".into(), false, "NET_P".into()))
        );
        assert_eq!(
            pair_names("MIC+"),
            Some(("MIC".into(), true, "MIC-".into()))
        );
        assert_eq!(
            pair_names("LVDS_TX0-"),
            Some(("LVDS_TX0".into(), false, "LVDS_TX0+".into()))
        );
        for name in ["BAT+", "BAT-", "VOUT+", "SPK-", "+5V"] {
            assert_eq!(pair_names(name), None, "{name}");
        }
    }
}

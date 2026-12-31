//! Net-name heuristics. Names are split into tokens and matched token by
//! token, so `AVDD` is a rail and `5V_EN` is not.

/// Tokens that turn a rail-looking name into a control or sense signal.
const QUALIFIERS: &[&str] = &[
    "EN", "ENABLE", "SHDN", "PG", "PGOOD", "POK", "PWRGD", "DET", "DETECT", "SENSE", "SNS", "FB",
    "MON", "CTRL", "CTL", "ADC", "FLT", "FAULT", "ALERT", "OK", "SEL", "GOOD", "BAD", "VALID",
];

/// Pins that are never a supply, although a voltage stands beside them, as in
/// `SDA_1V8` and `12V_BOOT`. `VDD_PWM` and `+5V_MODE` are supplies all the same.
const PINS: &[&str] = &[
    "BOOT", "BST", "PHASE", "PH", "LX", "VLX", "VSW", "MODE", "ISET", "ILIM", "COMP", "GATE",
    "PEN", "FLG", "FLAG", "TACH", "PWM", "SDA", "SCL", "MOSI", "MISO", "RST", "RESET", "IRQ",
];

/// Lines whose level is the voltage behind them: `UART_TX_3V3`. Before them it is
/// the supply of what they name: `3V3_TX`.
const LINES: &[&str] = &[
    "CLK", "CLOCK", "SCK", "TCK", "TMS", "TDI", "TDO", "SWDIO", "TX", "RX", "TXD", "RXD", "RTS",
    "CTS", "CS", "NCS", "SS", "INT", "ID", "DIS", "DATA", "ADDR", "CMD", "GPIO", "SYNC", "HSYNC",
    "VSYNC", "WAKE", "STAT", "STATUS", "BUSY", "READY", "RDY", "REQ", "ACK", "TRIG", "BTN", "KEY",
    "DP", "DM", "DN",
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
    leaf(net).trim_start().starts_with('+')
        || tokens.iter().any(|token| is_rail_word(token))
        || volts_place(&tokens).is_some_and(|place| !tokens[..place].iter().any(|own| is_line(own)))
}

/// Whether a name has the voltage of a supply in it. That of `CONN_RX_3V3` may as
/// well be the level of a line, so [`is_power`] says no, and the pins at the net
/// know better.
pub fn has_volts(net: &str) -> bool {
    let tokens = rail_tokens(net);
    !is_ground(net) && !tokens.iter().any(|own| is_qualifier(own)) && volts_place(&tokens).is_some()
}

/// Which token is the voltage of a supply. None when another one is a pin that
/// is no supply.
fn volts_place(tokens: &[String]) -> Option<usize> {
    let is_pin = |token: &String| has_word(token, |word| PINS.contains(&word));
    match tokens.iter().any(is_pin) {
        true => None,
        false => tokens.iter().position(|token| is_volts_token(token)),
    }
}

fn is_line(token: &str) -> bool {
    has_word(token, |word| LINES.contains(&word) || word.ends_with("CLK"))
}

/// Whether one of the words of a token is wanted, without its number. A dot
/// stands between a bus and its line: `SPI1.SCK`.
fn has_word(token: &str, is_wanted: impl Fn(&str) -> bool) -> bool {
    let mut words = token.split('.');
    words.any(|word| is_wanted(without_number(word)))
}

fn without_number(word: &str) -> &str {
    word.trim_end_matches(|ch: char| ch.is_ascii_digit())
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
    QUALIFIERS.contains(&without_number(token))
}

/// `AVDD` → `VDD`, `DVCC` → `VCC`, `PVIN` → `VIN`.
fn strip_domain(token: &str) -> &str {
    match token.as_bytes() {
        [b'A' | b'D' | b'P', b'V', ..] => &token[1..],
        _ => token,
    }
}

/// `3V3`, and `PP3V3`, `V5V`, `P3V3`, `N12V`.
fn is_volts_token(token: &str) -> bool {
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
    bare.is_some_and(is_voltage)
}

/// `VCC`, `AVDD`, `VBUS`: a supply without its voltage.
fn is_rail_word(token: &str) -> bool {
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

/// Words that make a request, a choice, or a direction out of a clock.
const NO_CLOCK: &[&str] = &["REQ", "EN", "ENABLE", "OE", "SEL", "DIR", "DET"];

/// Whether a net is called like a clock: with one of these tokens, or named by
/// them as it is. Of `CLK` and `CLOCK` a word may as well only begin or end with
/// them (`SPICLK`, `CLKOUT`), and it may end with `SCK`. `CLKREQ` and a supply such as
/// `3V3_CLK` are none.
pub fn is_clock_name(net: &str, tokens: &[String]) -> bool {
    if is_named(net, tokens) {
        return true;
    }
    if is_ground(net) || is_power(net) {
        return false;
    }
    let words = word_tokens(net);
    if words
        .iter()
        .any(|word| NO_CLOCK.contains(&without_number(word)))
    {
        return false;
    }
    let tokens: Vec<String> = tokens.iter().map(|own| own.to_ascii_uppercase()).collect();
    words.iter().any(|word| {
        tokens.iter().any(|token| {
            matches_token(word, token) || is_clock_word(without_number(word), token.as_str())
        })
    })
}

/// A word that has the token of a clock in it, without its number.
fn is_clock_word(word: &str, token: &str) -> bool {
    match token {
        "CLK" | "CLOCK" => {
            let parts = word.split_once(token);
            parts.is_some_and(|(front, behind)| {
                (front.is_empty() || behind.is_empty()) && !NO_CLOCK.contains(&behind)
            })
        }
        "SCK" => word.ends_with(token),
        "XTAL" | "OSC" => {
            let behind = word.strip_prefix(token);
            behind.is_some_and(|own| matches!(own, "I" | "O" | "IN" | "OUT" | "P" | "N"))
                || word == "EXTAL" && token == "XTAL"
        }
        _ => false,
    }
}

/// Whether a list of words names just this net, with its sheet or without.
fn is_named(net: &str, names: &[String]) -> bool {
    let is_own = |name: &String| {
        [net, leaf(net)]
            .iter()
            .any(|own| name.eq_ignore_ascii_case(own))
    };
    names.iter().any(is_own)
}

/// Like [`net_has_token`] for converter switch nodes. `SW1`, `SW2` are push
/// buttons by reference designator, so `SW` matches only as a whole token;
/// nets that name a button never match. A net named as it is always does, also
/// when it looks like a supply: `3V3_SW`.
pub fn is_switch_node(net: &str, tokens: &[String]) -> bool {
    if is_named(net, tokens) {
        return true;
    }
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

/// A line on which a small voltage is measured.
pub fn is_sensitive_net(net: &str) -> bool {
    let name = leaf(net).to_ascii_uppercase();
    // `AIN3` is an input of a converter, and `SPI_MAIN` is none.
    let is_input = |word: &String| {
        let number = word.strip_prefix("AIN");
        number.is_some_and(|rest| {
            rest.chars()
                .all(|own| own.is_ascii_digit() || "PN".contains(own))
        })
    };
    ["ADC", "SENSE", "ISEN"]
        .iter()
        .any(|own| name.contains(own))
        || word_tokens(net).iter().any(is_input)
}

pub fn is_outer(layer: &str) -> bool {
    layer == "F.Cu" || layer == "B.Cu"
}

/// Tokens that make a bare `+`/`-` suffix a differential pair rather than a
/// battery or speaker terminal.
const DIFF_TOKENS: &[&str] = &[
    "D", "DP", "DM", "DIFF", "LVDS", "CAN", "RS485", "RS422", "MIC", "USB", "ETH", "TX", "RX",
    "TD", "RD", "TXD", "RXD", "HDMI", "MIPI", "PCIE", "SATA", "CLK", "DATA", "MDI", "TRD", "DQS",
    "LANE",
];

/// `SBU` is the side band of USB-C.
const SLOW_PAIRS: &[&str] = &[
    "CAN", "CANH", "CANL", "RS485", "RS422", "MIC", "AUDIO", "SBU",
];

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
/// first, so whoever looks for pairs starts from the negative one. Whether there
/// is a net with the name of the partner is for the caller to see.
pub fn pair_names(name: &str) -> Option<(String, bool, String)> {
    const PAIRS: &[(&str, &str)] = &[("_P", "_N"), ("_DP", "_DM"), ("_DP", "_DN"), ("_D+", "_D-")];
    /// Endings that make a pair only behind a word such as `USB`, `TX`, or `CLK`.
    const GLUED: &[(&str, &str)] = &[
        ("+", "-"),
        ("P", "N"),
        ("DP", "DM"),
        ("DP", "DN"),
        ("_P", "_N"),
        ("_DP", "_DM"),
        ("_DP", "_DN"),
    ];
    if let Some((front, is_positive, other)) = ending(name, PAIRS).next() {
        return Some((front.into(), is_positive, format!("{front}{other}")));
    }
    // KiCad calls a net after a pin, `Net-(J1-D+)`, and a number may stand last,
    // as in `LANE_P0`.
    let core = without_number(name.strip_suffix(')').unwrap_or(name));
    let tail = &name[core.len()..];
    let whole = |(front, is_positive, other): (&str, bool, &str)| {
        let own = format!("{front}{tail}");
        Some((own, is_positive, format!("{front}{other}{tail}")))
    };
    // `DP` and `DM` alone are the pair of USB.
    let is_own_word = |front: &str, other: &str| {
        other.starts_with('D') && !front.ends_with(|ch: char| ch.is_ascii_alphanumeric())
    };
    let mut glued = ending(core, GLUED);
    if let Some(own) =
        glued.find(|(front, _, other)| is_differential(front) || is_own_word(front, other))
    {
        return whole(own);
    }
    // `CANH`, `CAN1_L`, `RS485_A`: the halves of a bus.
    for (bus, halves) in [
        (&["CAN"][..], [("H", "L"), ("_H", "_L")]),
        (&["RS485", "RS422"][..], [("A", "B"), ("_A", "_B")]),
    ] {
        let is_bus = |front: &str| {
            let words = word_tokens(front);
            words
                .iter()
                .any(|word| bus.iter().any(|own| matches_token(word, own)))
        };
        if let Some(own) = ending(core, &halves).find(|(front, ..)| is_bus(front)) {
            return whole(own);
        }
    }
    None
}

/// What stands before one of these endings, whether it is the first of its two,
/// and the other one.
fn ending<'n>(
    name: &'n str,
    pairs: &'n [(&'static str, &'static str)],
) -> impl Iterator<Item = (&'n str, bool, &'static str)> {
    pairs.iter().flat_map(move |(positive, negative)| {
        let first = name
            .strip_suffix(positive)
            .map(|own| (own, true, *negative));
        let second = name
            .strip_suffix(negative)
            .map(|own| (own, false, *positive));
        first.into_iter().chain(second)
    })
}

/// Whether a name that lost its ending is that of a pair: `USB`, `ETH_TX`, `SSTX`,
/// `SPICLK`. Not the `BAT` of `BAT+`.
fn is_differential(front: &str) -> bool {
    let words = word_tokens(front);
    let is_one = |word: &String| DIFF_TOKENS.iter().any(|token| matches_token(word, token));
    let is_last = |word: &String| {
        let bare = without_number(word);
        ["TX", "RX", "CLK"].iter().any(|own| bare.ends_with(own))
    };
    words.iter().any(is_one) || words.last().is_some_and(is_last)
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
            "~{VDDIN_PWR_BAD}",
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
    fn a_line_with_a_voltage_in_its_name_is_no_supply() {
        for name in [
            "/SoM_IO/I2C0_SDA_1V8",
            "SPI_CLK_3V3",
            "SPI1.SCK_3V3",
            "UART3_DEBUG_TX_1V8",
            "VSYNC_CAM1_3V3",
            "~{USBC2_INT}_1V8",
            "/DCDC/12V_BOOT",
            "5V_{AON}_PHASE",
            "12V_MODE1",
            "CSIA_5V_ISET",
            "USBC1_5V_PEN",
            "FAN_PWM_5V",
        ] {
            assert!(!is_power(name), "{name} should be a line");
        }
        // What stands behind the voltage is what it feeds.
        for name in [
            "P3V3_CLK",
            "3V3_TX",
            "0V85_INT",
            "3V3_SW",
            "12V_OUT",
            "12V_VDRV",
            "VCC_INT",
            "VDD_CLK",
            "VDDA_PWM",
            "+3V3_SDA",
            "I2C_CONN1_3V3",
            "Net-(IC30-1V8)",
        ] {
            assert!(is_power(name), "{name} should be a supply");
        }
    }

    #[test]
    fn a_voltage_behind_the_name_of_a_line_is_left_to_the_pins() {
        assert!(has_volts("CONN_RX_3V3") && !is_power("CONN_RX_3V3"));
        for name in ["I2C0_SDA_1V8", "5V_EN", "SPI_CLK", "0V", "VCC"] {
            assert!(!has_volts(name), "{name}");
        }
    }

    #[test]
    fn a_clock_is_known_by_the_end_of_a_word_too() {
        let words = tokens(&["CLK", "CLOCK", "SCK", "TCK", "XTAL", "OSC"]);
        for name in [
            "SPI_CLK",
            "SPI_CLK_3V3",
            "SPICLK",
            "DCLK",
            "SWCLK",
            "/IO/F_IOEXP_RCLK",
            "CLKOUT",
            "CLK10MHz",
            "LVDS_BUNCHCLK1_N",
            "PCIe_{C1x1}.CLK+",
            "SPI2.SCK",
            "TC_JTAG_TCK",
            "EXTAL",
            "Net-(U21-XTALI)",
            "Net-(U8-OSCO)",
            "usrclk2",
        ] {
            assert!(is_clock_name(name, &words), "{name} should be a clock");
        }
        for name in [
            "BLACK",
            "PCIe_{C1x1}.~{CLKREQ}",
            "PCIE_PI.nCLKREQ",
            "CLK_EN",
            "VMEF.SYSCLK_DIR",
            "P3V3_CLK",
            "Net-(OSC4-VDD)",
            "VOSC",
            "STOCK",
            "GND_CLK",
        ] {
            assert!(!is_clock_name(name, &words), "{name} should be no clock");
        }
        // A list names what the rules do not know.
        assert!(is_clock_name("/MCU/PIXEL", &tokens(&["pixel"])));
        assert!(is_clock_name("CLK_EN", &tokens(&["CLK_EN"])));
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
    fn a_switch_node_named_as_it_is_counts_like_a_supply_or_not() {
        assert!(!is_switch_node("/DCDC/3V3_SW", &tokens(&["SW"])));
        assert!(is_switch_node("/DCDC/3V3_SW", &tokens(&["3V3_SW"])));
        assert!(is_switch_node("/DCDC/3V3_SW", &tokens(&["/DCDC/3V3_SW"])));
    }

    #[test]
    fn halves_of_a_pair_without_an_underscore() {
        for (one, other) in [
            ("USBDP", "USBDM"),
            ("USBDP", "USBDN"),
            ("DP", "DM"),
            ("/PHY/ETH_TXP", "/PHY/ETH_TXN"),
            ("SSTXP1", "SSTXN1"),
            ("USB_DP1", "USB_DM1"),
            ("PCIE_LANE_P0", "PCIE_LANE_N0"),
            ("MDI0P", "MDI0N"),
            ("REFCLKP", "REFCLKN"),
            ("Net-(J1-D+)", "Net-(J1-D-)"),
            ("CANH", "CANL"),
            ("/bus/CAN1_H", "/bus/CAN1_L"),
            ("RS485_A", "RS485_B"),
        ] {
            assert!(
                are_pair(one, other) && are_pair(other, one),
                "{one} {other}"
            );
        }
        for (one, other) in [
            ("BAT+", "BAT-"),
            ("LEDP", "LEDN"),
            ("SWH", "SWL"),
            ("PORT_A", "PORT_B"),
            ("USB_DP1", "USB_DM2"),
            ("SCAN_H", "SCAN_L"),
        ] {
            assert!(!are_pair(one, other), "{one} {other}");
        }
        assert!(is_slow_pair("CANL") && is_slow_pair("CANH"));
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

    #[test]
    fn an_analog_input_is_a_word_and_not_a_part_of_one() {
        for net in ["AIN3", "/adc/AIN0P", "ADC1_IN4", "VSENSE", "CS_ISEN"] {
            assert!(is_sensitive_net(net), "{net}");
        }
        for net in ["F_SPI_MAIN_CS_N", "MAINS_OK", "GAIN_SEL", "DRAIN"] {
            assert!(!is_sensitive_net(net), "{net}");
        }
    }
}

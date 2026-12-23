//! Looking in a library for the symbol or the footprint that some words mean.
//!
//! Names of libraries stand for whole families: `STM32F103C_8-B_Tx` is any
//! `STM32F103C8T…` and `STM32F103CBT…`. Order codes go on after the name,
//! `AP2112K-3.3TRG1`, and people write `sot23-5` for `SOT-23-5`.

/// Words that somebody looks for.
#[derive(Debug, Clone)]
pub struct Wanted(Vec<String>);

impl Wanted {
    pub fn of(words: &str) -> Self {
        Self(words.split_whitespace().map(plain).collect())
    }

    /// How far a `Library:Name` is from them, with what is said `about` it. None
    /// when a word is missing.
    ///
    /// The place of a word in the name counts less than how it fits: a resistor
    /// `R_0603_1608Metric` is closer to `0603` than `R_0201_0603Metric`.
    pub fn distance(&self, id: &str, about: &str) -> Option<usize> {
        let name = id.split_once(':').map_or(id, |(_, name)| name);
        let known = Known {
            name,
            plain_id: plain(id),
            plain_name: plain(name),
            about: plain(about),
        };
        self.0.iter().map(|word| known.distance(word)).sum()
    }
}

/// Lower case, with one sign for all that separates.
fn plain(text: &str) -> String {
    let one = |letter: char| if letter == '_' { '-' } else { letter };
    text.to_lowercase().chars().map(one).collect()
}

/// More than there are letters in a name.
const STEP: usize = 1000;

struct Known<'a> {
    name: &'a str,
    plain_id: String,
    plain_name: String,
    about: String,
}

impl Known<'_> {
    fn distance(&self, word: &str) -> Option<usize> {
        let is_word = |own: &str| own == word;
        let mut about = self.about.split(|letter: char| !letter.is_alphanumeric());
        Some(if self.plain_name == word || self.plain_id == word {
            0
        } else if let Some(at) = self.plain_name.find(word) {
            STEP * if at == 0 { 1 } else { 2 } + at
        } else if self.is_family_of(word) || self.is_written_as(word) {
            3 * STEP
        } else if about.any(is_word) {
            4 * STEP
        } else if self.plain_id.contains(word) || self.about.contains(word) {
            5 * STEP
        } else {
            6 * STEP + self.left_of_code(word)?
        })
    }

    /// The name with its signs left out has the word in it, `sot23-5`.
    fn is_written_as(&self, word: &str) -> bool {
        let has_digit = word.contains(|letter: char| letter.is_ascii_digit());
        let bare = |text: &str| text.replace('-', "");
        has_digit && bare(&self.plain_name).contains(&bare(word))
    }

    /// The word is one of the parts that the name stands for.
    fn is_family_of(&self, word: &str) -> bool {
        self.fits(word).any(|rest| rest.is_empty())
    }

    /// How many letters an order code has after the name that it starts with.
    /// Another number is another part.
    fn left_of_code(&self, word: &str) -> Option<usize> {
        let is_code = |rest: &&str| {
            let before = word[..word.len() - rest.len()].chars().next_back();
            let is_digit = |letter: Option<char>| letter.is_some_and(|own| own.is_ascii_digit());
            !(is_digit(before) && is_digit(rest.chars().next()))
        };
        self.fits(word).filter(is_code).map(str::len).min()
    }

    /// What of the word is left after each part of the name that it starts with.
    /// `SN` before a name such as `74HC595` does not count.
    fn fits<'a>(&'a self, word: &'a str) -> impl Iterator<Item = &'a str> + 'a {
        let is_digit = |letter: char| letter.is_ascii_digit();
        let starts = self.name.char_indices().filter_map(|(at, letter)| {
            let is_start = at == 0 || self.name[..at].ends_with(['_', ' ']);
            is_start.then(|| (&self.name[at..], letter))
        });
        starts.filter_map(move |(name, letter)| {
            let word = match word.find(is_digit) {
                Some(first) if is_digit(letter) => &word[first..],
                _ => word,
            };
            rest_after(name, word)
        })
    }
}

/// Fewer letters in common are a coincidence.
const LEAST: usize = 4;

/// Reads a part of a name as a pattern, up to the next `_`: `x` is any letter or
/// digit, and `_8-B_` one of these. What is left of the word when it fits.
fn rest_after<'a>(name: &str, word: &'a str) -> Option<&'a str> {
    let (mut name, mut rest) = (name, word);
    let (mut same, mut has_digit) = (0, false);
    while let Some(letter) = rest.chars().next() {
        let Some(own) = name.chars().next() else {
            break;
        };
        if let Some((choices, after)) = choices(name) {
            let mut choices = choices.split('-');
            if !choices.any(|choice| choice.eq_ignore_ascii_case(&rest[..letter.len_utf8()])) {
                return None;
            }
            name = after;
        } else if matches!(own, '_' | ' ') {
            break;
        } else {
            let is_same = plain(&name[..own.len_utf8()]) == rest[..letter.len_utf8()];
            if !is_same && !(own == 'x' && letter.is_alphanumeric()) {
                return None;
            }
            same += usize::from(is_same);
            has_digit |= is_same && letter.is_ascii_digit();
            name = &name[own.len_utf8()..];
        }
        rest = &rest[letter.len_utf8()..];
    }
    (same >= LEAST && has_digit).then_some(rest)
}

/// The choices at the start of `_8-B_Tx`, and what comes after them.
fn choices(name: &str) -> Option<(&str, &str)> {
    let (choices, after) = name.strip_prefix('_')?.split_once('_')?;
    let is_one = |choice: &str| choice.len() == 1 && choice.is_ascii();
    let is_choice = choices.contains('-') && choices.split('-').all(is_one);
    is_choice.then_some((choices, after))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// In whole steps.
    fn distance(words: &str, id: &str) -> Option<usize> {
        Some(exact(words, id)? / STEP)
    }

    fn exact(words: &str, id: &str) -> Option<usize> {
        Wanted::of(words).distance(id, "Dual regulator, 3.3V, SOT-23-5")
    }

    #[test]
    fn the_name_counts_more_than_what_is_said_about_it() {
        let id = "Power:TPS62840_DLC";
        let words = [
            "tps62840-dlc",
            "tps628",
            "dlc",
            "tps62840dlc",
            "regulator",
            "sot-23",
            "tps62840dlcr",
            "tps62841",
        ];
        let distances = words.map(|words| distance(words, id));
        assert_eq!(distances[..7], [0, 1, 2, 3, 4, 5, 6].map(Some));
        assert_eq!(distances[7], None);
        assert_eq!(distance("tps62840 regulator dual", id), Some(1 + 4 + 4));
        assert_eq!(distance("tps62840 boost", id), None);
        let [imperial, metric] = ["R_0603_1608Metric", "R_0201_0603Metric"];
        assert!(exact("0603", imperial) < exact("0603", metric));
    }

    #[test]
    fn a_name_can_stand_for_a_family() {
        let family = |word, id| distance(word, id) == Some(3);
        assert!(family("STM32G030F6P6", "MCU:STM32G030F6Px"));
        for own in ["stm32f103c8t6", "STM32F103CBT6", "stm32f103c8"] {
            assert!(family(own, "MCU:STM32F103C_8-B_Tx"), "{own}");
        }
        for other in ["stm32f103c6t6", "stm32f103c8u6", "stm32f103r8t6"] {
            assert_eq!(distance(other, "MCU:STM32F103C_8-B_Tx"), None, "{other}");
        }
        // An x in the middle of a connector.
        assert!(family("usb4105-gf-a", "USB:USB_C_GCT_USB4105-xx-A_16P"));
    }

    #[test]
    fn an_order_code_goes_on_after_the_name() {
        let is_found = |word, id| distance(word, id) == Some(6);
        assert!(is_found("AP2112K-3.3TRG1", "LDO:AP2112K-3.3"));
        assert!(is_found("STM32F103C8T6TR", "MCU:STM32F103C_8-B_Tx"));
        assert!(is_found("1N4148W-7-F", "Diode:1N4148W"));
        assert!(is_found("SN74HC595DR", "74xx:74HC595"));
        // Another number is another part, and a few letters are no name.
        assert!(exact("1n4148w-7-f", "Diode:1N4148W") < exact("1n4148w-7-f", "Diode:1N4148"));
        assert_eq!(distance("LM3580", "Amplifier:LM358"), None);
        assert_eq!(distance("LEDs", "Device:LED"), None);
        assert_eq!(distance("R123", "Device:R"), None);
    }

    #[test]
    fn separators_can_be_different() {
        for own in ["sot23-5", "SOT_23_5", "sot235", "sot-235"] {
            let found = distance(own, "Package_TO_SOT_SMD:SOT-23-5_HandSoldering");
            assert!(found <= Some(3) && found.is_some(), "{own}");
        }
        assert_eq!(distance("usb-c", "Connector:USB_Cable"), Some(1));
        assert_eq!(distance("usb-c", "Connector:USBConn"), None);
    }
}

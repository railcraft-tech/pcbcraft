/// Which end of a part with two pins this is. The anode of a diode is its plus.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pole {
    Plus,
    Minus,
}

impl Pole {
    /// By the name of the pin. EasyEDA calls the pins of some diodes `+` and `-`.
    pub fn of_name(name: &str) -> Option<Self> {
        match name.to_uppercase().as_str() {
            "A" | "ANODE" | "+" => Some(Self::Plus),
            "K" | "C" | "CATHODE" | "-" => Some(Self::Minus),
            _ => None,
        }
    }

    /// By the number of the pad, for a footprint that is named as in the libraries
    /// of KiCad: pad 1 is the plus of a capacitor, and the cathode of a diode.
    pub fn of_pad(footprint: &str, number: &str) -> Option<Self> {
        let name = footprint.rsplit(':').next().unwrap_or_default();
        let first = if name.starts_with("CP_") {
            Self::Plus
        } else if is_diode_footprint(name) {
            Self::Minus
        } else {
            return None;
        };
        match number {
            "1" => Some(first),
            "2" => Some(first.other()),
            _ => None,
        }
    }

    pub fn other(self) -> Self {
        match self {
            Self::Plus => Self::Minus,
            Self::Minus => Self::Plus,
        }
    }
}

fn is_diode_footprint(name: &str) -> bool {
    ["D_", "LED_"].iter().any(|start| name.starts_with(start))
}

/// Whether references with these letters are those of diodes.
pub fn is_called_diode(letters: &str) -> bool {
    ["D", "LED", "TVS", "ZD", "DZ"].contains(&letters)
}

/// Whether a part with two pins is a diode, by all that is known of it.
pub fn is_diode<'a>(
    reference: &str,
    footprint: &str,
    pin_names: impl IntoIterator<Item = &'a str>,
) -> bool {
    let letters = reference.trim_end_matches(|own: char| !own.is_ascii_alphabetic());
    let mut names = pin_names.into_iter().map(str::to_uppercase);
    is_called_diode(letters)
        || is_diode_footprint(footprint.rsplit(':').next().unwrap_or_default())
        || names.any(|name| ["A", "K", "ANODE", "CATHODE"].contains(&name.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use Pole::{Minus, Plus};

    #[test]
    fn a_pin_says_by_its_name_which_end_it_is() {
        assert_eq!(["A", "anode", "+"].map(Pole::of_name), [Some(Plus); 3]);
        assert_eq!(["K", "C", "-"].map(Pole::of_name), [Some(Minus); 3]);
        assert_eq!(["A1", "1", ""].map(Pole::of_name), [None; 3]);
    }

    #[test]
    fn the_libraries_of_kicad_number_their_pads_by_a_rule() {
        let poles = |name: &str| ["1", "2", "3"].map(|number| Pole::of_pad(name, number));
        let capacitor = [Some(Plus), Some(Minus), None];
        assert_eq!(poles("Capacitor_THT:CP_Radial_D5.0mm_P2.50mm"), capacitor);
        let diode = [Some(Minus), Some(Plus), None];
        assert_eq!(poles("Diode_SMD:D_SOD-123"), diode);
        assert_eq!(poles("own:LED_0805_2012Metric"), diode);
        assert_eq!(poles("Capacitor_SMD:C_0402_1005Metric"), [None; 3]);
        assert_eq!(poles("DFN1006-2L"), [None; 3]);
    }

    #[test]
    fn a_diode_is_known_by_its_reference_its_footprint_or_its_pins() {
        assert!(is_diode("D5", "", []));
        assert!(is_diode("LED1", "", []));
        assert!(is_diode("TVS1", "", ["+", "-"]) && is_diode("ZD1", "", ["1", "2"]));
        assert!(is_diode("X1", "LED_SMD:LED_0603_1608Metric", []));
        assert!(is_diode("X1", "", ["1", "K"]));
        assert!(!is_diode("DS1", "", ["+", "-"]));
        assert!(!is_diode("C1", "CP_Elec_5x5.3", ["+", "-"]));
    }
}

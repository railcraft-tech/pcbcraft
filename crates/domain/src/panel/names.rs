//! What a net and a part of a copy are called. The end of a net name says
//! something, as in `USB_P`, and so does the start of a reference, as in `C7`.
//! So a net gets the number of its copy in front, and a part gets it behind.

use super::Copy;

/// The names in a panel of so many copies.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Names {
    digits: usize,
}

impl Names {
    pub fn of(copies: usize) -> Self {
        let digits = copies.max(1).to_string().len();
        Self { digits }
    }

    /// `B2`, or `B02` when there are more than nine.
    pub fn copy(self, number: usize) -> String {
        format!("B{number:0digits$}", digits = self.digits)
    }

    /// `B2/GND`. KiCad shows only what is behind the last slash.
    pub fn net(self, number: usize, net: &str) -> String {
        match net {
            "" => String::new(),
            net => format!("{}/{net}", self.copy(number)),
        }
    }

    /// `R1_B2`
    pub fn part(self, number: usize, part: &str) -> String {
        format!("{part}_{}", self.copy(number))
    }

    /// What fits a net, or a pattern of nets, in each copy.
    pub fn any_net(self, pattern: &str) -> String {
        format!("B{}/{pattern}", "?".repeat(self.digits))
    }

    pub fn any_part(self, pattern: &str) -> String {
        format!("{pattern}_B{}", "?".repeat(self.digits))
    }
}

/// A part of a panel as the part of the board and the name of its copy: `R1` and
/// `B2` for `R1_B2`.
pub fn part_of(name: &str) -> Option<(&str, &str)> {
    let (part, copy) = name.rsplit_once('_')?;
    let digits = copy.strip_prefix('B')?;
    let is_copy = !digits.is_empty() && digits.bytes().all(|own| own.is_ascii_digit());
    (is_copy && !part.is_empty()).then_some((part, copy))
}

/// 2 for the copy `B2`, or `B02`.
pub fn number_of(copy: &str) -> Option<usize> {
    copy.strip_prefix('B')?.parse().ok()
}

impl Copy {
    pub fn name(&self, names: Names) -> String {
        names.copy(self.number)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_is_found_again_in_its_copy() {
        let names = Names::of(12);
        assert_eq!(names.net(3, "/USB_P"), "B03//USB_P");
        assert_eq!(names.net(3, ""), "");
        assert_eq!(names.part(3, "R1"), "R1_B03");
        assert_eq!(part_of("R1_B03"), Some(("R1", "B03")));
        assert_eq!((number_of("B03"), number_of("R3")), (Some(3), None));
        assert_eq!(part_of("J_USB_B2"), Some(("J_USB", "B2")));
        for own in ["R1", "R1_B", "R1_2", "_B2", "TP_BAT"] {
            assert_eq!(part_of(own), None, "{own}");
        }
        assert_eq!(Names::of(9).any_net("USB_*"), "B?/USB_*");
        assert_eq!(names.any_part("U1"), "U1_B??");
    }
}

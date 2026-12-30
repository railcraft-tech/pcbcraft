//! Whether several boards can be made in one piece. A panel has one stackup, one
//! thickness, and one colour.

use crate::geometry::Dielectric;
use crate::net_class::format_mm;

/// Thicknesses that differ by less are one order. A board of 1.6 mm says 1.6, or
/// 1.53 when somebody added up its sheets, and a factory promises 10 %.
const SAME_THICKNESS: f64 = 0.05;
/// FR4 is anything from 3.9 to 4.5, and a sheet for high frequencies is below 3.7.
const SAME_EPSILON: f64 = 0.15;

/// How a board is made, as far as its file says it.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Make {
    pub copper_layers: usize,
    pub thickness_mm: Option<f64>,
    pub outer_copper_mm: Option<f64>,
    pub inner_copper_mm: Option<f64>,
    /// Between each copper layer and the next. Empty without a stackup.
    pub insulation: Vec<Dielectric>,
    /// What the file says once for all pads and vias, such as the margin of the
    /// mask, by its name.
    pub settings: Vec<(String, String)>,
    /// What a person chooses in the order, such as the colour of the mask.
    pub choices: Vec<(&'static str, String)>,
}

impl Make {
    /// Why the two cannot be one piece, each with the value of this board first.
    pub fn apart(&self, other: &Self) -> Vec<String> {
        let mut found = Vec::new();
        if self.copper_layers != other.copper_layers {
            let (own, other) = (self.copper_layers, other.copper_layers);
            // Everything else follows from it.
            return vec![format!("{own} and {other} copper layers")];
        }
        let mut thickness = |what: &str, own: Option<f64>, other: Option<f64>| {
            let both = own.zip(other);
            if let Some((own, other)) = both.filter(|both| !is_near(*both, SAME_THICKNESS)) {
                let (own, other) = (format_mm(own), format_mm(other));
                found.push(format!("{what} {own} and {other} mm thick"));
            }
        };
        thickness("the board is", self.thickness_mm, other.thickness_mm);
        thickness(
            "the outer copper is",
            self.outer_copper_mm,
            other.outer_copper_mm,
        );
        thickness(
            "the inner copper is",
            self.inner_copper_mm,
            other.inner_copper_mm,
        );
        let sheets = self.insulation.iter().zip(&other.insulation);
        for (index, (own, other)) in sheets.enumerate() {
            let what = format!("the insulation {} is", index + 1);
            thickness(&what, Some(own.thickness_mm), Some(other.thickness_mm));
        }
        let sheets = self.insulation.iter().zip(&other.insulation);
        for (index, (own, other)) in sheets.enumerate() {
            let both = own.epsilon_r.zip(other.epsilon_r);
            if let Some((own, other)) = both.filter(|both| !is_near(*both, SAME_EPSILON)) {
                let index = index + 1;
                found.push(format!(
                    "the insulation {index} has a permittivity of {own:.2} and {other:.2}"
                ));
            }
        }
        for (name, own, other) in pairs(&self.settings, &other.settings) {
            if own != other {
                let or_none =
                    |own: Option<&String>| own.map_or("nothing", String::as_str).to_string();
                let (own, other) = (or_none(own), or_none(other));
                found.push(format!("'{name}' in Board Setup is {own} and {other}"));
            }
        }
        found
    }

    /// What somebody chose for one board and otherwise for the other: its name, and
    /// both.
    pub fn choices_apart<'a>(&'a self, other: &'a Self) -> Vec<(&'static str, &'a str, &'a str)> {
        let own = pairs(&self.choices, &other.choices);
        let own = own.into_iter().filter_map(|(name, own, other)| {
            let (own, other) = own.zip(other)?;
            (own != other).then_some((*name, own.as_str(), other.as_str()))
        });
        own.collect()
    }
}

fn is_near((own, other): (f64, f64), by: f64) -> bool {
    (own - other).abs() <= by * own.max(other) + 1e-9
}

/// The values of both under each name.
fn pairs<'a, K: PartialEq>(
    own: &'a [(K, String)],
    other: &'a [(K, String)],
) -> Vec<(&'a K, Option<&'a String>, Option<&'a String>)> {
    let value = |all: &'a [(K, String)], name: &K| {
        let mut all = all.iter();
        all.find(|(own, _)| own == name).map(|(_, value)| value)
    };
    let more = other.iter().filter(|(name, _)| value(own, name).is_none());
    let names = own.iter().chain(more).map(|(name, _)| name);
    names
        .map(|name| (name, value(own, name), value(other, name)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make(insulation: &[(f64, f64)]) -> Make {
        let sheet = |(thickness_mm, epsilon): &(f64, f64)| Dielectric {
            thickness_mm: *thickness_mm,
            epsilon_r: Some(*epsilon),
        };
        Make {
            copper_layers: 4,
            thickness_mm: Some(1.6),
            outer_copper_mm: Some(0.035),
            insulation: insulation.iter().map(sheet).collect(),
            settings: vec![("pad_to_mask_clearance".into(), "0".into())],
            choices: vec![("solder mask", "Green".into())],
            ..Make::default()
        }
    }

    const SHEETS: [(f64, f64); 3] = [(0.2104, 4.4), (1.065, 4.6), (0.2104, 4.4)];

    #[test]
    fn the_same_order_said_in_two_ways_is_one_panel() {
        let own = make(&SHEETS);
        let other = Make {
            thickness_mm: Some(1.5296),
            ..make(&[(0.21, 4.5), (1.08, 4.5), (0.21, 4.5)])
        };
        assert_eq!(own.apart(&other), Vec::<String>::new());
        // One that says nothing about its sheets does not say another thing.
        let bare = Make {
            outer_copper_mm: None,
            ..make(&[])
        };
        assert!(own.apart(&bare).is_empty() && bare.apart(&own).is_empty());
        assert!(own.choices_apart(&other).is_empty());
    }

    #[test]
    fn every_difference_is_named_with_both_values() {
        let other = Make {
            thickness_mm: Some(1.0),
            outer_copper_mm: Some(0.07),
            settings: vec![("solder_mask_min_width".into(), "0.1".into())],
            choices: vec![
                ("solder mask", "Blue".into()),
                ("copper finish", "ENIG".into()),
            ],
            ..make(&[(0.1, 4.4), (0.6, 4.6), (0.2104, 3.48)])
        };
        let own = make(&SHEETS);
        assert_eq!(
            own.apart(&other),
            [
                "the board is 1.6 and 1 mm thick",
                "the outer copper is 0.035 and 0.07 mm thick",
                "the insulation 1 is 0.2104 and 0.1 mm thick",
                "the insulation 2 is 1.065 and 0.6 mm thick",
                "the insulation 3 has a permittivity of 4.40 and 3.48",
                "'pad_to_mask_clearance' in Board Setup is 0 and nothing",
                "'solder_mask_min_width' in Board Setup is nothing and 0.1",
            ]
        );
        assert_eq!(
            own.choices_apart(&other),
            [("solder mask", "Green", "Blue")]
        );
        let two = Make {
            copper_layers: 2,
            ..other
        };
        assert_eq!(own.apart(&two), ["4 and 2 copper layers"]);
    }
}

//! What a person set on the pads of a part: how they join a pour, and their own
//! clearances and margins. No drawing shows it. So when the part is made anew
//! from its library, it has to be taken over, or somebody has to be told.

use std::collections::BTreeMap;

use super::compare;
use super::{Pad, PadKind};

/// Pads without a number are the same one only at the same place.
const SAME_PLACE_MM: f64 = 0.01;

/// What is set on a pad, or on a footprint for all of its pads.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    /// None for the footprint.
    pub pad: Option<Pad>,
    /// By the name that KiCad's file has for it, such as `zone_connect`.
    pub values: BTreeMap<String, String>,
}

/// What became of a setting when its part was made anew.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Setting {
    /// The number of the pad. None when it was set on the footprint.
    pub pad: Option<String>,
    pub name: String,
    pub value: String,
    /// What the library says instead.
    pub library: Option<String>,
    pub is_kept: bool,
}

/// A setting that the new footprint at `to` does not have.
#[derive(Debug, Clone, PartialEq)]
pub struct SettingChange {
    /// Its place in the list of the new ones. None when no pad of it is left.
    pub to: Option<usize>,
    pub setting: Setting,
}

impl Settings {
    /// The closest one of the same number, of the same kind when there is one.
    fn origin<'a>(&self, old: &'a [Settings]) -> Option<&'a Settings> {
        let Some(pad) = &self.pad else {
            return old.iter().find(|own| own.pad.is_none());
        };
        let pads = old.iter().filter_map(|own| Some((own, own.pad.as_ref()?)));
        let near = pads.filter(|(_, own)| is_same_pad(own, pad));
        let key = |own: &Pad| {
            let steps = (far(own, pad) / SAME_PLACE_MM).round() as u64;
            (own.kind != pad.kind, steps, own.layers != pad.layers)
        };
        near.min_by_key(|(_, own)| key(own)).map(|(own, _)| own)
    }

    fn name(&self) -> Option<String> {
        self.pad.as_ref().map(|pad| match pad.number.is_empty() {
            true => compare::name(pad),
            false => pad.number.clone(),
        })
    }
}

fn is_same_pad(one: &Pad, other: &Pad) -> bool {
    let is_hole = |pad: &Pad| pad.kind == PadKind::Hole;
    one.number == other.number
        && is_hole(one) == is_hole(other)
        && (!one.number.is_empty() || far(one, other) <= SAME_PLACE_MM)
}

fn far(one: &Pad, other: &Pad) -> f64 {
    (one.at.x - other.at.x).hypot(one.at.y - other.at.y)
}

/// What a person set on a part, without what its library says too.
pub fn set_by_hand(part: &[Settings], library: &[Settings]) -> Vec<Settings> {
    let own = part.iter().map(|own| {
        let mut own = own.clone();
        if let Some(from) = own.origin(library) {
            own.values
                .retain(|name, value| from.values.get(name) != Some(value));
        }
        own
    });
    own.collect()
}

/// What the part had and the new footprint does not. With `is_kept` the new one
/// takes over what it says nothing about. What it does say counts in any case.
pub fn changed_settings(old: &[Settings], new: &[Settings], is_kept: bool) -> Vec<SettingChange> {
    let mut found: Vec<SettingChange> = Vec::new();
    for (index, own) in new.iter().enumerate() {
        let Some(from) = own.origin(old) else {
            continue;
        };
        for (name, value) in &from.values {
            let library = own.values.get(name);
            if library != Some(value) {
                found.push(SettingChange {
                    to: Some(index),
                    setting: Setting {
                        pad: own.name(),
                        name: name.clone(),
                        value: value.clone(),
                        library: library.cloned(),
                        is_kept: is_kept && library.is_none(),
                    },
                });
            }
        }
    }
    // Several old pads can have become one, and some have no new one at all.
    for own in old {
        let pad = own.name();
        for (name, value) in &own.values {
            let is_there =
                |new: &Settings| new.name() == pad && new.values.get(name) == Some(value);
            let is_told = |change: &SettingChange| {
                let told = &change.setting;
                told.pad == pad && told.name == *name && told.value == *value
            };
            if !new.iter().any(is_there) && !found.iter().any(is_told) {
                found.push(SettingChange {
                    to: None,
                    setting: Setting {
                        pad: pad.clone(),
                        name: name.clone(),
                        value: value.clone(),
                        library: None,
                        is_kept: false,
                    },
                });
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::Point;

    fn pad(number: &str, kind: PadKind, x: f64) -> Pad {
        Pad {
            number: number.into(),
            kind,
            shape: "rect".into(),
            at: Point::new(x, 0.0),
            turn: 0.0,
            size: (1.0, 1.0),
            offset: Point::new(0.0, 0.0),
            drill: None,
            corner: 0.0,
            layers: vec!["F.Cu".into()],
            parts: Vec::new(),
            net: None,
            pin_name: None,
            pin_type: None,
            usage: None,
        }
    }

    fn with(pad: Option<Pad>, values: &[(&str, &str)]) -> Settings {
        let values = values.iter();
        let values = values.map(|(name, value)| (name.to_string(), value.to_string()));
        Settings {
            pad,
            values: values.collect(),
        }
    }

    fn smd(number: &str, x: f64, values: &[(&str, &str)]) -> Settings {
        with(Some(pad(number, PadKind::Smd, x)), values)
    }

    /// `pad name value library kept` of each, in short.
    fn told(changes: &[SettingChange]) -> Vec<String> {
        let changes = changes.iter().map(|change| {
            let own = &change.setting;
            let pad = own.pad.as_deref().unwrap_or("part");
            let library = own.library.as_deref().unwrap_or("-");
            format!(
                "{pad} {} {} {library} {} {:?}",
                own.name, own.value, own.is_kept, change.to
            )
        });
        changes.collect()
    }

    #[test]
    fn a_new_pad_takes_over_what_its_library_says_nothing_about() {
        let old = [
            with(None, &[("clearance", "0.3")]),
            smd("1", -1.0, &[("zone_connect", "2"), ("thermal_gap", "0.4")]),
            smd("2", 1.0, &[("zone_connect", "2")]),
            smd("3", 2.0, &[("zone_connect", "0")]),
        ];
        let new = [
            with(None, &[]),
            smd("1", -1.5, &[("zone_connect", "1")]),
            smd("2", 1.5, &[("zone_connect", "2"), ("clearance", "0.2")]),
        ];
        let kept = [
            "part clearance 0.3 - true Some(0)",
            "1 thermal_gap 0.4 - true Some(1)",
            "1 zone_connect 2 1 false Some(1)",
            "3 zone_connect 0 - false None",
        ];
        assert_eq!(told(&changed_settings(&old, &new, true)), kept);
        let lost = kept.map(|own| own.replace("true", "false"));
        assert_eq!(told(&changed_settings(&old, &new, false)), lost);
    }

    #[test]
    fn of_several_pads_with_one_number_each_takes_over_from_the_closest() {
        let via =
            |x: f64, values: &[(&str, &str)]| with(Some(pad("9", PadKind::Through, x)), values);
        // A large pad with a hole in its middle and one beside it.
        let old = [
            via(0.0, &[]),
            smd("9", 0.0, &[("zone_connect", "2")]),
            via(1.0, &[("zone_connect", "1")]),
        ];
        let new = [smd("9", 0.1, &[]), via(0.1, &[]), via(1.1, &[])];
        let told = told(&changed_settings(&old, &new, true));
        let kept = [
            "9 zone_connect 2 - true Some(0)",
            "9 zone_connect 1 - true Some(2)",
        ];
        assert_eq!(told, kept);
    }

    #[test]
    fn a_pad_without_a_number_is_the_same_one_only_at_the_same_place() {
        let old = [smd("", 1.0, &[("solder_paste_margin", "-0.1")])];
        let same = changed_settings(&old, &[smd("", 1.0, &[])], true);
        assert!(same[0].setting.is_kept, "{same:?}");
        let other = changed_settings(&old, &[smd("", 1.2, &[])], true);
        let name = "the pad without a number at 1.00,0.00";
        let lost = format!("{name} solder_paste_margin -0.1 - false None");
        assert_eq!(told(&other), [lost]);
    }

    #[test]
    fn what_the_library_says_too_was_not_set_by_hand() {
        let values = [("clearance", "0.2"), ("zone_connect", "2")];
        let part = [smd("1", 0.0, &values), smd("4", 3.0, &values[..1])];
        let library = [smd(
            "1",
            0.0,
            &[("clearance", "0.3"), ("zone_connect", "2")],
        )];
        let own = set_by_hand(&part, &library);
        let names = own.iter().map(|own| own.values.keys().cloned());
        let names: Vec<Vec<String>> = names.map(Iterator::collect).collect();
        assert_eq!(names, [["clearance"], ["clearance"]]);
    }
}

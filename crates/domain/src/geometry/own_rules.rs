//! Rules that a proposal tries instead of those of the project: minimums of the
//! board, and lengths of its net classes.

use super::{ClearanceRules, GeometryError, EPS};
use crate::names::unknown;
use crate::net_class::{format_mm, merge, NetClass, NetClassTable};

/// What no net of the board may go below.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Minimum {
    Clearance,
    TrackWidth,
    ViaDiameter,
    ViaDrill,
    AnnularWidth,
    HoleClearance,
    HoleToHole,
    EdgeClearance,
    Connection,
}

impl Minimum {
    pub const ALL: [Self; 9] = [
        Self::Clearance,
        Self::TrackWidth,
        Self::ViaDiameter,
        Self::ViaDrill,
        Self::AnnularWidth,
        Self::HoleClearance,
        Self::HoleToHole,
        Self::EdgeClearance,
        Self::Connection,
    ];

    /// With `min_` before it, because a net class has lengths of the same names.
    pub fn full_name(self) -> &'static str {
        match self {
            Self::Clearance => "min_clearance",
            Self::TrackWidth => "min_track_width",
            Self::ViaDiameter => "min_via_diameter",
            Self::ViaDrill => "min_via_drill",
            Self::AnnularWidth => "min_annular_width",
            Self::HoleClearance => "min_hole_clearance",
            Self::HoleToHole => "min_hole_to_hole",
            Self::EdgeClearance => "min_edge_clearance",
            Self::Connection => "min_connection",
        }
    }

    /// Where it stands among minimums only.
    pub fn name(self) -> &'static str {
        self.full_name().trim_start_matches("min_")
    }

    pub fn of(self, rules: &ClearanceRules) -> f64 {
        match self {
            Self::Clearance => rules.min_clearance,
            Self::TrackWidth => rules.min_track_width,
            Self::ViaDiameter => rules.min_via_diameter,
            Self::ViaDrill => rules.min_via_drill,
            Self::AnnularWidth => rules.min_via_annular_width,
            Self::HoleClearance => rules.min_hole_clearance,
            Self::HoleToHole => rules.min_hole_to_hole,
            Self::EdgeClearance => rules.min_copper_edge_clearance,
            Self::Connection => rules.min_connection,
        }
    }

    fn set(self, rules: &mut ClearanceRules, mm: f64) {
        *match self {
            Self::Clearance => &mut rules.min_clearance,
            Self::TrackWidth => &mut rules.min_track_width,
            Self::ViaDiameter => &mut rules.min_via_diameter,
            Self::ViaDrill => &mut rules.min_via_drill,
            Self::AnnularWidth => &mut rules.min_via_annular_width,
            Self::HoleClearance => &mut rules.min_hole_clearance,
            Self::HoleToHole => &mut rules.min_hole_to_hole,
            Self::EdgeClearance => &mut rules.min_copper_edge_clearance,
            Self::Connection => &mut rules.min_connection,
        } = mm;
    }
}

/// The lengths of a net class that decide whether copper is legal.
const CLASS_LENGTHS: [&str; 4] = ["clearance", "track_width", "via_diameter", "via_drill"];

/// The rules that are set. All others are those of the project.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct OwnRules {
    minimums: Vec<(Minimum, f64)>,
    /// With only those of the [`CLASS_LENGTHS`] that are set.
    classes: Vec<NetClass>,
}

/// One rule beside that of the project.
#[derive(Debug, Clone, PartialEq)]
pub struct OwnRule<'a> {
    /// `None` for a minimum of the board.
    pub class: Option<&'a str>,
    pub name: &'static str,
    pub mm: f64,
    /// `None` when the class leaves it to others.
    pub project: Option<f64>,
}

impl OwnRules {
    pub fn is_empty(&self) -> bool {
        self.minimums.is_empty() && self.classes.is_empty()
    }

    pub fn minimums(&self) -> &[(Minimum, f64)] {
        &self.minimums
    }

    pub fn classes(&self) -> &[NetClass] {
        &self.classes
    }

    /// Set a minimum of the board by its full name.
    pub fn set(&mut self, name: &str, mm: f64) -> Result<(), GeometryError> {
        let mut all = Minimum::ALL.into_iter();
        let Some(minimum) = all.find(|own| own.full_name() == name) else {
            let mut known = Minimum::ALL.map(Minimum::full_name).to_vec();
            known.push("classes");
            return Err(GeometryError::Unknown(unknown("rule", name, &known)));
        };
        let mm = as_saved(name, mm, true)?;
        self.minimums.retain(|(own, _)| *own != minimum);
        self.minimums.push((minimum, mm));
        Ok(())
    }

    /// Set a length of a net class.
    pub fn set_in_class(&mut self, class: &str, name: &str, mm: f64) -> Result<(), GeometryError> {
        if !CLASS_LENGTHS.contains(&name) {
            let message = unknown("rule of a net class", name, &CLASS_LENGTHS);
            return Err(GeometryError::Unknown(message));
        }
        let mm = as_saved(&format!("{name} of {class}"), mm, false)?;
        let known = self.classes.iter().position(|own| own.name == class);
        let at = known.unwrap_or_else(|| {
            self.classes.push(NetClass::named(class));
            self.classes.len() - 1
        });
        self.classes[at].set_length(name, Some(mm));
        Ok(())
    }

    /// Without those that say the same as the project.
    pub fn other_than(mut self, rules: &ClearanceRules) -> Self {
        let same = |one: f64, other: f64| (one - other).abs() < EPS;
        self.minimums
            .retain(|(minimum, mm)| !same(minimum.of(rules), *mm));
        for class in &mut self.classes {
            let own = rules.classes.iter().find(|own| own.name == class.name);
            for (name, mm) in class.lengths() {
                let own = own.and_then(|own| own.length(name));
                if own.is_some_and(|own| same(own, mm)) {
                    class.set_length(name, None);
                }
            }
        }
        self.classes.retain(|class| !class.lengths().is_empty());
        self
    }

    /// Every one of them with what the project says.
    pub fn beside<'a>(&'a self, rules: &'a ClearanceRules) -> impl Iterator<Item = OwnRule<'a>> {
        let minimums = self.minimums.iter().map(|(minimum, mm)| OwnRule {
            class: None,
            name: minimum.full_name(),
            mm: *mm,
            project: Some(minimum.of(rules)),
        });
        let classes = self.classes.iter().flat_map(|class| {
            let own = rules.classes.iter().find(|own| own.name == class.name);
            class.lengths().into_iter().map(move |(name, mm)| OwnRule {
                class: Some(&class.name),
                name,
                mm,
                project: own.and_then(|own| own.length(name)),
            })
        });
        minimums.chain(classes)
    }

    /// The rules of a project with these in place of its own.
    pub fn over(&self, rules: &ClearanceRules) -> Result<ClearanceRules, GeometryError> {
        let mut rules = rules.clone();
        for (minimum, mm) in &self.minimums {
            minimum.set(&mut rules, *mm);
        }
        for class in &self.classes {
            let known: Vec<&str> = rules.classes.iter().map(|own| own.name.as_str()).collect();
            let Some(at) = known.iter().position(|own| *own == class.name) else {
                let message = unknown("net class", &class.name, &known);
                return Err(GeometryError::Unknown(message));
            };
            let own = &mut rules.classes[at];
            for (name, mm) in class.lengths() {
                own.set_length(name, mm);
            }
            if let Some((diameter, drill)) = own.via_diameter.zip(own.via_drill) {
                if drill >= diameter {
                    return Err(GeometryError::BadLength(format!(
                        "via_drill {} of {}, which has a via_diameter of {}",
                        format_mm(drill),
                        class.name,
                        format_mm(diameter)
                    )));
                }
            }
            let mut filled = rules.custom.filled.iter_mut();
            if let Some((_, filled)) = filled.find(|(name, _)| *name == class.name) {
                filled.extend(class.lengths().into_iter().map(|(name, _)| name.into()));
            }
        }
        Ok(rules)
    }

    /// The same in the net classes as the project lists them.
    pub fn over_classes(&self, table: &NetClassTable) -> NetClassTable {
        let mut table = table.clone();
        for own in &mut table.classes {
            if let Some(class) = self.classes.iter().find(|class| class.name == own.name) {
                *own = merge(own, class);
            }
        }
        table
    }
}

/// A length as a project file holds it, so that KiCad reads the same one.
fn as_saved(name: &str, mm: f64, or_none: bool) -> Result<f64, GeometryError> {
    let saved = (mm * 1e4).round() / 1e4;
    if saved.is_finite() && (saved > 0.0 || (or_none && saved == 0.0)) {
        return Ok(saved);
    }
    Err(GeometryError::BadLength(format!("{name} {mm}")))
}

#[cfg(test)]
mod tests {
    use super::super::NetPattern;
    use super::*;

    fn rules() -> ClearanceRules {
        let class = |name: &str, clearance, via| super::super::NetClass {
            name: name.into(),
            clearance,
            via_diameter: via,
            via_drill: via.map(|own| own / 2.0),
            ..Default::default()
        };
        let mut rules = ClearanceRules {
            min_clearance: 0.1,
            min_hole_clearance: 0.1,
            classes: vec![
                class("Default", Some(0.2), Some(0.6)),
                class("Power", None, None),
            ],
            patterns: vec![NetPattern::new("Power", "V*")],
            ..ClearanceRules::default()
        };
        rules.custom.filled = vec![("Power".into(), Default::default())];
        rules
    }

    #[test]
    fn what_is_not_set_stays_as_in_the_project() {
        let mut own = OwnRules::default();
        assert!(own.is_empty());
        own.set("min_hole_clearance", 0.3).unwrap();
        own.set("min_hole_clearance", 0.2).unwrap();
        own.set_in_class("Power", "clearance", 0.45).unwrap();
        let (project, tried) = (rules(), own.over(&rules()).unwrap());
        assert_eq!(tried.min_hole_clearance, 0.2);
        assert_eq!(tried.min_clearance, project.min_clearance);
        assert_eq!(tried.for_net(Some("VBUS")), 0.45);
        assert_eq!(tried.for_net(Some("SDA")), 0.2);
        assert!(tried.custom.filled[0].1.contains("clearance"));
        let told: Vec<_> = own.beside(&project).collect();
        let hole = OwnRule {
            class: None,
            name: "min_hole_clearance",
            mm: 0.2,
            project: Some(0.1),
        };
        let power = OwnRule {
            class: Some("Power"),
            name: "clearance",
            mm: 0.45,
            project: None,
        };
        assert_eq!(told, [hole, power]);
    }

    #[test]
    fn a_wrong_name_or_length_is_refused() {
        let mut own = OwnRules::default();
        let told = |result: Result<(), GeometryError>| result.unwrap_err().to_string();
        assert_eq!(
            told(own.set("hole_clearance", 0.2)),
            "no rule 'hole_clearance'; did you mean 'min_hole_clearance'?"
        );
        assert!(told(own.set("min_track_width", -0.1)).contains("min_track_width -0.1"));
        assert!(told(own.set("min_track_width", f64::NAN)).contains("NaN"));
        let wrong = told(own.set_in_class("Default", "via_dril", 0.2));
        assert!(wrong.contains("did you mean 'via_drill'?"), "{wrong}");
        assert!(told(own.set_in_class("Default", "clearance", 0.0)).contains("of Default 0"));
        assert!(own.is_empty());

        own.set_in_class("Powr", "clearance", 0.3).unwrap();
        let wrong = own.over(&rules()).unwrap_err().to_string();
        assert!(wrong.contains("did you mean 'Power'?"), "{wrong}");
        let mut own = OwnRules::default();
        own.set_in_class("Default", "via_drill", 0.7).unwrap();
        let wrong = own.over(&rules()).unwrap_err().to_string();
        assert!(wrong.contains("via_diameter of 0.6"), "{wrong}");
    }

    #[test]
    fn a_rule_that_says_the_same_as_the_project_is_none_of_its_own() {
        let mut own = OwnRules::default();
        own.set("min_hole_clearance", 0.1).unwrap();
        own.set("min_clearance", 0.15).unwrap();
        own.set_in_class("Default", "clearance", 0.2).unwrap();
        own.set_in_class("Power", "clearance", 0.2).unwrap();
        let own = own.other_than(&rules());
        assert_eq!(own.minimums(), [(Minimum::Clearance, 0.15)]);
        assert_eq!(own.classes().len(), 1);
        assert_eq!(own.classes()[0].name, "Power");
    }

    #[test]
    fn a_length_is_rounded_as_the_project_file_rounds_it() {
        let mut own = OwnRules::default();
        own.set("min_clearance", 0.123_46).unwrap();
        assert_eq!(own.minimums(), [(Minimum::Clearance, 0.1235)]);
        assert_eq!(format_mm(own.minimums()[0].1), "0.1235");
    }
}

//! A draft with other rules than the project, to see what a stricter or a
//! looser one would do. The project keeps its own.

use std::sync::Arc;

use pcbcraft_domain::geometry::{
    apply_clearance, BoardGeometry, ClearanceRules, GeometryError, OwnRules,
};
use pcbcraft_domain::net_class::format_mm;
use serde_json::{json, Map, Value};

use super::draft::Draft;

/// What the draft would be without rules of its own.
#[derive(Debug)]
pub(super) struct Own {
    rules: OwnRules,
    base: Arc<BoardGeometry>,
    project: Arc<ClearanceRules>,
}

/// The kind of the entry that the rules are in a list of changes.
pub const KIND: &str = "rules";

/// Take over the rules of a map: minimums of the board by their names, and under
/// `classes` a map of lengths for each net class.
pub(crate) fn read_own_rules(own: &mut OwnRules, given: &Value) -> Result<(), GeometryError> {
    let map = |value: &Value, what: &str| -> Result<Map<String, Value>, GeometryError> {
        let map = value.as_object().cloned();
        map.ok_or_else(|| GeometryError::Unknown(format!("{what} is a map, not {value}")))
    };
    let length = |name: &str, value: &Value| {
        let bad = || GeometryError::BadLength(format!("{name} {value}"));
        value.as_f64().ok_or_else(bad)
    };
    for (name, value) in map(given, "rules")? {
        match name.as_str() {
            "kind" => {}
            "classes" => {
                for (class, lengths) in map(&value, "classes")? {
                    for (name, value) in map(&lengths, &class)? {
                        own.set_in_class(&class, &name, length(&name, &value)?)?;
                    }
                }
            }
            name => own.set(name, length(name, &value)?)?,
        }
    }
    Ok(())
}

impl Draft {
    /// A draft that keeps `own` in place of what the project says.
    pub fn with_rules(
        base: Arc<BoardGeometry>,
        project: Arc<ClearanceRules>,
        own: OwnRules,
    ) -> Result<Self, GeometryError> {
        let own = own.other_than(&project);
        if own.is_empty() {
            return Ok(Self::new(base, project));
        }
        let rules = own.over(&project)?;
        let mut board = BoardGeometry::clone(&base);
        // The shapes carry the distances that follow from the rules.
        apply_clearance(&mut board, &rules);
        let mut draft = Self::new(Arc::new(board), Arc::new(rules));
        draft.own = Some(Arc::new(Own {
            rules: own,
            base,
            project,
        }));
        Ok(draft)
    }

    /// The rules that it has instead of those of the project.
    pub fn own_rules(&self) -> OwnRules {
        let own = self.own.as_ref();
        own.map_or_else(OwnRules::default, |own| own.rules.clone())
    }

    /// The same changes under the rules of the project, when it has others.
    pub(crate) fn by_project_rules(&self) -> Option<Self> {
        let own = self.own.as_ref()?;
        let mut draft = Self::new(Arc::clone(&own.base), Arc::clone(&own.project));
        for item in &self.items {
            draft.number_next(item.id);
            draft.put(item.change.clone());
        }
        Some(draft)
    }

    /// Its rules as an entry in the list of its changes.
    pub(super) fn own_rules_item(&self) -> Option<Value> {
        let own = self.own.as_ref()?;
        let mut item = json!({"kind": KIND});
        for rule in own.rules.beside(&own.project) {
            match rule.class {
                Some(class) => item["classes"][class][rule.name] = json!(rule.mm),
                None => item[rule.name] = json!(rule.mm),
            }
        }
        Some(item)
    }

    /// Say in an answer about the draft which rules it follows, when they are
    /// not those of the project.
    pub(super) fn name_own_rules(&self, answer: &mut Value) {
        let Some(own) = &self.own else { return };
        let rules = own.rules.beside(&own.project).map(|rule| {
            let mut value = json!({"rule": rule.name, "mm": rule.mm, "projectMm": rule.project});
            if let Some(class) = rule.class {
                value["class"] = json!(class);
            }
            value
        });
        answer["ownRules"] = rules.collect();
    }

    /// That the project keeps its rules, and where they differ.
    pub(crate) fn own_rules_text(&self) -> Option<String> {
        let own = self.own.as_ref()?;
        let rules = own.rules.beside(&own.project).map(|rule| {
            let class = rule
                .class
                .map_or_else(String::new, |own| format!(" of {own}"));
            let project = match rule.project {
                Some(mm) => format!("{} mm in the project", format_mm(mm)),
                None => "not set in the project".into(),
            };
            format!("{}{class} {} mm, {project}", rule.name, format_mm(rule.mm))
        });
        Some(format!(
            "The rules of the project stay as they are, and KiCad checks by them. The draft has \
             others: {}.",
            rules.collect::<Vec<_>>().join("; ")
        ))
    }
}

#[cfg(test)]
mod tests {
    use pcbcraft_domain::geometry::Point;

    use super::super::check::Candidate;
    use super::super::draft::tests::draft;
    use super::super::MoveTo;
    use super::*;

    /// The board of the draft tests with other rules.
    fn with(rules: Value) -> Draft {
        let plain = draft();
        let mut own = OwnRules::default();
        read_own_rules(&mut own, &rules).unwrap();
        Draft::with_rules(Arc::clone(plain.board()), Arc::clone(plain.rules()), own).unwrap()
    }

    fn via(x: f64, y: f64) -> Candidate {
        Candidate::Via {
            at: Point::new(x, y),
            diameter: None,
            drill: None,
        }
    }

    #[test]
    fn a_stricter_rule_holds_for_new_copper_and_for_the_shapes_of_the_board() {
        // The rim of the via is 0.25 from the SDA track along y = 0, and that
        // track is 0.4 from its hole.
        let place = via(3.0, 0.675);
        let mut plain = draft();
        assert_eq!(plain.add("GND", &place, false).unwrap()["ok"], true);
        let mut strict = with(json!({"min_hole_clearance": 0.41}));
        let answer = strict.add("GND", &place, false).unwrap();
        assert_eq!(
            answer["violations"][0]["rule"], "hole-clearance",
            "{answer}"
        );
        assert_eq!(answer["violations"][0]["requiredMm"], 0.41);

        let class = with(json!({"classes": {"Default": {"clearance": 0.3}}}));
        let shapes = class.board().shapes.iter();
        let mut copper =
            shapes.filter(|shape| shape.source == pcbcraft_domain::geometry::Source::Track);
        assert!(copper.all(|track| track.clearance_mm == 0.3));
        // What is asked of the draft as a board goes by them as well.
        assert_eq!(class.as_board().shapes[1].clearance_mm, 0.3);
    }

    #[test]
    fn answers_say_which_rules_are_not_those_of_the_project() {
        let rules = json!({"min_hole_clearance": 0.4, "classes": {"Default": {"via_drill": 0.2}}});
        let draft = with(rules.clone());
        let told = json!([
            {"rule": "min_hole_clearance", "mm": 0.4, "projectMm": 0.25},
            {"rule": "via_drill", "mm": 0.2, "projectMm": 0.3, "class": "Default"},
        ]);
        assert_eq!(draft.summary(None).unwrap()["ownRules"], told);
        assert_eq!(draft.summary(Some("GND")).unwrap()["ownRules"], told);
        let mut item = draft.items_json().remove(0);
        assert_eq!(item["kind"], "rules");
        item.as_object_mut().unwrap().remove("kind");
        assert_eq!(item, rules);
        let text = draft.own_rules_text().unwrap();
        assert!(
            text.contains("min_hole_clearance 0.4 mm, 0.25 mm in the project"),
            "{text}"
        );
        assert!(text.contains("via_drill of Default 0.2 mm"), "{text}");

        // The same as in the project is not another rule.
        let same = with(json!({"min_hole_clearance": 0.25}));
        assert!(same.own_rules_text().is_none() && same.items_json().is_empty());
        assert!(same.summary(None).unwrap().get("ownRules").is_none());
    }

    #[test]
    fn the_changes_can_be_looked_at_by_the_rules_of_the_project() {
        assert!(draft().by_project_rules().is_none());
        let mut loose = with(json!({"min_via_diameter": 0.3, "min_hole_clearance": 0.0}));
        let small = Candidate::Via {
            at: Point::new(8.0, -8.0),
            diameter: Some(0.4),
            drill: Some(0.2),
        };
        loose
            .move_part("R2", MoveTo::at(Point::new(0.0, -5.0)), false)
            .unwrap();
        assert_eq!(loose.add("GND", &small, false).unwrap()["ok"], true);
        let project = loose.by_project_rules().unwrap();
        assert_eq!(project.items_json(), loose.items_json()[1..]);
        let broken = &project.summary(None).unwrap()["violations"];
        assert_eq!(broken[0]["rule"], "via-diameter", "{broken}");
    }

    #[test]
    fn rules_that_are_no_map_of_lengths_are_refused() {
        let told = |rules: Value| {
            let own = &mut OwnRules::default();
            read_own_rules(own, &rules).unwrap_err().to_string()
        };
        assert!(told(json!([1])).contains("rules is a map"));
        assert!(told(json!({"classes": {"Default": 0.2}})).contains("Default is a map"));
        assert!(told(json!({"min_clearance": "wide"})).contains("min_clearance"));
    }
}

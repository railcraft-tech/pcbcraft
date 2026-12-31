//! Power inductors kept away from crystals, ADCs and other sensitive parts.

use pcbcraft_domain::geometry::distance;
use serde::Deserialize;
use serde_json::{json, Value};

use super::classify::{is_power_inductor, is_sensitive_part, is_shielded};
use super::model::{Model, Part};
use super::{finish, looked_at, number_schema, object_schema};
use crate::ports::{Finding, TestStatus};
use crate::validate::validator::Line;

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Settings {
    warn_mm: f64,
    fail_mm: f64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            warn_mm: 15.0,
            fail_mm: 8.0,
        }
    }
}

pub(super) fn schema() -> Value {
    object_schema(json!({
        "warnMm": number_schema(),
        "failMm": number_schema()
    }))
}

pub(super) fn run(model: &Model<'_>, settings: &Settings) -> Line {
    let mut findings = Vec::new();
    let sensitive: Vec<&Part> = model
        .parts
        .iter()
        .filter(|part| is_sensitive_part(part))
        .collect();
    let leaks = |part: &&Part| is_power_inductor(part) && !is_shielded(part);
    let inductors = model.parts.iter().filter(leaks);
    let inductors: Vec<&Part> = inductors.collect();
    for inductor in &inductors {
        for other in &sensitive {
            let gap = distance(inductor.center, other.center);
            let (status, limit) = if gap + 1e-6 < settings.fail_mm {
                (TestStatus::Failed, settings.fail_mm)
            } else if gap + 1e-6 < settings.warn_mm {
                (TestStatus::Warning, settings.warn_mm)
            } else {
                continue;
            };
            let same_side = inductor.back.zip(other.back).map(|(one, two)| one == two);
            let side = match same_side {
                Some(true) => ", on the same side",
                Some(false) => ", on the other side of the board",
                None => "",
            };
            let text = format!(
                "{} is {gap:.1} mm from {}{side}",
                inductor.reference, other.reference
            );
            findings.push(
                Finding::new(status, text)
                    .part(&inductor.reference)
                    .other_part(&other.reference)
                    .same_side(same_side)
                    .at(inductor.center)
                    .measured(gap, limit, "mm"),
            );
        }
    }
    let names = |parts: &[&Part], what, none| {
        looked_at(parts.iter().map(|part| part.reference.as_str()), what, none)
    };
    let notes = vec![
        names(&inductors, "inductors", "no inductor without a shield"),
        names(
            &sensitive,
            "parts that they can disturb",
            "no crystal, ADC, op-amp, or RF part is recognized",
        ),
    ];
    Line {
        notes,
        ..finish("inductor-leakage", findings)
    }
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use pcbcraft_domain::geometry::{FootprintName, Point};

    #[test]
    fn a_finding_says_whether_both_parts_are_on_the_same_side() {
        let mut board = quiet();
        let mut coil = FootprintName::named("L1", "Inductor_SMD:L_1210");
        coil.back = true;
        board.footprints.push(coil);
        for reference in ["Y1", "Y2"] {
            board
                .footprints
                .push(FootprintName::named(reference, "Crystal:Crystal_SMD_3225"));
        }
        board.footprints[1].back = true;
        board.shapes.push(pad("L1", "SW", Point::new(20.0, 20.0)));
        board.shapes.push(pad("Y1", "XIN", Point::new(25.0, 20.0)));
        board.shapes.push(pad("Y2", "XIN", Point::new(20.0, 30.0)));
        let lines = run(&board, &spec_only());
        let found = line(&lines, "inductor-leakage");
        assert_eq!(
            found.texts(),
            [
                "L1 is 5.0 mm from Y1, on the same side",
                "L1 is 10.0 mm from Y2, on the other side of the board",
            ]
        );
        assert_eq!(found.details[0].same_side, Some(true));
        assert_eq!(found.details[1].same_side, Some(false));
        assert_eq!(found.details[1].other_ref.as_deref(), Some("Y2"));
        assert_eq!(found.details[1].limit, Some(15.0));
    }
}

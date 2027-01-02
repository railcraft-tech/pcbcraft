//! Power inductors kept away from crystals, ADCs and other sensitive parts.

use pcbcraft_domain::geometry::distance;
use serde::Deserialize;
use serde_json::{json, Value};

use super::classify::{is_power_inductor, is_sensitive_part, shield_of, Shield};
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
    let coils = model.parts.iter().filter(|part| is_power_inductor(part));
    let coils: Vec<(&Part, Shield)> = coils.map(|part| (part, shield_of(part))).collect();
    let leaks = |own: &&(&Part, Shield)| matches!(own.1, Shield::Open | Shield::Unknown);
    let inductors: Vec<&Part> = coils.iter().filter(leaks).map(|own| own.0).collect();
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
    let found = |part: &Part| {
        let mut own = findings.iter();
        own.any(|finding: &Finding| finding.reference.as_deref() == Some(&part.reference))
    };
    let unknown = coils
        .iter()
        .filter(|own| own.1 == Shield::Unknown && found(own.0));
    let unknown: Vec<&str> = unknown.map(|own| own.0.reference.as_str()).collect();
    let by_card = coils.iter().filter_map(|(part, shield)| match shield {
        Shield::OfCard(words) => Some(format!("{} ({words})", part.reference)),
        _ => None,
    });
    let by_card: Vec<String> = by_card.collect();
    let mut notes = vec![
        names(&inductors, "inductors", "no inductor without a shield"),
        names(
            &sensitive,
            "parts that they can disturb",
            "no crystal, ADC, op-amp, or RF part is recognized",
        ),
    ];
    if !by_card.is_empty() {
        let own = by_card.iter().map(String::as_str);
        notes.push(looked_at(
            own,
            "left out, with a shield by the catalog card",
            "",
        ));
    }
    if !unknown.is_empty() {
        notes.push(format!(
            "{}. The datasheet says it. With a shield write `shielded` into the value, or run `components sync` for a catalog card that says so",
            looked_at(unknown, "nobody wrote down whether these have a shield", "")
        ));
    }
    Line {
        notes,
        ..finish("inductor-leakage", findings)
    }
}

#[cfg(test)]
mod tests {
    use super::super::model::Design;
    use super::super::test_support::*;
    use pcbcraft_domain::geometry::{BoardFacts, FootprintName, Point};
    use pcbcraft_domain::parts::{ElecParam, PartRecord, Supplier};

    fn card(category: &str, kind: &str) -> PartRecord {
        PartRecord {
            supplier: Supplier::Lcsc,
            part_id: "C1".into(),
            mpn: "X".into(),
            manufacturer: String::new(),
            package: String::new(),
            category: category.into(),
            description: String::new(),
            stock: None,
            price: None,
            price_quantity: None,
            library: None,
            parameters: vec![ElecParam {
                name: "Type".into(),
                value: kind.into(),
                si: None,
            }],
        }
    }

    #[test]
    fn a_catalog_card_can_say_that_a_coil_has_a_shield() {
        let mut board = quiet();
        for (reference, footprint) in [("L1", "Inductor_SMD:L_1210"), ("Y1", "Crystal:Crystal_SMD")]
        {
            let own = FootprintName::named(reference, footprint);
            board.footprints.push(own);
        }
        board.shapes.push(pad("L1", "SW", Point::new(20.0, 20.0)));
        board.shapes.push(pad("Y1", "XIN", Point::new(25.0, 20.0)));
        let run = |card: Option<PartRecord>| {
            let mut design = Design::default();
            design
                .coil_cards
                .extend(card.map(|own| ("L1".to_string(), own)));
            let facts = BoardFacts::default();
            let lines = run_with(&board, &facts, &design, &spec_only(), no_solver());
            let own = line(&lines, "inductor-leakage");
            (own.details.len(), own.notes.join("\n"))
        };
        for (category, kind, words) in [
            (
                "Power Inductors",
                "Magnetic Shielded Inductor",
                "Magnetic Shielded Inductor",
            ),
            (
                "Molding Power Inductors",
                "Molded inductor",
                "Molding Power Inductors",
            ),
        ] {
            let (findings, notes) = run(Some(card(category, kind)));
            assert_eq!(findings, 0, "{notes}");
            assert!(notes.contains(&format!("L1 ({words})")), "{notes}");
        }
        for own in [None, Some(card("Inductors (SMD)", "Molded"))] {
            let (findings, notes) = run(own);
            assert_eq!(findings, 1, "{notes}");
            assert!(notes.contains("write `shielded` into the value"), "{notes}");
        }
        // That it has none is known, so nothing is left to look up.
        let (findings, notes) = run(Some(card("Power Inductors", "Unshielded")));
        assert!(findings == 1 && !notes.contains("nobody"), "{notes}");
    }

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

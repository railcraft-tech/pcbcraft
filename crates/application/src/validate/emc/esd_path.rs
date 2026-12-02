//! TVS and ESD parts close to a connector, with ground vias right beside them.

use pcbcraft_domain::geometry::distance;
use serde::Deserialize;
use serde_json::{json, Value};

use super::classify::{is_connector, is_tvs};
use super::model::{Model, Part};
use super::nets::is_ground;
use super::{finish, number_schema, object_schema};
use crate::ports::TestStatus;
use crate::validate::spatial::PointGrid;
use crate::validate::validator::Line;

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Settings {
    max_mm: f64,
    search_mm: f64,
    via_radius_mm: f64,
    min_vias: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            max_mm: 15.0,
            search_mm: 50.0,
            via_radius_mm: 3.0,
            min_vias: 2,
        }
    }
}

pub(super) fn schema() -> Value {
    object_schema(json!({
        "maxMm": number_schema(),
        "searchMm": number_schema(),
        "viaRadiusMm": number_schema(),
        "minVias": { "type": "integer", "minimum": 0 }
    }))
}

pub(super) fn run(model: &Model<'_>, settings: &Settings) -> Line {
    let mut findings = Vec::new();
    let connectors: Vec<&Part> = model
        .parts
        .iter()
        .filter(|part| is_connector(part))
        .collect();
    let ground = PointGrid::new(
        model
            .vias
            .iter()
            .filter(|via| is_ground(&via.net))
            .map(|via| via.at),
        settings.via_radius_mm.max(1.0),
    );
    for device in model.parts.iter().filter(|part| is_tvs(part)) {
        let nearest = connectors
            .iter()
            .map(|connector| {
                (
                    distance(device.center, connector.center),
                    connector.reference.as_str(),
                )
            })
            .min_by(|left, right| left.0.total_cmp(&right.0));
        let Some((gap, connector)) = nearest else {
            continue;
        };
        if gap > settings.search_mm + 1e-6 {
            continue;
        }
        if gap + 1e-6 > settings.max_mm {
            findings.push((
                TestStatus::Warning,
                format!("{} is {gap:.1} mm from {connector}", device.reference),
            ));
        }
        let vias = ground.count_within(device.center, settings.via_radius_mm) as u32;
        if vias == 0 && settings.min_vias > 0 {
            findings.push((
                TestStatus::Failed,
                format!(
                    "{} has no ground via within {:.0} mm",
                    device.reference, settings.via_radius_mm
                ),
            ));
        } else if vias < settings.min_vias {
            findings.push((
                TestStatus::Warning,
                format!(
                    "{} has {vias} ground via within {:.0} mm",
                    device.reference, settings.via_radius_mm
                ),
            ));
        }
    }
    finish("esd-path", findings)
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use crate::ports::TestStatus;
    use pcbcraft_domain::geometry::{FootprintName, Point};

    #[test]
    fn a_tvs_needs_ground_vias_beside_it() {
        let mut board = bare();
        board.footprints.push(FootprintName {
            reference: "D1".into(),
            name: "Package_TO_SOT_SMD:SOT-23_TVS".into(),
        });
        board
            .shapes
            .push(pad("J1", "USB_D+", Point::new(10.0, 10.0)));
        board
            .shapes
            .push(pad("D1", "USB_D+", Point::new(14.0, 10.0)));
        board.shapes.push(pad("D1", "GND", Point::new(15.0, 10.0)));
        let lines = run(&board, &spec_only());
        assert_eq!(line(&lines, "esd-path").status, TestStatus::Failed);
        board.shapes.push(via("GND", Point::new(14.5, 11.5)));
        let lines = run(&board, &spec_only());
        assert_eq!(line(&lines, "esd-path").status, TestStatus::Warning);
        board.shapes.push(via("GND", Point::new(14.5, 8.5)));
        let lines = run(&board, &spec_only());
        assert_eq!(line(&lines, "esd-path").status, TestStatus::Passed);
    }
}

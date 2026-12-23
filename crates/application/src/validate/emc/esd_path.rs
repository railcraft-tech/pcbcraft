//! TVS and ESD parts close to the connector they protect, with ground vias
//! right beside their ground pads.

use serde::Deserialize;
use serde_json::{json, Value};

use super::classify::{is_connector, is_tvs};
use super::model::{pad_gap, Model, Part};
use super::nets::is_ground;
use super::{finish, number_schema, object_schema};
use crate::ports::{Finding, TestStatus};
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
    let ground = model.ground_points(settings.via_radius_mm.max(1.0));
    for device in model.parts.iter().filter(|part| is_tvs(part)) {
        let Some((gap, connector)) = protected(device, &connectors) else {
            continue;
        };
        if gap > settings.search_mm + 1e-6 {
            continue;
        }
        if gap + 1e-6 > settings.max_mm {
            let text = format!("{} is {gap:.1} mm from {connector}", device.reference);
            findings.push(
                Finding::new(TestStatus::Warning, text)
                    .part(&device.reference)
                    .other_part(connector)
                    .at(device.center)
                    .measured(gap, settings.max_mm, "mm"),
            );
        }
        // A clamp between two lines has no ground of its own.
        let Some((vias, pad)) = device
            .pads
            .iter()
            .filter(|pad| is_ground(&pad.net))
            .map(|pad| {
                let vias = ground.count_within(pad.at, settings.via_radius_mm);
                (vias as u32, pad)
            })
            .max_by_key(|(vias, _)| *vias)
        else {
            continue;
        };
        if vias >= settings.min_vias {
            continue;
        }
        let (status, count) = match vias {
            0 => (TestStatus::Failed, "no".to_string()),
            _ => (TestStatus::Warning, vias.to_string()),
        };
        let text = format!(
            "{} has {count} ground via within {:.0} mm",
            device.reference, settings.via_radius_mm
        );
        findings.push(
            Finding::new(status, text)
                .part(&device.reference)
                .pad(pad.number.as_deref())
                .net(&pad.net)
                .at(pad.at)
                .measured(vias.into(), settings.min_vias.into(), "vias"),
        );
    }
    finish("esd-path", findings)
}

/// The connector a clamp protects and the distance between their pads: the
/// nearest one on a shared line, else the nearest one at all.
fn protected<'a>(device: &Part, connectors: &[&'a Part]) -> Option<(f64, &'a str)> {
    let nearest = |shared: bool| {
        connectors
            .iter()
            .filter_map(|connector| {
                let gap = pad_gap(device, connector, |left, right| {
                    !shared
                        || (left.net == right.net && !left.net.is_empty() && !is_ground(&left.net))
                })?;
                Some((gap, connector.reference.as_str()))
            })
            .min_by(|left, right| left.0.total_cmp(&right.0))
    };
    nearest(true).or_else(|| nearest(false))
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use crate::ports::TestStatus;
    use pcbcraft_domain::geometry::{BoardGeometry, FootprintName, Point};

    /// A pin on `net` and a ground pin beside it.
    fn connector(board: &mut BoardGeometry, reference: &str, net: &str, at: Point) {
        board.shapes.push(pad(reference, net, at));
        board
            .shapes
            .push(pad(reference, "GND", Point::new(at.x, at.y - 2.0)));
    }

    #[test]
    fn a_tvs_needs_ground_vias_beside_it() {
        let mut board = bare();
        board
            .footprints
            .push(FootprintName::named("D1", "Package_TO_SOT_SMD:SOT-23_TVS"));
        connector(&mut board, "J1", "USB_D+", Point::new(10.0, 10.0));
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

    #[test]
    fn a_clamp_is_measured_to_the_connector_it_protects() {
        let mut board = quiet();
        board
            .footprints
            .push(FootprintName::named("D1", "Package_TO_SOT_SMD:SOT-23_TVS"));
        connector(&mut board, "J1", "SDA", Point::new(12.0, 10.0));
        connector(&mut board, "J2", "USB_D+", Point::new(44.0, 10.0));
        board
            .shapes
            .push(pad("D1", "USB_D+", Point::new(14.0, 10.0)));
        let lines = run(&board, &spec_only());
        // No ground pad, so nothing about vias.
        assert_eq!(
            line(&lines, "esd-path").texts(),
            vec!["D1 is 30.0 mm from J2"]
        );
    }
}

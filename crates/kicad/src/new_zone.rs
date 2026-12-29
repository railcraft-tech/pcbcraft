//! A copper zone as KiCad writes one that is not filled yet.

use pcbcraft_domain::geometry::{boundary_segments, IslandRule, PadLink, Pour};

use crate::draft::mm;
use crate::layout::quoted;

/// How far apart the lines are that KiCad draws along the edge of a zone.
const HATCH_MM: f64 = 0.5;

/// `net` is the name in quotes, or the number that files before KiCad 10 have
/// for it. The outline has only straight sides.
pub(crate) fn zone_form(id: &str, zone: &Pour, net: &str) -> String {
    let name = zone.net.as_deref().unwrap_or_default();
    let numbered = !net.starts_with('"');
    let named = if numbered {
        format!(" (net_name {})", quoted(name))
    } else {
        String::new()
    };
    let layers: Vec<String> = zone.layers.iter().map(|layer| quoted(layer)).collect();
    let on = if layers.len() == 1 { "layer" } else { "layers" };
    let title = match zone.name.as_str() {
        "" => String::new(),
        name => format!(" (name {})", quoted(name)),
    };
    let priority = match zone.priority {
        0 => String::new(),
        priority => format!(" (priority {priority})"),
    };
    let pads = match zone.pads {
        PadLink::Solid => " yes",
        PadLink::None => " no",
        PadLink::ThermalThrough => " thru_hole_only",
        PadLink::Thermal => "",
    };
    let islands = match zone.islands {
        IslandRule::Remove => "(island_removal_mode 0)".to_string(),
        IslandRule::Keep => "(island_removal_mode 1)".to_string(),
        IslandRule::RemoveBelow(area) => {
            let area = mm(area);
            format!("(island_removal_mode 2) (island_area_min {area})")
        }
    };
    let sides = boundary_segments(&zone.outline);
    let corners = sides.iter().map(|side| side.0);
    let corners: Vec<String> = corners
        .map(|at| format!("(xy {} {})", mm(at.x), mm(at.y)))
        .collect();
    format!(
        "(zone (net {net}){named} ({on} {}) (uuid \"{id}\"){title} (hatch edge {}){priority} \
         (connect_pads{pads} (clearance {})) (min_thickness {}) \
         (fill (thermal_gap {}) (thermal_bridge_width {}) {islands}) \
         (polygon (pts {})))",
        layers.join(" "),
        mm(HATCH_MM),
        mm(zone.gap_mm),
        mm(zone.min_width_mm),
        mm(zone.thermal_gap_mm),
        mm(zone.bridge_mm),
        corners.join(" "),
    )
}

#[cfg(test)]
mod tests {
    use pcbcraft_domain::geometry::{polygon, Point};

    use super::*;
    use crate::geometry::parse_board;

    #[test]
    fn a_zone_reads_back_as_it_was_written() {
        let corners = [(0.0, 0.0), (9.123456, 0.0), (9.0, 9.0)];
        let corners = corners.map(|(x, y)| Point::new(x, y));
        let plain = Pour {
            id: "z1".into(),
            name: "a \"b\"".into(),
            net: Some("GND".into()),
            layers: vec!["F.Cu".into(), "B.Cu".into()],
            outline: polygon(&corners),
            holes: Vec::new(),
            priority: 3,
            gap_mm: 0.15,
            min_width_mm: 0.12,
            pads: PadLink::Solid,
            thermal_gap_mm: 0.3,
            bridge_mm: 0.4,
            islands: IslandRule::RemoveBelow(1.5),
        };
        let other = Pour {
            name: String::new(),
            layers: vec!["B.Cu".into()],
            priority: 0,
            pads: PadLink::ThermalThrough,
            islands: IslandRule::Keep,
            ..plain.clone()
        };
        let layers = "(layers (0 \"F.Cu\" signal) (2 \"B.Cu\" signal))";
        for zone in [plain, other] {
            for (net, table) in [("\"GND\"", ""), ("7", "(net 7 \"GND\")")] {
                let form = zone_form("z1", &zone, net);
                let text = format!("(kicad_pcb (version 20240108) {layers} {table} {form})");
                assert_eq!(
                    parse_board(&text).unwrap().pours,
                    std::slice::from_ref(&zone),
                    "{text}"
                );
            }
        }
    }
}

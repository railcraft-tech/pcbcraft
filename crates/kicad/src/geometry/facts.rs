//! The stackup and the zones without copper of a `.kicad_pcb` file.

use anyhow::Result;
use pcbcraft_domain::geometry::{BoardFacts, Dielectric, EmptyZone};

use super::{copper_layers, net_of, net_table, zones::zone_layers};
use crate::board_text::board_sexp;
use crate::net::{atom_at, children, head, SExpr};
use crate::sexp_util::{child, number_at};

pub fn parse_facts(text: &str) -> Result<BoardFacts> {
    let expr = board_sexp(text)?;
    let nets = net_table(&expr);
    let copper = copper_layers(&expr);
    let empty_zones = children(&expr)
        .iter()
        .filter(|item| head(item) == Some("zone"))
        .filter(|zone| child(zone, "keepout").is_none())
        .filter(|zone| child(zone, "filled_polygon").is_none())
        .filter_map(|zone| {
            Some(EmptyZone {
                net: net_of(zone, &nets).filter(|net| !net.is_empty())?,
                layers: zone_layers(zone, &copper),
            })
        })
        .collect();
    let dielectrics = child(&expr, "setup")
        .and_then(|setup| child(setup, "stackup"))
        .map(dielectrics)
        // A stackup that disagrees with the layer table says nothing reliable.
        .filter(|found| found.len() + 1 == copper.len())
        .unwrap_or_default();
    let thickness = child(&expr, "general").and_then(|own| child(own, "thickness"));
    let thickness = thickness.and_then(|own| number_at(own, 1));
    Ok(BoardFacts {
        dielectrics,
        empty_zones,
        thickness_mm: thickness.filter(|mm| *mm > 0.0),
    })
}

/// One entry per gap between copper layers. A gap can hold several sheets:
/// further dielectric layers, or `addsublayer` inside one.
fn dielectrics(stackup: &SExpr) -> Vec<Dielectric> {
    let mut gaps: Vec<Vec<(f64, Option<f64>)>> = Vec::new();
    for item in children(stackup) {
        if head(item) != Some("layer") {
            continue;
        }
        if atom_at(item, 1).is_some_and(|name| name.ends_with(".Cu")) {
            gaps.push(Vec::new());
        } else if let Some(sheets) = gaps.last_mut() {
            for part in children(item) {
                match (head(part), number_at(part, 1)) {
                    (Some("thickness"), Some(mm)) if mm > 0.0 => sheets.push((mm, None)),
                    (Some("epsilon_r"), Some(epsilon)) if epsilon > 0.0 => {
                        if let Some(last) = sheets.last_mut() {
                            last.1 = Some(epsilon);
                        }
                    }
                    _ => {}
                }
            }
        }
    }
    // Below the last copper layer there is only mask and silk.
    gaps.pop();
    gaps.iter().map(|sheets| merged(sheets)).collect()
}

/// Sheets on top of each other are capacitors in series.
fn merged(sheets: &[(f64, Option<f64>)]) -> Dielectric {
    let thickness_mm = sheets.iter().map(|(mm, _)| mm).sum();
    let series: Option<f64> = sheets
        .iter()
        .map(|(mm, epsilon)| epsilon.map(|epsilon| mm / epsilon))
        .sum();
    Dielectric {
        thickness_mm,
        epsilon_r: series
            .filter(|sum| *sum > 0.0)
            .map(|sum| thickness_mm / sum),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board(stackup: &str) -> String {
        format!(
            r#"(kicad_pcb
  (general (thickness 1.2))
  (layers (0 "F.Cu" signal) (4 "In1.Cu" signal) (2 "B.Cu" signal))
  (setup (stackup {stackup}))
  (net 1 "GND")
  (zone (net 1) (net_name "GND") (layer "B.Cu") (polygon (pts (xy 0 0) (xy 1 0) (xy 1 1))))
  (zone (net 1) (net_name "GND") (layer "F.Cu") (polygon (pts (xy 0 0) (xy 1 0) (xy 1 1)))
    (filled_polygon (layer "F.Cu") (pts (xy 0 0) (xy 1 0) (xy 1 1))))
  (zone (net 1) (net_name "GND") (layer "F.Cu") (keepout (tracks not_allowed))
    (polygon (pts (xy 0 0) (xy 1 0) (xy 1 1)))))"#
        )
    }

    #[test]
    fn a_stackup_gives_the_insulation_and_only_zones_without_copper_are_listed() {
        let facts = parse_facts(&board(
            r#"(layer "F.SilkS" (type "Top Silk Screen"))
               (layer "F.Mask" (type "Top Solder Mask") (thickness 0.01))
               (layer "F.Cu" (type "copper") (thickness 0.035))
               (layer "dielectric 1" (type "prepreg") (thickness 0.1) (epsilon_r 4)
                 addsublayer (thickness 0.1) (epsilon_r 2))
               (layer "In1.Cu" (type "copper") (thickness 0.0152))
               (layer "dielectric 2" (type "core") (thickness 1.2))
               (layer "B.Cu" (type "copper") (thickness 0.035))
               (layer "B.Mask" (type "Bottom Solder Mask") (thickness 0.01))"#,
        ))
        .unwrap();
        assert_eq!(
            facts.empty_zones,
            [EmptyZone {
                net: "GND".into(),
                layers: vec!["B.Cu".into()],
            }]
        );
        assert_eq!(facts.thickness(), 1.2);
        assert_eq!(facts.dielectrics.len(), 2);
        assert!((facts.under_outer("F.Cu").unwrap() - 0.2).abs() < 1e-9);
        // 0.2 mm of 0.1/4 + 0.1/2 in series.
        let epsilon = facts.dielectrics[0].epsilon_r.unwrap();
        assert!((epsilon - 0.2 / 0.075).abs() < 1e-9, "{epsilon}");
        assert_eq!(facts.under_outer("B.Cu"), Some(1.2));
        assert_eq!(facts.dielectrics[1].epsilon_r, None);
        assert_eq!(facts.under_outer("In1.Cu"), None);
    }

    #[test]
    fn a_stackup_with_other_layers_than_the_board_is_ignored() {
        let facts = parse_facts(&board(
            r#"(layer "F.Cu" (thickness 0.035)) (layer "dielectric 1" (thickness 1.5)) (layer "B.Cu" (thickness 0.035))"#,
        ))
        .unwrap();
        assert!(facts.dielectrics.is_empty());
        assert_eq!(parse_facts("(kicad_pcb)").unwrap().thickness(), 1.6);
    }
}

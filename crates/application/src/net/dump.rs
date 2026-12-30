use std::fmt::Write as _;

use pcbcraft_domain::geometry::{Routed, TrackLayout};
use pcbcraft_domain::names::unknown;
use pcbcraft_domain::net::{direct_connections, CopperNet, NetGraph, Pin};
use thiserror::Error;

use crate::geometry::round_mm;

/// A net name that is not in the netlist. The message suggests close names.
#[derive(Debug, Error, PartialEq, Eq)]
#[error("{0}")]
pub struct DumpError(pub String);

impl DumpError {
    fn unknown(graph: &NetGraph, name: &str) -> Self {
        let names: Vec<&str> = graph.nets.iter().map(|net| net.name.as_str()).collect();
        Self(unknown("net", name, &names))
    }
}

/// Replace the star of each net called `name` with the copper joins between
/// its pins. Other nets keep their star.
pub fn use_direct_links(graph: &mut NetGraph, name: &str, layout: &TrackLayout) {
    for net in graph.nets.iter_mut().filter(|net| net.name == name) {
        net.connections = direct_connections(&net.name, &net.pins, layout);
    }
}

/// Pins of a net of two or more that no track or via run reaches. A pin
/// joined only through a pour is here too: a pour is not a join.
fn unjoined(net: &CopperNet) -> Vec<&Pin> {
    if net.pins.len() < 2 {
        return Vec::new();
    }
    net.pins
        .iter()
        .filter(|pin| {
            !net.connections
                .iter()
                .any(|connection| same(&connection.from, pin) || same(&connection.to, pin))
        })
        .collect()
}

fn same(left: &Pin, right: &Pin) -> bool {
    left.reference == right.reference && left.number == right.number
}

pub fn render_dump(graph: &NetGraph, name: &str, routed: &Routed) -> Result<String, DumpError> {
    let nets: Vec<&CopperNet> = graph.named(name).collect();
    if nets.is_empty() {
        return Err(DumpError::unknown(graph, name));
    }
    let mut out = String::new();
    for (index, net) in nets.iter().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        let _ = writeln!(
            out,
            "{}  tracks: {}  pins: {}",
            net.name,
            widths(&net.track_widths_mm),
            net.pins.len()
        );
        let _ = writeln!(out, "{}", routed_line(routed));
        out.push('\n');
        if net.connections.is_empty() {
            out.push_str("(no pin-to-pin connections)\n");
        } else {
            for connection in &net.connections {
                let _ = writeln!(
                    out,
                    "{} ---- {}",
                    end_label(&connection.from),
                    end_label(&connection.to)
                );
            }
        }
        let loose = unjoined(net);
        if !loose.is_empty() {
            let labels: Vec<String> = loose.iter().map(|pin| end_label(pin)).collect();
            let _ = writeln!(out, "\nno track join: {}", labels.join(" "));
        }
    }
    Ok(out)
}

/// `routed: 12.4 mm (F.Cu 10 mm, B.Cu 2.4 mm)  vias: 2`
fn routed_line(routed: &Routed) -> String {
    let layers: Vec<String> = routed
        .layers
        .iter()
        .map(|(layer, length)| format!("{layer} {} mm", trim(*length)))
        .collect();
    let layers = if layers.is_empty() {
        String::new()
    } else {
        format!(" ({})", layers.join(", "))
    };
    format!(
        "routed: {} mm{layers}  vias: {}",
        trim(routed.total()),
        routed.vias
    )
}

/// The same nets as [`render_dump`], as data: each net with its track widths,
/// its routed length, its pins, its pin-to-pin joins, and the pins no join reaches.
pub fn dump_json(
    graph: &NetGraph,
    name: &str,
    routed: &Routed,
) -> Result<serde_json::Value, DumpError> {
    let nets: Vec<&CopperNet> = graph.named(name).collect();
    if nets.is_empty() {
        return Err(DumpError::unknown(graph, name));
    }
    let pin = |pin: &Pin| serde_json::json!({"ref": pin.reference, "pin": pin.number, "name": pin.label()});
    let layers: serde_json::Map<String, serde_json::Value> = routed
        .layers
        .iter()
        .map(|(layer, length)| (layer.clone(), round_mm(*length).into()))
        .collect();
    let routed = serde_json::json!({
        "totalMm": round_mm(routed.total()),
        "layersMm": layers,
        "vias": routed.vias,
    });
    let nets = nets
        .iter()
        .map(|net| {
            let connections: Vec<_> = net
                .connections
                .iter()
                .map(|connection| serde_json::json!({"from": pin(&connection.from), "to": pin(&connection.to)}))
                .collect();
            serde_json::json!({
                "name": net.name,
                "trackWidthsMm": net.track_widths_mm,
                "routed": routed,
                "pins": net.pins.iter().map(pin).collect::<Vec<_>>(),
                "connections": connections,
                "unjoined": unjoined(net).into_iter().map(pin).collect::<Vec<_>>(),
            })
        })
        .collect();
    Ok(serde_json::Value::Array(nets))
}

fn widths(values: &[f64]) -> String {
    if values.is_empty() {
        return "none".into();
    }
    values
        .iter()
        .map(|value| format!("{} mm", trim(*value)))
        .collect::<Vec<_>>()
        .join(", ")
}

fn trim(value: f64) -> String {
    let text = format!("{value:.4}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

fn end_label(pin: &Pin) -> String {
    format!("{}.{}", pin.reference, pin.label())
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcbcraft_domain::net::{Connection, NetGraph, Pin};

    fn pin(reference: &str, number: &str, name: &str) -> Pin {
        Pin {
            reference: reference.into(),
            number: number.into(),
            name: name.into(),
        }
    }

    #[test]
    fn dump_lists_each_join_once() {
        let graph = NetGraph {
            components: Vec::new(),
            nets: vec![CopperNet {
                name: "GND".into(),
                track_widths_mm: vec![0.25, 0.5],
                pins: vec![pin("C1", "2", ""), pin("R1", "2", ""), pin("R2", "1", "")],
                connections: vec![
                    Connection {
                        name: "GND".into(),
                        from: pin("R1", "2", ""),
                        to: pin("R2", "1", ""),
                    },
                    Connection {
                        name: "GND".into(),
                        from: pin("R2", "1", ""),
                        to: pin("C1", "2", ""),
                    },
                ],
            }],
            ..NetGraph::default()
        };
        let text = render_dump(&graph, "GND", &Routed::default()).unwrap();
        assert!(text.starts_with("GND  tracks: 0.25 mm, 0.5 mm"));
        assert!(text.contains("R1.2 ---- R2.1"));
        assert!(text.contains("R2.1 ---- C1.2"));
        assert!(!text.contains("R1.2 ---- C1.2"), "{text}");
        assert_eq!(text.matches("R1.2 ---- R2.1").count(), 1, "{text}");
        let value = dump_json(&graph, "GND", &Routed::default()).unwrap();
        assert_eq!(value[0]["name"], "GND");
        assert_eq!(value[0]["pins"].as_array().unwrap().len(), 3);
        assert_eq!(value[0]["connections"][0]["from"]["ref"], "R1");
        assert_eq!(value[0]["connections"][0]["to"]["pin"], "1");
        assert!(dump_json(&graph, "VBUS", &Routed::default()).is_err());
    }

    #[test]
    fn a_missing_name_suggests_the_close_one() {
        let graph = NetGraph {
            components: Vec::new(),
            nets: vec![pcbcraft_domain::net::copper_net(
                "GND",
                Vec::new(),
                Vec::new(),
            )],
            ..NetGraph::default()
        };
        let err = render_dump(&graph, "gnd", &Routed::default()).unwrap_err();
        assert_eq!(err.to_string(), "no net 'gnd'; did you mean 'GND'?");
    }

    #[test]
    fn a_pin_without_a_join_is_listed_and_kept_in_the_pins() {
        use pcbcraft_domain::geometry::{PadAt, PieceKind, Point, TrackPiece};
        let at = |reference: &str, number: &str, x: f64| PadAt {
            net: "ADC".into(),
            reference: reference.into(),
            number: number.into(),
            at: Point::new(x, 0.0),
            layers: vec!["F.Cu".into()],
            outlines: vec![pcbcraft_domain::geometry::rectangle(
                Point::new(x, 0.0),
                1.0,
                1.0,
            )],
        };
        let layout = TrackLayout {
            // The track ends 0.4 mm from the centre of R2.1, still on its copper.
            pieces: vec![TrackPiece {
                net: "ADC".into(),
                layer: "F.Cu".into(),
                width: 0.2,
                kind: PieceKind::Segment {
                    start: Point::new(0.0, 0.0),
                    end: Point::new(9.6, 0.0),
                },
            }],
            vias: Vec::new(),
            pads: vec![
                at("R1", "1", 0.0),
                at("R2", "1", 10.0),
                at("U1", "42", 20.0),
            ],
        };
        let mut graph = NetGraph {
            components: Vec::new(),
            nets: vec![pcbcraft_domain::net::copper_net(
                "ADC",
                vec![pin("R1", "1", ""), pin("R2", "1", ""), pin("U1", "42", "")],
                vec![0.2],
            )],
            ..NetGraph::default()
        };
        use_direct_links(&mut graph, "ADC", &layout);
        let routed = layout.routed("ADC");
        let text = render_dump(&graph, "ADC", &routed).unwrap();
        assert!(
            text.contains("\nrouted: 9.6 mm (F.Cu 9.6 mm)  vias: 0\n"),
            "{text}"
        );
        assert!(text.contains("R1.1 ---- R2.1"), "{text}");
        assert!(text.ends_with("no track join: U1.42\n"), "{text}");
        let value = dump_json(&graph, "ADC", &routed).unwrap();
        assert_eq!(value[0]["routed"]["layersMm"]["F.Cu"], 9.6);
        assert_eq!(value[0]["routed"]["totalMm"], 9.6);
        assert_eq!(value[0]["pins"].as_array().unwrap().len(), 3);
        assert_eq!(value[0]["unjoined"][0]["ref"], "U1");
    }
}

use std::fmt::Write as _;

use pcbcraft_domain::geometry::TrackLayout;
use pcbcraft_domain::net::{direct_connections, CopperNet, NetGraph, Pin};
use thiserror::Error;

#[derive(Debug, Error, PartialEq, Eq)]
#[error("no net '{0}'")]
pub struct DumpError(pub String);

/// Replace each net's star with the copper joins between its pins.
pub fn use_direct_links(graph: &mut NetGraph, layout: &TrackLayout) {
    for net in &mut graph.nets {
        let pins = pins_of(net);
        net.connections = direct_connections(&net.name, &pins, layout);
    }
}

fn pins_of(net: &CopperNet) -> Vec<Pin> {
    let mut pins = Vec::new();
    for connection in &net.connections {
        remember(&mut pins, &connection.from);
        remember(&mut pins, &connection.to);
    }
    pins
}

fn remember(pins: &mut Vec<Pin>, pin: &Pin) {
    if pins
        .iter()
        .any(|have| have.reference == pin.reference && have.number == pin.number)
    {
        return;
    }
    pins.push(pin.clone());
}

pub fn render_dump(graph: &NetGraph, name: &str) -> Result<String, DumpError> {
    let nets: Vec<&CopperNet> = graph.named(name).collect();
    if nets.is_empty() {
        return Err(DumpError(name.to_string()));
    }
    let mut out = String::new();
    for (index, net) in nets.iter().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        let _ = writeln!(
            out,
            "{}  tracks: {}",
            net.name,
            widths(&net.track_widths_mm)
        );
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
    }
    Ok(out)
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
        };
        let text = render_dump(&graph, "GND").unwrap();
        assert!(text.starts_with("GND  tracks: 0.25 mm, 0.5 mm"));
        assert!(text.contains("R1.2 ---- R2.1"));
        assert!(text.contains("R2.1 ---- C1.2"));
        assert!(!text.contains("R1.2 ---- C1.2"), "{text}");
        assert_eq!(text.matches("R1.2 ---- R2.1").count(), 1, "{text}");
    }

    #[test]
    fn a_missing_name_is_an_error() {
        let err = render_dump(&NetGraph::default(), "GND").unwrap_err();
        assert!(err.to_string().contains("GND"));
    }
}

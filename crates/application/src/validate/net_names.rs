//! Every schematic net has a name the designer gave it.

use std::path::Path;

use anyhow::{Context, Result};
use pcbcraft_domain::net::{CopperNet, Pin};
use serde::Deserialize;
use serde_json::Value;

use super::scheduler::TestContext;
use super::validator::{project_schema, ready_jobs, Job, Line, ValidatorInterface};
use crate::ports::TestStatus;

pub struct NetNames;

#[derive(Deserialize)]
struct Spec {
    project: String,
}

impl ValidatorInterface for NetNames {
    fn type_name(&self) -> &'static str {
        "NetNames"
    }

    fn schema(&self) -> Value {
        project_schema()
    }

    fn run(&self, file_name: &str, spec: &Value, ctx: &TestContext<'_>) -> Result<Vec<Job>> {
        let spec: Spec = serde_json::from_value(spec.clone()).context("spec NetNames")?;
        let graph = ctx.graph.load(Path::new(&spec.project))?;
        Ok(ready_jobs(file_name, lines(file_name, &graph.nets)))
    }
}

/// KiCad's name for a junction that nobody labeled.
fn is_automatic(name: &str) -> bool {
    name.trim().starts_with("Net-(")
}

/// A pin that touches nothing. It is not a net waiting for a label.
fn is_unconnected(name: &str) -> bool {
    name.trim().starts_with("unconnected-(")
}

fn lines(file_name: &str, nets: &[CopperNet]) -> Vec<Line> {
    let mut nets: Vec<&CopperNet> = nets
        .iter()
        .filter(|net| !is_unconnected(&net.name))
        .collect();
    nets.sort_by(|left, right| {
        left.name
            .cmp(&right.name)
            .then(pin_list(left).cmp(&pin_list(right)))
    });
    if nets.is_empty() {
        return vec![Line {
            name: file_name.to_string(),
            subtest: false,
            status: TestStatus::Passed,
            details: vec!["no nets".into()],
            assertions: 1,
        }];
    }
    nets.into_iter()
        .map(|net| {
            let name = line_name(&net.name);
            if has_name(&net.name) {
                return Line::passed(&name, Vec::new());
            }
            let pins = pin_list(net);
            Line {
                name,
                subtest: true,
                status: TestStatus::Failed,
                details: if pins.is_empty() {
                    Vec::new()
                } else {
                    vec![pins]
                },
                assertions: 1,
            }
        })
        .collect()
}

fn has_name(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty() && !is_automatic(name)
}

fn line_name(name: &str) -> String {
    let name = name.trim();
    if name.is_empty() {
        "(none)".into()
    } else {
        name.to_string()
    }
}

fn pin_list(net: &CopperNet) -> String {
    let mut pins = Vec::new();
    for connection in &net.connections {
        remember(&mut pins, &connection.from);
        remember(&mut pins, &connection.to);
    }
    pins.sort();
    pins.dedup();
    pins.join(" ")
}

fn remember(pins: &mut Vec<String>, pin: &Pin) {
    let label = format!("{}.{}", pin.reference, pin.number);
    if !pins.iter().any(|have| have == &label) {
        pins.push(label);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pcbcraft_domain::net::{copper_net, Pin};

    fn pins(pairs: &[(&str, &str)]) -> Vec<Pin> {
        pairs
            .iter()
            .map(|(reference, number)| Pin {
                reference: (*reference).into(),
                number: (*number).into(),
                name: String::new(),
            })
            .collect()
    }

    #[test]
    fn each_named_net_is_a_passing_subtest() {
        let lines = lines(
            "nets",
            &[
                copper_net("GND", pins(&[("R1", "2"), ("C1", "2")]), vec![]),
                copper_net("+3V3", pins(&[("R1", "1"), ("U1", "8")]), vec![]),
            ],
        );
        assert_eq!(lines.len(), 2);
        assert!(lines.iter().all(|line| line.subtest));
        assert!(lines.iter().all(|line| line.status == TestStatus::Passed));
        assert_eq!(lines[0].name, "+3V3");
        assert_eq!(lines[1].name, "GND");
    }

    #[test]
    fn an_automatic_name_fails_and_lists_the_pins() {
        let lines = lines(
            "nets",
            &[
                copper_net("GND", pins(&[("R1", "2"), ("C1", "2")]), vec![]),
                copper_net("Net-(D2-K)", pins(&[("D2", "1"), ("R8", "1")]), vec![]),
                copper_net("unconnected-(U1-Pad5)", pins(&[("U1", "5")]), vec![]),
            ],
        );
        assert_eq!(lines.len(), 2);
        assert!(lines.iter().all(|line| line.subtest));
        assert_eq!(lines[0].name, "GND");
        assert_eq!(lines[0].status, TestStatus::Passed);
        assert_eq!(lines[1].status, TestStatus::Failed);
        assert_eq!(lines[1].name, "Net-(D2-K)");
        assert_eq!(lines[1].details, vec!["D2.1 R8.1".to_string()]);
    }

    #[test]
    fn an_unconnected_pin_is_not_a_missing_name() {
        let lines = lines(
            "nets",
            &[copper_net(
                "unconnected-(U1G-PIO0_0-Pad54)",
                pins(&[("U1G", "54")]),
                vec![],
            )],
        );
        assert_eq!(lines[0].status, TestStatus::Passed);
        assert!(!lines[0].subtest);
        assert_eq!(lines[0].details, vec!["no nets".to_string()]);
    }

    #[test]
    fn an_empty_name_fails() {
        let lines = lines(
            "nets",
            &[copper_net("  ", pins(&[("R1", "1"), ("R2", "1")]), vec![])],
        );
        assert_eq!(lines[0].status, TestStatus::Failed);
        assert!(lines[0].subtest);
        assert_eq!(lines[0].name, "(none)");
        assert_eq!(lines[0].details, vec!["R1.1 R2.1".to_string()]);
    }

    #[test]
    fn an_empty_board_passes() {
        let lines = lines("nets", &[]);
        assert_eq!(lines[0].status, TestStatus::Passed);
        assert_eq!(lines[0].details, vec!["no nets".to_string()]);
    }

    #[test]
    fn one_named_net_is_still_a_subtest() {
        let lines = lines(
            "nets",
            &[copper_net(
                "/CHG_INT",
                pins(&[("U3", "1"), ("U1", "2")]),
                vec![],
            )],
        );
        assert_eq!(lines.len(), 1);
        assert!(lines[0].subtest);
        assert_eq!(lines[0].status, TestStatus::Passed);
        assert_eq!(lines[0].name, "/CHG_INT");
    }
}

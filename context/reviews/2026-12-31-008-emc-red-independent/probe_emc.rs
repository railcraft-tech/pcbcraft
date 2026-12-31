//! Odtworzenia zarzutów z przeglądu: każda próba drukuje wynik testów EMCValidator
//! dla małej płytki. Plik wkłada się do kopii repozytorium jako
//! crates/application/src/validate/emc/probe_emc.rs z `#[cfg(test)] mod probe_emc;`.
use super::model::Design;
use super::test_support::*;
use crate::ports::TestStatus;
use crate::product::{Port, Product};
use crate::validate::validator::Line;
use pcbcraft_domain::geometry::{BoardFacts, BoardGeometry, FootprintName, Point, Shape};
use serde_json::{json, Value};

fn at(x: f64, y: f64) -> Point {
    Point::new(x, y)
}

fn show(title: &str, lines: &[Line], only: &[&str]) {
    println!("\n## {title}");
    for line in lines {
        let is_named = only.contains(&line.name.as_str());
        if only.is_empty() && line.status == TestStatus::Passed || !only.is_empty() && !is_named {
            continue;
        }
        println!("  {:?} {}", line.status, line.name);
        for text in line.texts() {
            println!("      - {text}");
        }
        for note in &line.notes {
            println!("      note: {note}");
        }
    }
    let bad = lines.iter().filter(|line| line.status != TestStatus::Passed);
    let bad: Vec<String> = bad.map(|own| format!("{}={:?}", own.name, own.status)).collect();
    println!("  not passed in the whole run: {}", bad.join(", "));
}

fn values(all: &[(&str, &str)]) -> std::collections::HashMap<String, String> {
    all.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

fn with_ports(ports: &[&str], own: &[(&str, &str)]) -> Design {
    let cable = Port { cable: Some(1.0), ..Port::default() };
    Design {
        values: values(own),
        product: Product {
            ports: Some(ports.iter().map(|p| (p.to_string(), cable.clone())).collect()),
            ..Product::default()
        },
        ..Design::default()
    }
}

fn numbered(board: &mut BoardGeometry, part: &str, pads: &[(&str, f64, f64)]) {
    for (index, (net, x, y)) in pads.iter().enumerate() {
        let number = (index + 1).to_string();
        board.shapes.extend(numbered_pad(part, &number, net, at(*x, *y), &["F.Cu"]));
    }
}

fn wire(net: &str, layer: &str, from: (f64, f64), to: (f64, f64), width: f64) -> Shape {
    segment_track(net, layer, at(from.0, from.1), at(to.0, to.1), width)
}

fn two_layers() -> BoardFacts {
    stackup(&[1.5])
}

#[test]
fn a_dnp_capacitor() {
    for (title, unfitted, value) in [
        ("A1 C1 100nF fitted", false, "100nF"),
        ("A2 C1 100nF NOT FITTED (DNP)", true, "100nF"),
        ("A3 C1 is 22pF", false, "22pF"),
    ] {
        let mut board = quiet();
        numbered(&mut board, "U1", &[("+3V3", 30.0, 30.0), ("GND", 31.0, 30.0)]);
        numbered(&mut board, "C1", &[("+3V3", 30.0, 32.0), ("GND", 31.0, 32.0)]);
        let mut design = Design { values: values(&[("C1", value)]), ..Design::default() };
        if unfitted {
            design.unfitted.insert("C1".into());
        }
        let lines = run_with_design(&board, &design, &spec_only());
        show(title, &lines, &["decoupling"]);
    }
}

#[test]
fn b_dnp_clamp() {
    for (title, unfitted, ports) in [
        ("B1 USB, only a TVS, fitted, product.ports given", false, true),
        ("B2 USB, only a TVS, NOT FITTED, product.ports given", true, true),
        ("B3 USB, only a TVS, NOT FITTED, no product.ports", true, false),
    ] {
        let mut board = bare();
        board.copper_layers = four_layers();
        board.shapes.push(zone("GND", "In1.Cu", at(50.0, 40.0), 100.0, 80.0));
        board.footprints.push(FootprintName::named("J1", "Connector_USB:USB_Micro-B"));
        board.footprints.push(FootprintName::named("D1", "Package_TO_SOT_SMD:SOT-23_TVS"));
        numbered(&mut board, "J1", &[("DATA", 10.0, 10.0), ("GND", 10.0, 8.0)]);
        numbered(&mut board, "D1", &[("DATA", 14.0, 10.0), ("GND", 15.0, 10.0)]);
        numbered(&mut board, "U1", &[("DATA", 30.0, 10.0), ("GND", 31.0, 10.0)]);
        board.shapes.push(wire("GND", "F.Cu", (15.0, 10.0), (15.9, 10.0), 0.3));
        board.shapes.push(via("GND", at(15.9, 10.0)));
        let mut design = if ports { with_ports(&["J1"], &[]) } else { Design::default() };
        if unfitted {
            design.unfitted.insert("D1".into());
        }
        let facts = stackup(&[0.2, 1.2, 0.2]);
        let lines = run_with(&board, &facts, &design, &spec_only(), no_solver());
        show(title, &lines, &["io-filtering", "esd-path", "port-protection"]);
    }
}

#[test]
fn c_one_filter_for_all_pins() {
    let mut board = quiet();
    board.footprints.push(FootprintName::named("J1", "Connector_USB:USB_Micro-B"));
    numbered(&mut board, "J1", &[
        ("VBUS", 10.0, 10.0), ("USB_D-", 10.65, 10.0), ("USB_D+", 11.3, 10.0), ("GND", 12.0, 10.0),
    ]);
    numbered(&mut board, "FB1", &[("VBUS", 14.0, 14.0), ("VBUS_F", 15.0, 14.0)]);
    let lines = run(&board, &spec_only());
    show("C1 USB: a ferrite in VBUS only, D+ and D- bare, no product.ports", &lines, &["io-filtering", "port-protection"]);
}

fn run_beside(layer: &str, layers: usize, facts: &BoardFacts, gap: f64, piece: f64, total: f64) -> Vec<Line> {
    let mut board = quiet();
    if layers == 4 {
        board.copper_layers = four_layers();
        board.shapes.push(zone("GND", "In1.Cu", at(50.0, 40.0), 100.0, 80.0));
    }
    let mut x = 5.0;
    while x < 5.0 + total - 1e-9 {
        for (net, y) in [("SPI_CLK", 38.0), ("ADC_IN", 38.0 + 0.2 + gap)] {
            board.shapes.push(wire(net, layer, (x, y), (x + piece, y), 0.2));
        }
        x += piece;
    }
    run_with_facts(&board, facts, &spec_only())
}

#[test]
fn d_crosstalk() {
    let only = ["crosstalk"];
    show("D1 2 layers, H 1.5, W 0.2, gap 0.41 mm, 90 mm in one piece", &run_beside("F.Cu", 2, &two_layers(), 0.41, 90.0, 90.0), &only);
    show("D2 2 layers, gap 0.10 mm, 90 mm in one piece", &run_beside("F.Cu", 2, &two_layers(), 0.10, 90.0, 90.0), &only);
    show("D3 2 layers, gap 0.10 mm, the same 90 mm in pieces of 4.5 mm", &run_beside("F.Cu", 2, &two_layers(), 0.10, 4.5, 90.0), &only);
    show("D4 4 layers, H 0.2, gap 0.10 mm, 90 mm on F.Cu", &run_beside("F.Cu", 4, &stackup(&[0.2, 1.2, 0.2]), 0.10, 90.0, 90.0), &only);
    show("D5 4 layers, gap 0.10 mm, 90 mm on In2.Cu", &run_beside("In2.Cu", 4, &stackup(&[0.2, 1.2, 0.2]), 0.10, 90.0, 90.0), &only);
}

fn six(net: &str) -> BoardGeometry {
    let mut board = bare();
    board.shapes.truncate(1);
    board.copper_layers = ["F.Cu", "In1.Cu", "In2.Cu", "In3.Cu", "In4.Cu", "B.Cu"].map(String::from).to_vec();
    board.shapes.push(zone("GND", "In1.Cu", at(50.0, 40.0), 100.0, 80.0));
    board.shapes.push(zone(net, "In4.Cu", at(50.0, 40.0), 100.0, 80.0));
    board
}

#[test]
fn e_stackup() {
    show("E1 six layers S/GND/S/S/+3V3/S", &run(&six("+3V3"), &spec_only()), &["stackup"]);
    show("E2 six layers S/GND/S/S/GND/S", &run(&six("GND"), &spec_only()), &["stackup"]);
    let mut board = bare();
    board.shapes.truncate(1);
    board.copper_layers = four_layers();
    board.shapes.push(zone("GND", "In1.Cu", at(50.0, 40.0), 100.0, 80.0));
    board.shapes.push(zone("+3V3", "In2.Cu", at(13.0, 40.0), 26.0, 80.0));
    board.shapes.push(wire("SPI_CLK", "B.Cu", (30.0, 40.0), (90.0, 40.0), 0.2));
    show("E3 S/GND/S/S, 26 % pour of +3V3 on In2, a clock on B.Cu beside it", &run_with_facts(&board, &stackup(&[0.2, 1.2, 0.2]), &spec_only()), &["stackup", "clock-routing", "ground-plane"]);
}

#[test]
fn f_reference_change() {
    let mut board = bare();
    board.shapes.truncate(1);
    board.copper_layers = four_layers();
    board.shapes.push(zone("GND", "In1.Cu", at(50.0, 40.0), 100.0, 80.0));
    board.shapes.push(zone("+3V3", "In2.Cu", at(50.0, 40.0), 100.0, 80.0));
    board.shapes.push(wire("SPI_CLK", "F.Cu", (20.0, 40.0), (40.0, 40.0), 0.2));
    board.shapes.push(wire("SPI_CLK", "B.Cu", (40.0, 40.0), (60.0, 40.0), 0.2));
    board.shapes.extend(through_via("SPI_CLK", at(40.0, 40.0), &four_layers()));
    let facts = stackup(&[0.2, 1.2, 0.2]);
    show("F1 S/GND/+3V3/S, a clock through the board, no ground via, no capacitor", &run_with_facts(&board, &facts, &spec_only()), &["return-path"]);
    board.shapes.extend(through_via("GND", at(40.6, 40.0), &four_layers()));
    show("F2 the same with a ground via beside it, still NO capacitor between GND and +3V3", &run_with_facts(&board, &facts, &spec_only()), &["return-path"]);
}

#[test]
fn g_split_plane() {
    let mut board = quiet();
    board.shapes.remove(1);
    for x in [24.5, 75.5] {
        board.shapes.push(zone("GND", "B.Cu", at(x, 40.0), 49.0, 80.0));
    }
    board.shapes.push(wire("SPI_CLK", "F.Cu", (20.0, 38.0), (80.0, 38.0), 0.2));
    show("G1 2 layers, GND cut in two halves with 2 mm between, a clock of 60 mm across the cut", &run_with_facts(&board, &two_layers(), &spec_only()), &["ground-plane", "clock-routing", "return-path"]);

    let mut board = quiet();
    board.shapes.remove(1);
    board.shapes.push(zone("GND", "B.Cu", at(50.0, 24.0), 100.0, 48.0 + 2.0));
    board.shapes.push(wire("SPI_CLK", "F.Cu", (10.0, 65.0), (90.0, 65.0), 0.2));
    show("G2 2 layers, 80 mm of a clock with no ground below at all (pour on 62 %)", &run_with_facts(&board, &two_layers(), &spec_only()), &["ground-plane", "clock-routing", "return-path"]);
}

#[test]
fn h_ports() {
    let port = |pads: &[(&str, &[(&str, f64, f64)])]| {
        let mut board = quiet();
        for (part, own) in pads {
            numbered(&mut board, part, own);
        }
        board
    };
    let only = ["port-protection"];
    let j = ("J1", &[("SENSE", 10.0, 10.0), ("GND", 12.0, 10.0)][..]);
    let bead = port(&[j, ("FB1", &[("SENSE", 14.0, 10.0), ("ADC", 15.0, 10.0)]), ("U1", &[("ADC", 20.0, 10.0), ("GND", 21.0, 10.0)])]);
    show("H1 a ferrite bead alone in front of a chip", &run_with_design(&bead, &with_ports(&["J1"], &[("FB1", "600R")]), &spec_only()), &only);
    let coil = port(&[j, ("L1", &[("SENSE", 14.0, 10.0), ("ADC", 15.0, 10.0)]), ("U1", &[("ADC", 20.0, 10.0), ("GND", 21.0, 10.0)])]);
    show("H2 a 10 uH coil alone", &run_with_design(&coil, &with_ports(&["J1"], &[("L1", "10uH")]), &spec_only()), &only);
    let rc = port(&[j, ("R1", &[("SENSE", 14.0, 10.0), ("ADC", 15.0, 10.0)]), ("C1", &[("ADC", 17.0, 10.0), ("GND", 18.0, 10.0)]), ("U1", &[("ADC", 20.0, 10.0), ("GND", 21.0, 10.0)])]);
    show("H3 10 ohm and 100 nF", &run_with_design(&rc, &with_ports(&["J1"], &[("R1", "10R"), ("C1", "100nF")]), &spec_only()), &only);
    let rail = port(&[j, ("R1", &[("SENSE", 14.0, 10.0), ("+3V3", 15.0, 10.0)]), ("U1", &[("+3V3", 20.0, 10.0), ("GND", 21.0, 10.0)])]);
    show("H4 10 ohm into a supply that has NO capacitor on the whole board", &run_with_design(&rail, &with_ports(&["J1"], &[("R1", "10R")]), &spec_only()), &only);
    let bare_line = port(&[j, ("U1", &[("SENSE", 20.0, 10.0), ("GND", 21.0, 10.0)])]);
    show("H5 a chip straight on the connector, no product.ports in pcbcraft.yaml", &run(&bare_line, &spec_only()), &only);
}

#[test]
fn i_switch_node() {
    for net in ["SW", "PHASE", "VSW", "SW1", "BUCK_SW"] {
        let mut board = quiet();
        board.shapes.push(zone(net, "F.Cu", at(50.0, 40.0), 20.0, 20.0));
        numbered(&mut board, "L1", &[(net, 50.0, 40.0), ("+3V3", 65.0, 40.0)]);
        numbered(&mut board, "U1", &[(net, 45.0, 40.0), ("GND", 38.0, 40.0)]);
        show(&format!("I a switch node of 400 mm2 called {net}"), &run(&board, &spec_only()), &["switching-copper"]);
    }
}

#[test]
fn j_stitching() {
    for pitch in [14.0, 20.0, 24.0] {
        let mut board = bare();
        board.shapes.push(zone("GND", "F.Cu", at(50.0, 40.0), 100.0, 80.0));
        let (nx, ny) = ((100.0 / pitch) as i32 + 1, (80.0 / pitch) as i32 + 1);
        for i in 0..=nx {
            for j in 0..=ny {
                let p = at((i as f64) * pitch, (j as f64) * pitch);
                if p.x <= 99.0 && p.y <= 79.0 {
                    board.shapes.push(via("GND", at(p.x.max(1.0), p.y.max(1.0))));
                }
            }
        }
        // The right and the lower edge, so that only the grid decides.
        for k in 0..=(100.0 / pitch) as i32 {
            board.shapes.push(via("GND", at((k as f64 * pitch).clamp(1.0, 99.0), 79.0)));
        }
        for k in 0..=(80.0 / pitch) as i32 {
            board.shapes.push(via("GND", at(99.0, (k as f64 * pitch).clamp(1.0, 79.0))));
        }
        show(&format!("J a square grid of ground vias, pitch {pitch} mm, 500 MHz"), &run(&board, &spec_only()), &["via-stitching"]);
    }
}

#[test]
fn k_crystal_frequency() {
    for (title, key) in [("K1 frequencies: SYSCK (the net)", "SYSCK"), ("K2 frequencies: Y1 (the part)", "Y1")] {
        let mut board = quiet();
        numbered(&mut board, "Y1", &[("SYSCK", 5.0, 38.0), ("GND", 5.0, 36.0)]);
        board.shapes.push(wire("SYSCK", "F.Cu", (5.0, 38.0), (95.0, 38.0), 0.2));
        let design = Design {
            product: Product { frequencies: [(key.to_string(), 50e6)].into_iter().collect(), ..Product::default() },
            ..Design::default()
        };
        show(title, &run_with_design(&board, &design, &spec_only()), &["clock-routing"]);
    }
}

#[test]
fn l_island_limit() {
    let mut board = quiet();
    board.shapes.remove(1);
    for x in [16.0, 50.0, 84.0] {
        board.shapes.push(zone("GND", "B.Cu", at(x, 40.0), 32.0, 80.0));
    }
    let _: Value = json!({});
    show("L three separate pieces of GND, nothing joins them", &run(&board, &spec_only()), &["ground-plane"]);
}

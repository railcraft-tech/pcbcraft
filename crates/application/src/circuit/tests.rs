use std::cell::RefCell;
use std::time::Duration;

use pcbcraft_domain::circuit::RawPlot;
use serde_json::{json, Map, Value};

use super::{Circuit, Ends, Known, PartKind, SweepArgs, TransientArgs};
use crate::ports::CircuitSimulator;
use crate::schematic::Basis;

const LIMIT: Duration = Duration::from_secs(1);

/// Answers each netlist with the same numbers and keeps it.
struct Simulator {
    plot: anyhow::Result<RawPlot, String>,
    asked: RefCell<String>,
}

impl Simulator {
    fn new(names: &[&str], real: &[&[f64]], imaginary: &[&[f64]]) -> Self {
        let columns = |all: &[&[f64]]| all.iter().map(|own| own.to_vec()).collect();
        Self {
            plot: Ok(RawPlot {
                names: names.iter().map(|name| name.to_string()).collect(),
                real: columns(real),
                imaginary: columns(imaginary),
                ..RawPlot::default()
            }),
            asked: RefCell::default(),
        }
    }
}

impl CircuitSimulator for Simulator {
    fn run(&self, netlist: &str, _: Duration) -> anyhow::Result<RawPlot> {
        *self.asked.borrow_mut() = netlist.to_string();
        self.plot.clone().map_err(anyhow::Error::msg)
    }
}

fn add(circuit: &mut Circuit, kind: PartKind, name: &str, nets: [&str; 2], value: Value) {
    let added = circuit.add(kind, name, nets.map(String::from), value);
    added.unwrap_or_else(|err| panic!("{name}: {err:#}"));
}

fn refused(kind: PartKind, value: Value) -> String {
    let mut circuit = Circuit::empty(None).unwrap();
    let nets = ["A", "GND"].map(String::from);
    let err = circuit.add(kind, "X", nets, value).unwrap_err();
    format!("{err:#}")
}

fn map(value: Value) -> Map<String, Value> {
    serde_json::from_value(value).unwrap()
}

fn over_time(value: Value) -> TransientArgs {
    serde_json::from_value(value).unwrap()
}

/// The part of a netlist that the arguments of one source make.
fn source(value: Value) -> String {
    let mut circuit = Circuit::empty(None).unwrap();
    add(&mut circuit, PartKind::Voltage, "V1", ["A", "GND"], value);
    let netlist = circuit.netlist(&over_time(json!({"time": 1}))).unwrap();
    let line = netlist.lines().nth(1).unwrap();
    line.strip_prefix("vs1 n1 0 ").unwrap().to_string()
}

#[test]
fn sources_over_time() {
    for (value, wanted) in [
        (json!(12), "DC 1.2e1"),
        (json!("3.3V"), "DC 3.3e0"),
        (
            json!({"step": [0, 20], "at": "1us", "rise": "1us"}),
            "PWL(0e0 0e0 1e-6 0e0 2e-6 2e1)",
        ),
        (json!({"step": ["5V", 0]}), "PWL(0e0 5e0 1e-8 0e0)"),
        (
            json!({"points": [["1ms", 1], [2, "2V"]]}),
            "PWL(0e0 1e0 1e-3 1e0 2e0 2e0)",
        ),
        (
            json!({"pulse": [-1, 1], "period": 4, "width": 2, "rise": 1}),
            "PULSE(-1e0 1e0 0e0 1e0 1e0 1e0 4e0)",
        ),
    ] {
        assert_eq!(source(value.clone()), wanted, "{value}");
    }
}

#[test]
fn wrong_arguments_say_what_is_right() {
    for (kind, value, wanted) in [
        (
            PartKind::Resistor,
            json!("10uF"),
            "'10uF' is not a value such as 4k7",
        ),
        (PartKind::Resistor, json!(-1), "value is below 0"),
        (PartKind::Resistor, json!({}), "needs a value"),
        (
            PartKind::Capacitor,
            json!({"value": 0}),
            "value has to be above 0",
        ),
        (
            PartKind::Capacitor,
            json!({"value": 1e-6, "ers": 1}),
            "no key 'ers'; known: 'esl', 'esr'",
        ),
        (
            PartKind::Capacitor,
            json!({"value": 1e-6, "keeps": 30}),
            "above 0 and up to 1",
        ),
        (
            PartKind::Capacitor,
            json!({"value": 1e-6, "keeps": {"0V": 1}}),
            "two or more",
        ),
        (
            PartKind::Capacitor,
            json!({"value": 1e-6, "keeps": {"0V": 1, "1uF": 0.2}}),
            "'1uF' is not a value",
        ),
        (
            PartKind::Bead,
            json!({"value": "600R", "keeps": {"0V": 1, "22V": 0.2}}),
            "only a capacitor",
        ),
        (
            PartKind::Voltage,
            json!({"at": 1}),
            "needs one of value, step, points, pulse",
        ),
        (
            PartKind::Voltage,
            json!({"value": 1, "step": [0, 1]}),
            "only one of",
        ),
        (
            PartKind::Voltage,
            json!({"value": 1, "at": 1}),
            "at means nothing with value",
        ),
        (
            PartKind::Voltage,
            json!({"points": [[1, 1], [1, 2]]}),
            "times of points grow",
        ),
        (
            PartKind::Voltage,
            json!({"pulse": [0, 1]}),
            "needs its period",
        ),
        (
            PartKind::Voltage,
            json!({"pulse": [0, 1], "period": 1, "width": 1}),
            "fit into the period",
        ),
        (PartKind::Diode, json!("0.7V"), "described by a map"),
        (PartKind::Diode, json!({"forward": 0.7}), "forward and at"),
        (
            PartKind::Diode,
            json!({"forward": 0.7, "at": 1, "clamp": 30}),
            "belong together",
        ),
        (
            PartKind::Diode,
            json!({"forward": 0.7, "at": 1, "breakdown": 30, "clamp": 20, "clamp_at": 1}),
            "clamp is a voltage above breakdown",
        ),
        (
            PartKind::Diode,
            json!({"forward": 0.7, "at": 1, "breakdown": 30, "both_ways": true}),
            "neither forward nor at",
        ),
        (PartKind::Load, json!({"power": 6}), "undervoltage lockout"),
    ] {
        let err = refused(kind, value.clone());
        assert!(err.contains(wanted), "{value}: {err}");
    }
}

#[test]
fn a_bead_is_read_from_the_ways_people_write_it() {
    use super::arguments::{kind_of, written};
    for text in ["600R", "600R 2A", "600R@100MHz", "600Ω @ 100MHz", "FB600R"] {
        assert_eq!(kind_of("FB3", text), Some(PartKind::Bead));
        assert_eq!(written(PartKind::Bead, text).unwrap(), 600.0, "{text}");
    }
    assert_eq!(kind_of("L3", "600R@100MHz"), Some(PartKind::Bead));
    assert_eq!(kind_of("L3", "10uH"), Some(PartKind::Inductor));
    assert_eq!(kind_of("U3", "600R"), None);
    for link in ["0", "0R"] {
        assert_eq!(kind_of("FB4", link), Some(PartKind::Resistor));
    }
    let err = written(PartKind::Bead, "Ferrite").unwrap_err().to_string();
    assert!(err.contains("impedance at 100 MHz"), "{err}");

    let mut circuit = Circuit::empty(None).unwrap();
    let bead = json!({ "value": "600R", "resistance": "0.4Ω" });
    add(&mut circuit, PartKind::Bead, "FB1", ["A", "B"], bead);
    let without = circuit.without(&["FB1".into()]).unwrap();
    assert_eq!(without.parts()[0]["kind"], "resistor");
}

#[test]
fn a_mosfet_is_described_by_its_datasheet() {
    let nets = json!({ "drain": "OUT", "gate": "G", "source": "VIN" });
    let good = json!({ "channel": "p", "threshold": "1.5V", "resistance": "50mΩ", "at": "10V" });
    let mut circuit = Circuit::empty(None).unwrap();
    let ends = Ends::read(PartKind::Mosfet, nets.clone()).unwrap();
    circuit
        .add(PartKind::Mosfet, "Q1", ends.clone(), good.clone())
        .unwrap();
    assert_eq!(circuit.nets(), ["OUT", "VIN", "G"]);
    assert_eq!(circuit.parts()[0]["nets"], nets);
    circuit
        .set("Q1", map(json!({ "ciss": "1nF", "crss": "100pF" })))
        .unwrap();
    assert_eq!(circuit.parts()[0]["nets"], nets);

    for (key, value, wanted) in [
        ("channel", json!("x"), "\"n\" or \"p\""),
        ("threshold", json!("-1.5V"), "above 0"),
        ("at", json!("1V"), "above the threshold"),
        ("resistance", Value::Null, "needs resistance and at"),
        ("ciss", json!("1nF"), "belong together"),
        ("gate", json!("G"), "gate"),
    ] {
        let mut args = map(good.clone());
        args.insert(key.into(), value);
        let added = circuit.add(PartKind::Mosfet, "Q2", ends.clone(), args.into());
        let err = format!("{:#}", added.unwrap_err());
        assert!(err.contains(wanted), "{key}: {err}");
    }
    let err = Ends::read(PartKind::Mosfet, json!(["OUT", "VIN"])).unwrap_err();
    assert!(format!("{err:#}").contains("drain"), "{err:#}");
    assert!(Ends::read(PartKind::Resistor, nets).is_err());
}

#[test]
fn a_change_keeps_what_it_does_not_name() {
    let mut circuit = Circuit::empty(None).unwrap();
    let step = json!({"step": [0, 12], "at": "1us"});
    add(&mut circuit, PartKind::Voltage, "V1", ["A", "GND"], step);
    let cap = json!({"value": "10uF", "esr": "5mΩ"});
    add(&mut circuit, PartKind::Capacitor, "C1", ["A", "GND"], cap);

    let before = circuit.clone();
    circuit.set("C1", map(json!({"value": "4uF"}))).unwrap();
    circuit.set("V1", map(json!({"step": [0, 24]}))).unwrap();
    let parts = circuit.parts();
    assert_eq!(parts[0]["at"], "1us");
    assert_eq!(
        (&parts[1]["value"], &parts[1]["esr"]),
        (&json!("4uF"), &json!("5mΩ"))
    );
    assert_eq!(before.parts()[1]["value"], "10uF");

    circuit.set("V1", map(json!({"value": 5}))).unwrap();
    assert_eq!(circuit.parts()[0].get("at"), None);
    circuit.set("C1", map(json!({"esr": null}))).unwrap();
    assert_eq!(circuit.gaps(), ["no ESR: C1"]);
    // A change that is refused changes nothing.
    assert!(circuit.set("C1", map(json!({"value": "x"}))).is_err());
    assert_eq!(circuit.parts()[1]["value"], "4uF");
    circuit.remove("C1").unwrap();
    assert!(circuit.set("C1", map(json!({"value": 1}))).is_err());
}

#[test]
fn a_part_keeps_one_share_or_a_capacitor_one_for_each_voltage() {
    let with = |kind, value| {
        let mut circuit = Circuit::empty(None).unwrap();
        add(&mut circuit, kind, "X", ["A", "GND"], value);
        add(
            &mut circuit,
            PartKind::Resistor,
            "R",
            ["A", "GND"],
            json!(1),
        );
        circuit.netlist(&over_time(json!({"time": 1}))).unwrap()
    };
    let share = with(PartKind::Capacitor, json!({"value": "10uF", "keeps": 0.3}));
    assert!(share.contains("c1 m1 0 3e-6\n"), "{share}");
    let share = with(PartKind::Bead, json!({"value": "600R", "keeps": 0.15}));
    assert!(share.contains("rp1 m1 0 9e1\n"), "{share}");
    // In the order of the voltages, in which the keys of a map are not.
    let keeps = json!({"100V": 0.1, "0V": 1, "22V": 0.2});
    let curve = with(PartKind::Capacitor, json!({"value": "1uF", "keeps": keeps}));
    for wanted in [
        "b1 m1 0 V = abs(v(w1)) < ",
        "sgn(v(w1)) * (2.2e1 + 2 * ",
        "sgn(v(w1)) * (1e2 + ",
        "c1 w1 0 1e-6\nf1 0 w1 vi1 1\n",
    ] {
        assert!(curve.contains(wanted), "{wanted}\n{curve}");
    }
}

#[test]
fn an_answer_over_frequency_names_a_capacitor_without_a_voltage() {
    let mut circuit = Circuit::empty(None).unwrap();
    add(
        &mut circuit,
        PartKind::Voltage,
        "V1",
        ["IN", "GND"],
        json!(24),
    );
    let keeps = json!({"value": "10uF", "keeps": {"0V": 1, "24V": 0.2}});
    for (name, nets) in [("C1", ["IN", "GND"]), ("C2", ["IN", "OUT"])] {
        add(&mut circuit, PartKind::Capacitor, name, nets, keeps.clone());
    }
    add(
        &mut circuit,
        PartKind::Resistor,
        "R1",
        ["OUT", "GND"],
        json!(5),
    );
    let at_rest = |out: f64| {
        let simulator = Simulator::new(&["v(n1)", "v(n3)"], &[&[24.0], &[out]], &[]);
        let notes = circuit.bias_notes(&simulator, LIMIT).unwrap();
        assert!(simulator.asked.borrow().contains("\n.op\n"));
        notes
    };
    assert!(at_rest(0.0).is_empty());
    assert_eq!(
        at_rest(24.0),
        ["no voltage across it at rest, so all of its capacitance: C2"]
    );
    // C1 has 24 V, and C2 30 V.
    assert_eq!(
        at_rest(-6.0),
        ["the voltage at rest is beyond the 24 V up to which the capacitance is known: C2. From there on it does not fall here, so there may be less of it"]
    );
}

#[test]
fn a_message_of_the_simulator_names_the_net() {
    let mut circuit = Circuit::empty(None).unwrap();
    add(
        &mut circuit,
        PartKind::Voltage,
        "V1",
        ["VIN", "GND"],
        json!(5),
    );
    let simulator = Simulator {
        plot: Err("check node n1".into()),
        asked: RefCell::default(),
    };
    let args = over_time(json!({"time": "1ms"}));
    let err = circuit.transient(&simulator, &args, LIMIT).unwrap_err();
    assert_eq!(err.to_string(), "check node VIN");
}

#[test]
fn the_time_and_the_steps_have_limits() {
    let mut circuit = Circuit::empty(None).unwrap();
    add(
        &mut circuit,
        PartKind::Voltage,
        "V1",
        ["VIN", "GND"],
        json!(5),
    );
    let ask = |args: Value| circuit.netlist(&over_time(args));
    assert!(ask(json!({"time": "1ms"}))
        .unwrap()
        .contains(".tran 1e-6 1e-3 0 1e-6\n"));
    for (args, wanted) in [
        (json!({"time": 0}), "time has to be above 0"),
        (json!({"time": 1, "step": 2}), "at most time"),
        (json!({"time": 1, "step": "1ns"}), "take a longer one"),
        (json!({"time": "1V"}), "'1V' is not a value such as 100us"),
    ] {
        let err = format!("{:#}", ask(args.clone()).unwrap_err());
        assert!(err.contains(wanted), "{args}: {err}");
    }
}

#[test]
fn an_impedance_and_a_gain_are_data() {
    let mut circuit = Circuit::empty(None).unwrap();
    add(
        &mut circuit,
        PartKind::Voltage,
        "V1",
        ["IN", "GND"],
        json!(5),
    );
    add(
        &mut circuit,
        PartKind::Resistor,
        "R1",
        ["IN", "OUT"],
        json!(5),
    );
    let simulator = Simulator::new(
        &["frequency", "v(n1)", "v(n3)"],
        &[&[10.0, 100.0], &[0.0, 0.0], &[1.0, 0.0]],
        &[&[0.0, 0.0], &[0.0, 0.0], &[0.0, 0.1]],
    );
    let sweep: SweepArgs = serde_json::from_value(json!({"from": 10, "to": "100Hz"})).unwrap();
    let impedance = circuit
        .impedance(&simulator, "OUT", None, &sweep, LIMIT)
        .unwrap();
    assert_eq!(
        impedance["max"],
        json!({"hz": 10.0, "ohm": 1.0, "degrees": 0.0})
    );
    assert_eq!(
        impedance["min"],
        json!({"hz": 100.0, "ohm": 0.1, "degrees": 90.0})
    );
    assert!(simulator
        .asked
        .borrow()
        .contains("iz 0 n3 DC 0 AC 1\n.ac dec 30 1e1 1e2\n"));

    let gain = circuit
        .gain(&simulator, "V1", "OUT", &sweep, LIMIT)
        .unwrap();
    assert_eq!(gain["points"][1]["db"], json!(-20.0));
    assert!(simulator.asked.borrow().contains("DC 5e0 AC 1\n"));
    let err = circuit.gain(&simulator, "R1", "OUT", &sweep, LIMIT);
    assert!(err.unwrap_err().to_string().contains("no voltage source"));
    let err = circuit.impedance(&simulator, "OUTT", None, &sweep, LIMIT);
    assert!(err.unwrap_err().to_string().contains("did you mean 'OUT'"));
}

fn supply() -> std::rc::Rc<Basis> {
    let draft = crate::schematic::tests::supply_sheet();
    std::rc::Rc::new(draft.as_basis())
}

#[test]
fn parts_come_from_the_schematic() {
    let basis = supply();
    let nothing = Known::new();
    let circuit = Circuit::from_schematic(&basis, &["R1".into()], &nothing, None).unwrap();
    let row = json!({
        "name": "R1", "kind": "resistor", "value": 10e3, "nets": ["+5V", "Net-(U1-EN)"]
    });
    assert_eq!(circuit.parts(), json!([row]));
    let gaps = circuit.gaps().join("\n");
    assert!(gaps.contains("on +5V but not in the circuit: U1"), "{gaps}");

    let err = Circuit::from_schematic(&basis, &["U1".into()], &nothing, None).unwrap_err();
    let err = format!("{err:#}");
    assert!(err.contains("only R, C, L, and FB"), "{err}");
    let err = Circuit::from_schematic(&basis, &["C77".into()], &nothing, None).unwrap_err();
    assert!(format!("{err:#}").contains("no part 'C77'"));
    let known = Known::from([("C77".into(), map(json!({ "esr": "5mΩ" })))]);
    let err = Circuit::from_schematic(&basis, &["R1".into()], &known, None).unwrap_err();
    assert!(format!("{err:#}").contains("no part 'C77'"));
}

/// A part with a pin on `VBUS` and one on `VIN`, and what somebody knows of it.
fn told(reference: &str, value: &str, pins: [&str; 2], known: Value) -> anyhow::Result<Circuit> {
    use pcbcraft_domain::net::{copper_net, Component, NetGraph, Pin};
    let pin = |index: usize| Pin {
        reference: reference.into(),
        number: (index + 1).to_string(),
        name: pins[index].into(),
    };
    let graph = NetGraph {
        nets: vec![
            copper_net("VBUS", vec![pin(0)], vec![]),
            copper_net("VIN", vec![pin(1)], vec![]),
        ],
        components: vec![Component {
            reference: reference.into(),
            value: value.into(),
            in_bom: true,
            in_pos_files: true,
            ..Component::default()
        }],
        ..NetGraph::default()
    };
    let known = Known::from([(reference.into(), map(known))]);
    Circuit::from_graph(&graph, &known, None)
}

#[test]
fn a_fuse_is_its_cold_resistance_when_somebody_says_it() {
    let fuse = told("F1", "500mA", ["~", "~"], json!({ "value": "0.3Ω" })).unwrap();
    let row = json!({
        "name": "F1", "kind": "resistor", "value": "0.3Ω", "nets": ["VBUS", "VIN"]
    });
    assert_eq!(fuse.parts(), json!([row]));
    let gaps = fuse.gaps().join("\n");
    assert!(gaps.contains("neither gets warm nor opens: F1"), "{gaps}");
    let err = format!(
        "{:#}",
        told("F1", "500mA", ["~", "~"], json!({})).unwrap_err()
    );
    assert!(err.contains("cold resistance by the datasheet"), "{err}");
}

#[test]
fn a_diode_is_taken_by_its_reference_when_its_pins_say_which_way_it_conducts() {
    let forward = || json!({ "forward": "0.5V", "at": "1A" });
    let nets = |pins, known| {
        let own = told("D1", "SS34", pins, known).unwrap().parts();
        own[0]["nets"].clone()
    };
    assert_eq!(nets(["K", "A"], forward()), json!(["VIN", "VBUS"]));
    assert_eq!(nets(["A", "K"], forward()), json!(["VBUS", "VIN"]));
    let clamp = json!({ "breakdown": "26V", "both_ways": true });
    assert_eq!(nets(["A1", "A2"], clamp), json!(["VBUS", "VIN"]));
    let error = |pins, known| format!("{:#}", told("D1", "SS34", pins, known).unwrap_err());
    let err = error(["1", "2"], forward());
    assert!(err.contains("which one is the anode"), "{err}");
    let err = error(["K", "A"], json!({}));
    assert!(err.contains("forward and at"), "{err}");
}

#[test]
fn a_bead_with_a_part_number_takes_its_value_from_who_knows_it() {
    let taken = |known: Value| told("FB1", "BLM18AG601SN1D", ["", ""], known);
    let bead = taken(json!({ "value": "600R", "resistance": "0.4Ω" })).unwrap();
    let row = json!({
        "name": "FB1", "kind": "bead", "value": "600R", "resistance": "0.4Ω", "nets": ["VBUS", "VIN"]
    });
    assert_eq!(bead.parts(), json!([row]));
    let err = format!("{:#}", taken(json!({ "resistance": "0.4Ω" })).unwrap_err());
    assert!(err.contains("give the bead a value of its own"), "{err}");
}

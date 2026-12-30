//! Proposed regression tests for the review fixtures. Run with rustc --test.
//! No changes to the workspace test registry or the user's KiCad project.
use std::io::Write;
use std::process::{Command, Stdio};

// Each included script ends with the expression "results". Append assertions
// inside Rhai so tests use the original numbers before formatting for the CLI.
fn check(script: &str, assertions: &str) {
    let source = format!("{script};\n{assertions}\ntrue");
    let mut child = Command::new("pcbcraft")
        .args(["script", "run", "-"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("pcbcraft on PATH");
    child
        .stdin
        .take()
        .unwrap()
        .write_all(source.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    assert!(
        out.status.success() && String::from_utf8_lossy(&out.stdout).trim() == "true",
        "{}\n{}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
}

#[test]
fn e01_damping_removes_the_peak() {
    check(
        include_str!("filter.rhai"),
        r#"
        if results.len() != 4 { throw "missing filter sweep"; }
        for i in [0,2] {
            let peak = results[i].largestDelta;
            if abs(peak.db - 10.17) > 0.02 || abs(peak.hz - 340000.0) > 3000 ||
               abs(results[i].deltaAt1MHzDb + 17.58) > 0.02 ||
               results[i+1].largestDelta.db >= 0 { throw results; }
        }
    "#,
    );
}

#[test]
fn e02_halving_capacitance_changes_the_step_but_not_the_dc_drop() {
    check(
        include_str!("pdn.rhai"),
        r#"
        if results.len() != 2 { throw "missing capacitance"; }
        for (r,i) in results {
            if abs(r.at10kHzOhm - [0.0477014,0.0493944][i]) > 0.00001 ||
               abs(r.at6usV - [3.28420,3.27838][i]) > 0.0001 ||
               abs(r.settledV - 3.275) > 0.0001 { throw r; }
        }
    "#,
    );
}

#[test]
fn e03_iec_61000_4_29_related_hold_up_crossings() {
    check(
        include_str!("dropout.rhai"),
        r#"
        if results.len() != 4 { throw "missing interruption"; }
        for i in [0,2] {
            let x = results[i].crossings;
            if x.len() != 2 || x[0].rising || !x[1].rising ||
               abs(x[1].time-x[0].time-0.000908) > 0.000002 ||
               results[i+1].crossings.len() != 0 ||
               abs(results[i+1].minV-4.59) > 0.002 { throw results; }
        }
    "#,
    );
}

#[test]
fn e04_iec_61000_4_2_related_local_pin_stress() {
    check(
        include_str!("clamp.rhai"),
        r#"
        if results.len() != 6 { throw "missing return path"; }
        for (r,i) in results {
            if abs(r.pinMaxV - [8.62,11.71,18.36][i%3]) > 0.03 ||
               abs(r.pinMaxV - results[i%3].pinMaxV) > 0.002 ||
               abs(r.tvsMaxV - 8.0) > 0.2 { throw r; }
        }
    "#,
    );
}

#[test]
fn e05_iec_61000_4_5_related_resistor_energy_is_even_in_current() {
    check(
        include_str!("surge.rhai"),
        r#"
        if results.len() != 4 { throw "missing pulse"; }
        for (r,i) in results {
            let sign = [1.0,-1.0][i%2];
            if abs(r.currentA - sign*2.0) > 0.001 ||
               abs(r.portV - sign*16.0) > 0.001 ||
               abs(r.energyJ - 0.000320) > 0.0000002 { throw r; }
        }
    "#,
    );
}

#[test]
fn e06_iec_61000_4_4_related_train_accumulates_charge() {
    check(
        include_str!("eft.rhai"),
        r#"
        if results.len() != 4 { throw "missing pulse train"; }
        for i in [0,2] {
            let x = results[i+1].crossings;
            if abs(results[i].peakV-0.09516) > 0.0002 ||
               results[i].crossings.len() != 0 || x.len() != 3 ||
               !x[0].rising || x[1].rising || !x[2].rising ||
               abs(results[i+1].peakV-0.2017) > 0.0003 { throw results; }
        }
    "#,
    );
}

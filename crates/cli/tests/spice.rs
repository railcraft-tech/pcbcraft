//! `spice run` with ngspice. Run with `make test-spice`.

use std::io::Write;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use serde_json::Value;

struct Dir(PathBuf);

impl Dir {
    fn new(name: &str) -> Self {
        let name = format!("pcbcraft-spice-run-{name}-{}", std::process::id());
        let dir = std::env::temp_dir().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    /// The exit code, stdout, and stderr.
    fn run(&self, netlist: &str, args: &[&str]) -> (Option<i32>, String, String) {
        let mut child = Command::new(env!("CARGO_BIN_EXE_pcbcraft"))
            .args(["spice", "run", "-"])
            .args(args)
            .current_dir(&self.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(netlist.as_bytes()).unwrap();
        drop(stdin);
        let output = child.wait_with_output().unwrap();
        let text = |bytes| String::from_utf8(bytes).unwrap();
        (
            output.status.code(),
            text(output.stdout),
            text(output.stderr),
        )
    }

    fn answer(&self, netlist: &str, args: &[&str]) -> Value {
        let (code, stdout, stderr) = self.run(netlist, args);
        assert_eq!(code, Some(0), "{stderr}");
        serde_json::from_str(&stdout).unwrap()
    }
}

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn near(value: &Value, wanted: f64) {
    let value = value.as_f64().expect("a number");
    let error = (value - wanted).abs() / wanted.abs();
    assert!(error < 0.01, "{value} is not {wanted}");
}

#[test]
#[ignore = "needs ngspice"]
fn ngspice_calculates_a_netlist_of_every_analysis() {
    let dir = Dir::new("analyses");
    // 1 kΩ and 159.155 nF have their corner at 1 kHz.
    let filter = "* a filter\nV1 in 0 DC 5 AC 1\nR1 in out 1k\nC1 out 0 159.155n\n";
    let all =
        format!("{filter}.op\n.ac dec 10 1 1Meg\n.dc V1 0 5 1\n.noise v(out) V1 dec 5 1 1k\n");
    let own = dir.answer(&all, &["--signal", "V(OUT)", "--points", "100"]);
    let analysis = |name: &str| {
        let all = own["analyses"].as_array().unwrap().iter();
        let mut all = all.filter(|own| own["analysis"].as_str().unwrap().starts_with(name));
        all.next().unwrap()["signals"]["v(out)"].clone()
    };
    near(&analysis("Operating")["value"], 5.0);
    near(&analysis("DC")["max"], 5.0);
    let sweep = analysis("AC");
    let points = sweep["points"].as_array().unwrap();
    let corner = points.iter().find(|own| own[0] == 1000.0).unwrap();
    near(&corner[1], 0.5_f64.sqrt());
    near(&corner[2], -45.0);

    // An emitter follower: a part that a script has no model for.
    let follower = "VCC c 0 12\nVIN b 0 5\nQ1 c b e BC\nRE e 0 1k\n\
                    .model BC NPN(IS=1e-14\n+ BF=200)\n.op\n";
    let own = dir.answer(follower, &[]);
    near(&own["analyses"][0]["signals"]["v(e)"]["value"], 4.31);

    let (code, _, stderr) = dir.run("Q1 a a 0 NONE\nV1 a 0 1\n.op\n", &[]);
    assert_eq!(code, Some(1));
    assert!(stderr.contains("none"), "{stderr}");

    let sweep = format!("{filter}.ac dec 10 1 1Meg\n");
    let (code, _, stderr) = dir.run(&sweep, &["--format", "png", "--signal", "v(out)"]);
    assert_eq!(code, Some(0), "{stderr}");
    let picture = std::fs::read(dir.0.join("spice.png")).unwrap();
    assert!(picture.starts_with(b"\x89PNG"));
}

/// What a file includes is beside it, and what `.control` prints is in the answer.
#[test]
#[ignore = "needs ngspice"]
fn ngspice_takes_includes_and_commands() {
    let dir = Dir::new("commands");
    std::fs::create_dir_all(dir.0.join("parts")).unwrap();
    let file = |name: &str, text: &str| std::fs::write(dir.0.join(name), text).unwrap();
    file(
        "parts/r.lib",
        ".subckt half a b\nR1 a b 1k\nR2 b 0 1k\n.ends\n",
    );
    file(
        "parts/divider.cir",
        ".include r.lib\nV1 a 0 PULSE(0 4 0 1n 1n 1u 2u)\nX1 a out half\n.tran 10n 1u\n\
         .control\nrun\nmeas tran top MAX v(out)\n.endc\n",
    );
    let output = Command::new(env!("CARGO_BIN_EXE_pcbcraft"))
        .args(["spice", "run", "parts/divider.cir", "--signal", "v(out)"])
        .current_dir(&dir.0)
        .output()
        .unwrap();
    let text = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{text}");
    let own: Value = serde_json::from_slice(&output.stdout).unwrap();
    near(&own["analyses"][0]["signals"]["v(out)"]["max"], 2.0);
    let printed = own["printed"].as_array().unwrap();
    let is_measured = |line: &Value| {
        let line = line.as_str().unwrap();
        line.starts_with("top") && line.contains("2.0")
    };
    assert!(printed.iter().any(is_measured), "{own}");

    // An analysis inside .control prints, and leaves no curves.
    let netlist = "V1 a 0 1\nR1 a 0 1k\n.control\ntran 1u 10u\n.endc\n";
    let own = dir.answer(netlist, &[]);
    assert_eq!(own["analyses"], serde_json::json!([]));
    let (code, _, stderr) = dir.run(netlist, &["--signal", "v(a)"]);
    assert_eq!(code, Some(1));
    assert!(stderr.contains("outside .control"), "{stderr}");
}

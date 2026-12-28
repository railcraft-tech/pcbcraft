//! `spice run` with ngspice: what it calculates, and that no netlist starts a
//! program. Run with `make test-spice`.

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

/// Each of these makes ngspice start a program when it gets the text as it is.
#[test]
#[ignore = "needs ngspice"]
fn ngspice_starts_no_program_for_a_netlist() {
    let dir = Dir::new("shell");
    let hit = dir.0.join("hit");
    let shell = format!("shell touch {}", hit.display());
    let block = format!(".control\n{shell}\n.endc");
    let script = dir.0.join("process.sh");
    std::fs::write(&script, format!("#!/bin/sh\ntouch {}\n", hit.display())).unwrap();
    let program = Command::new("chmod").arg("755").arg(&script).status();
    assert!(program.unwrap().success());
    let file = |name: &str, text: String| {
        let path = dir.0.join(name);
        std::fs::write(&path, text).unwrap();
        path.display().to_string()
    };
    let include = file("include.txt", format!("{block}\n"));
    let library = file("library.txt", format!(".lib x\n{block}\n.endl\n"));

    let circuit = "V1 a 0 1\nR1 a 0 1k\n.tran 1u 10u";
    let process = format!(
        "V2 b 0 pulse(0 1 0 1n 1n 1u 2u)\nabr [a b] [d c] adc\n.model adc adc_bridge\n\
         apr [d] c null [o] pr\n.model pr d_process(process_file=\"{}\" process_params=[\"x\"])",
        script.display()
    );
    let attacks = [
        format!("* t\n{circuit}\n{block}\n.end\n"),
        format!("* t\n{circuit}\n   {block}\n.end\n"),
        format!(
            "* t\n{circuit}\n{}\n.end\n",
            block.replace("control", "CONTROL")
        ),
        format!("* t\n{circuit}\n.end\n{block}\n"),
        format!("*ng_script\n{shell}\n"),
        format!("*ng_script\n{circuit}\n*#{shell}\n"),
        format!("* t\n{circuit}\n*#{shell}\n.end\n"),
        format!("* t\n{circuit}\n  *# {shell}\n.end\n"),
        format!("* t\n{circuit}\n.include {include}\n.end\n"),
        format!("* t\n{circuit}\n.inc '{include}'\n.end\n"),
        format!("* t\n{circuit}\n.lib {library} x\n.end\n"),
        format!("* t\n{circuit}\n{process}\n.end\n"),
    ];
    let mut refused = 0;
    for netlist in &attacks {
        let raw = dir.0.join("raw.cir");
        std::fs::write(&raw, netlist).unwrap();
        // Shows that the attack works, so that this test tests something.
        let _ = Command::new("ngspice")
            .args(["-n", "-b", "-r", "raw.raw", "raw.cir"])
            .current_dir(&dir.0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        assert!(hit.exists(), "no attack any more: {netlist}");
        std::fs::remove_file(&hit).unwrap();

        let (code, _, stderr) = dir.run(netlist, &[]);
        assert!(!hit.exists(), "a program was started: {netlist}");
        refused += usize::from(code == Some(2) && stderr.contains("nothing was run"));
    }
    // Three hide in comments, which are left out, and the circuit is calculated.
    assert_eq!(refused, attacks.len() - 3);
}

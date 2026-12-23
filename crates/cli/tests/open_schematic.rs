//! pcbcraft against a schematic that is open in KiCad 11. That takes a display
//! and somebody who opens it, so it is no part of `make test-kicad`:
//!
//! ```sh
//! PCBCRAFT_OPEN_SCHEMATIC=/tmp/copy/copy.kicad_sch \
//!     cargo test -p pcbcraft --test open_schematic -- --ignored --nocapture
//! ```
//!
//! The schematic gets a sheet with a part on it, which KiCad shows for a moment,
//! and loses it again. Let it be a copy.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

const NEW_SHEET: &str = "pcbcraft-try.kicad_sch";

/// What `pcbcraft kicad ...` answers in the folder of the schematic.
fn kicad(main: &Path, args: &[&str], input: &str) -> Value {
    let start = Instant::now();
    let mut command = Command::new(env!("CARGO_BIN_EXE_pcbcraft"));
    command.arg("kicad").args(args);
    command.current_dir(main.parent().unwrap());
    command.stdin(Stdio::piped()).stdout(Stdio::piped());
    let mut child = command.spawn().unwrap();
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(input.as_bytes()).unwrap();
    drop(stdin);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{args:?} failed, see above");
    println!("{args:?}: {:?}", start.elapsed());
    serde_json::from_slice(&output.stdout).unwrap()
}

fn sheets(main: &Path) -> BTreeMap<PathBuf, String> {
    let files = std::fs::read_dir(main.parent().unwrap()).unwrap();
    let files = files.map(|file| file.unwrap().path());
    let files = files.filter(|file| file.extension().is_some_and(|end| end == "kicad_sch"));
    files
        .map(|file| (file.clone(), std::fs::read_to_string(file).unwrap()))
        .collect()
}

#[test]
#[ignore = "needs KiCad 11 with PCBCRAFT_OPEN_SCHEMATIC open"]
fn kicad_11_goes_along_with_the_files() {
    let main = std::env::var("PCBCRAFT_OPEN_SCHEMATIC");
    let main = main.expect("PCBCRAFT_OPEN_SCHEMATIC names a copy");
    let main = PathBuf::from(main).canonicalize().unwrap();
    let file = main.display().to_string();
    let before = sheets(&main);

    let status = &kicad(&main, &["status", &file], "")["schematic"];
    assert_eq!(status["live"], true, "KiCad 11 has it open: {status}");
    assert_eq!(status["ok"], true, "{status}");

    let changes = json!([
        {"kind": "sheet", "name": "pcbcraft try", "file": NEW_SHEET},
        {"kind": "group", "name": "Gone in a moment"},
        {"kind": "place", "ref": "R9999", "symbol": "Device:R", "value": "1k", "at": [0, 0]},
        {"kind": "net", "name": "PCBCRAFT_TRY", "pins": ["R9999.1", "R9999.2"]},
    ]);
    let apply = ["schematic-apply", "-", &file];
    let done = kicad(&main, &apply, &changes.to_string());
    assert_eq!(done["saved"], true, "{done}");
    let note = done["note"].as_str().unwrap();
    assert!(note.contains("editor shows the change"), "{note}");
    let after = sheets(&main);
    assert!(after.contains_key(&main.with_file_name(NEW_SHEET)));
    println!("KiCad shows the new sheet now.");
    std::thread::sleep(Duration::from_secs(4));

    let take_back = ["resolve", "take_back", "--document", "schematic", &file];
    let done = kicad(&main, &take_back, "");
    assert_eq!(done["takenBack"], true, "{done}");
    assert!(sheets(&main) == before, "the files are not as before");
    let status = &kicad(&main, &["status", &file], "")["schematic"];
    assert_eq!(status["ok"], true, "{status}");
}

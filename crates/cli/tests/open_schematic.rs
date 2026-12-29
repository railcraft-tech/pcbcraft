//! pcbcraft against a schematic that is open in KiCad 11, which it starts on a
//! screen that nobody sees, see `own_kicad`. As long as KiCad 10 is the
//! installed one, `PCBCRAFT_EESCHEMA` has to name the editor of KiCad 11:
//!
//! ```sh
//! PCBCRAFT_EESCHEMA=/opt/kicad-11/bin/eeschema make test-kicad-window-11
//! ```
//!
//! `PCBCRAFT_OPEN_SCHEMATIC` names a schematic that is open already. It gets a
//! sheet with a part on it, which KiCad shows for a moment, and loses it again.
//! Let it be a copy.

mod own_kicad;

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use own_kicad::{Editor, OwnKicad};

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/small-schematic/board.kicad_sch"
);
const NEW_SHEET: &str = "pcbcraft-try.kicad_sch";

/// What `pcbcraft kicad ...` answers in the folder of the schematic.
fn kicad(main: &Path, socket: Option<&Path>, args: &[&str], input: &str) -> Value {
    let start = Instant::now();
    let mut command = Command::new(env!("CARGO_BIN_EXE_pcbcraft"));
    command.arg("kicad").args(args);
    command.current_dir(main.parent().unwrap());
    if let Some(socket) = socket {
        command.env("KICAD_API_SOCKET", socket);
    }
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
#[ignore = "needs KiCad 11 and Xvfb: make test-kicad-window-11"]
fn kicad_11_goes_along_with_the_files() {
    let own = std::env::var("PCBCRAFT_OPEN_SCHEMATIC");
    let (main, own) = match own {
        Ok(open) => (PathBuf::from(open).canonicalize().unwrap(), None),
        Err(_) => {
            let own = OwnKicad::open(Editor::Schematic, Path::new(FIXTURE));
            (own.file.clone(), Some(own))
        }
    };
    let socket = own.as_ref().map(|own| own.socket.as_path());
    let kicad = |args: &[&str], input: &str| kicad(&main, socket, args, input);
    let file = main.display().to_string();
    let before = sheets(&main);

    let status = &kicad(&["status", &file], "")["schematic"];
    assert_eq!(status["live"], true, "KiCad 11 has it open: {status}");
    assert_eq!(status["ok"], true, "{status}");

    let changes = json!([
        {"kind": "sheet", "name": "pcbcraft try", "file": NEW_SHEET},
        {"kind": "group", "name": "Gone in a moment"},
        {"kind": "place", "ref": "R9999", "symbol": "Device:R", "value": "1k", "at": [0, 0]},
        {"kind": "net", "name": "PCBCRAFT_TRY", "pins": ["R9999.1", "R9999.2"]},
    ]);
    let apply = ["schematic-apply", "-", &file];
    let done = kicad(&apply, &changes.to_string());
    assert_eq!(done["saved"], true, "{done}");
    let note = done["note"].as_str().unwrap();
    assert!(note.contains("editor shows the change"), "{note}");
    let after = sheets(&main);
    assert!(after.contains_key(&main.with_file_name(NEW_SHEET)));
    println!("KiCad shows the new sheet now.");
    std::thread::sleep(Duration::from_secs(4));

    let take_back = ["resolve", "take_back", "--document", "schematic", &file];
    let done = kicad(&take_back, "");
    assert_eq!(done["takenBack"], true, "{done}");
    assert!(sheets(&main) == before, "the files are not as before");
    let status = &kicad(&["status", &file], "")["schematic"];
    assert_eq!(status["ok"], true, "{status}");
}

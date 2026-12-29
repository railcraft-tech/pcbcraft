//! A KiCad for one test, on a screen that nobody sees. It has its own settings,
//! folders, and API socket, so it does not get in the way of a KiCad that
//! somebody works with, and it is gone when the test ends.
//!
//! It needs `Xvfb`, an X server without a screen: the package
//! `xorg-server-xvfb` of Arch, or `xvfb` of Debian. `PCBCRAFT_XVFB` names
//! another program for it. `PCBCRAFT_PCBNEW` and `PCBCRAFT_EESCHEMA` name the
//! editors of another KiCad than the installed one. Each can be a script that
//! ends with `exec`.

use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

use pcbcraft_application::ports::BoardEditor;
use pcbcraft_kicad_client::KicadApi;

/// How long KiCad may take until it has the file open.
const PATIENCE: Duration = Duration::from_secs(60);

const SETTINGS: &str = r#"{
    "api": {"enable_server": true},
    "do_not_show_again": {
        "data_collection_prompt": true,
        "env_var_overwrite_warning": true,
        "update_check_prompt": true,
        "zone_fill_warning": true
    },
    "meta": {"filename": "kicad_common.json", "version": 6}
}"#;

/// Programs that end with the test, whatever comes of it.
struct Running(Child);

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

pub struct OwnKicad {
    /// The file that is open, in a copy of its project.
    pub file: PathBuf,
    pub socket: PathBuf,
    folder: PathBuf,
    // The editor ends before its screen does.
    editor: Option<Running>,
    _screen: Running,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Editor {
    #[allow(dead_code, reason = "each test program has one of them")]
    Board,
    #[allow(dead_code, reason = "each test program has one of them")]
    Schematic,
}

impl Editor {
    fn program(self) -> String {
        let (named, usual) = match self {
            Self::Board => ("PCBCRAFT_PCBNEW", "pcbnew"),
            Self::Schematic => ("PCBCRAFT_EESCHEMA", "eeschema"),
        };
        std::env::var(named).unwrap_or(usual.into())
    }
}

impl OwnKicad {
    /// Copies the folder of a file and opens the file there.
    pub fn open(editor: Editor, file: &Path) -> Self {
        let (screen, display) = screen();
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        // Short, because the path of a socket has at most 107 characters.
        let name = format!("pcbcraft-window-{}-{count}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        let _ = std::fs::remove_dir_all(&folder);
        for part in ["tmp", "documents", "cache", "home"] {
            std::fs::create_dir_all(folder.join(part)).unwrap();
        }
        copy_folder(file.parent().unwrap(), &folder.join("project"));
        let copy = folder.join("project").join(file.file_name().unwrap());
        let copy = copy.canonicalize().unwrap();
        if editor == Editor::Board {
            upgrade(&copy);
        }
        write_settings(&folder.join("settings"));

        let log = std::fs::File::create(folder.join("kicad.log")).unwrap();
        let program = editor.program();
        let running = Command::new(&program)
            .arg(&copy)
            .env_remove("WAYLAND_DISPLAY")
            .env_remove("DBUS_SESSION_BUS_ADDRESS")
            .env_remove("KICAD_API_SOCKET")
            .env_remove("KICAD_API_TOKEN")
            .env("DISPLAY", display)
            .env("GDK_BACKEND", "x11")
            .env("NO_AT_BRIDGE", "1")
            .env("LC_ALL", "C.UTF-8")
            .env("HOME", folder.join("home"))
            .env("TMPDIR", folder.join("tmp"))
            .env("XDG_CACHE_HOME", folder.join("cache"))
            .env("KICAD_CONFIG_HOME", folder.join("settings"))
            .env("KICAD_DOCUMENTS_HOME", folder.join("documents"))
            .stdin(Stdio::null())
            .stdout(log.try_clone().unwrap())
            .stderr(log)
            .spawn()
            .unwrap_or_else(|err| panic!("{program}: {err}"));
        let mut own = Self {
            file: copy,
            socket: folder.join("tmp/kicad/api.sock"),
            folder,
            editor: Some(Running(running)),
            _screen: screen,
        };
        own.wait();
        own
    }

    pub fn api(&self) -> KicadApi {
        KicadApi::at(vec![self.socket.clone()])
    }

    /// Until KiCad says that it has the file open.
    fn wait(&mut self) {
        let start = Instant::now();
        loop {
            let found = self.api().running();
            let mut open = found.iter().flat_map(|own| &own.documents);
            if open.any(|own| own.path == self.file) {
                let version = &found[0].version;
                println!(
                    "KiCad {version} after {:.1} s",
                    start.elapsed().as_secs_f64()
                );
                return;
            }
            let ended = self.editor.as_mut().unwrap().0.try_wait().unwrap();
            if ended.is_some() || start.elapsed() > PATIENCE {
                let log = std::fs::read_to_string(self.folder.join("kicad.log"));
                panic!(
                    "KiCad does not open {}. Ended: {ended:?}, its API: {found:?}, its output:\n{}",
                    self.file.display(),
                    log.unwrap_or_default()
                );
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
}

impl Drop for OwnKicad {
    fn drop(&mut self) {
        self.editor = None;
        // What went wrong can be looked at.
        if !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.folder);
        }
    }
}

/// An X server without a screen, and the name of its display.
fn screen() -> (Running, String) {
    let program = std::env::var("PCBCRAFT_XVFB").unwrap_or("Xvfb".into());
    // It takes a number that is free and says which.
    let started = Command::new(&program)
        .args(["-displayfd", "1", "-screen", "0", "1600x1000x24"])
        .args(["-nolisten", "tcp"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn();
    let mut server = started.unwrap_or_else(|err| {
        panic!(
            "{program}: {err}. It is the X server without a screen, package xorg-server-xvfb or \
             xvfb. PCBCRAFT_XVFB names another place"
        )
    });
    let output = server.stdout.take().unwrap();
    let server = Running(server);
    let mut number = String::new();
    BufReader::new(output).read_line(&mut number).unwrap();
    assert!(!number.is_empty(), "{program} found no free display");
    (server, format!(":{}", number.trim()))
}

/// For KiCad 10 and 11: the API is on, and nothing is asked at the first start.
fn write_settings(folder: &Path) {
    for version in ["10.0", "11.0"] {
        let folder = folder.join(version);
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(folder.join("kicad_common.json"), SETTINGS).unwrap();
        for (file, kind) in [
            ("sym-lib-table", "sym_lib_table"),
            ("fp-lib-table", "fp_lib_table"),
            ("design-block-lib-table", "design_block_lib_table"),
        ] {
            std::fs::write(folder.join(file), format!("({kind} (version 7))\n")).unwrap();
        }
    }
}

/// KiCad would open a board of an older format as one with changes.
fn upgrade(board: &Path) {
    let run = Command::new(std::env::var("KICAD_CLI").unwrap_or("kicad-cli".into()))
        .args(["pcb", "upgrade"])
        .arg(board)
        .output()
        .unwrap();
    assert!(run.status.success(), "{run:?}");
}

/// Without the locks of an open KiCad, and without links that lead nowhere.
fn copy_folder(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let name = entry.file_name();
        if entry.path().is_dir() {
            copy_folder(&entry.path(), &to.join(name));
        } else if entry.path().is_file() && !name.to_string_lossy().ends_with(".lck") {
            std::fs::copy(entry.path(), to.join(name)).unwrap();
        }
    }
}

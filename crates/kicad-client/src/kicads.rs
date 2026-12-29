//! The KiCads that run on this computer, and what is open in them.

use std::env;
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use pcbcraft_application::ports::{BoardEditor, DocumentKind, FoundKicad, OpenBoard, OpenDocument};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::board::LiveBoard;
use crate::bridge::Bridge;
use crate::program::Program;
use crate::schematic::LiveSchematic;

/// Every KiCad whose API listens for this user.
#[derive(Debug)]
pub struct KicadApi {
    sockets: Vec<PathBuf>,
    /// KiCad hands it to the plugins it starts, for the first socket.
    token: String,
    program: Program,
}

#[derive(Deserialize)]
struct Kicad {
    socket: PathBuf,
    version: String,
    documents: Vec<Document>,
    problem: Option<String>,
}

#[derive(Deserialize)]
struct Document {
    kind: Kind,
    path: PathBuf,
}

#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Board,
    Schematic,
}

impl KicadApi {
    pub fn from_env() -> Self {
        let mut api = Self::at(Vec::new());
        if let Some(named) = env::var_os("KICAD_API_SOCKET").filter(|named| !named.is_empty()) {
            let named = named.to_string_lossy().into_owned();
            api.sockets
                .push(named.strip_prefix("ipc://").unwrap_or(&named).into());
            api.token = env::var("KICAD_API_TOKEN").unwrap_or_default();
        }
        let mut places = vec![env::temp_dir(), PathBuf::from("/tmp")];
        if let Some(home) = env::var_os("HOME") {
            places.push(Path::new(&home).join(".var/app/org.kicad.KiCad/cache/tmp"));
        }
        for place in places {
            for socket in sockets_in(&place.join("kicad")) {
                if !api.sockets.contains(&socket) {
                    api.sockets.push(socket);
                }
            }
        }
        api
    }

    /// The KiCads behind these sockets, and no others.
    pub fn at(sockets: Vec<PathBuf>) -> Self {
        Self {
            sockets,
            token: String::new(),
            program: Program::from_env(),
        }
    }

    /// The editor that has the schematic with this main sheet open and can be told
    /// that its files changed. Before KiCad 11 there is none.
    pub fn schematic(&self, main: &Path) -> Option<LiveSchematic> {
        let main = main.canonicalize().ok()?;
        let mut bridge = self.bridge().ok()??;
        let request = self.about("open_schematic", &main).ok()?;
        let is_open: bool = bridge.ask(&request).ok()?;
        is_open.then(|| LiveSchematic::new(bridge))
    }

    /// A bridge, or none when no KiCad is there to talk to. It is downloaded only
    /// for a KiCad that runs.
    fn bridge(&self) -> Result<Option<Bridge>> {
        if self.sockets.is_empty() {
            return Ok(None);
        }
        if let Some(bridge) = self.program.installed()? {
            return Ok(Some(bridge));
        }
        // A KiCad that was killed leaves its socket behind.
        if !self.sockets.iter().any(|socket| somebody_listens(socket)) {
            return Ok(None);
        }
        self.program.download().map(Some)
    }

    fn kicads(&self) -> Value {
        let sockets = self.sockets.iter().map(|socket| socket.to_string_lossy());
        json!({"sockets": sockets.collect::<Vec<_>>(), "token": self.token})
    }

    /// A request about a file, which has its links resolved.
    fn about(&self, request: &str, path: &Path) -> Result<Value> {
        let path = path
            .to_str()
            .with_context(|| format!("{} is not a name in UTF-8", path.display()))?;
        Ok(json!({"do": request, "kicads": self.kicads(), "path": path}))
    }

    fn found(&self) -> Result<Vec<FoundKicad>> {
        let Some(mut bridge) = self.bridge()? else {
            return Ok(Vec::new());
        };
        let found: Vec<Kicad> = bridge.ask(&json!({"do": "running", "kicads": self.kicads()}))?;
        Ok(found.into_iter().map(FoundKicad::from).collect())
    }
}

impl BoardEditor for KicadApi {
    fn running(&self) -> Vec<FoundKicad> {
        self.found().unwrap_or_else(|err| {
            // There is a KiCad, and nobody knows what it has open.
            let problem = format!("{err:#}");
            let there = self.sockets.iter().filter(|one| somebody_listens(one));
            there
                .map(|socket| FoundKicad {
                    socket: socket.clone(),
                    version: String::new(),
                    documents: Vec::new(),
                    problem: Some(problem.clone()),
                })
                .collect()
        })
    }

    fn open(&self, board: &Path) -> Result<Box<dyn OpenBoard>> {
        let Some(mut bridge) = self.bridge()? else {
            bail!("{} is not open in KiCad", board.display());
        };
        bridge.ask::<bool>(&self.about("open_board", board)?)?;
        Ok(Box::new(LiveBoard { bridge }))
    }
}

impl From<Kicad> for FoundKicad {
    fn from(found: Kicad) -> Self {
        let documents = found.documents.into_iter().map(|one| OpenDocument {
            kind: match one.kind {
                Kind::Board => DocumentKind::Board,
                Kind::Schematic => DocumentKind::Schematic,
            },
            path: one.path,
        });
        Self {
            socket: found.socket,
            version: found.version,
            documents: documents.collect(),
            problem: found.problem,
        }
    }
}

#[cfg(unix)]
fn somebody_listens(socket: &Path) -> bool {
    use std::io::ErrorKind::{ConnectionRefused, NotFound};
    std::os::unix::net::UnixStream::connect(socket).map_or_else(
        |err| !matches!(err.kind(), ConnectionRefused | NotFound),
        |_| true,
    )
}

#[cfg(not(unix))]
fn somebody_listens(_: &Path) -> bool {
    false
}

/// `api.sock`, and `api-<pid>.sock` of every further KiCad.
fn sockets_in(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut found: Vec<PathBuf> = entries
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            name.starts_with("api") && name.ends_with(".sock")
        })
        .collect();
    found.sort();
    found
}

#[cfg(all(test, unix))]
mod tests {
    use std::os::unix::net::UnixListener;

    use super::*;
    use crate::testing::{program, requests, Folder};

    fn api(folder: &Folder, answers: &[(&str, &str)]) -> KicadApi {
        let bridge = folder.path().join("bridge");
        program(&bridge, answers);
        let mut api = KicadApi::at(vec!["/tmp/kicad/api.sock".into()]);
        api.token = "secret".into();
        api.program.named = Some(bridge);
        api
    }

    #[test]
    fn a_bridge_says_what_runs_and_what_is_open() {
        let folder = Folder::new();
        let running = concat!(
            r#"{"ok":[{"socket":"/tmp/kicad/api.sock","version":"11.0.0","documents":["#,
            r#"{"kind":"board","path":"/b/radio.kicad_pcb"},"#,
            r#"{"kind":"schematic","path":"/b/radio.kicad_sch"}],"problem":null}]}"#
        );
        let api = api(&folder, &[(r#""do":"running""#, running)]);
        let document = |kind, path: &str| OpenDocument {
            kind,
            path: path.into(),
        };
        let expected = FoundKicad {
            socket: "/tmp/kicad/api.sock".into(),
            version: "11.0.0".into(),
            documents: vec![
                document(DocumentKind::Board, "/b/radio.kicad_pcb"),
                document(DocumentKind::Schematic, "/b/radio.kicad_sch"),
            ],
            problem: None,
        };
        assert_eq!(api.running(), [expected]);
        let kicads = json!({"sockets": ["/tmp/kicad/api.sock"], "token": "secret"});
        assert_eq!(
            requests(&folder.path().join("bridge")),
            [json!({"do": "running", "kicads": kicads})]
        );
    }

    #[test]
    fn a_board_that_is_not_open_is_an_error_and_a_schematic_is_none() {
        let folder = Folder::new();
        let answers = [
            (
                r#""do":"open_board""#,
                r#"{"error":"/b.kicad_pcb is not open in KiCad"}"#,
            ),
            (r#""do":"open_schematic""#, r#"{"ok":false}"#),
        ];
        let api = api(&folder, &answers);
        let err = api.open(Path::new("/b.kicad_pcb")).err().unwrap();
        assert!(err.to_string().contains("not open in KiCad"), "{err:#}");
        let main = folder.path().join("b.kicad_sch");
        std::fs::write(&main, "").unwrap();
        assert!(api.schematic(&main).is_none());
        let asked = requests(&folder.path().join("bridge"));
        assert_eq!(asked[1]["do"], "open_schematic");
    }

    /// The board could be open there, so nobody may think that KiCad is not
    /// running.
    #[test]
    fn a_kicad_without_a_bridge_is_there_and_says_nothing() {
        let folder = Folder::new();
        let socket = folder.path().join("api.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        let mut api = KicadApi::at(vec![socket.clone(), folder.path().join("api-1.sock")]);
        api.program.named = None;
        api.program.beside = None;
        api.program.own = Some(folder.path().join("bin"));
        api.program.may_download = false;
        let found = api.running();
        assert_eq!(found.len(), 1, "{found:?}");
        assert_eq!(found[0].socket, socket);
        let problem = found[0].problem.as_deref().unwrap();
        assert!(problem.contains("PCBCRAFT_NO_DOWNLOAD"), "{problem}");
        assert!(api.open(Path::new("/b.kicad_pcb")).is_err());

        // Without a KiCad nobody needs the bridge.
        drop(listener);
        // A program that another test starts at this moment holds it a little
        // longer.
        while somebody_listens(&socket) {
            std::thread::yield_now();
        }
        assert!(api.running().is_empty());
        assert!(!folder.path().join("bin").exists());
    }

    #[test]
    fn every_api_socket_in_the_directory_is_a_candidate() {
        let folder = Folder::new();
        for name in ["api.sock", "api-4711.sock", "api.lock", "other.sock"] {
            std::fs::write(folder.path().join(name), "").unwrap();
        }
        let names: Vec<_> = sockets_in(folder.path())
            .iter()
            .map(|path| path.file_name().unwrap().to_owned())
            .collect();
        assert_eq!(names, ["api-4711.sock", "api.sock"]);
        assert!(sockets_in(&folder.path().join("none")).is_empty());
    }
}

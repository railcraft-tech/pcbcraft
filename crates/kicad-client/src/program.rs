//! Where the bridge is, and how it gets there. An archive of pcbcraft has it
//! beside `pcbcraft`. Without it, it is downloaded once.
//!
//! `release/` names the one version that belongs to this pcbcraft, with the
//! checksums of its archives: `SHA256SUMS` is the file of that name from the
//! release.

use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, ensure, Context, Result};
use sha2::{Digest, Sha256};

use crate::bridge::Bridge;

const NAME: &str = "pcbcraft-kicad-bridge";
const HOME: &str = "https://github.com/railcraft-tech/pcbcraft-kicad-bridge";
const VERSION: &str = include_str!("../release/VERSION");
const SHA256SUMS: &str = include_str!("../release/SHA256SUMS");

/// Many times the size of the archive and of the program.
const LONGEST_ARCHIVE: u64 = 64 << 20;
const LONGEST_PROGRAM: u64 = 256 << 20;
const CONNECT_WAIT: Duration = Duration::from_secs(10);
const DOWNLOAD_WAIT: Duration = Duration::from_secs(120);
/// One command asks for the bridge several times, and a server that does not
/// answer should hold it up once.
const NEXT_TRY: Duration = Duration::from_secs(60);

/// The places of the bridge on this computer.
#[derive(Debug, Clone)]
pub(crate) struct Program {
    /// Named by the user, and taken as it is.
    pub named: Option<PathBuf>,
    /// The directory of `pcbcraft`.
    pub beside: Option<PathBuf>,
    /// `~/.local/bin`, where a downloaded one goes.
    pub own: Option<PathBuf>,
    pub may_download: bool,
    pub version: String,
    /// The folder with the archives of this version.
    pub releases: String,
    /// `<sha256>  <archive>` in each line.
    pub checksums: String,
}

impl Program {
    pub fn from_env() -> Self {
        let set = |name: &str| env::var_os(name).filter(|value| !value.is_empty());
        let version = VERSION.trim().to_string();
        Self {
            named: set("PCBCRAFT_KICAD_BRIDGE").map(PathBuf::from),
            beside: env::current_exe()
                .ok()
                .and_then(|own| Some(own.parent()?.to_path_buf())),
            own: set("HOME").map(|home| Path::new(&home).join(".local/bin")),
            may_download: set("PCBCRAFT_NO_DOWNLOAD").is_none(),
            releases: format!("{HOME}/releases/download/v{version}"),
            version,
            checksums: SHA256SUMS.to_string(),
        }
    }

    /// The bridge that is on this computer. One of another version does not
    /// count, because it may speak differently.
    pub fn installed(&self) -> Result<Option<Bridge>> {
        if let Some(named) = &self.named {
            return Bridge::start(named)
                .context("PCBCRAFT_KICAD_BRIDGE names a program that does not start")
                .map(Some);
        }
        let folders = [&self.beside, &self.own];
        Ok(folders.into_iter().flatten().find_map(|folder| {
            let path = folder.join(NAME);
            if !path.is_file() {
                return None;
            }
            let mut bridge = Bridge::start(&path).ok()?;
            (bridge.version().ok()? == self.version).then_some(bridge)
        }))
    }

    /// Downloads the bridge into `~/.local/bin`, in the place of an older one.
    pub fn download(&self) -> Result<Bridge> {
        static FAILED: Mutex<Option<(Instant, String)>> = Mutex::new(None);
        let mut failed = FAILED.lock().unwrap_or_else(PoisonError::into_inner);
        // Another thread can have been faster.
        if let Some(bridge) = self.installed()? {
            return Ok(bridge);
        }
        if let Some((when, why)) = &*failed {
            if when.elapsed() < NEXT_TRY {
                bail!("{why}");
            }
        }
        let bridge = self.fetch().map_err(|err| {
            anyhow!(
                "pcbcraft needs the program {NAME} {} to work with an open KiCad, and could not \
                 get it: {err:#}. Get it from {HOME}/releases and put it beside pcbcraft, or name \
                 it in PCBCRAFT_KICAD_BRIDGE",
                self.version
            )
        });
        *failed = bridge
            .as_ref()
            .err()
            .map(|err| (Instant::now(), err.to_string()));
        bridge
    }

    fn fetch(&self) -> Result<Bridge> {
        ensure!(
            self.may_download,
            "PCBCRAFT_NO_DOWNLOAD forbids to download it"
        );
        let archive = archive_name()?;
        let expected = checksum_of(&self.checksums, &archive)
            .with_context(|| format!("no checksum of {archive} is known"))?;
        let folder = self.own.as_ref().context("HOME is not set")?;
        let path = folder.join(NAME);
        // On stderr: stdout belongs to the answer, and over MCP to the protocol.
        eprintln!(
            "pcbcraft: downloading {NAME} {} to {} (GPL-3.0-or-later, {HOME})",
            self.version,
            path.display()
        );
        let bytes = get(&format!("{}/{archive}", self.releases))?;
        let actual = format!("{:x}", Sha256::digest(&bytes));
        ensure!(
            actual == expected,
            "{archive} has the checksum {actual} instead of {expected}"
        );
        let program = unpack(&bytes).with_context(|| format!("{archive} cannot be unpacked"))?;
        install(&program, &path)?;
        let mut bridge = Bridge::start(&path)?;
        let version = bridge.version()?;
        ensure!(version == self.version, "it says that it is {version}");
        Ok(bridge)
    }
}

/// The archive for the computer that this pcbcraft was built for.
fn archive_name() -> Result<String> {
    let target = match (env::consts::OS, env::consts::ARCH) {
        ("linux", "x86_64") => "x86_64-unknown-linux-gnu",
        ("linux", "aarch64") => "aarch64-unknown-linux-gnu",
        ("macos", "aarch64") => "aarch64-apple-darwin",
        (system, processor) => bail!("there is none for {system} on {processor}"),
    };
    Ok(format!("{NAME}-{target}.tar.gz"))
}

fn checksum_of<'a>(checksums: &'a str, archive: &str) -> Option<&'a str> {
    checksums.lines().find_map(|line| {
        let (sum, name) = line.split_once(char::is_whitespace)?;
        (name.trim_start_matches([' ', '*']) == archive).then_some(sum)
    })
}

fn get(url: &str) -> Result<Vec<u8>> {
    let answer = ureq::AgentBuilder::new()
        .timeout_connect(CONNECT_WAIT)
        .timeout(DOWNLOAD_WAIT)
        .build()
        .get(url)
        .set(
            "User-Agent",
            concat!("pcbcraft/", env!("CARGO_PKG_VERSION")),
        )
        .call()
        .map_err(|err| match err {
            ureq::Error::Status(code, _) => anyhow!("{url} answers with HTTP {code}"),
            other => anyhow!(other),
        })?;
    read_up_to(LONGEST_ARCHIVE, answer.into_reader())
}

/// The program in a `.tar.gz`. Nothing else of it is written anywhere.
fn unpack(archive: &[u8]) -> Result<Vec<u8>> {
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(archive));
    for entry in archive.entries()? {
        let entry = entry?;
        if entry.header().entry_type().is_file() && *entry.path()? == *Path::new(NAME) {
            return read_up_to(LONGEST_PROGRAM, entry);
        }
    }
    bail!("the archive has no {NAME}")
}

fn read_up_to(most: u64, from: impl Read) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    from.take(most + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= most, "it is too large");
    Ok(bytes)
}

/// Puts a program at `path` in one step: another pcbcraft can do the same at this
/// moment, or run the one that is there.
fn install(program: &[u8], path: &Path) -> Result<()> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let folder = path.parent().context("the program needs a directory")?;
    fs::create_dir_all(folder).with_context(|| format!("cannot make {}", folder.display()))?;
    let part = folder.join(format!(
        ".{NAME}-{}-{}",
        std::process::id(),
        COUNT.fetch_add(1, Ordering::Relaxed)
    ));
    let done = fs::write(&part, program)
        .and_then(|()| make_executable(&part))
        .and_then(|()| fs::rename(&part, path));
    if done.is_err() {
        let _ = fs::remove_file(&part);
    }
    done.with_context(|| format!("cannot write {}", path.display()))
}

#[cfg(unix)]
fn make_executable(path: &Path) -> std::io::Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o755))
}

#[cfg(not(unix))]
fn make_executable(_: &Path) -> std::io::Result<()> {
    Ok(())
}

#[cfg(all(test, unix))]
mod tests {
    use std::io::Write;
    use std::net::TcpListener;
    use std::os::unix::fs::PermissionsExt;

    use super::*;
    use crate::testing::{program, script, Folder};

    fn says(version: &str) -> String {
        format!(r#"{{"ok":"{version}"}}"#)
    }

    /// An archive as a release has it.
    fn archive(name: &str, version: &str) -> Vec<u8> {
        let mut builder = tar::Builder::new(flate2::write::GzEncoder::new(
            Vec::new(),
            flate2::Compression::fast(),
        ));
        let program = script(&[(r#""do":"version""#, &says(version))]);
        for (name, text) in [("LICENSE", "GPL"), (name, program.as_str())] {
            let mut header = tar::Header::new_gnu();
            header.set_size(text.len() as u64);
            header.set_mode(0o644);
            builder
                .append_data(&mut header, name, text.as_bytes())
                .unwrap();
        }
        builder.into_inner().unwrap().finish().unwrap()
    }

    /// Answers every request with these bytes. Gives the address.
    fn serve(status: &'static str, bytes: Vec<u8>) -> String {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let _ = stream.read(&mut [0; 4096]);
                let head = format!(
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\n\r\n",
                    bytes.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(&bytes);
            }
        });
        format!("http://{address}")
    }

    fn places(folder: &Folder, status: &'static str, archive: Vec<u8>) -> Program {
        let sum = format!("{:x}", Sha256::digest(&archive));
        Program {
            named: None,
            beside: Some(folder.path().join("beside")),
            own: Some(folder.path().join("home/.local/bin")),
            may_download: true,
            version: "2.0.0".into(),
            releases: serve(status, archive),
            checksums: format!("{sum}  {}\n", archive_name().unwrap()),
        }
    }

    fn files(folder: &Path) -> Vec<String> {
        let entries = fs::read_dir(folder).into_iter().flatten();
        entries
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .filter(|name| !name.ends_with(".log"))
            .collect()
    }

    #[test]
    fn a_missing_or_old_bridge_is_downloaded_and_can_run() {
        let folder = Folder::new();
        let places = places(&folder, "200 OK", archive(NAME, "2.0.0"));
        let own = places.own.clone().unwrap();
        assert!(places.installed().unwrap().is_none());
        fs::create_dir_all(&own).unwrap();
        program(&own.join(NAME), &[("version", &says("1.0.0"))]);
        fs::remove_file(own.join(NAME).with_extension("source")).unwrap();
        assert!(places.installed().unwrap().is_none(), "that one is old");

        assert_eq!(places.fetch().unwrap().version().unwrap(), "2.0.0");
        assert_eq!(files(&own), [NAME], "nothing else of the archive");
        let mode = fs::metadata(own.join(NAME)).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o755);
        assert!(places.installed().unwrap().is_some());
    }

    #[test]
    fn the_bridge_beside_pcbcraft_comes_first_and_a_named_one_before_it() {
        let folder = Folder::new();
        let mut places = places(&folder, "404 Not Found", Vec::new());
        for (folder, version) in [(&places.own, "2.0.0"), (&places.beside, "2.0.0")] {
            let folder = folder.as_ref().unwrap();
            fs::create_dir_all(folder).unwrap();
            program(&folder.join(NAME), &[("version", &says(version))]);
        }
        let asked = |folder: &Option<PathBuf>| {
            let log = folder.as_ref().unwrap().join(format!("{NAME}.log"));
            log.is_file()
        };
        assert!(places.installed().unwrap().is_some());
        assert!(asked(&places.beside) && !asked(&places.own));

        let named = folder.path().join("mine");
        program(&named, &[("version", &says("0.0.1"))]);
        places.named = Some(named);
        let version = places.installed().unwrap().unwrap().version().unwrap();
        assert_eq!(version, "0.0.1", "taken as it is");
        places.named = Some(folder.path().join("nowhere"));
        let err = places.installed().unwrap_err();
        assert!(err.to_string().contains("PCBCRAFT_KICAD_BRIDGE"), "{err:#}");
    }

    #[test]
    fn what_is_not_the_bridge_is_not_installed() {
        let right = || archive(NAME, "2.0.0");
        type Fault = fn(&mut Program);
        let cases: [(&'static str, Vec<u8>, Fault, &str); 6] = [
            ("404 Not Found", right(), |_| {}, "HTTP 404"),
            (
                "200 OK",
                right(),
                |it| it.checksums = it.checksums.replacen(|c: char| c != '0', "0", 1),
                "has the checksum",
            ),
            ("200 OK", right(), |it| it.checksums.clear(), "no checksum"),
            (
                "200 OK",
                right(),
                |it| it.may_download = false,
                "PCBCRAFT_NO_DOWNLOAD",
            ),
            ("200 OK", archive("other", "2.0.0"), |_| {}, "has no"),
            ("200 OK", b"<html>".to_vec(), |_| {}, "cannot be unpacked"),
        ];
        for (status, bytes, fault, words) in cases {
            let folder = Folder::new();
            let mut places = places(&folder, status, bytes);
            fault(&mut places);
            let err = format!("{:#}", places.fetch().unwrap_err());
            assert!(err.contains(words), "{words}: {err}");
            assert!(files(&places.own.unwrap()).is_empty(), "{words}");
        }
    }

    #[test]
    fn this_pcbcraft_knows_the_archive_of_every_system() {
        let places = Program::from_env();
        assert!(places.releases.ends_with(&format!("/v{}", places.version)));
        for target in [
            "x86_64-unknown-linux-gnu",
            "aarch64-unknown-linux-gnu",
            "aarch64-apple-darwin",
        ] {
            let sum = checksum_of(&places.checksums, &format!("{NAME}-{target}.tar.gz"));
            assert_eq!(sum.map(str::len), Some(64), "{target}");
        }
    }

    /// Asks GitHub, so only by hand: `make test-bridge-online`.
    #[test]
    #[ignore = "needs the network"]
    fn the_release_on_github_is_the_one_that_pcbcraft_knows() {
        let folder = Folder::new();
        let mut places = Program::from_env();
        (places.named, places.beside) = (None, None);
        places.own = Some(folder.path().join("bin"));
        places.fetch().unwrap();
    }
}

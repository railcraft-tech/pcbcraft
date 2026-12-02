//! PyMuPDF, run as a separate program. The library is AGPL-3.0 or commercial.
//!
//! `download-datasheet` uses Python from `~/.pcbcraft/venv/download-datasheet`.
//! The first run creates that virtual environment and installs `pymupdf==2.1`.

use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{bail, Context, Result};
use pcbcraft_application::parts::ConvertedPdf;

const SCRIPT: &str = include_str!("../../../tools/pdf2md.py");
const PACKAGE: &str = "pymupdf==2.1";
const STAMP: &str = ".pcbcraft-packages";

#[derive(Debug, Default, Clone, Copy)]
pub struct Pymupdf;

impl pcbcraft_application::parts::PdfToMarkdown for Pymupdf {
    fn convert(&self, dir: &Path) -> Result<ConvertedPdf> {
        let python = ensure_datasheet_python()?;
        let script = dir.join("pdf2md.py");
        fs::write(&script, SCRIPT)
            .with_context(|| format!("could not write {}", script.display()))?;
        let output = Command::new(&python)
            .arg(&script)
            .current_dir(dir)
            .env_remove("PYTHONPATH")
            .env_remove("PYTHONHOME")
            .env("PYTHONDONTWRITEBYTECODE", "1")
            .output()
            .with_context(|| format!("cannot run {} to convert the datasheet", python.display()))?;
        let _ = fs::remove_file(&script);
        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            let stderr = stderr.trim();
            if stderr.is_empty() {
                bail!("PDF conversion failed using {}", python.display());
            }
            bail!("{stderr}");
        }
        let stdout = String::from_utf8_lossy(&output.stdout);
        let (pages, markdown) = split_pages(&stdout)?;
        let warning = String::from_utf8_lossy(&output.stderr);
        let warning = warning
            .lines()
            .find(|line| line.contains("no text layer"))
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_string);
        Ok(ConvertedPdf {
            markdown,
            pages,
            warning,
        })
    }
}

pub fn ensure_datasheet_python() -> Result<PathBuf> {
    let home =
        home_dir().context("HOME is not set; cannot create ~/.pcbcraft/venv/download-datasheet")?;
    ensure_datasheet_python_at(&home)
}

fn ensure_datasheet_python_at(home: &Path) -> Result<PathBuf> {
    let root = home.join(".pcbcraft/venv/download-datasheet");
    let python = root.join("bin/python");
    if venv_action(python.is_file(), stamp_text(&root).as_deref()) == VenvAction::Ready {
        return Ok(python);
    }

    let parent = home.join(".pcbcraft/venv");
    fs::create_dir_all(&parent)
        .with_context(|| format!("could not create {}", parent.display()))?;
    let lock_path = home.join(".pcbcraft/venv/download-datasheet.lock");
    let lock_file = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(false)
        .open(&lock_path)
        .with_context(|| format!("could not open {}", lock_path.display()))?;
    lock_exclusive(&lock_file)
        .with_context(|| format!("could not lock {}", lock_path.display()))?;

    match venv_action(python.is_file(), stamp_text(&root).as_deref()) {
        VenvAction::Ready => {}
        VenvAction::CreateAndInstall => {
            create_venv(&root)?;
            install_packages(&root)?;
        }
        VenvAction::Install => install_packages(&root)?,
    }
    Ok(python)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum VenvAction {
    Ready,
    CreateAndInstall,
    Install,
}

fn venv_action(python_is_file: bool, stamp: Option<&str>) -> VenvAction {
    let stamp_ok = stamp.is_some_and(|text| text.trim() == PACKAGE);
    if python_is_file && stamp_ok {
        VenvAction::Ready
    } else if python_is_file {
        VenvAction::Install
    } else {
        VenvAction::CreateAndInstall
    }
}

fn stamp_text(root: &Path) -> Option<String> {
    fs::read_to_string(root.join(STAMP)).ok()
}

fn create_venv(root: &Path) -> Result<()> {
    let status = Command::new("python3")
        .args(["-m", "venv"])
        .arg(root)
        .env_remove("PYTHONPATH")
        .env_remove("PYTHONHOME")
        .status()
        .with_context(|| format!("cannot run python3 to create {}", root.display()))?;
    if !status.success() {
        bail!(
            "could not create {}: python3 -m venv failed",
            root.display()
        );
    }
    Ok(())
}

fn install_packages(root: &Path) -> Result<()> {
    eprintln!("preparing ~/.pcbcraft/venv/download-datasheet ({PACKAGE})");
    let pip = root.join("bin/pip");
    let status = Command::new(&pip)
        .args(["install", "--disable-pip-version-check", PACKAGE])
        .env_remove("PYTHONPATH")
        .env_remove("PYTHONHOME")
        .status()
        .with_context(|| format!("cannot run {} to install {PACKAGE}", pip.display()))?;
    if !status.success() {
        bail!("could not install {PACKAGE} into {}", root.display());
    }
    fs::write(root.join(STAMP), format!("{PACKAGE}\n"))
        .with_context(|| format!("could not write {}", root.join(STAMP).display()))?;
    Ok(())
}

fn home_dir() -> Option<PathBuf> {
    let key = if cfg!(windows) { "USERPROFILE" } else { "HOME" };
    env::var_os(key)
        .map(PathBuf::from)
        .filter(|path| !path.as_os_str().is_empty())
}

#[cfg(unix)]
fn lock_exclusive(file: &fs::File) -> Result<()> {
    use std::os::unix::io::AsRawFd;
    const LOCK_EX: i32 = 2;
    let rc = unsafe { flock(file.as_raw_fd(), LOCK_EX) };
    if rc != 0 {
        bail!(
            "could not lock the datasheet environment: {}",
            std::io::Error::last_os_error()
        );
    }
    Ok(())
}

#[cfg(unix)]
unsafe extern "C" {
    fn flock(fd: i32, op: i32) -> i32;
}

#[cfg(not(unix))]
fn lock_exclusive(_file: &fs::File) -> Result<()> {
    Ok(())
}

fn split_pages(text: &str) -> Result<(u32, String)> {
    let mut offset = 0;
    for line in text.split_inclusive('\n').take(30) {
        let trimmed = line.trim_end_matches(['\n', '\r']);
        if let Some(number) = trimmed.strip_prefix("pages ") {
            if let Ok(pages) = number.trim().parse() {
                return Ok((pages, text[offset + line.len()..].to_string()));
            }
        }
        offset += line.len();
    }
    anyhow::bail!("PDF conversion returned no page count")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_page_count_is_the_first_line() {
        let (pages, body) = split_pages("pages 43\n# Title\n").unwrap();
        assert_eq!(pages, 43);
        assert_eq!(body, "# Title\n");
        let (pages, body) = split_pages("Warning - arguments ignored.\npages 9\nbody\n").unwrap();
        assert_eq!(pages, 9);
        assert_eq!(body, "body\n");
        assert!(split_pages("not a header\n").is_err());
    }

    #[test]
    fn the_stamp_decides_whether_the_venv_is_installed() {
        assert_eq!(venv_action(true, Some(PACKAGE)), VenvAction::Ready);
        assert_eq!(venv_action(true, Some("pymupdf==2.1\n")), VenvAction::Ready);
        assert_eq!(
            venv_action(false, Some(PACKAGE)),
            VenvAction::CreateAndInstall
        );
        assert_eq!(venv_action(false, None), VenvAction::CreateAndInstall);
        assert_eq!(venv_action(true, None), VenvAction::Install);
        assert_eq!(
            venv_action(true, Some("pymupdf==1.28.2")),
            VenvAction::Install
        );
    }

    #[test]
    fn a_ready_venv_returns_its_python_without_running_a_command() {
        let home = std::env::temp_dir().join(format!(
            "pcbcraft-datasheet-venv-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let root = home.join(".pcbcraft/venv/download-datasheet");
        let python = root.join("bin/python");
        fs::create_dir_all(python.parent().unwrap()).unwrap();
        fs::write(&python, "ready").unwrap();
        fs::write(root.join(STAMP), format!("{PACKAGE}\n")).unwrap();

        let found = ensure_datasheet_python_at(&home).unwrap();

        assert_eq!(found, python);
        assert_eq!(fs::read_to_string(&python).unwrap(), "ready");
        assert!(!home.join(".pcbcraft/venv/download-datasheet.lock").exists());
        let _ = fs::remove_dir_all(&home);
    }
}

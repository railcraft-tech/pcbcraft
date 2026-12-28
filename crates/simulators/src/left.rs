//! The files that a run left behind.

use std::fs;
use std::path::Path;
use std::time::SystemTime;

use anyhow::{Context, Result};
use pcbcraft_application::ports::{RawCase, RawFile};

/// A file of more than this is not read.
const MOST_BYTES: u64 = 16 << 20;
const MOST_FILES: usize = 200;
const DEPTH: usize = 3;

/// Writes the input into the folder of the run.
pub fn write(case: &RawCase, dir: &Path) -> Result<()> {
    fs::create_dir_all(dir).with_context(|| format!("make {}", dir.display()))?;
    for (name, text) in &case.files {
        fs::write(dir.join(name), text).with_context(|| format!("write {name}"))?;
    }
    Ok(())
}

/// What changed in a folder since `before`, but for the input of the run.
pub fn files(case: &RawCase, dir: &Path, before: SystemTime) -> Vec<RawFile> {
    let mut own = Vec::new();
    collect(dir, dir, before, DEPTH, &mut own);
    own.retain(|file| case.main != file.name && !case.files.iter().any(|own| own.0 == file.name));
    own.sort_by(|a, b| a.name.cmp(&b.name));
    own
}

fn collect(root: &Path, dir: &Path, before: SystemTime, depth: usize, own: &mut Vec<RawFile>) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() && depth > 1 {
            collect(root, &path, before, depth - 1, own);
        }
        let Ok(file) = entry.metadata() else {
            continue;
        };
        // Some file systems keep times in whole seconds.
        let is_new = file.modified().is_ok_and(|time| time >= before);
        if !kind.is_file() || !is_new || own.len() >= MOST_FILES {
            continue;
        }
        let text = (file.len() <= MOST_BYTES)
            .then(|| fs::read(&path).ok())
            .flatten();
        let text = text.filter(|bytes| !bytes.contains(&0));
        let name = path.strip_prefix(root).unwrap_or(&path);
        own.push(RawFile {
            name: name.to_string_lossy().replace('\\', "/"),
            bytes: file.len(),
            text: text.and_then(|bytes| String::from_utf8(bytes).ok()),
        });
    }
}

/// A little before now.
pub fn before() -> SystemTime {
    let now = SystemTime::now();
    now.checked_sub(std::time::Duration::from_secs(1))
        .unwrap_or(now)
}

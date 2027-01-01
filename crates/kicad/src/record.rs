//! What a later call has to know about a change, kept in `.pcbcraft/kicad/`
//! beside the board or the schematic, and how a file gets a new text.

use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::own_folder;
use crate::scratch::unique_suffix;

/// A place for something about `file`, in the folder beside it.
pub fn beside(file: &Path, name: &str) -> PathBuf {
    file.with_file_name(format!(".pcbcraft/kicad/{name}"))
}

pub fn load<T: DeserializeOwned>(record: &Path) -> Result<Option<T>> {
    let text = match fs::read_to_string(record) {
        Err(err) if err.kind() == ErrorKind::NotFound => return Ok(None),
        text => text.with_context(|| format!("read {}", record.display()))?,
    };
    let value = serde_json::from_str(&text);
    let value = value.with_context(|| format!("{} is not from this pcbcraft", record.display()))?;
    Ok(Some(value))
}

/// Writes all of it or nothing.
pub fn store(record: &Path, value: &impl Serialize) -> Result<()> {
    let write = || -> Result<()> {
        own_folder::create(&record.with_file_name(""))?;
        let new = record.with_extension(unique_suffix());
        fs::write(&new, serde_json::to_string(value)?)?;
        Ok(fs::rename(&new, record)?)
    };
    write().with_context(|| format!("write {}", record.display()))
}

pub fn clear(record: &Path) -> Result<()> {
    match fs::remove_file(record) {
        Err(err) if err.kind() != ErrorKind::NotFound => {
            Err(err).with_context(|| format!("delete {}", record.display()))
        }
        _ => Ok(()),
    }
}

/// Puts a new file in the place of an old one, which is there until the new one
/// is complete.
pub fn replace(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        own_folder::create(folder)?;
    }
    // A link stays, and what it leads to is replaced.
    let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    let new = path.with_file_name(format!(".{name}.{}", unique_suffix()));
    let write = || {
        let mut file = File::create(&new)?;
        file.write_all(text.as_bytes())?;
        if let Ok(old) = fs::metadata(&path) {
            file.set_permissions(old.permissions())?;
        }
        file.sync_all()?;
        fs::rename(&new, &path)
    };
    let written = write();
    if written.is_err() {
        let _ = fs::remove_file(&new);
    }
    written
}

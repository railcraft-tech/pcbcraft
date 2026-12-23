//! What a later call has to know about a change, kept in `.pcbcraft/kicad/`
//! beside the board or the schematic.

use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde::de::DeserializeOwned;
use serde::Serialize;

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
        fs::create_dir_all(record.with_file_name(""))?;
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

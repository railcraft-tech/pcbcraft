//! The VHDL that somebody wrote.

use std::fs;
use std::path::PathBuf;

use anyhow::{ensure, Context, Result};

/// The files as a simulator takes them, by name and text.
pub fn read_sources(paths: &[PathBuf]) -> Result<Vec<(String, String)>> {
    let mut files: Vec<(String, String)> = Vec::new();
    for path in paths {
        let text = fs::read_to_string(path);
        let text = text.with_context(|| format!("cannot read {}", path.display()))?;
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        // GHDL names a mistake by its file, and all of them lie in one folder.
        ensure!(
            !files.iter().any(|(own, _)| *own == name),
            "two files are called {name}"
        );
        files.push((name.into_owned(), text));
    }
    Ok(files)
}

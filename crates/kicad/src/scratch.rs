//! Temporary directories for one call.
//!
//! The MCP server is one process that runs calls in parallel, so a name built
//! from the process id alone is shared between calls. Every directory here
//! also carries a counter.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use anyhow::{Context, Result};

/// A fresh, empty directory that no other call in this process uses.
pub fn scratch(label: &str) -> PathBuf {
    let path = std::env::temp_dir().join(format!(
        "pcbcraft-{label}-{}-{}",
        std::process::id(),
        next()
    ));
    let _ = fs::remove_dir_all(&path);
    fs::create_dir_all(&path).ok();
    path
}

/// A unique suffix for files written beside their target before a rename.
pub fn unique_suffix() -> String {
    format!("{}-{}", std::process::id(), next())
}

fn next() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// A [`scratch`] directory that is removed when it goes out of scope.
pub struct ScratchDir(PathBuf);

impl ScratchDir {
    pub fn new(label: &str) -> Self {
        Self(scratch(label))
    }

    pub fn join(&self, name: impl AsRef<Path>) -> PathBuf {
        self.0.join(name)
    }
}

impl std::ops::Deref for ScratchDir {
    type Target = Path;

    fn deref(&self) -> &Path {
        &self.0
    }
}

impl Drop for ScratchDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// Writes a program for a test to run. Another process copies it into place: a
/// file that this one had open for writing may still be open in a program that
/// another test starts at that moment, and then it does not run ("Text file busy").
#[cfg(test)]
pub fn write_program(path: &Path, text: &str) {
    if !cfg!(unix) {
        return fs::write(path, text).unwrap();
    }
    let source = path.with_extension("source");
    fs::write(&source, text).unwrap();
    let status = std::process::Command::new("/bin/sh")
        .args(["-c", r#"cp "$1" "$2" && chmod 755 "$2""#, "sh"])
        .args([&source, path])
        .status();
    assert!(status.unwrap().success());
    fs::remove_file(source).unwrap();
}

/// Gives the copy of a project in `copy` the library tables of the project.
/// The libraries stay where they are.
pub fn copy_library_tables(project: &Path, copy: &Path) -> Result<()> {
    let project = match project.to_str() {
        Some("") => Path::new("."),
        _ => project,
    };
    let place = fs::canonicalize(project);
    let place = place.with_context(|| format!("find the folder {}", project.display()))?;
    let place = place.display().to_string().replace('\\', "/");
    for table in ["sym-lib-table", "fp-lib-table"] {
        if let Ok(text) = fs::read_to_string(project.join(table)) {
            fs::write(copy.join(table), text.replace("${KIPRJMOD}", &place))?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_directories_with_one_label_differ_and_go_away() {
        let first = ScratchDir::new("same");
        let second = ScratchDir::new("same");
        assert_ne!(first.to_path_buf(), second.to_path_buf());
        assert!(first.is_dir());
        let path = first.to_path_buf();
        drop(first);
        assert!(!path.exists());
    }

    #[test]
    fn a_copy_uses_the_libraries_of_the_project() {
        let (project, copy) = (ScratchDir::new("project"), ScratchDir::new("copy"));
        let table = r#"(fp_lib_table (lib (name "own")(uri "${KIPRJMOD}/own.pretty")))"#;
        fs::write(project.join("fp-lib-table"), table).unwrap();
        copy_library_tables(&project, &copy).unwrap();
        let place = fs::canonicalize(&*project).unwrap();
        let place = place.display().to_string().replace('\\', "/");
        assert_eq!(
            fs::read_to_string(copy.join("fp-lib-table")).unwrap(),
            format!(r#"(fp_lib_table (lib (name "own")(uri "{place}/own.pretty")))"#)
        );
        assert!(!copy.join("sym-lib-table").exists());
        // The folder of a file that is named without one.
        copy_library_tables(Path::new(""), &copy).unwrap();
    }
}

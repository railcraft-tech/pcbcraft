//! Temporary directories for one call.
//!
//! The MCP server is one process that runs calls in parallel, so a name built
//! from the process id alone is shared between calls. Every directory here
//! also carries a counter.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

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
}

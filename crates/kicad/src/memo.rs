//! In-process memo of values parsed from a file.
//!
//! A long-lived process (the MCP server, or one `tests run` with several
//! validators) asks for the same board again and again. The memo hands back the
//! parsed value while the file's size and modification time are unchanged.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use anyhow::{Context, Result};

/// Boards kept at once. A session rarely touches more than a couple.
const CAPACITY: usize = 8;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) struct Stamp {
    pub len: u64,
    pub modified: Option<SystemTime>,
}

impl Stamp {
    pub fn of(path: &Path) -> Result<Self> {
        let meta = fs::metadata(path).with_context(|| format!("cannot read {}", path.display()))?;
        Ok(Self {
            len: meta.len(),
            modified: meta.modified().ok(),
        })
    }

    /// Nanoseconds since the epoch, or 0 when the platform has no mtime.
    pub fn modified_ns(&self) -> u128 {
        self.modified
            .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
            .map_or(0, |since| since.as_nanos())
    }
}

type Entry<T> = (Stamp, Arc<T>);

pub(crate) struct Memo<T> {
    entries: Mutex<BTreeMap<(PathBuf, String), Entry<T>>>,
}

impl<T> Memo<T> {
    pub const fn new() -> Self {
        Self {
            entries: Mutex::new(BTreeMap::new()),
        }
    }

    /// The value for `path` under `key`, built again when the file changed.
    /// `key` separates values derived from the same file with different inputs.
    pub fn get_or_build(
        &self,
        path: &Path,
        key: &str,
        build: impl FnOnce() -> Result<T>,
    ) -> Result<Arc<T>> {
        let stamp = Stamp::of(path)?;
        let id = (path.to_path_buf(), key.to_string());
        if let Some((seen, value)) = self.lock().get(&id) {
            if *seen == stamp && stamp.modified.is_some() {
                return Ok(Arc::clone(value));
            }
        }
        let value = Arc::new(build()?);
        let mut entries = self.lock();
        if entries.len() >= CAPACITY && !entries.contains_key(&id) {
            entries.clear();
        }
        entries.insert(id, (stamp, Arc::clone(&value)));
        Ok(value)
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, BTreeMap<(PathBuf, String), Entry<T>>> {
        // A panic while holding the lock leaves only a cache behind; keep using it.
        self.entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn an_unchanged_file_is_built_once() {
        let dir = std::env::temp_dir().join(format!("pcbcraft-memo-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("a.txt");
        fs::write(&path, "one").unwrap();
        let memo = Memo::new();
        let builds = Cell::new(0);
        let build = || {
            builds.set(builds.get() + 1);
            Ok(fs::read_to_string(&path).unwrap())
        };
        let first = memo.get_or_build(&path, "", build).unwrap();
        let second = memo.get_or_build(&path, "", build).unwrap();
        assert_eq!(builds.get(), 1);
        assert!(Arc::ptr_eq(&first, &second));

        fs::write(&path, "three").unwrap();
        let third = memo.get_or_build(&path, "", build).unwrap();
        assert_eq!(builds.get(), 2);
        assert_eq!(*third, "three");

        memo.get_or_build(&path, "other", build).unwrap();
        assert_eq!(builds.get(), 3, "a different key is a different value");
        fs::remove_dir_all(&dir).unwrap();
    }
}

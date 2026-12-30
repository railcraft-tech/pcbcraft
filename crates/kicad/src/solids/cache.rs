//! Solids that were read before. A model is the same in every project, so they lie
//! in the cache of the user.

use std::fs::{self, File};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use pcbcraft_domain::solid::{from_bytes, to_bytes, Solid};
use sha2::{Digest, Sha256};

use crate::memo::Stamp;
use crate::rotation_db::cache_dir;
use crate::scratch::unique_suffix;

/// Bump when the same file is read in another way.
const VERSION: u32 = 1;
/// What nobody asked for so long is thrown away.
const KEPT: Duration = Duration::from_secs(30 * 24 * 3600);
/// How exactly a file knows when it was used last.
const SOME_TIME: Duration = Duration::from_secs(24 * 3600);

pub(super) struct Cache {
    folder: PathBuf,
}

impl Cache {
    pub fn of_user() -> Self {
        // Tests leave the cache of whoever runs them alone.
        let folder = match cfg!(test) {
            true => std::env::temp_dir().join("pcbcraft-tests"),
            false => cache_dir(None),
        };
        Self::at(folder.join("solids"))
    }

    fn at(folder: PathBuf) -> Self {
        Self { folder }
    }

    pub fn key(content: &str) -> String {
        let mut hasher = Sha256::new();
        hasher.update(format!("{VERSION}\n{content}"));
        format!("{:x}", hasher.finalize())
    }

    /// What changes when a file does. None when the system does not say when a
    /// file was written.
    pub fn state(path: &Path) -> Option<String> {
        let path = path.canonicalize().ok()?;
        let stamp = Stamp::of(&path).ok()?;
        stamp.modified?;
        Some(format!(
            "{} {} {}",
            path.display(),
            stamp.len,
            stamp.modified_ns()
        ))
    }

    pub fn get(&self, key: &str) -> Option<Arc<Solid>> {
        let path = self.place(key);
        let solid = from_bytes(&fs::read(&path).ok()?)?;
        if age(&path).is_some_and(|age| age > SOME_TIME) {
            let file = File::options().write(true).open(&path);
            let _ = file.and_then(|file| file.set_modified(SystemTime::now()));
        }
        Some(Arc::new(solid))
    }

    /// The cache only saves time, so a full disk is no error.
    pub fn put(&self, key: &str, solid: &Solid) {
        let path = self.place(key);
        let new = path.with_extension(unique_suffix());
        let _ = fs::create_dir_all(&self.folder)
            .and_then(|()| fs::write(&new, to_bytes(solid)))
            .and_then(|()| fs::rename(&new, &path));
        self.throw_away();
    }

    fn throw_away(&self) {
        let files = fs::read_dir(&self.folder).into_iter().flatten();
        for file in files.filter_map(|file| Some(file.ok()?.path())) {
            if age(&file).is_some_and(|age| age > KEPT) {
                let _ = fs::remove_file(file);
            }
        }
    }

    fn place(&self, key: &str) -> PathBuf {
        self.folder.join(format!("{key}.bin"))
    }
}

fn age(path: &Path) -> Option<Duration> {
    let modified = fs::metadata(path).and_then(|own| own.modified()).ok()?;
    SystemTime::now().duration_since(modified).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch::ScratchDir;
    use pcbcraft_domain::geometry::Point;

    #[test]
    fn a_solid_that_nobody_needs_any_more_is_thrown_away() {
        let folder = ScratchDir::new("solid-cache");
        let cache = Cache::at(folder.to_path_buf());
        let corners = [
            Point::new(0.0, 0.0),
            Point::new(1.0, 0.0),
            Point::new(0.0, 1.0),
        ];
        let solid = Solid::prism(&corners, 0.0, 1.0);
        assert!(cache.get("one").is_none());
        cache.put("one", &solid);
        cache.put("two", &solid);
        assert_eq!(*cache.get("one").unwrap(), solid);
        let old = |key: &str, days: u64| {
            let file = File::options().write(true).open(cache.place(key)).unwrap();
            let then = SystemTime::now() - Duration::from_secs(days * 24 * 3600);
            file.set_modified(then).unwrap();
        };
        old("one", 40);
        old("two", 20);
        cache.put("three", &solid);
        assert!(cache.get("one").is_none());
        // Reading it makes it young again.
        assert!(cache.get("two").is_some());
        assert!(age(&cache.place("two")).unwrap() < SOME_TIME);
    }

    #[test]
    fn a_changed_file_has_another_state() {
        let folder = ScratchDir::new("solid-state");
        let file = folder.join("case.step");
        assert_eq!(Cache::state(&file), None);
        fs::write(&file, "one").unwrap();
        let first = Cache::state(&file);
        assert!(first.is_some());
        fs::write(&file, "three").unwrap();
        assert_ne!(Cache::state(&file), first);
    }
}

//! The files of the sheets, and what `apply` did to them last.

use std::fs::{self, File};
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use anyhow::{ensure, Context, Result};
use pcbcraft_application::ports::{ChangedPage, SchematicEditor, SheetChange, SheetStore};

use super::trial::main_of_copy;
use crate::record;
use crate::saved::lock_file;
use crate::scratch::unique_suffix;
use crate::KiCad;

impl SheetStore for KiCad {
    fn lock(&self, main: &Path, files: &[&str]) -> Option<PathBuf> {
        let locks = files.iter().map(|file| lock_file(&path_of(main, file)));
        locks.flatten().find(|lock| lock.exists())
    }

    fn text(&self, main: &Path, file: &str) -> Result<Option<String>> {
        let path = path_of(main, file);
        match fs::read_to_string(&path) {
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
            text => {
                let text = text.with_context(|| format!("cannot read {}", path.display()))?;
                Ok(Some(text))
            }
        }
    }

    fn put(&self, main: &Path, file: &str, text: Option<&str>) -> Result<()> {
        // The name can come from a record that somebody edited.
        ensure!(file.ends_with(".kicad_sch"), "{file} is not a sheet");
        let path = path_of(main, file);
        let written = match text {
            Some(text) => replace(&path, text),
            None => fs::remove_file(&path),
        };
        written.with_context(|| format!("cannot write {}", path.display()))
    }

    fn load(&self, main: &Path) -> Result<Option<SheetChange>> {
        record::load(&record_of(main))
    }

    fn store(&self, main: &Path, change: &SheetChange) -> Result<()> {
        record::store(&record_of(main), change)
    }

    fn clear(&self, main: &Path) -> Result<()> {
        record::clear(&record_of(main))
    }

    fn kept(&self, main: &Path) -> Option<PathBuf> {
        let copy = main_of_copy(&copy_of(main), main);
        copy.filter(|copy| copy.is_file())
    }

    fn drop_kept(&self, main: &Path) -> Result<()> {
        let copy = copy_of(main);
        match fs::remove_dir_all(&copy) {
            Err(err) if err.kind() != ErrorKind::NotFound => {
                Err(err).with_context(|| format!("delete {}", copy.display()))
            }
            _ => Ok(()),
        }
    }
}

/// The editor of a KiCad that cannot be told anything: one before KiCad 11, or
/// one with its API off. It has to be closed. Only its lock files say whether it
/// is.
impl SchematicEditor for KiCad {
    fn is_live(&self) -> bool {
        false
    }

    fn problem(&self, main: &Path, files: &[&str]) -> Option<String> {
        let lock = self.lock(main, files)?;
        Some(format!(
            "The schematic is open in KiCad, and its next save there would write over the \
             change. Close the schematic editor, and open it again after the change. KiCad 11 can \
             leave it open when Preferences > Plugins > Enable KiCad API is on. If it is not open, \
             a crash left the lock file {}: delete it.",
            lock.display()
        ))
    }

    fn reload(&self, _: &[ChangedPage]) -> Result<()> {
        Ok(())
    }
}

fn path_of(main: &Path, file: &str) -> PathBuf {
    main.parent().unwrap_or(Path::new(".")).join(file)
}

/// `demo.kicad_sch.json`. The record of a board has the name without its ending.
fn record_of(main: &Path) -> PathBuf {
    let name = main.file_name().unwrap_or_default().to_string_lossy();
    record::beside(main, &format!("{name}.json"))
}

/// The folder for a copy that a person looks at.
pub(super) fn copy_of(main: &Path) -> PathBuf {
    let name = main.file_stem().unwrap_or_default().to_string_lossy();
    record::beside(main, &format!("{name}-schematic"))
}

/// Puts a new file in the place of an old one, which is there until the new one
/// is complete.
fn replace(path: &Path, text: &str) -> std::io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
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

#[cfg(test)]
mod tests {
    use pcbcraft_application::ports::{ChangeState, SheetFile};

    use super::*;
    use crate::scratch::ScratchDir;

    #[test]
    fn a_file_is_replaced_as_a_whole() {
        let folder = ScratchDir::new("sheet-store");
        let main = folder.join("demo.kicad_sch");
        let kicad = KiCad::from_env();
        let text = |file: &str| kicad.text(&main, file).unwrap();
        assert_eq!(text("sub/power.kicad_sch"), None);
        kicad
            .put(&main, "sub/power.kicad_sch", Some("one"))
            .unwrap();
        kicad
            .put(&main, "sub/power.kicad_sch", Some("two"))
            .unwrap();
        assert_eq!(text("sub/power.kicad_sch").as_deref(), Some("two"));
        let files = fs::read_dir(folder.join("sub")).unwrap().count();
        assert_eq!(files, 1, "nothing is left beside it");
        kicad.put(&main, "sub/power.kicad_sch", None).unwrap();
        assert_eq!(text("sub/power.kicad_sch"), None);
        let other = kicad.put(&main, "notes.txt", Some("one"));
        assert!(other.unwrap_err().to_string().contains("is not a sheet"));
    }

    #[cfg(unix)]
    #[test]
    fn links_and_permissions_stay() {
        use std::os::unix::fs::{symlink, PermissionsExt};
        let folder = ScratchDir::new("sheet-links");
        let real = folder.join("real.kicad_sch");
        fs::write(&real, "one").unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o640)).unwrap();
        let main = folder.join("demo.kicad_sch");
        symlink(&real, &main).unwrap();
        let kicad = KiCad::from_env();
        kicad.put(&main, "demo.kicad_sch", Some("two")).unwrap();
        assert!(fs::symlink_metadata(&main).unwrap().is_symlink());
        assert_eq!(fs::read_to_string(&real).unwrap(), "two");
        let mode = fs::metadata(&real).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o640);
    }

    #[test]
    fn a_change_waits_beside_the_schematic() {
        let folder = ScratchDir::new("sheet-record");
        let main = folder.join("demo.kicad_sch");
        let kicad = KiCad::from_env();
        let change = SheetChange {
            name: "supply".to_string(),
            sheets: vec![SheetFile {
                file: "demo.kicad_sch".to_string(),
                before: Some("one".to_string()),
                after: None,
            }],
            state: ChangeState::Waiting,
        };
        assert_eq!(SheetStore::load(&kicad, &main).unwrap(), None);
        SheetStore::store(&kicad, &main, &change).unwrap();
        assert_eq!(SheetStore::load(&kicad, &main).unwrap(), Some(change));
        assert!(folder.join(".pcbcraft/kicad/demo.kicad_sch.json").is_file());
        SheetStore::clear(&kicad, &main).unwrap();
        assert_eq!(SheetStore::load(&kicad, &main).unwrap(), None);
    }

    #[test]
    fn an_open_sheet_has_a_lock() {
        let folder = ScratchDir::new("sheet-lock");
        let main = folder.join("demo.kicad_sch");
        let kicad = KiCad::from_env();
        let files = ["demo.kicad_sch", "sub/power.kicad_sch"];
        assert_eq!(kicad.lock(&main, &files), None);
        assert_eq!(kicad.problem(&main, &files), None);
        fs::create_dir(folder.join("sub")).unwrap();
        let lock = folder.join("sub/~power.kicad_sch.lck");
        fs::write(&lock, "{}").unwrap();
        let problem = kicad.problem(&main, &files).unwrap();
        assert!(problem.contains("Close the schematic editor"), "{problem}");
        assert!(problem.contains("~power.kicad_sch.lck"), "{problem}");
        assert_eq!(kicad.lock(&main, &files), Some(lock));
    }
}

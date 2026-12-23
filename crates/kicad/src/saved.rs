//! What a KiCad file on disk stands for: when it was saved, and whether an
//! editor that may hold newer, unsaved work has it open.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// The state of one file at the time a command read it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SavedFile {
    pub path: PathBuf,
    pub saved: Option<SystemTime>,
    /// An editor holds this file. A project open in the KiCad manager with its
    /// board editor closed locks only the `.kicad_pro`.
    pub open: bool,
}

impl SavedFile {
    /// Take it before the file is read: a save during a long DRC is not in the answer.
    pub fn of(path: &Path) -> Self {
        Self {
            path: path.to_path_buf(),
            saved: fs::metadata(path).and_then(|meta| meta.modified()).ok(),
            open: lock_file(path).is_some_and(|lock| lock.exists()),
        }
    }
}

/// The file that an editor puts beside one that it has open.
pub fn lock_file(path: &Path) -> Option<PathBuf> {
    let name = path.file_name()?.to_string_lossy();
    Some(path.with_file_name(format!("~{name}.lck")))
}

/// Whether KiCad has the board or its project open.
pub fn open_in_kicad(board: &Path) -> bool {
    ["kicad_pcb", "kicad_pro"]
        .iter()
        .any(|extension| SavedFile::of(&board.with_extension(extension)).open)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch::ScratchDir;

    #[test]
    fn only_the_lock_of_the_file_itself_means_unsaved_edits() {
        let dir = ScratchDir::new("saved");
        let board = dir.join("radio.v2.kicad_pcb");
        fs::write(&board, "(kicad_pcb)").unwrap();
        assert!(SavedFile::of(&board).saved.is_some());
        assert!(!SavedFile::of(&board).open && !open_in_kicad(&board));
        fs::write(dir.join("~radio.v2.kicad_pro.lck"), "{}").unwrap();
        assert!(!SavedFile::of(&board).open && open_in_kicad(&board));
        fs::write(dir.join("~radio.v2.kicad_pcb.lck"), "{}").unwrap();
        assert!(SavedFile::of(&board).open && open_in_kicad(&board));
        assert_eq!(SavedFile::of(&dir.join("none.kicad_pcb")).saved, None);
    }
}

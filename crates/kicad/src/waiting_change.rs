//! The change that is open in KiCad and not ended, kept in
//! `.pcbcraft/kicad/` beside the board.

use std::path::{Path, PathBuf};

use anyhow::Result;
use pcbcraft_application::ports::{WaitingChange, WaitingChanges};

use crate::closed_board::forget;
use crate::fabrication::KiCad;
use crate::record;

impl WaitingChanges for KiCad {
    fn load(&self, board: &Path) -> Result<Option<WaitingChange>> {
        record::load(&record_of(board))
    }

    fn store(&self, board: &Path, change: &WaitingChange) -> Result<()> {
        record::store(&record_of(board), change)
    }

    fn clear(&self, board: &Path) -> Result<()> {
        // First, because the record says that something waits.
        forget(board)?;
        record::clear(&record_of(board))
    }
}

fn record_of(board: &Path) -> PathBuf {
    let name = board.file_stem().unwrap_or_default().to_string_lossy();
    record::beside(board, &format!("{name}.json"))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use pcbcraft_application::ports::{Added, Copper, Form, Moved, Original};

    use super::*;
    use crate::scratch::ScratchDir;

    #[test]
    fn a_change_waits_for_its_own_board_until_it_is_cleared() {
        let dir = ScratchDir::new("waiting");
        let board = dir.join("radio.v2.kicad_pcb");
        let kicad = KiCad::from_env();
        assert_eq!(kicad.load(&board).unwrap(), None);
        kicad.clear(&board).unwrap();
        let mut change = WaitingChange {
            name: "GND".into(),
            copper: vec![Copper {
                id: "a".into(),
                net: "GND".into(),
                form: Form::Via {
                    at: [1, -2],
                    diameter: 3,
                    drill: 4,
                },
            }],
            removed: vec![Original {
                id: "c".into(),
                data: "AQ==".into(),
            }],
            moved: vec![Moved {
                reference: "R1".into(),
                before: Original {
                    id: "b".into(),
                    data: "AAEC".into(),
                },
                after: None,
            }],
            added: vec![Added {
                id: "d".into(),
                name: "zone of GND".into(),
                after: None,
            }],
            checked: None,
        };
        kicad.store(&board, &change).unwrap();
        change.checked = Some("(kicad_pcb)".into());
        kicad.store(&board, &change).unwrap();
        assert_eq!(kicad.load(&board).unwrap(), Some(change));
        assert_eq!(kicad.load(&dir.join("tv.kicad_pcb")).unwrap(), None);
        let kept = fs::read_dir(dir.join(".pcbcraft/kicad")).unwrap().count();
        assert_eq!(kept, 1, "nothing is left beside the record");
        kicad.clear(&board).unwrap();
        assert_eq!(kicad.load(&board).unwrap(), None);
    }
}

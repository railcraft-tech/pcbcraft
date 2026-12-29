//! Where changes of a board go, into KiCad or into its file, and whether it is
//! ready for them.

use std::path::Path;

use anyhow::{anyhow, bail, Result};
use serde_json::{json, Value};

use super::{listed, EDITS};
use crate::ports::{
    BoardEditor, DocumentKind, FoundKicad, OpenBoard, SavedBoard, SavedState, WaitingChanges,
};

const SWITCH_ON: &str = "Turn on Preferences > Plugins > Enable KiCad API, and restart KiCad.";

/// Who has a board.
enum Holder {
    Kicad,
    /// Nobody has it open, so that its file can be changed.
    File,
    /// KiCad has it and cannot be asked, with what to do about it.
    Unreachable(String),
}

/// The board in the KiCad that has it open, or its file when none has. An error
/// says what to do first.
pub fn open(
    editor: &dyn BoardEditor,
    files: &dyn SavedBoard,
    board: &Path,
) -> Result<Box<dyn OpenBoard>> {
    match holder(&editor.running(), files, board) {
        Holder::Kicad => editor.open(board),
        Holder::File => files.open(board),
        Holder::Unreachable(problem) => bail!(problem),
    }
}

/// Whether changes can go into `board` now, and if not, what to do about it. `board` has its links resolved. A project can be without one, and
/// then there is nothing to say about it.
pub fn status(
    editor: &dyn BoardEditor,
    files: &dyn SavedBoard,
    waiting: &dyn WaitingChanges,
    board: Option<&Path>,
) -> Value {
    let running = editor.running();
    let Some(board) = board else {
        return json!({
            "ok": null,
            "board": null,
            "open": null,
            "savesTo": null,
            "unsaved": null,
            "differences": [],
            "problem": null,
            "running": running_json(&running),
        });
    };
    let holder = holder(&running, files, board);
    let (open, saves_to) = match &holder {
        Holder::Kicad => (true, Some("KiCad")),
        Holder::File => (false, Some("file")),
        Holder::Unreachable(_) => (false, None),
    };
    let found = match holder {
        Holder::Kicad => editor.open(board),
        Holder::File => files.open(board),
        Holder::Unreachable(problem) => Err(anyhow!(problem)),
    };
    let text = found.and_then(|mut found| found.text());
    let state = text
        .and_then(|text| files.compare(board, &text))
        .map_err(|err| format!("{err:#}"));
    let (unsaved, problem) = match &state {
        Ok(state) => (
            match state {
                SavedState::Same => Some(false),
                SavedState::Unsaved(_) => Some(true),
                SavedState::OlderFormat(_) => None,
            },
            difference_problem(state, waiting, board),
        ),
        Err(problem) => (None, Some(problem.clone())),
    };
    let differences = match &state {
        Ok(SavedState::Unsaved(differences)) => differences.as_slice(),
        _ => &[],
    };
    json!({
        "ok": problem.is_none(),
        "board": board.display().to_string(),
        "open": open,
        "savesTo": saves_to,
        "unsaved": unsaved,
        "differences": differences,
        "problem": problem,
        "running": running_json(&running),
    })
}

fn running_json(running: &[FoundKicad]) -> Vec<Value> {
    let running = running.iter().map(|kicad| {
        json!({
            "version": kicad.version,
            "socket": kicad.socket.display().to_string(),
            "boards": paths(kicad, DocumentKind::Board),
            "schematics": paths(kicad, DocumentKind::Schematic),
            "problem": kicad.problem,
        })
    });
    running.collect()
}

/// KiCad makes a lock file for every board that it opens, so without one nobody
/// has it, whatever else is running.
fn holder(running: &[FoundKicad], files: &dyn SavedBoard, board: &Path) -> Holder {
    let held = running
        .iter()
        .flat_map(|kicad| &kicad.documents)
        .any(|open| open.kind == DocumentKind::Board && open.path == board);
    if held {
        return Holder::Kicad;
    }
    if !files.locked(board) {
        return Holder::File;
    }
    let shown = board.display();
    let silent = running.iter().find_map(|one| one.problem.as_ref());
    Holder::Unreachable(match silent {
        Some(problem) => format!(
            "A lock file ~*.lck beside {shown} says that KiCad has it open, and the KiCad that is \
             running does not say what it has: {problem}."
        ),
        None => format!(
            "A lock file ~*.lck beside {shown} says that KiCad has it open, but no API answers. \
             {SWITCH_ON} Or close the board there, and the change goes into the file. If KiCad is \
             not running, a crash left the lock file: open the board in KiCad again, or delete \
             the lock file."
        ),
    })
}

/// Why an open board that differs from its file takes no change.
pub(super) fn difference_problem(
    state: &SavedState,
    waiting: &dyn WaitingChanges,
    board: &Path,
) -> Option<String> {
    match state {
        SavedState::Same => None,
        SavedState::Unsaved(edits) => Some(match waiting.load(board) {
            Ok(Some(change)) => format!(
                "The change '{}' waits and is not saved. End it with kicad_resolve, which saves it \
                 or takes it back.",
                change.name
            ),
            _ => format!(
                "The board has edits in KiCad that are not in the file: {}. When they are finished, \
                 {EDITS}.",
                listed(edits)
            ),
        }),
        SavedState::OlderFormat(format) => Some(format!(
            "The file has the older format {format}, so it is not known whether KiCad has edits \
             that are not saved. Save the board once in KiCad."
        )),
    }
}

fn paths(kicad: &FoundKicad, kind: DocumentKind) -> Vec<String> {
    kicad
        .documents
        .iter()
        .filter(|open| open.kind == kind)
        .map(|open| open.path.display().to_string())
        .collect()
}

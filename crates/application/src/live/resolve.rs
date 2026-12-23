//! End a change that `apply` left in KiCad without saving it.

use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{listed, Desk, EDITS};
use crate::ports::{SavedState, WaitingChange};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Save,
    TakeBack,
}

/// Save the waiting change or take it back. Neither touches edits that came
/// after it: with some, only taking back is possible. `edits` saves those that
/// a person made as well, and does so when no change waits.
pub fn resolve(desk: &mut Desk, decision: Decision, edits: bool) -> Result<Value> {
    ensure!(
        !edits || decision == Decision::Save,
        "edits goes with save. What a person edited is undone in KiCad"
    );
    let waiting = desk.waiting.load(desk.board)?;
    if edits {
        return save_all(desk, waiting);
    }
    let change = waiting.with_context(|| {
        format!("no change of apply waits on this board. To save what a person edited, {EDITS}")
    })?;
    let now = desk.open.text()?;
    let ended = desk.files.compare(desk.board, &now)? == SavedState::Same;
    let (saved, problem) = if ended {
        // Someone saved or undid it in KiCad, or closed the board.
        let saved = desk.missing(&change)?.is_empty();
        desk.waiting.clear(desk.board)?;
        let problem = match (decision, saved) {
            (Decision::TakeBack, true) => Some("The change was saved in KiCad before."),
            (Decision::Save, false) => Some("The change is not on the board any more."),
            _ => None,
        };
        (saved, problem)
    } else if decision == Decision::Save {
        let checked = change.checked.as_deref().context(
            "KiCad's DRC was never asked about this change. Take it back and apply it again, or \
             save the board in KiCad",
        )?;
        desk.save(checked)?;
        (true, None)
    } else {
        let missing = desk.missing(&change)?;
        ensure!(
            missing.is_empty(),
            "the change was edited in KiCad, so it has to be undone there: {}",
            listed(&missing)
        );
        desk.take_back(&change)?;
        (false, None)
    };
    Ok(json!({
        "ok": problem.is_none(),
        "board": desk.board.display().to_string(),
        "name": change.name,
        "saved": saved,
        "takenBack": !saved,
        "problem": problem,
    }))
}

/// Save the board as it is in KiCad, whoever edited it, and say what that was
/// besides the change that waited.
fn save_all(desk: &mut Desk, waiting: Option<WaitingChange>) -> Result<Value> {
    let now = desk.open.text()?;
    let checked = waiting.as_ref().and_then(|own| own.checked.as_deref());
    let (edits, note) = match (desk.files.compare(desk.board, &now)?, checked) {
        (SavedState::Same, _) => (Some(Vec::new()), None),
        (_, Some(checked)) => (Some(desk.files.differences(checked, &now)?), None),
        (SavedState::Unsaved(edits), None) => {
            let note = waiting.as_ref().map(|own| {
                let name = &own.name;
                format!("KiCad did not confirm '{name}', so edits has what is from it as well.")
            });
            (Some(edits), note)
        }
        (SavedState::OlderFormat(format), None) => {
            let note = format!(
                "The file had the older format {format}, which KiCad converts, so it is not known \
                 what was edited."
            );
            (None, Some(note))
        }
    };
    desk.save(&now)?;
    Ok(json!({
        "ok": true,
        "board": desk.board.display().to_string(),
        "name": waiting.map(|own| own.name),
        "saved": true,
        "takenBack": false,
        "edits": edits,
        "note": note,
        "problem": null,
    }))
}

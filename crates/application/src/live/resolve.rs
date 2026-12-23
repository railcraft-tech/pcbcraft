//! End a change that `apply` left in KiCad without saving it.

use anyhow::{ensure, Context, Result};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{listed, Desk};
use crate::ports::SavedState;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    Save,
    TakeBack,
}

/// Save the waiting change or take it back. Neither touches edits that came
/// after it: with some, only taking back is possible.
pub fn resolve(desk: &mut Desk, decision: Decision) -> Result<Value> {
    let change = desk
        .waiting
        .load(desk.board)?
        .context("no change of apply waits on this board")?;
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

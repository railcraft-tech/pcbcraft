//! Work on a board that is open in KiCad, or on its file when nobody has it open.

mod apply;
mod changes;
mod resolve;
mod status;
#[cfg(test)]
mod tests;

use std::collections::HashSet;
use std::path::Path;

use anyhow::{bail, ensure, Result};
use serde::Deserialize;

use crate::ports::{
    Copper, Edit, Form, OpenBoard, SavedBoard, SavedState, WaitingChange, WaitingChanges,
};

pub(crate) use apply::end;
pub use apply::{apply, Proposal};
pub use changes::{draft_of, STAYS};
pub use resolve::{resolve, Decision};
pub use status::{open, status};

/// How to save edits that are not from `apply`.
const EDITS: &str =
    "save the board in KiCad, or call kicad_resolve with save and edits: true when \
                     the user agrees";

/// What `apply` does with a change that KiCad's DRC does not accept.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnErrors {
    /// Remove it again, so that the board is as before.
    #[default]
    TakeBack,
    /// Leave it in the editor without saving, until `resolve` ends it.
    Keep,
}

/// One board to work on: in KiCad when it is open there, as a file, and what
/// waits for a decision.
pub struct Desk<'a> {
    /// The file, with its links resolved.
    pub board: &'a Path,
    pub open: &'a mut dyn OpenBoard,
    pub files: &'a dyn SavedBoard,
    pub waiting: &'a dyn WaitingChanges,
}

impl Desk<'_> {
    /// The text of the open board, once it is known that the file has all of it.
    fn ready(&mut self) -> Result<String> {
        let text = self.open.text()?;
        let state = self.files.compare(self.board, &text)?;
        if let Some(problem) = status::difference_problem(&state, self.waiting, self.board) {
            bail!(problem);
        }
        // What waited here was saved or undone in KiCad.
        self.waiting.clear(self.board)?;
        Ok(text)
    }

    /// Save the board while it still is `checked`, and see that it worked.
    fn save(&mut self, checked: &str) -> Result<()> {
        let now = self.open.text()?;
        let edits = self.files.differences(checked, &now)?;
        ensure!(
            edits.is_empty(),
            "the board was edited in KiCad in the meantime: {}. When that is finished, {EDITS}",
            listed(&edits)
        );
        self.open.save()?;
        ensure!(
            self.files.compare(self.board, &now)? == SavedState::Same,
            "KiCad did not save the board. Look for its message on the screen"
        );
        self.waiting.clear(self.board)
    }

    /// What the open board has differently from an earlier text of it.
    fn differs(&mut self, before: &str) -> Result<Vec<String>> {
        let now = self.open.text()?;
        self.files.differences(before, &now)
    }

    /// What of a change is not on the board as `apply` left it.
    fn missing(&mut self, change: &WaitingChange) -> Result<Vec<String>> {
        if let (true, Some(text)) = (change.is_of_file(), &change.checked) {
            return self.differs(text);
        }
        let copper = self.changed(&change.copper)?;
        let mut missing: Vec<String> = copper.into_iter().map(described).collect();
        let gone = self.open.altered(&change.removed)?;
        match change.removed.len() - gone.len() {
            0 => {}
            back => missing.push(format!("{back} of the removed tracks and vias")),
        }
        for zone in &change.zones {
            let there = match &zone.after {
                Some(after) => self.open.altered(std::slice::from_ref(after))?.is_empty(),
                None => !self
                    .open
                    .originals(std::slice::from_ref(&zone.id))?
                    .is_empty(),
            };
            if !there {
                missing.push(format!("zone of {}", zone.net));
            }
        }
        for part in &change.moved {
            // Without an answer to the change it is only known how it was.
            let (state, moved) = match &part.after {
                Some(after) => (after, true),
                None => (&part.before, false),
            };
            let altered = !self.open.altered(std::slice::from_ref(state))?.is_empty();
            if altered == moved {
                missing.push(format!("part {}", part.reference));
            }
        }
        Ok(missing)
    }

    /// Those of `copper` that KiCad does not have, or has differently.
    fn changed<'c>(&mut self, copper: &'c [Copper]) -> Result<Vec<&'c Copper>> {
        let now: HashSet<Copper> = self.open.copper()?.into_iter().collect();
        Ok(copper.iter().filter(|one| !now.contains(one)).collect())
    }

    /// Remember how the new zones look now.
    fn see_zones(&mut self, change: &mut WaitingChange) -> Result<()> {
        for zone in &mut change.zones {
            let now = self.open.originals(std::slice::from_ref(&zone.id))?;
            zone.after = now.into_iter().next();
        }
        Ok(())
    }

    /// Do the opposite of a change, and forget it.
    fn take_back(&mut self, change: &WaitingChange) -> Result<()> {
        if change.is_of_file() {
            self.open.undo()?;
            return self.waiting.clear(self.board);
        }
        let copper = change.copper.iter().map(|one| &one.id);
        let added = copper.chain(change.zones.iter().map(|zone| &zone.id));
        let added = added.map(|id| Edit::Delete(id.clone()));
        let before = change.moved.iter().map(|part| &part.before);
        let before = before.chain(&change.removed);
        let before = before.map(|own| Edit::Restore(own.clone()));
        let name = format!("Take back: {}", change.name);
        self.open
            .change(&name, &added.chain(before).collect::<Vec<_>>())?;
        // The change is gone either way, and the next `apply` fills them again.
        let _ = self.open.refill_zones();
        self.waiting.clear(self.board)
    }
}

/// `a, b, and 3 more`.
pub(crate) fn listed(names: &[String]) -> String {
    const SHOWN: usize = 5;
    let mut text = names[..names.len().min(SHOWN)].join(", ");
    if names.len() > SHOWN {
        text.push_str(&format!(", and {} more", names.len() - SHOWN));
    }
    text
}

fn described(copper: &Copper) -> String {
    let net = &copper.net;
    let mm = |nm: i64| nm as f64 / 1e6;
    match &copper.form {
        Form::Track {
            layer,
            ends: [from, to],
            ..
        } => format!(
            "track of {net} on {layer} from {},{} to {},{}",
            mm(from[0]),
            mm(from[1]),
            mm(to[0]),
            mm(to[1])
        ),
        Form::Via { at, .. } => format!("via of {net} at {},{}", mm(at[0]), mm(at[1])),
    }
}

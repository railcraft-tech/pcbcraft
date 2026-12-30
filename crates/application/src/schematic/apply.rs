//! Puts a finished draft into the sheets of the project. KiCad checks it on a
//! copy first, so the project gets a change that is confirmed, or none.

use std::collections::BTreeSet;
use std::path::Path;

use anyhow::{bail, ensure, Context, Result};
use pcbcraft_domain::schematic::{FlawKind, Schematic, Sheet};
use serde_json::{json, Value};

use super::Draft;
use crate::live::{listed, Decision, OnErrors};
use crate::ports::{
    ChangeState, ChangedPage, SchematicEditor, SchematicFiles, SheetChange, SheetFile, SheetStore,
};

/// One schematic to work on: KiCad, the files of its sheets, and what waits for
/// a decision.
pub struct Desk<'a> {
    /// The file of the main sheet.
    pub main: &'a Path,
    pub files: &'a dyn SchematicFiles,
    pub store: &'a dyn SheetStore,
    pub editor: &'a dyn SchematicEditor,
}

/// How a draft goes into the project.
#[derive(Debug, Clone, Copy, Default)]
pub struct Proposal<'a> {
    /// What the change is called. Made from the steps when it is left out.
    pub name: Option<&'a str>,
    pub on_errors: OnErrors,
    /// Take a draft that breaks these rules for reading, and only these.
    pub accept: &'a [FlawKind],
    /// Take a draft however hard it is to read.
    pub force: bool,
    /// Let KiCad check it, and save nothing.
    pub dry_run: bool,
}

/// Let KiCad check a draft, and save it when nothing got worse. Otherwise it is
/// dropped or waits, as `on_errors` says. An error means that nothing was
/// changed.
pub fn apply(desk: &Desk, draft: &mut Draft, proposal: &Proposal) -> Result<Value> {
    ensure!(!draft.is_empty(), "the draft has no steps to apply");
    if let Some(problem) = desk.problem(&draft.basis().schematic)? {
        bail!(problem);
    }
    let name = match proposal.name {
        Some(name) => name.to_string(),
        None => listed(&draft.titles()),
    };
    let summary = draft.summary();
    let mut answer = json!({
        "ok": false,
        "schematic": desk.main.display().to_string(),
        "name": name,
        "confirmed": false,
        "saved": false,
        "takenBack": false,
        "kept": false,
        "problem": null,
        "sheets": sheets_json(&summary),
        "violations": summary["violations"],
        "noRoom": summary["noRoom"],
    });
    let problem = unused_variants(&summary);
    if let Some(problem) = problem.or_else(|| hard_to_read(&summary, proposal)) {
        answer["problem"] = json!(problem);
        return Ok(answer);
    }
    answer["check"] = draft.verify(desk.files, desk.main)?;
    let confirmed = draft.verdict.as_ref().is_some_and(|own| own.confirmed);
    answer["confirmed"] = json!(confirmed);
    let problem = (!confirmed).then_some(
        "KiCad finds new errors or other connections with the change than without it, see check.",
    );
    if proposal.dry_run {
        answer["ok"] = json!(confirmed);
        answer["dryRun"] = json!(true);
        answer["problem"] = json!(problem);
        return Ok(answer);
    }

    let trial = draft.trial(desk.files, desk.main)?;
    let change = SheetChange {
        name,
        sheets: trial.sheets().to_vec(),
        state: ChangeState::Waiting,
    };
    let (outcome, problem) = match (problem, proposal.on_errors) {
        (None, _) => match desk.carry_out(&change, Decision::Save)? {
            None => ("saved", None),
            Some(problem) => ("kept", Some(problem)),
        },
        (Some(problem), OnErrors::TakeBack) => ("takenBack", Some(problem.to_string())),
        (Some(problem), OnErrors::Keep) => {
            let copy = trial.keep()?;
            desk.store.store(desk.main, &change)?;
            answer["copy"] = json!(copy.display().to_string());
            (
                "kept",
                Some(format!("{problem} {}", waiting_problem(&change))),
            )
        }
    };
    answer[outcome] = json!(true);
    answer["ok"] = json!(outcome == "saved");
    answer["problem"] = json!(problem);
    if outcome == "saved" {
        answer["note"] = json!(desk.after_saving());
    }
    Ok(answer)
}

/// A variant that the project does not list is only written where a part differs,
/// so without one it would be lost.
fn unused_variants(summary: &Value) -> Option<String> {
    let unused = summary["unusedVariants"].as_array().into_iter().flatten();
    let names: Vec<&str> = unused.filter_map(Value::as_str).collect();
    (!names.is_empty()).then(|| {
        format!(
            "No part differs in the variant {}, and the project does not list it, so KiCad would \
             not know of it. Change a part in it with set and variant, or make the variant in KiCad.",
            names.join(", ")
        )
    })
}

/// Why a draft is too hard to read to be saved, and what to do about it.
fn hard_to_read(summary: &Value, proposal: &Proposal) -> Option<String> {
    let accepted = proposal.accept.iter().map(|rule| json!(rule));
    let accepted: Vec<Value> = accepted.collect();
    let flaws = summary["violations"].as_array().into_iter().flatten();
    let rules = flaws.map(|flaw| &flaw["rule"]);
    let mut rules: Vec<&Value> = rules.filter(|rule| !accepted.contains(rule)).collect();
    let has_room = summary["noRoom"] == json!([]);
    if proposal.force || (rules.is_empty() && has_room) {
        return None;
    }
    let problem = "The sheets would be hard to read, see violations and noRoom, so KiCad was not \
                   asked. Change the draft.";
    if !has_room {
        return Some(problem.to_string());
    }
    // What was accepted already has to be said again.
    rules.extend(&accepted);
    let names: BTreeSet<&str> = rules.into_iter().filter_map(Value::as_str).collect();
    let names: Vec<&str> = names.into_iter().collect();
    Some(format!(
        "{problem} When it has to stay as it is, for example on a sheet that is as dense already, \
         pass accept: {} (--accept {}). All other rules still hold then.",
        json!(names),
        names.join(",")
    ))
}

/// End a change that waits: save it, or forget it. The change that was saved
/// last can be taken back as well, because KiCad has no undo for it.
pub fn resolve(desk: &Desk, decision: Decision) -> Result<Value> {
    let change = desk.store.load(desk.main)?;
    let change = change.context("no change of apply waits on this schematic")?;
    desk.check_kept(&change)?;
    let (problem, note) = match decision {
        Decision::Save => {
            ensure!(
                change.state != ChangeState::Saved,
                "the change '{}' is saved already",
                change.name
            );
            (desk.carry_out(&change, decision)?, desk.after_saving())
        }
        Decision::TakeBack if change.state == ChangeState::Waiting => {
            desk.store.clear(desk.main)?;
            (None, "The project did not have the change.".to_string())
        }
        Decision::TakeBack => {
            let note = if desk.editor.is_live() {
                "The sheets are as before the change, and so is the schematic editor."
            } else {
                "The sheets are as before the change. Open the schematic in KiCad again."
            };
            (desk.carry_out(&change, decision)?, note.to_string())
        }
    };
    let ok = problem.is_none();
    if ok {
        desk.store.drop_kept(desk.main)?;
    }
    Ok(json!({
        "ok": ok,
        "schematic": desk.main.display().to_string(),
        "name": change.name,
        "saved": ok && decision == Decision::Save,
        "takenBack": ok && decision == Decision::TakeBack,
        "problem": problem,
        "note": ok.then_some(note),
    }))
}

/// Whether a draft can be saved into the schematic now, and if not, what to do
/// about it.
pub fn status(desk: &Desk) -> Value {
    let waiting = desk.waiting().ok().flatten();
    let problem = match &waiting {
        Some(change) => Some(waiting_problem(change)),
        None => {
            let read = desk.files.read(desk.main);
            let problem = read.and_then(|schematic| desk.problem(&schematic));
            problem.unwrap_or_else(|err| Some(format!("{err:#}")))
        }
    };
    let copy = waiting.as_ref().and_then(|_| desk.store.kept(desk.main));
    json!({
        "file": desk.main.display().to_string(),
        "ok": problem.is_none(),
        "live": desk.editor.is_live(),
        "problem": problem,
        "waiting": waiting.map(|change| change.name),
        "copy": copy.map(|copy| copy.display().to_string()),
    })
}

const AFTER_SAVING: &str = "The board gets it with Tools > Update PCB from Schematic in the board \
     editor. Taking it back is possible until the next apply, as long as nobody saves these \
     sheets: kicad_resolve with decision take_back and document schematic.";
const HOW_TO_END: &str =
    "kicad_resolve with document schematic saves it, or drops it with take_back.";

fn waiting_problem(change: &SheetChange) -> String {
    let what = match change.state {
        ChangeState::Interrupted => "was saved only in part",
        _ => "waits for a decision, and the project does not have it",
    };
    format!("The change '{}' {what}. {HOW_TO_END}", change.name)
}

/// Files to write, each with its new text. None deletes it.
type Todo = Vec<(String, Option<String>)>;

impl Desk<'_> {
    /// Why no draft can be saved now.
    fn problem(&self, schematic: &Schematic) -> Result<Option<String>> {
        if let Some(change) = self.waiting()? {
            return Ok(Some(waiting_problem(&change)));
        }
        let files: Vec<&str> = schematic.sheets.iter().map(|own| &*own.file).collect();
        let can_change = || self.files.can_change(self.main, schematic).err();
        let problem = self.editor.problem(self.main, &files);
        Ok(problem.or_else(|| can_change().map(|err| format!("{err:#}"))))
    }

    /// The change that nobody ended yet.
    fn waiting(&self) -> Result<Option<SheetChange>> {
        let change = self.store.load(self.main)?;
        Ok(change.filter(|change| change.state != ChangeState::Saved))
    }

    fn after_saving(&self) -> String {
        let seen = if self.editor.is_live() {
            "The schematic editor shows the change."
        } else {
            "Open the schematic in KiCad to see the change."
        };
        format!("{seen} {AFTER_SAVING}")
    }

    /// Brings the project to one side of a change, and an open editor with it.
    /// An error means that nothing was changed. When it stopped halfway and that
    /// could not be undone either, the answer says so.
    fn carry_out(&self, change: &SheetChange, decision: Decision) -> Result<Option<String>> {
        let todo = self.todo(change, decision)?;
        let files: Vec<&str> = change.sheets.iter().map(|own| own.file.as_str()).collect();
        let problem = || self.editor.problem(self.main, &files);
        if let Some(problem) = (!todo.is_empty()).then(problem).flatten() {
            bail!(problem);
        }
        let earlier = self.store.load(self.main)?;
        let texts = todo.iter().rev().map(|(file, _)| {
            let text = self.store.text(self.main, file)?;
            Ok((file.clone(), text))
        });
        let undo: Todo = texts.collect::<Result<_>>()?;
        let is_shown = self.editor.is_live() && !todo.is_empty();
        let before = is_shown.then(|| self.files.read(self.main)).transpose()?;

        let done = self.write(change, &todo);
        let done = done.and_then(|()| match decision {
            Decision::Save => self.note(change, ChangeState::Saved),
            Decision::TakeBack => self.store.clear(self.main),
        });
        let done = done.and_then(|()| before.map_or(Ok(()), |before| self.show_since(&before)));
        let Err(err) = done else {
            return Ok(None);
        };
        // An editor that did not read the new sheets still has the old ones.
        let undone = self.write(change, &undo).and_then(|()| match &earlier {
            Some(earlier) => self.store.store(self.main, earlier),
            None => self.store.clear(self.main),
        });
        match undone {
            Ok(()) => Err(err.context("nothing was changed")),
            Err(_) => Ok(Some(format!(
                "Only a part of the sheets is written: {err:#}. When that is solved, {HOW_TO_END}"
            ))),
        }
    }

    fn note(&self, change: &SheetChange, state: ChangeState) -> Result<()> {
        let change = SheetChange {
            state,
            ..change.clone()
        };
        self.store.store(self.main, &change)
    }

    /// Writes the files that do not have their text yet.
    fn write(&self, change: &SheetChange, todo: &Todo) -> Result<()> {
        // After a crash a later call can go on from here.
        self.note(change, ChangeState::Interrupted)?;
        for (file, text) in todo {
            if self.store.text(self.main, file)? != *text {
                self.store.put(self.main, file, text.as_deref())?;
            }
        }
        Ok(())
    }

    /// Has the open editor read the sheets again, and show what is different.
    fn show_since(&self, before: &Schematic) -> Result<()> {
        let now = self.files.read(self.main)?;
        self.editor.reload(&changed_pages(before, &now))
    }

    /// The files that are not yet as `decision` wants them. In their order no
    /// sheet is ever without the file of another one that it shows. An error
    /// says that somebody else changed them.
    fn todo(&self, change: &SheetChange, decision: Decision) -> Result<Todo> {
        let mut todo = Todo::new();
        let mut others = Vec::new();
        // New sheets first, and the main sheet last.
        let (new, old): (Vec<&SheetFile>, Vec<_>) =
            change.sheets.iter().partition(|own| own.before.is_none());
        for own in new.into_iter().chain(old.into_iter().rev()) {
            let now = self.store.text(self.main, &own.file)?;
            let after = own.after.as_ref().or(own.before.as_ref());
            let (wanted, other) = match decision {
                Decision::Save => (after, own.before.as_ref()),
                Decision::TakeBack => (own.before.as_ref(), after),
            };
            // KiCad's check was about all of the sheets, also those that stay as
            // they are. Taking back leaves them alone.
            if now.as_ref() == wanted || (decision == Decision::TakeBack && own.after.is_none()) {
                continue;
            }
            if now.as_ref() == other {
                todo.push((own.file.clone(), wanted.cloned()));
            } else {
                others.push(own.file.clone());
            }
        }
        ensure!(
            others.is_empty(),
            "{} changed since then, so the change does not fit any more. {}",
            listed(&others),
            match decision {
                Decision::Save => "Make the draft again on the new schematic",
                Decision::TakeBack => "Undo it by hand, or with a new draft",
            }
        );
        if decision == Decision::TakeBack {
            todo.reverse();
        }
        Ok(todo)
    }

    /// Edits in the copy that a person looked at are not part of the change.
    fn check_kept(&self, change: &SheetChange) -> Result<()> {
        let Some(copy) = self.store.kept(self.main) else {
            return Ok(());
        };
        let files: Vec<&str> = change.sheets.iter().map(|own| own.file.as_str()).collect();
        ensure!(
            self.store.lock(&copy, &files).is_none(),
            "the copy {} is open in KiCad. Close it there first",
            copy.display()
        );
        for own in &change.sheets {
            let now = self.store.text(&copy, &own.file)?;
            ensure!(
                now.as_ref() == own.after.as_ref().or(own.before.as_ref()),
                "the copy {} was edited in KiCad, and these edits are not part of the change. \
                 Put them into a draft if they are needed, delete the folder of the copy, and \
                 try again",
                copy.display()
            );
        }
        Ok(())
    }
}

/// What is new or different on the pages, without those where nothing is.
fn changed_pages(before: &Schematic, now: &Schematic) -> Vec<ChangedPage> {
    let nothing = Sheet::default();
    let pages = now.pages.iter().map(|page| {
        let mut others = before.pages.iter();
        let old = others.find(|other| other.path == page.path);
        let old = old.map_or(&nothing, |old| &before.sheets[old.sheet]);
        ChangedPage {
            path: page.path.clone(),
            items: now.sheets[page.sheet].altered_since(old),
        }
    });
    pages.filter(|page| !page.items.is_empty()).collect()
}

/// The sheets that change.
fn sheets_json(summary: &Value) -> Vec<Value> {
    let sheets = summary["sheets"].as_array().into_iter().flatten();
    let sheets = sheets.map(|own| {
        json!({
            "sheet": own["sheet"],
            "file": own["file"],
            "isNew": own["isNew"],
        })
    });
    sheets.collect()
}

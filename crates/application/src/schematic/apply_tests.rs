//! What becomes of the files when a draft is applied.

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::ops::Range;
use std::path::{Path, PathBuf};

use anyhow::{bail, ensure, Result};
use pcbcraft_domain::schematic::FlawKind;
use serde_json::{json, Value};

use super::tests::{at, draft, finding, step, supply_sheet, text_of, try_step, Kicad};
use super::{apply, resolve, status, Desk, Draft, Proposal};
use crate::live::{Decision, OnErrors};
use crate::ports::{ChangeState, ChangedPage, SchematicEditor, SheetChange, SheetStore};

const MAIN: &str = "/project/demo.kicad_sch";
const COPY: &str = "/project/copy/demo.kicad_sch";

type Texts = BTreeMap<String, String>;

/// A folder with sheets, and what happened to it.
#[derive(Default)]
struct Folder {
    texts: RefCell<Texts>,
    change: RefCell<Option<SheetChange>>,
    copy: RefCell<Option<Texts>>,
    /// The files that were written, in this order.
    written: RefCell<Vec<String>>,
    /// Which of these writes fail.
    broken: Cell<Option<(usize, usize)>>,
    editor: Editor,
}

/// The editor of a person who has the schematic open, or not.
#[derive(Default)]
struct Editor {
    is_live: Cell<bool>,
    problem: Cell<Option<&'static str>>,
    /// Why it does not read the files again.
    refuses: Cell<Option<&'static str>>,
    /// What it was told to read again.
    shown: RefCell<Vec<Vec<ChangedPage>>>,
}

impl SchematicEditor for Editor {
    fn is_live(&self) -> bool {
        self.is_live.get()
    }

    fn problem(&self, _: &Path, files: &[&str]) -> Option<String> {
        assert!(files.contains(&"demo.kicad_sch"));
        self.problem.get().map(str::to_string)
    }

    fn reload(&self, changed: &[ChangedPage]) -> Result<()> {
        if let Some(refuses) = self.refuses.get() {
            bail!(refuses);
        }
        self.shown.borrow_mut().push(changed.to_vec());
        Ok(())
    }
}

impl Folder {
    fn of(draft: &Draft) -> Self {
        let sheets = draft.basis().schematic.sheets.iter();
        let texts = sheets.map(|sheet| (sheet.file.clone(), text_of(sheet)));
        Self {
            texts: RefCell::new(texts.collect()),
            ..Self::default()
        }
    }

    fn breaks(&self, writes: Range<usize>) {
        self.written.borrow_mut().clear();
        self.broken.set(Some((writes.start, writes.end)));
    }

    fn edit(&self, file: &str) {
        let text = "edited".to_string();
        self.texts.borrow_mut().insert(file.to_string(), text);
    }

    fn state(&self) -> Option<ChangeState> {
        self.change.borrow().as_ref().map(|change| change.state)
    }

    fn written(&self) -> Vec<String> {
        self.written.take()
    }
}

impl SheetStore for Folder {
    fn lock(&self, _: &Path, _: &[&str]) -> Option<PathBuf> {
        None
    }

    fn text(&self, main: &Path, file: &str) -> Result<Option<String>> {
        if main == Path::new(COPY) {
            let copy = self.copy.borrow();
            return Ok(copy.as_ref().and_then(|copy| copy.get(file).cloned()));
        }
        Ok(self.texts.borrow().get(file).cloned())
    }

    fn put(&self, _: &Path, file: &str, text: Option<&str>) -> Result<()> {
        self.written.borrow_mut().push(file.to_string());
        let count = self.written.borrow().len();
        let broken = self.broken.get().map(|(from, to)| from..to);
        ensure!(
            !broken.is_some_and(|broken| broken.contains(&count)),
            "the disk is full"
        );
        let mut texts = self.texts.borrow_mut();
        match text {
            Some(text) => drop(texts.insert(file.to_string(), text.to_string())),
            None => drop(texts.remove(file)),
        }
        Ok(())
    }

    fn load(&self, _: &Path) -> Result<Option<SheetChange>> {
        Ok(self.change.borrow().clone())
    }

    fn store(&self, _: &Path, change: &SheetChange) -> Result<()> {
        *self.change.borrow_mut() = Some(change.clone());
        Ok(())
    }

    fn clear(&self, _: &Path) -> Result<()> {
        *self.change.borrow_mut() = None;
        Ok(())
    }

    fn kept(&self, _: &Path) -> Option<PathBuf> {
        let copy = self.copy.borrow();
        copy.as_ref().map(|_| PathBuf::from(COPY))
    }

    fn drop_kept(&self, _: &Path) -> Result<()> {
        *self.copy.borrow_mut() = None;
        Ok(())
    }
}

/// A KiCad that finds these new errors in any draft.
fn kicad(errors: usize) -> Kicad {
    let new = (0..errors).map(|index| finding("pin_not_driven", &index.to_string(), at(1, 1)));
    Kicad {
        lost: None,
        unknown: None,
        old: Vec::new(),
        new: new.collect(),
        copies: Default::default(),
        states: Default::default(),
    }
}

fn desk<'a>(kicad: &'a Kicad, folder: &'a Folder) -> Desk<'a> {
    Desk {
        main: Path::new(MAIN),
        files: kicad,
        store: folder,
        editor: &folder.editor,
    }
}

fn keep() -> Proposal<'static> {
    Proposal {
        on_errors: OnErrors::Keep,
        ..Proposal::default()
    }
}

fn error<T>(result: Result<T>) -> String {
    match result {
        Ok(_) => panic!("this has to fail"),
        Err(err) => format!("{err:#}"),
    }
}

/// Which of the flags of an answer are set.
fn flags(answer: &Value) -> Vec<&str> {
    let all = ["ok", "confirmed", "saved", "takenBack", "kept"];
    let set = all.into_iter().filter(|flag| answer[flag] == true);
    set.collect()
}

#[test]
fn a_confirmed_draft_is_saved_and_can_be_taken_back() {
    let mut draft = supply_sheet();
    let (kicad, folder) = (kicad(0), Folder::of(&draft));
    let before = folder.texts.borrow().clone();
    let desk = desk(&kicad, &folder);
    assert_eq!(status(&desk)["waiting"], json!(null));

    let dry = Proposal {
        dry_run: true,
        ..Proposal::default()
    };
    let answer = apply(&desk, &mut draft, &dry).unwrap();
    assert_eq!(flags(&answer), ["ok", "confirmed"]);
    assert_eq!(*folder.texts.borrow(), before);
    assert_eq!(folder.state(), None);

    let answer = apply(&desk, &mut draft, &Proposal::default()).unwrap();
    assert_eq!(flags(&answer), ["ok", "confirmed", "saved"], "{answer:#}");
    assert_eq!(
        answer["name"],
        "sheet Power supply, group LDO, place U1, place R1, connect R1.2, U1.EN, and 4 more"
    );
    assert_eq!(
        answer["sheets"],
        json!([
            {"sheet": "/", "file": "demo.kicad_sch", "isNew": false},
            {"sheet": "/Power supply/", "file": "power-supply.kicad_sch", "isNew": true},
        ])
    );
    // The main sheet shows the new one, so it comes after it.
    let files = ["power-supply.kicad_sch", "demo.kicad_sch"];
    assert_eq!(folder.written(), files);
    let sheets = &draft.drawn().schematic.sheets;
    let after: Texts = sheets
        .iter()
        .map(|sheet| (sheet.file.clone(), text_of(sheet)))
        .collect();
    assert_eq!(*folder.texts.borrow(), after);
    assert_eq!(folder.state(), Some(ChangeState::Saved));
    assert_eq!(
        *kicad.copies.lock().unwrap(),
        2,
        "KiCad looked at the draft once"
    );
    // Doing it again changes nothing, and nothing waits.
    apply(&desk, &mut draft, &Proposal::default()).unwrap();
    assert_eq!(folder.written(), Vec::<String>::new());
    assert!(error(resolve(&desk, Decision::Save)).contains("is saved already"));

    let answer = resolve(&desk, Decision::TakeBack).unwrap();
    assert_eq!(flags(&answer), ["ok", "takenBack"]);
    assert_eq!(folder.written(), ["demo.kicad_sch", files[0]]);
    assert_eq!(*folder.texts.borrow(), before);
    assert!(error(resolve(&desk, Decision::TakeBack)).contains("no change of apply waits"));
}

#[test]
fn a_variant_without_a_part_is_not_saved_in_silence() {
    let mut draft = supply_sheet();
    super::tests::step(&mut draft, json!({"kind": "variant", "name": "Lite"}));
    let (kicad, folder) = (kicad(0), Folder::of(&draft));
    let desk = desk(&kicad, &folder);
    let answer = apply(&desk, &mut draft, &Proposal::default()).unwrap();
    assert_eq!(answer["ok"], false);
    let problem = answer["problem"].as_str().unwrap();
    assert!(problem.contains("the new variant Lite"), "{problem}");
    assert_eq!(folder.state(), None);
}

#[test]
fn a_draft_with_new_errors_is_dropped_or_waits() {
    let mut draft = supply_sheet();
    let (kicad, folder) = (kicad(1), Folder::of(&draft));
    let before = folder.texts.borrow().clone();
    let desk = desk(&kicad, &folder);
    let answer = apply(&desk, &mut draft, &Proposal::default()).unwrap();
    assert_eq!(flags(&answer), ["takenBack"]);
    assert_eq!(answer["check"]["errors"], 1);
    assert_eq!(folder.state(), None);

    let answer = apply(&desk, &mut draft, &keep()).unwrap();
    assert_eq!(flags(&answer), ["kept"]);
    assert_eq!(answer["copy"], COPY);
    assert_eq!(*folder.texts.borrow(), before);
    assert_eq!(folder.state(), Some(ChangeState::Waiting));
    let next = error(apply(&desk, &mut draft, &keep()));
    assert!(next.contains("waits for a decision"), "{next}");
    let state = status(&desk);
    assert_eq!(
        (&state["ok"], &state["waiting"]),
        (&json!(false), &answer["name"])
    );

    // Nobody loses edits that were made in the copy.
    let sheets = folder.change.borrow().clone().unwrap().sheets.into_iter();
    let copy = sheets.map(|own| (own.file, own.after.or(own.before).unwrap()));
    let copy: Texts = copy.collect();
    let mut edited = copy.clone();
    edited.insert("demo.kicad_sch".to_string(), "edited".to_string());
    *folder.copy.borrow_mut() = Some(edited);
    for decision in [Decision::Save, Decision::TakeBack] {
        let err = error(resolve(&desk, decision));
        assert!(err.contains("was edited in KiCad"), "{err}");
    }
    *folder.copy.borrow_mut() = Some(copy);
    let answer = resolve(&desk, Decision::Save).unwrap();
    assert_eq!(flags(&answer), ["ok", "saved"]);
    assert_eq!(folder.texts.borrow().len(), 2);
    assert!(folder.copy.borrow().is_none());

    // One that waits is dropped, whatever became of the sheets.
    let folder = Folder::of(&draft);
    let desk = Desk {
        store: &folder,
        editor: &folder.editor,
        ..desk
    };
    apply(&desk, &mut draft, &keep()).unwrap();
    folder.edit("demo.kicad_sch");
    assert!(error(resolve(&desk, Decision::Save)).contains("demo.kicad_sch changed since then"));
    let answer = resolve(&desk, Decision::TakeBack).unwrap();
    assert_eq!(flags(&answer), ["ok", "takenBack"]);
    assert_eq!(folder.texts.borrow()["demo.kicad_sch"], "edited");
    assert_eq!(folder.state(), None);
}

#[test]
fn edits_of_others_are_never_written_over() {
    let mut draft = supply_sheet();
    let (kicad, folder) = (kicad(0), Folder::of(&draft));
    let desk = desk(&kicad, &folder);
    folder.editor.problem.set(Some("it is open"));
    let open = error(apply(&desk, &mut draft, &Proposal::default()));
    assert_eq!(open, "it is open");
    folder.editor.problem.set(None);

    let before = folder.texts.replace(Texts::new());
    folder.edit("demo.kicad_sch");
    let changed = error(apply(&desk, &mut draft, &Proposal::default()));
    assert!(changed.contains("Make the draft again"), "{changed}");
    assert_eq!((folder.state(), folder.written().len()), (None, 0));

    // Edits that came after the change stop taking it back.
    *folder.texts.borrow_mut() = before;
    apply(&desk, &mut draft, &Proposal::default()).unwrap();
    folder.written();
    folder.edit("power-supply.kicad_sch");
    let later = error(resolve(&desk, Decision::TakeBack));
    assert!(later.contains("Undo it by hand"), "{later}");
    assert_eq!(
        (folder.state(), folder.written().len()),
        (Some(ChangeState::Saved), 0)
    );
}

#[test]
fn a_save_that_breaks_off_is_undone_or_waits() {
    let mut draft = supply_sheet();
    let (kicad, folder) = (kicad(0), Folder::of(&draft));
    let before = folder.texts.borrow().clone();
    let desk = desk(&kicad, &folder);
    folder.breaks(2..3);
    let once = error(apply(&desk, &mut draft, &Proposal::default()));
    assert_eq!(once, "nothing was changed: the disk is full");
    assert_eq!((&*folder.texts.borrow(), folder.state()), (&before, None));

    folder.breaks(2..9);
    let answer = apply(&desk, &mut draft, &Proposal::default()).unwrap();
    assert_eq!(flags(&answer), ["confirmed", "kept"]);
    let problem = answer["problem"].as_str().unwrap();
    assert!(
        problem.contains("Only a part of the sheets is written"),
        "{problem}"
    );
    assert_eq!(folder.state(), Some(ChangeState::Interrupted));
    let half = folder.texts.borrow().clone();
    assert!(half.contains_key("power-supply.kicad_sch"));
    let next = error(apply(&desk, &mut draft, &Proposal::default()));
    assert!(next.contains("was saved only in part"), "{next}");

    // Both ways out of it work, from where it stopped.
    folder.broken.set(None);
    let change = folder.change.borrow().clone();
    folder.written();
    resolve(&desk, Decision::Save).unwrap();
    assert_eq!(folder.written(), ["demo.kicad_sch"]);
    assert_eq!(folder.state(), Some(ChangeState::Saved));
    *folder.texts.borrow_mut() = half;
    *folder.change.borrow_mut() = change;
    resolve(&desk, Decision::TakeBack).unwrap();
    assert_eq!((&*folder.texts.borrow(), folder.state()), (&before, None));
}

#[test]
fn an_open_editor_goes_along_with_the_files() {
    let mut draft = supply_sheet();
    let (kicad, folder) = (kicad(0), Folder::of(&draft));
    let before = folder.texts.borrow().clone();
    let (desk, editor) = (desk(&kicad, &folder), &folder.editor);
    editor.is_live.set(true);
    let old = (*draft.basis().schematic).clone();
    let new = draft.drawn().schematic.clone();
    let state = || {
        *kicad.states.lock().unwrap() = vec![old.clone()];
        status(&desk)
    };
    assert_eq!(
        (&state()["live"], &state()["ok"]),
        (&json!(true), &json!(true))
    );

    let answer = |draft: &mut Draft| {
        *kicad.states.lock().unwrap() = vec![new.clone(), old.clone()];
        apply(&desk, draft, &Proposal::default())
    };
    let seen = |answer: &Value| answer["note"].as_str().unwrap().contains("editor shows");
    // An editor that does not read the new files keeps the old ones.
    editor.refuses.set(Some("a dialog is open"));
    let busy = error(answer(&mut draft));
    assert_eq!(busy, "nothing was changed: a dialog is open");
    assert_eq!((&*folder.texts.borrow(), folder.state()), (&before, None));
    editor.refuses.set(None);

    let saved = answer(&mut draft).unwrap();
    assert_eq!(flags(&saved), ["ok", "confirmed", "saved"]);
    assert!(seen(&saved), "{saved:#}");
    let shown = editor.shown.take();
    let paths: Vec<&str> = shown[0].iter().map(|page| page.path.as_str()).collect();
    let pages: Vec<&str> = new.pages.iter().map(|page| page.path.as_str()).collect();
    assert_eq!(paths, pages);
    assert_eq!(shown[0][0].items, [new.sheets[0].boxes[0].id.clone()]);
    let parts = new.sheets[1].symbols.iter().map(|part| &part.id);
    assert!(parts.clone().count() > 5);
    assert!(parts.into_iter().all(|id| shown[0][1].items.contains(id)));
    // There is nothing to read when nothing changed.
    answer(&mut draft).unwrap();
    assert!(editor.shown.take().is_empty());

    editor
        .problem
        .set(Some("it has changes that are not saved"));
    let stopped = error(resolve(&desk, Decision::TakeBack));
    assert_eq!(stopped, "it has changes that are not saved");
    editor.problem.set(None);
    *kicad.states.lock().unwrap() = vec![old.clone(), new.clone()];
    let answer = resolve(&desk, Decision::TakeBack).unwrap();
    assert_eq!(flags(&answer), ["ok", "takenBack"]);
    assert_eq!(*folder.texts.borrow(), before);
    assert_eq!(editor.shown.take(), [[]], "all that is new went away");
}

#[test]
fn a_draft_that_is_hard_to_read_is_only_saved_when_that_is_accepted() {
    let mut draft = draft();
    for (part, y) in [("R1", 40), ("R2", 45)] {
        let own = json!({"kind": "place", "ref": part, "symbol": "Device:R", "at": [40, y], "force": true});
        try_step(&mut draft, own).unwrap();
    }
    step(
        &mut draft,
        json!({"kind": "no_connect", "pins": ["R1", "R2"]}),
    );
    let (kicad, folder) = (kicad(0), Folder::of(&draft));
    let desk = desk(&kicad, &folder);
    let answer = apply(&desk, &mut draft, &keep()).unwrap();
    assert_eq!(flags(&answer), Vec::<&str>::new());
    assert_eq!(answer["violations"][0]["rule"], "near");
    assert_eq!(*kicad.copies.lock().unwrap(), 0);
    let problem = answer["problem"].as_str().unwrap();
    assert!(problem.contains(r#"accept: ["near"]"#), "{problem}");
    let other = Proposal {
        accept: &[FlawKind::Overlap],
        ..keep()
    };
    let answer = apply(&desk, &mut draft, &other).unwrap();
    assert_eq!(flags(&answer), Vec::<&str>::new());
    let problem = answer["problem"].as_str().unwrap();
    assert!(problem.contains("--accept near,overlap"), "{problem}");
    let near = Proposal {
        accept: &[FlawKind::Near],
        dry_run: true,
        ..keep()
    };
    let answer = apply(&desk, &mut draft, &near).unwrap();
    assert_eq!(flags(&answer), ["ok", "confirmed"]);
    assert_eq!(answer["violations"][0]["rule"], "near", "it is still said");
    let forced = Proposal {
        force: true,
        name: Some("two resistors"),
        ..keep()
    };
    let answer = apply(&desk, &mut draft, &forced).unwrap();
    assert_eq!(flags(&answer), ["ok", "confirmed", "saved"]);
    assert_eq!(answer["name"], "two resistors");
    assert_eq!(answer["check"]["ok"], false, "it is still hard to read");
    assert_eq!(draft.summary()["verified"], true);
}

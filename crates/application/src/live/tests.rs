//! KiCad, the board file, and the record of a waiting change, all in memory.

use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard};

use anyhow::Context;
use pcbcraft_domain::geometry::{
    BoardGeometry, Locks, Pick, Point, Print, Restyle, Snag, Text, TrackAngle,
};
use pcbcraft_domain::schematic::Align;
use pcbcraft_domain::validate::{Severity, Violation, ViolationItem};
use serde_json::{json, Value};

use super::*;
use crate::geometry::{samples, Draft, MoveTo, TextOptions, ZoneOptions};
use crate::ports::{BoardEditor, DocumentKind, FoundKicad, OpenDocument, Original, Part};

const BOARD: &str = "/b/radio.kicad_pcb";

#[derive(Clone)]
struct World(Arc<Mutex<State>>);

struct State {
    running: Vec<FoundKicad>,
    locked: bool,
    open: Scene,
    /// The open board before the last step.
    before: Option<Scene>,
    file: String,
    format: Option<&'static str>,
    waiting: Option<WaitingChange>,
    steps: Vec<String>,
    /// The DRC finds an error in every line with this text.
    wrong: &'static str,
    /// What goes wrong in KiCad.
    fault: Fault,
    /// The bridge knows texts and lines.
    can_print: bool,
}

/// What is on a board. Its text has a line for each.
#[derive(Clone, Debug, PartialEq)]
struct Scene {
    /// With the place as KiCad has it.
    parts: Vec<(Part, String)>,
    /// The tracks that the board file had at the start.
    tracks: Vec<Original>,
    copper: Vec<Copper>,
    others: Vec<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    /// It does not answer when asked for the board.
    Silent,
    RefusesChange,
    /// The change is made, and then nothing answers any more.
    LostAfterChange,
    /// The user edits the board while the DRC runs.
    EditedDuringDrc,
    /// It says that it saved, and did not.
    DoesNotSave,
    MakesAnotherNet,
    /// It takes another net when the zones are filled.
    FillsOverNets,
    /// A moved part loses what is in it.
    LosesDimension,
}

impl World {
    fn new() -> Self {
        let open = Scene::start();
        let state = State {
            running: vec![kicad(BOARD)],
            locked: true,
            file: open.text(),
            open,
            before: None,
            format: None,
            waiting: None,
            steps: Vec::new(),
            wrong: "nothing",
            fault: Fault::None,
            can_print: true,
        };
        Self(Arc::new(Mutex::new(state)))
    }

    fn with(change: impl FnOnce(&mut State)) -> Self {
        let world = Self::new();
        change(&mut world.state());
        world
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap()
    }

    fn work<T>(&self, work: impl FnOnce(&mut Desk) -> T) -> T {
        let mut open = self.clone();
        work(&mut Desk {
            board: Path::new(BOARD),
            open: &mut open,
            files: self,
            waiting: self,
        })
    }

    fn apply(&self, draft: &Draft, change: impl FnOnce(&mut Proposal)) -> Result<Value> {
        let mut proposal = Proposal {
            draft,
            name: Some("GND on F.Cu"),
            on_errors: OnErrors::TakeBack,
            force: false,
            dry_run: false,
            known: None,
        };
        change(&mut proposal);
        self.work(|desk| apply(desk, &proposal))
    }

    fn resolve(&self, decision: Decision) -> Result<Value> {
        self.work(|desk| resolve(desk, decision, false))
    }

    fn status(&self) -> Value {
        status(self, self, self, Some(Path::new(BOARD)))
    }

    fn is_saved(&self) -> bool {
        let state = self.state();
        state.file == state.open.text()
    }

    /// Whether the open board and the file are as they were at the start.
    fn untouched(&self) -> bool {
        let (state, start) = (self.state(), Scene::start().text());
        state.open.text() == start && state.file == start && state.waiting.is_none()
    }

    /// Where a part is on the open board.
    fn place_of(&self, reference: &str) -> String {
        let state = self.state();
        let mut parts = state.open.parts.iter();
        let found = parts.find(|(part, _)| part.reference == reference);
        found.unwrap().1.clone()
    }
}

impl Scene {
    fn start() -> Self {
        let part = |reference: &str| Part {
            id: format!("id-{reference}"),
            reference: reference.into(),
            locked: false,
            back: false,
        };
        let track = |id: &str| Original {
            id: id.into(),
            data: "of SDA".into(),
        };
        Self {
            parts: ["R1", "R2"]
                .map(|name| (part(name), "at home".into()))
                .to_vec(),
            tracks: ["bus", "stub"].map(track).to_vec(),
            copper: Vec::new(),
            others: vec!["dimension in R2".into()],
        }
    }

    fn text(&self) -> String {
        let parts = self.parts.iter();
        let parts = parts.map(|(part, place)| format!("footprint {} {place}", part.id));
        let mut tracks = self.tracks.clone();
        tracks.sort_by(|one, other| one.id.cmp(&other.id));
        let tracks = tracks.iter();
        let tracks = tracks.map(|own| format!("track {} {}", own.id, own.data));
        let copper = self.copper.iter();
        let copper = copper.map(|one| serde_json::to_string(one).unwrap());
        let lines: Vec<String> = parts
            .chain(tracks)
            .chain(copper)
            .chain(self.others.iter().cloned())
            .collect();
        lines.join("\n")
    }

    fn edit(&mut self, edit: &Edit, fault: Fault) {
        let mut place = |id: &str, to: String| {
            let mut parts = self.parts.iter_mut();
            parts.find(|(part, _)| part.id == id).unwrap().1 = to;
        };
        match edit {
            Edit::Add { copper, .. } => {
                let mut copper = copper.clone();
                if fault == Fault::MakesAnotherNet {
                    copper.net = "SDA".into();
                }
                self.copper.push(copper);
            }
            Edit::AddZone { id, zone } => self.tracks.push(Original {
                id: id.clone(),
                data: format!("zone of {}", zone.net.as_deref().unwrap_or_default()),
            }),
            Edit::AddPrint { id, print } => self.tracks.push(Original {
                id: id.clone(),
                data: format!("print {print:?}"),
            }),
            Edit::Restyle { id, look } => {
                let own = self.tracks.iter_mut().find(|one| one.id == *id);
                own.unwrap().data = format!("look {look:?}");
            }
            Edit::Delete(id) => {
                self.copper.retain(|one| one.id != *id);
                self.tracks.retain(|one| one.id != *id);
            }
            Edit::Move(motion) => {
                let [x, y] = motion.at;
                place(&motion.id, format!("at {x} {y} {}", motion.rotation));
                if fault == Fault::LosesDimension {
                    self.others.clear();
                }
            }
            Edit::Restore(original) if original.id.starts_with("id-") => {
                place(&original.id, original.data.clone());
            }
            Edit::Restore(track) => self.tracks.push(track.clone()),
        }
    }
}

impl BoardEditor for World {
    fn running(&self) -> Vec<FoundKicad> {
        self.state().running.clone()
    }

    fn open(&self, _: &Path) -> Result<Box<dyn OpenBoard>> {
        Ok(Box::new(self.clone()))
    }
}

impl OpenBoard for World {
    fn is_in_kicad(&self) -> bool {
        !self.state().running.is_empty()
    }

    fn can_print(&mut self) -> Result<()> {
        ensure!(self.state().can_print, "the bridge is too old");
        Ok(())
    }

    fn backup(&self) -> Option<PathBuf> {
        self.state().running.is_empty().then(|| "/b/before".into())
    }

    fn cli(&mut self) -> Option<PathBuf> {
        None
    }

    fn text(&mut self) -> Result<String> {
        let state = self.state();
        state.answers()?;
        Ok(state.open.text())
    }

    fn nets(&mut self) -> Result<Vec<String>> {
        Ok(["GND", "SDA"].map(String::from).to_vec())
    }

    fn copper(&mut self) -> Result<Vec<Copper>> {
        let state = self.state();
        state.answers()?;
        Ok(state.open.copper.clone())
    }

    fn parts(&mut self) -> Result<Vec<Part>> {
        let parts = self.state().open.parts.clone();
        Ok(parts.into_iter().map(|(part, _)| part).collect())
    }

    fn originals(&mut self, ids: &[String]) -> Result<Vec<Original>> {
        let open = self.state().open.clone();
        let original = |(part, data): (Part, String)| Original { id: part.id, data };
        let mut found: Vec<Original> = open.parts.into_iter().map(original).collect();
        found.extend(open.tracks);
        found.retain(|one| ids.contains(&one.id));
        Ok(found)
    }

    fn altered(&mut self, originals: &[Original]) -> Result<Vec<String>> {
        let ids: Vec<String> = originals.iter().map(|one| one.id.clone()).collect();
        let now = self.originals(&ids)?;
        let altered = originals.iter().filter(|one| !now.contains(one));
        Ok(altered.map(|one| one.id.clone()).collect())
    }

    fn change(&mut self, name: &str, edits: &[Edit]) -> Result<()> {
        let mut state = self.state();
        ensure!(state.fault != Fault::RefusesChange, "KiCad refused");
        state.before = Some(state.open.clone());
        let fault = state.fault;
        for edit in edits {
            state.open.edit(edit, fault);
        }
        state.steps.push(name.into());
        state.answers()
    }

    fn undo(&mut self) -> Result<()> {
        let mut state = self.state();
        state.open = state.before.take().context("nothing to undo")?;
        Ok(())
    }

    fn refill_zones(&mut self) -> Result<()> {
        let mut state = self.state();
        if state.fault == Fault::FillsOverNets {
            for copper in &mut state.open.copper {
                copper.net = "SDA".into();
            }
        }
        Ok(())
    }

    fn save(&mut self) -> Result<()> {
        let mut state = self.state();
        if state.fault != Fault::DoesNotSave {
            state.file = state.open.text();
            state.format = None;
        }
        Ok(())
    }
}

impl State {
    fn answers(&self) -> Result<()> {
        ensure!(self.fault != Fault::Silent, "KiCad is busy");
        let lost = self.fault == Fault::LostAfterChange && !self.steps.is_empty();
        ensure!(!lost, "no connection to KiCad");
        Ok(())
    }
}

impl SavedBoard for World {
    fn locked(&self, _: &Path) -> bool {
        self.state().locked
    }

    fn open(&self, _: &Path) -> Result<Box<dyn OpenBoard>> {
        Ok(Box::new(self.clone()))
    }

    fn open_with(&self, _: &Path, _: &str, _: String) -> Result<Box<dyn OpenBoard>> {
        unreachable!("only an update of the whole board needs it")
    }

    fn compare(&self, _: &Path, open: &str) -> Result<SavedState> {
        let (file, format) = {
            let state = self.state();
            (state.file.clone(), state.format)
        };
        if let Some(format) = format {
            return Ok(SavedState::OlderFormat(format.into()));
        }
        let differences = self.differences(&file, open)?;
        Ok(if differences.is_empty() {
            SavedState::Same
        } else {
            SavedState::Unsaved(differences)
        })
    }

    fn differences(&self, one: &str, other: &str) -> Result<Vec<String>> {
        let missing = |from: &str, line: &&str| !from.lines().any(|other| other == *line);
        let gone = one.lines().filter(|line| missing(other, line));
        let new = other.lines().filter(|line| missing(one, line));
        Ok(gone.chain(new).map(str::to_string).collect())
    }

    fn side_effects(&self, before: &str, after: &str, edits: &[Edit]) -> Result<Vec<String>> {
        let mut found = self.differences(before, after)?;
        found.retain(|line| !edits.iter().any(|edit| line.contains(edit.id())));
        Ok(found)
    }

    fn ids_within(&self, _: &str, id: &str) -> Result<Vec<String>> {
        Ok(vec![id.into(), format!("pad of {id}")])
    }

    fn geometry(&self, _: &str) -> Result<pcbcraft_domain::geometry::BoardGeometry> {
        unreachable!("no finding is about a narrow connection")
    }

    fn drc(&self, _: &Path, text: &str, _: bool) -> Result<Vec<Violation>> {
        let mut state = self.state();
        if state.fault == Fault::EditedDuringDrc && !state.open.copper.is_empty() {
            state.open.others.push("text on F.SilkS".into());
        }
        let wrong = text.lines().filter(|line| line.contains(state.wrong));
        Ok(wrong
            .map(|line| Violation {
                check: "drc".into(),
                severity: Severity::Error,
                kind: "clearance".into(),
                description: "too close".into(),
                items: vec![ViolationItem {
                    description: "Track".into(),
                    uuid: match serde_json::from_str::<Copper>(line) {
                        Ok(copper) => Some(copper.id),
                        Err(_) => line.split(' ').nth(1).map(|id| format!("pad of {id}")),
                    },
                    x_mm: None,
                    y_mm: None,
                }],
            })
            .collect())
    }
}

impl WaitingChanges for World {
    fn load(&self, _: &Path) -> Result<Option<WaitingChange>> {
        Ok(self.state().waiting.clone())
    }

    fn store(&self, _: &Path, change: &WaitingChange) -> Result<()> {
        self.state().waiting = Some(change.clone());
        Ok(())
    }

    fn clear(&self, _: &Path) -> Result<()> {
        self.state().waiting = None;
        Ok(())
    }
}

fn kicad(board: &str) -> FoundKicad {
    FoundKicad {
        socket: "/tmp/kicad/api.sock".into(),
        version: "10.0.8".into(),
        documents: vec![OpenDocument {
            kind: DocumentKind::Board,
            path: board.into(),
        }],
        problem: None,
    }
}

/// A GND track in two pieces and a via at its end, all legal.
fn draft() -> Draft {
    let mut draft = samples::draft();
    let at = Point::new;
    let track = [at(-8.0, -4.0), at(4.0, -4.0), at(8.0, -4.0)];
    let answer = draft.add_track("GND", (&track, "F.Cu", None), TrackAngle::Free, false);
    assert_eq!(answer.unwrap()["ok"], true);
    let via = crate::geometry::Candidate::Via {
        at: at(8.0, -4.0),
        diameter: None,
        drill: None,
    };
    assert_eq!(draft.add("GND", &via, false).unwrap()["ok"], true);
    draft
}

/// R2 goes a little further and is turned.
fn moving() -> Draft {
    let mut draft = samples::draft();
    let to = MoveTo::at(Point::new(0.0, 7.0)).rotated(90.0);
    let answer = draft.move_part("R2", to, false).unwrap();
    assert_eq!(answer["ok"], true, "{answer}");
    draft
}

/// The SDA track of the board gives way to one of GND.
fn rerouting() -> Draft {
    let mut draft = samples::draft();
    draft.unroute(Pick::Net("SDA"), Locks::Keep).unwrap();
    let track = [Point::new(0.0, -2.0), Point::new(0.0, 2.0)];
    let answer = draft.add_track("GND", (&track, "F.Cu", None), TrackAngle::Free, false);
    assert_eq!(answer.unwrap()["ok"], true);
    draft
}

/// A GND track that ends `gap` away from the edge of the SDA track.
fn near_sda(gap: f64) -> Draft {
    let mut draft = samples::draft();
    let end = -(gap + 0.125 + 0.125);
    let track = [Point::new(0.0, -4.0), Point::new(0.0, end)];
    draft
        .add_track("GND", (&track, "F.Cu", None), TrackAngle::Free, true)
        .unwrap();
    draft
}

/// A new GND zone, and a keepout that is only for the draft.
fn with_zone() -> Draft {
    let mut draft = draft();
    let corners = [(-9.0, -9.0), (9.0, -9.0), (9.0, 9.0), (-9.0, 9.0)];
    let zone = ZoneOptions {
        net: "GND".into(),
        layers: vec!["B.Cu".into()],
        points: corners.map(|(x, y)| Point::new(x, y)).to_vec(),
        ..ZoneOptions::default()
    };
    assert_eq!(draft.zone(&zone).unwrap()["ok"], true);
    let corner = [(-9.0, 8.0), (-8.0, 8.0), (-8.0, 9.0)];
    let corner = corner.map(|(x, y)| Point::new(x, y));
    draft.keepout(&[], &corner).unwrap();
    draft
}

fn told(answer: &Value) -> &str {
    answer["problem"].as_str().unwrap_or("nothing")
}

#[test]
fn a_zone_goes_into_the_file_of_a_board_that_nobody_has_open() {
    let closed = |state: &mut State| {
        state.running.clear();
        state.locked = false;
    };
    let world = World::with(closed);
    let answer = world.apply(&with_zone(), |it| it.name = None).unwrap();
    assert_eq!(answer["saved"], true, "{answer}");
    assert_eq!(answer["name"], "GND: 2 tracks, 1 via, 1 zone");
    let kinds = answer["items"].as_array().unwrap().iter();
    let kinds: Vec<&str> = kinds.filter_map(|item| item["kind"].as_str()).collect();
    assert_eq!(
        kinds,
        ["track", "via", "zone"],
        "the keepout is not for the board"
    );
    assert!(world.state().file.contains("zone of GND"));

    // KiCad does not like it, so it goes again, at once or when asked.
    let wrong = |state: &mut State| {
        closed(state);
        state.wrong = "zone of GND";
    };
    let world = World::with(wrong);
    let answer = world.apply(&with_zone(), |_| {}).unwrap();
    assert_eq!(answer["takenBack"], true, "{answer}");
    assert!(world.untouched());
    let world = World::with(wrong);
    let keep = |it: &mut Proposal| it.on_errors = OnErrors::Keep;
    assert_eq!(world.apply(&with_zone(), keep).unwrap()["kept"], true);
    let edited = |world: &World, data: &str| {
        let mut state = world.state();
        let zone = state.open.tracks.last_mut().unwrap();
        zone.data = data.into();
    };
    edited(&world, "zone of VCC");
    let error = world.resolve(Decision::TakeBack).unwrap_err().to_string();
    assert!(error.contains("zone of GND"), "{error}");
    edited(&world, "zone of GND");
    assert_eq!(
        world.resolve(Decision::TakeBack).unwrap()["takenBack"],
        true
    );
    assert!(world.untouched());
}

#[test]
fn a_zone_is_refused_while_kicad_has_the_board() {
    let world = World::new();
    let error = world.apply(&with_zone(), |_| {}).unwrap_err().to_string();
    assert!(
        error.contains("change 3") && error.contains("Close the board"),
        "{error}"
    );
    assert!(world.untouched());
    let mut only = samples::draft();
    let corners = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0)].map(|(x, y)| Point::new(x, y));
    only.keepout(&["F.Cu".into()], &corners).unwrap();
    let error = world.apply(&only, |_| {}).unwrap_err().to_string();
    assert!(error.contains("only temporary keepouts"), "{error}");
}

#[test]
fn a_text_goes_onto_a_board_that_is_open_when_the_bridge_knows_texts() {
    let with_text = || {
        let mut draft = draft();
        let at = Point::new(0.0, -8.0);
        let text = draft.print_text("USB", at, &TextOptions::default());
        assert_eq!(text.unwrap()["ok"], true);
        draft
    };
    let world = World::new();
    let answer = world.apply(&with_text(), |it| it.name = None).unwrap();
    assert_eq!(answer["saved"], true, "{answer}");
    assert_eq!(answer["name"], "GND: 2 tracks, 1 via, 1 print change");
    assert!(world.state().file.contains("USB"));

    // It goes with everything else that KiCad's DRC does not like.
    let world = World::with(|state| state.wrong = "print");
    let answer = world.apply(&with_text(), |_| {}).unwrap();
    assert_eq!(answer["takenBack"], true, "{answer}");
    assert!(world.untouched());

    let world = World::with(|state| state.can_print = false);
    let error = world.apply(&with_text(), |_| {}).unwrap_err();
    let told = format!("{error:#}");
    assert!(
        told.contains("change 3") && told.contains("too old"),
        "{told}"
    );
    assert!(world.untouched());
}

/// KiCad gets the whole part again when one of its texts changes.
#[test]
fn a_text_of_a_part_that_kicad_would_damage_changes_only_in_the_file() {
    let draft = |snags: Vec<Snag>| {
        let plain = samples::draft();
        let mut board = BoardGeometry::clone(plain.board());
        board.footprints[0].snags = snags;
        board.prints.push(Print {
            id: Some("id-R1".into()),
            layer: "F.Fab".into(),
            part: Some("R1".into()),
            locked: false,
            shapes: 0..0,
            text: Some(Text {
                words: "10k".into(),
                field: Some("Value".into()),
                at: Point::new(0.0, 0.0),
                rotation: 0.0,
                height: 1.0,
                width: 1.0,
                stroke: None,
                across: Align::Centre,
                down: Align::Centre,
                is_mirrored: false,
                is_italic: false,
                has_other_font: false,
                stays_upright: true,
                is_hidden: true,
            }),
        });
        let mut draft = Draft::new(Arc::new(board), Arc::clone(plain.rules()));
        let look = Restyle {
            height: Some(0.8),
            ..Restyle::default()
        };
        draft.restyle("R1.Value", look).unwrap();
        draft
    };
    let error = World::new().apply(&draft(vec![Snag::Group]), |_| {});
    let told = format!("{:#}", error.unwrap_err());
    assert!(
        told.contains("a text of R1") && told.contains(Snag::Group.as_str()),
        "{told}"
    );
    let dry = |it: &mut Proposal| it.dry_run = true;
    let closed = World::with(|state| {
        state.running.clear();
        state.locked = false;
    });
    // A text box is in the way only when the part is slanted.
    for (world, snag) in [(closed, Snag::Group), (World::new(), Snag::TextBox)] {
        let answer = world.apply(&draft(vec![snag]), dry).unwrap();
        assert_eq!(answer["items"][0]["of"], "R1", "{answer}");
    }
}

#[test]
fn a_draft_becomes_one_undo_step_and_is_saved() {
    let world = World::new();
    let answer = world.apply(&draft(), |_| {}).unwrap();
    for key in ["ok", "applied", "confirmed", "saved"] {
        assert_eq!(answer[key], true, "{key}: {answer}");
    }
    assert_eq!(
        (&answer["kept"], &answer["takenBack"]),
        (&false.into(), &false.into())
    );
    assert_eq!(answer["drc"]["errors"], 0);
    let items = answer["items"].as_array().unwrap();
    assert_eq!(items.len(), 2, "{answer}");
    assert_eq!(
        items[0]["ids"].as_array().unwrap().len(),
        2,
        "one id for each piece"
    );
    assert_eq!(
        (&items[1]["change"], &items[1]["kind"]),
        (&2.into(), &"via".into())
    );

    let state = world.state();
    assert_eq!(state.steps, ["GND on F.Cu"]);
    assert_eq!(state.file, state.open.text());
    assert_eq!(state.waiting, None);
    let Form::Track { width, ends, .. } = &state.open.copper[0].form else {
        panic!("the track comes first");
    };
    assert_eq!((*width, ends[0]), (250_000, [-8_000_000, -4_000_000]));
}

#[test]
fn a_change_that_makes_the_drc_worse_is_taken_back_or_kept() {
    let world = World::with(|state| state.wrong = "GND");
    let answer = world.apply(&draft(), |_| {}).unwrap();
    assert_eq!(
        (&answer["ok"], &answer["takenBack"]),
        (&false.into(), &true.into())
    );
    assert_eq!(
        answer["drc"]["appeared"][0]["items"][0]["change"], 1,
        "{answer}"
    );
    assert!(told(&answer).contains("DRC is worse"), "{answer}");
    assert!(world.untouched());

    let kept = |world: &World| {
        let answer = world.apply(&draft(), |it| it.on_errors = OnErrors::Keep);
        let answer = answer.unwrap();
        assert_eq!(
            (&answer["ok"], &answer["kept"]),
            (&false.into(), &true.into())
        );
        assert_eq!(answer["saved"], false);
    };
    kept(&world);
    assert_eq!(world.state().file, Scene::start().text());
    // Nothing else goes in before this one is ended.
    let next = world.apply(&draft(), |_| {}).unwrap_err().to_string();
    assert!(
        next.contains("'GND on F.Cu'") && next.contains("kicad_resolve"),
        "{next}"
    );
    assert_eq!(told(&world.status()), next);
    let answer = world.resolve(Decision::TakeBack).unwrap();
    assert_eq!(
        (&answer["ok"], &answer["takenBack"]),
        (&true.into(), &true.into())
    );
    assert!(world.untouched());

    kept(&world);
    let answer = world.resolve(Decision::Save).unwrap();
    assert_eq!(
        (&answer["ok"], &answer["saved"]),
        (&true.into(), &true.into())
    );
    assert!(world.is_saved());
    let none = world.resolve(Decision::Save).unwrap_err().to_string();
    assert!(none.contains("no change of apply waits"), "{none}");
}

#[test]
fn rules_pcbcraft_knows_stop_a_draft_before_kicad() {
    let world = World::new();
    let close = near_sda(0.1);
    let answer = world.apply(&close, |_| {}).unwrap();
    assert_eq!(
        (&answer["ok"], &answer["applied"]),
        (&false.into(), &false.into())
    );
    assert_eq!(answer["violations"][0]["rule"], "clearance", "{answer}");
    assert_eq!(answer["violations"][0]["change"], 1);
    assert!(world.untouched() && world.state().steps.is_empty());

    // Custom rules can allow it, so KiCad's DRC decides when it is forced.
    let answer = world.apply(&close, |it| it.force = true).unwrap();
    assert_eq!(answer["saved"], true, "{answer}");
    // Joined nets are different: the DRC can be silent about them.
    let answer = World::new().apply(&near_sda(-0.1), |it| it.force = true);
    let answer = answer.unwrap();
    assert_eq!(answer["takenBack"], true, "{answer}");
    assert!(told(&answer).contains("different nets"), "{answer}");
}

#[test]
fn a_dry_run_changes_nothing() {
    let world = World::new();
    let answer = world.apply(&draft(), |it| it.dry_run = true).unwrap();
    assert_eq!(
        (&answer["ok"], &answer["applied"]),
        (&true.into(), &false.into())
    );
    assert!(world.untouched() && world.state().steps.is_empty());
}

#[test]
fn what_would_go_wrong_without_a_word_is_refused() {
    let world = World::with(|state| state.open.others.push("text on F.SilkS".into()));
    let refused = |world: &World, draft: &Draft| {
        let steps = world.state().steps.len();
        let err = world.apply(draft, |_| {}).unwrap_err();
        assert_eq!(world.state().steps.len(), steps, "nothing was changed");
        format!("{err:#}")
    };
    let unsaved = refused(&world, &draft());
    assert!(unsaved.contains("text on F.SilkS"), "{unsaved}");

    let world = World::new();
    world.apply(&draft(), |_| {}).unwrap();
    let twice = refused(&world, &draft());
    assert!(
        twice.contains("the track of GND on F.Cu from -8,-4 to 4,-4 (change 1)"),
        "{twice}"
    );
    assert!(
        twice.contains("the via of GND at 8,-4 (change 2)"),
        "{twice}"
    );

    let mut unknown = samples::draft();
    let track = [Point::new(-8.0, -4.0), Point::new(8.0, -4.0)];
    let vcc = unknown.add_track("VCC", (&track, "F.Cu", None), TrackAngle::Free, false);
    assert_eq!(vcc.unwrap()["ok"], true);
    let unknown = refused(&World::new(), &unknown);
    assert!(unknown.contains("other nets"), "{unknown}");
    assert!(refused(&World::new(), &samples::draft()).contains("no changes"));
}

#[test]
fn a_change_that_fails_leaves_nothing_or_a_record() {
    let failing = |fault: Fault| {
        let world = World::with(|state| state.fault = fault);
        let err = world.apply(&draft(), |_| {}).unwrap_err();
        (world, format!("{err:#}"))
    };
    let (world, told) = failing(Fault::RefusesChange);
    assert!(
        told.contains("nothing was changed: KiCad refused"),
        "{told}"
    );
    assert!(world.untouched());
    let (world, told) = failing(Fault::MakesAnotherNet);
    assert!(told.contains("It was undone"), "{told}");
    assert!(world.untouched());

    let (world, told) = failing(Fault::LostAfterChange);
    assert!(told.contains("not known"), "{told}");
    assert_eq!(world.state().open.copper.len(), 3);
    world.state().fault = Fault::None;
    let unchecked = world.resolve(Decision::Save).unwrap_err().to_string();
    assert!(unchecked.contains("never asked"), "{unchecked}");
    world.resolve(Decision::TakeBack).unwrap();
    assert!(world.untouched());
}

#[test]
fn copper_that_changes_its_net_later_is_taken_back() {
    let world = World::with(|state| state.fault = Fault::FillsOverNets);
    let answer = world.apply(&draft(), |_| {}).unwrap();
    assert!(told(&answer).contains("another net"), "{answer}");
    let changed = answer["drc"]["netChanged"].as_array().unwrap();
    assert_eq!(changed.len(), 3, "{answer}");
    assert_eq!(answer["takenBack"], true, "{answer}");
    assert!(world.untouched());
}

#[test]
fn edits_are_saved_when_the_user_agreed() {
    let save = |world: &World| world.work(|desk| resolve(desk, Decision::Save, true));
    let edited = |world: &World| world.state().open.others.push("text on F.SilkS".into());

    // Nothing waits: the edits of a person alone.
    let world = World::new();
    edited(&world);
    let told = world.apply(&draft(), |_| {}).unwrap_err().to_string();
    assert!(
        told.contains("text on F.SilkS") && told.contains("edits: true"),
        "{told}"
    );
    let refused = world.resolve(Decision::Save).unwrap_err().to_string();
    assert!(refused.contains("edits: true"), "{refused}");
    let answer = save(&world).unwrap();
    assert_eq!(answer["saved"], true, "{answer}");
    let named = answer["edits"].as_array().unwrap();
    assert!(named.iter().any(|one| one == "text on F.SilkS"), "{answer}");
    assert!(world.is_saved());
    assert_eq!(world.apply(&draft(), |_| {}).unwrap()["ok"], true);

    // A change that waits goes with them, and is not one of them.
    let world = World::with(|state| state.fault = Fault::EditedDuringDrc);
    let answer = world.apply(&draft(), |it| it.known = Some(&[])).unwrap();
    assert_eq!(answer["kept"], true);
    let answer = save(&world).unwrap();
    assert_eq!(answer["name"], "GND on F.Cu", "{answer}");
    assert_eq!(answer["edits"], json!(["text on F.SilkS"]));
    assert_eq!(answer["note"], Value::Null);
    assert!(world.is_saved() && world.state().waiting.is_none());

    let undo = world.work(|desk| resolve(desk, Decision::TakeBack, true));
    assert!(undo.unwrap_err().to_string().contains("goes with save"));
}

#[test]
fn edits_that_cannot_be_told_are_not_said_to_be_none() {
    let save = |world: &World| world.work(|desk| resolve(desk, Decision::Save, true));
    let edited = |world: &World| world.state().open.others.push("text on F.SilkS".into());

    // KiCad converts the file when it opens it, and saves it in its own format.
    let world = World::with(|state| state.format = Some("20240108"));
    edited(&world);
    let answer = save(&world).unwrap();
    assert_eq!(
        (&answer["ok"], &answer["saved"]),
        (&json!(true), &json!(true))
    );
    assert_eq!(answer["edits"], Value::Null, "{answer}");
    let note = answer["note"].as_str().unwrap();
    assert!(note.contains("20240108"), "{note}");

    // The connection broke before the change was looked at.
    let world = World::with(|state| state.fault = Fault::LostAfterChange);
    world.apply(&draft(), |_| {}).unwrap_err();
    world.state().fault = Fault::None;
    edited(&world);
    let answer = save(&world).unwrap();
    assert_eq!(answer["edits"].as_array().unwrap().len(), 4, "{answer}");
    let note = answer["note"].as_str().unwrap();
    assert!(note.contains("GND on F.Cu"), "{note}");
}

/// KiCad with the track of SDA that the board of the draft has too.
fn with_bus() -> World {
    World::with(|state| {
        let ends = [Point::new(-5.0, 0.0), Point::new(5.0, 0.0)];
        state.open.copper.push(Copper {
            id: "bus".into(),
            net: "SDA".into(),
            form: Form::track("F.Cu", 0.25, ends),
        });
        state.file = state.open.text();
    })
}

fn draw(draft: &mut Draft, points: &[(f64, f64)]) {
    let points: Vec<Point> = points.iter().map(|&(x, y)| Point::new(x, y)).collect();
    let added = draft.add_track("SDA", (&points, "F.Cu", None), TrackAngle::Free, true);
    assert_eq!(added.unwrap()["added"], true);
}

/// A new way often begins or ends like the old one.
#[test]
fn a_removed_track_can_be_drawn_again() {
    let world = with_bus();
    let mut draft = samples::draft();
    draft.unroute(Pick::Net("SDA"), Locks::Keep).unwrap();
    draw(&mut draft, &[(5.0, 0.0), (-5.0, 0.0)]);
    let answer = world.apply(&draft, |_| {}).unwrap();
    assert_eq!(answer["saved"], true, "{answer}");
}

#[test]
fn a_track_that_was_there_stays_when_the_change_is_taken_back() {
    let world = with_bus();
    let start = world.state().open.clone();
    // The DRC finds an error in what is new.
    world.state().wrong = "-1000000";
    let mut draft = samples::draft();
    draw(&mut draft, &[(5.0, 0.0), (-5.0, 0.0), (-5.0, -1.0)]);
    let answer = world
        .apply(&draft, |own| own.on_errors = OnErrors::Keep)
        .unwrap();
    assert_eq!(answer["kept"], true, "{answer}");
    let there = &answer["alreadyThere"];
    assert_eq!(there.as_array().unwrap().len(), 1, "{there}");
    assert_eq!(there[0]["points"], json!([[5.0, 0.0], [-5.0, 0.0]]));
    assert_eq!(answer["items"][0]["ids"].as_array().unwrap().len(), 1);
    let waiting = world.state().waiting.clone().unwrap();
    assert_eq!(waiting.copper.len(), 1, "only the new one is in the record");
    assert_eq!(world.state().open.copper.len(), 2);

    world.resolve(Decision::TakeBack).unwrap();
    assert_eq!(world.state().open, start);
    // With nothing new there is nothing to do.
    let mut same = samples::draft();
    draw(&mut same, &[(5.0, 0.0), (-5.0, 0.0)]);
    let refused = world.apply(&same, |_| {}).unwrap_err().to_string();
    assert!(
        refused.contains("everything that the draft adds"),
        "{refused}"
    );
}

/// The copper goes to the board, and the rules it was planned with do not.
#[test]
fn a_draft_with_rules_of_its_own_has_to_keep_those_of_the_project_too() {
    let planned = |rules: Value, diameter: f64| {
        let changes = [
            rules,
            json!({"kind": "via", "net": "GND", "at": [8, -4], "diameter": diameter, "drill": 0.2}),
        ];
        let board = Arc::clone(samples::draft().board());
        draft_of(board, Arc::new(samples::rules()), &changes).unwrap()
    };
    let strict = planned(json!({"kind": "rules", "min_hole_clearance": 0.4}), 0.6);
    let world = World::new();
    let answer = world.apply(&strict, |_| {}).unwrap();
    assert_eq!(answer["saved"], true, "{answer}");
    let text = answer["rules"].as_str().unwrap();
    assert!(
        text.contains("min_hole_clearance 0.4 mm, 0.25 mm in the project"),
        "{text}"
    );

    let loose = planned(json!({"kind": "rules", "min_via_diameter": 0.3}), 0.4);
    assert_eq!(loose.summary(None).unwrap()["ok"], true);
    let world = World::new();
    let answer = world.apply(&loose, |_| {}).unwrap();
    assert_eq!(
        (&answer["ok"], &answer["applied"]),
        (&json!(false), &json!(false)),
        "{answer}"
    );
    assert_eq!(answer["violations"][0]["rule"], "via-diameter", "{answer}");

    let only_rules = [json!({"kind": "rules", "min_hole_clearance": 0.4})];
    let board = Arc::clone(samples::draft().board());
    let draft = draft_of(board, Arc::new(samples::rules()), &only_rules).unwrap();
    let err = World::new().apply(&draft, |_| {}).unwrap_err().to_string();
    assert!(
        err.contains("no changes to apply. The rules of the project stay as they are"),
        "{err}"
    );
    let empty = World::new().apply(&samples::draft(), |_| {}).unwrap_err();
    assert_eq!(empty.to_string(), "the draft has no changes to apply");
}

/// Consent to the lock of the file is on the draft. One that is only in KiCad
/// is a surprise.
#[test]
fn a_locked_part_moves_when_the_draft_says_so() {
    let lock = |world: &World| world.state().open.parts[1].0.locked = true;
    let world = World::new();
    lock(&world);
    let refused = world.apply(&moving(), |_| {}).unwrap_err();
    assert!(
        format!("{refused:#}").contains("R2 is locked"),
        "{refused:#}"
    );

    let mut board = (**samples::draft().board()).clone();
    board.footprints[1].locked = true;
    let changes = [json!({"kind": "move", "ref": "R2", "at": [0, 7], "locked": true})];
    let draft = draft_of(Arc::new(board), Arc::new(samples::rules()), &changes).unwrap();
    let answer = world.apply(&draft, |_| {}).unwrap();
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["items"][0]["locked"], true, "{answer}");
}

#[test]
fn edits_of_the_user_are_never_saved_for_them() {
    let world = World::with(|state| state.fault = Fault::EditedDuringDrc);
    let answer = world.apply(&draft(), |it| it.known = Some(&[])).unwrap();
    assert_eq!(
        (&answer["confirmed"], &answer["kept"]),
        (&true.into(), &true.into())
    );
    assert!(told(&answer).contains("text on F.SilkS"), "{answer}");
    assert_eq!(world.state().file, Scene::start().text());
    let err = world.resolve(Decision::Save).unwrap_err().to_string();
    assert!(err.contains("text on F.SilkS"), "{err}");
    // Taking back leaves them alone.
    world.resolve(Decision::TakeBack).unwrap();
    assert_eq!(world.state().open.others.len(), 2);
    assert!(world.state().open.copper.is_empty());

    let world = World::with(|state| state.fault = Fault::DoesNotSave);
    let answer = world.apply(&draft(), |_| {}).unwrap();
    assert_eq!(
        (&answer["ok"], &answer["kept"]),
        (&false.into(), &true.into())
    );
    assert!(told(&answer).contains("did not save"), "{answer}");
}

#[test]
fn a_change_ended_in_kicad_needs_no_decision() {
    let kept = || {
        let world = World::with(|state| state.wrong = "GND");
        world
            .apply(&draft(), |it| it.on_errors = OnErrors::Keep)
            .unwrap();
        world
    };
    // The user saved the board.
    let world = kept();
    world.clone().save().unwrap();
    let answer = world.resolve(Decision::TakeBack).unwrap();
    assert_eq!(
        (&answer["ok"], &answer["saved"]),
        (&false.into(), &true.into())
    );
    // KiCad was closed without saving.
    let world = kept();
    world.state().open.copper.clear();
    let answer = world.resolve(Decision::TakeBack).unwrap();
    assert_eq!(
        (&answer["ok"], &answer["takenBack"]),
        (&true.into(), &true.into())
    );
    assert!(world.untouched());
    // The user moved a part of it.
    let world = kept();
    world.state().open.copper.remove(0);
    let edited = world.resolve(Decision::TakeBack).unwrap_err().to_string();
    assert!(edited.contains("track of GND on F.Cu"), "{edited}");
}

#[test]
fn a_part_moves_and_comes_back_as_it_was() {
    let world = World::new();
    let answer = world.apply(&moving(), |it| it.name = None).unwrap();
    assert_eq!(answer["saved"], true, "{answer}");
    assert_eq!(answer["name"], "R2 moved");
    let item = &answer["items"][0];
    assert_eq!(
        (&item["kind"], &item["ref"]),
        (&"move".into(), &"R2".into())
    );
    assert_eq!(world.place_of("R2"), "at 0 7000000 90");
    assert!(world.is_saved());

    // The DRC finds something at a pad of the part.
    let worse = World::with(|state| state.wrong = "7000000");
    let answer = worse.apply(&moving(), |_| {}).unwrap();
    assert_eq!(answer["takenBack"], true, "{answer}");
    let blamed = &answer["drc"]["appeared"][0]["items"][0];
    assert_eq!(blamed["change"], 1, "{answer}");
    assert!(worse.untouched());

    let keep = |world: &World| {
        let answer = world.apply(&moving(), |it| it.on_errors = OnErrors::Keep);
        assert_eq!(answer.unwrap()["kept"], true);
    };
    keep(&worse);
    worse.resolve(Decision::TakeBack).unwrap();
    assert!(worse.untouched());
    // Somebody moved it further, which taking back would lose.
    keep(&worse);
    worse.state().open.parts[1].1 = "at the edge".into();
    let edited = worse.resolve(Decision::TakeBack).unwrap_err().to_string();
    assert!(edited.contains("part R2"), "{edited}");
    assert_eq!(worse.place_of("R2"), "at the edge");
}

#[test]
fn a_part_that_cannot_move_cleanly_stays() {
    let refused = |world: &World| {
        let err = world.apply(&moving(), |_| {}).unwrap_err();
        format!("{err:#}")
    };
    let locked = World::with(|state| state.open.parts[1].0.locked = true);
    let told = refused(&locked);
    assert!(told.contains("change 1: R2 is locked"), "{told}");
    let twins = World::with(|state| state.open.parts[0].0.reference = "R2".into());
    let told = refused(&twins);
    assert!(told.contains("exactly one part R2"), "{told}");
    assert!(locked.state().steps.is_empty() && twins.state().steps.is_empty());

    let mut board = (**samples::draft().board()).clone();
    board.footprints[1].snags = vec![Snag::Group];
    let mut draft = Draft::new(Arc::new(board), Arc::new(samples::rules()));
    let to = MoveTo::at(Point::new(0.0, 7.0));
    draft.move_part("R2", to, false).unwrap();
    let known = World::new();
    let err = known.apply(&draft, |it| it.dry_run = true).unwrap_err();
    let told = format!("{err:#}");
    assert!(told.contains("change 1: R2 cannot be moved"), "{told}");
    assert!(told.contains("it has a group"), "{told}");
    assert!(known.state().steps.is_empty(), "KiCad was not touched");

    let lossy = World::with(|state| state.fault = Fault::LosesDimension);
    let told = refused(&lossy);
    assert!(told.contains("dimension in R2"), "{told}");
    assert!(lossy.untouched(), "KiCad's own undo brings it back");

    let lost = World::with(|state| state.fault = Fault::LostAfterChange);
    assert!(refused(&lost).contains("not known"));
    lost.state().fault = Fault::None;
    lost.resolve(Decision::TakeBack).unwrap();
    assert!(lost.untouched());
}

#[test]
fn removed_tracks_go_in_the_same_step_and_come_back() {
    let world = World::new();
    let answer = world.apply(&rerouting(), |it| it.name = None).unwrap();
    assert_eq!(answer["saved"], true, "{answer}");
    assert_eq!(answer["name"], "GND, SDA: 1 track, 2 removed");
    let item = &answer["items"][0];
    assert_eq!(
        (&item["kind"], &item["removed"]),
        (&"unroute".into(), &2.into())
    );
    assert_eq!(world.state().steps.len(), 1);
    assert!(world.state().open.tracks.is_empty() && world.is_saved());

    let worse = World::with(|state| state.wrong = "GND");
    let answer = worse.apply(&rerouting(), |_| {}).unwrap();
    assert_eq!(answer["takenBack"], true, "{answer}");
    assert!(worse.untouched());

    let keep = |world: &World| {
        let answer = world.apply(&rerouting(), |it| it.on_errors = OnErrors::Keep);
        assert_eq!(answer.unwrap()["kept"], true);
    };
    keep(&worse);
    worse.resolve(Decision::TakeBack).unwrap();
    assert!(worse.untouched());
    // Somebody put one of them back.
    keep(&worse);
    worse.state().open.tracks = Scene::start().tracks[..1].to_vec();
    let edited = worse.resolve(Decision::TakeBack).unwrap_err().to_string();
    assert!(edited.contains("1 of what was removed"), "{edited}");

    // KiCad has another board than the file that the draft is about.
    let other = World::with(|state| {
        state.open.tracks.pop();
        state.file = state.open.text();
    });
    let told = format!("{:#}", other.apply(&rerouting(), |_| {}).unwrap_err());
    assert!(told.contains("only 1 of the 2"), "{told}");
}

#[test]
fn a_saved_board_that_is_open_is_ready() {
    let answer = World::new().status();
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["unsaved"], false);
    assert_eq!(answer["problem"], Value::Null);
    assert_eq!(answer["running"][0]["boards"][0], BOARD);
}

#[test]
fn a_board_that_nobody_has_open_is_changed_in_its_file() {
    let closed = || {
        World::with(|state| {
            state.running.clear();
            state.locked = false;
        })
    };
    let world = closed();
    let answer = world.status();
    assert_eq!(
        [&answer["ok"], &answer["open"], &answer["savesTo"]],
        [&json!(true), &json!(false), &json!("file")]
    );
    let answer = world.apply(&draft(), |_| {}).unwrap();
    assert_eq!(answer["saved"], true, "{answer}");
    assert_eq!(
        [&answer["savesTo"], &answer["backup"]],
        [&json!("file"), &json!("/b/before")]
    );
    // A text keeps the group that KiCad's API loses.
    let mut board = (**samples::draft().board()).clone();
    board.footprints[1].snags = vec![Snag::Group];
    let mut grouped = Draft::new(Arc::new(board), Arc::new(samples::rules()));
    let to = MoveTo::at(Point::new(0.0, 7.0));
    grouped.move_part("R2", to, false).unwrap();
    let answer = closed().apply(&grouped, |_| {}).unwrap();
    assert_eq!(answer["saved"], true, "{answer}");

    // Another KiCad that runs without this board, or does not answer, is not
    // in the way as long as there is no lock.
    let silent = FoundKicad {
        problem: Some("busy".into()),
        ..kicad("/b/tv.kicad_pcb")
    };
    for running in [kicad("/b/tv.kicad_pcb"), silent] {
        let world = World::with(|state| {
            state.running = vec![running];
            state.locked = false;
        });
        assert_eq!(world.status()["savesTo"], "file");
        world.state().locked = true;
        assert_eq!(world.status()["savesTo"], Value::Null);
    }
}

#[test]
fn a_project_without_a_board_is_not_a_problem() {
    let world = World::new();
    let answer = status(&world, &world, &world, None);
    assert_eq!([&answer["ok"], &answer["problem"]], [&Value::Null; 2]);
    assert_eq!(answer["running"][0]["version"], "10.0.8");
}

#[test]
fn every_obstacle_says_what_to_do() {
    let silent = || FoundKicad {
        problem: Some("KiCad does not answer".into()),
        documents: Vec::new(),
        ..kicad("")
    };
    type Obstacle = fn(&mut State);
    let cases: [(Obstacle, bool, &str); 5] = [
        (|it| it.file.clear(), true, "save the board in KiCad"),
        (|it| it.format = Some("20240108"), true, "20240108"),
        (|it| it.fault = Fault::Silent, true, "busy"),
        (|it| it.running.clear(), false, "no API answers"),
        (|it| it.running.clear(), false, "Enable KiCad API"),
    ];
    let mut worlds: Vec<(World, bool, &str)> = cases
        .into_iter()
        .map(|(change, open, told)| (World::with(change), open, told))
        .collect();
    let unclear = World::with(|state| state.running = vec![silent()]);
    worlds.push((unclear, false, "does not say what it has"));
    for (world, is_open, expected) in worlds {
        let answer = world.status();
        assert_eq!(answer["ok"], false, "{answer}");
        assert_eq!(answer["open"], is_open, "{answer}");
        assert!(told(&answer).contains(expected), "{expected}: {answer}");
        if !is_open {
            let err = open(&world, &world, Path::new(BOARD)).err().unwrap();
            assert_eq!(err.to_string(), told(&answer));
        }
    }
}

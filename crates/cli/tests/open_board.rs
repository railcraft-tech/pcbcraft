//! pcbcraft against a KiCad that runs. Each test starts one of its own, on a
//! screen that nobody sees, see `own_kicad`: `make test-kicad-window`.
//!
//! `PCBCRAFT_TEST_BOARD` names another board than the one of the fixtures. Its
//! folder is copied. With `PCBCRAFT_OPEN_BOARD` the tests use a KiCad that has
//! this board open already, one test after another:
//!
//! ```sh
//! PCBCRAFT_OPEN_BOARD=/tmp/copy.kicad_pcb \
//!     cargo test -p pcbcraft --test open_board -- --ignored --nocapture
//! ```
//!
//! Every part of the board moves in KiCad and comes back, and so do its tracks.
//! The test of `apply` saves the board, so it always takes the one of the
//! fixtures, and is left out with `PCBCRAFT_OPEN_BOARD`. Let that be a copy all
//! the same.
//!
//! KiCad 11.0.0-rc1 fails here when the board has a text that is turned
//! against its part, because it forgets that angle. KiCad has repaired it since.

mod own_kicad;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Instant;

use pcbcraft_application::geometry::{Draft, MoveTo};
use pcbcraft_application::ports::{BoardEditor, DraftChecker, Edit, Motion, OpenBoard, SavedBoard};
use pcbcraft_domain::geometry::{
    outline_window, BoardGeometry, Change, ClearanceRules, NewPrint, Point, PrintChange, Restyle,
    Shape, Source, Text,
};
use pcbcraft_domain::schematic::Align;
use pcbcraft_kicad::geometry::parse_board;
use pcbcraft_kicad::KiCad;
use pcbcraft_kicad_client::KicadApi;
use serde_json::Value;

use own_kicad::{Editor, OwnKicad};

const NOTHING: [String; 0] = [];

const FIXTURE: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/tests/fixtures/crosscheck/board.kicad_pcb"
);

/// For a KiCad that somebody has started: there is one, and the tests run at
/// the same time.
static KICAD: Mutex<()> = Mutex::new(());

/// The KiCad of one test.
struct Window {
    file: PathBuf,
    api: KicadApi,
    _own: Option<OwnKicad>,
    _alone: Option<MutexGuard<'static, ()>>,
}

impl Window {
    fn new() -> Self {
        if let Some(open) = std::env::var_os("PCBCRAFT_OPEN_BOARD") {
            return Self {
                file: PathBuf::from(open).canonicalize().unwrap(),
                api: KicadApi::from_env(),
                _own: None,
                _alone: Some(KICAD.lock().unwrap_or_else(PoisonError::into_inner)),
            };
        }
        let file = std::env::var_os("PCBCRAFT_TEST_BOARD").unwrap_or(FIXTURE.into());
        let own = OwnKicad::open(Editor::Board, Path::new(&file));
        Self {
            file: own.file.clone(),
            api: own.api(),
            _own: Some(own),
            _alone: None,
        }
    }

    fn board(&self) -> Box<dyn OpenBoard> {
        self.api.open(&self.file).unwrap()
    }
}

/// Every part with a name of its own, by the same way and angle, as KiCad is
/// asked for it.
fn moves(
    open: &mut dyn OpenBoard,
    base: &BoardGeometry,
    turn: f64,
    flip: bool,
) -> Vec<(String, Motion)> {
    let mut moves = Vec::new();
    for part in open.parts().unwrap() {
        if part.locked {
            println!("skipped {:?}: it is locked", part.reference);
            continue;
        }
        let mut named = base
            .footprints
            .iter()
            .filter(|one| one.reference == part.reference);
        let (Some(home), None) = (named.next(), named.next()) else {
            println!("skipped {:?}: the name is used twice", part.reference);
            continue;
        };
        let nm = |mm: f64| (mm * 1e6).round() as i64;
        let motion = Motion {
            id: part.id,
            // Off the board: KiCad gives a track the net of a pad that lands
            // on it.
            at: [nm(home.at.x + 600.25), nm(home.at.y - 1.123456)],
            rotation: home.rotation + turn,
            flip,
        };
        moves.push((part.reference, motion));
    }
    // What the API cannot move spoils the whole change, and is named.
    while let Err(err) = open.change("Try to move every part", &edits(&moves)) {
        let told = format!("{err:#}");
        let count = moves.len();
        moves.retain(|(name, _)| !told.starts_with(&format!("{name} cannot be moved")));
        assert!(moves.len() < count, "{told}");
        println!("skipped: {told}");
    }
    open.undo().unwrap();
    moves
}

fn edits(moves: &[(String, Motion)]) -> Vec<Edit> {
    let motions = moves.iter().map(|(_, motion)| motion.clone());
    motions.map(Edit::Move).collect()
}

/// A draft with the same moves.
fn drafted(base: &Arc<BoardGeometry>, moves: &[(String, Motion)]) -> Draft {
    let mut draft = Draft::new(Arc::clone(base), Arc::new(ClearanceRules::default()));
    for (reference, motion) in moves {
        let [x, y] = motion.at.map(|nm| nm as f64 / 1e6);
        let mut parts = base.footprints.iter();
        let home = parts.find(|part| part.reference == *reference).unwrap();
        let to = MoveTo {
            at: Some(Point::new(x, y)),
            rotation: Some(motion.rotation),
            back: Some(home.back != motion.flip),
            ..MoveTo::default()
        };
        draft.move_part(reference, to, true).unwrap();
    }
    draft
}

/// The shapes of each pad and each part. KiCad can fill the zones again on
/// its own, so these are left out.
fn by_part(board: &BoardGeometry) -> HashMap<String, Vec<&Shape>> {
    let mut found: HashMap<String, Vec<&Shape>> = HashMap::new();
    for shape in &board.shapes {
        let Some(part) = &shape.reference else {
            continue;
        };
        let what = (shape.source, &shape.pad);
        let name = format!("{part} {what:?} on {}", shape.layer);
        found.entry(name).or_default().push(shape);
    }
    found
}

/// To a tenth of a micrometre: KiCad finds the middle of a turned arc anew, and
/// on a short one the rounding shows.
fn same_window(one: &Shape, other: &Shape) -> bool {
    let (a, b) = (
        outline_window(&one.occupied),
        outline_window(&other.occupied),
    );
    [
        a.x_min - b.x_min,
        a.x_max - b.x_max,
        a.y_min - b.y_min,
        a.y_max - b.y_max,
    ]
    .iter()
    .all(|gap| gap.abs() < 1e-4)
}

#[test]
#[ignore = "needs KiCad and Xvfb: make test-kicad-window"]
fn every_part_goes_where_a_draft_puts_it_and_comes_back() {
    let window = Window::new();
    let files = KiCad::from_env();
    let mut open = window.board();
    let before = open.text().unwrap();
    let base = Arc::new(parse_board(&before).unwrap());
    let ways = [
        (0.0, false),
        (90.0, false),
        (180.0, false),
        (45.0, false),
        (0.0, true),
        (90.0, true),
        (45.0, true),
    ];
    for (turn, flip) in ways {
        let started = Instant::now();
        let moves = moves(&mut *open, &base, turn, flip);
        // Read again: undoing a flip gives the fields of the parts new ids.
        let before = open.text().unwrap();
        let (draft, edits) = (drafted(&base, &moves), edits(&moves));
        let ids: Vec<String> = edits.iter().map(|edit| edit.id().to_string()).collect();
        let homes = open.originals(&ids).unwrap();
        assert_eq!(homes.len(), edits.len());

        open.change("Move every part", &edits).unwrap();
        let after = open.text().unwrap();
        if let Some(copy) = std::env::var_os("PCBCRAFT_MOVED_COPY") {
            std::fs::write(copy, &after).unwrap();
        }
        let wrong = files.side_effects(&before, &after, &edits).unwrap();
        assert_eq!(wrong, NOTHING, "turned by {turn}, over: {flip}");
        let read = parse_board(&after).unwrap();
        let model = draft.as_board();
        let (model, read) = (by_part(&model), by_part(&read));
        for (name, shapes) in &model {
            let there = read.get(name).unwrap_or_else(|| panic!("no {name}"));
            assert_eq!(shapes.len(), there.len(), "{name}");
            for shape in shapes {
                let found = there.iter().any(|other| same_window(shape, other));
                assert!(
                    found,
                    "turned by {turn}, over: {flip}: {shape:?}\n{there:?}"
                );
            }
        }

        open.undo().unwrap();
        let left = files.differences(&before, &open.text().unwrap()).unwrap();
        assert_eq!(left, NOTHING, "after KiCad's own undo");

        // The way `apply` takes back a change: the parts as they were.
        open.change("Move every part", &edits).unwrap();
        let back: Vec<Edit> = homes.iter().cloned().map(Edit::Restore).collect();
        open.change("Take back", &back).unwrap();
        let left = files.differences(&before, &open.text().unwrap()).unwrap();
        assert_eq!(left, NOTHING, "after taking back");
        println!(
            "turned {} parts by {turn}{} in {:.1} s",
            edits.len(),
            if flip { " and over" } else { "" },
            started.elapsed().as_secs_f64()
        );
        open.undo().unwrap();
        open.undo().unwrap();
    }
    let left = files.differences(&before, &open.text().unwrap()).unwrap();
    assert_eq!(left, NOTHING);
}

/// The DRC of `verify` runs on a copy in which pcbcraft has turned the parts
/// over. KiCad has to do the same with them.
#[test]
#[ignore = "needs KiCad and Xvfb: make test-kicad-window"]
fn the_copy_that_is_verified_has_the_parts_as_kicad_moves_them() {
    let window = Window::new();
    let files = KiCad::from_env();
    let mut open = window.board();
    let base = Arc::new(parse_board(&open.text().unwrap()).unwrap());
    let ways = [
        (0.0, true),
        (90.0, true),
        (180.0, true),
        (33.0, true),
        (90.0, false),
        (33.0, false),
    ];
    for (turn, flip) in ways {
        let mut moves = moves(&mut *open, &base, turn, flip);
        // What only KiCad can turn over spoils the copy, and is named.
        let copy = loop {
            let draft = drafted(&base, &moves);
            match files.drc_with(&window.file, &draft.items(), &draft.own_rules()) {
                Ok(found) => break found.loaded.unwrap(),
                Err(err) => {
                    let told = format!("{err:#}");
                    let count = moves.len();
                    moves.retain(|(name, _)| !told.starts_with(&format!("move {name}: ")));
                    assert!(moves.len() < count, "{told}");
                    println!("skipped: {told}");
                }
            }
        };
        open.change("Move every part", &edits(&moves)).unwrap();
        let live = parse_board(&open.text().unwrap()).unwrap();
        open.undo().unwrap();
        let (copy, live) = (by_part(&copy), by_part(&live));
        let mut names: Vec<&String> = copy.keys().chain(live.keys()).collect();
        names.sort_unstable();
        names.dedup();
        let of = |board: &HashMap<String, Vec<&Shape>>, name| -> Vec<Shape> {
            let shapes = board.get(name).into_iter().flatten();
            shapes.map(|shape| (*shape).clone()).collect()
        };
        for name in names {
            let (copy, live) = (of(&copy, name), of(&live, name));
            let fits = copy.len() == live.len()
                && copy
                    .iter()
                    .all(|one| live.iter().any(|other| same_window(one, other)));
            assert!(
                fits,
                "{name}, turned by {turn}, over: {flip}\ncopy {copy:?}\nKiCad {live:?}"
            );
        }
        println!("{} parts by {turn}, over: {flip}", moves.len());
    }
}

#[test]
#[ignore = "needs KiCad and Xvfb: make test-kicad-window"]
fn every_track_that_a_draft_can_remove_comes_back() {
    let window = Window::new();
    let files = KiCad::from_env();
    let mut open = window.board();
    let before = open.text().unwrap();
    let copper = parse_board(&before).unwrap().copper;
    let ids: Vec<String> = copper
        .iter()
        .filter(|item| item.hold.is_none())
        .map(|item| item.id.clone())
        .collect();
    println!("{} of {} tracks and vias", ids.len(), copper.len());
    let homes = open.originals(&ids).unwrap();
    assert_eq!(homes.len(), ids.len());

    let edits: Vec<Edit> = ids.into_iter().map(Edit::Delete).collect();
    open.change("Remove every track", &edits).unwrap();
    let after = open.text().unwrap();
    let wrong = files.side_effects(&before, &after, &edits).unwrap();
    assert_eq!(wrong, NOTHING);
    let left = parse_board(&after).unwrap().copper.len();
    assert_eq!(left, copper.len() - edits.len());

    let back: Vec<Edit> = homes.into_iter().map(Edit::Restore).collect();
    open.change("Take back", &back).unwrap();
    let left = files.differences(&before, &open.text().unwrap()).unwrap();
    assert_eq!(left, NOTHING, "after taking back");
    open.undo().unwrap();
    open.undo().unwrap();
    let left = files.differences(&before, &open.text().unwrap()).unwrap();
    assert_eq!(left, NOTHING, "after KiCad's own undo");
}

/// A text as KiCad has it, against what was asked for. It says 270 for -90.
fn same_text(one: &Text, other: &Text) -> bool {
    let near = |a: f64, b: f64| (a - b).abs() < 1e-5;
    let turn = (one.rotation - other.rotation).rem_euclid(360.0);
    let plain = |text: &Text| Text {
        at: Point::new(0.0, 0.0),
        rotation: 0.0,
        height: 0.0,
        width: 0.0,
        ..text.clone()
    };
    near(one.at.x, other.at.x)
        && near(one.at.y, other.at.y)
        && (near(turn, 0.0) || near(turn, 360.0))
        && near(one.height, other.height)
        && near(one.width, other.width)
        && plain(one) == plain(other)
}

/// Whether there is one part with this name, and nothing in it that KiCad would
/// damage. `apply` refuses to change the texts of the others, or undoes it: a
/// keepout gets the settings that the project has for new zones.
fn comes_back_whole(board: &BoardGeometry, name: &str) -> bool {
    let mut named = board
        .footprints
        .iter()
        .filter(|part| part.reference == name);
    let only = named.next().filter(|_| named.next().is_none());
    let mut shapes = board.shapes.iter();
    let has_keepout = shapes
        .any(|shape| shape.source == Source::Keepout && shape.reference.as_deref() == Some(name));
    only.is_some_and(|part| part.snags.is_empty()) && !has_keepout
}

/// The text with this id.
fn text_of<'a>(board: &'a BoardGeometry, id: &str) -> &'a Text {
    let print = board.prints.iter().find(|print| print.has_id(id));
    let print = print.unwrap_or_else(|| panic!("no text {id}"));
    print.text.as_ref().unwrap()
}

/// Texts on both faces and a line.
fn new_prints() -> Vec<(String, NewPrint)> {
    let text = |layer: &str, across, rotation, stroke| {
        let text = Text {
            words: format!("In \"{layer}\"\nand below"),
            field: None,
            at: Point::new(120.25, 90.5),
            rotation,
            height: 1.2,
            width: 0.9,
            stroke,
            across,
            down: Align::Centre,
            is_mirrored: layer.starts_with("B."),
            is_italic: false,
            has_other_font: false,
            stays_upright: false,
            is_hidden: false,
        };
        NewPrint::Text {
            layer: layer.into(),
            text,
        }
    };
    let line = NewPrint::Line {
        layer: "F.SilkS".into(),
        width: 0.12,
        points: vec![Point::new(110.0, 90.0), Point::new(115.0, 92.5)],
    };
    let prints = [
        text("F.SilkS", Align::Centre, 0.0, Some(0.15)),
        text("B.SilkS", Align::Start, 90.0, Some(0.2)),
        text("F.Fab", Align::End, 213.0, None),
        line,
    ];
    let ids = (0..).map(|number| format!("0b0e7a52-6f0e-4d0c-9a53-6f4f6a1f2c{number:02}"));
    ids.zip(prints).collect()
}

#[test]
#[ignore = "needs KiCad and Xvfb: make test-kicad-window"]
fn texts_and_lines_are_as_asked_for_and_come_back() {
    let window = Window::new();
    let files = KiCad::from_env();
    let mut open = window.board();
    open.can_print().unwrap();
    let start = open.text().unwrap();

    let new = new_prints();
    let edits: Vec<Edit> = new
        .iter()
        .map(|(id, print)| Edit::AddPrint {
            id: id.clone(),
            print: Box::new(print.clone()),
        })
        .collect();
    open.change("Print", &edits).unwrap();
    let printed = open.text().unwrap();
    let wrong = files.side_effects(&start, &printed, &edits).unwrap();
    assert_eq!(wrong, NOTHING);
    let base = parse_board(&printed).unwrap();
    for (id, print) in &new {
        let there = base.prints.iter().find(|own| own.has_id(id)).unwrap();
        assert_eq!(there.layer, print.layer());
        match print {
            NewPrint::Text { text, .. } => {
                let there = there.text.as_ref().unwrap();
                assert!(same_text(there, text), "{there:?}\n{text:?}");
            }
            NewPrint::Line { .. } => {
                let there = &base.shapes[there.shapes.start];
                assert!(same_window(there, &print.shapes()[0]), "{there:?}");
            }
        }
    }

    // Every text of the board, also those of the parts, looks different.
    let texts = base.prints.iter().filter(|print| {
        let part = print.part.as_ref();
        print.text.is_some() && part.is_none_or(|name| comes_back_whole(&base, name))
    });
    let looks: Vec<(String, Restyle)> = texts
        .map(|print| {
            let own = print.text.as_ref().unwrap();
            let look = Restyle {
                at: Some(Point::new(own.at.x + 0.5, own.at.y - 0.25)),
                rotation: Some((own.rotation + 90.0).rem_euclid(360.0)),
                height: Some(0.8),
                stroke: Some(0.11),
                // Only the fields of a part can be hidden.
                is_hidden: own.field.as_ref().map(|_| !own.is_hidden),
            };
            (print.id.clone().expect("KiCad gives every text one"), look)
        })
        .collect();
    println!("{} texts", looks.len());
    let edits: Vec<Edit> = looks
        .iter()
        .map(|(id, look)| Edit::Restyle {
            id: id.clone(),
            look: *look,
        })
        .collect();
    let owners = open.parts().unwrap().into_iter();
    let owners = owners.filter(|part| comes_back_whole(&base, &part.reference));
    let owners = owners.map(|part| part.id);
    let alone = base.prints.iter().filter(|print| print.part.is_none());
    let alone = alone.filter_map(|print| print.id.clone());
    let alone = alone.filter(|id| looks.iter().any(|(own, _)| own == id));
    let mut owners: Vec<String> = owners.chain(alone).collect();
    // The new ones last.
    owners.retain(|id| new.iter().all(|(own, _)| own != id));
    owners.extend(new.iter().map(|(id, _)| id.clone()));
    let homes = open.originals(&owners).unwrap();
    assert_eq!(homes.len(), owners.len());
    open.change("Other looks", &edits).unwrap();
    let after = open.text().unwrap();
    let wrong = files.side_effects(&printed, &after, &edits).unwrap();
    assert_eq!(wrong, NOTHING);
    let read = parse_board(&after).unwrap();
    for (id, look) in &looks {
        let (asked, there) = (look.on(text_of(&base, id)), text_of(&read, id));
        assert!(same_text(there, &asked), "{there:?}\n{asked:?}");
    }

    // As `apply` takes it back, and after everything new was deleted.
    let back: Vec<Edit> = homes.iter().cloned().map(Edit::Restore).collect();
    open.change("Take back", &back).unwrap();
    let left = files.differences(&printed, &open.text().unwrap()).unwrap();
    assert_eq!(left, NOTHING, "after taking back");
    let gone: Vec<Edit> = new.iter().map(|(id, _)| Edit::Delete(id.clone())).collect();
    open.change("Erase", &gone).unwrap();
    let left = files.differences(&start, &open.text().unwrap()).unwrap();
    assert_eq!(left, NOTHING, "after erasing");
    open.change("Take back", &back[back.len() - new.len()..])
        .unwrap();
    let left = files.differences(&printed, &open.text().unwrap()).unwrap();
    assert_eq!(left, NOTHING, "what was erased is back");
    for _ in 0..5 {
        open.undo().unwrap();
    }
    let left = files.differences(&start, &open.text().unwrap()).unwrap();
    assert_eq!(left, NOTHING, "after KiCad's own undo");
}

/// A text of a part is named where it is before the part moves, also when the
/// part goes to the other face.
#[test]
#[ignore = "needs KiCad and Xvfb: make test-kicad-window"]
fn a_part_moves_together_with_its_text_that_changes() {
    let window = Window::new();
    let files = KiCad::from_env();
    let mut open = window.board();
    let before = open.text().unwrap();
    let base = Arc::new(parse_board(&before).unwrap());
    for (turn, flip) in [(90.0, false), (0.0, true), (45.0, true)] {
        let mut moves = moves(&mut *open, &base, turn, flip);
        moves.retain(|(name, _)| comes_back_whole(&base, name));
        let before = open.text().unwrap();
        // Undoing a flip gives the fields of the parts new ids.
        let now = Arc::new(parse_board(&before).unwrap());
        let mut draft = drafted(&now, &moves);
        let moved = draft.as_board();
        let names = moved.prints.iter().filter(|print| {
            let field = print.text.as_ref().and_then(|text| text.field.as_deref());
            let is_moved = |(name, _): &(String, Motion)| print.part.as_ref() == Some(name);
            field == Some("Reference") && moves.iter().any(is_moved)
        });
        let names: Vec<String> = names.filter_map(|print| print.id.clone()).collect();
        assert_eq!(names.len(), moves.len());
        for id in &names {
            let at = text_of(&moved, id).at;
            let look = Restyle {
                at: Some(Point::new(at.x + 1.0, at.y + 0.5)),
                height: Some(0.9),
                ..Restyle::default()
            };
            draft.restyle(id, look).unwrap();
        }
        let model = draft.as_board();
        let mut edits = edits(&moves);
        edits.extend(draft.items().iter().filter_map(|item| match &item.change {
            Change::Print(PrintChange::Restyle { id, look }) => Some(Edit::Restyle {
                id: id.clone(),
                look: *look,
            }),
            _ => None,
        }));
        assert_eq!(edits.len(), 2 * moves.len());
        open.change("Move parts and names", &edits).unwrap();
        let after = open.text().unwrap();
        let wrong = files.side_effects(&before, &after, &edits).unwrap();
        assert_eq!(wrong, NOTHING, "turned by {turn}, over: {flip}");
        let read = parse_board(&after).unwrap();
        for id in &names {
            let (asked, there) = (text_of(&model, id), text_of(&read, id));
            let far = (asked.at.x - there.at.x).hypot(asked.at.y - there.at.y);
            assert!(far < 1e-4, "{asked:?}\n{there:?}");
            assert_eq!((there.height, there.width), (0.9, 0.9));
            assert_eq!(asked.is_mirrored, there.is_mirrored);
        }
        open.undo().unwrap();
        let left = files.differences(&before, &open.text().unwrap()).unwrap();
        assert_eq!(left, NOTHING, "after KiCad's own undo");
    }
}

/// What `apply` of a draft says, with this KiCad and no other.
fn applied(own: &OwnKicad, draft: &str) -> Value {
    let script = format!("let d = board().draft(); {draft}; d.apply()");
    let run = Command::new(env!("CARGO_BIN_EXE_pcbcraft"))
        .args(["script", "run", "-e", &script])
        .current_dir(own.file.parent().unwrap())
        .env("KICAD_API_SOCKET", &own.socket)
        .output()
        .unwrap();
    let told = String::from_utf8_lossy(&run.stderr);
    assert!(run.status.success(), "{told}");
    serde_json::from_slice(&run.stdout).unwrap()
}

#[test]
#[ignore = "needs KiCad and Xvfb: make test-kicad-window"]
fn apply_saves_a_good_draft_and_takes_back_a_bad_one() {
    if std::env::var_os("PCBCRAFT_OPEN_BOARD").is_some() {
        println!("left out: it saves the board");
        return;
    }
    let own = OwnKicad::open(Editor::Board, Path::new(FIXTURE));
    // Only KiCad's DRC sees that a net is too long.
    std::fs::write(
        own.file.with_extension("kicad_dru"),
        r#"(version 1) (rule "long" (constraint length (max 10mm)) (condition "A.NetName == '/left/OUT'"))"#,
    )
    .unwrap();
    let files = KiCad::from_env();
    let saved = || std::fs::read_to_string(&own.file).unwrap();
    let shown = || own.api().open(&own.file).unwrap().text().unwrap();
    let before = saved();
    let bad = r#"d.track(#{
        net: "/left/OUT", layer: "F.Cu",
        points: [[109.0, 101.0], [109.0, 104.5], [113.0, 104.5]]
    });
    d.text("Bad", #{ at: [120, 84] });
    d.set_text("R1.Reference", #{ height: 0.8, stroke: 0.12 })"#;
    let answer = applied(&own, bad);
    assert_eq!(answer["ok"], false, "{answer:#}");
    let found = answer["drc"]["appeared"].as_array().unwrap().iter();
    let mut rules = found.map(|own| own["rule"].as_str().unwrap());
    assert!(rules.any(|rule| rule == "length_out_of_range"));
    assert_eq!(answer["takenBack"], true, "{answer:#}");
    assert_eq!(saved(), before);
    assert_eq!(files.differences(&before, &shown()).unwrap(), NOTHING);

    let good = r#"d.track(#{
        net: "/right/OUT", layer: "B.Cu",
        points: [[121.175, 98.0], [121.175, 96.0], [129.175, 96.0], [129.175, 98.0]]
    });
    d.text("Good", #{ at: [120, 84] });
    d.set_text("R1.Value", #{ hidden: true })"#;
    let answer = applied(&own, good);
    assert_eq!(answer["ok"], true, "{answer:#}");
    assert_eq!(answer["saved"], true, "{answer:#}");
    let after = saved();
    assert_eq!(files.differences(&after, &shown()).unwrap(), NOTHING);
    let ids = answer["items"][0]["ids"].as_array().unwrap();
    assert!(!ids.is_empty());
    for id in ids {
        assert!(after.contains(id.as_str().unwrap()), "{id} is not saved");
    }
    let texts = parse_board(&after).unwrap().prints.into_iter();
    let texts: Vec<Text> = texts.filter_map(|print| print.text).collect();
    let text = |words: &str| texts.iter().find(|text| text.words == words).unwrap();
    assert!(!text("Good").is_hidden);
    assert!(text("10k").is_hidden);
}

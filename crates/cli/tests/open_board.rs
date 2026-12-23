//! pcbcraft against a KiCad that runs. That takes a display and somebody who
//! opens a board, so it is no part of `make test-kicad`:
//!
//! ```sh
//! PCBCRAFT_OPEN_BOARD=/tmp/copy.kicad_pcb \
//!     cargo test -p pcbcraft --test open_board -- --ignored --nocapture
//! ```
//!
//! Every part of that board moves in KiCad and comes back, and so do its
//! tracks. Nothing is saved, but let it be a copy.
//!
//! KiCad 11.0.0-rc1 fails here when the board has a text that is turned
//! against its part, because it forgets that angle. KiCad has repaired it since.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use pcbcraft_application::geometry::{Draft, MoveTo};
use pcbcraft_application::ports::{BoardEditor, DraftChecker, Edit, Motion, OpenBoard, SavedBoard};
use pcbcraft_domain::geometry::{outline_window, BoardGeometry, ClearanceRules, Point, Shape};
use pcbcraft_kicad::geometry::parse_board;
use pcbcraft_kicad::KiCad;
use pcbcraft_kicad_api::KicadApi;

const NOTHING: [String; 0] = [];

/// There is one KiCad, and the tests run at the same time.
static KICAD: Mutex<()> = Mutex::new(());

fn board_file() -> PathBuf {
    let board = std::env::var("PCBCRAFT_OPEN_BOARD").expect("PCBCRAFT_OPEN_BOARD names a copy");
    PathBuf::from(board).canonicalize().unwrap()
}

fn opened() -> Box<dyn OpenBoard> {
    KicadApi::from_env().open(&board_file()).unwrap()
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
#[ignore = "needs KiCad with the board of PCBCRAFT_OPEN_BOARD open"]
fn every_part_goes_where_a_draft_puts_it_and_comes_back() {
    let _alone = KICAD.lock().unwrap_or_else(PoisonError::into_inner);
    let files = KiCad::from_env();
    let mut open = opened();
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
#[ignore = "needs KiCad with the board of PCBCRAFT_OPEN_BOARD open"]
fn the_copy_that_is_verified_has_the_parts_as_kicad_moves_them() {
    let _alone = KICAD.lock().unwrap_or_else(PoisonError::into_inner);
    let files = KiCad::from_env();
    let mut open = opened();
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
            match files.drc_with(&board_file(), &draft.items()) {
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
#[ignore = "needs KiCad with the board of PCBCRAFT_OPEN_BOARD open"]
fn every_track_that_a_draft_can_remove_comes_back() {
    let _alone = KICAD.lock().unwrap_or_else(PoisonError::into_inner);
    let files = KiCad::from_env();
    let mut open = opened();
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

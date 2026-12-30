//! `Board.clearance_3d`: how close parts, their pins, and the bare board come to
//! a case, or to other parts. The answer is that of `application::solids`.

use std::path::PathBuf;

use pcbcraft_application::ports::BoardSource;
use pcbcraft_application::solids::{Case, CaseAt, CaseTurn, Clearance, ClearanceOptions, Scene};
use pcbcraft_kicad::KiCad;
use rhai::{Dynamic, Map};
use serde::Deserialize;
use serde_json::Value;

use crate::commands::output::place;

use super::api::Registrar;
use super::board::{Board, Names};
use super::Fallible;

/// Pairs that an answer lists without a `limit`.
const LIMIT: usize = 20;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Keys {
    step: Option<PathBuf>,
    at: Option<CaseAt>,
    turn: Option<CaseTurn>,
    parts: Option<Names>,
    to: Option<Names>,
    ignore: Option<Names>,
    board: Option<bool>,
    pin_length: Option<f64>,
    within: Option<f64>,
    limit: Option<usize>,
}

pub fn register(registrar: &mut Registrar) {
    registrar.method("Board", "clearance_3d", |board: &mut Board| {
        clearance(board, Map::new())
    });
    registrar.method("Board", "clearance_3d", |board: &mut Board, args: Map| {
        clearance(board, args)
    });
}

fn clearance(board: &Board, args: Map) -> Fallible<Dynamic> {
    board.answer("clearance_3d", || {
        let keys: Keys = board.read(args.into())?;
        let limit = keys.limit.unwrap_or(LIMIT);
        let options = keys.options(board)?;
        // The models come from the file as it is now.
        board.unchanged()?;
        let kicad = KiCad::from_env();
        let project = &board.loaded().saved.path;
        let scene = Scene {
            project,
            board: board.geometry(),
            parts: &kicad.footprints(project)?,
            thickness_mm: kicad.facts(project)?.thickness(),
            solids: &kicad,
        };
        board.progress("KiCad reads the 3D models");
        Ok::<Value, anyhow::Error>(Clearance::of(&scene, &options)?.json(limit))
    })
}

impl Keys {
    fn options(self, board: &Board) -> anyhow::Result<ClearanceOptions> {
        let is_placed = self.at.is_some() || self.turn.is_some() || self.board.is_some();
        if self.step.is_none() && is_placed {
            anyhow::bail!("at, turn, and board are about a case: name its file with step");
        }
        let usual = ClearanceOptions::default();
        Ok(ClearanceOptions {
            case: self.step.map(|path| Case {
                path: place(board.cwd(), &path),
                at: self.at.map(Into::into).unwrap_or_default(),
                turn: self.turn.map(Into::into).unwrap_or_default(),
            }),
            with_board: self.board.unwrap_or(self.parts.is_none()),
            parts: self.parts.map(Names::all),
            to: self.to.map(Names::all).unwrap_or_default(),
            ignore: self.ignore.map(Names::all).unwrap_or_default(),
            pin_length: self.pin_length,
            within: self.within.unwrap_or(usual.within),
        })
    }
}

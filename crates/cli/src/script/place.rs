//! `find_place` of a board and of a draft: where a part fits with its own pads.

use pcbcraft_application::geometry::{
    point_from_json, Draft as Model, Face, FreeOptions, PlaceOptions, RouteOptions,
};
use rhai::{Dynamic, Map};
use serde::Deserialize;
use serde_json::Value;

use super::api::Registrar;
use super::board::{dynamic, thrown, Board};
use super::draft::Draft;
use super::routing::RouteArgs;
use super::Fallible;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct FindPlaceArgs {
    near: Option<Value>,
    #[serde(default = "radius")]
    radius: f64,
    #[serde(default = "step")]
    step: f64,
    #[serde(default = "count")]
    count: usize,
    rotation: Option<Rotations>,
    side: Option<Face>,
    #[serde(default)]
    over_tracks: bool,
    reach: Option<Reach>,
}

/// `true`, or how to route from each place, with keys of `route`.
#[derive(Deserialize)]
#[serde(untagged)]
enum Reach {
    Usual(bool),
    With(Box<RouteArgs>),
}

impl Reach {
    fn options(self) -> anyhow::Result<Option<RouteOptions>> {
        match self {
            Self::Usual(asked) => Ok(asked.then(RouteOptions::default)),
            Self::With(args) => args.for_ways().map(Some),
        }
    }
}

/// `90` or `[0, 90]`.
#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum Rotations {
    One(f64),
    Any(Vec<f64>),
}

impl Rotations {
    pub fn all(&self) -> Vec<f64> {
        match self {
            Self::One(own) => vec![*own],
            Self::Any(own) => own.clone(),
        }
    }
}

fn radius() -> f64 {
    5.0
}

fn step() -> f64 {
    0.1
}

fn count() -> usize {
    5
}

pub fn register(registrar: &mut Registrar) {
    registrar.method(
        "Board",
        "find_place",
        |board: &mut Board, reference: &str| on_board(board, reference, Map::new()),
    );
    registrar.method(
        "Board",
        "find_place",
        |board: &mut Board, reference: &str, args: Map| on_board(board, reference, args),
    );
    registrar.method(
        "Draft",
        "find_place",
        |draft: &mut Draft, reference: &str| on_draft(draft, reference, Map::new()),
    );
    registrar.method(
        "Draft",
        "find_place",
        |draft: &mut Draft, reference: &str, args: Map| on_draft(draft, reference, args),
    );
}

fn on_board(board: &Board, reference: &str, args: Map) -> Fallible<Dynamic> {
    let on = (board, &board.model());
    told("Board.find_place", find(on, reference, args))
}

fn on_draft(draft: &Draft, reference: &str, args: Map) -> Fallible<Dynamic> {
    let on = (draft.base(), draft.model());
    told("Draft.find_place", find(on, reference, args))
}

fn told(name: &str, found: anyhow::Result<Value>) -> Fallible<Dynamic> {
    let value = found.map_err(|err| thrown(name, format!("{err:#}")))?;
    dynamic(name, value)
}

fn find((board, model): (&Board, &Model), reference: &str, args: Map) -> anyhow::Result<Value> {
    let args: FindPlaceArgs = board.read(args.into())?;
    let options = PlaceOptions {
        near: args.near.as_ref().map(point_from_json).transpose()?,
        search: FreeOptions {
            radius: args.radius,
            step: args.step,
            count: args.count,
            almost: None,
        },
        rotations: args
            .rotation
            .as_ref()
            .map(Rotations::all)
            .unwrap_or_default(),
        back: args.side.map(Face::is_back),
        over_tracks: args.over_tracks,
        ways: args.reach.map(Reach::options).transpose()?.flatten(),
    };
    let mut value = model.find_place(reference, &options)?;
    value["customRules"] = board.loaded().custom_rules().into();
    Ok(value)
}

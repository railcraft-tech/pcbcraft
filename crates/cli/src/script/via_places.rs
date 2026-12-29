//! `via_places` of a board and of a draft: how many places for a via each pad
//! has, as an answer and as the colours of a picture.

use pcbcraft_application::geometry::{Draft as Model, ViaPlaceOptions, ViaPlaces};
use rhai::{Dynamic, Map};
use serde::Deserialize;
use serde_json::{Map as Object, Value};

use super::api::Registrar;
use super::board::{dynamic, thrown, Board, Names, ViaSize};
use super::draft::Draft;
use super::Fallible;

/// Pads that an answer lists without a `limit`.
const LIMIT: usize = 20;

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct ViaPlacesArgs {
    parts: Option<Names>,
    nets: Option<Names>,
    width: Option<f64>,
    /// A map, or a point would be read as a size.
    #[serde(default)]
    via: Object<String, Value>,
    via_in_pad: Option<bool>,
    distance: Option<f64>,
    tracks: Option<bool>,
    limit: Option<usize>,
}

pub fn register(registrar: &mut Registrar) {
    registrar.method("Board", "via_places", |board: &mut Board| {
        on_board(board, Map::new())
    });
    registrar.method("Board", "via_places", |board: &mut Board, args: Map| {
        on_board(board, args)
    });
    registrar.method("Draft", "via_places", |draft: &mut Draft| {
        on_draft(draft, Map::new())
    });
    registrar.method("Draft", "via_places", |draft: &mut Draft, args: Map| {
        on_draft(draft, args)
    });
}

fn on_board(board: &Board, args: Map) -> Fallible<Dynamic> {
    told("Board.via_places", answer(board, &board.model(), args))
}

fn on_draft(draft: &Draft, args: Map) -> Fallible<Dynamic> {
    told(
        "Draft.via_places",
        answer(draft.base(), draft.model(), args),
    )
}

fn told(name: &str, found: anyhow::Result<Value>) -> Fallible<Dynamic> {
    let value = found.map_err(|err| thrown(name, format!("{err:#}")))?;
    dynamic(name, value)
}

fn answer(board: &Board, model: &Model, args: Map) -> anyhow::Result<Value> {
    let (places, limit) = find(model, board.read(args.into())?)?;
    let mut value = places.json(limit);
    value["customRules"] = board.loaded().custom_rules().into();
    Ok(value)
}

/// What a picture is asked to colour the pads by: `true`, or the arguments of
/// the question.
pub(super) fn for_picture(
    board: &Board,
    model: &Model,
    asked: Dynamic,
) -> anyhow::Result<Option<ViaPlaces>> {
    let args = match asked.as_bool() {
        Ok(false) => return Ok(None),
        Ok(true) => ViaPlacesArgs::default(),
        Err(_) if asked.is_map() => board.read(asked)?,
        Err(_) => anyhow::bail!("via_places is true, or a map with the keys of b.via_places()"),
    };
    Ok(Some(find(model, args)?.0))
}

fn find(model: &Model, args: ViaPlacesArgs) -> anyhow::Result<(ViaPlaces, usize)> {
    let via: ViaSize = serde_json::from_value(args.via.into())?;
    let usual = ViaPlaceOptions::default();
    let options = ViaPlaceOptions {
        parts: args.parts.map(Names::all).unwrap_or_default(),
        nets: args.nets.map(Names::all).unwrap_or_default(),
        width: args.width,
        diameter: via.diameter,
        drill: via.drill,
        via_in_pad: args.via_in_pad.unwrap_or(usual.via_in_pad),
        distance: args.distance.unwrap_or(usual.distance),
        tracks: args.tracks.unwrap_or(usual.tracks),
    };
    Ok((model.via_places(&options)?, args.limit.unwrap_or(LIMIT)))
}

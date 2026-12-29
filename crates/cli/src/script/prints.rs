//! Texts and lines beside the copper: `texts` of a board, and `text`, `line`,
//! `set_text`, and `erase` of a draft.

use anyhow::anyhow;
use pcbcraft_application::geometry::{point_from_json, texts, TextFilter, TextLook, TextOptions};
use rhai::{Array, Dynamic, Map};
use serde::Deserialize;
use serde_json::Value;

use super::api::Registrar;
use super::board::{dynamic, thrown, Board, Names};
use super::draft::Draft;
use super::Fallible;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TextArgs {
    at: Value,
    layer: Option<String>,
    rotation: Option<f64>,
    height: Option<f64>,
    stroke: Option<f64>,
    align: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct LineArgs {
    points: Vec<Value>,
    layer: Option<String>,
    width: Option<f64>,
}

pub fn register(registrar: &mut Registrar) {
    registrar.method("Board", "texts", |board: &mut Board| {
        listed(board, Map::new())
    });
    registrar.method("Board", "texts", |board: &mut Board, filter: Map| {
        listed(board, filter)
    });
    registrar.method(
        "Draft",
        "text",
        |draft: &mut Draft, words: &str, args: Map| {
            draft.change("text", |draft| {
                let args: TextArgs = draft.base().args(args, &[])?;
                let options = TextOptions {
                    layer: args.layer,
                    rotation: args.rotation,
                    height: args.height,
                    stroke: args.stroke,
                    align: args.align,
                };
                let at = point_from_json(&args.at)?;
                Ok(draft.model_mut().print_text(words, at, &options)?)
            })
        },
    );
    registrar.method("Draft", "line", |draft: &mut Draft, args: Map| {
        draft.change("line", |draft| {
            let args: LineArgs = draft.base().args(args, &[])?;
            let points = args.points.iter().map(point_from_json);
            let points = points.collect::<Result<Vec<_>, _>>()?;
            let model = draft.model_mut();
            Ok(model.print_line(&points, args.layer.as_deref(), args.width)?)
        })
    });
    registrar.method(
        "Draft",
        "set_text",
        |draft: &mut Draft, which: &str, args: Map| {
            draft.change("set_text", |draft| {
                let look: TextLook = draft.base().args(args, &[])?;
                Ok(draft.model_mut().restyle(which, look.restyle()?)?)
            })
        },
    );
    registrar.method("Draft", "erase", |draft: &mut Draft, id: &str| {
        erase(draft, Dynamic::from(id.to_string()))
    });
    registrar.method("Draft", "erase", |draft: &mut Draft, ids: Array| {
        erase(draft, ids.into())
    });
}

fn listed(board: &Board, filter: Map) -> Fallible<Array> {
    let found = || -> anyhow::Result<Vec<Value>> {
        let filter: TextFilter = board.args(filter, &[])?;
        Ok(texts(board.geometry(), &filter)?)
    };
    let found = found().map_err(|err| thrown("Board.texts", format!("{err:#}")))?;
    let found = found.into_iter();
    found.map(|text| dynamic("Board.texts", text)).collect()
}

fn erase(draft: &mut Draft, ids: Dynamic) -> Fallible<Dynamic> {
    draft.change("erase", |draft| {
        let ids: Names = rhai::serde::from_dynamic(&ids)
            .map_err(|_| anyhow!("give the id of a text or a line, or a list of ids"))?;
        Ok(draft.model_mut().erase(&ids.all())?)
    })
}

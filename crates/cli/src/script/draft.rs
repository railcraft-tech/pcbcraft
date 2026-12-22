//! The `Draft` type in scripts: proposed copper and moved parts over a board.
//! A draft is a guide and a picture. It never writes to a KiCad file.

use std::sync::Arc;

pub use pcbcraft_application::geometry::Draft as Model;
use pcbcraft_application::geometry::{point_from_json, Candidate};
use pcbcraft_domain::geometry::TrackAngle;
use rhai::{Array, Dynamic, Map, INT};
use serde::Deserialize;
use serde_json::Value;

use super::api::Registrar;
use super::board::{dynamic, thrown, Board};
use super::Fallible;

/// Assigning a draft to another variable copies it, like any script value.
#[derive(Clone)]
pub struct Draft {
    board: Board,
    model: Model,
    /// What KiCad said about the draft as it is now, when it was asked.
    verified: Option<bool>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TrackArgs {
    net: String,
    layer: String,
    points: Vec<Value>,
    width: Option<f64>,
    angle: Option<Value>,
    #[serde(default)]
    force: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ViaArgs {
    net: String,
    at: Value,
    diameter: Option<f64>,
    drill: Option<f64>,
    #[serde(default)]
    force: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MoveArgs {
    at: Option<Value>,
    rotation: Option<f64>,
    #[serde(default)]
    force: bool,
}

pub fn register(registrar: &mut Registrar) {
    registrar.type_::<Draft>("Draft");
    registrar.method("Draft", "track", |draft: &mut Draft, args: Map| {
        draft.change("track", |draft| {
            let args: TrackArgs = draft.board.args(args, &[])?;
            let points = args.points.iter().map(point_from_json);
            let points = points.collect::<Result<Vec<_>, _>>()?;
            let angle = track_angle(args.angle.as_ref())?;
            let track = (&points[..], args.layer.as_str(), args.width);
            Ok(draft.model.add_track(&args.net, track, angle, args.force)?)
        })
    });
    registrar.method("Draft", "via", |draft: &mut Draft, args: Map| {
        draft.change("via", |draft| {
            let args: ViaArgs = draft.board.args(args, &[])?;
            let via = Candidate::Via {
                at: point_from_json(&args.at)?,
                diameter: args.diameter,
                drill: args.drill,
            };
            Ok(draft.model.add(&args.net, &via, args.force)?)
        })
    });
    registrar.method(
        "Draft",
        "move",
        |draft: &mut Draft, reference: &str, args: Map| {
            draft.change("move", |draft| {
                let args: MoveArgs = draft.board.args(args, &[])?;
                anyhow::ensure!(
                    args.at.is_some() || args.rotation.is_some(),
                    "give at, rotation, or both"
                );
                let at = args.at.as_ref().map(point_from_json).transpose()?;
                Ok(draft
                    .model
                    .move_part(reference, at, args.rotation, args.force)?)
            })
        },
    );
    registrar.method("Draft", "undo", |draft: &mut Draft| -> Dynamic {
        let undone = draft.model.undo();
        if undone.is_some() {
            draft.verified = None;
        }
        undone.map_or(Dynamic::UNIT, |id| INT::from(id).into())
    });
    registrar.method(
        "Draft",
        "remove",
        |draft: &mut Draft, id: INT| -> Fallible<()> {
            // An id no draft has gets the answer that lists the ones there are.
            let id = u32::try_from(id).unwrap_or(0);
            draft
                .model
                .remove(id)
                .map_err(|err| thrown("Draft.remove", err))?;
            draft.verified = None;
            Ok(())
        },
    );
    registrar.method("Draft", "items", |draft: &mut Draft| -> Fallible<Array> {
        draft
            .model
            .items_json()
            .into_iter()
            .map(|item| dynamic("Draft.items", item))
            .collect()
    });
    registrar.method("Draft", "summary", |draft: &mut Draft| draft.summary(None));
    registrar.method("Draft", "summary", |draft: &mut Draft, net: &str| {
        draft.summary(Some(net))
    });
    registrar.method("Draft", "picture", |draft: &mut Draft| {
        draft.picture(Map::new())
    });
    registrar.method("Draft", "picture", |draft: &mut Draft, args: Map| {
        draft.picture(args)
    });
    registrar.method(
        "Draft",
        "verify",
        |draft: &mut Draft| -> Fallible<Dynamic> {
            let value = draft
                .board
                .verify(&draft.model)
                .map_err(|err| thrown("Draft.verify", format!("{err:#}")))?;
            draft.verified = Some(value["ok"] == true);
            dynamic("Draft.verify", value)
        },
    );
    registrar.method("Draft", "as_board", |draft: &mut Draft| {
        draft.board.with_draft(&draft.model)
    });
}

/// The names of KiCad's three track modes.
fn track_angle(value: Option<&Value>) -> anyhow::Result<TrackAngle> {
    let Some(value) = value else {
        return Ok(TrackAngle::default());
    };
    if value == "free" {
        return Ok(TrackAngle::Free);
    }
    match value.as_f64() {
        Some(45.0) => Ok(TrackAngle::Deg45),
        Some(90.0) => Ok(TrackAngle::Deg90),
        _ => anyhow::bail!("angle is 45, 90, or \"free\", not {value}"),
    }
}

impl Draft {
    pub(super) fn new(board: Board) -> Self {
        let loaded = board.loaded();
        let model = Model::new(Arc::clone(&loaded.board), Arc::clone(&loaded.rules));
        Self {
            board,
            model,
            verified: None,
        }
    }

    /// Run `work`, which may change the draft, and return what it answers.
    fn change(
        &mut self,
        member: &str,
        work: impl FnOnce(&mut Self) -> anyhow::Result<Value>,
    ) -> Fallible<Dynamic> {
        let name = format!("Draft.{member}");
        let mut value = work(self).map_err(|err| thrown(&name, format!("{err:#}")))?;
        if value["added"] == true {
            self.verified = None;
        }
        value["customRules"] = self.board.loaded().custom_rules().into();
        dynamic(&name, value)
    }

    fn summary(&self, net: Option<&str>) -> Fallible<Dynamic> {
        let mut value = self
            .model
            .summary(net)
            .map_err(|err| thrown("Draft.summary", err))?;
        value["verified"] = self.verified.into();
        dynamic("Draft.summary", value)
    }

    fn picture(&self, mut args: Map) -> Fallible<Dynamic> {
        let mut draw = || {
            if let Some(around) = args.remove("around") {
                anyhow::ensure!(
                    !args.contains_key("window"),
                    "give around or window, not both"
                );
                let name = around
                    .into_string()
                    .map_err(|_| anyhow::anyhow!("around is the name of a net or a footprint"))?;
                if let Some(window) = self.model.window(Some(&name))? {
                    let window = pcbcraft_application::geometry::window_json(window);
                    args.insert(
                        "window".into(),
                        dynamic("Draft.picture", window).map_err(|err| anyhow::anyhow!("{err}"))?,
                    );
                }
            }
            self.board
                .with_draft(&self.model)
                .draw(std::mem::take(&mut args), Some(&self.model))
        };
        draw().map_err(|err| thrown("Draft.picture", format!("{err:#}")))
    }
}

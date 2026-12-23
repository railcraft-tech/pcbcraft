//! The `Draft` type in scripts: proposed copper and moved parts over a board.
//! A draft never writes to a KiCad file. `apply` hands it to KiCad.

use std::sync::Arc;

pub use pcbcraft_application::geometry::Draft as Model;
use pcbcraft_application::geometry::{
    point_from_json, AttemptOptions, Candidate, DraftPicture, Face, Interrupted, MoveTo, Selection,
    Stop,
};
use pcbcraft_domain::geometry::{GeometryError, TrackAngle};
use rhai::{Array, Dynamic, EvalAltResult, FnPtr, Map, NativeCallContext, Position, INT};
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
    side: Option<Face>,
    #[serde(default)]
    force: bool,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct AttemptArgs {
    joins: Option<Names>,
    #[serde(default = "yes")]
    keep: bool,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Names {
    One(String),
    Many(Vec<String>),
}

fn yes() -> bool {
    true
}

/// What ends the function of an attempt early. It is the reason of an
/// `ErrorTerminated`, which `try` in a script cannot catch.
#[derive(Clone)]
struct Ended(Stop);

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
                let to = MoveTo {
                    at: args.at.as_ref().map(point_from_json).transpose()?,
                    rotation: args.rotation,
                    back: args.side.map(Face::is_back),
                };
                anyhow::ensure!(to != MoveTo::default(), "give at, rotation, or side");
                Ok(draft.model.move_part(reference, to, args.force)?)
            })
        },
    );
    registrar.method("Draft", "unroute", |draft: &mut Draft, net: &str| {
        draft.unroute(|_| {
            Ok(Selection {
                net: Some(net.into()),
                ..Selection::default()
            })
        })
    });
    registrar.method("Draft", "unroute", |draft: &mut Draft, args: Map| {
        draft.unroute(|board| board.args(args, &["ids"]))
    });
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
    registrar.method(
        "Draft",
        "attempt",
        |ctx: NativeCallContext, draft: &mut Draft, name: &str, work: FnPtr| {
            draft.attempt(&ctx, name, Map::new(), &work)
        },
    );
    registrar.method(
        "Draft",
        "attempt",
        |ctx: NativeCallContext, draft: &mut Draft, name: &str, args: Map, work: FnPtr| {
            draft.attempt(&ctx, name, args, &work)
        },
    );
    registrar.method(
        "Draft",
        "variants",
        |ctx: NativeCallContext, draft: &mut Draft, all: Map| draft.variants(&ctx, Map::new(), all),
    );
    registrar.method(
        "Draft",
        "variants",
        |ctx: NativeCallContext, draft: &mut Draft, args: Map, all: Map| {
            draft.variants(&ctx, args, all)
        },
    );
    registrar.method(
        "Draft",
        "reject",
        |draft: &mut Draft, reason: &str| -> Fallible<()> {
            if draft.model.in_attempt() {
                return Err(ended(Stop::Rejected(reason.into())));
            }
            Err(thrown(
                "Draft.reject",
                "there is nothing to reject outside of attempt and variants",
            ))
        },
    );
    registrar.method("Draft", "choose", |draft: &mut Draft| draft.choose(None));
    registrar.method("Draft", "choose", |draft: &mut Draft, name: &str| {
        draft.choose(Some(name))
    });
    registrar.method(
        "Draft",
        "attempts",
        |draft: &mut Draft| -> Fallible<Array> {
            let all = draft.model.attempts_json().into_iter();
            all.map(|one| dynamic("Draft.attempts", one)).collect()
        },
    );
    registrar.method("Draft", "report", |draft: &mut Draft| draft.model.report());
    registrar.method("Draft", "as_board", |draft: &mut Draft| {
        draft.board.with_draft(&draft.model)
    });
    registrar.method("Draft", "apply", |draft: &mut Draft| {
        draft.apply(Map::new())
    });
    registrar.method("Draft", "apply", |draft: &mut Draft, args: Map| {
        draft.apply(args)
    });
}

fn ended(stop: Stop) -> Box<EvalAltResult> {
    EvalAltResult::ErrorTerminated(Dynamic::from(Ended(stop)), Position::NONE).into()
}

/// The error of a script function, or of the model, inside an attempt.
struct Failure(Box<EvalAltResult>);

impl From<GeometryError> for Failure {
    fn from(err: GeometryError) -> Self {
        Self(thrown("Draft.attempt", err))
    }
}

fn interrupted(err: EvalAltResult) -> Interrupted<Failure> {
    if let Some(stop) = stop_of(&err) {
        return Interrupted::Stopped(stop);
    }
    Interrupted::Failed(Failure(match &err {
        // The name of a closure means nothing to the reader.
        EvalAltResult::ErrorFunctionNotFound(name, _) if name.starts_with("anon$") => thrown(
            "Draft.attempt",
            "the function of an attempt takes the draft: |t| { t.track(...); }",
        ),
        _ => err.into(),
    }))
}

/// What a draft in an attempt said when it ended the function.
fn stop_of(err: &EvalAltResult) -> Option<Stop> {
    let mut err = err;
    while let EvalAltResult::ErrorInFunctionCall(_, _, inner, _)
    | EvalAltResult::ErrorInModule(_, inner, _) = err
    {
        err = inner;
    }
    match err {
        EvalAltResult::ErrorTerminated(reason, _) => {
            reason.clone().try_cast::<Ended>().map(|ended| ended.0)
        }
        _ => None,
    }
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
        } else if let Some(refusal) = self.model.take_refusal() {
            return Err(ended(Stop::Blocked(refusal)));
        }
        if value["violations"].is_array() {
            value["customRules"] = self.board.loaded().custom_rules().into();
        }
        dynamic(&name, value)
    }

    fn unroute(
        &mut self,
        what: impl FnOnce(&Board) -> anyhow::Result<Selection>,
    ) -> Fallible<Dynamic> {
        self.change("unroute", |draft| {
            Ok(draft.model.unroute(what(&draft.board)?.pick()?)?)
        })
    }

    fn attempt(
        &mut self,
        ctx: &NativeCallContext,
        name: &str,
        args: Map,
        work: &FnPtr,
    ) -> Fallible<Dynamic> {
        const MEMBER: &str = "Draft.attempt";
        let args: AttemptArgs = self
            .board
            .args(args, &[])
            .map_err(|err| thrown(MEMBER, format!("{err:#}")))?;
        let options = AttemptOptions {
            joins: match args.joins {
                None => Vec::new(),
                Some(Names::One(net)) => vec![net],
                Some(Names::Many(nets)) => nets,
            },
            only_try: !args.keep,
        };
        let row = self.block(ctx, name, &options, work)?;
        if row["result"] == "kept" && row["pieces"] != 0 {
            self.verified = None;
        }
        dynamic(MEMBER, row)
    }

    fn block(
        &mut self,
        ctx: &NativeCallContext,
        name: &str,
        options: &AttemptOptions,
        work: &FnPtr,
    ) -> Fallible<Value> {
        let board = self.board.clone();
        let row = self.model.attempt(name, options, |model| {
            let own = Self {
                board,
                model,
                verified: None,
            };
            // Shared, so the changes the function makes to it are seen here.
            let mut own = Dynamic::from(own).into_shared();
            let result = work.call_raw(ctx, None, [own.clone()]);
            let result = result.map(|_| ()).map_err(|err| interrupted(*err));
            // The function may have put anything in its variable.
            let model = own
                .write_lock::<Self>()
                .map_or_else(Model::nothing, |mut own| {
                    std::mem::replace(&mut own.model, Model::nothing())
                });
            (model, result)
        });
        row.map_err(|Failure(err)| err)
    }

    /// Try every function from the same state and keep none of them.
    fn variants(&mut self, ctx: &NativeCallContext, args: Map, all: Map) -> Fallible<Dynamic> {
        const MEMBER: &str = "Draft.variants";
        if args.contains_key("keep") {
            return Err(thrown(MEMBER, "variants keeps none of them; use choose"));
        }
        let mut rows = Array::new();
        for (name, work) in all {
            let Some(work) = work.clone().try_cast::<FnPtr>() else {
                let message = format!("'{name}' is not a function; write {name}: |t| {{ ... }}");
                return Err(thrown(MEMBER, message));
            };
            let mut args = args.clone();
            args.insert("keep".into(), false.into());
            rows.push(self.attempt(ctx, &name, args, &work)?);
        }
        Ok(rows.into())
    }

    fn choose(&mut self, name: Option<&str>) -> Fallible<Dynamic> {
        const MEMBER: &str = "Draft.choose";
        let row = self.model.choose(name).map_err(|err| thrown(MEMBER, err))?;
        let Some(row) = row else {
            return Ok(Dynamic::UNIT);
        };
        self.verified = None;
        dynamic(MEMBER, row)
    }

    /// What it is as data: its changes.
    pub(super) fn to_items(&self) -> Result<Dynamic, String> {
        let items = Value::from(self.model.items_json());
        rhai::serde::to_dynamic(items).map_err(|err| err.to_string())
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
            let attempts = match args.remove("attempts") {
                None => false,
                Some(value) => value
                    .as_bool()
                    .map_err(|_| anyhow::anyhow!("attempts is true or false"))?,
            };
            if let Some(around) = args.remove("around") {
                anyhow::ensure!(
                    !args.contains_key("window"),
                    "give around or window, not both"
                );
                let name = around
                    .into_string()
                    .map_err(|_| anyhow::anyhow!("around is the name of a net or a footprint"))?;
                if let Some(window) = self.model.window(Some(&name), attempts)? {
                    let window = pcbcraft_application::geometry::window_json(window);
                    args.insert(
                        "window".into(),
                        dynamic("Draft.picture", window).map_err(|err| anyhow::anyhow!("{err}"))?,
                    );
                }
            }
            self.board.with_draft(&self.model).draw(
                std::mem::take(&mut args),
                Some(DraftPicture {
                    draft: &self.model,
                    attempts,
                }),
            )
        };
        draw().map_err(|err| thrown("Draft.picture", format!("{err:#}")))
    }

    /// Move the draft into KiCad and end it there.
    fn apply(&mut self, args: Map) -> Fallible<Dynamic> {
        let value = self
            .board
            .apply(&self.model, args)
            .map_err(|err| thrown("Draft.apply", format!("{err:#}")))?;
        if value["applied"] == true {
            self.verified = Some(value["confirmed"] == true);
        }
        dynamic("Draft.apply", value)
    }
}

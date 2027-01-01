//! The `Board` and `Shape` types in scripts: one state of the board, asked
//! many times. Every answer comes from the functions the geometry commands
//! use, so a method and its tool agree.

use std::cell::OnceCell;
use std::rc::Rc;
use std::sync::Arc;

use pcbcraft_application::geometry::{
    board_outline, board_summary, centre_json, distance_json, escape_pad, escape_part, find_pad,
    find_symbol, nearest_json, net_pads, outline_map, point_from_json, point_json, round_mm,
    segments_json, select_shapes, shape_map, window_json, DraftPicture, EscapeOptions,
    NearestOptions, Refilled, ShapeFilter,
};
use pcbcraft_application::ports::DraftFindings;
use pcbcraft_domain::geometry::{self as domain, parse_window, BoardGeometry, Window};
use rhai::{Array, Dynamic, EvalAltResult, Map, Position, INT};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::{json, Value};

use crate::commands::board_picture::Shown;
use crate::commands::geometry::{self as commands, Loaded};
use crate::commands::kicad;
use crate::commands::output::{Outcome, ScratchDir};

use super::api::Registrar;
use super::draft::{self, Draft, DraftArgs};
use super::{
    arrange, convert, fields, place, prints, solids, tools, via_places, Clock, Fallible, Session,
};

/// The board as it was when the script opened it. Copies share it.
#[derive(Clone)]
pub struct Board(Rc<Open>);

struct Open {
    session: Rc<Session>,
    loaded: Loaded,
    /// `board_summary` as a script map, for `parts`, `nets`, and the rest.
    summary: OnceCell<Map>,
    /// Kept, because KiCad takes seconds to answer.
    unrouted: OnceCell<Dynamic>,
    /// What KiCad says about the board without a draft, once one was verified.
    findings: OnceCell<DraftFindings>,
    /// The draft that the board shows, which KiCad's file does not have.
    drafted: Option<draft::Model>,
}

/// One name or several.
#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum Names {
    One(String),
    Many(Vec<String>),
}

impl Names {
    pub(super) fn all(self) -> Vec<String> {
        match self {
            Self::One(name) => vec![name],
            Self::Many(names) => names,
        }
    }
}

/// `#{ diameter: 0.6, drill: 0.3 }`. What is left out comes from the net class.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ViaSize {
    pub diameter: Option<f64>,
    pub drill: Option<f64>,
}

/// One shape of a board. Its outlines become maps only when they are read.
#[derive(Clone)]
pub struct Shape {
    board: Arc<BoardGeometry>,
    index: usize,
}

pub fn register(registrar: &mut Registrar, session: &Rc<Session>) {
    registrar.type_::<Board>("Board");
    let opener = Rc::clone(session);
    registrar.function("board", move || open(&opener, None));
    let opener = Rc::clone(session);
    registrar.function("board", move |path: &str| open(&opener, Some(path)));

    registrar.getter("Board", "path", |board: &mut Board| -> String {
        board.0.loaded.saved.path.display().to_string()
    });
    registrar.getter(
        "Board",
        "layers",
        |board: &mut Board| -> Fallible<Dynamic> {
            dynamic("Board", json!(board.geometry().copper_layers))
        },
    );
    registrar.getter(
        "Board",
        "outline",
        |board: &mut Board| -> Fallible<Dynamic> {
            dynamic("Board", json!(board_outline(board.geometry())))
        },
    );
    for (member, key) in [("parts", "footprints"), ("nets", "nets")] {
        registrar.getter(
            "Board",
            member,
            move |board: &mut Board| -> Fallible<Dynamic> { board.summary(key) },
        );
    }
    registrar.method("Board", "part", |board: &mut Board, reference: &str| {
        board.answer("part", || {
            Ok(find_symbol(board.geometry(), reference, false)?)
        })
    });
    registrar.method(
        "Board",
        "pad",
        |board: &mut Board, reference: &str, number: &str| board.pad(reference, number),
    );
    registrar.method(
        "Board",
        "pad",
        |board: &mut Board, reference: &str, number: INT| board.pad(reference, &number.to_string()),
    );
    registrar.method("Board", "pads", |board: &mut Board, net: &str| {
        board.answer("pads", || Ok(net_pads(board.geometry(), net)?.into()))
    });
    registrar.method("Board", "shapes", |board: &mut Board| {
        board.shapes(Map::new())
    });
    registrar.method("Board", "shapes", |board: &mut Board, filter: Map| {
        board.shapes(filter)
    });
    registrar.method("Board", "rules", |board: &mut Board, net: &str| {
        board.answer("rules", || commands::rules_json(&board.0.loaded, net))
    });
    registrar.method("Board", "check", |board: &mut Board, args: Map| {
        board.answer("check", || {
            commands::check(&board.0.loaded, &board.args(args, &[])?)
        })
    });
    registrar.method("Board", "find_free", |board: &mut Board, args: Map| {
        board.answer("find_free", || {
            commands::find_free(&board.0.loaded, &board.args(args, &["ignore"])?)
        })
    });
    place::register(registrar);
    arrange::register(registrar);
    via_places::register(registrar);
    solids::register(registrar);
    prints::register(registrar);
    registrar.method("Board", "escape", |board: &mut Board, reference: &str| {
        board.escape(reference, None, Map::new())
    });
    registrar.method(
        "Board",
        "escape",
        |board: &mut Board, reference: &str, args: Map| board.escape(reference, None, args),
    );
    registrar.method(
        "Board",
        "escape",
        |board: &mut Board, reference: &str, pad: &str| {
            board.escape(reference, Some(pad), Map::new())
        },
    );
    registrar.method(
        "Board",
        "escape",
        |board: &mut Board, reference: &str, pad: INT| {
            board.escape(reference, Some(&pad.to_string()), Map::new())
        },
    );
    registrar.method(
        "Board",
        "escape",
        |board: &mut Board, reference: &str, pad: &str, args: Map| {
            board.escape(reference, Some(pad), args)
        },
    );
    registrar.method(
        "Board",
        "escape",
        |board: &mut Board, reference: &str, pad: INT, args: Map| {
            board.escape(reference, Some(&pad.to_string()), args)
        },
    );
    registrar.method(
        "Board",
        "nearest",
        |board: &mut Board, net: &str, from: Dynamic| board.nearest(net, from, Map::new()),
    );
    registrar.method(
        "Board",
        "nearest",
        |board: &mut Board, net: &str, from: Dynamic, args: Map| board.nearest(net, from, args),
    );
    registrar.method("Board", "is_occupied", |board: &mut Board, at: Dynamic| {
        board.is_occupied(at, Map::new())
    });
    registrar.method(
        "Board",
        "is_occupied",
        |board: &mut Board, at: Dynamic, args: Map| board.is_occupied(at, args),
    );
    registrar.method(
        "Board",
        "distance",
        |board: &mut Board, from: &str, to: &str| board.distance(from, to, Map::new()),
    );
    registrar.method(
        "Board",
        "distance",
        |board: &mut Board, from: &str, to: &str, args: Map| board.distance(from, to, args),
    );
    registrar.method("Board", "picture", |board: &mut Board| {
        board.picture(Map::new())
    });
    registrar.method("Board", "picture", |board: &mut Board, args: Map| {
        board.picture(args)
    });
    registrar.method("Board", "unrouted", |board: &mut Board| board.unrouted());
    fields::register(registrar);
    registrar.method("Board", "draft", |board: &mut Board| {
        board.draft(|_| Ok(DraftArgs::default()))
    });
    registrar.method("Board", "draft", |board: &mut Board, items: Array| {
        board.draft(|board| {
            Ok(DraftArgs {
                items: board.list(items)?,
                ..DraftArgs::default()
            })
        })
    });
    registrar.method("Board", "draft", |board: &mut Board, args: Map| {
        board.draft(|board| board.read(args.into()))
    });
    register_shape(registrar);
}

fn register_shape(registrar: &mut Registrar) {
    registrar.type_::<Shape>("Shape");
    let text = |value: &Option<String>| value.clone().map_or(Dynamic::UNIT, Dynamic::from);
    registrar.getter("Shape", "source", |shape: &mut Shape| -> String {
        shape.get().source.as_str().into()
    });
    registrar.getter("Shape", "layer", |shape: &mut Shape| {
        shape.get().layer.clone()
    });
    registrar.getter("Shape", "ref", move |shape: &mut Shape| {
        text(&shape.get().reference)
    });
    registrar.getter("Shape", "pad", move |shape: &mut Shape| {
        text(&shape.get().pad)
    });
    registrar.getter("Shape", "net", move |shape: &mut Shape| {
        text(&shape.get().net)
    });
    registrar.getter("Shape", "id", |shape: &mut Shape| {
        let copper = shape.copper().map(|item| &item.id);
        let print = || shape.board.print_with(shape.index)?.id.as_ref();
        let id = copper.or_else(print);
        id.map_or(Dynamic::UNIT, |id| id.clone().into())
    });
    registrar.getter("Shape", "ends", |shape: &mut Shape| -> Fallible<Dynamic> {
        let own = shape.get();
        let is_track = own.source == domain::Source::Track;
        // What the board file says is exact. What a draft adds has only its shape.
        let saved = shape.copper().filter(|_| is_track).map(|item| item.ends);
        match saved.or_else(|| own.line_ends()) {
            Some(ends) => dynamic("Shape.ends", json!(ends.map(point_json))),
            None => Ok(Dynamic::UNIT),
        }
    });
    registrar.getter(
        "Shape",
        "segments",
        |shape: &mut Shape| -> Fallible<Dynamic> {
            match shape.get().edge_pieces() {
                Some(pieces) => dynamic("Shape.segments", segments_json(&pieces)),
                None => Ok(Dynamic::UNIT),
            }
        },
    );
    registrar.getter("Shape", "width", |shape: &mut Shape| {
        shape
            .get()
            .width
            .map_or(Dynamic::UNIT, |width| round_mm(width).into())
    });
    registrar.getter("Shape", "blocks", |shape: &mut Shape| shape.get().blocks);
    registrar.getter("Shape", "clearanceMm", |shape: &mut Shape| {
        let shape = shape.get();
        if shape.blocks {
            round_mm(shape.clearance_mm).into()
        } else {
            Dynamic::UNIT
        }
    });
    registrar.getter("Shape", "at", |shape: &mut Shape| -> Fallible<Dynamic> {
        dynamic("Shape.at", centre_json(shape.window()))
    });
    registrar.getter(
        "Shape",
        "window",
        |shape: &mut Shape| -> Fallible<Dynamic> {
            dynamic("Shape.window", window_json(shape.window()))
        },
    );
    registrar.getter(
        "Shape",
        "occupied",
        |shape: &mut Shape| -> Fallible<Dynamic> {
            outline("Shape.occupied", &shape.get().occupied)
        },
    );
    registrar.getter(
        "Shape",
        "clearance",
        |shape: &mut Shape| -> Fallible<Dynamic> {
            let shape = shape.get();
            if shape.blocks {
                outline("Shape.clearance", &shape.clearance)
            } else {
                Ok(Dynamic::UNIT)
            }
        },
    );
    registrar.method(
        "Shape",
        "to_map",
        |shape: &mut Shape| -> Fallible<Dynamic> {
            shape
                .to_map()
                .map_err(|message| thrown("Shape.to_map", message))
        },
    );
    registrar.method("Shape", "to_string", |shape: &mut Shape| shape.describe());
}

fn open(session: &Rc<Session>, path: Option<&str>) -> Fallible<Board> {
    let loaded = Loaded::open(session.cwd(), path.map(std::path::Path::new), None)
        // What `rules` and `check` add from other files has to be of this
        // moment too, not of the first call that needs it.
        .and_then(|loaded| {
            loaded.classes()?;
            Ok(loaded)
        })
        .map_err(|err| thrown("board", format!("{err:#}")))?;
    session.read(vec![loaded.saved.clone()]);
    Ok(Board::new(session, loaded, None))
}

impl Board {
    fn new(session: &Rc<Session>, loaded: Loaded, drafted: Option<draft::Model>) -> Self {
        Self(Rc::new(Open {
            session: Rc::clone(session),
            loaded,
            summary: OnceCell::new(),
            unrouted: OnceCell::new(),
            findings: OnceCell::new(),
            drafted,
        }))
    }

    /// The same project with the model of a draft in place of the board.
    pub(super) fn with_draft(&self, draft: &draft::Model) -> anyhow::Result<Self> {
        let loaded = self.0.loaded.with_draft(draft)?;
        Ok(Self::new(&self.0.session, loaded, Some(draft.clone())))
    }

    /// The share that is left of some seconds from now on, or of the time of
    /// the script but for the last ones when that is less.
    pub fn time_for(&self, seconds: f64) -> impl Fn() -> f64 + Sync {
        const LAST: f64 = 2.0;
        let clock = self.0.session.clock;
        let whole = seconds.min(clock.left().as_secs_f64() - LAST);
        let end = clock.elapsed().as_secs_f64() + whole;
        move || {
            if whole > 0.0 {
                (end - clock.elapsed().as_secs_f64()).max(0.0) / whole
            } else {
                0.0
            }
        }
    }

    fn draft(&self, args: impl FnOnce(&Self) -> anyhow::Result<DraftArgs>) -> Fallible<Draft> {
        if self.0.drafted.is_some() {
            return Err(thrown(
                "Board.draft",
                "this board is a draft already; copy the draft instead: let other = d;",
            ));
        }
        args(self)
            .and_then(|args| Draft::new(self.clone(), args))
            .map_err(|err| thrown("Board.draft", format!("{err:#}")))
    }

    pub(super) fn cwd(&self) -> &std::path::Path {
        self.0.session.cwd()
    }

    pub(super) fn scratch(&self) -> &ScratchDir {
        &self.0.session.scratch
    }

    /// How far a long calculation is.
    pub(super) fn progress(&self, text: &str) {
        self.0.session.progress(text);
    }

    pub(super) fn clock(&self) -> Clock {
        self.0.session.clock
    }

    pub(super) fn loaded(&self) -> &Loaded {
        &self.0.loaded
    }

    /// A draft without changes, for what a board and a draft are both asked.
    pub(super) fn model(&self) -> draft::Model {
        let loaded = self.loaded();
        draft::Model::new(Arc::clone(&loaded.board), Arc::clone(&loaded.rules))
    }

    pub(super) fn geometry(&self) -> &Arc<BoardGeometry> {
        &self.0.loaded.board
    }

    /// The board with its pours as they would be filled now where a draft
    /// changes them, and the names of those.
    pub(super) fn refilled(&self) -> Refilled {
        match &self.0.drafted {
            Some(draft) => draft.refilled(),
            None => Refilled {
                board: Arc::clone(self.geometry()),
                pours: Vec::new(),
            },
        }
    }

    /// What `work` answers, as a script value. A failure is thrown like that
    /// of a tool, under the name `Board.member`.
    pub(super) fn answer(
        &self,
        member: &str,
        work: impl FnOnce() -> anyhow::Result<Value>,
    ) -> Fallible<Dynamic> {
        let name = format!("Board.{member}");
        match work() {
            Ok(value) => dynamic(&name, value),
            Err(err) => Err(thrown(&name, format!("{err:#}"))),
        }
    }

    /// What KiCad says about `draft` and not about this board.
    pub(super) fn verify(&self, draft: &draft::Model) -> anyhow::Result<Value> {
        self.unchanged()?;
        let known = self.0.findings.get();
        let (before, value) = commands::verify_draft(&self.0.loaded, draft, known)?;
        self.unchanged()?;
        let _ = self.0.findings.set(before);
        Ok(value)
    }

    /// Move `draft` into the KiCad that has this board open.
    pub(super) fn apply(&self, draft: &draft::Model, args: Map) -> anyhow::Result<Value> {
        self.unchanged()?;
        let options = self.args(args, &[])?;
        let known = self.0.findings.get().map(|own| own.violations.as_slice());
        let cwd = self.0.session.cwd();
        kicad::apply_draft(cwd, &self.0.loaded, draft, &options, known)
    }

    /// KiCad reads the files as they are now, so its answer is about this
    /// board only while nothing was saved.
    pub(super) fn unchanged(&self) -> anyhow::Result<()> {
        anyhow::ensure!(
            !self.0.loaded.stale(),
            "the board was saved after this script opened it; open it again with board()"
        );
        Ok(())
    }

    /// The arguments of a tool from the map given to a method. `lists` names
    /// the keys that hold several values.
    pub(super) fn args<T: DeserializeOwned>(&self, args: Map, lists: &[&str]) -> anyhow::Result<T> {
        let value =
            convert::from_script(&self.0.session, args.into()).map_err(anyhow::Error::msg)?;
        let Value::Object(mut object) = value else {
            unreachable!("a map converts to an object");
        };
        for key in ["cwd", "input", "board"] {
            if object.contains_key(key) {
                anyhow::bail!(
                    "{key} is set already: the board is open. Open another with board(path)"
                );
            }
        }
        as_tool_arguments(&mut object, lists)?;
        Ok(serde_json::from_value(Value::Object(object))?)
    }

    /// An array of a script as data, with every entry of one kind.
    pub(super) fn list<T: DeserializeOwned>(&self, list: Array) -> anyhow::Result<Vec<T>> {
        self.read(list.into())
    }

    /// A script value as data, for arguments that no tool has.
    pub(super) fn read<T: DeserializeOwned>(&self, value: Dynamic) -> anyhow::Result<T> {
        let value = convert::from_script(&self.0.session, value).map_err(anyhow::Error::msg)?;
        Ok(serde_json::from_value(value)?)
    }

    fn summary(&self, key: &str) -> Fallible<Dynamic> {
        if self.0.summary.get().is_none() {
            let map = dynamic("Board", board_summary(self.geometry()))?;
            let _ = self.0.summary.set(map.cast::<Map>());
        }
        let summary = self.0.summary.get().expect("just set");
        Ok(summary.get(key).cloned().unwrap_or(Dynamic::UNIT))
    }

    fn pad(&self, reference: &str, number: &str) -> Fallible<Dynamic> {
        self.answer("pad", || Ok(find_pad(self.geometry(), reference, number)?))
    }

    fn shapes(&self, filter: Map) -> Fallible<Array> {
        /// The keys of the filter map.
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Keys {
            source: Option<Vec<String>>,
            layer: Option<Vec<String>>,
            net: Option<Vec<String>>,
            r#ref: Option<Vec<String>>,
            window: Option<String>,
            blocks: Option<bool>,
        }
        let select = || -> anyhow::Result<Vec<usize>> {
            let keys: Keys = self.args(filter, &["source", "layer", "net", "ref"])?;
            let filter = ShapeFilter {
                sources: keys.source,
                layers: keys.layer,
                nets: keys.net,
                references: keys.r#ref,
                window: keys.window.as_deref().map(parse_window).transpose()?,
                blocks: keys.blocks,
            };
            Ok(select_shapes(self.geometry(), &filter)?)
        };
        let found = select().map_err(|err| thrown("Board.shapes", format!("{err:#}")))?;
        Ok(found
            .into_iter()
            .map(|index| {
                Dynamic::from(Shape {
                    board: Arc::clone(self.geometry()),
                    index,
                })
            })
            .collect())
    }

    fn escape(&self, reference: &str, pad: Option<&str>, args: Map) -> Fallible<Dynamic> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Keys {
            width: Option<f64>,
            /// A map, or a point would be read as a size.
            #[serde(default)]
            via: serde_json::Map<String, Value>,
            via_in_pad: Option<bool>,
            layers: Option<Names>,
            distance: Option<f64>,
        }
        self.answer("escape", || {
            let keys: Keys = self.read(args.into())?;
            let via: ViaSize = serde_json::from_value(keys.via.into())?;
            let usual = EscapeOptions::default();
            let options = EscapeOptions {
                width: keys.width,
                diameter: via.diameter,
                drill: via.drill,
                via_in_pad: keys.via_in_pad.unwrap_or(usual.via_in_pad),
                layers: keys.layers.map(Names::all),
                distance: keys.distance.unwrap_or(usual.distance),
            };
            let (board, rules) = (self.geometry(), &self.0.loaded.rules);
            Ok(match pad {
                Some(pad) => escape_pad(board, rules, (reference, pad), &options)?,
                None => escape_part(board, rules, reference, &options)?,
            })
        })
    }

    fn nearest(&self, net: &str, from: Dynamic, args: Map) -> Fallible<Dynamic> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Keys {
            layer: Option<Names>,
            source: Option<Names>,
            count: Option<usize>,
        }
        self.answer("nearest", || {
            let from = point_from_json(&self.read(from)?)?;
            let keys: Keys = self.read(args.into())?;
            let options = NearestOptions {
                layers: keys.layer.map(Names::all),
                sources: keys.source.map(Names::all),
                count: keys.count.unwrap_or(NearestOptions::default().count),
            };
            Ok(nearest_json(self.geometry(), net, from, &options)?.into())
        })
    }

    fn is_occupied(&self, at: Dynamic, args: Map) -> Fallible<Dynamic> {
        self.answer("is_occupied", || {
            let at = convert::to_json(&at).map_err(anyhow::Error::msg)?;
            let at = point_from_json(&at)?;
            let mut args = args;
            args.insert("x".into(), at.x.into());
            args.insert("y".into(), at.y.into());
            commands::is_occupied(&self.0.loaded, self.args(args, &["layer"])?)
        })
    }

    fn distance(&self, from: &str, to: &str, mut args: Map) -> Fallible<Dynamic> {
        self.answer("distance", || {
            args.insert("symbol1".into(), from.into());
            args.insert("symbol2".into(), to.into());
            let report = commands::distance(&self.0.loaded, &self.args(args, &[])?)?;
            Ok(distance_json(&report))
        })
    }

    /// The PNG of `geometry dump`. It is drawn at the size a reply has,
    /// unless `output` asks for a file.
    fn picture(&self, args: Map) -> Fallible<Dynamic> {
        self.draw(args, None, false)
            .map_err(|err| thrown("Board.picture", format!("{err:#}")))
    }

    /// The picture, with `draft` on it. Its changes set the window when the
    /// arguments do not. `before` adds the board without it.
    pub(super) fn draw(
        &self,
        mut args: Map,
        draft: Option<DraftPicture>,
        before: bool,
    ) -> anyhow::Result<Dynamic> {
        let session = &self.0.session;
        if args.contains_key("format") {
            anyhow::bail!("a picture is always a PNG; leave out format");
        }
        let asked = args.remove("via_places");
        let layers = args.remove("layers");
        anyhow::ensure!(
            layers.is_none() || !args.contains_key("layer"),
            "give layer for one picture, or layers for one of each"
        );
        let layers: Option<Names> = layers.map(|layers| self.read(layers)).transpose()?;
        args.insert("format".into(), "png".into());
        args.entry("output".into()).or_insert("inline".into());
        let mut args: commands::DumpArgs =
            self.args(args, &["layer", "net", "highlight", "mark"])?;
        let window = args.window.take();
        let window = match (window, draft) {
            (Some(text), _) => Some(parse_window(&text)?),
            (None, Some(shown)) => shown.draft.window(None, shown.attempts)?,
            (None, None) => None,
        };
        let own = self.model();
        let model = draft.map_or(&own, |shown| shown.draft);
        let places = match asked {
            Some(asked) => via_places::for_picture(self, model, asked)?,
            None => None,
        };
        let draft = match &places {
            Some(places) => Some(DraftPicture {
                draft: model,
                attempts: draft.is_some_and(|shown| shown.attempts),
                via_places: Some(places),
                by_net: false,
            }),
            None => draft,
        };
        let shown = Shown {
            draft,
            layers: layers.map_or_else(Vec::new, Names::all),
            before,
        };
        let Outcome { product, .. } =
            commands::dump(session.cwd(), &self.0.loaded, window, args, shown)?;
        convert::into_script(session, product).map_err(anyhow::Error::msg)
    }

    fn unrouted(&self) -> Fallible<Dynamic> {
        if let Some(known) = self.0.unrouted.get() {
            return Ok(known.clone());
        }
        let answer = self.answer("unrouted", || {
            anyhow::ensure!(
                self.0.drafted.is_none(),
                "KiCad does not have the draft in its file; use verify() of the draft"
            );
            self.unchanged()?;
            let value = commands::unrouted_of(&self.0.loaded.saved.path)?;
            self.unchanged()?;
            Ok(value)
        })?;
        Ok(self.0.unrouted.get_or_init(|| answer).clone())
    }
}

impl Shape {
    fn get(&self) -> &domain::Shape {
        &self.board.shapes[self.index]
    }

    /// What it is part of in the board file, when that is a track or via.
    fn copper(&self) -> Option<&domain::CopperItem> {
        self.board.copper_with(self.index)
    }

    /// The box of the occupied area.
    fn window(&self) -> Window {
        self.board.shape_window(self.index).occupied
    }

    /// The shape as `geometry_dump` prints it, with its layer.
    pub fn to_map(&self) -> Result<Dynamic, String> {
        let value = shape_map(self.get()).map_err(|err| err.to_string())?;
        rhai::serde::to_dynamic(value).map_err(|err| err.to_string())
    }

    /// `pad R1.2 SIG F.Cu at 21.0,20.0`, for `print`.
    fn describe(&self) -> String {
        let shape = self.get();
        let mut text = shape.source.as_str().to_string();
        match (&shape.reference, &shape.pad) {
            (Some(reference), Some(pad)) => text.push_str(&format!(" {reference}.{pad}")),
            (Some(reference), None) => text.push_str(&format!(" {reference}")),
            _ => {}
        }
        if let Some(net) = &shape.net {
            text.push_str(&format!(" {net}"));
        }
        let centre = self.window().center();
        text.push_str(&format!(
            " {} at {:.3},{:.3}",
            shape.layer, centre.x, centre.y
        ));
        text
    }
}

/// The error a failed member throws, shaped like that of a tool.
pub(super) fn thrown(name: &str, message: impl std::fmt::Display) -> Box<EvalAltResult> {
    tools::thrown(name, 1, &message.to_string(), "", Position::NONE)
}

pub(super) fn dynamic(name: &str, value: Value) -> Fallible<Dynamic> {
    rhai::serde::to_dynamic(value).map_err(|err| thrown(name, err))
}

fn outline(name: &str, outline: &domain::Outline) -> Fallible<Dynamic> {
    match outline_map(outline) {
        Ok(value) => dynamic(name, value),
        Err(err) => Err(thrown(name, err)),
    }
}

/// A window map as the text that the tools read, or that text itself.
pub(super) fn window_text(value: &Value) -> anyhow::Result<String> {
    if let Some(text) = value.as_str() {
        return Ok(text.into());
    }
    let side = |key: &str| {
        value[key]
            .as_f64()
            .ok_or_else(|| anyhow::anyhow!("a window map has xMin, xMax, yMin, and yMax"))
    };
    Ok(format!(
        "{}-{}x{}-{}",
        side("xMin")?,
        side("xMax")?,
        side("yMin")?,
        side("yMax")?
    ))
}

/// Write the values a script has at hand the way the tools read them: a point
/// as `X,Y`, a window map and a size as their text, a number as a distance,
/// and one name or mark as a list of one under the keys in `lists`. A value of another kind is
/// left for the argument struct to refuse.
fn as_tool_arguments(
    object: &mut serde_json::Map<String, Value>,
    lists: &[&str],
) -> anyhow::Result<()> {
    let point = |value: &mut Value| -> anyhow::Result<()> {
        if !value.is_string() {
            let at = point_from_json(value)?;
            *value = json!(format!("{},{}", at.x, at.y));
        }
        Ok(())
    };
    for key in ["via", "near"] {
        if let Some(value) = object.get_mut(key) {
            point(value)?;
        }
    }
    if let Some(Value::Array(corners)) = object.get_mut("track") {
        corners.iter_mut().try_for_each(point)?;
    }
    if let Some(value) = object.get_mut("size") {
        if let Some([width, height]) = value.as_array().map(Vec::as_slice) {
            *value = json!(format!("{width}x{height}"));
        }
    }
    if let Some(value @ Value::Number(_)) = object.get_mut("neighbours_dist") {
        *value = json!(value.to_string());
    }
    if let Some(value @ Value::Object(_)) = object.get_mut("window") {
        *value = json!(window_text(value)?);
    }
    for key in lists {
        if let Some(value @ (Value::String(_) | Value::Object(_))) = object.get_mut(*key) {
            *value = json!([value]);
        }
    }
    Ok(())
}

//! The `SchematicDraft` type in scripts: what belongs on the sheets, step by
//! step. Only `apply` writes to the files of the project.

pub use pcbcraft_application::schematic::Draft as Model;
use pcbcraft_application::schematic::Step;
use rhai::{Array, Dynamic, Map, INT};
use serde::Deserialize;
use serde_json::{json, Value};

use crate::commands::kicad::{apply_schematic_draft, kicad_for};

use super::api::Registrar;
use super::board::{dynamic, thrown};
use super::schematic::Schematic;
use super::{convert, Fallible};

/// Assigning a draft to another variable copies it, like any script value.
#[derive(Clone)]
pub struct SchematicDraft {
    schematic: Schematic,
    model: Model,
}

pub fn register(registrar: &mut Registrar) {
    const TYPE: &str = "SchematicDraft";
    registrar.type_::<SchematicDraft>(TYPE);
    // The steps that begin with a name, by the key of it.
    for (kind, key) in [
        ("sheet", "name"),
        ("group", "name"),
        ("place", "ref"),
        ("move", "ref"),
        ("set", "ref"),
        ("delete", "ref"),
        ("text", "text"),
        ("set_text", "id"),
    ] {
        registrar.method(
            TYPE,
            kind,
            move |draft: &mut SchematicDraft, name: &str, args: Map| {
                draft.step(kind, &[(key, name.into())], args)
            },
        );
    }
    registrar.method(
        TYPE,
        "refresh_symbol",
        |draft: &mut SchematicDraft, name: &str| draft.refresh_symbol(name, Map::new()),
    );
    registrar.method(
        TYPE,
        "refresh_symbol",
        |draft: &mut SchematicDraft, name: &str, args: Map| draft.refresh_symbol(name, args),
    );
    for kind in ["clear", "sweep"] {
        registrar.method(
            TYPE,
            kind,
            move |draft: &mut SchematicDraft, sheet: &str| {
                draft.step(kind, &[("sheet", sheet.into())], Map::new())
            },
        );
    }
    registrar.method(TYPE, "sweep", |draft: &mut SchematicDraft| {
        draft.step("sweep", &[], Map::new())
    });
    registrar.method(TYPE, "clear", |draft: &mut SchematicDraft, args: Map| {
        draft.step("clear", &[], args)
    });
    // Those that need nothing else.
    for (kind, key) in [
        ("sheet", "name"),
        ("group", "name"),
        ("variant", "name"),
        ("delete", "ref"),
    ] {
        registrar.method(TYPE, kind, move |draft: &mut SchematicDraft, name: &str| {
            draft.step(kind, &[(key, name.into())], Map::new())
        });
    }
    for kind in ["net", "power"] {
        registrar.method(
            TYPE,
            kind,
            move |draft: &mut SchematicDraft, name: &str, pins: Dynamic| {
                let named = [("name", name.into()), ("pins", list(kind, pins)?)];
                draft.step(kind, &named, Map::new())
            },
        );
        registrar.method(
            TYPE,
            kind,
            move |draft: &mut SchematicDraft, name: &str, pins: Dynamic, args: Map| {
                let named = [("name", name.into()), ("pins", list(kind, pins)?)];
                draft.step(kind, &named, args)
            },
        );
    }
    for kind in ["connect", "source", "disconnect", "no_connect"] {
        registrar.method(
            TYPE,
            kind,
            move |draft: &mut SchematicDraft, pins: Dynamic| {
                draft.step(kind, &[("pins", list(kind, pins)?)], Map::new())
            },
        );
    }
    registrar.method(
        TYPE,
        "connect",
        |draft: &mut SchematicDraft, one: &str, other: &str| {
            draft.step("connect", &[("pins", json!([one, other]))], Map::new())
        },
    );
    registrar.method(
        TYPE,
        "connect",
        |draft: &mut SchematicDraft, pins: Array, args: Map| {
            let pins = list("connect", pins.into())?;
            draft.step("connect", &[("pins", pins)], args)
        },
    );
    registrar.method(
        TYPE,
        "undo",
        |draft: &mut SchematicDraft| -> Fallible<Dynamic> {
            let undone = draft.model.undo();
            let undone = undone.map_err(|err| thrown("SchematicDraft.undo", format!("{err:#}")))?;
            Ok(undone.map_or(Dynamic::UNIT, |id| INT::from(id).into()))
        },
    );
    registrar.method(
        TYPE,
        "remove",
        |draft: &mut SchematicDraft, id: INT| -> Fallible<()> {
            let id = u32::try_from(id).unwrap_or(0);
            let removed = draft.model.remove(id);
            removed.map_err(|err| thrown("SchematicDraft.remove", format!("{err:#}")))
        },
    );
    registrar.method(TYPE, "items", |draft: &mut SchematicDraft| {
        dynamic("SchematicDraft.items", draft.model.items().into())
    });
    registrar.method(TYPE, "summary", |draft: &mut SchematicDraft| {
        dynamic("SchematicDraft.summary", draft.model.summary())
    });
    registrar.method(TYPE, "report", |draft: &mut SchematicDraft| {
        draft.model.report()
    });
    registrar.method(TYPE, "picture", |draft: &mut SchematicDraft| {
        draft.picture(Map::new())
    });
    registrar.method(TYPE, "picture", |draft: &mut SchematicDraft, args: Map| {
        draft.picture(args)
    });
    registrar.method(
        TYPE,
        "verify",
        |draft: &mut SchematicDraft| -> Fallible<Dynamic> {
            const MEMBER: &str = "SchematicDraft.verify";
            let main = draft.schematic.main();
            let value = draft.model.verify(&kicad_for(main), main);
            dynamic(
                MEMBER,
                value.map_err(|err| thrown(MEMBER, format!("{err:#}")))?,
            )
        },
    );
    registrar.method(TYPE, "apply", |draft: &mut SchematicDraft| {
        draft.apply(Map::new())
    });
    registrar.method(TYPE, "apply", |draft: &mut SchematicDraft, args: Map| {
        draft.apply(args)
    });
    registrar.method(TYPE, "as_schematic", |draft: &mut SchematicDraft| {
        draft.schematic.with_draft(&draft.model)
    });
}

/// One pin, or a list of them, as a list.
fn list(kind: &str, pins: Dynamic) -> Fallible<Value> {
    if pins.is_string() {
        return Ok(json!([pins.into_string().unwrap_or_default()]));
    }
    if pins.is_array() {
        return convert::to_json(&pins).map_err(|err| wrong(kind, err));
    }
    Err(wrong(
        kind,
        "pins are texts such as \"U1.7\", or a list of them",
    ))
}

fn wrong(kind: &str, message: impl std::fmt::Display) -> Box<rhai::EvalAltResult> {
    thrown(&format!("SchematicDraft.{kind}"), message)
}

impl SchematicDraft {
    pub(super) fn new(schematic: Schematic, model: Model) -> Self {
        Self { schematic, model }
    }

    /// Adds the step that `named` and the keys of `args` describe.
    fn step(&mut self, kind: &str, named: &[(&str, Value)], args: Map) -> Fallible<Dynamic> {
        let add = || -> anyhow::Result<Value> {
            let mut step = json!({ "kind": kind });
            for (key, value) in named {
                step[key] = value.clone();
            }
            if let Value::Object(args) =
                convert::to_json(&args.into()).map_err(anyhow::Error::msg)?
            {
                for (key, value) in args {
                    anyhow::ensure!(step.get(&key).is_none(), "{key} is given twice");
                    step[key] = value;
                }
            }
            self.model.add(Step::deserialize(step)?)
        };
        let answer = add().map_err(|err| wrong(kind, format!("{err:#}")))?;
        dynamic(&format!("SchematicDraft.{kind}"), answer)
    }

    /// A `set` with nothing else in it.
    fn refresh_symbol(&mut self, name: &str, args: Map) -> Fallible<Dynamic> {
        let named = [("ref", name.into()), ("refresh", true.into())];
        self.step("set", &named, args)
    }

    /// What it is as data: its steps.
    pub(super) fn to_items(&self) -> Result<Dynamic, String> {
        rhai::serde::to_dynamic(self.model.items()).map_err(|err| err.to_string())
    }

    fn apply(&mut self, args: Map) -> Fallible<Dynamic> {
        let apply = || -> anyhow::Result<Value> {
            let options = convert::to_json(&args.into()).map_err(anyhow::Error::msg)?;
            let options = serde_json::from_value(options)?;
            let (cwd, main) = (self.schematic.cwd(), self.schematic.main());
            apply_schematic_draft(cwd, main, &mut self.model, &options)
        };
        let value = apply().map_err(|err| wrong("apply", format!("{err:#}")))?;
        dynamic("SchematicDraft.apply", value)
    }

    fn picture(&self, args: Map) -> Fallible<Dynamic> {
        let main = self.schematic.main();
        let files = kicad_for(main);
        let draw = self.schematic.draw(
            args,
            |show| self.model.view(show),
            || self.model.trial(&files, main),
        );
        draw.map_err(|err| wrong("picture", format!("{err:#}")))
    }
}

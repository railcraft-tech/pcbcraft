//! The `Schematic` type in scripts: the sheets of a project as they were when
//! the script opened them.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use pcbcraft_application::ports::{SchematicFiles, SchematicTrial};
use pcbcraft_application::schematic::{Basis, Show, View};
use rhai::{Array, Dynamic, Map};
use serde_json::Value;

use crate::commands::kicad::kicad_for;
use crate::commands::schematic as commands;

use super::api::Registrar;
use super::board::{dynamic, thrown};
use super::circuit::Circuit;
use super::schematic_draft::{Model, SchematicDraft};
use super::values::Image;
use super::{convert, Fallible, Session};

/// The schematic as it was when the script opened it. Copies share it.
#[derive(Clone)]
pub struct Schematic(Rc<Open>);

struct Open {
    session: Rc<Session>,
    /// The file of the main sheet.
    main: PathBuf,
    basis: Rc<Basis>,
    /// The draft that it shows, which the files do not have.
    draft: Option<Model>,
}

/// A list of what there is, and a question about one thing by its name.
type List = fn(&Basis) -> Value;
type Ask = fn(&Basis, &str) -> anyhow::Result<Value>;

pub fn register(registrar: &mut Registrar, session: &Rc<Session>) {
    registrar.type_::<Schematic>("Schematic");
    let opener = Rc::clone(session);
    registrar.function("schematic", move || open(&opener, None));
    let opener = Rc::clone(session);
    registrar.function("schematic", move |path: &str| open(&opener, Some(path)));

    registrar.getter("Schematic", "path", |own: &mut Schematic| -> String {
        own.0.main.display().to_string()
    });
    let lists: [(&str, List); 4] = [
        ("variants", |own| own.variants()),
        ("sheets", |own| own.sheets()),
        ("parts", |own| own.parts()),
        ("nets", |own| own.nets()),
    ];
    for (member, list) in lists {
        registrar.getter("Schematic", member, move |own: &mut Schematic| {
            own.answer(member, |basis| Ok(list(basis)))
        });
    }
    let one: [(&str, Ask); 6] = [
        ("part", |own, name| own.part(name)),
        ("pins", |own, name| own.pins(name)),
        ("net", |own, name| own.net(name)),
        ("symbol", Basis::symbol),
        ("find_symbol", Basis::find_symbol),
        ("find_footprint", Basis::find_footprint),
    ];
    for (member, ask) in one {
        registrar.method(
            "Schematic",
            member,
            move |own: &mut Schematic, name: &str| own.answer(member, |basis| ask(basis, name)),
        );
    }
    registrar.method("Schematic", "problems", |own: &mut Schematic| {
        own.answer("problems", |basis| Ok(basis.problems()))
    });
    registrar.method("Schematic", "picture", |own: &mut Schematic| {
        own.picture(Map::new())
    });
    registrar.method("Schematic", "picture", |own: &mut Schematic, args: Map| {
        own.picture(args)
    });
    registrar.method(
        "Schematic",
        "circuit",
        |own: &mut Schematic, refs: Array| own.circuit(refs, Map::new()),
    );
    registrar.method(
        "Schematic",
        "circuit",
        |own: &mut Schematic, refs: Array, args: Map| own.circuit(refs, args),
    );
    registrar.method("Schematic", "draft", |own: &mut Schematic| own.draft());
}

fn open(session: &Rc<Session>, path: Option<&str>) -> Fallible<Schematic> {
    let opened = commands::open(session.cwd(), path.map(Path::new))
        .map_err(|err| thrown("schematic", format!("{err:#}")))?;
    session.read(vec![opened.saved]);
    Ok(Schematic(Rc::new(Open {
        session: Rc::clone(session),
        main: opened.main,
        basis: opened.basis,
        draft: None,
    })))
}

impl Schematic {
    pub(super) fn main(&self) -> &Path {
        &self.0.main
    }

    pub(super) fn cwd(&self) -> &Path {
        self.0.session.cwd()
    }

    /// The same project with a draft in it.
    pub(super) fn with_draft(&self, draft: &Model) -> Self {
        Self(Rc::new(Open {
            session: Rc::clone(&self.0.session),
            main: self.0.main.clone(),
            basis: Rc::new(draft.as_basis()),
            draft: Some(draft.clone()),
        }))
    }

    fn answer(
        &self,
        member: &str,
        ask: impl FnOnce(&Basis) -> anyhow::Result<Value>,
    ) -> Fallible<Dynamic> {
        let name = format!("Schematic.{member}");
        let value = ask(&self.0.basis).map_err(|err| thrown(&name, format!("{err:#}")))?;
        dynamic(&name, value)
    }

    fn circuit(&self, refs: Array, args: Map) -> Fallible<Circuit> {
        Circuit::taken(&self.0.session, &self.0.basis, refs, args)
            .map_err(|err| thrown("Schematic.circuit", format!("{err:#}")))
    }

    fn draft(&self) -> Fallible<SchematicDraft> {
        if self.0.draft.is_some() {
            return Err(thrown(
                "Schematic.draft",
                "this schematic is a draft already; copy the draft instead: let other = d;",
            ));
        }
        let main = self.main();
        let can_change = kicad_for(main).can_change(main, &self.0.basis.schematic);
        can_change.map_err(|err| thrown("Schematic.draft", format!("{err:#}")))?;
        let model = Model::new(Rc::clone(&self.0.basis));
        Ok(SchematicDraft::new(self.clone(), model))
    }

    fn picture(&self, args: Map) -> Fallible<Dynamic> {
        let files = kicad_for(self.main());
        let draw = self.draw(
            args,
            |show| self.0.basis.view(show),
            || match &self.0.draft {
                Some(draft) => draft.trial(&files, self.main()),
                None => self.0.basis.trial(&files, self.main()),
            },
        );
        draw.map_err(|err| thrown("Schematic.picture", format!("{err:#}")))
    }

    /// The picture that `args` ask for.
    pub(super) fn draw<'a>(
        &self,
        args: Map,
        view: impl FnOnce(&Show) -> anyhow::Result<View>,
        trial: impl FnOnce() -> anyhow::Result<&'a Arc<dyn SchematicTrial>>,
    ) -> anyhow::Result<Dynamic> {
        let args = convert::to_json(&args.into()).map_err(anyhow::Error::msg)?;
        let show: Show = serde_json::from_value(args)?;
        let view = view(&show)?;
        let (artifact, marks) = commands::picture(&**trial()?, view, show.grid)?;
        let session = &self.0.session;
        let spent = session.charge(artifact.bytes.len());
        spent.map_err(anyhow::Error::msg)?;
        Ok(Dynamic::from(Image { artifact, marks }))
    }
}

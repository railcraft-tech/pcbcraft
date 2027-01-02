//! The `Circuit` and `Transient` types in scripts: a few parts that ngspice
//! calculates, and what comes out.

use std::rc::Rc;
use std::time::Duration;

use pcbcraft_application::chart::{self, ChartArgs};
use pcbcraft_application::circuit::{
    measure, Circuit as Model, Ends, Known, PartKind, Transient as Curves,
};
use pcbcraft_application::schematic::Basis;
use pcbcraft_domain::chart::Chart;
use pcbcraft_render::chart_png;
use pcbcraft_simulators::Ngspice;
use rhai::{Array, Dynamic, Map, FLOAT, INT};
use serde::de::DeserializeOwned;
use serde::Deserialize;
use serde_json::Value;

use crate::commands::output::{Artifact, MediaType};
use crate::commands::programs;

use super::api::Registrar;
use super::board::{dynamic, thrown};
use super::values::Image;
use super::{convert, Fallible, Session};

/// Assigning a circuit to another variable copies it, like any script value.
#[derive(Clone)]
pub struct Circuit {
    session: Rc<Session>,
    model: Model,
}

/// Copies share the curves.
#[derive(Clone)]
pub struct Transient(Rc<Curves>);

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Options {
    ground: Option<String>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct TakenOptions {
    ground: Option<String>,
    /// What the parts are in use.
    #[serde(default)]
    real: Known,
}

pub fn register(registrar: &mut Registrar, session: &Rc<Session>) {
    const TYPE: &str = "Circuit";
    registrar.type_::<Circuit>(TYPE);
    let owner = Rc::clone(session);
    registrar.function("circuit", move || Circuit::empty(&owner, Map::new()));
    let owner = Rc::clone(session);
    registrar.function("circuit", move |args: Map| Circuit::empty(&owner, args));

    for kind in PartKind::ALL {
        registrar.method(
            TYPE,
            kind.name(),
            move |own: &mut Circuit, name: &str, nets: Dynamic, value: Dynamic| {
                let mut add = || -> anyhow::Result<()> {
                    let nets = Ends::read(kind, json_of(&nets)?)?;
                    own.model.add(kind, name, nets, json_of(&value)?)
                };
                add().map_err(|err| wrong(kind.name(), format!("{name}: {err:#}")))
            },
        );
    }
    registrar.method(
        TYPE,
        "set",
        |own: &mut Circuit, name: &str, changes: Map| -> Fallible<()> {
            let changes = arguments(changes.into());
            let set = changes.and_then(|changes| own.model.set(name, changes));
            set.map_err(|err| wrong("set", format!("{name}: {err:#}")))
        },
    );
    registrar.method(
        TYPE,
        "remove",
        |own: &mut Circuit, name: &str| -> Fallible<()> {
            let removed = own.model.remove(name);
            removed.map_err(|err| wrong("remove", format!("{err:#}")))
        },
    );
    registrar.method(
        TYPE,
        "without",
        |own: &mut Circuit, names: Array| -> Fallible<Circuit> {
            let names = arguments::<Vec<String>>(names.into());
            let model = names.and_then(|names| own.model.without(&names));
            let model = model.map_err(|err| wrong("without", format!("{err:#}")))?;
            Ok(Circuit {
                session: Rc::clone(&own.session),
                model,
            })
        },
    );
    registrar.method(
        TYPE,
        "disturb",
        |own: &mut Circuit, nets: Array, args: Map| -> Fallible<Dynamic> {
            let disturb = || {
                let [net, back] = arguments::<[String; 2]>(nets.into())?;
                own.model
                    .disturb_with([&net, &back], arguments(args.into())?)
            };
            let answer = disturb().map_err(|err| wrong("disturb", format!("{err:#}")))?;
            dynamic("Circuit.disturb", answer)
        },
    );
    registrar.getter(TYPE, "parts", |own: &mut Circuit| {
        dynamic("Circuit.parts", own.model.parts())
    });
    registrar.getter(TYPE, "nets", |own: &mut Circuit| -> Array {
        let nets = own.model.nets().into_iter();
        nets.map(|net| net.to_string().into()).collect()
    });
    registrar.method(TYPE, "gaps", |own: &mut Circuit| -> Array {
        own.model.gaps().into_iter().map(Dynamic::from).collect()
    });
    registrar.method(
        TYPE,
        "netlist",
        |own: &mut Circuit, args: Map| -> Fallible<String> {
            let netlist = arguments(args.into()).and_then(|args| own.model.netlist(&args));
            netlist.map_err(|err| wrong("netlist", format!("{err:#}")))
        },
    );
    registrar.method(
        TYPE,
        "transient",
        |own: &mut Circuit, args: Map| -> Fallible<Transient> {
            let result = own.run(args, |own, ngspice, args, limit| {
                let result = own.transient(ngspice, args, limit)?;
                let notes = measure::curve_notes(&result);
                Ok((result, notes))
            });
            let result = result.map_err(|err| wrong("transient", format!("{err:#}")))?;
            Ok(Transient(Rc::new(result)))
        },
    );
    registrar.method(
        TYPE,
        "impedance",
        |own: &mut Circuit, net: &str, args: Map| own.impedance(net, None, args),
    );
    registrar.method(
        TYPE,
        "impedance",
        |own: &mut Circuit, nets: Array, args: Map| {
            let pair = arguments::<[String; 2]>(nets.into());
            let [net, against] = pair.map_err(|err| wrong("impedance", format!("{err:#}")))?;
            own.impedance(&net, Some(&against), args)
        },
    );
    registrar.method(
        TYPE,
        "gain",
        |own: &mut Circuit, source: &str, net: &str, args: Map| -> Fallible<Dynamic> {
            let answer = own.run(args, |own, ngspice, args, limit| {
                let answer = own.gain(ngspice, source, net, args, limit)?;
                Ok((answer, own.bias_notes(ngspice, limit)?))
            });
            let answer = answer.map_err(|err| wrong("gain", format!("{err:#}")))?;
            dynamic("Circuit.gain", answer)
        },
    );
    register_transient(registrar, session);
    register_chart(registrar, session);
}

/// The function that draws any lines over each other.
fn register_chart(registrar: &mut Registrar, session: &Rc<Session>) {
    let draw = |session: &Session, lines: Array, args: Map| -> Fallible<Image> {
        let draw = || {
            let args: ChartArgs = arguments(args.into())?;
            picture(session, &chart::of_lines(json_of(&lines.into())?, &args)?)
        };
        draw().map_err(|err| thrown("chart", format!("{err:#}")))
    };
    let owner = Rc::clone(session);
    registrar.function("chart", move |lines: Array| draw(&owner, lines, Map::new()));
    let owner = Rc::clone(session);
    registrar.function("chart", move |lines: Array, args: Map| {
        draw(&owner, lines, args)
    });
}

fn picture(session: &Session, chart: &Chart) -> anyhow::Result<Image> {
    let bytes = chart_png(chart)?;
    session.charge(bytes.len()).map_err(anyhow::Error::msg)?;
    Ok(Image::new(Artifact {
        name: "chart.png".into(),
        media: MediaType::Png,
        bytes: bytes.into(),
        frame: None,
    }))
}

fn register_transient(registrar: &mut Registrar, session: &Rc<Session>) {
    const TYPE: &str = "Transient";
    registrar.type_::<Transient>(TYPE);
    registrar.getter(TYPE, "time", |own: &mut Transient| -> FLOAT { own.0.end() });
    registrar.method(TYPE, "signal", |own: &mut Transient, name: Dynamic| {
        own.summary(name, Map::new())
    });
    registrar.method(
        TYPE,
        "signal",
        |own: &mut Transient, name: Dynamic, window: Map| own.summary(name, window),
    );
    registrar.method(
        TYPE,
        "at",
        |own: &mut Transient, name: Dynamic, time: Dynamic| -> Fallible<FLOAT> {
            let ask = || measure::value_at(&own.0, &json_of(&name)?, &json_of(&time)?);
            ask().map_err(|err| thrown("Transient.at", format!("{err:#}")))
        },
    );
    registrar.method(
        TYPE,
        "crossings",
        |own: &mut Transient, name: Dynamic, level: Dynamic| {
            own.answer("crossings", |own| {
                measure::crossings(own, &json_of(&name)?, &json_of(&level)?)
            })
        },
    );
    registrar.method(
        TYPE,
        "energy",
        |own: &mut Transient, part: &str| -> Fallible<FLOAT> {
            let energy = measure::energy(&own.0, part);
            energy.map_err(|err| thrown("Transient.energy", format!("{err:#}")))
        },
    );
    registrar.method(TYPE, "points", |own: &mut Transient, name: Dynamic| {
        own.points(name, measure::POINTS)
    });
    registrar.method(
        TYPE,
        "points",
        |own: &mut Transient, name: Dynamic, count: INT| {
            own.points(name, usize::try_from(count).unwrap_or(0))
        },
    );
    let owner = Rc::clone(session);
    registrar.method(TYPE, "chart", move |own: &mut Transient, names: Dynamic| {
        own.chart(&owner, names, Map::new())
    });
    let owner = Rc::clone(session);
    registrar.method(
        TYPE,
        "chart",
        move |own: &mut Transient, names: Dynamic, args: Map| own.chart(&owner, names, args),
    );
}

fn wrong(member: &str, message: impl std::fmt::Display) -> Box<rhai::EvalAltResult> {
    thrown(&format!("Circuit.{member}"), message)
}

fn json_of(value: &Dynamic) -> anyhow::Result<Value> {
    convert::to_json(value).map_err(anyhow::Error::msg)
}

fn arguments<T: DeserializeOwned>(value: Dynamic) -> anyhow::Result<T> {
    Ok(serde_json::from_value(json_of(&value)?)?)
}

impl Circuit {
    fn empty(session: &Rc<Session>, args: Map) -> Fallible<Self> {
        let model = arguments(args.into())
            .and_then(|options: Options| Model::empty(options.ground.as_deref()));
        let model = model.map_err(|err| thrown("circuit", format!("{err:#}")))?;
        Ok(Self {
            session: Rc::clone(session),
            model,
        })
    }

    /// One with parts of a schematic.
    pub(super) fn taken(
        session: &Rc<Session>,
        basis: &Basis,
        references: Array,
        args: Map,
    ) -> anyhow::Result<Self> {
        let references: Vec<String> = arguments(references.into())?;
        let TakenOptions { ground, real } = arguments(args.into())?;
        let model = Model::from_schematic(basis, &references, &real, ground.as_deref())?;
        Ok(Self {
            session: Rc::clone(session),
            model,
        })
    }

    /// What it is as data: its parts.
    pub(super) fn to_parts(&self) -> Result<Dynamic, String> {
        rhai::serde::to_dynamic(self.model.parts()).map_err(|err| err.to_string())
    }

    /// Asks ngspice, and says what the circuit does not know. `ask` gives the answer
    /// with what else has to be said about it.
    fn run<A: DeserializeOwned, T>(
        &self,
        args: Map,
        ask: impl FnOnce(&Model, &Ngspice, &A, Duration) -> anyhow::Result<(T, Vec<String>)>,
    ) -> anyhow::Result<T> {
        let args = arguments(args.into())?;
        let ngspice = programs::ngspice(&self.session.scratch)?;
        let (answer, notes) = ask(&self.model, &ngspice, &args, self.session.clock.left())?;
        self.session.leaves_out(self.model.gaps());
        self.session.leaves_out(notes);
        Ok(answer)
    }

    fn impedance(&self, net: &str, against: Option<&str>, args: Map) -> Fallible<Dynamic> {
        let answer = self.run(args, |own, ngspice, args, limit| {
            let answer = own.impedance(ngspice, net, against, args, limit)?;
            Ok((answer, own.bias_notes(ngspice, limit)?))
        });
        let answer = answer.map_err(|err| wrong("impedance", format!("{err:#}")))?;
        dynamic("Circuit.impedance", answer)
    }
}

impl Transient {
    fn answer(
        &self,
        member: &str,
        ask: impl FnOnce(&Curves) -> anyhow::Result<Value>,
    ) -> Fallible<Dynamic> {
        let name = format!("Transient.{member}");
        let value = ask(&self.0).map_err(|err| thrown(&name, format!("{err:#}")))?;
        dynamic(&name, value)
    }

    fn summary(&self, name: Dynamic, window: Map) -> Fallible<Dynamic> {
        self.answer("signal", |own| {
            measure::summary(own, &json_of(&name)?, &arguments(window.into())?)
        })
    }

    fn points(&self, name: Dynamic, count: usize) -> Fallible<Dynamic> {
        self.answer("points", |own| {
            measure::points(own, &json_of(&name)?, count)
        })
    }

    fn chart(&self, session: &Session, names: Dynamic, args: Map) -> Fallible<Image> {
        let draw = || {
            let args = arguments(args.into())?;
            picture(session, &measure::chart(&self.0, &json_of(&names)?, &args)?)
        };
        draw().map_err(|err| thrown("Transient.chart", format!("{err:#}")))
    }
}

//! The methods of `Board` that ask a field solver: `impedance`, `current`, and
//! `heat` with Elmer, and `fields` with openEMS. `inductance` needs none.

use std::collections::BTreeSet;
use std::time::Duration;

use pcbcraft_application::field::{self, Plate};
use pcbcraft_application::ports::{BoardSource, FieldSolver};
use pcbcraft_domain::geometry::BoardFacts;
use pcbcraft_kicad::KiCad;
use pcbcraft_simulators::Elmer;
use rhai::{Array, Dynamic, Map};
use serde_json::Value;

use crate::commands::programs;

use super::api::Registrar;
use super::board::Board;
use super::Fallible;

/// Of the time that a script has left, for what comes after the solver.
const LAST: Duration = Duration::from_secs(2);

pub fn register(registrar: &mut Registrar) {
    registrar.method("Board", "impedance", |board: &mut Board, net: &str| {
        board.impedance(vec![net.to_string().into()], Map::new())
    });
    registrar.method(
        "Board",
        "impedance",
        |board: &mut Board, net: &str, args: Map| {
            board.impedance(vec![net.to_string().into()], args)
        },
    );
    registrar.method("Board", "impedance", |board: &mut Board, pair: Array| {
        board.impedance(pair, Map::new())
    });
    registrar.method(
        "Board",
        "impedance",
        |board: &mut Board, pair: Array, args: Map| board.impedance(pair, args),
    );
    registrar.method(
        "Board",
        "current",
        |board: &mut Board, net: &str, args: Map| {
            board.field("current", |plate, board, left| {
                let args: field::CurrentArgs = board.read(args.into())?;
                // The estimate of a server without Elmer is still one.
                let elmer = match args.is_estimate() {
                    true => None,
                    false => Some(elmer_or_hint(board)?),
                };
                let solver = elmer.as_ref().map(|own| own as &dyn FieldSolver);
                field::current(solver, plate, net, &args, left)
            })
        },
    );
    registrar.method(
        "Board",
        "inductance",
        |board: &mut Board, from: &str, net: &str| board.inductance(from, net, Map::new()),
    );
    registrar.method(
        "Board",
        "inductance",
        |board: &mut Board, from: &str, net: &str, args: Map| board.inductance(from, net, args),
    );
    registrar.method("Board", "heat", |board: &mut Board, parts: Map| {
        board.heat(parts, Map::new())
    });
    registrar.method(
        "Board",
        "heat",
        |board: &mut Board, parts: Map, args: Map| board.heat(parts, args),
    );
    registrar.method(
        "Board",
        "fields",
        |board: &mut Board, net: &str, args: Map| {
            board.field("fields", |plate, board, left| {
                let args = board.read(args.into())?;
                let openems = programs::openems(board.scratch())?;
                field::fields(&openems, plate, net, &args, left, &|text| {
                    board.progress(text)
                })
            })
        },
    );
}

/// Elmer for `current`, which can also do without it when somebody says so. It
/// does not by itself, because an estimate is not what was asked for.
fn elmer_or_hint(board: &Board) -> anyhow::Result<Elmer> {
    const HINT: &str = "With `estimate: true` the drop is estimated without it";
    let elmer = programs::installed_elmer(board.scratch());
    elmer.map_err(|err| anyhow::anyhow!("{err}. {HINT}"))
}

impl Board {
    fn impedance(&self, nets: Array, args: Map) -> Fallible<Dynamic> {
        self.field("impedance", |plate, board, left| {
            let nets: Vec<String> = board.read(nets.into())?;
            let (net, partner) = match &nets[..] {
                [net] => (net, None),
                [net, partner] => (net, Some(partner.as_str())),
                _ => anyhow::bail!("pass one net, or the two of a pair"),
            };
            let args = board.read(args.into())?;
            let elmer = programs::elmer(board.scratch())?;
            field::impedance(&elmer, plate, net, partner, &args, left)
        })
    }

    fn inductance(&self, from: &str, net: &str, args: Map) -> Fallible<Dynamic> {
        self.field("inductance", |plate, board, _| {
            let args = board.read(args.into())?;
            // A capacitor that nobody solders carries nothing.
            let parts = KiCad::from_env().footprints(&board.loaded().saved.path)?;
            let unfitted = parts.iter().filter(|own| own.is_unfitted);
            let unfitted: BTreeSet<String> = unfitted.map(|own| own.reference.clone()).collect();
            field::inductance(plate, from, net, &args, &unfitted)
        })
    }

    fn heat(&self, parts: Map, args: Map) -> Fallible<Dynamic> {
        self.field("heat", |plate, board, left| {
            let parts = board.read(parts.into())?;
            let args = board.read(args.into())?;
            let elmer = programs::elmer(board.scratch())?;
            field::heat(&elmer, plate, &parts, &args, left)
        })
    }

    /// Asks about the copper and what the file says about the layers.
    fn field(
        &self,
        member: &str,
        ask: impl FnOnce(Plate, &Self, field::Left) -> anyhow::Result<Value>,
    ) -> Fallible<Dynamic> {
        self.answer(member, || {
            let facts = KiCad::from_env().facts(&self.loaded().saved.path)?;
            let facts: &BoardFacts = &facts;
            let refilled = self.refilled();
            let plate = Plate {
                board: &refilled.board,
                facts,
                refilled: &refilled.pours,
            };
            let clock = self.clock();
            ask(plate, self, &|| clock.left().saturating_sub(LAST))
        })
    }
}

//! The methods of `Board` that ask a field solver: `impedance`, `current`, and
//! `heat` with Elmer, and `fields` with openEMS.

use std::time::Duration;

use pcbcraft_application::field::{self, Plate};
use pcbcraft_application::ports::BoardSource;
use pcbcraft_domain::geometry::BoardFacts;
use pcbcraft_kicad::KiCad;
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
                let args = board.read(args.into())?;
                let elmer = programs::elmer(board.scratch())?;
                field::current(&elmer, plate, net, &args, left)
            })
        },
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
                field::fields(&openems, plate, net, &args, left)
            })
        },
    );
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
            let plate = Plate {
                board: self.geometry(),
                facts,
            };
            let clock = self.clock();
            ask(plate, self, &|| clock.left().saturating_sub(LAST))
        })
    }
}

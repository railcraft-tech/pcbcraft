//! How warm the board gets under parts whose power is known.

use std::collections::BTreeMap;

use anyhow::{ensure, Result};
use pcbcraft_domain::circuit::Unit;
use pcbcraft_domain::field::{pad_spots, Heat};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{short, Air, Amount, Left, Plate, BOARD_BRICKS};
use crate::ports::FieldSolver;

#[derive(Debug, Default, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HeatArgs {
    #[serde(default)]
    ambient: Option<f64>,
    #[serde(default)]
    air: Option<f64>,
}

/// `parts` has the power of each part that gets warm.
pub fn heat(
    solver: &dyn FieldSolver,
    plate: Plate,
    parts: &BTreeMap<String, Amount>,
    args: &HeatArgs,
    left: Left,
) -> Result<Value> {
    ensure!(
        !parts.is_empty(),
        "name a part and its power, for example #{{ U1: 1.5 }}"
    );
    let air = Air::new(args.ambient, args.air)?;
    let stack = plate.stack()?;
    let mut spots = Vec::new();
    let mut ends = Vec::new();
    for (name, watts) in parts {
        let watts = watts.read(Unit::Watt)?;
        let shapes = plate.terminal(None, name, 0.0)?.shapes;
        let start = spots.len();
        spots.extend(pad_spots(plate.board, &stack, &shapes, watts));
        ends.push((name, watts, start..spots.len()));
    }
    let heat = Heat::new(plate.board, &stack, &spots, air.takes, BOARD_BRICKS);
    let values = solver.solve(&heat.question, left())?;
    let hottest = heat.hottest(&values).expect("the board has copper");
    let rows = ends.iter().map(|(name, watts, range)| {
        let (mean, most) = heat.at(&values, &spots[range.clone()]);
        let mut row = json!({
            "part": name,
            "watts": short(*watts),
            "celsius": short(air.ambient + most),
            "riseK": short(most),
            "meanRiseK": short(mean),
        });
        if ends.len() == 1 {
            row["kelvinPerWatt"] = json!(short(most / watts));
        }
        row
    });
    let rows: Vec<Value> = rows.collect();
    let mut gaps = plate.gaps(&stack, &[]);
    gaps.push(air.gap());
    gaps.push(
        "the parts themselves: all of the power goes into their pads, evenly by area. These are temperatures of the board; the chip is hotter by its power times the thermal resistance from junction to board".into(),
    );
    gaps.push("the heat of all other parts and of currents".into());
    Ok(json!({
        "watts": short(ends.iter().map(|own| own.1).sum()),
        "ambient": air.ambient,
        "riseK": short(hottest.kelvin),
        "hottest": plate.warm(&hottest, air.ambient),
        "parts": rows,
        "leftOut": gaps,
    }))
}

//! What a direct current does to the copper of a net: the drop, and the heat.

use std::collections::BTreeMap;

use anyhow::{ensure, Result};
use pcbcraft_domain::circuit::Unit;
use pcbcraft_domain::field::{Flow, FlowAnswer, Heat, Terminal};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{
    because_of_zones, short, Air, Amount, Left, Names, Plate, BOARD_BRICKS, COPPER_BRICKS,
};
use crate::ports::FieldSolver;

/// Copper gains so much of its resistance at 20 °C with each kelvin.
const WARMER: f64 = 0.0039;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CurrentArgs {
    from: Names,
    to: Sinks,
    #[serde(default)]
    amps: Option<Amount>,
    /// Without it the answer is only the drop.
    #[serde(default = "yes")]
    heat: bool,
    #[serde(default)]
    ambient: Option<f64>,
    #[serde(default)]
    air: Option<f64>,
}

fn yes() -> bool {
    true
}

/// Pads that share a current, or each with its own.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum Sinks {
    Names(Names),
    Each(BTreeMap<String, Amount>),
}

impl CurrentArgs {
    fn sinks(&self, plate: Plate, net: &str) -> Result<Vec<Terminal>> {
        let mut own = Vec::new();
        match &self.to {
            Sinks::Names(names) => {
                let names = names.all();
                let Some(amps) = &self.amps else {
                    anyhow::bail!("amps is missing: how much current goes through {net}");
                };
                let amps = amps.read(Unit::Ampere)? / names.len().max(1) as f64;
                for name in &names {
                    own.push(plate.terminal(Some(net), name, amps)?);
                }
            }
            Sinks::Each(each) => {
                ensure!(
                    self.amps.is_none(),
                    "to has a current for each pad already, so leave amps out"
                );
                for (name, amps) in each {
                    own.push(plate.terminal(Some(net), name, amps.read(Unit::Ampere)?)?);
                }
            }
        }
        ensure!(!own.is_empty(), "to names no pad");
        Ok(own)
    }
}

pub fn current(
    solver: &dyn FieldSolver,
    plate: Plate,
    net: &str,
    args: &CurrentArgs,
    left: Left,
) -> Result<Value> {
    plate.board.known_net(net)?;
    let air = Air::new(args.ambient, args.air)?;
    let stack = plate.stack()?;
    let to = args.sinks(plate, net)?;
    let mut from = Terminal {
        name: args.from.all().join(", "),
        shapes: Vec::new(),
        amps: 0.0,
    };
    for name in args.from.all() {
        from.shapes
            .extend(plate.terminal(Some(net), &name, 0.0)?.shapes);
    }
    ensure!(!from.shapes.is_empty(), "from names no pad");
    let gaps = plate.gaps(&stack, &[net]);
    let flow = Flow::new(plate.board, &stack, net, &from, &to, COPPER_BRICKS);
    let flow = flow.map_err(|err| because_of_zones(err, &gaps))?;
    let own = flow.answer(&solver.solve(&flow.question, left())?);

    let amps: f64 = to.iter().map(|sink| sink.amps).sum();
    let mut warm = None;
    if args.heat {
        let heat = Heat::new(plate.board, &stack, &own.spots, air.takes, BOARD_BRICKS);
        let values = solver.solve(&heat.question, left())?;
        let (mean, _) = heat.at(&values, &own.spots);
        let hottest = heat.hottest(&values).expect("the board has copper");
        warm = Some((grown(air.ambient, mean)?, hottest));
    }
    // Warm copper has more resistance, so all drops and the heat grow with it.
    let more = warm.as_ref().map_or(1.0, |(more, _)| *more);
    let mut answer = describe(plate, net, &from, &to, &own, more);
    if let Some((more, mut hottest)) = warm {
        hottest.kelvin *= more;
        answer["riseK"] = json!(short(hottest.kelvin));
        answer["hottest"] = plate.warm(&hottest, air.ambient);
    }
    if to.len() == 1 {
        answer["milliohms"] = json!(short(own.volts[0] * more / amps * 1e3));
    }
    answer["leftOut"] = json!(left_out(net, args.heat, air, gaps, &flow));
    Ok(answer)
}

/// How many times more than at 20 °C the resistance is, when the current that
/// gives a rise of `mean` there warms the copper.
fn grown(ambient: f64, mean: f64) -> Result<f64> {
    let own = (1.0 + WARMER * (ambient - 20.0)) / (1.0 - WARMER * mean);
    ensure!(
        own > 0.0 && own < 5.0,
        "the copper gets hotter without an end: at 20 °C the current would already warm it by {mean:.0} K"
    );
    Ok(own)
}

fn describe(
    plate: Plate,
    net: &str,
    from: &Terminal,
    to: &[Terminal],
    own: &FlowAnswer,
    more: f64,
) -> Value {
    let sinks = to.iter().zip(&own.volts).map(|(sink, volts)| {
        json!({
            "to": sink.name,
            "amps": short(sink.amps),
            "millivolts": short(volts * more * 1e3),
        })
    });
    let mut answer = json!({
        "net": net,
        "from": from.name,
        "amps": short(to.iter().map(|sink| sink.amps).sum()),
        "drops": sinks.collect::<Vec<_>>(),
        "watts": short(own.watts * more),
    });
    if let Some((at, layer, density)) = own.densest {
        answer["densest"] = json!({
            "at": [short(at.x), short(at.y)],
            "layer": plate.board.copper_layers[layer],
            "ampsPerMm2": short(density),
        });
    }
    if let Some((at, amps)) = own.hole {
        answer["vias"] = json!({
            "count": own.holes,
            "mostAmps": short(amps),
            "at": [short(at.x), short(at.y)],
        });
    }
    answer
}

fn left_out(net: &str, heat: bool, air: Air, mut gaps: Vec<String>, flow: &Flow) -> Vec<String> {
    gaps.push("assumed: 0.02 mm of copper in the holes".into());
    gaps.push(format!(
        "parts between two nets: this is the copper of {net} only, and the way back is another net"
    ));
    if heat {
        gaps.push(air.gap());
        gaps.push("the heat of parts and of other nets".into());
    } else {
        gaps.push("the heat: all numbers are for copper at 20 °C".into());
    }
    match flow.narrowest {
        Some(narrowest) if narrowest < flow.step * 2.0 => gaps.push(format!(
            "bends and ends of narrow tracks: the grid has cells of {} mm, and the narrowest track is {} mm wide",
            short(flow.step),
            short(narrowest)
        )),
        _ if flow.step > 0.25 => gaps.push(format!(
            "details of the copper smaller than {} mm",
            short(flow.step)
        )),
        _ => {}
    }
    gaps
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn warm_copper_has_more_resistance() {
        assert!((grown(20.0, 0.0).unwrap() - 1.0).abs() < 1e-12);
        let own = grown(20.0, 25.0).unwrap();
        // 1.108 times the power warms by 27.7 K, which gives 1.108 again.
        assert!((own - (1.0 + WARMER * 25.0 * own)).abs() < 1e-9, "{own}");
        let err = grown(25.0, 300.0).unwrap_err().to_string();
        assert!(err.contains("without an end"), "{err}");
    }
}

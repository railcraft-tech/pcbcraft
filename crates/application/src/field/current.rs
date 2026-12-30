//! What a direct current does to the copper of a net: the drop, and the heat.

use std::collections::BTreeMap;

use anyhow::{bail, ensure, Result};
use pcbcraft_domain::circuit::Unit;
use pcbcraft_domain::field::{
    Carried, Flow, FlowAnswer, FlowError, Heat, Spot, Stack, Terminal, Warm, Wires,
};
use pcbcraft_domain::geometry::Point;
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
    /// Resistors in place of the solver: at once, and less exact.
    #[serde(default)]
    estimate: bool,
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
    /// Whether it needs no solver.
    pub fn is_estimate(&self) -> bool {
        self.estimate
    }

    fn sinks(&self, plate: Plate, net: &str) -> Result<Vec<Terminal>> {
        let mut own = Vec::new();
        match &self.to {
            Sinks::Names(names) => {
                let names = names.all();
                let Some(amps) = &self.amps else {
                    bail!("amps is missing: how much current goes through {net}");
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

/// The drops of a net, and how warm it gets. Without a solver, and when the solver
/// fails, the drops are an estimate.
pub fn current(
    solver: Option<&dyn FieldSolver>,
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
        at: None,
    };
    for name in args.from.all() {
        from.shapes
            .extend(plate.terminal(Some(net), &name, 0.0)?.shapes);
    }
    ensure!(!from.shapes.is_empty(), "from names no pad");
    let is_source = |sink: &&Terminal| sink.shapes.iter().any(|own| from.shapes.contains(own));
    if let Some(sink) = to.iter().find(is_source) {
        bail!(
            "to has {}, and from has the same pad. A current goes from one pad to another",
            sink.name
        );
    }
    let mut gaps = plate.gaps(&stack, &[net]);
    let ask = Ask {
        plate,
        stack: &stack,
        net,
        from: &from,
        to: &to,
    };
    let copper = ask
        .copper(solver, left)
        .map_err(|err| because_of_zones(err, &gaps))?;

    gaps.push("assumed: 0.02 mm of copper in the holes".into());
    gaps.push(format!(
        "parts between two nets: this is the copper of {net} only, and the way back is another net"
    ));
    let mut warm = None;
    match solver {
        Some(solver) if args.heat && !copper.is_estimate => {
            match warmed(solver, plate, &stack, &copper.own.spots, air, left) {
                Ok((mean, hottest)) => {
                    warm = Some((grown(air.ambient, mean)?, hottest));
                    gaps.push(air.gap());
                    gaps.push("the heat of parts and of other nets".into());
                }
                // The drops are worth something without it.
                Err(err) => gaps.push(format!(
                    "the heat, because the solver failed at it: {err}. All numbers are for copper at 20 °C"
                )),
            }
        }
        _ => gaps.push("the heat: all numbers are for copper at 20 °C".into()),
    }
    gaps.extend(copper.gap);
    // Warm copper has more resistance, so all drops and the heat grow with it.
    let more = warm.as_ref().map_or(1.0, |(more, _)| *more);
    let mut answer = describe(plate, net, &from, &to, &copper.own, more);
    if let Some((more, mut hottest)) = warm {
        hottest.kelvin *= more;
        answer["riseK"] = json!(short(hottest.kelvin));
        answer["hottest"] = plate.warm(&hottest, air.ambient);
    }
    if to.len() == 1 {
        answer["milliohms"] = json!(short(copper.own.volts[0] * more / to[0].amps * 1e3));
    }
    if copper.is_estimate {
        answer["estimate"] = json!(true);
    }
    answer["leftOut"] = json!(gaps);
    Ok(answer)
}

/// Which current goes where.
struct Ask<'a> {
    plate: Plate<'a>,
    stack: &'a Stack,
    net: &'a str,
    from: &'a Terminal,
    to: &'a [Terminal],
}

/// What it does in the copper at 20 °C.
struct Copper {
    own: FlowAnswer,
    is_estimate: bool,
    /// What is not exact about it.
    gap: Option<String>,
}

impl Ask<'_> {
    fn copper(&self, solver: Option<&dyn FieldSolver>, left: Left) -> Result<Copper> {
        let wires = Wires::new(self.plate.board, self.stack, self.net);
        let carried = wires.carried(self.from, self.to);
        let Some(solver) = solver else {
            let Some(carried) = carried else {
                // Tells with names why there is no way.
                self.flow(None)?;
                bail!(
                    "no estimate for {}: its copper joins {} only where shapes hardly touch. Leave estimate out",
                    self.net,
                    self.from.name
                );
            };
            return Ok(self.estimate(&carried, None));
        };
        let flow = self.flow(carried.as_ref())?;
        match (solver.solve(&flow.question, left()), carried) {
            (Ok(values), _) => Ok(Copper {
                own: flow.answer(&values),
                is_estimate: false,
                gap: details(&flow),
            }),
            (Err(err), Some(carried)) => Ok(self.estimate(&carried, Some(err))),
            (Err(err), None) => Err(err),
        }
    }

    /// The question for the solver, of the copper that carries something. When
    /// that is not known, or not enough of it is left, of all copper of the net.
    fn flow(&self, carried: Option<&Carried>) -> Result<Flow, FlowError> {
        if let Some(carried) = carried {
            let ends: Vec<&Terminal> = [self.from].into_iter().chain(self.to).collect();
            let (board, ends) = carried.board(&ends);
            let (from, to) = (&ends[0], &ends[1..]);
            let own = Flow::new(&board, self.stack, self.net, from, to, COPPER_BRICKS);
            if own.is_ok() {
                return own;
            }
        }
        let board = self.plate.board;
        Flow::new(
            board,
            self.stack,
            self.net,
            self.from,
            self.to,
            COPPER_BRICKS,
        )
    }

    fn estimate(&self, carried: &Carried, failed: Option<anyhow::Error>) -> Copper {
        let mut gap = String::from(
            "the exact field: this is an estimate with a resistor for each piece of track and each via",
        );
        if carried.is_in_pour() {
            gap += ", and a coarse grid of them for the pours, which does not see all necks and thermal spokes, so it can be half as much again or half of it";
        }
        if let Some(err) = failed {
            gap = format!("{gap}, because the solver failed: {err}");
            if let Some(own) = carried.narrowest() {
                let place = |at: Point| format!("[{}, {}]", short(at.x), short(at.y));
                gap = format!(
                    "{gap}. The longest way for its width is the track on {} from {} to {}, {} mm wide and {} mm long, so look there first",
                    self.plate.board.copper_layers[own.layer],
                    place(own.from),
                    place(own.to),
                    short(own.width),
                    short(own.mm)
                );
            }
        }
        Copper {
            own: carried.answer(self.to),
            is_estimate: true,
            gap: Some(gap),
        }
    }
}

/// How much warmer the copper gets, as the mean over where its heat comes from,
/// and at its hottest place.
fn warmed(
    solver: &dyn FieldSolver,
    plate: Plate,
    stack: &Stack,
    spots: &[Spot],
    air: Air,
    left: Left,
) -> Result<(f64, Warm)> {
    let heat = Heat::new(plate.board, stack, spots, air.takes, BOARD_BRICKS);
    let values = solver.solve(&heat.question, left())?;
    let (mean, _) = heat.at(&values, spots);
    let hottest = heat.hottest(&values).expect("the board has copper");
    Ok((mean, hottest))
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

/// What is too small for the grid.
fn details(flow: &Flow) -> Option<String> {
    match flow.narrowest {
        Some(narrowest) if narrowest < flow.step * 2.0 => Some(format!(
            "bends and ends of narrow tracks: the grid has cells of {} mm, and the narrowest track is {} mm wide",
            short(flow.step),
            short(narrowest)
        )),
        _ if flow.step > 0.25 => Some(format!(
            "details of the copper smaller than {} mm",
            short(flow.step)
        )),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;
    use std::time::Duration;

    use pcbcraft_domain::field::elmer::nodes_of;
    use pcbcraft_domain::field::Diffusion;
    use pcbcraft_domain::geometry::{
        rectangle, stadium, BoardFacts, BoardGeometry, ClearanceClass, Outline, Shape, Source,
    };

    /// Gives 0 V and 0 K everywhere, until it was asked so many times.
    struct Solver {
        works: usize,
        bricks: Mutex<Vec<usize>>,
    }

    impl Solver {
        fn new(works: usize) -> Self {
            Self {
                works,
                bricks: Mutex::default(),
            }
        }
    }

    impl FieldSolver for Solver {
        fn solve(&self, question: &Diffusion, _: Duration) -> Result<Vec<f64>> {
            let mut bricks = self.bricks.lock().unwrap();
            bricks.push(question.bricks.filled().count());
            ensure!(bricks.len() <= self.works, "too many iterations");
            Ok(vec![0.0; nodes_of(question).len()])
        }
    }

    fn shape(source: Source, reference: Option<&str>, outline: Outline) -> Shape {
        Shape {
            source,
            layer: "F.Cu".into(),
            reference: reference.map(Into::into),
            pad: reference.map(|_| "1".into()),
            pad_nth: 0,
            net: Some("A".into()),
            width: None,
            blocks: true,
            clearance_class: ClearanceClass::None,
            clearance_mm: 0.0,
            mask_expansion_mm: 0.0,
            drill_length_mm: None,
            pad_form: None,
            text_height_mm: None,
            relief: None,
            own_clearance_mm: None,
            inset: false,
            inward: false,
            clearance: outline.clone(),
            occupied: outline,
        }
    }

    /// From J1 a track of 20 x 1 mm to J2, and from its middle one of 0.2 mm that
    /// goes 30 mm to the pad of R1.
    fn board() -> BoardGeometry {
        let at = Point::new;
        let pad = |name, x, y| shape(Source::Pad, Some(name), rectangle(at(x, y), 1.0, 1.0));
        let track = |from, to, width| Shape {
            width: Some(width),
            ..shape(Source::Track, None, stadium(from, to, width))
        };
        BoardGeometry {
            copper_layers: vec!["F.Cu".into(), "B.Cu".into()],
            shapes: vec![
                pad("J1", 0.0, 0.0),
                pad("J2", 20.0, 0.0),
                pad("R1", 10.0, 30.0),
                track(at(0.0, 0.0), at(20.0, 0.0), 1.0),
                track(at(10.0, 0.0), at(10.0, 30.0), 0.2),
            ],
            outer_copper_mm: Some(0.035),
            ..BoardGeometry::default()
        }
    }

    fn ask(solver: Option<&dyn FieldSolver>, args: Value) -> Result<Value> {
        let board = board();
        let facts = BoardFacts::default();
        let plate = Plate {
            board: &board,
            facts: &facts,
            refilled: &[],
        };
        let args = serde_json::from_value(args)?;
        current(solver, plate, "A", &args, &|| Duration::from_secs(1))
    }

    fn left_out(own: &Value) -> String {
        own["leftOut"].to_string()
    }

    #[test]
    fn an_estimate_is_marked_and_needs_no_solver() {
        let own = ask(
            None,
            json!({ "from": "J1", "to": "J2", "amps": 2, "estimate": true }),
        );
        let own = own.unwrap();
        assert_eq!(own["estimate"], true);
        // 20 squares of 35 µm copper have 0.49 mΩ each.
        let milliohms = own["milliohms"].as_f64().unwrap();
        assert!((9.2..10.0).contains(&milliohms), "{own}");
        assert!(own.get("riseK").is_none(), "{own}");
        assert!(left_out(&own).contains("this is an estimate"), "{own}");
    }

    #[test]
    fn a_current_to_the_pad_that_it_comes_from_is_refused() {
        for from in [json!("J1"), json!(["J2", "J1.1"])] {
            let args = json!({ "from": from, "to": "J1", "amps": 1, "estimate": true });
            let err = ask(None, args).unwrap_err().to_string();
            assert!(
                err.starts_with("to has J1, and from has the same pad"),
                "{err}"
            );
        }
    }

    #[test]
    fn a_solver_that_fails_leaves_an_estimate_and_the_place() {
        let solver = Solver::new(0);
        let own = ask(
            Some(&solver),
            json!({ "from": "J1", "to": "R1", "amps": 0.1 }),
        );
        let own = own.unwrap();
        assert_eq!(own["estimate"], true);
        let text = left_out(&own);
        assert!(text.contains("failed: too many iterations"), "{text}");
        assert!(
            text.contains("on F.Cu from [10, 0] to [10, 30], 0.2 mm wide and 30 mm long"),
            "{text}"
        );
        // The warming comes from the places of the exact field.
        assert_eq!(solver.bricks.lock().unwrap().len(), 1);
    }

    #[test]
    fn the_drops_stay_when_only_the_heat_fails() {
        let solver = Solver::new(1);
        let own = ask(
            Some(&solver),
            json!({ "from": "J1", "to": "J2", "amps": 2 }),
        );
        let own = own.unwrap();
        assert!(own.get("estimate").is_none(), "{own}");
        assert!(own.get("riseK").is_none(), "{own}");
        assert!(own["drops"][0].get("millivolts").is_some(), "{own}");
        let text = left_out(&own);
        assert!(text.contains("the solver failed at it: too many"), "{text}");
    }

    #[test]
    fn a_branch_without_a_current_gets_no_bricks() {
        let count = |args: Value| {
            let solver = Solver::new(9);
            ask(Some(&solver), args).unwrap();
            let own = solver.bricks.lock().unwrap()[0];
            own
        };
        let alone = count(json!({ "from": "J1", "to": "J2", "amps": 2, "heat": false }));
        let both = count(json!({ "from": "J1", "to": { "J2": 2, "R1": 0.1 }, "heat": false }));
        assert!(alone + 1000 < both, "{alone} of {both}");
    }

    #[test]
    fn copper_that_is_not_there_is_an_error_with_names_either_way() {
        let mut board = board();
        board.shapes.pop();
        let facts = BoardFacts::default();
        let plate = Plate {
            board: &board,
            facts: &facts,
            refilled: &[],
        };
        let args = json!({ "from": "J1", "to": "R1", "amps": 1 });
        let args: CurrentArgs = serde_json::from_value(args).unwrap();
        let left = || Duration::from_secs(1);
        let solver = Solver::new(9);
        for solver in [None, Some(&solver as &dyn FieldSolver)] {
            let err = current(solver, plate, "A", &args, &left).unwrap_err();
            assert_eq!(err.to_string(), "no copper of A joins J1 and R1");
        }
    }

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

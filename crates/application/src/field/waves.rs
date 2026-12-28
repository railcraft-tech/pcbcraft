//! What is left of a fast signal at the other end of its tracks.

use std::time::Duration;

use anyhow::{bail, ensure, Result};
use pcbcraft_domain::circuit::Unit;
use pcbcraft_domain::field::openems::{decibels, line_between, magnitude, Phasor, Waves};
use pcbcraft_domain::field::{Flow, Scene, WaveOptions};
use serde::Deserialize;
use serde_json::{json, Value};

use super::{because_of_zones, short, Amount, Left, Plate};
use crate::ports::{WaveRun, WaveSolver};

const HERTZ: f64 = 5e9;
const OHMS: f64 = 50.0;
const POINTS: usize = 20;
const MOST_POINTS: usize = 400;
/// Cells and steps in a second on a computer that is not fast.
const SPEED: f64 = 25e6;
/// A bigger grid takes more memory and time than any script has.
const MOST_CELLS: usize = 20_000_000;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FieldsArgs {
    from: String,
    to: String,
    /// Up to which frequency.
    #[serde(default)]
    hertz: Option<Amount>,
    #[serde(default)]
    ohms: Option<Amount>,
    #[serde(default)]
    points: Option<usize>,
    /// Fill the slots of the planes, to see what they cost.
    #[serde(default)]
    solid: bool,
    /// Without it the answer is the input of openEMS, and what it would take.
    #[serde(default = "yes")]
    run: bool,
}

fn yes() -> bool {
    true
}

/// How many cells to have across a track: as many as there is time for.
const CELLS_ACROSS: [usize; 2] = [2, 1];

/// The scene and what it will take.
pub struct FieldsWork {
    net: String,
    scene: Scene,
    gaps: Vec<String>,
    points: usize,
    is_solid: bool,
    is_coarse: bool,
    ends: [String; 2],
}

impl FieldsWork {
    pub fn new(plate: Plate, net: &str, args: &FieldsArgs, left: Duration) -> Result<Self> {
        plate.board.known_net(net)?;
        let points = args.points.unwrap_or(POINTS);
        ensure!(
            (1..=MOST_POINTS).contains(&points),
            "points is from 1 to {MOST_POINTS}"
        );
        let read = |own: &Option<Amount>, unit, usual| {
            own.as_ref().map_or(Ok(usual), |own| own.read(unit))
        };
        let mut options = WaveOptions {
            cells_across: CELLS_ACROSS[0],
            hertz: read(&args.hertz, Unit::Hertz, HERTZ)?,
            ohms: read(&args.ohms, Unit::Ohm, OHMS)?,
            is_solid: args.solid,
        };
        let stack = plate.stack()?.known()?;
        let from = plate.terminal(Some(net), &args.from, 0.0)?;
        let to = plate.terminal(Some(net), &args.to, 0.0)?;
        let gaps = plate.gaps(&stack, &[]);
        // Tells with names when there is no way from one to the other.
        Flow::new(
            plate.board,
            &stack,
            net,
            &from,
            std::slice::from_ref(&to),
            40_000,
        )
        .map_err(|err| because_of_zones(err, &gaps))?;
        let scene = Scene::new(plate.board, &stack, net, [&from, &to], options);
        let mut scene = scene.map_err(|err| because_of_zones(err, &gaps))?;
        // Half of the time is for whatever else the script does.
        let is_coarse = seconds(&scene.waves) > left.as_secs_f64() / 2.0;
        if is_coarse {
            options.cells_across = CELLS_ACROSS[1];
            scene = Scene::new(plate.board, &stack, net, [&from, &to], options)?;
        }
        ensure!(
            scene.is_whole,
            "the grid is too coarse for {net}: it cuts its copper, or joins it with a plane. Give the script more time, or take two pads that are closer together"
        );
        Ok(Self {
            net: net.into(),
            scene,
            gaps,
            points,
            is_solid: args.solid,
            is_coarse,
            ends: [args.from.clone(), args.to.clone()],
        })
    }

    pub fn xml(&self) -> String {
        self.scene.waves.xml()
    }

    /// What it would take, for whoever does not want to wait for it.
    pub fn plan(&self) -> Value {
        json!({
            "cells": self.scene.waves.cells(),
            "steps": short(self.scene.waves.steps()),
            "aboutSeconds": short(seconds(&self.scene.waves)),
            "leftOut": self.left_out(true),
        })
    }

    fn check(&self, left: Duration) -> Result<()> {
        let (cells, seconds) = (self.scene.waves.cells(), seconds(&self.scene.waves));
        let left = left.as_secs_f64();
        if cells > MOST_CELLS || seconds > left {
            bail!(
                "this takes a grid of {cells} cells and about {seconds:.0} s, and there are {left:.0} s left. Give the script more time, or take two pads that are closer together. Tracks at an angle take small cells everywhere, and a hertz below 2.5 GHz takes longer, because its pulse does"
            );
        }
        Ok(())
    }

    fn answer(&self, plate: Plate, run: &WaveRun) -> Value {
        let waves = &self.scene.waves;
        let hertz = |point: usize| waves.hertz * point as f64 / self.points as f64;
        let found: Vec<(f64, Phasor, Phasor)> = (1..=self.points)
            .map(|point| {
                let own = waves.scattering(&run.signals, hertz(point));
                (hertz(point), own[0], own[1])
            })
            .collect();
        let rows = found.iter().map(|(hertz, back, through)| {
            json!({
                "hertz": short(*hertz),
                "s11Db": short(decibels(*back)),
                "s21Db": short(decibels(*through)),
            })
        });
        let rows: Vec<Value> = rows.collect();
        let worst = found
            .iter()
            .min_by(|a, b| magnitude(a.2).total_cmp(&magnitude(b.2)));
        let worst = worst.expect("there is a point");
        // At a low frequency the way is short for a wave.
        let low = waves.hertz / 40.0;
        let early = waves.scattering(&run.signals, low);
        let line = line_between(early[0], early[1], waves.ohms, low);
        let planes =
            self.scene.planes.each_ref().map(
                |(layer, net)| json!({ "layer": plate.board.copper_layers[*layer], "net": net }),
            );
        let mut own = json!({
            "net": self.net,
            "from": self.ends[0],
            "to": self.ends[1],
            "planes": planes,
            "ohms": waves.ohms,
            "lengthMm": short(self.scene.length_mm),
            "delayPs": line.map(|own| short(own.seconds * 1e12)),
            "lineOhms": line.map(|own| short(own.ohms)),
            "worst": { "hertz": short(worst.0), "s21Db": short(decibels(worst.2)) },
            "points": rows,
            "cells": waves.cells(),
            "leftOut": self.left_out(run.has_ended),
        });
        // Up to where less than a tenth of the power comes back.
        let clean = found
            .iter()
            .take_while(|(_, back, _)| decibels(*back) < -10.0);
        own["matchedToHertz"] = json!(clean.last().map(|own| short(own.0)));
        if self.is_solid {
            own["solid"] = json!(true);
        }
        own
    }

    fn left_out(&self, has_ended: bool) -> Vec<String> {
        let mut own = self.gaps.clone();
        own.push(format!(
            "assumed: insulation with a loss tangent of 0.02 at {} GHz, so it loses too little above and too much below; copper without a loss, and flat, but a little wider for its thickness",
            short(self.scene.waves.hertz / 2e9)
        ));
        own.push(format!(
            "all parts: {} is open at every pad but the two ends, which have resistors of {} ohms",
            self.net, self.scene.waves.ohms
        ));
        for (end, away) in self.ends.iter().zip(self.scene.away) {
            if away > 0.0 {
                own.push(format!(
                    "{end} as the place of its port: the plane has a hole there, so the port is {away:.2} mm away on the track"
                ));
            }
        }
        let [(_, first), (_, last)] = &self.scene.planes;
        if first != last {
            own.push(format!(
                "capacitors between {first} and {last}, the planes at the two ends: without them a slow signal has no way back"
            ));
        } else if !self.scene.has_way_back {
            own.push(format!(
                "the way back for a slow signal: {first} at the one end joins {first} at the other only further than 3 mm away from the net, or not at all"
            ));
        }
        if self.is_coarse {
            own.push("small details: the grid has one cell across a track for want of time, so reflections are some dB too high; give the script more time for a finer one".into());
        }
        own.push("the edge of the insulation of the board".into());
        if self.is_solid {
            own.push("all slots and gaps in the planes, because of solid".into());
        }
        if !has_ended {
            own.push("the end of the ringing: it went on for longer than the simulation, so narrow peaks are wrong".into());
        }
        own
    }
}

/// How long a run takes on a computer that is not fast.
fn seconds(waves: &Waves) -> f64 {
    waves.cells() as f64 * waves.steps() / SPEED
}

/// How much of a signal arrives, and how much comes back.
pub fn fields(
    solver: &dyn WaveSolver,
    plate: Plate,
    net: &str,
    args: &FieldsArgs,
    left: Left,
) -> Result<Value> {
    let work = FieldsWork::new(plate, net, args, left())?;
    if !args.run {
        let mut own = work.plan();
        own["xml"] = json!(work.xml());
        return Ok(own);
    }
    work.check(left())?;
    let run = solver.run(&work.scene.waves, left())?;
    Ok(work.answer(plate, &run))
}

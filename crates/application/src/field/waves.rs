//! What is left of a fast signal at the other end of its tracks.

use std::time::Duration;

use anyhow::{bail, ensure, Context, Result};
use pcbcraft_domain::circuit::Unit;
use pcbcraft_domain::field::openems::{decibels, line_between, magnitude, Phasor, Signal, Waves};
use pcbcraft_domain::field::{Flow, Part, Scene, WaveOptions, Wires};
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
    /// Only the part between two places, in millimetres along the line from
    /// `from`.
    #[serde(default)]
    along: Option<[f64; 2]>,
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
    /// Where the line is cut, and how long all of it is.
    part: Option<([f64; 2], f64)>,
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
        let part = args.along.map(|along| {
            let part = Wires::new(plate.board, &stack, net).part(&from, &to, along);
            part.with_context(|| {
                format!("the tracks of {net} do not say the way from {} to {}, so there is no part of it: leave along out", from.name, to.name)
            })
        });
        let part: Option<Part> = part.transpose()?.transpose()?;
        let (board, from, to) = match &part {
            Some(own) => (&own.board, &own.ends[0], &own.ends[1]),
            None => (plate.board, &from, &to),
        };
        let scene = Scene::new(board, &stack, net, [from, to], options);
        let mut scene = scene.map_err(|err| because_of_zones(err, &gaps))?;
        // Half of the time is for whatever else the script does.
        let is_coarse = seconds(&scene.waves) > left.as_secs_f64() / 2.0;
        if is_coarse {
            options.cells_across = CELLS_ACROSS[1];
            scene = Scene::new(board, &stack, net, [from, to], options)?;
        }
        ensure!(
            scene.is_whole,
            "the grid is too coarse for {net}: it cuts its copper, or joins it with a plane. Give the script more time, or take a part of the line with along"
        );
        Ok(Self {
            net: net.into(),
            scene,
            gaps,
            points,
            is_solid: args.solid,
            is_coarse,
            ends: [from.name.clone(), to.name.clone()],
            part: part.as_ref().map(|own| (own.along, own.whole)),
        })
    }

    pub fn xml(&self) -> String {
        self.scene.waves.xml()
    }

    /// What it would take, for whoever does not want to wait for it.
    pub fn plan(&self) -> Value {
        let mut own = json!({
            "cells": self.scene.waves.cells(),
            "steps": short(self.scene.waves.steps()),
            "aboutSeconds": short(seconds(&self.scene.waves)),
            "leftOut": self.left_out(true),
        });
        self.add_part(&mut own);
        own
    }

    fn add_part(&self, answer: &mut Value) {
        if let Some((along, whole)) = self.part {
            answer["along"] = json!(along.map(short));
            answer["wholeMm"] = json!(short(whole));
        }
    }

    fn check(&self, left: Duration) -> Result<()> {
        let (cells, seconds) = (self.scene.waves.cells(), seconds(&self.scene.waves));
        let left = left.as_secs_f64();
        if cells > MOST_CELLS || seconds > left {
            bail!(
                "this takes a grid of {cells} cells and about {seconds:.0} s, and there are {left:.0} s left. Give the script more time, or take a part of the line with along. Tracks at an angle take small cells everywhere, and a hertz below 2.5 GHz takes longer, because its pulse does"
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
        let low = waves.low_hertz();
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
        self.add_part(&mut own);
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
        if let Some((along, whole)) = self.part {
            own.push(format!(
                "the rest of the line: only {} to {} mm of its {} mm are here, and where it is cut a resistor of {} ohms stands for what goes on there",
                short(along[0]), short(along[1]), short(whole), self.scene.waves.ohms
            ));
        }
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

/// When to say how far a run is: soon, and then less and less often.
struct Progress<'a> {
    waves: &'a Waves,
    next: f64,
}

impl Progress<'_> {
    /// What to say after so many seconds, if it is time.
    fn after(&mut self, spent: f64, signals: &[[Signal; 2]]) -> Option<String> {
        const LONGEST_PAUSE: f64 = 60.0;
        if spent < self.next {
            return None;
        }
        let reached = signals[0][0].times.last().copied()?;
        self.next = spent + spent.min(LONGEST_PAUSE);
        let usual = self.waves.steps() * self.waves.step_seconds();
        let most = usual * Waves::PATIENCE;
        let more = |until: f64| short((until / reached - 1.0).max(0.0) * spent).round();
        let nanoseconds = |own: f64| short(own * 1e9);
        let start = format!("openEMS: {} ns", nanoseconds(reached));
        Some(match reached < usual * 0.95 {
            true => format!(
                "{start} of about {} ns after {spent:.0} s, so about {} s more",
                nanoseconds(usual),
                more(usual)
            ),
            false => format!(
                "{start} after {spent:.0} s. The board still rings, and the run ends when that changes nothing more, or at {} ns in about {} s",
                nanoseconds(most),
                more(most)
            ),
        })
    }
}

/// How much of a signal arrives, and how much comes back. `say` gets how far the
/// solver is.
pub fn fields(
    solver: &dyn WaveSolver,
    plate: Plate,
    net: &str,
    args: &FieldsArgs,
    left: Left,
    say: &dyn Fn(&str),
) -> Result<Value> {
    let work = FieldsWork::new(plate, net, args, left())?;
    if !args.run {
        let mut own = work.plan();
        own["xml"] = json!(work.xml());
        return Ok(own);
    }
    work.check(left())?;
    let waves = &work.scene.waves;
    let mut progress = Progress { waves, next: 5.0 };
    let start = left();
    let run = solver.run(waves, start, &mut |signals| {
        let spent = start.saturating_sub(left()).as_secs_f64();
        if let Some(text) = progress.after(spent, signals) {
            say(&text);
        }
        waves.has_settled(signals)
    })?;
    Ok(work.answer(plate, &run))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_comes_less_and_less_often_and_says_how_long_it_takes() {
        let waves = Waves {
            lines: [0, 1, 2].map(|_| vec![0.0, 0.1, 0.2]),
            hertz: 5e9,
            travel_seconds: 1e-10,
            ..Waves::default()
        };
        // A pulse of 1.146 ns and three times to and fro.
        let signals = |until: f64| {
            let own = Signal {
                times: vec![0.0, until],
                values: vec![0.0, 0.0],
            };
            [[own.clone(), own]]
        };
        let mut progress = Progress {
            waves: &waves,
            next: 5.0,
        };
        assert_eq!(progress.after(4.0, &signals(1e-10)), None);
        assert_eq!(
            progress.after(5.0, &signals(5e-10)).unwrap(),
            "openEMS: 0.5 ns of about 1.746 ns after 5 s, so about 12 s more"
        );
        assert_eq!(progress.after(9.0, &signals(9e-10)), None);
        let late = progress.after(20.0, &signals(2e-9)).unwrap();
        assert!(late.starts_with("openEMS: 2 ns after 20 s. The board still rings"));
        assert!(late.ends_with("or at 10.48 ns in about 85 s"), "{late}");
        assert_eq!(progress.after(39.0, &signals(4e-9)), None);
        assert!(progress.after(100.0, &signals(9e-9)).is_some());
        assert_eq!(progress.after(159.0, &signals(9.5e-9)), None);
    }
}

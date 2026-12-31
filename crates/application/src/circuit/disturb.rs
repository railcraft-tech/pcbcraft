//! A disturbance at a port, as a script or the file of a test describes it.

use anyhow::{bail, ensure, Context, Result};
use pcbcraft_domain::chart::labelled;
use pcbcraft_domain::circuit::{Disturbance, Port, Supply, SurgePath, Unit};
use serde::Deserialize;
use serde_json::{Map, Value};

use super::arguments::{amount, described};
use super::{Circuit, Given, TransientArgs};

/// Less than any generator gives, and more than the number of a level.
const LEAST_VOLTS: f64 = 10.0;
/// Of a whole burst: 15 ms at 5 kHz, or 0.75 ms at 100 kHz. A capacitor behind a
/// diode goes on up with each of them, and only then a clamp begins to conduct, so
/// the first ones say nothing about the rest.
pub(crate) const WHOLE_BURST: u32 = 75;
/// Through which a burst can come: a clamp around a cable has 100 pF to 1 nF, and
/// a network in a supply 33 nF.
const COUPLING: std::ops::RangeInclusive<f64> = 10e-12..=100e-9;
/// More of them take long and say nothing new.
const MOST_PULSES: u32 = 100;
/// 100 kHz.
const PERIOD: f64 = 10e-6;
/// Of a supply with its cable, when nobody says so.
const SUPPLY_OHMS: f64 = 0.1;
/// Of a calculation, when somebody wants to look longer.
const MOST_STEPS: f64 = 1e5;

/// What happens, and how long to look at it.
#[derive(Debug, Clone, Deserialize)]
pub struct EventArgs {
    /// Without it as long as the event itself takes.
    time: Option<Value>,
    #[serde(flatten)]
    kind: EventKind,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum EventKind {
    /// The supply goes to another voltage for a while.
    Dip {
        to: Option<Value>,
        /// It is cut off instead, as when a contact opens.
        #[serde(default)]
        open: bool,
        #[serde(rename = "for")]
        lasts: Value,
    },
    Esd {
        level: Value,
    },
    Surge {
        level: Value,
        /// 2, 12, or 42 Ω: between the lines, to the earth, or on a signal.
        ohms: Option<Value>,
    },
    Burst {
        level: Value,
        every: Option<Value>,
        pulses: Option<u32>,
        /// The capacitance through which the pulses come.
        coupling: Option<Value>,
    },
}

/// What feeds the port.
#[derive(Debug, Clone, Default, Deserialize)]
pub struct SupplyArgs {
    pub supply: Option<Value>,
    pub supply_ohms: Option<Value>,
}

impl EventArgs {
    /// The disturbance, and how long to look at what it does.
    pub(crate) fn read(&self) -> Result<(Disturbance, f64)> {
        let what = self.kind.read()?;
        let least = what.duration();
        let time = self.time.as_ref();
        let time = time.map(|time| amount(time, Unit::Second)).transpose();
        let time = time.context("time")?.unwrap_or(least);
        ensure!(
            time >= least,
            "time is {} or longer, as long as the event takes",
            labelled(least, "s")
        );
        Ok((what, time))
    }
}

impl EventKind {
    fn read(&self) -> Result<Disturbance> {
        let above_zero = |value: &Value, unit: Unit, key: &'static str| {
            let own = amount(value, unit).context(key)?;
            ensure!(own > 0.0, "{key} has to be above 0");
            Ok(own)
        };
        let level = |value| {
            let own = amount(value, Unit::Volt).context("level")?;
            ensure!(
                own >= LEAST_VOLTS,
                "level is the voltage of the generator, such as 4kV, not the number of a level in the standard"
            );
            Ok(own)
        };
        Ok(match self {
            Self::Dip { to, open, lasts } => {
                let to = to.as_ref().map(|to| amount(to, Unit::Volt));
                let to = to.transpose().context("to")?;
                ensure!(
                    !open || to.is_none(),
                    "a supply that is open has no voltage in `to`"
                );
                let time = above_zero(lasts, Unit::Second, "for")?;
                ensure!(time >= 1e-5, "a dip lasts 10 us or longer");
                Disturbance::Dip {
                    to: (!open).then_some(to.unwrap_or(0.0)),
                    time,
                }
            }
            Self::Esd { level: volts } => Disturbance::Discharge {
                volts: level(volts)?,
            },
            Self::Surge { level: volts, ohms } => {
                let ohms = ohms.as_ref().map(|ohms| amount(ohms, Unit::Ohm));
                let ohms = ohms.transpose().context("ohms")?;
                let paths = [SurgePath::Lines, SurgePath::Earth, SurgePath::Signal];
                let mut paths = paths.into_iter();
                let path = paths.find(|path| ohms.is_none_or(|own| own == path.ohms()));
                let Some(path) = path else {
                    bail!("ohms of a surge are 2 between the lines of a supply, 12 to the earth, or 42 on a line for signals");
                };
                Disturbance::Surge {
                    volts: level(volts)?,
                    path,
                }
            }
            Self::Burst {
                level: volts,
                every,
                pulses,
                coupling,
            } => {
                let every = every.as_ref();
                let every = every.map(|every| above_zero(every, Unit::Second, "every"));
                let period = every.transpose()?.unwrap_or(PERIOD);
                let pulses = pulses.unwrap_or(WHOLE_BURST);
                ensure!(
                    (1..=MOST_PULSES).contains(&pulses),
                    "pulses is 1 to {MOST_PULSES}"
                );
                ensure!(period >= 1e-6, "every is 1 us or longer");
                let farads = coupling.as_ref();
                let farads = farads.map(|own| amount(own, Unit::Farad)).transpose();
                let farads = farads.context("coupling")?;
                ensure!(
                    farads.is_none_or(|own| COUPLING.contains(&own)),
                    "coupling is the capacitance to the cable, 100pF to 1nF for a clamp around it"
                );
                Disturbance::Burst {
                    volts: level(volts)?,
                    pulses,
                    period,
                    farads,
                }
            }
        })
    }
}

impl SupplyArgs {
    fn read(&self) -> Result<Option<Supply>> {
        let Some(volts) = &self.supply else {
            ensure!(self.supply_ohms.is_none(), "supply_ohms needs supply");
            return Ok(None);
        };
        let ohms = self.supply_ohms.as_ref();
        let ohms = ohms.map(|ohms| amount(ohms, Unit::Ohm)).transpose();
        let ohms = ohms.context("supply_ohms")?.unwrap_or(SUPPLY_OHMS);
        ensure!(ohms >= 0.0, "supply_ohms is below 0");
        Ok(Some(Supply {
            volts: amount(volts, Unit::Volt).context("supply")?,
            ohms,
        }))
    }
}

impl Circuit {
    /// Puts the generator of a disturbance on a port, and says how to look at it
    /// for this `time`.
    pub(crate) fn disturb(
        &mut self,
        [net, back]: [&str; 2],
        what: &Disturbance,
        time: f64,
        supply: &SupplyArgs,
    ) -> Result<TransientArgs> {
        let port = Port {
            net: self.model.known_net(net)?,
            back: self.model.known_net(back)?,
            supply: supply.read()?,
        };
        ensure!(port.net != port.back, "a port is between two nets");
        ensure!(
            port.supply.is_some() || !matches!(what, Disturbance::Dip { .. }),
            "a dip needs supply: the voltage that goes away"
        );
        for part in what.parts(&port) {
            let (kind, args) = described(&part.element);
            self.model.add(part)?;
            self.given.push(Given { kind, args });
        }
        // Where the generator bends, the simulator makes smaller steps by itself.
        let step = what.step().max(time / MOST_STEPS);
        Ok(TransientArgs::new(time.into(), Some(step.into())))
    }

    /// The same for a script, in which one map says all of it.
    pub fn disturb_with(&mut self, nets: [&str; 2], mut args: Map<String, Value>) -> Result<Value> {
        let mut take = |key| args.remove(key);
        let supply = SupplyArgs {
            supply: take("supply"),
            supply_ohms: take("supply_ohms"),
        };
        let is_turned = match take("turned") {
            None => false,
            Some(value) => value.as_bool().context("turned is true or false")?,
        };
        let event: EventArgs = serde_json::from_value(args.into())?;
        let (mut what, time) = event.read()?;
        if is_turned {
            what = what.turned().context("a dip has no other sign")?;
        }
        let look = self.disturb(nets, &what, time, &supply)?;
        Ok(serde_json::json!({
            "time": look.time,
            "step": look.step,
            "standard": what.standard(),
        }))
    }
}

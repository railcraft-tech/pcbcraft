//! The connections of some parts, taken from the schematic.

use std::collections::BTreeMap;

use anyhow::{bail, ensure, Context, Result};
use pcbcraft_domain::electrical::{passive_kind, Kind};
use pcbcraft_domain::logic::{Level, Model, ModelPin, Net, Placed, Pull, Wiring, BOARD};
use pcbcraft_domain::names::unknown;
use pcbcraft_domain::net::roles::{is_ground, is_power};
use serde::Deserialize;

use crate::schematic::Sheets;

/// Longer than a bus needs to turn around.
const SETTLE: &str = "50ns";

#[derive(Debug, Clone, Default)]
pub struct WiringArgs {
    /// Parts that have a model: `U1=ls245`.
    pub part: Vec<String>,
    /// Supplies that are on from the start.
    pub high: Vec<String>,
    /// Parts with two pins that are a wire here.
    pub wire: Vec<String>,
    pub settle: Option<String>,
}

/// The connections, and what somebody has to know about them.
#[derive(Debug, Clone)]
pub struct Connections {
    pub wiring: Wiring,
    /// Nets that a wire made one with another: which one, and with which.
    pub joined: Vec<(String, String)>,
    /// What is on these nets and has no model.
    pub left_out: Vec<String>,
    /// Parts that have a model or are a wire, and that nobody puts on the board.
    /// They are not connected to anything here either.
    pub not_fitted: Vec<String>,
}

/// A pin as [`Sheets::pins`] gives it.
#[derive(Deserialize)]
struct Pin {
    pin: String,
    #[serde(default)]
    name: String,
    kind: String,
    net: Option<String>,
}

impl Pin {
    fn is_input(&self) -> bool {
        matches!(self.kind.as_str(), "input" | "power_in")
    }

    fn is_supply(&self) -> bool {
        self.kind == "power_in"
    }
}

/// `50ns` as VHDL writes it: `50 ns`.
pub(super) fn time(text: &str) -> Result<String> {
    let text = text.trim();
    let split = text.find(|ch: char| ch.is_ascii_alphabetic());
    let (number, unit) = text.split_at(split.unwrap_or(text.len()));
    let unit = match unit {
        "fs" | "ps" | "ns" | "us" | "ms" => unit,
        "s" | "sec" => "sec",
        _ => bail!("'{text}' is not a time such as 50ns, 2us, or 1ms"),
    };
    let number = number.trim();
    let value: f64 = number
        .parse()
        .with_context(|| format!("'{text}' is not a time such as 50ns"))?;
    ensure!(value > 0.0, "a time has to be above 0, not {text}");
    Ok(format!("{number} {unit}"))
}

/// Nets by name, with those that are one put together.
#[derive(Default)]
struct Nets {
    known: Vec<Net>,
    index: BTreeMap<String, usize>,
    /// The name that a net has here, when a wire joins it to another one.
    joined: BTreeMap<String, String>,
}

impl Nets {
    fn own_name<'a>(&'a self, name: &'a str) -> &'a str {
        let mut name = name;
        while let Some(other) = self.joined.get(name) {
            name = other;
        }
        name
    }

    fn join(&mut self, one: &str, other: &str) {
        let one = self.own_name(one).to_string();
        let other = self.own_name(other).to_string();
        // The supply keeps its name, or else the first in the alphabet.
        let is_supply = |name: &str| is_ground(name) || is_power(name);
        let key = |name: &str| (!is_supply(name), name.to_string());
        let (kept, gone) = match key(&one) <= key(&other) {
            true => (one, other),
            false => (other, one),
        };
        if kept != gone {
            self.joined.insert(gone, kept);
        }
    }

    fn get(&self, name: &str) -> Option<usize> {
        self.index.get(self.own_name(name)).copied()
    }

    fn add(&mut self, name: &str) -> usize {
        let name = self.own_name(name).to_string();
        *self.index.entry(name.clone()).or_insert_with(|| {
            self.known.push(Net {
                level: is_ground(&name).then_some(Level::Low),
                name,
                ..Net::default()
            });
            self.known.len() - 1
        })
    }
}

fn pins(sheets: &Sheets, reference: &str) -> Result<Vec<Pin>> {
    let rows: Vec<Pin> = serde_json::from_value(sheets.pins(reference)?)?;
    // A symbol can have the same pin in several of its units.
    let mut own: Vec<Pin> = Vec::new();
    for row in rows {
        if !own.iter().any(|pin| pin.pin == row.pin) {
            own.push(row);
        }
    }
    Ok(own)
}

pub fn connect(sheets: &Sheets, args: &WiringArgs) -> Result<Connections> {
    let mut nets = Nets::default();
    let mut not_fitted = Vec::new();
    for reference in &args.wire {
        let ends = pins(sheets, reference)?;
        if !sheets.is_fitted(reference)? {
            not_fitted.push(reference.clone());
            continue;
        }
        let ends: Vec<String> = ends.into_iter().filter_map(|pin| pin.net).collect();
        let [one, other] = &ends[..] else {
            bail!(
                "a wire has two ends on nets, and {reference} has {}",
                ends.len()
            );
        };
        nets.join(one, other);
    }
    let mut models: Vec<Model> = Vec::new();
    let mut parts = Vec::new();
    for own in &args.part {
        let (reference, name) = split(own)?;
        ensure!(
            !parts
                .iter()
                .any(|part: &Placed| part.reference == reference),
            "{reference} is there twice"
        );
        let pins = pins(sheets, reference)?;
        ensure!(!pins.is_empty(), "{reference} has no pins");
        let model = model_of(&mut models, reference, name, &pins)?;
        let on = models[model].pins.iter().map(|wanted| {
            let pin = pins.iter().find(|pin| pin.pin == wanted.number);
            pin.and_then(|pin| Some(nets.add(pin.net.as_deref()?)))
        });
        // The nets are there for the test, whether the part is or not.
        let mut on: Vec<Option<usize>> = on.collect();
        if !sheets.is_fitted(reference)? {
            on.fill(None);
            not_fitted.push(reference.to_string());
        }
        parts.push(Placed {
            reference: reference.to_string(),
            model,
            nets: on,
        });
    }
    for name in &args.high {
        let net = nets.get(name).with_context(|| {
            let known: Vec<&str> = nets.known.iter().map(|net| &*net.name).collect();
            unknown("net of these parts", name, &known)
        })?;
        nets.known[net].level = Some(Level::High);
    }
    let left_out = pull(sheets, args, &parts, &mut nets)?;
    let joined = nets.joined.keys();
    let joined = joined.map(|gone| (gone.clone(), nets.own_name(gone).to_string()));
    Ok(Connections {
        joined: joined.collect(),
        left_out,
        not_fitted,
        wiring: Wiring {
            models,
            parts,
            settle: time(args.settle.as_deref().unwrap_or(SETTLE)).context("settle")?,
            nets: nets.known,
        },
    })
}

fn split(own: &str) -> Result<(&str, &str)> {
    let (reference, name) = own
        .split_once('=')
        .with_context(|| format!("part is a reference and a model, as in U1=ls245, not '{own}'"))?;
    let mut letters = name.chars();
    let is_name = letters.next().is_some_and(|ch| ch.is_ascii_alphabetic())
        && letters.all(|ch| ch.is_ascii_alphanumeric() || ch == '_');
    ensure!(
        is_name && !name.ends_with('_') && !name.contains("__"),
        "'{name}' cannot be an entity: take letters, digits, and single underscores"
    );
    ensure!(
        !name.eq_ignore_ascii_case(BOARD) && !name.to_ascii_lowercase().starts_with("pcbcraft_"),
        "the entity '{name}' is made by pcbcraft; name the model something else"
    );
    Ok((reference, name))
}

/// The model with this name, which the first part of it brings along.
fn model_of(models: &mut Vec<Model>, reference: &str, name: &str, pins: &[Pin]) -> Result<usize> {
    let known = models
        .iter()
        .position(|own| own.name.eq_ignore_ascii_case(name));
    let Some(index) = known else {
        let pins = pins.iter().map(|pin| ModelPin {
            number: pin.pin.clone(),
            name: pin.name.clone(),
            is_input: pin.is_input(),
            is_supply: pin.is_supply(),
        });
        models.push(Model {
            name: name.to_string(),
            pins: pins.collect(),
        });
        return Ok(models.len() - 1);
    };
    for own in &mut models[index].pins {
        let Some(pin) = pins.iter().find(|pin| pin.pin == own.number) else {
            bail!(
                "{reference} cannot be a {name} too: it has no pin {}",
                own.number
            );
        };
        own.is_input &= pin.is_input();
        own.is_supply &= pin.is_supply();
    }
    let count = models[index].pins.len();
    ensure!(
        count == pins.len(),
        "{reference} cannot be a {name} too: it has {} pins and not {count}",
        pins.len()
    );
    Ok(index)
}

/// Finds the resistors that pull a net, and says what else is on the nets.
fn pull(
    sheets: &Sheets,
    args: &WiringArgs,
    parts: &[Placed],
    nets: &mut Nets,
) -> Result<Vec<String>> {
    let mut others: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (net, on) in sheets.parts_on_nets() {
        let Some(index) = nets.get(&net) else {
            continue;
        };
        for reference in on {
            let has_model = parts.iter().any(|part| part.reference == reference);
            if !has_model && !args.wire.contains(&reference) {
                nets.known[index].goes_on = true;
                let own = nets.own_name(&net).to_string();
                others.entry(reference).or_default().push(own);
            }
        }
    }
    let mut left_out = Vec::new();
    for (reference, on) in others {
        let is_supply = |nets: &Nets, name: &str| {
            let level = nets.get(name).and_then(|net| nets.known[net].level);
            level.is_some() || is_power(name) || is_ground(name)
        };
        // What is on supplies alone does nothing here, as a capacitor.
        if on.iter().all(|net| is_supply(nets, net)) {
            continue;
        }
        let pins = match passive_kind(&reference) {
            Some(Kind::Resistor)
                if sheets
                    .part_on_nets(&reference)
                    .is_ok_and(|own| own.is_fitted) =>
            {
                pins(sheets, &reference)?
            }
            _ => Vec::new(),
        };
        let ends: Vec<String> = pins
            .into_iter()
            .filter_map(|pin| pin.net)
            .map(|net| nets.own_name(&net).to_string())
            .collect();
        if let [one, other] = &ends[..] {
            let (supply, net) = match (is_supply(nets, one), is_supply(nets, other)) {
                (true, false) => (one, other),
                (false, true) => (other, one),
                _ => {
                    left_out.push(format!(
                        "{reference} between {one} and {other}: name it in wire when it is one"
                    ));
                    continue;
                }
            };
            let supply = nets.add(supply);
            let net = nets.add(net);
            nets.known[net].pulls.push(Pull { reference, supply });
            continue;
        }
        let mut on = on;
        on.sort();
        on.dedup();
        const MOST: usize = 4;
        let more = on.len().saturating_sub(MOST);
        let mut names = on.into_iter().take(MOST).collect::<Vec<_>>().join(", ");
        if more > 0 {
            names.push_str(&format!(", and {more} more"));
        }
        left_out.push(format!("{reference} on {names}"));
    }
    Ok(left_out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schematic::tests::supply_sheet;

    #[test]
    fn times_are_written_as_vhdl_has_them() {
        assert_eq!(time("50ns").unwrap(), "50 ns");
        assert_eq!(time(" 1.5 us ").unwrap(), "1.5 us");
        assert_eq!(time("2s").unwrap(), "2 sec");
        for wrong in ["50", "ns", "50 h", "0ns", "50ns; end", ""] {
            assert!(time(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_part_names_an_entity() {
        assert_eq!(split("U1=ls245").unwrap(), ("U1", "ls245"));
        for wrong in ["U1", "U1=", "U1=74ls", "U1=a b", "U1=a_", "U1=Board"] {
            assert!(split(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn joined_nets_have_one_name() {
        let mut nets = Nets::default();
        nets.join("B", "A");
        nets.join("C", "B");
        nets.join("C", "+3V3");
        assert_eq!(nets.add("A"), nets.add("+3V3"));
        assert_eq!(nets.own_name("C"), "+3V3");
        assert_eq!(nets.known.len(), 1);
    }

    #[test]
    fn a_part_that_nobody_fits_is_on_no_net() {
        let mut schematic = (*supply_sheet().as_basis().schematic).clone();
        let args = WiringArgs {
            part: vec!["U1=ldo".into()],
            wire: vec!["R1".into()],
            ..WiringArgs::default()
        };
        let own = connect(&Sheets::new(schematic.clone()), &args).unwrap();
        assert!(own.not_fitted.is_empty() && own.joined.len() == 1);
        // The sheet with both of them is left out.
        schematic.sheets[0].boxes[0].fitting.dnp = true;
        let own = connect(&Sheets::new(schematic), &args).unwrap();
        assert_eq!(own.not_fitted, ["R1", "U1"]);
        assert!(own.joined.is_empty() && own.left_out.is_empty());
        assert!(own.wiring.parts[0].nets.iter().all(Option::is_none));
        // The test can still drive its nets.
        let mut nets = own.wiring.nets.iter();
        assert!(nets.any(|net| net.name == "VDD_3V3"));
    }

    #[test]
    fn a_net_goes_on_when_something_without_a_model_is_on_it() {
        let schematic = supply_sheet().as_basis().schematic.clone();
        let sheets = Sheets::new((*schematic).clone());
        let args = WiringArgs {
            part: vec!["U1=ldo".into()],
            ..WiringArgs::default()
        };
        let own = connect(&sheets, &args).unwrap().wiring;
        let goes_on = |name: &str| {
            own.nets
                .iter()
                .find(|net| net.name == name)
                .unwrap()
                .goes_on
        };
        // R1 is on the first, and only the regulator on the second.
        assert!(goes_on("+5V") && !goes_on("VDD_3V3"));
    }
}

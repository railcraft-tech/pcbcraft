//! The loop in which a converter switches its current: from the pins of the
//! chip through the nearest ceramic capacitor, and back from ground. In a buck
//! that capacitor is at the input, in a boost at the output. A converter is
//! known by its inductor and the names of the pins there. What is not known for
//! sure is named in a note and not judged.

use std::collections::HashMap;

use pcbcraft_domain::electrical::is_ceramic_capacitor;
use pcbcraft_domain::geometry::{distance, filled_separation, Shape, Source};
use pcbcraft_domain::net::pins::{ConverterPin, ConverterRole};
use serde::Deserialize;
use serde_json::{json, Value};

use super::classify::{is_connector, is_power_inductor, is_tvs, prefix_is};
use super::model::{shape_center, Model, Pad, Part};
use super::nets::{is_ground, is_switch_node};
use super::{finish, number_schema, object_schema, tokens};
use crate::field::{loop_nh, Plate};
use crate::ports::{Finding, TestStatus};
use crate::validate::validator::Line;

/// Less cannot hold the voltage: 1 A for 10 ns takes 1 V from 10 nF.
const LEAST_FARADS: f64 = 10e-9;

#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields, rename_all = "camelCase")]
pub(super) struct Settings {
    /// The longest way there and back. A millimetre has about 1 nH, and 2 A in
    /// 5 ns through 6 nH are 2.4 V on top of the voltage at the switch.
    max_mm: f64,
    /// Up to here a large capacitor does as well as a small one.
    near_mm: f64,
    /// The largest capacitor that counts as a small one, as for `decoupling`: one
    /// of 1 µF is as small as one of 100 nF, and has as little inductance.
    small_uf: f64,
    /// Estimate loop inductance for the report. The findings depend on distance.
    estimate_inductance: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            max_mm: 6.0,
            near_mm: 3.0,
            small_uf: 1.0,
            estimate_inductance: false,
        }
    }
}

pub(super) fn schema() -> Value {
    object_schema(json!({
        "maxMm": number_schema(),
        "nearMm": number_schema(),
        "smallUf": { "type": "number", "exclusiveMinimum": 0 },
        "estimateInductance": { "type": "boolean" }
    }))
}

pub(super) fn run(model: &Model<'_>, settings: &Settings) -> Line {
    let copper = Copper::on(model);
    let mut found = Vec::new();
    for coil in model.parts.iter().filter(|part| is_power_inductor(part)) {
        for part in model.parts.iter().filter(|part| !is_connector(part)) {
            match loops(model, coil, part) {
                Known::Nothing => {}
                Known::Unsure(note) => found.push(Err(note)),
                Known::Loops(own) => found.extend(own.into_iter().map(Ok)),
            }
        }
    }
    let judge_loop = |own: &Result<Loop<'_>, String>| match own {
        Ok(own) => judge(model, &copper, own, settings),
        Err(note) => (note.clone(), None),
    };
    // Each estimate can allocate a dense matrix. Build one at a time.
    let lines = found.iter().map(judge_loop);
    let (mut notes, findings): (Vec<String>, Vec<Option<Finding>>) = lines.unzip();
    if notes.is_empty() {
        let none = "no converter was recognized: no inductor at a pin called SW, LX, PH, or PHASE";
        notes.push(none.into());
    }
    let findings = findings.into_iter().flatten().collect();
    Line {
        notes,
        ..finish("converter-loop", findings)
    }
}

/// Pads of one part.
struct Pads<'p> {
    part: &'p Part,
    pads: Vec<&'p Pad>,
}

impl<'p> Pads<'p> {
    fn on(part: &'p Part, wanted: impl Fn(&str) -> bool) -> Self {
        let pads = part.pads.iter().filter(|pad| wanted(&pad.net)).collect();
        Self { part, pads }
    }
}

/// The current jumps in this loop: out of some pads, through a capacitor between
/// their net and ground, and back into other pads.
struct Loop<'p> {
    kind: &'static str,
    chip: &'p Part,
    coil: &'p Part,
    /// The net between the switches and the inductor.
    switch: &'p str,
    out: Pads<'p>,
    back: Pads<'p>,
    /// The way between the chip and a diode that is a part of its own.
    diode: Option<[Pads<'p>; 2]>,
}

impl Loop<'_> {
    /// The net with the capacitor.
    fn net(&self) -> &str {
        &self.out.pads[0].net
    }
}

enum Known<'p> {
    /// Not the chip of this inductor.
    Nothing,
    Unsure(String),
    Loops(Vec<Loop<'p>>),
}

/// A chip with the pins whose names say what they do.
struct Chip<'p> {
    part: &'p Part,
    pins: Vec<(ConverterPin, &'p Pad)>,
}

impl<'p> Chip<'p> {
    fn of(model: &Model<'_>, part: &'p Part) -> Self {
        let named = |pad| {
            let name = model.pin_name(part, pad)?;
            Some((ConverterPin::named(name)?, pad))
        };
        let pins = part.pads.iter().filter_map(named).collect();
        Self { part, pins }
    }

    fn switch(&self, net: &str) -> Option<&ConverterPin> {
        let mut pins = self.pins.iter();
        pins.find(|(pin, pad)| pin.role == ConverterRole::Switch && pad.net == net)
            .map(|(pin, _)| pin)
    }

    /// The pins that belong to a switch pin, with the surest of the roles. `None`
    /// when they are on several nets.
    fn pins_of(
        &self,
        switch: &ConverterPin,
        roles: &[ConverterRole],
        is_wanted: impl Fn(&str) -> bool,
    ) -> Option<(ConverterRole, Pads<'p>)> {
        let wanted = self.pins.iter();
        let wanted = wanted.filter(|(pin, pad)| roles.contains(&pin.role) && is_wanted(&pad.net));
        let ranked: Vec<_> = wanted
            .filter_map(|(pin, pad)| Some(((pin.role, pin.distance_to(switch)?), *pad)))
            .collect();
        let best = ranked.iter().map(|(rank, _)| *rank).min()?;
        let pads = ranked.iter().filter(|(rank, _)| *rank == best);
        let pads: Vec<&Pad> = pads.map(|(_, pad)| *pad).collect();
        let part = self.part;
        let is_one = pads.iter().all(|pad| pad.net == pads[0].net);
        is_one.then_some((best.0, Pads { part, pads }))
    }

    /// The pads through which the current comes back. An enable pin on ground is
    /// none.
    fn grounds(&self, model: &Model<'_>, switch: &ConverterPin) -> Pads<'p> {
        let named = |role| {
            let pins = self.pins.iter().filter(move |(pin, _)| pin.role == role);
            let pins = pins.filter(|(_, pad)| is_ground(&pad.net));
            let own: Vec<&Pad> = pins.map(|(_, pad)| *pad).collect();
            (!own.is_empty()).then_some(own)
        };
        let power = self.pins_of(switch, &[ConverterRole::PowerGround], is_ground);
        let nameless = |pad: &&Pad| {
            let name = model.pin_name(self.part, pad).unwrap_or_default();
            is_ground(&pad.net) && !name.contains(|ch: char| ch.is_ascii_alphabetic())
        };
        let pads = power
            .map(|(_, own)| own.pads)
            .or_else(|| named(ConverterRole::PowerGround))
            .or_else(|| named(ConverterRole::Ground))
            .unwrap_or_else(|| self.part.pads.iter().filter(nameless).collect());
        let part = self.part;
        Pads { part, pads }
    }
}

fn loops<'p>(model: &'p Model<'_>, coil: &'p Part, part: &'p Part) -> Known<'p> {
    use ConverterRole::{Bridge, Input, Output, PowerGround, PowerInput, Supply};
    let mut ends: Vec<&str> = coil.pads.iter().map(|pad| pad.net.as_str()).collect();
    ends.sort_unstable();
    ends.dedup();
    let &[one, other] = ends.as_slice() else {
        return Known::Nothing;
    };
    let is_at = |net: &str| part.pads.iter().any(|pad| pad.net == net);
    if !is_at(one) && !is_at(other) {
        return Known::Nothing;
    }
    let unsure = |why: &str| {
        let [chip, coil] = [part, coil].map(|part| part.reference.as_str());
        Known::Unsure(format!("{chip} with {coil} is not judged: {why}"))
    };
    let chip = Chip::of(model, part);
    let outside = |net: &str| net != one && net != other && !is_ground(net);
    let switches = [one, other].map(|net| chip.switch(net));
    let first = switches.iter().flatten().next();
    if first.is_some_and(|pin| chip.grounds(model, pin).pads.is_empty()) {
        return unsure("none of its pins is known to be on ground");
    }
    let (near, far, switch) = match switches {
        [Some(first), Some(second)] => {
            let input = chip.pins_of(first, &[Bridge, PowerInput, Input], outside);
            let output = chip.pins_of(second, &[Output], outside);
            let (Some((_, input)), Some((_, output))) = (input, output) else {
                return unsure("it switches both ends, and no name tells its input or output");
            };
            let new = |switch, pin, out| Loop {
                kind: "buck-boost",
                chip: part,
                coil,
                switch,
                out,
                back: chip.grounds(model, pin),
                diode: None,
            };
            let own = vec![new(one, first, input), new(other, second, output)];
            return Known::Loops(own);
        }
        [Some(switch), None] => (one, other, switch),
        [None, Some(switch)] => (other, one, switch),
        [None, None] => {
            let words = tokens(&["SW", "PH", "LX"]);
            let is_known = part
                .pads
                .iter()
                .any(|pad| model.pin_name(part, pad).is_some());
            let mut switches = [one, other].into_iter().filter(|net| is_at(net));
            let is_switch = switches.any(|net| is_switch_node(net, &words));
            return match !is_known && is_switch && prefix_is(&part.reference, &["U", "IC"]) {
                true => unsure("the names of its pins are not known"),
                false => Known::Nothing,
            };
        }
    };
    if is_ground(far) {
        return unsure("its inductor goes to ground");
    }
    let mut others = model.parts.iter();
    let is_transistor = |other: &&Part| {
        prefix_is(&other.reference, &["Q", "T", "M"])
            && other.pads.iter().any(|pad| pad.net == near)
    };
    if let Some(transistor) = others.find(is_transistor) {
        return unsure(&format!("{} switches outside of it", transistor.reference));
    }
    let new = |kind, out, back, diode| {
        Known::Loops(vec![Loop {
            kind,
            chip: part,
            coil,
            switch: near,
            out,
            back,
            diode,
        }])
    };
    let on_near = |own| Pads::on(own, |net| net == near);
    let not_ground = |net: &str| !is_ground(net);
    let input = chip.pins_of(switch, &[Bridge, PowerInput, Input, Supply], not_ground);
    let output = chip.pins_of(switch, &[Output], outside);
    let Some((role, input)) = input else {
        return unsure("no name tells its input");
    };
    let is_fed_behind = input.pads[0].net == far;
    match output {
        Some((_, output)) if is_fed_behind => {
            new("boost", output, chip.grounds(model, switch), None)
        }
        None if is_fed_behind => {
            // Its diode leads to a capacitor. A clamp does not.
            let is_out = |net: &str| outside(net) && capacitors(model, net).next().is_some();
            match diode(model, near, is_out) {
                Some(own) => {
                    let out = Pads::on(own, is_out);
                    let way = [on_near(part), on_near(own)];
                    new("boost", out, chip.grounds(model, switch), Some(way))
                }
                None => unsure("no pin and no diode tells its output"),
            }
        }
        Some(_) if role != Bridge => unsure("no name tells whether it steps up or down"),
        _ if role == Supply => unsure("no name tells its input"),
        _ => {
            let has_own_switch = chip.pins.iter().any(|(pin, _)| pin.role == PowerGround);
            match diode(model, near, is_ground).filter(|_| !has_own_switch) {
                Some(own) => {
                    let way = [on_near(own), on_near(part)];
                    new("buck", input, Pads::on(own, is_ground), Some(way))
                }
                None => new("buck", input, chip.grounds(model, switch), None),
            }
        }
    }
}

/// The diode between the switch node and a net.
fn diode<'p>(
    model: &'p Model<'_>,
    switch: &str,
    is_wanted: impl Fn(&str) -> bool,
) -> Option<&'p Part> {
    let mut parts = model.parts.iter();
    parts.find(|part| {
        prefix_is(&part.reference, &["D"])
            && !is_tvs(part)
            && part.pads.iter().any(|pad| pad.net == switch)
            && part.pads.iter().any(|pad| is_wanted(&pad.net))
    })
}

/// The capacitors between a net and ground.
fn capacitors<'p>(model: &'p Model<'_>, net: &'p str) -> impl Iterator<Item = &'p Part> {
    model.parts.iter().filter(move |part| {
        prefix_is(&part.reference, &["C"])
            && part.pads.iter().any(|pad| pad.net == net)
            && part.pads.iter().any(|pad| is_ground(&pad.net))
    })
}

/// What a loop is like, and what is wrong with it.
fn judge(
    model: &Model<'_>,
    copper: &Copper<'_>,
    own: &Loop<'_>,
    settings: &Settings,
) -> (String, Option<Finding>) {
    let (chip, net) = (&own.chip.reference, own.net());
    let name = format!("{} {chip} with {}", own.kind, own.coil.reference);
    let snubber = snubber(model, own.switch);
    let fixed = own
        .diode
        .as_ref()
        .map_or(0.0, |[from, to]| copper.gap(from, to));
    let mut ways: Vec<(f64, &Part, Option<f64>)> = capacitors(model, net)
        .filter(|part| is_ceramic_capacitor(&part.reference, &part.footprint))
        .map(|part| (part, model.farads(part)))
        .filter(|(_, farads)| farads.is_none_or(|own| own >= LEAST_FARADS * (1.0 - 1e-9)))
        .map(|(part, farads)| {
            let out = copper.gap(&own.out, &Pads::on(part, |own| own == net));
            let back = copper.gap(&Pads::on(part, is_ground), &own.back);
            (fixed + out + back, part, farads)
        })
        .filter(|(mm, _, _)| mm.is_finite())
        .collect();
    ways.sort_by(|left, right| left.0.total_cmp(&right.0));
    let small = settings.small_uf * 1e-6 * (1.0 + 1e-9);
    // A value that cannot be read says nothing.
    let is_small = |farads: Option<f64>| farads.is_none_or(|own| own <= small);
    let has_small = ways
        .iter()
        .any(|(mm, _, farads)| *mm <= settings.max_mm + 1e-6 && is_small(*farads));
    let pad = own.out.pads[0];
    let warning = |text| {
        // The first pad may be one of the diode.
        let is_own = own.out.part.reference == *chip;
        let number = pad.number.as_deref().filter(|_| is_own);
        let own = Finding::new(TestStatus::Warning, text).part(chip);
        own.pad(number).net(net).at(pad.at)
    };
    let Some((mm, nearest, _)) = ways.first() else {
        let text = format!("{name} has no ceramic capacitor between {net} and ground");
        return (format!("{name}: {snubber}"), Some(warning(text)));
    };
    let through = match nearest.value.is_empty() {
        true => nearest.reference.clone(),
        false => format!("{} ({})", nearest.reference, nearest.value),
    };
    let way = format!("{mm:.1} mm from {net} through {through} and back from ground");
    let note = if settings.estimate_inductance && own.diode.is_none() {
        Some(match copper.nh(model, own, nearest) {
            Ok(nh) => format!("{name}: {mm:.1} mm and about {nh:.1} nH from {net} through {through} and back from ground, {snubber}"),
            Err(err) => format!("{name}: {way}, {snubber}. Inductance unavailable: {err}"),
        })
    } else {
        None
    };
    let (text, limit) = if *mm > settings.max_mm + 1e-6 {
        let limit = settings.max_mm;
        (format!("{name}: {way}, more than {limit} mm"), limit)
    } else if *mm > settings.near_mm + 1e-6 && !has_small {
        let small = settings.small_uf;
        let text = format!("{name}: {way}, and none of up to {small} µF is near");
        (text, settings.near_mm)
    } else {
        return (
            note.unwrap_or_else(|| format!("{name}: {way}, {snubber}")),
            None,
        );
    };
    let finding = warning(text).other_part(&nearest.reference);
    let finding = finding.measured(*mm, limit, "mm");
    (
        note.unwrap_or_else(|| format!("{name}: {snubber}")),
        Some(finding),
    )
}

/// A resistor and a capacitor in series from the switch node to ground.
fn snubber(model: &Model<'_>, switch: &str) -> String {
    let across = |prefix: &'static str, from: &str| -> Vec<(&Part, &str)> {
        let parts = model.places();
        let parts = parts.filter(|part| prefix_is(&part.reference, &[prefix]));
        parts
            .filter(|part| part.pads.iter().any(|pad| pad.net == from))
            .flat_map(|part| part.pads.iter().map(move |pad| (part, pad.net.as_str())))
            .filter(|(_, net)| *net != from)
            .collect()
    };
    for [first, second] in [["R", "C"], ["C", "R"]] {
        for (one, between) in across(first, switch) {
            let mut others = across(second, between).into_iter();
            if let Some((other, _)) = others.find(|(_, net)| is_ground(net)) {
                let names = format!("({}, {})", one.reference, other.reference);
                let is_empty = |own: &Part| {
                    let mut empty = model.empty.iter();
                    empty.any(|part| part.reference == own.reference)
                };
                return match is_empty(one) || is_empty(other) {
                    false => format!("a snubber {names}"),
                    true => format!("a place for a snubber {names}"),
                };
            }
        }
    }
    "no place for a snubber".into()
}

/// The copper of the pads.
struct Copper<'a> {
    shapes: &'a [Shape],
    /// The places of its pads in `shapes`, for each part.
    pads: HashMap<&'a str, Vec<usize>>,
    /// Between the outer layers.
    height: f64,
}

impl<'a> Copper<'a> {
    fn on(model: &Model<'a>) -> Self {
        let shapes = &model.board.shapes;
        let mut pads: HashMap<&str, Vec<usize>> = HashMap::new();
        for (index, shape) in shapes.iter().enumerate() {
            if let (Source::Pad, Some(reference)) = (shape.source, shape.reference.as_deref()) {
                pads.entry(reference).or_default().push(index);
            }
        }
        let height = model.height_mm();
        Self {
            shapes,
            pads,
            height,
        }
    }

    fn of(&self, own: &Pads<'_>) -> Vec<usize> {
        let of_part = self.pads.get(own.part.reference.as_str());
        let is_own = |index: &usize| {
            let shape = &self.shapes[*index];
            let at = shape_center(shape);
            let mut pads = own.pads.iter();
            pads.any(|pad| pad.number == shape.pad && distance(pad.at, at) < 1e-6)
        };
        let shapes = of_part.into_iter().flatten().copied();
        shapes.filter(is_own).collect()
    }

    /// The inductance of the loop, by its tracks, vias, and pours. It is said and
    /// not judged: before the board is routed there is none. A loop with a diode
    /// has two ways, and nobody can say it with one number.
    fn nh(&self, model: &Model<'_>, own: &Loop<'_>, capacitor: &Part) -> anyhow::Result<f64> {
        let plate = Plate {
            board: model.board,
            facts: model.facts,
            refilled: &[],
        };
        let (from, to) = (self.of(&own.out), self.of(&own.back));
        loop_nh(plate, &from, &capacitor.reference, &to)
    }

    /// The straight way between the edges of the nearest two pads. Tracks are
    /// never shorter. Between the two sides of the board comes its thickness.
    fn gap(&self, from: &Pads<'_>, to: &Pads<'_>) -> f64 {
        let (from, to) = (self.of(from), self.of(to));
        let pairs = from
            .iter()
            .flat_map(|one| to.iter().map(move |two| (one, two)));
        let pairs = pairs.map(|(one, two)| (&self.shapes[*one], &self.shapes[*two]));
        let gaps = pairs.map(|(one, two)| {
            let through = if one.layer == two.layer {
                0.0
            } else {
                self.height
            };
            filled_separation(&one.occupied, &two.occupied).distance + through
        });
        gaps.fold(f64::INFINITY, f64::min)
    }
}

#[cfg(test)]
mod tests {
    use super::super::model::Design;
    use super::super::test_support::*;
    use crate::ports::TestStatus;
    use crate::validate::validator::Line;
    use pcbcraft_domain::geometry::{BoardGeometry, FootprintName, Point};
    use serde_json::{json, Value};

    /// A board with parts whose pads are 0.6 × 0.5 mm.
    struct Bench {
        board: BoardGeometry,
        design: Design,
    }

    impl Bench {
        fn new() -> Self {
            Self {
                board: quiet(),
                design: Design::default(),
            }
        }

        /// Pads with their net and place, each with the name of its pin.
        fn part(mut self, reference: &str, pads: &[(&str, &str, (f64, f64))]) -> Self {
            for (index, (name, net, (x, y))) in pads.iter().enumerate() {
                let number = (index + 1).to_string();
                let at = Point::new(*x, *y);
                let own = numbered_pad(reference, &number, net, at, &["F.Cu"]);
                self.board.shapes.extend(own);
                if !name.is_empty() {
                    let pin = format!("{reference}.{number}");
                    self.design.pin_names.insert(pin, name.to_string());
                }
            }
            self
        }

        fn capacitor(self, reference: &str, value: &str, net: &str, (x, y): (f64, f64)) -> Self {
            self.valued(reference, value)
                .part(reference, &[("", net, (x, y)), ("", "GND", (x + 1.0, y))])
        }

        fn valued(mut self, reference: &str, value: &str) -> Self {
            self.design.values.insert(reference.into(), value.into());
            self
        }

        fn run_with(&self, settings: Value) -> Line {
            let spec = spec_with("converter-loop", settings);
            let lines = run_with_design(&self.board, &self.design, &spec);
            line(&lines, "converter-loop").clone()
        }

        fn notes(&self) -> Vec<String> {
            let line = self.run_with(json!({}));
            assert_eq!(line.status, TestStatus::Passed, "{:?}", line.details);
            line.notes
        }

        fn warning(&self) -> String {
            let line = self.run_with(json!({}));
            assert_eq!(line.status, TestStatus::Warning, "{:?}", line.notes);
            assert_eq!(line.details.len(), 1, "{:?}", line.details);
            line.texts()[0].to_string()
        }
    }

    /// VIN at 20,20 and GND at 21,20, with the inductor above them.
    fn buck() -> Bench {
        Bench::new()
            .part(
                "U1",
                &[
                    ("VIN", "+12V", (20.0, 20.0)),
                    ("GND", "GND", (21.0, 20.0)),
                    ("SW", "/SW", (20.0, 18.0)),
                    // On ground, but no current comes back through it.
                    ("~{EN}", "GND", (21.0, 21.5)),
                ],
            )
            .part(
                "L1",
                &[("", "/SW", (20.0, 14.0)), ("", "+3V3", (22.0, 14.0))],
            )
            .capacitor("C9", "22uF", "+3V3", (24.0, 14.0))
    }

    fn boost() -> Bench {
        Bench::new()
            .part(
                "U1",
                &[
                    ("VIN", "/BAT", (20.0, 20.0)),
                    ("GND", "GND", (21.0, 20.0)),
                    ("SW", "/SW", (20.0, 18.0)),
                    ("VOUT", "+5V", (21.0, 18.0)),
                ],
            )
            .part(
                "L1",
                &[("", "/SW", (20.0, 14.0)), ("", "/BAT", (22.0, 14.0))],
            )
            .capacitor("C9", "100nF", "/BAT", (20.0, 21.0))
    }

    #[test]
    fn a_buck_is_judged_by_the_capacitor_at_its_input() {
        // Half a millimetre between the edges on each side.
        let near = buck().capacitor("C1", "100nF", "+12V", (20.0, 21.0));
        assert_eq!(
            near.notes(),
            ["buck U1 with L1: 1.0 mm from +12V through C1 (100nF) and back from ground, no place for a snubber"]
        );
        let far = buck().capacitor("C1", "100nF", "+12V", (20.0, 25.0));
        assert_eq!(
            far.warning(),
            "buck U1 with L1: 9.0 mm from +12V through C1 (100nF) and back from ground, more than 6 mm"
        );
        let line = far.run_with(json!({ "maxMm": 10 }));
        assert_eq!(line.status, TestStatus::Passed, "{:?}", line.details);
        let none = "buck U1 with L1 has no ceramic capacitor between +12V and ground";
        assert_eq!(buck().warning(), none);
    }

    #[test]
    fn a_loop_that_is_routed_has_its_inductance_beside_its_length() {
        let mut own = buck().capacitor("C1", "100nF", "+12V", (20.0, 21.0));
        let joined = [
            ("+12V", (20.0, 20.0), (20.0, 21.0)),
            ("GND", (21.0, 20.0), (21.0, 21.0)),
        ];
        let tracks = joined.map(|(net, (x, y), (to_x, to_y))| {
            segment_track(net, "F.Cu", Point::new(x, y), Point::new(to_x, to_y), 0.4)
        });
        own.board.shapes.extend(tracks);
        assert_eq!(
            own.run_with(json!({"estimateInductance": true})).notes,
            ["buck U1 with L1: 1.0 mm and about 1.0 nH from +12V through C1 (100nF) and back from ground, no place for a snubber"]
        );
    }

    #[test]
    fn a_boost_is_judged_by_the_capacitor_at_its_output() {
        let far = boost().capacitor("C1", "100nF", "+5V", (24.0, 14.0));
        assert!(far.warning().contains("mm from +5V through C1"));
        let near = boost().capacitor("C1", "100nF", "+5V", (22.0, 18.0));
        assert!(near.notes()[0].starts_with("boost U1 with L1: "));
    }

    #[test]
    fn a_large_capacitor_does_at_the_pins_and_farther_away_a_small_one_is_missed() {
        let near = buck().capacitor("C1", "22uF", "+12V", (20.0, 21.0));
        assert_eq!(near.run_with(json!({})).status, TestStatus::Passed);
        let farther = || buck().capacitor("C1", "22uF", "+12V", (20.0, 22.4));
        assert_eq!(
            farther().warning(),
            "buck U1 with L1: 3.8 mm from +12V through C1 (22uF) and back from ground, and none of up to 1 µF is near"
        );
        let small = farther().capacitor("C2", "100nF", "+12V", (20.0, 23.2));
        assert_eq!(small.run_with(json!({})).status, TestStatus::Passed);
        // A value that cannot be read says nothing.
        let unknown = farther().valued("C1", "see BOM");
        assert_eq!(unknown.run_with(json!({})).status, TestStatus::Passed);
    }

    #[test]
    fn a_capacitor_that_cannot_hold_the_loop_does_not_count() {
        let none = "buck U1 with L1 has no ceramic capacitor between +12V and ground";
        let own = |value| buck().capacitor("C1", value, "+12V", (20.0, 21.0));
        assert_eq!(own("47pF").warning(), none);
        let mut unfitted = own("100nF");
        unfitted.design.unfitted.insert("C1".into());
        assert_eq!(unfitted.warning(), none);
        let mut electrolytic = own("100uF");
        let name = FootprintName::named("C1", "Capacitor_SMD:CP_Elec_6.3x5.4");
        electrolytic.board.footprints.push(name);
        assert_eq!(electrolytic.warning(), none);
    }

    #[test]
    fn a_capacitor_on_the_other_side_of_the_board_is_as_far_as_the_board_is_thick() {
        let mut behind = buck().capacitor("C1", "100nF", "+12V", (20.0, 20.0));
        for shape in &mut behind.board.shapes {
            if shape.reference.as_deref() == Some("C1") {
                shape.layer = "B.Cu".into();
            }
        }
        assert!(behind.notes()[0].contains(" 3.2 mm from +12V through C1"));
    }

    #[test]
    fn a_diode_beside_the_chip_belongs_to_the_loop() {
        let chip = |bench: Bench, input| {
            let pads = [
                ("IN", input, (20.0, 20.0)),
                ("GND", "GND", (21.0, 20.0)),
                ("SW", "/SW", (20.0, 18.0)),
            ];
            let coil = [("", "/SW", (20.0, 14.0)), ("", "/L", (22.0, 14.0))];
            bench.part("U1", &pads).part("L1", &coil)
        };
        // From SW to the diode 1.5 mm, to the capacitor 0.4 mm, and back 4.6 mm.
        let boost = chip(Bench::new(), "/L")
            .part(
                "D1",
                &[("K", "+9V", (24.0, 18.0)), ("A", "/SW", (22.1, 18.0))],
            )
            .capacitor("C1", "100nF", "+9V", (25.0, 18.0));
        let line = boost.run_with(json!({}));
        assert_eq!(
            line.texts(),
            ["boost U1 with L1: 6.5 mm from +9V through C1 (100nF) and back from ground, more than 6 mm"]
        );
        assert_eq!(line.details[0].pad, None, "the pad is one of the diode");
        // A clamp without a capacitor behind it is no output.
        let clamp = chip(Bench::new(), "/L").part(
            "D1",
            &[("K", "/CLAMP", (24.0, 18.0)), ("A", "/SW", (22.1, 18.0))],
        );
        assert_eq!(
            clamp.notes(),
            ["U1 with L1 is not judged: no pin and no diode tells its output"]
        );
        let buck = chip(Bench::new(), "+24V")
            .part(
                "D1",
                &[("K", "/SW", (22.0, 18.0)), ("A", "GND", (24.0, 18.0))],
            )
            .capacitor("C1", "100nF", "+24V", (20.0, 21.0));
        let note = &buck.notes()[0];
        assert!(note.starts_with("buck U1 with L1: "), "{note}");
        // From the input to the capacitor 0.5 mm, to the diode 3.5 mm, to SW 1.4 mm.
        assert!(note.contains(" 5.4 mm from +24V through C1"), "{note}");
    }

    #[test]
    fn a_charger_switches_the_current_of_its_inner_input() {
        let own = Bench::new()
            .part(
                "U3",
                &[
                    ("VBUS", "/VBUS", (18.0, 20.0)),
                    ("PMID", "/PMID", (20.0, 20.0)),
                    ("GND", "GND", (21.0, 20.0)),
                    ("SW", "/SW", (20.0, 18.0)),
                    ("SYS", "/SYS", (21.0, 18.0)),
                ],
            )
            .part(
                "L4",
                &[("", "/SW", (20.0, 14.0)), ("", "/SYS", (22.0, 14.0))],
            )
            .capacitor("C1", "100nF", "/VBUS", (18.0, 21.0))
            .capacitor("C21", "22uF", "/PMID", (20.0, 23.0));
        assert!(own.warning().contains("mm from /PMID through C21"));
    }

    #[test]
    fn a_buck_boost_has_a_loop_at_each_end() {
        let own = Bench::new()
            .part(
                "U1",
                &[
                    ("VIN", "+BATT", (20.0, 20.0)),
                    ("L1", "/L1", (20.0, 18.0)),
                    ("PGND", "GND", (21.0, 20.0)),
                    ("L2", "/L2", (22.0, 18.0)),
                    ("VOUT", "+3V3", (22.0, 20.0)),
                ],
            )
            .part(
                "L1",
                &[("", "/L1", (20.0, 14.0)), ("", "/L2", (22.0, 14.0))],
            )
            .capacitor("C1", "100nF", "+BATT", (20.0, 21.0))
            .capacitor("C2", "100nF", "+3V3", (22.0, 21.0));
        let notes = own.notes();
        assert_eq!(notes.len(), 2, "{notes:?}");
        assert!(notes[0].contains("from +BATT through C1"), "{notes:?}");
        assert!(notes[1].contains("from +3V3 through C2"), "{notes:?}");
    }

    #[test]
    fn what_is_not_known_for_sure_is_named_and_not_judged() {
        let bridge = buck().part(
            "Q1",
            &[("D", "+12V", (30.0, 20.0)), ("S", "/SW", (32.0, 20.0))],
        );
        assert_eq!(
            bridge.notes(),
            ["U1 with L1 is not judged: Q1 switches outside of it"]
        );
        let mut nameless = buck();
        nameless.design.pin_names.clear();
        assert_eq!(
            nameless.notes(),
            ["U1 with L1 is not judged: the names of its pins are not known"]
        );
        // A buck that makes a negative voltage has its ground pin on that voltage.
        let on = |mut bench: Bench, reference: &str, from: &str, to: &str| {
            for shape in &mut bench.board.shapes {
                if shape.reference.as_deref() == Some(reference)
                    && shape.net.as_deref() == Some(from)
                {
                    shape.net = Some(to.into());
                }
            }
            bench
        };
        assert_eq!(
            on(buck(), "L1", "+3V3", "GND").notes(),
            ["U1 with L1 is not judged: its inductor goes to ground"]
        );
        assert_eq!(
            on(buck(), "U1", "GND", "-5V").notes(),
            ["U1 with L1 is not judged: none of its pins is known to be on ground"]
        );
        let mut both = buck();
        both.design.pin_names.insert("U1.4".into(), "VOUT".into());
        for shape in &mut both.board.shapes {
            if shape.reference.as_deref() == Some("U1") && shape.pad.as_deref() == Some("4") {
                shape.net = Some("+9V".into());
            }
        }
        assert_eq!(
            both.notes(),
            ["U1 with L1 is not judged: no name tells whether it steps up or down"]
        );
    }

    #[test]
    fn a_filter_is_no_converter() {
        let own = Bench::new()
            .part(
                "U1",
                &[
                    ("VDD", "+3V3", (20.0, 20.0)),
                    ("VDDA", "/VDDA", (20.0, 18.0)),
                    ("GND", "GND", (21.0, 20.0)),
                ],
            )
            .part(
                "L1",
                &[("", "+3V3", (20.0, 14.0)), ("", "/VDDA", (22.0, 14.0))],
            );
        let notes = own.notes();
        assert!(notes[0].starts_with("no converter"), "{notes:?}");
    }

    #[test]
    fn a_resistor_and_a_capacitor_at_the_switch_node_are_a_snubber() {
        let own = || {
            buck()
                .capacitor("C1", "100nF", "+12V", (20.0, 21.0))
                .part("R1", &[("", "/SW", (16.0, 18.0)), ("", "/N", (15.0, 18.0))])
                .part("C2", &[("", "/N", (14.0, 18.0)), ("", "GND", (13.0, 18.0))])
        };
        assert!(own().notes()[0].ends_with(", a snubber (R1, C2)"));
        let mut unfitted = own();
        unfitted.design.unfitted.insert("R1".into());
        assert!(unfitted.notes()[0].ends_with(", a place for a snubber (R1, C2)"));
        // The one of the bootstrap does not go to ground.
        let mut bootstrap = own();
        for shape in &mut bootstrap.board.shapes {
            if shape.reference.as_deref() == Some("C2") && shape.net.as_deref() == Some("GND") {
                shape.net = Some("/BST".into());
            }
        }
        assert!(bootstrap.notes()[0].ends_with(", no place for a snubber"));
    }
}

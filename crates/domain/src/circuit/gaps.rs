//! What a circuit does not know. A result is only as good as that.

use super::{Circuit, Element, Part};
use crate::names::letters;

impl Circuit {
    /// Each thing that is left out, as a line for a person.
    pub fn gaps(&self) -> Vec<String> {
        let mut gaps = Vec::new();
        let mut say = |what: &str, is_so: &dyn Fn(&Part) -> bool| {
            let names: Vec<&str> = self
                .parts()
                .iter()
                .filter(|part| is_so(part))
                .map(|part| &*part.name)
                .collect();
            if !names.is_empty() {
                gaps.push(format!("{what}: {}", names.join(", ")));
            }
        };
        say(
            "capacitance as written, without what is lost under voltage",
            &|part| part.as_written && matches!(part.element, Element::Capacitor { .. }),
        );
        say("no ESR", &|part| {
            matches!(part.element, Element::Capacitor { esr: None, .. })
        });
        say("no winding resistance", &|part| {
            matches!(
                part.element,
                Element::Inductor {
                    resistance: None,
                    ..
                } | Element::Bead {
                    resistance: None,
                    ..
                }
            )
        });
        say("inductance that does not fall with the current", &|part| {
            part.as_written && matches!(part.element, Element::Inductor { .. })
        });
        say(
            "a ferrite bead known only by its impedance at 100 MHz, and without what it loses \
             under current, 70 to 85 % of its inductance at a fifth of the rated one",
            &|part| matches!(part.element, Element::Bead { .. }),
        );
        say(
            "a clamp whose voltage does not rise with the current",
            &|part| {
                matches!(&part.element, Element::Diode(diode)
                if diode.breakdown.is_some_and(|own| own.ohms.is_none()))
            },
        );
        say(
            "a fuse as its cold resistance, which neither gets warm nor opens",
            &|part| letters(&part.name) == "F" && matches!(part.element, Element::Resistor { .. }),
        );
        let gate = |part: &Part| match &part.element {
            Element::Mosfet(own) => Some(own.gate.is_some()),
            _ => None,
        };
        say("no gate capacitance, so it switches at once", &|part| {
            gate(part) == Some(false)
        });
        say(
            "gate capacitance that does not grow at a low voltage, and a current in between \
             off and on that is only estimated",
            &|part| gate(part) == Some(true),
        );
        if !self.not_fitted.is_empty() {
            gaps.push(format!(
                "not fitted, so left out: {}",
                self.not_fitted.join(", ")
            ));
        }
        for net in self.nets() {
            if net == self.ground {
                continue;
            }
            let ends = self.parts().iter().filter(|part| part.is_on(net));
            let ends: Vec<&str> = ends.map(|part| &*part.name).collect();
            let others = self.schematic.get(net).into_iter().flatten();
            let others: Vec<&str> = others
                .map(|name| &**name)
                .filter(|name| !ends.contains(name))
                .filter(|name| {
                    let mut known = self.not_fitted.iter().chain(&self.left_out);
                    !known.any(|own| own == name)
                })
                .collect();
            if let ([only], true) = (&ends[..], others.is_empty()) {
                gaps.push(format!("nothing but {only} is on {net}"));
            }
            let (elsewhere, missing): (Vec<&str>, Vec<&str>) =
                others.into_iter().partition(|name| self.models(name));
            for (what, names) in [
                ("but not in the circuit", missing),
                ("but in the circuit only on other nets", elsewhere),
            ] {
                if !names.is_empty() {
                    gaps.push(format!("on {net} {what}: {}", listed(&names)));
                }
            }
        }
        gaps
    }

    /// Whether a part of the circuit stands for one of the schematic. Somebody who
    /// describes it by hand gives it that name, or a longer one for each piece of
    /// it: `U4 leads`.
    fn models(&self, reference: &str) -> bool {
        self.parts().iter().any(|part| {
            let rest = part.name.strip_prefix(reference);
            rest.is_some_and(|rest| !rest.starts_with(|own: char| own.is_alphanumeric()))
        })
    }
}

/// A net can have hundreds of parts.
fn listed(names: &[&str]) -> String {
    const SHOWN: usize = 12;
    if names.len() <= SHOWN {
        return names.join(", ");
    }
    let rest = names.len() - SHOWN;
    format!("{}, and {rest} more", names[..SHOWN].join(", "))
}

#[cfg(test)]
mod tests {
    use super::super::tests::{capacitor, part, resistor};
    use super::super::{Circuit, Element, NetParts};

    #[test]
    fn says_what_is_left_out() {
        let names = |names: &[&str]| names.iter().map(|name| name.to_string()).collect();
        let nets = NetParts::from([
            ("GND".to_string(), names(&["C1", "C2", "U1", "U9"])),
            (
                "VIN".to_string(),
                names(&["C1", "C2", "C3", "D1", "D10", "U1", "U4"]),
            ),
        ]);
        let mut own = Circuit::new("GND", nets).unwrap();
        let mut c1 = part("C1", ["VIN", "GND"], capacitor(1e-5));
        c1.as_written = true;
        own.add(c1).unwrap();
        own.add(part("R1", ["VIN", "plug"], resistor(1.0))).unwrap();
        let bead = Element::Bead {
            ohms: 600.0,
            resistance: Some(0.4),
        };
        own.add(part("FB1", ["plug", "OUT"], bead)).unwrap();
        // Behind the inductance of their own pins.
        own.add(part("D1", ["plug", "GND"], resistor(1.0))).unwrap();
        own.add(part("U4 leads", ["plug", "GND"], resistor(1.0)))
            .unwrap();
        own.add(part("F1", ["plug", "GND"], resistor(0.1))).unwrap();
        own.skip("C3");
        assert_eq!(
            own.gaps(),
            [
                "capacitance as written, without what is lost under voltage: C1",
                "no ESR: C1",
                "a ferrite bead known only by its impedance at 100 MHz, and without what it loses \
                 under current, 70 to 85 % of its inductance at a fifth of the rated one: FB1",
                "a fuse as its cold resistance, which neither gets warm nor opens: F1",
                "not fitted, so left out: C3",
                "on VIN but not in the circuit: C2, D10, U1",
                "on VIN but in the circuit only on other nets: D1, U4",
                "nothing but FB1 is on OUT",
            ]
        );
    }
}

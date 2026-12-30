//! Mistakes that a person makes in a schematic, made on purpose in a copy of the
//! connections. A test is good when it notices them.

use std::collections::{BTreeMap, BTreeSet};

use super::wiring::{Level, Wiring};
use crate::names::natural;

/// Parts and nets are numbers in the [`Wiring`], pins numbers in the model.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub enum Mistake {
    /// Two pins of a part have the net of each other.
    Swapped { part: usize, pins: [usize; 2] },
    /// The same pin of two equal parts, each with the net of the other.
    Exchanged { parts: [usize; 2], pin: usize },
    /// A pin that nothing is connected to.
    Open { part: usize, pin: usize },
    /// An input that is tied to a supply, but to the other one.
    Tied { part: usize, pin: usize, to: usize },
    /// A resistor to a supply that is missing.
    NoPull { net: usize, pull: usize },
}

/// A mistake as a person reads it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Told {
    pub kind: &'static str,
    pub text: String,
    pub parts: Vec<String>,
    /// `U2.19`.
    pub pins: Vec<String>,
    pub nets: Vec<String>,
}

/// What somebody looks at, as far as the source tells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Seen {
    /// Which pins of each model its architecture names.
    pins: Vec<Vec<bool>>,
    /// Nets that lead somewhere: to another pin, or into the test.
    pub(super) nets: Vec<bool>,
}

/// A line of a bus has at least two others beside it.
const BUS: usize = 3;

/// What names have in common that a person mixes up: `D0` and `D5`, `1A` and
/// `2A`, `Q` and `~{Q}`, or the `A` of two gates.
fn stem(name: &str) -> Option<String> {
    let name = name.replace("~{", "").replace('}', "").to_ascii_lowercase();
    let is_letter = |ch: char| !ch.is_ascii_digit();
    let own: String = name.chars().filter(|ch| is_letter(*ch)).collect();
    own.contains(char::is_alphabetic).then_some(own)
}

/// Names with one stem, each group in the order of its numbers.
fn families<'a>(names: impl Iterator<Item = (usize, &'a str)>) -> Vec<Vec<usize>> {
    let mut found: BTreeMap<String, Vec<(usize, &str)>> = BTreeMap::new();
    for (pin, name) in names {
        if let Some(stem) = stem(name) {
            found.entry(stem).or_default().push((pin, name));
        }
    }
    let families = found.into_values().map(|mut own| {
        own.sort_by_cached_key(|(_, name)| natural(name));
        own.into_iter().map(|(pin, _)| pin).collect()
    });
    families.collect()
}

/// One of each list in turn, so that a limit leaves out some of every kind.
fn in_turn(lists: Vec<Vec<Mistake>>) -> Vec<Mistake> {
    let mut lists: Vec<_> = lists.into_iter().map(Vec::into_iter).collect();
    let mut own = Vec::new();
    loop {
        let before = own.len();
        own.extend(lists.iter_mut().filter_map(Iterator::next));
        if own.len() == before {
            return own;
        }
    }
}

/// A pin of a part that a mistake can be made with.
struct End {
    pin: usize,
    net: usize,
    is_input: bool,
    /// Its net is a supply that is on from the start.
    is_tied: bool,
}

impl Wiring {
    /// The mistakes that change the connections, the most usual ones first. A
    /// pin that its model does not look at can be connected to anything.
    pub fn mistakes(&self, seen: &Seen) -> Vec<Mistake> {
        let is_used = |part: usize, pin: usize| seen.pins[self.parts[part].model][pin];
        // Each with how far apart the two are, or how far down the pin is.
        let mut near = Vec::new();
        let mut far = Vec::new();
        let mut controls = Vec::new();
        let mut open = Vec::new();
        let mut tied = Vec::new();
        for part in 0..self.parts.len() {
            let ends = self.ends(part);
            let mut pairs: BTreeMap<[usize; 2], usize> = BTreeMap::new();
            for own in self.all_families(part, &ends) {
                for (place, one) in own.iter().enumerate() {
                    for (apart, other) in own[place + 1..].iter().enumerate() {
                        let pair = [*one.min(other), *one.max(other)];
                        let least = pairs.entry(pair).or_insert(usize::MAX);
                        *least = (*least).min(apart + 1);
                    }
                }
            }
            let is_wanted =
                |[one, other]: &[usize; 2]| is_used(part, *one) || is_used(part, *other);
            for (pins, apart) in pairs.iter().filter(|(pins, _)| is_wanted(pins)) {
                let list = if *apart == 1 { &mut near } else { &mut far };
                list.push((*apart, Mistake::Swapped { part, pins: *pins }));
            }
            let own = self.controls(&ends);
            for (place, one) in own.iter().enumerate() {
                for other in &own[place + 1..] {
                    let pins = [one.pin.min(other.pin), one.pin.max(other.pin)];
                    let is_new = !pairs.contains_key(&pins) && is_wanted(&pins);
                    if is_new && !(one.is_tied && other.is_tied) {
                        controls.push((pins[1] - pins[0], Mistake::Swapped { part, pins }));
                    }
                }
            }
            for own in ends.iter().filter(|own| is_used(part, own.pin)) {
                let pin = own.pin;
                open.push((pin, Mistake::Open { part, pin }));
                let other = self.other_supply(own.net).filter(|_| own.is_input);
                tied.extend(other.map(|to| (pin, Mistake::Tied { part, pin, to })));
            }
        }
        let pulls = self.nets.iter().enumerate();
        // A resistor cannot pull a supply that is there anyway.
        let pulls = pulls.filter(|(_, own)| own.level.is_none());
        let pulls = pulls.flat_map(|(net, own)| {
            (0..own.pulls.len()).map(move |pull| (pull, Mistake::NoPull { net, pull }))
        });
        let lists = [
            near,
            open,
            pulls.collect(),
            tied,
            controls,
            self.exchanged(seen),
            far,
        ];
        let plain = self.plain(seen);
        let lists = lists.into_iter().map(|mut own| {
            own.sort_by_key(|(place, _)| *place);
            let own = own.into_iter().map(|(_, own)| own);
            own.filter(|own| plain != self.with(own).plain(seen))
                .collect()
        });
        in_turn(lists.collect())
    }

    /// The pins with a net, but not those that only feed the part.
    fn ends(&self, part: usize) -> Vec<End> {
        let own = &self.parts[part];
        let pins = self.models[own.model].pins.iter().enumerate();
        let ends = pins.zip(&own.nets).filter_map(|((pin, model), net)| {
            let net = (*net)?;
            let is_tied = self.nets[net].level.is_some();
            (!(model.is_supply && is_tied)).then_some(End {
                pin,
                net,
                is_input: model.is_input && !model.is_supply,
                is_tied,
            })
        });
        ends.collect()
    }

    fn all_families(&self, part: usize, ends: &[End]) -> Vec<Vec<usize>> {
        let pins = &self.models[self.parts[part].model].pins;
        let mut own = families(ends.iter().map(|own| (own.pin, &*pins[own.pin].name)));
        own.extend(self.lines(ends));
        own
    }

    /// Pins whose nets are lines of one bus.
    fn lines(&self, ends: &[End]) -> Vec<Vec<usize>> {
        let signals = ends.iter().filter(|own| !own.is_tied);
        families(signals.map(|own| (own.pin, &*self.nets[own.net].name)))
    }

    /// The inputs that are no line of a bus.
    fn controls<'a>(&self, ends: &'a [End]) -> Vec<&'a End> {
        let lines = self.lines(ends);
        let buses = lines.into_iter().filter(|own| own.len() >= BUS);
        let buses: BTreeSet<usize> = buses.flatten().collect();
        let own = ends.iter();
        own.filter(|own| own.is_input && !buses.contains(&own.pin))
            .collect()
    }

    fn exchanged(&self, seen: &Seen) -> Vec<(usize, Mistake)> {
        let controls = (0..self.parts.len()).map(|part| {
            let ends = self.ends(part);
            let own = self.controls(&ends);
            own.into_iter().map(|own| own.pin).collect()
        });
        let controls: Vec<BTreeSet<usize>> = controls.collect();
        let mut found = Vec::new();
        for (one, own) in self.parts.iter().enumerate() {
            for (other, theirs) in self.parts.iter().enumerate().skip(one + 1) {
                if own.model != theirs.model {
                    continue;
                }
                let pins = controls[one].intersection(&controls[other]);
                let pins = pins.filter(|pin| seen.pins[own.model][**pin]);
                found.extend(pins.map(|pin| {
                    let parts = [one, other];
                    (other - one, Mistake::Exchanged { parts, pin: *pin })
                }));
            }
        }
        found
    }

    /// A net with the level that this one does not have.
    fn other_supply(&self, net: usize) -> Option<usize> {
        let wanted = match self.nets[net].level? {
            Level::High => Level::Low,
            Level::Low => Level::High,
        };
        self.nets.iter().position(|own| own.level == Some(wanted))
    }

    /// The connections with a mistake in them. They have the same nets, so a
    /// test fits them as before.
    pub fn with(&self, mistake: &Mistake) -> Self {
        let mut own = self.clone();
        match *mistake {
            Mistake::Swapped { part, pins } => own.parts[part].nets.swap(pins[0], pins[1]),
            Mistake::Exchanged { parts, pin } => {
                let [one, other] = parts.map(|part| self.parts[part].nets[pin]);
                own.parts[parts[0]].nets[pin] = other;
                own.parts[parts[1]].nets[pin] = one;
            }
            Mistake::Open { part, pin } => own.parts[part].nets[pin] = None,
            Mistake::Tied { part, pin, to } => own.parts[part].nets[pin] = Some(to),
            Mistake::NoPull { net, pull } => {
                own.nets[net].pulls.remove(pull);
            }
        }
        own
    }

    /// All that decides what the circuit does: which models are on which nets,
    /// and which nets are pulled where. Two supplies with one level are the same,
    /// and so are two parts, whatever they are called. A net that leads nowhere is
    /// none.
    fn plain(&self, seen: &Seen) -> Plain {
        let place = |net: usize| match self.nets[net].level {
            Some(Level::High) => Place::High,
            Some(Level::Low) => Place::Low,
            None if seen.nets[net] => Place::Net(net),
            None => Place::Nowhere,
        };
        let parts = self.parts.iter().map(|part| {
            let nets = part
                .nets
                .iter()
                .map(|net| net.map_or(Place::Nowhere, place));
            (part.model, nets.collect())
        });
        let mut parts: Vec<_> = parts.collect();
        parts.sort();
        let pulls = self.nets.iter().enumerate().flat_map(|(net, own)| {
            let pulls = own.pulls.iter();
            pulls.map(move |pull| (net, place(pull.supply)))
        });
        let pulls = pulls.collect();
        Plain { parts, pulls }
    }

    /// What the source of the models and tests looks at. A word in a comment
    /// counts too: better one mistake too many than one that nobody hears of.
    pub fn seen(&self, source: &str) -> Seen {
        let nets = self.nets.iter().zip(self.idents()).enumerate();
        let nets = nets.map(|(net, (own, ident))| {
            let is_shared = own.goes_on || self.pins_on(net).len() > 1;
            own.level.is_some() || is_shared || source.contains(&ident)
        });
        Seen {
            pins: self.used_pins(source),
            nets: nets.collect(),
        }
    }

    /// Which pins of each model the source names. When it has no architecture
    /// for a model, all count as named.
    fn used_pins(&self, source: &str) -> Vec<Vec<bool>> {
        let source = source.to_ascii_lowercase();
        let words = source.split(|ch: char| !(ch.is_ascii_alphanumeric() || ch == '_'));
        let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
        let mut named: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        let mut current = None;
        for (index, word) in words.iter().enumerate() {
            let next = |far: usize| words.get(index + far).copied();
            if *word == "architecture" && next(2) == Some("of") {
                current = next(3);
                named.entry(current.unwrap_or_default()).or_default();
            } else if *word == "entity" && next(2) == Some("is") {
                current = None;
            }
            if let Some(own) = current.and_then(|own| named.get_mut(own)) {
                own.insert(word);
            }
        }
        let models = self.models.iter().map(|model| {
            let own = named.get(&*model.name.to_ascii_lowercase());
            let ports = model.ports().into_iter();
            ports
                .map(|port| own.is_none_or(|own| own.contains(&*port.to_ascii_lowercase())))
                .collect()
        });
        models.collect()
    }

    /// Pins with a net that no model looks at.
    pub fn unused(&self, seen: &Seen) -> Vec<String> {
        let parts = (0..self.parts.len()).flat_map(|part| {
            let ends = self.ends(part).into_iter();
            let ends = ends.filter(move |own| !seen.pins[self.parts[part].model][own.pin]);
            ends.map(move |own| self.pin_name(part, own.pin))
        });
        parts.collect()
    }

    /// A pin as `U2.19`.
    fn pin_name(&self, part: usize, pin: usize) -> String {
        let own = &self.parts[part];
        let number = &self.models[own.model].pins[pin].number;
        format!("{}.{number}", own.reference)
    }

    /// One name for a part that is there twice.
    fn names<const N: usize>(&self, parts: [usize; N]) -> Vec<String> {
        let mut own = parts
            .map(|part| self.parts[part].reference.clone())
            .to_vec();
        own.dedup();
        own
    }

    pub fn tell(&self, mistake: &Mistake) -> Told {
        let shown = |part: usize, pin: usize| {
            let name = &self.models[self.parts[part].model].pins[pin].name;
            let own = self.pin_name(part, pin);
            match name.trim() {
                "" | "~" => own,
                name => format!("{own} ({name})"),
            }
        };
        let on = |part: usize, pin: usize| {
            let net = self.parts[part].nets[pin];
            net.map_or(String::new(), |net| self.nets[net].name.clone())
        };
        let two = |kind, ends: [(usize, usize); 2]| {
            let [one, other] = ends.map(|(part, pin)| shown(part, pin));
            let nets = ends.map(|(part, pin)| on(part, pin));
            Told {
                kind,
                text: format!("{one} and {other} {kind}: {} and {}", nets[0], nets[1]),
                parts: self.names(ends.map(|(part, _)| part)),
                pins: ends.map(|(part, pin)| self.pin_name(part, pin)).into(),
                nets: nets.into(),
            }
        };
        match *mistake {
            Mistake::Swapped { part, pins } => two("swapped", pins.map(|pin| (part, pin))),
            Mistake::Exchanged { parts, pin } => two("exchanged", parts.map(|part| (part, pin))),
            Mistake::Open { part, pin } => Told {
                kind: "open",
                text: format!("{} open, not on {}", shown(part, pin), on(part, pin)),
                parts: self.names([part]),
                pins: vec![self.pin_name(part, pin)],
                nets: vec![on(part, pin)],
            },
            Mistake::Tied { part, pin, to } => {
                let to = &self.nets[to].name;
                Told {
                    kind: "tied",
                    text: format!("{} on {to}, not on {}", shown(part, pin), on(part, pin)),
                    parts: self.names([part]),
                    pins: vec![self.pin_name(part, pin)],
                    nets: vec![on(part, pin), to.clone()],
                }
            }
            Mistake::NoPull { net, pull } => {
                let own = &self.nets[net];
                let pull = &own.pulls[pull];
                let supply = &self.nets[pull.supply].name;
                Told {
                    kind: "missing",
                    text: format!(
                        "{} missing, which pulls {} to {supply}",
                        pull.reference, own.name
                    ),
                    parts: vec![pull.reference.clone()],
                    pins: Vec::new(),
                    nets: vec![own.name.clone(), supply.clone()],
                }
            }
        }
    }
}

/// A circuit without its names. Two that are equal do the same.
#[derive(PartialEq)]
struct Plain {
    /// The model of each part, and where its pins are. In order, so that it does not
    /// matter which part comes first.
    parts: Vec<(usize, Vec<Place>)>,
    /// Nets, and where they are pulled.
    pulls: BTreeSet<(usize, Place)>,
}

/// Where a pin is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Place {
    High,
    Low,
    Net(usize),
    Nowhere,
}

#[cfg(test)]
pub(super) mod tests {
    use super::super::wiring::{Model, ModelPin, Net, Placed, Pull};
    use super::*;

    const HIGH: usize = 0;
    const LOW: usize = 1;

    /// `inputs` and `outputs` as number and name, and the two supply pins.
    fn model(name: &str, inputs: &[(&str, &str)], outputs: &[(&str, &str)]) -> Model {
        let pin = |own: &(&str, &str), is_input, is_supply| ModelPin {
            number: own.0.into(),
            name: own.1.into(),
            is_input,
            is_supply,
        };
        let supplies = [("20", "VCC"), ("10", "GND")];
        let pins = inputs.iter().map(|own| pin(own, true, false));
        let pins = pins.chain(outputs.iter().map(|own| pin(own, false, false)));
        Model {
            name: name.into(),
            pins: pins
                .chain(supplies.iter().map(|own| pin(own, true, true)))
                .collect(),
        }
    }

    fn nets(names: &[&str]) -> Vec<Net> {
        let level = |net| match net {
            HIGH => Some(Level::High),
            LOW => Some(Level::Low),
            _ => None,
        };
        let names = ["VCC", "GND"].iter().chain(names).enumerate();
        let nets = names.map(|(net, name)| Net {
            name: name.to_string(),
            level: level(net),
            ..Net::default()
        });
        nets.collect()
    }

    /// A part whose last two pins are its supply.
    fn part(reference: &str, nets: &[usize]) -> Placed {
        let nets = nets.iter().chain(&[HIGH, LOW]);
        Placed {
            reference: reference.into(),
            model: 0,
            nets: nets.map(|net| Some(*net)).collect(),
        }
    }

    fn pull(reference: &str) -> Pull {
        Pull {
            reference: reference.into(),
            supply: HIGH,
        }
    }

    /// Two latches on three lines of a bus, each with a strobe that is pulled up.
    pub(in super::super) fn latches() -> Wiring {
        let inputs = [
            ("1", "D0"),
            ("2", "D1"),
            ("3", "D2"),
            ("4", "LE"),
            ("5", "~{OE}"),
        ];
        let mut nets = nets(&["/D0", "/D1", "/D2", "/STROBE", "/CLOCK", "/A", "/B"]);
        nets[5].pulls = vec![pull("R1"), pull("R2")];
        nets[6].pulls = vec![pull("R3")];
        Wiring {
            models: vec![model("latch", &inputs, &[("6", "Q")])],
            parts: vec![
                part("U1", &[2, 3, 4, 5, LOW, 7]),
                part("U2", &[2, 3, 4, 6, LOW, 8]),
            ],
            nets,
            settle: "50 ns".into(),
        }
    }

    /// The source names every net, and no model.
    pub(in super::super) fn all(own: &Wiring) -> Seen {
        let nets: String = own.idents().concat();
        own.seen(&nets)
    }

    fn texts(own: &Wiring, seen: &Seen, kind: &str) -> Vec<String> {
        let told = own.mistakes(seen).iter().map(|one| own.tell(one)).collect();
        let told: Vec<Told> = told;
        let told = told.into_iter().filter(|own| own.kind == kind);
        told.map(|own| own.text).collect()
    }

    #[test]
    fn a_person_mixes_up_names_that_are_alike() {
        let names = [
            "D0", "1A", "D10", "Q", "D2", "2A", "~{Q}", "3", "", "~", "CLK",
        ];
        let own = families(names.into_iter().enumerate());
        assert_eq!(own, [vec![1, 5], vec![10], vec![0, 4, 2], vec![3, 6]]);
    }

    #[test]
    fn the_first_of_every_kind_comes_before_the_second() {
        let own = latches();
        let kinds = own.mistakes(&all(&own));
        let kinds: Vec<_> = kinds.iter().map(|one| own.tell(one).kind).collect();
        assert_eq!(
            kinds[..8],
            [
                "swapped",
                "open",
                "missing",
                "tied",
                "swapped",
                "exchanged",
                "swapped",
                "swapped"
            ]
        );
    }

    #[test]
    fn mistakes_are_told_with_their_pins_and_nets() {
        let own = latches();
        let swapped = texts(&own, &all(&own), "swapped");
        assert_eq!(
            swapped[0],
            "U1.1 (D0) and U1.2 (D1) swapped: /D0 and /D1".to_string()
        );
        // Three pairs of the bus, and the strobe with the enable, on each part.
        assert_eq!(swapped.len(), 8);
        assert!(swapped.contains(&"U2.4 (LE) and U2.5 (~{OE}) swapped: /CLOCK and GND".into()));
        let open = texts(&own, &all(&own), "open");
        assert_eq!(open[0], "U1.1 (D0) open, not on /D0");
        // Six pins on each part: a supply that is missing is no mistake of logic.
        assert_eq!(open.len(), 12);
        assert_eq!(
            texts(&own, &all(&own), "tied"),
            [
                "U1.5 (~{OE}) on VCC, not on GND",
                "U2.5 (~{OE}) on VCC, not on GND"
            ]
        );
        let one = Mistake::Exchanged {
            parts: [0, 1],
            pin: 3,
        };
        assert_eq!(
            own.tell(&one),
            Told {
                kind: "exchanged",
                text: "U1.4 (LE) and U2.4 (LE) exchanged: /STROBE and /CLOCK".into(),
                parts: vec!["U1".into(), "U2".into()],
                pins: vec!["U1.4".into(), "U2.4".into()],
                nets: vec!["/STROBE".into(), "/CLOCK".into()],
            }
        );
    }

    #[test]
    fn a_mistake_that_leaves_the_same_circuit_is_none() {
        let own = latches();
        // R1 and R2 do the same, and both enables are on GND.
        assert_eq!(
            texts(&own, &all(&own), "missing"),
            ["R3 missing, which pulls /CLOCK to VCC"]
        );
        assert_eq!(
            texts(&own, &all(&own), "exchanged"),
            ["U1.4 (LE) and U2.4 (LE) exchanged: /STROBE and /CLOCK"]
        );
        // Two chips on one bus that differ only in their address.
        let inputs = [("1", "SDA"), ("2", "SCL"), ("3", "A0")];
        let chips = Wiring {
            models: vec![model("chip", &inputs, &[])],
            parts: vec![part("U1", &[2, 3, LOW]), part("U2", &[2, 3, HIGH])],
            nets: nets(&["/SDA", "/SCL"]),
            settle: "50 ns".into(),
        };
        assert!(texts(&chips, &all(&chips), "exchanged").is_empty());
    }

    #[test]
    fn a_mistake_changes_only_what_it_says() {
        let own = latches();
        for one in own.mistakes(&all(&own)) {
            let wrong = own.with(&one);
            let names = |own: &Wiring| own.nets.iter().map(|net| net.name.clone()).collect();
            let (before, after): (Vec<_>, Vec<_>) = (names(&own), names(&wrong));
            assert_eq!(before, after, "a test fits as before");
            let parts = own.parts.iter().zip(&wrong.parts);
            let pins = parts.flat_map(|(own, wrong)| own.nets.iter().zip(&wrong.nets));
            let changed = pins.filter(|(own, wrong)| own != wrong).count();
            assert_eq!(changed, own.tell(&one).pins.len(), "{one:?}");
        }
    }

    #[test]
    fn a_pin_that_no_model_names_is_left_alone() {
        let own = latches();
        let source = "entity test is end; architecture a of test is begin p5 end;
            architecture model of LATCH is signal kept: std_logic; begin
              P6 <= p1 and p2 when p4; -- p3
            end; entity other is end;";
        let seen = own.seen(source);
        let named: Vec<&str> = own.models[0]
            .pins
            .iter()
            .zip(&seen.pins[0])
            .filter(|(_, used)| **used)
            .map(|(pin, _)| &*pin.number)
            .collect();
        // One in a comment counts: a mistake too many is seen, one too few is not.
        assert_eq!(named, ["1", "2", "3", "4", "6"]);
        assert_eq!(own.unused(&seen), ["U1.5", "U2.5"]);
        assert!(texts(&own, &seen, "tied").is_empty());
        assert!(own.unused(&all(&own)).is_empty(), "no model to look into");
    }

    #[test]
    fn an_output_that_leads_nowhere_can_be_anywhere() {
        let mut own = latches();
        let of_outputs = |own: &Wiring, source: &str| {
            let open = texts(own, &own.seen(source), "open");
            let open = open.into_iter().filter(|text| text.contains("(Q)"));
            open.collect::<Vec<_>>()
        };
        // Each output is alone on its net, and nobody asks for its level.
        assert!(of_outputs(&own, "").is_empty());
        assert_eq!(
            of_outputs(&own, "port map (\\/A\\ => a);"),
            ["U1.6 (Q) open, not on /A"]
        );
        // A connector is on it, so somebody may miss the signal.
        own.nets[8].goes_on = true;
        assert_eq!(of_outputs(&own, ""), ["U2.6 (Q) open, not on /B"]);
    }
}

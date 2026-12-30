//! A part as it is and the same part with a mistake, side by side on random
//! levels. What a chip does is known to its model alone, so the simulator says
//! whether the mistake changes anything.

use super::messages::Said;
use super::mistakes::{Mistake, Seen};
use super::wiring::{line, Level, Wiring};

/// The entity to run.
pub const TWINS: &str = "pcbcraft_twins";
/// Begins the report of its answer.
const ANSWER: &str = "pcbcraft twins";
const STEPS: usize = 20_000;
/// So often each pin must have had an effect before "no difference" says that two
/// are equal. Two that are not equal have different levels in half of the steps,
/// so they show it about half as often as one of them has an effect.
const ENOUGH: usize = 32;

/// What a mistake does to the part alone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Alone {
    /// The part behaves in another way.
    Differs,
    /// The pins are equal, as the inputs of a gate.
    Same,
    /// No difference was seen, and that proves nothing.
    Unknown,
}

/// What stands at the pins of a copy.
#[derive(Clone, Copy)]
enum At {
    Net(Option<usize>),
    Signal(&'static str),
}

impl Wiring {
    /// The VHDL that compares, on the nets that lead somewhere: an output that
    /// nobody uses may do what it wants. `None` for a mistake that is not at a part.
    pub fn twins(&self, mistake: &Mistake, seen: &Seen) -> Option<String> {
        let parts: Vec<usize> = match *mistake {
            Mistake::Swapped { part, .. }
            | Mistake::Open { part, .. }
            | Mistake::Tied { part, .. } => vec![part],
            Mistake::Exchanged { parts, .. } => parts.into(),
            Mistake::NoPull { .. } => return None,
        };
        let other = self.with(mistake);
        let mut nets: Vec<usize> = Vec::new();
        for own in [self, &other] {
            let on = parts.iter().flat_map(|part| &own.parts[*part].nets);
            nets.extend(on.flatten().filter(|net| seen.nets[**net]));
        }
        nets.sort_unstable();
        nets.dedup();
        let place = |net: usize| nets.binary_search(&net).ok();
        let copy = |own: &Self, name: &str, instead: Option<(usize, &'static str)>| {
            let parts = parts.iter().map(|part| {
                let nets = own.parts[*part].nets.iter().enumerate();
                let at: Vec<At> = nets
                    .map(|(pin, net)| match instead {
                        Some((own, signal)) if own == pin => At::Signal(signal),
                        _ => At::Net(net.and_then(place)),
                    })
                    .collect();
                self.instance(*part, name, &at)
            });
            parts.collect::<String>()
        };

        let last = nets.len().checked_sub(1)?;
        let mut text = String::new();
        let own = &mut text;
        line(
            own,
            "library ieee; use ieee.std_logic_1164.all; use ieee.math_real.all;",
        );
        line(own, &format!("entity {TWINS} is end;"));
        line(own, &format!("architecture compare of {TWINS} is"));
        line(
            own,
            &format!("  subtype nets is std_logic_vector(0 to {last});"),
        );
        // A supply keeps its level, and only a net that a part can drive is let go.
        let rules = nets.iter().map(|net| match self.nets[*net].level {
            Some(Level::High) => '1',
            Some(Level::Low) => '0',
            None if parts.iter().any(|part| self.can_drive(*part, *net)) => 'Z',
            None => '-',
        });
        let rules: String = rules.collect();
        line(own, &format!("  constant rules: nets := \"{rules}\";"));
        line(own, "  signal s, right, wrong, one, two: nets;");
        line(own, "  signal not_one, not_two: std_logic;");
        line(own, "begin");
        line(own, "  right <= s; wrong <= s; one <= s; two <= s;");
        own.push_str(&copy(self, "right", None));
        own.push_str(&copy(&other, "wrong", None));
        let mut ends = [0, 0];
        let mut is_input = [false, false];
        if let Mistake::Swapped { part, pins } = *mistake {
            let own_part = &self.parts[part];
            let both = [("one", "not_one"), ("two", "not_two")];
            for (index, ((name, signal), pin)) in both.into_iter().zip(pins).enumerate() {
                let Some(at) = own_part.nets[pin].and_then(place) else {
                    continue;
                };
                line(own, &format!("  {signal} <= not to_x01({name}({at}));"));
                own.push_str(&copy(self, name, Some((pin, signal))));
                ends[index] = at;
                is_input[index] = self.models[own_part.model].pins[pin].is_input;
            }
        }
        let [one, two] = ends;
        // An input has an effect when its inverse makes a difference, and an
        // output when it was seen high and low.
        let count = |is_input: bool, name: &str, at: usize| {
            match is_input {
            true => format!("if {name} /= right then low_{name} := low_{name} + 1; high_{name} := high_{name} + 1; end if;"),
            false => format!(
                "if s({at}) = 'Z' and right({at}) = '0' then low_{name} := low_{name} + 1; end if;\n      \
                 if s({at}) = 'Z' and right({at}) = '1' then high_{name} := high_{name} + 1; end if;"
            ),
        }
        };
        let counts = [
            count(is_input[0], "one", one),
            count(is_input[1], "two", two),
        ];
        line(own, &process(&counts.join("\n      ")));
        line(own, "end;");
        Some(text)
    }

    /// Whether one of its pins on this net can be an output.
    fn can_drive(&self, part: usize, net: usize) -> bool {
        let own = &self.parts[part];
        let mut pins = self.models[own.model].pins.iter().zip(&own.nets);
        pins.any(|(pin, on)| *on == Some(net) && !pin.is_input)
    }

    fn instance(&self, part: usize, copy: &str, at: &[At]) -> String {
        let model = &self.models[self.parts[part].model];
        let ports = model.ports().into_iter().zip(at);
        let ports = ports.map(|(port, at)| match at {
            At::Net(Some(net)) => format!("{port} => {copy}({net})"),
            At::Net(None) => format!("{port} => open"),
            At::Signal(name) => format!("{port} => {name}"),
        });
        let ports = ports.collect::<Vec<_>>().join(", ");
        format!(
            "  {copy}_{part}: entity work.{} port map ({ports});\n",
            model.name
        )
    }
}

/// Drives all copies alike and compares them. It ends with a failure, because
/// that stops a simulation in every version of VHDL.
fn process(counts: &str) -> String {
    format!(
        "  process
    variable seed_1, seed_2: positive := 1;
    variable random: real;
    variable differs, low_one, high_one, low_two, high_two: natural := 0;
  begin
    for step in 1 to {STEPS} loop
      for net in nets'range loop
        uniform(seed_1, seed_2, random);
        if rules(net) = '0' or rules(net) = '1' then s(net) <= rules(net);
        elsif rules(net) = 'Z' and random < 0.5 then s(net) <= 'Z';
        elsif random < 0.75 and (rules(net) = 'Z' or random < 0.5) then s(net) <= '0';
        else s(net) <= '1';
        end if;
      end loop;
      wait for 1 us;
      if wrong /= right then differs := 1; exit; end if;
      {counts}
    end loop;
    report \"{ANSWER} \" & integer'image(differs)
      & \" \" & integer'image(low_one) & \" \" & integer'image(high_one)
      & \" \" & integer'image(low_two) & \" \" & integer'image(high_two) severity failure;
    wait;
  end process;"
    )
}

impl Alone {
    /// How long the comparison goes on at most, as the simulator takes a time.
    pub const TIME: &'static str = "100ms";

    /// Reads what [`Wiring::twins`] reports. Without its report nothing is known.
    pub fn read(said: &Said, mistake: &Mistake) -> Self {
        // What the simulator says of the failure can stand behind it.
        let texts = said.messages.iter().rev();
        let mut texts = texts.filter_map(|own| own.text.lines().next());
        let counts = texts.find_map(|text| text.strip_prefix(ANSWER));
        let counts = counts.map(|own| own.split_whitespace().map(str::parse::<usize>));
        let counts = counts.map(Iterator::collect::<Result<Vec<usize>, _>>);
        let Some(Ok(counts)) = counts else {
            return Self::Unknown;
        };
        match counts[..] {
            [1, ..] => Self::Differs,
            // An open pin that makes no difference has shown no effect at all.
            [0, ref effects @ ..]
                if matches!(mistake, Mistake::Swapped { .. })
                    && effects.iter().all(|count| *count >= ENOUGH) =>
            {
                Self::Same
            }
            _ => Self::Unknown,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::super::mistakes::tests::{all, latches};
    use super::*;

    const SWAPPED: Mistake = Mistake::Swapped {
        part: 0,
        pins: [0, 1],
    };
    const OPEN: Mistake = Mistake::Open { part: 0, pin: 0 };

    fn read(text: &str, mistake: &Mistake) -> Alone {
        Alone::read(&Said::read(text), mistake)
    }

    #[test]
    fn a_part_stands_beside_its_copy_with_the_mistake() {
        let own = latches();
        let text = own.twins(&SWAPPED, &all(&own)).unwrap();
        // VCC, GND, three lines of the bus, the strobe, and the output.
        for wanted in [
            "constant rules: nets := \"10----Z\";",
            "right_0: entity work.latch port map (p1 => right(2), p2 => right(3), p3 => right(4), p4 => right(5), p5 => right(1), p6 => right(6), p20 => right(0), p10 => right(1));",
            "wrong_0: entity work.latch port map (p1 => wrong(3), p2 => wrong(2),",
            "not_one <= not to_x01(one(2));",
            "one_0: entity work.latch port map (p1 => not_one, p2 => one(3),",
            "two_0: entity work.latch port map (p1 => two(2), p2 => not_two,",
        ] {
            assert!(text.contains(wanted), "{wanted} is not in {text}");
        }
        assert!(!text.contains("right_1"), "the other part has no mistake");
        let text = own.twins(&OPEN, &all(&own)).unwrap();
        assert!(text.contains("wrong_0: entity work.latch port map (p1 => open,"));
        assert!(!text.contains("one_0"));
        let both = Mistake::Exchanged {
            parts: [0, 1],
            pin: 3,
        };
        let text = own.twins(&both, &all(&own)).unwrap();
        assert!(text.contains("right_0") && text.contains("right_1"));
        assert_eq!(
            own.twins(&Mistake::NoPull { net: 6, pull: 0 }, &all(&own)),
            None
        );
    }

    #[test]
    fn two_pins_are_equal_only_when_both_did_something() {
        let said = |counts: &str| {
            format!("t.vhd:9:5:@20ms:(report failure): pcbcraft twins {counts}\nt:error: report failed\n")
        };
        assert_eq!(read(&said("1 0 0 0 0"), &SWAPPED), Alone::Differs);
        assert_eq!(read(&said("0 90 90 80 80"), &SWAPPED), Alone::Same);
        assert_eq!(read(&said("0 90 90 80 3"), &SWAPPED), Alone::Unknown);
        assert_eq!(read(&said("0 90 90 80 80"), &OPEN), Alone::Unknown);
        assert_eq!(read(&said("1 0 0 0 0"), &OPEN), Alone::Differs);
        assert_eq!(
            read("t:error: bound check failure\n", &OPEN),
            Alone::Unknown
        );
    }
}

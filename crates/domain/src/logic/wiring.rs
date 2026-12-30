//! The connections between some parts, written as VHDL.
//!
//! Each model gets an entity with a port for each pin, and the entity `board`
//! puts the parts on their nets. What a part does is not known here.

use std::collections::BTreeSet;
use std::fmt::Write;

/// The entity with all parts and nets.
pub const BOARD: &str = "board";
/// Begins the reports of the checks on the nets.
const CHECK: &str = "pcbcraft net";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelPin {
    pub number: String,
    pub name: String,
    /// Nothing drives a net from here.
    pub is_input: bool,
    /// It only feeds the part. A model seldom looks at it.
    pub is_supply: bool,
}

/// What several parts can share.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    pub name: String,
    pub pins: Vec<ModelPin>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Placed {
    pub reference: String,
    /// Which of the models.
    pub model: usize,
    /// The net of each pin of the model.
    pub nets: Vec<Option<usize>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    High,
    Low,
}

/// A resistor to a supply.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pull {
    pub reference: String,
    pub supply: usize,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Net {
    pub name: String,
    /// A supply that is there from the start. The test cannot drive it.
    pub level: Option<Level>,
    pub pulls: Vec<Pull>,
    /// A part that has no model is on it too.
    pub goes_on: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Wiring {
    pub models: Vec<Model>,
    pub parts: Vec<Placed>,
    pub nets: Vec<Net>,
    /// How long a net may be unknown or float, as VHDL writes a time.
    pub settle: String,
}

/// A net that was unknown or floated for too long.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Check {
    pub net: String,
    pub floats: bool,
}

/// A name as an extended identifier, which can hold all that Latin-1 has.
pub fn ident(name: &str) -> String {
    let own = name.chars().map(|ch| match ch {
        '\\' => "\\\\".to_string(),
        ' '..='~' | '\u{a1}'..='\u{ff}' => ch.to_string(),
        _ => "_".to_string(),
    });
    format!("\\{}\\", own.collect::<String>())
}

/// The port of a pin: `p` and its number.
fn port(number: &str) -> String {
    let own = number.chars();
    let own = own.map(|ch| if ch.is_ascii_alphanumeric() { ch } else { '_' });
    // An underscore must not be last, nor stand beside another one.
    let words = own.collect::<String>();
    let words = words.split('_').filter(|word| !word.is_empty());
    format!("p{}", words.collect::<Vec<_>>().join("_"))
}

impl Model {
    /// Every port once: numbers can differ in what a port cannot have.
    pub(super) fn ports(&self) -> Vec<String> {
        let mut taken = BTreeSet::new();
        let ports = self.pins.iter().map(|pin| {
            let first = port(&pin.number);
            let mut own = first.clone();
            let mut next = 2;
            // VHDL does not tell large letters from small ones.
            while !taken.insert(own.to_ascii_lowercase()) {
                own = format!("{first}_{next}");
                next += 1;
            }
            own
        });
        ports.collect()
    }
}

impl Check {
    /// Reads what the checks of [`Wiring::vhdl`] report.
    pub fn read(text: &str) -> Option<Self> {
        let rest = text.strip_prefix(CHECK)?.trim_start();
        let (kind, net) = rest.split_once(' ')?;
        Some(Self {
            net: net.to_string(),
            floats: kind == "floats",
        })
    }
}

impl Wiring {
    /// The name of each net in VHDL. Names that become the same get a number.
    pub fn idents(&self) -> Vec<String> {
        let mut taken = BTreeSet::new();
        let idents = self.nets.iter().map(|net| {
            let mut own = ident(&net.name);
            let mut next = 2;
            while !taken.insert(own.clone()) {
                own = ident(&format!("{}_{next}", net.name));
                next += 1;
            }
            own
        });
        idents.collect()
    }

    /// The pins on a net, as `U1.5`.
    pub fn pins_on(&self, net: usize) -> Vec<String> {
        let pins = self.parts.iter().flat_map(|part| {
            let own = part.nets.iter().zip(&self.models[part.model].pins);
            let own = own.filter(move |(on, _)| **on == Some(net));
            own.map(|(_, pin)| format!("{}.{}", part.reference, pin.number))
        });
        pins.collect()
    }

    fn has_input(&self, net: usize) -> bool {
        self.parts.iter().any(|part| {
            let mut own = part.nets.iter().zip(&self.models[part.model].pins);
            own.any(|(on, pin)| *on == Some(net) && pin.is_input)
        })
    }

    pub fn vhdl(&self) -> String {
        let mut text = String::from(WATCH);
        let own = &mut text;
        for model in &self.models {
            let ports = model.ports();
            line(own, "\nlibrary ieee; use ieee.std_logic_1164.all;");
            line(own, &format!("entity {} is port (", model.name));
            for (index, (pin, port)) in model.pins.iter().zip(&ports).enumerate() {
                let way = if pin.is_input { "in" } else { "inout" };
                let end = if index + 1 < ports.len() { ";" } else { "" };
                // A name can have anything in it, but not end the comment.
                let name = pin.name.replace(char::is_control, " ");
                line(
                    own,
                    &format!("  {port}: {way} std_logic := 'Z'{end} -- {name}"),
                );
            }
            line(own, ");\nend;");
        }
        self.board(own);
        text
    }

    fn board(&self, own: &mut String) {
        let idents = self.idents();
        let is_open = |net: &usize| self.nets[*net].level.is_none();
        let open: Vec<usize> = (0..self.nets.len()).filter(is_open).collect();
        line(own, "\nlibrary ieee; use ieee.std_logic_1164.all;");
        line(own, &format!("entity {BOARD} is"));
        if !open.is_empty() {
            let ports = open
                .iter()
                .map(|net| format!("  {}: inout std_logic := 'Z'", idents[*net]));
            let ports = ports.collect::<Vec<_>>().join(";\n");
            line(own, &format!("port (\n{ports}\n);"));
        }
        line(own, &format!("end;\narchitecture wiring of {BOARD} is"));
        for (net, ident) in self.nets.iter().zip(&idents) {
            if net.level.is_some() {
                line(own, &format!("  signal {ident}: std_logic;"));
            }
        }
        line(own, "begin");
        for (net, ident) in self.nets.iter().zip(&idents) {
            let level = match net.level {
                Some(Level::High) => "'1'",
                Some(Level::Low) => "'0'",
                None => continue,
            };
            line(own, &format!("  {ident} <= {level};"));
        }
        for part in &self.parts {
            let model = &self.models[part.model];
            let ports = model.ports();
            let map = ports.iter().zip(&part.nets).map(|(port, net)| match net {
                Some(net) => format!("{port} => {}", idents[*net]),
                None => format!("{port} => open"),
            });
            let map = map.collect::<Vec<_>>().join(", ");
            let label = ident(&part.reference);
            line(
                own,
                &format!("  {label}: entity work.{} port map ({map});", model.name),
            );
        }
        for (index, net) in self.nets.iter().enumerate() {
            // A resistor cannot pull a supply that is there anyway.
            for pull in net.pulls.iter().filter(|_| net.level.is_none()) {
                let supply = &idents[pull.supply];
                let ident = &idents[index];
                line(
                    own,
                    &format!(
                        "  {ident} <= 'H' when to_x01({supply}) = '1' else 'L' when to_x01({supply}) = '0' else 'Z'; -- {}",
                        pull.reference
                    ),
                );
            }
        }
        for net in open {
            let has_input = self.has_input(net);
            // The text of a report is a string, in which a quote is doubled.
            let name = self.nets[net].name.replace('"', "\"\"");
            line(
                own,
                &format!(
                    "  watch_{net}: entity work.pcbcraft_watch generic map (\"{name}\", {has_input}, {}) port map ({});",
                    self.settle, idents[net]
                ),
            );
        }
        line(own, "end;");
    }
}

/// Watches one net, and reports once when it stays bad for too long.
const WATCH: &str = r#"library ieee; use ieee.std_logic_1164.all;
entity pcbcraft_watch is
  generic (net: string; has_input: boolean; settle: time);
  port (s: in std_logic);
end;
architecture check of pcbcraft_watch is
  function bad(own: std_logic) return boolean is
  begin
    return own = 'X' or own = 'W' or own = 'U' or own = '-' or (has_input and own = 'Z');
  end;
begin
  process
  begin
    if bad(s) then
      wait until not bad(s) for settle;
      if bad(s) and s = 'Z' then
        report "pcbcraft net floats " & net severity error;
        wait;
      elsif bad(s) then
        report "pcbcraft net unknown " & net severity error;
        wait;
      end if;
    else
      wait until bad(s);
    end if;
  end process;
end;
"#;

pub(super) fn line(text: &mut String, line: &str) {
    writeln!(text, "{line}").expect("a string takes everything");
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pin(number: &str, name: &str, is_input: bool) -> ModelPin {
        ModelPin {
            number: number.into(),
            name: name.into(),
            is_input,
            is_supply: false,
        }
    }

    fn net(name: &str, level: Option<Level>) -> Net {
        Net {
            name: name.into(),
            level,
            ..Net::default()
        }
    }

    fn wiring() -> Wiring {
        let model = Model {
            name: "gate".into(),
            pins: vec![
                pin("1", "~{EN}", true),
                pin("2", "Y", false),
                pin("3", "VCC", true),
            ],
        };
        let mut enable = net("/bus/~{EN}", None);
        enable.pulls.push(Pull {
            reference: "R1".into(),
            supply: 2,
        });
        Wiring {
            models: vec![model],
            parts: vec![Placed {
                reference: "U1".into(),
                model: 0,
                nets: vec![Some(0), None, Some(2)],
            }],
            nets: vec![enable, net("A\"1", None), net("VCC", Some(Level::High))],
            settle: "50 ns".into(),
        }
    }

    #[test]
    fn parts_are_on_their_nets() {
        let text = wiring().vhdl();
        for wanted in [
            "entity gate is port (\n  p1: in std_logic := 'Z'; -- ~{EN}\n  p2: inout std_logic := 'Z'; -- Y\n  p3: in std_logic := 'Z' -- VCC\n);",
            "port (\n  \\/bus/~{EN}\\: inout std_logic := 'Z';\n  \\A\"1\\: inout std_logic := 'Z'\n);",
            "  signal \\VCC\\: std_logic;\nbegin\n  \\VCC\\ <= '1';",
            "  \\U1\\: entity work.gate port map (p1 => \\/bus/~{EN}\\, p2 => open, p3 => \\VCC\\);",
            "  \\/bus/~{EN}\\ <= 'H' when to_x01(\\VCC\\) = '1'",
            "generic map (\"/bus/~{EN}\", true, 50 ns)",
            "generic map (\"A\"\"1\", false, 50 ns)",
        ] {
            assert!(text.contains(wanted), "{wanted} is not in {text}");
        }
        assert_eq!(wiring().pins_on(0), ["U1.1"]);
    }

    #[test]
    fn names_that_vhdl_cannot_hold_stay_apart() {
        assert_eq!(ident("a\\b"), "\\a\\\\b\\");
        let mut own = wiring();
        own.nets = vec![net("Ω", None), net("漢", None), net("_", None)];
        assert_eq!(own.idents(), ["\\_\\", "\\__2\\", "\\__3\\"]);
        let model = Model {
            name: "m".into(),
            pins: ["A1", "a1", "+", "-", "1__2"]
                .map(|number| pin(number, "", true))
                .into(),
        };
        assert_eq!(model.ports(), ["pA1", "pa1_2", "p", "p_2", "p1_2"]);
    }

    #[test]
    fn a_check_is_read_back() {
        let own = Check::read("pcbcraft net floats /bus/A 1").unwrap();
        assert_eq!((own.net.as_str(), own.floats), ("/bus/A 1", true));
        assert!(!Check::read("pcbcraft net unknown A").unwrap().floats);
        assert_eq!(Check::read("something else"), None);
    }
}

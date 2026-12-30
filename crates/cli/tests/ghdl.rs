//! `ghdl run` with GHDL: a test in VHDL on the connections of a schematic, and
//! mistakes in the schematic that it finds. Run with `make test-ghdl`.

use std::path::PathBuf;
use std::process::Command;

use serde_json::{json, Value};

struct Project(PathBuf);

impl Drop for Project {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

const FONT: &str = "(effects (font (size 1.27 1.27)))";

/// A symbol whose pins are on its left edge, 2.54 mm apart, from the middle down.
fn symbol(name: &str, pins: &[(&str, &str, &str)]) -> String {
    let pins = pins.iter().enumerate().map(|(row, (number, name, kind))| {
        let y = -2.54 * row as f64;
        format!(
            "(pin {kind} line (at 0 {y} 0) (length 2.54) (name \"{name}\" {FONT}) (number \"{number}\" {FONT}))\n"
        )
    });
    let pins: String = pins.collect();
    format!(
        "(symbol \"t:{name}\" (exclude_from_sim no) (in_bom yes) (on_board yes)\n\
         (property \"Reference\" \"U\" (at 0 0 0) {FONT}) (property \"Value\" \"{name}\" (at 0 0 0) {FONT})\n\
         (symbol \"{name}_1_1\" {pins}))\n"
    )
}

/// The uuid is made of its own number and that of the part.
fn uuid(own: usize, of: usize) -> String {
    format!("00000000-0000-4000-8000-{own:06}{of:06}")
}

/// A part with a label on each pin.
fn part(index: usize, reference: &str, name: &str, nets: &[&str]) -> String {
    const ROOT: &str = "00000000-0000-4000-8000-000000000001";
    let x = 25.4 * (index + 1) as f64;
    let labels = nets.iter().enumerate().map(|(row, net)| {
        let y = 50.8 + 2.54 * row as f64;
        let uuid = uuid(index + 1, row + 10);
        let kind = match *net {
            "+3V3" | "GND" => "global_label",
            _ => "label",
        };
        format!("({kind} \"{net}\" (at {x} {y} 180) {FONT} (uuid \"{uuid}\"))\n")
    });
    let labels: String = labels.collect();
    format!(
        "(symbol (lib_id \"t:{name}\") (at {x} 50.8 0) (unit 1) (exclude_from_sim no) (in_bom yes) (on_board yes) (dnp no) (uuid \"{}\")\n\
         (property \"Reference\" \"{reference}\" (at {x} 45 0) {FONT}) (property \"Value\" \"{name}\" (at {x} 47 0) {FONT})\n\
         (instances (project \"bus\" (path \"/{ROOT}\" (reference \"{reference}\") (unit 1)))))\n{labels}",
        uuid(index + 1, 1)
    )
}

impl Project {
    fn with(name: &str, symbols: &[String], parts: &[String], files: &[(&str, &str)]) -> Self {
        let dir = std::env::temp_dir().join(format!("pcbcraft-ghdl-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let text = format!(
            "(kicad_sch (version 20250114) (generator \"pcbcraft-fixture\") (uuid \"00000000-0000-4000-8000-000000000001\") (paper \"A4\")\n\
             (lib_symbols {})\n{}(sheet_instances (path \"/\" (page \"1\"))))\n",
            symbols.concat(),
            parts.concat()
        );
        std::fs::write(dir.join("bus.kicad_sch"), text).unwrap();
        std::fs::write(dir.join("bus.kicad_pro"), "{\"meta\":{\"version\":1}}").unwrap();
        for (name, text) in files {
            std::fs::write(dir.join(name), text).unwrap();
        }
        Self(dir)
    }

    /// Two buffers on one line, of which SEL lets one speak. `enable` is the net
    /// that enables the second one, which should be nSEL.
    fn new(name: &str, enable: &str) -> Self {
        let symbols = [
            symbol(
                "BUF",
                &[
                    ("1", "OE", "input"),
                    ("2", "A", "input"),
                    ("4", "Y", "tri_state"),
                    ("5", "VCC", "power_in"),
                    ("3", "GND", "power_in"),
                ],
            ),
            symbol("INV", &[("2", "A", "input"), ("4", "Y", "output")]),
            symbol("R", &[("1", "~", "passive"), ("2", "~", "passive")]),
        ];
        let parts = [
            part(0, "U1", "BUF", &["SEL", "A", "BUS", "+3V3", "GND"]),
            part(1, "U2", "BUF", &[enable, "B", "BUS", "+3V3", "GND"]),
            part(2, "U3", "INV", &["SEL", "nSEL"]),
            part(3, "R1", "R", &["+3V3", "SEL"]),
        ];
        let files = [("parts.vhd", PARTS), ("test.vhd", TEST)];
        Self::with(name, &symbols, &parts, &files)
    }

    /// The exit code, the answer, and stderr.
    fn run(&self, args: &[&str]) -> (Option<i32>, Value, String) {
        self.pcbcraft(&[&["ghdl", "run"], args].concat(), None)
    }

    /// The same for any command, with another program in place of GHDL.
    fn pcbcraft(&self, args: &[&str], ghdl: Option<&str>) -> (Option<i32>, Value, String) {
        let mut command = Command::new(env!("CARGO_BIN_EXE_pcbcraft"));
        command.args(args).current_dir(&self.0);
        if let Some(ghdl) = ghdl {
            command.env("GHDL", ghdl);
        }
        let output = command.output().unwrap();
        let answer = serde_json::from_slice(&output.stdout).unwrap_or(Value::Null);
        let err = String::from_utf8_lossy(&output.stderr).into_owned();
        (output.status.code(), answer, err)
    }

    fn test(&self) -> (Option<i32>, Value, String) {
        let parts = ["U1=buf", "U2=buf", "U3=inv"];
        let mut args = vec!["parts.vhd", "test.vhd", "--high", "+3V3"];
        args.extend(parts.iter().flat_map(|part| ["--part", part]));
        self.run(&args)
    }
}

const PARTS: &str = "library ieee; use ieee.std_logic_1164.all;
architecture model of buf is
begin
  p4 <= to_x01(p2) after 5 ns when to_x01(p1) = '0' else
        'Z' after 5 ns when to_x01(p1) = '1' else 'X' after 5 ns;
end;
architecture model of inv is
begin
  p4 <= not to_x01(p2) after 5 ns;
end;
";

const TEST: &str = "library ieee; use ieee.std_logic_1164.all;
entity test is end;
architecture bench of test is
  signal sel, a, b, bus_line: std_logic := 'Z';
begin
  own: entity work.board port map (\\/SEL\\ => sel, \\/A\\ => a, \\/B\\ => b, \\/BUS\\ => bus_line);
  process
  begin
    a <= '0'; b <= '1';
    wait for 200 ns;
    assert to_x01(bus_line) = '1' report \"with SEL open the line is not B\" severity error;
    sel <= '0';
    wait for 200 ns;
    assert to_x01(bus_line) = '0' report \"with SEL low the line is not A\" severity error;
    std.env.finish;
  end process;
end;
";

#[test]
#[ignore = "needs ghdl"]
fn ghdl_finds_a_mistake_in_the_connections() {
    let good = Project::new("good", "nSEL");
    let (code, own, err) = good.test();
    assert_eq!((code, &own["ok"]), (Some(0), &json!(true)), "{own} {err}");
    assert_eq!(own["pulls"], json!(["R1 pulls /SEL to +3V3"]));
    assert_eq!(own["ended"], "finish");

    // Both buffers speak at the same time.
    let bad = Project::new("bad", "SEL");
    let (code, own, err) = bad.test();
    assert_eq!((code, &own["ok"]), (Some(1), &json!(false)), "{own} {err}");
    let failures = own["failures"].to_string();
    assert!(failures.contains("with SEL low the line is not A"), "{own}");
    let nets = own["nets"].as_array().unwrap();
    assert!(nets.iter().any(|net| net["net"] == "/BUS"), "{own}");
}

#[test]
#[ignore = "needs ghdl"]
fn ghdl_runs_what_has_nothing_to_do_with_a_schematic() {
    let own = Project::new("alone", "nSEL");
    let test = |body: &str| {
        format!("entity test is end;\narchitecture a of test is begin\nprocess begin\n{body}\nend process;\nend;\n")
    };
    let passes = test("wait for 5 ns; assert 1 + 1 = 2 severity failure; std.env.finish;");
    let (code, answer, err) = own.run(&["-e", &passes]);
    assert_eq!((code, &answer["ok"]), (Some(0), &json!(true)), "{err}");
    assert_eq!(answer["at"], "5ns");

    // GHDL itself ends with 0 here.
    let fails = test("assert false report \"no\" severity error; std.env.finish;");
    let (code, answer, _) = own.run(&["-e", &fails]);
    assert_eq!(code, Some(1));
    assert_eq!(answer["failures"][0]["text"], "no");
    assert_eq!(answer["failures"][0]["line"], 4);

    let (code, _, err) = own.run(&["-e", "entity test is\n"]);
    assert_eq!(code, Some(1));
    assert!(err.contains("GHDL refuses the source"), "{err}");

    // Without a source this shows what a test is written against.
    let (code, answer, _) = own.run(&["--part", "U1=buf"]);
    assert_eq!(code, Some(0));
    let vhdl = answer["vhdl"].as_str().unwrap();
    assert!(vhdl.contains("entity buf is"), "{vhdl}");
}

// The pages of the skill. They are read here, and not built in, so that what
// they show is what runs.

fn page(name: &str) -> String {
    let path = format!(
        "{}/../../dist/.skills/pcbcraft-ghdl/{name}",
        env!("CARGO_MANIFEST_DIR")
    );
    std::fs::read_to_string(path).unwrap()
}

/// The blocks of a page in one language.
fn blocks(page: &str, language: &str) -> Vec<String> {
    let start = format!("```{language}\n");
    let all = page.split(&start).skip(1);
    all.map(|block| block.split("```").next().unwrap().to_string())
        .collect()
}

/// The block that describes a chip.
fn model(name: &str) -> String {
    let all = blocks(&page("models.md"), "vhdl");
    let wanted = format!("architecture model of {name} is");
    let own = all.into_iter().find(|block| block.contains(&wanted));
    own.unwrap_or_else(|| panic!("models.md has no {name}"))
}

/// A chip of models.md, and what its datasheet says that it does.
struct Chip {
    name: &'static str,
    pins: usize,
    /// These only read. All others can drive.
    inputs: &'static [usize],
    ground: usize,
    /// 0 when the test switches the supply.
    supply: usize,
    /// Inputs that can change places, because the chip treats them alike.
    equal: &'static [[usize; 2]],
    test: &'static str,
}

/// What a test of a chip is written with: `p` has the level of each pin.
const BENCH: &str = "
    procedure drive(pins: integer_vector; own: std_logic_vector) is
      variable levels: std_logic_vector(0 to own'length - 1) := own;
    begin
      for i in 0 to pins'length - 1 loop p(pins(pins'low + i)) <= levels(i); end loop;
    end;
    procedure drive(pin: integer; own: std_logic) is
    begin
      p(pin) <= own;
    end;
    procedure see(pins: integer_vector; own: std_logic_vector; what: string) is
      variable levels, found: std_logic_vector(0 to own'length - 1) := own;
    begin
      wait for 30 ns;
      for i in 0 to pins'length - 1 loop found(i) := p(pins(pins'low + i)); end loop;
      assert found = levels
        report what & \": wanted \" & to_string(levels) & \", found \" & to_string(found) severity error;
    end;
    procedure see(pin: integer; own: std_logic; what: string) is
    begin
      wait for 30 ns;
      assert p(pin) = own
        report what & \": wanted \" & to_string(own) & \", found \" & to_string(p(pin)) severity error;
    end;
    procedure edge(pin: integer) is
    begin
      p(pin) <= '0'; wait for 20 ns; p(pin) <= '1'; wait for 20 ns; p(pin) <= '0'; wait for 20 ns;
    end;
";

const CHIPS: &[Chip] = &[
    Chip {
        name: "ls125",
        pins: 14,
        inputs: &[1, 2, 4, 5, 9, 10, 12, 13],
        ground: 7,
        supply: 14,
        equal: &[],
        test: "
    drive((1, 4, 10, 13), \"0000\"); drive((2, 5, 9, 12), \"1010\");
    see((3, 6, 8, 11), \"1010\", \"all on\");
    drive((1, 4, 10, 13), \"0101\"); drive((2, 5, 9, 12), \"0111\");
    see((3, 6, 8, 11), \"0Z1Z\", \"two off\");
    drive(1, 'Z'); see(3, 'X', \"no enable\");",
    },
    Chip {
        name: "ls244",
        pins: 20,
        inputs: &[1, 2, 4, 6, 8, 11, 13, 15, 17, 19],
        ground: 10,
        supply: 20,
        equal: &[],
        test: "
    drive((1, 19), \"00\"); drive((2, 4, 6, 8), \"1000\"); drive((11, 13, 15, 17), \"0100\");
    see((18, 16, 14, 12), \"1000\", \"group 1\"); see((9, 7, 5, 3), \"0100\", \"group 2\");
    drive((1, 19), \"01\"); see((9, 7, 5, 3), \"ZZZZ\", \"group 2 off\");
    see((18, 16, 14, 12), \"1000\", \"group 1 stays\");",
    },
    Chip {
        name: "ls541",
        pins: 20,
        inputs: &[1, 2, 3, 4, 5, 6, 7, 8, 9, 19],
        ground: 10,
        supply: 20,
        equal: &[[1, 19]],
        test: "
    drive((1, 19), \"00\"); drive((2, 3, 4, 5, 6, 7, 8, 9), x\"B1\");
    see((18, 17, 16, 15, 14, 13, 12, 11), x\"B1\", \"on\");
    drive((1, 19), \"01\"); see((18, 17, 16, 15, 14, 13, 12, 11), \"ZZZZZZZZ\", \"one enable\");",
    },
    Chip {
        name: "ls245",
        pins: 20,
        inputs: &[1, 19],
        ground: 10,
        supply: 20,
        equal: &[],
        test: "
    drive((1, 19), \"10\"); drive((2, 3, 4, 5, 6, 7, 8, 9), x\"B1\");
    see((18, 17, 16, 15, 14, 13, 12, 11), x\"B1\", \"A to B\");
    drive((2, 3, 4, 5, 6, 7, 8, 9), \"ZZZZZZZZ\"); drive(19, '1'); drive(1, '0'); wait for 30 ns;
    drive((18, 17, 16, 15, 14, 13, 12, 11), x\"2C\");
    see((2, 3, 4, 5, 6, 7, 8, 9), \"ZZZZZZZZ\", \"off\");
    drive(19, '0'); see((2, 3, 4, 5, 6, 7, 8, 9), x\"2C\", \"B to A\");
    drive(1, 'Z'); see(2, 'X', \"no direction\");",
    },
    Chip {
        name: "ls04",
        pins: 14,
        inputs: &[1, 3, 5, 9, 11, 13],
        ground: 7,
        supply: 14,
        equal: &[],
        test: "
    drive((1, 3, 5, 9, 11, 13), \"10H0L1\"); see((2, 4, 6, 8, 10, 12), \"010110\", \"inverted\");",
    },
    Chip {
        name: "ls07",
        pins: 14,
        inputs: &[1, 3, 5, 9, 11, 13],
        ground: 7,
        supply: 14,
        equal: &[],
        test: "
    drive((1, 3, 5, 9, 11, 13), \"101001\"); see((2, 4, 6, 8, 10, 12), \"Z0Z00Z\", \"open drain\");",
    },
    Chip {
        name: "ls08",
        pins: 14,
        inputs: &[1, 2, 4, 5, 9, 10, 12, 13],
        ground: 7,
        supply: 14,
        equal: &[[1, 2], [4, 5], [9, 10], [12, 13]],
        test: "
    drive((1, 2, 4, 5, 9, 10, 12, 13), \"11100100\"); see((3, 6, 8, 11), \"1000\", \"and\");",
    },
    Chip {
        name: "ls138",
        pins: 16,
        inputs: &[1, 2, 3, 4, 5, 6],
        ground: 8,
        supply: 16,
        equal: &[[4, 5]],
        test: "
    drive((4, 5, 6), \"001\"); drive((3, 2, 1), \"010\");
    see((15, 14, 13, 12, 11, 10, 9, 7), \"11011111\", \"address 2\");
    drive((3, 2, 1), \"111\"); see((15, 14, 13, 12, 11, 10, 9, 7), \"11111110\", \"address 7\");
    drive((4, 5, 6), \"011\"); see((15, 14, 13, 12, 11, 10, 9, 7), \"11111111\", \"not enabled\");
    drive((4, 5, 6), \"001\"); drive(1, 'Z'); see(15, 'X', \"no address\");",
    },
    Chip {
        name: "ls688",
        pins: 20,
        inputs: &[1, 2, 3, 4, 5, 6, 7, 8, 9, 11, 12, 13, 14, 15, 16, 17, 18],
        ground: 10,
        supply: 20,
        equal: &[[2, 3], [4, 5], [6, 7], [8, 9], [11, 12], [13, 14], [15, 16], [17, 18]],
        test: "
    drive(1, '0'); drive((2, 4, 6, 8, 11, 13, 15, 17), x\"96\"); drive((3, 5, 7, 9, 12, 14, 16, 18), \"H00H0HH0\");
    see(19, '0', \"the same\");
    drive(18, '1'); see(19, '1', \"another\"); drive(18, '0'); drive(1, '1'); see(19, '1', \"off\");",
    },
    Chip {
        name: "ls573",
        pins: 20,
        inputs: &[1, 2, 3, 4, 5, 6, 7, 8, 9, 11],
        ground: 10,
        supply: 20,
        equal: &[],
        test: "
    drive((1, 11), \"01\"); drive((2, 3, 4, 5, 6, 7, 8, 9), x\"B1\");
    see((19, 18, 17, 16, 15, 14, 13, 12), x\"B1\", \"through\");
    drive(11, '0'); wait for 20 ns; drive((2, 3, 4, 5, 6, 7, 8, 9), x\"00\");
    see((19, 18, 17, 16, 15, 14, 13, 12), x\"B1\", \"held\");
    drive(1, '1'); see((19, 18, 17, 16, 15, 14, 13, 12), \"ZZZZZZZZ\", \"off\");",
    },
    Chip {
        name: "ls373",
        pins: 20,
        inputs: &[1, 3, 4, 7, 8, 11, 13, 14, 17, 18],
        ground: 10,
        supply: 20,
        equal: &[],
        test: "
    drive((1, 11), \"01\"); drive((3, 4, 7, 8, 13, 14, 17, 18), x\"B1\");
    see((2, 5, 6, 9, 12, 15, 16, 19), x\"B1\", \"through\");
    drive(11, '0'); wait for 20 ns; drive((3, 4, 7, 8, 13, 14, 17, 18), x\"00\");
    see((2, 5, 6, 9, 12, 15, 16, 19), x\"B1\", \"held\");",
    },
    Chip {
        name: "ls574",
        pins: 20,
        inputs: &[1, 2, 3, 4, 5, 6, 7, 8, 9, 11],
        ground: 10,
        supply: 20,
        equal: &[],
        test: "
    drive((1, 11), \"00\"); drive((2, 3, 4, 5, 6, 7, 8, 9), x\"B1\"); edge(11);
    drive((2, 3, 4, 5, 6, 7, 8, 9), x\"00\");
    see((19, 18, 17, 16, 15, 14, 13, 12), x\"B1\", \"held\"); edge(11);
    see((19, 18, 17, 16, 15, 14, 13, 12), x\"00\", \"the next\");",
    },
    Chip {
        name: "ls74",
        pins: 14,
        inputs: &[1, 2, 3, 4, 10, 11, 12, 13],
        ground: 7,
        supply: 14,
        equal: &[],
        test: "
    drive((1, 2, 3, 4), \"0101\"); drive((13, 12, 11, 10), \"1100\");
    see((5, 6, 9, 8), \"0110\", \"clear and set\");
    drive((1, 10), \"11\"); edge(3); see((5, 6), \"10\", \"takes 1\");
    drive(12, '0'); see((9, 8), \"10\", \"waits for the clock\"); edge(11); see((9, 8), \"01\", \"takes 0\");",
    },
    Chip {
        name: "ls595",
        pins: 16,
        inputs: &[10, 11, 12, 13, 14],
        ground: 8,
        supply: 16,
        equal: &[],
        test: "
    drive((10, 11, 12, 13), \"1001\"); see((15, 1, 2, 3, 4, 5, 6, 7), \"ZZZZZZZZ\", \"off\");
    for i in 7 downto 0 loop
      drive(14, to_unsigned(16#B1#, 8)(i)); edge(11);
    end loop;
    edge(12); drive(13, '0');
    see((7, 6, 5, 4, 3, 2, 1, 15), x\"B1\", \"the first bit is at Q7\"); see(9, '1', \"on to the next\");
    drive(10, '0'); see(9, '0', \"cleared\"); see((7, 6, 5, 4, 3, 2, 1, 15), x\"B1\", \"still shown\");",
    },
    Chip {
        name: "ls165",
        pins: 16,
        inputs: &[1, 2, 3, 4, 5, 6, 10, 11, 12, 13, 14, 15],
        ground: 8,
        supply: 16,
        equal: &[[2, 15]],
        test: "
    drive((1, 2, 15, 10), \"0000\"); drive((6, 5, 4, 3, 14, 13, 12, 11), x\"B1\"); wait for 30 ns; drive(1, '1');
    for i in 7 downto 0 loop
      see((9, 7), to_unsigned(16#B1#, 8)(i) & not to_unsigned(16#B1#, 8)(i), \"bit \" & to_string(i)); edge(2);
    end loop;",
    },
    Chip {
        name: "nfet",
        pins: 3,
        inputs: &[1],
        ground: 0,
        supply: 0,
        equal: &[],
        test: "
    -- A level shifter: the gate at its supply, and a pull-up on each side.
    drive((1, 2, 3), \"1HH\"); see((2, 3), \"HH\", \"idle\");
    drive(2, '0'); see(3, '0', \"down\"); drive(2, 'H'); see((2, 3), \"HH\", \"let go\");
    drive(3, '0'); see(2, '0', \"up\"); drive(3, 'H'); see((2, 3), \"HH\", \"let go again\");
    -- Both ends pull, and one lets go first.
    drive(2, '0'); wait for 30 ns; drive(3, '0'); wait for 30 ns; drive(2, 'H'); see(2, '0', \"the other still pulls\");
    drive(3, 'H'); see((2, 3), \"HH\", \"both let go\");
    -- A switch to ground.
    drive((1, 2), \"00\"); see(3, 'H', \"open\"); drive(1, '1'); see(3, '0', \"closed\");",
    },
    Chip {
        name: "ldo",
        pins: 5,
        inputs: &[1, 3],
        ground: 2,
        supply: 0,
        // It needs its supply and its enable, and that is all a level can say.
        equal: &[[1, 3]],
        test: "
    drive((1, 3, 4), \"00H\"); see((5, 4), \"00\", \"off\");
    drive((1, 3), \"11\"); see(5, '0', \"not yet\"); wait for 500 ns; see((5, 4), \"10\", \"on\");
    wait for 100 ns; see(4, 'H', \"good\"); drive(3, '0'); see((5, 4), \"00\", \"off again\");",
    },
    Chip {
        name: "supervisor",
        pins: 3,
        inputs: &[3],
        ground: 1,
        supply: 0,
        equal: &[],
        test: "
    drive(3, '0'); see(2, '0', \"no supply\"); drive(3, '1'); see(2, '0', \"holds\");
    wait for 200 ns; see(2, '1', \"lets go\"); drive(3, '0'); see(2, '0', \"a drop\");",
    },
];

/// A project with one part, whose pins are on the nets P1, P2, and so on.
fn alone(chip: &Chip, vhdl: &str) -> Project {
    let numbers: Vec<String> = (1..=chip.pins).map(|pin| pin.to_string()).collect();
    let pins: Vec<(&str, &str, &str)> = numbers
        .iter()
        .enumerate()
        .map(|(index, number)| {
            let pin = index + 1;
            let is_supply = pin == chip.ground || pin == chip.supply;
            let kind = match chip.inputs.contains(&pin) {
                _ if is_supply => "power_in",
                true => "input",
                false => "bidirectional",
            };
            (number.as_str(), "x", kind)
        })
        .collect();
    let nets: Vec<String> = (1..=chip.pins)
        .map(|pin| match pin {
            own if own == chip.ground => "GND".into(),
            own if own == chip.supply => "+3V3".into(),
            own => format!("P{own}"),
        })
        .collect();
    let nets: Vec<&str> = nets.iter().map(String::as_str).collect();
    Project::with(
        chip.name,
        &[symbol("CHIP", &pins)],
        &[part(0, "U1", "CHIP", &nets)],
        &[("all.vhd", vhdl)],
    )
}

/// `body` between the ports of the board and the end of the test. `own` is what
/// stands before `begin`.
fn bench(pins: impl Iterator<Item = usize> + Clone, own: &str, body: &str) -> String {
    let last = pins.clone().max().unwrap();
    let map: Vec<String> = pins.map(|pin| format!("\\/P{pin}\\ => p({pin})")).collect();
    format!(
        "library ieee; use ieee.std_logic_1164.all; use ieee.numeric_std.all;\n\
         entity test is end;\n\
         architecture bench of test is\n\
         signal p: std_logic_vector(1 to {last}) := (others => 'Z');\n{own}\
         begin\n chip: entity work.board port map ({});\n\
         process\n{BENCH}\n begin\n{body}\n std.env.finish;\n end process;\nend;\n",
        map.join(", ")
    )
}

#[test]
#[ignore = "needs ghdl"]
fn ghdl_runs_every_model_of_the_skill() {
    let mut wrong = Vec::new();
    for chip in CHIPS {
        let pins = (1..=chip.pins).filter(|pin| *pin != chip.ground && *pin != chip.supply);
        let text = model(chip.name) + &bench(pins, "", chip.test);
        let own = alone(chip, &text);
        let part = format!("U1={}", chip.name);
        // Many pins float here for a while, which is not what this is about.
        let mut args = vec!["all.vhd", "--part", &part, "--settle", "1ms", "--mutate"];
        if chip.supply > 0 {
            args.extend(["--high", "+3V3"]);
        }
        let (code, answer, err) = own.run(&args);
        if code != Some(0) {
            wrong.push(format!("{}: {answer:#} {err}", chip.name));
        }
        // Every pin is called alike, so every pair of them was swapped once.
        let same = answer["mutate"]["changeNothing"].as_array();
        let mut same: Vec<_> = same
            .into_iter()
            .flatten()
            .map(|own| own.to_string())
            .collect();
        same.sort_by_key(|own| own.len());
        let equal = chip.equal.iter().map(|[one, other]| {
            format!("\"U1.{one} (x) and U1.{other} (x) swapped: /P{one} and /P{other}\"")
        });
        let mut equal: Vec<String> = equal.collect();
        equal.sort_by_key(|own| own.len());
        if same != equal {
            wrong.push(format!(
                "{}: {same:?} change nothing, not {equal:?}",
                chip.name
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    // The page has no model that nobody tries.
    let known = CHIPS.iter().map(|chip| chip.name).chain(["ee24"]);
    let mut known: Vec<&str> = known.collect();
    let text = page("models.md");
    let blocks = blocks(&text, "vhdl");
    let mut shown: Vec<&str> = blocks
        .iter()
        .filter_map(|block| {
            block
                .split_once("architecture model of ")?
                .1
                .split(' ')
                .next()
        })
        .collect();
    known.sort_unstable();
    shown.sort_unstable();
    assert_eq!(known, shown);
    for name in shown {
        assert!(
            text.contains(&format!("| `{name}`")) || text.contains(&format!("`, `{name}`")),
            "{name} is not in the table"
        );
    }
}

const MEMORY_TEST: &str = "
  signal scl, sda: std_logic := 'Z';
begin
  own: entity work.board port map (\\/SCL\\ => scl, \\/SDA\\ => sda);
  process
    variable found: boolean;
  begin
    wait for 1 us;
    for address in 0 to 127 loop
      ask(std_logic_vector(to_unsigned(address, 7)), scl, sda, found);
      assert found = (address = 16#50# or address = 16#51#)
        report \"address \" & to_hstring(to_unsigned(address, 8)) & \": found is \" & to_string(found) severity error;
    end loop;
    std.env.finish;
  end process;
end;
";

/// Two memories on one bus. `strap` is on the lowest address pin of the second,
/// and `lines` are the nets of its data and clock.
fn memories(name: &str, strap: &str, lines: [&str; 2]) -> Project {
    let pins = [
        ("1", "A0", "input"),
        ("2", "A1", "input"),
        ("3", "A2", "input"),
        ("4", "GND", "power_in"),
        ("5", "SDA", "bidirectional"),
        ("6", "SCL", "input"),
        ("7", "WP", "input"),
        ("8", "VCC", "power_in"),
    ];
    let symbols = [
        symbol("EE", &pins),
        symbol("R", &[("1", "~", "passive"), ("2", "~", "passive")]),
    ];
    let memory = |index, reference, strap, [sda, scl]: [&str; 2]| {
        let nets = [strap, "GND", "GND", "GND", sda, scl, "GND", "+3V3"];
        part(index, reference, "EE", &nets)
    };
    let parts = [
        memory(0, "U1", "GND", ["SDA", "SCL"]),
        memory(1, "U2", strap, lines),
        part(2, "R1", "R", &["+3V3", "SCL"]),
        part(3, "R2", "R", &["+3V3", "SDA"]),
    ];
    let master = blocks(&page("models.md"), "vhdl");
    let master = master
        .into_iter()
        .find(|own| own.contains("procedure ask("));
    let vhdl = model("ee24")
        + "library ieee; use ieee.std_logic_1164.all; use ieee.numeric_std.all;\n\
           entity test is end;\narchitecture bench of test is\n"
        + &master.unwrap()
        + MEMORY_TEST;
    Project::with(name, &symbols, &parts, &[("all.vhd", &vhdl)])
}

#[test]
#[ignore = "needs ghdl"]
fn ghdl_asks_the_memories_of_the_skill() {
    let run = |own: Project| {
        let parts = ["--part", "U1=ee24", "--part", "U2=ee24", "--high", "+3V3"];
        own.run(&[&["all.vhd", "--time", "20ms"], &parts[..]].concat())
    };
    let (code, answer, err) = run(memories("two", "+3V3", ["SDA", "SCL"]));
    assert_eq!(code, Some(0), "{answer:#} {err}");
    // Both at one address, and one with its two lines swapped.
    for (name, strap, lines) in [
        ("same", "GND", ["SDA", "SCL"]),
        ("swapped", "+3V3", ["SCL", "SDA"]),
    ] {
        let (code, answer, err) = run(memories(name, strap, lines));
        assert_eq!(code, Some(1), "{answer:#} {err}");
        let failures = answer["failures"].to_string();
        assert!(
            failures.contains("address 51: found is false"),
            "{failures}"
        );
    }
}

/// The example of the skill: a decoder U1 and a transceiver U2. `decoder` and
/// `transceiver` name the pins that are on another net than they should be.
fn card(name: &str, decoder: &[(usize, &str)], transceiver: &[(usize, &str)]) -> Project {
    let wrong = |nets: Vec<String>, other: &[(usize, &str)]| {
        let mut nets = nets;
        for (pin, net) in other {
            nets[pin - 1] = net.to_string();
        }
        nets
    };
    let bits = |name: &str, order: &mut dyn Iterator<Item = usize>| {
        order.map(|bit| format!("{name}{bit}")).collect::<Vec<_>>()
    };
    let named = |own: &[&str]| own.iter().map(|net| net.to_string()).collect::<Vec<_>>();
    let u1 = named(&[
        "A4", "A5", "A6", "nIORQ", "GND", "A7", "Y7", "GND", "Y6", "Y5", "Y4", "Y3", "nCS", "Y1",
        "Y0", "+3V3",
    ]);
    let u2 = [
        named(&["nRD"]),
        bits("D", &mut (0..8)),
        named(&["GND"]),
        bits("IO", &mut (0..8).rev()),
        named(&["nCS", "+3V3"]),
    ]
    .concat();
    let make = |name, pins: &[&str], inputs: &[usize], kind| {
        let numbers: Vec<String> = (1..=pins.len()).map(|pin| pin.to_string()).collect();
        let pins = numbers.iter().zip(pins).enumerate();
        let pins = pins.map(|(index, (number, name))| {
            let kind = match *name {
                "VCC" | "GND" => "power_in",
                _ if inputs.contains(&(index + 1)) => "input",
                _ => kind,
            };
            (number.as_str(), *name, kind)
        });
        symbol(name, &pins.collect::<Vec<_>>())
    };
    let decoder_pins = [
        "A0", "A1", "A2", "~{E1}", "~{E2}", "E3", "~{Y7}", "GND", "~{Y6}", "~{Y5}", "~{Y4}",
        "~{Y3}", "~{Y2}", "~{Y1}", "~{Y0}", "VCC",
    ];
    let transceiver_pins = [
        "A->B", "A0", "A1", "A2", "A3", "A4", "A5", "A6", "A7", "GND", "B7", "B6", "B5", "B4",
        "B3", "B2", "B1", "B0", "CE", "VCC",
    ];
    let place = |index, reference, name, nets: Vec<String>| {
        let nets: Vec<&str> = nets.iter().map(String::as_str).collect();
        part(index, reference, name, &nets)
    };
    Project::with(
        name,
        &[
            make("138", &decoder_pins, &[1, 2, 3, 4, 5, 6], "output"),
            make("245", &transceiver_pins, &[1, 19], "tri_state"),
        ],
        &[
            place(0, "U1", "138", wrong(u1, decoder)),
            place(1, "U2", "245", wrong(u2, transceiver)),
        ],
        &[
            ("models.vhd", &(model("ls138") + &model("ls245"))),
            ("test.vhd", &blocks(&page("SKILL.md"), "vhdl")[0]),
        ],
    )
}

/// The arguments of the CLI for a call as the page shows it.
fn arguments(call: &Value) -> Vec<String> {
    let list = |key: &str| {
        let own = call[key].as_array().cloned().unwrap_or_default();
        own.into_iter().map(|own| own.as_str().unwrap().to_string())
    };
    let mut own: Vec<String> = list("file").collect();
    for key in ["part", "high"] {
        own.extend(list(key).flat_map(|value| [format!("--{key}"), value]));
    }
    own
}

/// Whether all that a page shows is in an answer.
fn holds(answer: &Value, shown: &Value) -> bool {
    match shown {
        Value::Object(own) => own.iter().all(|(key, own)| holds(&answer[key], own)),
        Value::Array(own) => own.iter().all(|own| {
            let mut all = answer.as_array().into_iter().flatten();
            all.any(|answer| holds(answer, own))
        }),
        own => own == answer,
    }
}

#[test]
#[ignore = "needs ghdl"]
fn ghdl_answers_what_the_example_of_the_skill_shows() {
    let text = page("SKILL.md");
    let calls: Vec<Value> = blocks(&text, "json")
        .iter()
        .map(|own| serde_json::from_str(own).unwrap())
        .collect();
    let [look, test, shown, _] = &calls[..] else {
        panic!("the page has two calls and two answers");
    };
    let run = |project: &Project, call: &Value| {
        let args = arguments(call);
        project.run(&args.iter().map(String::as_str).collect::<Vec<_>>())
    };

    let swapped = card("page", &[], &[(12, "IO5"), (13, "IO6")]);
    let (code, answer, err) = run(&swapped, look);
    assert_eq!(code, Some(0), "{err}");
    let vhdl = answer["vhdl"].as_str().unwrap();
    for line in blocks(&text, "text")[0].lines() {
        assert!(vhdl.contains(line), "{line} is not in {vhdl}");
    }
    let (code, answer, err) = run(&swapped, test);
    assert_eq!(code, Some(1), "{err}");
    assert!(holds(&answer, shown), "{answer:#}");
    assert_eq!(answer["failures"].as_array().unwrap().len(), 4);

    let (code, answer, err) = run(&card("right", &[], &[]), test);
    assert_eq!(code, Some(0), "{answer:#} {err}");
    assert_eq!(answer["failures"], json!([]));

    // What the page says about other mistakes.
    let (_, answer, _) = run(&card("address", &[(1, "A5"), (2, "A4")], &[]), test);
    let failures = answer["failures"].to_string();
    assert!(failures.contains("address 9x: nCS is 0"), "{failures}");
    assert!(failures.contains("address Ax: nCS is 1"), "{failures}");
    let (_, answer, _) = run(&card("open", &[(5, "nEN")], &[]), test);
    let floats = json!([{ "net": "/nEN", "problem": "an input floats", "pins": ["U1.5"] }]);
    assert!(holds(&answer["nets"], &floats), "{answer:#}");
    let (code, _, err) = run(&card("gone", &[(6, "+3V3")], &[]), test);
    assert_eq!(code, Some(1));
    assert!(err.contains("no declaration for \"\\/A7\\\""), "{err}");
    let mut dark = test.clone();
    dark["high"] = json!([]);
    let (_, answer, _) = run(&card("dark", &[], &[]), &dark);
    let floats = json!([{ "net": "+3V3", "problem": "an input floats" }]);
    assert!(holds(&answer["nets"], &floats), "{answer:#}");
}

#[test]
#[ignore = "needs ghdl"]
fn ghdl_runs_the_examples_without_a_schematic() {
    let own = card("examples", &[], &[]);
    let script = |text: &str| -> Value {
        let output = Command::new(env!("CARGO_BIN_EXE_pcbcraft"))
            .args(["script", "run", "-e", text])
            .current_dir(&own.0)
            .output()
            .unwrap();
        let err = String::from_utf8_lossy(&output.stderr).into_owned();
        serde_json::from_slice(&output.stdout).unwrap_or_else(|_| panic!("{err}"))
    };
    let found = script(&blocks(&page("SKILL.md"), "rhai")[0]);
    assert_eq!(
        found,
        json!({ "first": "both at A000", "better": "never both" })
    );

    let guide = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/user-guide/ghdl.md");
    let guide = std::fs::read_to_string(guide).unwrap();
    let found = script(&blocks(&guide, "rhai")[0]);
    assert_eq!(found, json!({ "4 bits": false, "8 bits": true }));
    std::fs::write(own.0.join("test.vhd"), &blocks(&guide, "text")[0]).unwrap();
    let (code, answer, err) = own.run(&["test.vhd"]);
    assert_eq!(code, Some(1), "{err}");
    let shown: Value = serde_json::from_str(&blocks(&guide, "json")[0]).unwrap();
    assert_eq!(answer, shown);
}

/// The example of the skill as a test that stays with the project. `changes` go
/// into its spec.
fn kept(project: &Project, changes: Value) {
    let folder = project.0.join("tests/pcbcraft");
    std::fs::create_dir_all(folder.join("logic")).unwrap();
    for (from, to) in [("models.vhd", "models.vhd"), ("test.vhd", "bus.vhd")] {
        let to = folder.join("logic").join(to);
        std::fs::copy(project.0.join(from), to).unwrap();
    }
    let guide = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../docs/user-guide/tests/Logic.md"
    );
    let guide = std::fs::read_to_string(guide).unwrap();
    let shown = blocks(&guide, "json")[0].replace("board.kicad_pro", "bus.kicad_pro");
    let mut own: Value = serde_json::from_str(&shown).unwrap();
    for (key, change) in changes.as_object().unwrap() {
        own["spec"][key] = change.clone();
    }
    std::fs::write(folder.join("card.json"), own.to_string()).unwrap();
}

#[test]
#[ignore = "needs ghdl"]
fn ghdl_runs_a_test_that_stays_with_the_project() {
    let run = |project: &Project, ghdl| {
        kept(project, json!({}));
        let args = ["tests", "run", "--name", "card", "--format", "json"];
        let (code, answer, err) = project.pcbcraft(&args, ghdl);
        let findings = answer["findings"].as_array().cloned().unwrap_or_default();
        let texts = findings.iter().map(|own| own["message"].to_string());
        (code, texts.collect::<Vec<_>>().join("\n"), err)
    };
    let (code, found, err) = run(&card("kept", &[], &[]), None);
    assert_eq!((code, found.as_str()), (Some(0), ""), "{err}");

    let swapped = card("kept-swapped", &[], &[(12, "IO5"), (13, "IO6")]);
    let (code, found, err) = run(&swapped, None);
    assert_eq!(code, Some(1), "{err}");
    let wanted = "write 00100000: the device sees 01000000 at 3250ns (bus.vhd:32)";
    assert!(found.contains(wanted), "{found}");

    // Without the program nothing is known of the board, so nothing passes.
    let (code, found, _) = run(&card("kept-none", &[], &[]), Some("/no/such/ghdl"));
    assert_eq!(code, Some(1));
    assert!(found.contains("install GHDL"), "{found}");

    // A net with another name is one that the test cannot see any more.
    let renamed = card("kept-renamed", &[(6, "A17")], &[]);
    let (code, found, _) = run(&renamed, None);
    assert_eq!(code, Some(1));
    assert!(found.contains("no declaration for"), "{found}");

    let own = card("kept-new", &[], &[]);
    let args = ["tests", "init", "type", "Logic", "bus"];
    let (code, _, err) = own.pcbcraft(&args, None);
    assert_eq!(code, Some(0), "{err}");
    let groups = std::fs::read_to_string(own.0.join("pcbcraft.yaml")).unwrap();
    assert!(
        groups.contains("quick:\n") && groups.contains("- bus"),
        "{groups}"
    );
}

/// The same test with a pattern in which every second bit is alike.
fn weaken(project: &Project) {
    let path = project.0.join("test.vhd");
    let text = std::fs::read_to_string(&path).unwrap();
    let good = "one := (others => '0'); one(i) := '1';";
    assert!(text.contains(good), "{text}");
    let weak = "if i mod 2 = 0 then one := x\"55\"; else one := x\"AA\"; end if;";
    std::fs::write(path, text.replace(good, weak)).unwrap();
}

#[test]
#[ignore = "needs ghdl"]
fn ghdl_says_which_mistakes_a_test_does_not_notice() {
    let run = |project: &Project| {
        let parts = ["--part", "U1=ls138", "--part", "U2=ls245"];
        let args = ["models.vhd", "test.vhd", "--high", "+3V3", "--mutate"];
        project.run(&[&args[..], &parts].concat())
    };
    let own = card("mutate", &[], &[]);
    let (code, answer, err) = run(&own);
    assert_eq!(code, Some(0), "{answer:#} {err}");
    let found = &answer["mutate"];
    assert_eq!(found["unnoticed"], json!([]), "{answer:#}");
    // Both enables are alike. And the card is at address 1010: it stays there with
    // the two zeros swapped, or the two ones, and nobody uses the other outputs.
    let equal = [
        "U1.1 (A0) and U1.3 (A2) swapped: /A4 and /A6",
        "U1.2 (A1) and U1.6 (E3) swapped: /A5 and /A7",
        "U1.4 (~{E1}) and U1.5 (~{E2}) swapped: /nIORQ and GND",
    ];
    assert_eq!(found["changeNothing"], json!(equal));
    assert_eq!(found["of"], found["tried"]);

    weaken(&own);
    let (code, answer, err) = run(&own);
    assert_eq!(code, Some(0), "a weak test still passes: {answer:#} {err}");
    let shown = blocks(&page("SKILL.md"), "json").pop().unwrap();
    let shown: Value = serde_json::from_str(&shown).unwrap();
    assert!(holds(&answer, &shown), "{answer:#}");
    let texts = answer["mutate"]["unnoticed"].to_string();
    assert!(!texts.contains("/D0 and /D1"), "{texts}");

    // A test that fails anyway says nothing about a mistake.
    let (code, answer, _) = run(&card("mutate-bad", &[], &[(12, "IO5"), (13, "IO6")]));
    assert_eq!(code, Some(1));
    assert_eq!(answer["mutate"]["tried"], 0, "{answer:#}");
}

#[test]
#[ignore = "needs ghdl"]
fn ghdl_warns_of_mistakes_that_no_test_of_the_project_notices() {
    let run = |project: &Project| {
        kept(project, json!({ "mutate": true }));
        let args = ["tests", "run", "--name", "card", "--format", "json"];
        let (code, answer, err) = project.pcbcraft(&args, None);
        let findings = answer["findings"].as_array().cloned();
        let findings = findings.unwrap_or_else(|| panic!("{answer:#} {err}"));
        (code, findings, answer["tests"].to_string())
    };
    let own = card("kept-mutate", &[], &[]);
    let (code, found, lines) = run(&own);
    assert_eq!((code, found), (Some(0), Vec::new()));
    assert!(lines.contains("96 of 96 mistakes noticed"), "{lines}");

    weaken(&own);
    let (code, found, lines) = run(&own);
    assert_eq!(code, Some(0), "a weak test does not make the board wrong");
    // Every swap of two lines with the same level in 55 and AA, on both sides.
    assert!(lines.contains("72 of 96 mistakes noticed"), "{lines}");
    let wanted = "no test notices: U2.2 (A0) and U2.4 (A2) swapped: /D0 and /D2";
    let one = found.iter().find(|own| own["message"] == wanted);
    let one = one.unwrap_or_else(|| panic!("{found:#?}"));
    assert_eq!(
        (&one["severity"], &one["ref"], &one["pad"], &one["net"]),
        (&json!("warning"), &json!("U2"), &json!("2"), &json!("/D0")),
        "{one:#}"
    );
}

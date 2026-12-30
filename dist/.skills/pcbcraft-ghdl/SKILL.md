---
name: pcbcraft-ghdl
description: >
  Check with GHDL and pcbcraft whether the chips of a schematic work together:
  address decoding, chip selects, bus direction, swapped data or address
  lines, enables, two outputs on one line, a missing pull-up, open drain and
  I2C addresses, shift register chains, level shifters, the order of supplies,
  power good, and reset. Has ready models of common logic chips, says how to
  write a test that finds mistakes, and how to read the answer. Use whenever a
  board has a bus, glue logic, 74xx or 4000 chips, a decoder, a transceiver, a
  latch, or a CPLD, when the user asks whether the logic or the wiring is
  right, or mentions VHDL, GHDL, a testbench, or a truth table, and before
  every call of ghdl_run.
---

# Testing the logic of a board

ERC knows the type of a pin, but not what the chip does. It is silent when two data lines are swapped, when a transceiver points the wrong way, or when two chip selects overlap. A logic test finds these before the board exists: pcbcraft writes the connections of the schematic as VHDL, you write what each chip does and what the board is for, and GHDL runs it in a second.

## When it is worth it

| Worth it | Not worth it |
|---|---|
| Address decoders, comparators with jumpers, several chip selects | A controller with sensors that are wired pin to pin |
| Buses with transceivers, latches, or more than one driver | One pull-up, one LED, one divider |
| Chains of shift registers: the order of bits, who feeds whom | What happens inside a controller or its firmware |
| Open-drain lines, level shifters, two I2C devices of one type | Voltages, currents, edges: [pcbcraft-spice](../pcbcraft-spice/SKILL.md) |
| Enable, power good, and reset from chip to chip | Reflections and crosstalk: [pcbcraft-fields](../pcbcraft-fields/SKILL.md) |
| A connector between two boards, or an old board drawn again | Timing within some nanoseconds |

**Default: test a parallel bus with decoder and transceiver always.** There are 30 lines that look the same, and one wrong pair costs a board.

## Which way to take

| | Way | What it can say |
|---|---|---|
| 1 | `ERCValidator`, and `schematic().pins("U1")` beside the pin table of the datasheet | Open inputs, two outputs of the push-pull kind, wrong pins. Do this first: a model with a wrong pin number tests nothing |
| 2 | `ghdl_run` with `part` | Whether the connected chips do what the board is for |
| 3 | `ghdl_run` without `part`: any VHDL. **The last resort** | It knows nothing of the schematic. For the equations of a programmable chip, or a protocol |

## The three steps

*Example: an I/O card. U1 is a '138 that selects at the addresses A0 to AF, U2 a '245 between the processor (D0 to D7) and the device (IO0 to IO7), and the direction comes from nRD.*

**1. See what a test is written against.** Name each part and a model, and nothing else. GHDL is not needed for this.

```json
{ "part": ["U1=ls138", "U2=ls245"] }
```

The answer has `vhdl`. Each part has an entity with a port for each pin. The entity `board` has a port for each net, with the name of the net between backslashes:

```text
entity ls138 is port (
  p1: in std_logic := 'Z'; -- A0
  p13: inout std_logic := 'Z'; -- ~{Y2}
entity board is
  \/A4\: inout std_logic := 'Z';
  \/nCS\: inout std_logic := 'Z';
```

Read `pulls` (resistors to a supply, which pcbcraft finds alone), `joined`, and `leftOut` here already. Everything in `leftOut` has to be a model, a wire, the test itself, or without meaning for the question. A part in `notFitted` is marked *do not populate* and is on no net, as on the board. When the question is about the board with that part, tell the user.

**2. Take or write the models.** [models.md](models.md) has buffers, transceivers, gates, decoders, latches, shift registers, transistors, a regulator, a reset chip, and an I2C memory. For this example copy `ls138` and `ls245` into `models.vhd`. The file may only hold models that `part` names.

**3. Write the test.** It is the entity `test`. It plays all that is not on the list: the processor, the device, a connector.

```vhdl
library ieee; use ieee.std_logic_1164.all; use ieee.numeric_std.all;
entity test is end;
architecture bench of test is
  signal a: std_logic_vector(7 downto 4) := "0000";
  signal n_iorq, n_rd: std_logic := '1';
  signal d: std_logic_vector(7 downto 0) := (others => '0');
  signal io: std_logic_vector(7 downto 0) := (others => 'Z');
  signal n_cs: std_logic;
begin
  chips: entity work.board port map (
    \/A4\ => a(4), \/A5\ => a(5), \/A6\ => a(6), \/A7\ => a(7),
    \/nIORQ\ => n_iorq, \/nRD\ => n_rd, \/nCS\ => n_cs,
    \/D0\ => d(0), \/D1\ => d(1), \/D2\ => d(2), \/D3\ => d(3),
    \/D4\ => d(4), \/D5\ => d(5), \/D6\ => d(6), \/D7\ => d(7),
    \/IO0\ => io(0), \/IO1\ => io(1), \/IO2\ => io(2), \/IO3\ => io(3),
    \/IO4\ => io(4), \/IO5\ => io(5), \/IO6\ => io(6), \/IO7\ => io(7));
  process
    variable one: std_logic_vector(7 downto 0);
  begin
    n_iorq <= '0';                                -- all addresses: only Ax selects
    for i in 0 to 15 loop
      a <= std_logic_vector(to_unsigned(i, 4));
      wait for 100 ns;
      assert n_cs = '0' or n_cs = '1' report "nCS has no level" severity error;
      assert (n_cs = '0') = (i = 10)
        report "address " & to_hstring(a) & "x: nCS is " & to_string(n_cs) severity error;
    end loop;
    n_iorq <= '1'; a <= "1010"; wait for 50 ns;
    for i in 0 to 7 loop                          -- one bit at a time, out and in
      one := (others => '0'); one(i) := '1';
      d <= one; n_rd <= '1'; n_iorq <= '0'; wait for 100 ns;
      assert io = one
        report "write " & to_string(one) & ": the device sees " & to_string(io) severity error;
      n_iorq <= '1'; d <= (others => 'Z'); wait for 50 ns;
      io <= one; n_rd <= '0'; n_iorq <= '0'; wait for 100 ns;
      assert d = one
        report "read " & to_string(one) & ": the processor sees " & to_string(d) severity error;
      n_iorq <= '1'; io <= (others => 'Z'); wait for 50 ns;
      assert d = "ZZZZZZZZ" report "the bus is not released after a read" severity error;
    end loop;
    std.env.finish;
  end process;
end;
```

**A net that keeps one level** needs a signal too, because an `inout` port takes no constant: `signal low, high: std_logic;`, then `low <= '0'; high <= '1';` beside the port map, and `\/ADDR0\ => high, \/ADDR1\ => low`. One signal can go to many ports. The assignment is a must: a start value alone (`signal high: std_logic := '1';`) drives nothing, and the net gets `'X'`.

```json
{ "part": ["U1=ls138", "U2=ls245"], "high": ["+3V3"], "file": ["models.vhd", "test.vhd"] }
```

On this board IO5 and IO6 are swapped at U2. ERC finds nothing. The answer, with two of its four failures:

```json
{
  "ok": false,
  "ended": "finish",
  "at": "4050ns",
  "failures": [
    { "at": "3250ns", "severity": "error", "file": "test.vhd", "line": 32,
      "text": "write 00100000: the device sees 01000000" },
    { "at": "3400ns", "severity": "error", "file": "test.vhd", "line": 36,
      "text": "read 00100000: the processor sees 01000000" }
  ]
}
```

Bit 5 arrives as bit 6 and the other way round, in both directions, and the other six bits are right. So two lines are swapped, and `schematic().pins("U2")` shows IO5 on pin 12, where the datasheet has B6. After the correction `ok` is true and `failures` is empty.

**Keep the test.** Offer the user to make it a test of the project, so that a later change of the schematic cannot break it without anybody noticing. `pcbcraft tests init type Logic card` (MCP `tests_init_type`) writes `tests/pcbcraft/card.json`. Put the VHDL beside it, and write the same names into the spec:

```text
{ "project": "../../board.kicad_pro", "schematic": { "U1": "ls138", "U2": "ls245" },
  "high": ["+3V3"], "models": ["logic/models.vhd"],
  "benches": { "bus": { "file": "logic/test.vhd" } }, "mutate": true }
```

`benches` can have several tests for the same connections. `mutate` warns when a later change of the test or the board leaves a mistake that nobody would notice. `pcbcraft tests run` runs them with the others.

## What to pass

| Argument | When |
|---|---|
| `high` | Every supply that is simply on. Ground is low by its name. **A supply that is missing here is reported as floating**, unless the test or the model of a regulator drives it |
| `wire` | Parts with two pins that are a connection: a series resistor, a 0 Ω, a closed jumper, a ferrite bead |
| `settle` | How long a net may float or be unknown, 50 ns by default. Longer for slow supplies and for registers that wake up unknown |
| `time` | For a test without an end of its own, or one that takes more than 1 ms |
| `mutate` | Once the test passes: see [below](#is-the-test-any-good) |
| `option` | `--vcd=out.vcd` writes a file for a waveform viewer. `-gNAME=5` sets a generic of the test |

## The nine levels

| Level | On the board |
|---|---|
| `'0'`, `'1'` | An output drives it |
| `'L'`, `'H'` | Only a resistor holds it |
| `'Z'` | Nobody drives it: the pin is off, or the line floats |
| `'X'` | Two outputs fight, or a model cannot know its output |
| `'U'` | Nothing has given it a level since the start. Usually a signal of the test without a start value |
| `'W'` | A pull-up against a pull-down |
| `'-'` | Not used here |

Two outputs on one line give `'X'` only when they differ. Two that happen to say the same look fine, so test with patterns in which they differ.

`to_x01` turns `'H'` into `'1'`, `'L'` into `'0'`, and all others into `'X'`. **Must: read inputs through it**, in models and in the test. `s = '1'` is false for a line that a pull-up holds high. To check that a line is *released*, compare without it: `s = 'Z'`, or `s = 'H'` with a pull-up.

## Tests that find mistakes

A test that only does what the designer had in mind passes on a wrong board too. Take from this list what fits:

- **One bit at a time over each bus.** `01`, `02`, `04`, up to `80` finds each swapped, missing, or shorted line and names it. `00`, `FF`, and `55` do not: a swap of D0 and D2 passes all three.
- **Both directions**, each with its own source. The reading direction is the one that is forgotten.
- **All addresses, or the right one and each address that differs in one bit.** A decoder that ignores a line answers twice.
- **Nobody selected.** Every shared line has to be `'Z'` or held by its resistor, and the selected device must let go afterwards.
- **Two at once.** Enable each pair of drivers that must exclude each other, and look for `'X'`.
- **The turn of a bus.** Read, then write without a pause. A pause of the test hides the overlap.
- **The time before the first clock and before reset ends.** What do relays, gates, and chip selects do then?
- **Supplies one after the other.** Leave the supply out of `high`, drive it from the test, and check that no enable or reset is active while it is low.
- **Each position of a jumper**, open and closed. A signal of the test is `'0'` for closed and `'Z'` for open.

## Is the test any good?

**Must: ask this before you say that the connections are right.** A test that passes proves nothing until it has failed on a wrong board. Run the one that passes again with `mutate`:

```text
{ "part": ["U1=ls138", "U2=ls245"], "high": ["+3V3"], "file": ["models.vhd", "test.vhd"], "mutate": true }
```

pcbcraft makes mistakes in the connections, one after the other: two lines of a bus swapped, two enables swapped, a pin open, an input on the other supply, a pull-up missing. It runs the test with each of them, and lists those that nobody noticed. The test of the example notices all. When its loop writes only `55` and `AA`, it still passes, and the answer has this among others:

```json
{
  "ok": true,
  "mutate": {
    "of": 99,
    "tried": 99,
    "unnoticed": [
      { "mistake": "swapped", "text": "U2.2 (A0) and U2.4 (A2) swapped: /D0 and /D2",
        "pins": ["U2.2", "U2.4"], "nets": ["/D0", "/D2"] }
    ],
    "changeNothing": ["U1.4 (~{E1}) and U1.5 (~{E2}) swapped: /nIORQ and GND"]
  }
}
```

| Key | What to do |
|---|---|
| `unnoticed` | The part behaves in another way and no assertion saw it. Add the case that shows it, from the list above, and run again. What is left, such as a pull-up that only matters while a controller starts, tell the user |
| `unsure` | Not noticed either, and the part alone showed no difference on random levels. **Look at each:** for a gate it means nothing, but a memory never sees its command by chance. Two data lines of a flash that is only asked for its ID stand here |
| `changeNothing` | Nobody can notice these: two inputs of one gate, two enables that are both needed. Nothing to do |
| `unusedPins` | No model looks at these pins, so no test can. A model that leaves out the reset or the write protection stands here |
| `tried` below `of` | There are more mistakes than time. Test fewer parts at once |

It takes some seconds. It says nothing about parts without a model, and nothing about a model that is wrong itself.

## Reading the answer

Go by time: the first problem causes most of the others. `nets` already shows only those that went bad first and counts the rest under `later`.

| The answer says | Usual cause | Look at |
|---|---|---|
| Two bits exchanged, all else right | Two lines swapped, on the schematic, not in the test | The pins of these two nets, on each part along the way |
| All bits in reverse order | A connector or a chip side counted from the other end | Pin 1 of the connector. '245 and '573 count down on their second side |
| Address 9x answers in place of Ax (1001, 1010) | Two address lines swapped | The two bits that differ |
| It answers at two addresses | A line of the decoder is on a supply or missing | Which bit both addresses do not share |
| Only reads give `X`, and `nets` names pins of two chips | Two outputs on at the same time | The enable of each: do their equations exclude each other? |
| Writing gives `Z` on the far side, and `nets` names the near side | The transceiver points the wrong way | Direction pin: '245 has high = from A to B |
| `an input floats` | A missing pull-up, a label with a typo, or a driver that has no model | `pins` has one entry only, or `leftOut` names the driver |
| `an input floats` on a supply | It is not in `high` | The call, not the board |
| `the level is unknown` at the very start, on what the test drives | A signal without a start value | `:= 'Z'` or `:= '1'` in the test |
| `the level is unknown` on outputs of a register at the start | The board really does not know it | Is a reset or a pull resistor needed? |
| `ended` is `idle`, with a `why` | The test waited for something that never came, or lacks `std.env.finish` | The last report before it |
| `ended` is `unsettled` | A loop without a delay, often a latch from two gates | `after 5 ns` in each model |
| `GHDL refuses the source: no declaration for "\/A7\"` | **Often a finding:** the net is on none of these parts | The names in the answer of step 1 |
| `entity "ls245" was not analysed` | `part` does not name this model | The names, or a model too many in the file |
| `only 'in' ports may be associated with expression` | A constant in the port map of `board` | A signal with this level, assigned in the test. See step 3 |
| `port "p1" can't be assigned` | A model writes a pin that the symbol calls an input | The pin number, then the type in the symbol |

`ok: true` means: no assertion failed, no net was bad, and the test came to its own end. It holds for the parts that you named and the cases that you tried. **Tell the user which parts are in `leftOut`** and which cases the test covers.

## What it does not say

A `'1'` here has no voltage and no speed. Check these by hand when chips of different supplies or families meet:

| Input | Low is below | High is above |
|---|---|---|
| CMOS at 5 V: HC, AHC, 4000 | 1.5 V | **3.5 V** |
| TTL levels at 5 V: HCT, AHCT, LS | 0.8 V | 2.0 V |
| 3.3 V: LVC, LVT | 0.8 V | 2.0 V |
| CMOS at 3.3 V: HC, AHC, most controllers | 1.0 V | 2.3 V |
| CMOS at 1.8 V | 0.6 V | 1.2 V |

- **Between the two the input is undefined**, may oscillate, and takes more current. Default: 0.4 V between the worst output and the limit.
- A CMOS output with little load is within 0.1 V of its supply. An LS output promises only 2.7 V. So 3.3 V CMOS drives HCT at 5 V, but **not HC at 5 V**, and LS does not drive HC without a pull-up.
- An output of 5 V into a chip at 3.3 V: only when its datasheet calls the input 5 V tolerant.
- **A chip without its supply** is fed through the diodes of its inputs, and pulls the bus low. HC does this. Look for "Ioff" or "partial power-down" in the datasheet; LVC usually has it.
- **Timing, start values** for one chip in the worst case: 7 ns for LVC, 10 ns for AHC at 5 V, 25 to 40 ns for HC at 5 V, and up to twice that for HC at 3.3 V. Add up the longest way (decoder, then transceiver, then setup time) and compare it with the bus cycle.
- **Slow edges:** an input without Schmitt trigger wants them faster than about 10 ns for each volt (LVC) to 100 ns (HC). An RC at a clock or reset input needs a '14 behind it.
- **The rise time of an open-drain line** is about 0.85 · R · C. I2C allows 1000 ns at 100 kHz and 300 ns at 400 kHz. See [interfaces](../pcbcraft/knowledge/interfaces.md).
- A clock line that rings crosses the threshold several times, and a counter counts them. That is a question for [pcbcraft-fields](../pcbcraft-fields/SKILL.md) and [pcbcraft-spice](../pcbcraft-spice/SKILL.md).

## VHDL without the schematic

The last resort, for what is not a chip on the schematic. In a script `ghdl_run` is a function, so variants are a loop. Here two select equations of a programmable chip: does an address belong to both?

```rhai
// needs: ghdl
let variants = #{
    first: ["a(15) and not a(14)", "a(15) and a(13)"],
    better: ["a(15) and not a(14)", "a(15) and a(14) and a(13)"]
};
let found = #{};
for name in variants.keys() {
    let own = variants[name];
    let run = ghdl_run(#{ vhdl: `
        library ieee; use ieee.std_logic_1164.all; use ieee.numeric_std.all;
        entity test is end;
        architecture bench of test is
          signal a: std_logic_vector(15 downto 0) := (others => '0');
          signal ram, io: std_logic;
        begin
          ram <= ${own[0]};
          io  <= ${own[1]};
          process begin
            for i in 0 to 255 loop
              a <= std_logic_vector(to_unsigned(i, 8)) & x"00"; wait for 10 ns;
              assert (ram and io) = '0' report "both at " & to_hstring(a) severity error;
            end loop;
            std.env.finish;
          end process;
        end;
    ` });
    found[name] = if run.ok { "never both" } else { run.failures[0].text };
}
found
```

## Usual mistakes

- **The model is copied from the schematic.** Then both have the same mistake. Take pins and function from the datasheet.
- A signal that the test assigns has no start value. It begins with `'U'` and drives that onto the board.
- A signal of the test has a start value and is never assigned. Then nothing drives it, and the net has no level.
- The test drives `'1'` onto an open-drain line, or leaves its own driver on while a chip answers. Give it `'Z'` first, and wait.
- Nothing drives the data bus while the transceiver is on, so the far side is unknown. On the board it would float too.
- `severity note` or `warning` for a condition that must hold. Only `error` and `failure` make the test fail.
- `use ieee.numeric_std.all` stands only before the test. Each unit that counts needs its own.
- The delay of a model is longer than the wait of the test, so the test sees the old value.
- A result of this test called "the board works". It says that the connections fit the logic. Levels, timing, and supplies come on top.

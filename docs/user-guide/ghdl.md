# Logic tests with GHDL

`pcbcraft ghdl run` checks with [GHDL](https://github.com/ghdl/ghdl) whether chips work together. It writes the connections of the schematic as VHDL. You write what each chip does and a test, and it says which assertion failed, which net floats, and which net has no clear level. The MCP tool is `ghdl_run`.

ERC does not see such mistakes: two swapped data lines, a transceiver that points the wrong way, two chip selects that overlap.

First ask what a test is written against. This needs no GHDL:

```bash
pcbcraft ghdl run --part U1=ls138 --part U2=ls245
```

`U1=ls138` is a part of the schematic and the name of the model that describes it. The answer has the text under `vhdl`: an entity for each model, with a port `p1`, `p2` for each pin, and the entity `board`, with a port for each net, such as `\/D0\`. Then write an `architecture` for each model and an entity `test` that drives `board`, and run them:

```bash
pcbcraft ghdl run models.vhd test.vhd --part U1=ls138 --part U2=ls245 --high +3V3
```

Most ports of `board` are `inout`, because any pin on the net may drive it. VHDL takes only a signal for such a port, and refuses a constant such as `\/ADDR0\ => '1'` with `only 'in' ports may be associated with expression`. Make one signal for each level, **assign** it, and give it to as many ports as you like. With a start value alone nothing drives it, and the net has no level:

```vhdl
architecture bench of test is
  signal low, high: std_logic;
begin
  low <= '0';
  high <= '1';
  chips: entity work.board port map (\/ADDR0\ => high, \/ADDR1\ => low, \/ADDR2\ => low);
```

The skill `pcbcraft-ghdl` has models of common logic chips, a complete example, and what each answer usually means. [ai.md](ai.md) says how to install the skills.

Without `--part` it runs any VHDL, which knows nothing of the schematic. `-` reads standard input, and `-e` takes the text itself:

```text
library ieee; use ieee.std_logic_1164.all;
entity test is end;
architecture bench of test is
  signal enable, busy: std_logic := '0';
begin
  process begin
    enable <= '1'; wait for 10 ns;
    assert busy = '1' report "busy does not follow enable" severity error;
    std.env.finish;
  end process;
end;
```

`pcbcraft ghdl run test.vhd` prints this and ends with exit code 1:

```json
{
  "ok": false,
  "ended": "finish",
  "at": "10ns",
  "failures": [
    {
      "at": "10ns",
      "severity": "error",
      "file": "test.vhd",
      "line": 8,
      "text": "busy does not follow enable"
    }
  ]
}
```

GHDL itself ends with 0 also after a failed assertion. pcbcraft reads what it says instead.

It needs the program GHDL (`apt install ghdl`, `brew install ghdl`, `pacman -S ghdl`). The variable `GHDL` names another one than the one that is installed. A run is stopped after a minute.

| Flag | MCP | Meaning |
|---|---|---|
| `FILE...` | `file` | VHDL files, relative to the project directory, in the order in which one needs the other |
| `-e`, `--vhdl` | `vhdl` | The VHDL itself. It comes after the files |
| `--part` | `part` | A part of the schematic and its model, repeatable: `U1=ls245`. Two parts can share a model |
| `--high` | `high` | A supply net that is on from the start, repeatable. Ground is low by its name |
| `--wire` | `wire` | A part with two pins that is a wire here, repeatable, such as a series resistor or a closed jumper |
| `--settle` | `settle` | How long a net may float or be unknown before it is reported. `50ns` by default |
| `--time` | `time` | When to stop, for example `2us`. Without it a test has 1 ms and has to call `std.env.finish` before |
| `--top` | `top` | The entity to run. `test` by default |
| `--option` | `option` | More options for GHDL, repeatable: `-gWIDTH=8` for a generic, `--vcd=out.vcd` for a file with all signals. VHDL-2008 is the default |
| `--input` | `input` | A `.kicad_pro` or `.kicad_sch` file. The project in the directory by default |
| `--mutate` | `mutate` | Is the test any good? See [below](#is-the-test-any-good) |

`high`, `wire`, `settle`, `input`, and `mutate` are only for a run with `part`.

## What is taken from the schematic

- The nets of all sheets, by name, and the pins of the parts that you name.
- **Resistors from a net to a supply** hold the net weakly, `'H'` or `'L'`, as long as the supply is there. Nobody has to name them.
- Parts named in `wire` join their two nets. The net of a supply keeps its name, or else the first in the alphabet.
- **A part that is not fitted is on no net**, also when its whole sheet is left out. A chip drives nothing then, a resistor holds nothing, and a part in `wire` joins nothing. `notFitted` has those that you named.
- All other parts on these nets are in `leftOut`. A capacitor between supplies is not mentioned, because it does nothing here.

A pin that the symbol calls an input can only be read by its model. All others can drive.

## Is the test any good?

A test that passes can be one that sees nothing. With `--mutate` pcbcraft makes mistakes in the connections, one after the other, runs the test with each, and lists those that it did not notice:

```bash
pcbcraft ghdl run models.vhd test.vhd --part U1=ls138 --part U2=ls245 --high +3V3 --mutate
```

| Mistake | Where it is made |
|---|---|
| Two lines swapped | On one part, where the nets or the names of the pins differ only in a number or an inversion: `D0` and `D5`, `1A` and `2A`, `Q` and `~{Q}` |
| Two controls swapped | On one part, between inputs that are no line of a bus: enable and direction |
| The same pin exchanged | Between two parts with one model: two chip selects |
| A pin open | Every pin with a net, but not the supplies |
| An input on the other supply | Where it is tied to one: an enable that is high instead of low |
| A pull-up or pull-down missing | Every one in `pulls` |

The nets stay the same, so the test needs no change. The answer is under `mutate`:

| Key | Meaning |
|---|---|
| `of`, `tried` | How many mistakes there are, and how many were tried: at most 1000, and no new one after 30 seconds |
| `noticed` | The test failed with them, or GHDL stopped or did not come to an end because of them |
| `unnoticed` | The test passed, though the part behaves in another way: `mistake`, `text`, `pins`, and `nets`. The first 40, and `moreUnnoticed` counts the rest. The test lacks a case |
| `unsure` | The test passed, and nobody can say whether the mistake changes anything |
| `changeNothing` | The mistake makes no difference, so no test can notice it: two inputs of one gate |
| `unusedPins` | Pins that no model looks at. No mistake is made there |
| `why` | Why nothing was tried: the test fails without a mistake |

pcbcraft does not know what a chip does, but your model says it. After a mistake that the test did not notice, the part runs beside a copy with the mistake, with 20,000 random levels on its nets. When both differ, the mistake is `unnoticed`. When they never do although both pins had an effect, the pins are equal for the model, and the mistake is in `changeNothing`. All else is `unsure`: a memory that waits for a command never gets it by chance. An output that leads to no other pin and is not named in the test does not count. Mistakes that leave the same circuit are not made at all, such as one of two equal pull-ups missing.

An unnoticed mistake does not change `ok` or the exit code. A run with 100 mistakes takes 2 or 3 seconds, one with 560 takes 7.

## The answer

| Key | Meaning |
|---|---|
| `ok` | No assertion of the severity `error` or `failure` failed, no net was bad, and the test came to its end |
| `ended`, `at` | `finish`: the test called `std.env.finish`. `time`: it was stopped, which is good only when you passed `time`. `idle`: nothing was left to happen. `unsettled`: signals went on to change without any time passing |
| `why` | What else is wrong when no assertion failed, for example that nothing in the source asserts anything |
| `nets` | Nets that floated at an input, or had no clear level, for longer than `settle`: `net`, `at`, `problem`, and the `pins` on it. Only the first ones, because they cause the others. `later` counts those |
| `failures` | Assertions that failed: `at`, `severity`, `file`, `line`, `text`. The first 20 different ones. One that fails again and again has `count` and `lastAt`. `moreFailures` counts the rest |
| `reports` | Notes and warnings of the source, in the same form. The first 50 different ones, and `moreReports` |
| `messages` | What GHDL itself said |
| `pulls` | Resistors that it found: `R1 pulls /SEL to +3V3` |
| `joined` | Nets that a wire made one |
| `notFitted` | Parts named in `part` and `wire` that are not fitted, so they are on no net |
| `leftOut` | Parts on these nets that have no model. **The answer says nothing about them** |
| `mutate` | Only with `--mutate`: which mistakes the test noticed. See above |
| `vhdl` | Only without a source: the text that a test is written against |

| Exit code | Meaning |
|---|---|
| 0 | `ok` is true, or there was no source and the answer is the connections |
| 1 | The test failed, with the answer on stdout. Or GHDL refuses the source, a part or a net is not known, or a program is missing, with a message on stderr |
| 2 | Wrong arguments. Nothing was run |

A message such as `no declaration for "\/A7\"` is often a finding: this net is on none of the named parts.

A test that has to hold after later changes too becomes a test of the project: the type [`Logic`](tests/Logic.md) runs it with the others.

In a script `ghdl_run` returns the same data, and a test that fails does not stop the script:

```rhai
// needs: ghdl
let found = #{};
for width in [4, 8] {
    let own = ghdl_run(#{ option: [`-gWIDTH=${width}`], vhdl: `
        library ieee; use ieee.std_logic_1164.all; use ieee.numeric_std.all;
        entity test is generic (WIDTH: natural := 1); end;
        architecture bench of test is
        begin
          process begin
            assert to_unsigned(200, WIDTH) = 200 report "200 does not fit" severity error;
            std.env.finish;
          end process;
        end;
    ` });
    found[`${width} bits`] = own.ok;
}
found
```

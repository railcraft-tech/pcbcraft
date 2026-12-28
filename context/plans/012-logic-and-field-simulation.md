# Simulating logic, heat, and fields

Status: all phases are done since 2026-12-28. See [Phases](#phases), and [what came out](#what-came-out).

[Plan 011](011-circuit-simulation.md) added ngspice: what happens on a net over time. Three questions stayed open, and each has a free program that answers it.

| Question | Program | Before |
|---|---|---|
| Do the chips on this board work together: addresses, directions, enables, resets? | GHDL | ERC compares pin types. It does not know what a chip does |
| How warm does this copper get? What impedance has this track? | Elmer | Tables and formulas in the skill, marked "Not measured" |
| What does a gap in the ground plane do to a fast signal? | openEMS | Rules in the EMC test |

GHDL came first. It was the smallest step, it runs in 0.2 s, it has ready binaries for Linux, macOS, and Windows, and it finds mistakes that nothing in pcbcraft finds today.

## What was tried first

All of it on 2026-12-28, by hand, before anything was written.

### GHDL 6.1

The try was a demo schematic of KiCad: an ISA card with an address comparator, a bus transceiver, a buffer, a PAL, and a resistor network. A script wrote the VHDL for the connections from the pins and nets that pcbcraft reads. The behaviour of the five parts (37 lines) and the test (38 lines) were written by hand. Then the schematic was broken in four ways.

| Mistake in the schematic | ERC | GHDL |
|---|---|---|
| None | The same as before | No errors |
| A8 and A9 swapped at the comparator | Nothing new | The card does not answer at `120`, and it answers at `1A0` instead of `2A0` |
| D3 and D4 swapped at the transceiver | Nothing new | The PC reads `00010000` instead of `00001000` |
| Direction and enable swapped | Nothing new | A write does not arrive |
| Pull-up network removed | A warning about a no-connect mark that is left over | Three inputs float |

What this showed:

- **A test finds only what it asks for.** With the jumpers at `300` the swapped address lines passed, because both lines were high. Two more settings found them.
- **The connections must come from the schematic.** An agent that writes them by hand can repair a mistake without noticing, and then the test passes.
- **Most false alarms came from the frame, not from the models.** A port without a driver is `'U'`, and a start value is not a driver. pcbcraft can get this right once, for all.
- **An `'X'` spreads.** One floating input gave more than 40 errors. The first one in time is the cause.

How GHDL behaves:

| Tried | Found |
|---|---|
| Exit code after a failed `assert` | 0. With severity `failure` it is 1 |
| A test that runs until `--stop-time`, or a loop of gates that never settles | 0, with a line that begins with `ghdl:info` |
| `std.env.finish` | 0, with `simulation finished @5ns` |
| `attribute foreign ... "VHPIDIRECT libc.so.6 system"` | **Starts a shell**, from a VHDL file alone |
| A `file` declaration | Reads and writes any file |
| `file_close(output)` and then `file_open(output, "name", write_mode)` | **Writes a file without the words `file` and `foreign`**. Also reached as `std.textio.file_open`, without a `use` |
| The extended identifier `\foreign\` | Harmless: another attribute with a similar name |
| An endless loop, an endless report, 1.6 GB of variables | Runs until somebody stops it |
| Net names as extended identifiers, `\/PC-DB7\` and `\~{RST}\` | Work |

### Elmer 26.2

| Tried | Found |
|---|---|
| Impedance from the cross-section of a track, four cases of the skill's tables | 50.0, 49.7, 90.2, and 99.6 Ω, where the tables say 50, 50, 90, and 100. About 0.6 s |
| A track 1 mm wide and 50 mm long with 3 A | 23.9 mΩ, and 24.8 K warmer. With a plane below 13.6 K. 11 to 20 s |
| 1 W in a part on 1 cm² of copper | 185 K/W, above a plane 75 K/W, with vias 48 K/W. 10 to 14 s |
| `Procedure` in its input file | Loads any library |
| `fopen` and `save` in its formulas | Write any file |

The mesh was written by hand from a raster of the copper, so no other program is needed. The heat that goes into the air was assumed: 10 W/m²K.

### openEMS 0.37

| Tried | Found |
|---|---|
| A 50 Ω track, 20 mm long | 50.9 Ω. 36 to 40 s |
| The same with a gap of 1 mm in the ground | S11 at 5 GHz is -8 dB instead of about -52 dB |
| The name of a probe, `../escaped` | Writes outside its folder |
| Attributes with a file name | Read any file |

It takes one XML file, so neither Python nor Octave is needed.

## Decisions

- **GHDL has one door, `ghdl_run`.** The user decided so on 2026-12-28. Every MCP tool is a function in scripts, so a script calls the same thing, and there is no second API for it. It takes VHDL that somebody wrote, and it can put the connections of the schematic under it.
- **pcbcraft writes the connections, the agent writes the rest.** The rest is the behaviour of the parts, from their datasheets, and the test.
- **All programs are optional.** Each one is used when it is there. A switch of `pcbcraft mcp` turns it off.
- **No program is checked for what its input could start.** The first draft of this plan had a check in front of each one, as ngspice had then. The user dropped all of them on 2026-12-28: the agent has a shell anyway, so a check only takes away models and options. Who runs a server for others turns programs off with the switches.
- **An answer says what it leaves out**: the parts on the same nets that have no model.
- **Elmer and openEMS are used from scripts.** Nobody writes a mesh by hand. Their raw tools are the last resort, and the skill says so.

## Phase 1: programs that can be turned off

`pcbcraft mcp --no-ngspice --no-ghdl --no-elmer --no-openems`.

| State | Raw tool in the MCP list | Function in a script |
|---|---|---|
| Installed | Yes | Works |
| Not installed | No | Throws, and says what to install and which variable names the program |
| Turned off | No | Throws, and says which switch turned it off |

- One module, `commands/programs.rs`, makes the adapters, or refuses with the reason.
- A client that calls a hidden tool anyway gets the reason, not "unknown tool".
- The `Simulation` test fails when ngspice is turned off. It does not pass and is not skipped, as when ngspice is missing.
- The server looks for the programs each time a client asks for the list. `spice_run` was always listed before.
- The command line has no switches. Who types `pcbcraft spice run` wants ngspice.

## Phase 2: `ghdl_run` with VHDL from outside

`pcbcraft ghdl run` and the MCP tool `ghdl_run`.

| Argument | Means |
|---|---|
| `file`, repeatable, or `vhdl` | The source |
| `top` | The entity to run. Defaults to `test` |
| `time` | When to stop a test that does not end. Defaults to `1ms` |
| `option`, repeatable | More options for GHDL, such as `--vcd=out.vcd`. `--std=08` is the default |

### Limits

One minute, 256 MiB of output, and on Linux half of the memory of the computer. The other programs have the same limits, with a time that the caller gives.

### The answer

```json
{
  "ok": false,
  "ended": "finish",
  "at": "49.32us",
  "failures": [
    { "at": "16.5us", "severity": "error", "line": 22, "text": "address 120 with jumpers at 120: MATCHL is 1" }
  ]
}
```

`ok` is true only when all of these hold. The exit code of GHDL is not enough.

- No assertion or report of severity `error` or `failure`.
- The test came to its end: `std.env.finish` or `std.env.stop`. A test that hit the time limit, or that ran out of events, may have asked nothing. A `time` that the caller gave counts as an end.
- The signals settled. A loop of gates that never does is a failure.
- The source has at least one `assert`, or one `report` with a severity. With `part` this holds, because the checks on the nets assert.

A failed test ends with exit code 1 and still prints its answer. In a script it returns with `ok` set to `false`, as a failed test run does. VHDL that is refused or has a mistake throws.

## Phase 3: the connections from the schematic

More arguments of the same tool:

| Argument | Means |
|---|---|
| `part`, repeatable: `U1=ls245` | This part has a model with this name. Two parts can share one |
| `high`, repeatable: `VCC` | A supply that is on from the start |
| `wire`, repeatable: `R5` | This part with two pins is a wire here |
| `settle` | How long a net may be unknown or floating. Defaults to `50ns` |
| `input` | A project or a schematic, as in the other commands |

From these pcbcraft writes, and the source of the agent can use:

- **An entity for each model**, with a port for each pin: `p1`, `p2`, and the name of the pin as a comment. Input pins are `in`, all others `inout` with `'Z'` as the start. The agent writes only the `architecture`.
- **The entity `board`**, with a port for each net that a modelled part touches. The names are those of the schematic: `\/PC-DB7\`. A name that VHDL cannot hold gets another one.
- **The supplies.** Ground is `'0'`, `high` is `'1'`. A supply that a modelled regulator switches on is not in `high`, so a test can check the order of supplies.
- **Pull-ups and pull-downs.** A resistor between a net and a supply is a weak `'H'` or `'L'`, and it follows its supply.
- **Two checks on every net**: an input that floats, and a net that is unknown for longer than `settle`. The second means that two outputs fight, or that a model did not know better. Only the first moment is reported, with the pins on the net.

With `part` and without a source nothing runs. The tool then returns this text, so that the agent sees the names before it writes. This works without GHDL.

`leftOut` in the answer lists the parts on these nets that have no model.

### What it is good for

| Good | Not good |
|---|---|
| Address decoders, chip selects, glue logic | Voltages, currents, edges: that is ngspice |
| Swapped lines of a bus, RX and TX, MISO and MOSI | What a program in a microcontroller does. It is a part of the test |
| Bus direction, two outputs at the same time | A board that is one microcontroller and its connectors |
| Enable and power-good chains, resets, strap pins | |
| Dead time of a half bridge | |

Address decoding, swapped bus lines, a wrong bus direction, and missing pull-ups were tried on a schematic. The rest was not.

The skill `pcbcraft-ghdl` says this, and also: read the connections first, take the behaviour from the datasheet, write down what was assumed, try more than one setting, and break one connection on purpose to see the test fail.

## Phase 4: Elmer

| Function | Answers |
|---|---|
| `b.impedance(net)`, `b.impedance([net, net])` | The impedance of a track or a pair, from cuts across it at each millimetre |
| `b.current(net, #{ from, to, amps })` | Voltage drop, warming, the densest place, and the busiest via of a net with a current |
| `b.heat(#{ U1: 1.0 })` | How warm the board gets under parts whose power is known |

- The port asks the question, not the program: the three are one equation on a mesh of bricks. A solver of our own could answer them later, and then Elmer would only be needed for comparison.
- The heat into the air is an assumption, 10 W/m²K from each side, and each answer says so. `air` changes it.
- `elmer_run` takes an input and a mesh description that somebody wrote.
- Elmer has no ready binaries on its release page. Linux has packages, and the build from source worked.

## Phase 5: openEMS

- `b.fields(net, #{ from, to })`: the track with the planes around it, and S-parameters over frequency between two pads. `solid: true` fills the gaps of the planes, so the difference is what they cost. `run: false` says what it would take, and gives the input.
- It is for one question, not for a loop: half a minute for 10 mm, minutes for a long net or a gap that rings.
- `openems_run` takes an XML file that somebody wrote. The input of `b.fields` is a good start for one.

## Where the code goes

| Part | Where |
|---|---|
| The text for the connections, and reading GHDL's messages | `domain/src/logic/` |
| Cuts, bricks, grids, the input of Elmer and openEMS, and what their numbers mean | `domain/src/field/` |
| Taking parts from a schematic or copper from a board, what counts as passed, the answers | `application/src/logic/`, `application/src/field/` |
| The ports `LogicSimulator`, `FieldSolver`, `WaveSolver`, and `RawProgram` | `application/src/ports/` |
| Starting the four programs, and their limits | `crates/simulators`, which was `crates/spice` |
| The commands, the MCP tools, and the module that makes or refuses an adapter | `cli/src/commands/` |
| The methods of `Board` | `cli/src/script/fields.rs` |

Four crates for four programs would have had the same code for starting, waiting, and stopping, so they are one.

`ARCHITECTURE.md` changes in the same commits.

## Phases

| Phase | Result | State |
|---|---|---|
| 1. Switches | Four switches, one place that makes the adapters, hidden tools | Done |
| 2. `ghdl_run` | The adapter, the answer, the skill `pcbcraft-ghdl` | Done |
| 3. Connections | `part`, `high`, `wire`, `settle` | Done |
| 4. Elmer | `b.impedance`, `b.current`, `b.heat`, `elmer_run` | Done |
| 5. openEMS | `b.fields`, `openems_run`, the skill `pcbcraft-fields` for both | Done |

## What came out

**GHDL.** The four mistakes of the table above are found by `ghdl_run` in about 0.2 s each, with the connections that pcbcraft wrote. The correct schematic has no failure of the test itself. It still names one net as floating, whose driver has a model without a level: this is a question to the caller, not a mistake.

**Elmer.**

| Case | Result | Known |
|---|---|---|
| 0.35 mm on 0.21 mm of 7628 | 50.6 Ω | 50 Ω in the skill's table |
| Pair 0.24/0.15 mm on the same | 90.4 Ω | 90 Ω |
| 0.16 mm on 0.1 mm of 3313, and the pair 0.11/0.15 | 50.2 Ω and 99.9 Ω | 50 and 100 Ω |
| 1 mm × 49 mm with 3 A, cold | 23.8 mΩ | 24.5 mΩ at 0.5 mΩ for each square |
| The same, warm | +26 K, and +14 K with a plane | 20 K at 3 A for 0.9 mm in the table |
| 1 W on 4 × 4 mm in 1 cm² of copper | 175 K/W, 73 with a plane, 46 with vias too | 185, 75, and 48 K/W in the first try |

**openEMS.** A line of 50 Ω sends back less than -25 dB up to 5 GHz, and 10 mm of it take 60 ps. A gap of 1 mm in the plane gives an S11 of -9.6 dB and an S21 of -2.8 dB at 5 GHz. With `solid` the same line has -25.7 dB and -0.1 dB.

Found on the way:

- **A port on a pad with a via stood in the hole of the plane,** and a good line looked open: S21 was -36 dB. The port now moves along the track to the first place with a whole plane, at most 3 mm, and the answer says how far.
- **The same question gave 57 ps and 60 ps.** openEMS looks at the energy by the clock, so a busy computer stopped earlier, while the signals still changed the result. It now stops at -50 dB instead of -40 dB, and three runs at the same time agree.
- **A gap makes a run longer.** It rings, and then a run takes up to six times as long as the estimate.
- **A lower frequency takes longer, not shorter,** because its pulse does.
- **A cut does not see a narrow gap in the plane,** because it falls between two cuts. `b.impedance` says so, and the ready script `plane-gaps` finds such gaps.

## Tests

- **Without the programs,** so in CI: the text for the connections, messages as text, each rule of `ok`, cuts, bricks, and grids of small boards, the inputs as text, and the adapters with programs that play the real ones.
- **With GHDL,** `make test-ghdl`: a generated schematic with two buffers on one line. As it is it passes, and with a wrong enable it fails and names the net.
- **With Elmer and openEMS,** `make test-fields`: generated boards with known answers, and the examples of the skill and the guide on `tests/fixtures/fields`.
- **Switches:** the MCP list with each program installed, missing, and turned off.

## Open

- **Does a pin type in a symbol stop a model?** A symbol that calls a bidirectional pin an input gives a port that the model cannot drive. GHDL then refuses the model and names the port. If this happens often, all ports become `inout`.
- **Planting mistakes automatically.** At 0.2 s for a run, pcbcraft could swap nets on a part itself and list the swaps that the test did not notice. This would show how good a test is. It waits until `ghdl_run` was used on a real board.
- **A test type** like `Simulation`, for a check that should stay with the project. It waits for the same.

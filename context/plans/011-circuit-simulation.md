# Simulating a piece of a circuit

Status: all phases are done since 2026-12-28. See [Phases](#phases).

pcbcraft checks a circuit with closed formulas: `Divider`, `TimeConstant`, `VoltageRating`, `ResistorPower`. They say nothing about what happens in between: how high the input goes when a cable is plugged in, whether an input filter rings, how large the current is while a capacitor charges. The knowledge files end with "Not measured: overshoot, filter damping". ngspice answers such questions in some 10 to 60 ms.

## What was tried

| Tried | Found |
|---|---|
| `kicad-cli sch export netlist --format spice` on whole boards, then ngspice | Does not run. Chips, diodes, transistors, and connectors come out without a model, as `U101 __U101`, and that is a syntax error. The value of a part is copied as it is, so `2.2n Y2 DNP` gets into the netlist |
| A cable of 0.8 µH and 50 mΩ that puts 20 V on 8 µF of ceramics | 35 V. With 47 µF and 0.35 Ω beside them 23 V |
| The exit code of ngspice | 0 also when a `.meas` failed, and 0 for a net without a path to ground, with a voltage that looks right |
| `.control` with `shell` in a netlist | Runs any command, also from an included file, and also with `-n` |

So a whole board is out of reach, and a piece of 5 to 15 parts is not. Somebody who knows the circuit picks the piece and says what the rest of the world does to it: the source, the cable, the load.

## Decisions

- **Scripts first.** The work is iterative: change a value, look again. A finished check becomes a test of the type `Simulation`. Since [phase 5](#a-netlist-written-by-hand) there is one tool beside them, for what a script cannot describe.
- **pcbcraft writes the netlist itself.** The nets and values come from the open schematic. Nothing that a person or a file wrote gets into the netlist: nets are `n1`, `n2`, parts `r1`, `c2`, and values are numbers. So there is nothing to smuggle a command in with.
- **No text of a netlist from outside, and no models of manufacturers, in a `Circuit`.** Many are encrypted or must not be passed on, and any of them may contain commands.
- **pcbcraft measures, not ngspice.** ngspice returns the curves, and pcbcraft finds the peak, the crossing, and the energy. `.meas` hides its failures.
- **An answer never comes without what it leaves out.** Each run notes once what the circuit does not know: capacitors without ESR or with the value as written, inductors without winding resistance, other parts on the same nets. This is the main danger of simulation: a number with four digits from a guess.
- **ngspice is optional.** pcbcraft calls the program, `NGSPICE` overrides which. Without it only these functions fail, and say what to install.

## Names in scripts

| Call | Does |
|---|---|
| `s.circuit(["C1", "L1"])`, `s.circuit(refs, #{ ground })` | A circuit from resistors, capacitors, and inductors of the schematic, with their nets and values |
| `circuit()`, `circuit(#{ ground })` | An empty one |
| `c.resistor(name, [a, b], value)`, `c.capacitor(...)`, `c.inductor(...)`, `c.diode(...)` | A part that is not in the schematic, or that is a model of one: a cable, a clamp, an ESR |
| `c.voltage(...)`, `c.current(...)`, `c.load(...)` | A source: constant, a step, points, or pulses. A load that takes constant power, as a converter does |
| `c.set(name, #{ ... })`, `c.remove(name)` | Changes what a part is: `c.set("C1", #{ value: "4uF", esr: "5mΩ" })` |
| `c.parts`, `c.nets`, `c.gaps()`, `c.netlist()` | What is in it, what it leaves out, and what ngspice gets |
| `c.transient(#{ time, step })` | A [`Transient`](#answers): voltages and currents over time |
| `c.impedance(net, #{ from, to })`, `c.gain(source, net, #{ from, to })` | Over frequency, as data |

A circuit is a value, like a draft: `let other = c;` is a variant. A sweep or a random spread of tolerances is a loop.

### Answers

`t.signal("VIN")` is a map with the largest and the smallest value, when they occur, mean, RMS, first, and last, also for a part of the time. `t.at`, `t.crossings`, `t.energy`, and `t.points` are for the rest. A signal is a net, two nets for the voltage between them, or `I(L1)`, the current into the first end of a part.

## Where the code goes

| Part | Where |
|---|---|
| The circuit, what it leaves out, whether it can be calculated, its netlist | `domain/src/circuit/` |
| The format of ngspice's result file, and what is measured in it | `domain/src/circuit/` |
| The arguments of each part, taking parts from a schematic, running an analysis | `application/src/circuit/` |
| The port `CircuitSimulator` | `application/src/ports/` |
| Starting ngspice, its time limit, its messages | `crates/spice`, a new adapter |
| A chart as data, and drawing it | `domain/src/chart.rs`, `render/src/chart.rs` |
| `Circuit`, `Transient`, and `chart` | `cli/src/script/circuit.rs` |

## When a result counts

All of these, or the run is an error:

- Before the run: something is on the ground net, every net has a path for direct current to it, and no loop is without resistance.
- ngspice ends with 0 and does not complain about a singular matrix or a failed operating point.
- The file has all the points that its header names, no value that is not a number, and reaches the end of the time asked for.

A message of ngspice about `n3` is shown with the name of the net.

## Phases

| Phase | Result | State |
|---|---|---|
| 1. Over time | `circuit`, parts, sources, `transient`, what is left out | Done |
| 2. Over frequency | `impedance`, `gain`, `load` | Done |
| 3. Ready scripts | Hot plug, input filter, inrush, in the skill, and the knowledge files lead to them | Done |
| 4a. Pictures | `t.chart(signals)`, `chart(lines)`, and `picture=1` in the ready scripts | Done |
| 4b. MOSFETs | `c.mosfet`: a switch that turns on slowly, a transistor against reverse polarity. The square law from the threshold and R<sub>DS(on)</sub>, a body diode, and two constant capacitances | Done |
| 4c. A test type | `Simulation`, which fails when a voltage or a current leaves its limits | Done |
| 5. A netlist written by hand | `spice_run`, the check in front of it, and the skill `pcbcraft-spice` | Done |

Phase 4 was to wait until the ready scripts have helped with a real board. The user decided on 2026-12-28 to go on, so each part can be dropped without the others.

## A netlist written by hand

The user asked for an emergency exit on 2026-12-28: a raw mode for what a `Circuit` cannot describe, with a check that blocks the call when a shell is used in it.

What starts a program in ngspice 47 with `-n -b`, each of them tried:

- `shell` in a `.control` block, in any case, and also after `.end`
- a first line `*ng_script`, which turns the file into commands
- a comment that begins with `*#`, as in `*#shell ls`
- an included file or library with any of these
- the code model `d_process`

- **A list of what is allowed, not of what is forbidden.** Nobody knows all the ways, and a new version can bring another one.
- **ngspice gets a text that pcbcraft wrote from the lines that passed.** So comments do not reach it.
- **Nothing is mended.** A line that is refused stops the call and is named, with what to do instead. Only lines that print a report are left out, and the answer lists them.
- **The skill and the description of the tool put it last.** It knows nothing of the schematic and cannot say what it leaves out.
- **The check is the only wall.** A sandbox around ngspice would be a second one. It differs on each system and is not there.

## Tests

- **Without ngspice,** so in CI: values, netlists as text, the result file from bytes, measurements on curves that are known, circuits that cannot be calculated, and the adapter with a program that plays ngspice.
- **Netlists that start a program,** with ngspice: each is given to ngspice as it is, which shows that it works, and then to `spice run`, which must not start it.
- **With ngspice,** `make test-spice`: circuits with a known solution. The charge of an RC, the overshoot of an RLC, the peak impedance of a filter, the energy that a resistor takes while a capacitor charges, the hold time of a capacitor under constant power.

## Found on the way

- **The value on the schematic is not the worst case.** At the hot plug above, 22 uF as written gives 28 V and the 8 uF that are left under voltage give 32 V. So the ready scripts count ceramic capacitors with half of their value unless they are told better, and say so in `assumed`.
- **`parse_value` knows times and frequencies now,** because a script needs `5ms` as a number to choose how long to simulate.
- **The test type covers time, not frequency.** The margin of an input filter stays with its ready script until somebody needs it as a test.
- **A MOSFET is good for slow switching only.** Its real capacitances are several times larger at a low voltage, and the current between off and on comes from R<sub>DS(on)</sub> alone. The gaps of a run say so.
- A script that is cancelled ends after the run of ngspice that is going on, at most a minute later.

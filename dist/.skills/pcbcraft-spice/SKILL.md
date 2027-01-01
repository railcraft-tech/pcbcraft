---
name: pcbcraft-spice
description: >
  Simulate a piece of a circuit with ngspice through pcbcraft, and judge the
  result: hot plug, inrush, ringing and overshoot, filter damping, a load step
  and the impedance of a supply, a slow MOSFET switch, a transistor or op-amp
  stage, phase margin, a bias point, a frequency response, a series resistor
  for a fast line. Says when a simulation is worth it, which values to add,
  how to read the curves, and which way to take: a ready script or
  schematic().circuit() inside script_run first, and the raw netlist tool
  spice_run last. Use whenever the user mentions SPICE, ngspice, a netlist, a
  .model or .subckt, a Bode plot, or asks to simulate, or asks how high a
  voltage or a current goes, and before every call of spice_run.
---

# Simulating with ngspice

**Work inside a script first. `spice_run` is the emergency exit.** Take the first row that can answer the question:

| | Way | Takes values from the schematic | Says what it leaves out |
|---|---|---|---|
| 1 | A formula, or a test such as `Divider`, `TimeConstant`, or `ResistorPower` | yes | yes |
| 2 | A ready script of the [pcbcraft](../pcbcraft/SKILL.md) skill: `hot-plug`, `inrush`, `filter-damping`, `emi-filter`, `pdn`, `port-events` | yes | yes |
| 3 | `schematic().circuit([...])` or `circuit()` in `script_run` | yes | yes |
| 4 | `spice_run` with a netlist that you write | **no** | **no** |

All but the first need the program ngspice. [recipes.md](recipes.md) has nine circuits to start from, each with its result and how to read it.

## Is it worth a simulation?

| Question | Take |
|---|---|
| Divider, RC time, power of a resistor, corner of a filter | A formula or a test. A simulation gives the same number with more ways to be wrong |
| Peak when a supply is plugged in, inrush, I²t of a fuse, heat pulse in a switch | Simulate: several parts store energy and act on each other |
| Does it ring, does it oscillate, how much damping | Simulate |
| Impedance of a supply seen from the chip, load step | Simulate, with the inductance of tracks and capacitors |
| ESD, surge, burst, or a dip at a connector | Simulate with `port-events` or `c.disturb`, with the clamp from its datasheet and its way to ground from the board |
| Series resistor for a fast line, several receivers | Simulate, with impedance and delay from the board |
| Bias point, gain, and edges of a transistor or op-amp stage | Simulate, with a model of the real part |
| Impedance of a track, a gap in the plane, drop in the copper, temperature | A field: [pcbcraft-fields](../pcbcraft-fields/SKILL.md). Take its answer here as R, L, C, or a line |
| Address decoding, direction of a bus, enables | Logic: [pcbcraft-ghdl](../pcbcraft-ghdl/SKILL.md) |
| A whole board, a converter chip without a model, emissions in dBµV | Not with this. Cut out the 5 to 15 parts that decide, or measure |

A simulation answers **one sentence**, such as "does the input stay below 36 V when 24 V are plugged in with 2 m of cable?". Write the sentence and the limit down first. Without a limit no curve is good or bad.

## In a script

`schematic().circuit(["C2", "L1"])` takes resistors, capacitors, inductors, and ferrite beads with their nets and values. You add the rest: `c.voltage`, `c.current`, `c.load`, `c.resistor`, `c.capacitor`, `c.inductor`, `c.bead`, `c.diode`, `c.mosfet`. Then ask `c.transient`, `c.impedance`, or `c.gain`. `script_api` with `object: "Circuit"` has every part and argument.

Stay with it when you only miss something small:

- A sweep, a tolerance, or a worst case is a loop with `c.set(...)`. A peak, a crossing, or an energy is `t.signal`, `t.crossings`, or `t.energy`.
- An ESR, a cable, a clamp, or a converter is a resistor, an inductor, a diode, or a load.
- A limit that has to hold after later changes is a test of the type `Simulation`, `FrequencyResponse` for an impedance or a filter, or `PortImmunity` for a pulse at a connector. A netlist cannot become one.

## What the schematic does not say

A circuit made of the drawn parts alone rings forever or not at all. What decides is mostly not drawn. **Start values**, until you know better:

| Thing | Add |
|---|---|
| Ceramic capacitor | **30 to 80 % of its value is left under voltage.** Look into the datasheet; without it calculate with 50 %, and at more than half of its rated voltage with 30 %: `keeps: 0.5`. **Where the voltage moves far (hot plug, surge), give points:** `keeps: #{ "0V": 1, "12V": 0.5, "25V": 0.2 }`. With the share at the working voltage the peak is too low. ESR 2 to 10 mΩ, ESL 1 nH with its connections; when there is a board, `b.inductance("U1.6", "GND")` says it for these tracks and vias |
| Polymer, aluminium | ESR 10 to 50 mΩ, 0.1 to 1 Ω. Cold, an aluminium one has several times more |
| Cable, both wires | 0.7 µH and 50 to 100 mΩ for each metre |
| Track above a plane | L = Z0 · delay, C = delay / Z0: 50 Ω and 6 ps/mm are 0.3 nH and 0.12 pF for each mm. `b.impedance` gives both numbers |
| Without a plane; a via | 0.8 to 1 nH/mm; 1 nH through 1.6 mm. `b.inductance` calculates it |
| Pins of a package | QFN 0.5 to 1 nH, SOIC 3 to 5 nH, TO-220 7 to 10 nH |
| Input of a chip, probe | 3 to 10 pF each |
| Output of a chip | R = V<sub>OL</sub> / I<sub>OL</sub> of the datasheet: 10 to 20 Ω strong, 50 Ω weak |
| Inductor | Its winding resistance, and the inductance that is left at the peak current |
| Ferrite bead | `c.bead` with its ohms at 100 MHz, or an inductor, a resistor, and a capacitor side by side, from its impedance curve. At a fifth of its rated current 15 to 30 % of the inductance are left, and a tenth at half of it: give it that share of its ohms. In a discharge or a surge nearly nothing is left: look at `c.without(["FB1"])` too |
| Regulator | A voltage behind 10 mΩ and 0.1 to 1 µH, until its datasheet says more |
| Converter as a load | `c.load`: it takes *more* current when the voltage falls, so it makes a filter ring |

Leave out what cannot matter at the speed of the question. 1 nH does nothing in a start of 5 ms.

## Reading a curve over time

**Overshoot tells the damping**, and the damping tells how far you are from trouble:

| Overshoot of the step | 5 % | 10 % | 16 % | 25 % | 37 % | 53 % | 73 % |
|---|---|---|---|---|---|---|---|
| Damping ratio | 0.7 | 0.6 | 0.5 | 0.4 | 0.3 | 0.2 | 0.1 |
| Phase margin of a control loop, about | 65° | 60° | 50° | 43° | 33° | 23° | 11° |

- **Frequency f of the ringing** gives the part that nobody drew: L = 1 / ((2πf)² · C). Add a known capacitor and f changes: then you have both L and C.
- An LC circuit is calm when the resistance in series is about 2 · √(L/C). Below that it rings. A step into an undamped one goes to **twice** the step, and with a ceramic capacitor that loses by the voltage even higher.
- What cures it is resistance and not more capacitance: a bigger ceramic moves the ringing to a lower frequency. A capacitor of 4 times the value with an ESR of √(L/C) stops it.
- **A peak counts against the absolute maximum, not the nominal voltage.** Goal: below 80 % of the lowest rating.

**Logic levels.** Between the thresholds an input is neither 0 nor 1. Typical: 3.3 V logic 0.8 and 2.0 V; 5 V CMOS (HC) 1.5 and 3.5 V; 5 V TTL levels (HCT) 0.8 and 2.0 V. Three questions for each edge: does it cross the *far* threshold, does it stay there, and does it get through the middle fast enough? A clock that crosses back counts twice. Over- and undershoot of more than 0.3 to 0.5 V beyond the supply is outside of what most chips allow.

**Heat pulses.** `t.energy("Q1")` over the pulse. In the diagram of the safe operating area take the line for the length of the pulse, and compare voltage and current at the worst moment. A pulse of triangular power counts about as 70 % of its peak for 70 % of its time. The diagram is made at 25 °C: in a warm case take half of it.

## Reading an impedance

`c.impedance("+3V3")` shows how much a supply moves for each ampere, at each frequency.

- **Target impedance = allowed ripple / current step.** 3.3 V with 3 % at 0.5 A: 0.1 V / 0.5 A = 0.2 Ω. The curve should stay below it, from where the regulator gives up (some 10 to 100 kHz) to where the capacitance on the chip takes over (some 10 to 100 MHz).
- A slope down is a capacitor, a slope up is an inductance, flat is a resistance. The lowest point of one capacitor is its ESR.
- **A peak is an anti-resonance**: the inductance of the one side with the capacitance of the other. Its height is about (L/C) / R. A capacitor *with* ESR flattens it, more ceramics only move it.
- A load that repeats in the rhythm of a peak is the worst case, not a single step.
- A filter in front of a converter: its impedance has to stay well below V² / P of the converter at the lowest input voltage. `filter-damping` does this. The same peak lets noise of the converter through, and more of it than without a filter: `emi-filter` does that.
- A supply is good up to where its impedance stays below ripple / jump of the current. `pdn` calculates both the curve and the dip.

## Reading gain and phase

- −3 dB is 71 % of the voltage, −20 dB is 10 %, −40 dB is 1 %. A single RC falls by 20 dB for each decade, an LC or a second order by 40 dB. **When a curve stops falling, something goes around the filter**: the ESL of a capacitor, the output resistance of an op-amp, a missing 1 nH.
- **Stability is asked of the loop**, not of the output: open it, and look where its gain is 1. Phase margin of 60° is the goal, 45° the minimum. Closed, a peak of 3 dB in the gain says that it is less than 45°. How to open a loop is in [recipes.md](recipes.md#a-capacitor-at-the-output-of-an-op-amp).

## Reading an operating point

Look at `.op` before any curve. When the direct voltages are wrong, everything after it is wrong.

| Part | Should be | When it is not |
|---|---|---|
| NPN that amplifies | V<sub>BE</sub> 0.6 to 0.7 V, V<sub>CE</sub> above 1 V | V<sub>CE</sub> of 0.1 V: saturated. 0 A: pins swapped, or no path for the base current |
| NPN as a switch | V<sub>CE</sub> below 0.2 V at a collector current of 10 to 20 times the base current | More: too little base current |
| MOSFET as a switch | Voltage across it = current × R<sub>DS(on)</sub> *at your gate voltage* | The threshold is where it conducts 0.25 mA, not where it is on |
| Op-amp | Both inputs equal within a millivolt | It sits at a limit, or the feedback goes to the wrong input |
| PNP, P-MOSFET | All of it with a minus | A plus: collector and emitter, or drain and source, are exchanged |

## Corners

One run with nominal values says little. Vary what you do not know, and only what matters: **capacitance 30 to 100 %, ESR half and double, inductance ±30 %, supply at its highest, load at its highest and none, cable from the shortest to the longest.** Do not assume which end is worst:

```rhai
// needs: ngspice, schematic
let c = schematic().circuit(["C2", "C3"]);
c.voltage("supply", ["plug", "GND"], #{ step: [0, 5], at: "1us" });
c.resistor("wire", ["plug", "cable"], "50mΩ");
c.inductor("cable", ["cable", "+3V3"], "0.7uH");
let worst = #{ volts: 0.0 };
let curve = #{ "0V": 1, "5V": 0.5, "12V": 0.19, "24V": 0.08 };
for keeps in [1.0, 0.5, 0.3, curve] { for esr in ["2mΩ", "10mΩ"] { for metres in [0.5, 1.0, 2.0] {
    c.set("C2", #{ keeps: keeps, esr: esr });
    c.set("cable", #{ value: 0.7e-6 * metres });
    c.set("wire", #{ value: 0.05 * metres });
    let top = c.transient(#{ time: "200us" }).signal("+3V3").max;
    if top > worst.volts { worst = #{ volts: top, keeps: keeps, esr: esr, metres: metres }; }
} } }
worst                                   // 11.3 V, with the *shortest* cable and the curve
```

The short cable is the worst here because it has the least resistance. Without the curve the worst would be 9.2 V: none of the single shares comes near the peak.

## When `spice_run` is right

Only when a `Circuit` has no part or no question for it:

- bipolar transistors, JFETs, op-amps, comparators, controlled sources, lines (`T`), transformers (`K`)
- a `.model` or `.subckt` that the manufacturer publishes as plain text
- `.dc` curves, `.noise`, `.tf`, or an operating point alone
- commands of ngspice between `.control` and `.endc`

Say to the user that you left the usual way, and why.

```spice
* Emitter follower. Every line counts: a title is a comment.
VCC c 0 12
VIN b 0 DC 5 AC 1
Q1  c b e BC847
RE  e 0 1k
.model BC847 NPN(IS=1.8e-14 BF=290 VAF=80 RB=10 CJE=13p CJC=4p TF=400p)
.op
.ac dec 20 10 100Meg
```

- **The first line is part of the circuit.** Other programs take it as a title: put `*` in front of it.
- `M` and `m` are milli. A million is `Meg`: `R1 a 0 1M` is one milliohm.
- Node `0` is ground, and every node needs a path for direct current to it.
- `V1 a 0 PULSE(0 12 1u 100n 100n 1 2)` is a step to 12 V at 1 µs. `AC 1` is the input of `.ac`, so an output is the gain.
- `i(v1)` is the current into the first node of `V1`: below 0 for a source that feeds a circuit. For other parts add `.options savecurrents` and ask for `i(@r1[i])` or `i(@q1[ic])`. To measure one current put a source of 0 V in its way.
- `.tran 100n 1m` has a step for the output and an end. The calculation takes no step longer than that, or than a fiftieth of the time. Take a tenth of the fastest edge. Add `uic` to start from the values after `IC=`.
- Ask for the signals that you need with `signal`, and for a curve with `points: 200` or `format: "png"` with `output: "inline"`. A chart shows one analysis.

**Files.** `.include parts/bc847.lib` and `.lib` name a file beside the netlist file, or in the project folder when the netlist is a text. Look into a model before you trust it: the order of its pins, and what its comments say it covers. Models for other simulators often need a change: `VSWITCH(VON=3 VOFF=1)` is `SW(VT=2 VH=1)` here, the middle and half of the distance. An encrypted model cannot be used.

**Commands.** `.meas` and `.print` as lines do nothing here, and `messages` says so. Between `.control` and `.endc` they work, and what they print is under `printed`:

```spice
.options noinit
.tran 10n 10u
.control
run
meas tran rise TRIG v(out) VAL=0.33 RISE=1 TARG v(out) VAL=2.97 RISE=1
.endc
```

The analysis stays outside, with `run` inside: an analysis that is only inside leaves no curves in the answer. Do not write `quit`, or the curves are gone. `alter R1 = 22k` and another `run` make a variant, and the curves are those of the last one. `.options noinit` keeps the list of starting voltages out of `printed`. `max`, `maxAt`, `min`, `mean`, and `rms` are in the answer without any command.

For variants call `spice_run` in a loop of a script, where it is a function with the same answer. The netlists in [recipes.md](recipes.md) do it this way.

## When it finds no solution

In this order:

1. **`singular matrix: check node x`**: x has no path for direct current to ground (only capacitors, a gate without a resistor), or a source and a coil without resistance make a loop. Add 1 GΩ to ground, or 1 mΩ in series.
2. **`timestep too small`**: something jumps. Give sources edges of 1 ns and not 0, junctions a capacitance (`CJO=10p`), and switches a hysteresis (`VH`).
3. A value cannot be: `M` for a million, a coil of 1 H.
4. The circuit really oscillates or has no resting point. Start with `uic` and set the voltages of the capacitors.
5. Only then options: `.options method=gear`, `gmin=1e-10`, `reltol=0.01`. They hide a mistake as often as they cure one.

## Is the result wrong?

- **Estimate first**, with a formula, and compare. Twice as much needs a reason.
- **Read `messages` and `printed`.** ngspice can complain and still give numbers. Look whether `over.to` is the end that you asked for.
- **Half the step.** When the peak changes by more than some percent, the step was too long.
- **Energy**: what comes in is heat, or is stored: ½·C·V², ½·L·I². An RC charge burns as much in the resistor as it puts into the capacitor, whatever the resistor.
- Kilovolts, kiloamperes, or a ringing that never gets smaller: a loss, a breakdown, or a clamp is missing.
- Everything ideal and calm: the parasitic parts are missing.
- A netlist goes stale when somebody changes a part: **compare its values with the schematic**, `s.part("R1")` or `s.pins("Q1")` in a script.

**A simulation is best at comparing**: with and without the resistor, this capacitor or that one. The difference holds even when the absolute value is off by 20 %. Trust it less for the last few percent of anything.

## What to tell the user

1. The answer to the question, with the limit: "9.2 V at worst, the regulator stands 6 V: not good".
2. No more than two digits.
3. Which values are guesses, and which of them decides. "The cable is assumed with 0.7 µH/m."
4. What the circuit leaves out: the notes of a run, or for a netlist your own list.
5. What to measure on the first board: one place, one instrument setting, the number that you expect. A probe with a long ground lead shows a ringing of its own.

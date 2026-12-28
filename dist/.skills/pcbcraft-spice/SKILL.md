---
name: pcbcraft-spice
description: >
  Simulate a piece of a circuit with ngspice through pcbcraft: hot plug,
  inrush, ringing, filter damping, a load step, a slow MOSFET switch, a
  transistor or op-amp stage, a bias point, a frequency response. Says which
  way to take: a ready script or schematic().circuit() inside script_run
  first, and the raw netlist tool spice_run only for what these cannot do.
  Use whenever the user mentions SPICE, ngspice, a netlist, a .model or
  .subckt, a Bode plot, or asks to simulate, or asks how high a voltage or a
  current goes, and before every call of spice_run.
---

# Simulating with ngspice

**Work inside a script first. `spice_run` is the emergency exit.** Take the first row that can answer the question:

| | Way | Takes values from the schematic | Says what it leaves out |
|---|---|---|---|
| 1 | A formula, or a test such as `Divider`, `TimeConstant`, or `ResistorPower` | yes | yes |
| 2 | A ready script of the [pcbcraft](../pcbcraft/SKILL.md) skill: `hot-plug`, `filter-damping`, `inrush` | yes | yes |
| 3 | `schematic().circuit([...])` or `circuit()` in `script_run` | yes | yes |
| 4 | `spice_run` with a netlist that you write | **no** | **no** |

All but the first need the program ngspice.

## In a script

`schematic().circuit(["C2", "L1"])` takes resistors, capacitors, and inductors with their nets and values. You add the rest: `c.voltage`, `c.current`, `c.load`, `c.resistor`, `c.capacitor`, `c.inductor`, `c.diode`, `c.mosfet`. Then ask `c.transient`, `c.impedance`, or `c.gain`. The section "Simulating a piece of the circuit" of the [pcbcraft-scripting](../pcbcraft-scripting/SKILL.md) skill has an example and the rules, and `script_api` with `object: "Circuit"` has every part.

Stay with it when you only miss something small:

- A sweep, a tolerance, or a worst case is a loop with `c.set(...)`.
- A peak, a crossing, or an energy is `t.signal`, `t.crossings`, or `t.energy`, not `.meas`.
- An ESR, a cable, a clamp, or a converter at the output is a resistor, an inductor, a diode, or a load.
- A limit that has to hold after later changes is a test of the type `Simulation`. A netlist cannot become one.

## When `spice_run` is right

Only when a `Circuit` has no part or no question for it:

- bipolar transistors, JFETs, op-amps, comparators, controlled sources, transformers (`K`)
- a `.model` or `.subckt` that the manufacturer publishes as plain text
- `.dc` curves, `.noise`, `.tf`, or an operating point alone

Say to the user that you left the usual way, and why.

## Writing the netlist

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

- `M` and `m` are milli. A million is `Meg`: `R1 a 0 1M` is one milliohm.
- Node `0` is ground, and every node needs a path for direct current to it.
- `V1 a 0 PULSE(0 12 1u 100n 100n 1 2)` is a step to 12 V at 1 µs. `AC 1` is the input of `.ac`, so an output is the gain.
- `i(v1)` is the current into the first node of `V1`: below 0 for a source that feeds a circuit. For other parts add `.options savecurrents` and ask for `i(@r1[i])` or `i(@q1[ic])`. To measure one current put a source of 0 V in its way.
- `.tran 100n 1m` has a step for the output and an end. Add `uic` to start from the values after `IC=`.
- Ask for the signals that you need with `signal`, and for a curve with `points: 200` or `format: "png"` with `output: "inline"`. A chart shows one analysis.

An op-amp without a model from its manufacturer, here with 1 MHz of gain-bandwidth. It has no supply, no offset, and no slew rate:

```spice
.subckt opamp plus minus out
RIN plus minus 10Meg
G1  0 x plus minus 0.1
RP  x 0 1Meg
CP  x 0 15.9n
E1  y 0 x 0 1
RO  y out 100
.ends
XU1 in fb out opamp
```

For variants call it in a loop of a script. There it is a function and returns the same data:

```rhai
// needs: ngspice
let bias = #{};
for r in ["22k", "47k", "100k"] {
    let own = spice_run(#{ signal: ["v(c)"], netlist: `
        VCC vcc 0 5
        RC  vcc c 1k
        RB  vcc b ${r}
        Q1  c b 0 BC847
        .model BC847 NPN(IS=1.8e-14 BF=290 VAF=80)
        .op
    ` });
    bias[r] = own.analyses[0].signals["v(c)"].value;
}
bias
```

## What is refused

The netlist is checked before ngspice starts, because ngspice runs commands that it finds in one. When the check refuses it, nothing was run, and the message names each line.

| Refused | Instead |
|---|---|
| `.control`, `shell`, `.exec`, anything after `.end` | Ask with `.op`, `.dc`, `.ac`, `.tran`, `.noise`, `.tf` |
| `.include`, `.lib`, `file=` | Paste the `.model` or `.subckt` that you need |
| `A` elements and their models | `B`, `E`, `G`, or `S` elements |
| `.step` | A loop in a script |
| Options that do not steer the calculation, `"`, `` ` ``, `\` | Leave them out. Expressions go into `{ }` or `' '` |

**Do not look for a way around the check,** also not by starting ngspice in a shell. When a model needs something that is refused, or is encrypted, say so and simulate a simpler model.

`.print`, `.plot`, and `.meas` are left out and listed under `leftOut`: read the numbers from the answer.

## Before you believe the answer

`spice_run` knows nothing of the board, so what a script would tell the user is now up to you:

1. **Compare each value with the schematic**: `s.part("R1")` or `s.pins("Q1")` in a script. A netlist goes stale when somebody changes a part.
2. **Estimate the result first** with a formula, and look at the operating point. A transistor that you expected to conduct and does not is a swapped pin.
3. **Read `messages`.** ngspice can complain and still give numbers. Look whether `over.to` is the end that you asked for.
4. **Try the worst values**: half of a ceramic capacitor, the smallest and the largest gain, a hot and a cold `.temp`.
5. **Tell the user** which values and models are guesses, what the netlist leaves out, and no more than two digits.

When ngspice finds no solution: a node without a path to ground, a loop of sources and inductors without resistance, edges of 0 s, or a missing small series resistance is the usual reason. Options such as `gmin` or `reltol` come last.

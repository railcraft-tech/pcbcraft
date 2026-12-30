---
name: pcbcraft-fields
description: >
  Calculate what happens in the copper of a KiCad board, with Elmer and
  openEMS through pcbcraft: the impedance of a routed line or pair, voltage
  drop and current density of a power net, how warm tracks and parts get, and
  how much of a fast signal arrives (S-parameters, return loss, insertion
  loss, a gap in the plane, vias, stubs), and without a program the inductance
  of a decoupling capacitor, a via, a clamp, or a snubber. Says when a calculation is worth it,
  how to compare variants before the board changes, and how to judge the
  numbers. Use when the user asks whether a line has 50 or 90 ohms, whether a
  track or via carries a current, how hot something gets, whether more vias
  help, what a slot or a layer change costs, or mentions signal integrity,
  power integrity, nanohenries, S11, S21, IR drop, thermal simulation, a field solver,
  Elmer, or openEMS, and before every call of elmer_run or openems_run.
---

# Fields in the copper

Five methods of a `Board` in `script_run` take the copper, the layers, and the nets from the board file. Four of them ask a field solver, and `b.inductance` calculates by itself. **Take them first.** `elmer_run` and `openems_run` take an input that you write by hand. They know nothing of the board and are the last resort.

| Question | Before that | Ask | Program | Read |
|---|---|---|---|---|
| Which width do I need, before anything is routed? | The tables in [stackup-impedance](../pcbcraft/knowledge/stackup-impedance.md) | `impedance_calculate`, a tool of its own | Elmer, or JLCPCB's server | [signals.md](signals.md#a-width-for-your-stackup) |
| Has this line 50 Ω, this pair 90 Ω, as it is routed? | `impedance_calculate` | `b.impedance` | Elmer | [signals.md](signals.md) |
| What arrives of a fast signal, and what does a gap, a via, or a stub cost? | The scripts `plane-gaps` and `rf-line` of the [pcbcraft](../pcbcraft/SKILL.md) skill | `b.fields` | openEMS | [signals.md](signals.md) |
| Is this decoupling capacitor any good, is one via enough, what does the clamp or the snubber have in series? | 1 nH for each millimetre without a plane, 0.3 with one | `b.inductance` | None | [power.md](power.md#binductance) |
| How much voltage is lost on the way, where is the neck, do the vias share? | 0.5 mΩ for each square of 35 µm copper | `b.current` | Elmer | [power.md](power.md) |
| How warm does the board get under this part? Do more vias help? | The table of packages in [thermal-current](../pcbcraft/knowledge/thermal-current.md) | `b.heat` | Elmer | [power.md](power.md) |
| Heat over time, a heatsink, a capacitance or a coil of any shape | An estimate | `elmer_run` | Elmer | [elmer.md](elmer.md) |
| Crosstalk, a third port, a shield, an antenna | `EMCValidator`, the data of the antenna's manufacturer | `openems_run` | openEMS | [openems.md](openems.md) |

These are not questions for a field: peaks, ringing, and filters are for ngspice, see [pcbcraft-spice](../pcbcraft-spice/SKILL.md). Whether chips understand each other is for GHDL, see [pcbcraft-ghdl](../pcbcraft-ghdl/SKILL.md).

## When it is worth it

A calculation takes seconds to minutes, and its answer has to change something. **Ask when a table or a formula is close to the limit, does not fit the shape, or when two variants compete.**

| Worth it | Not worth it |
|---|---|
| A line whose length counts for its edge: more than about 50 mm for each nanosecond of rise time, or a radio | I2C, UART, slow SPI, USB 12 Mbps over a few centimetres |
| A stackup that is not in the tables, ground close beside the line, an inner layer | Table width on the table's stackup |
| A fast track that has to cross a gap or change its plane | A gap that you can simply close: close it |
| Above about 1 A through areas with necks, thermal spokes, and vias, or a rail below 1.5 V | 100 mA through 0.3 mm |
| Above about 0.5 W in a part, or 60 °C around it | A part with some milliwatts |
| Several sinks on one net | One track of constant width: count its squares |

## Before you ask

1. **The board is saved and its zones are filled.** A plane without copper in the file does not exist for the solver. The answer or the error names such zones.
2. **The physical stackup is in the board.** `stackup_apply` writes that of JLCPCB, and KiCad's board setup takes any other. Otherwise `leftOut` lists the thicknesses that were assumed, and an impedance with them means nothing.
3. **Take names from the board**: `b.nets`, `b.pads("+5V")`. A place is a part (`"J1"`: all its pads on the net) or one pad (`"U2.3"`).
4. **Know the load.** Current, power, rise time, and the temperature around the board do not stand in the board file. Take them from the schematic, the datasheet, or the user, and say which ones you guessed.

## Work like this

1. **Estimate first**, on one line. Example: 9 mm of 0.5 mm track are 18 squares, 9 mΩ. A result that is three times off means a wrong pad, a wrong unit, or a wrong picture of the way the current takes.
2. **Ask the cheap question first.** `b.current` with `estimate: true` answers at once and needs no program. So does `b.inductance`, in 0.1 to 0.5 s for each pad. `b.impedance` and `b.current` with `heat: false` take a second or two on a small board. `b.fields` with `run: false` says how long it would take, and `along: [0, 5]` takes only the first 5 mm of a long line. A script has 300 s unless `timeout` says otherwise.
3. **Compare variants in a draft**, not on the board. `d.as_board()` is a board with the proposed copper, and all five methods take it:

```rhai
// needs: elmer
let b = board();
let ask = #{ from: "J1", to: #{ "U2": 1.5 } };         // 1.5 A from the connector to the regulator
let now = b.current("+5V", ask);

let d = b.draft();
d.via(#{ net: "+5V", at: [11.2, 5], diameter: 0.6, drill: 0.3 });
d.via(#{ net: "+5V", at: [20.2, 4.5], diameter: 0.6, drill: 0.3 });
d.track(#{ net: "+5V", layer: "F.Cu", width: 1.2, points: [[3, 5], [12, 5]] });
d.track(#{ net: "+5V", layer: "B.Cu", width: 1.2, points: [[11.2, 5], [19.4, 5]] });
if !d.summary().ok { throw d.summary().violations; }
let then = d.as_board().current("+5V", ask);

let short = |r| #{ milliohms: r.milliohms, riseK: r.riseK, viaAmps: r.vias.mostAmps };
#{ now: short.call(now), then: short.call(then), leftOut: then.leftOut }
```

   The answer: 17 mΩ become 8.6 mΩ, and the busiest via carries 0.78 A in place of 1.5 A.

4. **Judge the difference, then the number.** What the model leaves out is the same in both variants, so the difference is worth more than either value.
5. **Pass on `leftOut`**, and give two digits.

## What the numbers are worth

These programs are good at physics and know nothing of your parts. Compared with solutions that are known:

| Answer | Error of the calculation | What is uncertain on top of it |
|---|---|---|
| `b.impedance` | 1 to 2 % | ±10 % of a board from the factory: width, thickness, εr |
| `b.inductance` | 10 %, compared with openEMS. Through pours 20 %, compared with finer squares | The capacitor's own part, the pins inside of the chip, gaps in the plane |
| `b.current`: drop | 1 to 2 %. Also behind a large pour, where `leftOut` says how wide the cells of the grid are | Copper thickness: ordered 35 µm may be 28 to 40 |
| `b.current` with `estimate: true` | Some per cent for tracks and vias. Through pours 0.6 to 1.5 times the field, because necks and thermal spokes are too small for it | The same |
| `b.current`: warming | Some per cent | Air, case, neighbours: easily 30 % |
| `b.heat` | Some per cent | The power, and the same |
| `b.fields`: S21, `delayPs`, `lineOhms` | 0.1 dB, 3 %, 4 %. More for wide lines and thick boards, where the ends count | The parts at the ends |
| `b.fields`: S11 | Meaningless below about −25 dB: the ends of the model reflect as much | The parts at the ends |

- **A field model holds copper and insulation, and no parts.** The input of a chip, a filter, or a capacitor belongs into ngspice. Take ohms, picoseconds, milliohms, nanohenries from here to there.
- **Compare only models with the same ends.** From pad to pad is another question than from the middle of the track.
- **A finer grid is the test for a result that you doubt.** Give a script more time and `b.fields` takes a finer grid by itself; in a raw input halve the elements. When the answer moves by more than what you need, it is not an answer yet.
- **Nobody can calculate from this whether a board passes an EMC test.** Cables, case, and firmware decide with it. What a calculation can say is that variant A lets less power escape than B.

## Usual mistakes

- Asking about the forward path only. A drop of 25 mV in `+5V` has a second part in `GND`: ask for that net too, from the load back to the source.
- An impedance that is right along the whole line, and a gap in the plane that no cut has met. `b.impedance` looks at cross-sections, `plane-gaps` finds gaps, and `b.fields` says what they cost.
- Taking S11 alone. A layer change can have a good S11 and still lose a third of the power between the planes: see the balance in [signals.md](signals.md).
- Adding vias under a part on a board that is too small for its watts. Look at the mean temperature of the board first: see [power.md](power.md).
- A long frequency range for a slow signal. What counts comes from the rise time.
- "Simulated, so it works." Say what was simulated, with which assumptions, and what has to be measured on the first board.

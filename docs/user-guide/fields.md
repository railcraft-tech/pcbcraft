# Fields on the board

What happens in the copper itself: the impedance of a line, the inductance of a capacitor with its vias, the voltage drop of a supply, the heat under a part, and what a gap in a plane does to a fast signal. pcbcraft takes the copper, the layers, and the nets from the board file. It lets [Elmer](https://www.elmerfem.org) or [openEMS](https://www.openems.de) calculate, except for the inductance, which it calculates itself.

| Question | In a [script](scripting.md) | Program | Takes about |
|---|---|---|---|
| How wide are 50 Ω or 90 Ω, before anything is routed? | [`impedance_calculate`](stackups.md#impedance) | Elmer, or JLCPCB's server | Seconds |
| Has this line 50 Ω, this pair 90 Ω? | [`b.impedance`](scripting-api/Board.md#impedancenet-args) | Elmer | Seconds |
| How good is this capacitor, this via, this clamp for a fast current? | [`b.inductance`](scripting-api/Board.md#inductancefrom-net-args) | None | 0.1 to 0.5 s for each pad |
| How much voltage is lost, and how warm does the copper get? | [`b.current`](scripting-api/Board.md#currentnet-args) | Elmer | Seconds to half a minute |
| How warm does the board get under a part? | [`b.heat`](scripting-api/Board.md#heatparts-args) | Elmer | 10 to 20 s |
| How much of a fast signal arrives? | [`b.fields`](scripting-api/Board.md#fieldsnet-args) | openEMS | Half a minute to some minutes |

```rhai
// needs: elmer
let b = board();
let drop = b.current("+5V", #{ from: "J1", to: #{ "U2": 1.5 } });
#{ millivolts: drop.drops[0].millivolts, warmer: drop.riseK, leftOut: drop.leftOut }
```

The test [`EMCValidator.pair-impedance`](tests/EMCValidator.md) asks `b.impedance` for the USB, HDMI, and Ethernet pairs of a board, and for each pair that it names, so a later change does not spoil them in silence.

Fill the zones, set the physical stackup, and save the board first. [`pcbcraft stackup apply`](stackups.md#stackup-apply) writes the stackup of a factory into the board. A proposal is calculated in the same way, before anything changes in KiCad: `d.as_board()` of a [`Draft`](scripting-api/Draft.md).

## What the numbers are worth

`leftOut` in each answer lists what was assumed and what is missing. On boards whose answer is known, impedance and voltage drop are right within 1 to 2 %, and heat within some per cent. The board from the factory, the air around it, and the power that you put in are less certain than that. So compare two variants rather than trust one number.

- No answer has parts in it. For the driver, the receiver, or a filter see [`Circuit`](scripting-api/Circuit.md).
- `b.heat` and `b.current` give the end state, after some minutes.
- `b.current` with `estimate: true` takes resistors in place of the field. It needs no program, answers at once, and is right within some per cent for tracks and vias. Through pours it is only a rough number. When Elmer fails, you get this estimate too, marked with `estimate: true`.
- `b.inductance` takes straight pieces of copper over a plane as a mirror, with the formulas for partial inductance, and joins parallel ways as a network. Compared with openEMS and with formulas it is right within about 10 %, and through pours within 20 %.
  - It holds for a fast current, above some 10 MHz, which stays at the surface of the copper. It is spread evenly over the width of a track, which gives some per cent too much.
  - Planes are whole. What lies over a gap in the plane has more, and `leftOut` says so when it is a tenth of the way or more.
  - A capacitor is a piece of metal over the board, as high as a small ceramic. Its own data sheet value, which is often measured in another way, is not added to it.
  - The pins inside of a chip are not in it: 0.5 to 1 nH for a QFN, 3 to 5 nH for a SOIC.
- `b.fields` with `along: [0, 5]` takes only the first 5 mm of a long line, which can take seconds where the whole line takes half an hour.
- None of them says whether a board passes an EMC test.

## The programs

The variables `ELMERSOLVER` and `OPENEMS` name the programs when they are not on the path. ElmerGrid is taken from beside ElmerSolver. A run stops when the time of the script is over. `pcbcraft mcp --no-elmer --no-openems` starts a server that does not use them. Without Elmer the provider `elmer` of `impedance_calculate` is an error, and `jlcpcb` still works. The test `EMCValidator.pair-impedance` then warns that it calculated nothing, and does not fail.

## Inputs of your own

`pcbcraft elmer run FILE.sif` and `pcbcraft openems run FILE.xml` give an input that you wrote to the program. The MCP tools are `elmer_run` and `openems_run`. **They are the last resort**: pcbcraft knows nothing about what is in the input. Use them for heat over time, a heatsink, crosstalk, or an antenna. Nothing is checked, and an input can make these programs run other ones, so **read an input from somebody else before you run it.**

A file runs in its own folder and leaves its results there. A text (`-e`, or `sif` and `xml` over MCP) runs in a folder that is removed afterwards.

| Flag | MCP | Program | Meaning |
|---|---|---|---|
| `-e` | `sif`, `xml` | both | The input as text, in place of a file |
| `--grid` | `grid` | Elmer | The text of a `.grd` file. ElmerGrid makes a mesh of it in the folder `mesh` |
| `--hertz` | `hertz` | openEMS | A frequency at which to calculate each probe, repeatable |
| `--option` | `option` | openEMS | An option for the program, repeatable, such as `--numThreads=6` |
| `--output` | `output` | both | A folder that keeps the results of a text |
| `--seconds` | `seconds` | both | When to stop, 120 by default |

| Key of the answer | Meaning |
|---|---|
| `files` | What the program wrote, with sizes |
| `messages` | Its warnings and errors |
| `scalars` | Elmer: the last row of each file of `SaveScalars`, by name |
| `cells`, `stepSeconds`, `ended` | openEMS: the grid, the step in time, and why it stopped |
| `probes` | openEMS: `samples`, `toSeconds`, and `peak` of each probe, with `hertz` also `spectrum` |

A wrong argument ends with exit code 2, and a program that does not come to its end with 1. The skill `pcbcraft-fields` has an example of each input, and says how to judge the answers.

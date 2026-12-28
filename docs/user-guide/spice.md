# Netlists for ngspice

`pcbcraft spice run FILE` calculates a netlist that you wrote by hand with [ngspice](https://ngspice.sourceforge.io). `-` reads standard input, and `-e` takes the netlist itself. The MCP tool is `spice_run`, with `file` or `netlist`.

**It is the last resort.** A [`Circuit`](scripting-api/Circuit.md) in a [script](scripting.md) takes parts and values from the schematic and says what it leaves out, and the [test type](tests.md#types) `Simulation` holds it against limits. A netlist does none of this. Use it for what a `Circuit` has no part or question for: bipolar transistors, op-amps, a `.model` or `.subckt` of a manufacturer, `.dc`, `.op`, `.noise`, `.tf`.

```text
* follower.cir: every line counts, a title is a comment
VCC c 0 12
VIN b 0 5
Q1 c b e BC
RE e 0 1k
.model BC NPN(IS=1e-14 BF=200)
.op
```

`pcbcraft spice run follower.cir --signal "v(e)"` prints:

```json
{
  "analyses": [
    {
      "analysis": "Operating Point",
      "signals": {
        "v(e)": {
          "unit": "V",
          "value": 4.30724
        }
      }
    }
  ]
}
```

It needs the program ngspice (`apt install ngspice`, `brew install ngspice`, `pacman -S ngspice`). The variable `NGSPICE` names another one than the one that is installed. A run is stopped after a minute or 256 MiB.

| Flag | MCP | Meaning |
|---|---|---|
| `--signal` | `signal` | A signal to return, repeatable: `v(out)`, `i(v1)`. Without it all but those inside subcircuits, which `internalSignals` counts. Currents of other parts need `.options savecurrents` and are called `i(@r1[i])` |
| `--points` | `points` | Adds about so many points of each curve, with every peak |
| `--format` | `format` | `json`, or `png` for a chart of the one analysis in the netlist, with at most 8 lines |
| `--output` | `output` | The file. JSON goes to stdout without it, a picture to `spice.png`. `inline` returns the picture over MCP |

## The answer

`analyses` has one entry for each analysis that gave a result.

| Key | Meaning |
|---|---|
| `over` | What the curves run over: `name`, `unit`, `from`, `to`, and the number of `steps`. Not there for a single point such as `.op` |
| `signals` | By name: `max`, `maxAt`, `min`, `minAt`, `first`, `last`, over time also `mean` and `rms`. A single point has `value` |
| `points` | In a signal: `[time, value]`. Over frequency `[hertz, size, degrees]` |
| `messages` | What ngspice complained about. It can complain and go on, so read them |
| `leftOut` | Lines that ask for a printed report: `.print`, `.plot`, `.meas`, `.four`, `.probe`. The numbers are in the answer |

In a script `spice_run` returns the same data, so a sweep is a loop:

```rhai
// needs: ngspice
let gain = #{};
for r in ["1k", "10k"] {
    let own = spice_run(#{ signal: ["v(out)"], netlist: `
        V1 in 0 AC 1
        R1 in out ${r}
        C1 out 0 10n
        .ac dec 10 100 100k
    ` });
    gain[r] = own.analyses[0].signals["v(out)"].last;
}
gain
```

## What is refused

ngspice runs commands that it finds in a netlist, and they can start any program. So the netlist is checked first. It may hold only what is known to be harmless. When there is anything else in it, the command ends with exit code 2, names each line, and runs nothing.

| Allowed | |
|---|---|
| Elements | All letters but `A` and `N` |
| Analyses | `.op`, `.dc`, `.ac`, `.tran`, `.noise`, `.tf`, `.sens`, `.pz`, `.disto` |
| Descriptions | `.model`, `.subckt`, `.ends`, `.macro`, `.eom`, `.param`, `.func`, `.global`, `.ic`, `.nodeset`, `.temp`, `.options`, `.save`, `.if` to `.endif`, `.end` |
| Models | Resistors, capacitors, inductors, diodes, transistors, switches, and lines |
| Options | Those that steer the calculation, such as `reltol`, `method`, `savecurrents` |

These are refused, among others: `.control` with everything in it, `shell`, `.include` and `.lib`, lines after `.end`, code models (`A`), `file=`, and the signs `` ` ``, `"`, and `\`. Paste a model in place of including its file. Comments are taken out, because ngspice runs some of them too.

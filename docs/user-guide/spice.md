# Netlists for ngspice

`pcbcraft spice run FILE` calculates a netlist that you wrote by hand with [ngspice](https://ngspice.sourceforge.io). `-` reads standard input, and `-e` takes the netlist itself. The MCP tool is `spice_run`, with `file` or `netlist`.

**It is the last resort.** A [`Circuit`](scripting-api/Circuit.md) in a [script](scripting.md) takes parts and values from the schematic and says what it leaves out, and the [test type](tests.md#types) `Simulation` holds it against limits. A netlist does none of this: pcbcraft knows nothing about what is in it. Use it for what a `Circuit` has no part or question for: bipolar transistors, op-amps, lines, transformers, a `.model` or `.subckt` of a manufacturer, `.dc`, `.op`, `.noise`, `.tf`, commands of ngspice.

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

It needs the program ngspice (`apt install ngspice`, `brew install ngspice`, `pacman -S ngspice`). The variable `NGSPICE` names another one than the one that is installed. A run is stopped after a minute or 256 MiB. `pcbcraft mcp --no-ngspice` starts a server that does not use it.

| Flag | MCP | Meaning |
|---|---|---|
| `--signal` | `signal` | A signal to return, repeatable: `v(out)`, `i(v1)`. Without it all but those inside subcircuits, which `internalSignals` counts. Currents of other parts need `.options savecurrents` and are called `i(@r1[i])` |
| `--points` | `points` | Adds about so many points of each curve, with every peak |
| `--format` | `format` | `json`, or `png` for a chart of the one analysis in the netlist, with at most 8 lines |
| `--output` | `output` | The file. JSON goes to stdout without it, a picture to `spice.png`. `inline` returns the picture over MCP |

## What ngspice gets

The netlist as it is. Nothing is checked, changed, or left out, so a netlist can do what ngspice can do, also start a program. **Read a netlist from somebody else before you run it.**

- **The first line is part of the circuit.** ngspice itself takes the first line of a file as a title. pcbcraft puts one in front, so a title of your own has to be a comment with `*`. `.end` is not needed.
- **`.include` and `.lib`** name files relative to the folder of the netlist file. A netlist from `-e`, `netlist`, or standard input counts from the project directory.
- **Your own `.spiceinit` is not read**, so that a netlist gives the same result on each computer. Models in the dialect of another simulator have to be rewritten where ngspice does not know a word.

Commands go between `.control` and `.endc`. The analysis stays outside, and `run` starts it:

```text
VIN in 0 PULSE(0 3.3 1u 1n 1n 1 2)
R1 in out 1k
C1 out 0 100p
.options noinit
.tran 10n 10u
.control
run
meas tran rise TRIG v(out) VAL=0.33 RISE=1 TARG v(out) VAL=2.97 RISE=1
.endc
```

The answer then has the curves, and what the commands printed:

```json
"printed": ["rise                =  2.19589e-07 targ=  1.23066e-06 trig=  1.01107e-06"]
```

- An analysis that is only inside `.control` prints and leaves no curves. The same happens after `quit`.
- After `alter R1 = 2k` and another `run` the curves are those of the last run.
- `.meas`, `.four`, `.print`, and `.plot` as lines do nothing here, and `messages` names each of them. The numbers are in the answer, or take `meas`, `fourier`, and `print` as commands.
- `.options noinit` keeps the list of voltages at the start out of `printed`.

## The answer

`analyses` has one entry for each analysis that gave a result.

| Key | Meaning |
|---|---|
| `over` | What the curves run over: `name`, `unit`, `from`, `to`, and the number of `steps`. Not there for a single point such as `.op` |
| `signals` | By name: `max`, `maxAt`, `min`, `minAt`, `first`, `last`, over time also `mean` and `rms`. A single point has `value` |
| `moreSignals` | The names of the signals after the first 20. Ask for them with `--signal`, or write the answer to a file with `--output`, which has all of them |
| `points` | In a signal: `[time, value]`. Over frequency `[hertz, size, degrees]`. With more than 8 signals they need `--signal` or `--output` |
| `messages` | What ngspice complained about, and the lines that do nothing here. It can complain and go on, so read them |
| `printed` | What the commands of the netlist printed, line by line |

When ngspice cannot calculate the circuit, the command ends with exit code 1 and its reason.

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

The skill `pcbcraft-spice` has more circuits, each with its result and how to read it: a fast line with its resistor, a relay driver, an active filter, a phase margin, a transformer.

# Simulation

[Tests](../tests.md)

A piece of the circuit over time, calculated by [ngspice](https://ngspice.sourceforge.io) and held against limits: the peak when a supply is plugged in, the inrush current, how long a rail stays too low, the energy that a clamp has to take. Use it for a question that is answered already and has to stay so when somebody changes a value. To find the answer, take a [script](../scripting-api/Circuit.md): it is quicker to change, and it draws the curves.

```json
{
  "type": "Simulation",
  "spec": {
    "project": "../../board.kicad_pro",
    "schematic": {
      "C1": { "keeps": { "0V": 1, "20V": 0.5, "50V": 0.15 }, "esr": "5mΩ" },
      "C2": { "esr": "0.3Ω" }
    },
    "parts": {
      "supply": { "kind": "voltage", "nets": ["plug", "GND"], "step": ["0V", "20V"], "at": "1us" },
      "wire": { "kind": "resistor", "nets": ["plug", "cable"], "value": "90mΩ" },
      "cable": { "kind": "inductor", "nets": ["cable", "VIN"], "value": "0.7uH", "resistance": 0 }
    },
    "time": "200us",
    "expect": {
      "peak": { "signal": "VIN", "max": "36V" },
      "settled": { "signal": "VIN", "min": "19V", "from": "150us" },
      "surge": { "signal": "I(wire)", "max": "60A" },
      "above30V": { "signal": "VIN", "above": "30V", "longest": "2us" },
      "heat": { "energy": "wire", "max": "20mJ" }
    }
  }
}
```

| Key | Meaning |
|---|---|
| `schematic` | Resistors, capacitors, inductors, and beads of the schematic, by reference. They have its nets and values. The map says what they are in use, with the keys of [the script methods](../scripting-api/Circuit.md#parts), such as `keeps` for the share of the value that is left. `{}` takes a part as it is. A bead whose value in the schematic is a part number needs its ohms at 100 MHz: `"FB1": { "value": "600R", "resistance": "0.4Ω" }`. A fuse and a diode can be taken too, when the map [says what they do](../scripting-api/Circuit.md#a-fuse-and-a-diode-of-the-schematic) |
| `parts` | What the rest of the world does: the source, the cable, the load. `kind` is `resistor`, `capacitor`, `inductor`, `bead`, `diode`, `mosfet`, `voltage`, `current`, or `load`. `nets` and the other keys are those of the script method with this name. An inductor can have `layout` in place of `value`: a pad such as `"D1.2"`, and then it is the copper from there to the plane of its second net, [as the board has it](PortImmunity.md#the-way-to-the-ground) |
| `time`, `step` | How long, and the longest step of the calculation |
| `ground` | The net that voltages are counted from, `GND` by default |
| `expect` | The limits, each with a name without spaces |

A limit is one of these, with its values in their unit:

| Keys | Meaning |
|---|---|
| `signal` with `min`, `max`, or both | A voltage or a current stays inside |
| `signal` with `above` or `below`, and `longest` | It may be beyond this level, but not longer than this without a break: a chip that stands 6 V for 1 µs, or a supply that may be too low for 50 µs |
| `energy` with `min`, `max`, or both | What a part takes in, in joules, such as a clamp or a MOSFET. A source gives, so its energy is below 0 |

The signal is a net, two nets such as `["VIN", "OUT"]`, or a current such as `"I(wire)"`, as in a [`Transient`](../scripting-api/Transient.md). `from` and `to` choose a part of the time. A net or a part that neither the design nor `parts` has is a mistake in the file: the run stops before any test, with exit code 2 and the closest names.

Every limit is a line that starts with its name, so a skip is `Simulation.peak`. A value outside of its limits fails. One that is still on its way to its limit when the time is over is a warning, and so is a signal that is still beyond the level of `longest`: take a longer `time`. One that still moves and cannot get there passes, with a note that its highest or lowest value is not known yet.

Each line also notes what the simulation leaves out: parts without ESR, and other parts on the same nets. **A line that passes is only as good as the values in the file.** A ceramic capacitor loses 20 to 70 % of its value under voltage, and sometimes more. So write into `keeps` what the datasheet says. One share, such as 0.5, is for a voltage that hardly changes. For a hot plug, a surge, or a supply that falls, give it [the shares at several voltages](../scripting-api/Circuit.md#keeps): with the share at the working voltage alone, a peak comes out too low, and the time that a supply holds on too short. A note says when the voltage goes beyond the last of them. `keeps` still follows the schematic, so the test sees when somebody puts a smaller capacitor there. A `value` in the file hides such a change.

## What nobody knows

Some values are in no datasheet, such as the inductance of the leads in a package. Others end too early: the voltage of a clamp is known up to the current in `clamp_at`. A limit that depends on them has no answer, and the test says so instead of taking the first number for true.

**Give a value that you only know from one to another as a range:** `"value": ["0.5nH", "2nH"]`, for a part under `parts` or `schematic`. The circuit is calculated with both ends, and with every combination when several parts have one. Each more of them takes twice as long, and 5 is the most.

**Beyond `clamp_at`** the voltage of a clamp goes on in a straight line. When a calculation gets there, more follow: with a voltage that stays flat from there on, and with one that rises twice as steeply. Of several such clamps each goes on in its own way, because the one that gives way takes the current of the others. Every mixture is calculated for up to 4 clamps, which is 16 calculations more. With more of them only two are, all flat and all steep, and a limit that holds in these has no result. The factor of two is a guess of pcbcraft and comes from no standard.

| The limit | The line |
|---|---|
| holds in every case | passes. With a range it shows the case that comes closest to the limit, and a note names it |
| holds, but one of these clamps leaves it open | is a warning. It begins with the case, such as `with D1 twice as steep beyond the datasheet`, and mostly says that the calculation ends too early: take a longer `time` |
| is missed in every case | fails |
| holds in some and is missed in others | has [no result](../tests.md#a-test-without-a-result), which counts as failed. It names a case of each kind, and what would settle it: the values of the ranges, or a point of the datasheet at a larger current |

```text
✗ PortImmunity.esd 4 kV at J5.22
  4 kV: nobody knows: I(bridge down) is 6.1 A at 1.1 ns, above 4 A with leads 2nH, but not with leads 0.5nH. So the values that are given as a range decide: find them out, or change the circuit
```

`min` and `max` of one limit are judged each by itself, because the one can depend on something else than the other. So a supply of 4 V to 6 V that has to be between 4.5 V and 5.5 V gives two lines.

A range has to hold all that the value can be, and no more. A wide one finds nothing out.

## Without ngspice

Without ngspice the test has [no result](../tests.md#a-test-without-a-result), which counts as failed. Leave the file out of the group that runs on a computer without it: `pcbcraft tests init type Simulation hot-plug` writes a skeleton and adds it to `quick`, and with `--group simulated` to that group instead. It also needs `kicad-cli`, the schematic, and the board, as the other tests of nets do.

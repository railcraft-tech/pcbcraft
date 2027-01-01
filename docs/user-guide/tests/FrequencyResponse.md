# FrequencyResponse

[Tests](../tests.md)

A piece of the circuit over frequency, calculated by [ngspice](https://ngspice.sourceforge.io) and held against limits: whether a filter really keeps the noise of a converter from the cable, whether it has a resonance that makes it worse, whether a supply has a low impedance where a chip needs it. Find the answer with a [script](../scripting-api/Circuit.md) first, such as `emi-filter` or `pdn` of the pcbcraft skill. This test keeps it when somebody changes a value later.

```json
{
  "type": "FrequencyResponse",
  "spec": {
    "project": "../../board.kicad_pro",
    "schematic": {
      "L1": { "resistance": "40mΩ" },
      "C1": { "keeps": 0.5, "esr": "5mΩ", "esl": "1nH" },
      "C2": { "esr": "0.3Ω" }
    },
    "parts": {
      "noise": { "kind": "voltage", "nets": ["switching", "GND"], "value": 0 },
      "inside": { "kind": "resistor", "nets": ["switching", "VIN"], "value": "1Ω" },
      "outside": { "kind": "resistor", "nets": ["VBUS", "GND"], "value": "50Ω" }
    },
    "expect": {
      "filter": {
        "gain": "VBUS", "source": "noise", "without": ["L1", "C1", "C2"],
        "from": "150kHz", "to": "30MHz", "max": "0dB"
      },
      "converter": {
        "gain": "VBUS", "source": "noise", "without": ["L1", "C1", "C2"], "harmonics_of": "U3",
        "from": "150kHz", "to": "30MHz", "max": "-20dB"
      },
      "supply": { "impedance": "VIN", "from": "1kHz", "to": "1MHz", "max": "1Ω" }
    }
  }
}
```

`project`, `ground`, `schematic`, and `parts` are those of [`Simulation`](Simulation.md), and a `value` can be [a range](Simulation.md#what-nobody-knows) here too. `expect` has the limits, each with a name without spaces, and each is a calculation of its own:

| Key | Meaning |
|---|---|
| `impedance` | Of a net to the ground, or between two nets: `["VIN", "OUT"]`. The limits are in ohms |
| `gain`, `source` | How large the voltage of the net `gain` is for a voltage source of `parts`. The limits are in decibels: −20 dB is a tenth |
| `without` | Compares the circuit with the same one without these parts: a coil or a resistor in the line becomes a piece of wire, and a capacitor, or a resistor to the ground, is gone. The limits are in decibels then, and 0 dB means that the parts change nothing. A capacitor in the line cannot be compared like this, because nothing arrives without it |
| `harmonics_of` | Looks only at this frequency and its multiples: a name under [`product.frequencies`](../product.md), or a frequency such as `"500kHz"`. With how far it may be off, such as `"500kHz ±20%"`, each harmonic is looked for in its whole range, and the worst value there counts. Without it only the exact multiples count, and a note says so |
| `from`, `to` | Between which frequencies. Both are needed |
| `min`, `max` | One or both, with their unit |

`points` beside `expect` is the number of points in each decade, 200 by default. Around the highest and the lowest value the test then looks again, with points 100 times closer, so the top of a narrow peak is not missed. The exact multiples of `harmonics_of` are calculated at their own frequencies.

**Write how far a converter may be off.** Its oscillator has no crystal: the one of the TPS54331 works anywhere from 456 to 684 kHz by its [datasheet](https://www.ti.com/lit/ds/symlink/tps54331.pdf), which is ±20 %. A filter that is good at exactly 570 kHz may have its resonance at 480 kHz. From the second or third harmonic on such ranges overlap, and everything above counts.

```text
✗ FrequencyResponse.filter noise at VBUS compared -62.9 dB to 10.2 dB
  noise at VBUS, compared with the circuit without L1, C1, is 10.2 dB at 340 kHz, above 0 dB
```

This filter weakens 1 MHz to an eighth and makes 340 kHz three times as large. A converter that works there, also only at light load, gets worse with it. A capacitor with a resistance beside it damps the peak.

**It is no measurement of emissions.** It says what these parts do to a voltage of 1 V. How much noise a converter makes, what couples past the filter on the board, and what both wires carry in the same direction is not in it. Every line notes what the circuit leaves out, and the values in use matter as much as in `Simulation`: a ceramic capacitor has 30 to 80 % of its value left under voltage. `keeps` takes the share at the working voltage, or [the shares at several voltages](../scripting-api/Circuit.md#keeps). With several, `parts` needs the voltage that the capacitors stand at, for example the noise source with `"value": "24V"` in place of 0. That is its voltage at rest. Without any voltage the run is an error, and a note names a capacitor that has none across it.

A skip is `FrequencyResponse.filter`, and a line that is skipped is not calculated. Without ngspice the test has [no result](../tests.md#a-test-without-a-result), which counts as failed. It also needs `kicad-cli`, the schematic, and the board, as the other tests of nets do.

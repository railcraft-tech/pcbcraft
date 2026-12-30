# PortImmunity

[Tests](../tests.md)

What a disturbance at a connector does to the circuit behind it: a supply that goes away for a moment, a discharge of static electricity, a surge on a long cable, or a burst from a switch nearby. [ngspice](https://ngspice.sourceforge.io) calculates the voltages behind the clamp and the filter, and the test holds them against what the parts stand. Find the answer with the script `port-events` of the pcbcraft skill first. This test keeps it when somebody changes a part or moves a clamp.

```json
{
  "type": "PortImmunity",
  "spec": {
    "project": "../../board.kicad_pro",
    "port": { "pin": "J1.1", "return": "J1.2", "supply": "24V" },
    "schematic": { "C1": { "keeps": 0.6, "esr": "50mΩ" } },
    "parts": {
      "D1": { "kind": "diode", "nets": ["below D1", "VIN"], "forward": "0.9V", "at": "1A",
              "breakdown": "26.7V", "clamp": "38.9V", "clamp_at": "15.4A" },
      "way": { "kind": "inductor", "nets": ["below D1", "GND"], "layout": "D1.2" },
      "load": { "kind": "current", "nets": ["VIN", "GND"], "value": "50mA" }
    },
    "events": {
      "dip": { "kind": "dip", "to": "0V", "for": "1ms" },
      "esd": { "kind": "esd", "level": "4kV" },
      "surge": { "kind": "surge", "level": "500V", "ohms": "2Ω" },
      "burst": { "kind": "burst", "level": "1kV" }
    },
    "expect": {
      "input": { "signal": "VIN", "max": "60V", "min": "-1V" },
      "clamp": { "energy": "D1", "max": "0.3J", "events": ["surge"] },
      "reset": { "signal": "VIN", "below": "9V", "longest": "100us", "events": ["dip"] }
    }
  }
}
```

**No line says that a product passes a standard.** The waveforms are those that the standards describe, from generators that are models. How a real one is coupled in, what jumps over on the board, and what a chip does with the pulse is not in them. A line that fails is a reason to look closer. One that passes says that this circuit, with these values, keeps the voltages where you want them.

| Key | Meaning |
|---|---|
| `port` | `pin` is the pin where the disturbance comes in, `J1.1`, and `return` the one where the current goes back, by default the ground. `supply` is the voltage that feeds the port, with `supply_ohms` for source and cable, 0.1 Ω by default. Leave it out for a line of signals |
| `project`, `ground`, `schematic`, `parts` | The circuit behind the port, as in [`Simulation`](Simulation.md). A clamp is a `diode` with `breakdown`, `clamp`, and `clamp_at` from its datasheet, and `both_ways` when it works in both directions |
| `events` | What happens, each with a name without spaces. Each is a line of its own |
| `expect` | The limits, as in [`Simulation`](Simulation.md), with `events` for those that a limit is for. Without it a limit is for all. The time counts from the beginning of the event |

## The events

| `kind` | Keys | What comes |
|---|---|---|
| `dip` | `for`, and `to`, 0 V by default | The supply goes to this voltage and comes back, both within 1 µs (IEC 61000-4-29). It pulls the port down with it. For a plug that is pulled out, put a diode in front of the circuit |
| `esd` | `level` | A contact discharge: 3.7 A for each kilovolt within a nanosecond, and half of it after 30 ns (IEC 61000-4-2) |
| `surge` | `level`, and `ohms`: 2 between the lines of a supply, 12 from a line to the earth, 42 on a line of signals | 1.2/50 µs into an open port, and 8/20 µs into a short (IEC 61000-4-5) |
| `burst` | `level`, `pulses`, 3 by default, `every`, `10us` by default, and `coupling` | Pulses that rise in 5 ns and take 50 ns, through `coupling` (IEC 61000-4-4). That is 33 nF into a supply and 100 pF into a line of signals when nobody says otherwise, as of a clamp around a thin cable. Around a thick one it has up to `1nF`, and more comes through. A whole burst has 75 of them. When something still moves from pulse to pulse, a note says so, and `energy` is that of the calculated pulses only |

Each event can have `time`: how long to look, counted from its beginning. By default that is 200 ns for `esd`, 120 µs for `surge`, three times `for` for a `dip`, and until the last period is over for a `burst`. A capacitor behind a resistor is charged for longer than a discharge lasts. When a signal is still on its way to its limit at the end, the line is a warning that asks for more time. When it still moves and cannot get there, a note says that its highest or lowest value is not known yet.

All but `dip` are calculated with both signs, and each text begins with the one that it is about.

## The way to the ground

At 4 kV the current rises to 15 A in less than a nanosecond, so each nanohenry between a clamp and the ground adds 15 to 20 V to what the clamp lets through. So the copper matters as much as the clamp. **`layout` takes the inductance from the board:** `"layout": "D1.2"` for an inductor in `parts` is the way from this pad to the plane of the second net, with its tracks and vias. Move the clamp away from its via, and the test sees it. It works in `Simulation` and `FrequencyResponse` too. Fill the zones and save first. The leads inside the clamp are not copper of the board: when its package has some, add an inductor of about 1 nH for them.

Above the current `clamp_at` the voltage of a clamp goes on in a straight line. A note says so when a pulse is more than the datasheet speaks of. A limit for it is `"signal": "I(D1)", "min": "-15.4A"`: the current counts from the first net of a part to its second, so that of a surge through a clamp is below 0.

## The answer

```text
✗ PortImmunity.esd 4 kV at J1.1
  the waveform is that of IEC 61000-4-2, and a line that passes is no proof that the product does
  4 kV: input VIN 0 V to 47.2 V
  -4 kV: input VIN -36.8 V to 5.11 V
  way: 2 nH from D1.2 to GND, by the copper of the board
  not simulated: on VIN but not in the circuit: U1
  4 kV: input VIN is 47.2 V at 671 ps, above 30 V
```

In a [record](../evidence.md) each limit of a voltage or a current has a chart with both signs. That of an `esd` has decades of time, because the peak is over within nanoseconds and the rest takes microseconds.

The notes have the lowest and the highest value also when a line passes. A skip is `PortImmunity.esd`, and a line that is skipped is not calculated. Without ngspice the test has [no result](../tests.md#a-test-without-a-result), which counts as failed. A pin, an event, a net, or a part that does not exist is a mistake in the file, and so is an event that no limit is for: the run stops before any test.

Which pins need a clamp at all is a question for [`EMCValidator.port-protection`](EMCValidator.md).

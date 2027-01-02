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
| `project`, `ground`, `schematic`, `parts` | The circuit behind the port, as in [`Simulation`](Simulation.md). A clamp is a `diode` with `breakdown`, `clamp`, and `clamp_at` from its datasheet, and `both_ways` when it works in both directions. A ceramic capacitor needs [its shares at several voltages](../scripting-api/Circuit.md#keeps) as `keeps`, from 0 V to beyond the voltage of the clamp: with the share at the working voltage the peak of a surge is too low |
| `events` | What happens, each with a name without spaces. Each is a line of its own |
| `expect` | The limits, as in [`Simulation`](Simulation.md), with `events` for those that a limit is for. Without it a limit is for all. The time counts from the beginning of the event |

## The events

| `kind` | Keys | What comes |
|---|---|---|
| `dip` | `for`, and `to`, 0 V by default, or `"open": true` | The supply goes to this voltage and comes back, both within 1 µs (IEC 61000-4-29). It pulls the port down with it, and takes the charge out of the capacitors. With `open` it is cut off instead, as by a contact that opens or a plug that is pulled out: nothing flows back, and only the load empties the capacitors. Which of the two a port gets depends on what feeds it, so a product that has to bear an interruption needs both |
| `esd` | `level` | A contact discharge: 3.7 A for each kilovolt within a nanosecond, and half of it after 30 ns (IEC 61000-4-2) |
| `surge` | `level`, and `ohms`: 2 between the lines of a supply, 12 from a line to the earth, 42 on a line of signals | 1.2/50 µs into an open port. How long the current into a short takes depends on `ohms`: 8/20 µs with 2, 2.5/25 µs with 12, and 1.3/13 µs with 42 (IEC 61000-4-5:2014). The longer pulse of 10/700 µs, for symmetric telecommunication lines that go outdoors, is not there |
| `burst` | `level`, `pulses`, 75 by default, `every`, `10us` by default, and `coupling` | Pulses that rise in 5 ns and take 50 ns, through `coupling` (IEC 61000-4-4). That is 33 nF into a supply and 100 pF into a line of signals when nobody says otherwise, as of a clamp around a thin cable. 75 pulses are a whole burst, and take ngspice a second or a few. With fewer `pulses` it is faster, and a note says what they leave open |

Each event can have `time`: how long to look, counted from its beginning. By default that is 200 ns for `esd`, 120 µs for `surge`, three times `for` for a `dip`, and until the last period is over for a `burst`. A capacitor behind a resistor is charged for longer than a discharge lasts. When a signal is still on its way to its limit at the end, the line is a warning that asks for more time. When it still moves and cannot get there, a note says that its highest or lowest value is not known yet.

**The first pulses of a burst say little about the last.** A capacitor behind a diode goes up with each of them: 2.2 µF at 24 V with a load of 5 mA have 27 V after 3 pulses of 500 V, and 46 V after 75. A clamp there begins to conduct only on the way, so that the whole burst brings it 1.5 mJ and the first 3 pulses next to nothing. With `every` at `200us`, as standards for radio equipment ask (5 kHz), the load has time to take the charge away again, and the voltage stays lower. So test with what the standard of the product says.

**A clamp takes the whole cable, and a `burst` here one line.** In the laboratory the cable lies in a clamp, and the pulses come onto all of its wires at once. Here they go into one pin and back through `return`. So the test shows what the filter of this line does, and not what happens when all lines of a chip jump together. The clamp has 100 to 1000 pF to the cable (IEC 61000-4-4:2004, 6.3), so the 100 pF are the least. For a thick cable, or when nobody knows which one it will be, add a second event with `"coupling": "1nF"`.

All but `dip` are calculated with both signs, and each text begins with the one that it is about.

## The way to the ground

At 4 kV the current rises to 15 A in less than a nanosecond, so each nanohenry between a clamp and the ground adds 15 to 20 V to what the clamp lets through. So the copper matters as much as the clamp. **`layout` takes the inductance from the board:** `"layout": "D1.2"` for an inductor in `parts` is the way from this pad to the plane of the second net, with its tracks and vias. Move the clamp away from its via, and the test sees it. It works in `Simulation` and `FrequencyResponse` too. Fill the zones and save first. The leads inside the clamp are not copper of the board: when its package has some, add an inductor of about 1 nH for them.

Above the current `clamp_at` the voltage of a clamp goes on in a straight line, and a note says so when a pulse is more than the datasheet speaks of. Whether a limit holds may then depend on what nobody knows, and the line has [no result](Simulation.md#what-nobody-knows): take `clamp` and `clamp_at` from a point at a larger current. The same page says how to give a value as a range, such as the inductance of leads: `"value": ["0.5nH", "2nH"]`. A limit for it is `"signal": "I(D1)", "min": "-15.4A"`: the current counts from the first net of a part to its second, so that of a surge through a clamp is below 0.

## The answer

```text
✗ PortImmunity.esd 4 kV at J1.1
  the waveform is that of IEC 61000-4-2, and a line that passes is no proof that the product does
  4 kV: of the charge that comes in, D1 takes 100 %
  4 kV: input VIN 0 V to 47.2 V
  -4 kV: of the charge that comes in, D1 takes 100 %
  -4 kV: input VIN -36.8 V to 5.11 V
  way: 2 nH from D1.2 to GND, by the copper of the board
  not simulated: on VIN but not in the circuit: U1
  4 kV: input VIN is 47.2 V at 671 ps, above 30 V
```

**A clamp that is there may do nothing.** A note says for each pulse which share of its charge each clamp takes, and each other diode that gets 1 % or more. What flows through a diode before the pulse is no part of that. A clamp of 24 V before a chip with diodes of its own gets less than 1 %: the chip conducts long before the clamp does and takes the whole pulse. So put the diodes of the chip into `parts`, or nobody sees it. What is missing to 100 % goes into capacitors and resistors. Charge that flows back counts as well, so several parts together can have more than 100 %.

In a [record](../evidence.md) each limit of a voltage or a current has a chart with both signs. That of an `esd` has decades of time, because the peak is over within nanoseconds and the rest takes microseconds.

The notes have the lowest and the highest value also when a line passes. A skip is `PortImmunity.esd`, and a line that is skipped is not calculated. Without ngspice the test has [no result](../tests.md#a-test-without-a-result), which counts as failed. A pin, an event, a net, or a part that does not exist is a mistake in the file, and so is an event that no limit is for: the run stops before any test.

Which pins need a clamp at all is a question for [`EMCValidator.port-protection`](EMCValidator.md). It names the clamps that it found, and knows nothing of their voltage: this test does.

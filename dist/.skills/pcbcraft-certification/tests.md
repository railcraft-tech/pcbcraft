# Which tests, and what goes into them

One file in `tests/pcbcraft` for each question. `pcbcraft tests init type PortImmunity usb-supply` writes a start; over MCP `tests_init_type`. Every number of the examples is one of an example: replace it by yours. The complete guide of a type comes from `script_api` with `object` set to its name.

**Script first, test second.** A script answers quicker, draws the curves, and can try variants. When the answer is right, the test keeps it.

| Question | Script | Test |
|---|---|---|
| Which pins have no protection? | | `EMCValidator`, with `product.ports` |
| What does a discharge, a burst, a surge, or a dip do behind the connector? | `port-events` | `PortImmunity` |
| Does the input filter help, or does it make something worse? | `emi-filter`, `filter-damping` | `FrequencyResponse` |
| Is a supply quiet where a chip needs it? | `pdn` | `FrequencyResponse` with `impedance` |
| Does a fast track cross a gap? | `plane-gaps` | `EMCValidator` sees only the way of vias. Keep the picture |
| How high does it go when the plug goes in? | `hot-plug` | `Simulation` |
| Is a measured trace below the limit? | | `SpectrumLimits` |
| Does the module still work as in its papers? | `rf-line` for the line to the antenna | `RadioIntegration` |

## From the port to the events

Levels stand in [testing](../pcbcraft/knowledge/testing.md#levels-to-expect), for a home and after a second source. The standard of the product decides: ask the user for it, and for a workshop, a vehicle, a railway, or a cabinet never take those of a home.

| Port | Look at | Usually not |
|---|---|---|
| Mains | Emission, burst, surge, dips. This is often the work of a bought supply: its papers, and the noise that your board puts on its output | |
| DC supply, cable up to 3 m, adapter in the house | `esd` at the pin, `dip`, hot plug, noise on the cable | Burst and surge directly at the port. What an adapter lets through still comes |
| DC supply with a long cable, or shared with relays and motors | also `burst`; `surge` when it is long or leaves the building | |
| USB, HDMI, and other fast lines | `EMCValidator`: clamp at the connector, pair, shield. `esd` with the real clamp | A capacitor or a resistor that is good against pulses and kills the signal |
| Slow line with a cable over 3 m: sensor, button outside, RS-485, CAN | `esd`, `burst`, radio on cables | |
| Line that leaves the building | also `surge`, with 42 Ω | A symmetric telecommunication line: see below |
| Button, card slot, edge of a display | `esd` at the pin that is nearest to the finger. The gap in the case decides more | The rest |
| Antenna socket | The clamp must fit the band: ask the datasheet of the module whether it needs one | `PortImmunity` with a clamp for 100 pF |

**What a laboratory does at a connector.** IEC 61000-4-2:2008, clause 8.3.2 and table 4: into the pins of a connector with a metal shell nobody discharges by contact, only into the shell; pins in a plastic connector get the discharge through the air. So 4 kV at a pin of a USB socket is harder than the laboratory. It stays a good question, because a plug that was charged does the same at home. Say so when such a line fails: it is a risk, and no failed test.

There is a newer edition, IEC 61000-4-2:2025. A standard for products goes on asking for the one that it names, and EN 301 489-1 V2.2.3 for radio equipment names EN 61000-4-2 of 2009, which is that of 2008. Ask the laboratory by which one it tests.

**What `surge` does not have.** A symmetric telecommunication line that goes outdoors, such as that of a telephone, gets a pulse of 10/700 µs (EN 301 489-1 V2.2.3, clause 9.8.2.1), which lasts more than ten times as long as 1.2/50 µs. pcbcraft does not calculate it, so no line that passes says anything about it. Such a port needs protection whose datasheet gives a value for 10/700 µs, and the laboratory.

## Values from the datasheet

Without them each result is a guess. Get the datasheet with `parts_download_datasheet`, and write down where each value stands.

| Key | Take | Trap |
|---|---|---|
| `breakdown` of a clamp | The highest V(BR), when you ask how much comes through. The lowest, when you ask whether it conducts at the highest supply | The standoff voltage in the title is neither |
| `clamp`, `clamp_at` | V(C) at I(PP), both of the same line. For `esd` better the value of a pulse of 100 ns (TLP) at 16 A, when there is one | A datasheet has I(PP) for 10/1000 µs and for 8/20 µs. `surge` with 2 Ω is 8/20 |
| `both_ways` | `true` for a part with two arrows. Its symbol often tells the wrong thing, so look at the order code | One that conducts at −0.7 V in a line that goes below ground |
| `energy` | Curve "peak pulse power against pulse length": the power at 20 µs, times 20 µs. When the datasheet gives the power for 8/20 µs itself: that power, times 16 µs | The 600 W of the title are for 1 ms. A pulse of 8/20 µs brings less than power times 20 µs: its current has the charge of 17.5 µs at the peak, and the voltage is lower before and after the peak. The curve is usually for pulses that fall slowly, as 10/1000 µs do. They bring more than power times length, so there 20 µs are on the safe side. Look which pulse the datasheet draws beside the curve |
| `keeps` | What is left of the capacitance, from the curve "DC bias" of the exact order code: a 10 µF 0402 at 5 V can have 0.2 left. For `esd`, `surge`, a dip, and a hot plug as points, from 0 V to beyond the clamp: `{"0V": 1, "12V": 0.5, "40V": 0.15}`. One share is for `FrequencyResponse` | With the share at the working voltage the peak is too low. "X7R" says nothing about the voltage |
| `esr`, `esl` | From the curve of the impedance. About 5 mΩ and 1 nH for a small ceramic. Electrolytic: from the table | A circuit without ESR rings more than the real one |
| `value` of a bead | Ohms at 100 MHz, `"600R"`. Under current it has less: ask the curve, and give what is left, with `keeps` or as a smaller `value`. When nobody knows, calculate once more with a tenth of it | A bead is no coil. At the frequency of a converter it is a wire |
| `layout` | `"D1.2"`: the way of this pad to the plane, from the board. In every `esd` | A number out of your head |
| The limit | "Absolute maximum ratings" of the part that sits there | "Recommended" is for the normal state, not for a pulse |

**Limits for a pin of a chip.** Beyond its absolute maximum nobody promises anything, so that is the limit. Often it is "supply + 0.3 V" and a current, such as 5 mA. Then the resistor before the pin does the work: put the diodes inside the chip into `parts`, and limit the current through them. The rating for HBM in the datasheet is for handling in the factory, and is a much weaker pulse than IEC 61000-4-2 with the same kilovolts.

**When the datasheet has no such current**, but only one for latch-up (JESD78, often 100 mA), that is a test of the chip while it is new, and no promise for its life. Use it only as the last border, and say so beside the limit. A large resistor before the pin settles the question sooner than a better number.

**A limit between two nets**: `"signal": ["OUT", "VIN"]` is the voltage of `OUT` against `VIN`. So the reverse voltage of a diode or a MOSFET between the two is held against its datasheet, and not only each side against the ground.

**Try the worst case too.** Least capacitance (the whole curve lower, not one small share), highest supply, highest clamp voltage, longest cable. Keep the case in the file that is closest to its limit, and tell the user which one it is. A value that nobody can look up, such as the inductance of leads, is better a range: `"value": ["0.5nH", "2nH"]`, for up to 5 parts. All combinations are calculated, and the test says when the answer depends on them.

## A supply input

```json
{
  "type": "PortImmunity",
  "spec": {
    "project": "../../board.kicad_pro",
    "port": { "pin": "J1.1", "return": "J1.2", "supply": "24V" },
    "schematic": { "C1": { "keeps": { "0V": 1, "24V": 0.4, "50V": 0.15 }, "esr": "5mΩ", "esl": "1nH" }, "C2": { "esr": "0.3Ω" } },
    "parts": {
      "D1": { "kind": "diode", "nets": ["below D1", "VIN"], "forward": "0.9V", "at": "1A",
              "breakdown": "29.5V", "clamp": "38.9V", "clamp_at": "10.3A" },
      "way": { "kind": "inductor", "nets": ["below D1", "GND"], "layout": "D1.2" },
      "load": { "kind": "current", "nets": ["VIN", "GND"], "value": "200mA" }
    },
    "events": {
      "esd": { "kind": "esd", "level": "4kV" },
      "burst": { "kind": "burst", "level": "500V" },
      "surge": { "kind": "surge", "level": "500V", "ohms": "2Ω" },
      "dip": { "kind": "dip", "to": "0V", "for": "1ms" }
    },
    "expect": {
      "converter": { "signal": "VIN", "max": "45V", "min": "-0.3V", "events": ["esd", "burst", "surge"] },
      "clamp": { "energy": "D1", "max": "50mJ", "events": ["surge"] },
      "running": { "signal": "VIN", "below": "9V", "longest": "20us", "events": ["dip"] }
    }
  }
}
```

- `schematic` takes resistors, capacitors, coils, and beads with the nets of the schematic. A bead whose value there is a part number needs its own: `"FB1": { "value": "600R", "resistance": "0.1Ω" }`. Clamps and loads stand in `parts`, with the names of the nets as the schematic has them, such as `/VBUS`.
- `converter`: absolute maximum of the chip that sits at `VIN`.
- `running`: the lowest voltage at which the circuit still works, and how long the capacitors behind it hold that.
- With a fuse, a diode, or a MOSFET against wrong polarity between the pin and the clamp, put it into `parts`. It changes where a negative pulse goes.
- A second file for the same input with the least capacitance and the highest supply is worth it when the first one is close to a limit.

## A line with a long cable

```json
{
  "type": "PortImmunity",
  "spec": {
    "project": "../../board.kicad_pro",
    "port": { "pin": "J2.3", "return": "J2.1" },
    "schematic": { "R5": {}, "C9": { "keeps": 0.9, "esr": "50mΩ", "esl": "1nH" } },
    "parts": {
      "D3": { "kind": "diode", "nets": ["below D3", "PROBE"], "forward": "0.9V", "at": "1A",
              "breakdown": "6.8V", "clamp": "12V", "clamp_at": "16A" },
      "way": { "kind": "inductor", "nets": ["below D3", "GND"], "layout": "D3.2" },
      "chip up": { "kind": "diode", "nets": ["PROBE_IN", "+3V3"], "forward": "0.7V", "at": "10mA" },
      "chip down": { "kind": "diode", "nets": ["GND", "PROBE_IN"], "forward": "0.7V", "at": "10mA" },
      "rail": { "kind": "voltage", "nets": ["+3V3", "GND"], "value": "3.3V" }
    },
    "events": {
      "esd": { "kind": "esd", "level": "4kV", "time": "2us" },
      "burst": { "kind": "burst", "level": "500V", "coupling": "100pF" }
    },
    "expect": {
      "into-supply": { "signal": "I(chip up)", "max": "5mA" },
      "from-ground": { "signal": "I(chip down)", "max": "5mA" }
    }
  }
}
```

- The current through a part counts from its first net to its second.
- `time` for `esd`: three times R · C of the filter, so that the end of the pulse is in it.
- 100 pF is the least that a clamp has, around a thin cable. For a thick cable, or one that nobody knows, add a second event with `1nF`.
- A clamp in the laboratory takes the whole cable, and all of its lines jump at once. This event acts on one line.
- Without a resistor in the line the two diodes take what the clamp leaves over. That is the usual finding here, and 100 Ω to 1 kΩ in a slow line is the usual repair.

**Radio on this line.** Radio fields come in on the same cable, and an input of an amplifier or an ADC makes a wrong value out of them. No test calculates that value. `FrequencyResponse` says how much of the radio arrives: a source at the connector, `gain` at the pin of the chip, from 150 kHz to 1 GHz. The limit is yours: how many millivolts may arrive when 3 V stand at the cable. Use it to compare two filters.

## An input filter

```json
{
  "type": "FrequencyResponse",
  "spec": {
    "project": "../../board.kicad_pro",
    "schematic": {
      "L1": { "resistance": "40mΩ" },
      "C1": { "keeps": 0.4, "esr": "5mΩ", "esl": "1nH" },
      "C2": { "esr": "0.3Ω" }
    },
    "parts": {
      "noise": { "kind": "voltage", "nets": ["switching", "GND"], "value": 0 },
      "inside": { "kind": "resistor", "nets": ["switching", "VIN"], "value": "1Ω" },
      "outside": { "kind": "resistor", "nets": ["VBUS", "GND"], "value": "50Ω" }
    },
    "expect": {
      "nothing-louder": {
        "gain": "VBUS", "source": "noise", "without": ["L1", "C1", "C2"],
        "from": "10kHz", "to": "30MHz", "max": "3dB"
      },
      "converter": {
        "gain": "VBUS", "source": "noise", "without": ["L1", "C1", "C2"], "harmonics_of": "U3",
        "from": "150kHz", "to": "30MHz", "max": "-20dB"
      }
    }
  }
}
```

- `nothing-louder` finds the resonance of the filter. It begins below 150 kHz because a converter at light load works there.
- `converter` looks at the harmonics of a name from `product.frequencies`, in the whole range that its tolerance allows.
- How many decibels you need nobody knows before a measurement: 20 dB is a goal and no limit. With a trace of the first board you know it, from the margin in `SpectrumLimits`.
- Whether the converter stays stable behind the filter is another question: `filter-damping`. A fuse or a transistor between the filter and the converter goes into `through` of both scripts, and into the circuit of this test.

## A measured trace

Behind a LISN, one file for each wire:

```json
{
  "type": "SpectrumLimits",
  "spec": {
    "project": "../../board.kicad_pro",
    "trace": {
      "file": "traces/plus-peak.csv", "unit": "dBµV", "detector": "peak", "bandwidth": "9kHz", "swept": true,
      "factors": { "limiter": "10dB" }
    },
    "limits": {
      "quasi-peak": {
        "source": "47 CFR 15.107(a), equipment other than class A, read on 2026-12-30",
        "detector": "quasi-peak", "bandwidth": "9kHz",
        "bands": [
          { "from": "150kHz", "to": "500kHz", "limit": ["66dBµV", "56dBµV"] },
          { "from": "500kHz", "to": "5MHz", "limit": "56dBµV" },
          { "from": "5MHz", "to": "30MHz", "limit": "60dBµV" }
        ]
      }
    },
    "reserve": "6dB"
  }
}
```

The current on a cable, with a probe. No standard for a product in a home has this limit. It is the goal of [testing](../pcbcraft/knowledge/testing.md#emission-at-home): 1 µA for each metre of cable, that is 0 dBµA for one metre.

```json
{
  "type": "SpectrumLimits",
  "spec": {
    "project": "../../board.kicad_pro",
    "trace": {
      "file": "traces/usb-cable.csv", "unit": "dBm", "detector": "peak", "bandwidth": "120kHz", "swept": true,
      "factors": { "probe": { "file": "traces/probe-ohms.csv", "subtract": true }, "cable": "0.5dB" },
      "gives": "dBµA"
    },
    "limits": {
      "goal": {
        "source": "own goal: 1 µA for a cable of 1 m, estimated for 30 dBµV/m at 10 m",
        "detector": "peak", "bandwidth": "120kHz",
        "bands": [
          { "from": "30MHz", "to": "100MHz", "limit": "6dBµA" },
          { "from": "100MHz", "to": "230MHz", "limit": "0dBµA" }
        ]
      }
    }
  }
}
```

- Ask for the detector, the bandwidth, and all that lies between product and analyser. Look at the head of the file first.
- `"swept": true` only for the positive peak detector of an analyser.
- Copy a limit from a text that you have read. The one above is the American rule that anybody can read. Limits of CISPR and EN come from the user.
- Take a trace of the room with the product off, in the same folder, and compare.

## A radio

`product.radio` has the facts, this file the limits:

```json
{
  "type": "RadioIntegration",
  "spec": {
    "project": "../../board.kicad_pro",
    "radiated": [
      { "band": "2.4GHz", "max": "20dBm", "source": "EN 300 328 V2.2.2, 4.3.2.2.3" }
    ],
    "exposure": [
      { "band": "2.4GHz", "max": "10W/m2", "distance": "20cm", "source": "1999/519/EC, annex III, table 2" }
    ]
  }
}
```

- A footprint without an area that keeps copper away: draw the area of the datasheet into the footprint, or give `keepOut` here.
- `distance` is the shortest between a person and the antenna in normal use. For a thing that is held or worn this estimate does not hold.
- Closer than half a wavelength (6.2 cm at 2.4 GHz, 17 cm at 868 MHz, 35 cm at 433 MHz) there is no result, only a warning.
- Several radios that send together share the limit. The test adds up the strongest entry of each part, and warns above 100 %. The entries of one part are antennas and modes to choose from. When one module does send in two of them at once, add up the shares from the notes yourself, and say so.

## The whole set

For a product with a DC input, one long line, and a radio these files are enough: `emc` (`EMCValidator`), one `PortImmunity` for the supply and one for each kind of line, one `FrequencyResponse` for the filter, `radio`, and a `SpectrumLimits` for each trace as soon as one exists. Beside them those that every board has: `DRCValidator`, `ERCValidator`, `VoltageRating`, `FootprintSync`.

Not for each of ten equal lines a file of its own. Take the one with the longest way from its clamp to the ground, and say that it stands for the others.

**No `PortImmunity` for a line without a clamp.** When only a resistor stands between a button and the chip, the calculation gives thousands of volts or a current through the diodes of the chip, and both are guesses. `port-protection` has the finding already. Write the test together with the repair.

When the product has two boards that are plugged together, `BoardStack` belongs to the set.

`EMCValidator` needs no settings to begin with. Three are worth a look: `pair-impedance` with `pairs` for CAN and RS-485, `port-protection` with `bare` for pins of chips that are made for a cable and say so in their datasheet, and `clock-routing` with `nets` for clocks whose name says nothing.

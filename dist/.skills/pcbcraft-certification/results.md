# What the results mean

Read in this order. A green line at the end is worth little while something above it is open.

1. **Files that could not run** (exit code 2): a wrong name or key. Nothing was looked at.
2. **No result**: a program is missing, or a trace does not decide. Nobody knows the answer.
3. **Failed**: beyond a limit that somebody wrote down.
4. **Warnings**: somebody has to judge each one.
5. **Passed, but close**: the notes have the number also when a line passes. A value within a fifth of its limit is close, and so is a trace with less than 6 dB left.
6. **What the tests say about themselves**: "not simulated", "guessed", "by the copper of the board", parts without ESR.

## How far a number can be trusted

| Number | Trust |
|---|---|
| Distances, lengths, areas, missing parts | Exact for the saved file, with the zones as they were filled last |
| Impedance of a line | Good, when the stackup is the one of the fabricator |
| Inductance of a way to the ground | Good for comparing two places. The leads inside the part are not in it |
| Simulation below about 1 MHz | As good as the values in the file. `keeps`, ESR, and the load decide. With one share as `keeps` the peak of a surge or a hot plug is too low: give the points of the curve |
| Simulation of a discharge or a burst | The order of size. A factor of two in both directions is possible: what jumps over on the board is not in it |
| A filter above about 10 MHz | Too good. On a real board the noise goes past the filter |
| `cavity-resonance` | A place in the spectrum to look at. No finding |
| A trace | One product, one setup, one mode. Laboratories differ by some decibels too |

So a voltage of 47 V at a limit of 30 V is a finding, 31 V is one too but a small one, and 29 V is no peace of mind. Repair what is far away first, and then see what the others still say.

## What to do with it

Give each finding a letter, and put it in this order. The letter is your judgement, so say why.

| | Meaning | Typical |
|---|---|---|
| **A** | Repair before the board is ordered. It cannot be repaired in the laboratory, or it breaks something | Unprotected pin of a port, clamp without a way to ground, fast track over a gap, copper below the antenna, clamp that lets more through than the chip stands |
| **B** | Cheap now, dear later: reserve a place | Pads for a snubber, a bead, a common mode choke, a small capacitor at a converter. 0 Ω or not fitted at first |
| **C** | Write down, and look there when a measurement asks | A clock near a connector inside the case, a resonance of planes, a warning about crosstalk between slow lines |

For each A and B: what, where (reference, net, place in millimetres), the number and its limit, the source of the limit, the repair, and which test shows that it worked.

## EMCValidator

What each check does and how to repair it: [emc](../emc/SKILL.md). This is its weight for the laboratory.

| Check | A real problem when | Usual false alarm |
|---|---|---|
| `port-protection` | A line of a port goes to a chip without a clamp, or only through a ferrite. Also when it passes: its note names the clamps, and nobody compared their voltage with the chip. Write a `PortImmunity` for those | A clamp that nobody can recognise, such as a chip with protection inside. Read its datasheet, then name the pin in `bare`. A button that only a finger reaches, with 1 kΩ and then 100 nF at the chip: cheap to turn around, and no reason to stop an order. When the symbol of a TVS is a plain diode, repair the symbol |
| "no pin was looked at" | Always: the question is open | |
| `esd-path` | The way to the ground is long, or a part hangs before the clamp | A clamp of a line that never leaves the case |
| `io-filtering` | An outside cable has neither bead nor clamp | A connector inside the case, while `product.ports` is not filled in |
| `ground-plane`, `stackup` | Nearly always. It is the reason for many of the others | Two grounds that are separate on purpose, with a reason that somebody wrote down |
| `return-path` | A clock, or a pair of a fast bus, also where a capacitor is asked for | A via of a slow line, such as a button |
| `clock-routing` | Near a connector with an outside cable | The connector it passes is inside the case, or the net is only fast for a moment, such as the bus of a display. Then C |
| `decoupling` | A digital chip or a radio has no capacitor of 100 nF or less near its pin | A linear regulator that has only its 1 to 10 µF, as its datasheet asks: a small ceramic of this size is good up to some megahertz, and nothing switches there |
| `converter-loop` | The converter carries more than some 100 mA | The chip has its capacitor inside. Read the datasheet |
| `switching-copper` | The area is more than the coil and the pins need | A net called `SW` that is a switch for a finger |
| `pair-impedance` | USB with 480 Mbit/s and faster, Ethernet, HDMI | USB with 12 Mbit/s: `ignore`. A stackup that nobody entered |
| `diff-pair-skew` | Above its limit on a fast pair with a cable: the difference becomes noise on the cable | A pair inside the case, just above the limit. A way that the line does not name (`judged by all their track`) |
| `crosstalk` | One of the two leads outside, the other is a clock, from about 1 % on | Two slow lines, or two of the same bus |
| `board-edge` | A clock at the edge | Slow lines. Ground along the edge is still cheap |
| `inductor-leakage` | A crystal or an analog input beside an open coil | A shielded coil when neither its name nor its catalog card says so. A note names it: look into the datasheet, and write `shielded` into its value |
| `cavity-resonance` | Never by itself | Its frequency next to a harmonic of a clock is a hint where to hold the probe |

**The script `plane-gaps`** walks along all tracks, so most of its findings on a dense board are slow lines: a button, a reset, a LED, a supply that is a track. Judge the clocks, the pairs, the switching nets, and the lines of ports, and among them those with the longest way around. A slow line counts when it leads to a connector outside or runs beside a fast one.

**A false alarm needs a reason that somebody can check**: the page of a datasheet, a measurement, or that the cable stays inside. "Known issue" is none. Write the reason into the report, or as a comment in `pcbcraft.yaml` where the line is skipped.

## PortImmunity

| Finding | Means | Next |
|---|---|---|
| The voltage behind the clamp is too high, and `way` is above about 2 nH | The copper is the problem, not the clamp | Move the clamp to its via, two vias at the pad, the track through the pad |
| Too high with a short way | The clamp is too weak or too far from the voltage of the chip | A clamp with a lower voltage at 16 A, a resistor behind it, more capacitance |
| Too high for only some nanoseconds | The chip may stand it, but nobody promises it | Resistor or bead between clamp and chip |
| "D1 takes less than 1 %" of the charge, also on a line that passes | Something behind the clamp conducts at a lower voltage and takes the pulse, or a large capacitor takes it up, which is good. The clamp does nothing | A clamp with a lower voltage, or a resistor between it and the chip. Look at the limit of the part that takes the charge |
| The current of the clamp is beyond `clamp_at` | The datasheet does not speak of this pulse. The line still passes or fails when that decides nothing | A larger one, when the current is far beyond. A clamp can also break, which no calculation here sees |
| "nobody knows", with `clamp_at` | Whether the limit holds depends on how the clamp goes on beyond its datasheet | A point at a larger current from the curve of the datasheet, such as the TLP curve, in `clamp` and `clamp_at`. Else a larger clamp |
| "nobody knows", with a range | Whether the limit holds depends on a value that somebody gave as a range | Find the value out, or change the circuit so that it holds in every case. Do not narrow the range to get a green line |
| `energy` too high at `surge` | The clamp dies, and usually becomes a short | A larger clamp, a fuse before it, a resistor when the line allows one |
| Below ground at the negative pulse | The clamp conducts forward: about −1 V to some volts | Compare with the absolute minimum of the chip. A diode against wrong polarity may take the pulse alone |
| The supply is too low for too long at `dip` | The controller resets | More capacitance behind a diode, a lower threshold. Or accept the restart: often allowed, when the user writes it down |
| "still rises" or "still falls when the calculation ends" | It ended too early. As a warning: it gets beyond the limit when it goes on. As a note on a line that passes: the number is not the highest one yet | Longer `time`, before the number goes into a report |
| Everything passes | With these values. The case, the firmware, and what jumps over are open | Ask for the worst case, then for the laboratory |

A line fails at a pin that the laboratory does not discharge into: see [tests](tests.md#from-the-port-to-the-events). It is a risk for the user of the product, and no failed test.

## FrequencyResponse

| Finding | Means | Next |
|---|---|---|
| Above 0 dB at some hundred kilohertz | The filter rings, and makes that frequency louder | A capacitor with ESR, or R and C in a row, beside the capacitor of the filter. `filter-damping` finds the values |
| Too little at the first harmonics | Coil or capacitor is too small, or lost its value under voltage | Look at `keeps` first |
| Too little above 10 MHz | The capacitor is a coil there: its `esl` | A small one closer to the coil. A bead in a row with the coil |
| A resonance where nothing switches | Harmless, until the converter goes into light load | Ask the datasheet of the converter for that frequency |
| Impedance of a supply too high in a band | Two capacitors ring against each other | One with more ESR, or a value between them |

## SpectrumLimits

| Finding | Means | Next |
|---|---|---|
| "is above the limit", failed | It is above also with the right detector | Find the source, first on the list below |
| "decides nothing: measure again there" | A peak trace above a limit for quasi-peak. No result, and no fail | Measure these frequencies with the detector of the limit |
| "no points there" | The trace ends before the limit, or is too coarse | Measure again. Do not shorten the limit |
| "it fits the 3rd harmonic of U3" | A hint | Switch U3 off, or change its load. When the peak moves, it is the source |
| Passed with less than the reserve | Another laboratory may see it above | Treat it as B |

**From a peak to its source.** Regular lines at the distance of one frequency: a clock or a converter, and the distance is its frequency. A broad hill: ringing, or noise of a rectifier. The same with the product off: the room. Gone without a certain cable: the current on this cable. Larger with the lid closed or open: a seam, or a cable that lies differently. More about it: [emc-design](../pcbcraft/knowledge/emc-design.md).

## RadioIntegration

| Finding | Means | Next |
|---|---|---|
| Copper in the area of the antenna | The antenna is off its frequency: less range, and unwanted emissions can rise. The papers of the module assume a free area | Draw the area on all layers, and fill the zones again |
| Too much radiated power | A better antenna, or a loss that is smaller than thought | Less power in the firmware, and a user cannot change it |
| Too close for exposure | An estimate for free space | A distance in the manual, less power, or an assessment by somebody who does this |
| "closer than half a wavelength" | No result: the estimate does not hold there | More distance, or the standard for low power, or for what is held or worn: [compliance-eu](../pcbcraft/knowledge/compliance-eu.md) |
| Two parts together take more than 100 % | Each keeps the limit alone. Together they do not, when they send at the same time | Ask the user whether they do. More distance, less power, or a firmware that lets only one send |
| "without `chains`" | The power counts as that of all outputs together | Look in the datasheet whether it means one output, and write `chains` |
| It asks for a gain or a power | An open point | The datasheet of the antenna, and the setting of the firmware |
| All passes | The sum is right. It is no measurement, and it does not say that the papers of the module cover this antenna | [Papers](laboratory.md#papers) |

## What to say

| Say | Not |
|---|---|
| "The calculation gives 24 V behind the clamp. The chip stands 22 V by its datasheet" | "ESD fails" |
| "No finding in the checks that ran. Three questions are open: …" | "EMC is fine" |
| "The trace stays 8 dB below the limit that you gave" | "It passes EN 55032" |
| "Nobody looked at the pairs, because Elmer is missing" | "The pairs have no problem" |
| "The laboratory decides that; the board side is prepared" | "It will pass" |

When the user asks for a chance, name what decides, and which of it is open. A percentage is your estimate: say that it is one, and what it stands on. pcbcraft does not calculate it.

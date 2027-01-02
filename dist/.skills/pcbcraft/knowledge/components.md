# Choosing components

**Read this when** a part is chosen, replaced, or reviewed. Search and stock: the `lcsc` skill.

**Ask or look up first:** highest voltage across the part including transients, RMS and peak current, temperature at the part, and whether the value has to be exact.

Compare a substitute by every property the circuit uses. Same value and package is not enough.

## Derating

| Part | Start value |
|---|---|
| Ceramic capacitor, voltage | Rating 1.5 to 2 × working voltage. That is for reliability. What keeps the *capacitance* is a larger package, see below |
| Aluminium electrolytic, voltage | 1.25 to 1.5 × |
| Tantalum with manganese dioxide | 2 ×, and never directly at a hot-pluggable input: it burns. Polymer types are more tolerant |
| MOSFET and diode, voltage | 1.5 × the highest voltage *including* ringing |
| Resistor, power | At most half of the rating. Also check its voltage limit: often 50 V for 0402, 75 V for 0603, 150 V for 0805 |
| Inductor, saturation current | Above the peak current *at the current limit* of the converter |
| Connector, contact current | At most 70 to 80 % of the rating, for each pin, warm |

## Ceramic capacitors

**Must: calculate with the capacitance that is left at the working voltage.** X5R and X7R lose capacitance with DC voltage, far more than most people expect. Capacitance in µF that is *left*, from the typical curves of one large maker at 25 °C. Other makers differ by some ten per cent:

| Part | 3.3 V | 5 V | 12 V | 24 V |
|---|---|---|---|---|
| 100 nF 0402 16 V X7R | 0.10 | 0.09 | 0.06 | – |
| 100 nF 0603 50 V X7R | 0.10 | 0.10 | 0.09 | 0.07 |
| 1 µF 0402 25 V | 0.7 | 0.55 | 0.2 | 0.1 |
| 1 µF 0805 50 V X7R | 1.0 | 1.0 | 0.85 | 0.6 |
| 4.7 µF 0402 10 V | 1.7 | 1.1 | – | – |
| 4.7 µF 0603 16 V | 3.3 | 2.4 | 0.9 | – |
| 4.7 µF 0805 25 V | 3.9 | 3.2 | 1.5 | 0.6 |
| 4.7 µF 1206 50 V | 4.7 | 4.6 | 3.7 | 2.3 |
| 10 µF 0402 6.3 V | 3.7 | 2.4 | – | – |
| 10 µF 0603 25 V | 6.6 | 4.7 | 1.8 | 0.7 |
| 10 µF 0805 25 V | 7.0 | 5.0 | 1.9 | 0.8 |
| 10 µF 1206 25 V or 50 V | 8.8 | 7.4 | 3.5 | 1.5 |
| 10 µF 1210 50 V X7R | 9.8 | 9.4 | 7.4 | 4.4 |
| 22 µF 0603 6.3 V | 9.7 | 6.4 | – | – |
| 22 µF 0805 25 V | 15 | 11 | 4.2 | 1.8 |
| 22 µF 1206 25 V | 17 | 14 | 5.7 | 2.4 |
| 22 µF 1210 25 V | 20 | 17 | 9 | 4 |
| 47 µF 1206 10 V | 27 | 18 | – | – |
| 100 µF 1206 6.3 V | 45 | 29 | – | – |

What follows from it:

- **At half the rated voltage most of these parts have already lost half or more.** "25 V rating at 12 V" is no protection: 10 µF 0805 leaves 1.9 µF.
- **Volume counts, not the rating.** 10 µF 1206 is the same with 25 V and 50 V. At 12 V a 10 µF leaves 1.9 µF in 0805, 3.5 in 1206, and 7.4 in 1210. From 0603 to 0805 nearly nothing is gained.
- A higher nominal value in the same package still gains, but little: 0805 at 12 V goes from 1.5 µF (4.7) to 1.9 µF (10).
- Above about 12 V, a 1210 or two 1206 replace a row of small parts, or take an electrolytic or polymer for the bulk and ceramics only for the fast part.
- For the exact part use its own curve. When you cannot get it, take the table and say that it is an assumption.
- A simulation of a hot plug or a surge takes the whole row as shares, `keeps`: 22 µF 0805 25 V is `{"0V": 1, "5V": 0.5, "12V": 0.19, "24V": 0.08}`. With the share at the working voltage alone the peak is too low.
- Subtract tolerance (10 to 20 %), temperature (15 % for X5R/X7R), and ageing (some per cent for each decade of hours).
- **Never Y5V or Z5U** for anything that matters.
- **C0G/NP0** for timing, filters, crystals, RF: no bias effect, no microphone effect.
- **Cracks:** ceramic parts of 1206 and larger break when the board bends, and then short the supply. Keep them 5 mm away from edges, V-cuts, screws, and connectors, parallel to the edge, or take types with soft termination.
- X5R and X7R work as microphones and as buzzers. Not in the signal path of audio.
- A change of manufacturer for a converter output capacitor is a change of the circuit. Compare the curves.

## Electrolytics

Life halves for every 10 °C more. At 105 °C/2000 h, a part held at 65 °C lasts about 32,000 hours. Check the ripple current rating. Low temperature multiplies ESR. Mark the polarity on the silkscreen, visible after assembly.

### Which kind for the bulk

| | Ceramic | Polymer | Aluminium, wet | Tantalum |
|---|---|---|---|---|
| ESR | 2 to 10 mΩ | 5 to 40 mΩ | 0.05 to 2 Ω, much more in frost | 0.1 to 1 Ω |
| Loses capacitance with voltage | Yes, see above | No | No | No |
| Damps a cable or filter | No | Little | **Yes** | Yes |
| Weak point | Cracks | Price, leakage | Life when hot, height | Burns after overvoltage or a hot plug |

Usual mix: ceramics for the edges, one aluminium or polymer part for energy and damping.

## Inductors

- **Two currents.** Saturation (inductance falls by 20 or 30 %, look which) and heating (40 °C rise). Both have to fit.
- **Ferrite cores saturate suddenly, metal-alloy cores gradually.** Alloy types forgive a peak and have more core loss at light load.
- **Shielded** by default. Unshielded or semi-shielded parts cost less and couple into everything within 15 mm.
- DC resistance decides the loss: I²R. 50 mΩ at 2 A is 0.2 W. Compare the highest values of the datasheets: a catalog has the typical one of one coil beside the highest of the next.

**Choosing one, in order:** L from the equation → package from the height allowed → saturation current above the current limit at 100 °C → heating current above the load → DC resistance for the loss → shielded. Then look at the *next smaller* value too: 6.8 instead of 10 µH in the same package has about a third less resistance and more saturation current, for somewhat more ripple.

## Resistors

- **Current sensing:** four terminals, or the Kelvin tracks of [grounding-noise](grounding-noise.md). 50 to 100 mV at full current is a good middle between loss and accuracy.
- **Pulses:** a thick-film chip stands many times its rating for some milliseconds, but the curve in the datasheet decides. For inrush and bleeding take pulse-rated or wire-wound types, or several in series. For a snubber take a pulse-rated chip, never wire-wound: its inductance undoes the snubber.
- **Divider for accuracy:** 0.1 % with 25 ppm/°C costs little today. Two 1 % resistors can shift the ratio by up to 2 %.
- **0 Ω links have a current limit:** about 1 A for 0402 and 0603, 2 A for 0805 and 1206, and up to 50 mΩ. Not in a 5 A path.
- Large values: above 1 MΩ dirt and moisture set the value, see [grounding-noise](grounding-noise.md).

## Ferrite beads

- "600 Ω at 100 MHz" is one point of a curve. Look at the curve at the frequency that is the problem, and at the curve *with DC current*: at half the rated current many beads have lost most of their effect.
- A bead for a data line may only be as large as the signal allows. For a supply take the lowest DC resistance that gives enough impedance.

## Diodes and transistors

- **Schottky** for rectifying below about 40 V. Leakage grows with temperature and can heat the part until it fails: check it at 100 °C.
- A normal silicon rectifier such as the 1N4007 class is too slow for a converter or a DCC signal. Take a fast or a Schottky type.
- **MOSFET as a switch:** the on-resistance must be given at *your* gate voltage. A part specified at 10 V does not switch properly at 3.3 V; the threshold voltage says only where it begins to conduct. Gate resistor to the source, 10 to 100 kΩ, so that it is off while the controller starts.
- Loss when on is I²·R(on) at temperature, about 1.5 × the 25 °C value. Loss when switching is about ½·V·I·(t_rise + t_fall)·f.
- **Safe operating area** when the MOSFET works in between, as in inrush limiters. Many modern parts fail there far below their current rating.

**Small transistors for usual jobs, start values:**

| Job | Take |
|---|---|
| LED or signal from 3.3 V logic, below 200 mA | N-MOSFET SOT-23, 30 V, on-resistance given at 2.5 V |
| Relay or solenoid 12 to 24 V, below 1 A | N-MOSFET 60 V, on-resistance given at 2.5 V for 3.3 V logic, at 4.5 V for 5 V logic, freewheel diode |
| Switching a 3.3 to 5 V rail | P-MOSFET 20 V given at 2.5 V, or a load switch with soft start. A 5 V rail from 3.3 V logic: with a small N-MOSFET at the gate, or it never turns off |
| Switching a 12 to 24 V rail | P-MOSFET 40 to 60 V with N-MOSFET and divider at the gate, or an e-fuse |
| Output of a 1.8 V controller | Given at 1.5 or 1.8 V. Few are |

## Clamps (TVS)

1. Working voltage at or above the highest normal voltage, with tolerance: 5 V line → 5 V, 24 V supply that may reach 28 V → 28 V or more.
2. **Clamping voltage at the pulse current** below what the protected part survives. The breakdown voltage says little: a "24 V" part clamps near 39 V, a "28 V" part near 45 V. The converter behind them needs more than 40 V or 60 V.
3. Pulse power for the test: 400 to 600 W types (SMA, SMB) for supply lines, small arrays for ESD on signals.
4. Capacitance: under 1 pF for USB 480 Mbps, under 3 to 5 pF for Ethernet or 12 Mbps USB, up to 100 pF for slow inputs.
5. Bidirectional when the line goes negative.

## Regulators and logic

- Absolute maximum ratings are not working conditions. Look at the recommended range.
- Inputs that see a voltage while the chip is off feed current through its protection diodes and can keep it half alive. Look for "Ioff" or "power-off protection", or add 1 to 10 kΩ in series.
- Open inputs of CMOS logic get a level.
- Dropout, quiescent current, and stability with ceramic capacitors: [power-converters](power-converters.md).

## Crystals

Load capacitance, ESR, drive level, and tolerance have to fit the chip: [interfaces](interfaces.md).

## Connectors

- Locking when there is vibration or a cable that is pulled.
- Mounting pegs or through-hole tabs on every connector that a user touches. Surface-mounted ones without them come off.
- Pins that prevent wrong insertion. Two equal connectors with different voltages side by side will be exchanged.
- More ground pins than one. For fast or long cables, one ground for one or two signals.
- Gold with gold, tin with tin.

## Stock and second source

- **Default: two sources for each part, or a reason.** Passive parts, transistors, and TVS usually have pin-compatible ones. Controllers, converters, and modules do not: check their stock and their life-cycle state before the layout.
- Parts marked as basic at an assembly service save a loading fee, but a basic part that does not fit is not cheap.
- Pin-compatible is not equal. SOT-23 transistors and regulators exist with different pin orders under similar names.
- Record in the schematic what a value has to fulfil ("10 µF, 50 V, X7R, 1210, at least 6 µF at 12 V"). A buyer then replaces it correctly.

**What to compare in a substitute**, besides value and package:

| Part | Compare |
|---|---|
| Ceramic capacitor | Dielectric, voltage, *curve under bias*, height |
| Electrolytic | Ripple current, ESR, hours at temperature, diameter and pitch |
| Inductor | Both currents, resistance, shielding, footprint, winding start |
| Bead | Curve of impedance with current, resistance |
| Diode | Voltage, current, leakage when hot, recovery, capacitance |
| MOSFET | Pin order, on-resistance at your gate voltage, gate limit, charge, safe area |
| Regulator | Pin order, output accuracy, dropout, stability window, enable polarity, reverse current |
| Clamp | Working and *clamping* voltage, capacitance, one or two directions |
| Crystal | Load capacitance, ESR, tolerance over temperature |
| Connector | Mating part, pin 1 side, height, current of each contact |
| Logic, level shifter | Input thresholds at your supply, behaviour without supply |

## Check it with pcbcraft

- `components_sync`, then `components_show` for the catalog values, `parts_search` and `parts_alternatives` for substitutes, `parts_download_datasheet` for the curves.
- `VoltageRating` (default: twice the voltage), `ResistorPower`, `CatalogValue`, `PartAvailability`.
- Not measured: bias loss, saturation, gate voltage, clamping voltage, pin order of a substitute.

## Usual mistakes

- 22 µF 0603 6.3 V at the output of a 5 V converter: 6 µF in reality.
- "Rated twice the voltage, so it keeps its value."
- A MOSFET chosen by its "2 V threshold" for a 3.3 V output.
- The clamp chosen, the converter behind it not rated for the clamping voltage.
- A substitute with the same package and value but another ripple current, ESR, or tolerance.

# Choosing components

**Read this when** a part is chosen, replaced, or reviewed. Search and stock: the `lcsc` skill.

**Ask or look up first:** highest voltage across the part including transients, RMS and peak current, temperature at the part, and whether the value has to be exact.

Compare a substitute by every property the circuit uses. Same value and package is not enough.

## Derating

| Part | Start value |
|---|---|
| Ceramic capacitor, voltage | Rating at least 2 × working voltage, because of capacitance rather than breakdown |
| Aluminium electrolytic, voltage | 1.25 to 1.5 × |
| Tantalum with manganese dioxide | 2 ×, and never directly at a hot-pluggable input: it burns. Polymer types are more tolerant |
| MOSFET and diode, voltage | 1.5 × the highest voltage *including* ringing |
| Resistor, power | At most half of the rating. Also check its voltage limit: often 50 V for 0402, 75 V for 0603, 150 V for 0805 |
| Inductor, saturation current | Above the peak current *at the current limit* of the converter |
| Connector, contact current | At most 70 to 80 % of the rating, for each pin, warm |

## Ceramic capacitors

**Must: calculate with the capacitance that is left at the working voltage.** X5R and X7R lose capacitance with DC voltage. The loss depends on package and rating, and hardly on the letters X5R or X7R.

What a "10 µF" X5R part is worth at a voltage near its rating, order of magnitude:

| Package | Left of 10 µF |
|---|---|
| 0402 | 1 to 2 µF |
| 0603 | 2 to 4 µF |
| 0805 | 4 to 7 µF |
| 1206 | 7 to 9 µF |

- These are typical figures, not data. The manufacturer's bias curve for the exact part number decides. When you cannot get it, take the bigger package, or a rating of twice the voltage, and say that it is an assumption.
- Subtract tolerance (10 to 20 %), temperature (15 % for X5R/X7R), and ageing (some per cent for each decade of hours).
- **Never Y5V or Z5U** for anything that matters.
- **C0G/NP0** for timing, filters, crystals, RF: no bias effect, no microphone effect.
- **Cracks:** ceramic parts of 1206 and larger break when the board bends, and then short the supply. Keep them 5 mm away from edges, V-cuts, screws, and connectors, parallel to the edge, or take types with soft termination.
- X5R and X7R work as microphones and as buzzers. Not in the signal path of audio.
- A change of manufacturer for a converter output capacitor is a change of the circuit. Compare the curves.

## Electrolytics

Life halves for every 10 °C more. At 105 °C/2000 h, a part held at 65 °C lasts about 32,000 hours. Check the ripple current rating. Low temperature multiplies ESR. Mark the polarity on the silkscreen, visible after assembly.

## Inductors

- **Two currents.** Saturation (inductance falls by 20 or 30 %, look which) and heating (40 °C rise). Both have to fit.
- **Ferrite cores saturate suddenly, metal-alloy cores gradually.** Alloy types forgive a peak and have more core loss at light load.
- **Shielded** by default. Unshielded or semi-shielded parts cost less and couple into everything within 15 mm.
- DC resistance decides the loss: I²R. 50 mΩ at 2 A is 0.2 W.

## Ferrite beads

- "600 Ω at 100 MHz" is one point of a curve. Look at the curve at the frequency that is the problem, and at the curve *with DC current*: at half the rated current many beads have lost most of their effect.
- A bead for a data line may only be as large as the signal allows. For a supply take the lowest DC resistance that gives enough impedance.

## Diodes and transistors

- **Schottky** for rectifying below about 40 V. Leakage grows with temperature and can heat the part until it fails: check it at 100 °C.
- A normal silicon rectifier such as the 1N4007 class is too slow for a converter or a DCC signal. Take a fast or a Schottky type.
- **MOSFET as a switch:** the on-resistance must be given at *your* gate voltage. A part specified at 10 V does not switch properly at 3.3 V; the threshold voltage says only where it begins to conduct. Gate resistor to the source, 10 to 100 kΩ, so that it is off while the controller starts.
- Loss when on is I²·R(on) at temperature, about 1.5 × the 25 °C value. Loss when switching is about ½·V·I·(t_rise + t_fall)·f.
- **Safe operating area** when the MOSFET works in between, as in inrush limiters. Many modern parts fail there far below their current rating.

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
- Record in the schematic what a value has to fulfil ("10 µF, 25 V, X7R, 1206, at least 5 µF at 12 V"). A buyer then replaces it correctly.

## Check it with pcbcraft

- `components_sync`, then `components_show` for the catalog values, `parts_search` and `parts_alternatives` for substitutes, `parts_download_datasheet` for the curves.
- `VoltageRating` (default: twice the voltage), `ResistorPower`, `CatalogValue`, `PartAvailability`.
- Not measured: bias loss, saturation, gate voltage, clamping voltage, pin order of a substitute.

## Usual mistakes

- 22 µF 0603 6.3 V at the output of a 5 V converter: 5 µF in reality.
- A MOSFET chosen by its "2 V threshold" for a 3.3 V output.
- The clamp chosen, the converter behind it not rated for the clamping voltage.
- A substitute with the same package and value but another ripple current, ESR, or tolerance.

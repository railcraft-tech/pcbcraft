# Power input

**Read this when** anything sits between the supply connector and the first converter: fuse, polarity, clamp, inrush, filter, several sources.

**Ask or look up first:** source and its current limit, highest voltage including mistakes (a 24 V adapter in a 12 V jack), hot plugging, cable length, and the total input capacitance.

## Order of the parts

**Default:** connector → fuse → clamp → reverse polarity → inrush or e-fuse → filter → bulk → converter.

The clamp sits *behind* the fuse, so that a lasting overvoltage or, with a one-directional clamp, a reversed supply blows the fuse. All of it at the connector, in a line, so that the clean side does not run back past the dirty one.

## What the source really delivers

| Source | Count with | Clamp, working voltage | Converter and MOSFET, at least |
|---|---|---|---|
| USB 5 V | 4.4 to 5.5 V, 10 V at plugging in | 5.5 to 6 V, which clamps at about 10 V | 10 V, better more. A pin for 6.5 V needs an overvoltage switch in front |
| USB with negotiation, up to 20 V | 21 V, 30 V and more at plugging in | 22 to 24 V | 40 V |
| 12 V adapter | 11 to 13 V, 24 V at plugging in, a wrong 19 or 24 V adapter | 15 V, or 26 V when it has to survive a wrong adapter | 28 V, or 45 V |
| 24 V industrial | 19 to 30 V, surge on long cables | 30 to 33 V | 60 V |
| 12 V vehicle | 6 V when starting, 16 V, 24 V jump start for a minute, 35 V load dump with suppression for some 100 ms | 33 V (53 V when clamping). With less it conducts during the whole load dump and burns | 60 V |
| Power over Ethernet | 37 to 57 V | 58 V | 100 V |
| Track of a model railway | [dcc-electrical](dcc-electrical.md) | 26 to 28 V | 50 to 60 V |

*Example, 12 V and 2 A from an adapter:* fuse 3 A slow in 1206 → clamp SMB with 15 V working voltage (24 V when clamping) → P-MOSFET 40 V, 20 mΩ, 100 kΩ from gate to ground, 12 V Zener from source to gate → 2.2 µH → two 10 µF 1206 50 V and 47 µF 35 V electrolytic → converter for 28 V or more.

## Fuse

- Rated at about 1.3 to 1.5 × the continuous current, at temperature. The voltage rating at least that of the supply, and a breaking capacity above what the source can give: a Li-ion pack gives hundreds of amperes.
- Slow type when there is inrush. Compare its I²t with that of the inrush: at least 2 to 5 × for many starts.
- **Resettable (PTC) fuse:** trips at about 2 × the hold current, and only after seconds. Hold current falls to about 60 % at 60 °C. It has noticeable resistance, higher after the first trip. Good for a short circuit in a cable, bad as protection of a chip.
- **E-fuse** or load switch: microseconds, adjustable, with soft start. The default choice above 1 A or for outputs that a user can short.

## Reverse polarity

| Solution | Loss at 2 A | Use |
|---|---|---|
| Schottky in series | 0.8 to 1 W | Below about 0.5 A |
| P-MOSFET in the plus line | R(on) · I² , 80 mW with 20 mΩ | Default from 0.5 to 5 A |
| Ideal-diode controller with N-MOSFET | Less | Above, or when reverse *current* must be blocked fast |
| Clamp behind the fuse | None | Only with a fuse that blows quickly |

P-MOSFET: **drain to the input, source to the load**, gate through 10 to 100 kΩ to ground. When the supply can exceed the gate limit (often 20 V, sometimes 12 or 8 V), a Zener with cathode at the source and anode at the gate, its voltage with tolerance below that limit. It does not block reverse current when VIN falls.

## Hot plugging and overshoot

A cable is an inductance, a ceramic capacitor has no loss. Plugging in 12 V can give **twice the voltage**, for microseconds, and more when the capacitor loses capacitance on the way up. This kills many 16 V and 18 V parts.

- Damp it: electrolytic of 47 to 100 µF with 0.1 to 1 Ω ESR in parallel to the ceramics, at least 4 × their capacitance. Often the cheapest protection.
- Or a clamp, with the converter rated above the *clamping* voltage.
- Rating of all parts on this node: at least 1.5 × the nominal supply, 2 × without damping.

## Inrush

I = C · dV/dt. 1000 µF from 12 V through 0.1 Ω peaks near 100 A: it welds contacts, trips adapters, and pulls the other devices on the supply down.

- **MOSFET with RC at the gate:** P-type with **source to the input, drain to the load**, the opposite of the polarity protection. One transistor cannot do both. Slow start with C_gate from gate to *drain*. During the start the MOSFET takes the energy ½ C V². Check the safe operating area.
  *Example:* 470 µF to 12 V in 5 ms draws 1.1 A. The MOSFET sees 13 W at the beginning and takes 34 mJ in all. The safe-area curve at 10 ms has to permit 12 V and 1.1 A; many small ones do not.
- Load switch or e-fuse with adjustable slew rate: simpler.
- NTC resistor: only for mains supplies and long pauses. Warm, it limits nothing.
- USB: at most 10 µF directly at VBUS: [usb](usb.md). DCC: [dcc-electrical](dcc-electrical.md).
- Release the load after the capacitors are charged, not during it.

## Clamp and surge

- Position directly at the connector, behind the fuse. Ground side with several vias to the plane.
- Supply lines from a vehicle or an industrial cabinet have much more energy than ESD: a clamp of 600 W and more, and a converter with 60 V input. For a vehicle use the pulses of ISO 7637-2 and ISO 16750-2 as the requirement.
- 100 nF beside the connector for ESD and radio frequencies, with a rating of 50 V or more.

## Input filter

Needed when the supply cable is longer than about 3 m, when a mains adapter is sold with the device, or when conducted emission fails. Prepare the place in any product and fit a 0 Ω link instead of the inductor.

**Form:** C (connector side) – L – C (converter side) = π filter.

1. **How much attenuation?** Measured excess, or estimate: with input ripple V_pp at the converter, needed dB = 20·log(V_pp / 1 µV) − limit in dBµV.
2. **Corner frequency:** the filter falls by 40 dB for each decade. 40 dB at 400 kHz needs a corner at 40 kHz: 4.7 µH with 4.7 µF gives 34 kHz. *With the capacitance under bias.*
3. **Start values:** L 1 to 10 µH, saturation above the input peak current; ceramic 4.7 to 10 µF on both sides.
4. **Must: damp it.** A converter behaves like a negative resistance: with an undamped filter it can oscillate. Condition: output impedance of the filter well below the input impedance of the converter, VIN² / P, at the lowest VIN. Cure: electrolytic or polymer capacitor on the *converter* side, at least 4 × the ceramic value C there under bias, ESR about √(L/C).
   *Example:* 2.2 µH and 10 µF nominal, 5 µF left: corner 48 kHz, 40 dB at 500 kHz, √(L/C) = 0.66 Ω. Damping: 22 to 47 µF electrolytic with 0.5 to 1 Ω.
5. Above about 30 MHz a ferrite bead in series does more than the inductor. The inductor is a capacitor above its self-resonance.

**Layout:** ground plane stays whole under a π filter. Input and output of the filter on opposite ends, not side by side. The filter away from the converter's inductor, otherwise its field jumps over the filter. **Under a common-mode choke no copper on any layer.**

**Common-mode choke** on the supply line when the noise is common on both wires, which is the usual case above 5 to 10 MHz. Both conductors through one core, behind it no ground connection back to the dirty side.

## Several sources

- USB and external supply, battery and adapter: **never connect them directly.** Without a separation the 12 V side feeds the USB port of a computer.
- Two Schottky diodes for small currents, two ideal diodes or a power multiplexer otherwise. Note that a single MOSFET conducts backwards through its body diode: blocking both ways needs two, back to back.
- Decide which source wins, and what happens when both are there or one disappears under load: is the hold-up capacitor sufficient for the change? C = 2 · P · t / (V1² − V2²). 6 W for 10 ms from 12 V down to 8 V: 1500 µF.
- **Common trap:** the serial adapter or programmer is a source as well. Its 3.3 V or 5 V pin stays open, or it goes through a diode.

## Sequencing and brown-out

- Supervisor or enable divider that stops everything below the minimum. A supply that sags slowly is the case that corrupts flash memory.
- **Undervoltage lockout with an enable divider**, about 10 to 20 % below the lowest normal input: see the example in [power-converters](power-converters.md).
- Early warning: a divider at the input to a comparator or ADC pin tells the controller that the supply falls. With 470 µF at 12 V and 1 W it has some 15 ms to save its state.
- Outputs of powered chips into unpowered ones: 1 to 10 kΩ in series, or chips with power-off protection.
- Bleeder resistor across big capacitors, so that off is off: 1000 µF with 10 kΩ needs 30 s for three time constants. Above about 60 V DC this is a question of safety.

## Try it on the first board

1. Reversed supply with a current limit of 100 mA: behind the protection there is no voltage, and nothing gets warm. A clamp for one direction in front of it conducts, so the supply sits at its limit below about 1 V. That is how it opens the fuse.
2. Hot plug twenty times with the longest cable, oscilloscope at the converter input: the peak stays below 80 % of the lowest rating.
3. Short circuit at the output, then at the input behind the fuse: what opens, and does the track survive?
4. Input slowly from zero to the maximum and back: one clean start, one clean stop.
5. Every combination of two sources, plugged in and out under load. Measure the voltage at the source that is *off*.

## Check it with pcbcraft

- `geometry_get_distance_between`: clamp to connector, filter to connector.
- `esd-path`: distance of a clamp and its way to ground in mm. It does not judge the order of parts on a supply. `io-filtering`: whether a connector has a filter or clamp at all.
- `VoltageRating` with the *highest* voltage of the rail, not the nominal one.
- `Simulation` keeps a peak, the time above a level, and the energy in a clamp; `FrequencyResponse` keeps what the filter does.
- `Divider` for enable and undervoltage thresholds, `TimeConstant` for soft start.
- [hot-plug](../scripts/hot-plug.rhai): the peak when the supply is plugged in, with and without a damping capacitor. Its arguments for the fuse and the clamp add what stands between the connector and the chip. [inrush](../scripts/inrush.rhai): the current, I²t for the fuse, and the energy in the MOSFET of a soft start. [filter-damping](../scripts/filter-damping.rhai): whether the filter stays well below the input impedance of the converter. [emi-filter](../scripts/emi-filter.rhai): what it does to the noise on the cable, and where it makes it worse. Give these two the resistance of a fuse or a transistor between filter and converter, or they leave out the capacitors behind it. All four simulate and need ngspice. The first one guesses how a ceramic loses capacitance with the voltage: give it the points of the real curve, and the others the share at the working voltage.
- Not measured: the safe operating area of the MOSFET, a clamp at the input.

## Usual mistakes

- P-MOSFET drawn with source and drain exchanged: the body diode conducts and protection is gone.
- Only ceramics at a hot-plugged 24 V input.
- Filter inductor beside the converter inductor, both unshielded.
- The clamp of 24 V nominal behind which a 30 V converter dies.
- A fuse that is larger than what the tracks survive.

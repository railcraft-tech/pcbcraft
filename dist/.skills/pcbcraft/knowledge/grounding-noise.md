# Grounding and noise

**Read this when** a signal is noisy, an ADC, audio, or sensor part is placed, or decoupling is planned. Radiated noise and cables are in [emc-design](emc-design.md).

**Ask or look up first:** the smallest signal that matters (one step of a 12-bit ADC at 3.3 V is 0.8 mV, of a 16-bit one 50 µV), its bandwidth, and what switches at the same time.

## How noise gets in

Find the path first. Each has its own cure, and the wrong cure does nothing.

| Path | Sign of it | Cure |
|---|---|---|
| Shared conductor: two currents in one piece of copper | Noise follows the load current; relay or motor moves the reading | Separate the paths, thicker copper, Kelvin sensing |
| Electric field, from a node with fast voltage | High-impedance node, disturbance looks like spikes | Distance, ground between, lower impedance, smaller switch node |
| Magnetic field, from a loop with fast current | Low impedance does not help, depends on the turn of the part | Smaller loops on both sides, distance, shielded inductor |
| Through the supply | All channels at once | Decoupling, filter, separate regulator |

Work in this order: **reduce the source, then the coupling, then the victim.** A shielded inductor costs less than a shield can.

## Ground

- **Must: one solid ground plane for the whole board.** Do not split analog and digital ground. Placement does the separating: noisy blocks near the supply entry, quiet ones where no noisy current passes. A split forces every crossing signal into a big loop, which is worse than the noise it was meant to stop.
- **AGND and DGND pins of a converter chip both go to that plane, directly at the chip.** The names say what is inside the chip, not where the pins belong.
- Exception: a power converter or charger whose datasheet joins AGND and PGND at its pad. Make that small local AGND area on the top layer and join it at the one point shown.
- **Currents take the short way at low frequency too.** Do not place a precision part between a motor connector and the supply connector. 1 A through a 1 mm wide, 10 mm long track of 35 µm copper drops 5 mV.
- Isolation is a different matter: with an isolated interface the two grounds have no copper in common on any layer, and the gap is kept free.

## Decoupling

Each chip takes its fast current from the nearest capacitor. What counts is the inductance of the loop from pin to capacitor to ground and back, not the capacitance.

1. **Must: one ceramic capacitor for each supply pin.** Default 100 nF 0402, or 0603 when soldered by hand. The value that the datasheet gives comes first.
2. **One value.** Take the largest value that comes in the smallest package you can assemble. A ladder of 100 nF, 10 nF, and 1 nF in the same package has the same inductance three times and rings between the values. Exception: RF chips whose datasheet asks for it.
3. **Bulk:** one 4.7 to 10 µF ceramic for each chip or group of chips on the rail, and one at each point where power enters. Count what is left at the working voltage: [components](components.md).
4. **Placement:** on the side of the chip, at the pin, **under 2 mm**, at most 5 mm.
5. **Vias:** ground via at the pad of the capacitor, on its side, track not longer than 0.5 mm and as wide as the pad. Two vias are better than one.
6. **Order on two layers:** supply track → capacitor → pin. On four layers pin and capacitor may both go straight to the planes.
7. A capacitor on the back below a BGA or QFN is fine when the vias are short.

**Numbers behind it.** A 0402 capacitor with short vias has a loop of about 1 nH, with 5 mm of track about 5 nH. With 1 nH, 100 nF is lowest at 16 MHz, 1 µF at 5 MHz, 10 µF at 1.6 MHz. *Above* that all three are the same inductance: 0.6 Ω at 100 MHz. So near a fast chip several capacitors side by side help, and a different value does not. Above some 100 MHz only the capacitance inside the chip works, and nothing on the board repairs it.

**How low must the supply be?** Allowed ripple divided by the current step: 3 % of 3.3 V at a step of 0.5 A is 0.2 Ω. Up to about 20 MHz the bulk and ceramic capacitors reach that easily. That is why "one at each pin and a few 10 µF" is enough for most boards.

## Filtering a quiet supply

For an analog, PLL, or reference pin: ferrite bead or 1 to 10 Ω in series, then 1 to 10 µF at the pin.

- **A resistor is the safer choice below about 20 mA.** It damps. Check the drop: 10 mA in 10 Ω is 0.1 V.
- **A ferrite with a ceramic capacitor can resonate** at some 100 kHz to a few MHz and amplify converter ripple. Damp it with 10 to 100 µF with 0.1 to 1 Ω ESR in parallel, or 1 Ω in series.
  *Example:* a bead of about 1 µH at low current with 5 µF resonates at 70 kHz with √(L/C) = 0.45 Ω. Any resistance below that is too little damping: 0.5 to 1 Ω in series cures it, or 22 µF with that ESR beside it.
- Never put a bead in the ground.
- An LDO after a buck removes ripple below roughly 100 kHz to 1 MHz. Above that, only the capacitors and the layout help. Look at the rejection curve at the switching frequency.

## ADC and sensors

- **Reference first.** Noise on the reference is noise on every result. Own capacitor directly at the pin, no other load. A supply voltage used as the reference is only good for ratiometric sensors, such as a potentiometer or an NTC divider fed from the same voltage.
- **RC at the input:** 100 Ω to 1 kΩ and 1 to 10 nF directly at the pin. The capacitor also feeds the sampling switch: at least 100 times the sampling capacitance. The source resistance must be below what the datasheet allows, otherwise the reading depends on the channel measured before.
  *Example:* 1 kΩ and 10 nF is 16 kHz. To settle within half a step of 12 bits takes 9 time constants, 90 µs: too slow when the channels are switched at 100 kHz, fine at 1 kHz.
- **Must: limit the bandwidth below half the sampling rate** before sampling. Later averaging does not remove what has folded down.
- Sample when nothing switches: ADC timer in step with the PWM, radio quiet. ADCs inside Wi-Fi chips are noisy while transmitting.
- **Treat the sampling clock as an analog signal.** 50 ps jitter limits a 100 kHz input to about 90 dB.
- Keep digital outputs of the converter short, with 33 to 100 Ω in series, so that their charge does not return through the analog part.

### What the sensor asks for

| Sensor | Signal | Do this |
|---|---|---|
| NTC, potentiometer | Ratio of the supply | Feed it from the ADC reference. 10 nF to 100 nF at the pin. Little current, or the NTC warms itself |
| Thermocouple | 40 µV/°C | Chip made for it, both wires alike, 100 Ω and 10 nF in each, cold junction at the connector *away from heat* |
| Load cell, bridge | 1 to 3 mV for each volt of supply | Four or six wires, reference = bridge supply, 24-bit converter at 10 to 80 values per second, which also removes 50 Hz |
| Microphone, analog | Some mV | Quiet bias, differential to the codec |
| Hall or magnetic angle sensor | Field | 10 mm and more from motor wires, inductors, and *steel screws* |
| Current shunt | 50 to 100 mV | Kelvin, next section |
| Industrial 4 to 20 mA | Current | 150 Ω gives 0.6 to 3.0 V, clamp and 1 kΩ to the pin, resistor for 24 V in case of a fault |
| Long wires in general | 50 Hz and radio | Twisted pair, RC at the board, average over 20 ms |

## Current sensing

- **Kelvin connection:** two tracks from the inside of the shunt pads, as a pair, straight to the amplifier. Load current must not share a millimetre with them: four squares of 35 µm copper are 2 mΩ, which is 20 % of a 10 mΩ shunt.
- Filter at the amplifier, not at the shunt. With 10 to 100 Ω in *both* lines, equal values.
- Low-side shunt: simple, but the ground of the load moves. High-side: needs an amplifier for the full voltage. In-phase motor sensing: needs one that rejects PWM edges.

## Op-amps and high impedance

- Feedback and input resistors directly at the inverting input. That node is the most sensitive: keep it a few millimetres short.
- For amplifiers above about 50 MHz, remove the plane below the inverting input and the output pin. 1 pF there can cause oscillation.
- A capacitive load (cable, ADC input): 10 to 100 Ω between output and load.
- Unused amplifiers: follower with the input at mid-supply, not open.
- **Above about 1 MΩ, leakage matters.** 10 nA into 10 MΩ is 0.1 V, and flux residue or moisture gives more. Ring of copper around the node, without solder mask, driven to the **same voltage** (the other input or the follower output), on both sides of the board for wired parts. Clean the board.

**Zero-drift or not?** Slow signals below some 100 Hz: zero-drift amplifier. Audio and fast signals: a normal low-noise type, because the chopping frequency appears in the signal. High source resistance: input current counts more than offset. The output of a "rail-to-rail" amplifier still stops 20 to 100 mV before the rail: a 0 V signal needs a small negative supply or a raised zero.

## Audio

- Outputs of a class-D amplifier are switch nodes. Short, together, far from microphones and antenna. Filter or bead at the terminals when the wire is longer than some centimetres.
- Speaker current goes back to the bulk capacitor of the amplifier, not through the ground of the codec.
- Microphone: own filtered bias, tracks as a pair, away from the antenna. The burst rate of a radio falls into the audible range.
- A pop at power-up: keep the amplifier in shutdown with a resistor until supply and codec are stable.

## Wires leaving the board

Ground loops through two supplies or a USB cable cause hum. Cures, in order: one supply, differential signals, isolation. Twist signal with its own return.

## Find the noise

1. **Is it the signal or the ADC?** Input shorted at the *pin*: what remains is the converter and its reference.
2. **Input shorted at the sensor end:** what is added comes in along the line.
3. Switch off radio, converter, motor, display in turn, or run the converter from a laboratory supply.
4. Look at the period: 20 ms is mains, the PWM period is a motor or LED, bursts of some ms are a radio, 1 to 30 kHz can be a converter that skips pulses.
5. Move the wire, turn the inductor by 90° (on a wire), hold a finger on the node: large change with the finger means high impedance.
6. Repair the path that the test showed, then measure again. Write the numbers as rms and peak to peak, with the bandwidth.

## Check it with pcbcraft

- `decoupling`: distance from the supply pin to the capacitor and presence of vias. Its limits are looser than the goal above. It judges parts whose reference is `U` or `IC` only.
- `ground-plane`: fill, islands, split ground nets. `inductor-leakage`: unshielded inductor near crystal, ADC, op-amp.
- [cap-loops](../scripts/cap-loops.rhai) with the chip lists for every pair of nets the way from pin to capacitor and back, and the vias at the capacitor. Goal: below 4 mm in all, two vias.
- `net_dump` for the length of a sense line.
- `Divider` and `TimeConstant` for filters and dividers.
- A ferrite bead with its capacitors: a script can simulate the resonance, see the pcbcraft-scripting skill.
- Not measured: bias loss of capacitors, shared currents in the plane.

## Usual mistakes

- A split ground "because of the ADC", with SPI crossing the gap.
- All decoupling capacitors of a chip in a neat row on one side of it.
- A noisy reading averaged in firmware, although the reference is the noisy part.
- A guard ring tied to ground around a node at 2 V: it adds the leakage it should stop.

# Current and heat

**Read this when** a path carries more than about 1 A, a part gets warm, or a motor, LED, relay, or heater is driven.

**Ask or look up first:** RMS and peak current and duration, highest ambient temperature *inside the case*, allowed temperature of the part, copper weight of each layer.

## Track width

Width in mm for a temperature rise of 10 °C (20 °C in brackets), 35 µm copper, still air. **Start values**; they come from the usual conservative curves and hold for a single track.

| Current | Outer layer, 35 µm | Inner layer, 35 µm | Inner layer, 15 µm |
|---|---|---|---|
| 0.5 A | 0.12 (0.08) | 0.30 (0.20) | 0.69 (0.46) |
| 1 A | 0.30 (0.20) | 0.78 (0.51) | 1.8 (1.2) |
| 2 A | 0.78 (0.51) | 2.0 (1.3) | 4.7 (3.1) |
| 3 A | 1.4 (0.90) | 3.6 (2.3) | 8.2 (5.4) |
| 5 A | 2.8 (1.8) | 7.2 (4.7) | 17 (11) |
| 10 A | 7.2 (4.7) | 19 (12) | 43 (28) |

- Half the width with 70 µm copper. With a plane 0.2 mm below, tracks run cooler than this.
- **Default: areas, not tracks, above about 2 A.** The table is a minimum.
- A short neck at a pad may be narrower: up to about 5 mm long, at half the width.
- The current that counts for heat is RMS. A motor of 1 A nominal starts with 5 to 10 A: the copper survives seconds, the transistor and the fuse may not.

## Voltage drop

Often the harder limit. Resistance of 35 µm copper at 25 °C is **0.5 mΩ for each square**: length divided by width. +40 % at 125 °C.

| Width | Resistance for 10 mm |
|---|---|
| 0.25 mm | 20 mΩ |
| 0.5 mm | 9.8 mΩ |
| 1 mm | 4.9 mΩ |
| 2 mm | 2.5 mΩ |

3 A through 50 mm of 1 mm track: 75 mV and 0.2 W, *and the same again in the return*.

## Vias

| Drill | Resistance, 1.6 mm board, 20 µm plating | Current, start value |
|---|---|---|
| 0.2 mm | 2.0 mΩ | 0.7 A |
| 0.3 mm | 1.4 mΩ | 1 A |
| 0.4 mm | 1.0 mΩ | 1.3 A |
| 0.5 mm | 0.85 mΩ | 1.6 A |

A via takes the temperature of the copper around it, so a good area makes it safer. Spread vias over the area: in a row, the first ones carry most of the current. Use one more than calculated.

## Heat out of a part

Loss P in W, thermal resistance θ in °C/W: T(junction) = T(ambient) + P · θ. Start values on boards:

| Package | On minimum copper | On 4 layers with thermal vias or 6 cm² copper |
|---|---|---|
| SOT-23 | 250 to 350 | 150 to 200 |
| SOIC-8 | 150 | 80 to 100 |
| SOIC-8 or QFN with exposed pad | not allowed | 35 to 50 |
| SOT-223 | 130 | 50 to 65 |
| DPAK | 90 | 30 to 50 |

- **Goal: below 100 to 110 °C at the junction** in the worst case, not the 125 or 150 °C of the datasheet. Life and margin.
- Rule for the first look: **1 W needs about 10 to 15 cm² of copper** for 40 °C rise on a board that hangs free. In a closed plastic case, count with much more, or with a temperature inside that is 10 to 25 °C higher.
- The θ in the datasheet holds for the test board described there, often four layers of 76 × 114 mm.

**Exposed pad:**

1. **Must: solder it.** Vias inside: 0.3 mm drill, 1.0 to 1.2 mm pitch. 4 to 9 for small QFN, up to 16 for large ones. One via conducts about 200 °C/W, nine about 23.
2. Connect them **solidly** to the ground plane and to an area on the bottom. No spokes.
3. Paste as several windows, 50 to 70 % of the area, not one big opening. Otherwise the part floats or solder runs into the vias.
4. The bottom area must be joined up. One track that cuts it can cost 20 °C.

**Place** hot parts apart, not at the edge, and away from electrolytics, crystals, batteries, and temperature sensors. Do not cool through the switch node: that area radiates. In a metal case, a thermal pad from the bottom area to the wall helps more than any copper.

## Linear regulators

P = (VIN − VOUT) · I. 12 V to 3.3 V at 200 mA is 1.7 W: too much for any small package. Above about 0.5 W take a buck.

## LEDs

- Constant current. A resistor is enough when the supply is stable and at least 1 to 2 V are left for it. R = (V − VF) / I, and check its power.
- Never several strings in parallel on one resistor: the warmest takes the current.
- Power LEDs above 0.5 W: copper area under the thermal pad, or a metal-core board.
- PWM edges into a long cable radiate. Slow them: 100 Ω at the gate.

## Motors, relays, solenoids

- **Must: a path for the current of the coil when the switch opens.** Freewheel diode across a relay coil or a one-direction motor: rating at least the coil current, and fast when PWM is used. An H-bridge has it in its body diodes, *into the supply*.
- **Must: something that takes the energy fed back into the supply.** A braking motor lifts VM. Bulk capacitor of 100 µF and more for each ampere as a start value, with ripple current rating, plus a clamp when the source cannot take current back, as with a diode or an adapter.
- Loop of the H-bridge: bulk and 100 nF capacitor between VM and the *power ground of the bridge*, as in a buck converter. Both within some millimetres.
- Gate resistor 5 to 50 Ω, resistor from gate to source 10 to 100 kΩ, dead time by hardware when possible.
- Shunt with Kelvin connection. Its ground to the bulk capacitor, not to the ground of the controller.
- 100 nF across the terminals of a brushed motor, *at the motor*, against commutator noise. Not with coreless motors at high PWM without checking the current.
- PWM of small motors: above 16 to 20 kHz it is silent; coreless motors need it because of their small inductance.
- Current limit in hardware. Firmware is too slow for a short circuit: a bridge dies in microseconds.
- Relay contacts: keep mains and coil sides apart. For mains distances consult the safety standard, not this file.

## High current connections

Screw terminals and wires need solder area and mechanical hold. For 10 A and more: several layers in parallel, vias over the whole path, or a copper bar. A fuse or an e-fuse that protects the *copper*, not only the load.

## Check it with pcbcraft

- `net_dump`: widths, length, vias of a power net, and which pins only a pour joins. `board_net_classes_add` for power classes.
- `ResistorPower` for shunts and series resistors between declared rails.
- `switching-copper` warns when the switch node is used for cooling.
- `geometry_dump` as a picture shows necks in an area.
- Not measured: temperature, current density, number of thermal vias.

## Usual mistakes

- A 5 A area on top that goes through two vias to the connector.
- Width calculated for 35 µm on an inner layer that has 15 µm.
- Thermal spokes on the tab of a regulator.
- The motor supply shared with the 3.3 V converter without a diode or own capacitor: every start resets the controller.

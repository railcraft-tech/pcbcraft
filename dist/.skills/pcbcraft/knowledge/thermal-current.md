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

## When copper burns

A fuse has to open before the track does. A 1 mm wide track of 35 µm copper, starting at 25 °C, melts after about (cooling not counted, so at 1 s and longer it holds out more):

| Current | 10 A | 32 A | 100 A | 320 A |
|---|---|---|---|---|
| Time | 1 s | 0.1 s | 10 ms | 1 ms |

That is an I²t of 100 A²s, and it grows with the *square* of the width: 400 A²s at 2 mm, 25 A²s at 0.5 mm. **Default: I²t of the track at least 4 × the melting I²t of the fuse.** The thinnest neck counts, also the thermal spokes and the vias. A Li-ion pack or a big electrolytic delivers 100 A without effort.

## Vias

| Drill | Resistance, 1.6 mm board, 20 µm plating | Current, start value |
|---|---|---|
| 0.2 mm | 2.0 mΩ | 0.7 A |
| 0.3 mm | 1.4 mΩ | 1 A |
| 0.4 mm | 1.0 mΩ | 1.3 A |
| 0.5 mm | 0.85 mΩ | 1.6 A |

A via takes the temperature of the copper around it, so a good area makes it safer. Spread vias over the area: in a row, the first ones carry most of the current. Use one more than calculated.

## Heat out of a part

Loss P in W, thermal resistance θ in °C/W: T(junction) = T(ambient) + P · θ. The board decides θ more than the package. Measured on boards of 75 × 75 mm and larger in still air, **70 µm copper outside and 35 µm inside** unless the row says otherwise. An ordinary board with 35 and 15 µm is worse: start with 20 % more.

| Package | Only tracks | Four layers, inner planes *not even connected* | Connected plane | Copper on all layers, vias around the part |
|---|---|---|---|---|
| SOT-23-5 | 230 | 155 | 155 | 105 |
| DFN 2 × 2 mm, exposed pad with vias | 170 | 85 | 60 | 45 |
| DPAK | 90 | 45 | 32 | 26 |
| SOT-223, two layers | 135 with the tab area only | | 66 with 6.5 cm² of 35 µm, 40 of 70 µm | |
| TSSOP with exposed pad | | | 45 on two layers with 25 cm² | 25 on four |

- **Two inner planes take a third to a half off θ**, even when the part is not connected to them. That is the cheapest cooling there is.
- For SOIC-8 without a pad count with 80 to 150. A small board, or one in a tight case, is worse than all of these.
- After about 6 to 10 cm² more copper hardly helps, unless it lies close to the part. Copper behind a narrow neck does not count.
- **Goal: below 100 to 110 °C at the junction** in the worst case, not the 125 or 150 °C of the datasheet. Life and margin.
- Rule for the first look: **1 W needs about 10 to 15 cm² of copper** for 40 °C rise on a board that hangs free. In a closed plastic case, count with much more, or with a temperature inside that is 10 to 25 °C higher.
- The θ in the datasheet holds for the test board described there. When it says "4-layer board", a two-layer board is 1.5 to 2 times worse.

*Example: 5 V to 3.3 V at 300 mA in a case at 50 °C.* P = 0.51 W. SOT-23-5 on four layers: 50 + 0.51 · 155 = 129 °C at best, too hot. SOT-223 with 6.5 cm² of 35 µm: 50 + 0.51 · 66 = 84 °C. DFN with vias into the plane: 50 + 0.51 · 60 · 1.2 = 87 °C. Or a buck: below 0.1 W.

**Exposed pad:**

1. **Must: solder it.** Vias inside: 0.3 mm drill, 1.0 to 1.2 mm pitch. 4 to 9 for small QFN, up to 16 for large ones. One via conducts about 200 °C/W, nine about 23.
2. Connect them **solidly** to the ground plane and to an area on the bottom. No spokes.
3. Paste as several windows, 50 to 70 % of the area, not one big opening. Otherwise the part floats or solder runs into the vias.
4. The bottom area must be joined up. One track that cuts it can cost 20 °C.

**Place** hot parts apart, not at the edge, and away from electrolytics, crystals, batteries, and temperature sensors. Do not cool through the switch node: that area radiates. In a metal case, a thermal pad from the bottom area to the wall helps more than any copper.

## Linear regulators

P = (VIN − VOUT) · I. 12 V to 3.3 V at 200 mA is 1.7 W: too much for any small package. Above about 0.5 W take a buck.

## A transistor as a switch

*Example: 24 V, 5 A, PWM 20 kHz, MOSFET with 10 mΩ at 4.5 V.* When on: 25 · 0.010 · 1.5 (hot) = 0.38 W. When switching with 20 ns edges: ½ · 24 · 5 · 40 ns · 20 kHz = 0.05 W. Together 0.43 W: a small part with an exposed pad is enough. With 200 ns edges for less noise it is 0.86 W. That is the price of slow edges, and it is often worth it.

Low-frequency PWM (below 1 kHz) and static switches: only the on-resistance counts. From some 10 kHz the edges and the gate charge add to it, and above 100 kHz they are often the larger part.

## LEDs

- Constant current. A resistor is enough when the supply is stable and at least 1 to 2 V are left for it. R = (V − VF) / I, and check its power.
- Never several strings in parallel on one resistor: the warmest takes the current.
- Power LEDs above 0.5 W: copper area under the thermal pad, or a metal-core board.
- PWM edges into a long cable radiate. Slow them: 100 Ω at the gate.

## Motors, relays, solenoids

- **Relay, ready to copy:** controller → 100 Ω → gate of a 60 V N-MOSFET, 100 kΩ from gate to source, coil between supply and drain, fast 1 A diode across the coil with its cathode at the supply. A 12 V relay with 30 mA takes 0.4 W: hold it with half the PWM duty after 100 ms when it stays on for long. When the contact has to open fast, put a Zener of the supply voltage in series with the diode, and count supply + Zener at the drain.
- **Must: a path for the current of the coil when the switch opens.** Freewheel diode across a relay coil or a one-direction motor: rating at least the coil current, and fast when PWM is used. An H-bridge has it in its body diodes, *into the supply*.
- **Must: something that takes the energy fed back into the supply.** A braking motor lifts VM. Bulk capacitor of 100 µF and more for each ampere as a start value, with ripple current rating, plus a clamp when the source cannot take current back, as with a diode or an adapter. The ripple at 20 kHz and 1 A is about 0.13 V on 100 µF.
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
- [cap-loops](../scripts/cap-loops.rhai) with the chip: size of the exposed pad and the number of vias in it.
- `geometry_dump` as a picture shows necks in an area.
- `b.current("+5V", #{ from: "J1", to: #{ "U2": 3 } })` in a script: voltage drop, warming, the densest place, and the via that carries the most. `b.heat(#{ "U2": 0.6 })`: how warm the board gets under parts. Both assume still air. Use them when the tables leave no margin, or to compare two layouts. See the [pcbcraft-fields](../../pcbcraft-fields/SKILL.md) skill.
- Not measured: the temperature of the chip itself, a case, and heat that lasts only for seconds.

## Usual mistakes

- A 5 A area on top that goes through two vias to the connector.
- Width calculated for 35 µm on an inner layer that has 15 µm.
- Thermal spokes on the tab of a regulator.
- The motor supply shared with the 3.3 V converter without a diode or own capacitor: every start resets the controller.

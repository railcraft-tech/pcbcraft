# Li-ion charging

**Read this when** a lithium cell is charged, protected, or used as a supply.

**Ask or look up first:** datasheet of the *cell* (charge voltage, highest charge and discharge current, temperature window), charge source and its current limit, whether the device runs while charging, and whether the cell can be replaced.

**A mistake here causes fire.** Use a charger chip and a cell with protection. Do not build a charger from a regulator and firmware.

## Limits of the cell

| Quantity | Start value | Note |
|---|---|---|
| Charge voltage | 4.20 V ± 1 %, or better ±0.5 % | 4.35 V cells exist; LiFePO4 3.6 V. **Must match the cell** |
| Charge current | 0.5 C, at most what the cell allows | 0.5 C of 1000 mAh is 500 mA |
| Below about 3.0 V | One tenth of the charge current | Precharge |
| End of charge | Current falls to 5 to 10 % | Then off. **No trickle charge** |
| Recharge | About 4.05 V | |
| Temperature when charging | 0 to 45 °C | Below 0 °C lithium plates out: lasting damage |
| Discharge end | 3.0 V in the system, 2.5 to 2.8 V in the protection chip | |

Charging to 4.1 V costs about 10 % capacity and gives considerably more cycles. Good for devices that stay plugged in.

## Which charger

| Type | When | Watch |
|---|---|---|
| **Linear** | Up to about 500 mA from 5 V | Loss (VIN − VBAT) · I: 5 V, 3.0 V, 0.5 A = 1 W in a small package. It reduces the current when hot, so it charges longer |
| **Linear with power path** | Device runs while charging, up to about 1.5 A | The default for USB devices |
| **Switching** | Above about 1 A, or an input of 9 to 20 V | A buck converter: [power-converters](power-converters.md) applies in full |
| Switching with external FETs | Several cells, above 3 A | Sense resistors, see below |

## Power path

**Default: a charger with power path when the device runs while charging.** With the load directly at the cell the charger sees the load current: it never recognises the end of charge, restarts all the time, or stops with a timer fault. And a deeply discharged cell keeps the device from starting.

With power path the input feeds the system, the rest charges the cell, and when the input is too weak the cell helps. Voltage of the system output then changes between about 3 V and 4.4 V, or up to 5.6 V, depending on the type: the converter behind it must accept that.

Cheap alternative for small loads: Schottky from the input to the system, P-MOSFET between cell and system with **drain at the cell, source at the system**, gate at the input with a pull-down. **Turned around, its body diode charges the cell without any control: fire.** The load share is then up to the source.

| | Without power path | With power path |
|---|---|---|
| Starts with an empty cell | No | Yes |
| End of charge found under load | No | Yes |
| Works without a cell | Not reliably | Mostly, see the datasheet |
| Voltage at the system | Cell voltage | Input or cell, jumps |
| Price, space | Lowest | Some cents and 3 × 3 mm more |

## Input current

- **Must: do not draw more than the source allows.** USB without negotiation: 100 mA, 500 mA after enumeration. USB-C: read CC. See [usb](usb.md).
- Input voltage regulation (VIN-DPM), about 4.4 to 4.6 V, reduces the current when a weak adapter or a long cable sags. Take a chip with it.
- System load plus charge current must fit into that limit.

*Example: device with 1000 mAh, USB-C without negotiation, radio.*

1. Charge current 500 mA is 0.5 C. The source gives 500 mA in the worst case, the device takes 100 to 400 mA of it: a power path chip with an input limit of 500 mA charges with what is left.
2. Time: capacity / current × 1.3, because the last part runs with falling current: 2.6 h without load.
3. Loss in a linear charger: (5 − 3.7) · 0.5 = 0.65 W on average, 1 W with an empty cell. At 45 °C/W: 45 °C more. It will reduce the current; plan 3 h.
4. System 3.5 to 4.4 V → buck-boost, or an LDO with low dropout for 3.3 V when the cell may stop at 3.5 V. That leaves 5 to 10 % unused, more when cold or under a high load.
5. Radio peak of 400 mA through 150 mΩ (cell, protection, connector, track): 60 mV. Fine at 3.6 V, too much for an LDO at 3.4 V.

## Schematic

Typical for a linear charger, **the datasheet decides**:

- 4.7 µF ceramic at IN and at BAT, under bias. The capacitor at BAT keeps it stable when the cell is missing.
- Resistor for the charge current, 1 %. Calculate the current with its tolerance.
- Status outputs are usually open drain. When the pull-up goes to a rail that is off, the LED or controller is fed backwards.
- **NTC:** 10 kΩ, type 103AT or a similar B value of about 3435, **at the cell**, not on the board beside the charger. The window depends on B: a 3950 type shifts the limits. **Compare the trip points of the chip with the cell**: some chargers stop only at 50 °C, and simple linear ones have no input for an NTC at all. When it is really not used, a fixed 10 kΩ replaces the NTC; the rest of the divider stays. *Without NTC there is no protection against charging in frost.* Say so to the user.
- Never charge below 0 °C or above 45 °C. Chips with a temperature profile reduce current or voltage near the limits.
- Safety timer on, long enough for the reduced current when the system runs.

## Protection of the cell

**Must: overcharge, over-discharge, and short-circuit protection independent of the charger**, in the pack or on the board: protection chip and two MOSFETs in the *minus* line, or an integrated one.

- Behind it "battery minus" is not "cell minus". Everything of the board refers to the pack side. Do not connect both through a measuring lead.
- After a trip many protection chips wait for a charger before they switch on again. A freshly soldered cell may therefore read 0 V. Provide for it.
- Polymer fuse or fuse in addition for cells that a user can exchange.
- Holders for single cells: protection against reversed insertion.
- Undervoltage lockout of the system at 3.0 to 3.3 V, *with hysteresis* of 0.2 V: after the load goes off, the voltage recovers.

## Quiescent current and storage

- 10 µA drain 90 mAh in a year, a divider of 2 × 100 kΩ at the cell draws 20 µA. Switch it with a MOSFET or use 1 MΩ with 100 nF.
- Shipping: hardware switch or a "ship mode" of the charger. Lithium cells are transported at a charge of 30 % or less.
- The voltage under load says little about charge. A coulomb counter or gauge chip, when per cent are shown.

**Running time** = usable capacity / average current. Count 80 % of the rated capacity. *Example:* 20 µA asleep and 100 mA for 2 s every 5 minutes is 0.69 mA on average: a cell of 1000 mAh, so 800 usable, lasts 48 days. The awake time decides, not the sleep current. Halve it first.

**State of charge by voltage**, at rest for some minutes, 4.2 V type, at 25 °C: 4.2 V full, 3.95 V about 75 %, 3.8 V about 50 %, 3.7 V about 25 %, 3.5 V about 5 %. Between 3.7 and 3.8 V small errors are large ones: four steps are honest, per cent are not.

## Other cells

| Cell | Watch |
|---|---|
| **LiFePO4** | 3.6 V charge, flat at 3.2 to 3.3 V, so the voltage says nothing about the charge. Needs a charger with this setting. Safer, half the energy |
| **Coin cell CR2032** | About 220 mAh at 0.2 mA. **Never charge it.** 10 to 40 Ω inside, more when cold or old: at 15 mA it can fall below 2.4 V. Radio peaks from a capacitor: 100 µF gives 15 mA for 5 ms with a drop of 0.75 V. Leakage of that capacitor below 1 µA |
| **Alkaline, 2 or 3 in series** | 1.6 V new, 0.9 V empty each. Boost converter that starts at the lowest voltage. They leak: contacts away from the board |
| **NiMH** | 1.2 V, end of charge by voltage drop or temperature, not by a fixed voltage |
| **Supercapacitor** | 2.7 V for each cell, balancing in series, charging current limited, energy only from ½ C (V1² − V2²) |

A backup cell for a clock: diode or automatic switch in the chip, 1 kΩ in series, and a holder that holds it only one way round.

## Several cells in series

Only with balancing and monitoring of each cell. Take a ready pack with management. A USB source then needs a boost or buck-boost charger.

## Placement and layout

1. Input and battery capacitor at the pins, ground with vias into the plane.
2. **Linear charger: heat.** Exposed pad with 5 to 9 vias, 5 to 10 cm² of copper. **Away from the cell and its NTC**, otherwise the charger measures itself.
3. Switching charger: first the hot loop (capacitor at the power input node of the bridge, often called PMID, to the power ground), then inductor, then bootstrap, then output.
4. **Sense resistor:** two tracks from the inside of the pads, as a pair, filter at the chip, away from the switch node. Vias of the pair must not touch the plane of the same net.
5. BAT track for charge *and* discharge peaks. 2 A radio or motor peaks through 100 mΩ are 0.2 V.
6. Voltage sense, if separate, directly at the cell connector.
7. Cell not over hot parts, not over sharp pins, not next to the antenna. Leave room: pouch cells swell, plan about 10 % of the thickness.
8. Connector with locked polarity. **The polarity of common two-pin battery plugs is not standardised.** Print + and − on the board.

## Test before a cell is connected

1. Replace the cell by a laboratory supply with a load resistor in parallel, or by a battery simulator. A supply alone cannot take the charging current.
2. "Cell" at 2.5 V: a tenth of the current. At 3.2 and 3.7 V: the full one. At about 4.2 V it falls. End voltage within 1 %, measured at the connector.
3. NTC replaced by an adjustable resistor: note where charging stops, on both sides. 10 kΩ type 103AT: 27 kΩ is 0 °C, 10 kΩ 25 °C, 4.9 kΩ 45 °C, 4.2 kΩ 50 °C. Many chips stop only at 50 °C: move the limit with resistors when the cell allows 45.
4. Input unplugged and plugged under load: the system does not restart.
5. Load to the over-discharge point: the protection opens, and closes again with the charger.
6. Then a real cell, on a surface that does not burn, watched, with a thermometer. Never leave the first charge alone.

## Rules for products

A lithium cell has to have a transport test report (UN 38.3), usually also IEC 62133-2. In the EU portable batteries of most products must be removable and replaceable by the user from 2027-02-18, with exceptions: [compliance-eu](compliance-eu.md).

## Check it with pcbcraft

- `components_show` and `parts_download_datasheet` for charger and cell data.
- [cap-loops](../scripts/cap-loops.rhai) for the capacitors of the charger and the vias in its exposed pad.
- `net_dump` for BAT and sense lines, `geometry_get_distance_between` for charger, capacitors, and NTC connector.
- `ResistorPower` for sense resistors, `VoltageRating` for the input node.
- `switching-copper` and `converter-loop` for a switching charger. The second measures from PMID, not from VBUS.
- Not measured: heat, charge current, position of the NTC in the case.

## Usual mistakes

- 1 A set for a 500 mAh cell because the module came like that.
- System load at BAT of a charger without power path.
- TS pin left open: the charger does not start, or a fixed resistor "for now" went into production.
- ADC at the cell with a divider directly on a controller that is off: current flows through its protection diode.

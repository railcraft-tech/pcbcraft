# Design flow

**Read this when** a board starts from a blank page, or when a whole board is reviewed. For one change on an existing board go straight to the file for that topic.

## How to use these files

Each rule has a strength:

- **Must**: physics, law, or a standard. Breaking it breaks the board or the claim made for it.
- **Default**: good practice. Leave it when there is a reason, and say the reason.
- **Start value**: a number to begin with.

When two sources disagree, the order is: the datasheet of the exact part, the limits of the fabricator, these files. Read the layout page of the datasheet (`parts_download_datasheet`) before you place a converter, a radio, or a fast interface. When a value is missing, look it up or ask. Do not fill it with a guess that looks like a fact.

## Ask first

A layout that is right for one answer is wrong for another. Ask for what the project does not already say:

| Question | What it decides |
|---|---|
| Supply: source, minimum and maximum voltage, polarity, can it be hot-plugged? | Ratings, protection, converter type: [power-input](power-input.md) |
| Current of each rail, typical and peak, and for how long | Converter, copper width, heat: [thermal-current](thermal-current.md) |
| Every cable that leaves the board, its length, and what is at the other end | Most of the EMC work: [emc-design](emc-design.md) |
| Case: plastic, metal, or none? Who touches it? | Shield, ESD, antenna, chassis connection |
| Radio? Module or chip? Where is the antenna in the case? | Board outline and placement: [rf-antenna](rf-antenna.md) |
| Sold, given away, or own use? In which market? | Tests and papers: [compliance-eu](compliance-eu.md) |
| Temperature around the board, inside the case | Derating, copper area |
| How many boards, assembled by whom, on one side or both? | Packages and cost: [manufacturing](manufacturing.md) |
| Size, height, fixed connector and hole positions | Outline before placement |

Write the answers down in the project. When the user does not know, propose a value and call it an assumption.

**A current budget** is the most useful table of the project. One line for each consumer: rail, typical, peak, how long. *Example, small Wi-Fi controller:* radio 3.3 V 90 mA typical, 400 mA for 5 ms; sensors 3.3 V 10 mA; relay 5 V 80 mA; LEDs 5 V 20 mA. So 3.3 V needs 500 mA, 5 V needs 100 mA plus what the 3.3 V converter takes (0.4 · 3.3 / 5 / 0.9 = 0.3 A peak): 400 mA. A 12 V, 0.5 A adapter is enough. Without this table every later number is a guess.

## Choose the layers

| Board | Start with |
|---|---|
| Slow logic, LEDs, relays, small currents, no radio | 2 layers, bottom as unbroken ground |
| Certified radio module, one small converter, 12 Mbps USB | 2 layers can work; 4 are safer and often cost little more |
| Converter above about 1 A, motor bridge, USB 480 Mbps, Ethernet, precision ADC, or a product that must pass EMC | 4 layers |
| DDR memory, many fast buses, fine-pitch BGA | 6 layers or more |

**Default: 4 layers for a product.** A ground plane 0.1 to 0.2 mm below the parts instead of 1.5 mm makes current loops roughly ten times smaller. That solves noise, ESD, and heat problems that would otherwise be solved with parts. Layer orders: [stackup-impedance](stackup-impedance.md).

## Names that the checks understand

pcbcraft judges nets and parts by their names. Good names cost nothing and make the checks useful:

| What | Name | Used by |
|---|---|---|
| Ground | GND, AGND, PGND | All EMC checks |
| Supply rails | +3V3, +5V, VIN, VBUS, VBAT | Decoupling, routing order |
| Enable, power-good, sense | EN_3V3, PG_5V, VBAT_SENSE | Kept out of the rails |
| Switch node | SW, or SW with the converter in the sheet name. Not SW1, that is a button | Switch node area |
| Clocks | …_CLK, SCK, BCLK, XIN | Clock checks |
| Pairs | USB_D_P and USB_D_N, CAN_P and CAN_N | Skew |
| References | U, C, L, J, Y, D, FB | Nearly all |
| Values | 100nF 50V X7R, 600R@100MHz, 4.7uH shielded | Decoupling, filters, inductors |

No net keeps an automatic name where it matters: name every rail, bus, feedback node, and connector pin.

## Order of work

1. **Schematic by function**: input, converters, controller, radio, each interface, each output. Next to each block note the current, the voltage limits, and the layout rules of its datasheet.
2. **Parts**: check stock and a second source before the layout depends on them. See [components](components.md).
3. **Checks on the schematic**: ERC, dividers, ratings.
4. **Fabricator profile and stackup** in the board, with `board_setup` and `stackup_apply`, then net classes for power, impedance, and high voltage. Rules that come after routing mean routing twice.
5. **Outline, holes, connectors, antenna.** These are fixed by the case.
6. **Placement**, the most important step. Noisy parts (converters, motor bridges, relays) near the supply connector, quiet parts (ADC, sensors, crystal, antenna) far from them, interface chips at their connector. In each block: the main chip, then its hot loop and decoupling, then the rest.
7. **Ground**: a filled plane, with vias at the capacitors and exposed pads. Fill the zones early, so that every later track is seen against real copper.
8. **Critical tracks**: converter loops, crystal, RF, pairs, clocks, sense lines. See [routing](routing.md).
9. **Power**, as areas rather than thin tracks.
10. **Everything else.** Then look at the ground plane again: the last twenty tracks are the ones that cut it.
11. **Review**, below. Then export.

### Placement, block by block

1. Print or draw the outline with holes, connectors, and the forbidden areas: antenna, screw heads, case ribs, height limits.
2. Lay each block *outside* the board first: main chip, capacitors, inductor, resistors as the datasheet draws them. A block is good when its short nets need no via.
3. Move whole blocks onto the board: supply entry at the supply connector, converter behind it, controller in the middle, radio at the free edge, inputs and outputs at their connectors.
4. Draw the paths of the three largest currents, there *and* back. None may pass under or beside a quiet block.
5. Turn blocks until the connections between them cross as little as possible. Exchange pins of the controller when the firmware permits it: it is the cheapest change of all.
6. Leave 20 to 30 % of the area free. A board that is just full on the screen cannot be routed or repaired.
7. Look at it in 3D with the case: plug, cable bend, screwdriver, finger.

**Reuse:** a block that has worked, with its placement and tracks, is worth more than a better new one. Copy it whole, stackup included.

## Review list

Work through it from the top. The first items cause the expensive failures.

1. **Pinouts.** Every connector, transistor, regulator, and module compared with its datasheet, including whether the drawing shows the top or the bottom view. Most dead first boards have a pin error, not a noise problem.
2. **Voltages.** Every pin within its limits at the *highest* supply, at power-up, and when one supply is present and another is not. Logic levels between 3.3 V and 5 V parts.
3. **Reset and boot pins** have a defined level without firmware. Outputs that move something are off during reset.
4. **Capacitors** keep enough capacitance at their working voltage. Electrolytics are the right way round.
5. **Converter loops** follow [power-converters](power-converters.md).
6. **Heat**: loss of each regulator, transistor, and shunt calculated at the worst input voltage and temperature.
7. **Ground plane** without slots below fast tracks, converters, and connectors.
8. **Connectors**: clamp and filter at the pins, enough ground pins, mechanical strength.
9. **Antenna area** free of copper on all layers, and free of metal and battery in the case.
10. **Access**: programming, serial port, test points on every rail, a way to measure the supply current.
11. **Production**: polarity and pin 1 marks, fiducials, part numbers, no part too close to the edge or a V-cut.
12. **Papers**, when the board is sold.

For each finding give the place, what happens because of it, and the smallest change that repairs it. Say which items you could not judge.

**Severity**, so that the reader knows what to do first: *stops the board* (wrong pin, voltage above the limit, short), *fails in the field or the laboratory* (heat, hot loop, no clamp, slot in the plane), *costs time or money* (no test point, odd parts), *taste* (leave it out). A review with five findings of the first two kinds is worth more than one with fifty of the last.

## Which file next

| Topic | File |
|---|---|
| Layers, 50, 90, and 100 Ω, long lines | [stackup-impedance](stackup-impedance.md) |
| Any routing | [routing](routing.md) |
| Noise, ground, decoupling, ADC, audio | [grounding-noise](grounding-noise.md) |
| Choosing a part or a substitute | [components](components.md) |
| Buck, boost, LDO | [power-converters](power-converters.md) |
| Fuse, reverse polarity, inrush, input filter | [power-input](power-input.md) |
| Li-ion charging | [battery-charging](battery-charging.md) |
| Track width, vias, heat, motors | [thermal-current](thermal-current.md) |
| USB | [usb](usb.md) |
| Crystal, reset, I2C, SPI, SD, UART, CAN, RS-485, Ethernet | [interfaces](interfaces.md) |
| Antenna, radio module, 50 Ω feed | [rf-antenna](rf-antenna.md) |
| Wi-Fi 6, roaming | [wifi](wifi.md) |
| Emissions, ESD, surge, metal and plastic cases | [emc-design](emc-design.md) |
| First power-up, measuring, finding a fault | [testing](testing.md) |
| CE, RED, EMC, RoHS, cybersecurity | [compliance-eu](compliance-eu.md) |
| DCC decoder, booster, RailCom | [dcc-electrical](dcc-electrical.md) |
| PluX22, 21MTC, Next18, E24, SUSI | [dcc-interfaces](dcc-interfaces.md) |
| Fabrication, assembly, ordering | [manufacturing](manufacturing.md) |

## Check it with pcbcraft

- `board_setup` sets the limits of the fabricator, `stackup_apply` its stackup, and `board_net_classes_add` the widths, which `impedance_calculate` finds for 50, 90, or 100 Ω. Do all of it before routing.
- `board_summary` gives the parts, the outline, and the nets for a review. `board_unrouted` lists what is missing.
- For what the tests do not measure there are scripts: [plane-gaps](../scripts/plane-gaps.rhai), [cap-loops](../scripts/cap-loops.rhai), [compare-boards](../scripts/compare-boards.rhai), [rf-line](../scripts/rf-line.rhai), [decoder-pins](../scripts/decoder-pins.rhai). Run them with `script_run`.
- `tests_init_defaults` writes the basic tests. `ERCValidator`, `DRCValidator`, `EMCValidator`, and `JLCPCBDFM` cover the mechanical part of the review list. `BoardStack` compares two boards that are plugged together, or a board and the pins of a module.
- Not measured: pinouts against the datasheet, heat, currents, and anything about the case. Say so in the review.

## Usual mistakes

- Routing before the current and the case are known.
- Copying a reference design but not its stackup or its part values.
- Accepting a clean DRC as a review. DRC knows distances, not circuits.
- Placing the connector that decides the case last.

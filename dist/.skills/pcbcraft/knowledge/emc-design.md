# Designing for EMC

**Read this when** a product has to pass emission and immunity tests, when cables leave the board, or after a failed test. The automatic check is the `emc` skill. Measuring: [testing](testing.md). Limits and law: [compliance-eu](compliance-eu.md).

**Ask or look up first:** all cables with their length, fastest edges, converter frequencies, **case: plastic, metal, or metal with openings**, supply (adapter, battery, vehicle), and which tests apply.

## How a small product radiates

**The cables are the antennas, not the board.** A few microamperes of common-mode current are enough: 5 µA on 1 m of cable at 100 MHz gives about 36 dBµV/m at 10 m, and the residential limit is 30. This current flows out on *all* wires of the cable together and is driven by millivolts between the ground at the connector and the rest.

From this follow the priorities:

1. Quiet ground at the connectors.
2. Slow edges and small loops at the source.
3. Filter at every connector.
4. Only then shielding.

What matters is the **edge**, not the clock. The spectrum reaches with full strength to 1/(π · t_r): 320 MHz for 1 ns. 5 MHz with 1 ns edges is worse than 50 MHz with 4 ns.

## Source

- Drive strength of outputs to the lowest setting that works. It is free.
- 22 to 47 Ω in series in each clock and fast line, at the driver. Take the largest value the timing permits.
- Unused clocks off. Clock spreading (spread spectrum) where the interface permits it: up to about 10 dB.
- Converter: small loop, small switch node, shielded inductor, [power-converters](power-converters.md).
- PWM to motors and LEDs: slow edges, twisted wires.

## Board

- Ground plane without gaps: [routing](routing.md). A fast track across a gap costs more than 20 dB.
- **All connectors on one side of the board**, if the case permits it. Current from a connector on the left to one on the right flows through the ground of all electronics, and the two cables form a dipole.
- Fast chips not directly at connectors, no clock within 10 mm of lines that go outside.
- Ground vias along the edge every 5 to 10 mm.

## Filter at the connector

**Must: within 10 mm of the connector, all lines, the supply too.** One line without a filter is the antenna.

| Purpose | Order of the parts |
|---|---|
| Emission of slow lines | connector – bead or resistor – C to ground – chip |
| Immunity against radio and ESD | connector – clamp and C to ground – resistor or bead – chip |
| Both | connector – clamp and C – resistor or bead – C – chip |

- Values: slow inputs 1 to 10 nF and 100 Ω to 1 kΩ. Signals up to 1 Mbps 100 to 470 pF. Fast ones only a low-capacitance clamp and a common-mode choke. Bead 600 to 1000 Ω at 100 MHz, checked at the actual frequency.
- Input and output of the filter apart. A filtered line that runs back beside an unfiltered one is unfiltered.
- The ground of the filter goes into the plane with its own vias at that place.
- Ground pins: one for every two signals, at least one for every four.
- Above some 100 MHz the filter on the board loses effect. What is left must be prevented at the source.

**Common-mode choke** for pairs and supply lines. No copper below on any layer.

## Chassis, shield, ground

| Case | Ground | Cable shields | ESD goes |
|---|---|---|---|
| **Plastic** | The ground plane is the only reference. Make it large and whole | To the ground plane at the connector, short and wide | Into the ground plane at the connector, from there out through the cables. Protect *each* line there |
| **Plastic with metal plate or foil** | Plate connected to ground at the connectors, several points | At the plate | Into the plate |
| **Metal** | Bonded to the case **at the connectors**: standoffs, springs, wide copper with vias. Further points at other screws, spaced below λ/20 of the highest frequency (150 mm at 100 MHz in air) | To the case, **all around the connector**. A 20 mm "pigtail" costs 40 dB | Into the case, not through the board |

- **The connection of shields and ground at the connector is a question of inductance.** 10 mm of thin track is about 10 nH: 6 Ω at 100 MHz.
- Metal case: paint and anodising insulate. Contact areas bare or plated, screws or springs every few centimetres. **Slots radiate by their length**, not by their area: below λ/20, which is 15 mm at 1 GHz. Many small holes instead of one large opening.
- When the case must not be connected for DC: 1 to 10 nF (1 to 2 kV) parallel to 1 MΩ, at *each* connector. For mains devices the safety standard decides.
- Mounting holes: metal case → plated and connected near connectors. Plastic case → unplated, or plated and connected when a metal insert or screw is touchable.
- Heat sinks: many contacts to ground around the chip, or none and small. One or two contacts can be worse than none.
- Shield can on the board: ground fence with vias every λ/20, solid below. Reserve the place, fit it only when necessary.

## ESD

Pulse with a rise below 1 ns and some 10 A. Even 1 nH in the path of the clamp adds 30 to 40 V.

1. **Clamp at every line a person can touch**: connectors, buttons, card slots, display edges, antenna connectors.
2. **Order: connector → clamp → resistor → chip.** The track goes through the pad of the clamp, no branch. Ground pad with two vias or more directly into the plane.
3. The clamp close to the connector, the chip far away. Series resistance of 100 Ω and more helps the clamp a lot where the signal allows it.
4. No sensitive or unprotected track beside the line *before* the clamp.
5. Reset, boot, and chip-select lines: short, with capacitor at the chip. Most ESD "failures" are resets.
6. **Plastic case:** a spark goes through gaps. Plan 1 mm of way for each kV along surfaces and seams. Move copper and parts back from seams, or guide the spark to a ground area. Two-layer boards suffer most.
7. **Metal case:** direct discharges flow over the case. The problem are lines that enter and slots.
8. Firmware: watchdog, check of registers, repeat of transmissions. The criterion permits a short disturbance, not a hang.

## Fast transients (EFT) and surge

EFT are bursts from switching contacts, coupled into cables longer than 3 m. **Surge** has about a thousand times more energy: long lines, mains, outdoors.

- EFT: common-mode choke, 1 to 10 nF to ground or case at the connector, clamp for the supply, filtered resets.
- Surge: clamp or varistor with power rating behind a fuse or resistor; for lines that leave the building gas arrester as the first stage, resistor or inductor, clamp as the second.
- Tracks before the protection stand the current, some tens of amperes for 20 µs: 1 mm and wider, gap 0.5 mm and more.
- Devices with a DC supply through an approved mains adapter have the surge test at the adapter. Choose a good one, and test with exactly that.

## Radio-frequency immunity

3 V/m is a mobile telephone at some distance; in the hand it is much more. Cables receive it, semiconductors rectify it: values of sensors shift.

- 100 pF to 1 nF directly at the input of amplifiers, ADC, and regulator feedback, with 100 Ω to 1 kΩ before.
- Low impedance at sensitive nodes.
- Filter cables as above. The same measures help against emission.

## Conducted emission

Measured on the mains or DC supply, 150 kHz to 30 MHz. Up to about 5 MHz it is mostly the ripple current of the converter: π filter, more input capacitance. Above it is mostly common mode: smaller switch node, common-mode choke, ferrite on the cable. Filter sizing: [power-input](power-input.md).

## Reserve in the first version

It costs a few places and can save a new board:

- Series resistors (0 Ω) in clocks and connector lines.
- Bead places in supply lines, bridged. Footprint of a common-mode choke, bridged.
- RC snubber at the converter.
- Places for capacitors from ground to the case, for shield clips, for a shield can.
- Room for a clip-on ferrite at the cable.

## It has failed: find the cause

| Finding | First suspicion | Try |
|---|---|---|
| Narrow lines at multiples of a frequency | Clock with this frequency | Series resistor, drive strength, spread spectrum |
| Wide hump at 50 to 300 MHz | Ringing of a converter | Snubber, bootstrap resistor, loop |
| Lines at multiples of some 100 kHz up to 30 MHz | Converter | Input filter, inductor |
| Changes when the cable is moved or removed | Common mode on the cable | Ferrite *for diagnosis*, filter and ground at the connector |
| Only one direction or polarisation | Cable or longest edge | Position of the cable |
| ESD resets | Reset line, supply dip, ground at the connector | Capacitor at reset, clamp, path of the current |
| Shift of measured values in the field | Rectification at an input | RC at the input |

**125 MHz with a cable attached:** measure the cable current first; then remove the cable. If the line disappears, the cable radiates. Then look for the source: 25 MHz × 5 (Ethernet, crystals) or 125 MHz of Gigabit Ethernet. Change one thing at a time and write down the level.

## Check it with pcbcraft

- `EMCValidator` with all subtests before each order. Set `riseTimeNs` and the stackup.
- `io-filtering` accepts 25 mm: aim at 10. `esd-path` accepts 15 mm: aim at 5.
- `ground-plane`, `via-stitching`, `board-edge`, `return-path`, `crosstalk`, `clock-routing` belong to this file.
- Not checked: cables, case, a track over a plane gap, values of filters, order of the parts along the line. A clean result is not a passed test.

## Usual mistakes

- Ferrite and clamp in the wrong place, because there was room there.
- Shield to ground through a thin track to the other end of the board.
- Metal case, but board ground connected only at the corner farthest from the connectors.
- A test with 20 cm of cable and sale with 2 m.

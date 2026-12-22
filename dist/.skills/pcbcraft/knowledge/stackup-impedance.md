# Stackup and impedance

**Read this when** the layers are chosen, or when a line needs 50, 90, or 100 Ω. How to route such lines is in [routing](routing.md).

**Ask or look up first:** the exact stackup of the fabricator (thickness and dielectric constant of each prepreg, copper weight), the fastest edge on the board, and whether impedance control is ordered.

## Layer order

**Must: every signal layer lies next to an unbroken plane.** The return current of a fast signal flows in the nearest plane right below the track. Without one it takes a detour, and the detour is an antenna.

| Layers | Order, top to bottom | Notes |
|---|---|---|
| 2 | Parts and signals / ground | The bottom stays ground. Short jumps only, none under fast tracks |
| 4 | Signal / **ground** / power / signal | Fast nets and converters on top, next to ground |
| 4, more robust | Signal / **ground** / **ground** / signal | Power as areas on the outer layers. Preferred with radio, Ethernet, or USB 480 Mbps. A ground via is enough when a signal changes sides |
| 6 | Signal / ground / signal / power / ground / signal | Both outer layers have ground beside them. The third layer has ground on one side and power on the other: keep power whole there |
| 6, more robust | Signal / ground / signal / ground / power / signal | The bottom signal layer refers to power: slow nets there |

- **Must: put fast nets on a layer whose neighbour is ground**, not a power plane that is cut into areas.
- **Default: do not place two signal layers next to each other.** When it cannot be avoided, route them at right angles.
- **Default: thin dielectric between an outer layer and its plane**, 0.1 to 0.2 mm. Loop area, crosstalk, and the width of a 50 Ω line all fall with it.
- **Two layers, 1.6 mm:** the plane is 1.5 mm away, so fields spread about ten times wider than on four layers. Run fast tracks with ground right beside them, keep them short, and keep other tracks 3 track widths away.

## When a track is a line

A track needs a controlled impedance when it is long compared with the edge of the signal. The clock frequency does not matter, the rise time does.

- **Digital, start value:** above about **50 mm for each nanosecond of rise time** (one way). A 1 ns edge: 50 mm. Many 3.3 V CMOS outputs have edges of 1 to 2 ns, whatever the clock.
- **RF:** above **1/20 of the wavelength in the board**: about 3 mm at 2.45 GHz, 1.4 mm at 5.5 GHz.
- Delay: about 6 ps/mm on an outer layer, 7 ps/mm on an inner one.

Below that length width does not matter for the signal. Do not demand impedance control for a slow net or a 20 mm SPI line.

## Termination

| Case | Do this |
|---|---|
| One driver, one receiver | Resistor in series **at the driver**, R = Z0 − output resistance. Start value 22 to 33 Ω. It also slows the edge, which helps emissions |
| Clock to several loads | One resistor and one line for each load, or a clock buffer |
| Bus with a cable: CAN, RS-485 | Resistor at each of the two ends, nowhere else |
| Long line, several receivers along it | Termination at the far end. It costs static current |

Place a 0 Ω resistor where you are unsure. It becomes 33 Ω without a new board.

## Track sizes

Calculated for the stackups named, with 35 µm outer copper and solder mask. **Start values, within about 5 %.** Before ordering, repeat the calculation in the fabricator's calculator with its current stackup. All dimensions in mm.

**4 layers, 0.21 mm prepreg (one sheet of 7628, εr 4.4)**, the usual low-cost stackup:

| Line | Width | Gap |
|---|---|---|
| 50 Ω, ground on the same layer far away | 0.35 | |
| 50 Ω with ground beside it | 0.28 | 0.15 to the ground |
| 50 Ω with ground beside it | 0.30 | 0.20 to the ground |
| 90 Ω pair | 0.20 | 0.12 in the pair |
| 90 Ω pair | 0.24 | 0.15 |
| 90 Ω pair | 0.29 | 0.20 |
| 100 Ω pair | 0.18 | 0.15 |
| 100 Ω pair | 0.22 | 0.20 |

**4 or 6 layers, 0.1 mm prepreg (one sheet of 3313, εr 4.1):**

| Line | Width | Gap |
|---|---|---|
| 50 Ω | 0.16 | |
| 50 Ω with ground beside it | 0.15 | 0.20 to the ground |
| 90 Ω pair | 0.14 | 0.15 |
| 90 Ω pair | 0.16 | 0.20 |
| 100 Ω pair | 0.11 | 0.15 |
| 100 Ω pair | 0.12 | 0.20 |

**2 layers, 1.6 mm board (1.5 mm core, εr 4.5)**, ground beside the line *and* unbroken below it:

| Line | Width | Gap in the pair | Gap to the ground |
|---|---|---|---|
| 50 Ω | 0.65 | | 0.15 |
| 50 Ω | 0.91 | | 0.20 |
| 50 Ω, no ground beside it | 2.7 | | |
| 90 Ω pair | 0.27 | 0.15 | 0.15 |
| 90 Ω pair | 0.31 | 0.15 | 0.20 |
| 90 Ω pair | 0.43 | 0.20 | 0.20 |
| 100 Ω pair | 0.21 | 0.15 | 0.20 |
| 100 Ω pair | 0.29 | 0.20 | 0.20 |

On two layers the line works mainly against the ground beside it. That ground must therefore be continuous along the whole line, with vias to the bottom every few millimetres. The gap sets the impedance, so etching tolerance matters more than on four layers.

- A pair beside ground on four layers is 1 to 6 Ω lower than the tables say when the ground is as close as the pair gap. Keep it at 2 to 3 gaps, or calculate it.
- Ordered impedance control has a tolerance of about ±10 %. Give such tracks a width that no other net uses, so that the fabricator finds them.
- Inner layers need other widths. Calculate them.

## Copper weight

35 µm (1 oz) outside is the default. Inner layers of low-cost boards often have only half of that: about 15 to 18 µm, so twice the resistance. 70 µm needs wider tracks and gaps and rules out fine-pitch parts. Prefer wider copper on more layers first.

## Check it with pcbcraft

- Set the physical stackup in KiCad's board setup. Without it `EMCValidator` assumes 0.2 mm on four layers and 1.6 mm on two, and `board-edge`, `crosstalk`, and `return-path` are judged with that.
- `stackup` finds two neighbouring layers without a plane. It does not see which plane a fast net refers to.
- `board_net_classes_add` stores width, pair width, and pair gap for each impedance. `board_rules` shows what holds for a net.
- `clock-routing` uses the rise time only when `riseTimeNs` is set. Set it to the fastest edge.
- Not measured: the impedance itself.

## Usual mistakes

- Pair sizes copied from another board with another prepreg.
- 90 Ω made of two 45 Ω lines far apart. On four layers that is fine; what matters is the differential value, and that the gap stays constant.
- A power plane cut into five areas, used as the reference for a bus that crosses all of them.
- Impedance control demanded for a USB line of 12 Mbps and 30 mm.

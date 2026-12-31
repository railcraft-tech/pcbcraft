# RF and antennas

**Read this when** the board has a radio module, a radio chip, a chip or board antenna, or a 50 Ω line. Protocol and roaming: [wifi](wifi.md). Certificates: [compliance-eu](compliance-eu.md).

**Ask or look up first:** band, module or chip, antenna type, **material and size of the case, position of battery, display, and cables**, the way the device is held or mounted, and the hardware guide of the manufacturer.

**Default: a certified module** with its own antenna or with a connector for an antenna on its approved list. A design with a bare chip needs an RF laboratory, more boards, and its own radio tests. Do it for large quantities or special shapes.

## Which antenna

| Antenna | Room on the board | Watch |
|---|---|---|
| On the module | None besides the free area | The default |
| External with cable | Connector 3 × 3 mm | Metal cases, large distances. Only types from the certificate |
| Chip antenna | 5 × 3 mm, plus a free area of 10 × 15 mm or more | Works through the *ground area* beside it: at least 40 × 20 mm at 2.4 GHz. Matching is a must |
| Copper on the board | 15 × 7 mm and more at 2.4 GHz | Free of charge, needs an exact copy with the same thickness, and matching |
| Wire or spring | Height | Good at 433 and 868 MHz |

Quarter wavelength in air: 173 mm at 434 MHz, 86 mm at 868 MHz, 48 mm at 1.575 GHz (satellite navigation), 31 mm at 2.45 GHz, 14 mm at 5.5 GHz. A short antenna needs a ground area of about this length as its other half. A board of 40 mm for 868 MHz loses 5 to 10 dB whatever the antenna is.

## Module with antenna on it

The board around it is part of the antenna.

1. **Must: antenna at the edge of the board, better beyond it.** Best: the antenna part of the module hangs over the edge, or the board is cut away below and on both sides of it. The feed point next to the edge.
2. **Must: no copper below or in front of the antenna on any layer**: no ground, tracks, test points, or screws. The area from the datasheet of the module. If there is none: the whole antenna part and about **15 mm in all directions** except towards the module.
3. **15 mm also inside the case**: battery, display, cables, speaker, metal foil, screws.
4. **Default: at a corner or the middle of a side as the guide draws it**, not in the middle of the board with a hole around it.
5. The rest of the board is the counterpoise: connected ground, some centimetres long. Very small boards lose range.
6. **Metal case:** an antenna inside does not work. External antenna, or a plastic window that is clearly larger than the antenna plus its clear area. Metallised paint and carbon fibre act like metal.
7. **Plastic case:** changes the resonance. Do not let it touch the antenna; 2 mm and more, better 5. Final tuning in the case.
8. Human body and wall: 1 to 2 cm detune considerably. Orientation in the final use.

**Placement, step by step:** draw the case with battery, display, screws, and hand → choose the edge that is free on the outside too → module there, antenna outwards → keep-out on *all* layers, with copper, tracks, vias, and pours forbidden → converters and connectors on the opposite side → cables leave on that opposite side as well → ground of the rest of the board in one piece up to the module.

## Supply of the radio

- **Peaks, not averages.** Example ESP32-C6 module: 382 mA when transmitting, supply rated at 500 mA or more. Others need more. Start value: regulator with 1.5 × the peak.
- At the module: 10 µF or more, 100 nF, close to the pin. With thin supply lines or a battery 22 to 100 µF.
- Voltage at the *pin* during transmission above the minimum, including line and battery resistance.
- Reset: 10 kΩ and 1 µF, or a supervisor when the supply rises slowly.
- A 0 Ω link in the supply for current measurement.

## Ground of a module

All ground pads and the exposed pad to the plane, vias in the gaps of the pad, solid. Ground on the top layer around the module *up to* the antenna limit, with vias every 3 mm along this edge.

## The 50 Ω line

For external antenna, chip antenna, or connector.

- **Must: 50 Ω, unbroken ground below, short.** Loss in usual board material is about 0.1 dB for each 10 mm at 2.45 GHz and more than double at 5.5 GHz.
- **Default: with ground on both sides** (coplanar). Size: [stackup-impedance](stackup-impedance.md). About as wide as the pads of 0402 parts is pleasant: no steps.
- Outer layer, no via, no branch, no test point, no solder mask change. Arc or 45° bends.
- **Ground vias on both sides at most λ/20 apart: 3 mm at 2.45 GHz, 1.4 mm at 5.5 GHz**, the same around the end of the line and connector.
- Other tracks at least 3 line widths away, and not crossing on the next layer.
- Coaxial connector: ground pads with several vias. For a side-mounted SMA the plane stops as drawn by the manufacturer.

## Matching

- **Always prepare a π**: parallel – series – parallel, 0402 (0201 above 5 GHz), close to the *antenna*. A bare chip needs a second network at the chip. First fit: 0 Ω in series, the others empty.
- Parts for RF: C0G capacitors, wound or RF multilayer inductors, tight tolerance, one maker. Ground ends with their own vias. Parallel parts sit *on* the line, not on a stub.
- Values cannot be calculated from the layout. They come from a measurement in the finished case.

- **Order of work:** series 0 Ω, measure → is the resonance too low or too high in frequency? → shorten or lengthen the antenna first, when it is copper → then one series part, then one parallel part. Three parts only when two do not suffice, because each costs 0.1 to 0.3 dB and tolerance.
- 0.1 pF and 0.1 nH matter at 2.4 GHz: do not exchange the maker or the series of these parts later.

## Measuring

Vector network analyser that covers the band (up to 5.9 or 7.2 GHz for Wi-Fi on 5 and 6 GHz).

1. Semi-rigid cable or a test connector at the feed, 0 Ω towards the radio removed. Shield soldered to ground close to it, ferrites on the cable.
2. Calibrate, then move the reference plane to the pads (port extension).
3. **In the case, with battery and cables.**
4. Judge:

| S11 | Reflected power | |
|---|---|---|
| −3 dB | 50 % | Bad |
| −6 dB | 25 % | Limit for small antennas |
| −10 dB | 10 % | Goal over the whole band |
| −20 dB | 1 % | No useful further gain |

5. **Good S11 is not good radiation**: a resistor has it too. Compare received strength at a fixed distance with a reference device, in several orientations.

Without an analyser: measure RSSI at 3 to 5 m against the manufacturer's development board, same access point, same place. More than 5 dB less means a problem in placement or case.

## Will it reach?

Received power = transmitted power + both antenna gains − free-space loss − walls. Loss at 2.45 GHz: 40 dB at 1 m, 60 dB at 10 m, 70 dB at 30 m, 80 dB at 100 m; 7 dB more at 5.5 GHz, 9 dB less at 868 MHz.

*Example:* 18 dBm, module antennas of 0 dBi (count −3 with the case on each side), 30 m, two brick walls of 8 dB: 18 − 6 − 70 − 16 = −74 dBm. The chip hears −97 dBm at the lowest rate, so 23 dB remain. Plan 15 to 20 dB for people, reflections, and orientation: it works, without much reserve.

Every 6 dB are a factor of 2 in free distance. The cheap decibels lie in the antenna area and the case, not in the transmitter.

## The board disturbs its own radio

Noise of the own electronics makes the receiver deaf, long before a limit is exceeded. Range is short though transmission is fine.

- Sources: converters and their harmonics, display and camera lines, SPI flash, DDR, USB 3 (2.4 GHz directly), class-D amplifiers.
- Distance: noisy parts at the other end. Inductors shielded. Clocks with series resistors, inner layers.
- Check: RSSI and packet loss with each part switched off in turn. Received noise with a coax loop at the antenna.
- Clock whose harmonic falls into the channel: shift the frequency.

## Several radios

- Wi-Fi, Bluetooth, and Thread at 2.4 GHz in one chip share the antenna by time. Plan throughput with it.
- Two devices: antennas far apart and turned by 90°, coexistence lines connected, 20 MHz channels.
- Cellular: other supply (2 A peaks for GSM), its own test duties.

**Satellite navigation:** active antenna or a patch of 18 to 25 mm looking at the sky, bias over 47 nH, filter before the amplifier when a transmitter is near. **NFC at 13.56 MHz:** a coil of 3 to 6 turns, 0.5 to 3 µH, tuned with C = 1 / ((2πf)² · L): 138 pF for 1 µH, less the input capacitance of the chip. No closed copper ring and no ground area behind it; metal behind it needs a ferrite sheet.

## Bare radio chip in addition

Crystal ±10 ppm, away from the antenna line, no vias in its lines. RF supply pins with own LC filter as drawn. Matching network at the chip directly, harmonics filter included. Four layers. Copy the reference layout including stackup, exactly.

## Check it with pcbcraft

**Every board with a radio gets the test `RadioIntegration`.** It finds copper of any kind in the area of the antenna on every layer, one via on an inner layer too, says whether the antenna is at the edge, and adds up the radiated power. The radio stands in `pcbcraft.yaml`, one entry for each band, mode, and antenna:

```yaml
product:
  radio:
    - { part: U1, name: stub antenna, band: 2.4GHz, power: 17dBm, gain: 2dBi, loss: 1dB }
```

The limits stand in the file of the test, and so does the area when the footprint has none, in millimetres as the footprint is drawn:

```json
{ "type": "RadioIntegration",
  "spec": {
    "project": "../../board.kicad_pro",
    "keepOut": { "U1": { "from": [-9, -15.75], "to": [9, -9.75] } },
    "radiated": [{ "band": "2.4GHz", "max": "20dBm", "source": "EN 300 328 V2.2.2, 4.3.2.2.3" }],
    "exposure": [{ "band": "2.4GHz", "max": "10W/m2", "distance": "20cm", "source": "1999/519/EC" }] } }
```

- Take power, gain, and loss from the datasheets, or ask the user. **Leave out what you do not know.** The test warns then, and that is the right answer: do not fill in a usual value. `external: true` is an antenna on a cable. `chains: 2` is a radio that sends from two outputs at once (MIMO), with the power of one of them. Without it the power has to be the sum.
- These two limits are for wideband radios at 2.4 GHz in the EU. For another band or market look the limit up, and write where you read it. Do not write one from memory.
- The area comes from the footprint. When the test finds none, read it in the datasheet. Best is a rule area on all copper layers in the footprint, because KiCad then keeps it free too.
- A power below the limit does not mean that the antenna is allowed. Tell the user to compare it with the antennas in the documents of the module, and also power settings, channels, and region of the firmware. Never say that the product complies: the manufacturer decides that.

More:

- `via-stitching` with `frequencyMHz` at 2450: it judges the entire board, so read only the RF area. `return-path` for vias.
- `geometry_dump` as a picture of each layer around the antenna: nothing may be in it. `geometry_is_occupied` for points of the area.
- `board-edge` can complain that ground is missing along the antenna edge. That is intended there: skip or accept it with a note.
- `inductor-leakage` for converters near the module.
- [rf-line](../scripts/rf-line.rhai) with `net=RF_OUT`: length, widths, vias in the line, the gap to the ground on the left and right, and the largest distance between ground vias on each side, beside the goal of λ/20.
- [plane-gaps](../scripts/plane-gaps.rhai) for the same net: the ground below has to be whole.
- Not measured: metal and plastic near the antenna, matching, impedance.

A keep-out zone in KiCad on *all* layers around the antenna prevents a later pour from filling it.

## Usual mistakes

- Module in the middle of the board because "it has its antenna on it".
- Ground free on top, but filled on the inner layers.
- Battery glued behind the antenna.
- External antenna with other gain than the certificate allows.
- Matching values copied from a board with another line and case.

# DCC: electrical design

**Read this when** a decoder, function decoder, accessory decoder, booster, or command station for DCC model railways is designed. Connectors in the vehicle: [dcc-interfaces](dcc-interfaces.md). Checked 2026-12-22; the electrical standard S-9.1 is under revision, so compare the values with the current edition before a claim of conformity.

**Ask or look up first:** scale, highest track voltage, motor type and stall current, functions and their current, RailCom yes or no, space, and whether analog operation is needed.

## The signal

A square voltage between the two rails, without a ground. The time between zero crossings carries the information, not the polarity.

| Quantity | Station sends | Decoder must accept |
|---|---|---|
| Half of a "1" | 58 µs (55 to 61) | 52 to 64 µs |
| Difference between the halves of a "1" | up to 3 µs | up to 6 µs |
| Half of a "0" | 100 µs (95 to 123) | 90 to 10,000 µs |
| Slope at −4 to +4 V | at least 2.5 V/µs | 2 V/µs |
| Preamble | at least 17 "1", 20 in service mode | works with 12, ignores fewer than 10 |

**Limit for firmware: a half below about 77 µs is a "1", above it a "0"**, halfway between 64 and 90. Stretched zeros are only for old analog vehicles: do not send them, but accept them.

| Peak voltage at the track | Station, lowest / nominal / highest | Decoder works from / survives |
|---|---|---|
| Below 16.5 mm gauge: N, TT | 8.5 / 12 / 22 V | 7 / 24 V; take 27 V for TT |
| H0, S, 0 | 8.5 / 15 / 22 V | 7 / 27 V |
| Larger | 8.5 / 18 / 24 V | 7 / 27 V |

## Decoder

### Input and supply

1. **Must: everything behind the track stands 27 V plus transients.** Sparks at the wheels and inductive loads make peaks. Start value: rectifier, motor bridge, output transistors, and regulator for **50 to 60 V**, capacitors 35 V (electrolytic) or 50 V (ceramic).
2. **Clamp** between plus and minus behind the rectifier: 26 to 28 V working voltage. It clamps near 42 to 45 V: hence the rating above, a 40 V part is *not* protected by it. In the smallest decoders the space is missing: then parts for 60 V, and nothing less.
3. **Rectifier:** four **fast or Schottky** diodes. The signal has about 8 kHz and steep edges; slow diodes conduct backwards for microseconds. Current: motor plus functions, and the charging peaks. Schottky leakage when hot counts.
4. **Decoder ground is the minus of the rectifier.** It is neither a rail nor the ground of the station. Programmer, serial adapter, and oscilloscope connected at the same time need isolation. A computer connected to a decoder on the track makes a short circuit through earth.
5. Supply of the controller: small buck or LDO for 50 V input or more. LDO: 22 V to 3.3 V at 20 mA is 0.4 W in the smallest space. Above about 15 mA take a buck.

### Reading the signal

One rail through a series resistor to a controller pin is enough. Relative to the decoder's ground a rail swings between about −0.7 V and the track voltage.

- **Start value:** 22 to 47 kΩ in series, clamp to supply and ground (outer diodes, or the ones in the chip up to their current limit; 27 V over 22 kΩ is 1 mA), 22 to 47 pF to ground. R · C below about 2 µs, otherwise the halves become unequal.
- Input with hysteresis. Timer capture instead of polling. Filter pulses below some microseconds: motor PWM and bad contacts make them.
- Read both rails when RailCom or the driving direction for analog is needed.

### Buffer

- **The voltage must hold during the RailCom gap of about 0.46 ms**, and the decoder must not take track current then. The diodes do that, if the buffer remains above the track voltage.
- C = I · t / ΔV. Electronics alone, 50 mA over 0.5 ms with a drop of 2 V: 13 µF that are *left at 22 V*. A 10 µF 1206 has only 1.5 µF left there, a 1210 X7R 50 V about 4.5: three of these, or 22 µF 35 V polymer or electrolytic ([components](components.md)). With the motor at 0.5 A: 125 µF. Or the motor is switched off in the gap: that is usual, and it is also the time to measure back-EMF.
- Dirty track: 20 ms at 100 mA and 6 V drop: 330 µF. Longer hold needs big capacitors with charging circuit.
- **Must: limit the charging current:**

| Case | Limit |
|---|---|
| After switching on | 100 mA up to H0, 500 mA for larger scales |
| After a short interruption | up to 3 × rated current, after 10 µs at most 1.5 × |
| More | Only with control: charging delayed at random by up to 10 s, off in programming mode, off below 8 V at the track |

- **Simple circuit:** capacitor charged through a resistor, discharged through a diode parallel to it. 220 Ω for 22 V and 100 mA. The resistor takes 2.2 W at the start, for some tenths of a second with 1000 µF: a pulse-rated 2512 or several in series. 1000 µF from 22 to 8 V run 100 mA for 0.14 s.
- **Must: a big capacitor can be switched off** by a MOSFET. In programming mode it would otherwise deliver the acknowledgement itself, so that the station sees nothing, and the decoder would not fall asleep when the voltage goes.
- Supercapacitors in series need balancing and a charging voltage limit. The voltage rises again through a boost converter with a diode.

### Service mode

- **Must: at most 100 mA from 100 ms after power-up**, buffer included, except during the acknowledgement. Start with motor, light, and big buffer off. Many stations limit to 250 mA, others to as much as 1 A: do not rely on it.
- **Acknowledgement:** at least **60 mA more, for 6 ms ± 1 ms**. Usually the motor, briefly in both directions, or a load resistor. A function decoder without a load needs one: a switched current of about 80 mA, or 100 Ω. The resistor has to give 60 mA at the *lowest* track voltage: 7 V behind the rectifier over 100 Ω is 70 mA, 14 V is 140 mA and 2 W for 6 ms.
- The mode ends 20 ms after the last valid packet.

### Motor

- H-bridge with integrated protection, or four MOSFETs, 50 V or more. Current limit in *hardware*.
- PWM above 16 kHz, 20 to 40 kHz for coreless motors. Back-EMF: PWM off for 0.5 to 1 ms, wait until the current has decayed (100 to 300 µs), then measure through a divider with RC.
- Bulk and 100 nF directly at the bridge, see [thermal-current](thermal-current.md). Braking feeds energy back into the buffer: the clamp must be able to take it.
- Suppression parts in old locomotives (coils, capacitors at the motor) falsify the back-EMF and load the bridge. Say it in the manual.

### Outputs

- Switched to ground with N-MOSFETs, load at U+. **Freewheel diode to U+** for relays, smoke units, couplers. 100 to 500 mA with current limit, or a resistor and short-circuit detection in firmware.
- Gate resistor to ground: outputs stay off while the controller starts.
- LEDs at U+: up to 22 V over the series resistor. 10 mA at 18 V is 0.18 W: 1206, or two parts. LEDs are bright enough with 1 to 5 mA.
- Reduce flicker: buffer the outputs together with the electronics.

### Fail-safe

Without valid packets for the time set, stop the motor. Detect analog operation by missing DCC, *not* by a constant voltage alone. After voltage returns: last speed only when the pause was short.

## RailCom

After each packet the station opens a gap in which the decoder sends.

| Event | Time after the last edge of the end bit |
|---|---|
| Gap begins | 26 to 32 µs |
| Channel 1 (2 bytes) | 80 to 177 µs |
| Channel 2 (6 bytes) | 193 to 454 µs |
| Gap ends | 454 to 488 µs |

- 250 kbit/s ± 2 %, so the crystal or a calibrated oscillator is necessary. One start bit, eight data bits, one stop bit, 4-of-8 code.
- **The decoder drives current:** "0" = 30 mA (+4/−6) at a track voltage up to 2.2 V, "1" below 0.1 mA. Edges below 0.5 µs. A current source from the own buffer with its own path to the rails, because the rectifier blocks this direction. Switched, protected against the full track voltage by diodes and transistor rated accordingly.
- The gap itself: station disconnects both rails from the supply and **connects them to each other**: drop at most 10 mV at 34 mA in the switch, 200 mV in the detector.
- **Detector:** above 10 mA is "0", below 6 mA "1". Resistor of at most 5 Ω with a comparator. Diodes only *antiparallel* to it, to carry the operating current past; in series they drop too much. At most two in series. Isolated output, since it lies in the track line.
- Everything that draws current in the gap (lamps, old decoders, filters) destroys the message. No capacitor at the track.

## Booster and command station

- **Output:** H-bridge from a regulated DC supply, 14 to 18 V for H0. Take one with 40 V and current for the short circuit, not only for operation. Loop of the bridge as in a converter.
- **Overcurrent:** detected within 500 ms at the latest (1000 ms for scales above 0 and for three-rail). In practice two stages: in *hardware* within microseconds against a hard short circuit, in firmware after 10 to 100 ms for wheels on a frog.
- **Restart limited in energy**, because the short circuit may still be there:

| Scale | Energy for each start | Average power |
|---|---|---|
| Z | 15 J | 6 W |
| N | 21 J | 8.4 W |
| H0, two rails | 24 J | 9.6 W |
| H0, three rails | 30 J | 12 W |
| 0 | 45 J | 18 W |
| Larger | 55 J | 22 W |

  Up to three times as much, if the station recognises charging capacitors by a rising voltage.

- **Current:** 3 A for H0, 5 A at most for larger. More melts wheels and wires. Divide the layout into districts instead.
- Dead time and edges: equal delay for both directions, otherwise the halves differ. Distortion through the booster at most 5 µs in total, 2 µs between the halves.
- **Interface for further boosters:** ±8.5 V and more on 100 Ω, input accepts ±7 to ±27 V, ignores below ±1.5 V, isolated by an optocoupler or a differential receiver with wide range. Fast optocoupler: slow ones distort the halves. Output off when no valid signal comes for more than 30 ms.
- Several boosters: grounds of their supplies joined by *one* separate wire or isolated inputs, never through the rails.
- Programming track: own output with current measurement, 250 mA, detection of 60 mA above the resting current. Filter against motor noise, measure the resting current first.
- Supply: transformer or adapter for toys and hobby, extra-low voltage. **Children and the track voltage: at most 24 V.** Mains never on the own board.
- Radio in the station: RED for the entire device, [compliance-eu](compliance-eu.md).

**EMC:** rails and layout wires are a large antenna, driven with a square wave with steep edges. Slope as slow as permitted (2.5 V/µs is the minimum; some 10 V/µs are enough), common-mode choke at the output, wires twisted and laid together, outgoing next to return.

## Accessory decoders

- Coil drives of turnouts: 1 to 3 A for 50 to 200 ms. From a capacitor with limited charging, not from the track directly. C = I · t / ΔV: 1 A for 50 ms with a drop of 10 V needs 5000 µF. Longer or stronger pulses need a supply that gives the current itself. **Limit the time in hardware too:** a coil that stays on burns.
- Freewheel diode for each coil, transistor for 60 V.
- Servos: 5 V with 1 A peaks for each, own converter, bulk 470 µF. Signal low at start, so that it does not twitch.
- Better supply from a separate source than from the track. Then isolation of the DCC input with a fast optocoupler and a diode antiparallel. From 7 to 27 V a single resistor gives either too little or too much current: use a type for 1 to 2 mA, or a small current source.

## Layout of a small decoder

1. Four or six layers, 0.6 to 0.8 mm thick, parts on both sides.
2. Track contacts → rectifier → buffer → bridge in one direction, wide. DCC input and controller on the other end.
3. Inner ground plane whole, thermal vias of the bridge into it. Heat goes out through the plane and wires.
4. Back-EMF divider and RailCom away from the bridge.
5. Bare metal in the vehicle: shrink tube or varnish, no pads at the edge.
6. Width for motor and track 1 mm and more on outer layers, [thermal-current](thermal-current.md).
7. Test pads for programming, reachable after assembly.

## Test

Lowest voltage 7 V, highest 27 V. Sudden reversal, motor stalled, output shorted, interruption of 20 ms, programming on a limited track, RailCom beside a second decoder, 100 mA at start measured. Reading service mode with stations from several makers.

## Check it with pcbcraft

- `VoltageRating` with the track rail at `"0V"` to `"27V"`. Its default asks for twice the voltage; for electrolytics 1.3 is enough, in the setting headrooms by reference: `{"C103": 1.3}`. `ResistorPower` for LED and charging resistors.
- `Divider` for back-EMF and voltage measurement, `TimeConstant` for the DCC input.
- [cap-loops](../scripts/cap-loops.rhai) with the motor bridge as its chip: way to its capacitors, vias in its pad. `net_dump` for the motor and track nets.
- Not measured: timing, inrush, heat of the bridge.

## Usual mistakes

- 25 V capacitors and 30 V transistors, "because the track has 16 V".
- Buffer without current limit: the station switches off when 20 vehicles are on the track.
- Controller ground connected to a rail for programming.
- Acknowledgement by a function decoder without a load.
- Slow optocoupler in the DCC input: "1" and "0" can no longer be separated.

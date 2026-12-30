# Testing the board

**Read this when** the first board is on the table, when a measurement looks strange, or before a visit to the test laboratory.

**Ask or look up first:** what equipment is there, expected voltages and currents, which firmware runs, and what must not break.

**Safety:** nobody works alone on mains. Lithium cells on a surface that does not burn, first start without the cell. When the board carries mains, ask for the experience of the user before giving steps.

## First power-up

1. **Look** with a magnifier: polarity, pin 1, solder bridges, missing parts.
2. **Resistance** between each supply rail and ground with the board off. Below some 10 Ω: search first. Compare with a second board.
3. **Laboratory supply with current limit**: 50 to 100 mA at first, lowest allowed input voltage. If the current goes to the limit: off, look for the warm place (finger with care, alcohol film, thermal camera).
4. Rails one after another. With links in the outputs: converter without load first, then connected.
5. Voltages, then ripple, then clock, then reset, then programming.
6. Only then motor, radio, cell, full voltage.
7. Heat after 10 minutes at full load; after an hour in the case.

Write values down. The second board shows whether it is a design or an assembly fault.

## Fault finding order

**Supply → reset → clock → boot pins → communication → firmware.** Most faults are in the first four.

- Divide in half: which half works?
- Change one thing, and measure again. Write it down.
- Known-good: module, development board, other supply, other cable.
- "Works when I touch it": open input, cold joint, crystal.
- "Works only without ...": supply peak, boot pin.
- Occasional resets: read the reset reason of the controller, then trigger the oscilloscope at the falling supply.

| Symptom | Look first at |
|---|---|
| Supply goes into current limit | Capacitor or diode reversed, chip turned by 180°, bridge under a QFN |
| Right voltage, nothing runs | Reset held low, boot pin, clock, second supply missing |
| Programmer finds nothing | Ground, data lines exchanged, reset, debug port switched off by firmware |
| Works cold, stops warm | Regulator, solder joint, saturating inductor |
| Works warm, not cold | Electrolytic, crystal margin, brown-out threshold |
| One board of ten fails | Soldering, tolerance at a limit: compare measured values, not only "works" |
| Fails only with the long cable | Voltage drop, reflections, ground shift |
| Fails when something else switches on | Shared supply or ground path, EFT, reset line |
| Current in sleep too high | Pull-ups against outputs, LED, regulator, unpowered chip fed through its pins, debug probe connected |

**Sleep current:** measure in the supply line, with a capacitor of 100 µF behind the meter so that the start does not trip its range. Then lift one consumer after another. A floating input alone can take 100 µA.

## Measuring correctly

- **Short ground at the probe.** The usual 15 cm lead forms with the probe capacitance a resonance near 100 MHz and shows ringing that is not there. Use the spring at the tip, or a soldered coax with 50 Ω.
- **Ripple:** bandwidth 20 MHz, AC coupled, at the output capacitor, probe 1:1 or coax. Full bandwidth afterwards for spikes.
- **Switch node:** 10:1 probe, 200 MHz and more, spring. Peak against the rating of the switch.
- **Load step:** switched resistor, 10 to 90 % of the load. One small swing back is good, several swings mean little phase margin.
- **Supply dip of a radio or motor:** trigger at the falling edge, measured at the *pin*.
- Current: resistor of 10 to 100 mΩ in the line, or current probe. Meters with their own resistance change low voltages.
- The ground lead of an oscilloscope is earth. Never clip it to a motor output, to a rail of the track, or to mains. Two channels and difference, or a differential probe. A laptop on its charger is earthed as well.
- Eye or timing at the *receiver*, not at the driver.

| Quantity | Oscilloscope setting | Good |
|---|---|---|
| Ripple | 20 MHz, AC, 10 mV/div, 2 periods | Below 1 % of the output |
| Spikes | Full bandwidth, 50 mV/div | Below 3 %, below 100 mV at logic |
| Load step | DC with offset, 100 µs/div | Below 5 %, one swing |
| Start | DC, 1 ms/div, input and output | Rises without a dip |
| Clock | 200 MHz and more, 10:1 with spring | Levels reached, no step in the middle of the edge |
| I2C | 5 µs/div | Rise time below the limit, low below 0.4 V |
| Reset | Single shot, falling edge | No dips |
| Inrush | Current probe or 50 mΩ | Below the limit of the source |

**Temperature:** a thermal camera reads bare metal far too cold: put matt tape or varnish on it. A thermocouple of thin wire with a drop of glue cools small parts by some degrees. Junction = measured top + P · 5 to 15 °C/W for plastic packages, more precisely with the ψ value of the datasheet. Add the difference between your room and the highest ambient.

## Converter: what to record

Output voltage at minimum, nominal, and maximum input; at no, half, and full load; ripple; peak at the switch node; temperature; start with load; short circuit when it may be shorted; behaviour when the input falls slowly.

## Emission at home

Shows causes and changes, not a pass. In this order:

1. **Loop probe over the board.** Small loop (10 mm) for location, larger (30 to 50 mm) for sensitivity, turned in both directions. Buy one or bend it from coax. Spectrum analyser with 50 Ω input: block DC and protect it from pulses.
2. **Note the frequencies** and match them with clocks and converters.
3. **Cable current: the most valuable measurement.** A clip-on ferrite with one turn of coax through it, or a current probe, on each cable. A calibrated probe gives microamperes:

   E [V/m at 10 m] ≈ 1.26 × 10⁻⁷ × f [MHz] × length [m] × I [µA]

   An estimate, exact only for cables short against the wavelength. Worked: 100 MHz, 1 m, 5 µA → 63 µV/m = 36 dBµV/m, 6 dB above the residential limit. **Goal: clearly below 1 µA for each metre of cable from 100 to 230 MHz**, below 2 µA under 100 MHz.
4. **Overload test:** 10 dB attenuator at the input. All lines must fall by 10 dB. If not, the analyser produced them.
5. **Antenna** in the open or a large room: at 3 m, device on a table of 0.8 m, both polarisations, two or more heights, device turned. First with the device *off*: that shows radio stations. At 3 m the limit is about 10 dB higher than at 10 m.
6. **Margin:** at home aim for 6 to 10 dB below. Errors of ±6 dB are normal even between laboratories, reflections in a room can make 20 dB.

**Reference device:** a unit that was measured in a laboratory, with exactly its cables and firmware. Measure it before each session at home: then differences count.

## Immunity at home

- ESD: an ESD gun, rented or bought. Without one there is no substitute that can be compared. Contact points: screws, connectors, buttons, a metal plate beside and below the device.
- Radio: handheld transmitter or telephone during a call at the cables, while sensor values are recorded.
- Supply: switch off for 10, 20, 100 ms; lower it slowly; relays on the same supply.

- **Fast transients without a generator:** a relay whose coil switches itself off through its own contact, on the same supply or with its wires tied to the cable for 30 cm. Crude and rude, but it finds weak resets.
- **Always record:** what the device did, how it recovered, at which level it began. The level at which it begins is the number to improve.

## Conducted noise at home

An artificial mains network is needed for numbers. For DC-supplied devices a simple one can be built: 5 µH in the line, 0.1 µF from the device side to the 50 Ω input through a 10 dB attenuator, 1 kΩ to ground, 10 µF at the source side. Compare with and without filter. Difference between the two lines shows ripple, their sum shows common mode: the two have different cures, see [emc-design](emc-design.md).

## Levels to expect

Residential area, current practice in the EU. The standard for the product decides. Checked 2026-12-22.

**Emission (class B):**

| Port | Frequency | Limit |
|---|---|---|
| Radiated, 10 m | 30 to 230 / 230 to 1000 MHz | 30 / 37 dBµV/m quasi-peak |
| Radiated, 3 m | same | 40 / 47 dBµV/m quasi-peak |
| Radiated, 3 m | 1 to 3 / 3 to 6 GHz | 50 / 54 average, 70 / 74 peak |
| Mains | 0.15 to 0.5 MHz | 66 falling to 56 quasi-peak, 56 falling to 46 average, dBµV |
| Mains | 0.5 to 5 / 5 to 30 MHz | 56 / 60 quasi-peak, 46 / 50 average |

Measured up to 1 GHz when the highest internal frequency is up to 108 MHz, to 2 GHz up to 500 MHz, to 5 GHz up to 1 GHz, above that five times the frequency, at most 6 GHz.

**Immunity:**

| Test | Level | After it |
|---|---|---|
| ESD | ±4 kV contact, ±8 kV air | Recovers by itself |
| Radiated radio field | 3 V/m, 80 MHz to 6 GHz | Works throughout |
| Radio on cables | 3 V, 0.15 to 80 MHz: mains always, signal and DC cables above 3 m | Works throughout |
| Fast transients | 1 kV mains, 0.5 kV signal and DC cables above 3 m | Recovers by itself |
| Surge, mains | 1 kV between lines, 2 kV to earth | Recovers by itself |
| Surge, network cable | 1 kV when it leaves the building, 0.5 kV inside above 30 m | Recovers by itself |
| Mains dips | Voltage gone for a half and for one cycle | Recovers by itself |
| Mains dips | 70 % of the voltage *left* for 25 cycles; gone for 5 s | User may restart |

Stored settings must never be lost, and a transmitter must not send unintentionally.

## Going to the laboratory

- **Pre-test** of half a day before the full test. Cheapest hours of the project.
- Take along: two units, one with changes prepared; all cables at the longest length sold; the adapter that is sold with it; laptop, soldering iron, ferrites, copper tape, capacitors, beads; schematic and layout.
- **Test firmware:** all functions at full load, radio on a fixed channel with permanent transmission and reception, display that shows errors, start without a user.
- Written test plan: operating modes, what counts as a fault, how it is noticed.
- Change one thing at a time. Everything that is fixed in the laboratory has to come into the schematic the same evening.

## Series

Test of each board: supply current, each voltage, programming, interfaces in a loop, radio strength against a reference, serial number. 30 to 60 seconds. Points for it are planned in the layout: [manufacturing](manufacturing.md).

**A record worth keeping** for each version of the board: date, serial number, hardware and firmware version, supply, room temperature; every rail with voltage, ripple, and current; clock frequency; temperature of the five hottest parts; received radio strength at the reference place; faults with cause and repair. One page. It answers "was it always like this?" a year later.

**Reading order for a foreign board without papers:** supply connector → fuse → converters and their outputs → controller by its marking → clock → connectors back to the chips. Measure resistances with the board off, compare with the datasheet of the chips.

## Check it with pcbcraft

- `board_summary` and `net_dump` to find points for the probe. `export_2d` with marks as a picture for the measuring list. `export_drawing` for the printed page.
- `cavity-resonance` lists plane resonances to compare with the measured lines. The test `SpectrumLimits` holds the CSV file of an analyser, a receiver, or a simulation against limits that you supply: the factors of probe and cable, detector, bandwidth, gaps, and the source that a peak fits. `harmonic-limits` does it for a few numbers without a file.
- pcbcraft measures no hardware.

## Usual mistakes

- Ringing "found" that belongs to the ground lead.
- Ripple measured at the end of a wire.
- First start directly with cell and motor.
- Emission measured with firmware that sleeps.

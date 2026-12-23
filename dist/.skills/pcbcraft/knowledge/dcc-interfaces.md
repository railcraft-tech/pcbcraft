# DCC: decoder interfaces

**Read this when** a decoder has a standard connector, or a board for a vehicle has a socket for one. The circuit behind it: [dcc-electrical](dcc-electrical.md).

Editions: NEM 658 (PluX), 660 (21MTC), 662 (Next18), 664 (E24), all **2025**; SUSI: draft of S-9.4.1 of June 2025. Pin tables compared with text and drawings on 2026-12-22. For a product compare again with the edition that is valid then.

**Ask first:** decoder or vehicle board? Room (length, width, *height*)? Current of the motor? Sound? How many functions, and which of them with logic level?

## Which connector

| | PluX22 | 21MTC | Next18 / Next18S (sound) | E24 |
|---|---|---|---|---|
| For | H0 and larger | H0 and larger | N, TT, small H0 | N, TT, small H0 |
| Decoder at most, mm (L × W × H) | 30 × 16 × 6; older ones 35 long | 30 × 15.5 × 6.5 | 15 × 9.5 × 2.9 / 25 × 9.5 × 4.1 | 19.5 × 8.4 × 2.6 |
| **Reserve in the vehicle** | 35 × 16 × 6 | 31 × 16; free of parts below (compact) | S: width 10.5 for older ones | As decoder, plus connector height |
| Pins on | Decoder | Vehicle | Socket in vehicle, plug on decoder | Socket in vehicle, plug on decoder |
| Pitch | 1.27 mm | 1.27 mm | small board connector | small board connector |
| Contact | 1 A | 1 A | 0.5 A, doubled ones 1 A | 0.3 A, doubled ones 0.6 A, track 3 A |
| Wrong insertion | Pin 11 missing | Pin 11 missing | Symmetrical assignment | Symmetrical assignment, plus a part as a stop |

PluX12 and PluX16-S (sound) are no longer recommended for new developments.

## Pins

| Function | PluX22 | 21MTC | Next18 | E24 |
|---|---|---|---|---|
| Track right | 12 | 22 | 1, 18 | X2A, X2B |
| Track left | 14 | 21 | 9, 10 | X1A, X1B |
| Motor + | 8 | 19 | 2 | 6, 7 |
| Motor − | 10 | 18 | 11 | 4, 5 |
| U+ (plus behind the rectifier) | 9 | 16 | 6, 15 | 17 |
| GND (minus behind the rectifier) | 5 | 20 | 5, 14 | 3, 22 |
| Capacitor plus | 6 | – (at U+) | – (at U+) | 8 |
| Logic supply 1.8 to 5.7 V, optional | – | 12 | – | 18 |
| Light front F0_f | 7 | 8 | 8 | 9 |
| Light rear F0_r | 13 | 7 | 17 | 10 |
| AUX1 | 16 | 15 | 3 | 11 |
| AUX2 | 18 | 14 | 12 | 12 |
| Speaker A | 15 | 9 | 16 (S only) | 2 |
| Speaker B | 17 | 10 | 7 (S only) | 1 |
| Train bus clock / GPIO | 3 (GPIO_A) | 5 (GPIO_C) | 4 (GPIO_A) | 23 (GPIO_A) |
| Train bus data / GPIO | 4 (GPIO_B) | 6 (GPIO_D) | 13 (GPIO_B) | 24 (GPIO_B) |
| Further GPIO | 1 (GPIO_C) | 1 (GPIO_A), 2 (GPIO_B) | – | 19 (GPIO_C) |
| AUX3 | 2 | **13 logic** | 4 instead of clock, logic | **21 logic** |
| AUX4 | 19 | **4 logic** | 13 instead of data, logic | **20 logic** |
| AUX5 | 20 | **17 logic** | **16 logic** (without sound) | 16 |
| AUX6 | 21 | **3 logic** | **7 logic** (without sound) | 15 |
| AUX7 | 22 | 1 instead of GPIO, logic | – | 14 |
| AUX8 | 3 instead of clock, logic | 2 instead of GPIO, logic | – | 13 |
| Key | 11 | 11 | – | – |

"Logic" means: no power. Such an output only controls a transistor on the vehicle board. **The bus and GPIO pins are logic too.** Only F0_f, F0_r, and the AUX outputs without "logic" switch a load to GND, with U+ as the plus.

- Right and left are seen in the forward direction. In analog operation right is connected with motor +, left with motor −.
- Separate tail light: AUX1 for driving backwards, AUX2 for driving forwards.
- The bus and GPIO pins have a third use as logic outputs: PluX22 pin 1 AUX10 and pin 4 AUX9, 21MTC pin 5 AUX9 and pin 6 AUX10, E24 pin 19 AUX10, pin 24 AUX11, pin 23 AUX12.
- PluX22 numbering: odd pins in one row, even ones in the other, 1 opposite 2. 21MTC: 1 to 11 in one row, 12 to 22 back in the other, so that 1 is opposite 22. Next18: 1 opposite 18. E24: 1 opposite 24.

## 21MTC: two ways to install, mirrored

**The most frequent cause of dead vehicle boards.**

- **Compact:** the decoder lies flat on the board, its socket faces *up*, the vehicle pins pass through the decoder board. Below it an area of 31 × 16 mm without parts.
- **Rotated:** the decoder stands higher, socket facing *down* to the vehicle board. The assignment on the vehicle board must then be **mirrored at the line through pins 6 and 17**: 1 exchanges with 11, 12 with 22, 2 with 10, and so on. The key pin is then at the other end.

**The direction of the numbers shows a mirrored connector without a look at the nets.** Seen from the side on which the connector sits:

| | Numbers run |
|---|---|
| 21MTC, vehicle board, compact; and the socket on a decoder | Counter-clockwise, as with an ordinary chip |
| 21MTC, vehicle board, rotated | Clockwise |
| PluX22, socket on a vehicle board | Counter-clockwise |
| PluX22, pins below a decoder | Clockwise from below, counter-clockwise from above |
| Next18 and E24, plug on a decoder | Counter-clockwise |
| Next18 and E24, socket on a vehicle board | Clockwise, because it faces the plug |

A library footprint for the vehicle side of Next18 or E24 is often numbered like a chip. Then either footprint or symbol has to be turned over: compare with a real decoder.

Before the order: print the board 1:1, lay a real decoder on it, and check pins 11, 16, 20, 21, 22. State in the schematic which variant it is.

## Electrical rules for both sides

- **Logic outputs:** at most 0.5 mA. Decoder: off ≤ 0.4 V, on ≥ 2.4 V. Vehicle board: must take ≤ 0.8 V as off and ≥ 2.0 V as on.
- **Must: pull-down at the gate of each load switch on the vehicle board**, 47 to 100 kΩ (at 2.4 V below 0.1 mA). While the decoder starts, logic outputs float or are undefined.
- A MOSFET there needs a specified on-resistance at **1.8 V** gate voltage, and must be off at 0.8 V. A bipolar transistor takes 10 kΩ or more at the base, because of the 0.5 mA, and then switches only some milliamperes.
- A GPIO pin used as an output can have the 10 to 50 kΩ pull-up of the decoder on it at start. It wins against that pull-down. Do not use such a pin for smoke units, couplers, or anything that moves.
- Amplified outputs: current according to the decoder; Next18 and E24 100 mA for each output.
- **GPIO as input:** switched to GND. Pull-up 10 to 50 kΩ in the decoder. Reed switches and cam contacts therefore against GND. Analog: at most 3.3 V, the input has more than 100 kΩ; PluX22 pin 1, 21MTC pins 1 and 2, E24 pin 19, none at Next18.
- Bus pins have 470 Ω in series in the decoder.
- **A speaker output used as a function output** must not see more than 3.3 V when off. Otherwise a sound decoder plugged in later is destroyed. The same place for AUX5/AUX6 and speaker at Next18: the vehicle board must survive both.
- The optional logic supply is only for bus modules, not for LEDs. Not every decoder has it.

## Vehicle board

1. **Do not connect an own rectified plus to the U+ of the decoder.** Two sources would work against each other, and the RailCom gap fills. Own rectifier for own electronics: then its *minus* is not the same as decoder GND either, except through its diodes.
2. **External buffer capacitors:** at the capacitor pin (PluX22, E24) or U+ (21MTC, Next18). **The vehicle board limits the charging current**: resistor and diode, or a charging circuit, see [dcc-electrical](dcc-electrical.md). Voltage of the capacitors: E24 asks for at least 16 V for electrolytics and 25 V for tantalum. These are minima. For a track with up to 22 V, and 27 V to be survived, choose 35 V electrolytics. No tantalum there.
3. Lead unused pins to solder points.
4. Track and motor lines 1 mm wide or more, on 35 µm.
5. LEDs with resistors for 22 V, not only for 14: loss and brightness.
6. **Operation without a decoder:** prepare a bridge plug: track right with motor +, left with motor −, and F0_f with left, F0_r with right, U+ with both sides over two diodes. PluX22: 12–8 and 14–10. 21MTC: 22–19 and 21–18. Next18: 1/18 with 2, 9/10 with 11. E24: X2A/X2B with 6 and 7, X1A/X1B with 4 and 5.
7. Suppression: 100 nF or less at the motor, coils only if the vehicle really needs them. Large capacitors disturb back-EMF and RailCom.
8. No bare copper, vias, or screws below the decoder: insulation or mask *and* distance.
9. Free pin length: PluX22 needs 3 to 4 mm pins and 4.5 mm depth for them below the socket plane.
10. Name of the interface on board and packaging.

A board must work with a decoder that has fewer functions: nothing on the board may depend on a higher output or a bus to give light and driving.

### Circuits for the vehicle board

Start values for a track voltage up to 22 V:

- **LED at an amplified output:** U+ → resistor → LED → output. 4.7 kΩ gives 2.3 mA at 14 V and 4 mA at 22 V, 80 mW. White LEDs in one string of two halve the loss.
- **Load at a logic output:** pin → 1 kΩ → gate of an N-MOSFET (60 V, on-resistance given at 1.8 V), 47 to 100 kΩ from gate to GND, load between U+ and drain, diode across coils.
- **Same brightness on DCC, analog, and with a weak track:** a constant-current source of 2 to 5 mA for each string instead of the resistor.
- **Interior lighting without flicker:** own rectifier, 220 Ω or more (below 100 mA when charging, pulse-rated), 220 to 470 µF 35 V, then the current source. Its minus stays away from decoder GND.
- **Smoke unit 100 to 200 mA:** 2 to 4 W of heat, so nothing of plastic beside it. Above the 100 mA that many outputs allow, an own MOSFET. Fuse of 0.25 A in series, because it is the part that burns.
- **Coupler:** pulse of 0.2 to 1 s, then holding with PWM of 20 to 40 %. State the limit in the manual, because the coil burns in continuous operation.
- **Reed switch:** between GPIO and GND, 1 nF beside the pin. **Hall sensor:** own supply with 100 nF, its open-drain output to the GPIO with a pull-up.
- **Bus module:** clock and data side by side with GND between, below 200 mm.

## Decoder

- Dimensions are maxima including parts and solder. E24: at most 0.7 mm part height below, Next18: 1.5 mm, only 0.5 mm between 5.4 and 5.9 mm from the edge, nothing nearer to the plug.
- Distance from edge to connector centre: PluX 3.6 mm, 21MTC 2.8 mm exactly, Next18 2.5 mm, E24 1.6 mm.
- All logic outputs with a defined state as early as possible. State in the manual the current for each output and in total.
- Speaker impedance in the manual, Next18S 4 to 8 Ω.

## SUSI and train bus

Bus for sound and function modules.

| Plug | Order | Current |
|---|---|---|
| microSUSI | 1 GND, 2 data, 3 clock, 4 V+ | 200 mA |
| classic | same | 1 A |
| powerSUSI | 1 trigger, 2 GND, 3 data, 4 clock, 5 V+ | 2 A |

- V+ is the rectified track voltage, *not* a logic supply. Design for 27 V, as the decoder. Modules need a diode against reversed polarity.
- 470 Ω in data and clock at *both* ends. Pull-up of 15 kΩ or more for data in the host. High from 0.7 × Vcc.
- Clock rests low. Data changes with the rising edge and is read with the falling one. Half period at least 10 µs, one bit at most 500 µs.
- At most 20 cm of line and three modules.
- **5 V and 3.3 V:** every module must tolerate 5 V. Hosts that work only with 3.3 V are marked as such, or have a level shifter. A plain pull-up to 5 V at a 3.3 V controller does not work: its protection diode holds the line near 3.8 V, and current flows into the supply.
- Old modules from before may expect 5 V.

## Check it with pcbcraft

- [decoder-pins](../scripts/decoder-pins.rhai) with `ref=J1` and `type=21mtc` (or plux22, next18, next18s, e24): every pin with its function and its net, contacts that have to be joined, the pitch, and the direction of the numbers. It warns when a net name such as AUX3 lies on another pin. Read the list yourself: it cannot know what a net named OUT5 is.
- `geometry_find_symbol` for position and numbers of the pads: pin 1, key pin, mirrored variant. `export_2d` with labels for the comparison 1:1.
- `geometry_get_distance_between` for the free room below the decoder.
- `VoltageRating` for buffer capacitors, `ResistorPower` for LEDs.
- Not measured: height, current of contacts, the choice between compact and rotated.

## Usual mistakes

- 21MTC mirrored.
- Logic output of 21MTC used directly for a lamp: AUX3 to AUX6 have no power there.
- Load switches without pull-down: smoke unit or coupler works for an instant at each switch-on.
- Tables from the edition of 2022 or from a shop.
- Buffer capacitor directly from U+ to GND.

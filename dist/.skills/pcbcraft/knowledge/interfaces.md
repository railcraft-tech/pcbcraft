# Interfaces

**Read this when** a crystal, reset, I2C, SPI, SD card, UART, CAN, RS-485, or Ethernet is on the board. USB: [usb](usb.md).

**Ask or look up first:** speed, cable length, number of participants, whether the other end has its own supply, and the levels: 1.8, 3.3, or 5 V.

## Any line that leaves the board

At the connector, in this order: clamp → series element (resistor or bead) → controller. Start value for slow inputs: clamp, 100 Ω to 1 kΩ, 1 to 10 nF. Every such line needs it, the supply too. See [emc-design](emc-design.md). Between boards with separate supplies: common ground first, or isolation.

## Crystal

- **Load capacitors:** C1 = C2 = 2 · (CL − C_stray), C_stray 3 to 5 pF. Example: CL 10 pF, stray 4 pF → 12 pF. C0G, 5 %. CL is a property of the *crystal*, given in its order number.
- **Does it start?** Gain margin = g_m / (4 · R · (2πf)² · (C0 + CL)²) with R as ESR (plus series resistor). **At least 5.** The chip's datasheet gives g_m, or directly the highest ESR and CL. Small crystals have more ESR.
- *Example:* 25 MHz, ESR 60 Ω, C0 5 pF, CL 10 pF needs 4 · 60 · (2π · 25 MHz)² · (15 pF)² = 1.3 mA/V. A chip with 5 mA/V has a margin of 3.8: **too little.** With CL 8 pF it is 5. An 8 MHz crystal in the same place has a margin above 20.
- Drive level below the limit of the crystal; otherwise a series resistor at the output.
- 32.768 kHz: very weak drive. ESR below 70 kΩ for many chips, CL 6 to 9 pF usually, clean board, nothing beside it.
- Radio chips need ±10 ppm or as specified, capacitors tuned on the finished board. Modules have the crystal inside.

**Layout:** within 5 mm of the pins, both tracks short and alike, no vias. Capacitors beside the crystal, ground directly into the plane. Ground plane below stays whole, no other track below or beside. For a radio chip keep a few millimetres between crystal and chip when its guide asks for it.

## Reset and boot

- Defined level: 10 kΩ pull-up and 100 nF to 1 µF at the pin. Never an open reset pin, never a long line to a button without the capacitor at the chip.
- The RC is only good for supplies that rise fast. With a slow or sagging supply use a supervisor.
- **Boot pins** (strapping): look up which level is read at reset, and check what the attached circuit does at that moment: LEDs, pull-ups of an I2C bus, a card, a display. No large capacitor at them.
- Example ESP32-C6: GPIO8, GPIO9, GPIO15, MTMS, MTDI are strapping pins. GPIO9 high starts normally; GPIO9 low with GPIO8 high starts download; both low is not allowed.
- Automatic reset by the serial adapter: the circuit of the reference board, and buttons in addition.

## I2C

- **Pull-ups once for each bus**, not on each module. R_min = (VDD − 0.4 V) / 3 mA: about 1 kΩ at 3.3 V. R_max = t_r / (0.85 · C_bus).

| Speed | Rise time | R_max at 100 pF | at 200 pF |
|---|---|---|---|
| 100 kHz | 1000 ns | 11.8 kΩ | 5.9 kΩ |
| 400 kHz | 300 ns | 3.5 kΩ | 1.8 kΩ |
| 1 MHz | 120 ns | 1.4 kΩ | needs a stronger driver |

- Start value: 4.7 kΩ at 100 kHz, 2.2 kΩ at 400 kHz. Bus capacitance: 5 to 10 pF for each device, 1 pF for 10 mm track, 50 to 100 pF for 1 m cable.
- Pull-up to the lowest voltage of all participants, or a level shifter. Two addresses must not be equal.
- It is made for one board. For a cable above about 0.5 m: 100 kHz or slower, ground between SDA and SCL, or a buffer or differential driver.
- A participant without supply can block the bus. Provide a reset or a way to clock the bus free.

## SPI

- **Series resistor of 22 to 33 Ω at the driver** of clock, and at MOSI. MISO: at the *peripheral*.
- Clock not beside chip-select or analog. Pull-up on each chip select, so that nothing is selected during start.
- Several devices: pass from one to the next, no star. Above about 20 MHz or 100 mm look at the timing: the way there and back counts.
- Some devices do not release MISO when unselected.
- Quad flash: as short as possible, equal within some millimetres, supply capacitor at the flash.

**Timing in short:** half a clock period has to cover the output delay of the controller, the way there, the output delay of the peripheral, the way back, and the setup time of the controller. A flash with 7 ns, 100 mm of track there and back (1.3 ns), and a controller with 5 ns output delay and 5 ns setup need about 18 ns: up to 27 MHz. When reading fails and writing works, this is the reason: lower the clock or shift the sampling point.

## I2S, PDM, addressable LEDs, 1-Wire

- **I2S:** 22 to 33 Ω in bit clock and word clock at the driver. Bit clock away from the analog output. Master clock only when the codec needs it. Data names are seen from the chip where they stand: DIN of the codec is the output of the controller.
- **PDM microphone:** clock of 1 to 3 MHz, 22 Ω, data with a level only for one half of the clock. Two microphones share the line, the select pin separates them.
- **Addressable LEDs of the 5 V type** want 3.5 V as high. A 3.3 V pin works on the table and fails in the frost: level shifter of the HCT type at 5 V, 100 to 330 Ω behind it, 100 nF at each LED, 470 to 1000 µF for each metre. 60 mA for each LED in white: feed long strips from both ends.
- **1-Wire:** 4.7 kΩ, over 10 m cable 2.2 kΩ. Line, no star. Clamp at the connector.

## SD card

- 10 kΩ pull-up on CMD and DAT0 to DAT3, also in SPI or one-bit mode. DAT3 decides the mode at start. Check the pull-ups against boot pins.
- 22 to 33 Ω in the clock at the controller. Lines 50 Ω, equal within about 1 to 2 mm at high speed, one layer, below 50 mm if possible.
- Supply: 100 to 200 mA peaks and more, 10 to 22 µF and 100 nF at the socket. A MOSFET for the supply lets a hanging card be restarted.
- Clamp array at the socket: the user touches the card.

## UART

- **TX to RX.** Mark on the silkscreen from which side it is named.
- 100 to 470 Ω in series in both lines slow the edges and limit what flows into an unpowered board: 27 mA at 100 Ω, 6 mA at 470 Ω. That can still half wake a chip. When one side may be off, take a buffer that is high-impedance without supply.
- 5 V at a 3.3 V input only when the pin tolerates it.
- For cables above about 1 m: RS-232, RS-485, or CAN.

## Level shifting

| From → to | Take |
|---|---|
| 5 V output → 3.3 V input, slow | 10 kΩ above 20 kΩ, or 1 kΩ in series when the pin tolerates 5 V |
| 3.3 V output → 5 V input | Nothing, when it is a TTL type (high from 2.0 V). HCT buffer when it needs 3.5 V |
| Open drain in both directions (I2C) | One N-MOSFET for each line, gate at the lower supply, source at the lower side, a pull-up on both sides. Up to 400 kHz |
| Several fast lines | Shifter with a direction pin. Types with automatic direction get stuck with pull-ups and long lines |
| 1.8 V → 3.3 V | Always a shifter |

A shifter with one supply off should be high-impedance: look for this line in the datasheet.

## CAN

- **120 Ω at both ends of the bus, nowhere else.** For one's own board: switchable by jumper. Better *split*: 2 × 60 Ω with 4.7 nF from the middle to ground.
- Line, not star. Stubs below 0.3 m at 1 Mbps. Lengths: 40 m at 1 Mbps, 100 m at 500 kbps, 500 m at 100 kbps. Above 100 m: Mbps × m ≤ 50.
- Clamp for CAN with 24 V working voltage at the connector, common-mode choke prepared and bridged.
- 3.3 V and 5 V transceivers understand each other. Ground line in the cable. CAN FD needs a transceiver for that speed and shorter stubs.
- Slope control where the speed permits it.

## RS-485

- Twisted pair, 120 Ω at both ends. **Third wire for ground.** "Two wires are enough" works until the potential between the devices exceeds −7 to +12 V.
- **Idle level:** when nobody sends, A−B must be above +200 mV. Either a transceiver with fail-safe for *open, shorted, and terminated idle* lines, or bias resistors, once on the bus, about 560 Ω to 5 V and to ground with two 120 Ω terminations.
- 32 unit loads. Transceivers with 1/8 load permit 256, bias resistors take up to 20 of the 32.
- Stub: travel time below a tenth of the rise time. 10 ns: 0.2 m; 100 ns: 2 m. **Choose a slow transceiver** when the speed permits it.
- Length × bits per second below 10⁷ m·bit/s as a careful rule: 100 m at 100 kbps.
- A and B are named differently by manufacturers. Write + and − on the board.
- Driver enable with pull-down, so that the bus is free during start. Receiver enable so that RX is not open: pull-up at RX.
- Clamp made for −7 to +12 V. Between buildings: isolation and surge protection.

## Ethernet

- 100 Ω pairs from chip to transformer, below 50 mm, equal within 1.3 mm for 10/100 and 0.5 mm for Gigabit, 0.8 mm and more between pairs. MII or RGMII lines 50 Ω, below 150 mm, the receive group equal in itself and the transmit group in itself. RGMII needs a clock delay: either in the chip or in the layout, once.
- Terminations as in the datasheet: many chips have them inside.
- **Connector with integrated transformer** is the default. With a separate transformer: no copper on any layer below it, and between transformer and connector only the pairs.
- Chassis area below the connector, at least 0.5 mm from ground on all layers. Metal case: to the case. Plastic case: joined to ground near the connector by 1 nF 2 kV and 1 MΩ, or directly; prepare both.
- Bob Smith termination (75 Ω with 1 nF 2 kV) for unused pairs and centre taps, when the connector does not contain it.
- Clamps between chip and transformer. Reset and clock of the PHY, address pins and LED pins are often boot pins.
- Power over Ethernet: buy the module, or a full reference design including isolation.

## Industrial inputs and outputs

- **24 V digital input:** on from 15 V, off below 5 V, 2 to 15 mA. Optocoupler with two 2 kΩ 1206 in series (0.2 W together at 30 V): 6 mA at 24 V. Diode antiparallel to the LED, 1 nF to 10 nF, filter of 1 to 3 ms in firmware. A Zener of 5.1 to 5.6 V in series makes the threshold clear and still leaves 2 mA at 15 V.
- **24 V output:** high-side switch with protection and a diagnosis pin. Clamp for coils inside it, its energy checked.
- **0 to 10 V in:** 100 kΩ above 33 kΩ gives 2.5 V, clamp, 10 nF. Out: amplifier from 12 V or more, 100 Ω in series, stands a short circuit.
- **4 to 20 mA:** 150 Ω gives 0.6 to 3.0 V. Below 3.6 mA is a broken wire. When 24 V can land there directly, the 150 Ω take 3.8 W: a PTC fuse or current limiter in the line, and 1 kΩ with a clamp in front of the pin.
- Terminals in groups with their ground. Mark the voltage.

## Programming and debugging

SWD needs SWDIO, SWCLK, GND, the supply as reference, and reset. JTAG in addition TDI and TDO. Lines below 150 mm, 22 to 100 Ω in series when they go out of the case, SWCLK with a pull-down, SWDIO with a pull-up of 10 to 100 kΩ. Serial port with TX, RX, and GND always reachable: it is the first thing you need when nothing works.

## Buttons, encoders, LEDs

- Button: pull-up 10 kΩ, 1 kΩ in series and 100 nF at the controller, clamp when it goes to the outside.
- LEDs at outputs: total current of the chip and of the port. An LED at a boot pin changes its level.

## Isolation

Digital isolators need a supply on both sides. The gap below is free on all layers. For safety against mains distances and approval of the part count: use the safety standard for the product.

## Check it with pcbcraft

- `io-filtering`, `esd-path`, `clock-routing`, `crosstalk`, `diff-pair-skew` (CAN and RS-485 are only named, because picoseconds do not matter to them; Ethernet fails above 50 ps when the net or sheet name has ETH or RJ45).
- `ParallelPassives` finds two pull-ups or terminations on the same nets. `TimeConstant` for reset. `Divider` for levels.
- [plane-gaps](../scripts/plane-gaps.rhai) for clocks and pairs. `net_dump` for stubs and lengths. `geometry_get_distance_between` for crystal and chip.
- `ERCValidator` for open inputs, as far as the symbols have correct pin types.
- Not measured: start of the crystal, bus timing, boot pin levels.

## Usual mistakes

- Load capacitors chosen equal to CL.
- Three modules with 4.7 kΩ each, plus the pull-ups of the board.
- CAN terminated on every board.
- LED or card at a boot pin: starts only without the card.

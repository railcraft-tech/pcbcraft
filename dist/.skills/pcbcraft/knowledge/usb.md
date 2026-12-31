# USB

**Read this when** a board has a USB connector or a USB chip.

**Ask or look up first:** speed (12 Mbps full speed, 480 Mbps high speed, faster), role (device, host, both), whether the board takes power, gives power, or both, and the shield question: plastic or metal case.

**The speed decides how strict the layout is.** The USB of most microcontrollers is full speed, 12 Mbps. Rules for 480 Mbps do no harm there, but do not spend a layer or an hour on them.

## USB-C as a device

- **Must: a separate 5.1 kΩ resistor to ground on CC1 and on CC2.** Two resistors. Joined pins with one resistor fail with cables that contain a marker chip: no supply at all. 1 % is the default; without them a C-to-C cable delivers nothing.
- D+ of both rows joined, D− of both rows joined (A6 with B6, A7 with B7), directly at the connector and short.
- VBUS: all four pins, ground: all four pins, SBU open.
- **How much current?** Measure the voltage at CC, as the source sets it:

| Voltage at CC | The source allows |
|---|---|
| below about 0.2 V | Nothing connected at this pin |
| about 0.25 to 0.6 V | Default: 500 mA after enumeration (900 mA for USB 3) |
| about 0.7 to 1.15 V | 1.5 A |
| above about 1.3 V | 3 A |

Without this measurement stay at 500 mA. More than 5 V needs a power-delivery chip; then VBUS can rise to 20 V, or 48 V with extended range, and **every part at VBUS has to stand it**, the clamp included.

- Suspend: a device that is powered by the bus draws at most 2.5 mA when the host sleeps, if it is to be conformant.

**The 16-pin socket for USB 2.0**, contact by contact. The symbol of the library has to agree with the footprint:

| Contacts | Signal | Goes to |
|---|---|---|
| A1, A12, B1, B12 | Ground | Plane, a via or two at each pad |
| A4, A9, B4, B9 | VBUS | Joined, then fuse or bead |
| A5 | CC1 | Own 5.1 kΩ to ground, and to the ADC when the current matters |
| B5 | CC2 | Own 5.1 kΩ to ground |
| A6, B6 | D+ | Joined |
| A7, B7 | D− | Joined |
| A8, B8 | SBU | Open |
| Shell | Shield | See below |

**A complete full-speed device**, start values: socket → clamp array for D+/D− and VBUS → 22 Ω in each data line at the controller, or 0 Ω when they are inside it → pins. VBUS: PTC fuse of 500 mA to 1 A hold current → 5.5 V clamp → 4.7 µF → regulator, whose input capacitor counts too: at most 10 µF together. Divider from VBUS to a pin. Both CC resistors within 10 mm of the socket.

## USB-C as host or source

- Rp on CC instead of Rd: to 5 V 56 kΩ (default current), 22 kΩ (1.5 A), 10 kΩ (3 A). A port controller does it more simply.
- **Must: no 5 V on VBUS before a sink is detected.** A power switch with current limit is needed.
- Short-circuit protection and report of overcurrent. Bulk capacitor of about 120 µF for each host port of the classic kind, behind the switch.

## VBUS

- **Must: at most 10 µF directly at VBUS**, and at least 1 µF, for a device. More capacitance goes behind a soft start or a load switch.
- **Must: no voltage back into VBUS** from another supply: diode, ideal diode, or power switch. Otherwise the board feeds the computer.
- Overshoot when plugged in: up to twice 5 V. Clamp with 5.5 to 6 V working voltage at the connector, because VBUS may be 5.5 V in normal use, or parts that stand 10 V and more. See [power-input](power-input.md).
- A device with its own supply switches its pull-up at D+ on only when VBUS is present. Take VBUS through a divider to a pin, for example 100 kΩ above 150 kΩ: 2.6 V at 4.4 V and 3.2 V at 5.25 V.

## Data lines

- **Controller first:** many have pull-up and series resistors inside. Then external ones are wrong. Otherwise as in the datasheet, usually 22 to 33 Ω in series for full speed.
- Provide the places for series resistors (0 Ω) at the *controller*. Useful for emissions at full speed. At high speed only when the datasheet allows it.
- **ESD array** at the connector: below 1 pF for 480 Mbps, below 3 to 5 pF for 12 Mbps. Tracks pass *through* its pads: connector → array → controller. Type with a VBUS pin: connect it as shown in its datasheet.
- **Common-mode choke:** place prepared at 480 Mbps with long cables or strict emission limits, a type made for USB (90 Ω at 100 MHz common mode is common). It costs signal quality, so bridged first. No copper below on any layer.
- Never one pair to two connectors. For that a switch or hub.

## Serial adapter chip on the board

- The chip's I/O supply has to be the voltage of the controller, 3.3 V. Look which pin decides it.
- TX and RX through 470 Ω: when one side is off, at most 6 mA flow into it. To stop it altogether, a buffer that is high-impedance without supply.
- **Automatic reset and boot** for ESP32-class chips: two NPN transistors crosswise. The first has its base through 10 kΩ at DTR, its emitter at RTS, its collector at *reset*. The second has its base through 10 kΩ at RTS, its emitter at DTR, its collector at the *boot pin*. 1 µF at reset, 10 kΩ pull-ups. Both lines active together do nothing, so a terminal program that sets both does not hold the board in reset.
- A controller with its own USB needs none of this: D+ and D− to the socket, and pads for reset and boot in case the firmware blocks the port.

## Hub, several ports

A hub chip wants its own crystal, one supply switch for each port or one for all, 120 µF for each port behind the switch, and pairs of 90 Ω to every port. Count the supply: 500 mA for each port plus the hub. A port that feeds itself *and* is fed from a computer needs separation, see above.

## Layout

| Rule | 12 Mbps | 480 Mbps |
|---|---|---|
| Impedance | Not necessary below about 100 mm. A pair of usual width is enough | **Must:** 90 Ω ±10 % differential |
| Length on the board | Some hundred mm | Below about 100 mm, shorter is better |
| Difference in the pair | Not relevant | Below 0.5 mm; 25 ps is the limit |
| Plane below | Default | **Must**, unbroken, ground |
| Vias | Whatever is needed | None, or one pair with ground vias |
| Stubs | Below 20 mm | Below 5 mm, better none |
| Distance to other tracks | 2 track widths | 5 track widths, more to clocks and inductors |

Widths and gaps: [stackup-impedance](stackup-impedance.md). On two layers a 90 Ω pair needs ground beside it: 0.27 mm wide, 0.15 mm gaps.

Placement: connector at the edge, array within 5 mm behind it, then resistors at the controller. The controller at the connector rather than the connector at the controller. Crystal and converter inductor not beside the pair.

The crossing of the pair at a USB-C socket: A6/A7 and B7/B6 lie in mirrored order. Bring one of the lines with two vias, some millimetres long, below the pads. At 480 Mbps keep these pieces below 3 mm, on both lines alike.

## Shield of the connector

The shield carries ESD and cable noise. It needs a **short and wide** way to where that current can go.

| Case | Connection |
|---|---|
| **Plastic, no chassis** | Shield directly to the ground plane at the connector: all shield pins, two vias or more each. This is the default |
| **Metal** | Shield to the case at the connector, all around if possible (metal bracket, springs). The ground plane is bonded to the case at the same place |
| Metal case, ground must stay separated for DC (audio hum, industrial cabinet) | Shield to the case. Between case and ground at the connector 1 to 10 nF (rated 1 to 2 kV) parallel to 1 MΩ |

No ferrite and no RC in the shield of a plastic device: the cable then radiates with everything the bead holds back. If a design guide demands it, prepare a place and measure both.

Clamps go to the ground *plane* at the connector, through two vias or more, not through a thin track to the shield.

## Faster than 480 Mbps

5 Gbps and more: 85 or 90 Ω as specified, capacitors in the transmitting pairs (75 to 200 nF at 5 and 10 Gbps, 0402 or smaller, symmetrical), pair difference below 5 ps, at least four layers, no stubs, ground below pads removed only after a simulation. USB-C then needs a multiplexer for the two orientations or a chip that has it. Use a reference layout.

## First start

1. Without a computer: 5 V from a laboratory supply with current limit through the connector.
2. C-to-C cable, both orientations, then A-to-C.
3. Device appears? If not: supply, crystal frequency, D+ and D− exchanged, pull-up, cable without data lines.
4. Reset at plugging in or at high current: VBUS drop.

| Finding | First suspicion |
|---|---|
| Nothing with C-to-C, works with A-to-C | CC resistors missing or joined |
| Works one way round only | One CC resistor, or D+/D− of the B side not joined |
| "Device descriptor failed" | D+ and D− exchanged, crystal, supply dip, wrong pull-up |
| Appears and disappears | VBUS drop, reset by the inrush, ground at the connector |
| Works at a hub, not at the computer | Signal quality at 480 Mbps, or too much current before enumeration |
| Fails when the radio transmits | Supply peak, or the pair passes the antenna |
| Computer stays powered through the board | Current flows back into VBUS |

## Check it with pcbcraft

- `diff-pair-skew`: warns above 12.5 ps and fails above 25 ps when the net or its sheet has USB in the name, from the socket to the chip, for each row of a USB-C socket. A plain pair of D+ and D− only warns at 50 ps, so name the nets accordingly. `io-filtering`: fails a USB connector without clamp, choke, or bead nearby. `esd-path`: distance of the clamp, its way to ground, and whether the line passes it before the chip.
- `net_dump` for the lengths and vias of D+ and D−, and for both CC nets: each has to have its own resistor.
- `board_net_classes_add` with pair width and gap.
- `VoltageRating` for VBUS.
- `BoardStack` when the socket is on a board of its own: a ground pin within 5.5 mm of D+ and D− where they go over, and one within 15 mm of the socket.
- [plane-gaps](../scripts/plane-gaps.rhai) with both nets: `script_run` with the argument net=["USB_D_P","USB_D_N"].
- Not measured: impedance, stubs, capacitance of the clamp.

## Usual mistakes

- One 5.1 kΩ resistor on both CC pins.
- 47 µF at VBUS because of the radio.
- USB connector symbol whose D+ and D− follow another numbering than the footprint.
- 5 V rail of the board joined to VBUS and to the terminal for an external supply.

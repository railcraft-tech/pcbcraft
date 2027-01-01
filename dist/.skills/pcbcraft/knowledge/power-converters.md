# Power converters

**Read this when** a buck, boost, buck-boost, or LDO is designed, placed, or reviewed. What comes before it: [power-input](power-input.md). Chargers: [battery-charging](battery-charging.md).

**Ask or look up first:** VIN minimum and maximum, VOUT, load typical and peak, allowed ripple, switching frequency, and the pages "recommended components", "layout", and "output capacitor" of the datasheet. Many chips are stable only inside a window of L and C: the table there goes before the equations here.

## Which one

| Case | Take |
|---|---|
| (VIN − VOUT) · I below about 0.5 W, or a very quiet rail | LDO |
| VIN always above VOUT | Buck, synchronous |
| VIN always below VOUT | Boost. Its output is connected to the input through the diode, even when off |
| VIN crosses VOUT (Li-ion to 3.3 V) | Buck-boost, or an LDO/buck with low dropout when 5 to 10 % of the cell may stay unused |
| Input above 60 V, mains, or isolation needed | A ready module |

Above 40 V input at 3.3 V output look at the minimum on-time: D/f = 3.3/48/500 kHz = 140 ns. Not every chip can do it.

## Sizing: buck

- Duty cycle D = VOUT / VIN.
- **Inductor:** L = VOUT · (VIN − VOUT) / (ΔI · f · VIN), at the *highest* VIN. **Start value: ΔI = 30 % of the maximum output current** (20 to 40 %).
- Peak current = IOUT + ΔI/2. The saturation current of the inductor must be above the current *limit* of the chip.
- **Output capacitor:** C ≥ ΔI / (8 · f · ΔV) for ripple. For a load step it is usually more: C ≥ ΔI_step / (2π · f_c · ΔV), with f_c about f/10. Then take the value the datasheet needs for stability. **Write next to each capacitor how much of it is left at its voltage**, see [components](components.md).
- **Input capacitor:** its RMS current is up to IOUT/2, worst at D = 0.5. Ripple at the input: ΔV = IOUT · D · (1 − D) / (C · f), with the capacitance that is *left*. Start value at 500 kHz: 3 to 5 µF left for each ampere, plus 100 nF at the pins.
- Without a synchronous switch: the diode carries IOUT · (1 − D). Schottky.

*Example: 12 V to 3.3 V, 2 A, 500 kHz.*

1. ΔI 0.6 A gives L = 3.3 · 8.7 / (0.6 · 500k · 12) = 8 µH. With 6.8 µH: ΔI = 0.70 A, peak 2.35 A. The chip limits at 3.5 A, so take a saturation current of 4 A.
2. Input: two 10 µF 1206 25 V have 7 µF left at 12 V. Ripple 2 · 0.275 · 0.725 / (7 µF · 500k) = 0.11 V. Acceptable; two 1210 halve it. RMS current 0.9 A, shared.
3. Output: two 22 µF 1206 have 35 µF left at 3.3 V. Ripple 0.7 / (8 · 500k · 35 µF) = 5 mV. A load step of 1 A dips by 1 / (2π · 50k · 35 µF) = 90 mV, 3 %. When that is too much, add output capacitance if the datasheet allows it.
4. Loss with 100/60 mΩ switches and a 30 mΩ inductor: 0.28 + 0.12 + 0.06 (switching) = 0.5 W, about 93 %. At 45 °C/W the chip is 15 °C warmer than the board air.

## Sizing: boost

- D = 1 − VIN · η / VOUT, with VIN **minimum** and η about 0.85.
- **The switch carries more than the load:** I_peak = IOUT / (1 − D) + ΔI/2. 3 V to 12 V at 0.5 A is a peak near 3 A. A "3 A boost" gives 3 A in the switch, not at the output.
- L = VIN · (VOUT − VIN) / (ΔI · f · VOUT), ΔI 20 to 40 % of the *input* current.
- **The output capacitor takes the pulsed current** here: C ≥ IOUT · D / (f · ΔV), under bias. The buck formula gives far too little.
- Highest step-up in practice about 5 to 6 times. D above 0.85 meets the maximum duty cycle, and the losses grow quickly.
- A boost cannot be made fast: with a load step the output first falls, because the inductor charges longer. Give it more output capacitance than a buck, not a faster control loop.
- **Another coil or other output capacitors than in the datasheet can make it oscillate.** A boost answers a load step in the wrong direction at first, and a larger coil makes that slower. With the compensation inside the chip, compare L · IOUT / (VOUT · VIN · C) with the circuit of the datasheet, both at the highest load and the lowest VIN, and C as it is left at VOUT. What is inside the chip cancels. Above the value of the datasheet there is less phase margin than its makers had: add output capacitance, or take the smaller coil. Do not go beyond the output capacitance that the datasheet allows either, because that takes phase margin too. This holds for peak current mode with ceramic capacitors, and not for a buck. A load step on the first board decides.
- No short-circuit protection of the output unless the chip has an extra switch. Load disconnected when off only with such a chip.

*Example: Li-ion 3.0 V to 5 V, 1 A, 1 MHz.* D = 1 − 3 · 0.9 / 5 = 0.46. Input current 5 / (3 · 0.9) = 1.85 A. L 2.2 µH: ΔI 0.55 A, peak 2.1 A, so a chip with a switch limit of 3 A or more. Output for 30 mV ripple: 1 · 0.46 / (1 MHz · 0.03) = 15 µF *left at 5 V*: three 10 µF 0805 25 V, or one 22 µF 1206 plus one 10 µF.

## Feedback, frequency, start

- Divider current at least 100 times the input current of FB; total resistance 50 to 200 kΩ. Higher saves microamperes and picks up noise. Calculate VOUT with the tolerance of reference and resistors.
- Higher frequency: smaller parts, more loss, more emission. 400 kHz to 1 MHz is a good middle. Keep away from bands that the product receives.
- Light load: pulse skipping saves current and makes low-frequency ripple. For an ADC, audio, or radio, choose forced PWM when the chip has it.
- *Example:* reference 0.8 V, 31.6 kΩ above 10 kΩ gives 3.33 V. With 1 % reference and 1 % resistors: 3.25 to 3.41 V.
- **Enable from a divider:** an exact starting voltage with hysteresis. With a weak source this prevents endless restarting. *Example:* enable at 1.2 V, off at 1.1 V, 130 kΩ above 20 kΩ: on at 9.0 V, off at 8.25 V. More hysteresis with a resistor from the output or power-good to the enable pin.
- A capacitor of 10 to 47 pF across the upper divider resistor makes the response faster. Only when the datasheet shows it.
- Soft start long enough that C · V / t plus the load stays below the current limit.

## The hot loop

**Must: close the loop of the switched current on one layer, as small as possible, over unbroken ground.** In it the current starts and stops within nanoseconds. A millimetre of track is close to 1 nH: 5 A in 5 ns through 20 nH is 20 V of overshoot.

| Topology | Hot loop | The capacitor that matters |
|---|---|---|
| Buck | Input capacitor → high-side switch → low-side switch or diode → input capacitor | **Input** |
| Boost | Switch → diode or synchronous switch → output capacitor → switch | **Output** |
| Four-switch buck-boost | Both | Input *and* output |
| Inverting buck-boost | Input capacitor → switch → diode → output capacitor | Between VIN and −VOUT, both |

The other capacitor of a buck or boost sees a triangle, not steps. It may be some millimetres further away. **The most common review mistake is to judge a boost by its input capacitor.**

A capacitor under the chip on the back is allowed when that loop, vias included, is shorter.

## Placement

In this order. **Start values** for chips up to about 5 A:

1. **Hot-loop capacitor at the pins.** Track VIN to capacitor plus ground back to the chip together **under 6 mm**. The smallest capacitor (100 nF, 0402) closest, the 10 µF next.
2. **Inductor:** the switch node under 4 mm. **Its copper as small as the current allows**: below 25 mm² for small converters. It is the antenna. No vias on it, no thermal area, no test point with a wire.
3. **Output capacitor of a buck** within 3 to 5 mm of the inductor; its ground near the ground of the chip, but not *between* input capacitor and chip.
4. **Bootstrap capacitor** at its pins, track 0.3 mm or wider.
5. **Divider and compensation at the FB pin**, under 4 mm. The long line is the one from VOUT, not the FB node.
6. **VOUT sense** taken behind the output capacitor, at least 10 mm away from inductor and switch node, best on the other side of the ground plane.
7. **Supply capacitor of the chip** (VCC, REGN, INTVDD) at the pin.

Ground: layer 2 whole under everything. Vias at the ground pad of each capacitor and in the exposed pad. The top ground of the hot loop is joined to the general pour by vias, not by a wide area through which its current can flow away. When the datasheet draws AGND separately, follow it, joined at one point.

**Inductor:** no copper on the *top* layer under an unshielded one. Ground on layer 2 stays. Turn it so that the end connected to the switch node is the winding start, marked with a dot, when it has one.

**Two layers:** the same, with the loop on top and the whole bottom as ground in this area. No other track may cut it. Add many vias. Works up to about 2 A; above that four layers.

## Ringing and snubber

Prepare the place for an RC from switch node to ground (0603 each) and for a resistor in series with the bootstrap capacitor (0 Ω first). Do not fit them before measuring.

1. Measure the ringing frequency f with a very short ground at the probe.
2. Add C_add from switch node to ground until f is half. Then the parasitic capacitance is C_p = C_add / 3.
3. L_p = 1 / (C_p · (2πf)²), R = √(L_p / C_p), C_snub = 3 to 4 × C_p.
   *Example:* 150 MHz falls to 75 MHz with 330 pF: C_p 110 pF, L_p 10 nH, R 10 Ω, C_snub 470 pF.
4. Loss about C_snub · V² · f_sw, most of it in R. In the example, 12 V and 500 kHz: 34 mW. V is the swing of the switch node: VIN in a buck, VOUT in a boost. Check the package.

First make the loop smaller. A bootstrap resistor of 2 to 10 Ω slows the rising edge and costs efficiency.

## LDO

- **Dropout** at the real current and temperature, and VIN minimum *with ripple*.
- Heat: [thermal-current](thermal-current.md).
- **Stability:** older types need ESR, newer ones need ceramic. Read which, and use at least the minimum under bias. Too much output capacitance is a long start with the current limit.
- Quiescent current for battery devices, reverse current when VOUT stays up while VIN falls.
- Input capacitor at the pin, output capacitor at the pin, area on the tab.

## Reading the datasheet

What to take from it before the layout, in this order:

1. The **typical application** nearest to your voltages, with its table of L, C, and resistor values.
2. **Current limit**, minimum and maximum. The inductor stands the maximum, the load gets the minimum.
3. **Minimum on-time and off-time** against your D and f.
4. Whether **output capacitance** is given as nominal or effective, and its *upper* limit.
5. The **layout figure**: which pads the input capacitor touches, where AGND goes, what lies under the chip.
6. What the unused pins want: open, ground, or a resistor. PG, SS, MODE, and SYNC differ from chip to chip.
7. Behaviour in light load, at overcurrent (hiccup or constant), and at overtemperature.

## Modules and ready converters

A module with a built-in inductor costs more and saves the hot loop, the choice of inductor, and most of the layout risk. Take one for small quantities, for a first radio product, and when nobody can measure the switch node. It still needs its input and output capacitors at the pins and copper for the heat, and its shielding is not perfect: the distance to the antenna stays.

## Several rails

- Power-good of one enables the next when an order is needed. FPGA, processors, and some radios do need it.
- Each converter gets its own branch from the input, with its own capacitor. Do not lead one through the pads of the other.
- Different switching frequencies beat against each other. Synchronise them or keep them well apart.
- Add test points at VOUT and power-good and a 0 Ω link or solder bridge in each rail for the first start.

## First measurement

Output at lowest, nominal, and highest input, each at no, half, and full load. Then: ripple with a short ground, switch node peak (below 80 % of its limit), step from 10 to 90 % load, start into full load, slow fall of the input, temperature after 10 minutes. How: [testing](testing.md).

| Finding | First suspicion |
|---|---|
| Output right without load, falls with it | Inductor saturates, current limit, lead resistance at the input |
| Whistles or ripple at some kHz | Pulse skipping, unstable loop, input that sags and recovers |
| Output a few per cent high at light load | Divider too large, or pulse skipping |
| Chip hot, output fine | Core loss, exposed pad not soldered, too high frequency |
| Dies at hot plug | Overshoot at the input: [power-input](power-input.md) |
| Output 10 to 20 % too high with noise | FB node picks up the switch node |

## Check it with pcbcraft

- `geometry_get_distance_between` for chip and capacitor, inductor, and divider. `geometry_find_symbol` for the pad positions.
- `converter-loop` measures the hot loop and looks for a small ceramic and a snubber. Goal: below 6 mm.
- [cap-loops](../scripts/cap-loops.rhai) with `chip=U3`, when `converter-loop` does not judge the chip: the way to each capacitor and back, its vias, and those in the exposed pad. Buck: the row of VIN and ground. Boost: VOUT and ground.
- `switching-copper` measures the switch node (warns at 25 mm², fails at 100). `inductor-leakage` measures the distance to sensitive parts.
- `Divider` with `expect` for VOUT, `VoltageRating` for the capacitors.
- `net_dump` on the switch node and FB: length, vias.
- Not measured: the area of the hot loop along the real copper, stability of the control loop, saturation, ripple. Say so.

## Usual mistakes

- Layout of the evaluation board copied, but with two vias in the hot loop.
- FB track along the inductor.
- Thermal relief on the ground pad of the input capacitor.
- A 4.7 µF 0402 at 12 V as "input capacitor": less than 1 µF.
- Boost dimensioned with the typical input voltage of a battery instead of the lowest.

# Power converters

**Read this when** a buck, boost, buck-boost, or LDO is designed, placed, or reviewed. What comes before it: [power-input](power-input.md). Chargers: [battery-charging](battery-charging.md).

**Ask or look up first:** VIN minimum and maximum, VOUT, load typical and peak, allowed ripple, switching frequency, and the pages "recommended components", "layout", and "output capacitor" of the datasheet. Many chips are stable only inside a window of L and C: the table there goes before the equations here.

## Which one

| Case | Take |
|---|---|
| (VIN − VOUT) · I below about 0.5 W, or a very quiet rail | LDO |
| VIN always above VOUT | Buck, synchronous |
| VIN always below VOUT | Boost. Its output is connected to the input through the diode, even when off |
| VIN crosses VOUT (Li-ion to 3.3 V) | Buck-boost, or an LDO/buck with low dropout when the last few per cent of the cell may stay unused |
| Input above 60 V, mains, or isolation needed | A ready module |

Above 40 V input at 3.3 V output look at the minimum on-time: D/f = 3.3/48/500 kHz = 140 ns. Not every chip can do it.

## Sizing: buck

- Duty cycle D = VOUT / VIN.
- **Inductor:** L = VOUT · (VIN − VOUT) / (ΔI · f · VIN), at the *highest* VIN. **Start value: ΔI = 30 % of the maximum output current** (20 to 40 %).
- Peak current = IOUT + ΔI/2. The saturation current of the inductor must be above the current *limit* of the chip.
- **Output capacitor:** C ≥ ΔI / (8 · f · ΔV) for ripple. For a load step it is usually more: C ≥ ΔI_step / (2π · f_c · ΔV), with f_c about f/10. Then take the value the datasheet needs for stability. **Write next to each capacitor how much of it is left at its voltage**, see [components](components.md).
- **Input capacitor:** its RMS current is up to IOUT/2, worst at D = 0.5. Ceramic, at least 10 µF nominal for each 1 to 2 A, rating 2 × VIN, plus 100 nF at the pins.
- Without a synchronous switch: the diode carries IOUT · (1 − D). Schottky.

*Example: 12 V to 3.3 V, 2 A, 500 kHz.* ΔI 0.6 A gives L = 3.3 · 8.7 / (0.6 · 500k · 12) = 8 µH, so 6.8 or 10 µH. Peak 2.35 A, take 4 A saturation when the chip limits at 3.5 A. Output 2 × 22 µF 1206 10 V. Input 2 × 10 µF 25 V 1206 and 100 nF.

## Sizing: boost

- D = 1 − VIN · η / VOUT, with VIN **minimum** and η about 0.85.
- **The switch carries more than the load:** I_peak = IOUT / (1 − D) + ΔI/2. 3 V to 12 V at 0.5 A is a peak near 3 A. A "3 A boost" gives 3 A in the switch, not at the output.
- L = VIN · (VOUT − VIN) / (ΔI · f · VOUT), ΔI 20 to 40 % of the *input* current.
- **The output capacitor takes the pulsed current** here: C ≥ IOUT · D / (f · ΔV), under bias. The buck formula gives far too little.
- No short-circuit protection of the output unless the chip has an extra switch. Load disconnected when off only with such a chip.

## Feedback, frequency, start

- Divider current at least 100 times the input current of FB; total resistance 50 to 200 kΩ. Higher saves microamperes and picks up noise. Calculate VOUT with the tolerance of reference and resistors.
- Higher frequency: smaller parts, more loss, more emission. 400 kHz to 1 MHz is a good middle. Keep away from bands that the product receives.
- Light load: pulse skipping saves current and makes low-frequency ripple. For an ADC, audio, or radio, choose forced PWM when the chip has it.
- Enable from a divider: an exact starting voltage with hysteresis. With a weak source this prevents endless restarting.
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
4. Loss about C_snub · V² · f_sw, most of it in R. V is the swing of the switch node: VIN in a buck, VOUT in a boost. Check the package.

First make the loop smaller. A bootstrap resistor of 2 to 10 Ω slows the rising edge and costs efficiency.

## LDO

- **Dropout** at the real current and temperature, and VIN minimum *with ripple*.
- Heat: [thermal-current](thermal-current.md).
- **Stability:** older types need ESR, newer ones need ceramic. Read which, and use at least the minimum under bias. Too much output capacitance is a long start with the current limit.
- Quiescent current for battery devices, reverse current when VOUT stays up while VIN falls.
- Input capacitor at the pin, output capacitor at the pin, area on the tab.

## Several rails

- Power-good of one enables the next when an order is needed. FPGA, processors, and some radios do need it.
- Each converter gets its own branch from the input, with its own capacitor. Do not lead one through the pads of the other.
- Different switching frequencies beat against each other. Synchronise them or keep them well apart.
- Add test points at VOUT and power-good and a 0 Ω link or solder bridge in each rail for the first start.

## Check it with pcbcraft

- `geometry_get_distance_between` for chip and capacitor, inductor, and divider. `geometry_find_symbol` for the pad positions.
- `switching-copper` measures the switch node (warns at 25 mm², fails at 100). `inductor-leakage` measures the distance to sensitive parts.
- `Divider` with `expect` for VOUT, `VoltageRating` for the capacitors.
- `net_dump` on the switch node and FB: length, vias.
- Not measured: the hot loop itself, stability, saturation, ripple. Say so.

## Usual mistakes

- Layout of the evaluation board copied, but with two vias in the hot loop.
- FB track along the inductor.
- Thermal relief on the ground pad of the input capacitor.
- A 4.7 µF 0402 at 12 V as "input capacitor": less than 1 µF.
- Boost dimensioned with the typical input voltage of a battery instead of the lowest.

---
name: emc
description: >
  EMC pre-compliance risk screen for a KiCad board with pcbcraft
  EMCValidator. Checks ground pour, decoupling distance, I/O filtering,
  switching-node copper, clock routing, via stitching, board-edge clearance,
  return-path vias, crosstalk, ESD placement, unprotected pins of ports,
  inductor leakage, diff-pair
  skew and impedance, stackup, cavity resonance, and a user-supplied
  harmonic limit screen, and holds the measured trace of a spectrum analyser or
  an EMI receiver against a limit line. Use when the user asks about EMC, EMI,
  radiated or conducted emissions, CISPR, LISN, a CSV trace, quasi-peak,
  ground plane, decoupling, clock routing, switching noise, or differential
  skew, or what a finding of EMCValidator means and how to repair it. To
  prepare a whole product for CE, RED, or FCC, begin with
  pcbcraft-certification.
---

# EMC

A product that failed a test, or a design before layout: read [emc-design](../pcbcraft/knowledge/emc-design.md) first, then use the check below. A product that has to get through EMC or radio approval, from the questions to the user to the plan for the laboratory: [pcbcraft-certification](../pcbcraft-certification/SKILL.md). The rules of CE, RED, and RoHS: [compliance-eu](../pcbcraft/knowledge/compliance-eu.md). Measuring and limits: [testing](../pcbcraft/knowledge/testing.md). A record of the results for the documentation of the product: [pcbcraft-evidence](../pcbcraft-evidence/SKILL.md).

This is a layout risk screen. It does not decide FCC, CISPR, CE, or MIL-STD compliance. A failed subtest is a layout problem to fix or accept. A warning stays in the report and does not fail the run.

Use `pcbcraft tests`. The MCP tools are `tests_run` and `tests_single_run`. Pass `cwd`, the absolute project directory. `pcbcraft tests init type EMCValidator emc` writes `tests/pcbcraft/emc.json` and adds `emc` to the `quick` group. `pcbcraft tests run --name emc` runs that file.

`spec.checks` is an object keyed by subtest name. Each value has `enabled` and `settings`. `settings` overrides the defaults listed below; a key left out keeps its default. A subtest left out of `checks` keeps its own default, including whether it runs. `harmonic-limits` stays off until `enabled` is true, and until then it counts neither as a test nor as skipped. The other subtests run.

```json
{
  "type": "EMCValidator",
  "spec": {
    "project": "../board.kicad_pro",
    "checks": {
      "decoupling": { "enabled": true, "settings": { "failMm": 6 } },
      "harmonic-limits": { "enabled": false, "settings": {} }
    }
  }
}
```

**Read what a line looked at before you call it good.** `clocks: SCK, XIN` names what was recognized, and `no net is called like a clock` means that nobody looked. Compare it with the schematic, and name what is missing: a clock in `product.frequencies`, another net in `nets` of the check.

**Say first what leads outside.** `port-protection` judges nothing, and is `skipped`, until `product.ports` in `pcbcraft.yaml` names the parts that a cable or a hand reaches. Ask the user which connectors those are, how long the cables get, and whether they are shielded, or take it from the documents of the project. Do not guess it from the names: a header inside the case looks the same. `product.frequencies` names clocks and converters with their frequency, for nets that no name gives away:

```yaml
product:
  ports:
    J1: { cable: 1.5m }
    J2: { cable: 5m, shielded: true }
    SW1:
  frequencies:
    U3: 500kHz ±20%
    /CLK: 25MHz
```

Read the command output. It cuts long lists; `--format json` (`format: "json"` over MCP) gives every finding as data, with `subtest`, `severity`, `message`, and where known `net`, `ref`, `at` [x, y] in mm, `value`, `limit`, `unit`, and `repair` (`message`, and `at` [x, y] where a via fits). Exit code 1 is a failed subtest. Exit code 2 is a schema or setup error. A skip in `pcbcraft.yaml` is `EMCValidator.decoupling`, and the same form for the other names.

The checks measure filled copper. Fill the zones in KiCad (`B`) and save the board before a run; `ground-plane` names the zones that have no copper.

Distances between parts are between pad centres; `inductor-leakage` uses the middle of each part, and `converter-loop` the edges of the pads. Distances to the board edge and between tracks are from the edge of the copper.

A net is judged by its own name, without the sheet path: `/3V3 buck/BOOT` is `BOOT`, not a rail. The name is split into tokens at `_`, `-`, and similar separators, and matched token by token.

- A ground net has a token containing `GND`, or one that is `GROUND`, `EARTH`, `0V`, or `VSS` with an optional `A`/`D`/`P` domain prefix, an `A`/`D`/`IO`/`Q` suffix, or digits (`AVSS`, `VSSA`, `VSS_1`).
- A power rail starts with `+`, or has a `VCC`, `VDD`, `VEE`, `VIN`, `VBUS`, `VBAT`, `VSYS`, or `VMOT` token, with an optional `A`/`D`/`P` domain prefix (`AVDD`, `DVCC`, `PVIN`), or a voltage token (`3V3`, `5V`, `12V`, `1V8`, `3.3V`, `1.8V`, `V5`, `PP3V3`).
- A voltage token does not make a rail out of a line. The name of a line before it says that the voltage is only its level: `SPI_CLK_3V3`, `UART_TX_1V8`. Behind it stands what it feeds, so `3V3_CLK` is a rail. A pin that is never a supply, such as `SDA`, `SCL`, `BOOT`, `PHASE`, `ISET`, `PWM`, or `RST`, beats the voltage anywhere: `12V_BOOT`.
- When the schematic is there, pins say more than names. A net at a pin of a chip that its symbol calls `power_in` is a rail when it has a voltage in its name. A net at a pin called `SW`, `LX`, `PH`, or `PHASE` with an inductor at it is a switch node, whatever it is called: `3V3_SW`.
- A name that also has a control or sense token (`EN`, `SHDN`, `PG`, `PGOOD`, `GOOD`, `BAD`, `DET`, `SENSE`, `FB`, `MON`, `ADC`, `FAULT`, `SEL`, …) is a signal, not a rail, so `5V_EN` and `EN_5V0` are not checked as rails.
- A clock has a word such as `CLK`, `SCK`, `TCK`, `XTAL`, or `OSC`, alone or with a number, or a word that begins or ends with `CLK` (`SPICLK`, `SYSCLK1`, `CLKOUT`). `CLKREQ`, `CLK_EN`, and `CLK_SEL` are none. `product.frequencies` names the others: a net, or a crystal by its reference, which makes clocks of its nets. Name the slow ones there too, such as 32.768 kHz: a clock that is known only by its name is taken for a fast one.
- The halves of a pair end in `_P`/`_N`, `_DP`/`_DM`, `_DP`/`_DN`, or `_D+`/`_D-`. Behind a word such as `USB`, `ETH`, `TX`, `CLK`, or `D` the underscore can be missing (`ETH_TXP`, `USBDM`, `D+`), and a number can stand last (`LANE_P0`). `CANH`/`CANL` and `RS485_A`/`RS485_B` are pairs too. `BAT+`/`BAT-` and `SPK+`/`SPK-` are none.

Each line that depends on such names says what it found, such as `clocks: SCK, XIN and 3 more`, or that it found nothing. **Read that before a line that passes:** a clock with a name that no rule knows was not looked at.

A part is judged by its reference, its footprint name, its value, and the name of its symbol. The library name does not count, except one of a footprint that starts with `Connector`.

- A TVS or ESD part has `TVS`, `ESD`, `USBLC`, `RCLAMP`, `PRTR`, `SRV05`, or `SP050` in the footprint name, a symbol such as `D_TVS`, or a value or a symbol of a known family, such as `USBLC6-2SC6`, `SMBJ24A`, `PESD5V0S1BA`, or `TPD4E05`.
- A ferrite has `FERRITE`, `BEAD`, or `CHOKE` in the footprint name or the value, a symbol such as `FerriteBead`, an `FB` reference, or a value such as `600R@100MHz`.
- A connector has a `J` reference, or a footprint named as one, and at least two pins with nets. A lone solder pad called `J1` is not a connector for any subtest. Pads that share a number are one pin.

How to repair a finding: [emc-design](../pcbcraft/knowledge/emc-design.md), [routing](../pcbcraft/knowledge/routing.md), and [grounding-noise](../pcbcraft/knowledge/grounding-noise.md). Their numbers are design goals and often stricter than the limits here. The distances between parts in `decoupling`, `inductor-leakage`, `esd-path` (`maxMm`), and `io-filtering`, such as 5, 8, 15, and 25 mm, are rules of thumb and come from no standard. Say so when somebody asks where they are from.

## Subtests

| Name | Defaults | What it reports |
| --- | --- | --- |
| `ground-plane` | `minFill` 0.60, `maxIslands` 3, `flagSplitGrounds` true | Fails with no ground zone on two or more copper layers, or when one ground net forms more islands than `maxIslands`. Pours on one layer join when their outlines touch; pours on different layers join through a via or a plated pad of that net that reaches both. A stitched four-layer ground is one island. When there are several, a note says how many, and where the smaller ones are: those that nothing joins to the largest one, and those that only tracks or pads join. Warns when the best layer's fill is under `minFill`, or when more than one ground net has a zone. Names every zone that has no copper in the file: a warning, or a failure when no ground zone has any. |
| `decoupling` | `warnMm` 5, `failMm` 8, `missingMm` 10, `viaMm` 3, `clusterMm` 2, `hfMaxUf` 1, `sensePins` none | Every power pad of a `U` or `IC` part needs a `C` of 10 nF or more on that rail and on ground. A pin that its symbol calls `input` only looks at the rail, such as the VBUS pin of a USB controller, and needs none, when another pin of the symbol is a `power_in`. Neither does a pin for a line in both directions, unless its own name is that of a supply. `sensePins`, such as `["U1.36"]`, names such pins when the symbol does not. Power pads within `clusterMm` of each other count as one group, and one capacitor can serve several groups. Fails at `failMm` or `missingMm`. Warns at `warnMm`. On more than two layers, warns when no ground or rail via, or plated pad, is within `viaMm` of the capacitor's ground pad. Warns when a rail has no fast capacitor, and when another one stands beside the pins and the nearest fast one is `missingMm` or more away. Fast is one of up to `hfMaxUf` µF, and one in 0402 or smaller whatever its value: 4.7 µF in 0402 has no more inductance than 100 nF in the same case. Values come from the schematic; an unreadable schematic skips that rule. |
| `io-filtering` | `filterRadiusMm` 25, `minGroundPins` 2, `signalDivisor` 4, `minPins` 5 | Fails an external connector (USB, Ethernet, HDMI, RJ45 in the footprint name) with no ferrite, choke, or TVS on one of its non-ground nets within `filterRadiusMm`. Other connectors warn. With `product.ports` a port with a `cable` fails too, and a connector that is no port needs no filter. Pins are counted once per pad number. A connector with at least `minPins` pins warns when it has more than 2 signal pins and fewer ground pins than `max(minGroundPins, ceil(signals / signalDivisor))`. Ground, supply, and unconnected pins are not signals. |
| `switching-copper` | `warnMm2` 25, `failMm2` 100, `nets` `SW`, `VSW`, `PH`, `LX`, `VLX` | Copper area of tracks and zones on the nets between the switches of a converter and its inductor. They are known by the pin of the chip and the inductor at it, or by those net tokens. `SW` must match whole, so push-button nets `SW1`, `SW2` are not switch nodes; other tokens may end in a number (`LX1`). A net with a `BTN`, `KEY`, `BUTTON`, `PB`, `PUSH`, `ENC`, or `ENCODER` token never matches by its name, and neither does a rail such as `VBAT_SW`. A net named as it is, such as `3V3_SW`, always does. Copper that lies on copper of the same net and layer, such as a track in a pour, counts once. Warns at `warnMm2`, fails at `failMm2`. |
| `converter-loop` | `maxMm` 6, `nearMm` 3, `smallUf` 1 | The loop in which a converter switches its current: from the pin of the chip through the nearest ceramic capacitor, and back from ground. In a buck that capacitor is at the input, in a boost at the output, and a buck-boost has both. Warns when the loop is longer than `maxMm`, when it is longer than `nearMm` and no capacitor of up to `smallUf` µF is within `maxMm`, and when there is no ceramic at all. A diode beside the chip belongs to the loop. The gaps are straight, from pad edge to pad edge, so the copper is never shorter; to a capacitor on the other side of the board its thickness is added both ways. Capacitors that are not fitted, below 10 nF, or electrolytic do not count. A converter is known by an inductor and the names of the pins at it: `SW`, `LX`, `PH`, or `PHASE`, then `PMID`, `PVIN`, or `VIN`, `VOUT`, and `PGND`. Every converter gets a line with its length, with the inductance of the loop when it is routed (by `b.inductance`, said and not judged), and with its snubber, or that there is no place for one, which is only a remark. A line says so when a chip is not judged: transistors outside of it, or names that leave open where its input or output is. |
| `clock-routing` | `maxLengthMm` 100, omitted `connectorMm`, `outerFraction` 0, `epsilonR` 4.4, `nets` `CLK`, `CLOCK`, `SCK`, `MCK`, `BCK`, `TCK`, `XTAL`, `OSC`, `XIN`, `XOUT` | Warns within `connectorMm` of the pads of a connector, or of a port with a `cable`, that the clock is not routed to, over the length limit, or where the line has no whole plane beside it, on any layer and on two-layer boards too. Whole is one pour of ground or of one supply all along the line, on the layer above or below. The same is asked about fast pairs: USB, HDMI, PCIe, SuperSpeed, and Ethernet. Up to 0.3 mm without a plane are no gap, nor is the clearance around a via or a pad when the plane goes on within 1 mm beside the line. A slot is a gap, however narrow it is. The ends at the net's own pads and vias are not counted. With `outerFraction` above 0 a gap on the outer layers counts only when at least that share of the clock is there. One line per net, with the connector it passes closest and the place. Omitted, `connectorMm` is a fifth of the shorter side of the board, at most 10 mm: 10 mm on a board of 50 × 80 mm, 4 mm on one of 20 × 60 mm. A value you set holds as it is. The length limit is the smallest of `maxLengthMm`, λ/20 at five times `frequencyMHz` (when set), and the electrically-long length tr·c / (2√εr) for `riseTimeNs` (when set). |
| `via-stitching` | `frequencyMHz` 500, `epsilonR` 4.4, `spacingFactor` 1 | Warns when the farthest ground-zone copper is more than `spacingFactor` × λ/20 from a ground via or a plated ground pad. The distance is that from the copper to its nearest via, and not from via to via: in a square grid the farthest copper is half a diagonal away, so a grid of about λ/14 is close enough. Passes when ground is poured on one layer only. One via on several layers counts once. The line names the distance, the limit, and the frequency also when it passes. When `product.radio` has a band above `frequencyMHz`, a note says how long λ/20 is there. That fails nothing, because it matters around the radio and its antenna, not on the whole board. |
| `board-edge` | `heightFactor` 3, `fastMm` 2.3, `ringMm` 2, `ringCoverage` 0.9 | Measures to the real Edge.Cuts outline, notches and cutouts included. Fails a clock track on an outer layer closer to the outline than `heightFactor` times the dielectric height under that layer; other signal nets warn, once per net at their closest point, and so does a clock that `product.frequencies` names with less than 1 MHz. A clock or a fast pair (USB, HDMI, PCIe, SuperSpeed, Ethernet) also warns when it is closer than `fastMm`, however thin the dielectric is. The first millimetres out of a connector of the net, or out of the contacts of a card, do not count for that. The message names the threshold. Warns when less than `ringCoverage` of the outline's length has ground copper within `ringMm`. |
| `return-path` | omitted `stitchRadiusMm`, `capacitorMm` 5 | A signal via whose return current changes its plane needs a way for that current. The planes are those beside the layers that the via joins, at its own place: a pour of ground or of a supply that comes within 1 mm of it, and of two planes above and below a layer the one that is less than twice as far away as the other. From one plane of a net to another the way is a via or a plated pad of that net inside the stitch radius. From ground to a supply, or between two supplies, no via can do it: that takes a capacitor of 10 nF or more between the two nets within `capacitorMm`. The via joins the layers where tracks and SMD pads of its net touch it. Fails such a clock via. Other signal vias warn, and so does a clock below 1 MHz whose frequency `product.frequencies` names. The line then says the frequency. Supply vias are skipped. Each line says how far the nearest ground via or capacitor is, the farthest first. After that it says where one more ground via fits, nearest to the signal via and in a ground pour, by the search of `geometry find-free` within 5 mm, or that none fits nearer than the present one. The radius is the larger of 1 mm and twice the thinner outer dielectric. In a script `d.stitch(#{ beside: true })` adds the vias of ground, and `return_vias` of the router keeps room for them from the start. A capacitor only this test names. |
| `crosstalk` | `spacingFactor` 3, `widthFactor` 3, `minParallelMm` 5, `minPercent` 1 | Tracks of two signal nets that run side by side on one layer, outside or inside the board, at any angle, with an edge gap under the spacing limit. All such pieces of two nets on a layer are added up, and together they have to reach `minParallelMm`. The gap is measured where they run side by side. Ground and supply nets, and the two halves of a differential pair, are skipped. The limit is `spacingFactor` times the dielectric height; on two-layer boards it is the smaller of that and `widthFactor − 1` times the wider trace (the 3W rule). One line per pair of nets and layer, at its closest place, with about how much of an edge of 1 ns gets over at the near end, the most first. Fails when one net is a clock and the other a line that is measured: its name contains `ADC`, `SENSE`, or `ISEN`, or has a word such as `AIN3`. Other pairs warn, and those with less than `minPercent` are only counted in a note. On two layers a note says how much gets over at the limit itself. |
| `esd-path` | `maxMm` 15, `searchMm` 50, `viaRadiusMm` 3, `groundMm` 1.5, `branchMm` 1.5 | A TVS or ESD part within `searchMm` of a connector. The distance is between their pads, to a connector on one of the part's lines when there is one. Warns past `maxMm`. Fails when no copper leads from its ground pad to a ground via within `viaRadiusMm`. Warns when that way is longer than `groundMm`: the track to the via and the via down to the ground plane, where ways side by side count as less than one. The line then says how many more vias right beside the pad are enough, and how long the way is with them. On two layers one via alone is about as long as `groundMm`, so there it often takes a second one. A clamp with no ground pad needs no via. Warns when a part hangs on the line more than `branchMm` before the clamp, seen from the connector along the copper. Capacitors and test points may stand there, and supplies are left out: nets with the name of one, or with 1 µF or more to ground. |
| `port-protection` | `bare` none | Each pin of the parts under `product.ports` in `pcbcraft.yaml`, one by one. Fails when it goes to a chip with nothing before it, and warns when only a resistor, a coil, a ferrite, a choke, a fuse, a diode, or a switch stands between them. A TVS or a Zener diode to ground on the way is enough. So are two diodes, in one body such as a BAV99 or in two: one from ground to the line, and one from the line to a net that takes the pulse up, with 1 µF to ground or a clamp of its own. So is 1 µF to ground, or 100 nF to ground with a resistor of 10 Ω or more behind it, or a resistor to a supply that has 100 nF. A capacitor of 100 nF behind the resistor, beside the chip, warns. A capacitor that is too small is named with its value, with how high a pulse of 8 kV brings it, and with what would be enough. So is one whose value cannot be read. A note names the clamp that holds each pin: **nobody compared its voltage with what the chip behind it bears**. When two ways lead to a net, the worse one counts. In a row of resistors it takes the pin on the other side, and it warns of a part whose nets it cannot follow. `bare` names pins that need nothing, such as `J1.4`, because the chip is made for it. With `shielded` the shield of the port has to lead to ground, by itself or through 1 nF or more. A resistor of 1 MΩ or a clamp alone warns. Without `product.ports` it judges nothing: the line is `skipped` and names what could be a port. |
| `inductor-leakage` | `warnMm` 15, `failMm` 8 | An `L` reference whose footprint and value name no ferrite, bead, or shielded part, and whose catalog card says nothing of a shield either, closer than `warnMm` to a `Y` reference or a crystal, ADC, op-amp, or RF footprint. Fails inside `failMm`. The line says whether the two parts are on the same side of the board. |
| `diff-pair-skew` | `limitPs` 50, `psPerMm` 5.5, `innerPsPerMm` 7 | The two halves of each pair, known by their names. Skew is the difference in delay on the way from part to part, counted with `psPerMm` on the outer layers and with `innerPsPerMm` between them and down a via. A branch to a test point or to a clamp does not count, nor does copper that no signal takes. A way ends at the pads of a connector or a chip, or at two like parts side by side, such as the capacitors or resistors of the pair. A USB-C socket has two pads for each line, one for each way to plug in: each is judged for itself, and the line names the worse, `from J1 (B6, B7) to U1`. A pair without a way from part to part is judged by all its track, and a note names it. The protocol is read from the net's own name, then from its sheet. A pair with no protocol warns above `limitPs`. `CAN`, `RS485`, `RS422`, `MIC`, `AUDIO`, and `SBU` pairs are only named: their edges take nanoseconds, and picoseconds do not matter to them. `USB` without `SS`, `TX`, or `RX` warns above 12.5 ps and fails above 25 ps, `PCIE` and USB SuperSpeed at 2.5 and 5 ps, `HDMI` at 5 and 25 ps, and `ETH` or `RJ45` at 25 and 50 ps. |
| `pair-impedance` | `tolerancePercent` 10, `pairs` none, `ignore` none | The impedance between the two tracks of a fast pair as it is routed, by the calculation of `b.impedance`: from the copper around the pair and the stackup of the board, with the program Elmer. USB should have 90 Ω, HDMI and Ethernet 100 Ω. These are known by the name of the net, its sheet, or a connector whose footprint is called USB, HDMI, RJ45, or type C. Everything else, such as CAN and RS-485, only when `pairs` names it: `[{ "nets": ["/CAN_P", "/CAN_N"], "ohms": 120 }]`, with a `tolerancePercent` of its own if you like. A pair of `pairs` that is off fails, a guessed one warns. A guessed pair counts from 15 mm on, HDMI and SuperSpeed from 3 mm, Ethernet from 25 mm. `ignore` takes nets of pairs that need no impedance, such as USB with 12 Mbit/s. The number is the mean along the line. When the mean is right, a stretch in a row that is off by more than the tolerance still warns, if it is as long as a guessed pair has to be to count. For a pair of `pairs` whose name says nothing that is 25 mm. When less than half of it could be calculated, because the two run apart or in arcs there, the test warns. It also warns when such a pair is on a board without a stackup, and when Elmer is not installed or turned off: then nothing was calculated, and nothing fails. |
| `stackup` | `minPlaneFill` 0.25 | Two copper layers pass. More layers fail when two neighbouring layers both lack a ground or power zone covering `minPlaneFill` of the outline. A pair between two solid planes, of ground or of a supply and each over at least 60% of the outline, only warns: both layers have their plane, and what is left is crosstalk between the two, so route them at right angles. |
| `cavity-resonance` | omitted `epsilonR` | Passes. For every two neighbouring planes (ground or power pours over at least 25% of the outline, or several supplies that share a layer and cover 60% of it together), reports `f10`, `f01`, and `f11` in MHz, for lab planning. They are those of the largest area that a pour of the one and a pour of the other have in common, by the smallest rectangle around it, however it is turned. `f10` is along its longer side. When the copper covers less than 80% of that rectangle, the line says that the numbers are rough. Holes of up to 5 mm do not count as missing. Planes with less than a tenth of the board in common have no cavity. |
| `harmonic-limits` | off | Screens RMS lines the user supplies against bands the user supplies. A trace in a file is for the test `SpectrumLimits`, see below. |

`board-edge` and `crosstalk` take `dielectricHeightMm`. Omitted, the height of a layer is that to the next layer that is a plane, from the board's stackup (Board Setup, Physical Stackup), and `return-path` uses the same heights. A board without a stackup gets 1.6 mm on two copper layers and 0.2 mm on four or more, so set the stackup before you trust these three. `epsilonR` of `cavity-resonance` omitted means the stackup's value, or 4.4.

`nets` replaces the token list. An empty list matches nothing.

`converter-loop` that warns: put a ceramic of 100 nF, 0402, between the net that the line names and ground, at the pins and on the side of the chip, and the large one next to it. A capacitor at the other end of the converter does not help: the output of a buck and the input of a boost see no steps. When a chip is not judged, read its datasheet and measure the loop with the script [cap-loops](../pcbcraft/scripts/cap-loops.rhai).

`return-path` that asks for a capacitor: the signal goes from beside a ground plane to beside a supply plane. Best is another pair of layers, both beside the same plane. Next best is ground instead of the supply on that plane, at least below the signal. Only then 100 nF between the two nets beside the via, which takes a part from the schematic: ask the user first. For a slow line, such as a button, neither is needed.

`clock-routing` that names a gap: look at the place in a picture first (`export_2d` of the plane's layer). A track or a row of vias that cuts the ground is moved. A line that crosses from one supply to another gets another layer, or ground below it.

A part that is marked "do not populate" is not there for any check. Only `converter-loop` still names the empty place of a snubber, and a connector counts in any case. A ferrite with less than 1 Ω, such as `FB1` with `0R`, is a jumper and no filter.

`crosstalk`: read the lines from the top, the most noise comes first. Ask what the quiet line is. A reset, an enable, an analog input, a line to a connector, and a clock as the victim are worth a repair from about 5 % on, two lines of the same bus are not. Repairs in this order: more distance where there is room, another layer for one of the two, a shorter way side by side, a resistor in series at the source of the fast one. The number is for edges of 1 ns: twice as much at 0.5 ns, a fifth at 5 ns.

`diff-pair-skew`: the line says from which pads to which. When a USB-C socket is named with one row only, such as `(B6, B7)`, the length is missing where the two rows join, and not on the long way: join them so that both ways to plug in are alike. Add length to the shorter line beside the place where the difference comes from. When one line has more vias than the other, repair that first.

`port-protection` that names a ferrite or a resistor alone: a clamp at the connector, before it. Where 100 nF stand behind the resistor, turning the two around costs nothing: capacitor at the connector, then the resistor, then the chip. A line that cannot bear 100 nF needs a clamp.

`ground-plane` with a note about pieces: a piece that nothing joins is a small antenna. Give it a via to the plane, or take it away. A piece that only a track joins wants a via too, when it is larger than a pad.

`board-edge` that names a clock or a pair with 2.30 mm: move the line inwards when there is room. Where there is none, keep the ground below it whole up to the edge, and set a row of ground vias between the line and the edge.

`esd-path` that names a way to ground: the line says how many more vias it takes. Put them right beside the ground pad of the clamp, each with copper of its own to the pad, not behind the first via.

`via-stitching` with a note about a radio: do not raise `frequencyMHz` for the whole board. Look at the ground around the module, its antenna, and the line between them, and set vias there as close as the note says.

`pair-impedance` that warns: first the stackup, because every number depends on it (`stackup_apply`, or the data sheet of the fabricator). Then ask `impedance_calculate` with `ohms`, `pair: true`, and `gap` for the width, and calculate the draft with `d.as_board().impedance([...])` before anything changes on the board. Ask the user how fast a USB pair runs: with 12 Mbit/s it needs no impedance, so put its net into `ignore`. When the warning says that Elmer is missing, tell the user that nobody looked at the pairs, and do not turn the check off for it. CAN, RS-485, and other buses are not guessed: put them into `pairs` with the ohms of their cable. When only a stretch `in a row` is off, look at that place: the width, the gap, or the plane below changes there.

## Harmonic limits

Turn `harmonic-limits` on only with numbers the user provides, and record where those numbers came from in `citation`. This check has no regulatory table. Limits come from the user. Levels are already RMS and in the same unit as the limits; subtract 3.01 dB from a peak-amplitude spectrum before putting it in `spectrum`.

```json
"harmonic-limits": {
  "enabled": true,
  "settings": {
    "designMarginDb": 3,
    "limitColumn": "quasiPeak",
    "citation": "Edition and table the user named",
    "spectrum": [{ "frequencyHz": 1000000, "level": 42 }],
    "bands": [{
      "name": "band",
      "startHz": 500000,
      "stopHz": 1800000,
      "peak": 50,
      "quasiPeak": { "start": 70, "stop": 60 },
      "average": 40
    }]
  }
}
```

`limitColumn` is `peak`, `quasiPeak`, or `average`. A limit is a flat number or `{ "start", "stop" }`, linear in log frequency across the band. Margin is limit minus level. Below 0 fails. Below `designMarginDb` warns. The report says the comparison is not a compliance determination.

This is for a handful of numbers. It knows no detector, no bandwidth, and no gaps between the points. When there is a CSV file, use `SpectrumLimits`.

## Measured traces

`SpectrumLimits` holds the CSV file of an analyser, a receiver, or a simulation against limit lines. `pcbcraft tests init type SpectrumLimits mains` writes a start.

```json
{
  "type": "SpectrumLimits",
  "spec": {
    "trace": {
      "file": "traces/line-peak.csv", "unit": "dBµV", "detector": "peak", "bandwidth": "9kHz",
      "factors": { "limiter": "10dB", "cable": { "file": "traces/cable.csv" } }
    },
    "limits": {
      "quasi-peak": {
        "source": "the standard that the user named, its edition, and the table",
        "detector": "quasi-peak", "bandwidth": "9kHz",
        "bands": [
          { "from": "150kHz", "to": "1MHz", "limit": ["60dBµV", "50dBµV"] },
          { "from": "1MHz", "to": "30MHz", "limit": "50dBµV" }
        ]
      }
    },
    "reserve": "6dB"
  }
}
```

More keys of `trace`: `column` and `frequency` (the unit of the first column) when the file does not make it clear, `impedance` for `dBm`, `swept`, and `gives`, the unit after the factor of a probe or an antenna, such as `dBµA`. A factor is added; a file with `"subtract": true` is taken away. Beside `limits`: `from`, `to`, `harmonics_of`, and `frequencies`, the names of `product.frequencies` that a peak may come from.

- **Ask, do not guess:** the detector, the bandwidth, what lies between product and analyser (attenuator, limiter, cable, probe with its factor), and whether the analyser swept with a positive peak detector (`"swept": true`). Look into the lines above the numbers of the file first, many of these stand there.
- **Limits come from the user or from a source that you have read,** and `source` says which, with the edition. Never fill in a table of a standard from memory.
- A peak trace below a limit for quasi-peak or average passes. Above it there is no result: tell the user at which frequencies to measure again, and with what. An average trace never shows that a limit for quasi-peak is kept.
- A finding "no points there" or "apart" is about the measurement and not about the board. Do not shorten the limit with `from` and `to` to make it pass, unless the user wants only this part.
- `harmonics_of` with a tolerance, such as `500kHz ±20%`, takes the worst value in the whole range of each harmonic. Use it for every converter whose frequency nobody has measured.
- A trace with another bandwidth than the limit has more in doubt near the ends of the limit. Measure there again with the bandwidth of the limit, not with a finer step.
- "It fits the 3rd harmonic of U3" needs `product.frequencies`, with the frequency that was measured. It is a hint where to look. The proof is to switch the source off.
- A line that passes is about this trace. Never say that the product passes the standard.

## Limits of the screen

The board file does not carry switching current, capacitor bias curves, filter L and C, or the enclosure. There is no PDN impedance check, no filter-cutoff check, no MLCC derating check, and no connector-aperture resonance check. Emission numbers from `cavity-resonance` are cavity frequencies, not field strength. After a layout change, run `pcbcraft tests run --name emc` again.

## Scripts

The check of the layout says nothing about whether a filter works. `emi-filter` of the pcbcraft skill calculates what the input filter does at the frequencies of the converter and finds a resonance that makes them louder, `filter-damping` whether the converter stays stable behind it, and `pdn` whether a supply is quiet. The test `FrequencyResponse` keeps the answer. All need ngspice.

`port-protection` says that a pin has a clamp, and not whether it is enough: a note names the clamps, and nobody compared their voltage with the chip. Where a clamp is made for a higher voltage than the chip bears, the chip takes the pulse, and the clamp almost nothing. `port-events` of the pcbcraft skill puts a discharge, a surge, a burst, or a dip on the pin and says how high the voltage goes behind the clamp, with the inductance of its way to ground from the board. The test `PortImmunity` keeps the answer. Neither proves that the product passes a standard: say so.

A board with a radio module gets the test `RadioIntegration` too: copper below the antenna, and the radiated power. [rf-antenna](../pcbcraft/knowledge/rf-antenna.md) says how.

A check that combines many values or positions, such as divider ratios and RC constants from the BOM or the distance from each decoupling capacitor to its IC, can run in one `script_run` call. See the pcbcraft-scripting skill.

In a script, `tests_run` and `tests_single_run` return every finding as data, also when a test fails. Use it to put findings in order, to mark their places on a picture, or to plan the repair:

```rhai
let run = tests_single_run(#{ type_name: "EMCValidator", spec: #{ project: "board.kicad_pro" } });
let vias = run.findings.filter(|f| f.subtest == "return-path");
#{ ok: run.ok, far_vias: vias.map(|f| [f.net, f.at, f.value]) }
```

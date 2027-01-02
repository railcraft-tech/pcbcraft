# EMCValidator

[Tests](../tests.md)

Geometric EMC risk screen. `pcbcraft tests init type EMCValidator emc` writes `tests/pcbcraft/emc.json` and adds `emc` to the `quick` group. Run it with `pcbcraft tests run --name emc`.

A failed subtest fails the run. A warning does not. This is not an FCC, CISPR, or CE determination.

The values below are the defaults, except `harmonic-limits`: that subtest stays off, and the spectrum is a synthetic illustration, not a regulatory table. `dielectricHeightMm`, `stitchRadiusMm`, `connectorMm`, `frequencyMHz` (clock), `riseTimeNs`, and the `epsilonR` of `cavity-resonance` are omitted on purpose. Leaving `dielectricHeightMm` out means the height from each outer layer to the next layer that is a plane, in the board's stackup (Board Setup, Physical Stackup). A board without a stackup gets 1.6 mm on two copper layers and 0.2 mm on four or more. Leaving `stitchRadiusMm` out means the larger of 1 mm and twice the thinner of those heights. Leaving `connectorMm` out means a fifth of the shorter side of the board, at most 10 mm. Leaving that `epsilonR` out means the value in the stackup, or 4.4.

The checks measure filled copper. Fill the zones in KiCad (`B`) and save the board before a run.

```json
{
  "type": "EMCValidator",
  "spec": {
    "project": "../../board.kicad_pro",
    "checks": {
      "ground-plane": {
        "enabled": true,
        "settings": {
          "minFill": 0.6,
          "maxIslands": 3,
          "flagSplitGrounds": true
        }
      },
      "decoupling": {
        "enabled": true,
        "settings": {
          "warnMm": 5,
          "failMm": 8,
          "missingMm": 10,
          "viaMm": 3,
          "clusterMm": 2,
          "hfMaxUf": 1
        }
      },
      "io-filtering": {
        "enabled": true,
        "settings": {
          "filterRadiusMm": 25,
          "minGroundPins": 2,
          "signalDivisor": 4,
          "minPins": 5
        }
      },
      "switching-copper": {
        "enabled": true,
        "settings": {
          "warnMm2": 25,
          "failMm2": 100,
          "nets": ["SW", "VSW", "PH", "LX", "VLX"]
        }
      },
      "converter-loop": {
        "enabled": true,
        "settings": {
          "maxMm": 6,
          "nearMm": 3,
          "smallUf": 1
        }
      },
      "clock-routing": {
        "enabled": true,
        "settings": {
          "maxLengthMm": 100,
          "outerFraction": 0,
          "epsilonR": 4.4,
          "nets": ["CLK", "CLOCK", "SCK", "MCK", "BCK", "TCK", "XTAL", "OSC", "XIN", "XOUT"]
        }
      },
      "via-stitching": {
        "enabled": true,
        "settings": {
          "frequencyMHz": 500,
          "epsilonR": 4.4,
          "spacingFactor": 1
        }
      },
      "board-edge": {
        "enabled": true,
        "settings": {
          "heightFactor": 3,
          "fastMm": 2.3,
          "ringMm": 2,
          "ringCoverage": 0.9
        }
      },
      "return-path": {
        "enabled": true,
        "settings": { "capacitorMm": 5 }
      },
      "crosstalk": {
        "enabled": true,
        "settings": {
          "spacingFactor": 3,
          "widthFactor": 3,
          "minParallelMm": 5,
          "minPercent": 1
        }
      },
      "esd-path": {
        "enabled": true,
        "settings": {
          "maxMm": 15,
          "searchMm": 50,
          "viaRadiusMm": 3,
          "groundMm": 1.5,
          "branchMm": 1.5
        }
      },
      "port-protection": {
        "enabled": true,
        "settings": {}
      },
      "inductor-leakage": {
        "enabled": true,
        "settings": {
          "warnMm": 15,
          "failMm": 8
        }
      },
      "diff-pair-skew": {
        "enabled": true,
        "settings": {
          "limitPs": 50,
          "psPerMm": 5.5,
          "innerPsPerMm": 7
        }
      },
      "pair-impedance": {
        "enabled": true,
        "settings": {
          "tolerancePercent": 10,
          "pairs": [],
          "ignore": []
        }
      },
      "stackup": {
        "enabled": true,
        "settings": { "minPlaneFill": 0.25 }
      },
      "cavity-resonance": {
        "enabled": true,
        "settings": {}
      },
      "harmonic-limits": {
        "enabled": false,
        "settings": {
          "designMarginDb": 0,
          "limitColumn": "peak",
          "citation": "Edition and table these numbers came from",
          "spectrum": [
            { "frequencyHz": 500000, "level": 48 },
            { "frequencyHz": 1000000, "level": 42 }
          ],
          "bands": [
            {
              "name": "band",
              "startHz": 500000,
              "stopHz": 1800000,
              "peak": 50,
              "quasiPeak": { "start": 70, "stop": 60 },
              "average": 40
            }
          ]
        }
      }
    }
  }
}
```

`checks` is an object keyed by subtest name. `enabled` turns that subtest on or off. `settings` replaces the defaults named below; omitted keys keep those defaults. A subtest missing from `checks` keeps its own default, including whether it runs. `harmonic-limits` is off until `enabled` is true. Its line then says `off by default`, and it counts neither as a test nor as skipped. The others run.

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

| Subtest | Defaults | Result |
| --- | --- | --- |
| `ground-plane` | `minFill` 0.60, `maxIslands` 3, `flagSplitGrounds` true | Fails with no ground zone on two or more copper layers, or when one ground net forms more islands than `maxIslands`. Pours on one layer join when their outlines touch; pours on different layers join through a via or a plated pad of that net that reaches both. A stitched four-layer ground is one island. When there are several, a note says how many, and where the smaller ones are: those that nothing joins to the largest one, and those that only tracks or pads join. Warns when the best layer's fill is under `minFill`, or when more than one ground net has a zone. Names every zone that has no copper in the file: a warning, or a failure when no ground zone has any. |
| `decoupling` | `warnMm` 5, `failMm` 8, `missingMm` 10, `viaMm` 3, `clusterMm` 2, `hfMaxUf` 1, `sensePins` none | Every power pad of a `U` or `IC` part needs a `C` of 10 nF or more on that rail and on ground. A pin that its symbol calls `input` only looks at the rail, such as the VBUS pin of a USB controller, and needs none, when another pin of the symbol is a `power_in`. Neither does a pin for a line in both directions, unless its own name is that of a supply. `sensePins`, such as `["U1.36"]`, names such pins when the symbol does not. Power pads within `clusterMm` of each other count as one group, and one capacitor can serve several groups. Fails at `failMm` or `missingMm`. Warns at `warnMm`. On more than two layers, warns when no ground or rail via, or plated pad, is within `viaMm` of the capacitor's ground pad. Warns when a rail has no fast capacitor, and when another one stands beside the pins and the nearest fast one is `missingMm` or more away. Fast is one of up to `hfMaxUf` µF, and one in 0402 or smaller whatever its value: 4.7 µF in 0402 has no more inductance than 100 nF in the same case. Values come from the schematic; an unreadable schematic skips that rule. |
| `io-filtering` | `filterRadiusMm` 25, `minGroundPins` 2, `signalDivisor` 4, `minPins` 5 | Fails an external connector (USB, Ethernet, HDMI, RJ45 in the footprint name) with no ferrite, choke, or TVS on one of its non-ground nets within `filterRadiusMm`. Other connectors warn. When [`product.ports`](../product.md) names the ports, one with a `cable` fails too, and a connector that it does not name is inside the product and needs no filter. Pins are counted once per pad number. A connector with at least `minPins` pins warns when it has more than 2 signal pins and fewer ground pins than `max(minGroundPins, ceil(signals / signalDivisor))`. Ground, supply, and unconnected pins are not signals. |
| `switching-copper` | `warnMm2` 25, `failMm2` 100, `nets` `SW`, `VSW`, `PH`, `LX`, `VLX` | Copper area of tracks and zones on the nets between the switches of a converter and its inductor. They are known by the pin of the chip and the inductor at it, or by those net tokens. `SW` must match whole, so push-button nets `SW1`, `SW2` are not switch nodes; other tokens may end in a number (`LX1`). A net with a `BTN`, `KEY`, `BUTTON`, `PB`, `PUSH`, `ENC`, or `ENCODER` token never matches by its name, and neither does a rail such as `VBAT_SW`. A net named as it is, such as `3V3_SW`, always does. Copper that lies on copper of the same net and layer, such as a track in a pour, counts once. Warns at `warnMm2`, fails at `failMm2`. |
| `converter-loop` | `maxMm` 6, `nearMm` 3, `smallUf` 1 | The loop in which a converter switches its current: from the pin of the chip through the nearest ceramic capacitor, and back from ground. In a buck that capacitor is at the input, in a boost at the output, and a buck-boost has both. Warns when the loop is longer than `maxMm`, when it is longer than `nearMm` and no capacitor of up to `smallUf` µF is within `maxMm`, and when there is no ceramic at all. A diode beside the chip belongs to the loop. The gaps are straight, from pad edge to pad edge, so the copper is never shorter; to a capacitor on the other side of the board its thickness is added both ways. Capacitors that are not fitted, below 10 nF, or electrolytic do not count. A converter is known by an inductor and the names of the pins at it: `SW`, `LX`, `PH`, or `PHASE`, then `PMID`, `PVIN`, or `VIN`, `VOUT`, and `PGND`. Every converter gets a line with its length, with its snubber and, when requested and available, the estimated loop inductance, or that there is no place for one, which is only a remark. A line says so when a chip is not judged: transistors outside of it, or names that leave open where its input or output is. |
| `clock-routing` | `maxLengthMm` 100, omitted `connectorMm`, `outerFraction` 0, `epsilonR` 4.4, `nets` `CLK`, `CLOCK`, `SCK`, `MCK`, `BCK`, `TCK`, `XTAL`, `OSC`, `XIN`, `XOUT` | Warns within `connectorMm` of the pads of a connector, or of a port with a `cable` in [`product.ports`](../product.md), that the clock is not routed to, over the length limit, or where the line has no whole plane beside it, on any layer and on two-layer boards too. Whole is one pour of ground or of one supply all along the line, on the layer above or below. The same is asked about fast pairs: USB, HDMI, PCIe, SuperSpeed, and Ethernet. Up to 0.3 mm without a plane are no gap, nor is the clearance around a via or a pad when the plane goes on within 1 mm beside the line. A slot is a gap, however narrow it is. The ends at the net's own pads and vias are not counted. With `outerFraction` above 0 a gap on the outer layers counts only when at least that share of the clock is there. One line per net, with the connector it passes closest and the place. Omitted, `connectorMm` is a fifth of the shorter side of the board, at most 10 mm: 10 mm on a board of 50 × 80 mm, 4 mm on one of 20 × 60 mm. A value you set holds as it is. The length limit is the smallest of `maxLengthMm`, λ/20 at five times `frequencyMHz` (when set), and the electrically-long length tr·c / (2√εr) for `riseTimeNs` (when set). |
| `via-stitching` | `frequencyMHz` 500, `epsilonR` 4.4, `spacingFactor` 1 | Warns when the farthest ground-zone copper is more than `spacingFactor` × λ/20 from a ground via or a plated ground pad. The distance is that from the copper to its nearest via, and not from via to via: in a square grid the farthest copper is half a diagonal away, so a grid of about λ/14 is close enough. Passes when ground is poured on one layer only. One via on several layers counts once. The line names the distance, the limit, and the frequency also when it passes. When [`product.radio`](../product.md) has a band above `frequencyMHz`, a note says how long λ/20 is there. That fails nothing, because it matters around the radio and its antenna, not on the whole board. |
| `board-edge` | `heightFactor` 3, `fastMm` 2.3, `ringMm` 2, `ringCoverage` 0.9 | Measures to the real Edge.Cuts outline, notches and cutouts included. Fails a clock track on an outer layer closer to the outline than `heightFactor` times the dielectric height under that layer; other signal nets warn, once per net at their closest point, and so does a clock that `product.frequencies` names with less than 1 MHz. A clock or a fast pair (USB, HDMI, PCIe, SuperSpeed, Ethernet) also warns when it is closer than `fastMm`, however thin the dielectric is. The first millimetres out of a connector of the net, or out of the contacts of a card, do not count for that. The message names the threshold. Warns when less than `ringCoverage` of the outline's length has ground copper within `ringMm`. |
| `return-path` | omitted `stitchRadiusMm`, `capacitorMm` 5 | A signal via whose return current changes its plane needs a way for that current. The planes are those beside the layers that the via joins, at its own place: a pour of ground or of a supply that comes within 1 mm of it, and of two planes above and below a layer the one that is less than twice as far away as the other. From one plane of a net to another the way is a via or a plated pad of that net inside the stitch radius. From ground to a supply, or between two supplies, no via can do it: that takes a capacitor of 10 nF or more between the two nets within `capacitorMm`. The via joins the layers where tracks and SMD pads of its net touch it. Fails such a clock via. Other signal vias warn, and so does a clock below 1 MHz whose frequency `product.frequencies` names. The line then says the frequency. Supply vias are skipped. Each line says how far the nearest ground via or capacitor is, the farthest first. After that it says where one more ground via fits, nearest to the signal via and in a ground pour, by the search of `geometry find-free` within 5 mm, or that none fits nearer than the present one. The radius is the larger of 1 mm and twice the thinner outer dielectric. In a script `d.stitch(#{ beside: true })` adds the vias of ground, and `return_vias` of the router keeps room for them from the start. A capacitor only this test names. |
| `crosstalk` | `spacingFactor` 3, `widthFactor` 3, `minParallelMm` 5, `minPercent` 1 | Tracks of two signal nets that run side by side on one layer, outside or inside the board, at any angle, with an edge gap under the spacing limit. All such pieces of two nets on a layer are added up, and together they have to reach `minParallelMm`. The gap is measured where they run side by side. Ground and supply nets, and the two halves of a differential pair, are skipped. The limit is `spacingFactor` times the dielectric height; on two-layer boards it is the smaller of that and `widthFactor − 1` times the wider trace (the 3W rule). One line per pair of nets and layer, at its closest place, with about how much of an edge of 1 ns gets over at the near end, the most first. Fails when one net is a clock and the other a line that is measured: its name contains `ADC`, `SENSE`, or `ISEN`, or has a word such as `AIN3`. Other pairs warn, and those with less than `minPercent` are only counted in a note. On two layers a note says how much gets over at the limit itself. |
| `esd-path` | `maxMm` 15, `searchMm` 50, `viaRadiusMm` 3, `groundMm` 1.5, `branchMm` 1.5 | A TVS or ESD part within `searchMm` of a connector. The distance is between their pads, to a connector on one of the part's lines when there is one. Warns past `maxMm`. Fails when no copper leads from its ground pad to a ground via within `viaRadiusMm`. Warns when that way is longer than `groundMm`: the track to the via and the via down to the ground plane, where ways side by side count as less than one. The line then says how many more vias right beside the pad are enough, and how long the way is with them. On two layers one via alone is about as long as `groundMm`, so there it often takes a second one. A clamp with no ground pad needs no via. Warns when a part hangs on the line more than `branchMm` before the clamp, seen from the connector along the copper. Capacitors and test points may stand there, and supplies are left out: nets with the name of one, or with 1 µF or more to ground. |
| `port-protection` | `bare` none | Each pin of the parts under `product.ports` in `pcbcraft.yaml`, one by one. Fails when it goes to a chip with nothing before it, and warns when only a resistor, a coil, a ferrite, a choke, a fuse, a diode, or a switch stands between them. A TVS or a Zener diode to ground on the way is enough. So are two diodes, in one body such as a BAV99 or in two: one from ground to the line, and one from the line to a net that takes the pulse up, with 1 µF to ground or a clamp of its own. So is 1 µF to ground, or 100 nF to ground with a resistor of 10 Ω or more behind it, or a resistor to a supply that has 100 nF. A capacitor of 100 nF behind the resistor, beside the chip, warns. A capacitor that is too small is named with its value, with how high a pulse of 8 kV brings it, and with what would be enough. So is one whose value cannot be read. A note names the clamp that holds each pin: **nobody compared its voltage with what the chip behind it bears**. When two ways lead to a net, the worse one counts. In a row of resistors it takes the pin on the other side, and it warns of a part whose nets it cannot follow. `bare` names pins that need nothing, such as `J1.4`, because the chip is made for it. With `shielded` the shield of the port has to lead to ground, by itself or through 1 nF or more. A resistor of 1 MΩ or a clamp alone warns. Without `product.ports` it judges nothing: the line is `skipped` and names what could be a port. |
| `inductor-leakage` | `warnMm` 15, `failMm` 8 | An `L` reference whose footprint and value name no ferrite, bead, or shielded part, and whose catalog card says nothing of a shield either, closer than `warnMm` to a `Y` reference or a crystal, ADC, op-amp, or RF footprint. Fails inside `failMm`. The line says whether the two parts are on the same side of the board. |
| `diff-pair-skew` | `limitPs` 50, `psPerMm` 5.5, `innerPsPerMm` 7 | The two halves of each pair, known by their names. Skew is the difference in delay on the way from part to part, counted with `psPerMm` on the outer layers and with `innerPsPerMm` between them and down a via. A branch to a test point or to a clamp does not count, nor does copper that no signal takes. A way ends at the pads of a connector or a chip, or at two like parts side by side, such as the capacitors or resistors of the pair. A USB-C socket has two pads for each line, one for each way to plug in: each is judged for itself, and the line names the worse, `from J1 (B6, B7) to U1`. A pair without a way from part to part is judged by all its track, and a note names it. The protocol is read from the net's own name, then from its sheet. A pair with no protocol warns above `limitPs`. `CAN`, `RS485`, `RS422`, `MIC`, `AUDIO`, and `SBU` pairs are only named: their edges take nanoseconds, and picoseconds do not matter to them. `USB` without `SS`, `TX`, or `RX` warns above 12.5 ps and fails above 25 ps, `PCIE` and USB SuperSpeed at 2.5 and 5 ps, `HDMI` at 5 and 25 ps, and `ETH` or `RJ45` at 25 and 50 ps. |
| `pair-impedance` | `tolerancePercent` 10, `pairs` none, `ignore` none | The impedance between the two tracks of a fast pair as it is routed, by the calculation of `b.impedance`: from the copper around the pair and the stackup of the board, with the program Elmer. USB should have 90 Ω, HDMI and Ethernet 100 Ω. These are known by the name of the net, its sheet, or a connector whose footprint is called USB, HDMI, RJ45, or type C. Everything else, such as CAN and RS-485, only when `pairs` names it: `[{ "nets": ["/CAN_P", "/CAN_N"], "ohms": 120 }]`, with a `tolerancePercent` of its own if you like. A pair of `pairs` that is off fails, a guessed one warns. A guessed pair counts from 15 mm on, HDMI and SuperSpeed from 3 mm, Ethernet from 25 mm. `ignore` takes nets of pairs that need no impedance, such as USB with 12 Mbit/s. The number is the mean along the line. When the mean is right, a stretch in a row that is off by more than the tolerance still warns, if it is as long as a guessed pair has to be to count. For a pair of `pairs` whose name says nothing that is 25 mm. When less than half of it could be calculated, because the two run apart or in arcs there, the test warns. It also warns when such a pair is on a board without a stackup, and when Elmer is not installed or turned off: then nothing was calculated, and nothing fails. |
| `stackup` | `minPlaneFill` 0.25 | Two copper layers pass. More layers fail when two adjacent layers are both without a ground or power zone covering `minPlaneFill` of the outline. A pair between two solid planes, of ground or of a supply and each over at least 60% of the outline, only warns: both layers have their plane, and what is left is crosstalk between the two, so route them at right angles. |
| `cavity-resonance` | omitted `epsilonR` | Passes. For every two neighbouring planes (ground or power pours over at least 25% of the outline, or several supplies that share a layer and cover 60% of it together), reports `f10`, `f01`, and `f11` in MHz, for lab planning. They are those of the largest area that a pour of the one and a pour of the other have in common, by the smallest rectangle around it, however it is turned. `f10` is along its longer side. When the copper covers less than 80% of that rectangle, the line says that the numbers are rough. Holes of up to 5 mm do not count as missing. Planes with less than a tenth of the board in common have no cavity. |
| `harmonic-limits` | off; `designMarginDb` 0, `limitColumn` `peak` | Compares RMS spectral lines with bands supplied in `settings`. `spectrum`, `bands`, and `citation` are required. There is no built-in limit table. For a trace in a CSV file, with its detector, bandwidth, and gaps, use [`SpectrumLimits`](SpectrumLimits.md). |

A part that is marked "do not populate" is not there for any check, neither as a filter or a clamp nor as a capacitor. Only `converter-loop` still names the empty place of a snubber. A connector counts in any case, because it is often soldered by hand. A ferrite with less than 1 Ω, such as `FB1` with `0R`, is a jumper and no filter.

Where the limits of some checks come from:

- The distances between parts in `decoupling`, `inductor-leakage`, `esd-path` (`maxMm`), and `io-filtering`, such as 5, 8, 15, and 25 mm, are rules of thumb and come from no standard. They find what is far away, and closer is still better.
- `esd-path`: a pulse of 8 kV by IEC 61000-4-2 rises to 30 A in less than a nanosecond, and a millimetre of track or via has about 0.7 nH. So 1.5 mm are about 1 nH, which adds 30 to 40 V to the voltage of the clamp. It does so in the way to ground (`groundMm`) and between a branch and the clamp (`branchMm`). The pulse brings 1.2 µC, which 1 µF takes up with 1.2 V: that is why supplies are left out of the order.
- `port-protection`: `io-filtering` is content with one filter at a connector, but a pulse takes the pin that has none. Nothing about the clamp is judged here. Its way to ground is the work of `esd-path`, and its voltage that of [`PortImmunity`](PortImmunity.md): a clamp of 24 V before a chip that has diodes of its own takes next to nothing, and the chip takes the pulse. This check cannot know it, because what a chip bears is only in its datasheet. Which way two diodes point is read from the names of their pins, `A` and `K`, or from a footprint of KiCad, where pad 1 is the cathode. Diodes that point the wrong way are no pair, and a note names those that do not say it. Nobody looks at the way to two diodes, because `esd-path` knows only a TVS. A pulse of 8 kV brings 1.2 µC, and that charges 100 nF to 12 V. Before the resistor they hold the pulse, and the resistor limits what goes on into the chip. Behind it they stand beside the chip, which takes 70 to 80% of the charge at that voltage. A ferrite changes the charge not at all: 16 to 26 A still arrive, by simulation. TI writes the same of small passive parts in general ([SLAA530](https://www.ti.com/lit/pdf/slaa530), section 2.3.1). From cables of 3 m on, IEC 61000-6-1 and 61000-6-2 also ask for bursts and for radio frequency on the cable (IEC 61000-4-6), and from 30 m on for surges at a line of signals. At a supply that comes from a DC network, and at a cable that goes outdoors, surges matter at any length. The check only says so.
- `clock-routing`: above a whole plane the return current flows right below the line, and the loop is only as high as the dielectric, on an outer layer as well as inside. Without the plane it goes around, and that loop radiates. What counts is how far around, so a slot of 0.2 mm is as bad as a wide one and a round hole costs almost nothing. The 0.3 mm and the 1 mm are rules of thumb, not values of a standard.
- `return-path`: the current of the return flows in the nearest plane. Ground and a supply are joined only by what lies between them: above some 100 MHz the planes themselves, when they are close, and below that a capacitor. The 5 mm of `capacitorMm` are a rule of thumb, because a capacitor needs more room than a via. 10 nF have 0.16 Ω at 100 MHz, less than the inductance of their own way.
- `board-edge`: three times the height is the usual rule for the field at the edge of a plane. On a board with 0.2 mm between a line and its plane that is only 0.6 mm. For fast pairs TI asks for 90 mils (2.3 mm) from the edge of the reference plane ([SPRACP4A](https://www.ti.com/lit/an/spracp4a/spracp4a.pdf), section 2.6). `fastMm` takes this for clocks too. The check measures to the edge of the board, and the plane ends a little before it, so 2.3 mm are the least. `fastMm` 0 turns this part off.
- `crosstalk`: the percentage is the noise at the near end of a quiet line, as part of the step on its neighbour. It comes from the inductance and capacitance between the two tracks and their images in the plane, and from the length: up to about 90 mm the noise of an edge of 1 ns grows with it. A chip with edges of 0.5 ns puts twice as much on a short run, and one with 5 ns a fifth. Beside a calculation of the fields the number is up to a fifth too low, so it is good for the order of the lines and not for a margin. What a receiver bears is for its datasheet: logic takes 10 % and more, a converter of 12 bits nothing of the kind. On two layers the plane is 1.5 mm away, so tracks that keep the 3W rule still get much, and only distance or a line of ground between them helps.
- `diff-pair-skew`: a bit of USB with 480 Mbit/s takes 2083 ps, one of HDMI with 6 Gbit/s 167 ps, and one of PCIe with 5 GT/s 200 ps. For HDMI the [design guide of TI](https://e2e.ti.com/cfs-file/__key/communityserver-discussions-components-files/138/4812.Texas-Instruments-HDMI-Design-Guide.pdf) allows the transmitter 66 ps at a clock of 225 MHz, which is 0.15 of a bit. The same part of a bit at 6 Gbit/s is 25 ps, where the check fails. The 5 ps are the goal. A via makes the way longer by its height, about 11 ps through a board of 1.6 mm, and TI asks for the same number of vias in both lines ([SLAAE45](https://www.ti.com/lit/an/slaae45/slaae45.pdf)). The other limits are goals of a layout, not values of a standard.
- `converter-loop`: set `estimateInductance: true` in the check settings to estimate the inductance of a routed loop in the report. An estimate may take time and has a 4,096-piece limit in EMC. The method is the same as [`b.inductance`](../scripting-api/Board.md#inductancefrom-net-args). The millimetres are what is judged, because they are known before anything is routed. As a rule a millimetre of the loop has about 1 nH, and 2 A that change within 5 ns make 2.4 V in 6 nH, on top of the voltage at the switch. Close to the pins a capacitor of 10 µF does as well as one of 100 nF, because both have the inductance of their size. Farther away a small one still finds room at the pins.
- `pair-impedance`: a line is short while a signal runs along it within a sixth of the time that its edge takes. The edge of USB with 480 Mbit/s takes 500 ps, so that is 15 mm. For Ethernet it would be more, but the makers of its chips ask for 100 Ω from an inch on. A stretch that is shorter than this evens out with its neighbours, and a longer one reflects by itself, so the same lengths hold for a part of a line. No name says how fast USB runs, so a guessed pair only warns.

`pair-impedance` calculates each cross-section once, also when several pairs have it, and first those that most of a line has. A line that looks wrong is then calculated in more places before it is reported. That takes 1 to 5 seconds for a pair, 11 s for ten pairs, and 44 s for the 40 pairs of a board with 80 MB of copper. After a minute it stops and names the pairs that are left. `EMCValidator.pair-impedance` under `skipped` in `pcbcraft.yaml` leaves the calculation out.

`limitColumn` is `peak`, `quasiPeak`, or `average`. A limit is a number, or `{ "start", "stop" }` varying linearly with log frequency. Levels are RMS in the same unit as the limits. A margin below 0 fails. A margin below `designMarginDb`, which is 0 or more, warns. The line says this comparison is not a compliance determination.

`--format json` prints every finding with its `net`, `ref`, place `at`, measured `value`, and `limit`, as far as the subtest knows them. See [The findings as data](../tests.md#the-findings-as-data).

A skip in `pcbcraft.yaml` is `EMCValidator.decoupling`, and the same form for the other subtest names.

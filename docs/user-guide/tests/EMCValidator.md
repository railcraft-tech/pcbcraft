# EMCValidator

[Tests](../tests.md)

Geometric EMC risk screen. `pcbcraft tests init type EMCValidator emc` writes `tests/pcbcraft/emc.json` and adds `emc` to the `quick` group. Run it with `pcbcraft tests run --name emc`.

A failed subtest fails the run. A warning does not. This is not an FCC, CISPR, or CE determination.

The values below are the defaults, except `harmonic-limits`: that subtest stays off, and the spectrum is a synthetic illustration, not a regulatory table. `dielectricHeightMm`, `stitchRadiusMm`, `connectorMm`, `frequencyMHz` (clock), `riseTimeNs`, and the `epsilonR` of `cavity-resonance` are omitted on purpose. Leaving `dielectricHeightMm` out means the height under each outer layer in the board's stackup (Board Setup, Physical Stackup). A board without a stackup gets 1.6 mm on two copper layers and 0.2 mm on four or more. Leaving `stitchRadiusMm` out means the larger of 1 mm and twice the thinner of those heights. Leaving `connectorMm` out means a fifth of the shorter side of the board, at most 10 mm. Leaving that `epsilonR` out means the value in the stackup, or 4.4.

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
          "nets": ["SW", "PH", "LX"]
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
          "outerFraction": 0.5,
          "epsilonR": 4.4,
          "nets": ["CLK", "CLOCK", "SCLK", "MCLK", "BCLK", "REFCLK", "SCK", "XTAL", "OSC", "XIN", "XOUT"]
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
          "ringMm": 2,
          "ringCoverage": 0.9
        }
      },
      "return-path": {
        "enabled": true,
        "settings": {}
      },
      "crosstalk": {
        "enabled": true,
        "settings": {
          "spacingFactor": 3,
          "widthFactor": 3,
          "minParallelMm": 5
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

`checks` is an object keyed by subtest name. `enabled` turns that subtest on or off. `settings` replaces the defaults named below; omitted keys keep those defaults. A subtest missing from `checks` keeps its own default, including whether it runs. `harmonic-limits` is off until `enabled` is true. The others run.

Distances between parts are between pad centres; `inductor-leakage` uses the middle of each part, and `converter-loop` the edges of the pads. Distances to the board edge and between tracks are from the edge of the copper.

A net is judged by its own name, without the sheet path: `/3V3 buck/BOOT` is `BOOT`, not a rail. The name is split into tokens at `_`, `-`, and similar separators, and matched token by token.

- A ground net has a token containing `GND`, or one that is `GROUND`, `EARTH`, `0V`, or `VSS` with an optional `A`/`D`/`P` domain prefix, an `A`/`D`/`IO`/`Q` suffix, or digits (`AVSS`, `VSSA`, `VSS_1`).
- A power rail starts with `+`, or has a voltage token (`3V3`, `5V`, `12V`, `1V8`, `3.3V`, `1.8V`, `V5`, `PP3V3`), or a `VCC`, `VDD`, `VEE`, `VIN`, `VBUS`, `VBAT`, `VSYS`, or `VMOT` token, with an optional `A`/`D`/`P` domain prefix (`AVDD`, `DVCC`, `PVIN`).
- A name that also has a control or sense token (`EN`, `SHDN`, `PG`, `PGOOD`, `DET`, `SENSE`, `FB`, `MON`, `ADC`, `FAULT`, `SEL`, …) is a signal, not a rail, so `5V_EN` and `EN_5V0` are not checked as rails.

A part is judged by its reference, its footprint name, its value, and the name of its symbol. The library name does not count, except one of a footprint that starts with `Connector`.

- A TVS or ESD part has `TVS`, `ESD`, `USBLC`, `RCLAMP`, `PRTR`, `SRV05`, or `SP050` in the footprint name, a symbol such as `D_TVS`, or a value or a symbol of a known family, such as `USBLC6-2SC6`, `SMBJ24A`, `PESD5V0S1BA`, or `TPD4E05`.
- A ferrite has `FERRITE`, `BEAD`, or `CHOKE` in the footprint name or the value, a symbol such as `FerriteBead`, an `FB` reference, or a value such as `600R@100MHz`.
- A connector has a `J` reference, or a footprint named as one, and at least two pins with nets. A lone solder pad called `J1` is not a connector for any subtest. Pads that share a number are one pin.

| Subtest | Defaults | Result |
| --- | --- | --- |
| `ground-plane` | `minFill` 0.60, `maxIslands` 3, `flagSplitGrounds` true | Fails with no ground zone on two or more copper layers, or when one ground net forms more islands than `maxIslands`. Pours on one layer join when their outlines touch; pours on different layers join through a via or a plated pad of that net that reaches both. A stitched four-layer ground is one island. Warns when the best layer's fill is under `minFill`, or when more than one ground net has a zone. Names every zone that has no copper in the file: a warning, or a failure when no ground zone has any. |
| `decoupling` | `warnMm` 5, `failMm` 8, `missingMm` 10, `viaMm` 3, `clusterMm` 2, `hfMaxUf` 1, `sensePins` none | Every power pad of a `U` or `IC` part needs a `C` on that rail and on ground. A pin that its symbol calls `input` only looks at the rail, such as the VBUS pin of a USB controller, and needs none, when another pin of the symbol is a `power_in`. `sensePins`, such as `["U1.36"]`, names such pins when the symbol does not. Power pads within `clusterMm` of each other count as one group, and one capacitor can serve several groups. Fails at `failMm` or `missingMm`. Warns at `warnMm`. On more than two layers, warns when no ground or rail via, or plated pad, is within `viaMm` of the capacitor's ground pad. Warns when a rail's capacitors all have known values above `hfMaxUf` µF, so no high-frequency capacitor is present. Values come from the schematic; an unreadable schematic skips that rule. |
| `io-filtering` | `filterRadiusMm` 25, `minGroundPins` 2, `signalDivisor` 4, `minPins` 5 | Fails an external connector (USB, Ethernet, HDMI, RJ45 in the footprint name) with no ferrite, choke, or TVS on one of its non-ground nets within `filterRadiusMm`. Other connectors warn. When [`product.ports`](../product.md) names the ports, one with a `cable` fails too, and a connector that it does not name is inside the product and needs no filter. Pins are counted once per pad number. A connector with at least `minPins` pins warns when it has more than 2 signal pins and fewer ground pins than `max(minGroundPins, ceil(signals / signalDivisor))`. Ground, supply, and unconnected pins are not signals. |
| `switching-copper` | `warnMm2` 25, `failMm2` 100, `nets` `SW`, `PH`, `LX` | Copper area of tracks and zones on those net tokens. `SW` must match whole, so push-button nets `SW1`, `SW2` are not switch nodes; other tokens may end in a number (`LX1`). A net with a `BTN`, `KEY`, `BUTTON`, `PB`, `PUSH`, `ENC`, or `ENCODER` token never matches, and neither does a rail such as `VBAT_SW`. Warns at `warnMm2`, fails at `failMm2`. |
| `converter-loop` | `maxMm` 6, `nearMm` 3, `smallUf` 1 | The loop in which a converter switches its current: from the pin of the chip through the nearest ceramic capacitor, and back from ground. In a buck that capacitor is at the input, in a boost at the output, and a buck-boost has both. Warns when the loop is longer than `maxMm`, when it is longer than `nearMm` and no capacitor of up to `smallUf` µF is within `maxMm`, and when there is no ceramic at all. A diode beside the chip belongs to the loop. The gaps are straight, from pad edge to pad edge, so the copper is never shorter; to a capacitor on the other side of the board its thickness is added both ways. Capacitors that are not fitted, below 10 nF, or electrolytic do not count. A converter is known by an inductor and the names of the pins at it: `SW`, `LX`, `PH`, or `PHASE`, then `PMID`, `PVIN`, or `VIN`, `VOUT`, and `PGND`. Every converter gets a line with its length, with the inductance of the loop when it is routed, and with its snubber, or that there is no place for one, which is only a remark. A line says so when a chip is not judged: transistors outside of it, or names that leave open where its input or output is. |
| `clock-routing` | `maxLengthMm` 100, omitted `connectorMm`, `outerFraction` 0.5, `epsilonR` 4.4, `nets` `CLK`, `CLOCK`, `SCLK`, `MCLK`, `BCLK`, `REFCLK`, `SCK`, `XTAL`, `OSC`, `XIN`, `XOUT` | Warns within `connectorMm` of the pads of a connector, or of a port with a `cable` in [`product.ports`](../product.md), that the clock is not routed to, over the length limit, or with more than `outerFraction` of the length on `F.Cu` or `B.Cu` when an inner layer exists and the next layer below is not whole there. Whole is one pour of ground or of one supply all along the line. Up to 0.3 mm without it are no gap, only the corner of a hole, and the ends at pads and vias are not counted. One line per net, with the connector it passes closest and the place. Omitted, `connectorMm` is a fifth of the shorter side of the board, at most 10 mm: 10 mm on a board of 50 × 80 mm, 4 mm on one of 20 × 60 mm. A value you set holds as it is. The length limit is the smallest of `maxLengthMm`, λ/20 at five times `frequencyMHz` (when set), and the electrically-long length tr·c / (2√εr) for `riseTimeNs` (when set). |
| `via-stitching` | `frequencyMHz` 500, `epsilonR` 4.4, `spacingFactor` 1 | Warns when the farthest ground-zone copper is more than `spacingFactor` × λ/20 from a ground via or a plated ground pad. Passes when ground is poured on one layer only. One via on several layers counts once. |
| `board-edge` | `heightFactor` 3, `ringMm` 2, `ringCoverage` 0.9 | Measures to the real Edge.Cuts outline, notches and cutouts included. Fails a clock track on an outer layer closer to the outline than `heightFactor` times the dielectric height under that layer; other signal nets warn, once per net at their closest point. The message names the threshold. Warns when less than `ringCoverage` of the outline's length has ground copper within `ringMm`. |
| `return-path` | omitted `stitchRadiusMm` | A signal via needs a ground via or a plated ground pad inside the stitch radius only when the layers it joins share no adjacent plane, so its return current changes reference. It joins the layers where tracks and SMD pads of its net touch it. Fails such a clock via. Other signal vias warn. Supply vias are skipped. Each line says how far the nearest ground via is, the farthest first. After that it says where one more ground via fits, nearest to the signal via and in a ground pour, by the search of `geometry find-free` within 5 mm, or that none fits nearer than the present one. The radius is the larger of 1 mm and twice the thinner outer dielectric. In a script `d.stitch(#{ beside: true })` adds these vias, and `return_vias` of the router keeps room for them from the start. |
| `crosstalk` | `spacingFactor` 3, `widthFactor` 3, `minParallelMm` 5 | Parallel outer-layer tracks of two signal nets, at any angle, whose edge gap is under the spacing limit for at least `minParallelMm`. The gap is measured where they run side by side. Ground and supply nets, and the two halves of a differential pair, are skipped. The limit is `spacingFactor` times the dielectric height; on two-layer boards it is the smaller of that and `widthFactor − 1` times the wider trace (the 3W rule). One line per net pair, at its closest parallel run. Fails when one net is a clock and the other name contains `ADC`, `SENSE`, `AIN`, or `ISEN`. Other pairs warn. |
| `esd-path` | `maxMm` 15, `searchMm` 50, `viaRadiusMm` 3, `groundMm` 1.5, `branchMm` 1.5 | A TVS or ESD part within `searchMm` of a connector. The distance is between their pads, to a connector on one of the part's lines when there is one. Warns past `maxMm`. Fails when no copper leads from its ground pad to a ground via within `viaRadiusMm`. Warns when that way is longer than `groundMm`: the track to the via and the via down to the ground plane, where ways side by side count as less than one. A clamp with no ground pad needs no via. Warns when a part hangs on the line more than `branchMm` before the clamp, seen from the connector along the copper. Capacitors and test points may stand there, and supplies are left out: nets with the name of one, or with 1 µF or more to ground. |
| `port-protection` | `bare` none | Each pin of the parts under `product.ports` in `pcbcraft.yaml`, one by one. Fails when it goes to a chip with nothing before it, and warns when only a resistor, a coil, a fuse, a diode, or a switch stands between them. A TVS, a Zener diode to ground, a pair of diodes to ground and supply such as a BAV99, a ferrite, or a choke on the way is enough, and so is 1 µF to ground, or a resistor of 10 Ω or more together with 100 nF to ground. With less it says how high a pulse of 8 kV brings the capacitor. In a row of resistors it takes the pin on the other side, and it warns of a part whose nets it cannot follow. `bare` names pins that need nothing, such as `J1.4`, because the chip is made for it. With `shielded` the shield of the port has to lead to ground. Without `product.ports` it judges nothing and says so. |
| `inductor-leakage` | `warnMm` 15, `failMm` 8 | An `L` reference whose footprint and value name no ferrite, bead, or shielded part, closer than `warnMm` to a `Y` reference or a crystal, ADC, op-amp, or RF footprint. Fails inside `failMm`. The line says whether the two parts are on the same side of the board. |
| `diff-pair-skew` | `limitPs` 50, `psPerMm` 5.5, `innerPsPerMm` 7 | Pairs ending `_P`/`_N`, `_DP`/`_DM`, `_D+`/`_D-`, or `+`/`-` when the name also has a diff-pair token (`D`, `USB`, `LVDS`, `CAN`, `RS485`, `MIC`, `TX`, `RX`, `ETH`, `HDMI`, …), so `BAT+`/`BAT-` and `SPK+`/`SPK-` are not pairs. Skew is the difference in delay, counted with `psPerMm` on the outer layers and `innerPsPerMm` between them. The protocol is read from the net's own name, then from its sheet. A pair with no protocol, and a `CAN`, `RS485`, `RS422`, `MIC`, or `AUDIO` pair, warns above `limitPs`. `USB` without `SS`, `TX`, or `RX` fails above 25 ps. `PCIE`, `HDMI`, or USB SuperSpeed fails above 5 ps. `ETH` or `RJ45` fails above 50 ps. These three warn above half their limit. |
| `pair-impedance` | `tolerancePercent` 10, `pairs` none, `ignore` none | The impedance between the two tracks of a fast pair as it is routed, by the calculation of `b.impedance`: from the copper around the pair and the stackup of the board, with the program Elmer. USB should have 90 Ω, HDMI and Ethernet 100 Ω. These are known by the name of the net, its sheet, or a connector whose footprint is called USB, HDMI, RJ45, or type C. Everything else, such as CAN and RS-485, only when `pairs` names it: `[{ "nets": ["/CAN_P", "/CAN_N"], "ohms": 120 }]`, with a `tolerancePercent` of its own if you like. A pair of `pairs` that is off fails, a guessed one warns. A guessed pair counts from 15 mm on, HDMI and SuperSpeed from 3 mm, Ethernet from 25 mm. `ignore` takes nets of pairs that need no impedance, such as USB with 12 Mbit/s. The number is the mean along the line. When less than half of it could be calculated, because the two run apart or in arcs there, the test warns. It also warns when such a pair is on a board without a stackup, and when Elmer is not installed or turned off: then nothing was calculated, and nothing fails. |
| `stackup` | `minPlaneFill` 0.25 | Two copper layers pass. More layers fail when two adjacent layers are both without a ground or power zone covering `minPlaneFill` of the outline. A pair between two solid ground pours, each over at least 60% of the outline, only warns: both layers have their plane, and what is left is crosstalk between the two, so route them at right angles. |
| `cavity-resonance` | omitted `epsilonR` | Passes. For every two neighbouring planes (ground or power pours over at least 25% of the outline), reports `f10`, `f01`, and `f11` of the outline in MHz, for lab planning. |
| `harmonic-limits` | off; `designMarginDb` 0, `limitColumn` `peak` | Compares RMS spectral lines with bands supplied in `settings`. `spectrum`, `bands`, and `citation` are required. There is no built-in limit table. For a trace in a CSV file, with its detector, bandwidth, and gaps, use [`SpectrumLimits`](SpectrumLimits.md). |

Where the limits of some checks come from:

- `esd-path`: a pulse of 8 kV by IEC 61000-4-2 rises to 30 A in less than a nanosecond, and a millimetre of track or via has about 0.7 nH. So 1.5 mm are about 1 nH, which adds 30 to 40 V to the voltage of the clamp. It does so in the way to ground (`groundMm`) and between a branch and the clamp (`branchMm`). The pulse brings 1.2 µC, which 1 µF takes up with 1.2 V: that is why supplies are left out of the order.
- `port-protection`: `io-filtering` is content with one filter at a connector, but a pulse takes the pin that has none. Nothing about the clamp is judged here, that is the work of `esd-path`. From cables of 3 m on, IEC 61000-6-1 and 61000-6-2 also ask for bursts, and from 30 m on for surges. The check only says so.
- `clock-routing`: above a whole plane the return current flows right below the line, and the loop is only as high as the dielectric, on an outer layer as well as inside. Without the plane it goes around, and that loop radiates. `outerFraction` and the 0.3 mm are rules of thumb, not values of a standard.
- `converter-loop`: a loop that is routed also has its inductance in the line, `1.8 mm and about 0.9 nH`, by the calculation of [`b.inductance`](../scripting-api/Board.md#inductancefrom-net-args). The millimetres are what is judged, because they are known before anything is routed. As a rule a millimetre of the loop has about 1 nH, and 2 A that change within 5 ns make 2.4 V in 6 nH, on top of the voltage at the switch. Close to the pins a capacitor of 10 µF does as well as one of 100 nF, because both have the inductance of their size. Farther away a small one still finds room at the pins.
- `pair-impedance`: a line is short while a signal runs along it within a sixth of the time that its edge takes. The edge of USB with 480 Mbit/s takes 500 ps, so that is 15 mm. For Ethernet it would be more, but the makers of its chips ask for 100 Ω from an inch on. No name says how fast USB runs, so a guessed pair only warns.

`pair-impedance` calculates each cross-section once, also when several pairs have it, and first those that most of a line has. A line that looks wrong is then calculated in more places before it is reported. That takes 1 to 5 seconds for a pair, 11 s for ten pairs, and 44 s for the 40 pairs of a board with 80 MB of copper. After a minute it stops and names the pairs that are left. `EMCValidator.pair-impedance` under `skipped` in `pcbcraft.yaml` leaves the calculation out.

`limitColumn` is `peak`, `quasiPeak`, or `average`. A limit is a number, or `{ "start", "stop" }` varying linearly with log frequency. Levels are RMS in the same unit as the limits. A margin below 0 fails. A margin below `designMarginDb` warns. The line says this comparison is not a compliance determination.

`--format json` prints every finding with its `net`, `ref`, place `at`, measured `value`, and `limit`, as far as the subtest knows them. See [The findings as data](../tests.md#the-findings-as-data).

A skip in `pcbcraft.yaml` is `EMCValidator.decoupling`, and the same form for the other subtest names.

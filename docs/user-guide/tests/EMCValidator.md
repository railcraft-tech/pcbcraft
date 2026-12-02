# EMCValidator

[Tests](../tests.md)

Geometric EMC risk screen. `pcbcraft tests init type EMCValidator emc` writes `tests/pcbcraft/emc.json` and adds `emc` to the `quick` group. Run it with `pcbcraft tests run --name emc`.

A failed subtest fails the run. A warning does not. This is not an FCC, CISPR, or CE determination.

The values below are the defaults, except `harmonic-limits`: that subtest stays off, and the spectrum is a synthetic illustration, not a regulatory table. `dielectricHeightMm`, `stitchRadiusMm`, `frequencyMHz` (clock), and `riseTimeNs` are omitted on purpose. Leaving `dielectricHeightMm` out means 1.6 mm on two copper layers and 0.2 mm on four or more. Leaving `stitchRadiusMm` out means the larger of 1 mm and twice that height.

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
      "clock-routing": {
        "enabled": true,
        "settings": {
          "maxLengthMm": 100,
          "connectorMm": 10,
          "outerFraction": 0.5,
          "epsilonR": 4.4,
          "nets": ["CLK", "CLOCK", "XTAL", "OSC", "XIN", "XOUT"]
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
          "minVias": 2
        }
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
          "psPerMm": 5.5
        }
      },
      "stackup": {
        "enabled": true,
        "settings": { "minPlaneFill": 0.25 }
      },
      "cavity-resonance": {
        "enabled": true,
        "settings": { "epsilonR": 4.4 }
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

Distances use pad centres and copper outlines. Net names are split into tokens at `_`, `-`, `/` and similar separators, and matched token by token.

- A ground net has a token containing `GND`, or one that is `GROUND`, `EARTH`, `0V`, or `VSS` with an optional `A`/`D`/`P` domain prefix, an `A`/`D`/`IO`/`Q` suffix, or digits (`AVSS`, `VSSA`, `VSS_1`).
- A power rail starts with `+`, or has a voltage token (`3V3`, `5V`, `12V`, `1V8`, `3.3V`, `1.8V`, `V5`, `PP3V3`), or a `VCC`, `VDD`, `VEE`, `VIN`, `VBUS`, `VBAT`, `VSYS`, or `VMOT` token, with an optional `A`/`D`/`P` domain prefix (`AVDD`, `DVCC`, `PVIN`).
- A name that also has a control or sense token (`EN`, `SHDN`, `PG`, `PGOOD`, `DET`, `SENSE`, `FB`, `MON`, `ADC`, `FAULT`, `SEL`, …) is a signal, not a rail, so `5V_EN` and `EN_5V0` are not checked as rails.

| Subtest | Defaults | Result |
| --- | --- | --- |
| `ground-plane` | `minFill` 0.60, `maxIslands` 3, `flagSplitGrounds` true | Fails with no ground zone on two or more copper layers, or when one ground net forms more islands than `maxIslands`. Pours on one layer join when their outlines touch; pours on different layers join through a via of that net that reaches both. A stitched four-layer ground is one island. Warns when the best layer's fill is under `minFill`, or when more than one ground net has a zone. |
| `decoupling` | `warnMm` 5, `failMm` 8, `missingMm` 10, `viaMm` 3, `clusterMm` 2, `hfMaxUf` 1 | Every power pad of a `U` or `IC` part needs its own `C` on that rail and on ground. Power pads within `clusterMm` of each other count as one group sharing a capacitor. Fails at `failMm` or `missingMm`. Warns at `warnMm`. On more than two layers, warns when no ground or rail via is within `viaMm` of the capacitor's ground pad. Warns when a rail's capacitors all have known values above `hfMaxUf` µF, so no high-frequency capacitor is present. Values come from the schematic; an unreadable schematic skips that rule. |
| `io-filtering` | `filterRadiusMm` 25, `minGroundPins` 2, `signalDivisor` 4, `minPins` 5 | A `J` reference, or a footprint named as a connector. Fails an external connector (USB, Ethernet, HDMI, RJ45 in the footprint name) with no ferrite, choke, or TVS within `filterRadiusMm` that shares one of its non-ground nets. Other connectors warn. Pins are counted once per pad number. A connector with at least `minPins` pins warns when signal pins exceed 2 and ground pins are below `max(minGroundPins, ceil(signals / signalDivisor))`. |
| `switching-copper` | `warnMm2` 25, `failMm2` 100, `nets` `SW`, `PH`, `LX` | Copper area of tracks and zones on those net tokens. A token must match whole, so push-button nets `SW1`, `SW2` are not switch nodes, and nets with a `BTN`, `KEY`, `BUTTON`, or `PB` token never match. Warns at `warnMm2`, fails at `failMm2`. |
| `clock-routing` | `maxLengthMm` 100, `connectorMm` 10, `outerFraction` 0.5, `epsilonR` 4.4, `nets` `CLK`, `CLOCK`, `XTAL`, `OSC`, `XIN`, `XOUT` | Warns over the length limit, within `connectorMm` of a connector, or with more than `outerFraction` of the length on `F.Cu` or `B.Cu` when an inner layer exists. The limit is the smallest of `maxLengthMm`, λ/20 at five times `frequencyMHz` (when set), and the electrically-long length tr·c / (2√εr) for `riseTimeNs` (when set). |
| `via-stitching` | `frequencyMHz` 500, `epsilonR` 4.4, `spacingFactor` 1 | Warns when the farthest ground-zone copper is more than `spacingFactor` × λ/20 from a ground via. One via on several layers counts once. |
| `board-edge` | `heightFactor` 3, `ringMm` 2, `ringCoverage` 0.9 | Measures to the real Edge.Cuts outline, notches and cutouts included. Fails a clock track on an outer layer closer to the outline than `heightFactor` times the dielectric height; other signal nets warn, once per net at their closest point. The message names the threshold. Warns when ground copper covers less than `ringCoverage` of the outline within `ringMm`. |
| `return-path` | omitted `stitchRadiusMm` | A signal via needs a ground via inside the stitch radius only when the layers it joins share no adjacent plane, so its return current changes reference. Fails such a clock via. Other signal vias warn. The radius is the larger of 1 mm and twice the dielectric height. |
| `crosstalk` | `spacingFactor` 3, `widthFactor` 3, `minParallelMm` 5 | Parallel outer-layer tracks, at any angle, whose edge gap is under the spacing limit for at least `minParallelMm`. The limit is `spacingFactor` times the dielectric height; on two-layer boards it is the smaller of that and `widthFactor − 1` times the wider trace (the 3W rule). One line per net pair, at its closest parallel run. Fails when one net is a clock and the other name contains `ADC`, `SENSE`, `AIN`, or `ISEN`. Other pairs warn. |
| `esd-path` | `maxMm` 15, `searchMm` 50, `viaRadiusMm` 3, `minVias` 2 | A footprint whose name contains `TVS`, `ESD`, `USBLC`, `RCLAMP`, `PRTR`, `SRV05`, or `SP050`, within `searchMm` of a connector. Warns past `maxMm`. Fails with no ground via inside `viaRadiusMm`. Fewer than `minVias` warns. |
| `inductor-leakage` | `warnMm` 15, `failMm` 8 | An `L` reference whose footprint is not a ferrite, bead, or shielded part, closer than `warnMm` to a `Y` reference or a crystal, ADC, op-amp, or RF footprint. Fails inside `failMm`. |
| `diff-pair-skew` | `limitPs` 50, `psPerMm` 5.5 | Pairs ending `_P`/`_N`, `_DP`/`_DM`, `_D+`/`_D-`, or `+`/`-` when the name also has a diff-pair token (`D`, `USB`, `LVDS`, `CAN`, `RS485`, `MIC`, `TX`, `RX`, `ETH`, `HDMI`, …), so `BAT+`/`BAT-` and `SPK+`/`SPK-` are not pairs. Skew is the length difference times `psPerMm`. A pair with no protocol name warns above `limitPs`. `USB` without `SS`, `TX`, or `RX` fails above 25 ps. `PCIE`, `HDMI`, or USB SuperSpeed fails above 5 ps. `ETH` or `RJ45` fails above 50 ps. |
| `stackup` | `minPlaneFill` 0.25 | Two copper layers pass. More layers fail when two adjacent layers are both without a ground or power zone covering `minPlaneFill` of the outline. |
| `cavity-resonance` | `epsilonR` 4.4 | Passes and reports `f10`, `f01`, and `f11` for the outline. |
| `harmonic-limits` | off; `designMarginDb` 0, `limitColumn` `peak` | Compares RMS spectral lines with bands supplied in `settings`. `spectrum`, `bands`, and `citation` are required. There is no built-in limit table. |

`limitColumn` is `peak`, `quasiPeak`, or `average`. A limit is a number, or `{ "start", "stop" }` varying linearly with log frequency. Levels are RMS in the same unit as the limits. A margin below 0 fails. A margin below `designMarginDb` warns. The line says this comparison is not a compliance determination.

A skip in `pcbcraft.yaml` is `EMCValidator.decoupling`, and the same form for the other subtest names.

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

`spec.checks` is an object keyed by subtest name. Each value has `enabled` and `settings`. `settings` overrides the defaults listed below; a key left out keeps its default. A subtest left out of `checks` keeps its own default, including whether it runs. `harmonic-limits` stays off until `enabled` is true. The other subtests run.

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

**Say first what leads outside.** `port-protection` judges nothing, and says so, until `product.ports` in `pcbcraft.yaml` names the parts that a cable or a hand reaches. Ask the user which connectors those are, how long the cables get, and whether they are shielded, or take it from the documents of the project. Do not guess it from the names: a header inside the case looks the same. `product.frequencies` names clocks and converters with their frequency, for nets that no name gives away:

```yaml
product:
  ports:
    J1: { cable: 1.5m }
    J2: { cable: 5m, shielded: true }
    SW1:
  frequencies:
    U3: 500kHz
    /CLK: 25MHz
```

Read the command output. It cuts long lists; `--format json` (`format: "json"` over MCP) gives every finding as data, with `subtest`, `severity`, `message`, and where known `net`, `ref`, `at` [x, y] in mm, `value`, `limit`, `unit`, and `repair` (`message`, and `at` [x, y] where a via fits). Exit code 1 is a failed subtest. Exit code 2 is a schema or setup error. A skip in `pcbcraft.yaml` is `EMCValidator.decoupling`, and the same form for the other names.

The checks measure filled copper. Fill the zones in KiCad (`B`) and save the board before a run; `ground-plane` names the zones that have no copper.

Distances between parts are between pad centres; `inductor-leakage` uses the middle of each part, and `converter-loop` the edges of the pads. Distances to the board edge and between tracks are from the edge of the copper.

A net is judged by its own name, without the sheet path: `/3V3 buck/BOOT` is `BOOT`, not a rail. The name is split into tokens at `_`, `-`, and similar separators, and matched token by token.

- A ground net has a token containing `GND`, or one that is `GROUND`, `EARTH`, `0V`, or `VSS` with an optional `A`/`D`/`P` domain prefix, an `A`/`D`/`IO`/`Q` suffix, or digits (`AVSS`, `VSSA`, `VSS_1`).
- A power rail starts with `+`, or has a voltage token (`3V3`, `5V`, `12V`, `1V8`, `3.3V`, `1.8V`, `V5`, `PP3V3`), or a `VCC`, `VDD`, `VEE`, `VIN`, `VBUS`, `VBAT`, `VSYS`, or `VMOT` token, with an optional `A`/`D`/`P` domain prefix (`AVDD`, `DVCC`, `PVIN`).
- A name that also has a control or sense token (`EN`, `SHDN`, `PG`, `PGOOD`, `DET`, `SENSE`, `FB`, `MON`, `ADC`, `FAULT`, `SEL`, …) is a signal, not a rail, so `5V_EN` and `EN_5V0` are not checked as rails.

A part is judged by its reference, its footprint name, its value, and the name of its symbol. The library name does not count, except one of a footprint that starts with `Connector`.

- A TVS or ESD part has `TVS`, `ESD`, `USBLC`, `RCLAMP`, `PRTR`, `SRV05`, or `SP050` in the footprint name, a symbol such as `D_TVS`, or a value or a symbol of a known family, such as `USBLC6-2SC6`, `SMBJ24A`, `PESD5V0S1BA`, or `TPD4E05`.
- A ferrite has `FERRITE`, `BEAD`, or `CHOKE` in the footprint name or the value, a symbol such as `FerriteBead`, an `FB` reference, or a value such as `600R@100MHz`.
- A connector has a `J` reference, or a footprint named as one, and at least two pins with nets. A lone solder pad called `J1` is not a connector for any subtest. Pads that share a number are one pin.

How to repair a finding: [emc-design](../pcbcraft/knowledge/emc-design.md), [routing](../pcbcraft/knowledge/routing.md), and [grounding-noise](../pcbcraft/knowledge/grounding-noise.md). Their numbers are design goals and often stricter than the limits here.

## Subtests

| Name | Defaults | What it reports |
| --- | --- | --- |
| `ground-plane` | `minFill` 0.60, `maxIslands` 3, `flagSplitGrounds` true | Fails with no ground zone on two or more copper layers, or when one ground net forms more islands than `maxIslands`. Pours on one layer join when their outlines touch; pours on different layers join through a via or a plated pad of that net that reaches both. A stitched four-layer ground is one island. Warns when the best layer's fill is under `minFill`, or when more than one ground net has a zone. Names every zone that has no copper in the file: a warning, or a failure when no ground zone has any. |
| `decoupling` | `warnMm` 5, `failMm` 8, `missingMm` 10, `viaMm` 3, `clusterMm` 2, `hfMaxUf` 1, `sensePins` none | Every power pad of a `U` or `IC` part needs a `C` on that rail and on ground. A pin that its symbol calls `input` only looks at the rail, such as the VBUS pin of a USB controller, and needs none, when another pin of the symbol is a `power_in`. `sensePins`, such as `["U1.36"]`, names such pins when the symbol does not. Power pads within `clusterMm` of each other count as one group, and one capacitor can serve several groups. Fails at `failMm` or `missingMm`. Warns at `warnMm`. On more than two layers, warns when no ground or rail via, or plated pad, is within `viaMm` of the capacitor's ground pad. Warns when a rail's capacitors all have known values above `hfMaxUf` µF, so no high-frequency capacitor is present. Values come from the schematic; an unreadable schematic skips that rule. |
| `io-filtering` | `filterRadiusMm` 25, `minGroundPins` 2, `signalDivisor` 4, `minPins` 5 | Fails an external connector (USB, Ethernet, HDMI, RJ45 in the footprint name) with no ferrite, choke, or TVS on one of its non-ground nets within `filterRadiusMm`. Other connectors warn. With `product.ports` a port with a `cable` fails too, and a connector that is no port needs no filter. Pins are counted once per pad number. A connector with at least `minPins` pins warns when it has more than 2 signal pins and fewer ground pins than `max(minGroundPins, ceil(signals / signalDivisor))`. Ground, supply, and unconnected pins are not signals. |
| `switching-copper` | `warnMm2` 25, `failMm2` 100, `nets` `SW`, `PH`, `LX` | Copper area of tracks and zones on those net tokens. `SW` must match whole, so push-button nets `SW1`, `SW2` are not switch nodes; other tokens may end in a number (`LX1`). A net with a `BTN`, `KEY`, `BUTTON`, `PB`, `PUSH`, `ENC`, or `ENCODER` token never matches, and neither does a rail such as `VBAT_SW`. Warns at `warnMm2`, fails at `failMm2`. |
| `converter-loop` | `maxMm` 6, `nearMm` 3, `smallUf` 1 | The loop in which a converter switches its current: from the pin of the chip through the nearest ceramic capacitor, and back from ground. In a buck that capacitor is at the input, in a boost at the output, and a buck-boost has both. Warns when the loop is longer than `maxMm`, when it is longer than `nearMm` and no capacitor of up to `smallUf` µF is within `maxMm`, and when there is no ceramic at all. A diode beside the chip belongs to the loop. The gaps are straight, from pad edge to pad edge, so the copper is never shorter; to a capacitor on the other side of the board its thickness is added both ways. Capacitors that are not fitted, below 10 nF, or electrolytic do not count. A converter is known by an inductor and the names of the pins at it: `SW`, `LX`, `PH`, or `PHASE`, then `PMID`, `PVIN`, or `VIN`, `VOUT`, and `PGND`. Every converter gets a line with its length, with the inductance of the loop when it is routed (by `b.inductance`, said and not judged), and with its snubber, or that there is no place for one, which is only a remark. A line says so when a chip is not judged: transistors outside of it, or names that leave open where its input or output is. |
| `clock-routing` | `maxLengthMm` 100, omitted `connectorMm`, `outerFraction` 0.5, `epsilonR` 4.4, `nets` `CLK`, `CLOCK`, `SCLK`, `MCLK`, `BCLK`, `REFCLK`, `SCK`, `XTAL`, `OSC`, `XIN`, `XOUT` | Warns within `connectorMm` of the pads of a connector, or of a port with a `cable`, that the clock is not routed to, over the length limit, or with more than `outerFraction` of the length on `F.Cu` or `B.Cu` when an inner layer exists and the next layer below is not whole there. Whole is one pour of ground or of one supply all along the line. Up to 0.3 mm without it are no gap, only the corner of a hole, and the ends at pads and vias are not counted. One line per net, with the connector it passes closest and the place. Omitted, `connectorMm` is a fifth of the shorter side of the board, at most 10 mm: 10 mm on a board of 50 × 80 mm, 4 mm on one of 20 × 60 mm. A value you set holds as it is. The length limit is the smallest of `maxLengthMm`, λ/20 at five times `frequencyMHz` (when set), and the electrically-long length tr·c / (2√εr) for `riseTimeNs` (when set). |
| `via-stitching` | `frequencyMHz` 500, `epsilonR` 4.4, `spacingFactor` 1 | Warns when the farthest ground-zone copper is more than `spacingFactor` × λ/20 from a ground via or a plated ground pad. Passes when ground is poured on one layer only. One via on several layers counts once. |
| `board-edge` | `heightFactor` 3, `ringMm` 2, `ringCoverage` 0.9 | Measures to the real Edge.Cuts outline, notches and cutouts included. Fails a clock track on an outer layer closer to the outline than `heightFactor` times the dielectric height under that layer; other signal nets warn, once per net at their closest point. The message names the threshold. Warns when less than `ringCoverage` of the outline's length has ground copper within `ringMm`. |
| `return-path` | omitted `stitchRadiusMm` | A signal via needs a ground via or a plated ground pad inside the stitch radius only when the layers it joins share no adjacent plane, so its return current changes reference. It joins the layers where tracks and SMD pads of its net touch it. Fails such a clock via. Other signal vias warn. Supply vias are skipped. Each line says how far the nearest ground via is, the farthest first. After that it says where one more ground via fits, nearest to the signal via and in a ground pour, by the search of `geometry find-free` within 5 mm, or that none fits nearer than the present one. The radius is the larger of 1 mm and twice the thinner outer dielectric. In a script `d.stitch(#{ beside: true })` adds these vias, and `return_vias` of the router keeps room for them from the start. |
| `crosstalk` | `spacingFactor` 3, `widthFactor` 3, `minParallelMm` 5 | Parallel outer-layer tracks of two signal nets, at any angle, whose edge gap is under the spacing limit for at least `minParallelMm`. The gap is measured where they run side by side. Ground and supply nets, and the two halves of a differential pair, are skipped. The limit is `spacingFactor` times the dielectric height; on two-layer boards it is the smaller of that and `widthFactor − 1` times the wider trace (the 3W rule). One line per net pair, at its closest parallel run. Fails when one net is a clock and the other name contains `ADC`, `SENSE`, `AIN`, or `ISEN`. Other pairs warn. |
| `esd-path` | `maxMm` 15, `searchMm` 50, `viaRadiusMm` 3, `groundMm` 1.5, `branchMm` 1.5 | A TVS or ESD part within `searchMm` of a connector. The distance is between their pads, to a connector on one of the part's lines when there is one. Warns past `maxMm`. Fails when no copper leads from its ground pad to a ground via within `viaRadiusMm`. Warns when that way is longer than `groundMm`: the track to the via and the via down to the ground plane, where ways side by side count as less than one. A clamp with no ground pad needs no via. Warns when a part hangs on the line more than `branchMm` before the clamp, seen from the connector along the copper. Capacitors and test points may stand there, and supplies are left out: nets with the name of one, or with 1 µF or more to ground. |
| `port-protection` | `bare` none | Each pin of the parts under `product.ports` in `pcbcraft.yaml`, one by one. Fails when it goes to a chip with nothing before it, and warns when only a resistor, a coil, a fuse, a diode, or a switch stands between them. A TVS, a Zener diode to ground, a pair of diodes to ground and supply such as a BAV99, a ferrite, or a choke on the way is enough, and so is 1 µF to ground, or a resistor of 10 Ω or more together with 100 nF to ground. With less it says how high a pulse of 8 kV brings the capacitor. In a row of resistors it takes the pin on the other side, and it warns of a part whose nets it cannot follow. `bare` names pins that need nothing, such as `J1.4`, because the chip is made for it. With `shielded` the shield of the port has to lead to ground. Without `product.ports` it judges nothing and says so. |
| `inductor-leakage` | `warnMm` 15, `failMm` 8 | An `L` reference whose footprint and value name no ferrite, bead, or shielded part, closer than `warnMm` to a `Y` reference or a crystal, ADC, op-amp, or RF footprint. Fails inside `failMm`. The line says whether the two parts are on the same side of the board. |
| `diff-pair-skew` | `limitPs` 50, `psPerMm` 5.5, `innerPsPerMm` 7 | Pairs ending `_P`/`_N`, `_DP`/`_DM`, `_D+`/`_D-`, or `+`/`-` when the name also has a diff-pair token (`D`, `USB`, `LVDS`, `CAN`, `RS485`, `MIC`, `TX`, `RX`, `ETH`, `HDMI`, …), so `BAT+`/`BAT-` and `SPK+`/`SPK-` are not pairs. Skew is the difference in delay, counted with `psPerMm` on the outer layers and `innerPsPerMm` between them. The protocol is read from the net's own name, then from its sheet. A pair with no protocol, and a `CAN`, `RS485`, `RS422`, `MIC`, or `AUDIO` pair, warns above `limitPs`. `USB` without `SS`, `TX`, or `RX` fails above 25 ps. `PCIE`, `HDMI`, or USB SuperSpeed fails above 5 ps. `ETH` or `RJ45` fails above 50 ps. These three warn above half their limit. |
| `pair-impedance` | `tolerancePercent` 10, `pairs` none, `ignore` none | The impedance between the two tracks of a fast pair as it is routed, by the calculation of `b.impedance`: from the copper around the pair and the stackup of the board, with the program Elmer. USB should have 90 Ω, HDMI and Ethernet 100 Ω. These are known by the name of the net, its sheet, or a connector whose footprint is called USB, HDMI, RJ45, or type C. Everything else, such as CAN and RS-485, only when `pairs` names it: `[{ "nets": ["/CAN_P", "/CAN_N"], "ohms": 120 }]`, with a `tolerancePercent` of its own if you like. A pair of `pairs` that is off fails, a guessed one warns. A guessed pair counts from 15 mm on, HDMI and SuperSpeed from 3 mm, Ethernet from 25 mm. `ignore` takes nets of pairs that need no impedance, such as USB with 12 Mbit/s. The number is the mean along the line. When less than half of it could be calculated, because the two run apart or in arcs there, the test warns. It also warns when such a pair is on a board without a stackup, and when Elmer is not installed or turned off: then nothing was calculated, and nothing fails. |
| `stackup` | `minPlaneFill` 0.25 | Two copper layers pass. More layers fail when two neighbouring layers both lack a ground or power zone covering `minPlaneFill` of the outline. A pair between two solid ground pours, each over at least 60% of the outline, only warns: both layers have their plane, and what is left is crosstalk between the two, so route them at right angles. |
| `cavity-resonance` | omitted `epsilonR` | Passes. For every two neighbouring planes (ground or power pours over at least 25% of the outline), reports `f10`, `f01`, and `f11` of the outline in MHz, for lab planning. |
| `harmonic-limits` | off | Screens RMS lines the user supplies against bands the user supplies. A trace in a file is for the test `SpectrumLimits`, see below. |

`board-edge` and `crosstalk` take `dielectricHeightMm`. Omitted, the height under each outer layer comes from the board's stackup (Board Setup, Physical Stackup), and `return-path` uses the same heights. A board without a stackup gets 1.6 mm on two copper layers and 0.2 mm on four or more, so set the stackup before you trust these three. `epsilonR` of `cavity-resonance` omitted means the stackup's value, or 4.4.

`nets` replaces the token list. An empty list matches nothing.

`converter-loop` that warns: put a ceramic of 100 nF, 0402, between the net that the line names and ground, at the pins and on the side of the chip, and the large one next to it. A capacitor at the other end of the converter does not help: the output of a buck and the input of a boost see no steps. When a chip is not judged, read its datasheet and measure the loop with the script [cap-loops](../pcbcraft/scripts/cap-loops.rhai).

`pair-impedance` that warns: first the stackup, because every number depends on it (`stackup_apply`, or the data sheet of the fabricator). Then ask `impedance_calculate` with `ohms`, `pair: true`, and `gap` for the width, and calculate the draft with `d.as_board().impedance([...])` before anything changes on the board. Ask the user how fast a USB pair runs: with 12 Mbit/s it needs no impedance, so put its net into `ignore`. When the warning says that Elmer is missing, tell the user that nobody looked at the pairs, and do not turn the check off for it. CAN, RS-485, and other buses are not guessed: put them into `pairs` with the ohms of their cable.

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
- "It fits the 3rd harmonic of U3" needs `product.frequencies`, with the frequency that was measured. It is a hint where to look. The proof is to switch the source off.
- A line that passes is about this trace. Never say that the product passes the standard.

## Limits of the screen

The board file does not carry switching current, capacitor bias curves, filter L and C, or the enclosure. There is no PDN impedance check, no filter-cutoff check, no MLCC derating check, and no connector-aperture resonance check. Emission numbers from `cavity-resonance` are cavity frequencies, not field strength. After a layout change, run `pcbcraft tests run --name emc` again.

## Scripts

The check of the layout says nothing about whether a filter works. `emi-filter` of the pcbcraft skill calculates what the input filter does at the frequencies of the converter and finds a resonance that makes them louder, `filter-damping` whether the converter stays stable behind it, and `pdn` whether a supply is quiet. The test `FrequencyResponse` keeps the answer. All need ngspice.

`port-protection` says that a pin has a clamp, and not whether it is enough. `port-events` of the pcbcraft skill puts a discharge, a surge, a burst, or a dip on the pin and says how high the voltage goes behind the clamp, with the inductance of its way to ground from the board. The test `PortImmunity` keeps the answer. Neither proves that the product passes a standard: say so.

A board with a radio module gets the test `RadioIntegration` too: copper below the antenna, and the radiated power. [rf-antenna](../pcbcraft/knowledge/rf-antenna.md) says how.

A check that combines many values or positions, such as divider ratios and RC constants from the BOM or the distance from each decoupling capacitor to its IC, can run in one `script_run` call. See the pcbcraft-scripting skill.

In a script, `tests_run` and `tests_single_run` return every finding as data, also when a test fails. Use it to put findings in order, to mark their places on a picture, or to plan the repair:

```rhai
let run = tests_single_run(#{ type_name: "EMCValidator", spec: #{ project: "board.kicad_pro" } });
let vias = run.findings.filter(|f| f.subtest == "return-path");
#{ ok: run.ok, far_vias: vias.map(|f| [f.net, f.at, f.value]) }
```

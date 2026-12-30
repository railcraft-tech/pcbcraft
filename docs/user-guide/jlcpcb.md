# JLCPCB

What an order takes: the [BOM and the CPL](exporting.md#jlcpcb-order-files), the Gerbers, and a stock of every part. The test [`PartAvailability`](tests/PartAvailability.md) looks at the stock, also at [your own at JLCPCB](tests/PartAvailability.md#your-own-stock), and says which [spare part](parts.md#spare-parts) from the field `LCSC-Fallback` to order when one is gone. The test [`CplRotation`](tests/CplRotation.md) holds every part against its pads, as JLCPCB places it, and says which one is turned the wrong way.

## DFM

`pcbcraft tests init type JLCPCBDFM jlcpcb-dfm` writes `tests/pcbcraft/jlcpcb-dfm.json`. Run it with the other tests, or alone with `pcbcraft tests run --name jlcpcb-dfm`.

```json
{
  "type": "JLCPCBDFM",
  "spec": {
    "project": "../../board.kicad_pro",
    "maskColor": "green",
    "rails": ["bottom"],
    "allowOverhang": ["J1"],
    "checks": {
      "smd-pad-spacing": { "allow": ["U4"] }
    }
  }
}
```

`maskColor` is `green`, `red`, `yellow`, `blue`, `white`, `black`, or `purple`. Black and white raise the solder-mask bridge from 0.10 mm to 0.13 mm below 2 oz. `rails` names edges (`top`, `bottom`, `left`, `right`) where a body closer than 2.5 mm is a warning. The same gap on another edge fails. `allowOverhang` lists references that may cross the outline. `checks` leaves single parts out of one check, see [the page of the test](tests/JLCPCBDFM.md). `outerCopperOz` overrides the copper weight read from the board. One ounce on one or two layers uses a 0.10 mm track and space. One ounce on four or more layers uses 0.09 mm. Two ounces and above use the heavier published step, including a 0.20 mm mask bridge. The same numbers are in `pcbcraft board setup jlcpcb`.

`innerCopperOz` sets the inner-layer copper weight; without it the board stackup decides, and inner layers then use their own track and space floor (0.09 mm at 1 oz, 0.15 mm at 2 oz). `vCut: true` says the outline is V-scored, which raises copper-to-edge from 0.2 mm to 0.4 mm; KiCad does not mark V-cut edges, so this is a spec option. Plated slots must be at least 0.5 mm wide on two layers and 0.35 mm on four or more, and their length must be at least twice their width (`slot-length`). On one-layer boards the smallest drill is 0.3 mm. A plated pad hole cut by the board outline is a castellated hole (`castellated-hole`): it fails under 0.5 mm, or when a board side is under 10 mm. Such pads are left out of `copper-to-edge`, which measures to the outline and to every cut-out. Each line lists at most 25 sites, then `N more`.

A value under the published minimum fails: copper spacing, annular ring, holes, slots, copper-to-edge, and two bodies that overlap. A value between that minimum and the recommendation is a warning. Silkscreen and package-to-package spacing are warnings. The board is still fabricated.
